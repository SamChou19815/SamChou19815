use std::path::PathBuf;
use std::process::Command as ProcessCommand;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAppearance, NSAppearanceCustomization, NSApplication,
    NSAutoresizingMaskOptions, NSBackingStoreType, NSBezelStyle, NSBorderType, NSButton, NSColor,
    NSMenu, NSMenuItem, NSOpenPanel, NSPopUpButton, NSScrollView, NSSegmentStyle,
    NSSegmentSwitchTracking, NSSegmentedControl, NSSplitView, NSSplitViewDividerStyle,
    NSTextAlignment, NSView, NSWindow, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSArray, NSInteger};

use crate::dag::{Dag, Preview};
use crate::github::{PrInfo, PrState};
use crate::jj::shell_join;
use crate::ops::{Op, Placement, Scope};
use crate::stack::{self, Plan};

use super::canvas::{CanvasData, CanvasEvent, GraphCanvasView};
use super::diff::apply_diff_text;
use super::setup::{menu_sep, separator};
use super::widgets::{
    make_button, make_checkbox, make_field, make_label, make_text_view, mono_font, ns, rect,
    system_font, sz, ColumnView, RowView,
};
use super::{cmd, DiffWindowState, InterdiffOption, PendingAction, PreviewState};

impl super::Controller {
    pub fn handle_canvas_event(&self, canvas_id: usize, ev: CanvasEvent) {
        if canvas_id == 2 {
            if let CanvasEvent::Select(id) = ev {
                self.with_core(|c| {
                    if let Some(p) = &c.preview {
                        p.after_data.borrow_mut().selected = Some(id);
                    }
                });
            }
            return;
        }
        if canvas_id == 1 {
            if let CanvasEvent::Select(id) = ev {
                let next = self.with_core(|c| {
                    let p = c.preview.as_ref()?;
                    if !p.targetable {
                        p.before_data.borrow_mut().selected = Some(id.clone());
                        return None;
                    }
                    let mut op = p.current_op.clone()?;
                    op = op_with_target(&op, &id);
                    Some((op, p.ghost_check.state() != 0, p.request_id))
                });
                if let Some((op, ghosts, req)) = next {
                    self.preview_op(req, op, ghosts);
                }
            }
            return;
        }

        match ev {
            CanvasEvent::Escape => {
                self.with_core(|c| {
                    if let Some(f) = &c.search_field {
                        f.setStringValue(&ns(""));
                    }
                    c.main_canvas.borrow_mut().matching = None;
                });
                self.refresh_display_views();
            }
            CanvasEvent::Select(id) => {
                self.select_node(&id, false, true);
            }
            CanvasEvent::Activate(id) => {
                self.select_node(&id, false, true);
                self.preview_op_new(Op::Edit { rev: id });
            }
            CanvasEvent::Shortcut(c, id) => {
                self.select_node(&id, false, true);
                let tag = match c {
                    'e' => cmd::EDIT,
                    'n' => cmd::NEW,
                    'd' => cmd::DESCRIBE,
                    'r' => cmd::REBASE,
                    's' => cmd::SQUASH,
                    'a' => cmd::ABANDON,
                    'b' => cmd::BOOKMARK,
                    'x' => cmd::SPLIT,
                    'o' => cmd::OPEN_PR,
                    'f' => cmd::FETCH,
                    '?' => cmd::SHORTCUTS,
                    _ => return,
                };
                self.handle_command(tag, "", None);
            }
            CanvasEvent::Space(id) => {
                self.select_node(&id, false, true);
                self.handle_command(cmd::OPEN_DIFF_WINDOW, "", None);
            }
            CanvasEvent::Context(id, point) => {
                self.select_node(&id, false, true);
                self.show_node_context_menu(&id, point);
            }
            CanvasEvent::Drop(src, dst, point) => {
                self.with_core(|c| {
                    c.aux1 = src;
                    c.aux2 = dst;
                });
                self.show_drop_menu(point);
            }
        }
    }

    pub fn handle_command(&self, tag: isize, param: &str, sender: Option<&AnyObject>) {
        match tag {
            cmd::INSPECTOR_SEGMENT => {
                self.layout_inspector_container();
                return;
            }
            cmd::DIFF_PICK_FILE => {
                let idx = self.with_core(|c| {
                    c.diff_popup
                        .as_ref()
                        .map(|p| p.indexOfSelectedItem())
                        .unwrap_or(0)
                });
                if idx <= 0 {
                    self.select_file(String::new(), false);
                } else {
                    let path =
                        self.with_core(|c| c.files.get((idx - 1) as usize).map(|f| f.path.clone()));
                    if let Some(path) = path {
                        self.select_file(path, false);
                    }
                }
                return;
            }
            cmd::SEARCH => {
                let from_search_view =
                    self.with_core(|c| match (sender, c.search_field.as_ref()) {
                        (Some(s), Some(f)) => std::ptr::eq(
                            s as *const AnyObject,
                            f.as_ref() as *const objc2_app_kit::NSSearchField as *const AnyObject,
                        ),
                        _ => false,
                    });
                if !from_search_view {
                    self.with_core(|c| {
                        if let (Some(w), Some(f)) = (&c.window, &c.search_field) {
                            w.makeFirstResponder(Some(&**f));
                        }
                    });
                }
                let query = self.with_core(|c| {
                    c.search_field
                        .as_ref()
                        .map(|s| s.stringValue().to_string())
                        .unwrap_or_default()
                });
                self.with_core(|c| {
                    let mut mc = c.main_canvas.borrow_mut();
                    mc.matching = mc.graph.matching_ids(&query, &c.prs);
                });
                self.refresh_display_views();
                return;
            }
            cmd::PREVIEW_SCOPE
            | cmd::PREVIEW_PLACEMENT
            | cmd::PREVIEW_TARGET
            | cmd::PREVIEW_GHOSTS => {
                self.update_preview_controls();
                return;
            }
            cmd::PREVIEW_RUN => {
                self.execute_preview_run();
                return;
            }
            cmd::PREVIEW_CANCEL => {
                self.close_preview();
                return;
            }
            cmd::DIFF_COPY => {
                if let Some(text) =
                    self.with_core(|c| c.diff_window.as_ref().map(|d| d.text_view.string()))
                {
                    let pb = objc2_app_kit::NSPasteboard::generalPasteboard();
                    pb.clearContents();
                    unsafe { pb.setString_forType(&text, objc2_app_kit::NSPasteboardTypeString) };
                    self.set_status("Copied diff to pasteboard.", false);
                }
                return;
            }
            cmd::DIFF_FONT_PLUS | cmd::DIFF_FONT_MINUS => {
                let delta = if tag == cmd::DIFF_FONT_PLUS {
                    1.0
                } else {
                    -1.0
                };
                self.with_core(|c| {
                    if let Some(d) = c.diff_window.as_mut() {
                        let next = (d.font_size + delta).clamp(9.0, 24.0);
                        d.font_size = next;
                        let text = d.text_view.string().to_string();
                        apply_diff_text(&d.text_view, &text, next);
                    }
                });
                return;
            }
            cmd::DIFF_SEARCH => {
                self.with_core(|c| {
                    if let Some(d) = &c.diff_window {
                        let q = d.search.stringValue();
                        if q.length() == 0 {
                            return;
                        }
                        let full = d.text_view.string();
                        let range = full.rangeOfString(&q);
                        if range.length > 0 {
                            d.text_view.scrollRangeToVisible(range);
                            d.text_view.showFindIndicatorForRange(range);
                        }
                    }
                });
                return;
            }
            cmd::TOGGLE_SIDEBAR => {
                self.with_core(|c| {
                    if let Some(split) = &c.split {
                        if c.sidebar_collapsed {
                            split.setPosition_ofDividerAtIndex(225.0, 0);
                            c.sidebar_collapsed = false;
                        } else {
                            split.setPosition_ofDividerAtIndex(0.0, 0);
                            c.sidebar_collapsed = true;
                        }
                    }
                });
                return;
            }
            cmd::TOGGLE_INSPECTOR => {
                self.with_core(|c| {
                    if let Some(split) = &c.split {
                        let w = split.bounds().size.width;
                        if c.inspector_collapsed {
                            split.setPosition_ofDividerAtIndex(w - 365.0, 1);
                            c.inspector_collapsed = false;
                        } else {
                            split.setPosition_ofDividerAtIndex(w, 1);
                            c.inspector_collapsed = true;
                        }
                    }
                });
                return;
            }
            cmd::APPEARANCE_SYSTEM | cmd::APPEARANCE_LIGHT | cmd::APPEARANCE_DARK => {
                self.set_appearance(tag);
                return;
            }
            cmd::TOGGLE_AUTO_REBASE => {
                let on = self.with_core(|c| {
                    c.cfg.auto_rebase = !c.cfg.auto_rebase;
                    c.cfg.auto_rebase
                });
                self.set_status(
                    &format!("Auto-rebase after fetch: {}", if on { "on" } else { "off" }),
                    false,
                );
                return;
            }
            cmd::DIFF_FOLLOW => return,
            _ => {}
        }

        // Commands that do not require a selected commit.
        match tag {
            cmd::FETCH => {
                self.start_fetch(false);
                return;
            }
            cmd::PUSH => {
                self.run_push();
                return;
            }
            cmd::UNDO => {
                self.run_op_now(Op::Undo);
                return;
            }
            cmd::REDO => {
                self.run_op_now(Op::Redo);
                return;
            }
            cmd::REFRESH => {
                self.start_load_graph("manual");
                self.load_prs();
                return;
            }
            cmd::ACTIVITY => {
                self.show_log_window();
                return;
            }
            cmd::SHORTCUTS => {
                self.show_shortcuts_window();
                return;
            }
            cmd::OP_LOG => {
                self.load_jj_text(
                    vec!["op".into(), "log".into(), "--limit".into(), "100".into()],
                    "Jujutsu operation log".into(),
                );
                return;
            }
            cmd::OPEN_REPO => {
                self.open_repository_dialog();
                return;
            }
            cmd::CUSTOM_REVSET => {
                self.prompt_revset();
                return;
            }
            cmd::SETTINGS => {
                self.show_settings_dialog();
                return;
            }
            cmd::CLEANUP => {
                self.preview_cleanup();
                return;
            }
            cmd::DROP_ACTION => {
                let (src, dst) = self.with_core(|c| (c.aux1.clone(), c.aux2.clone()));
                if let Some(op) = drop_op(param, &src, &dst) {
                    self.preview_op_new(op);
                }
                return;
            }
            cmd::RENAME_BOOKMARK => {
                self.rename_bookmark_prompt(param);
                return;
            }
            cmd::DELETE_BOOKMARK => {
                self.delete_bookmark_confirm(param);
                return;
            }
            _ => {}
        }

        let Some(id) = self.with_core(|c| c.selected_id.clone()) else {
            return;
        };
        let node = self.with_core(|c| c.main_canvas.borrow().graph.node(&id).cloned());
        let Some(node) = node else { return };
        let dag_info = self.with_core(|c| {
            let first_parent = node_first_parent(&c.dag, &id);
            let wc = c.main_canvas.borrow().graph.wc_id();
            let trunk = c.main_canvas.borrow().graph.trunk_id();
            (first_parent, wc, trunk)
        });
        let (first_parent, wc, trunk) = dag_info;

        match tag {
            cmd::EDIT => self.preview_op_new(Op::Edit { rev: node.id }),
            cmd::NEW => self.preview_op_new(Op::New { rev: node.id }),
            cmd::NEW_BEFORE => self.preview_op_new(Op::NewBefore { rev: node.id }),
            cmd::NEW_AFTER => self.preview_op_new(Op::NewAfter { rev: node.id }),
            cmd::DESCRIBE => self.describe_dialog(&node),
            cmd::PREVIEW_DESC => self.preview_inline_description(&node),
            cmd::BOOKMARK => self.bookmark_dialog(&node),
            cmd::REBASE => {
                let target = first_parent.or(trunk).unwrap_or_else(|| node.id.clone());
                self.preview_op_new(Op::Rebase {
                    scope: Scope::Source,
                    placement: Placement::Onto,
                    rev: node.id,
                    target,
                });
            }
            cmd::REBASE_TRUNK => match trunk {
                Some(t) => self.preview_op_new(Op::Rebase {
                    scope: Scope::Branch,
                    placement: Placement::Onto,
                    rev: node.id,
                    target: t,
                }),
                None => self.set_status("trunk() is not in the current graph view.", true),
            },
            cmd::SQUASH => match first_parent {
                Some(p) => self.preview_op_new(Op::Squash {
                    from: node.id,
                    into: p,
                }),
                None => self.set_status(
                    "This commit has no parent in view — use Squash into… to pick a target.",
                    true,
                ),
            },
            cmd::SQUASH_INTO => {
                let target = first_parent.or_else(|| {
                    self.with_core(|c| {
                        c.main_canvas
                            .borrow()
                            .graph
                            .nodes
                            .iter()
                            .find(|n| n.id != node.id)
                            .map(|n| n.id.clone())
                    })
                });
                if let Some(target) = target {
                    self.preview_op_new(Op::Squash {
                        from: node.id,
                        into: target,
                    });
                }
            }
            cmd::DUPLICATE => self.preview_op_new(Op::Duplicate { rev: node.id }),
            cmd::REVERT => {
                let onto = wc.or(trunk).unwrap_or_else(|| node.id.clone());
                self.preview_op_new(Op::Revert { rev: node.id, onto });
            }
            cmd::ABANDON => self.preview_op_new(Op::Abandon { rev: node.id }),
            cmd::ABANDON_TREE => self.preview_op_new(Op::AbandonSubtree { rev: node.id }),
            cmd::SPLIT => self.start_split_for_node(&node.id, &node.commit_id),
            cmd::SUBMIT => self.preview_submit(&node.id, false),
            cmd::SUBMIT_STACK => self.preview_submit(&node.id, true),
            cmd::SHIP => self.preview_ship(&node.id),
            cmd::OPEN_PR => {
                let url = self.with_core(|c| {
                    let pr = c
                        .main_canvas
                        .borrow()
                        .graph
                        .node(&node.id)
                        .and_then(|n| super::super::model::pr_for(n, &c.prs));
                    pr.map(|p| p.url.clone())
                });
                match url {
                    Some(u) => self.open_url(&u),
                    None => self.set_status("No pull request on this commit's bookmarks.", true),
                }
            }
            cmd::INTERDIFF => self.start_interdiff_options(&node),
            cmd::EVOLOG => {
                self.load_jj_text(
                    vec![
                        "evolog".into(),
                        "-r".into(),
                        node.commit_id.clone(),
                        "--limit".into(),
                        "50".into(),
                    ],
                    format!("Evolution log — {}", node.short_change),
                );
            }
            cmd::SHOW_DIFF => {
                self.switch_inspector_tab(1);
            }
            cmd::OPEN_DIFF_WINDOW => {
                let path = self.with_core(|c| c.diff_path.clone());
                self.request_diff(
                    &node.commit_id,
                    &path,
                    &if path.is_empty() {
                        format!("Diff {}", node.short_change)
                    } else {
                        path.clone()
                    },
                    true,
                );
            }
            cmd::COPY_CHANGE => self.copy_to_pasteboard(&node.change_id, "Copied change ID."),
            cmd::COPY_COMMIT => self.copy_to_pasteboard(&node.commit_id, "Copied commit ID."),
            _ => {}
        }
    }

