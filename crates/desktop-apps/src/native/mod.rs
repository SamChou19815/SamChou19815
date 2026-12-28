use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::sel;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSAutoresizingMaskOptions, NSControl, NSEvent,
    NSMenu, NSMenuItem, NSModalResponseCancel, NSModalResponseOK, NSOutlineView,
    NSSegmentedControl, NSTableColumn, NSTableView, NSTextAlignment, NSTextDidChangeNotification,
    NSTextField, NSTextView, NSToolbarItem, NSWindow,
};
use objc2_foundation::{
    MainThreadMarker, NSIndexSet, NSNotification, NSNotificationCenter, NSPoint, NSSize, NSString,
    NSTimer,
};

use sam_desktop_core::budget::RangePreset;
use sam_desktop_core::in_canada::{build_stops, compute_progress};
use serde_json::Value;

mod budget_ui;
mod gear_ui;
mod ic_ui;
mod ids;
mod json_ui;
mod kit;
mod objc;
mod shell;
mod state;

use budget_ui::*;
use gear_ui::*;
use ids::*;
use json_ui::*;
use kit::*;
use objc::{make_menu, make_menu_item, target_as_any, CanvasView, MenuTableView, UiTarget};
use shell::*;
use state::*;

thread_local! {
    static APP: RefCell<Option<Rc<RefCell<AppState>>>> = const { RefCell::new(None) };
    static TARGET_OBJ: RefCell<Option<Retained<UiTarget>>> = const { RefCell::new(None) };
    static TIMERS: RefCell<Vec<Retained<AnyObject>>> = const { RefCell::new(Vec::new()) };
    static ALLOW_CLOSE: Cell<bool> = const { Cell::new(false) };
    static CLOSE_AFTER_SAVE: Cell<bool> = const { Cell::new(false) };
    static SCREENSHOT: RefCell<Option<(PathBuf, f64, f64)>> = const { RefCell::new(None) };
    static START_TIME: Cell<f64> = const { Cell::new(0.0) };
    static SHOT_ACT_AT: Cell<f64> = const { Cell::new(0.0) };
    static PENDING_TOP_SCROLLS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static IN_TICK: Cell<bool> = const { Cell::new(false) };
}

fn now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn app_rc() -> Rc<RefCell<AppState>> {
    APP.with(|a| a.borrow().clone().expect("AppState initialized"))
}

fn target_obj() -> Retained<UiTarget> {
    TARGET_OBJ.with(|t| t.borrow().clone().expect("UiTarget initialized"))
}

fn mtm() -> Mtm {
    unsafe { Mtm::new_unchecked() }
}

pub fn with_app_imm<R>(f: impl FnOnce(&AppState) -> R) -> Option<R> {
    let rc = APP.with(|a| a.borrow().clone())?;
    let b = rc.try_borrow().ok()?;
    Some(f(&b))
}

pub fn run_event(f: impl FnOnce(&mut AppState) -> Effects) {
    let rc = app_rc();
    let eff = {
        let mut s = rc.borrow_mut();
        s.bump_version();
        f(&mut s)
    };
    apply_effects(&eff);
}

// ── Table model access & cell construction ────────────────────────────────────

pub fn data_for_table(s: &AppState, tag: isize) -> TableData {
    if budget_ui::table_columns(tag).is_some() {
        return budget_ui::table_data(s, tag);
    }
    if gear_ui::table_columns(tag).is_some() {
        return gear_ui::table_data(s, tag);
    }
    TableData::default()
}

pub fn table_data_cached(s: &AppState, tag: isize) -> Rc<TableData> {
    let version = s.data_version;
    if let Some((v, td)) = s.table_cache.borrow().get(&tag) {
        if *v == version {
            return td.clone();
        }
    }
    let td = Rc::new(data_for_table(s, tag));
    s.table_cache
        .borrow_mut()
        .insert(tag, (version, td.clone()));
    td
}

pub fn table_data_rc(s: &AppState, tag: isize) -> Rc<TableData> {
    table_data_cached(s, tag)
}

fn table_columns_for_tag(tag: isize) -> &'static [ColDef] {
    budget_ui::table_columns(tag)
        .or_else(|| gear_ui::table_columns(tag))
        .unwrap_or(&[])
}

pub fn table_row_count(tag: isize) -> isize {
    with_app_imm(|s| table_data_cached(s, tag).rows.len() as isize).unwrap_or(0)
}

pub fn build_table_cell(
    table_view: &NSTableView,
    table_column: Option<&NSTableColumn>,
    row: isize,
) -> Option<Retained<objc2_app_kit::NSView>> {
    if row < 0 {
        return None;
    }
    let tag = table_view.tag();
    let col_id = table_column
        .map(|c| c.identifier().to_string())
        .unwrap_or_default();
    let cols = table_columns_for_tag(tag);
    let col_idx = cols.iter().position(|c| c.id == col_id).unwrap_or(0);
    let align = cols
        .get(col_idx)
        .map(|c| c.align)
        .unwrap_or(NSTextAlignment::Left);
    let col_w = table_column.map(|c| c.width()).unwrap_or(100.0).max(30.0);

    let cell = with_app_imm(|s| {
        let td = table_data_cached(s, tag);
        td.rows
            .get(row as usize)
            .and_then(|r| r.get(col_idx))
            .cloned()
    })
    .flatten();
    let cell = cell?;
    let selected = table_view.isRowSelected(row);

    let m = mtm();
    let view: Retained<objc2_app_kit::NSView> = match cell {
        kit::Cell::Text {
            text,
            tone,
            semibold,
            mono,
        } => {
            let l = NSTextField::labelWithString(&ns(&text), m);
            let f = if mono {
                tabular_font(12.0)
            } else if semibold {
                semibold_font(12.5)
            } else {
                regular_font(12.5)
            };
            l.setFont(Some(&f));
            l.setAlignment(align);
            l.setTextColor(Some(&tone.color()));
            l.setFrame(rect(6.0, 2.0, (col_w - 12.0).max(16.0), 20.0));
            l.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            let cv = objc2_app_kit::NSTableCellView::initWithFrame(
                m.alloc::<objc2_app_kit::NSTableCellView>(),
                rect(0.0, 0.0, col_w, 24.0),
            );
            cv.addSubview(&l);
            unsafe { cv.setTextField(Some(&l)) };
            let _ = selected;
            autorelease_to_view(cv)
        }
        kit::Cell::Check { on, cmd_tag, .. } => {
            let target = target_obj();
            let b = checkbox(m, "", on, cmd_tag, &target);
            b.setFrameSize(NSSize {
                width: 20.0,
                height: 20.0,
            });
            let holder =
                objc2_app_kit::NSView::initWithFrame(m.alloc(), rect(0.0, 0.0, col_w, 24.0));
            b.setFrameOrigin(NSPoint {
                x: ((col_w - 20.0) / 2.0).max(2.0),
                y: 2.0,
            });
            holder.addSubview(&b);
            holder
        }
    };
    Some(view)
}

// ── Selection / sort / context menu handlers called by UiTarget ───────────────

pub fn on_table_selection_changed(notification: &NSNotification) {
    if let Some(true) = with_app_imm(|s| s.suppress_selection.get()) {
        return;
    }
    let Some(obj) = notification.object() else {
        return;
    };
    let Some(table) = obj.downcast_ref::<NSTableView>() else {
        return;
    };
    let tag = table.tag();
    let selected_rows: Vec<usize> = (0..table.numberOfRows().max(0))
        .filter(|i| table.isRowSelected(*i))
        .map(|i| i as usize)
        .collect();
    run_event(|s| {
        let td = table_data_cached(s, tag);
        let ids: Vec<String> = selected_rows
            .iter()
            .filter_map(|i| td.ids.get(*i))
            .filter(|id| !id.is_empty())
            .cloned()
            .collect();
        let mut eff = Effects::default();
        match tag {
            T_EXP => s.budget.exp_sel = ids.into_iter().collect(),
            T_INC => s.budget.inc_sel = ids.into_iter().collect(),
            T_INV => {
                let first = ids.into_iter().next();
                if first != s.budget.inv_selected {
                    s.budget.inv_selected = first;
                    eff.reload_tables.insert(T_SNAP);
                    eff.refresh_labels = true;
                }
            }
            T_GEAR_LIST => s.gear.sel_gear_id = ids.into_iter().next(),
            _ => {}
        }
        eff
    });
}

pub fn on_table_sort(table_view: &NSTableView) {
    let tag = table_view.tag();
    let sds = table_view.sortDescriptors();
    if sds.count() == 0 {
        return;
    }
    let first = sds.objectAtIndex(0);
    let key = first.key().map(|k| k.to_string()).unwrap_or_default();
    let asc = first.ascending();
    run_event(|s| {
        match tag {
            T_MONTHLY => s.budget.month_sort = Some((key, asc)),
            T_EXP => s.budget.exp_sort = (key, asc),
            T_INC => s.budget.inc_sort = (key, asc),
            T_INV => s.budget.inv_sort = (key, asc),
            T_SNAP => s.budget.snap_sort = (key, asc),
            _ => {}
        }
        let mut eff = Effects::default();
        eff.reload_tables.insert(tag);
        eff
    });
}

