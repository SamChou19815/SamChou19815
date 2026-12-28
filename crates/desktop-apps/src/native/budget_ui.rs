use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSAutoresizingMaskOptions, NSColor, NSComboBox, NSFontWeightRegular,
    NSFontWeightSemibold, NSModalResponseOK, NSScrollView, NSSplitView, NSSplitViewDividerStyle,
    NSTableViewStyle, NSTextAlignment, NSTextField, NSTextView, NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSSize};
use sam_desktop_core::budget::charts::{
    compute_monthly_totals, earliest_data_month, expenses_by_category, range_stats,
};
use sam_desktop_core::budget::fire::{
    clamp_horizon, compute_defaults, format_years, num_or, real_return, simulate, years_to_reach,
};
use sam_desktop_core::budget::{
    format_cad, format_cad_compact, friendly_mutation_error, in_ids_query, parse_bulk_expenses,
    parse_bulk_incomes, parse_non_neg_float, parse_pos_float, Currency, Draft, Expense, Income,
    Investment, InvestmentSnapshot, RangePreset, TimeRange,
};
use sam_desktop_core::date::{
    format_date, local_input_value_to_iso, now_local_input_value, parse_date, today_iso,
};
use serde_json::{json, Value};

use crate::budget::{
    snapshot_payload, validate_inv_draft, validate_snap_draft, InvDraft, SnapDraft,
};

use super::ids::*;
use super::kit::*;
use super::objc::{CanvasView, HBoxView, PanelBox, UiTarget, VBoxView};
use super::state::{start_budget_op, start_mc, AppState};

pub const CANVAS_BUD_CHARTS: usize = 2;
pub const CANVAS_FIRE: usize = 3;

pub const COLS_MONTHLY: [ColDef; 4] = [
    ColDef::new("month", "Month", 140.0, NSTextAlignment::Left),
    ColDef::new("income", "Income", 150.0, NSTextAlignment::Right),
    ColDef::new("expense", "Expenses", 150.0, NSTextAlignment::Right),
    ColDef::new("net", "Net", 150.0, NSTextAlignment::Right),
];

pub const COLS_EXP: [ColDef; 5] = [
    ColDef::new("date", "Date", 100.0, NSTextAlignment::Left),
    ColDef::new("name", "Name", 240.0, NSTextAlignment::Left),
    ColDef::new("category", "Category", 150.0, NSTextAlignment::Left),
    ColDef::new("amount", "Amount", 130.0, NSTextAlignment::Right),
    ColDef::new("notes", "Notes", 260.0, NSTextAlignment::Left),
];

pub const COLS_INC: [ColDef; 5] = [
    ColDef::new("date", "Date", 100.0, NSTextAlignment::Left),
    ColDef::new("name", "Name", 240.0, NSTextAlignment::Left),
    ColDef::new("source", "Source", 160.0, NSTextAlignment::Left),
    ColDef::new("amount", "Amount", 130.0, NSTextAlignment::Right),
    ColDef::new("notes", "Notes", 260.0, NSTextAlignment::Left),
];

pub const COLS_INV: [ColDef; 7] = [
    ColDef::new("name", "Name", 190.0, NSTextAlignment::Left),
    ColDef::new("type", "Type", 110.0, NSTextAlignment::Left),
    ColDef::new("currency", "Ccy", 60.0, NSTextAlignment::Left),
    ColDef::new("cost", "Cost", 110.0, NSTextAlignment::Right),
    ColDef::new("mv", "Market Value", 120.0, NSTextAlignment::Right),
    ColDef::new("cad", "Value (CAD)", 130.0, NSTextAlignment::Right),
    ColDef::new("updated_at", "Updated", 150.0, NSTextAlignment::Left),
];

pub const COLS_SNAP: [ColDef; 5] = [
    ColDef::new("recorded_at", "Recorded At", 170.0, NSTextAlignment::Left),
    ColDef::new("cost", "Cost", 120.0, NSTextAlignment::Right),
    ColDef::new("mv", "Market Value", 130.0, NSTextAlignment::Right),
    ColDef::new("fx", "FX", 70.0, NSTextAlignment::Right),
    ColDef::new("cad", "Value (CAD)", 140.0, NSTextAlignment::Right),
];

pub const COLS_FIRE_YEARS: [ColDef; 5] = [
    ColDef::new("year", "Year #", 80.0, NSTextAlignment::Right),
    ColDef::new("age", "Age", 70.0, NSTextAlignment::Right),
    ColDef::new("fire", "FIRE Portfolio", 160.0, NSTextAlignment::Right),
    ColDef::new("coast", "Coast Portfolio", 160.0, NSTextAlignment::Right),
    ColDef::new("mc", "MC Median (p50)", 170.0, NSTextAlignment::Right),
];

pub fn table_columns(tag: isize) -> Option<&'static [ColDef]> {
    match tag {
        T_MONTHLY => Some(&COLS_MONTHLY),
        T_EXP => Some(&COLS_EXP),
        T_INC => Some(&COLS_INC),
        T_INV => Some(&COLS_INV),
        T_SNAP => Some(&COLS_SNAP),
        T_FIRE_YEARS => Some(&COLS_FIRE_YEARS),
        _ => None,
    }
}

fn compare_str(a: &str, b: &str, asc: bool) -> std::cmp::Ordering {
    let o = a.cmp(b);
    if asc {
        o
    } else {
        o.reverse()
    }
}

fn compare_num(a: f64, b: f64, asc: bool) -> std::cmp::Ordering {
    let o = a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal);
    if asc {
        o
    } else {
        o.reverse()
    }
}

pub fn current_range(s: &AppState) -> TimeRange {
    let all_start = earliest_data_month(
        &s.budget.data.incomes,
        &s.budget.data.expenses,
        &s.budget.data.snapshots,
    );
    if s.budget.range_preset == RangePreset::Custom {
        let start = parse_date(&s.budget.custom_start).unwrap_or(all_start);
        let end = parse_date(&s.budget.custom_end).unwrap_or_else(sam_desktop_core::date::today);
        return TimeRange {
            start: start.min(end),
            end: start.max(end),
            preset: RangePreset::Custom,
        };
    }
    sam_desktop_core::budget::range_from_preset(s.budget.range_preset, all_start)
}

pub fn ensure_inv_selection(s: &mut AppState) {
    if s.budget.data.investments.is_empty() {
        s.budget.inv_selected = None;
        return;
    }
    let cur_ok = s
        .budget
        .inv_selected
        .as_ref()
        .is_some_and(|id| s.budget.data.investments.iter().any(|i| &i.id == id));
    if !cur_ok {
        let sorted = sorted_investments(s);
        s.budget.inv_selected = sorted.first().map(|i| i.id.clone());
    }
}

fn sorted_investments(s: &AppState) -> Vec<&Investment> {
    let mut list: Vec<&Investment> = s.budget.data.investments.iter().collect();
    let (col, asc) = &s.budget.inv_sort;
    list.sort_by(|a, b| {
        let o = match col.as_str() {
            "name" => a.name.cmp(&b.name),
            "type" => a.kind.cmp(&b.kind),
            "currency" => a.currency.as_str().cmp(b.currency.as_str()),
            "cost" => a
                .total_cost
                .partial_cmp(&b.total_cost)
                .unwrap_or(std::cmp::Ordering::Equal),
            "mv" => a
                .total_market_value
                .partial_cmp(&b.total_market_value)
                .unwrap_or(std::cmp::Ordering::Equal),
            "cad" => a
                .cad_value()
                .partial_cmp(&b.cad_value())
                .unwrap_or(std::cmp::Ordering::Equal),
            _ => a.updated_at.cmp(&b.updated_at),
        };
        if *asc {
            o
        } else {
            o.reverse()
        }
    });
    list
}