    pub fn show_node_context_menu(&self, id: &str, point: objc2_foundation::NSPoint) {
        let mtm = self.mtm();
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns(""));
        let target = self.any_target();

        let (sc_opt, title_opt, bookmarks, pr_url) = self.with_core(|c| {
            let n = c.main_canvas.borrow().graph.node(id).cloned();
            match n {
                Some(n) => {
                    let pr_url = super::super::model::pr_for(&n, &c.prs).map(|p| p.url.clone());
                    (
                        Some(n.short_change.clone()),
                        Some(n.title.clone()),
                        n.bookmarks.clone(),
                        pr_url,
                    )
                }
                None => (None, None, Vec::new(), None),
            }
        });
        let has_pr = pr_url.is_some();
        if let Some(sc) = sc_opt {
            let title = title_opt.unwrap_or_default();
            let header = self.menu_item(&format!("{sc}  {title}"), None, None, "", 0, 0, mtm);
            header.setEnabled(false);
            menu.addItem(&header);
            menu.addItem(&menu_sep(mtm));
        }
        let add = |title: &str, tag: isize, key: &str| {
            menu.addItem(&self.menu_item(
                title,
                Some(target),
                Some(sel!(onCommand:)),
                key,
                0,
                tag,
                mtm,
            ));
        };
        add("Edit (@ Moves Here)", cmd::EDIT, "");
        add("New Change on Top", cmd::NEW, "");
        add("New Before…", cmd::NEW_BEFORE, "");
        add("New After…", cmd::NEW_AFTER, "");
        add("Describe…", cmd::DESCRIBE, "");
        add("Set Bookmark…", cmd::BOOKMARK, "");
        menu.addItem(&menu_sep(mtm));
        add("Rebase…", cmd::REBASE, "");
        add("Rebase on Trunk", cmd::REBASE_TRUNK, "");
        add("Squash into Parent", cmd::SQUASH, "");
        add("Squash into…", cmd::SQUASH_INTO, "");
        add("Split by Files…", cmd::SPLIT, "");
        add("Duplicate", cmd::DUPLICATE, "");
        add("Revert onto…", cmd::REVERT, "");
        add("Abandon…", cmd::ABANDON, "");
        add("Abandon with Descendants…", cmd::ABANDON_TREE, "");
        menu.addItem(&menu_sep(mtm));
        add("Submit / Update Pull Request…", cmd::SUBMIT, "");
        add("Submit Stack from Here…", cmd::SUBMIT_STACK, "");
        if has_pr {
            add("Open PR on GitHub", cmd::OPEN_PR, "");
        }
        add("Interdiff…", cmd::INTERDIFF, "");
        add("Show Diff Window", cmd::OPEN_DIFF_WINDOW, "");
        menu.addItem(&menu_sep(mtm));
        add("Copy Change ID", cmd::COPY_CHANGE, "");
        add("Copy Commit ID", cmd::COPY_COMMIT, "");

