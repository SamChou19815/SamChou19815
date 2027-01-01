use crate::supa::{SessionCache, WWM_APP_ID, ensure_session, rest, url_encode};
use exact_app::{Error, State};
use exact_types::{
    AffixFillRow, AffixPair, AffixStackRow, ChoiceOption, CompareSlotRow, GearItem, GearPreview,
    GearRow, GearSnap, MarginalRow, PanelFieldRow, PayoffRow, SaveReply, SetOption, SlotGroup,
    SlotSummaryRow,
};
use sam_logic::wwm::model::{
    BUILDS, LEVELS, build_by_id, field_value, panel_fields, settings_input,
};
use sam_logic::wwm::payoff::{
    affix_marginals, current_dps, format_change, format_dps, wear_change, worn_affix_payoffs,
};
use sam_logic::wwm::types::{
    AFFIX_GROUPS, GEAR_SLOTS, Gear, MAX_AFFIXES, RolledAffix, StoredGear, WwmDocument, active_set,
    active_set_mut, affix_fills, all_affixes, compare_to_target, document_to_json, empty_document,
    empty_gear_set, enforce_single_equipped, format_rate, is_affix, is_gear_slot,
    matched_affix_ids, new_id, next_set_name, normalize_document, set_stats, set_view,
};
use serde_json::json;

fn touch(rev: &State<f64>, dirty: &State<bool>) {
    rev.set(rev.get() + 1.0);
    dirty.set(true);
}

fn doc_or_empty(doc: &State<Option<WwmDocument>>) -> WwmDocument {
    doc.get().unwrap_or_else(empty_document)
}

fn snap_of(doc: &WwmDocument, rev: f64, dirty: bool, loaded: bool) -> GearSnap {
    let set = active_set(doc);
    let view = set_view(doc, set);
    let dps = current_dps(&view);
    let stats = set_stats(&view);
    GearSnap {
        rev,
        loaded,
        dirty,
        active_set_id: set.id.clone(),
        active_set_name: set.name.clone(),
        build_id: view.dps.build.clone(),
        build_name: build_by_id(&view.dps.build).name.to_string(),
        level: view.dps.level as f64,
        level_text: view.dps.level.to_string(),
        dps_text: format_dps(dps.dps),
        grad_text: format!("{:.1}%", dps.graduation_rate),
        pieces_text: format!("{} worn", stats.pieces),
        grad_label: if stats.graduated {
            "Target met".into()
        } else {
            "Target not met".into()
        },
        matched_text: format!("{}/{}", stats.filled, stats.required),
        remaining_text: if stats.remaining > 0 {
            format!("{} target affixes remaining", stats.remaining)
        } else {
            "All target affixes met".into()
        },
        piece_count: view.gears.len() as f64,
        sets: doc
            .sets
            .iter()
            .map(|s| SetOption {
                id: s.id.clone(),
                name: s.name.clone(),
            })
            .collect(),
        rate_text: format_rate(stats.filled, stats.required),
        fill_share: if stats.required > 0 {
            stats.filled as f64 / stats.required as f64
        } else {
            0.0
        },
        pieces_summary: if stats.required > 0 {
            format!(
                "{}/{} target affixes met · {} worn · {}",
                stats.filled,
                stats.required,
                stats.pieces,
                if stats.graduated {
                    "graduated".to_string()
                } else {
                    format!("{} left", stats.remaining)
                }
            )
        } else {
            "No target set".into()
        },
        build_dps_summary: format!(
            "{} DPS {} · DPS completion {:.1}%",
            build_by_id(&view.dps.build).name,
            format_dps(dps.dps),
            dps.graduation_rate
        ),
        has_target: stats.required > 0,
    }
}

pub async fn load_gear_doc(
    cache: &State<SessionCache>,
    doc: &State<Option<WwmDocument>>,
    dirty: &State<bool>,
    rev: &State<f64>,
) -> Result<GearSnap, Error> {
    let sess = ensure_session(cache, false).await?;
    let path = format!(
        "/rest/v1/random_small_apps?select=data&user_id=eq.{}&app_id=eq.{}&limit=1",
        url_encode(&sess.user_id),
        WWM_APP_ID
    );
    let val = rest(cache, "GET", &path, None, None).await?;
    let data = val
        .as_array()
        .and_then(|a| a.first())
        .and_then(|r| r.get("data"))
        .cloned();
    let loaded_doc = match data.filter(|d| !d.is_null()) {
        Some(v) => normalize_document(&v),
        None => empty_document(),
    };
    doc.set(Some(loaded_doc));
    dirty.set(false);
    rev.set(rev.get() + 1.0);
    let d = doc_or_empty(doc);
    Ok(snap_of(&d, rev.get(), false, true))
}