pub fn table_data(s: &AppState, tag: isize) -> TableData {
    match tag {
        T_MONTHLY => {
            let range = current_range(s);
            let mut rows =
                compute_monthly_totals(range, &s.budget.data.incomes, &s.budget.data.expenses);
            if let Some((col, asc)) = &s.budget.month_sort {
                rows.sort_by(|a, b| match col.as_str() {
                    "income" => compare_num(a.1, b.1, *asc),
                    "expense" => compare_num(a.2, b.2, *asc),
                    "net" => compare_num(a.3, b.3, *asc),
                    _ => compare_str(&a.0, &b.0, *asc),
                });
            }
            TableData {
                ids: rows.iter().map(|r| r.0.clone()).collect(),
                rows: rows
                    .into_iter()
                    .map(|(m, i, e, n)| {
                        vec![
                            Cell::text(m),
                            Cell::num(format_cad(i), Tone::Label),
                            Cell::num(format_cad(e), Tone::Label),
                            Cell::num(format_cad(n), if n < 0.0 { Tone::Red } else { Tone::Label }),
                        ]
                    })
                    .collect(),
            }
        }
        T_EXP => {
            let mut list = s.filtered_expenses();
            let (col, asc) = &s.budget.exp_sort;
            list.sort_by(|a, b| match col.as_str() {
                "name" => compare_str(&a.name, &b.name, *asc),
                "category" => compare_str(&a.category, &b.category, *asc),
                "amount" => compare_num(a.amount, b.amount, *asc),
                "notes" => compare_str(
                    a.notes.as_deref().unwrap_or(""),
                    b.notes.as_deref().unwrap_or(""),
                    *asc,
                ),
                _ => {
                    let o = a.date.cmp(&b.date);
                    if *asc {
                        o
                    } else {
                        o.reverse()
                    }
                }
            });
            TableData {
                ids: list.iter().map(|e| e.id.clone()).collect(),
                rows: list
                    .into_iter()
                    .map(|e| {
                        vec![
                            Cell::tone(e.date, Tone::Secondary),
                            Cell::text(e.name),
                            Cell::text(e.category),
                            Cell::num(format_cad(e.amount), Tone::Label),
                            Cell::tone(e.notes.unwrap_or_default(), Tone::Secondary),
                        ]
                    })
                    .collect(),
            }
        }
        T_INC => {
            let mut list = s.filtered_incomes();
            let (col, asc) = &s.budget.inc_sort;
            list.sort_by(|a, b| match col.as_str() {
                "name" => compare_str(&a.name, &b.name, *asc),
                "source" => compare_str(
                    a.source.as_deref().unwrap_or(""),
                    b.source.as_deref().unwrap_or(""),
                    *asc,
                ),
                "amount" => compare_num(a.amount, b.amount, *asc),
                "notes" => compare_str(
                    a.notes.as_deref().unwrap_or(""),
                    b.notes.as_deref().unwrap_or(""),
                    *asc,
                ),
                _ => {
                    let o = a.date.cmp(&b.date);
                    if *asc {
                        o
                    } else {
                        o.reverse()
                    }
                }
            });
            TableData {
                ids: list.iter().map(|e| e.id.clone()).collect(),
                rows: list
                    .into_iter()
                    .map(|e| {
                        vec![
                            Cell::tone(e.date, Tone::Secondary),
                            Cell::text(e.name),
                            Cell::text(e.source.unwrap_or_default()),
                            Cell::num(format_cad(e.amount), Tone::Label),
                            Cell::tone(e.notes.unwrap_or_default(), Tone::Secondary),
                        ]
                    })
                    .collect(),
            }
        }
        T_INV => {
            let list = sorted_investments(s);
            TableData {
                ids: list.iter().map(|i| i.id.clone()).collect(),
                rows: list
                    .into_iter()
                    .map(|i| {
                        vec![
                            Cell::bold(&i.name),
                            Cell::text(&i.kind),
                            Cell::tone(i.currency.as_str(), Tone::Secondary),
                            Cell::num(format_cad(i.total_cost), Tone::Label),
                            Cell::num(format_cad(i.total_market_value), Tone::Label),
                            Cell::num(format_cad(i.cad_value()), Tone::Label),
                            Cell::tone(
                                i.updated_at.get(..10).unwrap_or(&i.updated_at),
                                Tone::Secondary,
                            ),
                        ]
                    })
                    .collect(),
            }
        }
        T_SNAP => {
            let inv_id = s.budget.inv_selected.clone().unwrap_or_default();
            let mut list: Vec<&InvestmentSnapshot> = s
                .budget
                .data
                .snapshots
                .iter()
                .filter(|sn| sn.investment_id == inv_id)
                .collect();
            let (col, asc) = &s.budget.snap_sort;
            list.sort_by(|a, b| match col.as_str() {
                "cost" => compare_num(a.total_cost, b.total_cost, *asc),
                "mv" => compare_num(a.total_market_value, b.total_market_value, *asc),
                "fx" => compare_num(a.exchange_rate, b.exchange_rate, *asc),
                "cad" => compare_num(a.cad_value(), b.cad_value(), *asc),
                _ => {
                    let o = a.recorded_at.cmp(&b.recorded_at);
                    if *asc {
                        o
                    } else {
                        o.reverse()
                    }
                }
            });
            TableData {
                ids: list.iter().map(|sn| sn.id.clone()).collect(),
                rows: list
                    .into_iter()
                    .map(|sn| {
                        vec![
                            Cell::text(sn.recorded_at.get(..16).unwrap_or(&sn.recorded_at)),
                            Cell::num(format_cad(sn.total_cost), Tone::Label),
                            Cell::num(format_cad(sn.total_market_value), Tone::Label),
                            Cell::num(format!("{:.4}", sn.exchange_rate), Tone::Secondary),
                            Cell::num(format_cad(sn.cad_value()), Tone::Label),
                        ]
                    })
                    .collect(),
            }
        }
        T_FIRE_YEARS => {
            let sims = fire_sims(s);
            let age = num_or(&s.budget.fire.current_age, 0.0);
            let mc = s.budget.fire.mc_result.as_ref();
            let mut rows_v = Vec::new();
            for y in 0..=sims.horizon {
                let fv = sims
                    .classic
                    .get(y as usize)
                    .map(|x| x.portfolio)
                    .unwrap_or(0.0);
                let kv = sims
                    .coast
                    .get(y as usize)
                    .map(|x| x.portfolio)
                    .unwrap_or(0.0);
                let mv = mc
                    .and_then(|m| m.percentiles.iter().find(|p| p.year == y))
                    .map(|p| format_cad_compact(p.p50))
                    .unwrap_or_else(|| "—".into());
                rows_v.push(vec![
                    Cell::num(y.to_string(), Tone::Secondary),
                    Cell::num(format!("{:.0}", age + y as f64), Tone::Secondary),
                    Cell::num(format_cad_compact(fv), Tone::Label),
                    Cell::num(format_cad_compact(kv), Tone::Label),
                    Cell::num(mv, Tone::Secondary),
                ]);
            }
            TableData {
                rows: rows_v,
                ids: Vec::new(),
            }
        }
        _ => TableData::default(),
    }
}

// ── Views ────────────────────────────────────────────────────────────────────

pub fn build_dashboard(s: &AppState, refs: &mut BuiltRefs, target: &UiTarget) -> Retained<NSView> {
    let mtm = s.mtm;
    let root = vbox(mtm);
    root.set_edge_padding(20.0, 14.0);

    let range = current_range(s);
    let (inc, exp, net, invest) = range_stats(
        range,
        &s.budget.data.incomes,
        &s.budget.data.expenses,
        &s.budget.data.investments,
    );
    let tile = s.budget.range_preset.tile_label();

    // Summary strip panel
    let outer_box = PanelBox::new_panel(mtm);
    let row_h = hbox(mtm);
    row_h.set_edge_padding(0.0, 18.0);
    let c1 = summary_col(
        mtm,
        &format!("Income ({tile})"),
        &format_cad(inc),
        Tone::Label,
    );
    refs.add_label("bud.s0.label", &c1.0);
    refs.add_label("bud.s0.val", &c1.1);
    let c2 = summary_col(
        mtm,
        &format!("Expenses ({tile})"),
        &format_cad(exp),
        Tone::Label,
    );
    refs.add_label("bud.s1.label", &c2.0);
    refs.add_label("bud.s1.val", &c2.1);
    let c3 = summary_col(
        mtm,
        &format!("Net ({tile})"),
        &format_cad(net),
        if net < 0.0 { Tone::Red } else { Tone::Label },
    );
    refs.add_label("bud.s2.label", &c3.0);
    refs.add_label("bud.s2.val", &c3.1);
    let c4 = summary_col(mtm, "Investments (CAD)", &format_cad(invest), Tone::Label);
    refs.add_label("bud.s3.label", &c4.0);
    refs.add_label("bud.s3.val", &c4.1);
    for (i, c) in [c1, c2, c3, c4].into_iter().enumerate() {
        let _ = i;
        row_h.add_flex(&c.2, Some(200.0));
    }
    outer_box.addSubview(&row_h);
    root.add_flex(&autorelease_to_view(outer_box), Some(104.0));

    // Custom date range row (compact native controls)
    let custom_row = hbox(mtm);
    custom_row.set_edge_padding(0.0, 8.0);
    custom_row.add_flex(
        &label(
            mtm,
            "Custom range:",
            12.0,
            &NSColor::secondaryLabelColor(),
            unsafe { NSFontWeightRegular },
        ),
        Some(100.0),
    );
    custom_row.add_flex(
        &text_field(
            mtm,
            &s.budget.custom_start,
            "YYYY-MM-DD",
            125.0,
            TF_BUD_CUSTOM_START,
            target,
        ),
        Some(125.0),
    );
    custom_row.add_flex(
        &label(mtm, "to", 12.0, &NSColor::secondaryLabelColor(), unsafe {
            NSFontWeightRegular
        }),
        Some(24.0),
    );
    custom_row.add_flex(
        &text_field(
            mtm,
            &s.budget.custom_end,
            "YYYY-MM-DD",
            125.0,
            TF_BUD_CUSTOM_END,
            target,
        ),
        Some(125.0),
    );
    custom_row.add_flex(&button(mtm, "Apply", BUD_APPLY_CUSTOM, target), Some(72.0));
    custom_row.add_flex(
        &secondary(
            mtm,
            &format!(
                "Active: {} – {}",
                format_date(range.start),
                format_date(range.end)
            ),
            12.0,
        ),
        None,
    );
    root.add_flex(&custom_row, Some(28.0));

    // Section header with Table / Chart segmented control
    let sec_row = hbox(mtm);
    sec_row.set_edge_padding(0.0, 10.0);
    sec_row.add_flex(&heading(mtm, "Monthly summary", 14.0), Some(130.0));
    let view_seg = segmented(
        mtm,
        &["Table", "Chart"],
        s.budget.monthly_chart as isize,
        BUD_VIEW_SEG,
        target,
    );
    sec_row.add_flex(&view_seg, Some(140.0));
    sec_row.add_flex(
        &NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 1.0, 1.0)),
        None,
    );
    root.add_flex(&sec_row, Some(30.0));

    if s.budget.monthly_chart {
        let canvas = CanvasView::new_canvas(mtm, CANVAS_BUD_CHARTS);
        let scroll =
            NSScrollView::initWithFrame(mtm.alloc::<NSScrollView>(), rect(0.0, 0.0, 860.0, 440.0));
        canvas.setFrameSize(NSSize {
            width: 840.0,
            height: 820.0,
        });
        scroll.setDocumentView(Some(&canvas));
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        refs.canvases.push(canvas.clone());
        root.add_flex(&scroll, None);
    } else {
        let (_sc, table) = make_table(
            mtm,
            T_MONTHLY,
            &COLS_MONTHLY,
            target,
            false,
            NSTableViewStyle::FullWidth,
        );
        refs.add_table(T_MONTHLY, &table);
        root.add_flex(&_sc, None);
    }

    root.setFrameSize(NSSize {
        width: 920.0,
        height: 700.0,
    });
    root.relayout_now();
    ns_view_of(root)
}

fn summary_col(
    mtm: Mtm,
    title: &str,
    val: &str,
    tone: Tone,
) -> (
    Retained<NSTextField>,
    Retained<NSTextField>,
    Retained<VBoxView>,
) {
    let v = vbox(mtm);
    v.set_edge_padding(0.0, 4.0);
    let tl = label(mtm, title, 11.0, &NSColor::secondaryLabelColor(), unsafe {
        NSFontWeightSemibold
    });
    let vl = label(mtm, val, 22.0, &tone.color(), unsafe {
        NSFontWeightSemibold
    });
    v.add_flex(&tl, Some(18.0));
    v.add_flex(&vl, Some(32.0));
    (tl, vl, v)
}

pub fn build_ledger(
    s: &AppState,
    refs: &mut BuiltRefs,
    target: &UiTarget,
    is_inc: bool,
) -> Retained<NSView> {
    let mtm = s.mtm;
    let (tag, cols) = if is_inc {
        (T_INC, &COLS_INC[..])
    } else {
        (T_EXP, &COLS_EXP[..])
    };
    let (scroll, table) = make_table(mtm, tag, cols, target, true, NSTableViewStyle::FullWidth);
    refs.add_table(tag, &table);
    let root = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 900.0, 600.0));
    scroll.setFrame(root.bounds());
    scroll.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    scroll.setBorderType(NSBorderType::NoBorder);
    root.addSubview(&scroll);
    root
}

fn labelled_pane(
    mtm: Mtm,
    title: &str,
    label_key: &str,
    scroll: &NSScrollView,
    refs: &mut BuiltRefs,
) -> Retained<NSView> {
    let v = vbox(mtm);
    v.set_edge_padding(0.0, 0.0);
    let hdr = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 400.0, 26.0));
    let l = heading(mtm, title, 12.0);
    l.setFrame(rect(10.0, 4.0, 380.0, 18.0));
    hdr.addSubview(&l);
    refs.add_label(label_key, &l);
    v.add_flex(&hdr, Some(26.0));
    v.add_flex(scroll, None);
    v.setFrameSize(NSSize {
        width: 600.0,
        height: 300.0,
    });
    v.relayout_now();
    ns_view_of(v)
}