        if !bookmarks.is_empty() {
            let bm_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns("Bookmarks"));
            for b in &bookmarks {
                let rename = self.menu_item(
                    &format!("Rename {b}…"),
                    Some(target),
                    Some(sel!(onCommand:)),
                    "",
                    0,
                    cmd::RENAME_BOOKMARK,
                    mtm,
                );
                unsafe { rename.setRepresentedObject(Some(super::widgets::as_any(&*ns(b)))) };
                bm_menu.addItem(&rename);
                let delete = self.menu_item(
                    &format!("Delete {b}…"),
                    Some(target),
                    Some(sel!(onCommand:)),
                    "",
                    0,
                    cmd::DELETE_BOOKMARK,
                    mtm,
                );
                unsafe { delete.setRepresentedObject(Some(super::widgets::as_any(&*ns(b)))) };
                bm_menu.addItem(&delete);
            }
            let parent_item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &ns("Bookmark Actions"),
                    None,
                    &ns(""),
                )
            };
            parent_item.setSubmenu(Some(&bm_menu));
            menu.addItem(&parent_item);
        }

        if let Some(view) = self.with_core(|c| c.graph_view.clone()) {
            menu.popUpMenuPositioningItem_atLocation_inView(None, point, Some(&view));
        }
    }

    fn show_drop_menu(&self, point: objc2_foundation::NSPoint) {
        let mtm = self.mtm();
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns(""));
        let target = self.any_target();
        let (src, dst) = self.with_core(|c| (c.aux1.clone(), c.aux2.clone()));
        let names = self.with_core(|c| {
            let mc = c.main_canvas.borrow();
            (
                mc.graph
                    .node(&src)
                    .map(|n| n.short_change.clone())
                    .unwrap_or(src.clone()),
                mc.graph
                    .node(&dst)
                    .map(|n| n.short_change.clone())
                    .unwrap_or(dst.clone()),
            )
        });
        let header = self.menu_item(
            &format!("Drop {} onto {}", names.0, names.1),
            None,
            None,
            "",
            0,
            0,
            mtm,
        );
        header.setEnabled(false);
        menu.addItem(&header);
        menu.addItem(&menu_sep(mtm));
        for (label, code) in [
            ("Rebase with descendants onto…", "s-onto"),
            ("Move only this commit onto…", "r-onto"),
            ("Rebase whole branch onto…", "b-onto"),
            ("Insert after…", "r-after"),
            ("Insert before…", "r-before"),
            ("Squash into…", "squash"),
        ] {
            let item = self.menu_item(
                label,
                Some(target),
                Some(sel!(onCommand:)),
                "",
                0,
                cmd::DROP_ACTION,
                mtm,
            );
            unsafe { item.setRepresentedObject(Some(super::widgets::as_any(&*ns(code)))) };
            menu.addItem(&item);
        }
        if let Some(view) = self.with_core(|c| c.graph_view.clone()) {
            menu.popUpMenuPositioningItem_atLocation_inView(None, point, Some(&view));
        }
    }

    pub fn copy_to_pasteboard(&self, text: &str, notice: &str) {
        let pb = objc2_app_kit::NSPasteboard::generalPasteboard();
        pb.clearContents();
        unsafe { pb.setString_forType(&ns(text), objc2_app_kit::NSPasteboardTypeString) };
        self.set_status(notice, false);
    }

    pub fn open_url(&self, url: &str) {
        if let Some(u) = objc2_foundation::NSURL::URLWithString(&ns(url)) {
            NSWorkspace::sharedWorkspace().openURL(&u);
        }
    }

    pub fn set_appearance(&self, tag: isize) {
        let mtm = self.mtm();
        let app = NSApplication::sharedApplication(mtm);
        match tag {
            cmd::APPEARANCE_SYSTEM => app.setAppearance(None),
            _ => {
                let name = if tag == cmd::APPEARANCE_DARK {
                    "NSAppearanceNameDarkAqua"
                } else {
                    "NSAppearanceNameAqua"
                };
                if let Some(ap) = NSAppearance::appearanceNamed(&ns(name)) {
                    app.setAppearance(Some(&ap));
                    self.with_core(|c| {
                        if let Some(w) = &c.window {
                            w.setAppearance(Some(&ap));
                        }
                        if let Some(p) = &c.preview {
                            p.window.setAppearance(Some(&ap));
                        }
                        if let Some(d) = &c.diff_window {
                            d.window.setAppearance(Some(&ap));
                        }
                    });
                }
            }
        }
        self.with_core(|c| {
            c.appearance = match tag {
                cmd::APPEARANCE_LIGHT => 1,
                cmd::APPEARANCE_DARK => 2,
                _ => 0,
            };
        });
    }

    // ---- Previews --------------------------------------------------------

    pub fn preview_op_new(&self, op: Op) {
        let req = self.with_core(|c| {
            c.next_req += 1;
            c.next_req
        });
        self.preview_op(req, op, true);
    }

    pub fn preview_op(&self, request_id: u64, op: Op, ghosts: bool) {
        let dag = self.with_core(|c| c.dag.clone());
        let before = super::super::model::GraphModel::from_dag(&dag);
        let title = op.title(&dag);
        let commands: Vec<String> = op
            .commands(&dag)
            .iter()
            .map(|c| format!("$ jj {}", shell_join(c).replace('\n', "⏎")))
            .collect();
        let targetable = matches!(
            op,
            Op::Rebase { .. } | Op::Squash { .. } | Op::Revert { .. }
        );
        let can_ghosts = !matches!(op, Op::Undo | Op::Redo | Op::Push { .. });
        let preview_result = op.preview(&dag, ghosts);

        let after_model = preview_result.map(|d| {
            let focus = preview_focus(&dag, &op);
            (super::super::model::GraphModel::from_dag(&d), focus)
        });
        let pending = if after_model.is_ok() {
            Some(PendingAction::Op(op.clone()))
        } else {
            None
        };
        self.apply_preview_data(
            request_id,
            "op",
            &title,
            after_model,
            before,
            commands.join("\n"),
            String::new(),
            Some(op),
            pending,
            targetable,
            can_ghosts,
            ghosts,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_preview_data(
        &self,
        request_id: u64,
        kind: &str,
        title: &str,
        after: Result<(super::super::model::GraphModel, Option<String>), String>,
        before: super::super::model::GraphModel,
        commands_text: String,
        notes_text: String,
        op: Option<Op>,
        pending: Option<PendingAction>,
        targetable: bool,
        can_ghosts: bool,
        ghosts_on: bool,
    ) {
        self.ensure_preview_window();
        let mut detail_text = String::new();
        if let Some(o) = &op {
            detail_text = op_hint(o);
        } else if kind == "submit" {
            detail_text = "Bottom-to-top order. Review the simulated result before running.".into();
        } else if kind == "ship" {
            detail_text = "Merges through GitHub merge-async, then fetches from the remote.".into();
        }
        let (after_model, focus_id, ok) = match after {
            Ok((m, focus)) => (m, focus, true),
            Err(e) => {
                detail_text = e.clone();
                (super::super::model::GraphModel::default(), None, false)
            }
        };

        self.with_core(|c| {
            let Some(p) = c.preview.as_mut() else { return };
            p.request_id = request_id;
            p.kind = kind.to_string();
            p.current_op = op.clone();
            p.pending = if ok { pending } else { None };
            p.targetable = targetable;
            p.can_ghosts = can_ghosts;
            p.title_label.setStringValue(&ns(title));
            p.window.setTitle(&ns(title));
            p.detail_label.setStringValue(&ns(&detail_text));
            let detail_col = if ok {
                NSColor::secondaryLabelColor()
            } else {
                NSColor::systemRedColor()
            };
            p.detail_label.setTextColor(Some(&detail_col));

            p.before_data.borrow_mut().graph = before.clone();
            p.before_data.borrow_mut().prs = c.prs.clone();
            let source_id = op.as_ref().and_then(|o| match o {
                Op::Rebase { rev, .. } | Op::Squash { from: rev, .. } | Op::Revert { rev, .. } => {
                    Some(rev.clone())
                }
                _ => None,
            });
            let target_id = op.as_ref().and_then(op_target_id);
            p.before_data.borrow_mut().source = source_id;
            p.before_data.borrow_mut().selected = target_id.clone();
            p.before_data.borrow_mut().empty_message = String::new();
            p.before_view.setNeedsDisplay(true);
            p.before_view.fit_size();

            {
                let mut ad = p.after_data.borrow_mut();
                ad.graph = after_model.clone();
                ad.prs = c.prs.clone();
                ad.selected = focus_id
                    .clone()
                    .or_else(|| after_model.nodes.first().map(|n| n.id.clone()));
                ad.source = None;
                ad.empty_message = if ok {
                    String::new()
                } else {
                    detail_text.clone()
                };
            }
            p.error_label.setHidden(ok);
            if !ok {
                p.error_label.setStringValue(&ns(&detail_text));
            }

            let is_rebase = op
                .as_ref()
                .map(|o| matches!(o, Op::Rebase { .. }))
                .unwrap_or(false);
            p.scope_seg.setHidden(!is_rebase);
            p.placement_seg.setHidden(!is_rebase);
            p.target_label.setHidden(!targetable);
            p.target_popup.setHidden(!targetable);
            p.ghost_check.setHidden(!can_ghosts);
            if let Some(Op::Rebase {
                scope, placement, ..
            }) = &op
            {
                p.scope_seg.setSelectedSegment(match scope {
                    Scope::Source => 0,
                    Scope::Revision => 1,
                    Scope::Branch => 2,
                });
                p.placement_seg.setSelectedSegment(match placement {
                    Placement::Onto => 0,
                    Placement::After => 1,
                    Placement::Before => 2,
                });
            }
            p.ghost_check
                .setState(if ghosts_on { 1isize } else { 0isize });

            // Target dropdown.
            let candidates: Vec<(String, String)> = before
                .nodes
                .iter()
                .filter(|n| !n.id.contains(':'))
                .map(|n| {
                    (
                        n.id.clone(),
                        format!(
                            "{}  {}",
                            n.short_change,
                            if n.title.is_empty() {
                                "(no description)"
                            } else {
                                &n.title
                            }
                        ),
                    )
                })
                .collect();
            let changed = p.candidates
                != candidates
                    .iter()
                    .map(|(id, _)| id.clone())
                    .collect::<Vec<_>>();
            if changed {
                p.candidates = candidates.iter().map(|(id, _)| id.clone()).collect();
                p.target_popup.removeAllItems();
                for (_, label) in &candidates {
                    let short: String = label.chars().take(64).collect();
                    p.target_popup.addItemWithTitle(&ns(&short));
                }
            }
            if let Some(t) = target_id {
                if let Some(idx) = p.candidates.iter().position(|id| id == &t) {
                    p.target_popup.selectItemAtIndex(idx as NSInteger);
                }
            }

            // Layout options row relative to top of content view.
            let cw = p
                .window
                .contentView()
                .map(|v| v.bounds().size.width)
                .unwrap_or(1180.0);
            let ch = p
                .window
                .contentView()
                .map(|v| v.bounds().size.height)
                .unwrap_or(780.0);
            p.title_label
                .setFrame(rect(20.0, ch - 36.0, cw - 80.0, 24.0));
            p.detail_label
                .setFrame(rect(20.0, ch - 56.0, cw - 40.0, 18.0));
            let oy = ch - 92.0;
            p.scope_seg.setFrame(rect(16.0, oy, 222.0, 26.0));
            p.placement_seg.setFrame(rect(248.0, oy, 172.0, 26.0));
            let tx = if is_rebase { 438.0 } else { 16.0 };
            p.target_label.setFrame(rect(tx, oy + 4.0, 64.0, 18.0));
            p.target_label
                .setStringValue(&ns(if is_rebase { "Target" } else { "Destination" }));
            let popup_x = tx + 66.0;
            let max_pw = (cw - 205.0 - popup_x).max(150.0);
            p.target_popup
                .setFrame(rect(popup_x, oy, max_pw.min(420.0), 26.0));
            p.ghost_check
                .setFrame(rect(cw - 178.0, oy + 4.0, 162.0, 20.0));

            p.split
                .setFrame(rect(0.0, 172.0, cw, (oy - 12.0 - 172.0).max(160.0)));
            p.split.setPosition_ofDividerAtIndex((cw - 1.0) / 2.0, 0);
            p.split.layoutSubtreeIfNeeded();

            p.before_view.setNeedsDisplay(true);
            p.after_view.setNeedsDisplay(true);
            p.before_view.fit_size();
            p.after_view.fit_size();

            p.run_btn.setEnabled(ok && p.pending.is_some());
            p.run_btn.setTitle(&ns(match kind {
                "ship" => "Land",
                "submit" => "Submit",
                _ => "Run",
            }));
            let mut body = notes_text;
            if !body.is_empty() && !commands_text.is_empty() {
                body.push_str("\n\n");
            }
            body.push_str(&commands_text);
            p.info_text.setString(&ns(&body));
            p.info_text.setFont(Some(&mono_font(11.5, 0.0)));
        });
        self.present_preview_sheet();
    }

    fn update_preview_controls(&self) {
        let next = self.with_core(|c| {
            let p = c.preview.as_ref()?;
            let mut op = p.current_op.clone()?;
            let ghosts = p.ghost_check.state() != 0;
            match op {
                Op::Rebase {
                    ref mut scope,
                    ref mut placement,
                    ..
                } => {
                    *scope = match p.scope_seg.selectedSegment() {
                        1 => Scope::Revision,
                        2 => Scope::Branch,
                        _ => Scope::Source,
                    };
                    *placement = match p.placement_seg.selectedSegment() {
                        1 => Placement::After,
                        2 => Placement::Before,
                        _ => Placement::Onto,
                    };
                    if *placement != Placement::Onto {
                        *scope = Scope::Revision;
                    }
                }
                Op::Squash { ref mut into, .. } => {
                    if let Some(id) = p
                        .candidates
                        .get(p.target_popup.indexOfSelectedItem() as usize)
                    {
                        *into = id.clone();
                    }
                }
                Op::Revert { ref mut onto, .. } => {
                    if let Some(id) = p
                        .candidates
                        .get(p.target_popup.indexOfSelectedItem() as usize)
                    {
                        *onto = id.clone();
                    }
                }
                _ => {}
            }
            Some((p.request_id, op, ghosts))
        });
        if let Some((req, op, ghosts)) = next {
            self.preview_op(req, op, ghosts);
        }
    }

    fn present_preview_sheet(&self) {
        let mtm = self.mtm();
        let pair = self.with_core(|c| {
            c.preview.as_ref().and_then(|p| {
                c.window
                    .as_ref()
                    .map(|main| (p.window.clone(), main.clone()))
            })
        });
        if let Some((sheet, main)) = pair {
            if sheet.sheetParent().is_none() {
                unsafe {
                    NSApplication::sharedApplication(mtm)
                        .beginSheet_modalForWindow_modalDelegate_didEndSelector_contextInfo(
                            &sheet,
                            &main,
                            None,
                            None,
                            std::ptr::null_mut(),
                        );
                }
            } else {
                sheet.makeKeyAndOrderFront(None);
            }
        }
    }

    pub fn close_preview(&self) {
        let pair = self.with_core(|c| {
            c.preview
                .as_ref()
                .map(|p| (p.window.clone(), p.window.sheetParent()))
        });
        if let Some((sheet, parent)) = pair {
            if let Some(parent) = parent {
                parent.endSheet(&sheet);
            }
            sheet.orderOut(None);
        }
    }

    pub fn execute_preview_run(&self) {
        if self.is_foreground_busy() {
            self.set_status(
                "Wait for the current command to finish before running another.",
                true,
            );
            return;
        }
        let action = self.with_core(|c| c.preview.as_mut().and_then(|p| p.pending.take()));
        self.close_preview();
        let Some(action) = action else { return };
        match action {
            PendingAction::Op(op) => self.run_op_now(op),
            PendingAction::Submit(plan) => {
                let Some(gh) = self.with_core(|c| c.gh.clone()) else {
                    self.set_status("GitHub is unavailable.", true);
                    return;
                };
                let (jj, opts) = self.with_core(|c| (c.jj.clone(), c.cfg.submit.clone()));
                self.spawn_job("submit PR", false, move |log| {
                    let lines = stack::execute(&jj, &gh, &plan, &opts, log)?;
                    Ok(lines.join(", "))
                });
            }
            PendingAction::Ship { pr, node_id } => {
                let ctx = self.with_core(|c| {
                    let commit = c.dag.get(&node_id).map(|n| n.commit.clone());
                    commit.map(|cmit| {
                        (
                            cmit,
                            c.jj.clone(),
                            c.gh.clone(),
                            c.cfg.merge_method.clone(),
                            c.cfg.remote.clone(),
                        )
                    })
                });
                if let Some((commit, jj, Some(gh), method, remote)) = ctx {
                    self.spawn_job(&format!("land PR #{}", pr.number), false, move |log| {
                        let method = match method {
                            Some(m) => m,
                            None => gh.viewer_default_merge_method()?.to_lowercase(),
                        };
                        stack::ship(&jj, &gh, &pr, &commit, &method, &remote, log)
                    });
                }
            }
        }
    }

    fn run_push(&self) {
        if self.is_foreground_busy() {
            self.set_status("A command is already running.", true);
            return;
        }
        let (gh, jj, remote) = self.with_core(|c| {
            (
                c.gh.clone().filter(|_| c.cfg.submit.native_stack),
                c.jj.clone(),
                c.cfg.remote.clone(),
            )
        });
        self.spawn_job("push bookmarks", false, move |log| {
            if let Some(gh) = &gh {
                stack::push_all_safety(&jj, gh, &remote, log)?;
            }
            let out = jj.run(&["git", "push", "--remote", &remote, "--all"])?;
            let mut last = out.summary();
            for l in last.lines() { log(l.to_string()); }
            if last.trim() == "Nothing changed." {
                last = "Nothing to push — only bookmarks reach the remote. Submit a change or create a bookmark first.".into();
            }
            Ok(last)
        });
    }

    pub fn preview_submit(&self, rev: &str, stack_all: bool) {
        let rev = rev.to_string();
        let (req, jj, gh, gh_err, trunk, remote, tx) = self.with_core(|c| {
            c.next_req += 1;
            let req = c.next_req;
            c.submit_preview_req = req;
            (
                req,
                c.jj.clone(),
                c.gh.clone(),
                c.gh_error.clone(),
                c.trunk_branch.clone(),
                c.cfg.remote.clone(),
                c.tx.clone(),
            )
        });
        self.ensure_preview_window();
        self.apply_preview_data(
            req,
            "submit",
            if stack_all {
                "Submit stack — planning…"
            } else {
                "Preparing pull request…"
            },
            Ok((
                super::super::model::GraphModel::from_dag(&self.with_core(|c| c.dag.clone())),
                None,
            )),
            super::super::model::GraphModel::from_dag(&self.with_core(|c| c.dag.clone())),
            String::new(),
            "Computing live PR plan from GitHub…".into(),
            None,
            None,
            false,
            false,
            true,
        );
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<Plan> {
                let Some(gh) = gh else {
                    anyhow::bail!(gh_err.unwrap_or_else(|| "GitHub unavailable".into()))
                };
                let commits = if stack_all {
                    crate::stack_commits(&jj, &rev)?
                } else {
                    let commits = jj.log_commits(&rev)?;
                    if commits.len() != 1 {
                        anyhow::bail!("{rev} must resolve to exactly one commit");
                    }
                    commits
                };
                let mut branches: Vec<String> =
                    commits.iter().flat_map(|c| c.bookmarks.clone()).collect();
                branches.extend(
                    commits
                        .iter()
                        .map(|c| stack::default_bookmark(&c.change_id)),
                );
                let prs = gh.prs_for_branches(&branches)?;
                stack::plan(commits, &prs, &trunk, &remote)
            })()
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(super::BgMsg::SubmitPlanned { req, result });
        });
    }

    pub fn handle_submit_planned(&self, req: u64, result: Result<Plan, String>) {
        if !self.with_core(|c| c.submit_preview_req == req) {
            return;
        }
        let dag = self.with_core(|c| c.dag.clone());
        let before = super::super::model::GraphModel::from_dag(&dag);
        match result {
            Ok(plan) => {
                let mut d = dag.clone();
                for e in &plan.entries {
                    if d.get(&e.commit.commit_id).is_some() {
                        d.annotate(&e.commit.commit_id, Preview::Submit, plan.note_for(e));
                        if matches!(e.action, stack::Action::Create { .. })
                            && !e.commit.bookmarks.contains(&e.bookmark)
                        {
                            if let Some(n) = d.nodes.get_mut(&e.commit.commit_id) {
                                n.commit.bookmarks.push(e.bookmark.clone());
                            }
                        }
                    }
                }
                let n = plan.entries.len();
                let title = if n == 1 {
                    match plan.entries[0].action {
                        stack::Action::Create { .. } => "Create pull request".into(),
                        stack::Action::Update { number } => {
                            format!("Update pull request #{number}")
                        }
                    }
                } else {
                    format!("Submit {n} changes (bottom first)")
                };
                let focus = plan.entries.last().map(|e| e.commit.commit_id.clone());
                let commands = plan.commands().join("\n");
                let notes = plan.describe().join("\n");
                self.apply_preview_data(
                    req,
                    "submit",
                    &title,
                    Ok((super::super::model::GraphModel::from_dag(&d), focus)),
                    before,
                    commands,
                    notes,
                    None,
                    Some(PendingAction::Submit(Box::new(plan))),
                    false,
                    false,
                    true,
                );
            }
            Err(e) => {
                self.apply_preview_data(
                    req,
                    "submit",
                    "Cannot submit pull request",
                    Err(e),
                    before,
                    String::new(),
                    String::new(),
                    None,
                    None,
                    false,
                    false,
                    true,
                );
            }
        }
    }

    pub fn preview_ship(&self, node_id: &str) {
        let req = self.with_core(|c| {
            c.next_req += 1;
            c.next_req
        });
        let before = self.with_core(|c| super::super::model::GraphModel::from_dag(&c.dag));
        let built = self.with_core(|c| {
            let n = c.dag.get(node_id)?;
            let pr = node_pr(c, n)?.clone();
            if !pr.is_open() {
                return None;
            }
            let mut d = c.dag.clone();
            let base: std::collections::HashSet<String> =
                d.trunk().map(|t| d.ancestors(&t)).unwrap_or_default();
            let stack_set = d.ancestors(node_id);
            let ids: Vec<String> = d
                .order
                .iter()
                .filter(|id| stack_set.contains(*id))
                .cloned()
                .collect();
            let mut lines = Vec::new();
            for id in ids {
                if base.contains(&id) {
                    continue;
                }
                let node = &d.nodes[&id];
                if let Some(p) = node_pr(c, node).filter(|p| p.is_open()) {
                    lines.push(format!("#{} {}", p.number, p.title));
                    d.annotate(&id, Preview::Ship, format!("merges #{}", p.number));
                }
            }
            let method = c
                .cfg
                .merge_method
                .clone()
                .unwrap_or_else(|| "your GitHub default merge method".into());
            let title = format!(
                "Land PR #{} ({method}){}",
                pr.number,
                if lines.len() > 1 {
                    format!(", including {} PR(s) below it", lines.len() - 1)
                } else {
                    String::new()
                }
            );
            Some((d, title, lines, pr))
        });
        match built {
            Some((d, title, notes, pr)) => {
                self.apply_preview_data(
                    req,
                    "ship",
                    &title,
                    Ok((
                        super::super::model::GraphModel::from_dag(&d),
                        Some(node_id.to_string()),
                    )),
                    before,
                    String::new(),
                    notes.join("\n"),
                    None,
                    Some(PendingAction::Ship {
                        pr: Box::new(pr),
                        node_id: node_id.to_string(),
                    }),
                    false,
                    false,
                    true,
                );
            }
            None => {
                self.apply_preview_data(
                    req,
                    "ship",
                    "Cannot land pull request",
                    Err("No open PR for this commit (or PR status is still loading).".into()),
                    before,
                    String::new(),
                    String::new(),
                    None,
                    None,
                    false,
                    false,
                    true,
                );
            }
        }
    }

    fn preview_cleanup(&self) {
        let (shipped, trunk) = self.with_core(|c| {
            let mut shipped = Vec::new();
            for (id, n) in &c.dag.nodes {
                if !n.commit.immutable {
                    let has_merged = n.commit.bookmarks.iter().any(|b| {
                        c.prs
                            .get(b)
                            .map(|p| p.state == PrState::Merged)
                            .unwrap_or(false)
                    });
                    if has_merged {
                        shipped.push(id.clone());
                    }
                }
            }
            let trunk = c.main_canvas.borrow().graph.trunk_id();
            (shipped, trunk)
        });
        match (shipped.is_empty(), trunk) {
            (true, _) => {
                self.set_status("No commits with merged PRs in view (fetch first?).", false)
            }
            (_, None) => self.set_status("trunk() is not in view.", true),
            (false, Some(trunk)) => self.preview_op_new(Op::Cleanup { shipped, trunk }),
        }
    }

    // ---- Preview window construction ------------------------------------

    fn ensure_preview_window(&self) {
        let exists = self.with_core(|c| c.preview.is_some());
        if exists {
            return;
        }
        let mtm = self.mtm();
        let target = self.any_target();
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(0.0, 0.0, 1180.0, 780.0),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&ns("Preview"));
        window.setContentMinSize(sz(980.0, 620.0));

        let content = window.contentView().unwrap();
        let cw = content.bounds().size.width;
        let ch = content.bounds().size.height;

        let title_label = make_label(
            "Preview",
            system_font(16.0, 0.5),
            NSColor::labelColor(),
            false,
        );
        title_label.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        content.addSubview(&title_label);
        let detail_label = make_label(
            "",
            system_font(12.0, 0.0),
            NSColor::secondaryLabelColor(),
            false,
        );
        detail_label.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        content.addSubview(&detail_label);

        let scope_seg = make_seg(
            &["Descendants", "Only", "Branch"],
            cmd::PREVIEW_SCOPE,
            target,
            mtm,
        );
        let placement_seg = make_seg(
            &["Onto", "After", "Before"],
            cmd::PREVIEW_PLACEMENT,
            target,
            mtm,
        );
        content.addSubview(&scope_seg);
        content.addSubview(&placement_seg);
        let target_label = make_label(
            "Target",
            system_font(12.0, 0.3),
            NSColor::labelColor(),
            false,
        );
        content.addSubview(&target_label);
        let target_popup = unsafe {
            NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                rect(500.0, ch - 92.0, 300.0, 26.0),
                false,
            )
        };
        target_popup.setBezelStyle(NSBezelStyle::Rounded);
        unsafe {
            target_popup.setTarget(Some(target));
            target_popup.setAction(Some(sel!(onCommand:)));
        }
        target_popup.setTag(cmd::PREVIEW_TARGET);
        target_popup.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
        content.addSubview(&target_popup);
        let ghost_check = make_checkbox("Show old positions", target, cmd::PREVIEW_GHOSTS, mtm);
        ghost_check.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        content.addSubview(&ghost_check);

        let split =
            NSSplitView::initWithFrame(NSSplitView::alloc(mtm), rect(0.0, 180.0, cw, ch - 280.0));
        split.setVertical(true);
        split.setDividerStyle(NSSplitViewDividerStyle::Thin);
        split.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        let before_data = std::rc::Rc::new(std::cell::RefCell::new(CanvasData {
            empty_message: String::new(),
            ..CanvasData::default()
        }));
        let after_data = std::rc::Rc::new(std::cell::RefCell::new(CanvasData {
            empty_message: String::new(),
            ..CanvasData::default()
        }));
        let events = self.with_core(|c| c.events.clone());
        let (b4_pane, before_view) = make_preview_graph_pane(
            "Before",
            before_data.clone(),
            events.clone(),
            1,
            0.0,
            590.0,
            split.bounds().size.height,
            mtm,
        );
        let (after_pane, after_view) = make_preview_graph_pane(
            "After preview",
            after_data.clone(),
            events,
            2,
            590.0,
            590.0,
            split.bounds().size.height,
            mtm,
        );
        let error_label = make_label("", system_font(13.0, 0.35), NSColor::systemRedColor(), true);
        error_label.setAlignment(NSTextAlignment::Center);
        error_label.setFrame(rect(20.0, split.bounds().size.height / 2.0, 550.0, 48.0));
        error_label.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        error_label.setHidden(true);
        after_pane.addSubview(&error_label);
        split.addSubview(&b4_pane);
        split.addSubview(&after_pane);
        content.addSubview(&split);

        let (info_scroll, info_text) = make_text_view("", true, 11.5, false);
        info_scroll.setFrame(rect(16.0, 58.0, cw - 32.0, 116.0));
        info_scroll.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        content.addSubview(&info_scroll);

        let cancel_btn = make_button("Cancel", target, sel!(onCommand:), cmd::PREVIEW_CANCEL, mtm);
        cancel_btn.setKeyEquivalent(&ns("\u{1b}"));
        cancel_btn.setFrame(rect(cw - 190.0, 12.0, 80.0, 28.0));
        cancel_btn.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        content.addSubview(&cancel_btn);
        let run_btn = make_button("Run", target, sel!(onCommand:), cmd::PREVIEW_RUN, mtm);
        run_btn.setKeyEquivalent(&ns("\r"));
        run_btn.setFrame(rect(cw - 100.0, 12.0, 80.0, 28.0));
        run_btn.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        run_btn.setBezelColor(Some(&NSColor::controlAccentColor()));
        run_btn.setContentTintColor(Some(&NSColor::whiteColor()));
        content.addSubview(&run_btn);

        let state = PreviewState {
            window,
            split,
            before_data,
            after_data,
            before_view,
            after_view,
            title_label,
            detail_label,
            scope_seg,
            placement_seg,
            target_label,
            target_popup,
            ghost_check,
            error_label,
            info_text,
            run_btn,
            candidates: Vec::new(),
            current_op: None,
            pending: None,
            kind: "op".into(),
            can_ghosts: false,
            targetable: false,
            request_id: 0,
        };
        self.with_core(|c| c.preview = Some(state));
    }
}

