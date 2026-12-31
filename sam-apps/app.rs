mod budget_api;
mod build_info;
mod charts_api;
mod gear_api;
mod in_canada_api;
mod json_api;
mod supa;

use budget_api::BudgetCache;
use exact_app::{Error, State};
use exact_types::*;
use sam_logic::wwm::types::WwmDocument;
use supa::SessionCache;

exact_app::export!(App:
    sessionInfo, signIn, signOut,
    loadInCanada, inCanadaPreview, inCanadaAt, saveInCanada,
    loadBudget, forceReloadBudget, expenseRows, expenseCategories, incomeRows, incomeSources, nameOptions,
    investmentRows, snapshotRows, investmentOptions, budgetEditItem, clipboardRows, pairSuggest, bulkUpdateRows, saveMassSnapshots, saveExpense, saveIncome,
    saveInvestment, saveSnapshot, deleteRows, previewBulk, saveBulk,
    fireDefaults, fireCompute, fireMonteCarlo, budgetCharts,
    loadGearDoc, gearSnapshot, gearRows, slotSummaryRows, compareRows, affixFillRows, payoffRows,
    marginalRows, panelRows, gearItem, gearPreview, switchGearSet, newGearSet, deleteGearSet,
    renameGearSet, setGearBuild, setGearLevel, toggleGearWorn, setGearWorn, setGearsWornMany, saveGearItem, deleteGears,
    targetAddAffix, targetRemoveAt, targetAffixList, setPanelField, resetPanels,
    slotOptions, slotOnlyOptions, buildOptions, levelOptions, affixOptions, saveGearDoc, slotGroups, targetFromWorn, duplicateGearSet, moveGearSet,
    loadSmallAppJson, validateJsonText, formatJsonText, saveSmallAppJson,
    buildStatus, saveGithubToken, clearGithubToken
);

#[derive(Default)]
struct App {
    session: State<SessionCache>,
    budget_store: State<BudgetCache>,
    gear_doc: State<Option<WwmDocument>>,
    gear_dirty: State<bool>,
    gear_rev: State<f64>,
    build_token: State<Option<String>>,
}

impl App {
    async fn session_info(&self) -> Result<SessionInfo, Error> {
        supa::session_info(&self.session).await
    }

    async fn sign_in(&self, email: String, password: String) -> Result<AuthResult, Error> {
        supa::sign_in(&self.session, email, password).await
    }

    async fn sign_out(&self) -> Result<AuthResult, Error> {
        let r = supa::sign_out(&self.session).await?;
        self.budget_store.set(BudgetCache::default());
        self.gear_doc.set(None);
        self.gear_dirty.set(false);
        Ok(r)
    }

    async fn load_in_canada(&self) -> Result<InCanadaData, Error> {
        in_canada_api::load_in_canada(&self.session).await
    }

    async fn in_canada_preview(&self, missing_text: String, pr_date: String) -> Result<InCanadaData, Error> {
        Ok(in_canada_api::preview_in_canada(missing_text, pr_date))
    }

    async fn in_canada_at(&self, as_of: String, missing_text: String, pr_date: String) -> Result<InCanadaData, Error> {
        Ok(in_canada_api::in_canada_at(&as_of, missing_text, pr_date))
    }

    async fn save_in_canada(&self, missing_text: String, pr_date: String) -> Result<SaveReply, Error> {
        in_canada_api::save_in_canada(&self.session, missing_text, pr_date).await
    }

    async fn load_budget(&self, preset: String, custom_start: String, custom_end: String, _rev: f64) -> Result<BudgetOverview, Error> {
        budget_api::load_budget(&self.session, &self.budget_store, preset, custom_start, custom_end).await
    }

    async fn budget_charts(&self, preset: String, custom_start: String, custom_end: String, _tick: f64) -> Result<BudgetCharts, Error> {
        Ok(charts_api::budget_charts(&self.budget_store.get(), &preset, &custom_start, &custom_end))
    }

    async fn force_reload_budget(&self) -> Result<SaveReply, Error> {
        budget_api::force_reload_budget(&self.session, &self.budget_store).await
    }

    async fn expense_rows(&self, query: String, category: String, _rev: f64) -> Result<Vec<ExpenseRow>, Error> {
        Ok(budget_api::expense_rows(&self.budget_store.get(), &query, &category))
    }

    async fn expense_categories(&self, _rev: f64) -> Result<Vec<ChoiceOption>, Error> {
        Ok(budget_api::category_options(&self.budget_store.get()))
    }