pub fn build_investments(
    s: &AppState,
    refs: &mut BuiltRefs,
    target: &UiTarget,
) -> Retained<NSView> {
    let mtm = s.mtm;
    let root = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 900.0, 600.0));

    let (h_scroll, h_table) = make_table(
        mtm,
        T_INV,
        &COLS_INV,
        target,
        true,
        NSTableViewStyle::FullWidth,
    );
    refs.add_table(T_INV, &h_table);
    h_scroll.setBorderType(NSBorderType::NoBorder);
    let top_pane = labelled_pane(mtm, "Holdings", "inv.holdings_title", &h_scroll, refs);

    let (s_scroll, s_table) = make_table(
        mtm,
        T_SNAP,
        &COLS_SNAP,
        target,
        false,
        NSTableViewStyle::FullWidth,
    );
    refs.add_table(T_SNAP, &s_table);
    s_scroll.setBorderType(NSBorderType::NoBorder);
    let bot_pane = labelled_pane(mtm, "Snapshots", "inv.snap_title", &s_scroll, refs);

    let split = NSSplitView::initWithFrame(mtm.alloc::<NSSplitView>(), root.bounds());
    split.setVertical(false);
    split.setDividerStyle(NSSplitViewDividerStyle::Thin);
    split.setAutosaveName(Some(&ns("SamBudgetInvSplit")));
    top_pane.setFrame(rect(0.0, 270.0, 900.0, 330.0));
    bot_pane.setFrame(rect(0.0, 0.0, 900.0, 270.0));
    split.addSubview(&top_pane);
    split.addSubview(&bot_pane);
    top_pane.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    bot_pane.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    split.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    split.adjustSubviews();
    root.addSubview(&split);
    root
}

pub fn build_fire(s: &AppState, refs: &mut BuiltRefs, target: &UiTarget) -> Retained<NSView> {
    let mtm = s.mtm;
    let root = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 1000.0, 640.0));

    // Left form inspector in native scroll view
    let form_scroll =
        NSScrollView::initWithFrame(mtm.alloc::<NSScrollView>(), rect(0.0, 0.0, 310.0, 640.0));
    form_scroll.setHasVerticalScroller(true);
    form_scroll.setAutohidesScrollers(true);
    form_scroll.setBorderType(NSBorderType::NoBorder);
    form_scroll.setDrawsBackground(true);
    form_scroll.setBackgroundColor(&NSColor::controlBackgroundColor());

    let f = &s.budget.fire;
    let fields: [(&str, &str); 12] = [
        ("Annual expenses (CAD)", f.annual_expenses.as_str()),
        ("Withdrawal rate (%)", f.withdrawal_rate.as_str()),
        ("Current investments (CAD)", f.portfolio.as_str()),
        ("Annual savings (CAD)", f.annual_savings.as_str()),
        ("Nominal return (% / yr)", f.expected_return.as_str()),
        ("Inflation (% / yr)", f.inflation.as_str()),
        ("Current age", f.current_age.as_str()),
        ("Coast start age", f.coast_start_age.as_str()),
        ("Retirement age", f.retire_age.as_str()),
        ("Plan-until age", f.end_age.as_str()),
        ("MC volatility (% std dev)", f.mc_std_dev.as_str()),
        ("MC simulations", f.mc_num_sims.as_str()),
    ];
    let doc_h = fields.len() as f64 * 56.0 + 110.0;
    let form_v = vbox(mtm);
    form_v.set_edge_padding(16.0, 2.0);
    form_v.setFrameSize(NSSize {
        width: 310.0,
        height: doc_h,
    });
    form_v.add_flex(&heading(mtm, "Inputs", 15.0), Some(24.0));
    for (i, (lbl, val)) in fields.iter().enumerate() {
        form_v.add_flex(
            &label(mtm, lbl, 11.5, &NSColor::secondaryLabelColor(), unsafe {
                NSFontWeightRegular
            }),
            Some(18.0),
        );
        form_v.add_flex(
            &text_field(mtm, val, "", 270.0, TF_FIRE_BASE + i as isize, target),
            Some(25.0),
        );
        form_v.add_flex(
            &NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 1.0, 1.0)),
            Some(8.0),
        );
    }
    let btn_row = hbox(mtm);
    btn_row.set_edge_padding(0.0, 8.0);
    btn_row.add_flex(
        &button(mtm, "Reset to Actuals", FIRE_RESET_DEFAULTS, target),
        Some(130.0),
    );
    let mc_btn = button(mtm, "Run Monte Carlo", FIRE_RUN_MC, target);
    btn_row.add_flex(&mc_btn, Some(135.0));
    refs.add_button("fire.run_mc", &mc_btn);
    btn_row.setFrameSize(NSSize {
        width: 280.0,
        height: 28.0,
    });
    form_v.add_flex(&btn_row, Some(30.0));
    form_v.relayout_now();
    form_scroll.setDocumentView(Some(&form_v));
    form_scroll.layoutSubtreeIfNeeded();
    let top_y = (doc_h - form_scroll.contentSize().height).max(0.0);
    form_scroll
        .contentView()
        .scrollToPoint(NSPoint { x: 0.0, y: top_y });

    // Right pane: summary metrics + chart or table
    let right = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(310.0, 0.0, 690.0, 640.0));
    let r_v = vbox(mtm);
    r_v.set_edge_padding(18.0, 12.0);

    let exp = num_or(&f.annual_expenses, 0.0);
    let wr = num_or(&f.withdrawal_rate, 2.0) / 100.0;
    let pv = num_or(&f.portfolio, 0.0);
    let age = num_or(&f.current_age, 28.0);
    let retire = num_or(&f.retire_age, 40.0);
    let r = real_return(&f.expected_return, &f.inflation);
    let years_to_retire = (retire - age).max(0.0);
    let growth = (1.0 + r).powf(years_to_retire);
    let fire_number = if wr > 0.0 { exp / wr } else { f64::INFINITY };
    let coast_target = if growth > 0.0 {
        fire_number / growth
    } else {
        f64::INFINITY
    };
    let years = years_to_reach(pv, fire_number, num_or(&f.annual_savings, 0.0), r);

    let mrow = hbox(mtm);
    mrow.set_edge_padding(0.0, 14.0);
    let m1 = summary_col(
        mtm,
        "FIRE Number (today's $)",
        &format_cad(fire_number),
        Tone::Label,
    );
    refs.add_label("fire.m1", &m1.1);
    let m2 = summary_col(
        mtm,
        "Coast FIRE Target (today)",
        &format_cad(coast_target),
        Tone::Label,
    );
    refs.add_label("fire.m2", &m2.1);
    let m3 = summary_col(mtm, "Years to FIRE", &format_years(years), Tone::Label);
    refs.add_label("fire.m3", &m3.1);
    let mc_rate = f
        .mc_result
        .as_ref()
        .map(|m| format!("{:.1}%", m.success_rate * 100.0))
        .unwrap_or_else(|| "—".into());
    let m4 = summary_col(mtm, "MC Success Rate", &mc_rate, Tone::Label);
    refs.add_label("fire.m4", &m4.1);
    for c in [m1, m2, m3, m4] {
        mrow.add_flex(&c.2, Some(160.0));
    }
    r_v.add_flex(&mrow, Some(62.0));

    let sub = secondary(mtm, &fire_subtitle(s), 11.5);
    refs.add_label("fire.mc.subtitle", &sub);
    r_v.add_flex(&sub, Some(18.0));

    if s.budget.fire_chart_view {
        let canvas = CanvasView::new_canvas(mtm, CANVAS_FIRE);
        canvas.setFrameSize(NSSize {
            width: 660.0,
            height: 480.0,
        });
        refs.canvases.push(canvas.clone());
        r_v.add_flex(&canvas, None);
    } else {
        let (sc, table) = make_table(
            mtm,
            T_FIRE_YEARS,
            &COLS_FIRE_YEARS,
            target,
            false,
            NSTableViewStyle::FullWidth,
        );
        refs.add_table(T_FIRE_YEARS, &table);
        r_v.add_flex(&sc, None);
    }

    right.addSubview(&r_v);
    r_v.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    r_v.setFrame(right.bounds());

    let split = NSSplitView::initWithFrame(mtm.alloc::<NSSplitView>(), root.bounds());
    split.setVertical(true);
    split.setDividerStyle(NSSplitViewDividerStyle::Thin);
    split.setAutosaveName(Some(&ns("SamBudgetFireSplit")));
    form_scroll.setFrame(rect(0.0, 0.0, 310.0, 640.0));
    right.setFrame(rect(310.0, 0.0, 690.0, 640.0));
    split.addSubview(&form_scroll);
    split.addSubview(&right);
    form_scroll.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);
    right.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    split.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    root.addSubview(&split);
    root
}

fn fire_subtitle(s: &AppState) -> String {
    let f = &s.budget.fire;
    if f.mc_running {
        return "Running Monte Carlo…".into();
    }
    if let Some(mc) = &f.mc_result {
        return format!(
            "Monte Carlo: median end {} · p10 end {} · median at retirement {} · effective withdrawal {:.2}%",
            format_cad(mc.median_end), format_cad(mc.p10_end), format_cad(mc.median_retire_portfolio), mc.effective_withdrawal_rate
        );
    }
    "Blue = Classic FIRE · Purple = Coast FIRE · Shaded band = Monte Carlo p10–p90".into()
}

// ── Drawing ──────────────────────────────────────────────────────────────────

