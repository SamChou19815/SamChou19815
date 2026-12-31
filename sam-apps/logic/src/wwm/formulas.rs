//! Exact Rust ports of the 8 build DPS formulas in `builds/*.ts`.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use super::common::{
    chances, element_of, expected_hit, is_high, is_num, is_one, n, or_num, pnum, ps, str_of,
    target_of, truthy, truthy_key, BUILD_DATA, ELEMENTS,
};

fn skill_of<'a>(build_id: &str, name: &str) -> Option<&'a Value> {
    BUILD_DATA[build_id].get("SKILLS")?.get(name)
}

fn panel(input: &Value) -> &Value {
    input.get("panelAttributes").unwrap_or(input)
}

fn weapon_type_or_general(skill: &Value) -> bool {
    str_of(skill, "weaponType") == "N/A"
        || str_of(skill, "skillType") == "奇术"
        || str_of(skill, "skillType") == "心法"
}

pub fn compute_build_dps(build_id: &str, input: &Value) -> f64 {
    match build_id {
        "bellstrike-umbra" => umbra_dps(input),
        "bellstrike-splendor" => splendor_dps(input),
        "silkbind-jade" => jade_dps(input),
        "bamboocut-dust" => dust_dps(input),
        "bamboocut-kite" => kite_dps(input),
        "bamboocut-wind" => wind_dps(input),
        "stonesplit-might" => might_dps(input),
        "stonesplit-scale" => scale_dps(input),
        _ => scale_dps(input),
    }
}

// ── 鸣金影 Bellstrike-Umbra ──────────────────────────────────────────────────

fn break_bonus(name: &str, level: &str) -> (f64, f64) {
    let broken = name.contains("断石") || name.contains("气竭");
    let collapse = name.contains("蹭崩解") || name.contains("崩解迷踪");
    if broken {
        if level == "六重" || level == "四重" {
            return (0.25, 25.0);
        }
        if level == "三重" {
            return (0.15, 15.0);
        }
        return (0.0, 0.0);
    }
    if collapse && level == "六重" {
        return (0.25, 25.0);
    }
    (0.0, 0.0)
}

fn umbra_general(input: &Value) -> f64 {
    let arts = &input["martialArts"];
    let mut bonus = target_of(ps(input, "targetType")).general_bonus;
    if is_high(ps(arts, "yishuige")) {
        bonus += 0.05;
    }
    if truthy_key(arts, "zhenrengui") {
        bonus += 0.08;
    }
    match ps(arts, "tiangong") {
        "火" => bonus += 0.015,
        "毒" => bonus += 0.01,
        _ => {}
    }
    match ps(arts, "zhulangxinjing") {
        "六重" => bonus += 0.3,
        "五重" | "四重" => bonus += 0.25,
        _ => bonus += 0.1,
    }
    bonus + n(&input["weaponBonus"], "boss")
}

fn umbra_skill(
    name: &str,
    skill: &Value,
    input: &Value,
    penetration: f64,
    defense_bonus: bool,
) -> f64 {
    let s = panel(input);
    let arts = &input["martialArts"];
    let target = target_of(ps(input, "targetType"));
    let resistance = target.judgment_resistance;
    let armor = if ps(input, "armorSet") == "飞隼" {
        1.1
    } else {
        1.0
    };
    let extra = if defense_bonus {
        0.05 * target.defense
    } else {
        0.0
    };
    let min = n(s, "physicalAttackMin") * (1.0 + n(skill, "extraMinPhysical")) * armor
        - target.defense
        + if truthy_key(arts, "ganglushaobing") {
            140.0
        } else {
            0.0
        }
        + extra;
    let max = (n(s, "physicalAttackMax") * (1.0 + n(skill, "extraMaxPhysical")) * armor)
        .max(min + target.defense)
        - target.defense
        + if truthy_key(arts, "ganglushaobing") {
            280.0
        } else {
            0.0
        }
        + extra;
    let avg = (min + max) / 2.0;
    let corr = or_num(skill, "correction", 1.0);
    let crit = ((n(s, "criticalRate") / 100.0 + n(skill, "extraAffRate")) / resistance).min(0.8)
        + (n(s, "directCriticalRate") / 100.0).min(0.2);
    let frozen = if is_high(ps(arts, "ningshengzhang")) {
        0.03
    } else {
        0.0
    };
    let aff = ((n(s, "affinityRate") / 100.0 + frozen + n(skill, "extraCritRate")) / resistance)
        .min(0.4)
        + (n(s, "directAffinityRate") / 100.0).min(0.1);
    let precision = (0.65 + (n(s, "precisionRate") / 100.0 - 0.65) / resistance).min(1.0);
    let p = chances(crit, aff, precision, false);
    let mut aff_bonus = 0.35;
    if is_high(ps(arts, "zhulangxinjing")) {
        aff_bonus += 0.052;
    }
    if is_high(ps(arts, "ningshengzhang")) {
        aff_bonus += 0.1;
    }
    let multipliers = (
        1.0,
        1.5 + n(skill, "extraCritDamage") + break_bonus(name, ps(arts, "duanshizhigou")).0,
        1.0 + aff_bonus + n(skill, "extraAffDamage"),
    );

    let mut total = expected_hit(
        p,
        min,
        avg,
        max,
        n(skill, "multiplier") * (1.0 + penetration) * corr,
        multipliers,
    );
    let fixed = n(skill, "fixedDamage")
        * (1.0
            + if str_of(skill, "skillType") == "武器" {
                0.0725
            } else {
                0.0
            });
    total += expected_hit(
        p,
        fixed,
        fixed,
        fixed,
        (1.0 + penetration) * corr,
        multipliers,
    );

    let em = n(skill, "elementMultiplier");
    if ELEMENTS.contains(&str_of(skill, "element")) && em > 0.0 {
        let el = element_of(s, str_of(skill, "element"));
        let base = if str_of(skill, "skillType") == "武器" {
            161.5185
        } else {
            0.0
        };
        let e_min = el.min + base;
        let e_max = (el.max + base).max(e_min);
        let scale = em * (1.0 + (n(skill, "extraElementPen") + el.penetration) / 200.0) * 1.118;
        total += expected_hit(p, e_min, (e_min + e_max) / 2.0, e_max, scale, multipliers);
    }
    if (n(s, "wuxiangAttackMin") > 0.0 || n(s, "wuxiangAttackMax") > 0.0) && em > 0.0 {
        let scale =
            em * (1.0 + element_of(s, str_of(skill, "element")).penetration / 200.0) * 1.118;
        let (w_min, w_max) = (n(s, "wuxiangAttackMin"), n(s, "wuxiangAttackMax"));
        total += expected_hit(p, w_min, (w_min + w_max) / 2.0, w_max, scale, multipliers);
    }
    total
}

