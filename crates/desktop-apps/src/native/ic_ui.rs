use chrono::{Datelike, NaiveDate};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSColor, NSFontWeightSemibold, NSScrollView, NSView,
};
use objc2_foundation::{NSRect, NSSize};
use sam_desktop_core::date::{format_date, format_long_date, parse_date};
use sam_desktop_core::in_canada::{
    build_stops, compute_progress, count_days_in_canada, project_eligibility, PRE_PR_CREDIT_CAP,
    START_DATE, TARGET_DAYS,
};

use super::ids::*;
use super::kit::*;
use super::objc::{PanelBox, UiTarget, VBoxView};
use super::state::AppState;

pub const CANVAS_IC_CALENDAR: usize = 1;

const ACCENT_SWATCH: &str = "ic.travel.status";

fn make_plain_box(mtm: Mtm) -> Retained<PanelBox> {
    PanelBox::new_panel(mtm)
}

pub fn build_counter(s: &AppState, refs: &mut BuiltRefs, target: &UiTarget) -> Retained<NSView> {
    let mtm = s.mtm;
    let root = vbox(mtm);
    root.set_edge_padding(22.0, 14.0);

    // Header strip
    let hdr = hbox(mtm);
    let title_col = vbox(mtm);
    title_col.set_edge_padding(0.0, 2.0);
    let heading_l = heading(mtm, "In-Canada Days Counter", 20.0);
    title_col.add_flex(&heading_l, Some(26.0));
    let (as_of, travelling) = ic_as_of(s);
    let sub_text = if travelling {
        format!("Projected as of {}", format_long_date(as_of))
    } else {
        format!(
            "Last {} years of physical presence toward Canadian citizenship",
            WINDOW_YEARS_DISP
        )
    };
    title_col.add_flex(&secondary(mtm, &sub_text, 12.5), Some(18.0));
    hdr.add_flex(&title_col, None);
    let dirty_l = secondary(mtm, "", 12.0);
    refs.add_label("ic.counter.dirty", &dirty_l);
    hdr.add_flex(&dirty_l, Some(220.0));
    root.add_flex(&hdr, Some(50.0));

    // Summary panel: 4 clean columns, label-colored numerals, native progress bar
    let panel_box = make_plain_box(mtm);
    let inner_v = vbox(mtm);
    inner_v.set_edge_padding(0.0, 12.0);
    let cols_row = hbox(mtm);
    cols_row.set_edge_padding(0.0, 18.0);

    let days = s.ic.travel_days();
    let pr = s.ic.pr_date();
    let prog = compute_progress(as_of, pr, &days.away);
    let counts = count_days_in_canada(as_of, &days.away);
    let elig = project_eligibility(as_of, pr, &days.away);

    let col1 = metric_cell(
        mtm,
        "CITIZENSHIP PROGRESS",
        &format!("{:.2}%", prog.percent),
        &format!("{} / {} credited days", prog.total, TARGET_DAYS),
        32.0,
    );
    refs.add_label("ic.m1.sub", col1.2.as_ref().unwrap());
    let col2 = metric_cell(
        mtm,
        "PROJECTED ELIGIBILITY",
        &elig.map(format_date).unwrap_or_else(|| "—".into()),
        &format!("{} days remaining", prog.remaining),
        22.0,
    );
    refs.add_label("ic.m2.val", &col2.1);
    refs.add_label("ic.m2.sub", col2.2.as_ref().unwrap());
    let col3 = metric_cell(
        mtm,
        "DAYS IN CANADA",
        &format!("{}", counts.days_in_canada),
        &format!("{} days away in window", counts.missing_days_count),
        24.0,
    );
    refs.add_label("ic.m3.val", &col3.1);
    refs.add_label("ic.m3.sub", col3.2.as_ref().unwrap());
    let col4 = metric_cell(
        mtm,
        "PRE-PR / PR CREDIT",
        &format!("{} / {}", prog.pre_pr_credit, prog.pr_days),
        &format!("Pre-PR capped at {} days", PRE_PR_CREDIT_CAP),
        24.0,
    );
    refs.add_label("ic.m4.val", &col4.1);
    refs.add_label("ic.m4.sub", col4.2.as_ref().unwrap());

    // Keep col1 value updated too
    refs.add_label("ic.m1.val", &col1.1);

    cols_row.add_flex(&col1.0, Some(230.0));
    cols_row.add_flex(&col2.0, None);
    cols_row.add_flex(&col3.0, Some(180.0));
    cols_row.add_flex(&col4.0, Some(200.0));
    inner_v.add_flex(&cols_row, Some(84.0));

    let pbar = progress_bar(mtm, prog.percent);
    refs.add_progress("ic.progress", &pbar);
    inner_v.add_flex(&pbar, Some(8.0));
    panel_box.addSubview(&inner_v);
    root.add_flex(&autorelease_to_view(panel_box), Some(150.0));

    // Legend & back-to-today strip
    let leg = hbox(mtm);
    leg.set_edge_padding(0.0, 16.0);
    let legend_txt = format!(
        "Pre-PR credit {} days at ½ rate ({} days pre-PR) · {} PR days at full rate · {} planned days away",
        prog.pre_pr_credit, prog.pre_pr_days, prog.pr_days, counts.planned_away_count
    );
    let leg_l = secondary(mtm, &legend_txt, 12.0);
    refs.add_label("ic.legend", &leg_l);
    leg.add_flex(&leg_l, None);
    let today_b = button(mtm, "Back to Today (Esc)", IC_BACK_TODAY, target);
    leg.add_flex(&today_b, Some(150.0));
    refs.add_button("ic.back_today", &today_b);
    root.add_flex(&leg, Some(30.0));

    // Calendar panel: header + scroll view with native custom-drawn canvas
    let cal_panel_box = make_plain_box(mtm);
    let cal_v = vbox(mtm);
    cal_v.set_edge_padding(0.0, 10.0);
    cal_v.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );

    let cal_hdr = hbox(mtm);
    cal_hdr.add_flex(&heading(mtm, "Calendar", 14.0), Some(110.0));
    let hint = secondary(mtm, "Click any day on/after 2025-01-23 to toggle an absence (Save to apply)  ·  Blue ring = today  ·  Orange = travel day  ·  Red = away", 11.0);
    cal_hdr.add_flex(&hint, None);
    cal_hdr.setFrameSize(NSSize {
        width: 868.0,
        height: 22.0,
    });
    cal_v.add_flex(&cal_hdr, Some(22.0));

    let months = month_span(as_of, &days.away);
    let canvas_h = canvas_height_for_months(months.1 - months.0, 4);
    let canvas = super::objc::CanvasView::new_canvas(mtm, CANVAS_IC_CALENDAR);
    canvas.setFrameSize(NSSize {
        width: 868.0,
        height: canvas_h,
    });
    canvas.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    let scroll =
        NSScrollView::initWithFrame(mtm.alloc::<NSScrollView>(), rect(0.0, 0.0, 868.0, 420.0));
    scroll.setDocumentView(Some(&canvas));
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(false);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setBorderType(NSBorderType::NoBorder);
    refs.canvases.push(canvas.clone());
    cal_v.add_flex(&scroll, None);
    cal_panel_box.addSubview(&cal_v);
    root.add_flex(&autorelease_to_view(cal_panel_box), None);

    root.setFrameSize(NSSize {
        width: 940.0,
        height: 900.0,
    });
    root.relayout_now();
    ns_view_of(root)
}

