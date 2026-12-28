//! Gear tracker document model — exact port of `types.ts` (version 5 plus
//! migrations from earlier document shapes).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::model::{default_dps_settings, normalize_dps_settings, DpsSettings};

pub const AFFIX_GROUPS: &[(&str, &[&str])] = &[
    ("五维", &["劲", "敏", "势", "体", "御"]),
    (
        "基础",
        &["最大外功攻击", "最小外功攻击", "气血最大值", "外功防御"],
    ),
    ("三率", &["精准率", "会心率", "会意率"]),
    (
        "属攻",
        &[
            "最大鸣金攻击",
            "最小鸣金攻击",
            "最大裂石攻击",
            "最小裂石攻击",
            "最大牵丝攻击",
            "最小牵丝攻击",
            "最大破竹攻击",
            "最小破竹攻击",
            "最大无相攻击",
            "最小无相攻击",
        ],
    ),
    (
        "神力",
        &[
            "武学增效",
            "全武学增效",
            "首领增伤",
            "单体奇术增伤",
            "群体奇术增伤",
            "玩家单位增伤",
        ],
    ),
];

pub const MAX_AFFIXES: usize = 5;
pub const GEAR_SLOTS: [&str; 8] = [
    "主武器",
    "副武器",
    "环",
    "佩",
    "头盔",
    "胸甲",
    "胫甲",
    "腕甲",
];

pub fn all_affixes() -> Vec<&'static str> {
    AFFIX_GROUPS
        .iter()
        .flat_map(|(_, list)| list.iter().copied())
        .collect()
}

pub fn is_affix(s: &str) -> bool {
    AFFIX_GROUPS.iter().any(|(_, list)| list.contains(&s))
}

pub fn is_gear_slot(s: &str) -> bool {
    GEAR_SLOTS.contains(&s)
}

