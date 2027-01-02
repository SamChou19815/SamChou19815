use crate::supa::{SessionCache, ensure_session, rest, rest_paginated, url_encode};
use exact_app::{Error, State};
use exact_types::{
    BudgetEditItem, BudgetOverview, BulkPreview, ChoiceOption, ExpenseRow, FireInputs, FireResult,
    IncomeRow, InvestmentRow, McBandRow, McResultView, MonthTotalRow, NamedAmountRow, SaveReply,
    SimYearRow, SnapshotRow,
};
use sam_logic::budget::charts::{
    allocation_by_type, compute_monthly_totals, earliest_data_month, expenses_by_category,
    income_by_source, month_label_short, range_stats,
};
use sam_logic::budget::fire::{
    clamp_horizon, compute_defaults, first_withdraw_year, format_years, monte_carlo_simulate,
    num_or, real_return, round2, simulate, years_to_reach, McInput, Phase,
};
use sam_logic::budget::{
    format_cad, format_cad_compact, friendly_mutation_error, in_ids_query, parse_bulk_expenses,
    parse_bulk_incomes, parse_bulk_investments, parse_bulk_snapshots, parse_non_neg_float,
    parse_pos_float, range_from_preset, Currency, Expense, Income, Investment,
    InvestmentSnapshot, RangePreset, TimeRange,
};
use sam_logic::date::{format_date, format_local_datetime, now_local_input_value, parse_date, today};
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Default, Clone)]
pub struct BudgetCache {
    pub loaded: bool,
    pub expenses: Vec<Expense>,
    pub incomes: Vec<Income>,
    pub investments: Vec<Investment>,
    pub snapshots: Vec<InvestmentSnapshot>,
}

async fn fetch_all_into(cache: &State<SessionCache>, store: &State<BudgetCache>) -> Result<(), Error> {
    let (exp, inc, inv, snap) = exact_app::join!(
        rest_paginated(cache, "/rest/v1/expenses?select=*&order=date.desc"),
        rest_paginated(cache, "/rest/v1/incomes?select=*&order=date.desc"),
        rest_paginated(cache, "/rest/v1/investments?select=*&order=updated_at.desc"),
        rest_paginated(cache, "/rest/v1/investment_snapshots?select=*&order=recorded_at.desc"),
    );
    let expenses: Vec<Expense> = serde_json::from_value(Value::Array(exp?))
        .map_err(|e| Error::code("E_BUDGET_PARSE", format!("expenses: {e}")))?;
    let incomes: Vec<Income> = serde_json::from_value(Value::Array(inc?))
        .map_err(|e| Error::code("E_BUDGET_PARSE", format!("incomes: {e}")))?;
    let investments: Vec<Investment> = serde_json::from_value(Value::Array(inv?))
        .map_err(|e| Error::code("E_BUDGET_PARSE", format!("investments: {e}")))?;
    let snapshots: Vec<InvestmentSnapshot> = serde_json::from_value(Value::Array(snap?))
        .map_err(|e| Error::code("E_BUDGET_PARSE", format!("investment_snapshots: {e}")))?;
    store.set(BudgetCache {
        loaded: true,
        expenses,
        incomes,
        investments,
        snapshots,
    });
    Ok(())
}

pub fn preset_from_key(key: &str) -> RangePreset {
    match key {
        "month" => RangePreset::Month,
        "3m" => RangePreset::M3,
        "6m" => RangePreset::M6,
        "12m" => RangePreset::M12,
        "ytd" => RangePreset::Ytd,
        "custom" => RangePreset::Custom,
        _ => RangePreset::All,
    }
}

pub fn resolve_range(c: &BudgetCache, preset_key: &str, custom_start: &str, custom_end: &str) -> TimeRange {
    let all_start = earliest_data_month(&c.incomes, &c.expenses, &c.snapshots);
    let preset = preset_from_key(preset_key);
    let mut range = range_from_preset(preset, all_start);
    if preset == RangePreset::Custom {
        if let Some(s) = parse_date(custom_start.trim()) {
            range.start = s;
        }
        if let Some(e) = parse_date(custom_end.trim()) {
            range.end = e;
        }
    }
    range
}

fn named_rows(pairs: Vec<(String, f64)>) -> Vec<NamedAmountRow> {
    let total: f64 = pairs.iter().map(|(_, v)| *v).sum();
    let mut rows: Vec<NamedAmountRow> = pairs
        .into_iter()
        .map(|(label, amount)| {
            let share = if total > 0.0 { amount / total } else { 0.0 };
            NamedAmountRow {
                label,
                amount_text: format_cad(amount),
                amount,
                share,
                pct_text: format!("{:.1}%", share * 100.0),
            }
        })
        .collect();
    rows.sort_by(|a, b| b.amount.total_cmp(&a.amount));
    rows
}

fn overview_from_cache(c: &BudgetCache, preset_key: &str, custom_start: &str, custom_end: &str) -> BudgetOverview {
    if !c.loaded {
        return BudgetOverview::default();
    }
    let range = resolve_range(c, preset_key, custom_start, custom_end);
    let (income, expense, net, invested) = range_stats(range, &c.incomes, &c.expenses, &c.investments);
    let invested_cost: f64 = c.investments.iter().map(|i| i.total_cost * i.exchange_rate).sum();
    let months = compute_monthly_totals(range, &c.incomes, &c.expenses)
        .into_iter()
        .rev()
        .map(|(m, inc, exp, net)| {
            let label = month_label_short(&m);
            MonthTotalRow {
                month: m,
                label,
                income_text: format_cad(inc),
                expense_text: format_cad(exp),
                net_text: format_cad(net),
                net_pos: net >= 0.0,
            }
        })
        .collect();
    let categories = named_rows(expenses_by_category(range, &c.expenses));
    let sources = named_rows(income_by_source(range, &c.incomes));
    let allocations = named_rows(allocation_by_type(&c.investments));
    let range_label = format!("{} – {}", format_date(range.start), format_date(range.end));
    BudgetOverview {
        range_label,
        range_start: format_date(range.start),
        range_end: format_date(range.end),
        income_text: format_cad(income),
        expense_text: format_cad(expense),
        net_text: format_cad(net),
        net_pos: net >= 0.0,
        invested_text: format_cad(invested),
        invested_cost_text: format_cad(invested_cost),
        months,
        categories,
        sources,
        allocations,
        expense_count: c.expenses.len() as f64,
        income_count: c.incomes.len() as f64,
        investment_count: c.investments.len() as f64,
        snapshot_count: c.snapshots.len() as f64,
        loaded: true,
        expenses: expense_rows(c, "", ""),
        incomes: income_rows(c, "", ""),
        investments: investment_rows(c),
        snapshots: snapshot_rows(c, ""),
        exp_categories: category_options(c),
        inc_sources: source_options(c),
    }
}

