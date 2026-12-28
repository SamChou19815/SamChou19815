use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::mpsc;
use std::sync::OnceLock;

use chrono::NaiveDate;
use objc2::rc::Retained;
use objc2_app_kit::{NSOutlineView, NSProgressIndicator, NSTextField, NSTextView, NSWindow};
use objc2_foundation::MainThreadMarker;
use serde_json::{json, Value};
use tokio::runtime::Runtime;

use sam_desktop_core::budget::fire::MonteCarloResult;
use sam_desktop_core::budget::RangePreset;
use sam_desktop_core::in_canada::TravelDays;
use sam_desktop_core::supabase::{remove_session_file, Supabase};
use sam_desktop_core::wwm::types::WwmDocument;

use crate::budget::{BudgetData, FireForm};
use crate::small_apps::gear::{GearUi, APP_ID as GEAR_APP_ID};
use crate::small_apps::json_editor::EDITABLE_APPS;

use super::objc::CanvasView;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeafId {
    IcCounter,
    IcTravel,
    BudgetDash,
    BudgetExp,
    BudgetInc,
    BudgetInv,
    BudgetFire,
    RsaGear,
    RsaJson,
}

impl LeafId {
    pub const ALL: [LeafId; 9] = [
        Self::IcCounter,
        Self::IcTravel,
        Self::BudgetDash,
        Self::BudgetExp,
        Self::BudgetInc,
        Self::BudgetInv,
        Self::BudgetFire,
        Self::RsaGear,
        Self::RsaJson,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::IcCounter => "Counter",
            Self::IcTravel => "Travel & PR Dates",
            Self::BudgetDash => "Dashboard",
            Self::BudgetExp => "Expenses",
            Self::BudgetInc => "Income",
            Self::BudgetInv => "Investments",
            Self::BudgetFire => "FIRE",
            Self::RsaGear => "装备词条",
            Self::RsaJson => "JSON Editor",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::IcCounter => "calendar",
            Self::IcTravel => "airplane",
            Self::BudgetDash => "chart.bar",
            Self::BudgetExp => "creditcard",
            Self::BudgetInc => "banknote",
            Self::BudgetInv => "chart.line.uptrend.xyaxis",
            Self::BudgetFire => "flame",
            Self::RsaGear => "shield.lefthalf.filled",
            Self::RsaJson => "curlybraces",
        }
    }

    pub fn group_index(self) -> usize {
        match self {
            Self::IcCounter | Self::IcTravel => 0,
            Self::BudgetDash
            | Self::BudgetExp
            | Self::BudgetInc
            | Self::BudgetInv
            | Self::BudgetFire => 1,
            Self::RsaGear | Self::RsaJson => 2,
        }
    }
}

