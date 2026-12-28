pub mod charts;
pub mod fire;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};

use crate::date::{
    end_of_current_month, format_date, iso_to_local_input_value, month_bucket, parse_date,
    parse_js_datetime_iso, today, today_iso,
};

pub fn de_num<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    use serde::de::Error;
    match Value::deserialize(deserializer)? {
        Value::Number(n) => n.as_f64().ok_or_else(|| D::Error::custom("invalid number")),
        Value::String(s) => s.parse().map_err(D::Error::custom),
        Value::Null => Ok(0.0),
        other => Err(D::Error::custom(format!("expected number, got {other}"))),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Expense {
    pub id: String,
    #[serde(default)]
    pub user_id: String,
    pub name: String,
    pub category: String,
    #[serde(deserialize_with = "de_num")]
    pub amount: f64,
    pub date: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Income {
    pub id: String,
    #[serde(default)]
    pub user_id: String,
    pub name: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(deserialize_with = "de_num")]
    pub amount: f64,
    pub date: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Currency {
    CAD,
    USD,
}

impl Currency {
    pub fn as_str(self) -> &'static str {
        match self {
            Currency::CAD => "CAD",
            Currency::USD => "USD",
        }
    }

    pub fn from_str_loose(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "CAD" => Some(Currency::CAD),
            "USD" => Some(Currency::USD),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Investment {
    pub id: String,
    #[serde(default)]
    pub user_id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub currency: Currency,
    #[serde(deserialize_with = "de_num")]
    pub total_cost: f64,
    #[serde(deserialize_with = "de_num")]
    pub total_market_value: f64,
    #[serde(deserialize_with = "de_num")]
    pub exchange_rate: f64,
    pub updated_at: String,
    #[serde(default)]
    pub created_at: String,
}

impl Investment {
    pub fn cad_value(&self) -> f64 {
        self.total_market_value * self.exchange_rate
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvestmentSnapshot {
    pub id: String,
    #[serde(default)]
    pub user_id: String,
    pub investment_id: String,
    #[serde(deserialize_with = "de_num")]
    pub total_cost: f64,
    #[serde(deserialize_with = "de_num")]
    pub total_market_value: f64,
    #[serde(deserialize_with = "de_num")]
    pub exchange_rate: f64,
    pub recorded_at: String,
    #[serde(default)]
    pub created_at: String,
}

impl InvestmentSnapshot {
    pub fn cad_value(&self) -> f64 {
        self.total_market_value * self.exchange_rate
    }
}

pub fn format_cad(value: f64) -> String {
    if !value.is_finite() {
        return "—".to_string();
    }
    let negative = value < 0.0 && value != 0.0;
    let cents = (value.abs() * 100.0).round() / 100.0;
    let formatted = format!("{cents:.2}");
    let (int_part, frac_part) = formatted
        .split_once('.')
        .unwrap_or((formatted.as_str(), "00"));
    let mut grouped = String::new();
    for (i, ch) in int_part.chars().enumerate() {
        if i > 0 && (int_part.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}{grouped}.{frac_part}", if negative { "-$" } else { "$" })
}

fn compact_unit(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{}", rounded.round() as i64)
    } else {
        format!("{rounded:.1}")
    }
}

pub fn format_cad_compact(value: f64) -> String {
    if !value.is_finite() {
        return "—".to_string();
    }
    let prefix = if value < 0.0 { "-$" } else { "$" };
    let a = value.abs();
    let body = if a < 1_000.0 {
        compact_unit(a)
    } else if a < 1_000_000.0 {
        format!("{}K", compact_unit(a / 1_000.0))
    } else if a < 1_000_000_000.0 {
        format!("{}M", compact_unit(a / 1_000_000.0))
    } else {
        format!("{}B", compact_unit(a / 1_000_000_000.0))
    };
    format!("{prefix}{body}")
}

pub fn js_number(text: &str) -> f64 {
    let t = text.trim();
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    if t.starts_with("0x") || t.starts_with("0X") {
        return i64::from_str_radix(&t[2..], 16)
            .map(|v| v as f64)
            .unwrap_or(f64::NAN);
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

pub fn strip_commas(value: &str) -> String {
    value.replace(',', "")
}

pub fn parse_non_neg_float(value: &str) -> Option<f64> {
    let n = js_number(&strip_commas(value));
    if n.is_finite() && n >= 0.0 {
        Some(n)
    } else {
        None
    }
}

pub fn parse_pos_float(value: &str) -> Option<f64> {
    let n = js_number(&strip_commas(value));
    if n.is_finite() && n > 0.0 {
        Some(n)
    } else {
        None
    }
}

pub fn date_in_range(date_str: &str, start: NaiveDate, end: NaiveDate) -> bool {
    parse_date(date_str).is_some_and(|d| d >= start && d <= end)
}

pub fn friendly_mutation_error(message: &str) -> String {
    let lower = message.to_lowercase();
    if message.contains("42501") || lower.contains("row-level security") || lower.contains("policy")
    {
        "Access denied — your account is not on the whitelist.".to_string()
    } else {
        message.to_string()
    }
}

pub fn split_pasted_rows(text: &str) -> Vec<Vec<String>> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let sep = if line.contains('\t') { '\t' } else { ',' };
            line.split(sep).map(|c| c.trim().to_string()).collect()
        })
        .collect()
}

/// Insertion-ordered pair counts so tie-breaking matches JS `Map` iteration.
pub fn build_pairing<T>(
    rows: &[T],
    from: impl Fn(&T) -> Option<&str>,
    to: impl Fn(&T) -> Option<&str>,
) -> Vec<(String, String)> {
    let mut counts: Vec<(String, Vec<(String, usize)>)> = Vec::new();
    for row in rows {
        let key = from(row).unwrap_or("").trim().to_lowercase();
        let value = to(row).unwrap_or("").trim().to_string();
        if key.is_empty() || value.is_empty() {
            continue;
        }
        let slot = match counts.iter_mut().find(|(k, _)| *k == key) {
            Some((_, slot)) => slot,
            None => {
                counts.push((key.clone(), Vec::new()));
                &mut counts.last_mut().unwrap().1
            }
        };
        if let Some(entry) = slot.iter_mut().find(|(v, _)| *v == value) {
            entry.1 += 1;
        } else {
            slot.push((value, 1));
        }
    }
    let mut out = Vec::new();
    for (key, by_value) in counts {
        let mut best = "";
        let mut best_count = 0;
        for (value, count) in &by_value {
            if *count > best_count {
                best = value;
                best_count = *count;
            }
        }
        out.push((key, best.to_string()));
    }
    out
}

pub fn pairing_get<'a>(pairing: &'a [(String, String)], key: &str) -> Option<&'a str> {
    let key = key.trim().to_lowercase();
    pairing
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.as_str())
}

pub fn paired_fill(
    pairing: &[(String, String)],
    next: &str,
    current: &str,
    current_is_auto_filled: bool,
) -> Option<String> {
    if !current.trim().is_empty() && !current_is_auto_filled {
        return None;
    }
    pairing_get(pairing, next).map(str::to_string)
}

pub fn sorted_unique(values: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    for v in values {
        if !v.trim().is_empty() {
            seen.insert(v);
        }
    }
    seen.into_iter().collect()
}

pub fn matches_search(fields: &[String], query: &str) -> bool {
    let terms: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    if terms.is_empty() {
        return true;
    }
    let haystack = fields.join("\n").to_lowercase();
    terms.iter().all(|t| haystack.contains(t))
}

#[derive(Debug, Clone)]
pub struct Draft {
    pub name: String,
    pub category_or_source: String,
    pub amount: String,
    pub date: String,
    pub notes: String,
    pub auto_filled: Option<bool>, // true => category/source was autofilled, false => name was
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            name: String::new(),
            category_or_source: String::new(),
            amount: String::new(),
            date: today_iso(),
            notes: String::new(),
            auto_filled: None,
        }
    }
}