fn umbra_dps(input: &Value) -> f64 {
    let arts = &input["martialArts"];
    let wb = &input["weaponBonus"];
    let general = umbra_general(input);
    let mut total = 0.0;
    for row in BUILD_DATA["bellstrike-umbra"]["ROTATION"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(skill) = skill_of("bellstrike-umbra", str_of(row, "name")) else {
            continue;
        };
        let (br_cd_unused, br_pen) = break_bonus(str_of(row, "name"), ps(arts, "duanshizhigou"));
        let _ = br_cd_unused;
        let penetration = n(row, "penetration") + br_pen / 200.0;
        let damage = umbra_skill(
            str_of(row, "name"),
            skill,
            input,
            penetration,
            truthy_key(row, "hasDefenseBonus"),
        );
        let mut bonus = general + n(skill, "extraBonus");
        let mut weapon = n(row, "jingshenBonus");
        if str_of(skill, "weaponType") == "剑" {
            weapon = weapon - 0.074 - 0.0 + (n(wb, "sword") + n(wb, "allWeapon"));
        } else if str_of(skill, "weaponType") == "枪" {
            weapon = weapon - 0.0 - 0.0 + (n(wb, "spear") + n(wb, "allWeapon"));
        } else if weapon_type_or_general(skill) {
            weapon = weapon - 0.0 + n(wb, "na");
        }
        bonus += weapon;
        if is_high(ps(arts, "yishuige")) && n(row, "yishuigePenalty") != 0.0 {
            bonus -= n(row, "yishuigePenalty");
        }
        if truthy_key(arts, "yishang") && truthy_key(row, "hasYishang") {
            bonus += 0.08;
        }
        if truthy_key(arts, "chenghuantie") && truthy_key(row, "hasChenghuantie") {
            bonus += 0.2;
        }
        bonus += n(row, "fixedBonus");
        let bleed = if str_of(row, "name").contains("流血") || str_of(row, "name").contains("血爆")
        {
            pnum(input, "tuningBonus.bleed")
        } else {
            0.0
        };
        total += damage
            * (1.0 + bonus)
            * or_num(row, "fMultiplier", 1.0)
            * or_num(skill, "correction", 1.0)
            * (1.0 + bleed)
            * n(row, "count");
    }
    total / 57.0
}

// ── 鸣金虹 Bellstrike-Splendor ───────────────────────────────────────────────

fn splendor_skill(name: &str, skill: &Value, input: &Value) -> f64 {
    let s = panel(input);
    let arts = &input["martialArts"];
    let defense = target_of(ps(input, "targetType")).defense;
    let armor = if ps(input, "armorSet") == "飞隼" {
        1.1
    } else {
        1.0
    };
    let ganglu = truthy_key(arts, "ganglushaobing");
    let min = n(s, "physicalAttackMin") * (1.0 + n(skill, "extraMinPhysical")) * armor - defense
        + if ganglu { 140.0 } else { 0.0 };
    let max = (n(s, "physicalAttackMax") * (1.0 + n(skill, "extraMaxPhysical")) * armor)
        .max(min + defense)
        - defense
        + if ganglu { 280.0 } else { 0.0 };
    let avg = (min + max) / 2.0;
    let pen = (n(s, "physicalPenetration")
        + n(skill, "extraPenetration")
        + if truthy_key(arts, "yishuige") {
            10.0
        } else {
            0.0
        }
        + if truthy_key(arts, "duanshizhigou") {
            10.0
        } else {
            0.0
        })
        / 200.0;
    let corr = or_num(skill, "correction", 1.0);
    let crit = (n(s, "criticalRate") + n(skill, "extraAffRate")).min(0.8)
        + n(s, "directCriticalRate").min(0.2);
    let mut gale = 0.0;
    if is_one(&skill["changfeng"]) {
        if ps(input, "armorSet") == "玉斗" {
            gale = 0.105;
        } else if ps(input, "armorSet") != "其他" {
            gale = 0.03;
        }
    }
    let aff = (n(s, "affinityRate") + n(skill, "extraCritRate")).min(0.4)
        + n(s, "directAffinityRate")
        + gale;
    let p = chances(crit, aff, n(s, "precisionRate").min(1.0), false);
    let mut aff_damage = n(skill, "extraAffDamage");
    if (name.contains("笛") || name.contains("长风")) && ps(input, "armorSet") != "玉斗" {
        aff_damage -= 0.1;
    }
    if name.contains("蚀渊") && truthy_key(input, "shiyuantie") {
        aff_damage += 0.1;
    }
    let multipliers = (1.0, 1.5 + n(skill, "extraCritDamage"), 1.402 + aff_damage);

    let mut total = expected_hit(
        p,
        min,
        avg,
        max,
        n(skill, "multiplier") * (1.0 + pen) * corr,
        multipliers,
    );
    let fixed = n(skill, "fixedDamage")
        * (1.0
            + if str_of(skill, "skillType") == "武器" {
                0.0725
            } else {
                0.0
            });
    total += expected_hit(p, fixed, fixed, fixed, (1.0 + pen) * corr, multipliers);

    let em = n(skill, "elementMultiplier");
    if str_of(skill, "element") == "鸣金" && em > 0.0 {
        let base = if str_of(skill, "skillType") == "武器" {
            150.7 * 1.0725
        } else {
            0.0
        };
        let e_min = n(s, "bellstrikeAttackMin") + base;
        let e_max = (n(s, "bellstrikeAttackMax") + base).max(e_min);
        let scale = em * (1.0 + n(s, "bellstrikePenetration") / 200.0) * 1.118;
        total += expected_hit(p, e_min, (e_min + e_max) / 2.0, e_max, scale, multipliers);
    }
    if (n(s, "wuxiangAttackMin") > 0.0 || n(s, "wuxiangAttackMax") > 0.0) && em > 0.0 {
        let e_pen = (if str_of(skill, "element") == "鸣金" {
            n(s, "bellstrikePenetration")
        } else {
            0.0
        }) + n(s, "wuxiangPenetration");
        let scale = em * (1.0 + e_pen / 200.0) * 1.118;
        let (w_min, w_max) = (n(s, "wuxiangAttackMin"), n(s, "wuxiangAttackMax"));
        total += expected_hit(p, w_min, (w_min + w_max) / 2.0, w_max, scale, multipliers);
    }
    total
}

fn splendor_dps(input: &Value) -> f64 {
    let arts = &input["martialArts"];
    let wb = &input["weaponBonus"];
    let mut general = target_of(ps(input, "targetType")).general_bonus;
    if truthy_key(arts, "yishuige") {
        general += 0.05;
    }
    match ps(arts, "tiangong") {
        "火" => general += 0.015,
        "毒" => general += 0.01,
        _ => {}
    }
    general += n(wb, "boss");
    let mut total = 0.0;
    for row in BUILD_DATA["bellstrike-splendor"]["ROTATION"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let name = str_of(row, "name");
        let Some(skill) = skill_of("bellstrike-splendor", name) else {
            continue;
        };
        let charged = is_one(&skill["isCharge"]);
        let mut bonus = n(skill, "extraBonus");
        if !truthy_key(arts, "weimengge") {
            if name.contains("10%威猛") {
                bonus -= 0.1;
            } else if name.contains("5%威猛") {
                bonus -= 0.09;
            } else if name.contains("2%威猛") {
                bonus -= 0.02;
            }
        }
        if charged {
            bonus += pnum(input, "generalBonus.charge");
        }
        let mut weapon = 0.0;
        if str_of(skill, "weaponType") == "剑" {
            weapon = n(wb, "sword") + n(wb, "allWeapon");
        } else if str_of(skill, "weaponType") == "枪" {
            weapon = n(wb, "spear") + n(wb, "allWeapon");
        } else if weapon_type_or_general(skill) {
            weapon = n(wb, "na");
            if str_of(skill, "skillType") == "奇术" {
                weapon += if name.contains("AOE") || name.contains("群") {
                    pnum(input, "skillBonus.aoe")
                } else {
                    pnum(input, "skillBonus.singleTarget")
                };
            }
        }
        let attuned = if charged {
            pnum(input, "tuningBonus.swordCharge")
        } else {
            0.0
        };
        total += splendor_skill(name, skill, input)
            * (1.0 + (general + bonus + weapon))
            * or_num(skill, "correction", 1.0)
            * (1.0 + attuned)
            * n(row, "count");
    }
    total / 55.0
}

