use super::budget_ui;
use super::gear_ui;
use super::ic_ui;
use super::ids::*;
use super::json_ui;
use super::kit::*;
use super::objc::{make_menu_item, target_as_any, UiTarget};
use super::state::*;
use super::{data_for_table, with_app_imm};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::sel;
use objc2_app_kit::{
    NSApplication, NSAutoresizingMaskOptions, NSBorderType, NSColor, NSImageView, NSMenu,
    NSMenuItem, NSOutlineView, NSScrollView, NSSplitViewController, NSSplitViewItem, NSTableColumn,
    NSTableView, NSTableViewStyle, NSTextAlignment, NSTextField, NSToolbar, NSToolbarDisplayMode,
    NSToolbarItem, NSToolbarItemIdentifier, NSView, NSWindow, NSWindowStyleMask,
    NSWindowTitleVisibility, NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSIndexSet, NSPoint, NSSize, NSString};

fn leaf_from_index(i: usize) -> Option<LeafId> {
    LeafId::ALL.get(i).copied()
}

fn leaf_global_index(leaf: LeafId) -> usize {
    LeafId::ALL.iter().position(|l| *l == leaf).unwrap_or(0)
}

pub fn render_key(s: &AppState) -> String {
    format!(
        "{}:{}:{}:{}:{}",
        s.auth.phase as u8,
        s.selected.label(),
        s.budget.monthly_chart as u8,
        s.gear.ui.tab as u8,
        s.budget.fire_chart_view as u8
    )
}

// ── Main window & native menu bar ─────────────────────────────────────────────

pub type MainWindowParts = (
    Retained<NSWindow>,
    Retained<NSToolbar>,
    Retained<NSOutlineView>,
    Retained<NSView>,
    Retained<NSTextField>,
    Retained<NSTextField>,
);

pub fn build_main_window(mtm: Mtm, target: &UiTarget) -> MainWindowParts {
    let app = NSApplication::sharedApplication(mtm);
    install_main_menu(mtm, target, &app);

    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            mtm.alloc::<NSWindow>(),
            rect(0.0, 0.0, 1280.0, 800.0),
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable,
            backing_buffered(),
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&ns("Sam Apps"));
    window.setTitleVisibility(NSWindowTitleVisibility::Visible);
    window.setToolbarStyle(NSWindowToolbarStyle::Unified);
    window.setMinSize(NSSize {
        width: 980.0,
        height: 620.0,
    });
    window.setFrameAutosaveName(&ns("SamAppsMainWindow"));
    window.setDelegate(Some(ProtocolObject::from_ref(target)));

    let toolbar = NSToolbar::initWithIdentifier(mtm.alloc::<NSToolbar>(), &ns("SamAppsToolbar"));
    toolbar.setDelegate(Some(ProtocolObject::from_ref(target)));
    toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
    toolbar.setAllowsUserCustomization(false);
    toolbar.setAutosavesConfiguration(false);
    window.setToolbar(Some(&toolbar));

    // Sidebar view controller with vibrancy + NSOutlineView source list.
    let side_v = visual_effect_sidebar(mtm);
    side_v.setFrameSize(NSSize {
        width: 214.0,
        height: 600.0,
    });
    let side_vc = make_view_controller(mtm, &side_v);

    let outline_col =
        NSTableColumn::initWithIdentifier(mtm.alloc::<NSTableColumn>(), &ns("sidebar"));
    outline_col.setWidth(196.0);
    outline_col.setMinWidth(140.0);
    outline_col.setEditable(false);

    let outline =
        NSOutlineView::initWithFrame(mtm.alloc::<NSOutlineView>(), rect(0.0, 0.0, 196.0, 560.0));
    unsafe {
        outline.setDataSource(Some(ProtocolObject::from_ref(target)));
        outline.setDelegate(Some(ProtocolObject::from_ref(target)));
    }
    outline.addTableColumn(&outline_col);
    outline.setHeaderView(None);
    outline.setStyle(NSTableViewStyle::SourceList);
    outline.setRowSizeStyle(objc2_app_kit::NSTableViewRowSizeStyle::Default);
    outline.setRowHeight(24.0);
    outline.setIntercellSpacing(NSSize {
        width: 4.0,
        height: 0.0,
    });
    outline.setIndentationPerLevel(12.0);
    outline.setAutosaveExpandedItems(false);
    outline.setAllowsColumnReordering(false);
    outline.setAllowsColumnResizing(false);
    outline.setBackgroundColor(&NSColor::clearColor());
    outline.setFloatsGroupRows(false);

    let side_scroll =
        NSScrollView::initWithFrame(mtm.alloc::<NSScrollView>(), rect(0.0, 0.0, 214.0, 600.0));
    side_scroll.setDocumentView(Some(&outline));
    side_scroll.setHasVerticalScroller(true);
    side_scroll.setAutohidesScrollers(true);
    side_scroll.setBorderType(NSBorderType::NoBorder);
    side_scroll.setDrawsBackground(false);
    side_scroll.setFrame(rect(0.0, 0.0, 214.0, 600.0));
    side_scroll.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    side_v.addSubview(&side_scroll);

    let content_root = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 24.0, 1066.0, 576.0));
    content_root.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );

    // Bottom native status bar (24pt, hairline top separator).
    let status_bar = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 1066.0, 24.0));
    status_bar.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMaxYMargin,
    );
    let sep = separator_line(mtm, true);
    sep.setFrame(rect(0.0, 23.0, 1066.0, 1.0));
    sep.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    status_bar.addSubview(&sep);

    let status_left = secondary(mtm, "", 11.0);
    status_left.setFrame(rect(12.0, 3.0, 600.0, 18.0));
    status_left.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    status_bar.addSubview(&status_left);
    let status_right = label_right(mtm, "", 11.0, &NSColor::secondaryLabelColor(), unsafe {
        NSFontWeightRegular
    });
    status_right.setFrame(rect(700.0, 3.0, 354.0, 18.0));
    status_right.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
    status_bar.addSubview(&status_right);

    let full = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 1066.0, 600.0));
    full.addSubview(&content_root);
    full.addSubview(&status_bar);

    let content_vc = make_view_controller(mtm, &full);

    let split = NSSplitViewController::new(mtm);
    let side_item = NSSplitViewItem::sidebarWithViewController(&side_vc);
    let content_item = NSSplitViewItem::splitViewItemWithViewController(&content_vc);
    split.addSplitViewItem(&side_item);
    split.addSplitViewItem(&content_item);
    window.setContentViewController(Some(&split));
    window.setFrameAutosaveName(&ns("SamAppsMainWindow"));
    let _ = window.setFrameUsingName(&ns("SamAppsMainWindow"));
    window.center();
    window.makeKeyAndOrderFront(None);

    (
        window,
        toolbar,
        outline,
        content_root,
        status_left,
        status_right,
    )
}