pub fn slot_index(slot: &str) -> usize {
    GEAR_SLOTS.iter().position(|s| *s == slot).unwrap_or(0)
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn default_set_name(index: usize) -> String {
    format!("配装 {}", index + 1)
}

pub type TargetSet = BTreeMap<String, Vec<String>>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RolledAffix {
    pub id: String,
    pub affix: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gear {
    pub id: String,
    pub name: String,
    pub slot: String,
    pub equipped: bool,
    pub affix_count: usize,
    pub affixes: Vec<RolledAffix>,
}

impl Gear {
    pub fn to_stored(&self) -> StoredGear {
        StoredGear {
            id: self.id.clone(),
            name: self.name.clone(),
            slot: self.slot.clone(),
            affix_count: self.affix_count,
            affixes: self.affixes.clone(),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "slot": self.slot,
            "equipped": self.equipped,
            "affixCount": self.affix_count,
            "affixes": self.affixes,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredGear {
    pub id: String,
    pub name: String,
    pub slot: String,
    #[serde(rename = "affixCount")]
    pub affix_count: usize,
    pub affixes: Vec<RolledAffix>,
}

impl StoredGear {
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GearSet {
    pub id: String,
    pub name: String,
    pub target: TargetSet,
    pub worn: Vec<String>,
    pub dps: DpsSettings,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WwmDocument {
    pub active_set_id: String,
    pub sets: Vec<GearSet>,
    pub gears: Vec<StoredGear>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WwmGearTrackerData {
    pub target: TargetSet,
    pub gears: Vec<Gear>,
    pub dps: DpsSettings,
}

pub fn empty_gear_set(name: &str, level: Option<i64>) -> GearSet {
    let mut dps = default_dps_settings();
    if let Some(l) = level {
        dps.level = l;
    }
    GearSet {
        id: new_id(),
        name: name.to_string(),
        target: TargetSet::new(),
        worn: Vec::new(),
        dps,
    }
}

pub fn empty_document() -> WwmDocument {
    let set = empty_gear_set(&default_set_name(0), None);
    WwmDocument {
        active_set_id: set.id.clone(),
        sets: vec![set],
        gears: Vec::new(),
    }
}

fn normalize_name(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_string()
}

fn normalize_id(v: &Value) -> String {
    match v.as_str() {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => new_id(),
    }
}

pub fn enforce_single_equipped(gears: &mut [Gear], winner_id: Option<&str>) {
    let mut taken: BTreeSet<usize> = BTreeSet::new();
    let winner_idx = winner_id.and_then(|wid| gears.iter().position(|g| g.id == wid));
    if let Some(wi) = winner_idx {
        if gears[wi].equipped {
            taken.insert(slot_index(&gears[wi].slot));
        }
    }
    for (i, g) in gears.iter_mut().enumerate() {
        if !g.equipped || Some(i) == winner_idx {
            continue;
        }
        let si = slot_index(&g.slot);
        if taken.contains(&si) {
            g.equipped = false;
        } else {
            taken.insert(si);
        }
    }
}

fn normalize_target(raw: &Value) -> TargetSet {
    let mut out = TargetSet::new();
    if let Some(obj) = raw.as_object() {
        for (slot, val) in obj {
            if !is_gear_slot(slot) {
                continue;
            }
            let Some(arr) = val.as_array() else { continue };
            let valid: Vec<String> = arr
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| is_affix(s))
                .take(MAX_AFFIXES)
                .map(str::to_string)
                .collect();
            if !valid.is_empty() {
                out.insert(slot.clone(), valid);
            }
        }
    }
    out
}

fn normalize_gears(
    raw: &Value,
    legacy_names: &BTreeMap<String, String>,
) -> (Vec<Gear>, Vec<usize>) {
    let mut gears: Vec<Gear> = Vec::new();
    let mut unknown: Vec<usize> = Vec::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    if let Some(arr) = raw.as_array() {
        for entry in arr {
            if !entry.is_object() {
                continue;
            }
            let mut affixes = Vec::new();
            if let Some(list) = entry.get("affixes").and_then(Value::as_array) {
                for rolled in list {
                    if !rolled.is_object() {
                        continue;
                    }
                    let affix_name = rolled
                        .get("affix")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| {
                            rolled
                                .get("definitionId")
                                .and_then(Value::as_str)
                                .and_then(|d| legacy_names.get(d))
                                .cloned()
                        });
                    let Some(affix_name) = affix_name else {
                        continue;
                    };
                    if !is_affix(&affix_name) {
                        continue;
                    }
                    affixes.push(RolledAffix {
                        id: normalize_id(&rolled["id"]),
                        affix: affix_name,
                        value: normalize_name(&rolled["value"]),
                    });
                }
            }
            let raw_count = entry
                .get("affixCount")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite());
            let affix_count = raw_count
                .map(|n| (n.round() as i64).clamp(1, MAX_AFFIXES as i64) as usize)
                .unwrap_or(MAX_AFFIXES);
            let mut id = normalize_id(&entry["id"]);
            if seen_ids.contains(&id) {
                id = new_id();
            }
            seen_ids.insert(id.clone());
            let equipped = entry
                .get("equipped")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let slot = entry
                .get("slot")
                .and_then(Value::as_str)
                .filter(|s| is_gear_slot(s))
                .unwrap_or(GEAR_SLOTS[0])
                .to_string();
            if entry.get("equipped").and_then(Value::as_bool).is_none() {
                unknown.push(gears.len());
            }
            gears.push(Gear {
                id,
                name: normalize_name(&entry["name"]),
                slot,
                equipped,
                affix_count,
                affixes: affixes.into_iter().take(affix_count).collect(),
            });
        }
    }
    (gears, unknown)
}

fn valid_worn(gears: &[StoredGear], ids: &[String]) -> Vec<String> {
    let mut taken: BTreeSet<usize> = BTreeSet::new();
    let mut out = Vec::new();
    for id in ids {
        let Some(g) = gears.iter().find(|g| &g.id == id) else {
            continue;
        };
        let si = slot_index(&g.slot);
        if taken.contains(&si) {
            continue;
        }
        taken.insert(si);
        out.push(id.clone());
    }
    out
}

pub fn normalize_document(raw: &Value) -> WwmDocument {
    if !raw.is_object() {
        return empty_document();
    }
    if raw.get("sets").and_then(Value::as_array).is_none() {
        let mut legacy_names = BTreeMap::new();
        if let Some(pool) = raw.get("affixPool").and_then(Value::as_array) {
            for e in pool {
                if let Some(id) = e.get("id").and_then(Value::as_str) {
                    legacy_names.insert(id.to_string(), normalize_name(&e["name"]));
                }
            }
        }
        let (mut gears, unknown) = normalize_gears(&raw["gears"], &legacy_names);
        enforce_single_equipped(&mut gears, None);
        for idx in unknown {
            if !gears
                .iter()
                .any(|g| g.equipped && g.slot == gears[idx].slot)
            {
                gears[idx].equipped = true;
            }
        }
        let target = normalize_target(&raw["target"]);
        let worn: Vec<String> = gears
            .iter()
            .filter(|g| g.equipped)
            .map(|g| g.id.clone())
            .collect();
        let dps = normalize_dps_settings(&raw["dps"]);
        let set = GearSet {
            id: "default".into(),
            name: default_set_name(0),
            target,
            worn,
            dps,
        };
        return WwmDocument {
            active_set_id: set.id.clone(),
            sets: vec![set],
            gears: gears.iter().map(Gear::to_stored).collect(),
        };
    }

    let (gears_vec, _) = normalize_gears(&raw["gears"], &BTreeMap::new());
    let gears: Vec<StoredGear> = gears_vec.iter().map(Gear::to_stored).collect();
    let mut sets: Vec<GearSet> = Vec::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    for entry in raw
        .get("sets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if !entry.is_object() {
            continue;
        }
        let mut id = normalize_id(&entry["id"]);
        if seen_ids.contains(&id) {
            id = new_id();
        }
        seen_ids.insert(id.clone());
        let raw_name = normalize_name(&entry["name"]);
        let name = if raw_name.is_empty() {
            default_set_name(sets.len())
        } else {
            raw_name
        };
        let target = normalize_target(&entry["target"]);
        let worn_ids: Vec<String> = entry
            .get("worn")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let worn = valid_worn(&gears, &worn_ids);
        let dps = normalize_dps_settings(&entry["dps"]);
        sets.push(GearSet {
            id,
            name,
            target,
            worn,
            dps,
        });
    }
    if sets.is_empty() {
        sets.push(empty_gear_set(&default_set_name(0), None));
    }
    let active_set_id = sets
        .iter()
        .find(|s| s.id.as_str() == raw.get("activeSetId").and_then(Value::as_str).unwrap_or(""))
        .map(|s| s.id.clone())
        .unwrap_or_else(|| sets[0].id.clone());
    WwmDocument {
        active_set_id,
        sets,
        gears,
    }
}

pub fn active_set(doc: &WwmDocument) -> &GearSet {
    doc.sets
        .iter()
        .find(|s| s.id == doc.active_set_id)
        .unwrap_or(&doc.sets[0])
}

pub fn active_set_mut(doc: &mut WwmDocument) -> &mut GearSet {
    if !doc.sets.iter().any(|s| s.id == doc.active_set_id) {
        doc.active_set_id = doc.sets[0].id.clone();
    }
    let id = doc.active_set_id.clone();
    doc.sets.iter_mut().find(|s| s.id == id).unwrap()
}

pub fn set_view(doc: &WwmDocument, set: &GearSet) -> WwmGearTrackerData {
    WwmGearTrackerData {
        target: set.target.clone(),
        gears: doc
            .gears
            .iter()
            .map(|g| Gear {
                id: g.id.clone(),
                name: g.name.clone(),
                slot: g.slot.clone(),
                equipped: set.worn.contains(&g.id),
                affix_count: g.affix_count,
                affixes: g.affixes.clone(),
            })
            .collect(),
        dps: set.dps.clone(),
    }
}

pub fn apply_set_view(doc: &WwmDocument, set_id: &str, view: &WwmGearTrackerData) -> WwmDocument {
    let gears: Vec<StoredGear> = view.gears.iter().map(Gear::to_stored).collect();
    let worn_here: Vec<String> = view
        .gears
        .iter()
        .filter(|g| g.equipped)
        .map(|g| g.id.clone())
        .collect();
    let sets = doc
        .sets
        .iter()
        .map(|set| {
            if set.id == set_id {
                GearSet {
                    id: set.id.clone(),
                    name: set.name.clone(),
                    target: view.target.clone(),
                    worn: valid_worn(&gears, &worn_here),
                    dps: view.dps.clone(),
                }
            } else {
                let mut dps = set.dps.clone();
                dps.level = view.dps.level;
                GearSet {
                    id: set.id.clone(),
                    name: set.name.clone(),
                    target: set.target.clone(),
                    worn: valid_worn(&gears, &set.worn),
                    dps,
                }
            }
        })
        .collect();
    WwmDocument {
        active_set_id: doc.active_set_id.clone(),
        sets,
        gears,
    }
}

pub fn document_to_json(doc: &WwmDocument) -> Value {
    let sets: Vec<Value> = doc
        .sets
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "target": s.target,
                "worn": s.worn,
                "dps": serde_dps(&s.dps),
            })
        })
        .collect();
    let gears: Vec<Value> = doc.gears.iter().map(StoredGear::to_json).collect();
    json!({
        "version": 5,
        "activeSetId": doc.active_set_id,
        "sets": sets,
        "gears": gears,
    })
}

