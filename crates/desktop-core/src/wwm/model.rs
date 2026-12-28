//! DPS model (`dpsModel.ts`): panel fields, settings normalization, affix
//! pricing deltas, and evaluation against graduation baselines.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use serde_json::{json, Value};

use super::common::{get_path, n, pnum, set_path, target_of, BUILD_DATA, SHARED_DATA};
use super::formulas::compute_build_dps;
use super::types::AFFIX_GROUPS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub baseline_key: &'static str,
    pub main_weapon: &'static str,
    pub raw_rates: bool,
}

pub const BUILDS: [BuildInfo; 8] = [
    BuildInfo {
        id: "bellstrike-umbra",
        name: "鸣金影",
        baseline_key: "mingjinying",
        main_weapon: "sword",
        raw_rates: true,
    },
    BuildInfo {
        id: "bellstrike-splendor",
        name: "鸣金虹",
        baseline_key: "mingjinhong",
        main_weapon: "sword",
        raw_rates: false,
    },
    BuildInfo {
        id: "silkbind-jade",
        name: "牵丝玉",
        baseline_key: "qiansiyu",
        main_weapon: "umbrella",
        raw_rates: false,
    },
    BuildInfo {
        id: "bamboocut-dust",
        name: "破竹尘",
        baseline_key: "pozhuchen",
        main_weapon: "umbrella",
        raw_rates: false,
    },
    BuildInfo {
        id: "bamboocut-kite",
        name: "破竹鸢",
        baseline_key: "pozhuyuan",
        main_weapon: "fist",
        raw_rates: false,
    },
    BuildInfo {
        id: "bamboocut-wind",
        name: "破竹风",
        baseline_key: "pozhufeng",
        main_weapon: "dualBlade",
        raw_rates: false,
    },
    BuildInfo {
        id: "stonesplit-might",
        name: "裂石威",
        baseline_key: "lieshiwei",
        main_weapon: "modao",
        raw_rates: false,
    },
    BuildInfo {
        id: "stonesplit-scale",
        name: "裂石钧",
        baseline_key: "lieshijun",
        main_weapon: "modao",
        raw_rates: false,
    },
];

pub const DEFAULT_BUILD_ID: &str = "stonesplit-scale";
pub const DEFAULT_LEVEL: i64 = 100;

pub fn build_by_id(id: &str) -> BuildInfo {
    BUILDS
        .iter()
        .copied()
        .find(|b| b.id == id)
        .unwrap_or_else(|| build_by_id(DEFAULT_BUILD_ID))
}

pub static LEVELS: LazyLock<Vec<i64>> = LazyLock::new(|| {
    let mut set = BTreeSet::new();
    if let Some(obj) = SHARED_DATA.get("BASELINE_DPS").and_then(Value::as_object) {
        for by_level in obj.values().filter_map(Value::as_object) {
            for k in by_level.keys() {
                if let Ok(n) = k.parse::<i64>() {
                    set.insert(n);
                }
            }
        }
    }
    set.into_iter().collect()
});

#[derive(Debug, Clone, PartialEq)]
pub struct DpsSettings {
    pub build: String,
    pub level: i64,
    pub panels: BTreeMap<String, BTreeMap<String, f64>>,
}

impl DpsSettings {
    pub fn to_json(&self) -> Value {
        json!({ "build": self.build, "level": self.level, "panels": self.panels })
    }
}

pub fn default_dps_settings() -> DpsSettings {
    DpsSettings {
        build: DEFAULT_BUILD_ID.to_string(),
        level: DEFAULT_LEVEL,
        panels: BTreeMap::new(),
    }
}

#[derive(Debug, Clone)]
pub struct PanelField {
    pub path: String,
    pub group: String,
    pub label: String,
    pub percent: bool,
    pub raw_percent: bool,
}

const GROUP_LABELS: &[(&str, &str)] = &[
    ("panelAttributes", "面板"),
    ("weaponBonus", "武学增效"),
    ("skillBonus", "奇术增伤"),
    ("generalBonus", "通用增伤"),
    ("tuningBonus", "定音"),
    ("buffs", "增益"),
    ("rangeBonus", "距离增伤"),
    ("xiaoyinBonus", "箫音增伤"),
    ("", "其他"),
];