fn install_main_menu(mtm: Mtm, target: &UiTarget, app: &NSApplication) {
    let bar = objc2_app_kit::NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &ns(""));
    let target_any = target_as_any(target);

    // 1. Application menu
    let app_item = make_menu_item(mtm, "", None, "", None);
    let app_menu = objc2_app_kit::NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &ns("Sam Apps"));
    app_menu.addItem(&make_menu_item(
        mtm,
        "About Sam Apps",
        Some(sel!(orderFrontStandardAboutPanel:)),
        "",
        None,
    ));
    app_menu.addItem(&NSMenuItem::separatorItem(mtm));
    let signout = make_menu_item(mtm, "Sign Out…", Some(sel!(samAction:)), "", Some(target));
    signout.setTag(CMD_SIGN_OUT);
    let _ = target_any;
    app_menu.addItem(&signout);
    app_menu.addItem(&NSMenuItem::separatorItem(mtm));
    app_menu.addItem(&make_menu_item(
        mtm,
        "Hide Sam Apps",
        Some(sel!(hide:)),
        "h",
        None,
    ));
    let hide_others = make_menu_item(
        mtm,
        "Hide Others",
        Some(sel!(hideOtherApplications:)),
        "h",
        None,
    );
    hide_others.setKeyEquivalentModifierMask(
        objc2_app_kit::NSEventModifierFlags::Command | objc2_app_kit::NSEventModifierFlags::Option,
    );
    app_menu.addItem(&hide_others);
    app_menu.addItem(&make_menu_item(
        mtm,
        "Show All",
        Some(sel!(unhideAllApplications:)),
        "",
        None,
    ));
    app_menu.addItem(&NSMenuItem::separatorItem(mtm));
    app_menu.addItem(&make_menu_item(
        mtm,
        "Quit Sam Apps",
        Some(sel!(terminate:)),
        "q",
        None,
    ));
    let _ = app;
    app_item.setSubmenu(Some(&app_menu));
    bar.addItem(&app_item);

    // 2. File menu
    let file_item = make_menu_item(mtm, "File", None, "", None);
    let file_menu = objc2_app_kit::NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &ns("File"));
    let save = make_menu_item(mtm, "Save", Some(sel!(samAction:)), "s", Some(target));
    save.setTag(CMD_SAVE);
    file_menu.addItem(&save);
    let reload = make_menu_item(mtm, "Reload", Some(sel!(samAction:)), "r", Some(target));
    reload.setTag(CMD_REFRESH);
    file_menu.addItem(&reload);
    file_menu.addItem(&NSMenuItem::separatorItem(mtm));
    file_menu.addItem(&make_menu_item(
        mtm,
        "Close Window",
        Some(sel!(performClose:)),
        "w",
        None,
    ));
    file_item.setSubmenu(Some(&file_menu));
    bar.addItem(&file_item);

    // 3. Native Edit menu routed to responder chain (NSTextField / NSTextView)
    let edit_item = make_menu_item(mtm, "Edit", None, "", None);
    let edit_menu = objc2_app_kit::NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &ns("Edit"));
    edit_menu.addItem(&make_menu_item(mtm, "Undo", Some(sel!(undo:)), "z", None));
    let redo = make_menu_item(mtm, "Redo", Some(sel!(redo:)), "z", None);
    redo.setKeyEquivalentModifierMask(
        objc2_app_kit::NSEventModifierFlags::Command | objc2_app_kit::NSEventModifierFlags::Shift,
    );
    edit_menu.addItem(&redo);
    edit_menu.addItem(&NSMenuItem::separatorItem(mtm));
    edit_menu.addItem(&make_menu_item(mtm, "Cut", Some(sel!(cut:)), "x", None));
    edit_menu.addItem(&make_menu_item(mtm, "Copy", Some(sel!(copy:)), "c", None));
    edit_menu.addItem(&make_menu_item(mtm, "Paste", Some(sel!(paste:)), "v", None));
    edit_menu.addItem(&make_menu_item(
        mtm,
        "Select All",
        Some(sel!(selectAll:)),
        "a",
        None,
    ));
    edit_menu.addItem(&NSMenuItem::separatorItem(mtm));
    let find_menu_item = make_menu_item(mtm, "Find", None, "", None);
    let find_menu = objc2_app_kit::NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &ns("Find"));
    let f1 = make_menu_item(mtm, "Find…", Some(sel!(performFindPanelAction:)), "f", None);
    f1.setTag(1);
    find_menu.addItem(&f1);
    let f2 = make_menu_item(
        mtm,
        "Find Next",
        Some(sel!(performFindPanelAction:)),
        "g",
        None,
    );
    f2.setTag(2);
    find_menu.addItem(&f2);
    let f3 = make_menu_item(
        mtm,
        "Find Previous",
        Some(sel!(performFindPanelAction:)),
        "g",
        None,
    );
    f3.setKeyEquivalentModifierMask(
        objc2_app_kit::NSEventModifierFlags::Command | objc2_app_kit::NSEventModifierFlags::Shift,
    );
    f3.setTag(3);
    find_menu.addItem(&f3);
    find_menu_item.setSubmenu(Some(&find_menu));
    edit_menu.addItem(&find_menu_item);
    edit_item.setSubmenu(Some(&edit_menu));
    bar.addItem(&edit_item);

    // 4. View menu
    let view_item = make_menu_item(mtm, "View", None, "", None);
    let view_menu = objc2_app_kit::NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &ns("View"));
    let side_t = make_menu_item(mtm, "Toggle Sidebar", Some(sel!(toggleSidebar:)), "s", None);
    side_t.setKeyEquivalentModifierMask(
        objc2_app_kit::NSEventModifierFlags::Control | objc2_app_kit::NSEventModifierFlags::Command,
    );
    view_menu.addItem(&side_t);
    view_menu.addItem(&NSMenuItem::separatorItem(mtm));
    let ic_jump = make_menu_item(
        mtm,
        "In-Canada Counter",
        Some(sel!(samAction:)),
        "1",
        Some(target),
    );
    ic_jump.setTag(9001);
    ic_jump.setKeyEquivalentModifierMask(objc2_app_kit::NSEventModifierFlags::Control);
    view_menu.addItem(&ic_jump);
    let bud_jump = make_menu_item(
        mtm,
        "Budget Dashboard",
        Some(sel!(samAction:)),
        "1",
        Some(target),
    );
    bud_jump.setTag(9000);
    bud_jump.setKeyEquivalentModifierMask(objc2_app_kit::NSEventModifierFlags::Control);
    view_menu.addItem(&bud_jump);
    let gear_jump = make_menu_item(
        mtm,
        "Random Small Apps — Gear",
        Some(sel!(samAction:)),
        "",
        Some(target),
    );
    gear_jump.setTag(9002);
    gear_jump.setKeyEquivalentModifierMask(objc2_app_kit::NSEventModifierFlags::Control);
    gear_jump.setKeyEquivalent(&ns("2"));
    view_menu.addItem(&gear_jump);
    view_item.setSubmenu(Some(&view_menu));
    bar.addItem(&view_item);

    // 5. Window menu
    let win_item = make_menu_item(mtm, "Window", None, "", None);
    let win_menu = objc2_app_kit::NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &ns("Window"));
    win_menu.addItem(&make_menu_item(
        mtm,
        "Minimize",
        Some(sel!(performMiniaturize:)),
        "m",
        None,
    ));
    win_menu.addItem(&make_menu_item(
        mtm,
        "Zoom",
        Some(sel!(performZoom:)),
        "",
        None,
    ));
    win_item.setSubmenu(Some(&win_menu));
    bar.addItem(&win_item);

    app.setMainMenu(Some(&bar));
    app.setWindowsMenu(Some(&win_menu));
}