const WINDOW_YEARS_DISP: i32 = 5;

fn metric_cell(
    mtm: Mtm,
    title: &str,
    val: &str,
    sub: &str,
    val_size: f64,
) -> (
    Retained<VBoxView>,
    Retained<objc2_app_kit::NSTextField>,
    Option<Retained<objc2_app_kit::NSTextField>>,
) {
    let c = vbox(mtm);
    c.set_edge_padding(0.0, 3.0);
    let tl = label(mtm, title, 10.5, &NSColor::secondaryLabelColor(), unsafe {
        NSFontWeightSemibold
    });
    let vl = label(mtm, val, val_size, &NSColor::labelColor(), unsafe {
        NSFontWeightSemibold
    });
    let sl = secondary(mtm, sub, 11.0);
    c.add_flex(&tl, Some(16.0));
    c.add_flex(&vl, Some(val_size + 8.0));
    c.add_flex(&sl, Some(17.0));
    (c, vl, Some(sl))
}

fn ic_as_of(s: &AppState) -> (NaiveDate, bool) {
    let today = s.ic.today;
    let away = s.ic.travel_days().away;
    let stops = build_stops(today, s.ic.pr_date(), &away);
    if let Some(st) = stops.iter().find(|st| st.key == s.ic.travel_key) {
        if let Some(d) = st.date {
            return (d, s.ic.travel_key != "today");
        }
    }
    (today, false)
}

