use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Instant;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSColor, NSFontWeightRegular, NSFontWeightSemibold, NSPopUpButton,
    NSScrollView, NSSegmentedControl, NSTextAlignment, NSTextField, NSView,
};
use objc2_foundation::NSSize;
use sam_desktop_core::budget::js_number;
use sam_desktop_core::wwm::model::{
    build_by_id, field_value, group_label, panel_fields, settings_input, BUILDS, LEVELS,
};
use sam_desktop_core::wwm::payoff::{
    affix_marginals, current_dps, format_change, format_dps, is_priced, wear_change,
    worn_affix_payoffs, worn_in,
};
use sam_desktop_core::wwm::types::{
    active_set, all_affixes, apply_set_view, compare_to_target, enforce_single_equipped,
    equipped_gears, format_rate, matched_affix_ids, new_id, set_stats, set_view, sorted_by_slot,
    Gear, RolledAffix, WwmDocument, WwmGearTrackerData, GEAR_SLOTS, MAX_AFFIXES,
};

use super::ids::*;
use super::kit::*;
use super::objc::UiTarget;
use super::state::{start_gear_save, AppState};
use crate::small_apps::gear::GearTabId;

pub const COLS_GEAR: [ColDef; 6] = [
    ColDef::new("worn", "穿戴", 64.0, NSTextAlignment::Center).unsorted(),
    ColDef::new("slot", "部位", 82.0, NSTextAlignment::Left).unsorted(),
    ColDef::new("name", "装备", 140.0, NSTextAlignment::Left).unsorted(),
    ColDef::new("match", "符合", 66.0, NSTextAlignment::Center).unsorted(),
    ColDef::new("swap", "替换收益", 105.0, NSTextAlignment::Right).unsorted(),
    ColDef::new("affixes", "词条", 420.0, NSTextAlignment::Left).unsorted(),
];

pub const COLS_COMPARE: [ColDef; 5] = [
    ColDef::new("slot", "部位", 90.0, NSTextAlignment::Left).unsorted(),
    ColDef::new("worn", "当前穿戴", 180.0, NSTextAlignment::Left).unsorted(),
    ColDef::new("matched", "已满足", 210.0, NSTextAlignment::Left).unsorted(),
    ColDef::new("missing", "缺少词条", 210.0, NSTextAlignment::Left).unsorted(),
    ColDef::new("extra", "超出 / 非目标", 240.0, NSTextAlignment::Left).unsorted(),
];

pub const COLS_WORN: [ColDef; 5] = [
    ColDef::new("gear", "装备", 190.0, NSTextAlignment::Left).unsorted(),
    ColDef::new("affix", "词条", 190.0, NSTextAlignment::Left).unsorted(),
    ColDef::new("remove", "去掉损失", 100.0, NSTextAlignment::Right).unsorted(),
    ColDef::new("best", "最佳替换", 230.0, NSTextAlignment::Left).unsorted(),
    ColDef::new("bestpct", "替换收益", 110.0, NSTextAlignment::Right).unsorted(),
];

pub const COLS_MARGINAL: [ColDef; 4] = [
    ColDef::new("affix", "词条", 240.0, NSTextAlignment::Left).unsorted(),
    ColDef::new("amount", "满值数值", 140.0, NSTextAlignment::Right).unsorted(),
    ColDef::new("pct", "加一条收益", 140.0, NSTextAlignment::Right).unsorted(),
    ColDef::new("dps", "DPS", 160.0, NSTextAlignment::Right).unsorted(),
];

pub fn table_columns(tag: isize) -> Option<&'static [ColDef]> {
    match tag {
        T_GEAR_LIST => Some(&COLS_GEAR),
        T_GEAR_COMPARE => Some(&COLS_COMPARE),
        T_GEAR_WORN => Some(&COLS_WORN),
        T_GEAR_MARGINAL => Some(&COLS_MARGINAL),
        _ => None,
    }
}

fn active_view(doc: &WwmDocument) -> WwmGearTrackerData {
    set_view(doc, active_set(doc))
}