fn selected_table_ids(tag: isize) -> Vec<String> {
    with_app_imm(|s| {
        let mut ids = Vec::new();
        if let Some(ui) = &s.ui {
            if let Some(t) = ui.tables.get(&tag) {
                let td = table_data_cached(s, tag);
                for i in 0..t.numberOfRows().max(0) {
                    if t.isRowSelected(i) {
                        if let Some(id) = td.ids.get(i as usize) {
                            if !id.is_empty() {
                                ids.push(id.clone());
                            }
                        }
                    }
                }
            }
        }
        ids
    })
    .unwrap_or_default()
}

fn menu_item_with_payload(
    m: Mtm,
    title: &str,
    cmd: isize,
    payload: &str,
    target: &UiTarget,
) -> Retained<NSMenuItem> {
    let item = make_menu_item(m, title, Some(sel!(menuCommand:)), "", Some(target));
    item.setTag(cmd);
    if !payload.is_empty() {
        let obj = ns(payload);
        unsafe { item.setRepresentedObject(Some(as_any(&*obj))) };
    }
    item
}

pub fn on_table_context_menu(table: &MenuTableView, event: &NSEvent) -> Option<Retained<NSMenu>> {
    let pt = table.convertPoint_fromView(event.locationInWindow(), None);
    let row = table.rowAtPoint(pt);
    if row < 0 {
        return None;
    }
    if !table.isRowSelected(row) {
        let idxs = NSIndexSet::indexSetWithIndex(row as usize);
        table.selectRowIndexes_byExtendingSelection(&idxs, false);
    }
    let tag = table.tag();
    let row_id = with_app_imm(|s| table_data_cached(s, tag).ids.get(row as usize).cloned())
        .flatten()
        .unwrap_or_default();
    let m = mtm();
    let target = target_obj();
    let menu = make_menu(m, "");

    match tag {
        T_EXP | T_INC => {
            let is_inc = tag == T_INC;
            let payload = format!("{tag}:{row_id}");
            menu.addItem(&menu_item_with_payload(
                m,
                "Edit…",
                CTX_ROW_OPEN_EDIT,
                &payload,
                &target,
            ));
            menu.addItem(&menu_item_with_payload(
                m,
                "Duplicate…",
                CTX_LEDGER_DUPLICATE,
                &payload,
                &target,
            ));
            menu.addItem(&menu_item_with_payload(
                m,
                "Copy Row as TSV",
                CTX_LEDGER_COPY_ROW,
                &payload,
                &target,
            ));
            menu.addItem(&NSMenuItem::separatorItem(m));
            menu.addItem(&menu_item_with_payload(
                m,
                "Copy All Filtered as TSV",
                if is_inc {
                    LEDGER_COPY_INC
                } else {
                    LEDGER_COPY_EXP
                },
                "",
                &target,
            ));
            let del_label = if selected_table_ids(tag).len() > 1 {
                format!("Delete {} Selected Rows", selected_table_ids(tag).len())
            } else {
                "Delete…".into()
            };
            menu.addItem(&menu_item_with_payload(
                m,
                &del_label,
                if is_inc {
                    LEDGER_DEL_INC
                } else {
                    LEDGER_DEL_EXP
                },
                "",
                &target,
            ));
            Some(menu)
        }
        T_INV => {
            let payload = format!("{tag}:{row_id}");
            menu.addItem(&menu_item_with_payload(
                m,
                "Edit Holding…",
                CTX_INV_EDIT_ONE,
                &payload,
                &target,
            ));
            menu.addItem(&menu_item_with_payload(
                m,
                "Add Snapshot…",
                CTX_INV_ADD_SNAP,
                &payload,
                &target,
            ));
            menu.addItem(&NSMenuItem::separatorItem(m));
            menu.addItem(&menu_item_with_payload(
                m,
                "Delete Holding…",
                CTX_INV_DEL_ONE,
                &payload,
                &target,
            ));
            Some(menu)
        }
        T_SNAP => {
            let payload = format!("{tag}:{row_id}");
            menu.addItem(&menu_item_with_payload(
                m,
                "Edit Snapshot…",
                CTX_SNAP_EDIT_ONE,
                &payload,
                &target,
            ));
            menu.addItem(&menu_item_with_payload(
                m,
                "Delete Snapshot…",
                CTX_SNAP_DEL_ONE,
                &payload,
                &target,
            ));
            Some(menu)
        }
        T_GEAR_LIST => {
            let payload = row_id.clone();
            menu.addItem(&menu_item_with_payload(
                m,
                "Toggle 穿戴",
                CTX_GEAR_TOGGLE_WORN,
                &payload,
                &target,
            ));
            menu.addItem(&menu_item_with_payload(
                m,
                "编辑装备…",
                CTX_GEAR_EDIT_ONE,
                &payload,
                &target,
            ));
            menu.addItem(&NSMenuItem::separatorItem(m));
            menu.addItem(&menu_item_with_payload(
                m,
                "删除装备…",
                CTX_GEAR_DEL_ONE,
                &payload,
                &target,
            ));
            Some(menu)
        }
        _ => None,
    }
}

pub fn on_double_click(sender: Option<&AnyObject>) {
    let Some(s_obj) = sender else { return };
    let Some(table) = s_obj.downcast_ref::<NSTableView>() else {
        return;
    };
    let row = table.clickedRow();
    if row < 0 {
        return;
    }
    let tag = table.tag();
    let rid = with_app_imm(|s| table_data_cached(s, tag).ids.get(row as usize).cloned())
        .flatten()
        .unwrap_or_default();
    let app = app_rc();
    let target = target_obj();
    match tag {
        T_EXP | T_INC => open_ledger_sheet(&app, &target, tag == T_INC, Some(rid), false),
        T_INV => open_inv_sheet(&app, &target, Some(rid)),
        T_SNAP => open_snap_sheet(&app, &target, Some(rid)),
        T_GEAR_LIST => {
            open_gear_sheet(&app, &target, Some(rid), None);
            request_full_gear_refresh();
        }
        _ => {}
    }
}

pub fn on_menu_item_action(sender: Option<&AnyObject>) {
    let tag = sender_tag(sender);
    let payload = sender.and_then(|s| {
        s.downcast_ref::<NSMenuItem>()
            .and_then(|m| m.representedObject())
            .and_then(|o| o.downcast_ref::<NSString>().map(|s| s.to_string()))
    });
    if tag >= 8000 {
        handle_context_command(tag, payload);
    } else {
        on_command_tag(tag, sender);
    }
}

fn handle_context_command(tag: isize, payload: Option<String>) {
    let app = app_rc();
    let target = target_obj();
    let payload = payload.unwrap_or_default();
    let (tt_str, rid) = payload
        .split_once(':')
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .unwrap_or_else(|| (String::new(), payload.clone()));
    let tt: isize = tt_str.parse().unwrap_or(0);
    match tag {
        CTX_ROW_OPEN_EDIT => match tt {
            T_EXP => open_ledger_sheet(&app, &target, false, Some(rid), false),
            T_INC => open_ledger_sheet(&app, &target, true, Some(rid), false),
            _ => {}
        },
        CTX_LEDGER_DUPLICATE => match tt {
            T_EXP => open_ledger_sheet(&app, &target, false, Some(rid), true),
            T_INC => open_ledger_sheet(&app, &target, true, Some(rid), true),
            _ => {}
        },
        CTX_LEDGER_COPY_ROW => {
            let text = with_app_imm(|s| {
                if tt == T_EXP {
                    s.budget
                        .data
                        .expenses
                        .iter()
                        .find(|e| e.id == rid)
                        .map(|e| {
                            format!(
                                "{}\t{}\t{}\t{}\t{}",
                                e.date,
                                e.name,
                                e.category,
                                e.amount,
                                e.notes.clone().unwrap_or_default()
                            )
                        })
                } else {
                    s.budget.data.incomes.iter().find(|i| i.id == rid).map(|i| {
                        format!(
                            "{}\t{}\t{}\t{}\t{}",
                            i.date,
                            i.name,
                            i.source.clone().unwrap_or_default(),
                            i.amount,
                            i.notes.clone().unwrap_or_default()
                        )
                    })
                }
            })
            .flatten();
            if let Some(t) = text {
                copy_string_to_pasteboard(&t);
            }
        }
        CTX_INV_EDIT_ONE => open_inv_sheet(&app, &target, Some(rid)),
        CTX_INV_ADD_SNAP => {
            run_event(|s| {
                s.budget.inv_selected = Some(rid);
                Effects::default()
            });
            open_snap_sheet(&app, &target, None);
        }
        CTX_INV_DEL_ONE => delete_rows_by_id_imm(&app, "investments", vec![rid], "holding"),
        CTX_SNAP_EDIT_ONE => open_snap_sheet(&app, &target, Some(rid)),
        CTX_SNAP_DEL_ONE => {
            delete_rows_by_id_imm(&app, "investment_snapshots", vec![rid], "snapshot")
        }
        CTX_GEAR_TOGGLE_WORN => {
            run_event(|s| {
                if let Some(d) = s.gear.ui.draft.clone() {
                    let mut view = sam_desktop_core::wwm::types::set_view(
                        &d,
                        sam_desktop_core::wwm::types::active_set(&d),
                    );
                    if let Some(g) = view.gears.iter_mut().find(|g| g.id == rid) {
                        g.equipped = !g.equipped;
                    }
                    sam_desktop_core::wwm::types::enforce_single_equipped(
                        &mut view.gears,
                        Some(&rid),
                    );
                    let next = sam_desktop_core::wwm::types::apply_set_view(
                        &d,
                        &sam_desktop_core::wwm::types::active_set(&d).id,
                        &view,
                    );
                    s.gear.ui.draft = Some(next);
                    s.gear.ui.last_edit = std::time::Instant::now();
                }
                Effects {
                    refresh_labels: true,
                    ..Effects::default()
                }
            });
            refresh_tables_only(&[T_GEAR_LIST]);
        }
        CTX_GEAR_EDIT_ONE => {
            open_gear_sheet(&app, &target, Some(rid), None);
            request_full_gear_refresh();
        }
        CTX_GEAR_DEL_ONE => {
            delete_gear_with_confirm(&app, &rid);
            request_full_gear_refresh();
        }
        _ => {}
    }
}