fn month_span(as_of: NaiveDate, away: &std::collections::BTreeSet<NaiveDate>) -> (i32, i32) {
    let start_idx = 2025 * 12; // Jan 2025 (0-based month index = year*12 + month0)
    let mut end = NaiveDate::from_ymd_opt(as_of.year(), 12, 1).unwrap_or(as_of);
    if let Some(last) = away.iter().rfind(|d| **d >= as_of) {
        let last_end = NaiveDate::from_ymd_opt(last.year(), last.month(), 1).unwrap_or(*last);
        if last_end > end {
            end = last_end;
        }
    }
    let end_idx = end.year() * 12 + end.month0() as i32 + 1;
    (start_idx, end_idx.max(start_idx + 12))
}

fn canvas_height_for_months(num_months: i32, cols: usize) -> f64 {
    let rows = ((num_months.max(1) as f64) / cols as f64).ceil() as i32;
    rows as f64 * 196.0 + 24.0
}

pub fn build_travel(s: &AppState, refs: &mut BuiltRefs, target: &UiTarget) -> Retained<NSView> {
    let mtm = s.mtm;
    let root = vbox(mtm);
    root.set_edge_padding(22.0, 14.0);

    let hdr = hbox(mtm);
    hdr.add_flex(&heading(mtm, "Travel & PR Dates", 20.0), None);
    let status_l = secondary(mtm, "", 12.0);
    refs.add_label(ACCENT_SWATCH, &status_l);
    hdr.add_flex(&status_l, Some(200.0));
    root.add_flex(&hdr, Some(28.0));

    // PR section group box
    let pr_panel_box = make_plain_box(mtm);
    let pr_v = vbox(mtm);
    pr_v.set_edge_padding(0.0, 8.0);
    pr_v.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    pr_v.add_flex(&heading(mtm, "Permanent resident since", 14.0), Some(20.0));
    let desc = secondary(
        mtm,
        "Days before it count as half a day toward citizenship; days from it onward count in full.",
        12.0,
    );
    pr_v.add_flex(&desc, Some(18.0));
    let pr_row = hbox(mtm);
    pr_row.set_edge_padding(0.0, 10.0);
    let pr_field = text_field(
        mtm,
        &s.ic.draft_pr,
        "YYYY-MM-DD",
        170.0,
        TF_IC_PR_DATE,
        target,
    );
    pr_row.add_flex(&pr_field, Some(170.0));
    pr_row.add_flex(&button(mtm, "Clear", IC_CLEAR_PR, target), Some(70.0));
    pr_row.add_flex(
        &NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 1.0, 1.0)),
        None,
    );
    pr_row.setFrameSize(NSSize {
        width: 800.0,
        height: 28.0,
    });
    pr_v.add_flex(&pr_row, Some(28.0));
    pr_panel_box.addSubview(&pr_v);
    root.add_flex(&autorelease_to_view(pr_panel_box), Some(118.0));

    // Editor group box
    let ed_panel_box = make_plain_box(mtm);
    let ed_v = vbox(mtm);
    ed_v.set_edge_padding(0.0, 8.0);
    ed_v.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    ed_v.add_flex(&heading(mtm, "Days outside Canada", 14.0), Some(20.0));
    let ed_desc = secondary(mtm, "One YYYY-MM-DD date per line. Future dates are planned trips. Mark departure with (D) and return with (A) — those travel days still count as in Canada.", 12.0);
    ed_v.add_flex(&ed_desc, Some(18.0));

    let (tv_scroll, tv) = make_text_view(mtm, &s.ic.draft_text, true, 13.0);
    tv_scroll.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    refs.add_text_view("ic.missing", &tv);
    ed_v.add_flex(&tv_scroll, None);

    let bottom = hbox(mtm);
    bottom.set_edge_padding(0.0, 8.0);
    let new_date_f = text_field(
        mtm,
        &s.ic.add_date_input,
        "YYYY-MM-DD",
        130.0,
        TF_IC_ADD_DATE,
        target,
    );
    bottom.add_flex(&new_date_f, Some(130.0));
    bottom.add_flex(&button(mtm, "Mark Away", IC_ADD_AWAY, target), Some(100.0));
    bottom.add_flex(
        &button(mtm, "Mark Travel (D/A)", IC_ADD_TRAVEL_DAY, target),
        Some(140.0),
    );
    bottom.add_flex(
        &NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 1.0, 1.0)),
        None,
    );
    bottom.add_flex(&button(mtm, "Discard", IC_DISCARD, target), Some(90.0));
    let save_b = default_button(mtm, "Save", CMD_SAVE, target);
    bottom.add_flex(&save_b, Some(86.0));
    refs.add_button("ic.travel.save_btn", &save_b);
    bottom.setFrameSize(NSSize {
        width: 840.0,
        height: 28.0,
    });
    ed_v.add_flex(&bottom, Some(28.0));

    ed_panel_box.addSubview(&ed_v);
    root.add_flex(&autorelease_to_view(ed_panel_box), None);

    root.setFrameSize(NSSize {
        width: 940.0,
        height: 800.0,
    });
    root.relayout_now();
    ns_view_of(root)
}