fn make_seg(
    labels: &[&str],
    tag: isize,
    target: &AnyObject,
    mtm: MainThreadMarker,
) -> Retained<NSSegmentedControl> {
    let seg = unsafe {
        NSSegmentedControl::initWithFrame(
            NSSegmentedControl::alloc(mtm),
            rect(0.0, 0.0, 200.0, 26.0),
        )
    };
    seg.setSegmentCount(labels.len() as NSInteger);
    for (i, l) in labels.iter().enumerate() {
        seg.setLabel_forSegment(&ns(l), i as NSInteger);
    }
    seg.setTrackingMode(NSSegmentSwitchTracking::SelectOne);
    seg.setSelectedSegment(0);
    seg.setSegmentStyle(NSSegmentStyle::Rounded);
    unsafe {
        seg.setTarget(Some(target));
        seg.setAction(Some(sel!(onCommand:)));
    }
    seg.setTag(tag);
    seg
}

#[allow(clippy::too_many_arguments)]
fn make_preview_graph_pane(
    title: &str,
    data: std::rc::Rc<std::cell::RefCell<CanvasData>>,
    events: std::rc::Rc<std::cell::RefCell<Vec<(usize, CanvasEvent)>>>,
    id: usize,
    x: f64,
    w: f64,
    h: f64,
    mtm: MainThreadMarker,
) -> (Retained<NSView>, Retained<GraphCanvasView>) {
    let pane = NSView::initWithFrame(NSView::alloc(mtm), rect(x, 0.0, w, h));
    let label = make_label(
        title,
        system_font(12.0, 0.4),
        NSColor::secondaryLabelColor(),
        false,
    );
    label.setFrame(rect(14.0, h - 28.0, w - 28.0, 20.0));
    label.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
    );
    pane.addSubview(&label);
    let gv = GraphCanvasView::new(data, events, id, mtm);
    let scroll = unsafe {
        NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(0.0, 0.0, w, h - 30.0))
    };
    scroll.setDocumentView(Some(&gv));
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setBorderType(NSBorderType::NoBorder);
    scroll.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    pane.addSubview(&scroll);
    (pane, gv)
}