// ── 牵丝玉 Silkbind-Jade ─────────────────────────────────────────────────────

fn jade_skill(name: &str, skill: &Value, input: &Value) -> f64 {
    let s = panel(input);
    let arts = &input["martialArts"];
    let defense = target_of(ps(input, "targetType")).defense;
    let elem_name = if name == "易水歌6重" || name == "极乐泣血" {
        ps(input, "primaryAttribute")
    } else {
        str_of(skill, "element")
    };
    let element = element_of(s, elem_name);
    let attack = 1.0
        + n(skill, "extraPhysicalBonus")
        + if ps(input, "armorSet") == "飞隼" {
            0.1
        } else {
            0.0
        };
    let ganglu = truthy_key(arts, "ganglushaobing");
    let min = n(s, "physicalAttackMin") * (1.0 + n(skill, "extraMinPhysical")) * attack - defense
        + if ganglu { 120.0 } else { 0.0 };
    let max = (n(s, "physicalAttackMax") * (1.0 + n(skill, "extraMaxPhysical"))).max(min + defense)
        * attack
        - defense
        + if ganglu { 240.0 } else { 0.0 };
    let avg = (min + max) / 2.0;
    let pen = (n(s, "physicalPenetration")
        + n(skill, "extraPenetration")
        + if truthy_key(arts, "yishuige") {
            10.0
        } else {
            0.0
        }
        + if truthy_key(arts, "duanshizhigou") {
            10.0
        } else {
            0.0
        })
        / 200.0;
    let corr = or_num(skill, "correction", 1.0);
    let crit = (n(s, "criticalRate") + n(skill, "extraCritRate")).min(0.8)
        + n(s, "directCriticalRate").min(0.2);
    let aff = (n(s, "affinityRate") + n(skill, "extraAffRate")).min(0.4)
        + n(s, "directAffinityRate").min(0.1);
    let p = chances(crit, aff, n(s, "precisionRate").min(1.0), false);
    let crit_bonus = 0.544
        + if truthy_key(arts, "jilexuexue") {
            0.035
        } else {
            0.0
        };
    let multipliers = (
        1.0,
        1.0 + crit_bonus + n(skill, "extraCritDamage"),
        1.35 + n(skill, "extraAffDamage"),
    );

    let mut total = expected_hit(
        p,
        min,
        avg,
        max,
        n(skill, "multiplier") * (1.0 + pen) * corr,
        multipliers,
    );
    let fixed = n(skill, "fixedDamage")
        * (1.0
            + if str_of(skill, "skillType") == "武器" {
                0.0725
            } else {
                0.0
            });
    total += expected_hit(p, fixed, fixed, fixed, (1.0 + pen) * corr, multipliers);

    let em = n(skill, "elementMultiplier");
    if em > 0.0 && element.min > 0.0 {
        let base = if str_of(skill, "skillType") == "武器" {
            150.7 * 1.0725
        } else {
            0.0
        };
        let e_min = element.min + base;
        let e_max = (element.max + base).max(e_min);
        let scale = em * (1.0 + element.penetration / 200.0) * (1.0 + element.damage_bonus);
        total += expected_hit(p, e_min, (e_min + e_max) / 2.0, e_max, scale, multipliers);
    }
    if (n(s, "wuxiangAttackMin") > 0.0 || n(s, "wuxiangAttackMax") > 0.0) && em > 0.0 {
        let scale = em
            * (1.0 + (element.penetration + n(s, "wuxiangPenetration")) / 200.0)
            * (1.0 + element.damage_bonus);
        let (w_min, w_max) = (n(s, "wuxiangAttackMin"), n(s, "wuxiangAttackMax"));
        total += expected_hit(p, w_min, (w_min + w_max) / 2.0, w_max, scale, multipliers);
    }
    total
}

fn jade_dps(input: &Value) -> f64 {
    let arts = &input["martialArts"];
    let wb = &input["weaponBonus"];
    let mut general = target_of(ps(input, "targetType")).general_bonus;
    if truthy_key(arts, "yishuige") {
        general += 0.05;
    }
    if truthy_key(arts, "zhengrengui") {
        general += 0.08;
    }
    match ps(arts, "tiangong") {
        "火" => general += 0.015,
        "毒" => general += 0.01,
        _ => {}
    }
    general += n(wb, "boss");
    let mut total = 0.0;
    for row in BUILD_DATA["silkbind-jade"]["ROTATION"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let name = str_of(row, "name");
        let mut count = n(row, "count");
        if name == "极乐泣血" {
            count = if truthy_key(arts, "jilexuexue") {
                3.0
            } else {
                0.0
            };
        }
        if name == "易水歌6重" {
            count = if truthy_key(arts, "yishuige") {
                1.8
            } else {
                0.0
            };
        }
        let Some(skill) = skill_of("silkbind-jade", name) else {
            continue;
        };
        if count == 0.0 {
            continue;
        }
        let mut bonus = general + n(skill, "extraBonus");
        if is_one(&skill["isCharge"]) {
            bonus += pnum(input, "generalBonus.charge");
        }
        let mut weapon = 0.0;
        if str_of(skill, "weaponType") == "伞" {
            weapon = n(wb, "umbrella") + n(wb, "allWeapon");
        } else if str_of(skill, "weaponType") == "扇" {
            weapon = n(wb, "fan") + n(wb, "allWeapon");
        } else if weapon_type_or_general(skill) {
            weapon = n(wb, "na");
            if str_of(skill, "skillType") == "奇术" {
                weapon += if name.contains("AOE") || name.contains("群") {
                    pnum(input, "skillBonus.aoe")
                } else {
                    pnum(input, "skillBonus.singleTarget")
                };
            }
        }
        let attuned = if name.contains("伞～") {
            pnum(input, "tuningBonus.umbrellaCharge")
        } else {
            0.0
        };
        total += jade_skill(name, skill, input)
            * (1.0 + (bonus + weapon))
            * or_num(skill, "correction", 1.0)
            * (1.0 + attuned)
            * count;
    }
    total / 18.2
}

// ── 破竹尘 Bamboocut-Dust ────────────────────────────────────────────────────

fn on_broken_target(name: &str) -> bool {
    name.contains("气竭") || name.contains("断石")
}