// ── Sidebar data source & cells ───────────────────────────────────────────────

pub fn sidebar_num_children(s: &AppState, item: Option<&AnyObject>) -> isize {
    match item {
        None => s.visible_groups().len() as isize,
        Some(it) => {
            let Some(str_obj) = it.downcast_ref::<NSString>() else {
                return 0;
            };
            let txt = str_obj.to_string();
            let Some(g_str) = txt.strip_prefix("g:") else {
                return 0;
            };
            let Ok(g) = g_str.parse::<usize>() else {
                return 0;
            };
            s.visible_groups()
                .get(g)
                .map(|(_, v)| v.len() as isize)
                .unwrap_or(0)
        }
    }
}

pub fn sidebar_child(s: &AppState, item: Option<&AnyObject>, index: isize) -> Retained<AnyObject> {
    let groups = s.visible_groups();
    let sname: String = match item {
        None => format!("g:{index}"),
        Some(it) => {
            let g_str = it
                .downcast_ref::<NSString>()
                .map(|x| x.to_string())
                .unwrap_or_default();
            let g = g_str
                .strip_prefix("g:")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            let leaf = groups
                .get(g)
                .and_then(|(_, v)| v.get(index as usize))
                .copied()
                .unwrap_or(LeafId::IcCounter);
            format!("leaf:{}", leaf_global_index(leaf))
        }
    };
    unsafe { Retained::cast_unchecked(ns(&sname)) }
}

pub fn build_sidebar_cell(
    s: &AppState,
    outline: &NSOutlineView,
    item: &AnyObject,
) -> Option<Retained<NSView>> {
    let mtm = s.mtm;
    let txt = item
        .downcast_ref::<NSString>()
        .map(|x| x.to_string())
        .unwrap_or_default();
    let width = outline.frame().size.width.max(180.0);
    if let Some(g_str) = txt.strip_prefix("g:") {
        let g = g_str.parse::<usize>().unwrap_or(0);
        let name = s.visible_groups().get(g).map(|(n, _)| *n).unwrap_or("");
        let l = label(mtm, name, 11.0, &NSColor::secondaryLabelColor(), unsafe {
            NSFontWeightSemibold
        });
        l.setFrame(rect(8.0, 2.0, width - 16.0, 20.0));
        return Some(autorelease_to_view(l));
    }
    let idx_str = txt.strip_prefix("leaf:")?;
    let leaf = idx_str.parse::<usize>().ok().and_then(leaf_from_index)?;

    let container =
        NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, width - 12.0, 24.0));
    let w = width - 12.0;
    if let Some(img) = symbol(leaf.icon(), mtm) {
        let iv = NSImageView::initWithFrame(mtm.alloc::<NSImageView>(), rect(4.0, 4.0, 16.0, 16.0));
        iv.setImage(Some(&img));
        container.addSubview(&iv);
    }
    let count_text = match leaf {
        LeafId::BudgetExp if !s.budget.data.expenses.is_empty() => {
            Some(chrome_fmt_int(s.budget.data.expenses.len() as i64))
        }
        LeafId::BudgetInc if !s.budget.data.incomes.is_empty() => {
            Some(chrome_fmt_int(s.budget.data.incomes.len() as i64))
        }
        LeafId::BudgetInv if !s.budget.data.investments.is_empty() => {
            Some(chrome_fmt_int(s.budget.data.investments.len() as i64))
        }
        _ => None,
    };
    container.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    let label_w = if count_text.is_some() {
        w - 74.0
    } else {
        w - 32.0
    };
    let l = label(mtm, leaf.label(), 13.0, &NSColor::labelColor(), unsafe {
        NSFontWeightRegular
    });
    l.setFrame(rect(26.0, 3.0, label_w.max(40.0), 18.0));
    l.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    container.addSubview(&l);
    if let Some(ct) = count_text {
        let c = label_right(mtm, &ct, 11.0, &NSColor::secondaryLabelColor(), unsafe {
            NSFontWeightRegular
        });
        c.setFrame(rect(w - 58.0, 4.0, 40.0, 16.0));
        c.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        container.addSubview(&c);
    }
    Some(container)
}