pub async fn save_gear_doc(
    cache: &State<SessionCache>,
    doc: &State<Option<WwmDocument>>,
    dirty: &State<bool>,
) -> Result<SaveReply, Error> {
    let sess = ensure_session(cache, false).await?;
    let working = doc_or_empty(doc);
    let data = document_to_json(&working);
    let body = json!([{
        "user_id": sess.user_id,
        "app_id": WWM_APP_ID,
        "data": data,
        "updated_at": sam_logic::date::format_utc_iso(chrono::Utc::now()),
    }]);
    rest(
        cache,
        "POST",
        "/rest/v1/random_small_apps?on_conflict=user_id,app_id",
        Some(&body),
        Some("resolution=merge-duplicates,return=minimal"),
    )
    .await?;
    dirty.set(false);
    Ok(SaveReply {
        ok: true,
        message: "Gear set saved to cloud".into(),
    })
}

pub fn gear_snapshot(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
) -> GearSnap {
    let d = doc_or_empty(doc);
    snap_of(&d, rev.get(), dirty.get(), doc.get().is_some())
}

fn pad_stack(mut rows: Vec<AffixStackRow>) -> Vec<AffixStackRow> {
    rows.truncate(MAX_AFFIXES);
    while rows.len() < MAX_AFFIXES {
        rows.push(AffixStackRow {
            row_id: String::new(),
            label: "—".into(),
            detail: String::new(),
            tone: "empty".into(),
        });
    }
    for (i, r) in rows.iter_mut().enumerate() {
        r.row_id = format!("r{i}");
    }
    rows
}

fn build_gear_row(
    g: &Gear,
    view: &sam_logic::wwm::types::WwmGearTrackerData,
    d: &WwmDocument,
    mcount: usize,
) -> GearRow {
    let has_target = !view.target.is_empty();
    let affix_summary: Vec<String> = g
        .affixes
        .iter()
        .map(|r| {
            if r.value.trim().is_empty() {
                r.affix.clone()
            } else {
                format!("{} {}", r.affix, r.value)
            }
        })
        .collect();
    let (swap_text, swap_pos) = if g.equipped {
        (String::new(), true)
    } else {
        let worn_here = sam_logic::wwm::payoff::worn_in(view, &g.slot);
        let sw = wear_change(view, &g.affixes, &worn_here);
        (
            format!("Swap {}", format_change(sw.percent, 2)),
            sw.percent >= 0.0,
        )
    };
    let others: Vec<&str> = d
        .sets
        .iter()
        .filter(|set| set.id != d.active_set_id && set.worn.contains(&g.id))
        .map(|set| set.name.as_str())
        .collect();
    let also_worn_text = if others.is_empty() {
        String::new()
    } else if g.equipped {
        format!("Also worn in {}", others.join(", "))
    } else {
        format!("Worn by {}", others.join(", "))
    };
    let aff_count = g.affix_count.max(1);
    let good_ids = matched_affix_ids(g, &view.target);
    let mut stack: Vec<AffixStackRow> = g
        .affixes
        .iter()
        .take(MAX_AFFIXES)
        .map(|r| AffixStackRow {
            row_id: String::new(),
            label: r.affix.clone(),
            detail: r.value.trim().to_string(),
            tone: if good_ids.contains(&r.id) {
                "match".into()
            } else {
                "plain".into()
            },
        })
        .collect();
    for _ in g.affixes.len()..g.affix_count.min(MAX_AFFIXES) {
        stack.push(AffixStackRow {
            row_id: String::new(),
            label: "Untuned".into(),
            detail: String::new(),
            tone: "empty".into(),
        });
    }
    GearRow {
        rows: pad_stack(stack),
        id: g.id.clone(),
        name: g.name.clone(),
        slot: g.slot.clone(),
        equipped: g.equipped,
        affix_count: g.affix_count as f64,
        affix_text: affix_summary.join(" · "),
        matched_text: format!("{mcount}/{}", g.affix_count),
        matched_count: mcount as f64,
        dps_text: if g.equipped {
            "Equipped".into()
        } else {
            String::new()
        },
        match_share: (mcount as f64 / aff_count as f64).min(1.0),
        match_label: if has_target {
            format!("{mcount} matched")
        } else {
            "No target set".into()
        },
        swap_text,
        swap_pos,
        also_worn_text,
    }
}