pub async fn load_budget(
    cache: &State<SessionCache>,
    store: &State<BudgetCache>,
    preset_key: String,
    custom_start: String,
    custom_end: String,
) -> Result<BudgetOverview, Error> {
    if !store.get().loaded {
        fetch_all_into(cache, store).await?;
    }
    Ok(overview_from_cache(&store.get(), &preset_key, &custom_start, &custom_end))
}

pub async fn force_reload_budget(
    cache: &State<SessionCache>,
    store: &State<BudgetCache>,
) -> Result<SaveReply, Error> {
    fetch_all_into(cache, store).await?;
    Ok(SaveReply { ok: true, message: "Budget data reloaded".into() })
}

fn exp_row(e: &Expense) -> ExpenseRow {
    ExpenseRow {
        id: e.id.clone(),
        name: e.name.clone(),
        category: e.category.clone(),
        amount_text: format_cad(e.amount),
        amount: e.amount,
        date: e.date.chars().take(10).collect(),
        notes: e.notes.clone().unwrap_or_default(),
    }
}

fn inc_row(i: &Income) -> IncomeRow {
    IncomeRow {
        id: i.id.clone(),
        name: i.name.clone(),
        source: i.source.clone().unwrap_or_default(),
        amount_text: format_cad(i.amount),
        amount: i.amount,
        date: i.date.chars().take(10).collect(),
        notes: i.notes.clone().unwrap_or_default(),
    }
}

fn inv_row(i: &Investment) -> InvestmentRow {
    let cad = i.cad_value();
    let cost_cad = i.total_cost * i.exchange_rate;
    let pnl = cad - cost_cad;
    let pnl_pct = if cost_cad != 0.0 { pnl / cost_cad * 100.0 } else { 0.0 };
    InvestmentRow {
        id: i.id.clone(),
        name: i.name.clone(),
        kind: i.kind.clone(),
        currency: i.currency.as_str().to_string(),
        cost_text: format!("{}", format_cad(i.total_cost)),
        market_text: format_cad(i.total_market_value),
        cad_text: format_cad(cad),
        pnl_text: format_cad(pnl),
        pnl_pct_text: format!("{:+.2}%", pnl_pct),
        pnl_pos: pnl >= 0.0,
        rate_text: if i.currency == Currency::USD {
            format!("FX {:.4}", i.exchange_rate)
        } else {
            String::new()
        },
        updated_text: format_local_datetime(&i.updated_at),
        fx_short: format!("{:.4}", i.exchange_rate),
        updated_short: sam_logic::date::iso_to_local_datetime(&i.updated_at).map(|dt| format_date(dt.date())).unwrap_or_else(|| i.updated_at.chars().take(10).collect()),
        cost_num: format!("{}", i.total_cost),
        market_num: format!("{}", i.total_market_value),
    }
}

pub fn expense_rows(c: &BudgetCache, query: &str, category: &str) -> Vec<ExpenseRow> {
    let mut rows: Vec<Expense> = c
        .expenses
        .iter()
        .filter(|e| category.is_empty() || e.category == category)
        .filter(|e| {
            sam_logic::budget::matches_search(
                &[
                    e.name.clone(),
                    e.category.clone(),
                    e.notes.clone().unwrap_or_default(),
                    e.date.clone(),
                ],
                query,
            )
        })
        .cloned()
        .collect();
    rows.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.created_at.cmp(&a.created_at)));
    rows.iter().map(exp_row).collect()
}

pub fn income_rows(c: &BudgetCache, query: &str, source: &str) -> Vec<IncomeRow> {
    let mut rows: Vec<Income> = c
        .incomes
        .iter()
        .filter(|i| source.is_empty() || i.source.clone().unwrap_or_default() == source)
        .filter(|i| {
            sam_logic::budget::matches_search(
                &[
                    i.name.clone(),
                    i.source.clone().unwrap_or_default(),
                    i.notes.clone().unwrap_or_default(),
                    i.date.clone(),
                ],
                query,
            )
        })
        .cloned()
        .collect();
    rows.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.created_at.cmp(&a.created_at)));
    rows.iter().map(inc_row).collect()
}

pub fn investment_rows(c: &BudgetCache) -> Vec<InvestmentRow> {
    let mut rows = c.investments.clone();
    rows.sort_by(|a, b| b.cad_value().total_cmp(&a.cad_value()));
    rows.iter().map(inv_row).collect()
}

pub fn snapshot_rows(c: &BudgetCache, investment_id: &str) -> Vec<SnapshotRow> {
    let names: std::collections::BTreeMap<String, String> =
        c.investments.iter().map(|i| (i.id.clone(), i.name.clone())).collect();
    let mut snaps: Vec<InvestmentSnapshot> = c
        .snapshots
        .iter()
        .filter(|s| investment_id.is_empty() || s.investment_id == investment_id)
        .cloned()
        .collect();
    snaps.sort_by(|a, b| b.recorded_at.cmp(&a.recorded_at));
    snaps
        .iter()
        .map(|s| SnapshotRow {
            id: s.id.clone(),
            investment_id: s.investment_id.clone(),
            investment_name: names.get(&s.investment_id).cloned().unwrap_or_else(|| "—".into()),
            recorded_text: format_local_datetime(&s.recorded_at),
            cost_text: format_cad(s.total_cost),
            market_text: format_cad(s.total_market_value),
            cad_text: format_cad(s.cad_value()),
            rate_text: format!("{:.4}", s.exchange_rate),
        })
        .collect()
}

