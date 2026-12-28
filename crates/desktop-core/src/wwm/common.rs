//! Shared plumbing for the 8 build formulas (`common.ts` plus JS value helpers).

use std::sync::LazyLock;

use serde_json::{json, Value};

pub static SHARED_DATA: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("data/shared.json")).unwrap());

pub static BUILD_DATA: LazyLock<std::collections::BTreeMap<&'static str, Value>> =
    LazyLock::new(|| {
        [
            (
                "bellstrike-umbra",
                include_str!("data/bellstrike-umbra.json"),
            ),
            (
                "bellstrike-splendor",
                include_str!("data/bellstrike-splendor.json"),
            ),
            ("silkbind-jade", include_str!("data/silkbind-jade.json")),
            ("bamboocut-dust", include_str!("data/bamboocut-dust.json")),
            ("bamboocut-kite", include_str!("data/bamboocut-kite.json")),
            ("bamboocut-wind", include_str!("data/bamboocut-wind.json")),
            (
                "stonesplit-might",
                include_str!("data/stonesplit-might.json"),
            ),
            (
                "stonesplit-scale",
                include_str!("data/stonesplit-scale.json"),
            ),
        ]
        .into_iter()
        .map(|(id, s)| (id, serde_json::from_str(s).unwrap()))
        .collect()
    });

pub const DEFAULT_TARGET: &str = "100定极分更";
pub const ELEMENTS: [&str; 4] = ["鸣金", "裂石", "牵丝", "破竹"];

pub fn get_path<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = v;
    for part in path.split('.') {
        cur = cur.get(part)?;
    }
    Some(cur)
}

pub fn n(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

/// JS `v || default` for numeric fields (0 or NaN or missing -> default).
pub fn or_num(v: &Value, key: &str, default: f64) -> f64 {
    match v.get(key).and_then(Value::as_f64) {
        Some(x) if x != 0.0 && !x.is_nan() => x,
        _ => default,
    }
}

pub fn pnum(v: &Value, path: &str) -> f64 {
    get_path(v, path).and_then(Value::as_f64).unwrap_or(0.0)
}

pub fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn ps<'a>(v: &'a Value, path: &str) -> &'a str {
    get_path(v, path).and_then(Value::as_str).unwrap_or("")
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

pub fn truthy_key(v: &Value, key: &str) -> bool {
    v.get(key).map(truthy).unwrap_or(false)
}

pub fn is_one(v: &Value) -> bool {
    match v {
        Value::Number(n) => n.as_f64() == Some(1.0),
        Value::String(s) => s == "1",
        _ => false,
    }
}

pub fn is_num(v: &Value, key: &str, target: f64) -> bool {
    v.get(key).and_then(Value::as_f64) == Some(target)
}

pub fn is_high(level: &str) -> bool {
    level == "五重" || level == "六重"
}

pub fn set_path(tree: &mut Value, path: &str, value: f64) {
    let keys: Vec<&str> = path.split('.').collect();
    let mut node = tree;
    for k in &keys[..keys.len().saturating_sub(1)] {
        node = &mut node[*k];
    }
    if let Some(last) = keys.last() {
        node[*last] = json!(value);
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub defense: f64,
    pub general_bonus: f64,
    pub judgment_resistance: f64,
}

pub fn target_of(name: &str) -> Target {
    let targets = SHARED_DATA.get("TARGETS");
    let entry = targets
        .and_then(|t| t.get(name))
        .or_else(|| targets.and_then(|t| t.get(DEFAULT_TARGET)));
    match entry {
        Some(e) => Target {
            defense: n(e, "defense"),
            general_bonus: n(e, "generalBonus"),
            judgment_resistance: n(e, "judgmentResistance"),
        },
        None => Target {
            defense: 0.0,
            general_bonus: 0.0,
            judgment_resistance: 1.0,
        },
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Chances {
    pub glance: f64,
    pub crit: f64,
    pub aff: f64,
    pub plain: f64,
}

pub fn chances(crit_chance: f64, aff_chance: f64, precision: f64, never_glances: bool) -> Chances {
    let glance = (1.0 - if never_glances { 1.0 } else { precision }) * (1.0 - aff_chance);
    let crit = if crit_chance + aff_chance <= 1.0 {
        precision * crit_chance
    } else {
        precision * (1.0 - aff_chance)
    };
    Chances {
        glance,
        crit,
        aff: aff_chance,
        plain: (1.0 - glance - crit - aff_chance).max(0.0),
    }
}

pub fn expected_hit(
    p: Chances,
    min: f64,
    avg: f64,
    max: f64,
    scale: f64,
    multipliers: (f64, f64, f64),
) -> f64 {
    let (m_glance, m_crit, m_aff) = multipliers;
    min * scale * m_glance * p.glance
        + avg * scale * m_crit * p.crit
        + max * scale * m_aff * p.aff
        + avg * scale * p.plain
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ElementStats {
    pub min: f64,
    pub max: f64,
    pub penetration: f64,
    pub damage_bonus: f64,
}

pub fn element_prefix(element: &str) -> Option<&'static str> {
    match element {
        "鸣金" => Some("bellstrike"),
        "裂石" => Some("stonesplit"),
        "牵丝" => Some("qiansi"),
        "破竹" => Some("pozhu"),
        _ => None,
    }
}

pub fn element_of(panel: &Value, element: &str) -> ElementStats {
    let Some(key) = element_prefix(element) else {
        return ElementStats::default();
    };
    ElementStats {
        min: pnum(panel, &format!("{key}AttackMin")),
        max: pnum(panel, &format!("{key}AttackMax")),
        penetration: pnum(panel, &format!("{key}Penetration")),
        damage_bonus: pnum(panel, &format!("{key}DamageBonus")),
    }
}
