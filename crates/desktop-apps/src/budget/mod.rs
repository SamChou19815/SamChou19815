mod dashboard;
mod fire_ui;
mod investments;
mod ledger;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use chrono::{Datelike, NaiveDate};
use iced::font::Weight;
use iced::keyboard::{self, Key};
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{window, Alignment, Color, Element, Length, Padding, Subscription, Task};
use sam_desktop_core::auth::{AccessPolicy, AuthMsg, AuthState};
use sam_desktop_core::budget::fire::{self, MonteCarloResult};
use sam_desktop_core::budget::{
    Currency, Draft, Expense, Income, Investment, InvestmentSnapshot, RangePreset, TimeRange,
};
use sam_desktop_core::date::{now_local_input_value, today_iso};
use sam_desktop_core::menu::{install_native_menu, MenuActionSpec};
use sam_desktop_core::supabase::Supabase;
use sam_desktop_core::theme::{self, BannerKind};
use sam_desktop_core::widgets;
use serde_json::{json, Value};

use crate::chrome;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetTab {
    Dashboard,
    Expenses,
    Income,
    Investments,
    Fire,
}

impl BudgetTab {
    pub const ALL: [BudgetTab; 5] = [
        Self::Dashboard,
        Self::Expenses,
        Self::Income,
        Self::Investments,
        Self::Fire,
    ];
    pub fn label(self) -> &'static str {
        match self {
            BudgetTab::Dashboard => "Dashboard",
            BudgetTab::Expenses => "Expenses",
            BudgetTab::Income => "Income",
            BudgetTab::Investments => "Investments",
            BudgetTab::Fire => "FIRE",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BudgetData {
    pub expenses: Vec<Expense>,
    pub incomes: Vec<Income>,
    pub investments: Vec<Investment>,
    pub snapshots: Vec<InvestmentSnapshot>,
}

// ── Ledger form structs (Expenses & Income) ────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerKind {
    Expense,
    Income,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftTarget {
    Add,
    Edit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldId {
    Name,
    CatSrc,
    Amount,
    Date,
    Notes,
}

#[derive(Debug, Clone)]
pub struct BulkEditForm {
    pub set_name: bool,
    pub set_cat_src: bool,
    pub set_amount: bool,
    pub set_date: bool,
    pub set_notes: bool,
    pub name: String,
    pub cat_src: String,
    pub amount: String,
    pub date: String,
    pub notes: String,
}

impl Default for BulkEditForm {
    fn default() -> Self {
        Self {
            set_name: false,
            set_cat_src: false,
            set_amount: false,
            set_date: false,
            set_notes: false,
            name: String::new(),
            cat_src: String::new(),
            amount: String::new(),
            date: today_iso(),
            notes: String::new(),
        }
    }
}

pub struct LedgerForm {
    pub draft: Draft,
    pub single_mode: bool,
    pub bulk_text: String,
    pub bulk_status: Option<(bool, String)>,
    pub search: String,
    pub selected: BTreeSet<String>,
    pub editing_id: Option<String>,
    pub edit_draft: Draft,
    pub bulk_edit: BulkEditForm,
    pub bulk_edit_open: bool,
    pub table_error: Option<String>,
}

impl Default for LedgerForm {
    fn default() -> Self {
        Self {
            draft: Draft::default(),
            single_mode: true,
            bulk_text: String::new(),
            bulk_status: None,
            search: String::new(),
            selected: BTreeSet::new(),
            editing_id: None,
            edit_draft: Draft::default(),
            bulk_edit: BulkEditForm::default(),
            bulk_edit_open: false,
            table_error: None,
        }
    }
}

// ── Investments form structs ──────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct InvDraft {
    pub name: String,
    pub kind: String,
    pub currency: Currency,
    pub total_cost: String,
    pub total_market_value: String,
    pub exchange_rate: String,
    pub updated_at: String,
}

impl Default for InvDraft {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: String::new(),
            currency: Currency::CAD,
            total_cost: String::new(),
            total_market_value: String::new(),
            exchange_rate: "1".to_string(),
            updated_at: now_local_input_value(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvFormKind {
    Add,
    Edit,
    Bulk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvField {
    Name,
    Kind,
    Currency,
    Cost,
    MarketValue,
    Fx,
    UpdatedAt,
}

#[derive(Debug, Clone)]
pub struct InvBulkEdit {
    pub set_type: bool,
    pub r#type: String,
    pub set_currency: bool,
    pub currency: Currency,
    pub set_total_cost: bool,
    pub total_cost: String,
    pub set_total_market_value: bool,
    pub total_market_value: String,
    pub set_exchange_rate: bool,
    pub exchange_rate: String,
    pub set_updated_at: bool,
    pub updated_at: String,
}

impl Default for InvBulkEdit {
    fn default() -> Self {
        Self {
            set_type: false,
            r#type: String::new(),
            set_currency: false,
            currency: Currency::CAD,
            set_total_cost: false,
            total_cost: String::new(),
            set_total_market_value: false,
            total_market_value: String::new(),
            set_exchange_rate: false,
            exchange_rate: "1".to_string(),
            set_updated_at: false,
            updated_at: now_local_input_value(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvBulkField {
    Type,
    Currency,
    Cost,
    MarketValue,
    Fx,
    UpdatedAt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapFormKind {
    Add,
    Edit,
    BulkEdit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapField {
    Cost,
    MarketValue,
    Fx,
    RecordedAt,
}

#[derive(Debug, Clone)]
pub struct SnapDraft {
    pub total_cost: String,
    pub total_market_value: String,
    pub exchange_rate: String,
    pub recorded_at: String,
}

impl Default for SnapDraft {
    fn default() -> Self {
        Self {
            total_cost: String::new(),
            total_market_value: String::new(),
            exchange_rate: "1".to_string(),
            recorded_at: now_local_input_value(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SnapBulkEdit {
    pub set_cost: bool,
    pub set_mv: bool,
    pub set_fx: bool,
    pub set_time: bool,
    pub draft: SnapDraft,
}

pub struct SnapFormState {
    pub show_add: bool,
    pub single_mode: bool,
    pub draft: SnapDraft,
    pub edit_draft: SnapDraft,
    pub editing_id: Option<String>,
    pub bulk_text: String,
    pub bulk_edit: SnapBulkEdit,
    pub bulk_edit_open: bool,
    pub error: Option<String>,
}

impl Default for SnapFormState {
    fn default() -> Self {
        Self {
            show_add: false,
            single_mode: true,
            draft: SnapDraft::default(),
            edit_draft: SnapDraft::default(),
            editing_id: None,
            bulk_text: String::new(),
            bulk_edit: SnapBulkEdit::default(),
            bulk_edit_open: false,
            error: None,
        }
    }
}

pub struct InvestmentsUi {
    pub draft: InvDraft,
    pub edit_draft: InvDraft,
    pub single_mode: bool,
    pub bulk_text: String,
    pub bulk_status: Option<(bool, String)>,
    pub selected: BTreeSet<String>,
    pub expanded: BTreeSet<String>,
    pub editing_id: Option<String>,
    pub bulk_edit: InvBulkEdit,
    pub bulk_edit_open: bool,
    pub mass_open: bool,
    pub mass_drafts: BTreeMap<String, (String, String, String)>,
    pub mass_recorded_at: String,
    pub snap_forms: BTreeMap<String, SnapFormState>,
}

impl Default for InvestmentsUi {
    fn default() -> Self {
        Self {
            draft: InvDraft::default(),
            edit_draft: InvDraft::default(),
            single_mode: true,
            bulk_text: String::new(),
            bulk_status: None,
            selected: BTreeSet::new(),
            expanded: BTreeSet::new(),
            editing_id: None,
            bulk_edit: InvBulkEdit::default(),
            bulk_edit_open: false,
            mass_open: false,
            mass_drafts: BTreeMap::new(),
            mass_recorded_at: now_local_input_value(),
            snap_forms: BTreeMap::new(),
        }
    }
}

// ── FIRE form ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FireField {
    AnnualExpenses,
    WithdrawalRate,
    Portfolio,
    AnnualSavings,
    ExpectedReturn,
    Inflation,
    CurrentAge,
    RetireAge,
    CoastStartAge,
    EndAge,
    McStdDev,
    McNumSims,
}

#[derive(Debug, Clone)]
pub struct FireForm {
    pub initialized: bool,
    pub annual_expenses: String,
    pub withdrawal_rate: String,
    pub portfolio: String,
    pub annual_savings: String,
    pub expected_return: String,
    pub inflation: String,
    pub current_age: String,
    pub retire_age: String,
    pub coast_start_age: String,
    pub end_age: String,
    pub mc_std_dev: String,
    pub mc_num_sims: String,
    pub mc_result: Option<Arc<MonteCarloResult>>,
    pub mc_running: bool,
    pub mc_gen: u64,
}

impl Default for FireForm {
    fn default() -> Self {
        Self {
            initialized: false,
            annual_expenses: "0".into(),
            withdrawal_rate: "2".into(),
            portfolio: "0".into(),
            annual_savings: "0".into(),
            expected_return: "7".into(),
            inflation: "2.5".into(),
            current_age: "28".into(),
            retire_age: "40".into(),
            coast_start_age: "30".into(),
            end_age: "95".into(),
            mc_std_dev: "12".into(),
            mc_num_sims: "10000".into(),
            mc_result: None,
            mc_running: false,
            mc_gen: 0,
        }
    }
}

// ── Confirmation modal ────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    DeleteRow {
        table: &'static str,
        id: String,
    },
    BulkDeleteRows {
        table: &'static str,
        ids: Vec<String>,
    },
}

#[derive(Debug, Clone)]
pub struct ConfirmSpec {
    pub title: String,
    pub body: String,
    pub confirm_label: String,
    pub action: ConfirmAction,
}

// ── Messages ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum Message {
    Auth(AuthMsg),
    DataLoaded(Result<BudgetData, String>),
    OpFinished(Result<Option<String>, String>),
    SelectTab(BudgetTab),
    Refresh,
    AutoRefresh,
    BannerClear(u64),
    DarkMode(bool),
    MenuEvents(Vec<String>),
    KeyPressed(Key, keyboard::Modifiers),
    WindowOpened(window::Id),
    DragWindow,
    CloseRequested,
    ApplyScroll(f32),
    RequestScreenshot,
    ScreenshotReady(Arc<window::Screenshot>),
    ConfirmYes,
    ConfirmNo,

    // Dashboard
    RangePresetSelected(RangePreset),
    CustomRangeField { is_start: bool, value: String },
    MonthlyViewChart(bool),

    // Ledgers
    LedgerAddMode(LedgerKind, bool),
    LedgerDraftField(LedgerKind, DraftTarget, FieldId, String),
    LedgerBulkText(LedgerKind, String),
    LedgerAddSubmit(LedgerKind),
    LedgerBulkSubmit(LedgerKind),
    LedgerSearch(String),
    LedgerToggleRow(LedgerKind, String),
    LedgerToggleAll(LedgerKind),
    LedgerClearSelection(LedgerKind),
    LedgerStartEdit(LedgerKind, String),
    LedgerCancelEdit(LedgerKind),
    LedgerSaveEdit(LedgerKind),
    LedgerAskDeleteRow(LedgerKind, String),
    LedgerAskBulkDelete(LedgerKind),
    LedgerToggleBulkEdit(LedgerKind),
    LedgerBulkToggle(LedgerKind, FieldId, bool),
    BulkEditValue(LedgerKind, FieldId, String),
    LedgerBulkApply(LedgerKind),

    // Investments
    InvAddMode(bool),
    InvDraftField(InvFormKind, InvField, String),
    InvBulkPasteText(String),
    InvAddSubmit,
    InvBulkSubmit,
    InvToggleRow(String),
    InvToggleAll,
    InvClearSelection,
    InvToggleBulkEdit,
    InvBulkToggle(InvBulkField, bool),
    InvBulkValue(InvBulkField, String),
    InvBulkApply,
    InvStartEdit(String),
    InvCancelEdit,
    InvSaveEdit,
    InvAskDelete(String),
    InvAskBulkDelete,
    InvToggleExpand(String),
    InvMassToggle,
    InvMassClose,
    InvMassRecordedAt(String),
    InvMassField(String, String, String),
    InvMassSave,
    InvMassSaved(Result<(), String>),

    // Snapshots
    SnapToggleAdd(String),
    SnapSetAddMode(String, bool),
    SnapDraftField(String, SnapFormKind, SnapField, String),
    SnapBulkPasteText(String, String),
    SnapAddSubmit(String),
    SnapBulkSubmit(String),
    SnapToggleBulkEdit(String),
    SnapBulkToggle(String, SnapField, bool),
    SnapBulkApply(String),
    SnapToggleRow(String),
    SnapToggleAll(String, Vec<String>),
    SnapClearSelection,
    SnapStartEdit(String, String),
    SnapCancelEdit(String),
    SnapSaveEdit(String),
    SnapAskDelete(String, String),
    SnapAskBulkDelete(String),

    // FIRE
    FireField(FireField, String),
    FireMcDone(u64, Option<Arc<MonteCarloResult>>),
}

pub struct State {
    pub auth: AuthState,
    pub dark: bool,
    pub embedded: bool,
    pub tab: BudgetTab,
    pub loading: bool,
    pub refreshing: bool,
    pub mutating: bool,
    pub data: BudgetData,
    pub load_error: Option<String>,
    pub banner: Option<(BannerKind, String)>,
    pub banner_gen: u64,
    pub confirm: Option<ConfirmSpec>,
    pub main_id: Option<window::Id>,
    pub menu_installed: bool,
    pub screenshot_path: Option<PathBuf>,
    pub screenshot_done: bool,

    pub all_start: NaiveDate,
    pub range: TimeRange,
    pub custom_start: String,
    pub custom_end: String,
    pub monthly_chart_view: bool,

    pub expense_form: LedgerForm,
    pub income_form: LedgerForm,
    pub inv: InvestmentsUi,
    pub fire: FireForm,
    pub snap_selected: BTreeSet<String>,
}

fn initial_scroll_arg() -> Option<f32> {
    let args: Vec<String> = std::env::args().collect();
    args.windows(2)
        .find(|w| w[0] == "--scroll")
        .and_then(|w| w[1].parse().ok())
        .or_else(|| {
            args.iter()
                .find_map(|a| a.strip_prefix("--scroll="))
                .and_then(|v| v.parse().ok())
        })
}

fn initial_tab() -> BudgetTab {
    let args: Vec<String> = std::env::args().collect();
    let val = args
        .windows(2)
        .find(|w| w[0] == "--tab")
        .map(|w| w[1].as_str())
        .or_else(|| args.iter().find_map(|a| a.strip_prefix("--tab=")));
    match val {
        Some("expenses") => BudgetTab::Expenses,
        Some("income") => BudgetTab::Income,
        Some("investments") => BudgetTab::Investments,
        Some("fire") => BudgetTab::Fire,
        _ => BudgetTab::Dashboard,
    }
}

pub(crate) fn parse_screenshot_arg() -> Option<PathBuf> {
    let args: Vec<String> = std::env::args().collect();
    for i in 0..args.len() {
        if let Some(p) = args[i].strip_prefix("--screenshot=") {
            return Some(PathBuf::from(p));
        }
        if args[i] == "--screenshot" {
            if let Some(p) = args.get(i + 1) {
                return Some(PathBuf::from(p));
            }
        }
    }
    None
}

pub fn boot_embedded() -> (State, Task<Message>) {
    let (mut s, t) = boot();
    s.embedded = true;
    s.screenshot_path = None;
    (s, t)
}

fn boot() -> (State, Task<Message>) {
    let dark = match std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
    {
        Ok(out) => String::from_utf8_lossy(&out.stdout).trim() == "Dark",
        Err(_) => false,
    };
    let (auth, auth_task) = AuthState::new(
        AccessPolicy::WhitelistTable,
        true,
        "https://developersam.com/budget",
    );
    let today = sam_desktop_core::date::today();
    let all_start = NaiveDate::from_ymd_opt(today.year() - 1, 1, 1).unwrap_or(today);
    let range = sam_desktop_core::budget::range_from_preset(RangePreset::M12, all_start);
    (
        State {
            auth,
            dark,
            embedded: false,
            tab: initial_tab(),
            loading: false,
            refreshing: false,
            mutating: false,
            data: BudgetData {
                expenses: Vec::new(),
                incomes: Vec::new(),
                investments: Vec::new(),
                snapshots: Vec::new(),
            },
            load_error: None,
            banner: None,
            banner_gen: 0,
            confirm: None,
            main_id: None,
            menu_installed: false,
            screenshot_path: parse_screenshot_arg(),
            screenshot_done: false,
            all_start,
            range,
            custom_start: today_iso(),
            custom_end: today_iso(),
            monthly_chart_view: false,
            expense_form: LedgerForm::default(),
            income_form: LedgerForm::default(),
            inv: InvestmentsUi::default(),
            fire: FireForm::default(),
            snap_selected: BTreeSet::new(),
        },
        {
            let mut t = auth_task.map(Message::Auth);
            if let Some(px) = initial_scroll_arg() {
                t = Task::batch(vec![
                    t,
                    Task::perform(
                        async move {
                            tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                            px
                        },
                        Message::ApplyScroll,
                    ),
                ]);
            }
            t
        },
    )
}

pub(crate) fn fetch_all(client: &Supabase) -> Task<Message> {
    let c = client.clone();
    Task::perform(
        async move {
            let uid = c.user_id().await;
            let filter = format!("user_id=eq.{uid}");
            let q = format!("select=*&{filter}");
            let (exp, inc, inv, snap) = tokio::join!(
                c.select_all("expenses", &q, Some("date.desc")),
                c.select_all("incomes", &q, Some("date.desc")),
                c.select_all("investments", &q, Some("updated_at.desc")),
                c.select_all("investment_snapshots", &q, Some("recorded_at.desc")),
            );
            Ok(BudgetData {
                expenses: exp.map_err(|e| e.to_string())?,
                incomes: inc.map_err(|e| e.to_string())?,
                investments: inv.map_err(|e| e.to_string())?,
                snapshots: snap.map_err(|e| e.to_string())?,
            })
        },
        Message::DataLoaded,
    )
}

pub(crate) fn sort_data(data: &mut BudgetData) {
    data.expenses.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then_with(|| b.created_at.cmp(&a.created_at))
    });
    data.incomes.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then_with(|| b.created_at.cmp(&a.created_at))
    });
    data.investments
        .sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    data.snapshots
        .sort_by(|a, b| b.recorded_at.cmp(&a.recorded_at));
}

pub(crate) fn show_banner(state: &mut State, kind: BannerKind, msg: &str) -> Task<Message> {
    state.banner_gen += 1;
    let gen = state.banner_gen;
    state.banner = Some((kind, msg.to_string()));
    Task::perform(
        async move {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            gen
        },
        Message::BannerClear,
    )
}

pub(crate) fn refresh_task(state: &mut State, initial: bool) -> Task<Message> {
    let Some(c) = state.auth.client.clone() else {
        return Task::none();
    };
    if initial {
        state.loading = true;
    } else {
        state.refreshing = true;
    }
    state.load_error = None;
    fetch_all(&c)
}

pub(crate) fn op_task(
    state: &mut State,
    fut: impl std::future::Future<Output = Result<Option<String>, String>> + Send + 'static,
) -> Task<Message> {
    state.mutating = true;
    Task::perform(fut, Message::OpFinished)
}

pub(crate) fn validate_inv_draft(d: &InvDraft) -> Result<(f64, f64, f64, String), String> {
    if d.name.trim().is_empty() {
        return Err("Name is required.".into());
    }
    if d.kind.trim().is_empty() {
        return Err("Type is required.".into());
    }
    let cost = sam_desktop_core::budget::parse_non_neg_float(&d.total_cost)
        .ok_or("Total cost must be ≥ 0.")?;
    let value = sam_desktop_core::budget::parse_non_neg_float(&d.total_market_value)
        .ok_or("Total market value must be ≥ 0.")?;
    let fx = if d.currency == Currency::CAD {
        if sam_desktop_core::budget::js_number(&d.exchange_rate.replace(',', "")) != 1.0 {
            return Err("Exchange rate must be 1 for CAD.".into());
        }
        1.0
    } else {
        sam_desktop_core::budget::parse_pos_float(&d.exchange_rate)
            .ok_or("Exchange rate must be > 0.")?
    };
    if d.updated_at.is_empty() {
        return Err("Updated at is required.".into());
    }
    let iso = sam_desktop_core::date::local_input_value_to_iso(&d.updated_at)
        .ok_or("Invalid updated at — use YYYY-MM-DDTHH:MM.")?;
    Ok((cost, value, fx, iso))
}

pub(crate) fn snapshot_payload(
    user_id: &str,
    investment_id: &str,
    cost: f64,
    mv: f64,
    fx: f64,
    recorded_at: &str,
) -> Value {
    json!({
        "user_id": user_id,
        "investment_id": investment_id,
        "total_cost": cost,
        "total_market_value": mv,
        "exchange_rate": fx,
        "recorded_at": recorded_at,
    })
}

pub(crate) fn validate_snap_draft(d: &SnapDraft) -> Result<(f64, f64, f64, String), String> {
    let cost = sam_desktop_core::budget::parse_non_neg_float(&d.total_cost)
        .ok_or("Total cost must be ≥ 0.")?;
    let value = sam_desktop_core::budget::parse_non_neg_float(&d.total_market_value)
        .ok_or("Total market value must be ≥ 0.")?;
    let rate = sam_desktop_core::budget::parse_pos_float(&d.exchange_rate)
        .ok_or("Exchange rate must be > 0.")?;
    if d.recorded_at.is_empty() {
        return Err("Recorded at is required.".into());
    }
    let iso = sam_desktop_core::date::local_input_value_to_iso(&d.recorded_at)
        .ok_or("Invalid recorded at — use YYYY-MM-DDTHH:MM.")?;
    Ok((cost, value, rate, iso))
}

pub(crate) fn prune_selection(sel: &mut BTreeSet<String>, valid_ids: impl Iterator<Item = String>) {
    let valid: BTreeSet<String> = valid_ids.collect();
    sel.retain(|id| valid.contains(id));
}

pub(crate) fn exec_confirm(state: &mut State) -> Task<Message> {
    let Some(spec) = state.confirm.take() else {
        return Task::none();
    };
    let Some(client) = state.auth.client.clone() else {
        return Task::none();
    };
    match spec.action {
        ConfirmAction::DeleteRow { table, id } => op_task(state, async move {
            client
                .delete(table, &format!("id=eq.{id}"))
                .await
                .map_err(|e| sam_desktop_core::budget::friendly_mutation_error(&e.to_string()))?;
            Ok(None)
        }),
        ConfirmAction::BulkDeleteRows { table, ids } => {
            if ids.is_empty() {
                return Task::none();
            }
            op_task(state, async move {
                client
                    .delete(
                        table,
                        &format!("id={}", sam_desktop_core::budget::in_ids_query(&ids)),
                    )
                    .await
                    .map_err(|e| {
                        sam_desktop_core::budget::friendly_mutation_error(&e.to_string())
                    })?;
                Ok(None)
            })
        }
    }
}

pub fn update(state: &mut State, message: Message) -> Task<Message> {
    if !state.menu_installed && !state.embedded {
        state.menu_installed = true;
        install_native_menu(
            "Budget",
            vec![MenuActionSpec::new(
                "app.refresh",
                "Refresh Data",
                Some("Cmd+R"),
            )],
            vec![
                MenuActionSpec::new("view.tab.0", "Dashboard", Some("Cmd+1")),
                MenuActionSpec::new("view.tab.1", "Expenses", Some("Cmd+2")),
                MenuActionSpec::new("view.tab.2", "Income", Some("Cmd+3")),
                MenuActionSpec::new("view.tab.3", "Investments", Some("Cmd+4")),
                MenuActionSpec::new("view.tab.4", "FIRE", Some("Cmd+5")),
            ],
            Vec::new(),
        );
    }

    match message {
        Message::Auth(m) => {
            let was_ready = state.auth.is_ready();
            let t = state.auth.update(m).map(Message::Auth);
            if !was_ready && state.auth.is_ready() {
                return Task::batch(vec![t, refresh_task(state, true)]);
            }
            if !state.auth.is_ready() {
                state.loading = false;
            }
            t
        }
        Message::DataLoaded(Ok(mut data)) => {
            sort_data(&mut data);
            state.all_start = sam_desktop_core::budget::charts::earliest_data_month(
                &data.incomes,
                &data.expenses,
                &data.snapshots,
            );
            if state.range.preset == RangePreset::All {
                state.range.start = state.all_start;
            }
            prune_selection(
                &mut state.expense_form.selected,
                data.expenses.iter().map(|e| e.id.clone()),
            );
            prune_selection(
                &mut state.income_form.selected,
                data.incomes.iter().map(|i| i.id.clone()),
            );
            prune_selection(
                &mut state.inv.selected,
                data.investments.iter().map(|i| i.id.clone()),
            );
            prune_selection(
                &mut state.snap_selected,
                data.snapshots.iter().map(|s| s.id.clone()),
            );
            state.data = data;
            state.loading = false;
            state.refreshing = false;
            if state.tab == BudgetTab::Fire {
                ensure_fire_init(state);
                return fire_ui::schedule_mc_task(state);
            }
            Task::none()
        }
        Message::DataLoaded(Err(e)) => {
            state.loading = false;
            state.refreshing = false;
            if state.data.expenses.is_empty()
                && state.data.incomes.is_empty()
                && state.data.investments.is_empty()
            {
                state.load_error = Some(e);
            } else {
                return show_banner(state, BannerKind::Error, &e);
            }
            Task::none()
        }
        Message::OpFinished(Ok(msg)) => {
            state.mutating = false;
            if let Some(m) = msg {
                state.banner = Some((BannerKind::Success, m));
            }
            state.expense_form.table_error = None;
            state.income_form.table_error = None;
            let t1 = refresh_task(state, false);
            Task::batch(vec![t1, Task::none()])
        }
        Message::OpFinished(Err(e)) => {
            state.mutating = false;
            show_banner(
                state,
                BannerKind::Error,
                &sam_desktop_core::budget::friendly_mutation_error(&e),
            )
        }
        Message::SelectTab(tab) => {
            state.tab = tab;
            if tab == BudgetTab::Fire {
                ensure_fire_init(state);
                return fire_ui::schedule_mc_task(state);
            }
            Task::none()
        }
        Message::Refresh => refresh_task(state, false),
        Message::AutoRefresh => {
            if state.auth.is_ready() && !state.mutating && !state.loading && !state.refreshing {
                return refresh_task(state, false);
            }
            Task::none()
        }
        Message::BannerClear(gen) => {
            if state.banner_gen == gen {
                state.banner = None;
            }
            Task::none()
        }
        Message::DarkMode(dark) => {
            state.dark = dark;
            Task::none()
        }
        Message::MenuEvents(ids) => {
            let mut tasks = Vec::new();
            for id in ids {
                match id.as_str() {
                    "app.refresh" => tasks.push(update(state, Message::Refresh)),
                    "view.tab.0" => {
                        tasks.push(update(state, Message::SelectTab(BudgetTab::Dashboard)))
                    }
                    "view.tab.1" => {
                        tasks.push(update(state, Message::SelectTab(BudgetTab::Expenses)))
                    }
                    "view.tab.2" => {
                        tasks.push(update(state, Message::SelectTab(BudgetTab::Income)))
                    }
                    "view.tab.3" => {
                        tasks.push(update(state, Message::SelectTab(BudgetTab::Investments)))
                    }
                    "view.tab.4" => tasks.push(update(state, Message::SelectTab(BudgetTab::Fire))),
                    _ => {}
                }
            }
            Task::batch(tasks)
        }
        Message::KeyPressed(key, mods) => {
            if mods.command() {
                if let Key::Character(c) = &key {
                    match c.as_str() {
                        "r" => return update(state, Message::Refresh),
                        "1" => return update(state, Message::SelectTab(BudgetTab::Dashboard)),
                        "2" => return update(state, Message::SelectTab(BudgetTab::Expenses)),
                        "3" => return update(state, Message::SelectTab(BudgetTab::Income)),
                        "4" => return update(state, Message::SelectTab(BudgetTab::Investments)),
                        "5" => return update(state, Message::SelectTab(BudgetTab::Fire)),
                        _ => {}
                    }
                }
            } else if matches!(key, Key::Named(iced::keyboard::key::Named::Escape)) {
                state.confirm = None;
                return Task::none();
            }
            Task::none()
        }
        Message::WindowOpened(id) => {
            state.main_id = Some(id);
            Task::none()
        }
        Message::DragWindow => {
            if let Some(id) = state.main_id {
                return chrome::drag_task(id);
            }
            Task::none()
        }
        Message::CloseRequested => {
            if let Some(id) = state.main_id {
                return chrome::close_main(id);
            }
            Task::none()
        }
        Message::ApplyScroll(px) => iced::widget::operation::scroll_to(
            "budget-main-scroll",
            iced::widget::scrollable::AbsoluteOffset {
                x: None,
                y: Some(px),
            },
        ),
        Message::RequestScreenshot => {
            if state.embedded {
                return Task::none();
            }
            if !state.screenshot_done {
                if let Some(id) = state.main_id {
                    state.screenshot_done = true;
                    return chrome::capture_task(id).map(|s| Message::ScreenshotReady(Arc::new(s)));
                }
            }
            Task::none()
        }
        Message::ScreenshotReady(shot) => {
            if let Some(p) = &state.screenshot_path {
                chrome::save_screenshot(p, &shot);
            }
            std::process::exit(0);
        }
        Message::ConfirmYes => exec_confirm(state),
        Message::ConfirmNo => {
            state.confirm = None;
            Task::none()
        }

        other => {
            if let Some(t) = ledger::update_ledger(state, &other) {
                return t;
            }
            if let Some(t) = dashboard::update_dashboard(state, &other) {
                return t;
            }
            if let Some(t) = investments::update_investments(state, &other) {
                return t;
            }
            if let Some(t) = fire_ui::update_fire(state, &other) {
                return t;
            }
            Task::none()
        }
    }
}

pub fn local_subscription(_state: &State) -> Subscription<Message> {
    iced::time::every(std::time::Duration::from_secs(20)).map(|_| Message::AutoRefresh)
}

pub fn view_main(state: &State) -> Element<'_, Message> {
    if !state.auth.is_ready() {
        return state
            .auth
            .view(
                state.dark,
                "Budget",
                "Sign in to view your dashboard.",
                "Access denied — your account is not on the whitelist.",
            )
            .map(Message::Auth);
    }

    let t = theme::tokens(state.dark);
    let sync_note: Element<'_, Message> = if state.refreshing {
        text("Syncing…").size(12).color(t.text_secondary).into()
    } else {
        container(text("")).into()
    };
    let trailing = row![
        sync_note,
        button(text("Refresh").size(12))
            .style(move |_, s| theme::push_button(state.dark, s))
            .padding([5, 12])
            .on_press(Message::Refresh),
        button(text("Sign Out").size(12))
            .style(move |_, s| theme::push_button(state.dark, s))
            .padding([5, 12])
            .on_press(Message::Auth(AuthMsg::SignOut)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let toolbar = chrome::top_toolbar(
        "Budget",
        Some(&state.auth.signed_in_email.clone().unwrap_or_default()),
        trailing.into(),
        Message::DragWindow,
        state.dark,
    );

    let mut tab_row = row![].spacing(4).width(Length::Fill);
    for tab in BudgetTab::ALL {
        let active = state.tab == tab;
        tab_row = tab_row.push(
            button(text(tab.label()).size(13).font(theme::font(if active {
                Weight::Semibold
            } else {
                Weight::Medium
            })))
            .width(Length::Fill)
            .style(move |_, s| tab_bar_button(state.dark, active, s))
            .padding(Padding {
                top: 8.0,
                right: 8.0,
                bottom: 8.0,
                left: 8.0,
            })
            .on_press(Message::SelectTab(tab)),
        );
    }
    let tabs = container(tab_row).width(Length::Fill).style(move |_| {
        let mut s = theme::toolbar(state.dark);
        s.border = iced::border::Border {
            color: t.separator,
            width: 1.0,
            radius: iced::border::Radius::default(),
        };
        s
    });

    let content: Element<'_, Message> = if state.loading
        && state.data.expenses.is_empty()
        && state.data.incomes.is_empty()
        && state.data.investments.is_empty()
    {
        container(text("Loading…").size(14).color(t.text_secondary))
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
    } else if let Some(err) = &state.load_error {
        container(
            column![
                text("Could not load budget data")
                    .size(16)
                    .font(theme::font(Weight::Semibold)),
                widgets::banner(err, BannerKind::Error, state.dark),
                button(text("Retry").size(13))
                    .style(move |_, s| theme::push_button(state.dark, s))
                    .padding([6, 14])
                    .on_press(Message::Refresh),
            ]
            .spacing(12)
            .max_width(480.0),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    } else {
        let inner = match state.tab {
            BudgetTab::Dashboard => state.dashboard_view(),
            BudgetTab::Expenses => state.ledger_view(LedgerKind::Expense),
            BudgetTab::Income => state.ledger_view(LedgerKind::Income),
            BudgetTab::Investments => state.investments_view(),
            BudgetTab::Fire => state.fire_view(),
        };
        let centered = container(container(inner).max_width(1160.0).width(Length::Fill))
            .width(Length::Fill)
            .center_x(Length::Fill)
            .padding(Padding {
                top: 20.0,
                right: 24.0,
                bottom: 36.0,
                left: 24.0,
            });
        scrollable(centered)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_, s| theme::scrollable_style(state.dark, s))
            .into()
    };

    let mut right = column![toolbar, tabs];
    if let Some((kind, msg)) = &state.banner {
        right = right.push(
            container(widgets::banner(msg, *kind, state.dark)).padding(Padding {
                top: 10.0,
                right: 24.0,
                bottom: 0.0,
                left: 24.0,
            }),
        );
    }
    right = right.push(content);

    let base: Element<'_, Message> = container(right.width(Length::Fill).height(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| theme::window_container(state.dark))
        .into();

    if let Some(spec) = &state.confirm {
        return widgets::confirm_overlay(
            base,
            &spec.title,
            &spec.body,
            &spec.confirm_label,
            true,
            Message::ConfirmNo,
            Message::ConfirmYes,
            state.dark,
        );
    }
    base
}

fn tab_bar_button(
    dark: bool,
    active: bool,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let t = theme::tokens(dark);
    iced::widget::button::Style {
        text_color: if active || matches!(status, iced::widget::button::Status::Hovered) {
            t.accent
        } else {
            t.text_secondary
        },
        background: Some(iced::Background::Color(
            if matches!(status, iced::widget::button::Status::Hovered) && !active {
                t.hover_bg
            } else {
                Color::TRANSPARENT
            },
        )),
        border: iced::border::Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: theme::rounded(6.0),
        },
        shadow: Default::default(),
        snap: true,
    }
}

pub(crate) fn ensure_fire_init(state: &mut State) {
    if state.fire.initialized || state.loading {
        return;
    }
    let today = sam_desktop_core::date::today();
    let defaults = fire::compute_defaults(
        &state.data.expenses,
        &state.data.incomes,
        &state.data.investments,
        today,
    );
    state.fire.annual_expenses = format!("{}", fire::round2(defaults.annual_expenses));
    state.fire.portfolio = format!("{}", fire::round2(defaults.portfolio));
    state.fire.annual_savings = format!("{}", fire::round2(defaults.annual_savings));
    state.fire.current_age = format!("{}", today.year() - 1998);
    state.fire.initialized = true;
}