pub fn category_options(c: &BudgetCache) -> Vec<ChoiceOption> {
    let mut set = BTreeSet::new();
    for e in &c.expenses {
        if !e.category.is_empty() {
            set.insert(e.category.clone());
        }
    }
    let mut out = vec![ChoiceOption { value: String::new(), label: "All categories".into() }];
    out.extend(set.into_iter().map(|v| ChoiceOption { value: v.clone(), label: v }));
    out
}

pub fn source_options(c: &BudgetCache) -> Vec<ChoiceOption> {
    let mut set = BTreeSet::new();
    for i in &c.incomes {
        set.insert(i.source.clone().unwrap_or_default());
    }
    let mut out = vec![ChoiceOption { value: String::new(), label: "All sources".into() }];
    out.extend(set.into_iter().map(|v| {
        let label = if v.is_empty() { "(no source)".into() } else { v.clone() };
        ChoiceOption { value: v, label }
    }));
    out
}

pub fn investment_options(c: &BudgetCache) -> Vec<ChoiceOption> {
    c.investments
        .iter()
        .map(|i| ChoiceOption { value: i.id.clone(), label: i.name.clone() })
        .collect()
}

pub fn budget_edit_item(c: &BudgetCache, kind: &str, id: &str) -> BudgetEditItem {
    match kind {
        "income" => {
            if let Some(i) = c.incomes.iter().find(|i| i.id == id) {
                return BudgetEditItem {
                    found: true,
                    name: i.name.clone(),
                    source: i.source.clone().unwrap_or_default(),
                    amount: i.amount.to_string(),
                    date: i.date.chars().take(10).collect(),
                    notes: i.notes.clone().unwrap_or_default(),
                    ..BudgetEditItem { currency: "CAD".into(), ..BudgetEditItem::default() }
                };
            }
        }
        "investment" => {
            if let Some(i) = c.investments.iter().find(|i| i.id == id) {
                return BudgetEditItem {
                    found: true,
                    name: i.name.clone(),
                    kind: i.kind.clone(),
                    currency: i.currency.as_str().to_string(),
                    amount: i.total_market_value.to_string(),
                    cost: i.total_cost.to_string(),
                    market: i.total_market_value.to_string(),
                    rate: i.exchange_rate.to_string(),
                    notes: String::new(),
                    date: String::new(),
                    source: String::new(),
                    category: String::new(),
                    ..BudgetEditItem::default()
                };
            }
        }
        _ => {
            if let Some(e) = c.expenses.iter().find(|e| e.id == id) {
                return BudgetEditItem {
                    found: true,
                    name: e.name.clone(),
                    category: e.category.clone(),
                    amount: e.amount.to_string(),
                    date: e.date.chars().take(10).collect(),
                    notes: e.notes.clone().unwrap_or_default(),
                    ..BudgetEditItem { currency: "CAD".into(), ..BudgetEditItem::default() }
                };
            }
        }
    }
    let default_kind = c.investments.first().map(|i| i.kind.clone()).unwrap_or_else(|| "ETF".into());
    BudgetEditItem {
        date: format_date(today()),
        currency: "CAD".into(),
        rate: "1".into(),
        kind: if kind == "investment" { default_kind } else { String::new() },
        ..BudgetEditItem::default()
    }
}

async fn refresh_tables_for(cache: &State<SessionCache>, store: &State<BudgetCache>, kind: &str) -> Result<(), Error> {
    let mut c = store.get();
    match kind {
        "expense" => {
            let vals = rest_paginated(cache, "/rest/v1/expenses?select=*&order=date.desc").await?;
            c.expenses = serde_json::from_value(Value::Array(vals))
                .map_err(|e| Error::code("E_BUDGET_PARSE", e.to_string()))?;
        }
        "income" => {
            let vals = rest_paginated(cache, "/rest/v1/incomes?select=*&order=date.desc").await?;
            c.incomes = serde_json::from_value(Value::Array(vals))
                .map_err(|e| Error::code("E_BUDGET_PARSE", e.to_string()))?;
        }
        _ => {
            let (iv, sv) = exact_app::join!(
                rest_paginated(cache, "/rest/v1/investments?select=*&order=updated_at.desc"),
                rest_paginated(cache, "/rest/v1/investment_snapshots?select=*&order=recorded_at.desc"),
            );
            c.investments = serde_json::from_value(Value::Array(iv?))
                .map_err(|e| Error::code("E_BUDGET_PARSE", e.to_string()))?;
            c.snapshots = serde_json::from_value(Value::Array(sv?))
                .map_err(|e| Error::code("E_BUDGET_PARSE", e.to_string()))?;
        }
    }
    store.set(c);
    Ok(())
}

fn parse_amount_str(text: &str) -> Result<f64, String> {
    let v = sam_logic::budget::strip_commas(text);
    match parse_non_neg_float(&v) {
        Some(n) if n.is_finite() => Ok(n),
        _ => Err(format!("Invalid amount: {text}")),
    }
}

fn valid_date_str(s: &str) -> bool {
    let t = s.trim();
    t.len() == 10 && parse_date(t).is_some()
}