fn serde_dps(dps: &DpsSettings) -> Value {
    dps.to_json()
}

pub fn sorted_by_slot(mut gears: Vec<Gear>) -> Vec<Gear> {
    gears.sort_by_key(|g| slot_index(&g.slot));
    gears
}

pub fn equipped_gears(data: &WwmGearTrackerData) -> Vec<Gear> {
    sorted_by_slot(data.gears.iter().filter(|g| g.equipped).cloned().collect())
}

pub fn count_affixes<'a>(affixes: impl Iterator<Item = &'a str>) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for a in affixes {
        *out.entry(a.to_string()).or_insert(0) += 1;
    }
    out
}

pub fn affix_usage(gears: &[Gear]) -> BTreeMap<String, usize> {
    count_affixes(
        gears
            .iter()
            .flat_map(|g| g.affixes.iter().map(|a| a.affix.as_str())),
    )
}

pub fn target_usage(target: &TargetSet) -> BTreeMap<String, usize> {
    count_affixes(
        target
            .values()
            .flat_map(|list| list.iter().map(String::as_str)),
    )
}

pub fn slot_target_usage(target: &TargetSet, slot: &str) -> BTreeMap<String, usize> {
    count_affixes(target.get(slot).into_iter().flatten().map(String::as_str))
}

