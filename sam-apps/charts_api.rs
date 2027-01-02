use crate::budget_api::{resolve_range, BudgetCache};
use exact_types::{BudgetCharts, ChartData, HoverPoint, HoverRow, LegendItem, VLabel, VLine, VPoly, VRect, VSlice};
use sam_logic::budget::charts::{
    allocation_by_type, cash_flow_series, compute_monthly_totals, expenses_by_category,
    income_by_source, investment_value_series, monthly_expense_by_category, ExpenseTier,
};
use sam_logic::budget::fire::{first_withdraw_year, McPercentile, SimYear};
use sam_logic::budget::{format_cad, format_cad_compact, TimeRange};

const PALETTE: [&str; 12] = [
    "#3b82f6", "#10b981", "#f59e0b", "#8b5cf6", "#ef4444", "#14b8a6", "#f97316", "#6366f1",
    "#84cc16", "#ec4899", "#0ea5e9", "#a855f7",
];

const L: f64 = 12.0;
const R: f64 = 988.0;
const TOP: f64 = 12.0;
const BOT: f64 = 228.0;

fn fmt(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if (r - r.round()).abs() < 1e-9 {
        format!("{}", r.round() as i64)
    } else {
        format!("{r:.1}")
    }
}

fn y_for(v: f64, min_v: f64, max_v: f64) -> f64 {
    let span = (max_v - min_v).max(1e-6);
    BOT - ((v - min_v) / span) * (BOT - TOP)
}

fn x_labels_for(months: &[String], bar: bool) -> Vec<VLabel> {
    if months.is_empty() {
        return Vec::new();
    }
    let n = months.len();
    let count = n.min(6);
    if count == 1 {
        let x = if bar { 0.5 } else { (L + (R - L) / 2.0) / 1000.0 };
        return vec![VLabel { id: "x0".into(), text: months[0].clone(), x }];
    }
    (0..count)
        .map(|i| {
            let idx = ((i as f64) * (n - 1) as f64 / (count - 1) as f64).round() as usize;
            let x = if bar {
                (idx as f64 + 0.5) / n as f64
            } else {
                (L + (idx as f64) / ((n - 1) as f64) * (R - L)) / 1000.0
            };
            VLabel { id: format!("xl{i}"), text: months[idx].clone(), x }
        })
        .collect()
}

fn y_labels_for(min_v: f64, max_v: f64, cad: bool) -> Vec<VLabel> {
    let mid = (min_v + max_v) / 2.0;
    let f = |v: f64| if cad { format_cad_compact(v) } else { format!("{:.0}", v) };
    vec![
        VLabel { id: "yt".into(), text: f(max_v), x: 0.0 },
        VLabel { id: "ym".into(), text: f(mid), x: 0.0 },
        VLabel { id: "yb".into(), text: f(min_v), x: 0.0 },
    ]
}

fn polys_from_series(series: &[(String, String, Vec<f64>)], min_v: f64, max_v: f64) -> Vec<VPoly> {
    let mut out = Vec::new();
    for (idx, (name, color, vals)) in series.iter().enumerate() {
        if vals.is_empty() {
            continue;
        }
        let n = vals.len();
        let pts: Vec<String> = vals
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let x = if n <= 1 { (L + R) / 2.0 } else { L + (i as f64) / ((n - 1) as f64) * (R - L) };
                format!("{},{}", fmt(x), fmt(y_for(*v, min_v, max_v)))
            })
            .collect();
        let _ = name;
        out.push(VPoly {
            id: format!("poly{idx}"),
            points: pts.join(" "),
            stroke: color.clone(),
            width: "2.2".into(),
            fill: "none".into(),
        });
    }
    out
}

fn hover_val(v: f64, cad: bool) -> String {
    if cad { format_cad(v) } else { format!("{v:.0}") }
}