impl Draft {
    pub fn with_first(&self, first: &str, pairing_first_to_second: &[(String, String)]) -> Self {
        let fill = paired_fill(
            pairing_first_to_second,
            first,
            &self.category_or_source,
            self.auto_filled == Some(true),
        );
        match fill {
            Some(second) => Self {
                name: first.to_string(),
                category_or_source: second,
                auto_filled: Some(true),
                ..self.clone()
            },
            None => Self {
                name: first.to_string(),
                auto_filled: if self.auto_filled == Some(false) {
                    None
                } else {
                    self.auto_filled
                },
                ..self.clone()
            },
        }
    }

    pub fn with_second(&self, second: &str, pairing_second_to_first: &[(String, String)]) -> Self {
        let fill = paired_fill(
            pairing_second_to_first,
            second,
            &self.name,
            self.auto_filled == Some(false),
        );
        match fill {
            Some(first) => Self {
                category_or_source: second.to_string(),
                name: first,
                auto_filled: Some(false),
                ..self.clone()
            },
            None => Self {
                category_or_source: second.to_string(),
                auto_filled: if self.auto_filled == Some(true) {
                    None
                } else {
                    self.auto_filled
                },
                ..self.clone()
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for BulkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Line {}: {}", self.line, self.message)
    }
}

#[derive(Debug, Clone)]
pub struct BulkExpenseRow {
    pub name: String,
    pub category: String,
    pub amount: f64,
    pub date: String,
    pub notes: Option<String>,
}

pub fn parse_bulk_expenses(text: &str) -> Result<Vec<BulkExpenseRow>, BulkError> {
    let mut out = Vec::new();
    for (i, cells) in split_pasted_rows(text).into_iter().enumerate() {
        let cell = |idx: usize| cells.get(idx).cloned().unwrap_or_default();
        let (date, name, category, amount_str, notes) =
            (cell(0), cell(1), cell(2), cell(3), cell(4));
        let amount = parse_non_neg_float(&amount_str);
        if date.is_empty() || name.is_empty() || category.is_empty() || amount.is_none() {
            return Err(BulkError {
                line: i + 1,
                message: "need date, name, category, amount (≥ 0).".into(),
            });
        }
        out.push(BulkExpenseRow {
            name,
            category,
            amount: amount.unwrap_or(0.0),
            date,
            notes: if notes.is_empty() { None } else { Some(notes) },
        });
    }
    Ok(out)
}

impl BulkExpenseRow {
    pub fn to_json(&self, user_id: &str) -> Value {
        json!({ "user_id": user_id, "name": self.name, "category": self.category, "amount": self.amount, "date": self.date, "notes": self.notes })
    }
}

#[derive(Debug, Clone)]
pub struct BulkIncomeRow {
    pub name: String,
    pub source: Option<String>,
    pub amount: f64,
    pub date: String,
    pub notes: Option<String>,
}

pub fn parse_bulk_incomes(text: &str) -> Result<Vec<BulkIncomeRow>, BulkError> {
    let mut out = Vec::new();
    for (i, cells) in split_pasted_rows(text).into_iter().enumerate() {
        let cell = |idx: usize| cells.get(idx).cloned().unwrap_or_default();
        let (date, name, source, amount_str, notes) = (cell(0), cell(1), cell(2), cell(3), cell(4));
        let amount = parse_non_neg_float(&amount_str);
        if date.is_empty() || name.is_empty() || amount.is_none() {
            return Err(BulkError {
                line: i + 1,
                message: "need date, name, and amount (≥ 0).".into(),
            });
        }
        out.push(BulkIncomeRow {
            name,
            source: if source.is_empty() {
                None
            } else {
                Some(source)
            },
            amount: amount.unwrap_or(0.0),
            date,
            notes: if notes.is_empty() { None } else { Some(notes) },
        });
    }
    Ok(out)
}

impl BulkIncomeRow {
    pub fn to_json(&self, user_id: &str) -> Value {
        json!({ "user_id": user_id, "name": self.name, "source": self.source, "amount": self.amount, "date": self.date, "notes": self.notes })
    }
}

#[derive(Debug, Clone)]
pub struct BulkInvestmentRow {
    pub name: String,
    pub kind: String,
    pub currency: Currency,
    pub total_cost: f64,
    pub total_market_value: f64,
    pub exchange_rate: f64,
    pub updated_at: String,
}

pub fn parse_bulk_investments(text: &str) -> Result<Vec<BulkInvestmentRow>, BulkError> {
    let mut out = Vec::new();
    for (i, cells) in split_pasted_rows(text).into_iter().enumerate() {
        let cell = |idx: usize| cells.get(idx).cloned().unwrap_or_default();
        let currency = Currency::from_str_loose(&cell(2));
        let Some(currency) = currency else {
            return Err(BulkError {
                line: i + 1,
                message: "currency must be CAD or USD.".into(),
            });
        };
        let cost = parse_non_neg_float(&cell(3));
        let mv = parse_non_neg_float(&cell(4));
        let fx = if currency == Currency::CAD {
            Some(1.0)
        } else {
            parse_pos_float(&cell(5))
        };
        if cell(0).is_empty()
            || cell(1).is_empty()
            || cost.is_none()
            || mv.is_none()
            || fx.is_none()
        {
            return Err(BulkError { line: i + 1, message: "need name, type, currency, total_cost (≥ 0), total_market_value (≥ 0), exchange_rate (> 0).".into() });
        }
        let Some(updated_at) = parse_js_datetime_iso(&cell(6)) else {
            return Err(BulkError {
                line: i + 1,
                message: "invalid updated_at.".into(),
            });
        };
        out.push(BulkInvestmentRow {
            name: cell(0),
            kind: cell(1),
            currency,
            total_cost: cost.unwrap_or(0.0),
            total_market_value: mv.unwrap_or(0.0),
            exchange_rate: fx.unwrap_or(1.0),
            updated_at,
        });
    }
    Ok(out)
}

impl BulkInvestmentRow {
    pub fn to_json(&self, user_id: &str) -> Value {
        json!({ "user_id": user_id, "name": self.name, "type": self.kind, "currency": self.currency.as_str(), "total_cost": self.total_cost, "total_market_value": self.total_market_value, "exchange_rate": self.exchange_rate, "updated_at": self.updated_at })
    }
}

#[derive(Debug, Clone)]
pub struct BulkSnapshotRow {
    pub total_cost: f64,
    pub total_market_value: f64,
    pub exchange_rate: f64,
    pub recorded_at: String,
}

pub fn parse_bulk_snapshots(text: &str) -> Result<Vec<BulkSnapshotRow>, BulkError> {
    let mut out = Vec::new();
    for (i, cells) in split_pasted_rows(text).into_iter().enumerate() {
        let cell = |idx: usize| cells.get(idx).cloned().unwrap_or_default();
        let cost = parse_non_neg_float(&cell(1));
        let mv = parse_non_neg_float(&cell(2));
        let fx = parse_pos_float(&cell(3));
        if cell(0).is_empty() || cost.is_none() || mv.is_none() || fx.is_none() {
            return Err(BulkError { line: i + 1, message: "need recorded_at, total_cost (≥ 0), total_market_value (≥ 0), exchange_rate (> 0).".into() });
        }
        let Some(recorded_at) = parse_js_datetime_iso(&cell(0)) else {
            return Err(BulkError {
                line: i + 1,
                message: "invalid recorded_at.".into(),
            });
        };
        out.push(BulkSnapshotRow {
            total_cost: cost.unwrap_or(0.0),
            total_market_value: mv.unwrap_or(0.0),
            exchange_rate: fx.unwrap_or(1.0),
            recorded_at,
        });
    }
    Ok(out)
}

impl BulkSnapshotRow {
    pub fn to_json(&self, user_id: &str, investment_id: &str) -> Value {
        json!({ "user_id": user_id, "investment_id": investment_id, "total_cost": self.total_cost, "total_market_value": self.total_market_value, "exchange_rate": self.exchange_rate, "recorded_at": self.recorded_at })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangePreset {
    Month,
    M3,
    M6,
    M12,
    Ytd,
    All,
    Custom,
}

impl RangePreset {
    pub fn label(self) -> &'static str {
        match self {
            RangePreset::Month => "Month",
            RangePreset::M3 => "3M",
            RangePreset::M6 => "6M",
            RangePreset::M12 => "12M",
            RangePreset::Ytd => "YTD",
            RangePreset::All => "All",
            RangePreset::Custom => "Custom",
        }
    }

    pub fn tile_label(self) -> &'static str {
        match self {
            RangePreset::Month => "this month",
            RangePreset::All => "all",
            RangePreset::Custom => "custom",
            _ => self.label(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeRange {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub preset: RangePreset,
}

pub fn range_from_preset(preset: RangePreset, all_start: NaiveDate) -> TimeRange {
    let end = if preset == RangePreset::Month {
        end_of_current_month()
    } else {
        today()
    };
    let start = match preset {
        RangePreset::All => all_start,
        RangePreset::Ytd => NaiveDate::from_ymd_opt(end.year(), 1, 1).unwrap_or(end),
        RangePreset::Month => NaiveDate::from_ymd_opt(end.year(), end.month(), 1).unwrap_or(end),
        RangePreset::M3 => sub_months(end, 2),
        RangePreset::M6 => sub_months(end, 5),
        RangePreset::M12 | RangePreset::Custom => sub_months(end, 11),
    };
    TimeRange { start, end, preset }
}

fn sub_months(end: NaiveDate, back: u32) -> NaiveDate {
    crate::date::js_local_date(end.year(), end.month0() as i32 - back as i32, 1)
}

pub fn to_iso_date(d: NaiveDate) -> String {
    format_date(d)
}

pub fn in_ids_query(ids: &[String]) -> String {
    format!(
        "in.({})",
        ids.iter()
            .map(|id| format!("\"{}\"", id.replace('"', "")))
            .collect::<Vec<_>>()
            .join(",")
    )
}

pub fn investment_bulk_preview_fields(row: &BulkInvestmentRow) -> [String; 8] {
    [
        row.name.clone(),
        row.kind.clone(),
        row.currency.as_str().to_string(),
        row.total_cost.to_string(),
        row.total_market_value.to_string(),
        row.exchange_rate.to_string(),
        format_cad(row.total_market_value * row.exchange_rate),
        iso_to_local_input_value(&row.updated_at).replace('T', " "),
    ]
}

pub fn month_of(date: &str) -> String {
    month_bucket(date)
}