pub fn chrome_fmt_int(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

pub fn restore_sidebar_selection(s: &AppState, outline: &NSOutlineView) {
    s.suppress_selection.set(true);
    for row in 0..outline.numberOfRows() {
        if let Some(item) = outline.itemAtRow(row) {
            if let Some(st) = item.downcast_ref::<NSString>() {
                let target = format!("leaf:{}", leaf_global_index(s.selected));
                if st.to_string() == target {
                    let set = NSIndexSet::indexSetWithIndex(row as usize);
                    outline.selectRowIndexes_byExtendingSelection(&set, false);
                    break;
                }
            }
        }
    }
    s.suppress_selection.set(false);
}

pub fn sync_sidebar_groups(s: &AppState, outline: &NSOutlineView) {
    s.suppress_selection.set(true);
    outline.reloadData();
    for row in 0..outline.numberOfRows() {
        if let Some(item) = outline.itemAtRow(row) {
            if let Some(st) = item.downcast_ref::<NSString>() {
                if st.to_string().starts_with("g:") {
                    unsafe { outline.expandItem_expandChildren(Some(st), false) };
                }
            }
        }
    }
    s.suppress_selection.set(false);
    restore_sidebar_selection(s, outline);
}

// ── Toolbar ───────────────────────────────────────────────────────────────────

pub fn toolbar_identifiers_for(s: &AppState) -> Vec<Retained<NSToolbarItemIdentifier>> {
    let mut ids: Vec<String> = vec!["NSToolbarToggleSidebarItemIdentifier".into()];
    if s.auth.phase != AuthPhase::Ready {
        return str_ids(&ids);
    }
    ids.push("sp0".into());
    match s.selected {
        LeafId::IcCounter => {
            ids.push("ic.milestones".into());
            ids.push("ic.today".into());
        }
        LeafId::IcTravel => {
            ids.push("ic.discard".into());
        }
        LeafId::BudgetDash => {
            ids.push("bud.range".into());
        }
        LeafId::BudgetExp | LeafId::BudgetInc => {
            ids.push("bud.search".into());
            ids.push("bud.add".into());
            ids.push("bud.edit".into());
            ids.push("bud.bulk".into());
            ids.push("bud.bedit".into());
            ids.push("bud.del".into());
        }
        LeafId::BudgetInv => {
            ids.push("inv.add".into());
            ids.push("inv.edit".into());
            ids.push("inv.mass".into());
            ids.push("inv.del".into());
            ids.push("snap.add".into());
        }
        LeafId::BudgetFire => {
            ids.push("fire.view".into());
            ids.push("fire.reset".into());
        }
        LeafId::RsaGear => {
            ids.push("gear.set".into());
            ids.push("gear.tab".into());
            match s.gear.ui.tab {
                crate::small_apps::gear::GearTabId::Gear => {
                    ids.push("gear.slot".into());
                    ids.push("gear.add".into());
                    ids.push("gear.edit".into());
                    ids.push("gear.del".into());
                }
                crate::small_apps::gear::GearTabId::Compare => {
                    ids.push("gear.matrix".into());
                    ids.push("gear.copyworn".into());
                }
                crate::small_apps::gear::GearTabId::Payoff => {
                    ids.push("gear.build".into());
                    ids.push("gear.level".into());
                    ids.push("gear.panel".into());
                }
            }
        }
        LeafId::RsaJson => {
            ids.push("json.app".into());
            ids.push("json.format".into());
            ids.push("json.copy".into());
        }
    }
    ids.push("flex".into());
    ids.push("app.refresh".into());
    if matches!(
        s.selected,
        LeafId::IcCounter | LeafId::IcTravel | LeafId::RsaJson | LeafId::RsaGear
    ) {
        ids.push("app.save".into());
    }
    str_ids(&ids)
}

fn str_ids(ids: &[String]) -> Vec<Retained<NSToolbarItemIdentifier>> {
    let mut out = Vec::new();
    for id in ids {
        if id == "flex" {
            out.push(ns("NSToolbarFlexibleSpaceItemIdentifier"));
        } else if id.starts_with("sp") {
            out.push(ns("NSToolbarSpaceItemIdentifier"));
        } else {
            out.push(ns(id));
        }
    }
    out
}

pub fn toolbar_identifiers() -> Retained<NSArray<NSToolbarItemIdentifier>> {
    with_app_imm(|s| NSArray::from_retained_slice(&toolbar_identifiers_for(s)))
        .unwrap_or_else(|| NSArray::from_retained_slice(&[]))
}

fn text_tool_item(
    target: &UiTarget,
    id: &str,
    title: &str,
    cmd: isize,
    tooltip: &str,
) -> Retained<NSToolbarItem> {
    let mtm = unsafe { Mtm::new_unchecked() };
    let item = NSToolbarItem::initWithItemIdentifier(mtm.alloc::<NSToolbarItem>(), &ns(id));
    item.setLabel(&ns(title));
    item.setPaletteLabel(&ns(title));
    item.setToolTip(Some(&ns(tooltip)));
    unsafe {
        item.setTarget(Some(target_as_any(target)));
        item.setAction(Some(sel!(samAction:)));
    }
    item.setTag(cmd);
    item
}

fn icon_tool_item(
    target: &UiTarget,
    id: &str,
    title: &str,
    tooltip: &str,
    sym_name: &str,
    cmd: isize,
) -> Retained<NSToolbarItem> {
    let item = text_tool_item(target, id, title, cmd, tooltip);
    if let Some(img) = symbol(sym_name, item_mtm()) {
        item.setImage(Some(&img));
    }
    item
}

fn item_mtm() -> Mtm {
    unsafe { Mtm::new_unchecked() }
}

fn view_tool_item(
    id: &str,
    label_text: &str,
    view: &NSView,
    min_w: f64,
    max_w: f64,
) -> Retained<NSToolbarItem> {
    let mtm = item_mtm();
    let item = NSToolbarItem::initWithItemIdentifier(mtm.alloc::<NSToolbarItem>(), &ns(id));
    item.setLabel(&ns(label_text));
    item.setPaletteLabel(&ns(label_text));
    item.setView(Some(view));
    #[allow(deprecated)]
    {
        item.setMinSize(NSSize {
            width: min_w,
            height: 26.0,
        });
        item.setMaxSize(NSSize {
            width: max_w,
            height: 28.0,
        });
    }
    item
}

pub fn make_toolbar_item(
    target: &UiTarget,
    identifier: &NSToolbarItemIdentifier,
) -> Option<Retained<NSToolbarItem>> {
    let mtm = target_mtm(target);
    let id_str = identifier.to_string();
    let id_ref: &NSString = identifier;
    let out: Option<Retained<NSToolbarItem>> = match id_str.as_str() {
        "NSToolbarToggleSidebarItemIdentifier" => None,
        "NSToolbarFlexibleSpaceItemIdentifier" => {
            let it =
                NSToolbarItem::initWithItemIdentifier(mtm.alloc::<NSToolbarItem>(), &ns("flex"));
            return Some(it);
        }
        "NSToolbarSpaceItemIdentifier" => {
            let it = NSToolbarItem::initWithItemIdentifier(mtm.alloc::<NSToolbarItem>(), &ns("sp"));
            return Some(it);
        }
        _ => None,
    };
    if out.is_some() {
        return out;
    }
    let _ = id_ref;

    match id_str.as_str() {
        "ic.milestones" => {
            let s = with_app_imm(|s| (s.ic.milestone_labels(), s.ic.milestone_selected_index()))
                .unwrap_or_else(|| (vec![], 0));
            let popup = popup(mtm, &s.0, s.1, IC_MILESTONE_POPUP, target, 210.0);
            Some(view_tool_item(
                id_str.as_str(),
                "Milestone",
                &popup,
                180.0,
                260.0,
            ))
        }
        "ic.today" => Some(text_tool_item(
            target,
            &id_str,
            "Today",
            IC_BACK_TODAY,
            "Back to Today",
        )),
        "ic.discard" => Some(text_tool_item(
            target,
            &id_str,
            "Revert",
            IC_DISCARD,
            "Discard unsaved edits",
        )),
        "bud.range" => {
            let sel_idx = with_app_imm(|s| {
                use sam_desktop_core::budget::RangePreset::*;
                match s.budget.range_preset {
                    Month => 0,
                    M3 => 1,
                    M6 => 2,
                    M12 => 3,
                    Ytd => 4,
                    All => 5,
                    Custom => 6,
                }
            })
            .unwrap_or(3);
            let seg = segmented(
                mtm,
                &["Month", "3M", "6M", "12M", "YTD", "All", "Custom"],
                sel_idx,
                BUD_RANGE_SEG,
                target,
            );
            Some(view_tool_item(id_str.as_str(), "Range", &seg, 350.0, 420.0))
        }
        "bud.search" => {
            let (txt, tag) = with_app_imm(|s| match s.selected {
                LeafId::BudgetExp => (s.budget.exp_search.clone(), TF_SEARCH_EXP),
                _ => (s.budget.inc_search.clone(), TF_SEARCH_INC),
            })
            .unwrap_or_default();
            let sf = search_field(mtm, &txt, "Search", 200.0, tag, target);
            Some(view_tool_item(id_str.as_str(), "Search", &sf, 150.0, 320.0))
        }
        "bud.add" => {
            let cmd = with_app_imm(|s| {
                if s.selected == LeafId::BudgetExp {
                    LEDGER_ADD_EXP
                } else {
                    LEDGER_ADD_INC
                }
            })
            .unwrap_or(LEDGER_ADD_EXP);
            Some(icon_tool_item(
                target,
                &id_str,
                "Add",
                "Add entry",
                "plus",
                cmd,
            ))
        }
        "bud.edit" => {
            let cmd = with_app_imm(|s| {
                if s.selected == LeafId::BudgetExp {
                    LEDGER_EDIT_EXP
                } else {
                    LEDGER_EDIT_INC
                }
            })
            .unwrap_or(LEDGER_EDIT_EXP);
            Some(icon_tool_item(
                target,
                &id_str,
                "Edit",
                "Edit selected entry (double-click row)",
                "square.and.pencil",
                cmd,
            ))
        }
        "bud.bulk" => {
            let cmd = with_app_imm(|s| {
                if s.selected == LeafId::BudgetExp {
                    LEDGER_BULK_EXP
                } else {
                    LEDGER_BULK_INC
                }
            })
            .unwrap_or(LEDGER_BULK_EXP);
            Some(icon_tool_item(
                target,
                &id_str,
                "Import",
                "Bulk paste import",
                "doc.badge.plus",
                cmd,
            ))
        }
        "bud.bedit" => {
            let cmd = with_app_imm(|s| {
                if s.selected == LeafId::BudgetExp {
                    LEDGER_BEDIT_EXP
                } else {
                    LEDGER_BEDIT_INC
                }
            })
            .unwrap_or(LEDGER_BEDIT_EXP);
            Some(icon_tool_item(
                target,
                &id_str,
                "Bulk Edit",
                "Edit selected entries together",
                "square.text.square",
                cmd,
            ))
        }
        "bud.del" => {
            let cmd = with_app_imm(|s| {
                if s.selected == LeafId::BudgetExp {
                    LEDGER_DEL_EXP
                } else {
                    LEDGER_DEL_INC
                }
            })
            .unwrap_or(LEDGER_DEL_EXP);
            Some(icon_tool_item(
                target,
                &id_str,
                "Delete",
                "Delete selected entries",
                "trash",
                cmd,
            ))
        }
        "inv.add" => Some(icon_tool_item(
            target,
            &id_str,
            "Add Holding",
            "Add holding",
            "plus",
            INV_ADD,
        )),
        "inv.edit" => Some(icon_tool_item(
            target,
            &id_str,
            "Edit Holding",
            "Edit selected holding",
            "square.and.pencil",
            INV_EDIT,
        )),
        "inv.mass" => Some(icon_tool_item(
            target,
            &id_str,
            "Update Values",
            "Batch update market values",
            "arrow.triangle.2.circlepath",
            INV_MASS,
        )),
        "inv.del" => Some(icon_tool_item(
            target,
            &id_str,
            "Delete",
            "Delete selected holdings",
            "trash",
            INV_DEL,
        )),
        "snap.add" => Some(icon_tool_item(
            target,
            &id_str,
            "Add Snapshot",
            "Add snapshot for selected holding",
            "clock.badge.plus",
            SNAP_ADD,
        )),
        "fire.view" => {
            let idx = with_app_imm(|s| s.budget.fire_chart_view as isize).unwrap_or(1);
            let seg = segmented(mtm, &["Chart", "Years Table"], idx, FIRE_VIEW_SEG, target);
            Some(view_tool_item(id_str.as_str(), "View", &seg, 160.0, 190.0))
        }
        "fire.reset" => Some(text_tool_item(
            target,
            &id_str,
            "Reset Inputs",
            FIRE_RESET_DEFAULTS,
            "Reset FIRE inputs from actuals",
        )),
        "gear.set" => {
            let (names, sel_idx) = with_app_imm(|s| {
                let mut names = Vec::new();
                let mut idx = 0usize;
                if let Some(d) = &s.gear.ui.draft {
                    for (i, set) in d.sets.iter().enumerate() {
                        if set.id == d.active_set_id {
                            idx = i;
                        }
                        names.push(format!("{} ({})", set.name, build_short(&set.dps.build)));
                    }
                }
                (names, idx)
            })
            .unwrap_or_else(|| (vec!["Loading…".into()], 0));
            let p = popup(mtm, &names, sel_idx, GEAR_SET_POPUP, target, 200.0);
            Some(view_tool_item(id_str.as_str(), "Set", &p, 170.0, 260.0))
        }
        "gear.tab" => {
            let sel_idx = with_app_imm(|s| s.gear.ui.tab as isize).unwrap_or(0);
            let seg = segmented(
                mtm,
                &["我的装备", "配装对比", "收益分析"],
                sel_idx,
                GEAR_TAB_SEG,
                target,
            );
            Some(view_tool_item(id_str.as_str(), "View", &seg, 270.0, 310.0))
        }
        "gear.slot" => {
            let mut items = vec!["全部".to_string()];
            items.extend(
                sam_desktop_core::wwm::types::GEAR_SLOTS
                    .iter()
                    .map(|s| s.to_string()),
            );
            let cur = with_app_imm(|s| s.gear.slot_filter.clone()).unwrap_or_default();
            let idx = items.iter().position(|i| *i == cur).unwrap_or(0);
            let p = popup(mtm, &items, idx, GEAR_SLOT_POPUP, target, 110.0);
            Some(view_tool_item(id_str.as_str(), "Slot", &p, 95.0, 130.0))
        }
        "gear.add" => Some(icon_tool_item(
            target,
            &id_str,
            "Add Gear",
            "添加装备",
            "plus",
            GEAR_ADD,
        )),
        "gear.edit" => Some(icon_tool_item(
            target,
            &id_str,
            "Edit Gear",
            "编辑选中装备",
            "square.and.pencil",
            GEAR_EDIT,
        )),
        "gear.del" => Some(icon_tool_item(
            target,
            &id_str,
            "Delete Gear",
            "删除选中装备",
            "trash",
            GEAR_DEL,
        )),
        "gear.matrix" => Some(text_tool_item(
            target,
            &id_str,
            "目标矩阵",
            GEAR_TARGET_MATRIX,
            "按部位编辑目标词条",
        )),
        "gear.copyworn" => Some(text_tool_item(
            target,
            &id_str,
            "以穿戴为目标",
            GEAR_COPY_TO_TARGET,
            "以当前穿戴为目标",
        )),
        "gear.build" => {
            let names: Vec<String> = sam_desktop_core::wwm::model::BUILDS
                .iter()
                .map(|b| b.name.to_string())
                .collect();
            let cur = with_app_imm(|s| {
                s.gear
                    .ui
                    .draft
                    .as_ref()
                    .map(|d| {
                        let v = sam_desktop_core::wwm::types::set_view(
                            d,
                            sam_desktop_core::wwm::types::active_set(d),
                        );
                        sam_desktop_core::wwm::model::build_by_id(&v.dps.build)
                            .name
                            .to_string()
                    })
                    .unwrap_or_default()
            })
            .unwrap_or_default();
            let idx = names.iter().position(|n| *n == cur).unwrap_or(0);
            let p = popup(mtm, &names, idx, GEAR_BUILD_POPUP, target, 150.0);
            Some(view_tool_item(id_str.as_str(), "流派", &p, 130.0, 180.0))
        }
        "gear.level" => {
            let levels: Vec<String> = sam_desktop_core::wwm::model::LEVELS
                .iter()
                .map(|l| l.to_string())
                .collect();
            let cur = with_app_imm(|s| {
                s.gear
                    .ui
                    .draft
                    .as_ref()
                    .map(|d| {
                        sam_desktop_core::wwm::types::active_set(d)
                            .dps
                            .level
                            .to_string()
                    })
                    .unwrap_or_default()
            })
            .unwrap_or_default();
            let idx = levels.iter().position(|n| *n == cur).unwrap_or(0);
            let p = popup(mtm, &levels, idx, GEAR_LEVEL_POPUP, target, 78.0);
            Some(view_tool_item(id_str.as_str(), "等级", &p, 70.0, 90.0))
        }
        "gear.panel" => Some(text_tool_item(
            target,
            &id_str,
            "面板数值",
            GEAR_PANEL_SHEET,
            "编辑面板数值",
        )),
        "json.app" => {
            let names: Vec<String> = super::json_ui::EDITABLE_APPS
                .iter()
                .map(|(_, n)| n.to_string())
                .collect();
            let idx = with_app_imm(|s| {
                super::json_ui::EDITABLE_APPS
                    .iter()
                    .position(|(id, _)| *id == s.json.app_id)
                    .unwrap_or(0)
            })
            .unwrap_or(0);
            let p = popup(mtm, &names, idx, JSON_APP_POPUP, target, 190.0);
            Some(view_tool_item(id_str.as_str(), "App", &p, 170.0, 220.0))
        }
        "json.format" => Some(icon_tool_item(
            target,
            &id_str,
            "Format",
            "Format JSON",
            "text.alignleft",
            JSON_FORMAT,
        )),
        "json.copy" => Some(icon_tool_item(
            target,
            &id_str,
            "Copy",
            "Copy JSON to Clipboard",
            "doc.on.doc",
            JSON_COPY,
        )),
        "app.refresh" => Some(icon_tool_item(
            target,
            &id_str,
            "Reload",
            "Reload",
            "arrow.clockwise",
            CMD_REFRESH,
        )),
        "app.save" => Some(icon_tool_item(
            target,
            &id_str,
            "Save",
            "Save (⌘S)",
            "square.and.arrow.down",
            CMD_SAVE,
        )),
        _ => {
            let _ = label_text_of(id_str.as_str());
            None
        }
    }
}

fn label_text_of(_s: &str) -> &'static str {
    ""
}

