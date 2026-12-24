use std::collections::HashMap;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{msg_send, sel, MainThreadOnly};
use objc2_app_kit::{
    NSButton, NSColor, NSImage, NSImageView, NSTableCellView, NSTableColumn, NSTableView,
    NSTextAlignment, NSTextView, NSView,
};
use objc2_foundation::{NSInteger, NSNotification, NSPoint};

use crate::dag::Dag;
use crate::github::PrState;
use crate::jj::shell_join;
use crate::ops::Op;
use crate::stack;

use super::diff::apply_diff_text;
use super::setup::{make_table_scroll, table_col};
use super::widgets::{make_button, make_label, mono_font, ns, rect, system_font, RowView};
use super::{cmd, ActiveJob, BgMsg, FileEntry, SidebarRow};

impl super::Controller {
    fn is_sidebar_table(&self, table: &NSTableView) -> bool {
        self.with_core(|c| {
            c.sidebar_table
                .as_ref()
                .map(|s| std::ptr::eq(s.as_ref(), table))
                .unwrap_or(false)
        })
    }

    fn is_files_table(&self, table: &NSTableView) -> bool {
        self.with_core(|c| {
            c.files_table
                .as_ref()
                .map(|s| std::ptr::eq(s.as_ref(), table))
                .unwrap_or(false)
        })
    }

    pub fn table_row_count(&self, table: &NSTableView) -> NSInteger {
        if self.is_sidebar_table(table) {
            return self.with_core(|c| c.sidebar_rows.len() as NSInteger);
        }
        self.with_core(|c| c.files.len() as NSInteger)
    }

    pub fn table_cell_view(
        &self,
        table: &NSTableView,
        col: Option<&NSTableColumn>,
        row: NSInteger,
    ) -> Option<Retained<NSView>> {
        if row < 0 {
            return None;
        }
        let row = row as usize;
        let col_id = col.map(|c| c.identifier().to_string()).unwrap_or_default();
        let col_w = col.map(|c| c.width()).unwrap_or(200.0);

        if self.is_sidebar_table(table) {
            let entry = self.with_core(|c| {
                c.sidebar_rows.get(row).map(|r| match r {
                    SidebarRow::Header(h) => (true, h.clone(), String::new(), String::new(), None),
                    SidebarRow::Item {
                        id: _,
                        title,
                        icon,
                        detail,
                        revset,
                    } => (
                        false,
                        title.clone(),
                        icon.clone(),
                        detail.clone(),
                        revset.clone(),
                    ),
                })
            })?;
            if entry.0 {
                if col_id == "meta" {
                    let empty =
                        make_label("", system_font(10.5, 0.0), NSColor::clearColor(), false);
                    empty.setFrame(rect(0.0, 0.0, col_w, 26.0));
                    return Some(super::widgets::upcast_retain(&empty));
                }
                let l = make_label(
                    &entry.1.to_uppercase(),
                    system_font(10.5, 0.4),
                    NSColor::secondaryLabelColor(),
                    false,
                );
                l.setFrame(rect(8.0, 5.0, col_w - 12.0, 18.0));
                return Some(super::widgets::upcast_retain(&l));
            }
            if col_id == "meta" {
                let l = make_label(
                    &entry.3,
                    system_font(10.5, 0.0),
                    NSColor::secondaryLabelColor(),
                    false,
                );
                l.setAlignment(NSTextAlignment::Right);
                l.setFrame(rect(0.0, 4.0, col_w - 8.0, 18.0));
                return Some(super::widgets::upcast_retain(&l));
            }
            let mtm = self.mtm();
            let cell = unsafe {
                NSTableCellView::initWithFrame(
                    NSTableCellView::alloc(mtm),
                    rect(0.0, 0.0, col_w, 26.0),
                )
            };
            let iv = unsafe {
                NSImageView::initWithFrame(NSImageView::alloc(mtm), rect(6.0, 5.0, 16.0, 16.0))
            };
            if let Some(img) =
                NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(&entry.2), None)
            {
                img.setTemplate(true);
                iv.setImage(Some(&img));
            }
            let tf = make_label(
                &entry.1,
                system_font(13.0, 0.0),
                NSColor::labelColor(),
                false,
            );
            tf.setFrame(rect(28.0, 3.0, (col_w - 34.0).max(40.0), 20.0));
            cell.addSubview(&iv);
            cell.addSubview(&tf);
            unsafe {
                cell.setImageView(Some(&iv));
                cell.setTextField(Some(&tf));
            }
            return Some(super::widgets::upcast_retain(&cell));
        }