pub fn group_label(group: &str) -> String {
    GROUP_LABELS
        .iter()
        .find(|(k, _)| *k == group)
        .map(|(_, v)| (*v).to_string())
        .unwrap_or_else(|| group.to_string())
}

const FIELD_LABELS: &[(&str, &str)] = &[
    ("physicalAttackMin", "最小外功攻击"),
    ("physicalAttackMax", "最大外功攻击"),
    ("physicalPenetration", "外功穿透"),
    ("physicalDamageBonus", "外功增伤"),
    ("wuxiangAttackMin", "最小无相攻击"),
    ("wuxiangAttackMax", "最大无相攻击"),
    ("wuxiangPenetration", "无相穿透"),
    ("precisionRate", "精准率"),
    ("criticalRate", "会心率"),
    ("affinityRate", "会意率"),
    ("directCriticalRate", "直接会心率"),
    ("directAffinityRate", "直接会意率"),
    ("scratchDamageBonus", "擦伤伤害加成"),
    ("critDamageBonus", "会心伤害加成"),
    ("affDamageBonus", "会意伤害加成"),
    ("dotDamageBonus", "持续伤害加成"),
    ("fixedDamageBonus", "固定伤害加成"),
    ("weaponBonus.sword", "剑武学增效"),
    ("weaponBonus.spear", "枪武学增效"),
    ("weaponBonus.qiang", "枪武学增效"),
    ("weaponBonus.umbrella", "伞武学增效"),
    ("weaponBonus.fan", "扇武学增效"),
    ("weaponBonus.ropeDart", "绳镖武学增效"),
    ("weaponBonus.fist", "手甲武学增效"),
    ("weaponBonus.dualBlade", "双刀武学增效"),
    ("weaponBonus.modao", "陌刀武学增效"),
    ("weaponBonus.hengdao", "横刀武学增效"),
    ("weaponBonus.allWeapon", "全武学增效"),
    ("weaponBonus.boss", "首领增伤"),
    ("weaponBonus.na", "无武器技能增伤"),
    ("weaponBonus.umbrellaQDingyin", "伞 Q 定音"),
    ("skillBonus.singleTarget", "单体奇术增伤"),
    ("skillBonus.aoe", "群体奇术增伤"),
    ("generalBonus.general", "通用增伤"),
    ("generalBonus.common", "通用增伤"),
    ("generalBonus.charge", "蓄力增伤"),
    ("generalBonus.dingyin", "定音增伤"),
    ("generalBonus.fistCharge", "手甲蓄力定音"),
    ("tuningBonus.swordQ", "剑 Q 定音"),
    ("tuningBonus.swordWave", "剑气定音"),
    ("tuningBonus.swordR", "剑 R 定音"),
    ("tuningBonus.swordCharge", "剑蓄力定音"),
    ("tuningBonus.bleed", "流血定音"),
    ("tuningBonus.spearQ", "枪 Q 定音"),
    ("tuningBonus.spearR", "枪 R 定音"),
    ("tuningBonus.umbrellaCharge", "伞蓄力定音"),
    ("rangeBonus.closeRange", "近战增伤"),
    ("rangeBonus.longRange", "远程增伤"),
    ("xiaoyinBonus.melee", "近战箫音"),
    ("xiaoyinBonus.ranged", "远程箫音"),
    ("buffs.tieyishuhun", "铁衣束魂"),
    ("fistExpectation", "手甲期望系数"),
    ("jiuqiangLayers", "九枪层数"),
];

fn field_label(path: &str) -> String {
    let key = path.rsplit('.').next().unwrap_or(path);
    if let Some((_, label)) = FIELD_LABELS
        .iter()
        .find(|(k, _)| *k == path)
        .or_else(|| FIELD_LABELS.iter().find(|(k, _)| *k == key))
    {
        return label.to_string();
    }
    for (prefix, name) in [
        ("bellstrike", "鸣金"),
        ("stonesplit", "裂石"),
        ("qiansi", "牵丝"),
        ("pozhu", "破竹"),
    ] {
        if let Some(rest) = key.strip_prefix(prefix) {
            let label = match rest {
                "AttackMin" => format!("最小{name}攻击"),
                "AttackMax" => format!("最大{name}攻击"),
                "Penetration" => format!("{name}穿透"),
                "DamageBonus" => format!("{name}增伤"),
                _ => key.to_string(),
            };
            return label;
        }
    }
    key.to_string()
}

