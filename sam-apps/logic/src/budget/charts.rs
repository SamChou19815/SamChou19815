//! Pure data series for the Dashboard charts and monthly summary, mirroring
//! `Charts.tsx` and `Dashboard.tsx`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Datelike, NaiveDate};

use crate::budget::{date_in_range, Expense, Income, Investment, InvestmentSnapshot, TimeRange};
use crate::date::{format_date, iso_to_local_datetime, month_bucket, months_between, parse_date};

pub const PALETTE: [&str; 10] = [
    "#3b82f6", "#ef4444", "#10b981", "#f59e0b", "#8b5cf6", "#ec4899", "#14b8a6", "#f97316",
    "#6366f1", "#84cc16",
];
pub const INCOME_PALETTE: [&str; 6] = [
    "#10b981", "#14b8a6", "#22c55e", "#06b6d4", "#84cc16", "#0ea5e9",
];
pub const EXPENSE_PALETTE: [&str; 6] = [
    "#ef4444", "#f97316", "#f59e0b", "#ec4899", "#dc2626", "#a855f7",
];
pub const NO_SOURCE: &str = "(no source)";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonthlyTotal {
    pub month: &'static str,
    pub income: f64,
    pub expense: f64,
    pub net: f64,
}

pub fn compute_monthly_totals(
    range: TimeRange,
    incomes: &[Income],
    expenses: &[Expense],
) -> Vec<(String, f64, f64, f64)> {
    let months = months_between(range.start, range.end);
    let mut income_by: HashMap<String, f64> = HashMap::new();
    let mut expense_by: HashMap<String, f64> = HashMap::new();
    for i in incomes {
        *income_by.entry(month_bucket(&i.date)).or_insert(0.0) += i.amount;
    }
    for e in expenses {
        *expense_by.entry(month_bucket(&e.date)).or_insert(0.0) += e.amount;
    }
    months
        .into_iter()
        .map(|m| {
            let inc = income_by.get(&m).copied().unwrap_or(0.0);
            let exp = expense_by.get(&m).copied().unwrap_or(0.0);
            (m, inc, exp, inc - exp)
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpenseTier {
    Big,
    Regular,
    Other,
}

impl ExpenseTier {
    pub fn label(self) -> &'static str {
        match self {
            ExpenseTier::Big => "big",
            ExpenseTier::Regular => "regular",
            ExpenseTier::Other => "other",
        }
    }

    pub fn of(category: &str) -> Self {
        match category.to_lowercase().as_str() {
            "rent" | "travel" => ExpenseTier::Big,
            "grocery" | "dining" | "transportation" | "utility" => ExpenseTier::Regular,
            _ => ExpenseTier::Other,
        }
    }
}

pub struct CategoryMonthSeries {
    pub months: Vec<String>,
    pub series: Vec<(String, Vec<f64>)>,
}

pub fn monthly_expense_by_category(
    range: TimeRange,
    expenses: &[Expense],
    tier: ExpenseTier,
) -> CategoryMonthSeries {
    let months = months_between(range.start, range.end);
    let month_set: BTreeSet<&str> = months.iter().map(String::as_str).collect();
    let cats: BTreeSet<String> = expenses
        .iter()
        .filter(|e| month_set.contains(month_bucket(&e.date).as_str()))
        .map(|e| e.category.clone())
        .filter(|c| ExpenseTier::of(c) == tier)
        .collect();
    let series = cats
        .into_iter()
        .map(|cat| {
            let values = months
                .iter()
                .map(|m| {
                    expenses
                        .iter()
                        .filter(|e| month_bucket(&e.date) == *m && e.category == cat)
                        .map(|e| e.amount)
                        .sum()
                })
                .collect();
            (cat, values)
        })
        .collect();
    CategoryMonthSeries { months, series }
}

pub fn cash_flow_series(
    range: TimeRange,
    incomes: &[Income],
    expenses: &[Expense],
) -> (Vec<String>, Vec<f64>) {
    let months = months_between(range.start, range.end);
    let mut income_by: HashMap<String, f64> = HashMap::new();
    let mut expense_by: HashMap<String, f64> = HashMap::new();
    for i in incomes {
        *income_by.entry(month_bucket(&i.date)).or_insert(0.0) += i.amount;
    }
    for e in expenses {
        *expense_by.entry(month_bucket(&e.date)).or_insert(0.0) += e.amount;
    }
    let start_all = NaiveDate::from_ymd_opt(2000, 1, 1).unwrap_or(range.start);
    let all_months = months_between(start_all, range.end);
    let mut running = 0.0;
    let mut map: HashMap<String, f64> = HashMap::new();
    for m in all_months {
        running +=
            income_by.get(&m).copied().unwrap_or(0.0) - expense_by.get(&m).copied().unwrap_or(0.0);
        map.insert(m, running);
    }
    let values = months
        .iter()
        .map(|m| map.get(m).copied().unwrap_or(0.0))
        .collect();
    (months, values)
}

pub fn investment_value_series(
    range: TimeRange,
    snapshots: &[InvestmentSnapshot],
    investments: &[Investment],
) -> (Vec<String>, Vec<f64>) {
    let months = months_between(range.start, range.end);
    let mut by_inv: HashMap<&str, Vec<&InvestmentSnapshot>> = HashMap::new();
    for s in snapshots {
        by_inv.entry(s.investment_id.as_str()).or_default().push(s);
    }
    for list in by_inv.values_mut() {
        list.sort_by(|a, b| {
            let da = iso_to_local_datetime(&a.recorded_at);
            let db = iso_to_local_datetime(&b.recorded_at);
            da.cmp(&db).then_with(|| a.recorded_at.cmp(&b.recorded_at))
        });
    }
    let values = months
        .iter()
        .map(|m| {
            let end = crate::date::month_end_from_key(m);
            let Some(end) = end else { return 0.0 };
            investments
                .iter()
                .map(|inv| {
                    by_inv
                        .get(inv.id.as_str())
                        .and_then(|list| {
                            list.iter().rev().find(|s| {
                                iso_to_local_datetime(&s.recorded_at)
                                    .map(|dt| dt.date() <= end)
                                    .unwrap_or(false)
                            })
                        })
                        .map(|s| s.cad_value())
                        .unwrap_or(0.0)
                })
                .sum()
        })
        .collect();
    (months, values)
}

fn bucket_sum_pair(pairs: impl Iterator<Item = (String, f64)>) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    for (k, v) in pairs {
        if let Some(entry) = out.iter_mut().find(|(name, _)| *name == k) {
            entry.1 += v;
        } else {
            out.push((k, v));
        }
    }
    out.into_iter().filter(|(_, v)| *v > 0.0).collect()
}

pub fn income_by_source(range: TimeRange, incomes: &[Income]) -> Vec<(String, f64)> {
    let months: BTreeSet<String> = months_between(range.start, range.end).into_iter().collect();
    bucket_sum_pair(
        incomes
            .iter()
            .filter(|i| months.contains(&month_bucket(&i.date)))
            .map(|i| {
                (
                    i.source.clone().unwrap_or_else(|| NO_SOURCE.to_string()),
                    i.amount,
                )
            }),
    )
}

pub fn expenses_by_category(range: TimeRange, expenses: &[Expense]) -> Vec<(String, f64)> {
    let months: BTreeSet<String> = months_between(range.start, range.end).into_iter().collect();
    bucket_sum_pair(
        expenses
            .iter()
            .filter(|e| months.contains(&month_bucket(&e.date)))
            .map(|e| (e.category.clone(), e.amount)),
    )
}

pub fn allocation_by_type(investments: &[Investment]) -> Vec<(String, f64)> {
    bucket_sum_pair(
        investments
            .iter()
            .map(|inv| (inv.kind.clone(), inv.cad_value())),
    )
}

pub fn category_yearly_monthly_averages(
    expenses: &[Expense],
    now: NaiveDate,
) -> HashMap<String, f64> {
    let mut totals: HashMap<String, f64> = HashMap::new();
    for e in expenses {
        let year = e.date.get(..4).unwrap_or("");
        *totals
            .entry(format!("{year}|{}", e.category))
            .or_insert(0.0) += e.amount;
    }
    totals
        .into_iter()
        .map(|(key, total)| {
            let year: i32 = key.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0);
            let months = if year == now.year() { now.month() } else { 12 } as f64;
            (key, total / months.max(1.0))
        })
        .collect()
}