pub fn table_data(s: &AppState, tag: isize) -> TableData {
    let Some(doc) = &s.gear.ui.draft else {
        return TableData::default();
    };
    let view = active_view(doc);
    match tag {
        T_GEAR_LIST => {
            let target_usage = view.target.clone();
            let mut gears: Vec<Gear> = view.gears.clone();
            if s.gear.slot_filter != "全部" {
                gears.retain(|g| g.slot == s.gear.slot_filter);
            }
            gears = sorted_by_slot(gears);
            let mut ids = Vec::new();
            let mut rows = Vec::new();
            for g in gears {
                let matched = matched_affix_ids(&g, &view.target).len();
                let swap_pct = if g.equipped {
                    "—".into()
                } else {
                    let w = worn_in(&view, &g.slot);
                    let ch = wear_change(&view, &g.affixes, &w);
                    format_change(ch.percent, 2)
                };
                let count_str = if g.affix_count < MAX_AFFIXES {
                    format!("{}/{}", g.affixes.len(), g.affix_count)
                } else {
                    format!("{}", g.affixes.len())
                };
                let swap_tone = if swap_pct.starts_with('+') {
                    Tone::Green
                } else {
                    Tone::Secondary
                };
                let aff_text = g
                    .affixes
                    .iter()
                    .take(g.affix_count)
                    .map(|a| {
                        if a.value.is_empty() {
                            a.affix.clone()
                        } else {
                            format!("{} {}", a.affix, a.value)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("、");
                let _ = &target_usage;
                rows.push(vec![
                    Cell::Check {
                        on: g.equipped,
                        cmd_tag: check_tag(T_GEAR_LIST, rows.len()),
                        row_key: g.id.clone(),
                    },
                    Cell::text(&g.slot),
                    Cell::text(&g.name),
                    Cell::tone(format!("{}/{}", matched, g.affix_count.max(1)), Tone::Label),
                    Cell::tone(swap_pct, swap_tone),
                    Cell::text(aff_text),
                ]);
                ids.push(g.id);
                let _ = count_str;
            }
            TableData { rows, ids }
        }
        T_GEAR_COMPARE => {
            let comps = compare_to_target(&view);
            TableData {
                ids: comps.iter().map(|c| c.slot.clone()).collect(),
                rows: comps
                    .into_iter()
                    .map(|c| {
                        let worn_name = c
                            .worn
                            .as_ref()
                            .map(|w| w.name.clone())
                            .unwrap_or_else(|| "（未穿戴）".into());
                        vec![
                            Cell::bold(&c.slot),
                            Cell::text(worn_name),
                            Cell::tone(
                                if c.matched.is_empty() {
                                    "—".into()
                                } else {
                                    c.matched.join("、")
                                },
                                if c.matched.is_empty() {
                                    Tone::Tertiary
                                } else {
                                    Tone::Green
                                },
                            ),
                            Cell::tone(
                                if c.missing.is_empty() {
                                    "—".into()
                                } else {
                                    c.missing.join("、")
                                },
                                if c.missing.is_empty() {
                                    Tone::Secondary
                                } else {
                                    Tone::Red
                                },
                            ),
                            Cell::tone(
                                if c.extra.is_empty() {
                                    "—".into()
                                } else {
                                    c.extra.join("、")
                                },
                                Tone::Secondary,
                            ),
                        ]
                    })
                    .collect(),
            }
        }
        T_GEAR_WORN => {
            let list = worn_affix_payoffs(&view);
            TableData {
                ids: Vec::new(),
                rows: list
                    .into_iter()
                    .map(|w| {
                        let best_name = w
                            .best
                            .as_ref()
                            .map(|(a, amt, _)| format!("{a} {}", trim_amt(*amt)))
                            .unwrap_or_else(|| "—".into());
                        let best_pct = w.best.as_ref().map(|(_, _, c)| c.percent).unwrap_or(0.0);
                        let aff_disp = if is_priced(&view, &w.rolled.affix) {
                            format!("{} {}", w.rolled.affix, trim_amt(w.amount))
                        } else {
                            w.rolled.affix.clone()
                        };
                        vec![
                            Cell::text(format!("{} {}", w.gear.slot, w.gear.name)),
                            Cell::text(aff_disp),
                            Cell::tone(format_change(w.removal.percent, 2), Tone::Label),
                            Cell::text(best_name),
                            Cell::bold(format_change(best_pct, 2)),
                        ]
                    })
                    .collect(),
            }
        }
        T_GEAR_MARGINAL => {
            let list = affix_marginals(&view);
            TableData {
                ids: Vec::new(),
                rows: list
                    .into_iter()
                    .map(|m| {
                        vec![
                            Cell::text(&m.affix),
                            Cell::num(trim_amt(m.amount), Tone::Secondary),
                            Cell::bold(format_change(m.change.percent, 2)),
                            Cell::num(format_dps(m.change.after.dps), Tone::Secondary),
                        ]
                    })
                    .collect(),
            }
        }
        _ => TableData::default(),
    }
}

fn trim_amt(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.2}")
    }
}

pub fn mutate_gear_doc(app: &Rc<RefCell<AppState>>, f: impl FnOnce(&mut WwmDocument)) {
    let mut b = app.borrow_mut();
    if let Some(mut d) = b.gear.ui.draft.clone() {
        f(&mut d);
        b.gear.ui.draft = Some(d);
        b.gear.ui.last_edit = Instant::now();
        b.gear.ui.save_failure = None;
    }
}

pub fn mutate_gear_view(app: &Rc<RefCell<AppState>>, f: impl FnOnce(&mut WwmGearTrackerData)) {
    let mut b = app.borrow_mut();
    if let Some(d) = b.gear.ui.draft.clone() {
        let set = active_set(&d).clone();
        let mut view = set_view(&d, &set);
        f(&mut view);
        let next = apply_set_view(&d, &set.id, &view);
        b.gear.ui.draft = Some(next);
        b.gear.ui.last_edit = Instant::now();
        b.gear.ui.save_failure = None;
    }
}

// ── View builder ─────────────────────────────────────────────────────────────

pub fn build_gear_view(s: &AppState, refs: &mut BuiltRefs, target: &UiTarget) -> Retained<NSView> {
    let mtm = s.mtm;
    let root = vbox(mtm);
    root.set_edge_padding(16.0, 10.0);

    // Set management action bar (compact native push buttons)
    let setbar = hbox(mtm);
    setbar.set_edge_padding(0.0, 8.0);
    setbar.add_flex(&button(mtm, "新建配装", GEAR_SET_NEW, target), Some(88.0));
    setbar.add_flex(&button(mtm, "复制", GEAR_SET_DUP, target), Some(62.0));
    setbar.add_flex(&button(mtm, "重命名", GEAR_SET_RENAME, target), Some(76.0));
    setbar.add_flex(&button(mtm, "前移", GEAR_SET_UP, target), Some(62.0));
    setbar.add_flex(&button(mtm, "后移", GEAR_SET_DOWN, target), Some(62.0));
    setbar.add_flex(&button(mtm, "删除", GEAR_SET_DEL, target), Some(62.0));
    setbar.add_flex(
        &NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 1.0, 1.0)),
        None,
    );
    let save_l = secondary(mtm, "", 12.0);
    refs.add_label("gear.save.status", &save_l);
    setbar.add_flex(&save_l, Some(140.0));
    root.add_flex(&setbar, Some(28.0));

    // Summary strip: label-colored metrics, no dark banner
    let panel = PanelBox::new_panel(mtm);
    let h_row = hbox(mtm);
    h_row.set_edge_padding(0.0, 18.0);

    let (rate_txt, sub1, sub2, progress_val, aff_matrix) = gear_summary_texts(s);

    let left_col = vbox(mtm);
    left_col.set_edge_padding(0.0, 2.0);
    left_col.add_flex(
        &label(
            mtm,
            "目标毕业率",
            11.0,
            &NSColor::secondaryLabelColor(),
            unsafe { NSFontWeightSemibold },
        ),
        Some(16.0),
    );
    let rate_l = label(mtm, &rate_txt, 26.0, &NSColor::labelColor(), unsafe {
        NSFontWeightSemibold
    });
    refs.add_label("gear.rate", &rate_l);
    left_col.add_flex(&rate_l, Some(30.0));
    let pbar = progress_bar(mtm, progress_val);
    refs.add_progress("gear.progress", &pbar);
    left_col.add_flex(&pbar, Some(6.0));
    left_col.setFrameSize(NSSize {
        width: 210.0,
        height: 62.0,
    });
    h_row.add_flex(&left_col, Some(210.0));

    let right_v = vbox(mtm);
    right_v.set_edge_padding(0.0, 4.0);
    right_v.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    let l1 = primary(mtm, &sub1, 13.0);
    refs.add_label("gear.sub1", &l1);
    right_v.add_flex(&l1, Some(20.0));
    let l2 = secondary(mtm, &sub2, 12.0);
    refs.add_label("gear.sub2", &l2);
    right_v.add_flex(&l2, Some(18.0));
    right_v.setFrameSize(NSSize {
        width: 590.0,
        height: 62.0,
    });
    h_row.add_flex(&right_v, None);
    panel.addSubview(&h_row);

    root.add_flex(&autorelease_to_view(panel), Some(88.0));

    let aff_l = secondary(mtm, &aff_matrix, 11.5);
    aff_l.cell().unwrap().setWraps(true);
    refs.add_label("gear.affix.matrix", &aff_l);
    root.add_flex(&aff_l, Some(30.0));

    match s.gear.ui.tab {
        GearTabId::Gear => {
            let (_sc, table) = make_table(
                mtm,
                T_GEAR_LIST,
                &COLS_GEAR,
                target,
                false,
                objc2_app_kit::NSTableViewStyle::FullWidth,
            );
            refs.add_table(T_GEAR_LIST, &table);
            root.add_flex(&_sc, None);
        }
        GearTabId::Compare => {
            let hint = hbox(mtm);
            hint.set_edge_padding(0.0, 8.0);
            hint.add_flex(
                &secondary(
                    mtm,
                    "使用工具栏「目标矩阵」按部位设定目标词条，或以当前穿戴为目标。",
                    12.0,
                ),
                None,
            );
            root.add_flex(&hint, Some(22.0));
            let (_sc, table) = make_table(
                mtm,
                T_GEAR_COMPARE,
                &COLS_COMPARE,
                target,
                false,
                objc2_app_kit::NSTableViewStyle::FullWidth,
            );
            refs.add_table(T_GEAR_COMPARE, &table);
            root.add_flex(&_sc, None);
        }
        GearTabId::Payoff => {
            let prow = hbox(mtm);
            prow.set_edge_padding(0.0, 10.0);
            let seg = segmented(
                mtm,
                &["换一条词条", "全部词条边际"],
                s.gear.payoff_view as isize,
                GEAR_PAYOFF_SEG,
                target,
            );
            prow.add_flex(&seg, Some(240.0));
            let cur_d = s
                .gear
                .ui
                .draft
                .as_ref()
                .map(active_view)
                .map(|v| format_dps(current_dps(&v).dps))
                .unwrap_or_default();
            let dps_l = secondary(mtm, &format!("当前 DPS：{cur_d}"), 12.0);
            refs.add_label("gear.payoff.dps", &dps_l);
            prow.add_flex(&dps_l, None);
            root.add_flex(&prow, Some(28.0));
            if s.gear.payoff_view == 0 {
                let (_sc, table) = make_table(
                    mtm,
                    T_GEAR_WORN,
                    &COLS_WORN,
                    target,
                    false,
                    objc2_app_kit::NSTableViewStyle::FullWidth,
                );
                refs.add_table(T_GEAR_WORN, &table);
                root.add_flex(&_sc, None);
            } else {
                let (_sc, table) = make_table(
                    mtm,
                    T_GEAR_MARGINAL,
                    &COLS_MARGINAL,
                    target,
                    false,
                    objc2_app_kit::NSTableViewStyle::FullWidth,
                );
                refs.add_table(T_GEAR_MARGINAL, &table);
                root.add_flex(&_sc, None);
            }
        }
    }

    root.setFrameSize(NSSize {
        width: 920.0,
        height: 700.0,
    });
    root.relayout_now();
    ns_view_of(root)
}