pub fn gear_rows(doc: &State<Option<WwmDocument>>, slot_filter: &str, query: &str) -> Vec<GearRow> {
    if doc.get().is_none() {
        return Vec::new();
    }
    let d = doc_or_empty(doc);
    let view = set_view(&d, active_set(&d));
    let mut gears = view.gears.clone();
    gears.sort_by_key(|g| sam_logic::wwm::types::slot_index(&g.slot));
    let mut out = Vec::new();
    for g in &gears {
        if !slot_filter.is_empty() && g.slot != slot_filter {
            continue;
        }
        let affix_summary: Vec<String> = g
            .affixes
            .iter()
            .map(|r| {
                if r.value.trim().is_empty() {
                    r.affix.clone()
                } else {
                    format!("{} {}", r.affix, r.value)
                }
            })
            .collect();
        let hay = format!("{} {} {}", g.name, g.slot, affix_summary.join(" "));
        if !query.trim().is_empty() && !hay.to_lowercase().contains(&query.trim().to_lowercase()) {
            continue;
        }
        let mcount = matched_affix_ids(g, &view.target).len();
        out.push(build_gear_row(g, &view, &d, mcount));
    }
    out
}

pub fn gear_slot_groups(
    doc: &State<Option<WwmDocument>>,
    slot_filter: &str,
    query: &str,
    _tick: f64,
) -> Vec<SlotGroup> {
    if doc.get().is_none() {
        return Vec::new();
    }
    let d = doc_or_empty(doc);
    let view = set_view(&d, active_set(&d));
    let mut out = Vec::new();
    for slot in GEAR_SLOTS {
        if !slot_filter.is_empty() && slot != slot_filter {
            continue;
        }
        let mut pieces: Vec<&Gear> = view.gears.iter().filter(|g| g.slot == slot).collect();
        let mut mapped: Vec<GearRow> = Vec::new();
        let mut with_counts: Vec<(usize, GearRow)> = Vec::new();
        for g in pieces.drain(..) {
            let affix_summary: Vec<String> = g
                .affixes
                .iter()
                .map(|r| format!("{} {}", r.affix, r.value))
                .collect();
            let hay = format!("{} {} {}", g.name, g.slot, affix_summary.join(" "));
            if !query.trim().is_empty()
                && !hay.to_lowercase().contains(&query.trim().to_lowercase())
            {
                continue;
            }
            let mc = matched_affix_ids(g, &view.target).len();
            with_counts.push((mc, build_gear_row(g, &view, &d, mc)));
        }
        with_counts.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| (b.1.equipped as u8).cmp(&(a.1.equipped as u8)))
        });
        for (_, r) in with_counts {
            mapped.push(r);
        }
        if !query.trim().is_empty() && mapped.is_empty() {
            continue;
        }
        out.push(SlotGroup {
            id: slot.to_string(),
            slot: slot.to_string(),
            title: slot.to_string(),
            count_text: if mapped.len() > 1 {
                format!("{} pieces", mapped.len())
            } else {
                String::new()
            },
            rows: mapped,
        });
    }
    out
}

pub fn slot_summary_rows(doc: &State<Option<WwmDocument>>) -> Vec<SlotSummaryRow> {
    if doc.get().is_none() {
        return Vec::new();
    }
    let d = doc_or_empty(doc);
    let view = set_view(&d, active_set(&d));
    compare_to_target(&view)
        .into_iter()
        .map(|c| {
            let m = c.matched.len();
            let t = c.target.len();
            SlotSummaryRow {
                slot: c.slot,
                worn_name: c
                    .worn
                    .map(|w| w.name)
                    .unwrap_or_else(|| "Not equipped".into()),
                summary_text: if c.missing.is_empty() && t > 0 {
                    "All target affixes matched".into()
                } else if t == 0 {
                    "No target affixes".into()
                } else {
                    format!("Missing: {}", c.missing.join(", "))
                },
                matched_text: format!("{m}/{t}"),
                done: t > 0 && c.missing.is_empty(),
            }
        })
        .collect()
}