fn dust_skill(name: &str, skill: &Value, input: &Value, yishuige_penetration: f64) -> f64 {
    let s = panel(input);
    let arts = &input["martialArts"];
    let defense = target_of(ps(input, "targetType")).defense
        * if truthy_key(arts, "suohenniannian") {
            0.94
        } else {
            1.0
        };
    let elem_name = if str_of(skill, "element").is_empty() {
        "破竹"
    } else {
        str_of(skill, "element")
    };
    let element = element_of(s, elem_name);
    let armor = match ps(input, "armorSet") {
        "飞隼" => 1.1,
        "撼天" => 1.05,
        _ => 1.0,
    };
    let ganglu = truthy_key(arts, "ganglushaobing");
    let min = n(s, "physicalAttackMin") * (1.0 + n(skill, "extraMinPhysical")) * armor - defense
        + if ganglu { 140.0 } else { 0.0 };
    let max = (n(s, "physicalAttackMax") * (1.0 + n(skill, "extraMaxPhysical"))).max(min + defense)
        * armor
        - defense
        + if ganglu { 280.0 } else { 0.0 };
    let avg = (min + max) / 2.0;
    let mut penetration = n(skill, "extraPenetration");
    if truthy_key(arts, "suohenniannian") {
        penetration += 10.0;
    }
    if truthy_key(arts, "yishuige") {
        penetration += yishuige_penetration;
    }
    if truthy_key(arts, "duanshizhigou") && on_broken_target(name) {
        penetration += 25.0;
    }
    let pen = (n(s, "physicalPenetration") + penetration) / 200.0;
    let mut damage_bonus = n(s, "physicalDamageBonus");
    if truthy_key(arts, "suohenniannian") {
        damage_bonus += 0.025;
    }
    if str_of(skill, "special") == "回旋伞" {
        damage_bonus += 0.15;
    }
    let corr = or_num(skill, "correction", 1.0);

    let (crit, aff) = if truthy_key(skill, "forceCrit") {
        (1.0, 0.0)
    } else {
        let mut direct = n(s, "directCriticalRate");
        if truthy_key(arts, "duanshizhigou") {
            direct += 0.041;
        }
        if truthy_key(arts, "yishuige") {
            direct += 0.046;
        }
        let crit = (n(s, "criticalRate") + n(skill, "extraCritRate")).min(0.8) + direct.min(0.2);
        let aff = (n(s, "affinityRate") + n(skill, "extraAffRate")).min(0.4)
            + n(s, "directAffinityRate").min(0.1);
        (crit, aff)
    };
    let p = chances(crit, aff, n(s, "precisionRate").min(1.0), false);
    let crit_bonus = 0.5
        + if ps(input, "armorSet") == "时雨" {
            0.1
        } else {
            0.0
        };
    let mut crit_damage = n(skill, "extraCritDamage");
    if truthy_key(arts, "duanshizhigou") && on_broken_target(name) {
        crit_damage += 0.25;
    }
    let multipliers = (
        1.0,
        1.0 + crit_bonus + crit_damage,
        1.35 + n(skill, "extraAffDamage"),
    );

    let physical = (1.0 + pen) * (1.0 + damage_bonus) * corr;
    let mut total = expected_hit(
        p,
        min,
        avg,
        max,
        n(skill, "multiplier") * physical,
        multipliers,
    );
    let fixed = n(skill, "fixedDamage")
        * (1.0
            + if str_of(skill, "skillType") == "武器" {
                0.0725
            } else {
                0.0
            });
    total += expected_hit(p, fixed, fixed, fixed, physical, multipliers);

    let em = n(skill, "elementMultiplier");
    if em > 0.0 && element.min > 0.0 {
        let base = if str_of(skill, "skillType") == "武器" {
            150.7 * 1.0725
        } else {
            0.0
        };
        let e_min = element.min + base;
        let e_max = (element.max + base).max(e_min);
        let scale = em * (1.0 + element.penetration / 200.0) * (1.0 + element.damage_bonus);
        total += expected_hit(p, e_min, (e_min + e_max) / 2.0, e_max, scale, multipliers);
    }
    if (n(s, "wuxiangAttackMin") > 0.0 || n(s, "wuxiangAttackMax") > 0.0) && em > 0.0 {
        let scale = em
            * (1.0 + (element.penetration + n(s, "wuxiangPenetration")) / 200.0)
            * (1.0 + element.damage_bonus);
        let (w_min, w_max) = (n(s, "wuxiangAttackMin"), n(s, "wuxiangAttackMax"));
        total += expected_hit(p, w_min, (w_min + w_max) / 2.0, w_max, scale, multipliers);
    }
    total
}

fn dust_dps(input: &Value) -> f64 {
    let arts = &input["martialArts"];
    let wb = &input["weaponBonus"];
    let mut general = target_of(ps(input, "targetType")).general_bonus;
    if truthy_key(arts, "yishuige") {
        general += 0.05;
    }
    if truthy_key(arts, "zhengrengui") {
        general += 0.08;
    }
    match ps(arts, "tiangong") {
        "火" => general += 0.015,
        "毒" => general += 0.01,
        _ => {}
    }
    general += n(wb, "boss");

    let mut total = 0.0;
    let mut by_row: HashMap<i64, f64> = HashMap::new();
    let mut settlements: Vec<&Value> = Vec::new();
    for row in BUILD_DATA["bamboocut-dust"]["ROTATION"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let row_num = row.get("row").and_then(Value::as_i64).unwrap_or(0);
        if str_of(row, "name") == "结算" {
            settlements.push(row);
            continue;
        }
        let skill = skill_of("bamboocut-dust", str_of(row, "name"));
        if skill.is_none() || n(row, "count") == 0.0 {
            by_row.insert(row_num, 0.0);
            continue;
        }
        let skill = skill.unwrap();
        let yishuige_pen = row
            .get("yishuigePenetration")
            .and_then(Value::as_f64)
            .unwrap_or(10.0);
        let damage = dust_skill(str_of(row, "name"), skill, input, yishuige_pen);
        let mut bonus = general + n(skill, "extraBonus");
        if is_one(&skill["isCharge"]) {
            bonus += pnum(input, "generalBonus.charge");
        }
        if str_of(skill, "weaponType") == "伞" {
            bonus += n(wb, "umbrella") + n(wb, "allWeapon");
        } else if str_of(skill, "weaponType") == "绳标" {
            bonus += n(wb, "ropeDart") + n(wb, "allWeapon");
        } else if weapon_type_or_general(skill) {
            bonus += n(wb, "na");
        }
        if truthy_key(arts, "yishuige") && n(row, "yishuigePenalty") != 0.0 {
            bonus -= n(row, "yishuigePenalty");
        }
        if truthy_key(input, "chenghuantie") && n(row, "chenghuantieBonus") != 0.0 {
            bonus += n(row, "chenghuantieBonus");
        }
        let attuned = if str_of(skill, "weaponType") == "伞" && str_of(row, "name").contains("Q") {
            n(wb, "umbrellaQDingyin")
        } else {
            0.0
        };
        let row_damage = damage
            * (1.0 + bonus)
            * or_num(skill, "correction", 1.0)
            * (1.0 + attuned)
            * n(row, "count");
        total += row_damage;
        by_row.insert(row_num, row_damage);
    }
    for settlement in settlements {
        let mut settled = 0.0;
        if let Some(ranges) = settlement
            .get("jiesuanRefs")
            .and_then(|r| r.get("ranges"))
            .and_then(Value::as_array)
        {
            for pair in ranges {
                if let Some(arr) = pair.as_array() {
                    let from = arr.first().and_then(Value::as_i64).unwrap_or(0);
                    let to = arr.get(1).and_then(Value::as_i64).unwrap_or(-1);
                    for r in from..=to {
                        settled += by_row.get(&r).copied().unwrap_or(0.0);
                    }
                }
            }
        }
        if let Some(extra) = settlement
            .get("jiesuanRefs")
            .and_then(|r| r.get("extra_rows"))
            .and_then(Value::as_array)
        {
            for r in extra.iter().filter_map(Value::as_i64) {
                settled += by_row.get(&r).copied().unwrap_or(0.0);
            }
        }
        total += settled / 10.0;
    }
    total / 55.5
}