pub fn refresh_ic_labels(s: &AppState) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let (as_of, travelling) = ic_as_of(s);
    let days = s.ic.travel_days();
    let pr = s.ic.pr_date();
    let prog = compute_progress(as_of, pr, &days.away);
    let counts = count_days_in_canada(as_of, &days.away);
    let elig = project_eligibility(as_of, pr, &days.away);

    out.push(("ic.m1.val".into(), format!("{:.2}%", prog.percent)));
    out.push((
        "ic.m2.val".into(),
        elig.map(format_date).unwrap_or_else(|| "—".into()),
    ));
    out.push((
        "ic.m2.sub".into(),
        format!("{} days remaining", prog.remaining),
    ));
    out.push(("ic.m3.val".into(), format!("{}", counts.days_in_canada)));
    out.push((
        "ic.m3.sub".into(),
        format!("{} days away in window", counts.missing_days_count),
    ));
    out.push((
        "ic.m4.val".into(),
        format!("{} / {}", prog.pre_pr_credit, prog.pr_days),
    ));
    out.push((
        "ic.m4.sub".into(),
        format!(
            "{} days pre-PR · cap {}",
            prog.pre_pr_days, PRE_PR_CREDIT_CAP
        ),
    ));
    out.push(("ic.legend".into(), format!(
        "Pre-PR credit {} days at ½ rate ({} days pre-PR) · {} PR days at full rate · {} planned days away",
        prog.pre_pr_credit, prog.pre_pr_days, prog.pr_days, counts.planned_away_count
    )));
    out.push((
        "ic.counter.dirty".into(),
        if s.ic.dirty() {
            "Unsaved changes".into()
        } else if travelling {
            format!("Viewing {}", format_date(as_of))
        } else {
            String::new()
        },
    ));
    out.push((
        ACCENT_SWATCH.into(),
        if s.ic.saving {
            "Saving…".into()
        } else if s.ic.dirty() {
            "Unsaved changes".into()
        } else {
            "All changes saved".into()
        },
    ));
    out
}