fn build_short(id: &str) -> String {
    let b = sam_desktop_core::wwm::model::build_by_id(id);
    b.name.to_string()
}

fn target_mtm(_target: &UiTarget) -> Mtm {
    item_mtm()
}

pub fn canonical_toolbar_ids(s: &AppState) -> Retained<NSArray<NSToolbarItemIdentifier>> {
    let raw = toolbar_identifiers_for(s);
    let mapped: Vec<Retained<NSString>> = raw
        .into_iter()
        .map(|s_ref| {
            let v = s_ref.to_string();
            if v == "flex" || v == "NSToolbarFlexibleSpaceItemIdentifier" {
                ns("NSToolbarFlexibleSpaceItemIdentifier")
            } else if v.starts_with("sp") {
                ns("NSToolbarSpaceItemIdentifier")
            } else {
                s_ref
            }
        })
        .collect();
    NSArray::from_retained_slice(&mapped)
}

pub fn set_toolbar_items(toolbar: &NSToolbar, s: &AppState) {
    let ids = canonical_toolbar_ids(s);
    let empty = NSArray::from_retained_slice(&[]);
    toolbar.setItemIdentifiers(&empty);
    toolbar.setItemIdentifiers(&ids);
}

pub fn toggle_sidebar() {
    let app = NSApplication::sharedApplication(item_mtm());
    unsafe { app.sendAction_to_from(sel!(toggleSidebar:), None, None) };
}