// ── 破竹鸢 Bamboocut-Kite ────────────────────────────────────────────────────

fn kite_skill(
    skill: &Value,
    input: &Value,
    yishuige_penetration: f64,
    crit_shift: f64,
    sanqiong: bool,
) -> f64 {
    let s = panel(input);
    let arts = &input["martialArts"];
    let defense = target_of(ps(input, "targetType")).defense;
    let attribute = if skill.get("dynamicAttribute").and_then(Value::as_bool) == Some(true) {
        ps(input, "primaryAttribute")
    } else if !str_of(skill, "attribute").is_empty() {
        str_of(skill, "attribute")
    } else {
        "破竹"
    };
    let armor = match ps(input, "armorSet") {
        "飞隼" => 1.1,
        "撼天" => 1.05,
        _ => 1.0,
    };
    let ganglu = truthy_key(arts, "gangluShaobing");
    let min = n(s, "physicalAttackMin") * (1.0 + n(skill, "extraMinAttackBonus")) * armor - defense
        + if ganglu { 140.0 } else { 0.0 };
    let max = (n(s, "physicalAttackMax") * (1.0 + n(skill, "extraMaxAttackBonus")))
        .max(n(s, "physicalAttackMin"))
        * armor
        - defense
        + if ganglu { 280.0 } else { 0.0 };
    let expectation = pnum(input, "fistExpectation");
    let avg = (min + max) * expectation;
    let special_one = is_num(skill, "special", 1.0);
    let sanqiong_one = is_num(skill, "sanqiong", 1.0);
    let penetration = n(skill, "extraPenetration")
        + if truthy_key(arts, "yishuige") {
            yishuige_penetration
        } else {
            0.0
        }
        + if sanqiong && special_one && !sanqiong_one {
            20.0
        } else {
            0.0
        };
    let pen = (n(s, "physicalPenetration") + penetration) / 200.0;
    let fist_bonus = if is_num(skill, "fistFlag", 1.0) {
        0.0
    } else {
        0.09
    };
    let damage_bonus =
        n(s, "physicalDamageBonus") + fist_bonus + if sanqiong { 0.025 } else { 0.0 };
    let corr = or_num(skill, "correction", 1.0);
    let crit = (n(s, "criticalRate") + n(skill, "extraCritRate") + crit_shift).min(0.8)
        + n(s, "directCriticalRate").min(0.2);
    let aff = (n(s, "affinityRate") + n(skill, "extraHuiyiRate")).min(0.4)
        + n(s, "directAffinityRate").min(0.1);
    let p = chances(crit, aff, n(s, "precisionRate").min(1.0), false);
    let multipliers = (
        1.0,
        1.54 + n(skill, "extraCritDamage"),
        1.35 + n(skill, "extraHuiyiDamage"),
    );

    let physical = (1.0 + pen) * (1.0 + damage_bonus) * corr;
    let mut total = expected_hit(
        p,
        min,
        avg,
        max,
        n(skill, "multiplier") * physical,
        multipliers,
    );
    let fixed = n(skill, "fixedDamage")
        * (1.0
            + if str_of(skill, "type") == "武器" {
                0.0725
            } else {
                0.0
            });
    total += expected_hit(p, fixed, fixed, fixed, physical, multipliers);

    let em = n(skill, "elementMultiplier");
    let special_pen = if special_one { 4.0 } else { 0.0 };
    let sanqiong_pen = if sanqiong_one || (special_one && sanqiong) {
        20.0
    } else {
        0.0
    };
    for element in ELEMENTS {
        let stats = element_of(s, element);
        if (stats.min <= 0.0 && stats.max <= 0.0) || em <= 0.0 {
            continue;
        }
        let base = if str_of(skill, "type") == "武器" && attribute == element {
            150.7 * 1.0725
        } else {
            0.0
        };
        let e_min = stats.min * armor + base;
        let e_max = (stats.max * armor + base).max(e_min);
        let scale = (if attribute == element {
            em
        } else {
            n(skill, "multiplier")
        }) * (1.0 + (stats.penetration + special_pen + sanqiong_pen) / 200.0)
            * (1.0 + (stats.damage_bonus + fist_bonus));
        total += expected_hit(
            p,
            e_min,
            (e_min + e_max) * expectation,
            e_max,
            scale,
            multipliers,
        );
    }
    if (n(s, "wuxiangAttackMin") > 0.0 || n(s, "wuxiangAttackMax") > 0.0) && em > 0.0 {
        let own = element_of(s, attribute);
        let w_min = n(s, "wuxiangAttackMin") * armor;
        let w_max = n(s, "wuxiangAttackMax") * armor;
        let scale = (if attribute == "破竹" {
            em
        } else {
            n(skill, "multiplier")
        }) * (1.0 + (own.penetration + special_pen + sanqiong_pen) / 200.0)
            * (1.0 + (own.damage_bonus + fist_bonus));
        total += expected_hit(
            p,
            w_min,
            (w_min + w_max) * expectation,
            w_max,
            scale,
            multipliers,
        );
    }
    total
}

fn kite_dps(input: &Value) -> f64 {
    let arts = &input["martialArts"];
    let wb = &input["weaponBonus"];
    let mut general = pnum(input, "generalBonus.general");
    if !truthy_key(arts, "yishuige") {
        general -= 0.05;
    }
    match ps(arts, "tiangong") {
        "毒" => general -= 0.005,
        "无" => general -= 0.015,
        _ => {}
    }
    let mut crit_shift = 0.0;
    if !truthy_key(arts, "duanshizhigou") {
        crit_shift -= 0.041;
    }
    if !truthy_key(arts, "yishuige") {
        crit_shift -= 0.046;
    }
    let mut total = 0.0;
    for row in BUILD_DATA["bamboocut-kite"]["ROTATION"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(skill) = skill_of("bamboocut-kite", str_of(row, "skillName")) else {
            continue;
        };
        if n(row, "count") == 0.0 {
            continue;
        }
        let yishuige_pen = row
            .get("yishuigePenetration")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let damage = kite_skill(
            skill,
            input,
            yishuige_pen,
            crit_shift,
            truthy_key(arts, "sanqiongzhizhi"),
        );
        let mut bonus = general + n(skill, "extraDamageBonus");
        if is_num(skill, "chargeSkill", 1.0) {
            bonus += pnum(input, "generalBonus.charge");
        }
        if str_of(skill, "weaponType") == "拳甲" {
            bonus += n(wb, "fist") + n(wb, "allWeapon");
        } else if str_of(skill, "weaponType") == "绳标" {
            bonus += n(wb, "ropeDart") + n(wb, "allWeapon");
        }
        if truthy_key(arts, "yishuige") && n(row, "yishuigePenalty") != 0.0 {
            bonus -= n(row, "yishuigePenalty");
        }
        if truthy_key(input, "chenghuantie") && truthy_key(row, "chenghuantieBonus") {
            bonus += 0.2;
        }
        let attuned = if n(row, "dingyinBonus") > 0.0 {
            pnum(input, "generalBonus.fistCharge")
        } else {
            0.0
        };
        total += damage
            * (1.0 + bonus)
            * or_num(skill, "correction", 1.0)
            * (1.0 + attuned)
            * n(row, "count");
    }
    total / 55.5
}

// ── 破竹风 Bamboocut-Wind ────────────────────────────────────────────────────