fn line_hover(months: &[String], series: &[(String, String, Vec<f64>)], cad: bool) -> Vec<HoverPoint> {
    let n = months.len();
    months
        .iter()
        .take(400)
        .enumerate()
        .map(|(i, m)| {
            let x = if n <= 1 { (L + R) / 2.0 } else { L + (i as f64) / ((n - 1) as f64) * (R - L) };
            let rows = series
                .iter()
                .filter_map(|(name, color, vals)| {
                    vals.get(i).map(|v| HoverRow {
                        label: name.clone(),
                        value_text: hover_val(*v, cad),
                        color: color.clone(),
                    })
                })
                .take(40)
                .collect();
            HoverPoint { x, label: m.clone(), rows }
        })
        .collect()
}

fn line_chart(months: Vec<String>, series: Vec<(String, String, Vec<f64>)>, cad: bool, sum_legend: bool) -> ChartData {
    let vals: Vec<f64> = series.iter().flat_map(|(_, _, v)| v.iter().copied()).collect();
    if vals.is_empty() || months.is_empty() {
        return ChartData { ..Default::default() };
    }
    let mut min_v = vals.iter().cloned().fold(f64::INFINITY, f64::min);
    let mut max_v = vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    if (max_v - min_v).abs() < 1e-6 {
        max_v += 1.0;
        min_v -= 1.0;
    }
    let span = max_v - min_v;
    max_v += span * 0.06;
    min_v -= span * 0.06;
    let polys = polys_from_series(&series, min_v, max_v);
    let legend = series
        .iter()
        .map(|(name, color, v)| LegendItem {
            label: name.clone(),
            color: color.clone(),
            value_text: if sum_legend {
                format!("sum {}", format_cad_compact(v.iter().sum::<f64>()))
            } else {
                v.last().map(|x| if cad { format_cad(*x) } else { format!("{x:.0}") }).unwrap_or_default()
            },
            share: 0.0,
        })
        .collect();
    let summary = series.iter().map(|(n, _, _)| n.clone()).collect::<Vec<_>>().join(" · ");
    let hover = line_hover(&months, &series, cad);
    ChartData {
        polys,
        x_labels: x_labels_for(&months, false),
        y_labels: y_labels_for(min_v, max_v, cad),
        legend,
        hover,
        hover_kind: "line".into(),
        has_data: true,
        summary,
        ..Default::default()
    }
}

fn stacked_bars(months: Vec<String>, series: Vec<(String, Vec<f64>)>) -> ChartData {
    if months.is_empty() || series.is_empty() {
        return ChartData { ..Default::default() };
    }
    let n = months.len();
    let slot_w = 1000.0 / (n as f64);
    let bar_w = (slot_w * 0.62).min(48.0);
    let mut max_total: f64 = 0.0;
    for i in 0..n {
        let total: f64 = series.iter().map(|(_, vals)| vals.get(i).copied().unwrap_or(0.0).max(0.0)).sum();
        if total > max_total {
            max_total = total;
        }
    }
    if max_total <= 0.0 {
        return ChartData { ..Default::default() };
    }
    let max_v = max_total * 1.08;
    let mut rects = Vec::new();
    for i in 0..n {
        let cx = ((i as f64) + 0.5) * slot_w;
        let mut y_cursor = BOT;
        for (s_idx, (_, vals)) in series.iter().enumerate() {
            let v = vals.get(i).copied().unwrap_or(0.0).max(0.0);
            if v <= 0.0 {
                continue;
            }
            let h = (v / max_v) * (BOT - TOP);
            let y_top = y_cursor - h;
            rects.push(VRect {
                id: format!("s{s_idx}-m{i}"),
                x: ((cx - bar_w / 2.0) * 10.0).round() / 10.0,
                y: (y_top.max(TOP) * 10.0).round() / 10.0,
                w: (bar_w * 10.0).round() / 10.0,
                h: (h * 10.0).round() / 10.0,
                fill: PALETTE[s_idx % PALETTE.len()].to_string(),
            });
            y_cursor = y_top;
        }
    }
    let legend = series
        .iter()
        .enumerate()
        .map(|(i, (name, vals))| LegendItem {
            label: name.clone(),
            color: PALETTE[i % PALETTE.len()].to_string(),
            value_text: format!("sum {}", format_cad_compact(vals.iter().sum::<f64>())),
            share: 0.0,
        })
        .collect();
    let hover = months
        .iter()
        .take(400)
        .enumerate()
        .map(|(i, m)| {
            let rows = series
                .iter()
                .enumerate()
                .map(|(s_idx, (name, vals))| HoverRow {
                    label: name.clone(),
                    value_text: format_cad(vals.get(i).copied().unwrap_or(0.0)),
                    color: PALETTE[s_idx % PALETTE.len()].to_string(),
                })
                .take(40)
                .collect();
            HoverPoint { x: ((i as f64) + 0.5) * slot_w, label: m.clone(), rows }
        })
        .collect();
    ChartData {
        rects,
        x_labels: x_labels_for(&months, true),
        y_labels: y_labels_for(0.0, max_v, true),
        legend,
        hover,
        hover_kind: "bar".into(),
        has_data: true,
        summary: format!("{} categories", series.len()),
        ..Default::default()
    }
}