fn gear_summary_texts(s: &AppState) -> (String, String, String, f64, String) {
    let Some(doc) = &s.gear.ui.draft else {
        return (
            "—".into(),
            "Loading…".into(),
            String::new(),
            0.0,
            String::new(),
        );
    };
    let view = active_view(doc);
    let st = set_stats(&view);
    let dps = current_dps(&view);
    let rate = format_rate(st.filled, st.required);
    let l1 = format!(
        "{}/{} 条目标词条已满足 · 穿戴 {} 件 · {}",
        st.filled,
        st.required,
        st.pieces,
        if st.graduated {
            "已毕业".into()
        } else {
            format!("还差 {} 条", st.remaining)
        }
    );
    let info = build_by_id(&view.dps.build);
    let l2 = format!(
        "{} DPS {} · DPS 毕业率 {:.1}% · 等级 {}",
        info.name,
        format_dps(dps.dps),
        dps.graduation_rate,
        view.dps.level
    );
    let pct_val = if st.required > 0 {
        st.filled as f64 / st.required as f64 * 100.0
    } else {
        0.0
    };
    let fills = sam_desktop_core::wwm::types::affix_fills(&view);
    let matrix = fills
        .iter()
        .map(|f| format!("{} {}/{}", f.affix, f.counted, f.needed))
        .collect::<Vec<_>>()
        .join("  ·  ");
    (
        rate,
        l1,
        l2,
        pct_val,
        if matrix.is_empty() {
            "尚未设定目标词条。".into()
        } else {
            matrix
        },
    )
}

pub fn gear_label_updates(s: &AppState) -> Vec<(String, String)> {
    let (rate, l1, l2, _, matrix) = gear_summary_texts(s);
    let save_txt = if s.gear.ui.loading {
        "加载中…".into()
    } else if s.gear.ui.saving {
        "正在保存…".into()
    } else if s.gear.ui.save_failure.is_some() {
        "保存失败（下次编辑自动重试）".into()
    } else if match (&s.gear.ui.draft, &s.gear.ui.saved) {
        (Some(d), Some(sv)) => d != sv,
        (Some(_), None) => true,
        _ => false,
    } {
        "未保存…".into()
    } else {
        "已自动保存".into()
    };
    vec![
        ("gear.rate".into(), rate),
        ("gear.sub1".into(), l1),
        ("gear.sub2".into(), l2),
        ("gear.affix.matrix".into(), matrix),
        ("gear.save.status".into(), save_txt),
        (
            "gear.payoff.dps".into(),
            s.gear
                .ui
                .draft
                .as_ref()
                .map(|d| format!("当前 DPS：{}", format_dps(current_dps(&active_view(d)).dps)))
                .unwrap_or_default(),
        ),
    ]
}

// ── Autosave tick (called from main timer) ───────────────────────────────────

pub fn check_gear_autosave(s: &mut AppState) {
    if !s.gear.ui.loading && s.gear.ui.draft.is_none() && s.gear.ui.load_error.is_none() {
        if let Some(client) = &s.auth.client {
            s.gear.ui.loading = true;
            s.gear.ui.load_gen = s.gear.ui.load_gen.wrapping_add(1);
            let gen = s.gear.ui.load_gen;
            super::state::start_gear_load(client, gen);
        }
        return;
    }
    let Some(draft) = s.gear.ui.draft.clone() else {
        return;
    };
    if s.gear.ui.saved.as_ref() == Some(&draft) || s.gear.ui.saving {
        return;
    }
    let pending_json = sam_desktop_core::wwm::types::document_to_json(
        &sam_desktop_core::wwm::types::normalize_document(
            &sam_desktop_core::wwm::types::document_to_json(&draft),
        ),
    )
    .to_string();
    if s.gear
        .ui
        .save_failure
        .as_ref()
        .is_some_and(|(_, j)| *j == pending_json)
    {
        return;
    }
    if s.gear.ui.last_edit.elapsed() < std::time::Duration::from_millis(800) {
        return;
    }
    if let Some(client) = &s.auth.client {
        s.gear.ui.saving = true;
        s.gear.ui.load_gen = s.gear.ui.load_gen.wrapping_add(1);
        let gen = s.gear.ui.load_gen;
        start_gear_save(client, draft, gen);
    }
}

pub fn apply_gear_save_done(s: &mut AppState, gen: u64, res: Result<WwmDocument, String>) {
    let _ = gen;
    s.gear.ui.saving = false;
    match res {
        Ok(saved_doc) => {
            // Only mark clean if draft hasn't changed since; compare canonical json.
            s.gear.ui.saved = Some(saved_doc);
            if let Some(d) = &s.gear.ui.draft {
                if d != s.gear.ui.saved.as_ref().unwrap() {
                    s.gear.ui.last_edit = Instant::now();
                }
            }
            s.gear.ui.save_failure = None;
        }
        Err(e) => {
            let j = s
                .gear
                .ui
                .draft
                .as_ref()
                .map(|d| sam_desktop_core::wwm::types::document_to_json(d).to_string())
                .unwrap_or_default();
            s.gear.ui.save_failure = Some((e, j));
        }
    }
}

// ── Gear actions ─────────────────────────────────────────────────────────────