fn delete_rows_by_id_imm(
    app: &Rc<RefCell<AppState>>,
    table: &'static str,
    ids: Vec<String>,
    noun: &str,
) {
    if ids.is_empty() {
        return;
    }
    let (m, client) = {
        let s = app.borrow();
        (s.mtm, s.auth.client.clone())
    };
    if !confirm(
        m,
        &format!("Delete {} {noun}?", ids.len()),
        "This cannot be undone.",
        "Delete",
        true,
    ) {
        return;
    }
    if let Some(client) = client {
        start_budget_op(async move {
            client
                .delete(
                    table,
                    &format!("id={}", sam_desktop_core::budget::in_ids_query(&ids)),
                )
                .await
                .map_err(|e| sam_desktop_core::budget::friendly_mutation_error(&e.to_string()))?;
            Ok("Deleted.".into())
        });
    }
}

// ── Main action dispatch (controls, toolbar, menu bar) ───────────────────────

fn sender_tag(sender: Option<&AnyObject>) -> isize {
    let Some(s) = sender else { return 0 };
    if let Some(c) = s.downcast_ref::<NSControl>() {
        return c.tag();
    }
    if let Some(t) = s.downcast_ref::<NSToolbarItem>() {
        return t.tag();
    }
    if let Some(m) = s.downcast_ref::<NSMenuItem>() {
        return m.tag();
    }
    0
}

pub fn on_action(sender: Option<&AnyObject>) {
    let tag = sender_tag(sender);
    // Modal session buttons first
    if tag == CMD_SHEET_OK {
        NSApplication::sharedApplication(mtm()).stopModalWithCode(NSModalResponseOK);
        return;
    }
    if tag == CMD_SHEET_CANCEL {
        NSApplication::sharedApplication(mtm()).stopModalWithCode(NSModalResponseCancel);
        return;
    }
    on_command_tag(tag, sender);
}

fn on_command_tag(tag: isize, sender: Option<&AnyObject>) {
    let app = app_rc();
    let target = target_obj();

    if let Some((table_tag, row)) = decode_check_tag(tag) {
        if table_tag == T_GEAR_LIST {
            run_event(|s| {
                gear_ui::toggle_gear_worn_row(s, row);
                let mut eff = Effects::default();
                eff.reload_tables.insert(T_GEAR_LIST);
                eff.refresh_labels = true;
                eff
            });
        }
        return;
    }

    match tag {
        CMD_SHEET_OK | CMD_SHEET_CANCEL => return,
        CMD_SIGN_OUT => {
            let client = with_app_imm(|s| s.auth.client.clone()).flatten();
            start_sign_out(client);
            run_event(|s| {
                s.auth = AuthModel::default();
                s.auth.phase = AuthPhase::SignedOut;
                Effects {
                    sidebar: true,
                    toolbar: true,
                    rebuild_content: true,
                    refresh_labels: true,
                    ..Effects::default()
                }
            });
            return;
        }
        CMD_REFRESH => {
            match s_selected() {
                LeafId::IcCounter | LeafId::IcTravel => {
                    start_ic_reload();
                }
                LeafId::BudgetDash
                | LeafId::BudgetExp
                | LeafId::BudgetInc
                | LeafId::BudgetInv
                | LeafId::BudgetFire => {
                    reload_budget_data();
                }
                LeafId::RsaGear => {
                    let g = app_rc();
                    let client = g.borrow().auth.client.clone();
                    if let Some(client) = client {
                        let gen = {
                            let mut s = g.borrow_mut();
                            s.gear.ui.load_gen = s.gear.ui.load_gen.wrapping_add(1);
                            s.gear.ui.loading = true;
                            s.gear.ui.load_gen
                        };
                        state::start_gear_load(&client, gen);
                        apply_label_updates_only();
                    }
                }
                LeafId::RsaJson => {
                    run_event(|s| {
                        json_ui::reload_json(s);
                        Effects {
                            refresh_labels: true,
                            ..Effects::default()
                        }
                    });
                }
            }
            return;
        }
        CMD_SAVE => {
            match s_selected() {
                LeafId::IcCounter | LeafId::IcTravel => {
                    trigger_ic_save();
                }
                LeafId::RsaJson => {
                    let started = run_event_bool(json_ui::save_json);
                    let _ = started;
                    apply_label_updates_only();
                }
                LeafId::RsaGear => {
                    trigger_gear_save_now();
                }
                _ => {}
            }
            return;
        }
        CMD_LOGIN_SUBMIT => {
            trigger_login();
            return;
        }
        TF_LOGIN_PASSWORD | TF_LOGIN_EMAIL => {
            // Return key pressed inside text field fires action with its tag
            trigger_login();
            return;
        }
        LEDGER_ADD_EXP => {
            open_ledger_sheet(&app, &target, false, None, false);
            return;
        }
        LEDGER_ADD_INC => {
            open_ledger_sheet(&app, &target, true, None, false);
            return;
        }
        LEDGER_EDIT_EXP | LEDGER_EDIT_INC => {
            let is_inc = tag == LEDGER_EDIT_INC;
            let t_tag = if is_inc { T_INC } else { T_EXP };
            let mut sel = selected_table_ids(t_tag);
            if sel.is_empty() {
                sel = with_app_imm(|s| {
                    if is_inc {
                        s.budget.inc_sel.iter().next_back().cloned()
                    } else {
                        s.budget.exp_sel.iter().next_back().cloned()
                    }
                })
                .flatten()
                .into_iter()
                .collect();
            }
            if let Some(id) = sel.first().cloned() {
                open_ledger_sheet(&app, &target, is_inc, Some(id), false);
            } else {
                let m = mtm();
                alert_ok(
                    m,
                    "Select a row",
                    "Select a row in the table first (or double-click a row to edit it).",
                    "OK",
                );
            }
            return;
        }
        LEDGER_BULK_EXP => {
            open_bulk_import_sheet(&app, &target, false);
            return;
        }
        LEDGER_BULK_INC => {
            open_bulk_import_sheet(&app, &target, true);
            return;
        }
        LEDGER_BEDIT_EXP => {
            open_bulk_edit_sheet(&app, &target, false);
            return;
        }
        LEDGER_BEDIT_INC => {
            open_bulk_edit_sheet(&app, &target, true);
            return;
        }
        LEDGER_DEL_EXP | LEDGER_DEL_INC => {
            let is_inc = tag == LEDGER_DEL_INC;
            let mut ids = selected_table_ids(if is_inc { T_INC } else { T_EXP });
            if ids.is_empty() {
                ids = with_app_imm(|s| {
                    if is_inc {
                        s.budget.inc_sel.iter().cloned().collect()
                    } else {
                        s.budget.exp_sel.iter().cloned().collect()
                    }
                })
                .unwrap_or_default();
            }
            delete_ledger_rows(&app, is_inc, ids);
            return;
        }
        LEDGER_COPY_EXP => {
            let s = app.borrow();
            copy_ledger_tsv(&s, false);
            drop(s);
            return;
        }
        LEDGER_COPY_INC => {
            let s = app.borrow();
            copy_ledger_tsv(&s, true);
            drop(s);
            return;
        }
        INV_ADD => {
            open_inv_sheet(&app, &target, None);
            return;
        }
        INV_EDIT => {
            let mut sel = selected_table_ids(T_INV);
            if sel.is_empty() {
                sel = with_app_imm(|s| s.budget.inv_selected.clone())
                    .flatten()
                    .into_iter()
                    .collect();
            }
            if let Some(id) = sel.first().cloned() {
                open_inv_sheet(&app, &target, Some(id));
            } else {
                alert_ok(
                    mtm(),
                    "No holding selected",
                    "Select a holding to edit.",
                    "OK",
                );
            }
            return;
        }
        INV_DEL => {
            let mut ids = selected_table_ids(T_INV);
            if ids.is_empty() {
                ids = with_app_imm(|s| s.budget.inv_selected.clone())
                    .flatten()
                    .into_iter()
                    .collect();
            }
            delete_rows_by_id_imm(&app, "investments", ids, "holding(s)");
            return;
        }
        INV_BULK => {
            open_mass_value_sheet(&app, &target);
            return;
        }
        INV_MASS => {
            open_mass_value_sheet(&app, &target);
            return;
        }
        SNAP_ADD => {
            open_snap_sheet(&app, &target, None);
            return;
        }
        SNAP_EDIT => {
            if let Some(sid) = selected_table_ids(T_SNAP).first().cloned() {
                open_snap_sheet(&app, &target, Some(sid));
            } else {
                alert_ok(
                    mtm(),
                    "No snapshot selected",
                    "Select a snapshot in the bottom table to edit.",
                    "OK",
                );
            }
            return;
        }
        SNAP_DEL => {
            let ids = selected_table_ids(T_SNAP);
            delete_rows_by_id_imm(&app, "investment_snapshots", ids, "snapshot(s)");
            return;
        }
        9000 => {
            navigate_to_leaf(LeafId::BudgetDash);
            return;
        }
        9001 => {
            navigate_to_leaf(LeafId::IcCounter);
            return;
        }
        9002 => {
            navigate_to_leaf(LeafId::RsaGear);
            return;
        }
        GEAR_ADD | GEAR_EDIT | GEAR_DEL | GEAR_SET_RENAME | GEAR_SET_DEL | GEAR_TARGET_MATRIX
        | GEAR_PANEL_SHEET | PANEL_RESET_COMMAND => {
            handle_gear_modal_command(&app, tag, &target);
            request_full_gear_refresh();
            return;
        }
        _ => {}
    }

    // Gear live preview tags inside gear edit modal sheet
    if (GS_FORM_EVENT_BASE..GS_FORM_EVENT_BASE + 40).contains(&tag) {
        update_gear_sheet_preview(&app);
        return;
    }

    // Non-modal actions via run_event
    if tag == BUD_RANGE_SEG {
        let idx = sender
            .and_then(|o| o.downcast_ref::<NSSegmentedControl>())
            .map(|s| s.selectedSegment())
            .unwrap_or(3);
        run_event(|s| {
            use RangePreset::*;
            s.budget.range_preset = match idx {
                0 => Month,
                1 => M3,
                2 => M6,
                4 => Ytd,
                5 => All,
                6 => Custom,
                _ => M12,
            };
            Effects {
                refresh_labels: true,
                reload_tables: BTreeSet::from([T_MONTHLY]),
                ..Effects::default()
            }
        });
        return;
    }

    run_event(|s| {
        if tag == BUD_VIEW_SEG {
            let idx = sender
                .and_then(|o| o.downcast_ref::<NSSegmentedControl>())
                .map(|s| s.selectedSegment())
                .unwrap_or(0);
            s.budget.monthly_chart = idx == 1;
            return Effects {
                rebuild_content: true,
                refresh_labels: true,
                ..Effects::default()
            };
        }
        if tag == BUD_APPLY_CUSTOM {
            if sam_desktop_core::date::parse_date(&s.budget.custom_start).is_some()
                && sam_desktop_core::date::parse_date(&s.budget.custom_end).is_some()
            {
                s.budget.range_preset = RangePreset::Custom;
                return Effects {
                    toolbar: true,
                    rebuild_content: true,
                    refresh_labels: true,
                    ..Effects::default()
                };
            } else {
                s.budget.status = Some("Invalid custom dates — use YYYY-MM-DD.".into());
                return Effects {
                    refresh_labels: true,
                    ..Effects::default()
                };
            }
        }
        if tag == FIRE_VIEW_SEG {
            let idx = sender
                .and_then(|o| o.downcast_ref::<NSSegmentedControl>())
                .map(|s| s.selectedSegment())
                .unwrap_or(0);
            s.budget.fire_chart_view = idx == 0;
            return Effects {
                rebuild_content: true,
                toolbar: true,
                ..Effects::default()
            };
        }
        if tag == FIRE_RESET_DEFAULTS {
            reset_fire_defaults(s);
            start_mc_for_state(s);
            return Effects {
                rebuild_content: true,
                refresh_labels: true,
                ..Effects::default()
            };
        }
        if tag == FIRE_RUN_MC {
            start_mc_for_state(s);
            return Effects {
                refresh_labels: true,
                ..Effects::default()
            };
        }
        if let Some(e) = ic_ui::apply_ic_action(s, tag, sender) {
            return e;
        }
        if let Some(e) = gear_ui::handle_gear_pure_action(s, tag, sender) {
            return e;
        }
        if let Some(e) = json_ui::handle_json_pure_action(s, tag, sender) {
            return e;
        }
        Effects::default()
    });
}