fn composed_monthly(range: TimeRange, c: &BudgetCache) -> ChartData {
    let rows = compute_monthly_totals(range, &c.incomes, &c.expenses);
    if rows.is_empty() {
        return ChartData { ..Default::default() };
    }
    let months: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    let n = rows.len();
    let slot_w = 1000.0 / (n as f64);
    let bar_w = (slot_w * 0.32).min(26.0);
    let mut min_v: f64 = 0.0;
    let mut max_v: f64 = 0.0;
    for (_, inc, exp, net) in &rows {
        max_v = max_v.max(*inc).max(*exp).max(*net);
        min_v = min_v.min(*net);
    }
    if max_v <= min_v {
        max_v = min_v + 1.0;
    }
    let span = max_v - min_v;
    max_v += span * 0.05;
    min_v -= span * 0.05;
    let mut rects = Vec::new();
    for (i, (_, inc, exp, _)) in rows.iter().enumerate() {
        let cx = ((i as f64) + 0.5) * slot_w;
        for (bar_i, (v, color)) in [(*inc, "#10b981"), (*exp, "#ef4444")].iter().enumerate() {
            let y0 = y_for(0.0, min_v, max_v);
            let y1 = y_for(*v, min_v, max_v);
            let (top, h) = if y1 <= y0 { (y1, y0 - y1) } else { (y0, y1 - y0) };
            rects.push(VRect {
                id: format!("m{i}-b{bar_i}"),
                x: ((if bar_i == 0 { cx - bar_w - 1.0 } else { cx + 1.0 }) * 10.0).round() / 10.0,
                y: (top.max(TOP) * 10.0).round() / 10.0,
                w: (bar_w * 10.0).round() / 10.0,
                h: (h.max(if *v != 0.0 { 1.0 } else { 0.0 }) * 10.0).round() / 10.0,
                fill: color.to_string(),
            });
        }
    }
    let net_pts: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let x = ((i as f64) + 0.5) / (n as f64) * 1000.0;
            format!("{},{}", fmt(x), fmt(y_for(r.3, min_v, max_v)))
        })
        .collect();
    let polys = vec![VPoly {
        id: "poly0".into(),
        points: net_pts.join(" "),
        stroke: "#3b82f6".into(),
        width: "2.2".into(),
        fill: "none".into(),
    }];
    let total_net: f64 = rows.iter().map(|r| r.3).sum();
    let hover = rows
        .iter()
        .take(400)
        .enumerate()
        .map(|(i, r)| HoverPoint {
            x: ((i as f64) + 0.5) / (n as f64) * 1000.0,
            label: r.0.clone(),
            rows: vec![
                HoverRow { label: "Income".into(), value_text: format_cad(r.1), color: "#10b981".into() },
                HoverRow { label: "Expenses".into(), value_text: format_cad(r.2), color: "#ef4444".into() },
                HoverRow { label: "Net".into(), value_text: format_cad(r.3), color: "#3b82f6".into() },
            ],
        })
        .collect();
    ChartData {
        rects,
        polys,
        x_labels: x_labels_for(&months, true),
        y_labels: y_labels_for(min_v, max_v, true),
        legend: vec![
            LegendItem { label: "Income".into(), color: "#10b981".into(), value_text: format_cad(rows.iter().map(|r| r.1).sum()), share: 0.0 },
            LegendItem { label: "Expenses".into(), color: "#ef4444".into(), value_text: format_cad(rows.iter().map(|r| r.2).sum()), share: 0.0 },
            LegendItem { label: "Net".into(), color: "#3b82f6".into(), value_text: format_cad(total_net), share: 0.0 },
        ],
        slices: Vec::new(),
        vlines: Vec::new(),
        hover,
        hover_kind: "bar".into(),
        has_data: true,
        summary: format!("{n} months"),
        x_title: String::new(),
        note: String::new(),
    }
}