fn hex_color(hex: &str) -> Retained<NSColor> {
    let h = hex.trim_start_matches('#');
    let r = u32::from_str_radix(h.get(0..2).unwrap_or("00"), 16).unwrap_or(0) as f64 / 255.0;
    let g = u32::from_str_radix(h.get(2..4).unwrap_or("00"), 16).unwrap_or(0) as f64 / 255.0;
    let b = u32::from_str_radix(h.get(4..6).unwrap_or("00"), 16).unwrap_or(0) as f64 / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

fn draw_legend(items: &[(&str, &Retained<NSColor>)], x: f64, y: f64) {
    let mut cx = x;
    let f = regular_font(11.5);
    for (label_text, color) in items {
        fill_round(rect(cx, y + 2.0, 10.0, 10.0), 2.5, color);
        draw_str(label_text, cx + 15.0, y, &f, &NSColor::labelColor());
        cx += 20.0 + measure_str(label_text, &f).width + 22.0;
    }
}

pub fn draw_dashboard(canvas: &CanvasView, s: &AppState) {
    let b = canvas.bounds();
    let w = b.size.width.max(600.0);
    let range = current_range(s);
    let months = compute_monthly_totals(range, &s.budget.data.incomes, &s.budget.data.expenses);
    let f_title = semibold_font(13.0);
    let lbl = NSColor::labelColor();
    let sec = NSColor::secondaryLabelColor();

    let blue = hex_color("#007aff");
    let orange = hex_color("#ff9500");

    // Top chart: monthly income vs expenses grouped bars
    draw_str("Monthly Income vs Expenses", 20.0, 14.0, &f_title, &lbl);
    draw_legend(&[("Income", &blue), ("Expenses", &orange)], 20.0, 38.0);

    let plot_x = 66.0;
    let plot_w = (w - plot_x - 24.0).max(200.0);
    let plot_y = 74.0;
    let plot_h = 210.0;
    let max_v = months.iter().map(|m| m.1.max(m.2)).fold(1.0, f64::max);

    for step in 0..=4 {
        let gy = plot_y + plot_h - (step as f64 / 4.0) * plot_h;
        draw_hline(
            gy,
            plot_x,
            plot_x + plot_w,
            &alpha_color(&NSColor::gridColor(), 0.5),
        );
        let val = max_v * step as f64 / 4.0;
        draw_str_right(
            &format_cad_compact(val),
            plot_x - 8.0,
            gy - 7.0,
            &regular_font(10.0),
            &sec,
        );
    }

    let n = months.len().max(1);
    let slot = plot_w / n as f64;
    let bw = (slot * 0.36).min(24.0);
    for (i, (mkey, inc, exp, _)) in months.iter().enumerate() {
        let gx = plot_x + i as f64 * slot + (slot - bw * 2.0 - 2.0) / 2.0;
        let ih = (inc / max_v) * plot_h;
        let eh = (exp / max_v) * plot_h;
        fill_round(rect(gx, plot_y + plot_h - ih, bw, ih), 2.0, &blue);
        fill_round(
            rect(gx + bw + 2.0, plot_y + plot_h - eh, bw, eh),
            2.0,
            &orange,
        );
        if n <= 24 || i % 2 == 0 {
            draw_str_center(
                mkey.get(5..7).unwrap_or(mkey.as_str()),
                gx + bw,
                plot_y + plot_h + 8.0,
                &regular_font(10.0),
                &sec,
            );
            if slot > 42.0 {
                draw_str_center(
                    mkey.get(..4).unwrap_or(mkey.as_str()),
                    gx + bw,
                    plot_y + plot_h + 22.0,
                    &regular_font(9.0),
                    &sec,
                );
            }
        }
    }

    // Bottom: top categories horizontal bars
    let cats = expenses_by_category(range, &s.budget.data.expenses);
    let top: Vec<(String, f64)> = cats.into_iter().take(8).collect();
    let base_y = 322.0;
    draw_str("Top Expense Categories", 20.0, base_y, &f_title, &lbl);
    let max_cat = top.iter().map(|(_, v)| *v).fold(1.0, f64::max);
    let bar_x = 160.0;
    let bar_max_w = (w - bar_x - 150.0).max(100.0);
    for (i, (cat, val)) in top.iter().enumerate() {
        let y = base_y + 30.0 + i as f64 * 28.0;
        draw_str_right(cat, bar_x - 12.0, y + 4.0, &regular_font(12.0), &lbl);
        let bw = (val / max_cat) * bar_max_w;
        fill_round(
            rect(bar_x, y, bw.max(2.0), 20.0),
            3.0,
            &alpha_color(&orange, 0.85),
        );
        draw_str(
            &format_cad(*val),
            bar_x + bw + 8.0,
            y + 3.0,
            &tabular_font(11.0),
            &sec,
        );
    }
}

struct FireSims {
    classic: Vec<sam_desktop_core::budget::fire::SimYear>,
    coast: Vec<sam_desktop_core::budget::fire::SimYear>,
    horizon: i32,
    fire_number: f64,
}

fn fire_sims(s: &AppState) -> FireSims {
    let f = &s.budget.fire;
    let exp = num_or(&f.annual_expenses, 0.0);
    let wr = num_or(&f.withdrawal_rate, 2.0) / 100.0;
    let pv = num_or(&f.portfolio, 0.0);
    let sav = num_or(&f.annual_savings, 0.0);
    let r = real_return(&f.expected_return, &f.inflation);
    let age = num_or(&f.current_age, 0.0);
    let retire = num_or(&f.retire_age, 0.0);
    let end = num_or(&f.end_age, 95.0);
    let horizon = clamp_horizon(end - age);
    let years_to_retire = (retire - age).max(0.0);
    let fire_number = if wr > 0.0 { exp / wr } else { f64::INFINITY };
    let classic = simulate(pv, r, horizon, sav, exp, |_y, p| p >= fire_number);
    let coast_horizon = clamp_horizon((years_to_retire + 1.0).max(end - age));
    let coast = simulate(pv, r, coast_horizon, 0.0, exp, |y, _p| {
        (y as f64) >= years_to_retire
    });
    let max_y = classic
        .iter()
        .chain(coast.iter())
        .map(|y| y.year)
        .max()
        .unwrap_or(horizon);
    FireSims {
        classic,
        coast,
        horizon: max_y,
        fire_number,
    }
}

pub fn draw_fire(canvas: &CanvasView, s: &AppState) {
    let b = canvas.bounds();
    let w = b.size.width.max(420.0);
    let h = b.size.height.max(420.0);
    let lbl = NSColor::labelColor();
    let sec = NSColor::secondaryLabelColor();
    let blue = hex_color("#007aff");
    let purple = hex_color("#af52de");

    let sims = fire_sims(s);
    let age = num_or(&s.budget.fire.current_age, 0.0);

    // ── Top chart: Classic vs Coast FIRE projection ──
    draw_str(
        "FIRE & Coast Projection",
        62.0,
        10.0,
        &semibold_font(12.5),
        &lbl,
    );
    draw_legend(
        &[("Classic FIRE", &blue), ("Coast FIRE", &purple)],
        w - 270.0,
        12.0,
    );

    let px = 64.0;
    let pw = (w - px - 24.0).max(200.0);
    let py = 38.0;
    let ph = ((h - 96.0) * 0.45).max(110.0);

    let mut max_v = sims.fire_number;
    for v in sims
        .classic
        .iter()
        .map(|x| x.portfolio)
        .chain(sims.coast.iter().map(|x| x.portfolio))
    {
        if v.is_finite() && v > max_v {
            max_v = v;
        }
    }
    if !max_v.is_finite() || max_v <= 0.0 {
        max_v = 1.0;
    }
    max_v *= 1.06;

    for step in 0..=3 {
        let gy = py + ph - (step as f64 / 3.0) * ph;
        draw_hline(gy, px, px + pw, &alpha_color(&NSColor::gridColor(), 0.45));
        draw_str_right(
            &format_cad_compact(max_v * step as f64 / 3.0),
            px - 8.0,
            gy - 6.0,
            &regular_font(10.0),
            &sec,
        );
    }
    if sims.fire_number.is_finite() && sims.fire_number <= max_v {
        let ty = py + ph - (sims.fire_number / max_v) * ph;
        draw_hline(
            ty,
            px,
            px + pw,
            &alpha_color(&NSColor::systemRedColor(), 0.45),
        );
    }

    let draw_line = |vals: Vec<(i32, f64)>,
                     color: &NSColor,
                     width: f64,
                     y_base: f64,
                     y_h: f64,
                     max_y_v: f64,
                     max_yr: i32| {
        let path = objc2_app_kit::NSBezierPath::bezierPath();
        path.setLineWidth(width);
        color.setStroke();
        for (i, (yr, val)) in vals.iter().enumerate() {
            let x = px + (*yr as f64 / max_yr.max(1) as f64) * pw;
            let y = y_base + y_h - (val.max(0.0).min(max_y_v) / max_y_v) * y_h;
            if i == 0 {
                path.moveToPoint(NSPoint { x, y });
            } else {
                path.lineToPoint(NSPoint { x, y });
            }
        }
        path.stroke();
    };

    let c_pts: Vec<(i32, f64)> = sims.classic.iter().map(|p| (p.year, p.portfolio)).collect();
    let k_pts: Vec<(i32, f64)> = sims.coast.iter().map(|p| (p.year, p.portfolio)).collect();
    draw_line(c_pts, &blue, 2.2, py, ph, max_v, sims.horizon);
    draw_line(k_pts, &purple, 2.0, py, ph, max_v, sims.horizon);

    // ── Bottom chart: Monte Carlo percentile fan ──
    let mc_base = py + ph + 42.0;
    let mc_h = (h - mc_base - 44.0).max(100.0);
    draw_str(
        "Monte Carlo Percentiles",
        62.0,
        mc_base - 26.0,
        &semibold_font(12.5),
        &lbl,
    );

    if let Some(mc) = &s.budget.fire.mc_result {
        draw_legend(
            &[
                ("p50 median", &blue),
                ("p10–p25", &alpha_color(&blue, 0.55)),
            ],
            w - 240.0,
            mc_base - 24.0,
        );
        let mut mc_max = 1.0f64;
        for p in &mc.percentiles {
            if p.p50.is_finite() && p.p50 > mc_max {
                mc_max = p.p50;
            }
        }
        mc_max *= 1.1;
        for step in 0..=3 {
            let gy = mc_base + mc_h - (step as f64 / 3.0) * mc_h;
            draw_hline(gy, px, px + pw, &alpha_color(&NSColor::gridColor(), 0.4));
            draw_str_right(
                &format_cad_compact(mc_max * step as f64 / 3.0),
                px - 8.0,
                gy - 6.0,
                &regular_font(10.0),
                &sec,
            );
        }
        for (field, alpha, lw) in [
            (0u8, 0.25f64, 1.0f64),
            (1, 0.3, 1.0),
            (2, 0.3, 1.0),
            (3, 0.35, 1.0),
            (4, 0.35, 1.0),
            (10, 0.6, 1.3),
            (25, 0.6, 1.3),
        ] {
            let col = alpha_color(&blue, alpha);
            let pts: Vec<(i32, f64)> = mc
                .percentiles
                .iter()
                .map(|p| {
                    let v = match field {
                        0 => p.p1,
                        1 => p.p2,
                        2 => p.p3,
                        3 => p.p4,
                        4 => p.p5,
                        10 => p.p10,
                        _ => p.p25,
                    };
                    (p.year, v)
                })
                .collect();
            draw_line(pts, &col, lw, mc_base, mc_h, mc_max, sims.horizon);
        }
        let med: Vec<(i32, f64)> = mc.percentiles.iter().map(|p| (p.year, p.p50)).collect();
        draw_line(med, &blue, 2.4, mc_base, mc_h, mc_max, sims.horizon);
    } else {
        draw_str(
            if s.budget.fire.mc_running {
                "Running simulation…"
            } else {
                "Enter portfolio and annual expenses to run Monte Carlo."
            },
            px,
            mc_base + mc_h / 2.0 - 8.0,
            &regular_font(12.0),
            &sec,
        );
    }

    let step_x = ((sims.horizon as f64) / 8.0).ceil().max(1.0) as i32;
    for y in (0..=sims.horizon).step_by(step_x as usize) {
        let x = px + (y as f64 / sims.horizon.max(1) as f64) * pw;
        draw_str_center(
            &format!("Age {:.0}", age + y as f64),
            x,
            mc_base + mc_h + 8.0,
            &regular_font(10.0),
            &sec,
        );
    }
}

// ── Actions & sheets ─────────────────────────────────────────────────────────

fn fmt_dt_short(iso: &str) -> String {
    iso.get(..16).unwrap_or(iso).replace('T', " ")
}

fn find_exp(s: &AppState, id: &str) -> Option<Expense> {
    s.budget.data.expenses.iter().find(|e| e.id == id).cloned()
}

fn find_inc(s: &AppState, id: &str) -> Option<Income> {
    s.budget.data.incomes.iter().find(|i| i.id == id).cloned()
}

fn ledger_payload(
    is_inc: bool,
    name: &str,
    cat_src: &str,
    amount: &str,
    date: &str,
    notes: &str,
) -> Result<Value, String> {
    let nm = name.trim();
    let cs = cat_src.trim();
    let amt = parse_non_neg_float(amount);
    if nm.is_empty() || (!is_inc && cs.is_empty()) || amt.is_none() || date.trim().is_empty() {
        return Err(if is_inc {
            "Name, amount (≥ 0), and date are required."
        } else {
            "Name, category, amount (≥ 0), and date are required."
        }
        .into());
    }
    let notes_v = if notes.trim().is_empty() {
        Value::Null
    } else {
        Value::String(notes.trim().to_string())
    };
    if is_inc {
        Ok(
            json!({ "name": nm, "source": if cs.is_empty() { Value::Null } else { Value::String(cs.into()) }, "amount": amt.unwrap_or(0.0), "date": date.trim(), "notes": notes_v }),
        )
    } else {
        Ok(
            json!({ "name": nm, "category": cs, "amount": amt.unwrap_or(0.0), "date": date.trim(), "notes": notes_v }),
        )
    }
}

pub fn run_form_sheet(
    mtm: Mtm,
    _parent: &NSWindow,
    title: &str,
    content: &NSView,
    content_h: f64,
    ok_title: &str,
    target: &UiTarget,
) -> bool {
    let app = NSApplication::sharedApplication(mtm);
    let width = (content.frame().size.width + 32.0).max(440.0);
    let height = content_h + 76.0;
    let sheet = make_sheet_window(mtm, title, width, height);
    sheet.setStyleMask(objc2_app_kit::NSWindowStyleMask::Titled);
    let root = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, width, height));
    content.setFrameOrigin(NSPoint { x: 16.0, y: 60.0 });
    content.setFrameSize(NSSize {
        width: width - 32.0,
        height: content_h,
    });
    root.addSubview(content);

    let sep = separator_line(mtm, true);
    sep.setFrame(rect(0.0, 52.0, width, 1.0));
    root.addSubview(&sep);

    let cancel = cancel_button(mtm, "Cancel", CMD_SHEET_CANCEL, target);
    cancel.setFrame(rect(width - 200.0, 13.0, 90.0, 28.0));
    root.addSubview(&cancel);
    let ok = default_button(mtm, ok_title, CMD_SHEET_OK, target);
    ok.setFrame(rect(width - 106.0, 13.0, 90.0, 28.0));
    root.addSubview(&ok);

    sheet.setContentView(Some(&root));
    sheet.center();
    let resp = app.runModalForWindow(&sheet);
    sheet.orderOut(None);
    resp == NSModalResponseOK
}