fn run_event_bool(f: impl FnOnce(&mut AppState) -> bool) -> bool {
    let rc = app_rc();
    let mut s = rc.borrow_mut();
    s.bump_version();
    f(&mut s)
}

fn s_selected() -> LeafId {
    with_app_imm(|s| s.selected).unwrap_or(LeafId::IcCounter)
}

fn navigate_to_leaf(leaf: LeafId) {
    run_event(|s| {
        if s.selected != leaf {
            s.selected = leaf;
        }
        if matches!(leaf, LeafId::RsaJson) {
            ensure_json_loaded(s);
        }
        Effects {
            toolbar: true,
            rebuild_content: true,
            refresh_labels: true,
            ..Effects::default()
        }
    });
    if let Some(w) = with_app_imm(|s| s.ui.as_ref().map(|u| u.window.clone())).flatten() {
        w.setTitle(&ns(leaf.label()));
    }
}

fn trigger_login() {
    let (busy, email, pw) = with_app_imm(|s| {
        (
            s.auth.busy,
            s.auth.email_input.clone(),
            s.auth.password_input.clone(),
        )
    })
    .unwrap_or((true, String::new(), String::new()));
    if busy {
        return;
    }
    if email.trim().is_empty() || pw.is_empty() {
        run_event(|s| {
            s.auth.error = Some("Email and password are required.".into());
            Effects {
                refresh_labels: true,
                rebuild_content: true,
                ..Effects::default()
            }
        });
        return;
    }
    run_event(|s| {
        s.auth.busy = true;
        s.auth.error = None;
        s.auth.phase = AuthPhase::Checking;
        Effects {
            rebuild_content: true,
            ..Effects::default()
        }
    });
    start_sign_in(email, pw);
}

fn start_ic_reload() {
    let gen = with_app_imm(|s| s.ic_gen.wrapping_add(1)).unwrap_or(1);
    let client = with_app_imm(|s| s.auth.client.clone()).flatten();
    if let Some(client) = client {
        run_event(|s| {
            s.ic_gen = gen;
            s.ic.loading = true;
            s.ic.load_error = None;
            Effects {
                refresh_labels: true,
                ..Effects::default()
            }
        });
        start_ic_load(&client, gen);
    }
}

fn trigger_ic_save() {
    let info = with_app_imm(|s| {
        (
            s.ic.dirty(),
            s.ic.saving,
            s.ic.draft_text.clone(),
            s.ic.draft_pr.clone(),
            s.auth.client.clone(),
            s.ic_gen,
        )
    });
    let Some((dirty, saving, text, pr, client, gen)) = info else {
        return;
    };
    if !dirty || saving {
        return;
    }
    let Some(client) = client else { return };
    run_event(|s| {
        s.ic.saving = true;
        Effects {
            refresh_labels: true,
            ..Effects::default()
        }
    });
    start_ic_save(&client, gen.wrapping_add(1), text, pr);
}

fn trigger_gear_save_now() {
    let (draft, client) =
        with_app_imm(|s| (s.gear.ui.draft.clone(), s.auth.client.clone())).unwrap_or((None, None));
    if let (Some(draft), Some(client)) = (draft, client) {
        run_event(|s| {
            s.gear.ui.saving = true;
            Effects {
                refresh_labels: true,
                ..Effects::default()
            }
        });
        let gen = with_app_imm(|s| s.gear.ui.load_gen.wrapping_add(1)).unwrap_or(1);
        run_event(|s| {
            s.gear.ui.load_gen = gen;
            Effects::default()
        });
        state::start_gear_save(&client, draft, gen);
    }
}

fn reload_budget_data() {
    let client = with_app_imm(|s| s.auth.client.clone()).flatten();
    if let Some(client) = client {
        run_event(|s| {
            s.budget.loading = true;
            Effects {
                refresh_labels: true,
                ..Effects::default()
            }
        });
        start_budget_load(&client);
    }
}

fn apply_label_updates_only() {
    apply_label_updates_deferred();
}

// ── Text changes ──────────────────────────────────────────────────────────────