pub fn handle_gear_pure_action(
    s: &mut AppState,
    tag: isize,
    sender: Option<&AnyObject>,
) -> Option<super::state::Effects> {
    use super::state::Effects;
    let mut eff = Effects::default();
    match tag {
        GEAR_TAB_SEG => {
            if let Some(seg) = sender.and_then(|o| o.downcast_ref::<NSSegmentedControl>()) {
                s.gear.ui.tab = match seg.selectedSegment() {
                    1 => GearTabId::Compare,
                    2 => GearTabId::Payoff,
                    _ => GearTabId::Gear,
                };
                eff.toolbar = true;
                eff.rebuild_content = true;
                eff.refresh_labels = true;
            }
        }
        GEAR_SET_POPUP => {
            if let Some(p) = sender.and_then(|o| o.downcast_ref::<NSPopUpButton>()) {
                let idx = p.indexOfSelectedItem() as usize;
                if let Some(d) = s.gear.ui.draft.clone() {
                    if let Some(set) = d.sets.get(idx) {
                        let id = set.id.clone();
                        let set_id = id.clone();
                        s.gear.ui.draft = Some({
                            let mut d2 = d;
                            d2.active_set_id = set_id;
                            d2
                        });
                        s.gear.ui.last_edit = Instant::now();
                    }
                }
                eff.toolbar = true;
                eff.rebuild_content = true;
                eff.refresh_labels = true;
            }
        }
        GEAR_SLOT_POPUP => {
            if let Some(p) = sender.and_then(|o| o.downcast_ref::<NSPopUpButton>()) {
                let idx = p.indexOfSelectedItem() as usize;
                if idx == 0 {
                    s.gear.slot_filter = "全部".into();
                } else if let Some(slot) = GEAR_SLOTS.get(idx - 1) {
                    s.gear.slot_filter = slot.to_string();
                }
                eff.reload_tables.insert(T_GEAR_LIST);
                eff.refresh_labels = true;
            }
        }
        GEAR_SET_NEW => {
            if let Some(d) = s.gear.ui.draft.clone() {
                let name = sam_desktop_core::wwm::types::next_set_name(&d, None);
                let level = active_set(&d).dps.level;
                let build = active_set(&d).dps.build.clone();
                let mut set = sam_desktop_core::wwm::types::empty_gear_set(&name, Some(level));
                set.dps.build = build;
                let mut d2 = d;
                let new_id_c = set.id.clone();
                let idx = d2
                    .sets
                    .iter()
                    .position(|s| s.id == d2.active_set_id)
                    .unwrap_or(0);
                d2.sets.insert(idx + 1, set);
                d2.active_set_id = new_id_c;
                s.gear.ui.draft = Some(d2);
                s.gear.ui.last_edit = Instant::now();
                s.gear.ui.save_failure = None;
                eff.toolbar = true;
                eff.rebuild_content = true;
                eff.refresh_labels = true;
            }
        }
        GEAR_SET_DUP => {
            if let Some(d) = s.gear.ui.draft.clone() {
                let mut d2 = d;
                let active = active_set(&d2).clone();
                let base = active.name.as_str();
                let mut name = format!("{base} 副本");
                for n in 1..50 {
                    let cand = if n == 1 {
                        format!("{base} 副本")
                    } else {
                        format!("{base} 副本 {n}")
                    };
                    if !d2.sets.iter().any(|s| s.name == cand) {
                        name = cand;
                        break;
                    }
                }
                let mut copy = active;
                copy.id = new_id();
                copy.name = name;
                let idx = d2
                    .sets
                    .iter()
                    .position(|s| s.id == d2.active_set_id)
                    .unwrap_or(0);
                d2.sets.insert(idx + 1, copy.clone());
                d2.active_set_id = copy.id;
                s.gear.ui.draft = Some(d2);
                s.gear.ui.last_edit = Instant::now();
                eff.toolbar = true;
                eff.rebuild_content = true;
                eff.refresh_labels = true;
            }
        }
        GEAR_SET_UP | GEAR_SET_DOWN => {
            let delta: isize = if tag == GEAR_SET_UP { -1 } else { 1 };
            if let Some(d) = s.gear.ui.draft.clone() {
                let mut d2 = d;
                if let Some(index) = d2.sets.iter().position(|s| s.id == d2.active_set_id) {
                    let target = index as isize + delta;
                    if target >= 0 && (target as usize) < d2.sets.len() {
                        let item = d2.sets.remove(index);
                        d2.sets.insert(target as usize, item);
                        s.gear.ui.draft = Some(d2);
                        s.gear.ui.last_edit = Instant::now();
                        eff.toolbar = true;
                        eff.rebuild_content = true;
                    }
                }
            }
        }
        GEAR_PAYOFF_SEG => {
            if let Some(seg) = sender.and_then(|o| o.downcast_ref::<NSSegmentedControl>()) {
                s.gear.payoff_view = (seg.selectedSegment()).clamp(0, 1) as usize;
                eff.rebuild_content = true;
            }
        }
        GEAR_COPY_TO_TARGET => {
            if let Some(d) = s.gear.ui.draft.clone() {
                let mut view = active_view(&d);
                view.target.clear();
                for g in equipped_gears(&view) {
                    if !g.affixes.is_empty() {
                        view.target.insert(
                            g.slot.clone(),
                            g.affixes.iter().map(|a| a.affix.clone()).collect(),
                        );
                    }
                }
                let next = apply_set_view(&d, &active_set(&d).id, &view);
                s.gear.ui.draft = Some(next);
                s.gear.ui.last_edit = Instant::now();
                s.gear.ui.save_failure = None;
            }
            eff.rebuild_content = true;
            eff.reload_tables.insert(T_GEAR_LIST);
        }
        GEAR_BUILD_POPUP => {
            if let Some(p) = sender.and_then(|o| o.downcast_ref::<NSPopUpButton>()) {
                let idx = (p.indexOfSelectedItem() as usize).min(BUILDS.len() - 1);
                let build_id = BUILDS[idx].id.to_string();
                if let Some(d) = s.gear.ui.draft.clone() {
                    let mut view = active_view(&d);
                    view.dps.build = build_id;
                    let next = apply_set_view(&d, &active_set(&d).id, &view);
                    s.gear.ui.draft = Some(next);
                    s.gear.ui.last_edit = Instant::now();
                    eff.toolbar = true;
                    eff.rebuild_content = true;
                    eff.refresh_labels = true;
                }
            }
        }
        GEAR_LEVEL_POPUP => {
            if let Some(p) = sender.and_then(|o| o.downcast_ref::<NSPopUpButton>()) {
                let idx = p.indexOfSelectedItem() as usize;
                if let Some(level) = LEVELS.get(idx) {
                    let lv = *level;
                    if let Some(d) = s.gear.ui.draft.clone() {
                        let mut view = active_view(&d);
                        view.dps.level = lv;
                        let next = apply_set_view(&d, &active_set(&d).id, &view);
                        s.gear.ui.draft = Some(next);
                        s.gear.ui.last_edit = Instant::now();
                        eff.refresh_labels = true;
                        eff.reload_tables.insert(T_GEAR_LIST);
                        eff.reload_tables.insert(T_GEAR_MARGINAL);
                        eff.reload_tables.insert(T_GEAR_WORN);
                    }
                }
            }
        }
        _ => return None,
    }
    Some(eff)
}