fn node_first_parent(dag: &Dag, id: &str) -> Option<String> {
    dag.get(id)
        .and_then(|n| n.parents.first())
        .map(|(p, _)| p.clone())
}

fn op_target_id(op: &Op) -> Option<String> {
    match op {
        Op::Rebase { target, .. } => Some(target.clone()),
        Op::Squash { into, .. } => Some(into.clone()),
        Op::Revert { onto, .. } => Some(onto.clone()),
        _ => None,
    }
}

fn op_with_target(op: &Op, id: &str) -> Op {
    let mut next = op.clone();
    match &mut next {
        Op::Rebase { target, .. } => *target = id.to_string(),
        Op::Squash { into, .. } => *into = id.to_string(),
        Op::Revert { onto, .. } => *onto = id.to_string(),
        _ => {}
    }
    next
}

fn op_hint(op: &Op) -> String {
    match op {
        Op::Rebase { .. } => "Adjust scope, placement, and target — or click a destination in Before. Preview updates live.".into(),
        Op::Squash { .. } => "Fold source changes into the selected destination. Pick another target in the dropdown or Before graph.".into(),
        Op::Revert { .. } => "Create a reverse-change commit on the selected base. Pick another base in the dropdown or Before.".into(),
        _ => "Review the after-graph and exact jj commands before running.".into(),
    }
}

fn preview_focus(dag: &Dag, op: &Op) -> Option<String> {
    match op {
        Op::Rebase { rev, .. } | Op::Abandon { rev } | Op::Edit { rev } => Some(rev.clone()),
        Op::Describe { rev, .. } => {
            if dag.get(rev).map(|n| n.commit.is_wc).unwrap_or(false) {
                Some(crate::dag::NEW_WC_ID.to_string())
            } else {
                Some(rev.clone())
            }
        }
        Op::Squash { into, .. } => Some(into.clone()),
        Op::BookmarkSet { target, .. } => Some(target.clone()),
        Op::New { .. }
        | Op::NewAfter { .. }
        | Op::NewBefore { .. }
        | Op::AbandonSubtree { .. }
        | Op::Duplicate { .. }
        | Op::Revert { .. } => Some(crate::dag::NEW_WC_ID.to_string()),
        _ => None,
    }
}

fn drop_op(code: &str, src: &str, dst: &str) -> Option<Op> {
    match code {
        "s-onto" => Some(Op::Rebase {
            scope: Scope::Source,
            placement: Placement::Onto,
            rev: src.into(),
            target: dst.into(),
        }),
        "r-onto" => Some(Op::Rebase {
            scope: Scope::Revision,
            placement: Placement::Onto,
            rev: src.into(),
            target: dst.into(),
        }),
        "b-onto" => Some(Op::Rebase {
            scope: Scope::Branch,
            placement: Placement::Onto,
            rev: src.into(),
            target: dst.into(),
        }),
        "r-after" => Some(Op::Rebase {
            scope: Scope::Revision,
            placement: Placement::After,
            rev: src.into(),
            target: dst.into(),
        }),
        "r-before" => Some(Op::Rebase {
            scope: Scope::Revision,
            placement: Placement::Before,
            rev: src.into(),
            target: dst.into(),
        }),
        "squash" => Some(Op::Squash {
            from: src.into(),
            into: dst.into(),
        }),
        _ => None,
    }
}

fn node_pr<'a>(c: &'a super::CoreState, n: &crate::dag::Node) -> Option<&'a PrInfo> {
    let found: Vec<&PrInfo> = n
        .commit
        .bookmarks
        .iter()
        .filter_map(|b| c.prs.get(b))
        .collect();
    found
        .iter()
        .find(|p| p.is_open())
        .or(found.first())
        .copied()
}

impl super::Controller {
    pub fn show_alert_simple(&self, title: &str, message: &str) {
        let mtm = self.mtm();
        let alert = unsafe { NSAlert::init(NSAlert::alloc(mtm)) };
        alert.setMessageText(&ns(title));
        alert.setInformativeText(&ns(message));
        alert.addButtonWithTitle(&ns("OK"));
        alert.runModal();
    }

    pub fn show_alert_with_log(&self, title: &str, message: &str, log: &str) {
        let mtm = self.mtm();
        let alert = unsafe { NSAlert::init(NSAlert::alloc(mtm)) };
        alert.setMessageText(&ns(title));
        alert.setInformativeText(&ns(message));
        if !log.trim().is_empty() {
            let (scroll, tv) = make_text_view(log, true, 11.0, false);
            scroll.setFrame(rect(0.0, 0.0, 560.0, 210.0));
            tv.setString(&ns(log));
            alert.setAccessoryView(Some(&scroll));
        }
        alert.addButtonWithTitle(&ns("OK"));
        alert.runModal();
    }