pub fn on_text_changed(notification: &NSNotification) {
    let Some(obj) = notification.object() else {
        return;
    };
    if obj.downcast_ref::<objc2_app_kit::NSTextView>().is_some() {
        let tv_ptr = Retained::as_ptr(&obj) as usize;
        let text = obj
            .downcast_ref::<NSTextView>()
            .map(|tv| tv.string().to_string())
            .unwrap_or_default();
        let role = with_app_imm(|s| {
            s.ui.as_ref()
                .and_then(|u| u.text_roles.get(&tv_ptr))
                .cloned()
        })
        .flatten();
        if let Some(role) = role {
            if role == "ic.missing" {
                run_event(|s| {
                    s.ic.draft_text = text;
                    Effects {
                        refresh_labels: true,
                        ..Effects::default()
                    }
                });
            } else if role == "json.text" {
                run_event(|s| {
                    s.json.text = text;
                    s.json.dirty = true;
                    Effects {
                        refresh_labels: true,
                        ..Effects::default()
                    }
                });
            }
        } else {
            budget_ui::update_bulk_preview();
        }
        return;
    }
    if let Some(tf) = obj.downcast_ref::<NSTextField>() {
        let tag = tf.tag();
        let val = tf.stringValue().to_string();
        run_event(|s| {
            handle_text_tag_in_model(s, tag, &val);
            match tag {
                TF_SEARCH_EXP => Effects {
                    reload_tables: BTreeSet::from([T_EXP]),
                    refresh_labels: true,
                    ..Effects::default()
                },
                TF_SEARCH_INC => Effects {
                    reload_tables: BTreeSet::from([T_INC]),
                    refresh_labels: true,
                    ..Effects::default()
                },
                TF_IC_PR_DATE => Effects {
                    refresh_labels: true,
                    ..Effects::default()
                },
                t if (TF_FIRE_BASE..TF_FIRE_BASE + 12).contains(&t) => {
                    let idx = t - TF_FIRE_BASE;
                    set_fire_field(&mut s.budget.fire, idx, val);
                    if idx != 1 {
                        start_mc_for_state(s);
                    }
                    Effects {
                        refresh_labels: true,
                        reload_tables: BTreeSet::from([T_FIRE_YEARS]),
                        ..Effects::default()
                    }
                }
                _ => Effects::default(),
            }
        });
    }
}

fn handle_text_tag_in_model(s: &mut AppState, tag: isize, val: &str) {
    match tag {
        TF_LOGIN_EMAIL => s.auth.email_input = val.to_string(),
        TF_LOGIN_PASSWORD => s.auth.password_input = val.to_string(),
        TF_IC_PR_DATE => s.ic.draft_pr = val.to_string(),
        TF_IC_ADD_DATE => s.ic.add_date_input = val.to_string(),
        TF_BUD_CUSTOM_START => s.budget.custom_start = val.to_string(),
        TF_BUD_CUSTOM_END => s.budget.custom_end = val.to_string(),
        TF_SEARCH_EXP => s.budget.exp_search = val.to_string(),
        TF_SEARCH_INC => s.budget.inc_search = val.to_string(),
        _ => {}
    }
}

// ── Sidebar callbacks ─────────────────────────────────────────────────────────

fn item_to_string(item: &AnyObject) -> String {
    item.downcast_ref::<NSString>()
        .map(|s| s.to_string())
        .unwrap_or_default()
}

pub fn sidebar_num_children(item: Option<&AnyObject>) -> isize {
    with_app_imm(|s| shell::sidebar_num_children(s, item)).unwrap_or(0)
}

pub fn sidebar_child(item: Option<&AnyObject>, index: isize) -> Retained<AnyObject> {
    with_app_imm(|s| shell::sidebar_child(s, item, index))
        .unwrap_or_else(|| unsafe { Retained::cast_unchecked(ns("g:0")) })
}

pub fn sidebar_is_expandable(item: &AnyObject) -> bool {
    item_to_string(item).starts_with("g:")
}

pub fn build_sidebar_cell(
    outline: &NSOutlineView,
    item: &AnyObject,
) -> Option<Retained<objc2_app_kit::NSView>> {
    with_app_imm(|s| shell::build_sidebar_cell(s, outline, item)).flatten()
}

pub fn on_sidebar_selection(notification: &NSNotification) {
    if with_app_imm(|s| s.suppress_selection.get()).unwrap_or(false) {
        return;
    }
    let Some(obj) = notification.object() else {
        return;
    };
    let Some(outline) = obj.downcast_ref::<NSOutlineView>() else {
        return;
    };
    let row = outline.selectedRow();
    if row < 0 {
        return;
    }
    let Some(item) = outline.itemAtRow(row) else {
        return;
    };
    let txt = item_to_string(&item);
    if let Some(idx_str) = txt.strip_prefix("leaf:") {
        if let Ok(i) = idx_str.parse::<usize>() {
            if let Some(leaf) = LeafId::ALL.get(i).copied() {
                navigate_to_leaf(leaf);
            }
        }
    }
}

// ── Canvas drawing & click callbacks ──────────────────────────────────────────

pub fn on_draw_canvas(canvas: &CanvasView, mode: usize) {
    match mode {
        ic_ui::CANVAS_IC_CALENDAR => {
            with_app_imm(|s| ic_ui::draw_calendar(canvas, s));
        }
        budget_ui::CANVAS_BUD_CHARTS => {
            with_app_imm(|s| budget_ui::draw_dashboard(canvas, s));
        }
        budget_ui::CANVAS_FIRE => {
            with_app_imm(|s| budget_ui::draw_fire(canvas, s));
        }
        _ => {}
    }
}

pub fn on_canvas_click(canvas: &CanvasView, pt: NSPoint) {
    let Some(d) = canvas.hit_test(pt) else { return };
    if d < sam_desktop_core::date::parse_date(sam_desktop_core::in_canada::START_DATE).unwrap() {
        return;
    }
    // Toggle date in draft away lines (bare line = away, remove existing line for date)
    run_event(|s| {
        let mut lines: Vec<String> =
            s.ic.draft_text
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
        let mut found_idx = None;
        for (i, line) in lines.iter().enumerate() {
            if line.get(..10) == sam_desktop_core::date::format_date(d).as_str().get(..10) {
                found_idx = Some(i);
                break;
            }
        }
        if let Some(i) = found_idx {
            lines.remove(i);
        } else {
            lines.push(sam_desktop_core::date::format_date(d));
            lines.sort();
        }
        s.ic.draft_text = lines.join("\n");
        s.ic.travel_key = "today".into();
        Effects {
            refresh_labels: true,
            ..Effects::default()
        }
    });
    // Refresh travel editor text view if open too
    if let Some(tv) = with_app_imm(|s| {
        s.ui.as_ref()
            .and_then(|u| u.text_views.get("ic.missing"))
            .cloned()
    })
    .flatten()
    {
        let txt = with_app_imm(|s| s.ic.draft_text.clone()).unwrap_or_default();
        tv.setString(&ns(&txt));
    }
}

// ── Background events & timer ─────────────────────────────────────────────────

fn scroll_nonflipped_docs_to_top() {
    if let Some(root) = with_app_imm(|s| s.ui.as_ref().map(|u| u.content_root.clone())).flatten() {
        scroll_recursive(&root);
    }
}

fn scroll_recursive(v: &objc2_app_kit::NSView) {
    if let Some(sv) = v.downcast_ref::<objc2_app_kit::NSScrollView>() {
        if let Some(doc) = sv.documentView() {
            if !doc.isFlipped() && doc.frame().size.height > sv.contentSize().height + 4.0 {
                let top_y = doc.frame().size.height - sv.contentSize().height;
                sv.contentView().scrollToPoint(NSPoint { x: 0.0, y: top_y });
            }
        }
    }
    for i in 0..v.subviews().count() {
        scroll_recursive(&v.subviews().objectAtIndex(i));
    }
}

pub fn on_timer_tick() {
    if IN_TICK.with(|c| c.replace(true)) {
        return;
    }
    let pending = PENDING_TOP_SCROLLS.with(|p| {
        let mut b = p.borrow_mut();
        let n = b.len();
        b.clear();
        n
    });
    if pending > 0 {
        scroll_nonflipped_docs_to_top();
    }
    // Drain async results without holding borrow across apply_effects
    for ev in state::drain_bg() {
        apply_bg_event(ev);
    }
    check_gear_autosave_once();
    check_clock_and_screenshot();
    IN_TICK.with(|c| c.set(false));
}

fn check_gear_autosave_once() {
    let should_save = with_app_imm(|s| {
        if s.auth.phase != AuthPhase::Ready {
            return false;
        }
        let draft = s.gear.ui.draft.as_ref();
        draft.is_some() && s.gear.ui.saved.as_ref() != draft && !s.gear.ui.saving
    })
    .unwrap_or(false);
    if !should_save {
        return;
    }
    run_event(|s| {
        let before_draft = s.gear.ui.draft.clone();
        let _ = before_draft;
        // Reuse gear_ui autosave logic via helper call (pure model state transitions + spawns task)
        gear_ui::check_gear_autosave(s);
        Effects {
            refresh_labels: s.selected == LeafId::RsaGear,
            ..Effects::default()
        }
    });
}