fn compute_fields(info: BuildInfo) -> Vec<PanelField> {
    let preset = &BUILD_DATA[info.id]["PRESET"];
    let mut fields: Vec<(usize, usize, PanelField)> = Vec::new();
    fn walk(
        v: &Value,
        path: Vec<String>,
        raw_rates: bool,
        out: &mut Vec<(usize, usize, PanelField)>,
        seq: &mut usize,
    ) {
        match v {
            Value::Number(nv) => {
                let Some(val) = nv.as_f64() else { return };
                if !val.is_finite() {
                    return;
                }
                let joined = path.join(".");
                let key = path.last().map(String::as_str).unwrap_or("");
                let group = if path.len() > 1 { path[0].as_str() } else { "" };
                let plain = key.ends_with("AttackMin")
                    || key.ends_with("AttackMax")
                    || key.ends_with("Penetration")
                    || joined == "fistExpectation"
                    || joined == "jiuqiangLayers";
                let raw = raw_rates
                    && group == "panelAttributes"
                    && matches!(
                        key,
                        "precisionRate"
                            | "criticalRate"
                            | "affinityRate"
                            | "directCriticalRate"
                            | "directAffinityRate"
                    );
                let group_order = GROUP_LABELS
                    .iter()
                    .position(|(g, _)| *g == group)
                    .unwrap_or(GROUP_LABELS.len());
                let label = field_label(&joined);
                *seq += 1;
                out.push((
                    group_order,
                    *seq,
                    PanelField {
                        path: joined,
                        group: group.to_string(),
                        label,
                        percent: !plain && !raw,
                        raw_percent: raw,
                    },
                ));
            }
            Value::Object(map) => {
                if path.len() == 1 && path.first().map(String::as_str) == Some("martialArts") {
                    return;
                }
                for (k, child) in map {
                    let mut p = path.clone();
                    p.push(k.clone());
                    walk(child, p, raw_rates, out, seq);
                }
            }
            _ => {}
        }
    }
    let mut seq = 0;
    walk(preset, Vec::new(), info.raw_rates, &mut fields, &mut seq);
    fields.sort_by_key(|(go, seq, _)| (*go, *seq));
    fields.into_iter().map(|(_, _, f)| f).collect()
}

static ALL_FIELDS: LazyLock<Vec<Vec<PanelField>>> =
    LazyLock::new(|| BUILDS.iter().map(|b| compute_fields(*b)).collect());

pub fn panel_fields(info: BuildInfo) -> &'static [PanelField] {
    let idx = BUILDS.iter().position(|b| b.id == info.id).unwrap_or(7);
    &ALL_FIELDS[idx]
}

pub fn normalize_dps_settings(raw: &Value) -> DpsSettings {
    let mut settings = default_dps_settings();
    if let Some(obj) = raw.as_object() {
        if let Some(b) = obj.get("build").and_then(Value::as_str) {
            if BUILDS.iter().any(|x| x.id == b) {
                settings.build = b.to_string();
            }
        }
        if let Some(level) = obj
            .get("level")
            .and_then(Value::as_f64)
            .filter(|l| l.is_finite())
        {
            if LEVELS.contains(&(level as i64)) && (level - level.round()).abs() < 1e-9 {
                settings.level = level as i64;
            }
        }
        if let Some(panels) = obj.get("panels").and_then(Value::as_object) {
            for build in BUILDS {
                let Some(entered) = panels.get(build.id).and_then(Value::as_object) else {
                    continue;
                };
                let mut kept = BTreeMap::new();
                for field in panel_fields(build) {
                    if let Some(v) = entered
                        .get(&field.path)
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite())
                    {
                        kept.insert(field.path.clone(), v);
                    }
                }
                if !kept.is_empty() {
                    settings.panels.insert(build.id.to_string(), kept);
                }
            }
        }
    }
    settings
}