pub fn earliest_data_month(
    incomes: &[Income],
    expenses: &[Expense],
    snapshots: &[InvestmentSnapshot],
) -> NaiveDate {
    let mut earliest = crate::date::today();
    for d in incomes
        .iter()
        .map(|i| i.date.as_str())
        .chain(expenses.iter().map(|e| e.date.as_str()))
    {
        if let Some(d) = parse_date(d) {
            if d < earliest {
                earliest = d;
            }
        }
    }
    for s in snapshots {
        if let Some(dt) = iso_to_local_datetime(&s.recorded_at) {
            if dt.date() < earliest {
                earliest = dt.date();
            }
        }
    }
    earliest.with_day(1).unwrap_or(earliest)
}

pub fn range_stats(
    range: TimeRange,
    incomes: &[Income],
    expenses: &[Expense],
    investments: &[Investment],
) -> (f64, f64, f64, f64) {
    let range_income: f64 = incomes
        .iter()
        .filter(|i| date_in_range(&i.date, range.start, range.end))
        .map(|i| i.amount)
        .sum();
    let range_expense: f64 = expenses
        .iter()
        .filter(|e| date_in_range(&e.date, range.start, range.end))
        .map(|e| e.amount)
        .sum();
    let invest: f64 = investments.iter().map(Investment::cad_value).sum();
    (
        range_income,
        range_expense,
        range_income - range_expense,
        invest,
    )
}

pub fn month_label_short(key: &str) -> String {
    key.to_string()
}

pub fn date_str_key(d: NaiveDate) -> String {
    format_date(d)
}

pub fn _unused_btree(_: BTreeMap<String, f64>) {}