    async fn income_rows(&self, query: String, source: String, _rev: f64) -> Result<Vec<IncomeRow>, Error> {
        Ok(budget_api::income_rows(&self.budget_store.get(), &query, &source))
    }

    async fn name_options(&self, kind: String) -> Result<Vec<ChoiceOption>, Error> {
        Ok(budget_api::name_options(&self.budget_store.get(), &kind))
    }

    async fn income_sources(&self, _rev: f64) -> Result<Vec<ChoiceOption>, Error> {
        Ok(budget_api::source_options(&self.budget_store.get()))
    }

    async fn investment_rows(&self, _rev: f64) -> Result<Vec<InvestmentRow>, Error> {
        Ok(budget_api::investment_rows(&self.budget_store.get()))
    }

    async fn snapshot_rows(&self, investment_id: String, _rev: f64) -> Result<Vec<SnapshotRow>, Error> {
        Ok(budget_api::snapshot_rows(&self.budget_store.get(), &investment_id))
    }

    async fn investment_options(&self, _rev: f64) -> Result<Vec<ChoiceOption>, Error> {
        Ok(budget_api::investment_options(&self.budget_store.get()))
    }

    async fn budget_edit_item(&self, kind: String, id: String) -> Result<BudgetEditItem, Error> {
        Ok(budget_api::budget_edit_item(&self.budget_store.get(), &kind, &id))
    }

    async fn clipboard_rows(&self, kind: String, ids: Vec<String>) -> Result<String, Error> {
        Ok(budget_api::clipboard_rows(&self.budget_store.get(), &kind, &ids))
    }

    async fn pair_suggest(&self, kind: String, direction: String, next_value: String, current_other: String, auto: bool) -> Result<String, Error> {
        Ok(budget_api::pair_suggest(&self.budget_store.get(), &kind, &direction, &next_value, &current_other, auto))
    }

    async fn bulk_update_rows(&self, kind: String, ids: Vec<String>, fields: Vec<String>, values: Vec<String>) -> Result<SaveReply, Error> {
        budget_api::bulk_update_rows(&self.session, &self.budget_store, &kind, ids, fields, values).await
    }

    async fn save_mass_snapshots(&self, ids: Vec<String>, costs: Vec<String>, markets: Vec<String>, rates: Vec<String>, recorded_at: String) -> Result<SaveReply, Error> {
        budget_api::save_mass_snapshots(&self.session, &self.budget_store, ids, costs, markets, rates, recorded_at).await
    }

    async fn save_expense(
        &self,
        id: String,
        name: String,
        category: String,
        amount: String,
        date: String,
        notes: String,
    ) -> Result<SaveReply, Error> {
        budget_api::save_expense(&self.session, &self.budget_store, id, name, category, amount, date, notes).await
    }

    async fn save_income(
        &self,
        id: String,
        name: String,
        source: String,
        amount: String,
        date: String,
        notes: String,
    ) -> Result<SaveReply, Error> {
        budget_api::save_income(&self.session, &self.budget_store, id, name, source, amount, date, notes).await
    }

    async fn save_investment(
        &self,
        id: String,
        name: String,
        kind: String,
        currency: String,
        cost: String,
        market: String,
        rate: String,
    ) -> Result<SaveReply, Error> {
        budget_api::save_investment(&self.session, &self.budget_store, id, name, kind, currency, cost, market, rate).await
    }

    async fn save_snapshot(
        &self,
        investment_id: String,
        cost: String,
        market: String,
        rate: String,
        recorded_at: String,
    ) -> Result<SaveReply, Error> {
        budget_api::save_snapshot(&self.session, &self.budget_store, investment_id, cost, market, rate, recorded_at).await
    }

    async fn delete_rows(&self, kind: String, ids: Vec<String>) -> Result<SaveReply, Error> {
        budget_api::delete_rows(&self.session, &self.budget_store, &kind, ids).await
    }

    async fn preview_bulk(&self, kind: String, text: String) -> Result<BulkPreview, Error> {
        Ok(budget_api::preview_bulk(&kind, &text))
    }

    async fn save_bulk(&self, kind: String, text: String, investment_id: String) -> Result<SaveReply, Error> {
        budget_api::save_bulk(&self.session, &self.budget_store, &kind, &text, &investment_id).await
    }

    async fn fire_defaults(&self, tick: f64) -> Result<FireInputs, Error> {
        Ok(budget_api::fire_defaults(&self.budget_store.get(), tick))
    }

    async fn fire_compute(&self, input: FireInputs) -> Result<FireResult, Error> {
        Ok(budget_api::fire_compute(&input))
    }