fn donut_chart(mut pairs: Vec<(String, f64)>) -> ChartData {
    pairs.retain(|(_, v)| *v > 0.0 && v.is_finite());
    pairs.sort_by(|a, b| b.1.total_cmp(&a.1));
    let total: f64 = pairs.iter().map(|(_, v)| *v).sum();
    if total <= 0.0 || pairs.is_empty() {
        return ChartData { ..Default::default() };
    }
    let (cx, cy, r_out, r_in) = (110.0_f64, 110.0_f64, 98.0_f64, 62.0_f64);
    let mut angle = -std::f64::consts::FRAC_PI_2;
    let mut slices = Vec::new();
    let mut legend = Vec::new();
    let n = pairs.len();
    for (i, (label, v)) in pairs.iter().enumerate() {
        let share = v / total;
        let next = if i + 1 == n { -std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU } else { angle + share * std::f64::consts::TAU };
        let color = PALETTE[i % PALETTE.len()].to_string();
        let d = if share >= 0.9999 {
            let a0 = -std::f64::consts::FRAC_PI_2;
            let am = a0 + std::f64::consts::PI;
            let a1 = a0 + std::f64::consts::TAU;
            donut_d(cx, cy, r_out, r_in, a0, am) + " " + &donut_d(cx, cy, r_out, r_in, am, a1)
        } else {
            donut_d(cx, cy, r_out, r_in, angle, next)
        };
        slices.push(VSlice { id: format!("slice{i}"), d, fill: color.clone() });
        legend.push(LegendItem {
            label: label.clone(),
            color,
            value_text: format!("{} · {:.1}%", format_cad(*v), share * 100.0),
            share,
        });
        angle = next;
    }
    ChartData {
        slices,
        legend,
        has_data: true,
        summary: format_cad(total),
        ..Default::default()
    }
}

fn donut_d(cx: f64, cy: f64, r: f64, r2: f64, a0: f64, a1: f64) -> String {
    let large = if (a1 - a0) > std::f64::consts::PI { 1 } else { 0 };
    let (x0, y0) = (cx + r * a0.cos(), cy + r * a0.sin());
    let (x1, y1) = (cx + r * a1.cos(), cy + r * a1.sin());
    let (ix1, iy1) = (cx + r2 * a1.cos(), cy + r2 * a1.sin());
    let (ix0, iy0) = (cx + r2 * a0.cos(), cy + r2 * a0.sin());
    format!(
        "M{} {} A{} {} 0 {} 1 {} {} L{} {} A{} {} 0 {} 0 {} {} Z",
        fmt(x0), fmt(y0), fmt(r), fmt(r), large, fmt(x1), fmt(y1),
        fmt(ix1), fmt(iy1), fmt(r2), fmt(r2), large, fmt(ix0), fmt(iy0)
    )
}