fn apply_bg_event(ev: BgEvent) {
    match ev {
        BgEvent::Bootstrap(res) => {
            run_event(|s| {
                match res {
                    Ok(None) => {
                        s.auth = AuthModel::default();
                        s.auth.phase = AuthPhase::SignedOut;
                    }
                    Err(e) => {
                        s.auth = AuthModel::default();
                        s.auth.phase = AuthPhase::SignedOut;
                        s.auth.error = Some(e);
                    }
                    Ok(Some(_)) => {}
                }
                Effects {
                    sidebar: true,
                    toolbar: true,
                    rebuild_content: true,
                    refresh_labels: true,
                    ..Effects::default()
                }
            });
            sync_sidebar_now();
        }
        BgEvent::PolicyDone {
            client,
            email,
            is_owner,
            budget_ok,
        } => {
            run_event(|s| {
                s.auth.client = Some(client.clone());
                s.auth.email = Some(email);
                s.auth.is_owner = is_owner;
                s.auth.budget_ok = budget_ok;
                s.auth.busy = false;
                s.auth.password_input.clear();
                s.auth.error = None;
                s.auth.phase = if is_owner || budget_ok {
                    AuthPhase::Ready
                } else {
                    AuthPhase::Denied
                };
                if s.auth.phase != AuthPhase::Ready {
                    s.auth.error =
                        Some("This account is not on the allowlist for these apps.".into());
                }
                s.ensure_valid_selection();
                if s.auth.phase == AuthPhase::Ready {
                    // Prefetch IC, Budget, Gear data so switching sections is instant
                    s.ic_gen = s.ic_gen.wrapping_add(1);
                    let ic_gen = s.ic_gen;
                    start_ic_load(&client, ic_gen);
                    s.ic.loading = true;
                    start_budget_load(&client);
                    s.budget.loading = true;
                    s.gear.ui.load_gen = s.gear.ui.load_gen.wrapping_add(1);
                    let g_gen = s.gear.ui.load_gen;
                    state::start_gear_load(&client, g_gen);
                    s.gear.ui.loading = true;
                    ensure_json_loaded(s);
                }
                Effects {
                    sidebar: true,
                    toolbar: true,
                    rebuild_content: true,
                    refresh_labels: true,
                    ..Effects::default()
                }
            });
            sync_sidebar_now();
            let title = with_app_imm(|s| s.selected.label()).unwrap_or("Sam Apps");
            set_window_title(title);
        }
        BgEvent::SignedIn(Err(e)) => {
            run_event(|s| {
                s.auth.busy = false;
                s.auth.phase = AuthPhase::SignedOut;
                s.auth.error = Some(e);
                Effects {
                    rebuild_content: true,
                    ..Effects::default()
                }
            });
        }
        BgEvent::SignedIn(Ok(_)) => {}
        BgEvent::IcLoaded(gen, res) => {
            run_event(|s| {
                if gen != s.ic_gen {
                    return Effects::default();
                }
                s.ic.loading = false;
                match res {
                    Ok((text, pr)) => {
                        s.ic.saved_text = text.clone();
                        s.ic.draft_text = text;
                        s.ic.saved_pr = pr.clone();
                        s.ic.draft_pr = pr;
                        s.ic.load_error = None;
                    }
                    Err(e) => s.ic.load_error = Some(e),
                }
                Effects {
                    refresh_labels: true,
                    sync_text: vec![("ic.missing".into(), s.ic.draft_text.clone())],
                    ..Effects::default()
                }
            });
        }
        BgEvent::IcSaved(_gen, res) => {
            run_event(|s| {
                s.ic.saving = false;
                match res {
                    Ok(normalized) => {
                        s.ic.saved_text = normalized.clone();
                        s.ic.draft_text = normalized.clone();
                        s.ic.saved_pr = s.ic.draft_pr.trim().to_string();
                        s.ic.draft_pr = s.ic.saved_pr.clone();
                        s.ic.status = Some((true, "Saved.".into()));
                    }
                    Err(e) => s.ic.status = Some((false, e)),
                }
                Effects {
                    refresh_labels: true,
                    sync_text: vec![("ic.missing".into(), s.ic.draft_text.clone())],
                    ..Effects::default()
                }
            });
            maybe_close_after_save();
        }
        BgEvent::BudgetLoaded(res) => {
            run_event(|s| {
                s.budget.loading = false;
                match res {
                    Ok(mut data) => {
                        crate::budget::sort_data(&mut data);
                        s.budget.data = data;
                        s.budget.load_error = None;
                        ensure_inv_selection(s);
                        if !s.budget.fire.initialized {
                            reset_fire_defaults(s);
                            let _ = start_mc_for_state(s);
                        }
                    }
                    Err(e) => s.budget.load_error = Some(e),
                }
                Effects {
                    sidebar: true,
                    refresh_labels: true,
                    reload_tables: BTreeSet::from([
                        T_MONTHLY,
                        T_EXP,
                        T_INC,
                        T_INV,
                        T_SNAP,
                        T_FIRE_YEARS,
                    ]),
                    ..Effects::default()
                }
            });
            sync_sidebar_now();
        }
        BgEvent::BudgetOp(res) => match res {
            Ok(msg) => {
                run_event(|s| {
                    s.budget.mutating = false;
                    s.budget.status = Some(msg);
                    s.budget.exp_sel.clear();
                    s.budget.inc_sel.clear();
                    Effects {
                        refresh_labels: true,
                        ..Effects::default()
                    }
                });
                reload_budget_data();
            }
            Err(e) => {
                run_event(|s| {
                    s.budget.mutating = false;
                    s.budget.status = Some(format!("Error: {e}"));
                    Effects {
                        refresh_labels: true,
                        ..Effects::default()
                    }
                });
            }
        },
        BgEvent::McDone(gen, res) => {
            run_event(|s| {
                if gen == s.budget.fire.mc_gen {
                    s.budget.fire.mc_running = false;
                    s.budget.fire.mc_result = res.map(std::sync::Arc::from);
                }
                Effects {
                    refresh_labels: true,
                    reload_tables: BTreeSet::from([T_FIRE_YEARS]),
                    ..Effects::default()
                }
            });
        }
        BgEvent::GearLoaded(gen, res) => {
            run_event(|s| {
                if gen != s.gear.ui.load_gen {
                    return Effects::default();
                }
                s.gear.ui.loading = false;
                match res {
                    Ok(v) => {
                        let norm = sam_desktop_core::wwm::types::normalize_document(&v);
                        s.gear.ui.draft = Some(norm.clone());
                        s.gear.ui.saved = Some(norm);
                        s.gear.ui.load_error = None;
                        s.gear.ui.save_failure = None;
                    }
                    Err(e) => s.gear.ui.load_error = Some(e),
                }
                Effects {
                    toolbar: true,
                    rebuild_content: s.selected == LeafId::RsaGear,
                    refresh_labels: true,
                    ..Effects::default()
                }
            });
        }
        BgEvent::GearSaved(gen, res) => {
            run_event(|s| {
                gear_ui::apply_gear_save_done(s, gen, res);
                Effects {
                    refresh_labels: true,
                    ..Effects::default()
                }
            });
        }
        BgEvent::JsonLoaded(gen, res) => {
            run_event(|s| {
                if gen != s.json_gen {
                    return Effects::default();
                }
                s.json.loading = false;
                match res {
                    Ok(data) => {
                        let v = data.unwrap_or(Value::Null);
                        let val = if v.is_null() {
                            serde_json::json!({})
                        } else {
                            v
                        };
                        let text = format!(
                            "{}\n",
                            serde_json::to_string_pretty(&val).unwrap_or_default()
                        );
                        s.json.loaded_for = Some(s.json.app_id.clone());
                        s.json.text = text.clone();
                        s.json.dirty = false;
                        s.json.status = None;
                        return Effects {
                            sync_text: vec![("json.text".into(), text)],
                            refresh_labels: true,
                            ..Effects::default()
                        };
                    }
                    Err(e) => s.json.status = Some((false, e)),
                }
                Effects {
                    refresh_labels: true,
                    ..Effects::default()
                }
            });
        }
        BgEvent::JsonSaved(gen, res) => {
            run_event(|s| {
                if gen != s.json_gen {
                    return Effects::default();
                }
                s.json.saving = false;
                match res {
                    Ok(()) => {
                        s.json.dirty = false;
                        s.json.status = Some((true, "Saved.".into()));
                    }
                    Err(e) => s.json.status = Some((false, e)),
                }
                Effects {
                    refresh_labels: true,
                    ..Effects::default()
                }
            });
            maybe_close_after_save();
        }
    }
}