fn read_field(f: &NSTextField) -> String {
    f.stringValue().to_string()
}

fn read_combo(c: &NSComboBox) -> String {
    c.stringValue().to_string()
}

// ── Ledger add / edit / bulk import / bulk edit sheets ────────────────────────

struct LedgerSheetRefs {
    name: Retained<NSTextField>,
    cat: Retained<NSComboBox>,
    amount: Retained<NSTextField>,
    date: Retained<NSTextField>,
    notes: Retained<NSTextField>,
}

thread_local! {
    static LEDGER_SESSION: RefCell<Option<LedgerSheetRefs>> = const { RefCell::new(None) };
}

pub fn open_ledger_sheet(
    app: &Rc<RefCell<AppState>>,
    target: &UiTarget,
    is_inc: bool,
    edit_id: Option<String>,
    duplicate: bool,
) {
    let (mtm, parent, existing_draft, _pair_map, cats) = {
        let s = app.borrow();
        let mtm = s.mtm;
        let _table = if is_inc { "incomes" } else { "expenses" };
        let existing_draft: Draft = if let Some(id) = &edit_id {
            if is_inc {
                find_inc(&s, id)
                    .map(|i| Draft {
                        name: i.name,
                        category_or_source: i.source.unwrap_or_default(),
                        amount: format!("{}", i.amount),
                        date: i.date,
                        notes: i.notes.unwrap_or_default(),
                        auto_filled: None,
                    })
                    .unwrap_or_default()
            } else {
                find_exp(&s, id)
                    .map(|e| Draft {
                        name: e.name,
                        category_or_source: e.category,
                        amount: format!("{}", e.amount),
                        date: e.date,
                        notes: e.notes.unwrap_or_default(),
                        auto_filled: None,
                    })
                    .unwrap_or_default()
            }
        } else {
            Draft {
                date: today_iso(),
                ..Draft::default()
            }
        };

        // Pairings for auto-fill (name -> category/source and reverse)
        let mut pair_map: Vec<(String, String)> = Vec::new();
        if is_inc {
            for i in &s.budget.data.incomes {
                if let Some(src) = &i.source {
                    if !pair_map.iter().any(|(a, _)| a == &i.name) {
                        pair_map.push((i.name.clone(), src.clone()));
                    }
                }
            }
        } else {
            for e in &s.budget.data.expenses {
                if !pair_map.iter().any(|(a, _)| a == &e.name) {
                    pair_map.push((e.name.clone(), e.category.clone()));
                }
            }
        }

        let mut cats: Vec<String> = pair_map.iter().map(|(_, b)| b.clone()).collect();
        cats.sort();
        cats.dedup();
        let parent = s.ui.as_ref().unwrap().window.clone();
        (mtm, parent, existing_draft, pair_map, cats)
    };

    let content = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 440.0, 230.0));
    let v = vbox(mtm);
    v.set_edge_padding(0.0, 6.0);
    v.setFrame(rect(0.0, 0.0, 440.0, 230.0));

    let cat_title = if is_inc { "Source" } else { "Category" };
    let name_row = form_row_text(mtm, "Name", &existing_draft.name, target);
    let cat_row = form_row_combo(
        mtm,
        cat_title,
        &existing_draft.category_or_source,
        &cats,
        target,
    );
    let amt_row = form_row_text(mtm, "Amount", &existing_draft.amount, target);
    let date_row = form_row_text(mtm, "Date (YYYY-MM-DD)", &existing_draft.date, target);
    let notes_row = form_row_text(mtm, "Notes (optional)", &existing_draft.notes, target);

    for r in [
        &name_row.2,
        &cat_row.2,
        &amt_row.2,
        &date_row.2,
        &notes_row.2,
    ] {
        v.add_flex(r, Some(32.0));
    }
    v.relayout_now();
    content.addSubview(&v);
    v.setFrame(content.bounds());

    LEDGER_SESSION.with(|cell| {
        *cell.borrow_mut() = Some(LedgerSheetRefs {
            name: name_row.0.clone(),
            cat: cat_row.0.clone(),
            amount: amt_row.0.clone(),
            date: date_row.0.clone(),
            notes: notes_row.0.clone(),
        });
    });

    let title = if edit_id.is_some() && !duplicate {
        "Edit Entry"
    } else if is_inc {
        "Add Income"
    } else {
        "Add Expense"
    };
    let ok_title = if edit_id.is_some() && !duplicate {
        "Save"
    } else {
        "Add"
    };
    let ok = run_form_sheet(mtm, &parent, title, &content, 230.0, ok_title, target);

    let refs = LEDGER_SESSION.with(|cell| cell.borrow_mut().take());
    if !ok {
        return;
    }
    let Some(r) = refs else { return };
    let body_res = ledger_payload(
        is_inc,
        &read_field(&r.name),
        &read_combo(&r.cat),
        &read_field(&r.amount),
        &read_field(&r.date),
        &read_field(&r.notes),
    );
    let client = app.borrow().auth.client.clone();
    let Some(client) = client else { return };
    match body_res {
        Err(msg) => alert_error(mtm, "Invalid entry", &msg),
        Ok(body) => {
            let table_s = if is_inc {
                "incomes".to_string()
            } else {
                "expenses".to_string()
            };
            let edit = edit_id.filter(|_| !duplicate);
            start_budget_op(async move {
                if let Some(id) = edit {
                    client
                        .update(&table_s, &format!("id=eq.{id}"), &body)
                        .await
                        .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                    Ok("Entry updated.".into())
                } else {
                    client
                        .insert(&table_s, &body)
                        .await
                        .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                    Ok("Entry added.".into())
                }
            });
        }
    }
}

fn form_row_text(
    mtm: Mtm,
    lbl: &str,
    initial: &str,
    target: &UiTarget,
) -> (
    Retained<NSTextField>,
    Retained<NSTextField>,
    Retained<HBoxView>,
) {
    let row = hbox(mtm);
    row.set_edge_padding(0.0, 10.0);
    let l = label_right(mtm, lbl, 13.0, &NSColor::labelColor(), unsafe {
        NSFontWeightRegular
    });
    row.add_flex(&l, Some(135.0));
    let f = text_field(mtm, initial, "", 290.0, 0, target);
    row.add_flex(&f, Some(290.0));
    row.setFrameSize(NSSize {
        width: 435.0,
        height: 28.0,
    });
    row.relayout_now();
    (f, l, row)
}

fn form_row_combo(
    mtm: Mtm,
    lbl: &str,
    initial: &str,
    items: &[String],
    target: &UiTarget,
) -> (
    Retained<NSComboBox>,
    Retained<NSTextField>,
    Retained<HBoxView>,
) {
    let row = hbox(mtm);
    row.set_edge_padding(0.0, 10.0);
    let l = label_right(mtm, lbl, 13.0, &NSColor::labelColor(), unsafe {
        NSFontWeightRegular
    });
    row.add_flex(&l, Some(135.0));
    let f = combo_box(mtm, initial, items, 290.0, 0, target);
    row.add_flex(&f, Some(290.0));
    row.setFrameSize(NSSize {
        width: 435.0,
        height: 28.0,
    });
    row.relayout_now();
    (f, l, row)
}