pub fn compare_rows(doc: &State<Option<WwmDocument>>) -> Vec<CompareSlotRow> {
    if doc.get().is_none() {
        return Vec::new();
    }
    let d = doc_or_empty(doc);
    let view = set_view(&d, active_set(&d));
    compare_to_target(&view)
        .into_iter()
        .map(|c| {
            let m = c.matched.len();
            let t = c.target.len();
            let done = t > 0 && c.missing.is_empty();
            let ratio_text = if t > 0 {
                format!("{m}/{t}")
            } else {
                "No target".into()
            };
            let mut stack: Vec<AffixStackRow> = c
                .matched
                .iter()
                .map(|a| AffixStackRow {
                    row_id: String::new(),
                    label: a.clone(),
                    detail: "✓".into(),
                    tone: "match".into(),
                })
                .collect();
            let n = c.missing.len().max(c.extra.len());
            for i in 0..n {
                if let Some(want) = c.missing.get(i) {
                    stack.push(AffixStackRow {
                        row_id: String::new(),
                        label: format!("Missing {want}"),
                        detail: c.extra.get(i).cloned().unwrap_or_default(),
                        tone: "missing".into(),
                    });
                } else if let Some(have) = c.extra.get(i) {
                    stack.push(AffixStackRow {
                        row_id: String::new(),
                        label: have.clone(),
                        detail: "Extra".into(),
                        tone: "plain".into(),
                    });
                }
            }
            CompareSlotRow {
                slot: c.slot,
                worn_name: c
                    .worn
                    .map(|w| w.name)
                    .unwrap_or_else(|| "Not equipped".into()),
                matched_text: c.matched.join("、"),
                missing_text: c.missing.join("、"),
                extra_text: c.extra.join("、"),
                target_count: t as f64,
                matched_count: m as f64,
                ratio_text,
                done,
                rows: pad_stack(stack),
            }
        })
        .collect()
}

pub fn affix_fill_rows(doc: &State<Option<WwmDocument>>) -> Vec<AffixFillRow> {
    if doc.get().is_none() {
        return Vec::new();
    }
    let d = doc_or_empty(doc);
    let view = set_view(&d, active_set(&d));
    affix_fills(&view)
        .into_iter()
        .map(|f| AffixFillRow {
            label: format!("{}/{}", f.counted, f.needed),
            affix: f.affix,
            needed: f.needed as f64,
            counted: f.counted as f64,
            rolled: f.rolled as f64,
            done: f.counted >= f.needed,
        })
        .collect()
}

fn fmt_amt(v: f64) -> String {
    if v.abs() >= 100.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.2}")
    }
}

pub fn payoff_rows(doc: &State<Option<WwmDocument>>) -> Vec<PayoffRow> {
    if doc.get().is_none() {
        return Vec::new();
    }
    let d = doc_or_empty(doc);
    let view = set_view(&d, active_set(&d));
    worn_affix_payoffs(&view)
        .into_iter()
        .map(|p| {
            let best_text = match &p.best {
                Some((aff, amount, change)) => {
                    format!(
                        "{} {} ({})",
                        aff,
                        fmt_amt(*amount),
                        format_change(change.percent, 2)
                    )
                }
                None => "—".into(),
            };
            PayoffRow {
                gear_id: p.gear.id.clone(),
                rolled_id: p.rolled.id.clone(),
                gear_label: format!("{} · {}", p.gear.slot, p.gear.name),
                affix_label: if p.rolled.value.trim().is_empty() {
                    p.rolled.affix.clone()
                } else {
                    format!("{} {}", p.rolled.affix, p.rolled.value)
                },
                amount_text: fmt_amt(p.amount),
                removal_text: format_change(p.removal.percent, 2),
                removal_neg: p.removal.percent < 0.0,
                best_text,
            }
        })
        .collect()
}

pub fn marginal_rows(doc: &State<Option<WwmDocument>>) -> Vec<MarginalRow> {
    if doc.get().is_none() {
        return Vec::new();
    }
    let d = doc_or_empty(doc);
    let view = set_view(&d, active_set(&d));
    affix_marginals(&view)
        .into_iter()
        .map(|m| MarginalRow {
            affix: m.affix,
            amount_text: fmt_amt(m.amount),
            change_text: format_change(m.change.percent, 2),
            change_pos: m.change.percent >= 0.0,
        })
        .collect()
}