// ── Native calendar drawing (flipped NSView) ─────────────────────────────────

pub fn draw_calendar(canvas: &super::objc::CanvasView, s: &AppState) {
    let b = canvas.bounds();
    let width = b.size.width.max(600.0);
    let days = s.ic.travel_days();
    let pr = s.ic.pr_date();
    let today = s.ic.today;
    let (_, end_m) = month_span(today, &days.away);

    let cols = (width / 216.0).floor().clamp(2.0, 5.0) as usize;
    let col_w = (width - 16.0) / cols as f64;
    let f_month = semibold_font(12.0);
    let f_wd = regular_font(9.5);
    let f_day = regular_font(10.5);

    let sec_label = NSColor::secondaryLabelColor();
    let ter_label = NSColor::tertiaryLabelColor();
    let lbl_color = NSColor::labelColor();

    let mut hits: Vec<(NSRect, NaiveDate)> = Vec::new();
    let start_idx = 2025 * 12;
    let num_months = (end_m - start_idx).max(12);
    let total_rows = (num_months as usize).div_ceil(cols);
    let _ = total_rows;

    for m_offset in 0..num_months {
        let idx = start_idx + m_offset;
        let year = idx / 12;
        let month0 = (idx % 12) as u32;
        let col = (m_offset as usize) % cols;
        let row = (m_offset as usize) / cols;
        let x0 = 8.0 + col as f64 * col_w;
        let y0 = 10.0 + row as f64 * 196.0;

        let month_name = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ][(month0 % 12) as usize];
        draw_str(
            &format!("{month_name} {year}"),
            x0 + 2.0,
            y0,
            &f_month,
            &lbl_color,
        );

        let wd_headers = ["S", "M", "T", "W", "T", "F", "S"];
        let cell = ((col_w - 10.0) / 7.0).min(25.0);
        let grid_x = x0 + (col_w - cell * 7.0 - 8.0) / 2.0;
        for (w_i, wname) in wd_headers.iter().enumerate() {
            draw_str_center(
                wname,
                grid_x + 4.0 + w_i as f64 * cell + cell / 2.0,
                y0 + 21.0,
                &f_wd,
                &ter_label,
            );
        }

        let first = NaiveDate::from_ymd_opt(year, month0 + 1, 1).unwrap_or(today);
        let days_in_month = {
            if month0 == 11 {
                31
            } else {
                NaiveDate::from_ymd_opt(year, month0 + 2, 1)
                    .unwrap()
                    .pred_opt()
                    .unwrap()
                    .day()
            }
        };
        let offset = first.weekday().num_days_from_sunday() as i32;

        for day_num in 1..=days_in_month {
            let d = NaiveDate::from_ymd_opt(year, month0 + 1, day_num).unwrap();
            let slot = offset + (day_num - 1) as i32;
            let c = (slot % 7) as usize;
            let r = slot / 7;
            let cx = grid_x + 4.0 + c as f64 * cell;
            let cy = y0 + 36.0 + r as f64 * (cell + 2.0);
            let rect_day = rect(cx, cy, cell - 3.0, cell - 3.0);

            let is_travel = days.travel.contains(&d);
            let is_away = days.away.contains(&d);
            let is_future = d > today;
            let in_pr = pr.is_some_and(|p| d >= p);

            if is_future {
                if is_away || is_travel {
                    fill_round(
                        rect_day,
                        4.0,
                        &alpha_color(&NSColor::systemOrangeColor(), 0.18),
                    );
                }
            } else if is_travel {
                fill_round(
                    rect_day,
                    4.0,
                    &alpha_color(&NSColor::systemOrangeColor(), 0.35),
                );
            } else if is_away {
                fill_round(
                    rect_day,
                    4.0,
                    &alpha_color(&NSColor::systemRedColor(), 0.34),
                );
            } else {
                let base = if in_pr {
                    NSColor::systemGreenColor()
                } else {
                    NSColor::systemBlueColor()
                };
                fill_round(rect_day, 4.0, &alpha_color(&base, 0.30));
            }

            if Some(d) == pr {
                stroke_round(rect_day, 4.0, &NSColor::systemBlueColor(), 1.8);
            } else if d == today {
                stroke_round(rect_day, 4.0, &NSColor::systemBlueColor(), 1.5);
            }

            let txt = day_num.to_string();
            let text_color: &NSColor =
                if d < parse_date(START_DATE).unwrap() || (is_future && !is_away && !is_travel) {
                    &ter_label
                } else {
                    &lbl_color
                };
            draw_str_center(
                &txt,
                rect_day.origin.x + rect_day.size.width / 2.0,
                rect_day.origin.y + 4.5,
                &f_day,
                text_color,
            );

            hits.push((rect_day, d));
        }
    }

    // Padding for bottom space
    let needed_h = (num_months as f64 / cols as f64).ceil() * 196.0 + 24.0;
    let cur_size = canvas.frame().size;
    if (cur_size.height - needed_h).abs() > 4.0 {
        canvas.setFrameSize(NSSize {
            width: cur_size.width,
            height: needed_h,
        });
    }
    let _ = sec_label;
    let _ = compute_progress(today, pr, &days.away);
    canvas.set_hits(hits);
}