pub const GROUP_NAMES: [&str; 3] = ["In-Canada", "Budget", "Random Small Apps"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthPhase {
    Checking,
    SignedOut,
    Ready,
    Denied,
}

pub struct AuthModel {
    pub client: Option<Supabase>,
    pub phase: AuthPhase,
    pub email: Option<String>,
    pub is_owner: bool,
    pub budget_ok: bool,
    pub email_input: String,
    pub password_input: String,
    pub busy: bool,
    pub error: Option<String>,
    pub info: Option<String>,
}

impl Default for AuthModel {
    fn default() -> Self {
        Self {
            client: None,
            phase: AuthPhase::Checking,
            email: None,
            is_owner: false,
            budget_ok: false,
            email_input: String::new(),
            password_input: String::new(),
            busy: false,
            error: None,
            info: None,
        }
    }
}

pub struct IcModel {
    pub loading: bool,
    pub load_error: Option<String>,
    pub today: NaiveDate,
    pub saved_text: String,
    pub draft_text: String,
    pub saved_pr: String,
    pub draft_pr: String,
    pub travel_key: String,
    pub saving: bool,
    pub status: Option<(bool, String)>,
    pub add_date_input: String,
}

impl Default for IcModel {
    fn default() -> Self {
        Self {
            loading: false,
            load_error: None,
            today: sam_desktop_core::date::today(),
            saved_text: String::new(),
            draft_text: String::new(),
            saved_pr: String::new(),
            draft_pr: String::new(),
            travel_key: "today".into(),
            saving: false,
            status: None,
            add_date_input: sam_desktop_core::date::today_iso(),
        }
    }
}

impl IcModel {
    pub fn dirty(&self) -> bool {
        self.draft_text != self.saved_text || self.draft_pr.trim() != self.saved_pr.trim()
    }
    pub fn travel_days(&self) -> TravelDays {
        sam_desktop_core::in_canada::parse_travel_days(&self.draft_text)
    }
}

pub struct BudgetModel {
    pub data: BudgetData,
    pub loading: bool,
    pub load_error: Option<String>,
    pub status: Option<String>,
    pub mutating: bool,
    pub range_preset: RangePreset,
    pub custom_start: String,
    pub custom_end: String,
    pub monthly_chart: bool,
    pub exp_search: String,
    pub inc_search: String,
    pub exp_sort: (String, bool),
    pub inc_sort: (String, bool),
    pub inv_sort: (String, bool),
    pub snap_sort: (String, bool),
    pub month_sort: Option<(String, bool)>,
    pub exp_sel: BTreeSet<String>,
    pub inc_sel: BTreeSet<String>,
    pub inv_selected: Option<String>,
    pub fire: FireForm,
    pub fire_chart_view: bool,
}

impl Default for BudgetModel {
    fn default() -> Self {
        let today = sam_desktop_core::date::today_iso();
        Self {
            data: BudgetData {
                expenses: Vec::new(),
                incomes: Vec::new(),
                investments: Vec::new(),
                snapshots: Vec::new(),
            },
            loading: false,
            load_error: None,
            status: None,
            mutating: false,
            range_preset: RangePreset::M12,
            custom_start: today.clone(),
            custom_end: today,
            monthly_chart: false,
            exp_search: String::new(),
            inc_search: String::new(),
            exp_sort: ("date".into(), false),
            inc_sort: ("date".into(), false),
            inv_sort: ("updated_at".into(), false),
            snap_sort: ("recorded_at".into(), false),
            month_sort: None,
            exp_sel: BTreeSet::new(),
            inc_sel: BTreeSet::new(),
            inv_selected: None,
            fire: FireForm::default(),
            fire_chart_view: true,
        }
    }
}

pub struct GearModel {
    pub ui: GearUi,
    pub slot_filter: String,
    pub sel_gear_id: Option<String>,
    pub payoff_view: usize,
    pub saving_explicit: bool,
}

impl Default for GearModel {
    fn default() -> Self {
        Self {
            ui: GearUi::default(),
            slot_filter: "全部".into(),
            sel_gear_id: None,
            payoff_view: 0,
            saving_explicit: false,
        }
    }
}

pub struct JsonModel {
    pub app_id: String,
    pub text: String,
    pub loaded_for: Option<String>,
    pub loading: bool,
    pub saving: bool,
    pub dirty: bool,
    pub status: Option<(bool, String)>,
}

impl Default for JsonModel {
    fn default() -> Self {
        Self {
            app_id: EDITABLE_APPS[0].0.to_string(),
            text: String::new(),
            loaded_for: None,
            loading: false,
            saving: false,
            dirty: false,
            status: None,
        }
    }
}

pub struct UiHandles {
    pub window: Retained<NSWindow>,
    pub outline: Retained<NSOutlineView>,
    pub toolbar: Retained<objc2_app_kit::NSToolbar>,
    pub content_root: Retained<objc2_app_kit::NSView>,
    pub status_left: Retained<NSTextField>,
    pub status_right: Retained<NSTextField>,
    pub labels: BTreeMap<String, Retained<NSTextField>>,
    pub progress: BTreeMap<String, Retained<NSProgressIndicator>>,
    pub tables: BTreeMap<isize, Retained<super::objc::MenuTableView>>,
    pub text_views: BTreeMap<String, Retained<NSTextView>>,
    pub text_roles: BTreeMap<usize, String>,
    pub canvases: Vec<Retained<CanvasView>>,
    pub buttons: BTreeMap<String, Retained<objc2_app_kit::NSButton>>,
}

impl UiHandles {
    pub fn clear_transient(&mut self) {
        self.labels.clear();
        self.progress.clear();
        self.tables.clear();
        self.text_views.clear();
        self.text_roles.clear();
        self.canvases.clear();
        self.buttons.clear();
    }
}

pub struct AppState {
    pub mtm: MainThreadMarker,
    pub auth: AuthModel,
    pub selected: LeafId,
    pub ic: IcModel,
    pub budget: BudgetModel,
    pub gear: GearModel,
    pub json: JsonModel,
    pub ui: Option<UiHandles>,
    pub data_version: u64,
    pub table_cache: RefCell<BTreeMap<isize, (u64, std::rc::Rc<super::kit::TableData>)>>,
    pub rendered_key: Option<String>,
    pub suppress_selection: std::cell::Cell<bool>,
    pub mc_gen: u64,
    pub gear_load_gen: u64,
    pub json_gen: u64,
    pub ic_gen: u64,
    pub auto_refreshed: bool,
}

impl AppState {
    pub fn bump_version(&mut self) {
        self.data_version = self.data_version.wrapping_add(1);
    }

    pub fn visible_groups(&self) -> Vec<(&'static str, Vec<LeafId>)> {
        let mut groups = Vec::new();
        if self.auth.phase != AuthPhase::Ready {
            return groups;
        }
        if self.auth.is_owner {
            groups.push((GROUP_NAMES[0], vec![LeafId::IcCounter, LeafId::IcTravel]));
        }
        if self.auth.budget_ok || self.auth.is_owner {
            groups.push((
                GROUP_NAMES[1],
                vec![
                    LeafId::BudgetDash,
                    LeafId::BudgetExp,
                    LeafId::BudgetInc,
                    LeafId::BudgetInv,
                    LeafId::BudgetFire,
                ],
            ));
        }
        if self.auth.is_owner {
            groups.push((GROUP_NAMES[2], vec![LeafId::RsaGear, LeafId::RsaJson]));
        }
        groups
    }

    pub fn ensure_valid_selection(&mut self) {
        let groups = self.visible_groups();
        let flat: Vec<LeafId> = groups.into_iter().flat_map(|(_, v)| v).collect();
        if !flat.is_empty() && !flat.contains(&self.selected) {
            self.selected = flat[0];
        }
    }
}

#[derive(Default, Clone)]
pub struct Effects {
    pub sidebar: bool,
    pub sidebar_select: bool,
    pub toolbar: bool,
    pub rebuild_content: bool,
    pub refresh_labels: bool,
    pub reload_tables: BTreeSet<isize>,
    pub focus_role: Option<String>,
    pub sync_text: Vec<(String, String)>,
}

impl Effects {
    pub fn merge(&mut self, other: Effects) {
        self.sidebar |= other.sidebar;
        self.sidebar_select |= other.sidebar_select;
        self.toolbar |= other.toolbar;
        self.rebuild_content |= other.rebuild_content;
        self.refresh_labels |= other.refresh_labels;
        self.reload_tables.extend(other.reload_tables);
        self.sync_text.extend(other.sync_text);
        if other.focus_role.is_some() {
            self.focus_role = other.focus_role;
        }
    }
}

pub enum BgEvent {
    Bootstrap(Result<Option<Supabase>, String>),
    SignedIn(Result<Supabase, String>),
    PolicyDone {
        client: Supabase,
        email: String,
        is_owner: bool,
        budget_ok: bool,
    },
    IcLoaded(u64, Result<(String, String), String>),
    IcSaved(u64, Result<String, String>),
    BudgetLoaded(Result<BudgetData, String>),
    BudgetOp(Result<String, String>),
    McDone(u64, Option<Box<MonteCarloResult>>),
    GearLoaded(u64, Result<Value, String>),
    GearSaved(u64, Result<WwmDocument, String>),
    JsonLoaded(u64, Result<Option<Value>, String>),
    JsonSaved(u64, Result<(), String>),
}

fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .expect("build tokio runtime")
    })
}