    fn prompt_text(
        &self,
        title: &str,
        message: &str,
        initial: &str,
        placeholder: &str,
        confirm: &str,
    ) -> Option<String> {
        let mtm = self.mtm();
        let alert = unsafe { NSAlert::init(NSAlert::alloc(mtm)) };
        alert.setMessageText(&ns(title));
        alert.setInformativeText(&ns(message));
        alert.addButtonWithTitle(&ns(confirm));
        alert.addButtonWithTitle(&ns("Cancel"));
        let field = make_field(initial, placeholder, true, system_font(13.0, 0.0));
        field.setFrame(rect(0.0, 0.0, 360.0, 24.0));
        alert.setAccessoryView(Some(&field));
        let response = alert.runModal();
        if response == NSAlertFirstButtonReturn {
            Some(field.stringValue().to_string())
        } else {
            None
        }
    }

    pub fn prompt_revset(&self) {
        let current = self.with_core(|c| c.revset.clone());
        if let Some(revset) = self.prompt_text(
            "Custom revset",
            "Any jj revset expression — for example mutable(), trunk()..@, or bookmarks().",
            &current,
            "revset expression",
            "Apply",
        ) {
            let revset = revset.trim().to_string();
            if revset.is_empty() {
                return;
            }
            self.with_core(|c| {
                c.revset = revset;
                c.selected_sidebar = "custom".into();
            });
            self.start_load_graph("revset");
        }
    }

    pub fn open_repository_dialog(&self) {
        let mtm = self.mtm();
        let panel = NSOpenPanel::openPanel(mtm);
        panel.setCanChooseDirectories(true);
        panel.setCanChooseFiles(false);
        panel.setAllowsMultipleSelection(false);
        panel.setMessage(Some(&ns(
            "Choose a Jujutsu repository to open in JJ Helper",
        )));
        if panel.runModal() != 1 {
            return;
        }
        let path = panel
            .URLs()
            .firstObject()
            .and_then(|u| u.path())
            .map(|p| p.to_string());
        if let Some(path) = path {
            self.with_core(|c| {
                c.jj.repo = Some(PathBuf::from(&path));
                let (gh, gh_error) = match crate::github::GitHub::for_remote(&c.jj, &c.cfg.remote) {
                    Ok(g) => (Some(std::sync::Arc::new(g)), None),
                    Err(e) => (None, Some(format!("{e:#}"))),
                };
                c.gh = gh;
                c.gh_error = gh_error;
                c.trunk_branch = c.jj.trunk_branch();
                if let Ok(root) = c.jj.workspace_root() {
                    let _ = std::env::set_current_dir(&root);
                    c.root = root.to_string_lossy().into_owned();
                }
                c.revset = c.initial_revset.clone();
                c.selected_id = None;
                c.prs.clear();
                c.files.clear();
                c.main_canvas.borrow_mut().prs.clear();
            });
            self.start_load_graph("repoChanged");
            self.load_prs();
        }
    }

    pub fn bookmark_dialog(&self, node: &super::super::model::GuiNode) {
        if node.immutable {
            self.set_status("Cannot set bookmarks on an immutable commit.", true);
            return;
        }
        let initial = node.bookmarks.first().cloned().unwrap_or_default();
        if let Some(name) = self.prompt_text(
            &format!("Set bookmark on {}", node.short_change),
            "Creates the bookmark here, or moves it from another commit if it already exists.",
            &initial,
            "bookmark name",
            "Preview",
        ) {
            let name = name.trim().to_string();
            if name.is_empty() || name.chars().any(char::is_whitespace) {
                self.set_status("Invalid bookmark name.", true);
                return;
            }
            self.preview_op_new(Op::BookmarkSet {
                name,
                target: node.id.clone(),
            });
        }
    }

    pub fn rename_bookmark_prompt(&self, old: &str) {
        if old.is_empty() {
            return;
        }
        if let Some(new_name) = self.prompt_text(
            &format!("Rename bookmark {old}"),
            "Runs jj bookmark rename. Remote bookmarks are updated on next push.",
            old,
            "new bookmark name",
            "Rename",
        ) {
            let new_name = new_name.trim().to_string();
            if new_name.is_empty() || new_name == old || new_name.chars().any(char::is_whitespace) {
                return;
            }
            let old_s = old.to_string();
            self.run_jj_job(
                vec!["bookmark".into(), "rename".into(), old_s, new_name.clone()],
                &format!("rename bookmark {old}"),
            );
        }
    }

    pub fn delete_bookmark_confirm(&self, name: &str) {
        if name.is_empty() {
            return;
        }
        let mtm = self.mtm();
        let alert = unsafe { NSAlert::init(NSAlert::alloc(mtm)) };
        alert.setMessageText(&ns(&format!("Delete bookmark {name}?")));
        alert.setInformativeText(&ns("Deletes the local bookmark. Remote bookmarks are only changed when you push deletions."));
        alert.addButtonWithTitle(&ns("Delete"));
        alert.addButtonWithTitle(&ns("Cancel"));
        if alert.runModal() == NSAlertFirstButtonReturn {
            self.run_jj_job(
                vec!["bookmark".into(), "delete".into(), name.into()],
                &format!("delete bookmark {name}"),
            );
        }
    }

    fn run_jj_job(&self, args: Vec<String>, title: &str) {
        if self.is_foreground_busy() {
            self.set_status("A command is already running.", true);
            return;
        }
        let jj = self.with_core(|c| c.jj.clone());
        let title_owned = title.to_string();
        self.spawn_job(&title_owned, false, move |log| {
            log(format!("$ jj {}", shell_join(&args)));
            let out = jj.run(&args)?;
            let summary = out.summary();
            for l in summary.lines() {
                log(l.to_string());
            }
            Ok(if summary.is_empty() {
                "done".into()
            } else {
                summary
            })
        });
    }