pub async fn save_expense(
    cache: &State<SessionCache>,
    store: &State<BudgetCache>,
    id: String,
    name: String,
    category: String,
    amount: String,
    date: String,
    notes: String,
) -> Result<SaveReply, Error> {
    let sess = ensure_session(cache, false).await?;
    let amt = match parse_amount_str(&amount) {
        Ok(a) => a,
        Err(m) => return Ok(SaveReply { ok: false, message: m }),
    };
    if name.trim().is_empty() || category.trim().is_empty() {
        return Ok(SaveReply { ok: false, message: "Name and category are required.".into() });
    }
    if !valid_date_str(&date) {
        return Ok(SaveReply { ok: false, message: "Date must be YYYY-MM-DD.".into() });
    }
    let notes_json = if notes.trim().is_empty() { Value::Null } else { json!(notes.trim()) };
    let body = json!({
        "user_id": sess.user_id,
        "name": name.trim(),
        "category": category.trim(),
        "amount": amt,
        "date": date.trim(),
        "notes": notes_json,
    });
    let res = if id.is_empty() {
        rest(cache, "POST", "/rest/v1/expenses", Some(&body), Some("return=minimal")).await
    } else {
        rest(
            cache,
            "PATCH",
            &format!("/rest/v1/expenses?id=eq.{}", url_encode(&id)),
            Some(&body),
            Some("return=minimal"),
        )
        .await
    };
    if let Err(e) = res {
        return Ok(SaveReply { ok: false, message: friendly_mutation_error(&e.to_string()) });
    }
    refresh_tables_for(cache, store, "expense").await?;
    Ok(SaveReply { ok: true, message: if id.is_empty() { "Expense added" } else { "Expense saved" }.into() })
}

pub async fn save_income(
    cache: &State<SessionCache>,
    store: &State<BudgetCache>,
    id: String,
    name: String,
    source: String,
    amount: String,
    date: String,
    notes: String,
) -> Result<SaveReply, Error> {
    let sess = ensure_session(cache, false).await?;
    let amt = match parse_amount_str(&amount) {
        Ok(a) => a,
        Err(m) => return Ok(SaveReply { ok: false, message: m }),
    };
    if name.trim().is_empty() {
        return Ok(SaveReply { ok: false, message: "Name is required.".into() });
    }
    if !valid_date_str(&date) {
        return Ok(SaveReply { ok: false, message: "Date must be YYYY-MM-DD.".into() });
    }
    let body = json!({
        "user_id": sess.user_id,
        "name": name.trim(),
        "source": if source.trim().is_empty() { Value::Null } else { json!(source.trim()) },
        "amount": amt,
        "date": date.trim(),
        "notes": if notes.trim().is_empty() { Value::Null } else { json!(notes.trim()) },
    });
    let res = if id.is_empty() {
        rest(cache, "POST", "/rest/v1/incomes", Some(&body), Some("return=minimal")).await
    } else {
        rest(
            cache,
            "PATCH",
            &format!("/rest/v1/incomes?id=eq.{}", url_encode(&id)),
            Some(&body),
            Some("return=minimal"),
        )
        .await
    };
    if let Err(e) = res {
        return Ok(SaveReply { ok: false, message: friendly_mutation_error(&e.to_string()) });
    }
    refresh_tables_for(cache, store, "income").await?;
    Ok(SaveReply { ok: true, message: if id.is_empty() { "Income added" } else { "Income saved" }.into() })
}

pub async fn save_investment(
    cache: &State<SessionCache>,
    store: &State<BudgetCache>,
    id: String,
    name: String,
    kind: String,
    currency: String,
    cost: String,
    market: String,
    rate: String,
) -> Result<SaveReply, Error> {
    let sess = ensure_session(cache, false).await?;
    let Some(cur) = Currency::from_str_loose(&currency) else {
        return Ok(SaveReply { ok: false, message: "Currency must be CAD or USD.".into() });
    };
    let fx = if cur == Currency::CAD {
        1.0
    } else {
        match parse_pos_float(&sam_logic::budget::strip_commas(&rate)) {
            Some(v) => v,
            None => return Ok(SaveReply { ok: false, message: "Exchange rate must be > 0.".into() }),
        }
    };
    let cost_v = match parse_amount_str(&cost) {
        Ok(v) => v,
        Err(m) => return Ok(SaveReply { ok: false, message: m }),
    };
    let market_v = match parse_amount_str(&market) {
        Ok(v) => v,
        Err(m) => return Ok(SaveReply { ok: false, message: m }),
    };
    if name.trim().is_empty() || kind.trim().is_empty() {
        return Ok(SaveReply { ok: false, message: "Name and type are required.".into() });
    }
    let now_iso = now_local_input_value();
    let body = json!({
        "user_id": sess.user_id,
        "name": name.trim(),
        "type": kind.trim(),
        "currency": cur.as_str(),
        "total_cost": cost_v,
        "total_market_value": market_v,
        "exchange_rate": fx,
        "updated_at": sam_logic::date::parse_js_datetime_iso(&now_iso).unwrap_or(now_iso.clone()),
    });
    if id.is_empty() {
        let inserted = rest(
            cache,
            "POST",
            "/rest/v1/investments",
            Some(&body),
            Some("return=representation"),
        )
        .await;
        match inserted {
            Ok(v) => {
                let new_id = v
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|r| r.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if !new_id.is_empty() {
                    let snap = json!([{
                        "user_id": sess.user_id,
                        "investment_id": new_id,
                        "total_cost": cost_v,
                        "total_market_value": market_v,
                        "exchange_rate": fx,
                        "recorded_at": sam_logic::date::parse_js_datetime_iso(&now_iso).unwrap_or(now_iso.clone()),
                    }]);
                    if let Err(e) = rest(cache, "POST", "/rest/v1/investment_snapshots", Some(&snap), Some("return=minimal")).await {
                        refresh_tables_for(cache, store, "investment").await?;
                        return Ok(SaveReply { ok: true, message: format!("Added, but snapshot failed: {}", friendly_mutation_error(&e.to_string())) });
                    }
                }
            }
            Err(e) => return Ok(SaveReply { ok: false, message: friendly_mutation_error(&e.to_string()) }),
        }
    } else {
        if let Err(e) = rest(
            cache,
            "PATCH",
            &format!("/rest/v1/investments?id=eq.{}", url_encode(&id)),
            Some(&body),
            Some("return=minimal"),
        )
        .await
        {
            return Ok(SaveReply { ok: false, message: friendly_mutation_error(&e.to_string()) });
        }
    }
    refresh_tables_for(cache, store, "investment").await?;
    Ok(SaveReply { ok: true, message: if id.is_empty() { "Investment added" } else { "Investment saved" }.into() })
}