    async fn fire_monte_carlo(&self, input: FireInputs) -> Result<McResultView, Error> {
        budget_api::fire_monte_carlo(input).await
    }

    async fn load_gear_doc(&self, _tick: f64) -> Result<GearSnap, Error> {
        gear_api::load_gear_doc(&self.session, &self.gear_doc, &self.gear_dirty, &self.gear_rev).await
    }

    async fn gear_snapshot(&self, _load_rev: f64) -> Result<GearSnap, Error> {
        Ok(gear_api::gear_snapshot(&self.gear_doc, &self.gear_rev, &self.gear_dirty))
    }

    async fn gear_rows(&self, slot_filter: String, query: String, _tick: f64) -> Result<Vec<GearRow>, Error> {
        Ok(gear_api::gear_rows(&self.gear_doc, &slot_filter, &query))
    }

    async fn slot_summary_rows(&self, _tick: f64) -> Result<Vec<SlotSummaryRow>, Error> {
        Ok(gear_api::slot_summary_rows(&self.gear_doc))
    }

    async fn compare_rows(&self, _tick: f64) -> Result<Vec<CompareSlotRow>, Error> {
        Ok(gear_api::compare_rows(&self.gear_doc))
    }

    async fn affix_fill_rows(&self, _tick: f64) -> Result<Vec<AffixFillRow>, Error> {
        Ok(gear_api::affix_fill_rows(&self.gear_doc))
    }

    async fn payoff_rows(&self, _tick: f64) -> Result<Vec<PayoffRow>, Error> {
        Ok(gear_api::payoff_rows(&self.gear_doc))
    }

    async fn marginal_rows(&self, _tick: f64) -> Result<Vec<MarginalRow>, Error> {
        Ok(gear_api::marginal_rows(&self.gear_doc))
    }

    async fn panel_rows(&self, _tick: f64) -> Result<Vec<PanelFieldRow>, Error> {
        Ok(gear_api::panel_rows(&self.gear_doc))
    }

    async fn gear_item(&self, id: String, default_slot: String) -> Result<GearItem, Error> {
        Ok(gear_api::gear_item(&self.gear_doc, &id, &default_slot))
    }

    async fn gear_preview(
        &self,
        slot: String,
        affixes: Vec<String>,
        values: Vec<String>,
        count: String,
        editing_id: String,
    ) -> Result<GearPreview, Error> {
        Ok(gear_api::gear_preview(&self.gear_doc, &slot, affixes, values, &count, &editing_id))
    }

    async fn switch_gear_set(&self, set_id: String) -> Result<SaveReply, Error> {
        Ok(gear_api::switch_gear_set(&self.gear_doc, &self.gear_rev, &self.gear_dirty, &set_id))
    }

    async fn new_gear_set(&self) -> Result<SaveReply, Error> {
        Ok(gear_api::new_gear_set(&self.gear_doc, &self.gear_rev, &self.gear_dirty))
    }

    async fn delete_gear_set(&self, set_id: String) -> Result<SaveReply, Error> {
        Ok(gear_api::delete_gear_set(&self.gear_doc, &self.gear_rev, &self.gear_dirty, &set_id))
    }

    async fn rename_gear_set(&self, name: String) -> Result<SaveReply, Error> {
        Ok(gear_api::rename_gear_set(&self.gear_doc, &self.gear_rev, &self.gear_dirty, &name))
    }

    async fn set_gear_build(&self, build_id: String) -> Result<SaveReply, Error> {
        Ok(gear_api::set_gear_build(&self.gear_doc, &self.gear_rev, &self.gear_dirty, &build_id))
    }

    async fn set_gear_level(&self, level: String) -> Result<SaveReply, Error> {
        Ok(gear_api::set_gear_level(&self.gear_doc, &self.gear_rev, &self.gear_dirty, &level))
    }

    async fn toggle_gear_worn(&self, gear_id: String) -> Result<SaveReply, Error> {
        Ok(gear_api::toggle_gear_worn(&self.gear_doc, &self.gear_rev, &self.gear_dirty, &gear_id))
    }

    async fn set_gear_worn(&self, gear_id: String, worn: bool) -> Result<SaveReply, Error> {
        Ok(gear_api::set_gear_worn(&self.gear_doc, &self.gear_rev, &self.gear_dirty, &gear_id, worn))
    }

    async fn set_gears_worn_many(&self, ids: Vec<String>, worn: bool) -> Result<SaveReply, Error> {
        Ok(gear_api::set_gears_worn_many(&self.gear_doc, &self.gear_rev, &self.gear_dirty, ids, worn))
    }