pub fn open_bulk_import_sheet(app: &Rc<RefCell<AppState>>, target: &UiTarget, is_inc: bool) {
    let mtm = app.borrow().mtm;
    let parent = app.borrow().ui.as_ref().unwrap().window.clone();
    let content = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 620.0, 300.0));
    let v = vbox(mtm);
    v.set_edge_padding(0.0, 8.0);
    v.setFrame(content.bounds());
    let desc = if is_inc {
        "Paste CSV or tab-separated rows: name, source (optional), amount, date, notes. Header row optional."
    } else {
        "Paste CSV or tab-separated rows: name, category, amount, date, notes. Header row optional."
    };
    v.add_flex(
        &label(mtm, desc, 12.0, &NSColor::secondaryLabelColor(), unsafe {
            NSFontWeightRegular
        }),
        Some(20.0),
    );
    let initial = "";
    let (scroll, tv) = make_text_view(mtm, initial, true, 12.5);
    v.add_flex(&scroll, None);
    let status_l = secondary(mtm, "No rows pasted yet.", 12.0);
    v.add_flex(&status_l, Some(20.0));
    content.addSubview(&v);

    // Store preview label in a temporary ref list via static thread_local
    BULK_PREVIEW.with(|c| *c.borrow_mut() = Some((tv.clone(), status_l.clone(), is_inc)));

    let ok = run_form_sheet(
        mtm,
        &parent,
        if is_inc {
            "Bulk Import Income"
        } else {
            "Bulk Import Expenses"
        },
        &content,
        300.0,
        "Import",
        target,
    );
    let (tv, _, _) = BULK_PREVIEW.with(|c| c.borrow_mut().take()).unwrap();
    if !ok {
        return;
    }
    let text = tv.string().to_string();
    if text.trim().is_empty() {
        return;
    }
    let client = app.borrow().auth.client.clone();
    let Some(client) = client else { return };
    let table = if is_inc { "incomes" } else { "expenses" };
    start_budget_op(async move {
        let uid = client.user_id().await;
        let payloads: Vec<Value> = if is_inc {
            parse_bulk_incomes(&text)
                .map_err(|e| e.to_string())?
                .iter()
                .map(|r| r.to_json(&uid))
                .collect()
        } else {
            parse_bulk_expenses(&text)
                .map_err(|e| e.to_string())?
                .iter()
                .map(|r| r.to_json(&uid))
                .collect()
        };
        let n = payloads.len();
        if n == 0 {
            return Err("No rows to import.".into());
        }
        client
            .insert(table, &Value::Array(payloads))
            .await
            .map_err(|e| friendly_mutation_error(&e.to_string()))?;
        Ok(format!(
            "Imported {n} {}.",
            if n == 1 { "row" } else { "rows" }
        ))
    });
}

type BulkPreviewState = (Retained<NSTextView>, Retained<NSTextField>, bool);
thread_local! {
    static BULK_PREVIEW: RefCell<Option<BulkPreviewState>> = const { RefCell::new(None) };
}

pub fn update_bulk_preview() {
    BULK_PREVIEW.with(|c| {
        if let Some((tv, lbl, is_inc)) = c.borrow().as_ref() {
            let text = tv.string().to_string();
            let res = if *is_inc {
                parse_bulk_incomes(&text).map(|v| v.len())
            } else {
                parse_bulk_expenses(&text).map(|v| v.len())
            };
            match res {
                Ok(n) => lbl.setStringValue(&ns(&format!("{n} valid row(s) ready to import."))),
                Err(e) => lbl.setStringValue(&ns(&format!("Parse error: {e}"))),
            }
        }
    });
}

pub fn open_bulk_edit_sheet(app: &Rc<RefCell<AppState>>, target: &UiTarget, is_inc: bool) {
    let (mtm, parent, selected_count) = {
        let s = app.borrow();
        (
            s.mtm,
            s.ui.as_ref().unwrap().window.clone(),
            if is_inc {
                s.budget.inc_sel.len()
            } else {
                s.budget.exp_sel.len()
            },
        )
    };
    if selected_count == 0 {
        alert_ok(
            mtm,
            "Select rows first",
            "Select one or more rows in the table (click, Shift-click, or ⌘-click) to bulk edit.",
            "OK",
        );
        return;
    }
    let content = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 460.0, 240.0));
    let v = vbox(mtm);
    v.set_edge_padding(0.0, 8.0);
    v.setFrame(content.bounds());
    v.add_flex(
        &secondary(
            mtm,
            &format!("Only checked fields are updated on {selected_count} selected row(s)."),
            12.0,
        ),
        Some(20.0),
    );

    let f_name = checkbox(mtm, "Name", false, 0, target);
    let f_cat = checkbox(
        mtm,
        if is_inc { "Source" } else { "Category" },
        false,
        0,
        target,
    );
    let f_amt = checkbox(mtm, "Amount", false, 0, target);
    let f_date = checkbox(mtm, "Date", false, 0, target);
    let f_notes = checkbox(mtm, "Notes", false, 0, target);

    // Build rows: checkbox label above/next to input
    let t_name = text_field(mtm, "", "", 240.0, 0, target);
    let t_cat = text_field(mtm, "", "", 240.0, 0, target);
    let t_amt = text_field(mtm, "", "", 240.0, 0, target);
    let t_date = text_field(mtm, &today_iso(), "YYYY-MM-DD", 240.0, 0, target);
    let t_notes = text_field(mtm, "", "", 240.0, 0, target);

    for (cb, tf) in [
        (&f_name, &t_name),
        (&f_cat, &t_cat),
        (&f_amt, &t_amt),
        (&f_date, &t_date),
        (&f_notes, &t_notes),
    ] {
        let row = hbox(mtm);
        cb.setFrameSize(NSSize {
            width: 120.0,
            height: 20.0,
        });
        row.add_flex(cb, Some(125.0));
        row.add_flex(tf, Some(240.0));
        row.setFrameSize(NSSize {
            width: 380.0,
            height: 28.0,
        });
        row.relayout_now();
        v.add_flex(&row, Some(30.0));
    }
    content.addSubview(&v);
    v.setFrame(content.bounds());

    let ok = run_form_sheet(
        mtm,
        &parent,
        "Bulk Edit Selected",
        &content,
        240.0,
        "Apply",
        target,
    );
    if !ok {
        return;
    }
    let mut patch = serde_json::Map::new();
    if f_name.integerValue() != 0 {
        let v = read_field(&t_name);
        if v.trim().is_empty() {
            alert_error(mtm, "Invalid name", "Name cannot be blank.");
            return;
        }
        patch.insert("name".into(), Value::String(v.trim().into()));
    }
    if f_cat.integerValue() != 0 {
        let v = read_field(&t_cat);
        if !is_inc && v.trim().is_empty() {
            alert_error(mtm, "Invalid category", "Category cannot be blank.");
            return;
        }
        patch.insert(
            if is_inc { "source" } else { "category" }.into(),
            if v.trim().is_empty() {
                Value::Null
            } else {
                Value::String(v.trim().into())
            },
        );
    }
    if f_amt.integerValue() != 0 {
        let Some(a) = parse_non_neg_float(&read_field(&t_amt)) else {
            alert_error(mtm, "Invalid amount", "Amount must be ≥ 0.");
            return;
        };
        patch.insert("amount".into(), json!(a));
    }
    if f_date.integerValue() != 0 {
        let d = read_field(&t_date);
        if d.trim().is_empty() {
            alert_error(mtm, "Invalid date", "Date is required.");
            return;
        }
        patch.insert("date".into(), Value::String(d.trim().into()));
    }
    if f_notes.integerValue() != 0 {
        let n = read_field(&t_notes);
        patch.insert(
            "notes".into(),
            if n.trim().is_empty() {
                Value::Null
            } else {
                Value::String(n.trim().into())
            },
        );
    }
    if patch.is_empty() {
        alert_ok(
            mtm,
            "Nothing selected",
            "Tick at least one field to apply.",
            "OK",
        );
        return;
    }
    let (ids, client) = {
        let s = app.borrow();
        let ids: Vec<String> = if is_inc {
            s.budget.inc_sel.iter().cloned().collect()
        } else {
            s.budget.exp_sel.iter().cloned().collect()
        };
        (ids, s.auth.client.clone())
    };
    let table = if is_inc { "incomes" } else { "expenses" };
    let body = Value::Object(patch);
    let Some(client) = client else { return };
    start_budget_op(async move {
        client
            .update(table, &format!("id={}", in_ids_query(&ids)), &body)
            .await
            .map_err(|e| friendly_mutation_error(&e.to_string()))?;
        Ok(format!("Updated {} row(s).", ids.len()))
    });
}

pub fn delete_ledger_rows(app: &Rc<RefCell<AppState>>, is_inc: bool, ids: Vec<String>) {
    if ids.is_empty() {
        return;
    }
    let (mtm, client) = {
        let s = app.borrow();
        (s.mtm, s.auth.client.clone())
    };
    let ok = confirm(
        mtm,
        &format!(
            "Delete {} {}?",
            ids.len(),
            if ids.len() == 1 { "entry" } else { "entries" }
        ),
        "This action cannot be undone.",
        "Delete",
        true,
    );
    if !ok {
        return;
    }
    let table = if is_inc { "incomes" } else { "expenses" };
    if let Some(client) = client {
        start_budget_op(async move {
            client
                .delete(table, &format!("id={}", in_ids_query(&ids)))
                .await
                .map_err(|e| friendly_mutation_error(&e.to_string()))?;
            Ok(format!("Deleted {} row(s).", ids.len()))
        });
    }
}