// ── Content rebuild & refresh ─────────────────────────────────────────────────

pub fn rebuild_content(s: &mut AppState, target: &UiTarget) {
    let Some(ui) = s.ui.as_mut() else { return };
    let root = ui.content_root.clone();
    while let Some(last) = root.subviews().lastObject() {
        last.removeFromSuperview();
    }
    ui.clear_transient();

    let mut refs = BuiltRefs::default();
    let view: Retained<NSView> = if s.auth.phase == AuthPhase::Checking {
        build_center_message(s.mtm, "Signing in…", None, None, target, &mut refs)
    } else if s.auth.phase == AuthPhase::SignedOut || s.auth.phase == AuthPhase::Denied {
        build_login_view(s, target, &mut refs)
    } else {
        match s.selected {
            LeafId::IcCounter => ic_ui::build_counter(s, &mut refs, target),
            LeafId::IcTravel => ic_ui::build_travel(s, &mut refs, target),
            LeafId::BudgetDash => budget_ui::build_dashboard(s, &mut refs, target),
            LeafId::BudgetExp => budget_ui::build_ledger(s, &mut refs, target, false),
            LeafId::BudgetInc => budget_ui::build_ledger(s, &mut refs, target, true),
            LeafId::BudgetInv => budget_ui::build_investments(s, &mut refs, target),
            LeafId::BudgetFire => budget_ui::build_fire(s, &mut refs, target),
            LeafId::RsaGear => gear_ui::build_gear_view(s, &mut refs, target),
            LeafId::RsaJson => json_ui::build_json(s, &mut refs, target),
        }
    };
    view.setFrame(root.bounds());
    view.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    root.addSubview(&view);

    let Some(ui) = s.ui.as_mut() else { return };
    ui.labels = refs.labels;
    ui.progress = refs.progress;
    ui.tables = refs.tables;
    ui.text_views = refs.text_views;
    ui.text_roles = refs.text_roles;
    ui.canvases = refs.canvases;
    ui.buttons = refs.buttons;
    s.rendered_key = Some(render_key(s));

    let _ = &ui_tables_copy(s);
}