pub fn budget_charts(c: &BudgetCache, preset_key: &str, custom_start: &str, custom_end: &str) -> BudgetCharts {
    let range = resolve_range(c, preset_key, custom_start, custom_end);
    if !c.loaded {
        return BudgetCharts::default();
    }
    let (cm, cf_vals) = cash_flow_series(range, &c.incomes, &c.expenses);
    let (im, iv_vals) = investment_value_series(range, &c.snapshots, &c.investments);
    let regular = monthly_expense_by_category(range, &c.expenses, ExpenseTier::Regular);
    let other = monthly_expense_by_category(range, &c.expenses, ExpenseTier::Other);
    let big = monthly_expense_by_category(range, &c.expenses, ExpenseTier::Big);
    let reg_series: Vec<(String, String, Vec<f64>)> = regular
        .series
        .iter()
        .enumerate()
        .map(|(i, (name, vals))| (name.clone(), PALETTE[i % PALETTE.len()].to_string(), vals.clone()))
        .collect();
    let other_series: Vec<(String, String, Vec<f64>)> = other
        .series
        .iter()
        .enumerate()
        .map(|(i, (name, vals))| (name.clone(), PALETTE[i % PALETTE.len()].to_string(), vals.clone()))
        .collect();
    BudgetCharts {
        monthly: composed_monthly(range, c),
        cash_flow: line_chart(cm, vec![("Cumulative cash flow".into(), "#3b82f6".into(), cf_vals)], true, false),
        investment_value: line_chart(im, vec![("Investments (CAD)".into(), "#8b5cf6".into(), iv_vals)], true, false),
        big_bar: stacked_bars(big.months, big.series),
        regular_line: line_chart(regular.months, reg_series, true, true),
        other_line: line_chart(other.months, other_series, true, true),
        expense_pie: donut_chart(expenses_by_category(range, &c.expenses)),
        income_pie: donut_chart(income_by_source(range, &c.incomes)),
        allocation_pie: donut_chart(allocation_by_type(&c.investments)),
    }
}