fn channel() -> &'static (
    mpsc::Sender<BgEvent>,
    std::sync::Mutex<mpsc::Receiver<BgEvent>>,
) {
    static CH: OnceLock<(
        mpsc::Sender<BgEvent>,
        std::sync::Mutex<mpsc::Receiver<BgEvent>>,
    )> = OnceLock::new();
    CH.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        (tx, std::sync::Mutex::new(rx))
    })
}

pub fn drain_bg() -> Vec<BgEvent> {
    let mut out = Vec::new();
    if let Ok(rx) = channel().1.lock() {
        while let Ok(ev) = rx.try_recv() {
            out.push(ev);
        }
    }
    out
}

pub fn spawn_task<F>(fut: F)
where
    F: Future<Output = BgEvent> + Send + 'static,
{
    let tx = channel().0.clone();
    runtime().handle().spawn(async move {
        let ev = fut.await;
        let _ = tx.send(ev);
    });
}

async fn check_policy(client: Supabase) -> (String, bool, bool) {
    let email = client.email().await.unwrap_or_default();
    let is_owner = client.is_owner().await;
    let budget_ok = if is_owner {
        true
    } else {
        client.check_whitelist().await.unwrap_or(false)
    };
    (email, is_owner, budget_ok)
}

pub fn start_bootstrap() {
    spawn_task(async {
        match Supabase::connect_existing().await {
            Ok(Some(client)) => {
                let (email, is_owner, budget_ok) = check_policy(client.clone()).await;
                BgEvent::PolicyDone {
                    client,
                    email,
                    is_owner,
                    budget_ok,
                }
            }
            Ok(None) => BgEvent::Bootstrap(Ok(None)),
            Err(e) => BgEvent::Bootstrap(Err(e.to_string())),
        }
    });
}