fn wind_skill(skill: &Value, input: &Value) -> f64 {
    let s = panel(input);
    let arts = &input["martialArts"];
    let defense = target_of(ps(input, "targetType")).defense;
    let attribute = if skill.get("dynamicAttribute").and_then(Value::as_bool) == Some(true) {
        ps(input, "primaryAttribute")
    } else if !str_of(skill, "attribute").is_empty() {
        str_of(skill, "attribute")
    } else {
        "破竹"
    };
    let armor = match ps(input, "armorSet") {
        "飞隼" => 1.1,
        "撼天" => 1.05,
        _ => 1.0,
    };
    let ignored = if is_num(skill, "恶身", 1.0) {
        0.9
    } else {
        1.0
    };
    let ganglu = truthy_key(arts, "gangluShaobing");
    let min = n(s, "physicalAttackMin") * (1.0 + n(skill, "extraMinAttackBonus")) * armor
        - defense * ignored
        + if ganglu { 140.0 } else { 0.0 };
    let max = (n(s, "physicalAttackMax") * (1.0 + n(skill, "extraMaxAttackBonus")))
        .max(n(s, "physicalAttackMin"))
        * armor
        - defense * ignored
        + if ganglu { 280.0 } else { 0.0 };
    let avg = (min + max) * 0.5;
    let pen = (n(s, "physicalPenetration")
        + n(skill, "extraPenetration")
        + if truthy_key(arts, "yishuige") {
            10.0
        } else {
            0.0
        })
        / 200.0;
    let damage_bonus = n(s, "physicalDamageBonus")
        + if skill.get("特殊").and_then(Value::as_str) == Some("鼠鼠") {
            0.24
        } else {
            0.0
        };
    let corr = or_num(skill, "correction", 1.0);
    let crit = (n(s, "criticalRate") + n(skill, "extraCritRate")).min(0.8)
        + n(s, "directCriticalRate").min(0.2);
    let aff = (n(s, "affinityRate") + n(skill, "extraHuiyiRate")).min(0.4)
        + n(s, "directAffinityRate").min(0.1);
    let p = chances(crit, aff, n(s, "precisionRate").min(1.0), false);
    let multipliers = (
        1.0 + n(s, "scratchDamageBonus"),
        1.0 + n(s, "critDamageBonus") + n(skill, "extraCritDamage"),
        1.0 + n(s, "affDamageBonus") + n(skill, "extraHuiyiDamage"),
    );

    let physical = (1.0 + pen) * (1.0 + damage_bonus) * corr;
    let mut total = expected_hit(
        p,
        min,
        avg,
        max,
        n(skill, "multiplier") * physical,
        multipliers,
    );
    let fixed = n(skill, "fixedDamage")
        * (1.0
            + if str_of(skill, "type") == "武器" {
                n(s, "fixedDamageBonus")
            } else {
                0.0
            });
    total += expected_hit(p, fixed, fixed, fixed, physical, multipliers);

    let em = n(skill, "elementMultiplier");
    if em <= 0.0 || skill.get("特殊").and_then(Value::as_str) == Some("极乐") {
        return total;
    }
    let element_armor = if ps(input, "armorSet") == "撼天" {
        1.05
    } else {
        1.0
    };
    let fruit_pen = if is_num(skill, "苦果", 1.0) {
        10.0
    } else {
        0.0
    };
    for element in ELEMENTS {
        let stats = element_of(s, element);
        if stats.min <= 0.0 && stats.max <= 0.0 {
            continue;
        }
        let base = if str_of(skill, "type") == "武器" && attribute == element {
            150.7 * (1.0 + n(s, "fixedDamageBonus"))
        } else {
            0.0
        };
        let e_min = stats.min * element_armor + base;
        let e_max = (stats.max * element_armor + base).max(e_min);
        let scale = (if attribute == element {
            em
        } else {
            n(skill, "multiplier")
        }) * (1.0 + (stats.penetration + fruit_pen) / 200.0)
            * (1.0 + stats.damage_bonus);
        total += expected_hit(p, e_min, (e_min + e_max) * 0.5, e_max, scale, multipliers);
    }
    if n(s, "wuxiangAttackMin") > 0.0 || n(s, "wuxiangAttackMax") > 0.0 {
        let own = element_of(s, attribute);
        let w_min = n(s, "wuxiangAttackMin") * element_armor;
        let w_max = n(s, "wuxiangAttackMax") * element_armor;
        let scale = (if attribute == "破竹" {
            em
        } else {
            n(skill, "multiplier")
        }) * (1.0 + (own.penetration + fruit_pen) / 200.0)
            * (1.0 + own.damage_bonus);
        total += expected_hit(p, w_min, (w_min + w_max) * 0.5, w_max, scale, multipliers);
    }
    total
}

fn wind_dps(input: &Value) -> f64 {
    const SETTLED_ROWS: [i64; 4] = [38, 44, 49, 54];
    let arts = &input["martialArts"];
    let wb = &input["weaponBonus"];
    let mut general = pnum(input, "generalBonus.general");
    if !truthy_key(arts, "yishuige") {
        general -= 0.05;
    }
    if truthy_key(arts, "zhengrengui") {
        general += 0.08;
    }
    match ps(arts, "tiangong") {
        "毒" => general -= 0.005,
        "无" => general -= 0.015,
        _ => {}
    }

    let mut total = 0.0;
    let mut settled: BTreeMap<i64, f64> = BTreeMap::new();
    for row in BUILD_DATA["bamboocut-wind"]["ROTATION"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(skill) = skill_of("bamboocut-wind", str_of(row, "skillName")) else {
            continue;
        };
        if n(row, "count") == 0.0 || str_of(row, "skillName") == "结算" {
            continue;
        }
        let mut bonus = general + n(skill, "extraDamageBonus");
        if is_num(skill, "chargeSkill", 1.0) {
            bonus += pnum(input, "generalBonus.charge");
        }
        if str_of(skill, "weaponType") == "双刀" {
            bonus += n(wb, "dualBlade") + n(wb, "allWeapon");
        } else if str_of(skill, "weaponType") == "绳标" {
            bonus += n(wb, "ropeDart") + n(wb, "allWeapon");
        }
        let attuned = if n(row, "dingyinBonus") > 0.0 {
            pnum(input, "generalBonus.dingyin")
        } else {
            0.0
        };
        let damage = wind_skill(skill, input)
            * (1.0 + bonus)
            * or_num(skill, "correction", 1.0)
            * (1.0 + attuned)
            * n(row, "count");
        total += damage;
        let rn = row.get("row").and_then(Value::as_i64).unwrap_or(0);
        if SETTLED_ROWS.contains(&rn) {
            settled.insert(rn, damage);
        }
    }
    let settlement: f64 = SETTLED_ROWS
        .iter()
        .map(|r| settled.get(r).copied().unwrap_or(0.0))
        .sum::<f64>()
        * 0.3;
    if settlement > 0.0 {
        total += settlement;
    }
    total / 20.8
}

// ── 裂石威 Stonesplit-Might ──────────────────────────────────────────────────