pub fn handle_gear_modal_command(
    app: &Rc<RefCell<AppState>>,
    tag: isize,
    target: &UiTarget,
) -> bool {
    match tag {
        GEAR_SET_RENAME => {
            let (mtm, cur) = {
                let s = app.borrow();
                (
                    s.mtm,
                    s.gear
                        .ui
                        .draft
                        .as_ref()
                        .map(|d| active_set(d).name.clone())
                        .unwrap_or_default(),
                )
            };
            if let Some(new_name) = prompt_text(mtm, target, "重命名配装", "名称", &cur, "确定")
            {
                let nm = new_name.trim().to_string();
                if !nm.is_empty() {
                    mutate_gear_doc(app, move |d| {
                        let id = d.active_set_id.clone();
                        if let Some(st) = d.sets.iter_mut().find(|s| s.id == id) {
                            st.name = nm;
                        }
                    });
                }
            }
            super::request_full_gear_refresh();
            true
        }
        GEAR_SET_DEL => {
            let (mtm, name, count) = {
                let s = app.borrow();
                (
                    s.mtm,
                    s.gear
                        .ui
                        .draft
                        .as_ref()
                        .map(|d| active_set(d).name.clone())
                        .unwrap_or_default(),
                    s.gear.ui.draft.as_ref().map(|d| d.sets.len()).unwrap_or(0),
                )
            };
            if count <= 1 {
                alert_ok(
                    mtm,
                    "至少保留一套配装",
                    "至少保留一套配装，无法删除最后一套。",
                    "OK",
                );
            } else if confirm(
                mtm,
                &format!("删除配装「{name}」？"),
                "共享装备库中的装备不会被删除。",
                "删除",
                true,
            ) {
                mutate_gear_doc(app, |d| {
                    let cur_id = d.active_set_id.clone();
                    d.sets.retain(|s| s.id != cur_id);
                    if let Some(first) = d.sets.first() {
                        d.active_set_id = first.id.clone();
                    }
                });
                super::request_full_gear_refresh();
            }
            true
        }
        GEAR_ADD => {
            let slot = {
                let s = app.borrow();
                if s.gear.slot_filter == "全部" {
                    None
                } else {
                    Some(s.gear.slot_filter.clone())
                }
            };
            open_gear_sheet(app, target, None, slot);
            super::request_full_gear_refresh();
            true
        }
        GEAR_EDIT => {
            let id = app.borrow().gear.sel_gear_id.clone();
            if let Some(id) = id {
                open_gear_sheet(app, target, Some(id), None);
                super::request_full_gear_refresh();
            } else {
                let mtm = app.borrow().mtm;
                alert_ok(mtm, "未选择装备", "先在列表中选择一件装备再编辑。", "OK");
            }
            true
        }
        GEAR_DEL => {
            let id = app.borrow().gear.sel_gear_id.clone();
            if let Some(id) = id {
                delete_gear_with_confirm(app, &id);
                super::request_full_gear_refresh();
            }
            true
        }
        GEAR_TARGET_MATRIX => {
            open_target_matrix_sheet(app, target);
            super::request_full_gear_refresh();
            true
        }
        GEAR_PANEL_SHEET => {
            open_panel_sheet(app, target);
            super::request_full_gear_refresh();
            true
        }
        PANEL_RESET_TAG => {
            reset_panel_session_to_preset(app);
            true
        }
        _ => false,
    }
}

pub fn delete_gear_with_confirm(app: &Rc<RefCell<AppState>>, id: &str) {
    let (mtm, name) = {
        let b = app.borrow();
        let n = b
            .gear
            .ui
            .draft
            .as_ref()
            .and_then(|d| d.gears.iter().find(|g| g.id == id))
            .map(|g| g.name.clone())
            .unwrap_or_else(|| id.into());
        (b.mtm, n)
    };
    if !confirm(
        mtm,
        &format!("删除装备「{name}」？"),
        "该装备将从所有配装的穿戴列表移除。",
        "删除",
        true,
    ) {
        return;
    }
    mutate_gear_doc(app, |d| {
        d.gears.retain(|g| g.id != id);
        for st in &mut d.sets {
            st.worn.retain(|w| w != id);
        }
    });
}

// Note: non-modal handlers that open sheets are dispatched from mod.rs before borrowing AppState.

pub fn toggle_gear_worn_row(s: &mut AppState, row: usize) -> bool {
    let Some(tag) = gear_id_at_row(s, row) else {
        return false;
    };
    let mut b = s.gear.ui.draft.clone();
    if let Some(d) = &mut b {
        let cur_set = active_set(d).clone();
        let mut view = set_view(d, &cur_set);
        if let Some(g) = view.gears.iter_mut().find(|g| g.id == tag) {
            g.equipped = !g.equipped;
        }
        enforce_single_equipped(&mut view.gears, Some(&tag));
        s.gear.ui.draft = Some(apply_set_view(d, &cur_set.id, &view));
        s.gear.ui.last_edit = Instant::now();
        s.gear.ui.save_failure = None;
    }
    s.gear.sel_gear_id = Some(tag);
    true
}

fn gear_id_at_row(s: &AppState, row: usize) -> Option<String> {
    super::table_data_rc(s, T_GEAR_LIST).ids.get(row).cloned()
}

// ── Gear add/edit modal sheet with live DPS preview ──────────────────────────

struct GearEditSession {
    initial_id: Option<String>,
    name: Retained<NSTextField>,
    slot: Retained<NSPopUpButton>,
    count: Retained<NSPopUpButton>,
    affix_rows: Vec<(Retained<NSPopUpButton>, Retained<NSTextField>)>,
    preview_l: Retained<NSTextField>,
    affix_names: Vec<String>, // includes "" at index 0
}

thread_local! {
    static GEAR_EDIT_SESSION: RefCell<Option<GearEditSession>> = const { RefCell::new(None) };
}