pub fn apply_ic_action(
    s: &mut AppState,
    tag: isize,
    sender: Option<&AnyObject>,
) -> Option<super::state::Effects> {
    let mut eff = super::state::Effects::default();
    match tag {
        IC_BACK_TODAY => {
            s.ic.travel_key = "today".into();
            eff.rebuild_content = true;
            eff.refresh_labels = true;
        }
        IC_MILESTONE_POPUP => {
            if let Some(seg) = sender.and_then(|o| o.downcast_ref::<objc2_app_kit::NSPopUpButton>())
            {
                let idx = seg.indexOfSelectedItem() as usize;
                if let Some(key) = s.ic.selected_stop_key_at(idx) {
                    s.ic.travel_key = key;
                    eff.rebuild_content = true;
                    eff.refresh_labels = true;
                }
            }
        }
        IC_CLEAR_PR => {
            s.ic.draft_pr.clear();
            eff.rebuild_content = true;
            eff.refresh_labels = true;
        }
        IC_DISCARD => {
            s.ic.draft_text = s.ic.saved_text.clone();
            s.ic.draft_pr = s.ic.saved_pr.clone();
            eff.rebuild_content = true;
            eff.refresh_labels = true;
        }
        TF_IC_ADD_DATE => {
            // value comes via handle_text_tag
        }
        IC_ADD_AWAY | IC_ADD_TRAVEL_DAY => {
            let d_str = s.ic.add_date_input.trim().to_string();
            if parse_date(&d_str).is_some() {
                let suffix = if tag == IC_ADD_TRAVEL_DAY { " (D)" } else { "" };
                if !s.ic.draft_text.trim().is_empty() {
                    s.ic.draft_text.push('\n');
                }
                s.ic.draft_text.push_str(&format!("{d_str}{suffix}"));
                eff.rebuild_content = true;
                eff.refresh_labels = true;
            }
        }
        _ => return None,
    }
    Some(eff)
}

use objc2_app_kit::NSBorderType;