pub fn ui_tables_copy(s: &AppState) -> Vec<(isize, Retained<super::objc::MenuTableView>)> {
    s.ui.as_ref()
        .map(|u| u.tables.iter().map(|(k, v)| (*k, v.clone())).collect())
        .unwrap_or_default()
}

pub fn reload_table(s: &AppState, tag: isize) {
    let Some(ui) = s.ui.as_ref() else { return };
    let Some(table) = ui.tables.get(&tag) else {
        return;
    };
    let _td = data_for_table(s, tag);
    table.reloadData();
    restore_table_selection(s, table, tag);
    apply_model_sort_indicator(s, table, tag);
}

pub fn restore_table_selection(s: &AppState, table: &NSTableView, tag: isize) {
    s.suppress_selection.set(true);
    let sel_ids: Vec<String> = match tag {
        T_EXP => s.budget.exp_sel.iter().cloned().collect(),
        T_INC => s.budget.inc_sel.iter().cloned().collect(),
        T_INV => s.budget.inv_selected.iter().cloned().collect(),
        T_GEAR_LIST => s.gear.sel_gear_id.iter().cloned().collect(),
        _ => Vec::new(),
    };
    if sel_ids.is_empty() {
        unsafe { table.deselectAll(None) };
        s.suppress_selection.set(false);
        return;
    }
    let td = data_for_table(s, tag);
    let mut indexes = Vec::new();
    for (i, id) in td.ids.iter().enumerate() {
        if sel_ids.iter().any(|s| s == id) {
            indexes.push(i);
        }
    }
    if indexes.is_empty() {
        unsafe { table.deselectAll(None) };
    } else if table.allowsMultipleSelection() {
        let mset = objc2_foundation::NSMutableIndexSet::new();
        for i in indexes {
            mset.addIndex(i);
        }
        table.selectRowIndexes_byExtendingSelection(&mset, false);
    } else if let Some(first) = indexes.first() {
        let set = NSIndexSet::indexSetWithIndex(*first);
        table.selectRowIndexes_byExtendingSelection(&set, false);
    }
    s.suppress_selection.set(false);
}

pub fn apply_sort_indicator(table: &NSTableView, col_id: &str, ascending: bool) {
    for i in 0..table.numberOfColumns() {
        let col_opt = if i < table.numberOfColumns() {
            Some(table.tableColumns().objectAtIndex(i as usize))
        } else {
            None
        };
        if let Some(col) = col_opt {
            let name = col.identifier().to_string();
            if name == col_id {
                let sym = if ascending {
                    "chevron.up"
                } else {
                    "chevron.down"
                };
                let img = symbol(sym, item_mtm());
                table.setIndicatorImage_inTableColumn(img.as_deref(), &col);
            } else if table.indicatorImageInTableColumn(&col).is_some() {
                table.setIndicatorImage_inTableColumn(None, &col);
            }
        }
    }
}

fn apply_model_sort_indicator(s: &AppState, table: &NSTableView, tag: isize) {
    let sort: Option<&(String, bool)> = match tag {
        T_EXP => Some(&s.budget.exp_sort),
        T_INC => Some(&s.budget.inc_sort),
        T_INV => Some(&s.budget.inv_sort),
        T_SNAP => Some(&s.budget.snap_sort),
        T_MONTHLY => s.budget.month_sort.as_ref(),
        _ => None,
    };
    if let Some((id, asc)) = sort {
        apply_sort_indicator(table, id, *asc);
    }
}

fn build_center_message(
    mtm: Mtm,
    title: &str,
    sub: Option<&str>,
    detail: Option<&str>,
    target: &UiTarget,
    refs: &mut BuiltRefs,
) -> Retained<NSView> {
    let v = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 900.0, 600.0));
    let box_v = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(280.0, 220.0, 380.0, 170.0));
    box_v.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewMinXMargin
            | NSAutoresizingMaskOptions::ViewMaxXMargin
            | NSAutoresizingMaskOptions::ViewMinYMargin
            | NSAutoresizingMaskOptions::ViewMaxYMargin,
    );
    let t = heading(mtm, title, 20.0);
    t.setAlignment(NSTextAlignment::Center);
    t.setFrame(rect(0.0, 120.0, 380.0, 26.0));
    box_v.addSubview(&t);
    if let Some(sub) = sub {
        let s = secondary(mtm, sub, 13.0);
        s.setAlignment(NSTextAlignment::Center);
        s.setFrame(rect(0.0, 94.0, 380.0, 20.0));
        box_v.addSubview(&s);
    }
    if let Some(d) = detail {
        let dl = label_center(mtm, d, 12.0, &NSColor::systemRedColor(), unsafe {
            NSFontWeightRegular
        });
        dl.setFrame(rect(10.0, 36.0, 360.0, 40.0));
        dl.cell().unwrap().setWraps(true);
        box_v.addSubview(&dl);
        refs.add_label("auth.error", &dl);
    }
    let b = button(mtm, "Retry / Sign In", CMD_LOGIN_SUBMIT, target);
    b.setFrameSize(NSSize {
        width: 150.0,
        height: 28.0,
    });
    b.setFrameOrigin(NSPoint { x: 115.0, y: 0.0 });
    b.setHidden(true);
    box_v.addSubview(&b);
    v.addSubview(&box_v);
    v
}