pub fn open_gear_sheet(
    app: &Rc<RefCell<AppState>>,
    target: &UiTarget,
    edit_id: Option<String>,
    default_slot: Option<String>,
) {
    let (mtm, parent, initial_gear, slots) = {
        let s = app.borrow();
        let view = s.gear.ui.draft.as_ref().map(active_view);
        let g = edit_id.as_ref().and_then(|id| {
            view.as_ref()
                .and_then(|v| v.gears.iter().find(|g| &g.id == id).cloned())
        });
        let slot = default_slot
            .clone()
            .unwrap_or_else(|| GEAR_SLOTS[0].to_string());
        (
            s.mtm,
            s.ui.as_ref().unwrap().window.clone(),
            g,
            slots_list(&slot),
        )
    };
    let cur_slot = initial_gear
        .as_ref()
        .map(|g| g.slot.clone())
        .unwrap_or_else(|| default_slot.unwrap_or_else(|| GEAR_SLOTS[0].into()));
    let cur_slot_idx = slots.iter().position(|x| *x == cur_slot).unwrap_or(0);
    let cur_count = initial_gear
        .as_ref()
        .map(|g| g.affix_count)
        .unwrap_or(MAX_AFFIXES)
        .clamp(1, MAX_AFFIXES);
    let cur_name = initial_gear
        .as_ref()
        .map(|g| g.name.clone())
        .unwrap_or_default();

    let mut aff_opts = vec![String::new()];
    aff_opts.extend(all_affixes().into_iter().map(str::to_string));

    let content = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 620.0, 430.0));
    let v = vbox(mtm);
    v.set_edge_padding(0.0, 8.0);
    v.setFrame(content.bounds());

    let top_row = hbox(mtm);
    top_row.set_edge_padding(0.0, 10.0);
    let name_f = text_field(
        mtm,
        &cur_name,
        "默认名称",
        220.0,
        GS_FORM_EVENT_BASE,
        target,
    );
    let slot_p = popup(
        mtm,
        &slots,
        cur_slot_idx,
        GS_FORM_EVENT_BASE + 1,
        target,
        110.0,
    );
    let count_items: Vec<String> = (1..=5).map(|i| i.to_string()).collect();
    let count_p = popup(
        mtm,
        &count_items,
        cur_count - 1,
        GS_FORM_EVENT_BASE + 2,
        target,
        58.0,
    );
    top_row.add_flex(
        &label_right(mtm, "名称", 12.5, &NSColor::labelColor(), unsafe {
            NSFontWeightRegular
        }),
        Some(34.0),
    );
    top_row.add_flex(&name_f, Some(190.0));
    top_row.add_flex(
        &label(mtm, "部位", 12.5, &NSColor::labelColor(), unsafe {
            NSFontWeightRegular
        }),
        Some(34.0),
    );
    top_row.add_flex(&slot_p, Some(108.0));
    top_row.add_flex(
        &label(mtm, "词条数", 12.5, &NSColor::labelColor(), unsafe {
            NSFontWeightRegular
        }),
        Some(46.0),
    );
    top_row.add_flex(&count_p, Some(56.0));
    top_row.setFrameSize(NSSize {
        width: 610.0,
        height: 28.0,
    });
    v.add_flex(&top_row, Some(30.0));

    v.add_flex(
        &secondary(mtm, "词条（数值留空按满值计算）", 12.0),
        Some(20.0),
    );

    let mut rows = Vec::new();
    // Initial affixes from gear or target for that slot
    let init_affixes: Vec<RolledAffix> = if let Some(g) = &initial_gear {
        g.affixes.clone()
    } else {
        Vec::new()
    };
    for i in 0..MAX_AFFIXES {
        let cur_aff = init_affixes.get(i).map(|a| a.affix.as_str()).unwrap_or("");
        let mut idx = aff_opts.iter().position(|a| a == cur_aff).unwrap_or(0);
        if initial_gear.is_none() && idx == 0 {
            // prefill from target if available
            if let Some(pref) = prefill_target_affix(app, &cur_slot, i) {
                idx = aff_opts.iter().position(|a| *a == pref).unwrap_or(0);
            }
        }
        let init_val = init_affixes
            .get(i)
            .map(|a| a.value.clone())
            .unwrap_or_default();
        let row_h = hbox(mtm);
        row_h.set_edge_padding(0.0, 8.0);
        row_h.add_flex(
            &label_right(
                mtm,
                &format!("词条 {}", i + 1),
                12.0,
                &NSColor::secondaryLabelColor(),
                unsafe { NSFontWeightRegular },
            ),
            Some(54.0),
        );
        let p = popup(
            mtm,
            &aff_opts,
            idx,
            GS_FORM_EVENT_BASE + 10 + (i as isize) * 2,
            target,
            230.0,
        );
        let val_f = text_field(
            mtm,
            &init_val,
            "数值（空为满值）",
            170.0,
            GS_FORM_EVENT_BASE + 11 + (i as isize) * 2,
            target,
        );
        row_h.add_flex(&p, Some(260.0));
        row_h.add_flex(&val_f, Some(200.0));
        row_h.setFrameSize(NSSize {
            width: 580.0,
            height: 26.0,
        });
        row_h.relayout_now();
        v.add_flex(&row_h, Some(28.0));
        rows.push((p, val_f));
    }

    let preview_l = primary(mtm, "", 13.0);
    v.add_flex(&preview_l, Some(24.0));

    v.relayout_now();
    content.addSubview(&v);
    content.setFrameSize(NSSize {
        width: 620.0,
        height: 430.0,
    });

    GEAR_EDIT_SESSION.with(|c| {
        *c.borrow_mut() = Some(GearEditSession {
            initial_id: edit_id.clone(),
            name: name_f,
            slot: slot_p,
            count: count_p,
            affix_rows: rows,
            preview_l,
            affix_names: aff_opts,
        });
    });
    update_gear_sheet_preview(app);

    let ok = super::run_modal_dialog(
        mtm,
        &parent,
        if edit_id.is_some() {
            "编辑装备"
        } else {
            "添加装备"
        },
        &content,
        430.0,
        if edit_id.is_some() {
            "保存"
        } else {
            "添加"
        },
        target,
    );
    let session = GEAR_EDIT_SESSION.with(|c| c.borrow_mut().take());
    if !ok {
        return;
    }
    let Some(sess) = session else { return };

    let slot = slots_p_selected(&sess.slot);
    let count = (sess.count.indexOfSelectedItem() + 1).clamp(1, 5) as usize;
    let mut affixes: Vec<RolledAffix> = Vec::new();
    for (p, f) in &sess.affix_rows {
        let sel = p.indexOfSelectedItem();
        if sel <= 0 {
            continue;
        }
        let Some(aff) = sess.affix_names.get(sel as usize) else {
            continue;
        };
        affixes.push(RolledAffix {
            id: new_id(),
            affix: aff.clone(),
            value: f.stringValue().to_string().trim().to_string(),
        });
    }
    let affixes: Vec<RolledAffix> = affixes.into_iter().take(count).collect();
    let name_trim = sess.name.stringValue().to_string();
    let winner_id = edit_id.clone().unwrap_or_else(new_id);
    let other_count = app
        .borrow()
        .gear
        .ui
        .draft
        .as_ref()
        .map(|d| {
            d.gears
                .iter()
                .filter(|g| g.slot == slot && Some(&g.id) != edit_id.as_ref())
                .count()
        })
        .unwrap_or(0);
    let name_final = if name_trim.trim().is_empty() {
        format!("{slot} {}", other_count + 1)
    } else {
        name_trim.trim().to_string()
    };

    let next_draft = {
        let b = app.borrow();
        b.gear.ui.draft.clone().map(|d| {
            let set = active_set(&d).clone();
            let mut view = set_view(&d, &set);
            if let Some(init_id) = &edit_id {
                if let Some(g) = view.gears.iter_mut().find(|g| &g.id == init_id) {
                    g.name = name_final;
                    g.slot = slot.clone();
                    g.affix_count = count;
                    g.affixes = affixes.clone();
                }
            } else {
                let slot_has_worn = view.gears.iter().any(|g| g.equipped && g.slot == slot);
                view.gears.push(Gear {
                    id: winner_id.clone(),
                    name: name_final,
                    slot: slot.clone(),
                    equipped: !slot_has_worn,
                    affix_count: count,
                    affixes,
                });
            }
            enforce_single_equipped(&mut view.gears, Some(&winner_id));
            apply_set_view(&d, &set.id, &view)
        })
    };
    if let Some(d) = next_draft {
        let mut s = app.borrow_mut();
        s.gear.ui.draft = Some(d);
        s.gear.ui.last_edit = Instant::now();
        s.gear.ui.save_failure = None;
        s.gear.sel_gear_id = Some(winner_id);
    }
}

