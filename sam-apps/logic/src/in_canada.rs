//! Citizenship progress model — exact Rust port of
//! `packages/www/src/app/in-canada/citizenship.ts`.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};

use crate::date::{add_days, format_date, js_local_date, parse_date};

/// `START_DATE` in `citizenship.ts`.
pub const START_DATE: &str = "2025-01-23";
pub const TARGET_DAYS: i64 = 1095;
pub const WINDOW_YEARS: i32 = 5;
pub const PRE_PR_CREDIT_CAP: i64 = 365;
const PROJECTION_HORIZON_DAYS: i64 = 3650;

pub fn start_date() -> NaiveDate {
    parse_date(START_DATE).unwrap()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TravelDays {
    pub away: BTreeSet<NaiveDate>,
    pub travel: BTreeSet<NaiveDate>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CitizenshipProgress {
    pub pre_pr_days: i64,
    pub pre_pr_credit: i64,
    pub pr_days: i64,
    pub total: i64,
    pub remaining: i64,
    pub percent: f64,
}

pub fn parse_travel_days(text: &str) -> TravelDays {
    let mut away = BTreeSet::new();
    let mut travel = BTreeSet::new();
    for line in text.lines() {
        let line = line.trim();
        let Some((date_str, rest)) = line.split_at_checked(10) else {
            continue;
        };
        let Some(date) = parse_date(date_str) else {
            continue;
        };
        let marker = rest.trim();
        if marker.is_empty() {
            away.insert(date);
        } else if marker.eq_ignore_ascii_case("(d)") || marker.eq_ignore_ascii_case("(a)") {
            travel.insert(date);
        }
    }
    for d in &travel {
        away.remove(d);
    }
    TravelDays { away, travel }
}

pub fn window_start(as_of: NaiveDate) -> NaiveDate {
    add_days(
        js_local_date(
            as_of.year() - WINDOW_YEARS,
            as_of.month0() as i32,
            as_of.day(),
        ),
        1,
    )
}

pub fn compute_progress(
    as_of: NaiveDate,
    pr_date: Option<NaiveDate>,
    away: &BTreeSet<NaiveDate>,
) -> CitizenshipProgress {
    let mut day = window_start(as_of).max(start_date());
    let mut pre_pr_days = 0;
    let mut pr_days = 0;
    while day <= as_of {
        if !away.contains(&day) {
            if pr_date.is_some_and(|pr| day >= pr) {
                pr_days += 1;
            } else {
                pre_pr_days += 1;
            }
        }
        day = add_days(day, 1);
    }
    let pre_pr_credit = (pre_pr_days / 2).min(PRE_PR_CREDIT_CAP);
    let total = pre_pr_credit + pr_days;
    CitizenshipProgress {
        pre_pr_days,
        pre_pr_credit,
        pr_days,
        total,
        remaining: (TARGET_DAYS - total).max(0),
        percent: (total as f64 / TARGET_DAYS as f64 * 100.0).min(100.0),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Milestone {
    pub key: &'static str,
    pub label: &'static str,
    pub threshold: i64,
}

pub const MILESTONES: &[Milestone] = &[
    Milestone {
        key: "10",
        label: "10%",
        threshold: 110,
    },
    Milestone {
        key: "20",
        label: "20%",
        threshold: 219,
    },
    Milestone {
        key: "25",
        label: "25%",
        threshold: 274,
    },
    Milestone {
        key: "30",
        label: "30%",
        threshold: 329,
    },
    Milestone {
        key: "33",
        label: "⅓",
        threshold: 365,
    },
    Milestone {
        key: "40",
        label: "40%",
        threshold: 438,
    },
    Milestone {
        key: "50",
        label: "50%",
        threshold: 548,
    },
    Milestone {
        key: "60",
        label: "60%",
        threshold: 657,
    },
    Milestone {
        key: "67",
        label: "⅔",
        threshold: 730,
    },
    Milestone {
        key: "70",
        label: "70%",
        threshold: 767,
    },
    Milestone {
        key: "75",
        label: "75%",
        threshold: 822,
    },
    Milestone {
        key: "80",
        label: "80%",
        threshold: 876,
    },
    Milestone {
        key: "90",
        label: "90%",
        threshold: 986,
    },
    Milestone {
        key: "100",
        label: "Done",
        threshold: 1095,
    },
];

pub fn find_milestone_dates(
    as_of: NaiveDate,
    pr_date: Option<NaiveDate>,
    away: &BTreeSet<NaiveDate>,
) -> BTreeMap<String, Option<NaiveDate>> {
    let mut dates: BTreeMap<String, Option<NaiveDate>> = MILESTONES
        .iter()
        .map(|m| (m.key.to_string(), None))
        .collect();
    let mut pre_pr_days = 0i64;
    let mut pr_days = 0i64;
    let count = |day: NaiveDate, delta: i64, pre: &mut i64, full: &mut i64| {
        if away.contains(&day) {
            return;
        }
        if pr_date.is_some_and(|pr| day >= pr) {
            *full += delta;
        } else {
            *pre += delta;
        }
    };

    let end = add_days(as_of, PROJECTION_HORIZON_DAYS);
    let mut tail = start_date();
    let mut next = 0usize;
    let mut day = start_date();
    while day <= end && next < MILESTONES.len() {
        count(day, 1, &mut pre_pr_days, &mut pr_days);
        let start = window_start(day);
        while tail < start {
            count(tail, -1, &mut pre_pr_days, &mut pr_days);
            tail = add_days(tail, 1);
        }
        let total = (pre_pr_days / 2).min(PRE_PR_CREDIT_CAP) + pr_days;
        while next < MILESTONES.len() && total >= MILESTONES[next].threshold {
            dates.insert(MILESTONES[next].key.to_string(), Some(day));
            next += 1;
        }
        day = add_days(day, 1);
    }
    dates
}

pub fn project_eligibility(
    as_of: NaiveDate,
    pr_date: Option<NaiveDate>,
    away: &BTreeSet<NaiveDate>,
) -> Option<NaiveDate> {
    let mut day = as_of;
    for _ in 0..=PROJECTION_HORIZON_DAYS {
        if compute_progress(day, pr_date, away).total >= TARGET_DAYS {
            return Some(day);
        }
        day = day.succ_opt()?;
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayCounts {
    pub total_days: i64,
    pub days_in_canada: i64,
    pub missing_days_count: i64,
    pub planned_away_count: i64,
}

pub fn count_days_in_canada(today: NaiveDate, away: &BTreeSet<NaiveDate>) -> DayCounts {
    let total_days = (today - start_date()).num_days() + 1;
    let mut missing = 0;
    let mut planned = 0;
    for &d in away {
        if d > today {
            planned += 1;
        } else if d >= start_date() {
            missing += 1;
        }
    }
    DayCounts {
        total_days,
        days_in_canada: total_days - missing,
        missing_days_count: missing,
        planned_away_count: planned,
    }
}

pub fn last_recorded_day(days: &TravelDays) -> Option<NaiveDate> {
    days.away
        .iter()
        .chain(days.travel.iter())
        .next_back()
        .copied()
}

pub fn normalize_missing_lines(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug, Clone)]
pub struct Stop {
    pub key: String,
    pub label: String,
    pub date: Option<NaiveDate>,
}

pub fn build_stops(
    today: NaiveDate,
    pr_date: Option<NaiveDate>,
    away: &BTreeSet<NaiveDate>,
) -> Vec<Stop> {
    let milestone_dates = find_milestone_dates(today, pr_date, away);
    let mut stops = vec![
        Stop {
            key: "today".into(),
            label: "Today".into(),
            date: Some(today),
        },
        Stop {
            key: "pr".into(),
            label: "PR".into(),
            date: pr_date.filter(|pr| *pr >= start_date()),
        },
    ];
    stops.extend(MILESTONES.iter().map(|m| Stop {
        key: m.key.to_string(),
        label: m.label.to_string(),
        date: milestone_dates.get(m.key).copied().flatten(),
    }));
    stops.retain(|s| s.key == "today" || s.date.is_none_or(|d| d >= today));
    stops.sort_by_key(|s| s.date.map_or((1, NaiveDate::MAX), |d| (0, d)));
    stops
}

pub fn format_day_ymd(d: NaiveDate) -> String {
    format_date(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn matches_typescript_reference_vectors() {
        let raw: Value =
            serde_json::from_str(include_str!("../tests/in_canada_vectors.json")).unwrap();
        for case in raw.as_array().unwrap() {
            let as_of = parse_date(&case["asOf"].as_str().unwrap()[..10]).unwrap();
            let pr = case["pr"]
                .as_str()
                .and_then(|s| parse_date(s.get(..10).unwrap_or(s)));
            let away: BTreeSet<NaiveDate> = case["away"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| parse_date(v.as_str().unwrap()).unwrap())
                .collect();
            let p = compute_progress(as_of, pr, &away);
            let exp = &case["progress"];
            assert_eq!(p.pre_pr_days, exp["prePrDays"].as_i64().unwrap(), "{case}");
            assert_eq!(p.pre_pr_credit, exp["prePrCredit"].as_i64().unwrap());
            assert_eq!(p.pr_days, exp["prDays"].as_i64().unwrap());
            assert_eq!(p.total, exp["total"].as_i64().unwrap());
            assert_eq!(p.remaining, exp["remaining"].as_i64().unwrap());
            assert!((p.percent - exp["percent"].as_f64().unwrap()).abs() < 1e-10);
            let dates = find_milestone_dates(as_of, pr, &away);
            for (k, v) in case["milestones"].as_object().unwrap() {
                let got = dates[k].map(format_date);
                assert_eq!(got.as_deref(), v.as_str(), "milestone {k}");
            }
            let expected_eligible = case["eligible"].as_str().and_then(parse_date);
            assert_eq!(project_eligibility(as_of, pr, &away), expected_eligible);
        }
    }

    #[test]
    fn travel_markers_and_window() {
        let days =
            parse_travel_days("2025-03-14 (D)\n2025-03-15\n2025-03-16 (a)\n2025-03-16\nbad\n");
        assert_eq!(days.travel.len(), 2);
        assert_eq!(days.away.len(), 1);
        assert!(days.away.contains(&parse_date("2025-03-15").unwrap()));
        assert_eq!(
            format_date(window_start(parse_date("2025-01-23").unwrap())),
            "2020-01-24"
        );
        assert_eq!(
            format_date(window_start(parse_date("2024-03-01").unwrap())),
            "2019-03-02"
        );
    }
}