pub fn build_input(info: BuildInfo, overrides: Option<&BTreeMap<String, f64>>) -> Value {
    let mut input = BUILD_DATA[info.id]["PRESET"].clone();
    if let Some(ov) = overrides {
        for field in panel_fields(info) {
            if let Some(&val) = ov.get(&field.path) {
                set_path(&mut input, &field.path, val);
            }
        }
    }
    input
}

pub fn settings_input(settings: &DpsSettings) -> Value {
    let info = build_by_id(&settings.build);
    build_input(info, settings.panels.get(info.id))
}

pub fn field_value(input: &Value, path: &str) -> f64 {
    pnum(input, path)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DpsResult {
    pub dps: f64,
    pub graduation_rate: f64,
}

pub fn evaluate(info: BuildInfo, input: &Value, level: i64) -> DpsResult {
    let dps = compute_build_dps(info.id, input);
    let by_level = SHARED_DATA
        .get("BASELINE_DPS")
        .and_then(|b| b.get(info.baseline_key));
    let baseline = by_level
        .and_then(|bl| bl.get(level.to_string()))
        .and_then(Value::as_f64)
        .or_else(|| {
            by_level
                .and_then(|bl| bl.get(DEFAULT_LEVEL.to_string()))
                .and_then(Value::as_f64)
        })
        .unwrap_or(1.0);
    DpsResult {
        dps,
        graduation_rate: dps / baseline * 100.0,
    }
}

pub fn dps_change_percent(before: DpsResult, after: DpsResult) -> f64 {
    if before.dps > 0.0 {
        (after.dps - before.dps) / before.dps * 100.0
    } else {
        0.0
    }
}

fn affix_base_changes(info: BuildInfo, input: &Value, affix: &str, v: f64) -> Vec<(String, f64)> {
    let mut pairs: Vec<(String, f64, bool)> = Vec::new(); // (path, value, needs_rate)
    match affix {
        "劲" => {
            let cr = &SHARED_DATA["CONVERSION_RATES"];
            pairs.push((
                "panelAttributes.physicalAttackMin".into(),
                v * n(cr, "strengthToMinAttack"),
                false,
            ));
            pairs.push((
                "panelAttributes.physicalAttackMax".into(),
                v * n(cr, "strengthToMaxAttack"),
                false,
            ));
        }
        "敏" => {
            let cr = &SHARED_DATA["CONVERSION_RATES"];
            pairs.push((
                "panelAttributes.physicalAttackMin".into(),
                v * n(cr, "agilityToMinAttack"),
                false,
            ));
            pairs.push((
                "panelAttributes.criticalRate".into(),
                v * n(cr, "agilityToCriticalRate"),
                true,
            ));
        }
        "势" => {
            let cr = &SHARED_DATA["CONVERSION_RATES"];
            pairs.push((
                "panelAttributes.physicalAttackMax".into(),
                v * n(cr, "momentumToAttack"),
                false,
            ));
            pairs.push((
                "panelAttributes.affinityRate".into(),
                v * n(cr, "momentumToAffinityRate"),
                true,
            ));
        }
        "最大外功攻击" => pairs.push(("panelAttributes.physicalAttackMax".into(), v, false)),
        "最小外功攻击" => pairs.push(("panelAttributes.physicalAttackMin".into(), v, false)),
        "精准率" => pairs.push(("panelAttributes.precisionRate".into(), v, true)),
        "会心率" => pairs.push(("panelAttributes.criticalRate".into(), v, true)),
        "会意率" => pairs.push(("panelAttributes.affinityRate".into(), v, true)),
        "武学增效" => pairs.push((
            format!("weaponBonus.{}", info.main_weapon),
            v / 100.0,
            false,
        )),
        "全武学增效" => pairs.push(("weaponBonus.allWeapon".into(), v / 100.0, false)),
        "首领增伤" => pairs.push(("weaponBonus.boss".into(), v / 100.0, false)),
        "单体奇术增伤" => pairs.push(("skillBonus.singleTarget".into(), v / 100.0, false)),
        "群体奇术增伤" => pairs.push(("skillBonus.aoe".into(), v / 100.0, false)),
        other => {
            for (cn, key) in [
                ("鸣金", "bellstrike"),
                ("裂石", "stonesplit"),
                ("牵丝", "qiansi"),
                ("破竹", "pozhu"),
                ("无相", "wuxiang"),
            ] {
                if other == format!("最大{cn}攻击") {
                    pairs.push((format!("panelAttributes.{key}AttackMax"), v, false));
                } else if other == format!("最小{cn}攻击") {
                    pairs.push((format!("panelAttributes.{key}AttackMin"), v, false));
                }
            }
        }
    }
    let resistance = target_of(super::common::ps(input, "targetType")).judgment_resistance;
    let preset = &BUILD_DATA[info.id]["PRESET"];
    pairs
        .into_iter()
        .filter(|(path, _, _)| get_path(preset, path).and_then(Value::as_f64).is_some())
        .map(|(path, val, needs_rate)| {
            let val = if needs_rate {
                if info.raw_rates {
                    val
                } else {
                    val / 100.0 / resistance
                }
            } else {
                val
            };
            (path, val)
        })
        .collect()
}

fn roll_key(affix: &str) -> Option<&'static str> {
    Some(match affix {
        "劲" => "strength",
        "敏" => "agility",
        "势" => "momentum",
        "最大外功攻击" => "maxPhysicalAttack",
        "最小外功攻击" => "minPhysicalAttack",
        "精准率" => "precisionRate",
        "会心率" => "criticalRate",
        "会意率" => "affinityRate",
        "最大鸣金攻击" | "最大裂石攻击" | "最大牵丝攻击" | "最大破竹攻击" => {
            "maxElementAttack"
        }
        "最小鸣金攻击" | "最小裂石攻击" | "最小牵丝攻击" | "最小破竹攻击" => {
            "minElementAttack"
        }
        "最大无相攻击" => "maxWuxiangAttack",
        "最小无相攻击" => "minWuxiangAttack",
        "武学增效" => "martialArtsDamageBonus",
        "全武学增效" => "allWeaponDamageBonus",
        "首领增伤" => "bossDamageBonus",
        "单体奇术增伤" | "群体奇术增伤" => "skillDamageBonus",
        _ => return None,
    })
}