fn might_skill(skill: &Value, input: &Value) -> f64 {
    let s = panel(input);
    let arts = &input["martialArts"];
    let defense = target_of(ps(input, "targetType")).defense;
    let armor = if ps(input, "armorSet") == "飞隼" {
        1.1
    } else {
        1.0
    };
    let talent = if skill.get("special").and_then(Value::as_str) == Some("陌刀天赋") {
        60.0
    } else {
        0.0
    };
    let ganglu = truthy_key(arts, "gangluShaobing");
    let min =
        (n(s, "physicalAttackMin") + talent) * (1.0 + n(skill, "extraMinAttackBonus")) * armor
            - defense
            + if ganglu { 140.0 } else { 0.0 };
    let max = ((n(s, "physicalAttackMax") + talent) * (1.0 + n(skill, "extraMaxAttackBonus")))
        .max(n(s, "physicalAttackMin") + talent)
        * armor
        - defense
        + if ganglu { 280.0 } else { 0.0 };
    let avg = (min + max) * 0.5;
    let pen = (n(s, "physicalPenetration")
        + n(skill, "extraPenetration")
        + if truthy_key(arts, "duanshizhigou") {
            10.0
        } else {
            0.0
        }
        + if truthy_key(arts, "yishuige") {
            10.0
        } else {
            0.0
        })
        / 200.0;
    let corr = or_num(skill, "correction", 1.0);
    let crit = (n(s, "criticalRate") + n(skill, "extraCritRate")).min(0.8)
        + n(s, "directCriticalRate").min(0.2);
    let aff = (n(s, "affinityRate") + n(skill, "extraHuiyiRate")).min(0.4)
        + n(s, "directAffinityRate").min(0.1);
    let p = chances(
        crit,
        aff,
        n(s, "precisionRate").min(1.0),
        str_of(skill, "weaponType") == "陌刀",
    );
    let multipliers = (
        1.0 + n(s, "scratchDamageBonus"),
        1.0 + n(s, "critDamageBonus")
            + if ps(input, "armorSet") == "时雨" {
                0.1
            } else {
                0.0
            }
            + n(skill, "extraCritDamage"),
        1.0 + n(s, "affDamageBonus") + n(skill, "extraHuiyiDamage"),
    );
    let mut total = expected_hit(
        p,
        min,
        avg,
        max,
        n(skill, "multiplier") * (1.0 + pen) * (1.0 + n(s, "physicalDamageBonus")) * corr,
        multipliers,
    );
    let fixed = n(skill, "fixedDamage")
        * (1.0
            + if str_of(skill, "type") == "武器" {
                n(s, "fixedDamageBonus")
            } else {
                0.0
            });
    total += expected_hit(
        p,
        fixed,
        fixed,
        fixed,
        (1.0 + pen) * (1.0 + n(s, "physicalDamageBonus")) * corr,
        multipliers,
    );

    let em = n(skill, "elementMultiplier");
    let weapon_base = 150.7 * (1.0 + n(s, "fixedDamageBonus"));
    let elements = [
        (
            "裂石",
            n(s, "stonesplitAttackMin"),
            n(s, "stonesplitAttackMax"),
            n(s, "stonesplitPenetration"),
            n(s, "stonesplitDamageBonus"),
        ),
        (
            "鸣金",
            n(s, "bellstrikeAttackMin"),
            n(s, "bellstrikeAttackMax"),
            n(s, "bellstrikePenetration"),
            n(s, "bellstrikeDamageBonus"),
        ),
    ];
    for (element, e_min_raw, e_max_raw, e_pen, e_dmg) in elements {
        if !((e_min_raw > 0.0 || e_max_raw > 0.0) && em > 0.0) {
            continue;
        }
        let own = str_of(skill, "attribute") == element;
        let base = if str_of(skill, "type") == "武器" && own {
            weapon_base
        } else {
            0.0
        };
        let e_min = e_min_raw + base;
        let e_max = (e_max_raw + base).max(e_min);
        let scale =
            (if own { em } else { n(skill, "multiplier") }) * (1.0 + e_pen / 200.0) * (1.0 + e_dmg);
        total += expected_hit(p, e_min, (e_min + e_max) * 0.5, e_max, scale, multipliers);
    }
    if (n(s, "wuxiangAttackMin") > 0.0 || n(s, "wuxiangAttackMax") > 0.0) && em > 0.0 {
        let mut e_pen = 0.0;
        let mut e_dmg = 0.0;
        if str_of(skill, "attribute") == "裂石" {
            e_pen = n(s, "stonesplitPenetration");
            e_dmg = n(s, "stonesplitDamageBonus");
        } else if str_of(skill, "attribute") == "鸣金" {
            e_pen = n(s, "bellstrikePenetration");
            e_dmg = n(s, "bellstrikeDamageBonus");
        }
        let scale = (if str_of(skill, "attribute") == "裂石" {
            em
        } else {
            n(skill, "multiplier")
        }) * (1.0 + e_pen / 200.0)
            * (1.0 + e_dmg);
        let (w_min, w_max) = (n(s, "wuxiangAttackMin"), n(s, "wuxiangAttackMax"));
        total += expected_hit(p, w_min, (w_min + w_max) * 0.5, w_max, scale, multipliers);
    }
    total
}

fn might_dps(input: &Value) -> f64 {
    let mut general = pnum(input, "generalBonus.general");
    if truthy_key(&input["martialArts"], "kangzaodafa") {
        general += 0.1;
    }
    let wb = &input["weaponBonus"];
    let mut total = 0.0;
    for row in BUILD_DATA["stonesplit-might"]["ROTATION"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(skill) = skill_of("stonesplit-might", str_of(row, "skillName")) else {
            continue;
        };
        if n(row, "count") == 0.0 {
            continue;
        }
        let mut bonus = general + n(skill, "extraDamageBonus");
        if is_num(skill, "chargeSkill", 1.0) {
            bonus += pnum(input, "generalBonus.charge");
        }
        if str_of(skill, "weaponType") == "陌刀" {
            bonus += n(wb, "modao") + n(wb, "allWeapon");
        } else if str_of(skill, "weaponType") == "枪" {
            bonus += n(wb, "qiang") + n(wb, "allWeapon");
        }
        let attuned = if n(row, "dingyinBonus") > 0.0 {
            pnum(input, "generalBonus.dingyin")
        } else {
            0.0
        };
        total += might_skill(skill, input)
            * (1.0 + bonus)
            * or_num(skill, "correction", 1.0)
            * (1.0 + attuned)
            * n(row, "count");
    }
    total / 28.5
}

// ── 裂石钧 Stonesplit-Scale ──────────────────────────────────────────────────