pub fn fire_projection_chart(
    classic: &[SimYear],
    coast: &[SimYear],
    fire_number: f64,
    years_to_retire: f64,
) -> ChartData {
    if classic.is_empty() {
        return ChartData { ..Default::default() };
    }
    let max_year = classic.last().map(|s| s.year).unwrap_or(1).max(coast.last().map(|s| s.year).unwrap_or(0)).max(1);
    let to_series = |sim: &[SimYear], label: &str, color: &str| -> (String, String, Vec<f64>) {
        let mut vals = Vec::new();
        for y in 0..=max_year {
            let v = sim.iter().find(|s| s.year == y).map(|s| s.portfolio).unwrap_or(0.0);
            vals.push(v);
        }
        (label.to_string(), color.to_string(), vals)
    };
    let series = vec![
        to_series(classic, "FIRE", "#3b82f6"),
        to_series(coast, "Coast FIRE", "#8b5cf6"),
    ];
    let vals: Vec<f64> = series.iter().flat_map(|(_, _, v)| v.iter().copied()).collect();
    let mut min_v = vals.iter().cloned().fold(0.0_f64, f64::min);
    let mut max_v = vals.iter().cloned().fold(fire_number.max(1.0), f64::max);
    if (max_v - min_v).abs() < 1e-6 {
        max_v += 1.0;
    }
    let span = max_v - min_v;
    max_v += span * 0.06;
    if min_v > 0.0 {
        min_v = 0.0;
    }
    let polys = polys_from_series(&series, min_v, max_v);
    let mut out = ChartData {
        polys,
        x_labels: (0..6)
            .map(|i| {
                let idx = (i as f64 * max_year as f64 / 5.0).round() as usize;
                let x = (L + (idx as f64) / (max_year as f64) * (R - L)) / 1000.0;
                VLabel { id: format!("yr{i}"), text: format!("Y{idx}"), x }
            })
            .collect(),
        y_labels: y_labels_for(min_v, max_v, true),
        legend: series
            .iter()
            .map(|(name, color, v)| LegendItem {
                label: name.clone(),
                color: color.clone(),
                value_text: format_cad(v.last().copied().unwrap_or(0.0)),
                share: 0.0,
            })
            .collect(),
        hover: (0..=max_year.min(399))
            .map(|yr| HoverPoint {
                x: L + (yr as f64) / (max_year as f64) * (R - L),
                label: format!("Y{yr}"),
                rows: series
                    .iter()
                    .map(|(name, color, v)| HoverRow {
                        label: name.clone(),
                        value_text: format_cad(v.get(yr as usize).copied().unwrap_or(0.0)),
                        color: color.clone(),
                    })
                    .collect(),
            })
            .collect(),
        hover_kind: "line".into(),
        has_data: true,
        summary: "FIRE and Coast FIRE trajectories".into(),
        x_title: "Years from now".into(),
        ..Default::default()
    };
    let x_at_year = |yr: f64| L + yr / (max_year as f64) * (R - L);
    let classic_switch = first_withdraw_year(classic).filter(|y| *y > 0 && *y <= max_year);
    if let Some(y) = classic_switch {
        out.vlines.push(VLine {
            id: "switch-classic".into(),
            x: x_at_year(y as f64),
            stroke: "#3b82f6".into(),
        });
    }
    if years_to_retire > 0.0 && years_to_retire <= max_year as f64 {
        out.vlines.push(VLine {
            id: "switch-coast".into(),
            x: x_at_year(years_to_retire),
            stroke: "#8b5cf6".into(),
        });
    }
    let classic_sw_text = classic_switch
        .map(|y| format!("Year {y} (blue dashed)"))
        .unwrap_or_else(|| "not reached by horizon".into());
    let coast_sw_text = if years_to_retire > 0.0 && years_to_retire <= max_year as f64 {
        format!("Year {} (purple dashed)", fmt(years_to_retire))
    } else {
        "immediate (withdrawals from start)".into()
    };
    out.note = format!("Switches to withdrawals: FIRE {classic_sw_text} · Coast FIRE {coast_sw_text} · Gray line: FIRE number");
    if fire_number.is_finite() && fire_number > 0.0 {
        let y = y_for(fire_number, min_v, max_v);
        out.polys.push(VPoly {
            id: "fire-target-line".into(),
            points: format!("0,{} 1000,{}", fmt(y), fmt(y)),
            stroke: "#9ca3af".into(),
            width: "1.2".into(),
            fill: "none".into(),
        });
    }
    out
}

pub fn mc_fan_chart(pct: &[McPercentile]) -> ChartData {
    if pct.is_empty() {
        return ChartData { ..Default::default() };
    }
    let series: Vec<(String, String, Vec<f64>)> = vec![
        ("Median".into(), "#3b82f6".into(), pct.iter().map(|p| p.p50).collect()),
        ("25th percentile".into(), "#60a5fa".into(), pct.iter().map(|p| p.p25).collect()),
        ("10th percentile".into(), "#93c5fd".into(), pct.iter().map(|p| p.p10).collect()),
        ("5th percentile".into(), "#fecaca".into(), pct.iter().map(|p| p.p5).collect()),
        ("4th percentile".into(), "#fca5a5".into(), pct.iter().map(|p| p.p4).collect()),
        ("3rd percentile".into(), "#f87171".into(), pct.iter().map(|p| p.p3).collect()),
        ("2nd percentile".into(), "#ef4444".into(), pct.iter().map(|p| p.p2).collect()),
        ("1st percentile".into(), "#b91c1c".into(), pct.iter().map(|p| p.p1).collect()),
    ];
    let labels: Vec<String> = pct.iter().map(|p| format!("Y{}", p.year)).collect();
    let mut out = line_chart(labels, series, true, false);
    for (i, poly) in out.polys.iter_mut().enumerate() {
        poly.width = if i == 0 { "2" } else { "1" }.into();
    }
    out.x_title = "Years in retirement".into();
    out
}