pub fn panel_rows(doc: &State<Option<WwmDocument>>) -> Vec<PanelFieldRow> {
    if doc.get().is_none() {
        return Vec::new();
    }
    let d = doc_or_empty(doc);
    let view = set_view(&d, active_set(&d));
    let info = build_by_id(&view.dps.build);
    let input = settings_input(&view.dps);
    let mut out = Vec::new();
    for f in panel_fields(info) {
        let raw = field_value(&input, &f.path);
        let shown = if f.percent || f.raw_percent {
            raw * 100.0
        } else {
            raw
        };
        let rounded = (shown * 10000.0).round() / 10000.0;
        out.push(PanelFieldRow {
            field_path: f.path.clone(),
            group: sam_logic::wwm::model::group_label(&f.group),
            label: format!("{}{}", f.label, if f.percent { " (%)" } else { "" }),
            value_text: format!("{rounded}"),
            percent: f.percent,
            inert: false,
        });
    }
    out
}

pub fn gear_item(doc: &State<Option<WwmDocument>>, id: &str, default_slot: &str) -> GearItem {
    let slot = if is_gear_slot(default_slot) {
        default_slot.to_string()
    } else {
        GEAR_SLOTS[0].to_string()
    };
    if let Some(d) = doc.get() {
        let set = active_set(&d);
        if let Some(sg) = d.gears.iter().find(|g| g.id == id) {
            let pairs: Vec<AffixPair> = sg
                .affixes
                .iter()
                .take(sg.affix_count)
                .map(|r| AffixPair {
                    uid: r.id.clone(),
                    affix: r.affix.clone(),
                    value: r.value.clone(),
                })
                .collect();
            return GearItem {
                found: true,
                id: sg.id.clone(),
                name: sg.name.clone(),
                slot: sg.slot.clone(),
                equipped: set.worn.contains(&sg.id),
                affix_count: sg.affix_count as f64,
                pairs,
            };
        }
    }
    GearItem {
        found: false,
        id: String::new(),
        name: String::new(),
        slot,
        equipped: false,
        affix_count: MAX_AFFIXES as f64,
        pairs: Vec::new(),
    }
}

pub fn gear_preview(
    doc: &State<Option<WwmDocument>>,
    slot: &str,
    affixes: Vec<String>,
    values: Vec<String>,
    count_text: &str,
    editing_id: &str,
) -> GearPreview {
    let d = doc_or_empty(doc);
    let set = active_set(&d);
    let view = set_view(&d, set);
    let cnt = count_text
        .parse::<f64>()
        .unwrap_or(5.0)
        .clamp(1.0, MAX_AFFIXES as f64) as usize;
    let rolled: Vec<RolledAffix> = affixes
        .iter()
        .zip(values.iter())
        .take(cnt)
        .filter(|(a, _)| is_affix(a))
        .map(|(a, v)| RolledAffix {
            id: new_id(),
            affix: a.clone(),
            value: v.trim().to_string(),
        })
        .collect();
    let worn_here: Vec<Gear> = view
        .gears
        .iter()
        .filter(|g| g.equipped && g.slot == slot && g.id != editing_id)
        .cloned()
        .collect();
    let initial_equipped = if !editing_id.is_empty() {
        set.worn.contains(&editing_id.to_string())
    } else {
        false
    };
    let will_be_worn = initial_equipped || worn_here.is_empty();
    let replacing: Vec<Gear> = if initial_equipped {
        view.gears
            .iter()
            .filter(|g| g.equipped && g.slot == slot)
            .cloned()
            .collect()
    } else {
        worn_here.clone()
    };
    let change = wear_change(&view, &rolled, &replacing);
    let label = if will_be_worn {
        if editing_id.is_empty() {
            "With this gear"
        } else {
            "After saving"
        }
    } else {
        "Swapping worn gear"
    };
    GearPreview {
        dps_text: format!("DPS {}", format_dps(change.after.dps)),
        change_text: format_change(change.percent, 2),
        label: label.to_string(),
        after_grad_text: format!("Completion {:.1}%", change.after.graduation_rate),
    }
}

pub fn switch_gear_set(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    set_id: &str,
) -> SaveReply {
    if let Some(mut d) = doc.get() {
        if d.sets.iter().any(|s| s.id == set_id) {
            d.active_set_id = set_id.to_string();
            doc.set(Some(d));
            touch(rev, dirty);
        }
    }
    SaveReply {
        ok: true,
        message: String::new(),
    }
}