pub fn affix_has_effect(info: BuildInfo, affix: &str) -> bool {
    !affix_base_changes(info, &BUILD_DATA[info.id]["PRESET"], affix, 1.0).is_empty()
}

pub fn equipment_tier(level: i64) -> i64 {
    let mut tiers: Vec<i64> = SHARED_DATA
        .get("MAX_ROLLS")
        .and_then(Value::as_object)
        .map(|m| m.keys().filter_map(|k| k.parse::<i64>().ok()).collect())
        .unwrap_or_else(|| vec![100]);
    tiers.sort();
    tiers
        .iter()
        .copied()
        .rev()
        .find(|t| *t <= level)
        .or_else(|| tiers.first().copied())
        .unwrap_or(100)
}

pub fn max_roll(affix: &str, level: i64) -> f64 {
    let Some(rk) = roll_key(affix) else {
        return 0.0;
    };
    SHARED_DATA
        .get("MAX_ROLLS")
        .and_then(|m| m.get(equipment_tier(level).to_string()))
        .map(|tier| n(tier, rk))
        .unwrap_or(0.0)
}

static ROLL_NUM_RE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"-?\d+(?:\.\d+)?").unwrap());

pub fn rolled_amount(affix: &str, value: &str, level: i64) -> f64 {
    let parsed = ROLL_NUM_RE
        .find(value)
        .and_then(|m| m.as_str().parse::<f64>().ok())
        .filter(|v| v.is_finite());
    parsed.unwrap_or_else(|| max_roll(affix, level))
}

pub fn swap_affixes(
    info: BuildInfo,
    input: &Value,
    removed: &[(String, f64)],
    added: &[(String, f64)],
) -> Value {
    let mut next = input.clone();
    for (affix, amount) in removed {
        for (path, delta) in affix_base_changes(info, input, affix, *amount) {
            let nv = field_value(&next, &path) - delta;
            set_path(&mut next, &path, nv);
        }
    }
    for (affix, amount) in added {
        for (path, delta) in affix_base_changes(info, input, affix, *amount) {
            let nv = field_value(&next, &path) + delta;
            set_path(&mut next, &path, nv);
        }
    }
    next
}

pub fn affix_group_names() -> Vec<&'static str> {
    AFFIX_GROUPS.iter().map(|(n, _)| *n).collect()
}