pub async fn save_snapshot(
    cache: &State<SessionCache>,
    store: &State<BudgetCache>,
    investment_id: String,
    cost: String,
    market: String,
    rate: String,
    recorded_at: String,
) -> Result<SaveReply, Error> {
    let sess = ensure_session(cache, false).await?;
    if investment_id.trim().is_empty() {
        return Ok(SaveReply { ok: false, message: "Choose an investment.".into() });
    }
    let (Ok(c), Ok(m)) = (parse_amount_str(&cost), parse_amount_str(&market)) else {
        return Ok(SaveReply { ok: false, message: "Cost and market value must be numbers.".into() });
    };
    let fx = parse_pos_float(&sam_logic::budget::strip_commas(&rate)).unwrap_or(1.0);
    let rec = if recorded_at.trim().is_empty() {
        sam_logic::date::parse_js_datetime_iso(&now_local_input_value()).unwrap_or_default()
    } else {
        match sam_logic::date::local_input_value_to_iso(recorded_at.trim()) {
            Some(iso) => iso,
            None => return Ok(SaveReply { ok: false, message: "Time must be YYYY-MM-DDTHH:MM.".into() }),
        }
    };
    let body = json!([{
        "user_id": sess.user_id,
        "investment_id": investment_id.trim(),
        "total_cost": c,
        "total_market_value": m,
        "exchange_rate": fx,
        "recorded_at": rec,
    }]);
    if let Err(e) = rest(cache, "POST", "/rest/v1/investment_snapshots", Some(&body), Some("return=minimal")).await {
        return Ok(SaveReply { ok: false, message: friendly_mutation_error(&e.to_string()) });
    }
    refresh_tables_for(cache, store, "investment").await?;
    Ok(SaveReply { ok: true, message: "Snapshot recorded".into() })
}

pub async fn delete_rows(
    cache: &State<SessionCache>,
    store: &State<BudgetCache>,
    kind: &str,
    ids: Vec<String>,
) -> Result<SaveReply, Error> {
    if ids.is_empty() {
        return Ok(SaveReply { ok: false, message: "Nothing selected.".into() });
    }
    let (table, category) = match kind {
        "income" => ("incomes", "income"),
        "investment" => ("investments", "investment"),
        _ => ("expenses", "expense"),
    };
    let filter = format!("id={}", in_ids_query(&ids));
    if kind == "investment" {
        let snap_path = format!("/rest/v1/investment_snapshots?investment_id={}", in_ids_query(&ids));
        if let Err(e) = rest(cache, "DELETE", &snap_path, None, Some("return=minimal")).await {
            return Ok(SaveReply { ok: false, message: friendly_mutation_error(&e.to_string()) });
        }
    }
    let path = format!("/rest/v1/{table}?{filter}");
    if let Err(e) = rest(cache, "DELETE", &path, None, Some("return=minimal")).await {
        return Ok(SaveReply { ok: false, message: friendly_mutation_error(&e.to_string()) });
    }
    refresh_tables_for(cache, store, category).await?;
    Ok(SaveReply { ok: true, message: format!("Deleted {} item(s)", ids.len()) })
}

pub fn preview_bulk(kind: &str, text: &str) -> BulkPreview {
    if text.trim().is_empty() {
        return BulkPreview { count: 0.0, error: String::new(), summary: "Paste rows to preview".into() };
    }
    match kind {
        "incomes" => match parse_bulk_incomes(text) {
            Ok(rows) => {
                let total: f64 = rows.iter().map(|r| r.amount).sum();
                BulkPreview {
                    count: rows.len() as f64,
                    error: String::new(),
                    summary: format!("{} income rows, total {}", rows.len(), format_cad(total)),
                }
            }
            Err(e) => BulkPreview { count: 0.0, error: e.to_string(), summary: String::new() },
        },
        "investments" => match parse_bulk_investments(text) {
            Ok(rows) => BulkPreview {
                count: rows.len() as f64,
                error: String::new(),
                summary: format!("{} investment rows", rows.len()),
            },
            Err(e) => BulkPreview { count: 0.0, error: e.to_string(), summary: String::new() },
        },
        "snapshots" => match parse_bulk_snapshots(text) {
            Ok(rows) => BulkPreview {
                count: rows.len() as f64,
                error: String::new(),
                summary: format!("{} snapshot rows", rows.len()),
            },
            Err(e) => BulkPreview { count: 0.0, error: e.to_string(), summary: String::new() },
        },
        _ => match parse_bulk_expenses(text) {
            Ok(rows) => {
                let total: f64 = rows.iter().map(|r| r.amount).sum();
                BulkPreview {
                    count: rows.len() as f64,
                    error: String::new(),
                    summary: format!("{} expense rows, total {}", rows.len(), format_cad(total)),
                }
            }
            Err(e) => BulkPreview { count: 0.0, error: e.to_string(), summary: String::new() },
        },
    }
}