fn build_login_view(s: &AppState, target: &UiTarget, refs: &mut BuiltRefs) -> Retained<NSView> {
    let mtm = s.mtm;
    let v = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 900.0, 600.0));
    let box_v = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(300.0, 180.0, 320.0, 270.0));
    box_v.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewMinXMargin
            | NSAutoresizingMaskOptions::ViewMaxXMargin
            | NSAutoresizingMaskOptions::ViewMinYMargin
            | NSAutoresizingMaskOptions::ViewMaxYMargin,
    );

    let denied = s.auth.phase == AuthPhase::Denied;
    let t = title_label(
        mtm,
        if denied {
            "Access Restricted"
        } else {
            "Sign in to Sam Apps"
        },
    );
    t.setFrame(rect(0.0, 230.0, 320.0, 28.0));
    box_v.addSubview(&t);

    if denied {
        let msg = s
            .auth
            .error
            .clone()
            .unwrap_or_else(|| "This account does not have access to these sections.".into());
        let l = secondary(mtm, &msg, 13.0);
        l.setFrame(rect(0.0, 160.0, 320.0, 60.0));
        l.cell().unwrap().setWraps(true);
        box_v.addSubview(&l);
        let b = button(
            mtm,
            "Sign Out and Use Another Account",
            CMD_SIGN_OUT,
            target,
        );
        b.setFrame(rect(0.0, 110.0, 260.0, 28.0));
        box_v.addSubview(&b);
    } else {
        let sub = secondary(
            mtm,
            "Uses the same Supabase account as the web apps and sam CLI.",
            11.5,
        );
        sub.setFrame(rect(0.0, 204.0, 320.0, 20.0));
        box_v.addSubview(&sub);
        let email_l = secondary(mtm, "Email", 12.0);
        email_l.setFrame(rect(0.0, 168.0, 320.0, 18.0));
        box_v.addSubview(&email_l);
        let ef = text_field(
            mtm,
            &s.auth.email_input,
            "you@example.com",
            320.0,
            TF_LOGIN_EMAIL,
            target,
        );
        ef.setFrame(rect(0.0, 140.0, 320.0, 25.0));
        box_v.addSubview(&ef);
        let pw_l = secondary(mtm, "Password", 12.0);
        pw_l.setFrame(rect(0.0, 106.0, 320.0, 18.0));
        box_v.addSubview(&pw_l);
        let pf = secure_field(
            mtm,
            &s.auth.password_input,
            "Password",
            320.0,
            TF_LOGIN_PASSWORD,
            target,
        );
        pf.setFrame(rect(0.0, 78.0, 320.0, 25.0));
        pf.setTag(TF_LOGIN_PASSWORD);
        box_v.addSubview(&pf);

        let b = default_button(mtm, "Sign In", CMD_LOGIN_SUBMIT, target);
        b.setFrame(rect(185.0, 28.0, 135.0, 28.0));
        b.setEnabled(!s.auth.busy);
        box_v.addSubview(&b);
        refs.add_button("auth.signin", &b);

        let err_text = s
            .auth
            .error
            .clone()
            .or_else(|| s.auth.info.clone())
            .unwrap_or_default();
        let err_col = if s.auth.error.is_some() {
            NSColor::systemRedColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        let err_l = label(mtm, &err_text, 11.5, &err_col, unsafe {
            NSFontWeightRegular
        });
        err_l.setFrame(rect(0.0, 0.0, 320.0, 26.0));
        err_l.cell().unwrap().setWraps(true);
        box_v.addSubview(&err_l);
        refs.add_label("auth.error", &err_l);
    }

    v.addSubview(&box_v);
    v
}

pub fn status_strings(s: &AppState) -> (String, String) {
    let left = match s.selected {
        LeafId::IcCounter | LeafId::IcTravel => {
            if s.ic.saving {
                "Saving…".into()
            } else if s.ic.dirty() {
                "Unsaved changes".into()
            } else if s.ic.loading {
                "Loading…".into()
            } else {
                format!("Last recorded date · {}", s.ic.last_recorded_display())
            }
        }
        LeafId::BudgetDash => s
            .budget
            .status
            .clone()
            .unwrap_or_else(|| "Budget synced with Supabase".into()),
        LeafId::BudgetExp => {
            let total: f64 = s.filtered_expenses().iter().map(|e| e.amount).sum();
            format!(
                "{} of {} expenses · Selected {} · Filtered total {}",
                chrome_fmt_int(s.filtered_expenses().len() as i64),
                chrome_fmt_int(s.budget.data.expenses.len() as i64),
                chrome_fmt_int(s.budget.exp_sel.len() as i64),
                sam_desktop_core::budget::format_cad(total)
            )
        }
        LeafId::BudgetInc => {
            let total: f64 = s.filtered_incomes().iter().map(|i| i.amount).sum();
            format!(
                "{} of {} income entries · Selected {} · Filtered total {}",
                chrome_fmt_int(s.filtered_incomes().len() as i64),
                chrome_fmt_int(s.budget.data.incomes.len() as i64),
                chrome_fmt_int(s.budget.inc_sel.len() as i64),
                sam_desktop_core::budget::format_cad(total)
            )
        }
        LeafId::BudgetInv => {
            let total: f64 = s
                .budget
                .data
                .investments
                .iter()
                .map(|i| i.cad_value())
                .sum();
            format!(
                "{} holdings · Total {}",
                chrome_fmt_int(s.budget.data.investments.len() as i64),
                sam_desktop_core::budget::format_cad(total)
            )
        }
        LeafId::BudgetFire => {
            if s.budget.fire.mc_running {
                "Running Monte Carlo simulation…".into()
            } else {
                "FIRE projection · real (inflation-adjusted) dollars".into()
            }
        }
        LeafId::RsaGear => {
            if s.gear.ui.saving {
                "正在自动保存…".into()
            } else if gear_dirty(s) {
                "未保存的修改（自动保存即将开始）".into()
            } else if s.gear.ui.save_failure.is_some() {
                "保存失败 · 修改后自动重试".into()
            } else {
                "已自动保存".into()
            }
        }
        LeafId::RsaJson => json_status_left(s),
    };
    let right = s
        .auth
        .email
        .clone()
        .map(|e| format!("Signed in as {e}"))
        .unwrap_or_default();
    (left, right)
}

fn gear_dirty(s: &AppState) -> bool {
    match (&s.gear.ui.draft, &s.gear.ui.saved) {
        (Some(d), Some(sv)) => d != sv,
        (Some(_), None) => true,
        _ => false,
    }
}

fn json_status_left(s: &AppState) -> String {
    if let Some((ok, msg)) = &s.json.status {
        if *ok {
            return msg.clone();
        }
    }
    if s.json.dirty {
        match serde_json::from_str::<serde_json::Value>(&s.json.text) {
            Ok(_) => format!("Valid JSON · {} bytes · Modified", s.json.text.len()),
            Err(e) => format!("Invalid JSON: {e}"),
        }
    } else if s.json.loading {
        "Loading JSON…".into()
    } else {
        format!("JSON document · {} bytes", s.json.text.len())
    }
}

use objc2_app_kit::{NSFontWeightRegular, NSFontWeightSemibold};