pub fn new_gear_set(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
) -> SaveReply {
    let mut d = doc_or_empty(doc);
    let base = next_set_name(&d, None);
    let mut set = empty_gear_set(&base, Some(active_set(&d).dps.level));
    set.dps.build = active_set(&d).dps.build.clone();
    d.active_set_id = set.id.clone();
    d.sets.push(set);
    doc.set(Some(d));
    touch(rev, dirty);
    SaveReply {
        ok: true,
        message: format!("Created {base} (unsaved to cloud)"),
    }
}

pub fn delete_gear_set(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    set_id: &str,
) -> SaveReply {
    if let Some(mut d) = doc.get() {
        if d.sets.len() <= 1 {
            return SaveReply {
                ok: false,
                message: "Keep at least one gear set.".into(),
            };
        }
        d.sets.retain(|s| s.id != set_id);
        active_set_mut(&mut d);
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: "Set deleted (reload before saving to restore)".into(),
    }
}

pub fn rename_gear_set(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    name: &str,
) -> SaveReply {
    if name.trim().is_empty() {
        return SaveReply {
            ok: false,
            message: "Name cannot be empty".into(),
        };
    }
    if let Some(mut d) = doc.get() {
        active_set_mut(&mut d).name = name.trim().to_string();
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: "Renamed (unsaved to cloud)".into(),
    }
}

pub fn set_gear_build(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    build_id: &str,
) -> SaveReply {
    if BUILDS.iter().all(|b| b.id != build_id) {
        return SaveReply {
            ok: false,
            message: "Unknown build".into(),
        };
    }
    if let Some(mut d) = doc.get() {
        active_set_mut(&mut d).dps.build = build_id.to_string();
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: String::new(),
    }
}

pub fn set_gear_level(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    level_text: &str,
) -> SaveReply {
    let Ok(level) = level_text.trim().parse::<f64>() else {
        return SaveReply {
            ok: false,
            message: "Invalid level".into(),
        };
    };
    let lv = level.round() as i64;
    if !LEVELS.contains(&lv) {
        return SaveReply {
            ok: false,
            message: String::new(),
        };
    }
    if let Some(mut d) = doc.get() {
        for s in d.sets.iter_mut() {
            s.dps.level = lv;
        }
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: String::new(),
    }
}

pub fn toggle_gear_worn(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    gear_id: &str,
) -> SaveReply {
    if let Some(mut d) = doc.get() {
        let mut view = set_view(&d, active_set(&d));
        if let Some(g) = view.gears.iter_mut().find(|g| g.id == gear_id) {
            g.equipped = !g.equipped;
        }
        enforce_single_equipped(&mut view.gears, Some(gear_id));
        let worn_ids: Vec<String> = view
            .gears
            .iter()
            .filter(|g| g.equipped)
            .map(|g| g.id.clone())
            .collect();
        active_set_mut(&mut d).worn = worn_ids;
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: String::new(),
    }
}