fn scale_skill(name: &str, skill: &Value, input: &Value) -> f64 {
    let s = panel(input);
    let defense = target_of(ps(input, "targetType")).defense;
    let armor = if ps(input, "armorSet") == "飞隼" {
        1.1
    } else {
        1.0
    };
    let food = truthy(
        input
            .get("buffs")
            .and_then(|b| b.get("gangluShaobing"))
            .unwrap_or(&Value::Null),
    );
    let mut crit_damage = n(skill, "extraCritDamage");
    let mut penetration = n(skill, "extraPenetration");
    let data = &BUILD_DATA["stonesplit-scale"];
    if let Some(throat) = data
        .get("THROAT_PIERCE")
        .and_then(|t| t.get(name))
        .and_then(Value::as_array)
    {
        if !truthy_key(&input["martialArts"], "chuanhoujue") {
            crit_damage -= throat.first().and_then(Value::as_f64).unwrap_or(0.0);
            penetration -= throat.get(1).and_then(Value::as_f64).unwrap_or(0.0);
        }
    }
    if let Some(adaptive) = data
        .get("ADAPTIVE_STEEL")
        .and_then(|t| t.get(name))
        .and_then(Value::as_f64)
    {
        if truthy_key(&input["martialArts"], "yijingyiwu") {
            crit_damage += adaptive;
        }
    }

    let min = n(s, "physicalAttackMin") * (1.0 + n(skill, "extraMinAttackBonus")) * armor - defense
        + if food { 140.0 } else { 0.0 };
    let max = (n(s, "physicalAttackMax") * (1.0 + n(skill, "extraMaxAttackBonus")))
        .max(n(s, "physicalAttackMin"))
        * armor
        - defense
        + if food { 280.0 } else { 0.0 };
    let avg = (min + max) * 0.5;
    let pen = (n(s, "physicalPenetration")
        + penetration
        + if truthy_key(&input["martialArts"], "yishuige") {
            10.0
        } else {
            0.0
        })
        / 200.0;
    let corr = or_num(skill, "correction", 1.0);

    let (crit, aff, precision) = if is_num(skill, "forceCrit", 1.0) {
        (1.0, 0.0, 1.0)
    } else {
        (
            (n(s, "criticalRate") + n(skill, "extraCritRate")).min(0.8)
                + n(s, "directCriticalRate").min(0.2),
            (n(s, "affinityRate") + n(skill, "extraHuiyiRate")).min(0.4)
                + n(s, "directAffinityRate").min(0.1),
            n(s, "precisionRate").min(1.0),
        )
    };
    let p = chances(crit, aff, precision, str_of(skill, "weaponType") == "陌刀");
    let multipliers = (
        1.0 + n(s, "scratchDamageBonus"),
        1.0 + n(s, "critDamageBonus") + crit_damage,
        1.0 + n(s, "affDamageBonus") + n(skill, "extraHuiyiDamage"),
    );
    let physical =
        n(skill, "multiplier") * (1.0 + pen) * (1.0 + n(s, "physicalDamageBonus")) * corr;
    let mut total = expected_hit(p, min, avg, max, physical, multipliers);
    let fixed = n(skill, "fixedDamage")
        * (1.0
            + if str_of(skill, "type") == "武器" {
                n(s, "fixedDamageBonus")
            } else {
                0.0
            });
    total += expected_hit(
        p,
        fixed,
        fixed,
        fixed,
        (1.0 + pen) * (1.0 + n(s, "physicalDamageBonus")) * corr,
        multipliers,
    );

    let em = n(skill, "elementMultiplier");
    let mark =
        if is_num(skill, "yishuigeMark", 1.0) && truthy_key(&input["martialArts"], "yishuige") {
            8.0
        } else {
            0.0
        };
    let weapon_base = 150.7 * (1.0 + n(s, "fixedDamageBonus"));
    if (n(s, "stonesplitAttackMin") > 0.0 || n(s, "stonesplitAttackMax") > 0.0) && em > 0.0 {
        let own = str_of(skill, "attribute") == "裂石";
        let base = if str_of(skill, "type") == "武器" && own {
            weapon_base
        } else {
            0.0
        };
        let e_min = n(s, "stonesplitAttackMin") + base;
        let e_max = (n(s, "stonesplitAttackMax") + base).max(e_min);
        let e_pen = (n(s, "stonesplitPenetration")
            + if own { n(s, "wuxiangPenetration") } else { 0.0 }
            + mark)
            / 200.0
            + 0.06;
        let scale = (if own { em } else { n(skill, "multiplier") })
            * (1.0 + e_pen)
            * (1.0 + n(s, "stonesplitDamageBonus"));
        total += expected_hit(p, e_min, (e_min + e_max) * 0.5, e_max, scale, multipliers);
    }
    if (n(s, "bellstrikeAttackMin") > 0.0 || n(s, "bellstrikeAttackMax") > 0.0) && em > 0.0 {
        let own = str_of(skill, "attribute") == "鸣金";
        let base = if str_of(skill, "type") == "武器" && own {
            weapon_base
        } else {
            0.0
        };
        let e_min = n(s, "bellstrikeAttackMin") + base;
        let e_max = (n(s, "bellstrikeAttackMax") + base).max(e_min);
        let e_pen = (n(s, "bellstrikePenetration")
            + if own { n(s, "wuxiangPenetration") } else { 0.0 }
            + mark)
            / 200.0;
        let scale = (if own { em } else { n(skill, "multiplier") })
            * (1.0 + e_pen)
            * (1.0 + n(s, "bellstrikeDamageBonus"));
        total += expected_hit(p, e_min, (e_min + e_max) * 0.5, e_max, scale, multipliers);
    }
    if (n(s, "wuxiangAttackMin") > 0.0 || n(s, "wuxiangAttackMax") > 0.0) && em > 0.0 {
        let mut e_pen = 0.0;
        let mut e_dmg = 0.0;
        if str_of(skill, "attribute") == "裂石" {
            e_pen = n(s, "stonesplitPenetration") + 12.0 + n(s, "wuxiangPenetration") + mark;
            e_dmg = n(s, "stonesplitDamageBonus");
        } else if str_of(skill, "attribute") == "鸣金" {
            e_pen = n(s, "bellstrikePenetration") + n(s, "wuxiangPenetration") + mark;
            e_dmg = n(s, "bellstrikeDamageBonus");
        }
        let scale = (if str_of(skill, "attribute") == "裂石" {
            em
        } else {
            n(skill, "multiplier")
        }) * (1.0 + e_pen / 200.0)
            * (1.0 + e_dmg);
        let (w_min, w_max) = (n(s, "wuxiangAttackMin"), n(s, "wuxiangAttackMax"));
        total += expected_hit(p, w_min, (w_min + w_max) * 0.5, w_max, scale, multipliers);
    }
    total
}

fn scale_dps(input: &Value) -> f64 {
    let mut general = pnum(input, "generalBonus.general");
    if !truthy_key(&input["martialArts"], "yishuige") {
        general -= 0.05;
    }
    if truthy_key(&input["martialArts"], "zhengrengui") {
        general += 0.08;
    }
    let wb = &input["weaponBonus"];
    let mut total = 0.0;
    for row in BUILD_DATA["stonesplit-scale"]["ROTATION"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let skill_name = str_of(row, "skillName");
        let Some(skill) = skill_of("stonesplit-scale", skill_name) else {
            continue;
        };
        if n(row, "count") == 0.0 {
            continue;
        }
        let mut bonus = general + n(skill, "extraDamageBonus");
        if is_num(skill, "chargeSkill", 1.0) {
            bonus += pnum(input, "generalBonus.charge");
        }
        if str_of(skill, "weaponType") == "陌刀" {
            bonus += n(wb, "modao") + n(wb, "allWeapon");
        } else if str_of(skill, "weaponType") == "横刀" {
            bonus += n(wb, "hengdao") + n(wb, "allWeapon");
        } else if str_of(skill, "weaponType") != "N/A" && !str_of(skill, "weaponType").is_empty() {
            bonus += n(wb, "allWeapon");
        }
        let attuned = if n(row, "dingyinBonus") > 0.0 {
            pnum(input, "generalBonus.dingyin")
        } else {
            0.0
        };
        total += scale_skill(skill_name, skill, input)
            * (1.0 + bonus)
            * or_num(skill, "correction", 1.0)
            * (1.0 + attuned)
            * n(row, "count");
    }
    total / 21.5
}