#[derive(Debug, Clone)]
pub struct SlotComparison {
    pub slot: String,
    pub worn: Option<Gear>,
    pub target: Vec<String>,
    pub matched: Vec<String>,
    pub missing: Vec<String>,
    pub extra: Vec<String>,
}

pub fn compare_slot(slot: &str, worn: Option<Gear>, target: &[String]) -> SlotComparison {
    let mut unmatched = count_affixes(target.iter().map(String::as_str));
    let mut matched = Vec::new();
    let mut extra = Vec::new();
    if let Some(w) = &worn {
        for rolled in &w.affixes {
            let left = unmatched.get(&rolled.affix).copied().unwrap_or(0);
            if left > 0 {
                unmatched.insert(rolled.affix.clone(), left - 1);
                matched.push(rolled.affix.clone());
            } else {
                extra.push(rolled.affix.clone());
            }
        }
    }
    let mut missing = Vec::new();
    for aff in target {
        let left = unmatched.get(aff).copied().unwrap_or(0);
        if left == 0 {
            continue;
        }
        unmatched.insert(aff.clone(), left - 1);
        missing.push(aff.clone());
    }
    SlotComparison {
        slot: slot.to_string(),
        worn,
        target: target.to_vec(),
        matched,
        missing,
        extra,
    }
}