fn apply_label_updates_deferred() {
    with_app_imm(|_s| ());
    if let Some(rc) = APP.with(|a| a.borrow().clone()) {
        if let Ok(s) = rc.try_borrow_mut() {
            // Avoid holding mutable borrow while AppKit layout runs: apply labels takes &mut AppState only for ui map access, no model borrows conflict.
            drop(s);
        }
    }
    // Use shell helper via short mutable borrow (it only touches label strings; label_updates takes &AppState)
    // Split borrow: compute strings immutably, then write labels.
    let updates = with_app_imm(|s| {
        let mut all = ic_ui::refresh_ic_labels(s);
        all.extend(budget_ui::label_updates_budget(s));
        all.extend(gear_ui::gear_label_updates(s));
        all
    })
    .unwrap_or_default();
    if let Some(rc) = APP.with(|a| a.borrow().clone()) {
        if let Ok(s) = rc.try_borrow() {
            if let Some(ui) = s.ui.as_ref() {
                for (k, v) in updates {
                    if let Some(l) = ui.labels.get(&k) {
                        l.setStringValue(&ns(&v));
                    }
                }
                let (ltxt, rtxt) = shell::status_strings(&s);
                ui.status_left.setStringValue(&ns(&ltxt));
                ui.status_right.setStringValue(&ns(&rtxt));
                for (k, val) in progress_values(&s) {
                    if let Some(p) = ui.progress.get(&k) {
                        p.setDoubleValue(val);
                    }
                }
                for c in &ui.canvases {
                    c.setNeedsDisplay(true);
                }
                if let Some(b) = ui.buttons.get("auth.signin") {
                    b.setEnabled(!s.auth.busy && s.auth.phase == AuthPhase::SignedOut);
                }
                if let Some(b) = ui.buttons.get("fire.run_mc") {
                    b.setEnabled(!s.budget.fire.mc_running);
                }
                ui.toolbar.validateVisibleItems();
            }
        }
    }
}

fn progress_values(s: &AppState) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    let days = s.ic.travel_days();
    let (as_of, _) = {
        let stops = build_stops(s.ic.today, s.ic.pr_date(), &days.away);
        stops
            .iter()
            .find(|st| st.key == s.ic.travel_key)
            .and_then(|st| st.date)
            .map(|d| (d, true))
            .unwrap_or((s.ic.today, false))
    };
    let p = compute_progress(as_of, s.ic.pr_date(), &days.away);
    out.push(("ic.progress".into(), p.percent));
    if let Some(doc) = &s.gear.ui.draft {
        let v = sam_desktop_core::wwm::types::set_view(
            doc,
            sam_desktop_core::wwm::types::active_set(doc),
        );
        let st = sam_desktop_core::wwm::types::set_stats(&v);
        out.push((
            "gear.progress".into(),
            if st.required > 0 {
                st.filled as f64 / st.required as f64 * 100.0
            } else {
                0.0
            },
        ));
    }
    out
}

fn apply_effects(eff: &Effects) {
    if eff.sidebar {
        sync_sidebar_now();
    }
    // Check if content needs structural rebuild
    let cur_key = with_app_imm(|s| s.rendered_key.clone()).flatten();
    let expected_key = with_app_imm(shell::render_key).unwrap_or_default();
    let rebuild = eff.rebuild_content || cur_key.as_deref() != Some(expected_key.as_str());

    if rebuild {
        PENDING_TOP_SCROLLS.with(|p| p.borrow_mut().push(1));
        let target = target_obj();
        let rc = app_rc();
        let all_table_tags: Vec<isize> = {
            let mut s = rc.borrow_mut();
            shell::rebuild_content(&mut s, &target);
            if let Some(ui) = &s.ui {
                ui.content_root.layoutSubtreeIfNeeded();
            }
            s.ui.as_ref()
                .map(|u| u.tables.keys().copied().collect())
                .unwrap_or_default()
        };
        {
            let s = rc.borrow();
            for tag in all_table_tags {
                shell::reload_table(&s, tag);
            }
        }
        if eff.sidebar || eff.sidebar_select {
            sync_sidebar_now();
        }
        if eff.toolbar {
            sync_toolbar_now();
        }
        apply_label_updates_deferred();
        if let Some(role) = &eff.focus_role {
            if let Some(tv) =
                with_app_imm(|s| s.ui.as_ref().and_then(|u| u.text_views.get(role)).cloned())
                    .flatten()
            {
                if let Some(w) = with_app_imm(|s| s.ui.as_ref().map(|u| u.window.clone())).flatten()
                {
                    w.makeFirstResponder(Some(&tv));
                }
            }
        }
    } else {
        let rc = app_rc();
        {
            let s = rc.borrow();
            for tag in &eff.reload_tables {
                shell::reload_table(&s, *tag);
            }
            for (role, text) in &eff.sync_text {
                if let Some(ui) = &s.ui {
                    if let Some(tv) = ui.text_views.get(role) {
                        if tv.string().to_string() != *text {
                            tv.setString(&ns(text));
                        }
                    }
                }
            }
        }
        if eff.toolbar {
            sync_toolbar_now();
        }
        apply_label_updates_deferred();
    }
}

fn sync_sidebar_now() {
    let rc = app_rc();
    let s = rc.borrow();
    if let Some(ui) = s.ui.as_ref() {
        sync_sidebar_groups(&s, &ui.outline);
        if ui.outline.numberOfRows() > 0 && ui.outline.selectedRow() < 0 {
            restore_sidebar_selection(&s, &ui.outline);
        }
    }
}

fn sync_toolbar_now() {
    let rc = app_rc();
    let s = rc.borrow();
    if let Some(ui) = s.ui.as_ref() {
        set_toolbar_items(&ui.toolbar, &s);
    }
}

fn refresh_tables_only(tags: &[isize]) {
    let rc = app_rc();
    let s = rc.borrow();
    for tag in tags {
        shell::reload_table(&s, *tag);
    }
    drop(s);
    apply_label_updates_deferred();
}

fn set_window_title(t: &str) {
    if let Some(w) = with_app_imm(|s| s.ui.as_ref().map(|u| u.window.clone())).flatten() {
        w.setTitle(&ns(t));
    }
}

pub fn request_full_gear_refresh() {
    apply_effects(&Effects {
        toolbar: true,
        refresh_labels: true,
        reload_tables: BTreeSet::from([T_GEAR_LIST, T_GEAR_COMPARE, T_GEAR_WORN, T_GEAR_MARGINAL]),
        ..Effects::default()
    });
}

// ── Validation, alerts & window lifecycle ─────────────────────────────────────

pub fn validate_menu_item(item: &NSMenuItem) -> bool {
    let tag = item.tag();
    match tag {
        CMD_SAVE => with_app_imm(|s| match s.selected {
            LeafId::IcCounter | LeafId::IcTravel => s.ic.dirty() && !s.ic.saving,
            LeafId::RsaJson => {
                s.json.dirty || serde_json::from_str::<serde_json::Value>(&s.json.text).is_ok()
            }
            _ => true,
        })
        .unwrap_or(false),
        LEDGER_EDIT_EXP | LEDGER_EDIT_INC | LEDGER_DEL_EXP | LEDGER_DEL_INC | LEDGER_BEDIT_EXP
        | LEDGER_BEDIT_INC => with_app_imm(|s| {
            if tag == LEDGER_EDIT_INC || tag == LEDGER_DEL_INC || tag == LEDGER_BEDIT_INC {
                !s.budget.inc_sel.is_empty()
            } else {
                !s.budget.exp_sel.is_empty()
            }
        })
        .unwrap_or(false),
        CMD_SIGN_OUT => with_app_imm(|s| s.auth.client.is_some()).unwrap_or(false),
        _ => true,
    }
}

pub fn validate_toolbar_item(item: &NSToolbarItem) -> bool {
    let tag = item.tag();
    match tag {
        CMD_SAVE => with_app_imm(|s| match s.selected {
            LeafId::IcCounter | LeafId::IcTravel => s.ic.dirty() && !s.ic.saving,
            LeafId::RsaJson => {
                s.json.dirty && serde_json::from_str::<serde_json::Value>(&s.json.text).is_ok()
            }
            _ => true,
        })
        .unwrap_or(true),
        LEDGER_EDIT_EXP | LEDGER_EDIT_INC | LEDGER_DEL_EXP | LEDGER_DEL_INC | LEDGER_BEDIT_EXP
        | LEDGER_BEDIT_INC => validate_menu_item_via_tag(tag),
        _ => true,
    }
}

fn validate_menu_item_via_tag(tag: isize) -> bool {
    with_app_imm(|s| match tag {
        LEDGER_EDIT_EXP | LEDGER_DEL_EXP | LEDGER_BEDIT_EXP => !s.budget.exp_sel.is_empty(),
        LEDGER_EDIT_INC | LEDGER_DEL_INC | LEDGER_BEDIT_INC => !s.budget.inc_sel.is_empty(),
        _ => true,
    })
    .unwrap_or(true)
}