pub async fn save_bulk(
    cache: &State<SessionCache>,
    store: &State<BudgetCache>,
    kind: &str,
    text: &str,
    investment_id: &str,
) -> Result<SaveReply, Error> {
    let sess = ensure_session(cache, false).await?;
    let (payload, category) = match kind {
        "incomes" => {
            let rows = match parse_bulk_incomes(text) {
                Ok(r) if !r.is_empty() => r,
                Ok(_) => return Ok(SaveReply { ok: false, message: "Nothing to import.".into() }),
                Err(e) => return Ok(SaveReply { ok: false, message: e.to_string() }),
            };
            let arr: Vec<Value> = rows.iter().map(|r| r.to_json(&sess.user_id)).collect();
            (arr, "income")
        }
        "investments" => {
            let rows = match parse_bulk_investments(text) {
                Ok(r) if !r.is_empty() => r,
                Ok(_) => return Ok(SaveReply { ok: false, message: "Nothing to import.".into() }),
                Err(e) => return Ok(SaveReply { ok: false, message: e.to_string() }),
            };
            let arr: Vec<Value> = rows.iter().map(|r| r.to_json(&sess.user_id)).collect();
            (arr, "investment")
        }
        "snapshots" => {
            if investment_id.trim().is_empty() {
                return Ok(SaveReply { ok: false, message: "Choose an investment for snapshots.".into() });
            }
            let rows = match parse_bulk_snapshots(text) {
                Ok(r) if !r.is_empty() => r,
                Ok(_) => return Ok(SaveReply { ok: false, message: "Nothing to import.".into() }),
                Err(e) => return Ok(SaveReply { ok: false, message: e.to_string() }),
            };
            let arr: Vec<Value> = rows.iter().map(|r| r.to_json(&sess.user_id, investment_id.trim())).collect();
            (arr, "investment")
        }
        _ => {
            let rows = match parse_bulk_expenses(text) {
                Ok(r) if !r.is_empty() => r,
                Ok(_) => return Ok(SaveReply { ok: false, message: "Nothing to import.".into() }),
                Err(e) => return Ok(SaveReply { ok: false, message: e.to_string() }),
            };
            let arr: Vec<Value> = rows.iter().map(|r| r.to_json(&sess.user_id)).collect();
            (arr, "expense")
        }
    };
    let count = payload.len();
    let table = match kind {
        "incomes" => "incomes",
        "investments" => "investments",
        "snapshots" => "investment_snapshots",
        _ => "expenses",
    };
    let body = Value::Array(payload);
    if let Err(e) = rest(cache, "POST", &format!("/rest/v1/{table}"), Some(&body), Some("return=minimal")).await {
        return Ok(SaveReply { ok: false, message: friendly_mutation_error(&e.to_string()) });
    }
    refresh_tables_for(cache, store, category).await?;
    Ok(SaveReply { ok: true, message: format!("Imported {count} rows") })
}

pub fn fire_defaults(c: &BudgetCache, _tick: f64) -> FireInputs {
    let now = today();
    let d = compute_defaults(&c.expenses, &c.incomes, &c.investments, now);
    let clean2 = |v: f64| { let r = round2(v); if r == 0.0 { 0.0 } else { r } };
    FireInputs {
        annual_expenses: format!("{}", clean2(d.annual_expenses)),
        withdrawal_rate: "2".into(),
        portfolio: format!("{}", clean2(d.portfolio)),
        annual_savings: format!("{}", clean2(d.annual_savings)),
        expected_return: "7".into(),
        inflation: "2.5".into(),
        current_age: format!("{}", now.year() - 1998),
        retire_age: "40".into(),
        coast_start_age: "30".into(),
        end_age: "95".into(),
        mc_std_dev: "12".into(),
        mc_num_sims: "10000".into(),
    }
}

use chrono::Datelike;

fn sim_rows(sim: &[sam_logic::budget::fire::SimYear]) -> Vec<SimYearRow> {
    sim.iter()
        .map(|s| SimYearRow {
            year: s.year as f64,
            label: format!("Year {}", s.year),
            portfolio_text: format_cad_compact(s.portfolio),
            withdrawn_text: format_cad_compact(s.withdrawn),
            phase: match s.phase {
                Phase::Accum => "Accumulating".into(),
                Phase::Withdraw => "Withdrawing".into(),
            },
        })
        .collect()
}

pub fn fire_compute(input: &FireInputs) -> FireResult {
    let exp = num_or(&input.annual_expenses, 0.0);
    let wr = num_or(&input.withdrawal_rate, 0.0) / 100.0;
    let pv = num_or(&input.portfolio, 0.0);
    let sav = num_or(&input.annual_savings, 0.0);
    let r = real_return(&input.expected_return, &input.inflation);
    let age = num_or(&input.current_age, 0.0);
    let retire = num_or(&input.retire_age, 0.0);
    let end = num_or(&input.end_age, 0.0);
    let horizon_years = clamp_horizon(end - age);
    let fire_number = if wr > 0.0 { exp / wr } else { f64::INFINITY };
    let years_to_retire = (retire - age).max(0.0);
    let growth = (1.0 + r).powf(years_to_retire);
    let coast_target = if growth > 0.0 { fire_number / growth } else { f64::INFINITY };
    let coast_horizon = clamp_horizon((years_to_retire + 1.0).max(end - age));

    let classic_sim = simulate(pv, r, horizon_years, sav, exp, |_y, p| p >= fire_number);
    let coast_sim = simulate(pv, r, coast_horizon, 0.0, exp, |y, _p| y as f64 >= years_to_retire);
    let gap = (fire_number - pv).max(0.0);
    let years = years_to_reach(pv, fire_number, sav, r);
    let surplus = (pv - coast_target).max(0.0);
    let coast_gap = (coast_target - pv).max(0.0);
    let projected = pv * growth;
    let classic_years = first_withdraw_year(&classic_sim)
        .map(|y| format!("Switch to withdrawals in year {y}"))
        .unwrap_or_else(|| "Still accumulating at horizon".into());
    let rows = sim_rows(&classic_sim);
    let coast_rows = sim_rows(&coast_sim);
    FireResult {
        fire_number_text: format_cad(fire_number),
        gap_text: format_cad(gap),
        years_text: format_years(years),
        classic_reach_text: classic_years,
        coast_target_text: format_cad(coast_target),
        coast_gap_label: if surplus > 0.0 { "Surplus over target".into() } else { "Gap to target".into() },
        coast_gap_text: format_cad(if surplus > 0.0 { surplus } else { coast_gap }),
        coast_projected_text: format_cad(projected),
        real_return_text: format!("{:.2}% real return", r * 100.0),
        rows,
        coast_rows,
        chart: crate::charts_api::fire_projection_chart(&classic_sim, &coast_sim, fire_number, years_to_retire),
    }
}

