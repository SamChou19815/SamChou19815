use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};

use sam_desktop_core::supabase::Supabase;
use sam_desktop_core::wwm::model::{
    build_by_id, field_value, panel_fields, settings_input, DpsResult,
};
use sam_desktop_core::wwm::payoff::{
    affix_marginals, current_dps, format_change, inert_fields, is_priced, wear_change,
    worn_affix_payoffs, worn_in, AffixMarginal, DpsChange, WornAffixPayoff,
};
use sam_desktop_core::wwm::types::{
    active_set, all_affixes, apply_set_view, default_set_name, enforce_single_equipped,
    equipped_gears, format_rate, new_id, normalize_document, set_stats, set_view, Gear,
    RolledAffix, WwmDocument, WwmGearTrackerData, AFFIX_GROUPS, MAX_AFFIXES,
};

pub const APP_ID: &str = "wwm-gear-tracker";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GearTabId {
    Gear,
    Compare,
    Payoff,
}

#[derive(Debug, Clone)]
pub struct AffixOption {
    pub affix: String,
    pub label: String,
}

impl std::fmt::Display for AffixOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

impl PartialEq for AffixOption {
    fn eq(&self, other: &Self) -> bool {
        self.affix == other.affix && self.label == other.label
    }
}

#[derive(Debug, Clone)]
pub struct GearFormState {
    pub initial_id: Option<String>,
    pub name: String,
    pub slot: String,
    pub affix_count: usize,
    pub affixes: Vec<RolledAffix>,
}