pub fn start_sign_in(email: String, password: String) {
    spawn_task(async move {
        match Supabase::sign_in(&email, &password).await {
            Ok(client) => {
                let (email, is_owner, budget_ok) = check_policy(client.clone()).await;
                BgEvent::PolicyDone {
                    client,
                    email,
                    is_owner,
                    budget_ok,
                }
            }
            Err(e) => BgEvent::SignedIn(Err(e.to_string())),
        }
    });
}

pub fn start_sign_out(client: Option<Supabase>) {
    spawn_task(async move {
        if let Some(c) = client {
            c.sign_out().await;
        }
        remove_session_file();
        BgEvent::Bootstrap(Ok(None))
    });
}

pub fn fetch_ic(client: &Supabase) -> impl Future<Output = Result<(String, String), String>> {
    let c = client.clone();
    async move {
        let uid = c.user_id().await;
        let rows: Vec<Value> = c
            .select("in_canada", &format!("select=*&user_id=eq.{uid}"))
            .await
            .map_err(|e| e.to_string())?;
        if let Some(row) = rows.into_iter().next() {
            let text = row
                .get("missing_days")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let pr = row
                .get("pr_date")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Ok((text, pr))
        } else {
            Ok((String::new(), String::new()))
        }
    }
}

pub fn start_ic_load(client: &Supabase, gen: u64) {
    let c = client.clone();
    spawn_task(async move { BgEvent::IcLoaded(gen, fetch_ic(&c).await) });
}

pub fn start_ic_save(client: &Supabase, gen: u64, text: String, pr: String) {
    let c = client.clone();
    spawn_task(async move {
        let uid = c.user_id().await;
        let normalized = sam_desktop_core::in_canada::normalize_missing_lines(&text);
        let body = json!({
            "user_id": uid,
            "missing_days": normalized,
            "pr_date": if pr.is_empty() { Value::Null } else { Value::String(pr) },
            "updated_at": chrono::Utc::now().to_rfc3339(),
        });
        let res = c
            .upsert("in_canada", &body, "user_id")
            .await
            .map(|_| normalized)
            .map_err(|e| e.to_string());
        BgEvent::IcSaved(gen, res)
    });
}

pub fn start_budget_load(client: &Supabase) {
    let c = client.clone();
    spawn_task(async move {
        let uid = c.user_id().await;
        let filter = format!("user_id=eq.{uid}");
        let q = format!("select=*&{filter}");
        let (exp, inc, inv, snap) = tokio::join!(
            c.select_all("expenses", &q, Some("date.desc")),
            c.select_all("incomes", &q, Some("date.desc")),
            c.select_all("investments", &q, Some("updated_at.desc")),
            c.select_all("investment_snapshots", &q, Some("recorded_at.desc")),
        );
        let res: Result<BudgetData, String> = (|| {
            Ok(BudgetData {
                expenses: exp.map_err(|e| e.to_string())?,
                incomes: inc.map_err(|e| e.to_string())?,
                investments: inv.map_err(|e| e.to_string())?,
                snapshots: snap.map_err(|e| e.to_string())?,
            })
        })();
        BgEvent::BudgetLoaded(res)
    });
}

pub fn start_budget_op<F>(fut: F)
where
    F: Future<Output = Result<String, String>> + Send + 'static,
{
    spawn_task(async move { BgEvent::BudgetOp(fut.await) });
}

pub fn start_mc(input: sam_desktop_core::budget::fire::McInput, gen: u64) {
    spawn_task(async move {
        let res = tokio::task::spawn_blocking(move || {
            sam_desktop_core::budget::fire::monte_carlo_simulate(&input).map(Box::new)
        })
        .await
        .ok()
        .flatten();
        BgEvent::McDone(gen, res)
    });
}

pub fn start_gear_load(client: &Supabase, gen: u64) {
    let c = client.clone();
    spawn_task(async move {
        let uid = c.user_id().await;
        let res: Result<Value, String> = async move {
            let rows: Vec<Value> = c
                .select(
                    "random_small_apps",
                    &format!("select=data&user_id=eq.{uid}&app_id=eq.{GEAR_APP_ID}&limit=1"),
                )
                .await
                .map_err(|e| e.to_string())?;
            Ok(rows
                .into_iter()
                .next()
                .and_then(|r| r.get("data").cloned())
                .unwrap_or(Value::Null))
        }
        .await;
        BgEvent::GearLoaded(gen, res)
    });
}