fn prefill_target_affix(app: &Rc<RefCell<AppState>>, slot: &str, row: usize) -> Option<String> {
    let b = app.borrow();
    let d = b.gear.ui.draft.as_ref()?;
    let view = active_view(d);
    view.target.get(slot).and_then(|v| v.get(row)).cloned()
}

fn slots_list(cur: &str) -> Vec<String> {
    let _ = cur;
    GEAR_SLOTS.iter().map(|s| s.to_string()).collect()
}

fn slots_p_selected(p: &NSPopUpButton) -> String {
    GEAR_SLOTS
        .get(p.indexOfSelectedItem() as usize)
        .map(|s| s.to_string())
        .unwrap_or_else(|| GEAR_SLOTS[0].to_string())
}

pub fn update_gear_sheet_preview(app: &Rc<RefCell<AppState>>) {
    GEAR_EDIT_SESSION.with(|c| {
        let sess_b = c.borrow();
        let Some(sess) = sess_b.as_ref() else { return };
        let slot = slots_p_selected(&sess.slot);
        let count = (sess.count.indexOfSelectedItem() + 1).clamp(1, 5) as usize;
        let mut affixes = Vec::new();
        for (p, f) in &sess.affix_rows {
            let sel = p.indexOfSelectedItem();
            if sel <= 0 {
                continue;
            }
            if let Some(aff) = sess.affix_names.get(sel as usize) {
                affixes.push(RolledAffix {
                    id: new_id(),
                    affix: aff.clone(),
                    value: f.stringValue().to_string(),
                });
            }
        }
        let affixes: Vec<RolledAffix> = affixes.into_iter().take(count).collect();
        let b = app.borrow();
        let Some(doc) = &b.gear.ui.draft else { return };
        let view = active_view(doc);
        let worn_here: Vec<Gear> = worn_in(&view, &slot)
            .into_iter()
            .filter(|g| Some(&g.id) != sess.initial_id.as_ref())
            .collect();
        let initial_gear = sess
            .initial_id
            .as_ref()
            .and_then(|id| view.gears.iter().find(|g| &g.id == id));
        let replacing: Vec<Gear> = if initial_gear.map(|g| g.equipped).unwrap_or(false) {
            let mut v = vec![initial_gear.unwrap().clone()];
            v.extend(worn_here.iter().cloned());
            v
        } else {
            worn_here.clone()
        };
        let ch = wear_change(&view, &affixes, &replacing);
        let label = if initial_gear.is_none() {
            "穿戴此装备"
        } else {
            "保存修改后"
        };
        let worn_name = worn_here.first().map(|g| g.name.as_str()).unwrap_or(&slot);
        let prefix = if worn_here.is_empty() || initial_gear.map(|g| g.equipped).unwrap_or(false) {
            label.into()
        } else {
            format!("换下「{worn_name}」穿上后")
        };
        let txt = format!(
            "{prefix}：DPS {} → {} ({})",
            format_dps(ch.before.dps),
            format_dps(ch.after.dps),
            format_change(ch.percent, 2)
        );
        sess.preview_l.setStringValue(&ns(&txt));
        let pc = if ch.percent > 0.001 {
            NSColor::systemGreenColor()
        } else if ch.percent < -0.001 {
            NSColor::systemRedColor()
        } else {
            NSColor::labelColor()
        };
        sess.preview_l.setTextColor(Some(&pc));
    });
}

// ── Target matrix modal sheet ────────────────────────────────────────────────

pub fn open_target_matrix_sheet(app: &Rc<RefCell<AppState>>, target: &UiTarget) {
    let (mtm, parent) = {
        let s = app.borrow();
        (s.mtm, s.ui.as_ref().unwrap().window.clone())
    };
    let mut aff_opts = vec!["（空）".to_string()];
    aff_opts.extend(all_affixes().into_iter().map(str::to_string));

    // 8 slots × 5 popups in a scrollable grid
    let grid_v = vbox(mtm);
    grid_v.set_edge_padding(0.0, 6.0);
    let mut popups: Vec<Vec<Retained<NSPopUpButton>>> = Vec::new();
    for slot in GEAR_SLOTS {
        let row = hbox(mtm);
        row.set_edge_padding(0.0, 6.0);
        row.add_flex(
            &label_right(mtm, slot, 12.5, &NSColor::labelColor(), unsafe {
                NSFontWeightSemibold
            }),
            Some(64.0),
        );
        let cur: Vec<String> = app
            .borrow()
            .gear
            .ui
            .draft
            .as_ref()
            .and_then(|d| active_view(d).target.get(slot).cloned())
            .unwrap_or_default();
        let mut row_ps = Vec::new();
        for i in 0..MAX_AFFIXES {
            let aff = cur.get(i).map(String::as_str).unwrap_or("");
            let idx = if aff.is_empty() {
                0
            } else {
                aff_opts.iter().position(|a| a == aff).unwrap_or(0)
            };
            let p = popup(mtm, &aff_opts, idx, 0, target, 162.0);
            p.setTag(100 + row_ps.len() as isize);
            row.add_flex(&p, Some(166.0));
            row_ps.push(p);
        }
        row.setFrameSize(NSSize {
            width: 940.0,
            height: 28.0,
        });
        row.relayout_now();
        grid_v.add_flex(&row, Some(30.0));
        popups.push(row_ps);
    }
    grid_v.setFrameSize(NSSize {
        width: 960.0,
        height: GEAR_SLOTS.len() as f64 * 36.0,
    });

    // Sheet with 8×5 popup rows — apply on Done (read all popups, no modal borrow held)
    let outer = NSView::initWithFrame(
        mtm.alloc::<NSView>(),
        rect(0.0, 0.0, 960.0, grid_v.frame().size.height),
    );
    outer.addSubview(&grid_v);
    let ok = super::run_modal_dialog(
        mtm,
        &parent,
        "目标词条矩阵（空行自动忽略）",
        &outer,
        grid_v.frame().size.height,
        "完成",
        target,
    );
    if !ok {
        return;
    }

    let mut target_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (i, slot) in GEAR_SLOTS.iter().enumerate() {
        let mut vals = Vec::new();
        for p in &popups[i] {
            let idx = p.indexOfSelectedItem();
            if idx > 0 {
                if let Some(a) = aff_opts.get(idx as usize) {
                    vals.push(a.clone());
                }
            }
        }
        if !vals.is_empty() {
            target_map.insert(slot.to_string(), vals);
        }
    }
    mutate_gear_view(app, move |view| {
        view.target = target_map;
    });
}

// ── Panel values modal sheet ─────────────────────────────────────────────────

type PanelFieldRow = (String, bool, f64, Retained<NSTextField>);
thread_local! {
    static PANEL_SESSION: RefCell<Vec<PanelFieldRow>> = const { RefCell::new(Vec::new()) };
}
const PANEL_RESET_TAG: isize = 949;