pub fn copy_ledger_tsv(s: &AppState, is_inc: bool) {
    let text = if is_inc {
        s.filtered_incomes()
            .iter()
            .map(|i| {
                format!(
                    "{}\t{}\t{}\t{}\t{}",
                    i.date,
                    i.name,
                    i.source.clone().unwrap_or_default(),
                    i.amount,
                    i.notes.clone().unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        s.filtered_expenses()
            .iter()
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
            .collect::<Vec<_>>()
            .join("\n")
    };
    copy_string_to_pasteboard(&text);
}

// ── Investments & snapshots sheets ───────────────────────────────────────────

pub fn open_inv_sheet(app: &Rc<RefCell<AppState>>, target: &UiTarget, edit_id: Option<String>) {
    let (mtm, parent, init, kinds) = {
        let s = app.borrow();
        (
            s.mtm,
            s.ui.as_ref().unwrap().window.clone(),
            edit_id
                .as_ref()
                .and_then(|id| s.budget.data.investments.iter().find(|i| &i.id == id))
                .cloned(),
            s.budget
                .data
                .investments
                .iter()
                .map(|i| i.kind.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<String>>(),
        )
    };
    let d = InvDraft {
        name: init.as_ref().map(|i| i.name.clone()).unwrap_or_default(),
        kind: init.as_ref().map(|i| i.kind.clone()).unwrap_or_default(),
        currency: init.as_ref().map(|i| i.currency).unwrap_or(Currency::CAD),
        total_cost: init
            .as_ref()
            .map(|i| format!("{}", i.total_cost))
            .unwrap_or_default(),
        total_market_value: init
            .as_ref()
            .map(|i| format!("{}", i.total_market_value))
            .unwrap_or_default(),
        exchange_rate: init
            .as_ref()
            .map(|i| format!("{}", i.exchange_rate))
            .unwrap_or_else(|| "1".into()),
        updated_at: init
            .as_ref()
            .map(|i| fmt_dt_short(&i.updated_at).replace(' ', "T"))
            .unwrap_or_else(now_local_input_value),
    };
    let content = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 440.0, 290.0));
    let v = vbox(mtm);
    v.set_edge_padding(0.0, 5.0);
    v.setFrame(content.bounds());
    let f_name = form_row_text(mtm, "Name", &d.name, target);
    let f_kind = form_row_text(mtm, "Type", &d.kind, target);
    let f_kind_cb = if kinds.is_empty() {
        None
    } else {
        Some(form_row_combo(mtm, "Type", &d.kind, &kinds, target))
    };
    let f_ccy = form_row_combo(
        mtm,
        "Currency",
        d.currency.as_str(),
        &["CAD".into(), "USD".into()],
        target,
    );
    let f_cost = form_row_text(mtm, "Total cost", &d.total_cost, target);
    let f_mv = form_row_text(mtm, "Market value", &d.total_market_value, target);
    let f_fx = form_row_text(mtm, "Exchange rate", &d.exchange_rate, target);
    let f_upd = form_row_text(mtm, "Updated at (local)", &d.updated_at, target);

    v.add_flex(&f_name.2, Some(32.0));
    if let Some(cb) = &f_kind_cb {
        v.add_flex(&cb.2, Some(32.0));
    } else {
        v.add_flex(&f_kind.2, Some(32.0));
    }
    v.add_flex(&f_ccy.2, Some(32.0));
    v.add_flex(&f_cost.2, Some(32.0));
    v.add_flex(&f_mv.2, Some(32.0));
    v.add_flex(&f_fx.2, Some(32.0));
    v.add_flex(&f_upd.2, Some(32.0));
    content.addSubview(&v);
    let ch = if kinds.is_empty() { 230.0 } else { 262.0 };
    v.setFrameSize(NSSize {
        width: 435.0,
        height: ch,
    });
    v.relayout_now();
    content.setFrameSize(NSSize {
        width: 440.0,
        height: ch,
    });

    let ok = run_form_sheet(
        mtm,
        &parent,
        if edit_id.is_some() {
            "Edit Holding"
        } else {
            "Add Holding"
        },
        &content,
        ch,
        if edit_id.is_some() { "Save" } else { "Add" },
        target,
    );
    if !ok {
        return;
    }
    let kind_val = f_kind_cb
        .map(|cb| read_combo(&cb.0))
        .unwrap_or_else(|| read_field(&f_kind.0));
    let draft = InvDraft {
        name: read_field(&f_name.0),
        kind: kind_val,
        currency: Currency::from_str_loose(&read_combo(&f_ccy.0)).unwrap_or(Currency::CAD),
        total_cost: read_field(&f_cost.0),
        total_market_value: read_field(&f_mv.0),
        exchange_rate: read_field(&f_fx.0),
        updated_at: read_field(&f_upd.0),
    };
    let Ok((cost, mv, fx, updated_at)) = validate_inv_draft(&draft) else {
        alert_error(
            mtm,
            "Invalid holding",
            &validate_inv_draft(&draft).err().unwrap_or_default(),
        );
        return;
    };
    let client = app.borrow().auth.client.clone();
    let Some(client) = client else { return };
    let name = draft.name.trim().to_string();
    let kind_t = draft.kind.trim().to_string();
    let ccy = draft.currency;
    start_budget_op(async move {
        let uid = client.user_id().await;
        if let Some(id) = edit_id {
            let body = json!({ "name": name, "type": kind_t, "currency": ccy.as_str(), "total_cost": cost, "total_market_value": mv, "exchange_rate": fx, "updated_at": updated_at });
            client
                .update("investments", &format!("id=eq.{id}"), &body)
                .await
                .map_err(|e| friendly_mutation_error(&e.to_string()))?;
            let _ = client
                .insert(
                    "investment_snapshots",
                    &snapshot_payload(&uid, &id, cost, mv, fx, &updated_at),
                )
                .await;
            Ok("Holding updated.".into())
        } else {
            let body = json!({ "user_id": uid, "name": name, "type": kind_t, "currency": ccy.as_str(), "total_cost": cost, "total_market_value": mv, "exchange_rate": fx, "updated_at": updated_at });
            let inserted: Vec<Investment> = client
                .insert_returning("investments", &body)
                .await
                .map_err(|e| friendly_mutation_error(&e.to_string()))?;
            if let Some(inv) = inserted.first() {
                let _ = client
                    .insert(
                        "investment_snapshots",
                        &snapshot_payload(&inv.user_id, &inv.id, cost, mv, fx, &updated_at),
                    )
                    .await;
            }
            Ok("Holding added.".into())
        }
    });
}

pub fn open_snap_sheet(
    app: &Rc<RefCell<AppState>>,
    target: &UiTarget,
    edit_snap_id: Option<String>,
) {
    let (mtm, parent, inv_opt, existing) = {
        let s = app.borrow();
        (
            s.mtm,
            s.ui.as_ref().unwrap().window.clone(),
            s.budget.inv_selected.clone(),
            edit_snap_id
                .as_ref()
                .and_then(|sid| s.budget.data.snapshots.iter().find(|sn| &sn.id == sid))
                .cloned(),
        )
    };
    let Some(inv_id) = inv_opt else {
        alert_ok(
            mtm,
            "Select a holding",
            "Select a holding in the top table before adding snapshots.",
            "OK",
        );
        return;
    };
    let (cost, mv, fx, rec) = if let Some(sn) = &existing {
        (
            format!("{}", sn.total_cost),
            format!("{}", sn.total_market_value),
            format!("{}", sn.exchange_rate),
            fmt_dt_short(&sn.recorded_at).replace(' ', "T"),
        )
    } else {
        ("0".into(), "0".into(), "1".into(), now_local_input_value())
    };
    let content = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 440.0, 150.0));
    let v = vbox(mtm);
    v.set_edge_padding(0.0, 6.0);
    v.setFrame(content.bounds());
    let f_cost = form_row_text(mtm, "Total cost", &cost, target);
    let f_mv = form_row_text(mtm, "Market value", &mv, target);
    let f_fx = form_row_text(mtm, "Exchange rate", &fx, target);
    let f_rec = form_row_text(mtm, "Recorded at (local)", &rec, target);
    for r in [&f_cost.2, &f_mv.2, &f_fx.2, &f_rec.2] {
        v.add_flex(r, Some(32.0));
    }
    v.relayout_now();
    content.addSubview(&v);

    let ok = run_form_sheet(
        mtm,
        &parent,
        if edit_snap_id.is_some() {
            "Edit Snapshot"
        } else {
            "Add Snapshot"
        },
        &content,
        150.0,
        if edit_snap_id.is_some() {
            "Save"
        } else {
            "Add"
        },
        target,
    );
    if !ok {
        return;
    }
    let d = SnapDraft {
        total_cost: read_field(&f_cost.0),
        total_market_value: read_field(&f_mv.0),
        exchange_rate: read_field(&f_fx.0),
        recorded_at: read_field(&f_rec.0),
    };
    match validate_snap_draft(&d) {
        Err(e) => alert_error(mtm, "Invalid snapshot", &e),
        Ok((cost, mv, rate, recorded_at)) => {
            let client = app.borrow().auth.client.clone();
            if let Some(client) = client {
                let edit = edit_snap_id.clone();
                start_budget_op(async move {
                    if let Some(sid) = edit {
                        let body = json!({ "total_cost": cost, "total_market_value": mv, "exchange_rate": rate, "recorded_at": recorded_at });
                        client
                            .update("investment_snapshots", &format!("id=eq.{sid}"), &body)
                            .await
                            .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                    } else {
                        let uid = client.user_id().await;
                        client
                            .insert(
                                "investment_snapshots",
                                &snapshot_payload(&uid, &inv_id, cost, mv, rate, &recorded_at),
                            )
                            .await
                            .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                    }
                    Ok("Snapshot saved.".into())
                });
            }
        }
    }
}