pub async fn fire_monte_carlo(input: FireInputs) -> Result<McResultView, Error> {
    let exp = num_or(&input.annual_expenses, 0.0);
    let pv = num_or(&input.portfolio, 0.0);
    let sav = num_or(&input.annual_savings, 0.0);
    let r = real_return(&input.expected_return, &input.inflation);
    let age = num_or(&input.current_age, 0.0);
    let retire = num_or(&input.retire_age, 0.0);
    let coast_start = num_or(&input.coast_start_age, 0.0);
    let end = num_or(&input.end_age, 0.0);
    let horizon_years = clamp_horizon(end - age);
    let accumulation_years = ((coast_start - age).max(0.0)).round() as i32;
    let coast_years = ((retire - age.max(coast_start)).max(0.0)).round() as i32;
    let std_dev = num_or(&input.mc_std_dev, 12.0) / 100.0;
    let num_sims = num_or(&input.mc_num_sims, 10000.0).clamp(100.0, 50000.0).round() as usize;
    if pv <= 0.0 || exp <= 0.0 {
        return Ok(McResultView {
            ran: false,
            message: "Enter a starting portfolio and annual expenses above zero to run Monte Carlo.".into(),
            ..McResultView::default()
        });
    }
    let res = exact_app::thread(move || {
        monte_carlo_simulate(&McInput {
            start_portfolio: pv,
            accumulation_years,
            annual_contribution: sav,
            coast_years,
            annual_withdrawal: exp,
            real_return: r,
            real_std_dev: std_dev,
            horizon_years,
            num_sims,
        })
    })
    .await?;
    let Some(rm) = res else {
        return Ok(McResultView { ran: false, message: "Monte Carlo inputs are out of range.".into(), ..McResultView::default() });
    };
    let effective_accum = accumulation_years.clamp(0, horizon_years);
    let effective_coast = (horizon_years - effective_accum).min(coast_years.max(0)).max(0);
    let withdraw_years = (horizon_years - effective_accum - effective_coast).max(0);
    let band = rm
        .percentiles
        .iter()
        .filter(|p| p.year % 5 == 0 || p.year as i32 == horizon_years)
        .map(|p| McBandRow {
            year: p.year as f64,
            label: format!("Year {}", p.year),
            p10_text: format_cad_compact(p.p10),
            p25_text: format_cad_compact(p.p25),
            p50_text: format_cad_compact(p.p50),
        })
        .collect();
    Ok(McResultView {
        ran: true,
        sims_text: format!("{} simulations · {} / {} / {} yr (accum / coast / withdraw)", num_sims, effective_accum, effective_coast, withdraw_years),
        success_text: format!("{:.1}%", rm.success_rate * 100.0),
        success_tone: if rm.success_rate >= 0.9 {
            "ok".into()
        } else if rm.success_rate >= 0.7 {
            "warn".into()
        } else {
            "bad".into()
        },
        start_portfolio_text: format_cad(pv),
        phases_text: format!("{effective_accum} / {effective_coast} / {withdraw_years} yr"),
        eff_wr_text: format!("{:.2}%", rm.effective_withdrawal_rate * 100.0),
        median_retire_text: format_cad(rm.median_retire_portfolio),
        median_end_text: format_cad(rm.median_end),
        p10_end_text: format_cad(rm.p10_end),
        p5_end_text: format_cad(rm.p5_end),
        p4_end_text: format_cad(rm.p4_end),
        p3_end_text: format_cad(rm.p3_end),
        p2_end_text: format_cad(rm.p2_end),
        p1_end_text: format_cad(rm.p1_end),
        band,
        message: String::new(),
        fan_chart: crate::charts_api::mc_fan_chart(&rm.percentiles),
    })
}

pub fn clipboard_rows(c: &BudgetCache, kind: &str, ids: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    match kind {
        "income" => {
            for r in income_rows(c, "", "").into_iter().filter(|r| ids.contains(&r.id)) {
                out.push(format!("{}\t{}\t{}\t{}\t{}", r.date, r.name, r.source, r.amount, r.notes));
            }
        }
        "investment" => {
            for r in investment_rows(c).into_iter().filter(|r| ids.contains(&r.id)) {
                out.push(format!("{}\t{}\t{}\t{}\t{}", r.name, r.kind, r.currency, r.cad_text, r.pnl_text));
            }
        }
        _ => {
            for r in expense_rows(c, "", "").into_iter().filter(|r| ids.contains(&r.id)) {
                out.push(format!("{}\t{}\t{}\t{}\t{}", r.date, r.name, r.category, r.amount, r.notes));
            }
        }
    }
    out.join("\n")
}


pub fn pair_suggest(
    c: &BudgetCache,
    kind: &str,
    direction: &str,
    next_value: &str,
    current_other: &str,
    auto: bool,
) -> String {
    if next_value.trim().is_empty() {
        return String::new();
    }
    if kind == "income" {
        let p = if direction == "to_name" {
            sam_logic::budget::build_pairing(&c.incomes, |r| r.source.as_deref(), |r| Some(r.name.as_str()))
        } else {
            sam_logic::budget::build_pairing(&c.incomes, |r| Some(r.name.as_str()), |r| r.source.as_deref())
        };
        sam_logic::budget::paired_fill(&p, next_value, current_other, auto).unwrap_or_default()
    } else {
        let p = if direction == "to_name" {
            sam_logic::budget::build_pairing(&c.expenses, |r| Some(r.category.as_str()), |r| Some(r.name.as_str()))
        } else {
            sam_logic::budget::build_pairing(&c.expenses, |r| Some(r.name.as_str()), |r| Some(r.category.as_str()))
        };
        sam_logic::budget::paired_fill(&p, next_value, current_other, auto).unwrap_or_default()
    }
}