    async fn save_gear_item(
        &self,
        id: String,
        name: String,
        slot: String,
        affix_count: String,
        affixes: Vec<String>,
        values: Vec<String>,
        equip: bool,
    ) -> Result<SaveReply, Error> {
        Ok(gear_api::save_gear_item(&self.gear_doc, &self.gear_rev, &self.gear_dirty, &id, &name, &slot, &affix_count, affixes, values, equip))
    }

    async fn delete_gears(&self, ids: Vec<String>) -> Result<SaveReply, Error> {
        Ok(gear_api::delete_gears(&self.gear_doc, &self.gear_rev, &self.gear_dirty, ids))
    }

    async fn target_add_affix(&self, slot: String, affix: String) -> Result<SaveReply, Error> {
        Ok(gear_api::target_add_affix(&self.gear_doc, &self.gear_rev, &self.gear_dirty, &slot, &affix))
    }

    async fn target_remove_at(&self, slot: String, index_text: String) -> Result<SaveReply, Error> {
        Ok(gear_api::target_remove_at(&self.gear_doc, &self.gear_rev, &self.gear_dirty, &slot, &index_text))
    }

    async fn target_affix_list(&self, slot: String, _tick: f64) -> Result<Vec<ChoiceOption>, Error> {
        Ok(gear_api::target_affix_list(&self.gear_doc, &slot))
    }

    async fn set_panel_field(&self, path: String, value_text: String, percent: bool) -> Result<SaveReply, Error> {
        Ok(gear_api::set_panel_field(&self.gear_doc, &self.gear_rev, &self.gear_dirty, &path, &value_text, percent))
    }

    async fn reset_panels(&self) -> Result<SaveReply, Error> {
        Ok(gear_api::reset_panels(&self.gear_doc, &self.gear_rev, &self.gear_dirty))
    }

    async fn slot_groups(&self, slot_filter: String, query: String, tick: f64) -> Result<Vec<SlotGroup>, Error> {
        Ok(gear_api::gear_slot_groups(&self.gear_doc, &slot_filter, &query, tick))
    }

    async fn target_from_worn(&self) -> Result<SaveReply, Error> {
        Ok(gear_api::target_from_worn(&self.gear_doc, &self.gear_rev, &self.gear_dirty))
    }

    async fn duplicate_gear_set(&self) -> Result<SaveReply, Error> {
        Ok(gear_api::duplicate_gear_set(&self.gear_doc, &self.gear_rev, &self.gear_dirty))
    }

    async fn move_gear_set(&self, delta: f64) -> Result<SaveReply, Error> {
        Ok(gear_api::move_gear_set(&self.gear_doc, &self.gear_rev, &self.gear_dirty, delta))
    }

    async fn slot_options(&self) -> Result<Vec<ChoiceOption>, Error> {
        Ok(gear_api::slot_options())
    }

    async fn slot_only_options(&self) -> Result<Vec<ChoiceOption>, Error> {
        Ok(gear_api::slot_only_options())
    }

    async fn build_options(&self) -> Result<Vec<ChoiceOption>, Error> {
        Ok(gear_api::build_options())
    }

    async fn level_options(&self) -> Result<Vec<ChoiceOption>, Error> {
        Ok(gear_api::level_options())
    }

    async fn affix_options(&self) -> Result<Vec<ChoiceOption>, Error> {
        Ok(gear_api::affix_options())
    }

    async fn save_gear_doc(&self) -> Result<SaveReply, Error> {
        gear_api::save_gear_doc(&self.session, &self.gear_doc, &self.gear_dirty).await
    }

    async fn load_small_app_json(&self, app_id: String) -> Result<JsonDocReply, Error> {
        json_api::load_small_app_json(&self.session, &app_id).await
    }

    async fn validate_json_text(&self, text: String) -> Result<JsonCheck, Error> {
        Ok(json_api::validate_json_text(text))
    }

    async fn format_json_text(&self, text: String, minify: bool) -> Result<FormatResult, Error> {
        Ok(json_api::format_json_text(text, minify))
    }

    async fn save_small_app_json(&self, app_id: String, text: String) -> Result<SaveReply, Error> {
        json_api::save_small_app_json(&self.session, &app_id, &text).await
    }

    async fn build_status(&self, tick: f64) -> Result<BuildStatus, Error> {
        build_info::load_status(&self.build_token, tick).await
    }

    async fn save_github_token(&self, token: String) -> Result<SaveReply, Error> {
        Ok(build_info::save_token(token, &self.build_token))
    }

    async fn clear_github_token(&self) -> Result<SaveReply, Error> {
        Ok(build_info::clear_token(&self.build_token))
    }
}