pub fn open_mass_value_sheet(app: &Rc<RefCell<AppState>>, target: &UiTarget) {
    let (mtm, parent, mut holdings) = {
        let s = app.borrow();
        (
            s.mtm,
            s.ui.as_ref().unwrap().window.clone(),
            s.budget.data.investments.clone(),
        )
    };
    sort_data_inv_ref(&mut holdings);
    type MassRowFields = (
        String,
        Retained<NSTextField>,
        Retained<NSTextField>,
        Retained<NSTextField>,
        Currency,
    );
    let mut rows_ui: Vec<MassRowFields> = Vec::new();
    let content = NSView::initWithFrame(
        mtm.alloc::<NSView>(),
        rect(0.0, 0.0, 680.0, holdings.len() as f64 * 32.0 + 60.0),
    );
    let v = vbox(mtm);
    v.set_edge_padding(0.0, 6.0);
    let hdr = hbox(mtm);
    hdr.add_flex(
        &label(
            mtm,
            "Holding",
            12.0,
            &NSColor::secondaryLabelColor(),
            unsafe { NSFontWeightSemibold },
        ),
        Some(200.0),
    );
    hdr.add_flex(
        &label(
            mtm,
            "Total cost",
            12.0,
            &NSColor::secondaryLabelColor(),
            unsafe { NSFontWeightSemibold },
        ),
        Some(140.0),
    );
    hdr.add_flex(
        &label(
            mtm,
            "Market value",
            12.0,
            &NSColor::secondaryLabelColor(),
            unsafe { NSFontWeightSemibold },
        ),
        Some(140.0),
    );
    hdr.add_flex(
        &label(
            mtm,
            "FX rate",
            12.0,
            &NSColor::secondaryLabelColor(),
            unsafe { NSFontWeightSemibold },
        ),
        Some(110.0),
    );
    v.add_flex(&hdr, Some(22.0));
    for h in &holdings {
        let row = hbox(mtm);
        row.set_edge_padding(0.0, 8.0);
        row.add_flex(
            &label(
                mtm,
                &format!("{} ({})", h.name, h.currency.as_str()),
                12.5,
                &NSColor::labelColor(),
                unsafe { NSFontWeightRegular },
            ),
            Some(200.0),
        );
        let fc = text_field(mtm, &format!("{}", h.total_cost), "", 135.0, 0, target);
        let fm = text_field(
            mtm,
            &format!("{}", h.total_market_value),
            "",
            135.0,
            0,
            target,
        );
        let ff = text_field(mtm, &format!("{}", h.exchange_rate), "", 105.0, 0, target);
        row.add_flex(&fc, Some(140.0));
        row.add_flex(&fm, Some(140.0));
        row.add_flex(&ff, Some(110.0));
        row.setFrameSize(NSSize {
            width: 670.0,
            height: 26.0,
        });
        row.relayout_now();
        v.add_flex(&row, Some(28.0));
        rows_ui.push((h.id.clone(), fc, fm, ff, h.currency));
    }
    let rec_row = hbox(mtm);
    rec_row.add_flex(
        &label(
            mtm,
            "Recorded at (local)",
            12.0,
            &NSColor::secondaryLabelColor(),
            unsafe { NSFontWeightRegular },
        ),
        Some(150.0),
    );
    let rec_f = text_field(
        mtm,
        &now_local_input_value(),
        "YYYY-MM-DDTHH:MM",
        180.0,
        0,
        target,
    );
    rec_row.add_flex(&rec_f, Some(200.0));
    rec_row.add_flex(
        &NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 1.0, 1.0)),
        None,
    );
    v.add_flex(&rec_row, Some(30.0));
    v.setFrameSize(NSSize {
        width: 670.0,
        height: holdings.len() as f64 * 32.0 + 60.0,
    });
    v.relayout_now();
    content.addSubview(&v);
    content.setFrameSize(NSSize {
        width: 680.0,
        height: holdings.len() as f64 * 32.0 + 70.0,
    });

    let ch = content.frame().size.height;
    let ok = run_form_sheet(
        mtm,
        &parent,
        "Batch Update Holding Values",
        &content,
        ch,
        "Apply",
        target,
    );
    if !ok {
        return;
    }
    let Some(iso) = local_input_value_to_iso(&read_field(&rec_f)) else {
        alert_error(
            mtm,
            "Invalid date",
            "Invalid recorded at format — use YYYY-MM-DDTHH:MM.",
        );
        return;
    };
    let mut parsed = Vec::new();
    for (id, fc, fm, ff, ccy) in rows_ui {
        let Some(c) = parse_non_neg_float(&read_field(&fc)) else {
            alert_error(mtm, "Invalid cost", "Total cost must be ≥ 0.");
            return;
        };
        let Some(m) = parse_non_neg_float(&read_field(&fm)) else {
            alert_error(mtm, "Invalid value", "Market value must be ≥ 0.");
            return;
        };
        let fx = if ccy == Currency::CAD {
            1.0
        } else {
            parse_pos_float(&read_field(&ff)).unwrap_or(1.0)
        };
        parsed.push((id, c, m, fx));
    }
    let client = app.borrow().auth.client.clone();
    if let Some(client) = client {
        start_budget_op(async move {
            let uid = client.user_id().await;
            let snaps: Vec<Value> = parsed
                .iter()
                .map(|(id, c, m, fx)| snapshot_payload(&uid, id, *c, *m, *fx, &iso))
                .collect();
            client
                .insert("investment_snapshots", &Value::Array(snaps))
                .await
                .map_err(|e| friendly_mutation_error(&e.to_string()))?;
            for (id, c, m, fx) in &parsed {
                let body = json!({ "total_cost": c, "total_market_value": m, "exchange_rate": fx, "updated_at": iso });
                client
                    .update("investments", &format!("id=eq.{id}"), &body)
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
            }
            Ok(format!("Updated {} holding values.", parsed.len()))
        });
    }
}

fn sort_data_inv_ref(inv: &mut [Investment]) {
    inv.sort_by(|a, b| a.name.cmp(&b.name));
}

// ── FIRE handlers ────────────────────────────────────────────────────────────

pub fn set_fire_field(f: &mut crate::budget::FireForm, idx: isize, val: String) {
    match idx {
        0 => f.annual_expenses = val,
        1 => f.withdrawal_rate = val,
        2 => f.portfolio = val,
        3 => f.annual_savings = val,
        4 => f.expected_return = val,
        5 => f.inflation = val,
        6 => f.current_age = val,
        7 => f.coast_start_age = val,
        8 => f.retire_age = val,
        9 => f.end_age = val,
        10 => f.mc_std_dev = val,
        11 => f.mc_num_sims = val,
        _ => {}
    }
}

pub fn build_mc_input(s: &AppState) -> Option<sam_desktop_core::budget::fire::McInput> {
    let f = &s.budget.fire;
    let pv = num_or(&f.portfolio, 0.0);
    let exp = num_or(&f.annual_expenses, 0.0);
    if pv <= 0.0 || exp <= 0.0 {
        return None;
    }
    let r = real_return(&f.expected_return, &f.inflation);
    let age = num_or(&f.current_age, 0.0);
    let horizon = clamp_horizon(num_or(&f.end_age, 0.0) - age);
    let accum = (num_or(&f.coast_start_age, 0.0) - age).round().max(0.0) as i32;
    let coast = (num_or(&f.retire_age, 0.0) - age.max(num_or(&f.coast_start_age, 0.0)))
        .round()
        .max(0.0) as i32;
    let sd = num_or(&f.mc_std_dev, 12.0) / 100.0;
    let ns = num_or(&f.mc_num_sims, 10000.0)
        .round()
        .clamp(100.0, 50000.0) as usize;
    let sav = num_or(&f.annual_savings, 0.0);
    Some(sam_desktop_core::budget::fire::McInput {
        start_portfolio: pv,
        accumulation_years: accum,
        annual_contribution: sav,
        coast_years: coast,
        annual_withdrawal: exp,
        real_return: r,
        real_std_dev: sd,
        horizon_years: horizon,
        num_sims: ns,
    })
}

pub fn start_mc_for_state(s: &mut AppState) -> bool {
    s.budget.fire.mc_gen = s.budget.fire.mc_gen.wrapping_add(1);
    let gen = s.budget.fire.mc_gen;
    if let Some(input) = build_mc_input(s) {
        s.budget.fire.mc_running = true;
        start_mc(input, gen);
        true
    } else {
        s.budget.fire.mc_result = None;
        s.budget.fire.mc_running = false;
        false
    }
}

pub fn reset_fire_defaults(s: &mut AppState) {
    let today = sam_desktop_core::date::today();
    let d = compute_defaults(
        &s.budget.data.expenses,
        &s.budget.data.incomes,
        &s.budget.data.investments,
        today,
    );
    let f = &mut s.budget.fire;
    f.annual_expenses = format!("{:.2}", d.annual_expenses);
    f.portfolio = format!("{:.2}", d.portfolio);
    f.annual_savings = format!("{:.2}", d.annual_savings);
    f.initialized = true;
}

pub fn label_updates_budget(s: &AppState) -> Vec<(String, String)> {
    let range = current_range(s);
    let (inc, exp, net, invest) = range_stats(
        range,
        &s.budget.data.incomes,
        &s.budget.data.expenses,
        &s.budget.data.investments,
    );
    let tile = s.budget.range_preset.tile_label();
    let f = &s.budget.fire;
    let exp_v = num_or(&f.annual_expenses, 0.0);
    let wr = num_or(&f.withdrawal_rate, 2.0) / 100.0;
    let pv = num_or(&f.portfolio, 0.0);
    let age = num_or(&f.current_age, 28.0);
    let retire = num_or(&f.retire_age, 40.0);
    let r = real_return(&f.expected_return, &f.inflation);
    let growth = (1.0 + r).powf((retire - age).max(0.0));
    let fire_number = if wr > 0.0 { exp_v / wr } else { f64::INFINITY };
    let coast_target = if growth > 0.0 {
        fire_number / growth
    } else {
        f64::INFINITY
    };
    let years = years_to_reach(pv, fire_number, num_or(&f.annual_savings, 0.0), r);
    let mc_rate = f
        .mc_result
        .as_ref()
        .map(|m| format!("{:.1}%", m.success_rate * 100.0))
        .unwrap_or_else(|| "—".into());
    let snap_name = s
        .budget
        .inv_selected
        .as_ref()
        .and_then(|id| s.budget.data.investments.iter().find(|i| &i.id == id))
        .map(|i| i.name.clone())
        .unwrap_or_else(|| "No holding selected".into());
    vec![
        ("bud.s0.label".into(), format!("Income ({tile})")),
        ("bud.s0.val".into(), format_cad(inc)),
        ("bud.s1.label".into(), format!("Expenses ({tile})")),
        ("bud.s1.val".into(), format_cad(exp)),
        ("bud.s2.label".into(), format!("Net ({tile})")),
        ("bud.s2.val".into(), format_cad(net)),
        ("bud.s3.label".into(), "Investments (CAD)".into()),
        ("bud.s3.val".into(), format_cad(invest)),
        (
            "inv.holdings_title".into(),
            format!("Holdings ({})", s.budget.data.investments.len()),
        ),
        ("inv.snap_title".into(), format!("Snapshots — {snap_name}")),
        ("fire.m1".into(), format_cad(fire_number)),
        ("fire.m2".into(), format_cad(coast_target)),
        ("fire.m3".into(), format_years(years)),
        ("fire.m4".into(), mc_rate),
        ("fire.mc.subtitle".into(), fire_subtitle(s)),
    ]
}

use objc2_app_kit::NSBorderType;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expense_payload_requires_category_and_non_negative_amount() {
        assert!(ledger_payload(false, "Coffee", "", "5", "2026-01-01", "").is_err());
        assert!(ledger_payload(false, "Coffee", "Dining", "-1", "2026-01-01", "").is_err());
        assert!(ledger_payload(false, "", "Dining", "5", "2026-01-01", "").is_err());
        assert!(ledger_payload(true, "Salary", "", "5000", "2026-01-01", "").is_ok());
    }

    #[test]
    fn expense_payload_shape_matches_supabase_columns() {
        let exp =
            ledger_payload(false, "  Lunch ", " Dining ", "12.50", "2026-01-02", "  ").unwrap();
        assert_eq!(exp["name"], "Lunch");
        assert_eq!(exp["category"], "Dining");
        assert_eq!(exp["amount"], 12.5);
        assert_eq!(exp["date"], "2026-01-02");
        assert!(exp["notes"].is_null());

        let inc = ledger_payload(true, "Bonus", "", "100", "2026-01-03", "q4").unwrap();
        assert!(inc["source"].is_null());
        assert_eq!(inc["notes"], "q4");
        assert!(inc.get("category").is_none());
    }

    #[test]
    fn compare_helpers_respect_direction() {
        assert_eq!(compare_num(1.0, 2.0, true), std::cmp::Ordering::Less);
        assert_eq!(compare_num(1.0, 2.0, false), std::cmp::Ordering::Greater);
        assert_eq!(compare_str("a", "b", true), std::cmp::Ordering::Less);
        assert_eq!(compare_str("a", "b", false), std::cmp::Ordering::Greater);
    }
}