impl GearFormState {
    pub fn for_new(slot: &str) -> Self {
        Self {
            initial_id: None,
            name: String::new(),
            slot: slot.to_string(),
            affix_count: MAX_AFFIXES,
            affixes: Vec::new(),
        }
    }
    pub fn from_gear(g: &Gear) -> Self {
        Self {
            initial_id: Some(g.id.clone()),
            name: g.name.clone(),
            slot: g.slot.clone(),
            affix_count: g.affix_count,
            affixes: g.affixes.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct GearFormPreview {
    pub live_change: DpsChange,
    pub will_be_worn: bool,
    pub live_label: String,
    pub fallback_name: String,
    pub reroll_notes: Vec<Vec<String>>, // per row index -> per all_affixes() index ("" = unpriced)
}

#[derive(Debug, Clone)]
pub struct SetSummary {
    pub rate: String,
    pub build_name: String,
    pub dps_rate: f64,
}

#[derive(Debug, Clone)]
pub struct DerivedPayload {
    pub set_summaries: Vec<SetSummary>,
    pub gear_swaps: BTreeMap<String, DpsChange>,
    pub form_preview: Option<GearFormPreview>,
    pub payoff_worn: Vec<WornAffixPayoff>,
    pub payoff_marginals: Vec<AffixMarginal>,
    pub current_dps: DpsResult,
    pub inert: BTreeSet<String>,
}

#[derive(Debug, Clone)]
pub enum GearMsg {
    Loaded(u64, Result<Value, String>),
    SaveDone(u64, Result<(), String>),
    AutosaveTick,
    RetrySave,
    RetryLoad,
    TabSelected(GearTabId),
    SetSelected(String),
    AddSet,
    CopySet,
    MoveSet(i32),
    StartRenameSet,
    RenameInput(String),
    CommitRename,
    CancelRename,
    AskDeleteSet,
    ConfirmDeleteSet,
    CancelConfirm,
    DerivedDone(u64, Arc<DerivedPayload>),

    // Gear form
    StartAddGear(String),
    StartEditGear(String),
    CancelGearForm,
    FormName(String),
    FormSlot(String),
    FormAffixCount(String),
    FormAddAffix,
    FormRemoveAffix(usize),
    FormAffixChanged(usize, String),
    FormValueChanged(usize, String),
    FormSubmit,

    // Gear actions
    ToggleEquipped(String),
    DeleteGear(String),

    // Compare tab
    ToggleTargetEdit,
    TargetSlotAffix(String, usize, String),
    CopyWornToTarget,

    // Payoff tab
    BuildSelected(String),
    LevelSelected(String),
    TogglePanelEdit,
    ResetPanelToPreset,
    PanelFieldInput(String, String),
}

pub struct GearUi {
    pub draft: Option<WwmDocument>,
    pub saved: Option<WwmDocument>,
    pub loading: bool,
    pub load_error: Option<String>,
    pub load_gen: u64,
    pub saving: bool,
    pub save_failure: Option<(String, String)>,
    pub last_edit: Instant,
    pub tab: GearTabId,
    pub gear_form: Option<GearFormState>,
    pub compare_editing: bool,
    pub renaming_set: Option<String>,
    pub confirm_delete_set: bool,
    pub editing_panel: bool,
    pub panel_inputs: BTreeMap<String, String>,
    pub derived: Option<Arc<DerivedPayload>>,
    pub derived_gen: u64,
    pub dirty_close_requested: bool,
}

impl Default for GearUi {
    fn default() -> Self {
        Self {
            draft: None,
            saved: None,
            loading: false,
            load_error: None,
            load_gen: 0,
            saving: false,
            save_failure: None,
            last_edit: Instant::now(),
            tab: GearTabId::Gear,
            gear_form: None,
            compare_editing: false,
            renaming_set: None,
            confirm_delete_set: false,
            editing_panel: false,
            panel_inputs: BTreeMap::new(),
            derived: None,
            derived_gen: 0,
            dirty_close_requested: false,
        }
    }
}

fn doc_data(d: &WwmDocument) -> Value {
    sam_desktop_core::wwm::types::document_to_json(d)
}

pub fn is_dirty(ui: &GearUi) -> bool {
    match (&ui.draft, &ui.saved) {
        (Some(d), Some(s)) => d != s,
        _ => false,
    }
}

fn pending_json_str(ui: &GearUi) -> String {
    ui.draft
        .as_ref()
        .map(|d| doc_data(d).to_string())
        .unwrap_or_default()
}

fn load_task(ui: &mut GearUi, client: &Supabase) -> iced::Task<GearMsg> {
    ui.loading = true;
    ui.load_error = None;
    ui.load_gen += 1;
    let gen = ui.load_gen;
    let c = client.clone();
    iced::Task::perform(
        async move {
            let uid = c.user_id().await;
            let rows: Vec<Value> = c
                .select(
                    "random_small_apps",
                    &format!("select=data&user_id=eq.{uid}&app_id=eq.{APP_ID}&limit=1"),
                )
                .await
                .map_err(|e| e.to_string())?;
            Ok(rows
                .into_iter()
                .next()
                .and_then(|r| r.get("data").cloned())
                .unwrap_or(Value::Null))
        },
        move |res| GearMsg::Loaded(gen, res),
    )
}

pub fn ensure_loaded(ui: &mut GearUi, client: &Supabase) -> iced::Task<GearMsg> {
    if ui.draft.is_some() || ui.loading {
        return iced::Task::none();
    }
    load_task(ui, client)
}

pub fn reload_now(ui: &mut GearUi, client: &Supabase) -> iced::Task<GearMsg> {
    ui.draft = None;
    ui.saved = None;
    load_task(ui, client)
}

// Store in-flight saved doc in a slot so SaveDone moves `saved` only to what was written.
pub fn update(
    ui: &mut GearUi,
    msg: GearMsg,
    client: Option<Supabase>,
    in_flight: &mut Option<WwmDocument>,
) -> iced::Task<GearMsg> {
    match msg {
        GearMsg::Loaded(gen, Ok(raw)) => {
            if gen != ui.load_gen {
                return iced::Task::none();
            }
            let norm = normalize_document(&raw);
            ui.saved = Some(norm.clone());
            ui.draft = Some(norm);
            ui.loading = false;
            ui.load_error = None;
            ui.save_failure = None;
            return schedule_derived(ui);
        }
        GearMsg::Loaded(gen, Err(e)) => {
            if gen == ui.load_gen {
                ui.loading = false;
                ui.load_error = Some(e);
            }
            return iced::Task::none();
        }
        GearMsg::SaveDone(_, Ok(())) => {
            ui.saving = false;
            if let Some(sent) = in_flight.take() {
                ui.saved = Some(sent);
            }
            ui.save_failure = None;
            return iced::Task::none();
        }
        GearMsg::SaveDone(_, Err(e)) => {
            ui.saving = false;
            let j = pending_json_str(ui);
            ui.save_failure = Some((e, j));
            if ui.dirty_close_requested {
                ui.dirty_close_requested = false;
            }
            return iced::Task::none();
        }
        GearMsg::AutosaveTick => {
            if is_dirty(ui)
                && !ui.saving
                && ui.last_edit.elapsed() >= std::time::Duration::from_millis(800)
            {
                if let Some(c) = &client {
                    // Track in-flight via side-channel stored by caller: wrap task with state capture below.
                    return save_with_tracking(ui, c, in_flight, false);
                }
            }
            return iced::Task::none();
        }
        GearMsg::RetrySave => {
            ui.save_failure = None;
            if let Some(c) = &client {
                return save_with_tracking(ui, c, in_flight, false);
            }
            return iced::Task::none();
        }
        GearMsg::RetryLoad => {
            if let Some(c) = &client {
                return reload_now(ui, c);
            }
            return iced::Task::none();
        }
        GearMsg::TabSelected(tab) => {
            ui.tab = tab;
            ui.gear_form = None;
            return schedule_derived(ui);
        }
        GearMsg::SetSelected(id) => {
            ui.renaming_set = None;
            ui.gear_form = None;
            mutate_doc(ui, |d| d.active_set_id = id);
            return schedule_derived(ui);
        }
        GearMsg::AddSet => {
            let name = next_set_name_pub(ui, None);
            let (level, build) = active_set_info(ui);
            let mut set = sam_desktop_core::wwm::types::empty_gear_set(&name, Some(level));
            set.dps.build = build;
            mutate_doc(ui, move |d| {
                let idx = d
                    .sets
                    .iter()
                    .position(|s| s.id == d.active_set_id)
                    .unwrap_or(0);
                d.sets.insert(idx + 1, set.clone());
                d.active_set_id = set.id.clone();
            });
            ui.gear_form = None;
            return schedule_derived(ui);
        }
        GearMsg::CopySet => {
            let name = next_set_name_pub(
                ui,
                Some(active_set(ui.draft.as_ref().unwrap()).name.as_str()),
            );
            mutate_doc(ui, move |d| {
                let active = active_set(d).clone();
                let mut copy = active.clone();
                copy.id = new_id();
                copy.name = name;
                let idx = d
                    .sets
                    .iter()
                    .position(|s| s.id == d.active_set_id)
                    .unwrap_or(0);
                d.sets.insert(idx + 1, copy.clone());
                d.active_set_id = copy.id.clone();
            });
            ui.gear_form = None;
            return schedule_derived(ui);
        }
        GearMsg::MoveSet(delta) => {
            mutate_doc(ui, |d| {
                let Some(index) = d.sets.iter().position(|s| s.id == d.active_set_id) else {
                    return;
                };
                let target = index as i32 + delta;
                if target < 0 || target >= d.sets.len() as i32 {
                    return;
                }
                let item = d.sets.remove(index);
                d.sets.insert(target as usize, item);
            });
            return schedule_derived(ui);
        }
        GearMsg::StartRenameSet => {
            if let Some(d) = &ui.draft {
                ui.renaming_set = Some(active_set(d).name.clone());
            }
            return iced::Task::none();
        }
        GearMsg::RenameInput(v) => ui.renaming_set = Some(v),
        GearMsg::CommitRename => {
            if let Some(name) = ui.renaming_set.take() {
                let name = name.trim().to_string();
                if !name.is_empty() {
                    mutate_doc(ui, move |d| {
                        let id = active_set(d).id.clone();
                        if let Some(s) = d.sets.iter_mut().find(|s| s.id == id) {
                            s.name = name;
                        }
                    });
                }
            }
            return schedule_derived(ui);
        }
        GearMsg::CancelRename => ui.renaming_set = None,
        GearMsg::AskDeleteSet => ui.confirm_delete_set = true,
        GearMsg::CancelConfirm => ui.confirm_delete_set = false,
        GearMsg::ConfirmDeleteSet => {
            ui.confirm_delete_set = false;
            if ui.draft.as_ref().is_some_and(|d| d.sets.len() <= 1) {
                return iced::Task::none();
            }
            mutate_doc(ui, |d| {
                if d.sets.len() <= 1 {
                    return;
                }
                if let Some(index) = d.sets.iter().position(|s| s.id == d.active_set_id) {
                    d.sets.remove(index);
                    let new_id = d.sets[index.min(d.sets.len() - 1)].id.clone();
                    d.active_set_id = new_id;
                }
            });
            ui.gear_form = None;
            return schedule_derived(ui);
        }
        GearMsg::DerivedDone(gen, payload) => {
            if gen == ui.derived_gen {
                ui.derived = Some(payload);
            }
            return iced::Task::none();
        }

        // Gear form
        GearMsg::StartAddGear(slot) => {
            ui.gear_form = Some(GearFormState::for_new(&slot));
            return schedule_derived(ui);
        }
        GearMsg::StartEditGear(id) => {
            let gear = ui
                .draft
                .as_ref()
                .and_then(|d| d.gears.iter().find(|g| g.id == id))
                .map(|g| {
                    let s = active_set(ui.draft.as_ref().unwrap());
                    let view = set_view(ui.draft.as_ref().unwrap(), s);
                    view.gears
                        .into_iter()
                        .find(|vg| vg.id == id)
                        .unwrap_or_else(|| Gear {
                            id: g.id.clone(),
                            name: g.name.clone(),
                            slot: g.slot.clone(),
                            equipped: false,
                            affix_count: g.affix_count,
                            affixes: g.affixes.clone(),
                        })
                });
            if let Some(g) = gear {
                ui.gear_form = Some(GearFormState::from_gear(&g));
            }
            return schedule_derived(ui);
        }
        GearMsg::CancelGearForm => {
            ui.gear_form = None;
            return iced::Task::none();
        }
        GearMsg::FormName(v) => {
            if let Some(f) = &mut ui.gear_form {
                f.name = v;
            }
            return iced::Task::none(); // name doesn't affect live DPS preview
        }
        GearMsg::FormSlot(v) => {
            if let Some(f) = &mut ui.gear_form {
                f.slot = v;
            }
            return schedule_derived(ui);
        }
        GearMsg::FormAffixCount(v) => {
            if let Some(f) = &mut ui.gear_form {
                f.affix_count = v
                    .parse::<usize>()
                    .unwrap_or(MAX_AFFIXES)
                    .clamp(1, MAX_AFFIXES);
            }
            return schedule_derived(ui);
        }
        GearMsg::FormAddAffix => {
            if let Some(f) = &mut ui.gear_form {
                if f.affixes.len() < f.affix_count {
                    f.affixes.push(RolledAffix {
                        id: new_id(),
                        affix: AFFIX_GROUPS[0].1[0].to_string(),
                        value: String::new(),
                    });
                }
            }
            return schedule_derived(ui);
        }
        GearMsg::FormRemoveAffix(i) => {
            if let Some(f) = &mut ui.gear_form {
                if i < f.affixes.len() {
                    f.affixes.remove(i);
                }
            }
            return schedule_derived(ui);
        }
        GearMsg::FormAffixChanged(i, aff) => {
            if let Some(f) = &mut ui.gear_form {
                if let Some(row) = f.affixes.get_mut(i) {
                    row.affix = aff;
                }
            }
            return schedule_derived(ui);
        }
        GearMsg::FormValueChanged(i, val) => {
            if let Some(f) = &mut ui.gear_form {
                if let Some(row) = f.affixes.get_mut(i) {
                    row.value = val;
                }
            }
            return schedule_derived(ui);
        }
        GearMsg::FormSubmit => {
            let Some(f) = ui.gear_form.take() else {
                return iced::Task::none();
            };
            let others_in_slot = ui
                .draft
                .as_ref()
                .map(|d| {
                    d.gears
                        .iter()
                        .filter(|g| g.slot == f.slot && Some(&g.id) != f.initial_id.as_ref())
                        .count()
                })
                .unwrap_or(0);
            let fallback_name = format!("{} {}", f.slot, others_in_slot + 1);
            let name = f.name.trim();
            let name = if name.is_empty() {
                fallback_name
            } else {
                name.to_string()
            };
            let mut affixes = f
                .affixes
                .into_iter()
                .take(f.affix_count)
                .collect::<Vec<_>>();
            for a in &mut affixes {
                a.value = a.value.trim().to_string();
            }
            let affix_count = f.affix_count;
            let slot = f.slot.clone();
            let winner_id = f.initial_id.clone().unwrap_or_else(new_id);
            mutate_view(ui, move |view| {
                if let Some(init_id) = &f.initial_id {
                    if let Some(g) = view.gears.iter_mut().find(|g| &g.id == init_id) {
                        g.name = name.clone();
                        g.slot = slot.clone();
                        g.affix_count = affix_count;
                        g.affixes = affixes.clone();
                    }
                } else {
                    let slot_has_worn = view.gears.iter().any(|g| g.equipped && g.slot == slot);
                    let new_gear = Gear {
                        id: winner_id.clone(),
                        name: name.clone(),
                        slot: slot.clone(),
                        equipped: !slot_has_worn,
                        affix_count,
                        affixes: affixes.clone(),
                    };
                    view.gears.push(new_gear);
                }
                enforce_single_equipped(&mut view.gears, Some(&winner_id));
            });
            return schedule_derived(ui);
        }
        GearMsg::ToggleEquipped(id) => {
            mutate_view(ui, |view| {
                if let Some(g) = view.gears.iter_mut().find(|g| g.id == id) {
                    g.equipped = !g.equipped;
                }
                enforce_single_equipped(&mut view.gears, Some(&id));
            });
            return schedule_derived(ui);
        }
        GearMsg::DeleteGear(id) => {
            mutate_doc(ui, |d| {
                d.gears.retain(|g| g.id != id);
                for s in &mut d.sets {
                    s.worn.retain(|w| w != &id);
                }
            });
            if ui.gear_form.as_ref().and_then(|f| f.initial_id.as_ref()) == Some(&id) {
                ui.gear_form = None;
            }
            return schedule_derived(ui);
        }

        // Compare tab
        GearMsg::ToggleTargetEdit => ui.compare_editing = !ui.compare_editing,
        GearMsg::TargetSlotAffix(slot, row, affix) => {
            mutate_view(ui, |view| {
                let current = view.target.get(&slot).cloned().unwrap_or_default();
                let mut next: Vec<String> = (0..MAX_AFFIXES)
                    .map(|i| current.get(i).cloned().unwrap_or_default())
                    .collect();
                next[row] = affix;
                let filtered: Vec<String> = next.into_iter().filter(|s| !s.is_empty()).collect();
                if filtered.is_empty() {
                    view.target.remove(&slot);
                } else {
                    view.target.insert(slot.clone(), filtered);
                }
            });
            return schedule_derived(ui);
        }
        GearMsg::CopyWornToTarget => {
            mutate_view(ui, |view| {
                view.target.clear();
                for g in equipped_gears(view) {
                    if !g.affixes.is_empty() {
                        view.target.insert(
                            g.slot.clone(),
                            g.affixes.iter().map(|a| a.affix.clone()).collect(),
                        );
                    }
                }
            });
            return schedule_derived(ui);
        }

        // Payoff tab
        GearMsg::BuildSelected(name) => {
            let build_id = sam_desktop_core::wwm::model::BUILDS
                .iter()
                .find(|b| b.name == name)
                .map(|b| b.id)
                .unwrap_or(name.as_str());
            mutate_view(ui, |view| view.dps.build = build_id.to_string());
            sync_panel_inputs(ui);
            return schedule_derived(ui);
        }
        GearMsg::LevelSelected(val) => {
            if let Ok(level) = val.parse::<i64>() {
                mutate_view(ui, move |view| view.dps.level = level);
                return schedule_derived(ui);
            }
            return iced::Task::none();
        }
        GearMsg::TogglePanelEdit => {
            ui.editing_panel = !ui.editing_panel;
            if ui.editing_panel {
                sync_panel_inputs(ui);
            }
            return schedule_derived(ui);
        }
        GearMsg::ResetPanelToPreset => {
            mutate_view(ui, |view| {
                let info = build_by_id(&view.dps.build);
                view.dps.panels.remove(info.id);
            });
            sync_panel_inputs(ui);
            return schedule_derived(ui);
        }
        GearMsg::PanelFieldInput(path, text_val) => {
            ui.panel_inputs.insert(path.clone(), text_val.clone());
            let trimmed = text_val.trim().to_string();
            if !trimmed.is_empty() {
                let n = sam_desktop_core::budget::js_number(&trimmed);
                if n.is_finite() {
                    let (is_percent, preset_val) = ui
                        .draft
                        .as_ref()
                        .map(|d| {
                            let view = set_view(d, active_set(d));
                            let info = build_by_id(&view.dps.build);
                            let pf = panel_fields(info).iter().find(|f| f.path == path);
                            let percent = pf.map(|f| f.percent).unwrap_or(false);
                            let pv = field_value(&build_input_preset(info), &path);
                            (percent, pv)
                        })
                        .unwrap_or((false, f64::NAN));
                    let value = if is_percent { n / 100.0 } else { n };
                    let build_id = ui
                        .draft
                        .as_ref()
                        .map(|d| build_by_id(&active_set(d).dps.build).id.to_string());
                    mutate_view(ui, |view| {
                        let info = build_by_id(&view.dps.build);
                        let panel = view.dps.panels.entry(info.id.to_string()).or_default();
                        if value == preset_val {
                            panel.remove(&path);
                        } else {
                            panel.insert(path.clone(), value);
                        }
                        if panel.is_empty() {
                            view.dps.panels.remove(info.id);
                        }
                    });
                    let _ = build_id;
                    return schedule_derived(ui);
                }
            }
            return iced::Task::none();
        }
    }
    #[allow(unreachable_code)]
    iced::Task::none()
}

fn build_input_preset(info: sam_desktop_core::wwm::model::BuildInfo) -> Value {
    sam_desktop_core::wwm::common::BUILD_DATA[info.id]["PRESET"].clone()
}

fn mutate_doc(ui: &mut GearUi, f: impl FnOnce(&mut WwmDocument)) {
    if let Some(mut d) = ui.draft.clone() {
        f(&mut d);
        ui.draft = Some(d);
        ui.last_edit = Instant::now();
        // Draft changed -> clear failed-save marker so autosave retries (web compares json against saveFailure.json).
        ui.save_failure = None;
    }
}

fn mutate_view(ui: &mut GearUi, f: impl FnOnce(&mut WwmGearTrackerData)) {
    let Some(d) = ui.draft.clone() else { return };
    let set = active_set(&d).clone();
    let mut view = set_view(&d, &set);
    f(&mut view);
    let next = apply_set_view(&d, &set.id, &view);
    ui.draft = Some(next);
    ui.last_edit = Instant::now();
    ui.save_failure = None;
}

fn active_set_info(ui: &GearUi) -> (i64, String) {
    ui.draft
        .as_ref()
        .map(|d| {
            let s = active_set(d);
            (s.dps.level, s.dps.build.clone())
        })
        .unwrap_or((
            100,
            sam_desktop_core::wwm::model::DEFAULT_BUILD_ID.to_string(),
        ))
}

fn next_set_name_pub(ui: &GearUi, base: Option<&str>) -> String {
    ui.draft
        .as_ref()
        .map(|d| sam_desktop_core::wwm::types::next_set_name(d, base))
        .unwrap_or_else(|| default_set_name(0))
}

pub fn sync_panel_inputs(ui: &mut GearUi) {
    ui.panel_inputs.clear();
    if let Some(d) = &ui.draft {
        let view = set_view(d, active_set(d));
        let info = build_by_id(&view.dps.build);
        let input = settings_input(&view.dps);
        for f in panel_fields(info) {
            let v = field_value(&input, &f.path);
            let scaled = if f.percent { v * 100.0 } else { v };
            let rounded = (scaled * 10_000.0).round() / 10_000.0;
            ui.panel_inputs.insert(f.path.clone(), format!("{rounded}"));
        }
    }
}

fn save_with_tracking(
    ui: &mut GearUi,
    client: &Supabase,
    in_flight: &mut Option<WwmDocument>,
    force: bool,
) -> iced::Task<GearMsg> {
    if ui.saving {
        return iced::Task::none();
    }
    let Some(draft) = ui.draft.clone() else {
        return iced::Task::none();
    };
    let pending = normalize_document(&doc_data(&draft));
    let pending_str = doc_data(&pending).to_string();
    if Some(&pending) == ui.saved.as_ref() {
        return iced::Task::none();
    }
    if !force
        && ui
            .save_failure
            .as_ref()
            .is_some_and(|(_, j)| j == &pending_str)
    {
        return iced::Task::none();
    }
    ui.saving = true;
    *in_flight = Some(pending.clone());
    let c = client.clone();
    iced::Task::perform(
        async move {
            let uid = c.user_id().await;
            let body = json!({
                "user_id": uid,
                "app_id": APP_ID,
                "data": doc_data(&pending),
                "updated_at": chrono::Utc::now().to_rfc3339(),
            });
            c.upsert("random_small_apps", &body, "user_id,app_id")
                .await
                .map_err(|e| e.to_string())
        },
        |res| GearMsg::SaveDone(0, res),
    )
}

pub fn save_now(
    ui: &mut GearUi,
    client: &Supabase,
    in_flight: &mut Option<WwmDocument>,
) -> iced::Task<GearMsg> {
    save_with_tracking(ui, client, in_flight, true)
}

pub fn schedule_derived(ui: &mut GearUi) -> iced::Task<GearMsg> {
    ui.derived_gen += 1;
    let gen = ui.derived_gen;
    let Some(doc) = ui.draft.clone() else {
        return iced::Task::none();
    };
    let view = set_view(&doc, active_set(&doc));
    let want_payoff = ui.tab == GearTabId::Payoff;
    let want_inert = ui.editing_panel;
    let form = ui.gear_form.clone();

    iced::Task::perform(
        async move {
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            compute_derived(gen, &doc, &view, want_payoff, want_inert, form.as_ref())
        },
        |(g, p)| GearMsg::DerivedDone(g, Arc::new(p)),
    )
}

pub fn compute_derived(
    gen: u64,
    doc: &WwmDocument,
    view: &WwmGearTrackerData,
    want_payoff: bool,
    want_inert: bool,
    form: Option<&GearFormState>,
) -> (u64, DerivedPayload) {
    let set_summaries = doc
        .sets
        .iter()
        .map(|s| {
            let v = set_view(doc, s);
            let st = set_stats(&v);
            let d = current_dps(&v);
            SetSummary {
                rate: format_rate(st.filled, st.required),
                build_name: build_by_id(&s.dps.build).name.to_string(),
                dps_rate: d.graduation_rate,
            }
        })
        .collect();

    let mut gear_swaps = BTreeMap::new();
    for gear in &view.gears {
        if !gear.equipped {
            gear_swaps.insert(
                gear.id.clone(),
                wear_change(view, &gear.affixes, &worn_in(view, &gear.slot)),
            );
        }
    }

    let form_preview = form.map(|f| {
        let affixes: Vec<RolledAffix> = f.affixes.iter().take(f.affix_count).cloned().collect();
        let worn_here: Vec<Gear> = worn_in(view, &f.slot)
            .into_iter()
            .filter(|g| Some(&g.id) != f.initial_id.as_ref())
            .collect();
        let initial_gear = f
            .initial_id
            .as_ref()
            .and_then(|id| view.gears.iter().find(|g| &g.id == id));
        let will_be_worn = initial_gear
            .map(|g| g.equipped)
            .unwrap_or(worn_here.is_empty());
        let replacing: Vec<Gear> = if initial_gear.map(|g| g.equipped).unwrap_or(false) {
            let mut v = vec![initial_gear.unwrap().clone()];
            v.extend(worn_here.iter().cloned());
            v
        } else {
            worn_here.clone()
        };
        let live_change = wear_change(view, &affixes, &replacing);
        let live_label = if will_be_worn {
            if f.initial_id.is_none() {
                "穿戴此装备".to_string()
            } else {
                "保存修改后".to_string()
            }
        } else {
            format!(
                "换下「{}」穿上此装备",
                worn_here
                    .first()
                    .map(|g| g.name.as_str())
                    .unwrap_or(&f.slot)
            )
        };
        let others = view
            .gears
            .iter()
            .filter(|g| g.slot == f.slot && Some(&g.id) != f.initial_id.as_ref())
            .count();
        let fallback_name = format!("{} {}", f.slot, others + 1);

        let candidates = all_affixes();
        let mut reroll_notes = Vec::new();
        for index in 0..affixes.len() {
            let mut row_notes = Vec::new();
            for aff in &candidates {
                if !is_priced(view, aff) {
                    row_notes.push(String::new());
                    continue;
                }
                let mut rerolled = affixes.clone();
                rerolled[index] = RolledAffix {
                    id: rerolled[index].id.clone(),
                    affix: aff.to_string(),
                    value: String::new(),
                };
                let after = wear_change(view, &rerolled, &replacing).after;
                let base = live_change.after.dps;
                let pct = if base > 0.0 {
                    (after.dps - base) / base * 100.0
                } else {
                    0.0
                };
                row_notes.push(format_change(pct, 2));
            }
            reroll_notes.push(row_notes);
        }
        GearFormPreview {
            live_change,
            will_be_worn,
            live_label,
            fallback_name,
            reroll_notes,
        }
    });

    let current_dps_val = current_dps(view);
    let (payoff_worn, payoff_marginals) = if want_payoff {
        (worn_affix_payoffs(view), affix_marginals(view))
    } else {
        (Vec::new(), Vec::new())
    };
    let inert = if want_payoff && want_inert {
        let info = build_by_id(&view.dps.build);
        inert_fields(info, &settings_input(&view.dps), panel_fields(info))
    } else {
        BTreeSet::new()
    };

    (
        gen,
        DerivedPayload {
            set_summaries,
            gear_swaps,
            form_preview,
            payoff_worn,
            payoff_marginals,
            current_dps: current_dps_val,
            inert,
        },
    )
}