pub fn open_panel_sheet(app: &Rc<RefCell<AppState>>, target: &UiTarget) {
    let (mtm, parent, build_id, level_inputs) = {
        let s = app.borrow();
        let Some(doc) = &s.gear.ui.draft else { return };
        let v = active_view(doc);
        (
            s.mtm,
            s.ui.as_ref().unwrap().window.clone(),
            v.dps.build.clone(),
            settings_input(&v.dps),
        )
    };
    let info = build_by_id(&build_id);
    let _preset_info = info;
    let fields_def = panel_fields(info);

    // groups in order
    let mut groups: Vec<String> = Vec::new();
    for f in fields_def {
        if !groups.contains(&f.group) {
            groups.push(f.group.clone());
        }
    }
    let total_rows: usize = groups
        .iter()
        .map(|g| {
            let cnt = fields_def.iter().filter(|f| f.group == *g).count();
            cnt.div_ceil(2) + 1
        })
        .sum();

    let content = NSView::initWithFrame(
        mtm.alloc::<NSView>(),
        rect(0.0, 0.0, 700.0, (total_rows as f64 * 30.0) + 60.0),
    );
    let v = vbox(mtm);
    v.set_edge_padding(0.0, 4.0);
    v.add_flex(&secondary(mtm, "填入穿着当前装备时游戏内的面板，每个流派分别保存。百分比字段以 % 填写（例如 25 表示 25%）。灰色的项当前流派不生效。", 11.5), Some(20.0));

    let reset_b = button(mtm, "全部重置为流派预设", PANEL_RESET_TAG, target);
    let rb_row = hbox(mtm);
    rb_row.add_flex(&reset_b, Some(170.0));
    rb_row.add_flex(
        &NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 1.0, 1.0)),
        None,
    );
    rb_row.setFrameSize(NSSize {
        width: 690.0,
        height: 28.0,
    });
    v.add_flex(&rb_row, Some(30.0));

    let preset_doc = {
        let b = app.borrow();
        b.gear
            .ui
            .draft
            .as_ref()
            .map(|d| {
                let mut d2 = d.clone();
                for set in &mut d2.sets {
                    set.dps.panels.clear();
                }
                settings_input(&active_view(&d2).dps)
            })
            .unwrap_or_else(|| level_inputs.clone())
    };

    let mut session_rows: Vec<(String, bool, f64, Retained<NSTextField>)> = Vec::new();
    for g in &groups {
        v.add_flex(&heading(mtm, &group_label(g), 13.0), Some(22.0));
        let g_fields: Vec<_> = fields_def.iter().filter(|f| f.group == *g).collect();
        for pair in g_fields.chunks(2) {
            let row = hbox(mtm);
            row.set_edge_padding(0.0, 6.0);
            for f in pair {
                let raw = field_value(&level_inputs, &f.path);
                let scaled = if f.percent { raw * 100.0 } else { raw };
                let val_txt = format!("{}", (scaled * 10000.0).round() / 10000.0);
                let preset_raw = field_value(&preset_doc, &f.path);
                let preset_scaled = if f.percent {
                    preset_raw * 100.0
                } else {
                    preset_raw
                };
                let lbl_t = if f.percent {
                    format!("{} (%)", f.label)
                } else {
                    f.label.clone()
                };
                let l = label(mtm, &lbl_t, 11.5, &NSColor::secondaryLabelColor(), unsafe {
                    NSFontWeightRegular
                });
                row.add_flex(&l, Some(130.0));
                let tf = text_field(mtm, &val_txt, "", 120.0, 0, target);
                row.add_flex(&tf, Some(135.0));
                session_rows.push((f.path.clone(), f.percent, preset_scaled, tf));
            }
            if pair.len() == 1 {
                row.add_flex(
                    &label(mtm, "", 11.5, &NSColor::clearColor(), unsafe {
                        NSFontWeightRegular
                    }),
                    Some(130.0),
                );
                row.add_flex(
                    &NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 1.0, 1.0)),
                    None,
                );
            }
            row.setFrameSize(NSSize {
                width: 690.0,
                height: 26.0,
            });
            row.relayout_now();
            v.add_flex(&row, Some(28.0));
        }
    }
    v.setFrameSize(NSSize {
        width: 690.0,
        height: (total_rows as f64 * 30.0) + 80.0,
    });
    v.relayout_now();

    let scroll =
        NSScrollView::initWithFrame(mtm.alloc::<NSScrollView>(), rect(0.0, 0.0, 700.0, 520.0));
    let doc_h = v.frame().size.height.max(540.0);
    v.setFrameSize(NSSize {
        width: 690.0,
        height: doc_h,
    });
    v.relayout_now();
    scroll.setDocumentView(Some(&v));
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    content.addSubview(&scroll);
    let top_y = (doc_h - scroll.contentSize().height).max(0.0);
    scroll
        .contentView()
        .scrollToPoint(NSPoint { x: 0.0, y: top_y });
    scroll.setFrame(rect(0.0, 0.0, 700.0, 520.0));
    let wrap = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 700.0, 520.0));
    wrap.addSubview(&scroll);

    PANEL_SESSION.with(|c| *c.borrow_mut() = session_rows.clone());
    // Reset button tag routes via special handler clearing session fields to preset
    let ok = super::run_modal_dialog(
        mtm,
        &parent,
        &format!("{} 面板数值", info.name),
        &wrap,
        520.0,
        "保存",
        target,
    );
    let rows = PANEL_SESSION.with(|c| c.borrow().clone());
    if !ok {
        return;
    }

    let mut overrides: BTreeMap<String, f64> = BTreeMap::new();
    for (path, is_pct, preset_scaled, tf) in rows {
        let raw_txt = tf.stringValue().to_string();
        let n = js_number(&raw_txt.replace(',', ""));
        if !n.is_finite() {
            continue;
        }
        let val_scaled = n;
        if (val_scaled - preset_scaled).abs() < 1e-6 {
            continue;
        }
        let val = if is_pct {
            val_scaled / 100.0
        } else {
            val_scaled
        };
        overrides.insert(path, val);
    }
    let info_id = info.id.to_string();
    mutate_gear_view(app, move |view| {
        if overrides.is_empty() {
            view.dps.panels.remove(&info_id);
        } else {
            view.dps.panels.insert(info_id, overrides);
        }
    });
}

// Reset button inside panel sheet handled via super::on_action for PANEL_RESET_TAG
pub fn reset_panel_session_to_preset(app: &Rc<RefCell<AppState>>) {
    PANEL_SESSION.with(|c| {
        let b = app.borrow();
        let Some(doc) = &b.gear.ui.draft else { return };
        let mut d2 = doc.clone();
        for set in &mut d2.sets {
            set.dps.panels.clear();
        }
        let preset_in = settings_input(&active_view(&d2).dps);
        for (path, is_pct, _preset_scaled, tf) in c.borrow().iter() {
            let v = field_value(&preset_in, path);
            let scaled = if *is_pct { v * 100.0 } else { v };
            let txt = format!("{}", (scaled * 10000.0).round() / 10000.0);
            tf.setStringValue(&ns(&txt));
        }
    });
}

pub const PANEL_RESET_COMMAND: isize = PANEL_RESET_TAG;

use objc2_foundation::NSPoint;

use super::objc::PanelBox;