pub fn worn_by_slot(data: &WwmGearTrackerData) -> BTreeMap<String, Gear> {
    equipped_gears(data)
        .into_iter()
        .map(|g| (g.slot.clone(), g))
        .collect()
}

pub fn compare_to_target(data: &WwmGearTrackerData) -> Vec<SlotComparison> {
    let worn = worn_by_slot(data);
    GEAR_SLOTS
        .iter()
        .map(|slot| {
            let target = data.target.get(*slot).cloned().unwrap_or_default();
            compare_slot(slot, worn.get(*slot).cloned(), &target)
        })
        .collect()
}

pub fn matched_affix_ids(gear: &Gear, target: &TargetSet) -> BTreeSet<String> {
    let mut left = target_usage(target);
    let mut out = BTreeSet::new();
    for rolled in &gear.affixes {
        let n = left.get(&rolled.affix).copied().unwrap_or(0);
        if n == 0 {
            continue;
        }
        left.insert(rolled.affix.clone(), n - 1);
        out.insert(rolled.id.clone());
    }
    out
}

#[derive(Debug, Clone)]
pub struct AffixFill {
    pub affix: String,
    pub needed: usize,
    pub rolled: usize,
    pub counted: usize,
}

pub fn affix_fills(data: &WwmGearTrackerData) -> Vec<AffixFill> {
    let needed_by = target_usage(&data.target);
    let rolled_by = affix_usage(&equipped_gears(data));
    all_affixes()
        .into_iter()
        .filter(|a| needed_by.contains_key(*a))
        .map(|affix| {
            let needed = needed_by.get(affix).copied().unwrap_or(0);
            let rolled = rolled_by.get(affix).copied().unwrap_or(0);
            AffixFill {
                affix: affix.to_string(),
                needed,
                rolled,
                counted: rolled.min(needed),
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
pub struct SetStats {
    pub pieces: usize,
    pub required: usize,
    pub filled: usize,
    pub graduated: bool,
    pub remaining: usize,
}

pub fn set_stats(data: &WwmGearTrackerData) -> SetStats {
    let fills = affix_fills(data);
    let required: usize = fills.iter().map(|f| f.needed).sum();
    let filled: usize = fills.iter().map(|f| f.counted).sum();
    SetStats {
        pieces: equipped_gears(data).len(),
        required,
        filled,
        graduated: required > 0 && filled >= required,
        remaining: required.saturating_sub(filled),
    }
}

pub fn format_rate(numerator: usize, denominator: usize) -> String {
    if denominator == 0 {
        return "—".to_string();
    }
    let pct = ((numerator as f64 / denominator as f64).min(1.0)) * 100.0;
    let rounded = (pct * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{}%", rounded as i64)
    } else {
        format!("{rounded:.1}%")
    }
}

pub fn next_set_name(doc: &WwmDocument, base: Option<&str>) -> String {
    let taken: BTreeSet<&str> = doc.sets.iter().map(|s| s.name.as_str()).collect();
    if let Some(base) = base {
        let mut n = 1usize;
        loop {
            let name = if n == 1 {
                format!("{base} 副本")
            } else {
                format!("{base} 副本 {n}")
            };
            if !taken.contains(name.as_str()) {
                return name;
            }
            n += 1;
        }
    }
    let mut i = 0usize;
    loop {
        let name = default_set_name(i);
        if !taken.contains(name.as_str()) {
            return name;
        }
        i += 1;
    }
}