pub fn set_gear_worn(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    gear_id: &str,
    worn: bool,
) -> SaveReply {
    if let Some(mut d) = doc.get() {
        let mut view = set_view(&d, active_set(&d));
        if let Some(g) = view.gears.iter_mut().find(|g| g.id == gear_id) {
            g.equipped = worn;
        }
        enforce_single_equipped(&mut view.gears, Some(gear_id));
        let worn_ids: Vec<String> = view
            .gears
            .iter()
            .filter(|g| g.equipped)
            .map(|g| g.id.clone())
            .collect();
        active_set_mut(&mut d).worn = worn_ids;
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: String::new(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn save_gear_item(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    id: &str,
    name: &str,
    slot: &str,
    affix_count_text: &str,
    affixes: Vec<String>,
    values: Vec<String>,
    equip: bool,
) -> SaveReply {
    if !is_gear_slot(slot) {
        return SaveReply {
            ok: false,
            message: "Select a slot.".into(),
        };
    }
    let mut d = doc_or_empty(doc);
    let cnt = affix_count_text
        .parse::<f64>()
        .unwrap_or(5.0)
        .round()
        .clamp(1.0, MAX_AFFIXES as f64) as usize;
    let rolled: Vec<RolledAffix> = affixes
        .iter()
        .zip(values.iter())
        .take(cnt)
        .filter(|(a, _)| is_affix(a))
        .map(|(a, v)| RolledAffix {
            id: new_id(),
            affix: a.clone(),
            value: v.trim().to_string(),
        })
        .collect();
    let fallback = {
        let others = d
            .gears
            .iter()
            .filter(|g| g.slot == slot && g.id != id)
            .count();
        format!("{slot} {}", others + 1)
    };
    let final_name = if name.trim().is_empty() {
        fallback
    } else {
        name.trim().to_string()
    };
    let gear_id = if id.is_empty() {
        new_id()
    } else {
        id.to_string()
    };
    let stored = StoredGear {
        id: gear_id.clone(),
        name: final_name,
        slot: slot.to_string(),
        affix_count: cnt,
        affixes: rolled,
    };
    if let Some(pos) = d.gears.iter().position(|g| g.id == gear_id) {
        d.gears[pos] = stored;
    } else {
        d.gears.push(stored);
    }
    if equip {
        let remove_ids: Vec<String> = d
            .gears
            .iter()
            .filter(|g| g.slot == slot && g.id != gear_id)
            .map(|g| g.id.clone())
            .collect();
        let set = active_set_mut(&mut d);
        set.worn.retain(|w| !remove_ids.contains(w));
        if !set.worn.contains(&gear_id) {
            set.worn.push(gear_id);
        }
    } else {
        active_set_mut(&mut d).worn.retain(|w| w != &gear_id);
    }
    doc.set(Some(d));
    touch(rev, dirty);
    SaveReply {
        ok: true,
        message: "Gear updated (press Save to sync)".into(),
    }
}

pub fn delete_gears(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    ids: Vec<String>,
) -> SaveReply {
    if ids.is_empty() {
        return SaveReply {
            ok: false,
            message: "Select gear first".into(),
        };
    }
    if let Some(mut d) = doc.get() {
        d.gears.retain(|g| !ids.contains(&g.id));
        for s in d.sets.iter_mut() {
            s.worn.retain(|w| !ids.contains(w));
        }
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: format!("Deleted {} piece(s) (unsaved to cloud)", ids.len()),
    }
}

pub fn target_add_affix(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    slot: &str,
    affix: &str,
) -> SaveReply {
    if !is_gear_slot(slot) || !is_affix(affix) {
        return SaveReply {
            ok: false,
            message: "Select a valid slot and affix.".into(),
        };
    }
    if let Some(mut d) = doc.get() {
        let target = &mut active_set_mut(&mut d).target;
        let list = target.entry(slot.to_string()).or_default();
        if list.len() >= 12 {
            return SaveReply {
                ok: false,
                message: "Target affixes for this slot are full.".into(),
            };
        }
        list.push(affix.to_string());
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: String::new(),
    }
}

pub fn target_remove_at(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    slot: &str,
    index_text: &str,
) -> SaveReply {
    let idx = index_text.parse::<usize>().unwrap_or(usize::MAX);
    if let Some(mut d) = doc.get() {
        if let Some(list) = active_set_mut(&mut d).target.get_mut(slot) {
            if idx < list.len() {
                list.remove(idx);
            }
        }
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: String::new(),
    }
}

pub fn target_affix_list(doc: &State<Option<WwmDocument>>, slot: &str) -> Vec<ChoiceOption> {
    let Some(d) = doc.get() else {
        return Vec::new();
    };
    active_set(&d)
        .target
        .get(slot)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(i, aff)| ChoiceOption {
            value: i.to_string(),
            label: aff,
        })
        .collect()
}

pub fn set_panel_field(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    path: &str,
    value_text: &str,
    percent: bool,
) -> SaveReply {
    let Ok(mut v) = value_text.trim().parse::<f64>() else {
        return SaveReply {
            ok: false,
            message: "Enter a number".into(),
        };
    };
    if !v.is_finite() {
        return SaveReply {
            ok: false,
            message: "Enter a valid number".into(),
        };
    }
    if percent {
        v /= 100.0;
    }
    if let Some(mut d) = doc.get() {
        let build = active_set(&d).dps.build.clone();
        active_set_mut(&mut d)
            .dps
            .panels
            .entry(build)
            .or_default()
            .insert(path.to_string(), v);
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: String::new(),
    }
}

pub fn reset_panels(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
) -> SaveReply {
    if let Some(mut d) = doc.get() {
        let build = active_set(&d).dps.build.clone();
        active_set_mut(&mut d).dps.panels.remove(&build);
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: "Panel reset to build defaults".into(),
    }
}

pub fn slot_options() -> Vec<ChoiceOption> {
    let mut out = vec![ChoiceOption {
        value: String::new(),
        label: "All slots".into(),
    }];
    out.extend(GEAR_SLOTS.iter().map(|s| ChoiceOption {
        value: s.to_string(),
        label: s.to_string(),
    }));
    out
}

pub fn slot_only_options() -> Vec<ChoiceOption> {
    GEAR_SLOTS
        .iter()
        .map(|s| ChoiceOption {
            value: s.to_string(),
            label: s.to_string(),
        })
        .collect()
}

pub fn build_options() -> Vec<ChoiceOption> {
    BUILDS
        .iter()
        .map(|b| ChoiceOption {
            value: b.id.to_string(),
            label: b.name.to_string(),
        })
        .collect()
}

pub fn level_options() -> Vec<ChoiceOption> {
    LEVELS
        .iter()
        .map(|l| ChoiceOption {
            value: l.to_string(),
            label: l.to_string(),
        })
        .collect()
}

pub fn affix_options() -> Vec<ChoiceOption> {
    all_affixes()
        .into_iter()
        .map(|a| ChoiceOption {
            value: a.to_string(),
            label: a.to_string(),
        })
        .collect()
}

pub fn affix_group_count() -> usize {
    AFFIX_GROUPS.len()
}

pub fn set_gears_worn_many(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    ids: Vec<String>,
    worn: bool,
) -> SaveReply {
    if ids.is_empty() {
        return SaveReply {
            ok: false,
            message: "Select gear first".into(),
        };
    }
    if let Some(mut d) = doc.get() {
        let mut view = set_view(&d, active_set(&d));
        for g in view.gears.iter_mut() {
            if ids.contains(&g.id) {
                g.equipped = worn;
            }
        }
        let winners: Vec<String> = view
            .gears
            .iter()
            .filter(|g| g.equipped && ids.contains(&g.id))
            .map(|g| g.id.clone())
            .collect();
        for wid in winners {
            enforce_single_equipped(&mut view.gears, Some(&wid));
        }
        let worn_ids: Vec<String> = view
            .gears
            .iter()
            .filter(|g| g.equipped)
            .map(|g| g.id.clone())
            .collect();
        active_set_mut(&mut d).worn = worn_ids;
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: String::new(),
    }
}

pub fn target_from_worn(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
) -> SaveReply {
    if let Some(mut d) = doc.get() {
        let view = set_view(&d, active_set(&d));
        let mut target = active_set(&d).target.clone();
        for slot in GEAR_SLOTS {
            if let Some(w) = view.gears.iter().find(|g| g.slot == slot && g.equipped) {
                let list: Vec<String> = w.affixes.iter().map(|r| r.affix.clone()).collect();
                if !list.is_empty() {
                    target.insert(slot.to_string(), list);
                }
            }
        }
        active_set_mut(&mut d).target = target;
        doc.set(Some(d));
        touch(rev, dirty);
    }
    SaveReply {
        ok: true,
        message: "Target set from worn gear (unsaved to cloud)".into(),
    }
}

pub fn duplicate_gear_set(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
) -> SaveReply {
    if let Some(mut d) = doc.get() {
        let active = active_set(&d).clone();
        let name = next_set_name(&d, Some(&active.name));
        let mut copy = active.clone();
        copy.id = new_id();
        copy.name = name.clone();
        if let Some(pos) = d.sets.iter().position(|s| s.id == d.active_set_id) {
            d.sets.insert(pos + 1, copy.clone());
        } else {
            d.sets.push(copy.clone());
        }
        d.active_set_id = copy.id.clone();
        doc.set(Some(d));
        touch(rev, dirty);
        return SaveReply {
            ok: true,
            message: format!("Duplicated as {name} (unsaved to cloud)"),
        };
    }
    SaveReply {
        ok: false,
        message: String::new(),
    }
}

pub fn move_gear_set(
    doc: &State<Option<WwmDocument>>,
    rev: &State<f64>,
    dirty: &State<bool>,
    delta: f64,
) -> SaveReply {
    if let Some(mut d) = doc.get() {
        let len = d.sets.len();
        if let Some(idx) = d.sets.iter().position(|s| s.id == d.active_set_id) {
            let next =
                (idx as i64 + delta.round() as i64).clamp(0, len.saturating_sub(1) as i64) as usize;
            if next != idx {
                d.sets.swap(idx, next);
                doc.set(Some(d));
                touch(rev, dirty);
            }
        }
    }
    SaveReply {
        ok: true,
        message: String::new(),
    }
}
