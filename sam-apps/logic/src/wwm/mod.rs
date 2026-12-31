pub mod common;
pub mod formulas;
pub mod model;
pub mod payoff;
pub mod types;

pub const GEAR_TRACKER_APP_ID: &str = "wwm-gear-tracker";

#[cfg(test)]
mod tests {
    use super::common::BUILD_DATA;
    use super::model::{build_by_id, build_input, evaluate};
    use serde_json::Value;
    use std::collections::BTreeMap;

    #[test]
    fn all_618_formula_vectors_match_typescript() {
        let vectors: Value = serde_json::from_str(include_str!("data/test_vectors.json")).unwrap();
        let arr = vectors.as_array().unwrap();
        assert_eq!(arr.len(), 618);
        for vec in arr {
            let id = vec["build"].as_str().unwrap();
            let info = build_by_id(id);
            let overrides: BTreeMap<String, f64> = vec["overrides"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v.as_f64().unwrap()))
                .collect();
            let input = if overrides.is_empty() {
                BUILD_DATA[info.id]["PRESET"].clone()
            } else {
                build_input(info, Some(&overrides))
            };
            let got = super::formulas::compute_build_dps(info.id, &input);
            let expected = vec["expected"].as_f64().unwrap();
            let rel = (got - expected).abs() / expected.abs().max(1.0);
            assert!(
                rel < 1e-12,
                "build {id} case {}: got {got}, expected {expected} (rel {rel})",
                vec["label"]
            );
            let r = evaluate(info, &input, 100);
            assert!(r.dps.is_finite() && r.graduation_rate.is_finite());
        }
    }
}

#[cfg(test)]
mod doc_tests {
    use super::payoff::*;
    use super::types::*;

    #[test]
    fn normalize_and_payoff_works() {
        let mut doc = empty_document();
        for (i, slot) in GEAR_SLOTS.iter().enumerate() {
            doc.gears.push(StoredGear {
                id: format!("g{i}"),
                name: format!("{slot} 1"),
                slot: slot.to_string(),
                affix_count: 5,
                affixes: vec![
                    RolledAffix {
                        id: format!("r{i}a"),
                        affix: "最大外功攻击".into(),
                        value: "+90.6".into(),
                    },
                    RolledAffix {
                        id: format!("r{i}b"),
                        affix: "会心率".into(),
                        value: "+5.2%".into(),
                    },
                    RolledAffix {
                        id: format!("r{i}c"),
                        affix: "最小外功攻击".into(),
                        value: "".into(),
                    },
                ],
            });
            doc.sets[0].worn.push(format!("g{i}"));
            doc.sets[0].target.insert(
                slot.to_string(),
                vec!["最大外功攻击".into(), "会心率".into()],
            );
        }
        let norm = normalize_document(&document_to_json(&doc));
        assert_eq!(norm.sets.len(), 1);
        assert_eq!(norm.gears.len(), 8);
        let view = set_view(&norm, active_set(&norm));
        assert_eq!(set_stats(&view).filled, 16);
        let dps = current_dps(&view);
        assert!(dps.dps > 0.0);
        let t0 = std::time::Instant::now();
        let payoffs = worn_affix_payoffs(&view);
        eprintln!("worn_affix_payoffs took {:?}", t0.elapsed());
        assert_eq!(payoffs.len(), 24);
        assert!(!affix_marginals(&view).is_empty());
        let swapped = wear_change(
            &view,
            &view.gears[0].affixes,
            &worn_in(&view, &view.gears[0].slot),
        );
        assert!(swapped.percent.is_finite());
    }
}