pub async fn bulk_update_rows(
    cache: &State<SessionCache>,
    store: &State<BudgetCache>,
    kind: &str,
    ids: Vec<String>,
    fields: Vec<String>,
    values: Vec<String>,
) -> Result<SaveReply, Error> {
    if ids.is_empty() {
        return Ok(SaveReply { ok: false, message: "No rows selected.".into() });
    }
    if fields.is_empty() {
        return Ok(SaveReply { ok: false, message: "Tick at least one field to apply.".into() });
    }
    let norm_kind = match kind { "expenses" => "expense", "incomes" => "income", "investments" => "investment", other => other };
    let kind = norm_kind;
    let mut patch = serde_json::Map::new();
    for (f, v) in fields.iter().zip(values.iter()) {
        let val_trim = v.trim();
        match f.as_str() {
            "name" => {
                if kind != "investment" {
                    if val_trim.is_empty() {
                        return Ok(SaveReply { ok: false, message: "Name cannot be empty.".into() });
                    }
                    patch.insert("name".into(), json!(val_trim));
                }
            }
            "category" if kind == "expense" => {
                if val_trim.is_empty() {
                    return Ok(SaveReply { ok: false, message: "Category cannot be empty.".into() });
                }
                patch.insert("category".into(), json!(val_trim));
            }
            "source" if kind == "income" => {
                patch.insert("source".into(), if val_trim.is_empty() { Value::Null } else { json!(val_trim) });
            }
            "amount" if kind != "investment" => {
                match parse_amount_str(val_trim) {
                    Ok(n) => { patch.insert("amount".into(), json!(n)); }
                    Err(m) => return Ok(SaveReply { ok: false, message: m }),
                }
            }
            "date" if kind != "investment" => {
                if !valid_date_str(val_trim) {
                    return Ok(SaveReply { ok: false, message: "Date must be YYYY-MM-DD.".into() });
                }
                patch.insert("date".into(), json!(val_trim));
            }
            "notes" if kind != "investment" => {
                patch.insert("notes".into(), if val_trim.is_empty() { Value::Null } else { json!(val_trim) });
            }
            "kind" if kind == "investment" => {
                patch.insert("type".into(), json!(val_trim));
            }
            "total_cost" if kind == "investment" => {
                match parse_amount_str(val_trim) {
                    Ok(n) => { patch.insert("total_cost".into(), json!(n)); }
                    Err(m) => return Ok(SaveReply { ok: false, message: m }),
                }
            }
            "total_market_value" if kind == "investment" => {
                match parse_amount_str(val_trim) {
                    Ok(n) => { patch.insert("total_market_value".into(), json!(n)); }
                    Err(m) => return Ok(SaveReply { ok: false, message: m }),
                }
            }
            _ => {}
        }
    }
    if patch.is_empty() {
        return Ok(SaveReply { ok: false, message: "No applicable fields ticked.".into() });
    }
    let table = match kind {
        "income" => "incomes",
        "investment" => "investments",
        _ => "expenses",
    };
    let path = format!("/rest/v1/{table}?id={}", sam_logic::budget::in_ids_query(&ids));
    let body = Value::Object(patch);
    if let Err(e) = rest(cache, "PATCH", &path, Some(&body), Some("return=minimal")).await {
        return Ok(SaveReply { ok: false, message: friendly_mutation_error(&e.to_string()) });
    }
    refresh_tables_for(cache, store, kind).await?;
    Ok(SaveReply { ok: true, message: format!("Updated {} selected row(s)", ids.len()) })
}

pub async fn save_mass_snapshots(
    cache: &State<SessionCache>,
    store: &State<BudgetCache>,
    ids: Vec<String>,
    costs: Vec<String>,
    markets: Vec<String>,
    rates: Vec<String>,
    recorded_at: String,
) -> Result<SaveReply, Error> {
    let sess = ensure_session(cache, false).await?;
    let rec_iso = if recorded_at.trim().is_empty() {
        sam_logic::date::parse_js_datetime_iso(&sam_logic::date::now_local_input_value()).unwrap_or_default()
    } else {
        match sam_logic::date::local_input_value_to_iso(recorded_at.trim()) {
            Some(s) => s,
            None => return Ok(SaveReply { ok: false, message: "Recorded time must be YYYY-MM-DDTHH:MM.".into() }),
        }
    };
    let mut rows: Vec<Value> = Vec::new();
    let mut updates: Vec<(String, f64, f64, f64)> = Vec::new();
    for i in 0..ids.len() {
        let inv_id = ids[i].trim();
        if inv_id.is_empty() { continue; }
        let (Ok(cost), Ok(mv)) = (parse_amount_str(costs.get(i).map(String::as_str).unwrap_or("")), parse_amount_str(markets.get(i).map(String::as_str).unwrap_or(""))) else {
            return Ok(SaveReply { ok: false, message: format!("Invalid cost/market value on row {}.", i + 1) });
        };
        let fx = parse_pos_float(rates.get(i).map(String::as_str).unwrap_or("1")).unwrap_or(1.0);
        rows.push(json!({
            "user_id": sess.user_id,
            "investment_id": inv_id,
            "total_cost": cost,
            "total_market_value": mv,
            "exchange_rate": fx,
            "recorded_at": rec_iso,
        }));
        updates.push((inv_id.to_string(), cost, mv, fx));
    }
    if rows.is_empty() {
        return Ok(SaveReply { ok: false, message: "Nothing to record.".into() });
    }
    if let Err(e) = rest(cache, "POST", "/rest/v1/investment_snapshots", Some(&Value::Array(rows)), Some("return=minimal")).await {
        return Ok(SaveReply { ok: false, message: friendly_mutation_error(&e.to_string()) });
    }
    for (inv_id, cost, mv, fx) in &updates {
        let body = json!({
            "total_cost": cost,
            "total_market_value": mv,
            "exchange_rate": fx,
            "updated_at": rec_iso,
        });
        let path = format!("/rest/v1/investments?id=eq.{}", url_encode(inv_id));
        if let Err(e) = rest(cache, "PATCH", &path, Some(&body), Some("return=minimal")).await {
            refresh_tables_for(cache, store, "investment").await?;
            return Ok(SaveReply { ok: false, message: format!("Snapshots saved, but updating one investment failed: {}", friendly_mutation_error(&e.to_string())) });
        }
    }
    refresh_tables_for(cache, store, "investment").await?;
    Ok(SaveReply { ok: true, message: format!("Recorded {} snapshots and updated investments", updates.len()) })
}


pub fn name_options(c: &BudgetCache, kind: &str) -> Vec<ChoiceOption> {
    let mut set = std::collections::BTreeSet::new();
    if kind == "income" {
        for i in &c.incomes { set.insert(i.name.trim().to_string()); }
    } else {
        for e in &c.expenses { set.insert(e.name.trim().to_string()); }
    }
    set.into_iter().filter(|v| !v.is_empty()).map(|v| ChoiceOption { value: v.clone(), label: v }).collect()
}
