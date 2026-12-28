//! Payoff pricing (`payoff.ts`) — DPS impact of wearing, rerolling and adding 词条.

use super::common::get_path;
use super::model::{
    build_by_id, dps_change_percent, evaluate, max_roll, rolled_amount, settings_input,
    swap_affixes, BuildInfo, DpsResult,
};
use super::types::{
    all_affixes, equipped_gears, worn_by_slot, Gear, RolledAffix, WwmGearTrackerData, AFFIX_GROUPS,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DpsChange {
    pub before: DpsResult,
    pub after: DpsResult,
    pub percent: f64,
}

#[derive(Debug, Clone)]
pub struct AffixMarginal {
    pub affix: String,
    pub amount: f64,
    pub change: DpsChange,
}

#[derive(Debug, Clone)]
pub struct WornAffixPayoff {
    pub gear: Gear,
    pub rolled: RolledAffix,
    pub amount: f64,
    pub removal: DpsChange,
    pub best: Option<(String, f64, DpsChange)>,
}

pub fn priced_affix_list(data: &WwmGearTrackerData) -> Vec<String> {
    let info = build_by_id(&data.dps.build);
    all_affixes()
        .into_iter()
        .filter(|a| super::model::affix_has_effect(info, a))
        .map(str::to_string)
        .collect()
}

pub fn is_priced(data: &WwmGearTrackerData, affix: &str) -> bool {
    super::model::affix_has_effect(build_by_id(&data.dps.build), affix)
}

pub fn current_dps(data: &WwmGearTrackerData) -> DpsResult {
    let info = build_by_id(&data.dps.build);
    evaluate(info, &settings_input(&data.dps), data.dps.level)
}

pub fn priced_affixes(affixes: &[RolledAffix], level: i64) -> Vec<(String, f64)> {
    affixes
        .iter()
        .map(|r| (r.affix.clone(), rolled_amount(&r.affix, &r.value, level)))
        .collect()
}

struct Pricing {
    build: BuildInfo,
    input: serde_json::Value,
    before: DpsResult,
    level: i64,
}

fn pricing(data: &WwmGearTrackerData) -> Pricing {
    let build = build_by_id(&data.dps.build);
    let input = settings_input(&data.dps);
    let before = evaluate(build, &input, data.dps.level);
    Pricing {
        build,
        input,
        before,
        level: data.dps.level,
    }
}

fn change(ctx: &Pricing, removed: &[(String, f64)], added: &[(String, f64)]) -> DpsChange {
    let next = swap_affixes(ctx.build, &ctx.input, removed, added);
    let after = evaluate(ctx.build, &next, ctx.level);
    DpsChange {
        before: ctx.before,
        after,
        percent: dps_change_percent(ctx.before, after),
    }
}

pub fn wear_change(
    data: &WwmGearTrackerData,
    affixes: &[RolledAffix],
    replacing: &[Gear],
) -> DpsChange {
    let level = data.dps.level;
    let removed: Vec<_> = replacing
        .iter()
        .flat_map(|g| priced_affixes(&g.affixes, level))
        .collect();
    let added = priced_affixes(affixes, level);
    change(&pricing(data), &removed, &added)
}

pub fn worn_in(data: &WwmGearTrackerData, slot: &str) -> Vec<Gear> {
    worn_by_slot(data).get(slot).cloned().into_iter().collect()
}

pub fn affix_marginals(data: &WwmGearTrackerData) -> Vec<AffixMarginal> {
    let ctx = pricing(data);
    let mut out: Vec<AffixMarginal> = priced_affix_list(data)
        .into_iter()
        .map(|affix| {
            let amount = max_roll(&affix, data.dps.level);
            let ch = change(&ctx, &[], &[(affix.clone(), amount)]);
            AffixMarginal {
                affix,
                amount,
                change: ch,
            }
        })
        .collect();
    out.sort_by(|a, b| b.change.percent.total_cmp(&a.change.percent));
    out
}

pub fn worn_affix_payoffs(data: &WwmGearTrackerData) -> Vec<WornAffixPayoff> {
    let ctx = pricing(data);
    let candidates = priced_affix_list(data);
    let mut payoffs = Vec::new();
    for gear in equipped_gears(data) {
        for rolled in &gear.affixes {
            let amount = rolled_amount(&rolled.affix, &rolled.value, data.dps.level);
            let removed = [(rolled.affix.clone(), amount)];
            let mut best: Option<(String, f64, DpsChange)> = None;
            for affix in &candidates {
                if affix == &rolled.affix {
                    continue;
                }
                let cand_amount = max_roll(affix, data.dps.level);
                let swapped = change(&ctx, &removed, &[(affix.clone(), cand_amount)]);
                if best
                    .as_ref()
                    .map(|b| swapped.percent > b.2.percent)
                    .unwrap_or(true)
                {
                    best = Some((affix.clone(), cand_amount, swapped));
                }
            }
            payoffs.push(WornAffixPayoff {
                gear: gear.clone(),
                rolled: rolled.clone(),
                amount,
                removal: change(&ctx, &removed, &[]),
                best,
            });
        }
    }
    payoffs.sort_by(|a, b| {
        let pa = a
            .best
            .as_ref()
            .map(|x| x.2.percent)
            .unwrap_or(f64::NEG_INFINITY);
        let pb = b
            .best
            .as_ref()
            .map(|x| x.2.percent)
            .unwrap_or(f64::NEG_INFINITY);
        pb.total_cmp(&pa)
    });
    payoffs
}

pub fn format_change(percent: f64, digits: usize) -> String {
    let rounded: f64 = format!("{percent:.digits$}").parse().unwrap_or(0.0);
    if rounded == 0.0 {
        return format!("±{:.*}%", digits, 0.0);
    }
    format!(
        "{}{:.*}%",
        if rounded > 0.0 { "+" } else { "−" },
        digits,
        rounded.abs()
    )
}

pub fn format_dps(dps: f64) -> String {
    let rounded = dps.round() as i64;
    let s = rounded.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if rounded < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// Paths of fields whose 5% nudge would not move DPS (`inertFields`).
pub fn inert_fields(
    info: BuildInfo,
    input: &serde_json::Value,
    fields: &[super::model::PanelField],
) -> std::collections::BTreeSet<String> {
    use crate::wwm::common::set_path;
    let base = super::formulas::compute_build_dps(info.id, input);
    let mut inert = std::collections::BTreeSet::new();
    for field in fields {
        let value = super::model::field_value(input, &field.path);
        let mut nudged = input.clone();
        let delta = (value.abs() * 0.05).max(if field.percent { 0.01 } else { 1.0 });
        set_path(&mut nudged, &field.path, value + delta);
        if super::formulas::compute_build_dps(info.id, &nudged) == base {
            inert.insert(field.path.clone());
        }
    }
    inert
}

pub fn affix_groups() -> &'static [(&'static str, &'static [&'static str])] {
    AFFIX_GROUPS
}

#[allow(dead_code)]
fn _unused(v: &serde_json::Value) -> bool {
    get_path(v, "a").is_some()
}