        // Files table: column 0 status, column 1 path.
        let f = self.with_core(|c| c.files.get(row).cloned())?;
        if col_id == "status" {
            let color = match f.status.chars().next().unwrap_or(' ') {
                'A' => NSColor::systemGreenColor(),
                'D' => NSColor::systemRedColor(),
                'M' => NSColor::systemOrangeColor(),
                _ => NSColor::systemBlueColor(),
            };
            let l = make_label(&f.status, mono_font(11.5, 0.4), color, false);
            l.setFrame(rect(4.0, 2.0, col_w - 6.0, 20.0));
            Some(super::widgets::upcast_retain(&l))
        } else {
            let l = make_label(&f.path, mono_font(11.5, 0.0), NSColor::labelColor(), false);
            l.setFrame(rect(4.0, 2.0, col_w - 8.0, 20.0));
            Some(super::widgets::upcast_retain(&l))
        }
    }

    pub fn table_should_select(&self, table: &NSTableView, row: NSInteger) -> bool {
        if self.is_sidebar_table(table) {
            return self.with_core(|c| {
                matches!(
                    c.sidebar_rows.get(row as usize),
                    Some(SidebarRow::Item { .. })
                )
            });
        }
        true
    }

    pub fn on_table_selection(&self, note: &NSNotification) {
        if self.with_core(|c| c.suppress_table_callbacks) {
            return;
        }
        let Some(obj) = note.object() else { return };
        let Some(tv) = obj.downcast_ref::<NSTableView>() else {
            return;
        };
        if self.is_sidebar_table(tv) {
            let selected = tv.selectedRow();
            if selected < 0 {
                return;
            }
            let chosen = self.with_core(|c| match c.sidebar_rows.get(selected as usize) {
                Some(SidebarRow::Item {
                    id, revset, title, ..
                }) => Some((id.clone(), revset.clone(), title.clone())),
                _ => None,
            });
            let Some((id, revset, _title)) = chosen else {
                return;
            };
            if id == "custom" {
                self.prompt_revset();
                return;
            }
            if let Some(rs) = revset {
                let changed = self.with_core(|c| {
                    if c.selected_sidebar == id && c.revset == rs {
                        return false;
                    }
                    c.selected_sidebar = id;
                    if c.revset == rs {
                        return false;
                    }
                    c.revset = rs;
                    true
                });
                if changed {
                    self.start_load_graph("revset");
                }
            }
        } else if self.is_files_table(tv) {
            let row = tv.selectedRow();
            let file = self.with_core(|c| {
                if row >= 0 {
                    c.files.get(row as usize).cloned()
                } else {
                    None
                }
            });
            if let Some(f) = file {
                self.select_file(f.path, false);
            }
        }
    }

    pub fn open_double_clicked_file(&self) {
        let info = self.with_core(|c| {
            let table = c.files_table.as_ref()?;
            let row = if table.clickedRow() >= 0 {
                table.clickedRow()
            } else {
                table.selectedRow()
            };
            if row < 0 {
                return None;
            }
            if row == 0 {
                let node = current_node(c)?;
                Some((
                    node.commit_id.clone(),
                    String::new(),
                    format!("Diff {}", node.short_change),
                ))
            } else {
                let f = c.files.get(row as usize)?;
                let node = current_node(c)?;
                Some((node.commit_id.clone(), f.path.clone(), f.path.clone()))
            }
        });
        if let Some((rev, path, title)) = info {
            self.request_diff(&rev, &path, &title, true);
        }
    }

    pub fn select_node(&self, id: &str, scroll: bool, reset_diff: bool) {
        if !scroll && self.with_core(|c| c.selected_id.as_deref() == Some(id)) {
            return;
        }
        let exists = self.with_core(|c| {
            if !c
                .main_canvas
                .borrow()
                .graph
                .nodes
                .iter()
                .any(|n| n.id == id)
            {
                return false;
            }
            c.selected_id = Some(id.to_string());
            let mut mc = c.main_canvas.borrow_mut();
            mc.selected = Some(id.to_string());
            drop(mc);
            if let Some(gv) = &c.graph_view {
                gv.setNeedsDisplay(true);
            }
            true
        });
        if !exists {
            return;
        }
        if scroll {
            self.scroll_to_selected();
        }
        self.refresh_details(reset_diff);
    }

    pub fn scroll_to_selected(&self) {
        let origin_y = self.with_core(|c| {
            let id = c.selected_id.as_ref()?;
            let mc = c.main_canvas.borrow();
            let n = mc.graph.node(id)?;
            Some((
                c.graph_scroll.as_ref()?.contentView().bounds().origin.y,
                8.0 + n.row as f64 * 46.0,
            ))
        });
        if let Some((_, y)) = origin_y {
            let clip = self.with_core(|c| c.graph_scroll.as_ref().map(|s| s.contentView()));
            if let Some(clip) = clip {
                let x = clip.bounds().origin.x;
                let _: () = unsafe {
                    msg_send![&*clip, scrollToPoint: NSPoint::new(x, (y - 120.0).max(0.0))]
                };
            }
        }
    }

    pub fn refresh_details(&self, reset_diff: bool) {
        let node = self.with_core(|c| current_node(c));
        let Some(node) = node else {
            self.rebuild_details();
            return;
        };
        if reset_diff {
            self.with_core(|c| c.diff_path.clear());
        }
        let path = self.with_core(|c| c.diff_path.clone());
        self.request_files(&node);
        let rev = node.commit_id.clone();
        let title = if path.is_empty() {
            format!("Diff {}", node.short_change)
        } else {
            path.clone()
        };
        self.request_diff(&rev, &path, &title, false);
        let follow_window = self.with_core(|c| {
            c.diff_window
                .as_ref()
                .map(|d| d.window.isVisible() && d.follow_check.state() != 0)
                .unwrap_or(false)
        });
        if reset_diff && follow_window {
            self.request_diff(&rev, "", &format!("Diff {}", node.short_change), true);
        }
        self.rebuild_details();
    }

    pub fn request_files(&self, node: &crate::gui::model::GuiNode) {
        let (req, jj, commit_id, tx) = self.with_core(|c| {
            c.next_req += 1;
            let req = c.next_req;
            c.files_req = req;
            (req, c.jj.clone(), node.commit_id.clone(), c.tx.clone())
        });
        std::thread::spawn(move || {
            let result = jj
                .run(&[
                    "diff",
                    "--ignore-working-copy",
                    "--summary",
                    "-r",
                    &commit_id,
                ])
                .map(|o| {
                    o.stdout
                        .lines()
                        .filter_map(|l| {
                            let (status, path) = l.split_once(' ')?;
                            Some(FileEntry {
                                status: status.to_string(),
                                path: path.to_string(),
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(BgMsg::FilesLoaded {
                req,
                commit_id,
                result,
            });
        });
    }

    pub fn request_diff(&self, rev: &str, path: &str, title: &str, open_window: bool) {
        let (req, jj, rev_owned, path_owned, title_owned, tx) = self.with_core(|c| {
            c.next_req += 1;
            let req = c.next_req;
            if open_window {
                c.open_window_diff_req = Some(req);
            } else {
                c.diff_req = req;
                c.current_diff_title = title.to_string();
                c.diff_path = path.to_string();
            }
            (
                req,
                c.jj.clone(),
                rev.to_string(),
                path.to_string(),
                title.to_string(),
                c.tx.clone(),
            )
        });
        std::thread::spawn(move || {
            let result = if path_owned.is_empty() {
                jj.diff_text(&rev_owned)
            } else {
                jj.file_diff_text(&rev_owned, &path_owned)
            }
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(BgMsg::DiffLoaded {
                req,
                title: title_owned,
                open_window,
                result,
            });
        });
    }

    pub fn select_file(&self, path: String, open_window: bool) {
        let node = self.with_core(|c| current_node(c));
        if let Some(node) = node {
            self.with_core(|c| c.diff_path = path.clone());
            self.rebuild_diff_popup_selection();
            if !open_window {
                self.switch_inspector_tab(1);
            }
            self.request_diff(&node.commit_id, &path, &path, open_window);
        }
    }

    pub fn switch_inspector_tab(&self, index: isize) {
        self.with_core(|c| {
            if let Some(seg) = &c.inspector_segment {
                seg.setSelectedSegment(index);
            }
        });
        self.layout_inspector_container();
    }

    pub fn layout_inspector_container(&self) {
        self.with_core(|c| {
            let (Some(container), Some(seg), Some(details), Some(diff)) = (
                &c.inspector_container,
                &c.inspector_segment,
                &c.details_scroll,
                &c.diff_container,
            ) else {
                return;
            };
            let w = container.bounds().size.width;
            let h = container.bounds().size.height;
            seg.setFrame(rect(12.0, h - 34.0, (w - 24.0).max(80.0), 24.0));
            let panel_frame = rect(0.0, 0.0, w, (h - 42.0).max(50.0));
            details.setFrame(panel_frame);
            diff.setFrame(panel_frame);
            let show_diff = seg.selectedSegment() == 1;
            details.setHidden(show_diff);
            diff.setHidden(!show_diff);
            if let Some(col) = &c.details_col {
                col.relayout();
            }
        });
    }

    pub fn rebuild_sidebar_rows(&self) {
        self.with_core(|c| {
            let mut rows = vec![
                SidebarRow::Header("Views".into()),
                SidebarRow::Item {
                    id: "smartlog".into(),
                    title: "Smartlog".into(),
                    icon: "arrow.triangle.branch".into(),
                    detail: String::new(),
                    revset: Some(c.initial_revset.clone()),
                },
                SidebarRow::Item {
                    id: "wc".into(),
                    title: "Working Copy".into(),
                    icon: "circle.fill".into(),
                    detail: "@".into(),
                    revset: Some("present(@) | ancestors(@, 15)".into()),
                },
                SidebarRow::Item {
                    id: "stack".into(),
                    title: "Stack Above Trunk".into(),
                    icon: "arrow.up.to.line".into(),
                    detail: String::new(),
                    revset: Some("trunk()..@".into()),
                },
                SidebarRow::Item {
                    id: "mutable".into(),
                    title: "Mutable".into(),
                    icon: "pencil".into(),
                    detail: String::new(),
                    revset: Some("mutable()".into()),
                },
                SidebarRow::Item {
                    id: "bookmarks".into(),
                    title: "All Bookmarks".into(),
                    icon: "bookmark".into(),
                    detail: String::new(),
                    revset: Some("bookmarks() | trunk()".into()),
                },
                SidebarRow::Item {
                    id: "custom".into(),
                    title: "Custom Revset…".into(),
                    icon: "ellipsis.circle".into(),
                    detail: String::new(),
                    revset: None,
                },
            ];
            let mut branches: Vec<String> = c
                .dag
                .nodes
                .values()
                .flat_map(|n| n.commit.bookmarks.iter().cloned())
                .collect();
            branches.sort();
            branches.dedup();
            if !branches.is_empty() {
                rows.push(SidebarRow::Header("Bookmarks".into()));
            }
            for b in branches {
                let detail = c
                    .prs
                    .get(&b)
                    .map(|p| format!("#{}", p.number))
                    .unwrap_or_default();
                let escaped = b.replace('\\', "\\\\").replace('"', "\\\"");
                rows.push(SidebarRow::Item {
                    id: format!("bookmark:{b}"),
                    title: b.clone(),
                    icon: "bookmark".into(),
                    detail,
                    revset: Some(format!("bookmarks(\"{escaped}\")")),
                });
            }
            c.sidebar_rows = rows;
        });
        let idx = self.with_core(|c| {
            c.sidebar_rows.iter().position(|r| match r {
                SidebarRow::Item { id, .. } => id == &c.selected_sidebar,
                _ => false,
            })
        });
        if let Some(table) = self.with_core(|c| c.sidebar_table.clone()) {
            self.with_core(|c| c.suppress_table_callbacks = true);
            table.reloadData();
            if let Some(idx) = idx {
                table.selectRowIndexes_byExtendingSelection(&index_set(idx), false);
            }
            self.with_core(|c| c.suppress_table_callbacks = false);
        }
    }

    pub fn start_load_graph(&self, reason: &str) {
        let job = self.with_core(|c| {
            if c.graph_loading && reason == "auto" {
                return None;
            }
            c.graph_gen += 1;
            let gen = c.graph_gen;
            c.graph_loading = true;
            c.last_refresh = Instant::now();
            if reason != "auto" {
                c.status_msg = "Loading smartlog…".into();
            }
            Some((
                gen,
                reason.to_string(),
                c.jj.clone(),
                c.revset.clone(),
                c.tx.clone(),
            ))
        });
        let Some((gen, reason, jj, revset, tx)) = job else {
            return;
        };
        std::thread::spawn(move || {
            let result = jj
                .load_graph(&revset)
                .map_err(|e| format!("{e:#}"))
                .and_then(|repo| {
                    let dag = Dag::from_repo(&repo);
                    let trunk = jj.trunk_branch();
                    let root_path = jj.workspace_root().map_err(|e| format!("{e:#}"))?;
                    let root = root_path.to_string_lossy().into_owned();
                    let root_name = root_path
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    Ok((dag, trunk, root, root_name))
                });
            let _ = tx.send(BgMsg::GraphLoaded {
                gen,
                reason,
                result,
            });
        });
    }

    pub fn load_prs(&self) {
        let job = self.with_core(|c| {
            if c.pr_loading {
                return None;
            }
            let gh = c.gh.clone()?;
            let mut branches: Vec<String> = c
                .dag
                .nodes
                .values()
                .filter(|n| !n.commit.trunk)
                .flat_map(|n| n.commit.bookmarks.iter().cloned())
                .filter(|b| *b != c.trunk_branch)
                .collect();
            branches.sort();
            branches.dedup();
            c.pr_gen += 1;
            let gen = c.pr_gen;
            c.pr_loading = true;
            Some((gen, gh, branches, c.tx.clone()))
        });
        let Some((gen, gh, branches, tx)) = job else {
            return;
        };
        if branches.is_empty() {
            self.with_core(|c| {
                c.pr_loading = false;
                c.prs.clear();
                c.main_canvas.borrow_mut().prs.clear();
            });
            self.refresh_display_views();
            return;
        }
        std::thread::spawn(move || {
            let result = gh.prs_for_branches(&branches).map_err(|e| format!("{e:#}"));
            let _ = tx.send(BgMsg::PrsLoaded { gen, result });
        });
    }

    pub fn tick_core(&self) {
        let mut msgs = Vec::new();
        self.with_core(|c| {
            while let Ok(m) = c.rx.try_recv() {
                msgs.push(m);
                if msgs.len() > 500 {
                    break;
                }
            }
        });
        for m in msgs {
            self.handle_bg(m);
        }

        let canvas_events = self.with_core(|c| {
            let mut q = c.events.borrow_mut();
            q.drain(..).collect::<Vec<_>>()
        });
        for (id, ev) in canvas_events {
            self.handle_canvas_event(id, ev);
        }

        // Column divider initial placement.
        self.with_core(|c| {
            if !c.columns_initialized {
                if let Some(split) = &c.split {
                    let w = split.bounds().size.width;
                    if w > 900.0 {
                        split.setPosition_ofDividerAtIndex(225.0, 0);
                        split.setPosition_ofDividerAtIndex(w - 365.0, 1);
                        c.columns_initialized = true;
                    }
                }
            }
            if let Some(gv) = &c.graph_view {
                gv.fit_size();
            }
            if let Some(col) = &c.details_col {
                col.relayout();
            }
        });
        self.layout_inspector_container();

        // Auto-fetch and auto-refresh.
        let (do_fetch, do_refresh) = self.with_core(|c| {
            let fg_busy = c.jobs.values().any(|j| !j.background);
            if fg_busy || c.graph_loading {
                return (false, false);
            }
            let fetch = c.cfg.auto_fetch_minutes > 0
                && c.last_fetch.elapsed() >= Duration::from_secs(c.cfg.auto_fetch_minutes * 60);
            let refresh = !fetch
                && c.cfg.refresh_seconds > 0
                && c.last_refresh.elapsed() >= Duration::from_secs(c.cfg.refresh_seconds);
            (fetch, refresh)
        });
        if do_fetch {
            self.start_fetch(true);
        } else if do_refresh {
            self.start_load_graph("auto");
        }

        self.update_status_bar();
        self.tick_selftest();
    }

    fn update_status_bar(&self) {
        self.with_core(|c| {
            let fg = c
                .jobs
                .values()
                .find(|j| !j.background)
                .map(|j| j.title.clone());
            let busy = fg.is_some() || c.graph_loading;
            if let Some(spinner) = &c.spinner {
                if busy {
                    spinner.setHidden(false);
                    unsafe { spinner.startAnimation(None) };
                } else {
                    spinner.setHidden(true);
                    unsafe { spinner.stopAnimation(None) };
                }
            }
            if let Some(label) = &c.status_label {
                let text = if let Some(t) = fg {
                    c.activity
                        .iter()
                        .rev()
                        .find(|l| !l.starts_with('▶') && !l.starts_with('✓'))
                        .cloned()
                        .map(|line| format!("{t}: {line}"))
                        .unwrap_or(t)
                } else {
                    c.status_msg.clone()
                };
                label.setStringValue(&ns(&text));
                let col = if c.status_bad {
                    NSColor::systemRedColor()
                } else {
                    NSColor::secondaryLabelColor()
                };
                label.setTextColor(Some(&col));
            }
            if let Some(right) = &c.right_status_label {
                let mc = c.main_canvas.borrow();
                let total = mc.graph.nodes.len();
                let matches = mc
                    .matching
                    .as_ref()
                    .map(|m| format!(" · {} matches", m.len()))
                    .unwrap_or_default();
                drop(mc);
                let gh = if c.gh.is_some() {
                    format!(" · {} PRs", c.prs.len())
                } else {
                    " · no GitHub".into()
                };
                right.setStringValue(&ns(&format!("{total} changes{matches}{gh}")));
            }
        });
    }

    pub fn handle_bg(&self, msg: BgMsg) {
        match msg {
            BgMsg::GraphLoaded {
                gen,
                reason,
                result,
                ..
            } => {
                let latest = self.with_core(|c| gen == c.graph_gen);
                if !latest {
                    return;
                }
                self.with_core(|c| c.graph_loading = false);
                match result {
                    Ok((dag, trunk, root, root_name)) => {
                        let model = crate::gui::model::GraphModel::from_dag(&dag);
                        let saved_scroll = self.with_core(|c| {
                            if reason == "auto" {
                                c.graph_scroll
                                    .as_ref()
                                    .map(|s| s.contentView().bounds().origin)
                            } else {
                                None
                            }
                        });
                        let new_sel = self.with_core(|c| {
                            let model_ids: HashMap<String, String> = model
                                .nodes
                                .iter()
                                .map(|n| (n.id.clone(), n.change_id.clone()))
                                .collect();
                            let old_id = c.selected_id.clone();
                            let old_change = old_id.as_ref().and_then(|id| {
                                c.main_canvas
                                    .borrow()
                                    .graph
                                    .node(id)
                                    .map(|n| n.change_id.clone())
                            });
                            let chosen = old_id
                                .filter(|id| model_ids.contains_key(id))
                                .or_else(|| {
                                    old_change.and_then(|ch| {
                                        model
                                            .nodes
                                            .iter()
                                            .find(|n| n.change_id == ch)
                                            .map(|n| n.id.clone())
                                    })
                                })
                                .or_else(|| {
                                    if !c.initial_loaded {
                                        model
                                            .wc_id()
                                            .or_else(|| model.nodes.first().map(|n| n.id.clone()))
                                    } else {
                                        model.nodes.first().map(|n| n.id.clone())
                                    }
                                });
                            c.dag = dag;
                            c.trunk_branch = trunk.clone();
                            c.root = root.clone();
                            c.root_name = root_name.clone();
                            c.selected_id = chosen.clone();
                            c.initial_loaded = true;
                            c.status_bad = false;
                            c.status_msg = format!("Loaded {} changes", model.nodes.len());
                            {
                                let mut mc = c.main_canvas.borrow_mut();
                                mc.graph = model.clone();
                                mc.selected = chosen.clone();
                            }
                            chosen
                        });
                        if let Some(w) = self.with_core(|c| c.window.clone()) {
                            w.setSubtitle(&ns(&root_name));
                            w.setTitle(&ns(&format!("JJ Helper — {root_name}")));
                        }
                        self.rebuild_sidebar_rows();
                        self.refresh_display_views();
                        self.scroll_to_selected();
                        if let Some(origin) = saved_scroll {
                            if let Some(scroll) = self.with_core(|c| c.graph_scroll.clone()) {
                                let clip = scroll.contentView();
                                let _: () = unsafe { msg_send![&*clip, scrollToPoint: origin] };
                            }
                        }
                        if let Some(id) = new_sel {
                            if reason != "auto" || self.selected_files_missing(&id) {
                                self.refresh_details(reason == "initial");
                            }
                        } else {
                            self.rebuild_details();
                        }
                        self.load_prs();
                    }
                    Err(e) => {
                        self.with_core(|c| {
                            c.status_msg = format!("Load failed: {}", e.lines().next().unwrap_or("error"));
                            c.status_bad = true;
                            if c.main_canvas.borrow().graph.nodes.is_empty() {
                                c.main_canvas.borrow_mut().empty_message = "Could not load a jj repository — choose one with File › Open Repository…".into();
                            }
                        });
                        if reason == "initial" {
                            self.show_alert_simple("Could not load repository", &e);
                        }
                    }
                }
            }
            BgMsg::PrsLoaded { gen, result } => {
                if !self.with_core(|c| gen == c.pr_gen) {
                    return;
                }
                self.with_core(|c| c.pr_loading = false);
                match result {
                    Ok(prs) => {
                        self.with_core(|c| {
                            c.prs = prs;
                            c.main_canvas.borrow_mut().prs = c.prs.clone();
                        });
                        self.rebuild_sidebar_rows();
                        self.refresh_display_views();
                        if !self.details_dirty() {
                            self.rebuild_details();
                        }
                    }
                    Err(e) => {
                        self.with_core(|c| {
                            c.status_msg = format!(
                                "GitHub status: {}",
                                e.lines().next().unwrap_or("unavailable")
                            );
                        });
                    }
                }
            }
            BgMsg::FilesLoaded {
                req,
                commit_id,
                result,
            } => {
                if !self.with_core(|c| req == c.files_req) {
                    return;
                }
                let files = match result {
                    Ok(f) => f,
                    Err(e) => {
                        self.with_core(|c| c.status_msg = format!("File list: {e}"));
                        Vec::new()
                    }
                };
                let do_split = self.with_core(|c| {
                    c.files = files;
                    c.files_for = commit_id.clone();
                    if let Some(node_id) = &c.pending_split_node {
                        let matches = c.selected_id.as_deref() == Some(node_id.as_str());
                        if matches {
                            c.pending_split_node = None;
                        }
                        matches
                    } else {
                        false
                    }
                });
                if let Some(table) = self.with_core(|c| c.files_table.clone()) {
                    table.reloadData();
                }
                self.rebuild_diff_popup_items();
                if !self.details_dirty() {
                    self.rebuild_details();
                }
                if do_split {
                    self.open_split_sheet_now();
                }
            }
            BgMsg::DiffLoaded {
                req,
                title,
                open_window,
                result,
                ..
            } => {
                let (inline, window) = self.with_core(|c| {
                    let inline = !open_window && req == c.diff_req;
                    let window = open_window && Some(req) == c.open_window_diff_req;
                    (inline, window)
                });
                let text = match result {
                    Ok(t) => t,
                    Err(e) => format!("Could not load diff:\n\n{e}"),
                };
                if inline {
                    self.with_core(|c| {
                        c.current_diff_text = text.clone();
                        c.current_diff_title = title.clone();
                        if let Some(tv) = &c.diff_text {
                            apply_diff_text(tv, &text, 11.5);
                        }
                    });
                }
                if window {
                    self.with_core(|c| {
                        c.open_window_diff_req = None;
                    });
                    self.present_diff_window(&text, &title);
                }
            }
            BgMsg::SubmitPlanned { req, result } => {
                self.handle_submit_planned(req, result);
            }
            BgMsg::TextLoaded { title, result } => {
                let text = match result {
                    Ok(t) => t,
                    Err(e) => e.to_string(),
                };
                self.present_diff_window(&text, &title);
            }
            BgMsg::InterdiffOptions { items } => {
                self.show_interdiff_choices(items);
            }
            BgMsg::JobLog { id, line } => {
                self.with_core(|c| {
                    if let Some(job) = c.jobs.get_mut(&id) {
                        job.log.push(line.clone());
                    }
                    c.activity.push(line);
                    if c.activity.len() > 3000 {
                        let excess = c.activity.len() - 3000;
                        c.activity.drain(0..excess);
                    }
                });
                self.update_log_window();
            }
            BgMsg::JobDone { id, result } => {
                let job = self.with_core(|c| c.jobs.remove(&id));
                let (title, background, log) = job
                    .map(|j| (j.title, j.background, j.log))
                    .unwrap_or(("command".into(), false, vec![]));
                match &result {
                    Ok(summary) => {
                        let first = summary
                            .lines()
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or("done");
                        self.with_core(|c| {
                            c.status_msg = format!("✓ {title}: {first}");
                            c.status_bad = false;
                            c.activity.push(format!("✓ {title}: {first}"));
                        });
                    }
                    Err(e) => {
                        let first = e.lines().next().unwrap_or("failed");
                        self.with_core(|c| {
                            c.status_msg = format!("✗ {title}: {first}");
                            c.status_bad = true;
                            c.activity.push(format!("✗ {title}: {e}"));
                        });
                        if !background {
                            let mut full = log.join("\n");
                            if !full.is_empty() {
                                full.push_str("\n\n");
                            }
                            full.push_str(e);
                            self.show_alert_with_log(&format!("{title} failed"), e, &full);
                        }
                    }
                }
                self.update_log_window();
                self.with_core(|c| {
                    c.graph_loading = false;
                });
                self.start_load_graph(if result.is_ok() {
                    "afterJob"
                } else {
                    "jobFailed"
                });
            }
        }
    }

    fn selected_files_missing(&self, node_id: &str) -> bool {
        self.with_core(|c| {
            current_node(c)
                .map(|n| n.id != node_id || c.files_for != n.commit_id)
                .unwrap_or(false)
        })
    }

    pub fn refresh_display_views(&self) {
        self.with_core(|c| {
            if let Some(gv) = &c.graph_view {
                gv.setNeedsDisplay(true);
            }
            if let Some(rv) = &c.revset_label {
                rv.setStringValue(&ns(&c.revset));
            }
        });
    }

    pub fn spawn_job<F>(&self, title: &str, background: bool, f: F)
    where
        F: FnOnce(&mut dyn FnMut(String)) -> anyhow::Result<String> + Send + 'static,
    {
        let (id, tx) = self.with_core(|c| {
            let id = c.next_job;
            c.next_job += 1;
            c.jobs.insert(
                id,
                ActiveJob {
                    title: title.to_string(),
                    background,
                    log: vec![],
                },
            );
            c.activity.push(format!("▶ {title}"));
            (id, c.tx.clone())
        });
        std::thread::spawn(move || {
            let log_tx = tx.clone();
            let mut log = move |line: String| {
                let _ = log_tx.send(BgMsg::JobLog { id, line });
            };
            let result = f(&mut log).map_err(|e| format!("{e:#}"));
            let _ = tx.send(BgMsg::JobDone { id, result });
        });
    }

    pub fn start_fetch(&self, background: bool) {
        let (jj, remote, rebase) = self.with_core(|c| {
            c.last_fetch = Instant::now();
            (c.jj.clone(), c.cfg.remote.clone(), c.cfg.auto_rebase)
        });
        self.spawn_job(
            if background { "auto-fetch" } else { "fetch" },
            background,
            move |log| stack::fetch_and_rebase(&jj, &remote, rebase, log),
        );
    }

    pub fn run_op_now(&self, op: Op) {
        if self.is_foreground_busy() {
            self.set_status("Wait for the current command to finish.", true);
            return;
        }
        let (dag, jj) = self.with_core(|c| (c.dag.clone(), c.jj.clone()));
        let cmds = op.commands(&dag);
        let title = op.title(&dag);
        self.spawn_job(&title, false, move |log| {
            let mut last = String::new();
            for cmd in cmds {
                log(format!("$ jj {}", shell_join(&cmd)));
                let out = jj.run(&cmd)?;
                last = out.summary();
                for l in last.lines() {
                    log(l.to_string());
                }
            }
            if last.trim().is_empty() {
                last = "done".into();
            }
            Ok(last)
        });
    }

    pub fn is_foreground_busy(&self) -> bool {
        self.with_core(|c| c.jobs.values().any(|j| !j.background))
    }

    pub fn set_status(&self, msg: &str, bad: bool) {
        self.with_core(|c| {
            c.status_msg = msg.to_string();
            c.status_bad = bad;
        });
        self.update_status_bar();
    }

    // ---- Table delegate helpers -----------------------------------------

    pub fn rebuild_diff_popup_items(&self) {
        self.with_core(|c| {
            if let Some(popup) = &c.diff_popup {
                popup.removeAllItems();
                popup.addItemWithTitle(&ns(&format!("All files ({})", c.files.len())));
                for f in &c.files {
                    popup.addItemWithTitle(&ns(&format!("{}  {}", f.status, f.path)));
                }
                let idx = if c.diff_path.is_empty() {
                    0
                } else {
                    c.files
                        .iter()
                        .position(|f| f.path == c.diff_path)
                        .map(|i| i + 1)
                        .unwrap_or(0)
                };
                popup.selectItemAtIndex(idx as NSInteger);
            }
        });
    }

    fn select_diff_popup_path(&self, path: &str) {
        self.with_core(|c| {
            if let Some(popup) = &c.diff_popup {
                let idx = if path.is_empty() {
                    0
                } else {
                    c.files
                        .iter()
                        .position(|f| f.path == path)
                        .map(|i| i + 1)
                        .unwrap_or(0)
                };
                popup.selectItemAtIndex(idx as NSInteger);
            }
        });
    }

    pub fn rebuild_diff_popup_selection(&self) {
        let path = self.with_core(|c| c.diff_path.clone());
        self.select_diff_popup_path(&path);
    }

    pub fn rebuild_details(&self) {
        let Some(col) = self.with_core(|c| c.details_col.clone()) else {
            return;
        };
        let node = self.with_core(|c| current_node(c));
        col.clear();
        self.with_core(|c| {
            c.files_table = None;
            c.desc_field = None;
            c.desc_body = None;
        });
        let Some(node) = node else {
            let l = make_label(
                "Select a commit to see its details.",
                system_font(13.0, 0.0),
                NSColor::secondaryLabelColor(),
                true,
            );
            col.add(&l, 44.0);
            col.relayout();
            return;
        };

        let mtm = self.mtm();
        let target = self.any_target();

        let ch = make_label(
            &format!("{}  change", node.short_change),
            mono_font(13.0, 0.5),
            NSColor::systemPurpleColor(),
            false,
        );
        col.add(&ch, 22.0);
        let cid = make_label(
            &format!("commit {}", node.short_commit),
            mono_font(11.5, 0.0),
            NSColor::secondaryLabelColor(),
            false,
        );
        col.add(&cid, 19.0);

        let mut flags = Vec::new();
        if node.is_wc {
            flags.push("working copy @");
        }
        if node.empty {
            flags.push("empty");
        }
        if node.immutable {
            flags.push("immutable");
        }
        if node.trunk {
            flags.push("trunk");
        }
        if node.conflict {
            flags.push("CONFLICT");
        }
        if node.divergent {
            flags.push("divergent");
        }
        if !flags.is_empty() {
            let color = if node.conflict {
                NSColor::systemRedColor()
            } else {
                NSColor::secondaryLabelColor()
            };
            col.add(
                &make_label(&flags.join(" · "), system_font(11.5, 0.35), color, false),
                19.0,
            );
        }
        col.add(
            &make_label(
                &format!(
                    "{} · {}",
                    if node.author_name.is_empty() {
                        "Unknown author"
                    } else {
                        &node.author_name
                    },
                    node.relative_time
                ),
                system_font(11.5, 0.0),
                NSColor::secondaryLabelColor(),
                true,
            ),
            20.0,
        );
        if !node.author_email.is_empty() {
            col.add(
                &make_label(
                    &node.author_email,
                    system_font(11.0, 0.0),
                    NSColor::tertiaryLabelColor(),
                    false,
                ),
                17.0,
            );
        }
        let refs: Vec<String> = node
            .bookmarks
            .iter()
            .cloned()
            .chain(node.remote_bookmarks.iter().cloned())
            .chain(node.tags.iter().map(|t| format!("tag:{t}")))
            .collect();
        if !refs.is_empty() {
            let text = refs.join(", ");
            let h = wrap_height_est(&text, 12.0, col.frame().size.width - 28.0);
            col.add(
                &make_label(
                    &format!("Refs: {text}"),
                    system_font(11.5, 0.0),
                    NSColor::labelColor(),
                    true,
                ),
                h,
            );
        }

        // Description editor.
        let desc_header_row = RowView::new(mtm);
        desc_header_row.add(
            &make_label(
                &system_box_label("Description"),
                system_font(11.5, 0.4),
                NSColor::secondaryLabelColor(),
                false,
            ),
            1.0,
        );
        let can_edit = !node.immutable;
        let preview_desc_btn = make_button(
            "Preview Description…",
            target,
            sel!(onCommand:),
            cmd::PREVIEW_DESC,
            mtm,
        );
        preview_desc_btn.setEnabled(can_edit);
        preview_desc_btn.setControlSize(objc2_app_kit::NSControlSize::Small);
        desc_header_row.add(&preview_desc_btn, 1.4);
        desc_header_row.setFrame(rect(0.0, 0.0, 300.0, 24.0));
        col.add(&desc_header_row, 24.0);

        let tf = super::widgets::make_field(
            &node.title,
            "Description…",
            can_edit,
            system_font(13.0, 0.3),
        );
        col.add(&tf, 25.0);
        let body_tv_frame = rect(0.0, 0.0, 300.0, 70.0);
        let body_view = unsafe { NSTextView::initWithFrame(NSTextView::alloc(mtm), body_tv_frame) };
        body_view.setEditable(can_edit);
        body_view.setSelectable(true);
        body_view.setFont(Some(&system_font(12.5, 0.0)));
        body_view.setString(&ns(&node.body));
        body_view.setTextContainerInset(objc2_foundation::NSSize::new(5.0, 5.0));
        let body_scroll =
            super::setup::make_table_scroll_ns(&body_view, rect(0.0, 0.0, 300.0, 72.0));
        body_scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
        col.add(&body_scroll, 72.0);
        self.with_core(|c| {
            c.desc_field = Some(tf.clone());
            c.desc_body = Some(body_view.clone());
        });

        let btn = |title: &str, tag: isize, enabled: bool| -> Retained<NSButton> {
            let b = make_button(title, target, sel!(onCommand:), tag, mtm);
            b.setEnabled(enabled);
            b
        };

        col.add(
            &make_label(
                "Pull Request",
                system_font(11.5, 0.4),
                NSColor::secondaryLabelColor(),
                false,
            ),
            20.0,
        );
        if let Some(pr) =
            super::super::model::pr_for(&node, &self.with_core(|c| c.prs.clone())).cloned()
        {
            let state_label = match (pr.state, pr.draft) {
                (PrState::Merged, _) => "Merged".to_string(),
                (PrState::Closed, _) => "Closed".to_string(),
                (PrState::Open, true) => "Draft".to_string(),
                (PrState::Open, false) => "Open".to_string(),
            };
            let pr_head = make_label(
                &format!("#{}  {state_label}  —  {}", pr.number, pr.title),
                system_font(12.5, 0.4),
                pr_state_color(pr.state),
                true,
            );
            col.add(
                &pr_head,
                wrap_height_est(
                    &format!("#{}  {}  —  {}", pr.number, state_label, pr.title),
                    12.5,
                    col.frame().size.width - 28.0,
                )
                .max(24.0),
            );
            let mut info = vec![format!("{} → {}", pr.head_ref, pr.base_ref)];
            if let Some(s) = &pr.stack {
                info.push(format!(
                    "Stack #{} · {} of {}",
                    s.number, s.position, s.size
                ));
            }
            col.add(
                &make_label(
                    &info.join(" · "),
                    mono_font(10.5, 0.0),
                    NSColor::secondaryLabelColor(),
                    true,
                ),
                20.0,
            );
            if pr.is_open() && pr.head_oid != node.commit_id {
                col.add(
                    &make_label(
                        "Local commit differs from PR head — push first.",
                        system_font(11.0, 0.3),
                        NSColor::systemOrangeColor(),
                        true,
                    ),
                    22.0,
                );
            }
            if pr.is_open() {
                for r in pr.reviews.iter().take(6) {
                    let (glyph, label) = match r.state.as_str() {
                        "APPROVED" => ("✓", "approved"),
                        "CHANGES_REQUESTED" => ("✗", "changes requested"),
                        _ => ("◦", "reviewed"),
                    };
                    let stale = if r.oid == pr.head_oid { "" } else { " (older)" };
                    col.add(
                        &make_label(
                            &format!("{glyph} {} {label}{stale}", r.login),
                            system_font(11.0, 0.0),
                            NSColor::labelColor(),
                            false,
                        ),
                        18.0,
                    );
                }
                for s in pr.signals.iter().take(8) {
                    let ok = s.state == "SUCCESS";
                    let failed = s.state == "FAILURE" || s.state == "ERROR";
                    let color = if ok {
                        NSColor::systemGreenColor()
                    } else if failed {
                        NSColor::systemRedColor()
                    } else {
                        NSColor::systemOrangeColor()
                    };
                    let glyph = if ok {
                        "✓"
                    } else if failed {
                        "✗"
                    } else {
                        "●"
                    };
                    col.add(
                        &make_label(
                            &format!("{glyph} {}", s.name),
                            system_font(11.0, 0.0),
                            color,
                            false,
                        ),
                        18.0,
                    );
                }
            }
            let pr_buttons = RowView::new(mtm);
            let open_pr_btn = btn("Open on GitHub", cmd::OPEN_PR, true);
            pr_buttons.add(&open_pr_btn, 1.0);
            if pr.is_open() {
                pr_buttons.add(&btn("Submit / Update", cmd::SUBMIT, true), 1.0);
            }
            col.add(&pr_buttons, 28.0);
            if pr.is_open() {
                let land = btn(&format!("Land PR #{}…", pr.number), cmd::SHIP, true);
                land.setBezelColor(Some(&NSColor::systemGreenColor()));
                land.setContentTintColor(Some(&NSColor::whiteColor()));
                col.add(&land, 30.0);
            }
        } else {
            col.add(
                &make_label(
                    "No PR on this change's bookmarks.",
                    system_font(11.5, 0.0),
                    NSColor::tertiaryLabelColor(),
                    false,
                ),
                20.0,
            );
        }

        // Two-column native button grid via RowView.
        let mutable = !node.immutable;
        let pairs: Vec<[(&str, isize, bool); 2]> = vec![
            [
                ("Edit @ Here", cmd::EDIT, mutable),
                ("New on Top", cmd::NEW, true),
            ],
            [
                ("Rebase…", cmd::REBASE, mutable),
                ("Rebase on Trunk", cmd::REBASE_TRUNK, mutable),
            ],
            [
                ("Squash Parent", cmd::SQUASH, mutable),
                ("Squash into…", cmd::SQUASH_INTO, mutable),
            ],
            [
                ("Bookmark…", cmd::BOOKMARK, mutable),
                ("Split Files…", cmd::SPLIT, mutable),
            ],
            [
                ("New Before", cmd::NEW_BEFORE, mutable),
                ("New After", cmd::NEW_AFTER, mutable),
            ],
            [
                ("Duplicate", cmd::DUPLICATE, mutable),
                ("Revert onto…", cmd::REVERT, mutable),
            ],
            [
                ("Abandon…", cmd::ABANDON, mutable),
                ("Abandon Tree…", cmd::ABANDON_TREE, mutable),
            ],
            [
                ("Submit / Update", cmd::SUBMIT, true),
                ("Submit Stack…", cmd::SUBMIT_STACK, true),
            ],
            [
                ("Interdiff…", cmd::INTERDIFF, true),
                ("Evolution Log…", cmd::EVOLOG, true),
            ],
        ];
        for pair in pairs {
            let row = RowView::new(mtm);
            for (title, tag, enabled) in pair {
                row.add(&btn(title, tag, enabled), 1.0);
            }
            row.setFrame(rect(0.0, 0.0, 300.0, 28.0));
            col.add(&row, 28.0);
        }

        let files_header = RowView::new(mtm);
        files_header.add(
            &make_label(
                &format!("Changed Files ({})", self.with_core(|c| c.files.len())),
                system_font(11.5, 0.4),
                NSColor::secondaryLabelColor(),
                false,
            ),
            1.0,
        );
        let diff_win = btn("Diff Window", cmd::OPEN_DIFF_WINDOW, true);
        diff_win.setControlSize(objc2_app_kit::NSControlSize::Small);
        files_header.add(&diff_win, 0.55);
        col.add(&files_header, 24.0);

        let files_count = self.with_core(|c| c.files.len());
        let table = unsafe {
            NSTableView::initWithFrame(NSTableView::alloc(mtm), rect(0.0, 0.0, 320.0, 180.0))
        };
        table.addTableColumn(&table_col("status", 34.0, mtm));
        table.addTableColumn(&table_col("path", 280.0, mtm));
        table.setHeaderView(None);
        table.setRowHeight(22.0);
        table.setStyle(objc2_app_kit::NSTableViewStyle::Plain);
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
            table.setTarget(Some(target));
            table.setDoubleAction(Some(sel!(onTableDouble:)));
        }
        let table_scroll = make_table_scroll(&table, 150.0, true);
        col.add(
            &table_scroll,
            (files_count as f64 * 22.0 + 4.0).clamp(54.0, 250.0),
        );
        self.with_core(|c| c.files_table = Some(table));

        col.relayout();
    }

    fn details_dirty(&self) -> bool {
        self.with_core(|c| {
            let Some(node) = current_node(c) else {
                return false;
            };
            let field_dirty = c
                .desc_field
                .as_ref()
                .map(|f| f.stringValue().to_string() != node.title)
                .unwrap_or(false);
            let body_dirty = c
                .desc_body
                .as_ref()
                .map(|b| b.string().to_string() != node.body)
                .unwrap_or(false);
            field_dirty || body_dirty
        })
    }
}

pub fn current_node(c: &super::CoreState) -> Option<super::super::model::GuiNode> {
    c.selected_id
        .as_ref()
        .and_then(|id| c.main_canvas.borrow().graph.node(id).cloned())
}

pub fn index_set(idx: usize) -> Retained<objc2_foundation::NSIndexSet> {
    objc2_foundation::NSIndexSet::indexSetWithIndex(idx)
}

fn system_box_label(s: &str) -> String {
    s.to_string()
}

fn wrap_height_est(text: &str, font_size: f64, width: f64) -> f64 {
    let chars_per_line = (width / (font_size * 0.52)).max(20.0);
    let lines = (text.chars().count() as f64 / chars_per_line)
        .ceil()
        .max(1.0);
    (lines * (font_size + 4.0)).max(20.0)
}

fn pr_state_color(state: PrState) -> Retained<NSColor> {
    match state {
        PrState::Merged => NSColor::systemPurpleColor(),
        PrState::Closed => NSColor::systemRedColor(),
        PrState::Open => NSColor::systemGreenColor(),
    }
}