pub fn on_window_should_close(_window: &NSWindow) -> bool {
    if ALLOW_CLOSE.with(|c| c.get()) {
        return true;
    }
    let dirty_ic = with_app_imm(|s| {
        s.ic.dirty() && s.ic.saved_text.len() + s.ic.saved_pr.len() + s.ic.draft_text.len() > 0
    })
    .unwrap_or(false);
    let dirty_json = with_app_imm(|s| s.json.dirty).unwrap_or(false);
    if !dirty_ic && !dirty_json {
        ALLOW_CLOSE.with(|c| c.set(true));
        return true;
    }
    let alert = objc2_app_kit::NSAlert::new(mtm());
    alert.setMessageText(&ns("You have unsaved changes."));
    alert.setInformativeText(&ns(
        "Save your changes before closing the window, or discard them.",
    ));
    alert.addButtonWithTitle(&ns("Save"));
    alert.addButtonWithTitle(&ns("Don't Save"));
    alert.addButtonWithTitle(&ns("Cancel"));
    let resp = alert.runModal();
    if resp == NSModalResponseOK {
        // Save IC and/or JSON, close once saved (or close now after queuing save synchronously in background? Keep window open until saved)
        CLOSE_AFTER_SAVE.with(|c| c.set(true));
        if dirty_ic {
            trigger_ic_save();
        }
        if dirty_json {
            run_event(|s| {
                json_ui::save_json(s);
                Effects::default()
            });
        }
        false
    } else if resp == NSModalResponseOK + 1 {
        ALLOW_CLOSE.with(|c| c.set(true));
        true
    } else {
        false
    }
}

fn maybe_close_after_save() {
    if CLOSE_AFTER_SAVE.with(|c| c.get()) {
        let still_saving = with_app_imm(|s| s.ic.saving || s.json.saving).unwrap_or(false);
        if !still_saving {
            CLOSE_AFTER_SAVE.with(|c| c.set(false));
            ALLOW_CLOSE.with(|c| c.set(true));
            if let Some(w) = with_app_imm(|s| s.ui.as_ref().map(|u| u.window.clone())).flatten() {
                w.close();
            }
        }
    }
}

pub fn on_reopen() -> bool {
    if let Some(w) = with_app_imm(|s| s.ui.as_ref().map(|u| u.window.clone())).flatten() {
        w.makeKeyAndOrderFront(None);
    }
    true
}

pub fn run_modal_dialog(
    m: Mtm,
    parent: &NSWindow,
    title: &str,
    content: &objc2_app_kit::NSView,
    content_h: f64,
    ok_title: &str,
    target: &UiTarget,
) -> bool {
    budget_ui::run_form_sheet(m, parent, title, content, content_h, ok_title, target)
}

fn check_clock_and_screenshot() {
    START_TIME.with(|st| {
        if st.get() == 0.0 {
            st.set(now_secs());
        }
    });
    // Screenshot support for automated visual verification
    let mut due = false;
    SCREENSHOT.with(|c| {
        if let Some((_, start, delay)) = c.borrow().as_ref() {
            if now_secs() - *start >= *delay {
                due = true;
            }
        }
    });
    if due {
        let path = SCREENSHOT
            .with(|c| c.borrow().as_ref().map(|(p, _, _)| p.clone()))
            .unwrap();
        if let Some(w) = with_app_imm(|s| s.ui.as_ref().map(|u| u.window.clone())).flatten() {
            let act_at = SHOT_ACT_AT.with(|c| c.get());
            if act_at == 0.0 {
                let app = NSApplication::sharedApplication(mtm());
                app.activate();
                w.makeKeyAndOrderFront(None);
                SHOT_ACT_AT.with(|c| c.set(now_secs()));
            } else if now_secs() - act_at >= 0.6 {
                if capture_window_png(&w, &path) {
                    std::process::exit(0);
                }
                SHOT_ACT_AT.with(|c| c.set(now_secs() - 0.4));
            }
        }
    }
}

fn capture_window_png(window: &NSWindow, path: &std::path::Path) -> bool {
    let win_num = window.windowNumber().to_string();
    let arg = format!("-l{win_num}");
    for _ in 0..4 {
        let status = std::process::Command::new("screencapture")
            .args(["-x", "-o", &arg, path.to_string_lossy().as_ref()])
            .status();
        let ok = status.map(|s| s.success()).unwrap_or(false)
            && path.metadata().map(|m| m.len() > 1000).unwrap_or(false);
        if ok {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
    false
}

// ── Entry point ───────────────────────────────────────────────────────────────

fn arg_value(flag: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
        .or_else(|| {
            args.iter()
                .find_map(|a| a.strip_prefix(&format!("{flag}=")).map(str::to_string))
        })
}

fn initial_leaf_from_args() -> LeafId {
    let section = arg_value("--section").unwrap_or_default();
    let tab = arg_value("--tab").unwrap_or_default();
    match section.as_str() {
        "budget" => match tab.as_str() {
            "expenses" => LeafId::BudgetExp,
            "income" => LeafId::BudgetInc,
            "investments" => LeafId::BudgetInv,
            "fire" => LeafId::BudgetFire,
            _ => LeafId::BudgetDash,
        },
        "smallapps" | "random" => match tab.as_str() {
            "json" => LeafId::RsaJson,
            _ => LeafId::RsaGear,
        },
        _ => match tab.as_str() {
            "travel" => LeafId::IcTravel,
            _ => LeafId::IcCounter,
        },
    }
}

pub fn run() -> anyhow::Result<()> {
    let m =
        MainThreadMarker::new().ok_or_else(|| anyhow::anyhow!("AppKit requires main thread"))?;
    objc2::rc::autoreleasepool(|_| {
        let app = NSApplication::sharedApplication(m);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

        let target = UiTarget::new(m);
        TARGET_OBJ.with(|t| *t.borrow_mut() = Some(target.clone()));

        let state = AppState {
            mtm: m,
            auth: AuthModel::default(),
            selected: initial_leaf_from_args(),
            ic: IcModel::default(),
            budget: BudgetModel::default(),
            gear: GearModel::default(),
            json: JsonModel::default(),
            ui: None,
            data_version: 1,
            table_cache: RefCell::new(Default::default()),
            rendered_key: None,
            suppress_selection: Cell::new(false),
            mc_gen: 0,
            gear_load_gen: 0,
            json_gen: 0,
            ic_gen: 0,
            auto_refreshed: false,
        };
        let rc = Rc::new(RefCell::new(state));
        {
            let mut s = rc.borrow_mut();
            let tab = arg_value("--tab").unwrap_or_default();
            match tab.as_str() {
                "compare" => s.gear.ui.tab = crate::small_apps::gear::GearTabId::Compare,
                "payoff" => s.gear.ui.tab = crate::small_apps::gear::GearTabId::Payoff,
                "marginal" => {
                    s.gear.ui.tab = crate::small_apps::gear::GearTabId::Payoff;
                    s.gear.payoff_view = 1;
                }
                _ => {}
            }
        }
        APP.with(|a| *a.borrow_mut() = Some(rc.clone()));

        let (window, toolbar, outline, content_root, status_left, status_right) =
            shell::build_main_window(m, &target);
        {
            let mut s = rc.borrow_mut();
            s.ui = Some(UiHandles {
                window: window.clone(),
                outline: outline.clone(),
                toolbar: toolbar.clone(),
                content_root: content_root.clone(),
                status_left: status_left.clone(),
                status_right: status_right.clone(),
                labels: Default::default(),
                progress: Default::default(),
                tables: Default::default(),
                text_views: Default::default(),
                text_roles: Default::default(),
                canvases: Vec::new(),
                buttons: Default::default(),
            });
            window.setTitle(&ns(s.selected.label()));
            if let Some(wid_path) = arg_value("--window-id-file") {
                let _ = std::fs::write(wid_path, window.windowNumber().to_string());
            }
            shell::sync_sidebar_groups(&s, &outline);
            shell::set_toolbar_items(&toolbar, &s);
        }
        let all_table_tags: Vec<isize> = {
            let mut s = rc.borrow_mut();
            shell::rebuild_content(&mut s, &target);
            if let Some(ui) = &s.ui {
                ui.content_root.layoutSubtreeIfNeeded();
            }
            s.ui.as_ref()
                .map(|u| u.tables.keys().copied().collect())
                .unwrap_or_default()
        };
        {
            let s = rc.borrow();
            for tag in all_table_tags {
                shell::reload_table(&s, tag);
            }
        }

        // Observe all NSTextDidChangeNotification (text fields, search fields, text views)
        let center = NSNotificationCenter::defaultCenter();
        unsafe {
            center.addObserver_selector_name_object(
                target_as_any(&target),
                sel!(textChanged:),
                Some(NSTextDidChangeNotification),
                None,
            );
        }

        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                0.05,
                target_as_any(&target),
                sel!(timerTick:),
                None,
                true,
            )
        };
        unsafe {
            objc2_foundation::NSRunLoop::mainRunLoop()
                .addTimer_forMode(&timer, objc2_foundation::NSRunLoopCommonModes)
        };
        TIMERS.with(|t| {
            t.borrow_mut()
                .push(unsafe { Retained::cast_unchecked(timer) })
        });

        if let Some(shot_path) = arg_value("--screenshot") {
            let delay = arg_value("--screenshot-delay")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(5.5);
            SCREENSHOT
                .with(|c| *c.borrow_mut() = Some((PathBuf::from(shot_path), now_secs(), delay)));
        }

        start_bootstrap();
        app.finishLaunching();
        app.activate();
        app.run();
    });
    Ok(())
}