pub fn start_gear_save(client: &Supabase, doc: WwmDocument, gen: u64) {
    use sam_desktop_core::wwm::types::{document_to_json, normalize_document};
    let c = client.clone();
    let pending = normalize_document(&document_to_json(&doc));
    let pending_json = document_to_json(&pending);
    spawn_task(async move {
        let uid = c.user_id().await;
        let body = json!({
            "user_id": uid,
            "app_id": GEAR_APP_ID,
            "data": pending_json,
            "updated_at": chrono::Utc::now().to_rfc3339(),
        });
        let res = c
            .upsert("random_small_apps", &body, "user_id,app_id")
            .await
            .map(|_| pending)
            .map_err(|e| e.to_string());
        BgEvent::GearSaved(gen, res)
    });
}

pub fn start_json_load(client: &Supabase, app_id: String, gen: u64) {
    let c = client.clone();
    spawn_task(async move {
        let uid = c.user_id().await;
        let res: Result<Option<Value>, String> = async move {
            let query = format!("select=data&user_id=eq.{uid}&app_id=eq.{app_id}&limit=1");
            let rows: Vec<Value> = c
                .select("random_small_apps", &query)
                .await
                .map_err(|e| e.to_string())?;
            Ok(rows.into_iter().next().and_then(|r| r.get("data").cloned()))
        }
        .await;
        BgEvent::JsonLoaded(gen, res)
    });
}

pub fn start_json_save(client: &Supabase, app_id: String, value: Value, gen: u64) {
    let c = client.clone();
    spawn_task(async move {
        let uid = c.user_id().await;
        let body = json!({
            "user_id": uid,
            "app_id": app_id,
            "data": value,
            "updated_at": chrono::Utc::now().to_rfc3339(),
        });
        let res = c
            .upsert("random_small_apps", &body, "user_id,app_id")
            .await
            .map_err(|e| e.to_string());
        BgEvent::JsonSaved(gen, res)
    });
}

impl IcModel {
    pub fn pr_date(&self) -> Option<NaiveDate> {
        sam_desktop_core::date::parse_date(&self.saved_pr)
    }
    pub fn milestone_stops(&self) -> Vec<sam_desktop_core::in_canada::Stop> {
        let days = sam_desktop_core::in_canada::parse_travel_days(&self.saved_text);
        sam_desktop_core::in_canada::build_stops(self.today, self.pr_date(), &days.away)
    }
    pub fn milestone_labels(&self) -> Vec<String> {
        self.milestone_stops()
            .into_iter()
            .map(|s| match s.date {
                Some(d) => format!("{} · {}", s.label, sam_desktop_core::date::format_date(d)),
                None => format!("{} · not set", s.label),
            })
            .collect()
    }
    pub fn milestone_selected_index(&self) -> usize {
        self.milestone_stops()
            .iter()
            .position(|s| s.key == self.travel_key)
            .unwrap_or(0)
    }
    pub fn selected_stop_key_at(&self, idx: usize) -> Option<String> {
        self.milestone_stops().get(idx).map(|s| s.key.clone())
    }
    pub fn last_recorded_display(&self) -> String {
        let days = sam_desktop_core::in_canada::parse_travel_days(&self.saved_text);
        sam_desktop_core::in_canada::last_recorded_day(&days)
            .map(sam_desktop_core::date::format_date)
            .unwrap_or_else(|| "none recorded".into())
    }
}

impl AppState {
    pub fn filtered_expenses(&self) -> Vec<sam_desktop_core::budget::Expense> {
        self.budget
            .data
            .expenses
            .iter()
            .filter(|e| {
                let mut fields = vec![e.name.clone(), e.category.clone(), e.date.clone()];
                if let Some(n) = &e.notes {
                    fields.push(n.clone());
                }
                sam_desktop_core::budget::matches_search(&fields, &self.budget.exp_search)
            })
            .cloned()
            .collect()
    }
    pub fn filtered_incomes(&self) -> Vec<sam_desktop_core::budget::Income> {
        self.budget
            .data
            .incomes
            .iter()
            .filter(|i| {
                let mut fields = vec![
                    i.name.clone(),
                    i.source.clone().unwrap_or_default(),
                    i.date.clone(),
                ];
                if let Some(n) = &i.notes {
                    fields.push(n.clone());
                }
                sam_desktop_core::budget::matches_search(&fields, &self.budget.inc_search)
            })
            .cloned()
            .collect()
    }
}