    pub fn describe_dialog(&self, node: &super::super::model::GuiNode) {
        if node.immutable {
            self.set_status("Cannot describe an immutable commit.", true);
            return;
        }
        let mtm = self.mtm();
        let alert = unsafe { NSAlert::init(NSAlert::alloc(mtm)) };
        alert.setMessageText(&ns(&format!("Describe {}", node.short_change)));
        alert.setInformativeText(&ns(if node.is_wc {
            "Describing @ seals it with jj commit and opens a fresh working copy on top. Preview before applying."
        } else {
            "Edit the title and body, then preview the rewritten commit before applying."
        }));
        alert.addButtonWithTitle(&ns("Preview…"));
        alert.addButtonWithTitle(&ns("$EDITOR in Terminal…"));
        alert.addButtonWithTitle(&ns("Cancel"));

        let accessory = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, 440.0, 180.0));
        let tf = make_field(&node.title, "Description", true, system_font(13.0, 0.3));
        tf.setFrame(rect(0.0, 150.0, 440.0, 25.0));
        accessory.addSubview(&tf);
        let (scroll, body) = make_text_view(&node.body, false, 12.5, true);
        scroll.setFrame(rect(0.0, 0.0, 440.0, 140.0));
        accessory.addSubview(&scroll);
        alert.setAccessoryView(Some(&accessory));

        let response = alert.runModal();
        if response == NSAlertFirstButtonReturn {
            let title = tf.stringValue().to_string().trim().to_string();
            let b = body.string().to_string().trim().to_string();
            let message = if b.is_empty() {
                title
            } else {
                format!("{title}\n\n{b}")
            };
            self.preview_op_new(Op::Describe {
                rev: node.id.clone(),
                message,
            });
        } else if response == NSAlertFirstButtonReturn + 1 {
            open_in_terminal(
                &["describe".into(), node.short_change.clone()],
                &self.with_core(|c| c.root.clone()),
            );
        }
    }

    fn preview_inline_description(&self, node: &super::super::model::GuiNode) {
        let message = self.with_core(|c| {
            let t = c
                .desc_field
                .as_ref()
                .map(|f| f.stringValue().to_string())
                .unwrap_or_else(|| node.title.clone());
            let b = c
                .desc_body
                .as_ref()
                .map(|v| v.string().to_string())
                .unwrap_or_else(|| node.body.clone());
            let t = t.trim();
            let b = b.trim();
            if b.is_empty() {
                t.to_string()
            } else {
                format!("{t}\n\n{b}")
            }
        });
        self.preview_op_new(Op::Describe {
            rev: node.id.clone(),
            message,
        });
    }

    pub fn start_split_for_node(&self, node_id: &str, commit_id: &str) {
        let loaded = self.with_core(|c| c.files_for == commit_id);
        if loaded {
            self.open_split_sheet_now();
        } else {
            self.with_core(|c| c.pending_split_node = Some(node_id.to_string()));
            self.select_node(node_id, false, true);
        }
    }

    pub fn open_split_sheet_now(&self) {
        let ctx = self.with_core(|c| {
            let node = super::flow::current_node(c)?;
            if c.files.is_empty() {
                return None;
            }
            Some((
                node.commit_id.clone(),
                node.short_change.clone(),
                node.title.clone(),
                c.files.clone(),
            ))
        });
        let Some((rev, short, title, files)) = ctx else {
            self.set_status("No changed files in this commit to split.", false);
            return;
        };
        let mtm = self.mtm();
        let alert = unsafe { NSAlert::init(NSAlert::alloc(mtm)) };
        alert.setMessageText(&ns(&format!("Split {short} by files")));
        alert.setInformativeText(&ns("Checked files receive the description below in the split commit; remaining changes stay behind."));

        let accessory = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, 500.0, 330.0));
        let msg_label = make_label(
            "Description for selected files",
            system_font(11.5, 0.3),
            NSColor::secondaryLabelColor(),
            false,
        );
        msg_label.setFrame(rect(0.0, 308.0, 490.0, 18.0));
        accessory.addSubview(&msg_label);
        let default_msg = format!("Split {short}");
        let initial_msg = if title.is_empty() {
            default_msg.as_str()
        } else {
            title.as_str()
        };
        let msg_field = make_field(initial_msg, "Description", true, system_font(12.5, 0.0));
        msg_field.setFrame(rect(0.0, 280.0, 490.0, 24.0));
        accessory.addSubview(&msg_field);
        let parallel = make_checkbox(
            "Split into sibling commits (--parallel)",
            self.any_target(),
            0,
            mtm,
        );
        parallel.setFrame(rect(0.0, 250.0, 360.0, 22.0));
        accessory.addSubview(&parallel);

        let list_col = ColumnView::new(mtm);
        let mut checkboxes: Vec<(Retained<NSButton>, String)> = Vec::new();
        for f in &files {
            let cb = make_checkbox(
                &format!("{}  {}", f.status, f.path),
                self.any_target(),
                0,
                mtm,
            );
            cb.setFont(Some(&mono_font(11.5, 0.0)));
            cb.setState(1isize);
            list_col.add(&cb, 22.0);
            checkboxes.push((cb, f.path.clone()));
        }
        list_col.setFrame(rect(
            0.0,
            0.0,
            470.0,
            (files.len() as f64 * 29.0 + 20.0).max(200.0),
        ));
        list_col.relayout();
        let list_scroll = unsafe {
            NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(0.0, 0.0, 490.0, 240.0))
        };
        list_scroll.setDocumentView(Some(&list_col));
        list_scroll.setHasVerticalScroller(true);
        list_scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
        accessory.addSubview(&list_scroll);
        alert.setAccessoryView(Some(&accessory));
        alert.addButtonWithTitle(&ns("Split"));
        alert.addButtonWithTitle(&ns("Cancel"));

        if alert.runModal() != NSAlertFirstButtonReturn {
            return;
        }
        let selected: Vec<String> = checkboxes
            .iter()
            .filter(|(b, _)| b.state() != 0)
            .map(|(_, p)| p.clone())
            .collect();
        if selected.is_empty() {
            self.set_status("Select at least one file to split.", true);
            return;
        }
        let message = msg_field.stringValue().to_string();
        let parallel_on = parallel.state() != 0;
        if self.is_foreground_busy() {
            self.set_status("A command is already running.", true);
            return;
        }
        let jj = self.with_core(|c| c.jj.clone());
        self.spawn_job("split by files", false, move |log| {
            let mut args = vec!["split".to_string(), "-r".into(), rev, "-m".into(), message];
            if parallel_on {
                args.push("--parallel".into());
            }
            args.push("--".into());
            args.extend(selected);
            log(format!("$ jj {}", shell_join(&args)));
            let out = jj.run(&args)?;
            Ok(out.summary())
        });
    }

    pub fn show_settings_dialog(&self) {
        let mtm = self.mtm();
        let (remote, af_min, rebase, refresh, method, native_stack, stack_info, draft) = self
            .with_core(|c| {
                (
                    c.cfg.remote.clone(),
                    c.cfg.auto_fetch_minutes,
                    c.cfg.auto_rebase,
                    c.cfg.refresh_seconds,
                    c.cfg.merge_method.clone().unwrap_or_default(),
                    c.cfg.submit.native_stack,
                    c.cfg.submit.stack_info,
                    c.cfg.submit.draft,
                )
            });
        let alert = unsafe { NSAlert::init(NSAlert::alloc(mtm)) };
        alert.setMessageText(&ns("JJ Helper Settings"));
        alert.setInformativeText(&ns(
            "Applies immediately to this window. Remote and stack settings affect PR workflows.",
        ));
        let col = ColumnView::new(mtm);
        col.setFrame(rect(0.0, 0.0, 420.0, 320.0));

        let r_label = make_label(
            "Git remote",
            system_font(12.0, 0.3),
            NSColor::secondaryLabelColor(),
            false,
        );
        col.add(&r_label, 18.0);
        let r_field = make_field(&remote, "origin", true, system_font(13.0, 0.0));
        col.add(&r_field, 25.0);

        let cb = |title: &str, on: bool| {
            let b = make_checkbox(title, self.any_target(), 0, mtm);
            b.setState(if on { 1isize } else { 0isize });
            b
        };
        let rebase_cb = cb("Auto-rebase stacks onto trunk after fetch", rebase);
        col.add(&rebase_cb, 22.0);
        let native_cb = cb("Link PRs into GitHub native stacks", native_stack);
        col.add(&native_cb, 22.0);
        let info_cb = cb("Write stack list into PR descriptions", stack_info);
        col.add(&info_cb, 22.0);
        let draft_cb = cb("Open new PRs as drafts", draft);
        col.add(&draft_cb, 22.0);

        let popups = |labels: &[&str], selected: usize| {
            let p = unsafe {
                NSPopUpButton::initWithFrame_pullsDown(
                    NSPopUpButton::alloc(mtm),
                    rect(0.0, 0.0, 220.0, 26.0),
                    false,
                )
            };
            p.addItemsWithTitles(&NSArray::from_retained_slice(
                &labels.iter().map(|s| ns(s)).collect::<Vec<_>>(),
            ));
            p.selectItemAtIndex(selected as NSInteger);
            p
        };
        let af_options = [0u64, 1, 5, 15, 30];
        let af_idx = af_options.iter().position(|v| *v == af_min).unwrap_or(2);
        let af_popup = popups(
            &[
                "Auto-fetch: Off",
                "Auto-fetch: 1 min",
                "Auto-fetch: 5 min",
                "Auto-fetch: 15 min",
                "Auto-fetch: 30 min",
            ],
            af_idx,
        );
        col.add(&af_popup, 28.0);

        let rf_options = [0u64, 2, 5, 15, 30];
        let rf_idx = rf_options.iter().position(|v| *v == refresh).unwrap_or(2);
        let rf_popup = popups(
            &[
                "Reload graph: Off",
                "Reload graph: 2s",
                "Reload graph: 5s",
                "Reload graph: 15s",
                "Reload graph: 30s",
            ],
            rf_idx,
        );
        col.add(&rf_popup, 28.0);

        let m_idx = match method.as_str() {
            "squash" => 1,
            "merge" => 2,
            "rebase" => 3,
            _ => 0,
        };
        let m_popup = popups(
            &[
                "Merge method: GitHub default",
                "Merge method: Squash",
                "Merge method: Merge",
                "Merge method: Rebase",
            ],
            m_idx,
        );
        col.add(&m_popup, 28.0);
        col.relayout();
        alert.setAccessoryView(Some(&col));
        alert.addButtonWithTitle(&ns("Save"));
        alert.addButtonWithTitle(&ns("Cancel"));
        if alert.runModal() != NSAlertFirstButtonReturn {
            return;
        }

        let merge_method = match m_popup.indexOfSelectedItem() {
            1 => Some("squash".into()),
            2 => Some("merge".into()),
            3 => Some("rebase".into()),
            _ => None,
        };
        let new_remote = r_field.stringValue().to_string().trim().to_string();
        self.with_core(|c| {
            c.cfg.auto_fetch_minutes = af_options
                .get(af_popup.indexOfSelectedItem() as usize)
                .copied()
                .unwrap_or(5);
            c.cfg.refresh_seconds = rf_options
                .get(rf_popup.indexOfSelectedItem() as usize)
                .copied()
                .unwrap_or(5);
            c.cfg.auto_rebase = rebase_cb.state() != 0;
            c.cfg.submit.native_stack = native_cb.state() != 0;
            c.cfg.submit.stack_info = info_cb.state() != 0;
            c.cfg.submit.draft = draft_cb.state() != 0;
            c.cfg.merge_method = merge_method;
            if !new_remote.is_empty() && new_remote != c.cfg.remote {
                c.cfg.remote = new_remote.clone();
                c.cfg.submit.remote = new_remote;
                if let Ok(g) = crate::github::GitHub::for_remote(&c.jj, &c.cfg.remote) {
                    c.gh = Some(std::sync::Arc::new(g));
                }
            }
            c.last_fetch = std::time::Instant::now();
            c.last_refresh = std::time::Instant::now();
        });
        self.load_prs();
        self.set_status("Settings applied.", false);
    }

    // ---- Interdiff & read-only text -------------------------------------

    pub fn start_interdiff_options(&self, node: &super::super::model::GuiNode) {
        let (jj, remote, pr, tx) = self.with_core(|c| {
            let pr = super::super::model::pr_for(node, &c.prs).cloned();
            (c.jj.clone(), c.cfg.remote.clone(), pr, c.tx.clone())
        });
        let bookmarks = node.bookmarks.clone();
        let commit_id = node.commit_id.clone();
        let rev_key = node.id.clone();
        std::thread::spawn(move || {
            let mut items: Vec<InterdiffOption> = Vec::new();
            for b in &bookmarks {
                let rb = format!("{b}@{remote}");
                if jj.exists(&format!("\"{b}\"@{remote}")) {
                    items.push(InterdiffOption {
                        label: format!("Since last push ({rb})"),
                        from: format!("\"{b}\"@{remote}"),
                        to: commit_id.clone(),
                        title: format!("Interdiff {rb} → local"),
                    });
                }
            }
            if let Some(pr) = &pr {
                let mut seen = std::collections::HashSet::new();
                for r in &pr.reviews {
                    if r.oid != commit_id && seen.insert(r.oid.clone()) && jj.exists(&r.oid) {
                        let short: String = r.oid.chars().take(8).collect();
                        items.push(InterdiffOption {
                            label: format!(
                                "Since {}'s review ({short}, {})",
                                r.login,
                                r.state.to_lowercase()
                            ),
                            from: r.oid.clone(),
                            to: commit_id.clone(),
                            title: format!("Interdiff since {}'s review", r.login),
                        });
                    }
                }
            }
            if let Ok(preds) = jj.predecessors(&rev_key) {
                if let Some(p) = preds.first() {
                    items.push(InterdiffOption {
                        label: "Since previous local version (evolog)".into(),
                        from: p.clone(),
                        to: commit_id.clone(),
                        title: "Interdiff vs previous version".into(),
                    });
                }
            }
            let _ = tx.send(super::BgMsg::InterdiffOptions { items });
        });
    }

    pub fn show_interdiff_choices(&self, items: Vec<InterdiffOption>) {
        match items.len() {
            0 => {
                self.set_status(
                    "Nothing to compare: no earlier pushed, reviewed, or evolved version.",
                    false,
                );
            }
            1 => {
                self.run_interdiff_option(&items[0]);
            }
            _ => {
                let mtm = self.mtm();
                let alert = unsafe { NSAlert::init(NSAlert::alloc(mtm)) };
                alert.setMessageText(&ns("Compare against…"));
                alert.setInformativeText(&ns(
                    "Re-review only what changed since an earlier push, review, or local version.",
                ));
                let popup = unsafe {
                    NSPopUpButton::initWithFrame_pullsDown(
                        NSPopUpButton::alloc(mtm),
                        rect(0.0, 0.0, 460.0, 26.0),
                        false,
                    )
                };
                popup.addItemsWithTitles(&NSArray::from_retained_slice(
                    &items.iter().map(|i| ns(&i.label)).collect::<Vec<_>>(),
                ));
                alert.setAccessoryView(Some(&popup));
                alert.addButtonWithTitle(&ns("Compare"));
                alert.addButtonWithTitle(&ns("Cancel"));
                if alert.runModal() == NSAlertFirstButtonReturn {
                    let idx = popup.indexOfSelectedItem() as usize;
                    if let Some(item) = items.get(idx) {
                        self.run_interdiff_option(item);
                    }
                }
            }
        }
    }

    fn run_interdiff_option(&self, item: &InterdiffOption) {
        let (req, jj, from, to, title, tx) = self.with_core(|c| {
            c.next_req += 1;
            let req = c.next_req;
            c.open_window_diff_req = Some(req);
            (
                req,
                c.jj.clone(),
                item.from.clone(),
                item.to.clone(),
                item.title.clone(),
                c.tx.clone(),
            )
        });
        std::thread::spawn(move || {
            let result = jj
                .interdiff_text(&from, &to)
                .map(|t| {
                    if t.contains("diff --git") {
                        t
                    } else {
                        format!("{t}\n(no changes besides rebasing — nothing new to review)")
                    }
                })
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(super::BgMsg::DiffLoaded {
                req,
                title,
                open_window: true,
                result,
            });
        });
    }

    fn load_jj_text(&self, args: Vec<String>, title: String) {
        let (jj, tx) = self.with_core(|c| (c.jj.clone(), c.tx.clone()));
        std::thread::spawn(move || {
            let result = jj
                .run(&args)
                .map(|o| {
                    if o.stdout.trim().is_empty() {
                        o.summary()
                    } else {
                        o.stdout
                    }
                })
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(super::BgMsg::TextLoaded { title, result });
        });
    }

    // ---- Diff Window, Activity, Help ------------------------------------

    pub fn present_diff_window(&self, text: &str, title: &str) {
        let mtm = self.mtm();
        let exists = self.with_core(|c| c.diff_window.is_some());
        if !exists {
            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(mtm),
                    rect(0.0, 0.0, 1120.0, 760.0),
                    NSWindowStyleMask::Titled
                        | NSWindowStyleMask::Closable
                        | NSWindowStyleMask::Miniaturizable
                        | NSWindowStyleMask::Resizable,
                    NSBackingStoreType::Buffered,
                    false,
                )
            };
            unsafe { window.setReleasedWhenClosed(false) };
            window.setContentMinSize(sz(640.0, 420.0));
            let content = window.contentView().unwrap();
            let cw = content.bounds().size.width;
            let ch = content.bounds().size.height;

            let header = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, ch - 48.0, cw, 48.0));
            header.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewMinYMargin,
            );
            let title_label =
                make_label("Diff", system_font(13.0, 0.4), NSColor::labelColor(), false);
            title_label.setFrame(rect(14.0, 12.0, 340.0, 22.0));
            title_label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            header.addSubview(&title_label);

            let follow =
                make_checkbox("Follow selection", self.any_target(), cmd::DIFF_FOLLOW, mtm);
            follow.setFrame(rect(cw - 680.0, 12.0, 118.0, 22.0));
            follow.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewMinXMargin
                    | NSAutoresizingMaskOptions::ViewMinYMargin,
            );
            header.addSubview(&follow);

            let search = unsafe {
                objc2_app_kit::NSSearchField::initWithFrame(
                    objc2_app_kit::NSSearchField::alloc(mtm),
                    rect(cw - 552.0, 10.0, 210.0, 26.0),
                )
            };
            search.setPlaceholderString(Some(&ns("Find in diff")));
            search.setContinuous(true);
            search.setSendsSearchStringImmediately(true);
            unsafe {
                search.setTarget(Some(self.any_target()));
                search.setAction(Some(sel!(onCommand:)));
            }
            search.setTag(cmd::DIFF_SEARCH);
            search.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewMinXMargin
                    | NSAutoresizingMaskOptions::ViewMinYMargin,
            );
            header.addSubview(&search);

            let smaller = make_button(
                "A−",
                self.any_target(),
                sel!(onCommand:),
                cmd::DIFF_FONT_MINUS,
                mtm,
            );
            smaller.setFrame(rect(cw - 250.0, 9.0, 42.0, 28.0));
            smaller.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewMinXMargin
                    | NSAutoresizingMaskOptions::ViewMinYMargin,
            );
            header.addSubview(&smaller);
            let larger = make_button(
                "A+",
                self.any_target(),
                sel!(onCommand:),
                cmd::DIFF_FONT_PLUS,
                mtm,
            );
            larger.setFrame(rect(cw - 204.0, 9.0, 42.0, 28.0));
            larger.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewMinXMargin
                    | NSAutoresizingMaskOptions::ViewMinYMargin,
            );
            header.addSubview(&larger);
            let copy = make_button(
                "Copy",
                self.any_target(),
                sel!(onCommand:),
                cmd::DIFF_COPY,
                mtm,
            );
            copy.setFrame(rect(cw - 154.0, 9.0, 64.0, 28.0));
            copy.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewMinXMargin
                    | NSAutoresizingMaskOptions::ViewMinYMargin,
            );
            header.addSubview(&copy);
            content.addSubview(&header);

            let sep = separator(mtm);
            sep.setFrame(rect(0.0, ch - 48.0, cw, 1.0));
            sep.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewMinYMargin,
            );
            content.addSubview(&sep);

            let (scroll, text_view) = make_text_view(text, true, 11.5, false);
            scroll.setFrame(rect(0.0, 0.0, cw, ch - 48.0));
            scroll.setBorderType(NSBorderType::NoBorder);
            scroll.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            content.addSubview(&scroll);
            window.center();
            self.with_core(|c| {
                c.diff_window = Some(DiffWindowState {
                    window,
                    search,
                    title_label,
                    text_view,
                    follow_check: follow,
                    font_size: 11.5,
                });
            });
        }

        self.with_core(|c| {
            if let Some(d) = &c.diff_window {
                d.window.setTitle(&ns(title));
                d.title_label.setStringValue(&ns(title));
                apply_diff_text(&d.text_view, text, d.font_size);
                d.window.makeKeyAndOrderFront(None);
                d.window.orderFront(None);
            }
        });
        NSApplication::sharedApplication(mtm).activate();
    }

    pub fn show_log_window(&self) {
        let mtm = self.mtm();
        let exists = self.with_core(|c| c.log_window.is_some());
        if !exists {
            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(mtm),
                    rect(0.0, 0.0, 860.0, 560.0),
                    NSWindowStyleMask::Titled
                        | NSWindowStyleMask::Closable
                        | NSWindowStyleMask::Resizable,
                    NSBackingStoreType::Buffered,
                    false,
                )
            };
            unsafe { window.setReleasedWhenClosed(false) };
            window.setTitle(&ns("Operation Activity"));
            let content = window.contentView().unwrap();
            let (scroll, tv) = make_text_view("", true, 11.5, false);
            scroll.setFrame(content.bounds());
            scroll.setBorderType(NSBorderType::NoBorder);
            scroll.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            content.addSubview(&scroll);
            self.with_core(|c| c.log_window = Some((window, tv)));
        }
        self.update_log_window();
        if let Some((window, _)) = self.with_core(|c| c.log_window.clone()) {
            window.makeKeyAndOrderFront(None);
            window.orderFront(None);
        }
    }

    pub fn update_log_window(&self) {
        let data = self.with_core(|c| {
            c.log_window
                .as_ref()
                .filter(|(w, _)| w.isVisible())
                .map(|(_, tv)| (tv.clone(), c.activity.clone()))
        });
        if let Some((tv, lines)) = data {
            let text = lines.join("\n");
            let len = ns(&text).length();
            tv.setString(&ns(&text));
            tv.scrollRangeToVisible(objc2_foundation::NSRange::new(len, 0));
        }
    }

    pub fn show_shortcuts_window(&self) {
        let mtm = self.mtm();
        let exists = self.with_core(|c| c.shortcuts_window.is_some());
        if !exists {
            let entries: Vec<(&str, &str)> = vec![
                ("↑ / ↓  or  j / k", "Select previous / next commit"),
                ("Return", "Context action menu for selected commit"),
                ("Space", "Open full commit diff window"),
                ("Double-click", "Edit change (@ moves here, with preview)"),
                (
                    "Drag onto commit",
                    "Rebase or squash onto drop target (with preview)",
                ),
                ("e", "Edit change"),
                ("n", "New change on selected commit"),
                ("d", "Describe selected commit"),
                ("b", "Create or move bookmark"),
                ("r", "Rebase (interactive target preview)"),
                ("s", "Squash into parent"),
                ("a", "Abandon change (previewed)"),
                ("x", "Split by files"),
                ("o", "Open pull request on GitHub"),
                ("f", "Fetch from remote"),
                (
                    "⌘Z / ⇧⌘Z",
                    "Undo / redo jj operation (text undo inside fields)",
                ),
                ("⌘F", "Focus commit filter field"),
                ("⌘R", "Reload smartlog and PR status"),
                ("⌘,", "Settings…"),
                ("⌥⌘I", "Toggle inspector"),
                ("⌃⌘S", "Toggle sidebar"),
                ("⌘⇧?", "Keyboard shortcuts"),
            ];
            let height = entries.len() as f64 * 28.0 + 36.0;
            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(mtm),
                    rect(0.0, 0.0, 580.0, height),
                    NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                    NSBackingStoreType::Buffered,
                    false,
                )
            };
            unsafe { window.setReleasedWhenClosed(false) };
            window.setTitle(&ns("Keyboard Shortcuts"));
            let col = ColumnView::new(mtm);
            col.setFrame(rect(0.0, 0.0, 580.0, height));
            for (key, desc) in entries {
                let row = RowView::new(mtm);
                row.add(
                    &make_label(key, mono_font(11.5, 0.4), NSColor::labelColor(), false),
                    1.25,
                );
                row.add(
                    &make_label(desc, system_font(12.0, 0.0), NSColor::labelColor(), false),
                    2.6,
                );
                col.add(&row, 22.0);
            }
            col.relayout();
            window.contentView().unwrap().addSubview(&col);
            self.with_core(|c| c.shortcuts_window = Some(window));
        }
        if let Some(w) = self.with_core(|c| c.shortcuts_window.clone()) {
            w.makeKeyAndOrderFront(None);
        }
    }
}

fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./@:=+,()".contains(c))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn open_in_terminal(jj_args: &[String], repo_root: &str) {
    let command = format!(
        "jj {}",
        jj_args
            .iter()
            .map(|a| shell_quote(a))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let full = format!(
        "cd {} && {command}; echo; echo 'Press Return to close…'; read",
        shell_quote(repo_root)
    );
    let dir =
        std::env::temp_dir().join(format!("jj-helper-terminal-{}.command", std::process::id()));
    if std::fs::write(&dir, format!("#!/bin/zsh\n{full}\n")).is_ok() {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755));
        let _ = ProcessCommand::new("/usr/bin/open")
            .args(["-a", "Terminal"])
            .arg(&dir)
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_codes_build_previewable_rebase_and_squash() {
        let d =
            crate::dag::tests::graph(&[("@c", &["b"]), ("b", &["T"]), ("x", &["T"]), ("T", &[])]);
        let cases = [
            "s-onto", "r-onto", "b-onto", "r-after", "r-before", "squash",
        ];
        for code in cases {
            let op = drop_op(code, "b", "x").expect("known drop action");
            assert!(op.preview(&d, true).is_ok(), "drop {code} should preview");
        }
        assert!(drop_op("unknown", "b", "x").is_none());
    }

    #[test]
    fn preview_target_updates_and_guards_squash_and_revert() {
        let squash = Op::Squash {
            from: "a".into(),
            into: "b".into(),
        };
        assert_eq!(
            op_target_id(&op_with_target(&squash, "z")),
            Some("z".into())
        );
        let revert = Op::Revert {
            rev: "a".into(),
            onto: "b".into(),
        };
        match op_with_target(&revert, "z") {
            Op::Revert { onto, .. } => assert_eq!(onto, "z"),
            other => panic!("unexpected {other:?}"),
        }
    }
}
