use iced::border::Border;
use iced::font::Weight;
use iced::widget::{button, checkbox, column, container, pick_list, row, text, text_input};
use iced::{Alignment, Color, Element, Length, Padding, Task};
use sam_desktop_core::budget::{
    format_cad, friendly_mutation_error, parse_bulk_investments, parse_bulk_snapshots,
    parse_non_neg_float, parse_pos_float, Currency, Investment, InvestmentSnapshot,
};
use sam_desktop_core::date::{
    format_local_datetime, iso_to_local_input_value, local_input_value_to_iso,
    now_local_input_value,
};
use sam_desktop_core::multiline::native_editor;
use sam_desktop_core::theme::{self, BannerKind, Tokens};
use sam_desktop_core::widgets;
use serde_json::{json, Map, Value};

use super::{
    InvBulkField, InvDraft, InvField, InvFormKind, Message, SnapDraft, SnapField, SnapFormKind,
    State,
};

pub fn update_investments(state: &mut State, msg: &Message) -> Option<Task<Message>> {
    match msg {
        Message::InvAddMode(single) => {
            state.inv.single_mode = *single;
            Some(Task::none())
        }
        Message::InvDraftField(target, field, value) => {
            match target {
                InvFormKind::Add => apply_inv_field(&mut state.inv.draft, field, value, true),
                InvFormKind::Edit => apply_inv_field(&mut state.inv.edit_draft, field, value, true),
                InvFormKind::Bulk => apply_inv_bulk_field(&mut state.inv.bulk_edit, field, value),
            }
            Some(Task::none())
        }
        Message::InvBulkPasteText(text) => {
            state.inv.bulk_text = text.clone();
            state.inv.bulk_status = None;
            Some(Task::none())
        }
        Message::InvAddSubmit => {
            let d = state.inv.draft.clone();
            let Ok((cost, mv, fx, updated_at)) = validate_or_record(state, &d) else {
                return Some(Task::none());
            };
            let Some(client) = state.auth.client.clone() else {
                return Some(Task::none());
            };
            state.inv.draft = InvDraft::default();
            state.inv.bulk_status = None;
            Some(super::op_task(state, async move {
                let uid = client.user_id().await;
                let body = json!({
                    "user_id": uid,
                    "name": d.name.trim(),
                    "type": d.kind.trim(),
                    "currency": d.currency.as_str(),
                    "total_cost": cost,
                    "total_market_value": mv,
                    "exchange_rate": fx,
                    "updated_at": updated_at,
                });
                let inserted: Vec<Investment> = client
                    .insert_returning("investments", &body)
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                if let Some(inv) = inserted.first() {
                    let _ = client
                        .insert(
                            "investment_snapshots",
                            &super::snapshot_payload(
                                &inv.user_id,
                                &inv.id,
                                cost,
                                mv,
                                fx,
                                &updated_at,
                            ),
                        )
                        .await;
                }
                Ok(None)
            }))
        }
        Message::InvBulkSubmit => {
            let text = state.inv.bulk_text.clone();
            if text.trim().is_empty() {
                state.inv.bulk_status = Some((false, "Paste at least one row first.".into()));
                return Some(Task::none());
            }
            let rows = match parse_bulk_investments(&text) {
                Ok(r) if !r.is_empty() => r,
                Ok(_) => {
                    state.inv.bulk_status = Some((false, "Paste at least one row first.".into()));
                    return Some(Task::none());
                }
                Err(e) => {
                    state.inv.bulk_status = Some((false, e.to_string()));
                    return Some(Task::none());
                }
            };
            let Some(client) = state.auth.client.clone() else {
                return Some(Task::none());
            };
            let count = rows.len();
            let payloads: Vec<Value> = rows.iter().map(|r| r.to_json("")).collect();
            state.inv.bulk_text = String::new();
            Some(super::op_task(state, async move {
                let uid = client.user_id().await;
                let mut arr = payloads;
                for p in &mut arr {
                    p["user_id"] = Value::String(uid.clone());
                }
                let inserted: Vec<Investment> = client
                    .insert_returning("investments", &Value::Array(arr))
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                let snap_rows: Vec<Value> = inserted
                    .iter()
                    .map(|inv| {
                        super::snapshot_payload(
                            &uid,
                            &inv.id,
                            inv.total_cost,
                            inv.total_market_value,
                            inv.exchange_rate,
                            &inv.updated_at,
                        )
                    })
                    .collect();
                if !snap_rows.is_empty() {
                    let _ = client
                        .insert("investment_snapshots", &Value::Array(snap_rows))
                        .await;
                }
                Ok(Some(format!(
                    "Inserted {} {}.",
                    count,
                    if count == 1 { "row" } else { "rows" }
                )))
            }))
        }
        Message::InvToggleRow(id) => {
            if !state.inv.selected.remove(id) {
                state.inv.selected.insert(id.clone());
            }
            Some(Task::none())
        }
        Message::InvToggleAll => {
            let ids: Vec<String> = state
                .data
                .investments
                .iter()
                .map(|i| i.id.clone())
                .collect();
            let all = !ids.is_empty() && ids.iter().all(|id| state.inv.selected.contains(id));
            for id in ids {
                if all {
                    state.inv.selected.remove(&id);
                } else {
                    state.inv.selected.insert(id);
                }
            }
            Some(Task::none())
        }
        Message::InvClearSelection => {
            state.inv.selected.clear();
            Some(Task::none())
        }
        Message::InvToggleBulkEdit => {
            state.inv.bulk_edit_open = !state.inv.bulk_edit_open;
            Some(Task::none())
        }
        Message::InvBulkToggle(field, val) => {
            let be = &mut state.inv.bulk_edit;
            match field {
                InvBulkField::Type => be.set_type = *val,
                InvBulkField::Currency => be.set_currency = *val,
                InvBulkField::Cost => be.set_total_cost = *val,
                InvBulkField::MarketValue => be.set_total_market_value = *val,
                InvBulkField::Fx => be.set_exchange_rate = *val,
                InvBulkField::UpdatedAt => be.set_updated_at = *val,
            }
            Some(Task::none())
        }
        Message::InvBulkValue(field, value) => {
            let be = &mut state.inv.bulk_edit;
            match field {
                InvBulkField::Type => be.r#type = value.clone(),
                InvBulkField::Currency => {
                    be.currency = Currency::from_str_loose(value).unwrap_or(Currency::CAD)
                }
                InvBulkField::Cost => be.total_cost = value.clone(),
                InvBulkField::MarketValue => be.total_market_value = value.clone(),
                InvBulkField::Fx => be.exchange_rate = value.clone(),
                InvBulkField::UpdatedAt => be.updated_at = value.clone(),
            }
            Some(Task::none())
        }
        Message::InvBulkApply => {
            let selected: Vec<Investment> = state
                .data
                .investments
                .iter()
                .filter(|i| state.inv.selected.contains(&i.id))
                .cloned()
                .collect();
            if selected.is_empty() {
                return Some(Task::none());
            }
            let be = state.inv.bulk_edit.clone();
            let mut patch = Map::new();
            if be.set_type {
                let v = be.r#type.trim();
                if v.is_empty() {
                    state.inv.bulk_status = Some((false, "Type cannot be blank.".into()));
                    return Some(Task::none());
                }
                patch.insert("type".into(), Value::String(v.into()));
            }
            if be.set_currency {
                patch.insert(
                    "currency".into(),
                    Value::String(be.currency.as_str().into()),
                );
            }
            if be.set_total_cost {
                let Some(c) = parse_non_neg_float(&be.total_cost) else {
                    state.inv.bulk_status = Some((false, "Total cost must be ≥ 0.".into()));
                    return Some(Task::none());
                };
                patch.insert("total_cost".into(), json!(c));
            }
            if be.set_total_market_value {
                let Some(v) = parse_non_neg_float(&be.total_market_value) else {
                    state.inv.bulk_status = Some((false, "Total market value must be ≥ 0.".into()));
                    return Some(Task::none());
                };
                patch.insert("total_market_value".into(), json!(v));
            }
            if be.set_exchange_rate {
                let Some(r) = parse_pos_float(&be.exchange_rate) else {
                    state.inv.bulk_status = Some((false, "Exchange rate must be > 0.".into()));
                    return Some(Task::none());
                };
                patch.insert("exchange_rate".into(), json!(r));
            }
            if be.set_updated_at {
                if be.updated_at.is_empty() {
                    state.inv.bulk_status = Some((false, "Updated at is required.".into()));
                    return Some(Task::none());
                }
                let Some(iso) = local_input_value_to_iso(&be.updated_at) else {
                    state.inv.bulk_status = Some((false, "Updated at is invalid.".into()));
                    return Some(Task::none());
                };
                patch.insert("updated_at".into(), Value::String(iso));
            }
            if be.set_currency && be.currency == Currency::CAD {
                patch.insert("exchange_rate".into(), json!(1.0));
            }
            if patch.is_empty() {
                state.inv.bulk_status = Some((false, "Tick at least one field to apply.".into()));
                return Some(Task::none());
            }
            let financial_changed = be.set_total_cost
                || be.set_total_market_value
                || be.set_exchange_rate
                || be.set_currency
                || be.set_updated_at;
            let ids: Vec<String> = selected.iter().map(|r| r.id.clone()).collect();
            let snap_rows: Vec<Value> = if financial_changed {
                selected
                    .iter()
                    .map(|row| {
                        let cost = patch
                            .get("total_cost")
                            .and_then(Value::as_f64)
                            .unwrap_or(row.total_cost);
                        let mv = patch
                            .get("total_market_value")
                            .and_then(Value::as_f64)
                            .unwrap_or(row.total_market_value);
                        let fx = patch
                            .get("exchange_rate")
                            .and_then(Value::as_f64)
                            .unwrap_or(row.exchange_rate);
                        let recorded = patch
                            .get("updated_at")
                            .and_then(Value::as_str)
                            .unwrap_or(&row.updated_at);
                        super::snapshot_payload("", &row.id, cost, mv, fx, recorded)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let Some(client) = state.auth.client.clone() else {
                return Some(Task::none());
            };
            state.inv.bulk_edit = super::InvBulkEdit::default();
            state.inv.bulk_status = None;
            Some(super::op_task(state, async move {
                let uid = client.user_id().await;
                client
                    .update(
                        "investments",
                        &format!("id={}", sam_desktop_core::budget::in_ids_query(&ids)),
                        &Value::Object(patch),
                    )
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                if !snap_rows.is_empty() {
                    let mut snaps = snap_rows;
                    for s in &mut snaps {
                        s["user_id"] = Value::String(uid.clone());
                    }
                    if let Err(e) = client
                        .insert("investment_snapshots", &Value::Array(snaps))
                        .await
                    {
                        return Err(format!(
                            "Update saved but snapshots failed: {}",
                            friendly_mutation_error(&e.to_string())
                        ));
                    }
                }
                Ok(None)
            }))
        }
        Message::InvStartEdit(id) => {
            if let Some(row) = state.data.investments.iter().find(|r| &r.id == id) {
                state.inv.edit_draft = InvDraft {
                    name: row.name.clone(),
                    kind: row.kind.clone(),
                    currency: row.currency,
                    total_cost: row.total_cost.to_string(),
                    total_market_value: row.total_market_value.to_string(),
                    exchange_rate: row.exchange_rate.to_string(),
                    updated_at: iso_to_local_input_value(&row.updated_at),
                };
                state.inv.editing_id = Some(id.clone());
            }
            Some(Task::none())
        }
        Message::InvCancelEdit => {
            state.inv.editing_id = None;
            Some(Task::none())
        }
        Message::InvSaveEdit => {
            let Some(id) = state.inv.editing_id.clone() else {
                return Some(Task::none());
            };
            let d = state.inv.edit_draft.clone();
            let (cost, mv, fx, updated_at) = match super::validate_inv_draft(&d) {
                Ok(v) => v,
                Err(e) => {
                    state.inv.bulk_status = Some((false, e.clone()));
                    return Some(Task::none());
                }
            };
            let Some(client) = state.auth.client.clone() else {
                return Some(Task::none());
            };
            state.inv.editing_id = None;
            Some(super::op_task(state, async move {
                let body = json!({
                    "name": d.name.trim(), "type": d.kind.trim(), "currency": d.currency.as_str(),
                    "total_cost": cost, "total_market_value": mv, "exchange_rate": fx, "updated_at": updated_at,
                });
                client
                    .update("investments", &format!("id=eq.{id}"), &body)
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                let uid = client.user_id().await;
                let _ = client
                    .insert(
                        "investment_snapshots",
                        &super::snapshot_payload(&uid, &id, cost, mv, fx, &updated_at),
                    )
                    .await;
                Ok(None)
            }))
        }
        Message::InvAskDelete(id) => {
            state.confirm = Some(super::ConfirmSpec {
                title: "Delete investment".into(),
                body: "Delete this investment and all its snapshots?".into(),
                confirm_label: "Delete".into(),
                action: super::ConfirmAction::DeleteRow {
                    table: "investments",
                    id: id.clone(),
                },
            });
            Some(Task::none())
        }
        Message::InvAskBulkDelete => {
            let ids: Vec<String> = state
                .data
                .investments
                .iter()
                .map(|i| i.id.clone())
                .filter(|id| state.inv.selected.contains(id))
                .collect();
            if ids.is_empty() {
                return Some(Task::none());
            }
            let n = ids.len();
            state.confirm = Some(super::ConfirmSpec {
                title: "Delete selected investments".into(),
                body: format!(
                    "Delete {n} selected {} and their snapshots?",
                    if n == 1 { "investment" } else { "investments" }
                ),
                confirm_label: format!("Delete {n}"),
                action: super::ConfirmAction::BulkDeleteRows {
                    table: "investments",
                    ids,
                },
            });
            Some(Task::none())
        }
        Message::InvToggleExpand(id) => {
            if !state.inv.expanded.remove(id) {
                state.inv.expanded.insert(id.clone());
            }
            state.inv.snap_forms.entry(id.clone()).or_default();
            Some(Task::none())
        }
        Message::InvMassToggle => {
            if state.inv.mass_open {
                state.inv.mass_open = false;
            } else {
                open_mass_form(state);
                state.inv.mass_open = true;
            }
            Some(Task::none())
        }
        Message::InvMassClose => {
            state.inv.mass_open = false;
            Some(Task::none())
        }
        Message::InvMassRecordedAt(v) => {
            state.inv.mass_recorded_at = v.clone();
            Some(Task::none())
        }
        Message::InvMassField(inv_id, key, value) => {
            if let Some(entry) = state.inv.mass_drafts.get_mut(inv_id) {
                match key.as_str() {
                    "cost" => entry.0 = value.clone(),
                    "mv" => entry.1 = value.clone(),
                    _ => entry.2 = value.clone(),
                }
            }
            Some(Task::none())
        }
        Message::InvMassSave => {
            let task = mass_save_task(state);
            Some(task)
        }
        Message::InvMassSaved(Ok(())) => {
            state.inv.mass_open = false;
            state.mutating = false;
            Some(super::refresh_task(state, false))
        }
        Message::InvMassSaved(Err(e)) => {
            state.mutating = false;
            state.inv.bulk_status = Some((false, e.clone()));
            Some(Task::none())
        }

        // ── Snapshot history ──
        Message::SnapToggleAdd(inv_id) => {
            let f = state.inv.snap_forms.entry(inv_id.clone()).or_default();
            f.show_add = !f.show_add;
            f.error = None;
            Some(Task::none())
        }
        Message::SnapSetAddMode(inv_id, single) => {
            state
                .inv
                .snap_forms
                .entry(inv_id.clone())
                .or_default()
                .single_mode = *single;
            Some(Task::none())
        }
        Message::SnapDraftField(inv_id, kind, field, value) => {
            let f = state.inv.snap_forms.entry(inv_id.clone()).or_default();
            match kind {
                SnapFormKind::Add => apply_snap_field(&mut f.draft, field, value),
                SnapFormKind::Edit => apply_snap_field(&mut f.edit_draft, field, value),
                SnapFormKind::BulkEdit => apply_snap_field(&mut f.bulk_edit.draft, field, value),
            }
            Some(Task::none())
        }
        Message::SnapBulkPasteText(inv_id, text) => {
            state
                .inv
                .snap_forms
                .entry(inv_id.clone())
                .or_default()
                .bulk_text = text.clone();
            Some(Task::none())
        }
        Message::SnapAddSubmit(inv_id) => {
            let draft = state
                .inv
                .snap_forms
                .get(inv_id)
                .map(|f| f.draft.clone())
                .unwrap_or_default();
            let (cost, mv, rate, recorded_at) = match super::validate_snap_draft(&draft) {
                Ok(v) => v,
                Err(e) => {
                    state
                        .inv
                        .snap_forms
                        .entry(inv_id.clone())
                        .or_default()
                        .error = Some(e);
                    return Some(Task::none());
                }
            };
            let Some(client) = state.auth.client.clone() else {
                return Some(Task::none());
            };
            state
                .inv
                .snap_forms
                .entry(inv_id.clone())
                .or_default()
                .draft = SnapDraft::default();
            state
                .inv
                .snap_forms
                .entry(inv_id.clone())
                .or_default()
                .show_add = false;
            state
                .inv
                .snap_forms
                .entry(inv_id.clone())
                .or_default()
                .error = None;
            let inv_id = inv_id.clone();
            Some(super::op_task(state, async move {
                let uid = client.user_id().await;
                let body = super::snapshot_payload(&uid, &inv_id, cost, mv, rate, &recorded_at);
                client
                    .insert("investment_snapshots", &body)
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                Ok(None)
            }))
        }
        Message::SnapBulkSubmit(inv_id) => {
            let text = state
                .inv
                .snap_forms
                .get(inv_id)
                .map(|f| f.bulk_text.clone())
                .unwrap_or_default();
            if text.trim().is_empty() {
                state
                    .inv
                    .snap_forms
                    .entry(inv_id.clone())
                    .or_default()
                    .error = Some("Paste at least one row first.".into());
                return Some(Task::none());
            }
            let rows = match parse_bulk_snapshots(&text) {
                Ok(r) => r,
                Err(e) => {
                    state
                        .inv
                        .snap_forms
                        .entry(inv_id.clone())
                        .or_default()
                        .error = Some(e.to_string());
                    return Some(Task::none());
                }
            };
            let Some(client) = state.auth.client.clone() else {
                return Some(Task::none());
            };
            let count = rows.len();
            let inv_id_clone = inv_id.clone();
            state
                .inv
                .snap_forms
                .entry(inv_id.clone())
                .or_default()
                .bulk_text = String::new();
            state
                .inv
                .snap_forms
                .entry(inv_id.clone())
                .or_default()
                .error = None;
            Some(super::op_task(state, async move {
                let uid = client.user_id().await;
                let arr: Vec<Value> = rows
                    .iter()
                    .map(|r| r.to_json(&uid, &inv_id_clone))
                    .collect();
                client
                    .insert("investment_snapshots", &Value::Array(arr))
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                Ok(Some(format!(
                    "Inserted {count} {}.",
                    if count == 1 { "row" } else { "rows" }
                )))
            }))
        }
        Message::SnapToggleBulkEdit(inv_id) => {
            let f = state.inv.snap_forms.entry(inv_id.clone()).or_default();
            f.bulk_edit_open = !f.bulk_edit_open;
            Some(Task::none())
        }
        Message::SnapBulkToggle(inv_id, field, val) => {
            let f = state.inv.snap_forms.entry(inv_id.clone()).or_default();
            match field {
                SnapField::Cost => f.bulk_edit.set_cost = *val,
                SnapField::MarketValue => f.bulk_edit.set_mv = *val,
                SnapField::Fx => f.bulk_edit.set_fx = *val,
                SnapField::RecordedAt => f.bulk_edit.set_time = *val,
            }
            Some(Task::none())
        }
        Message::SnapBulkApply(inv_id) => {
            let sorted = sorted_snapshots_for(state, inv_id);
            let ids: Vec<String> = sorted
                .iter()
                .map(|s| s.id.clone())
                .filter(|id| state.snap_selected.contains(id))
                .collect();
            if ids.is_empty() {
                return Some(Task::none());
            }
            let Some(f) = state.inv.snap_forms.get(inv_id) else {
                return Some(Task::none());
            };
            let be = f.bulk_edit.clone();
            let mut patch = Map::new();
            if be.set_cost {
                let Some(v) = parse_non_neg_float(&be.draft.total_cost) else {
                    state.inv.snap_forms.get_mut(inv_id).unwrap().error =
                        Some("Total cost must be ≥ 0.".into());
                    return Some(Task::none());
                };
                patch.insert("total_cost".into(), json!(v));
            }
            if be.set_mv {
                let Some(v) = parse_non_neg_float(&be.draft.total_market_value) else {
                    state.inv.snap_forms.get_mut(inv_id).unwrap().error =
                        Some("Total market value must be ≥ 0.".into());
                    return Some(Task::none());
                };
                patch.insert("total_market_value".into(), json!(v));
            }
            if be.set_fx {
                let Some(v) = parse_pos_float(&be.draft.exchange_rate) else {
                    state.inv.snap_forms.get_mut(inv_id).unwrap().error =
                        Some("Exchange rate must be > 0.".into());
                    return Some(Task::none());
                };
                patch.insert("exchange_rate".into(), json!(v));
            }
            if be.set_time {
                if be.draft.recorded_at.is_empty() {
                    state.inv.snap_forms.get_mut(inv_id).unwrap().error =
                        Some("Recorded at is required.".into());
                    return Some(Task::none());
                }
                let Some(iso) = local_input_value_to_iso(&be.draft.recorded_at) else {
                    state.inv.snap_forms.get_mut(inv_id).unwrap().error =
                        Some("Invalid recorded at.".into());
                    return Some(Task::none());
                };
                patch.insert("recorded_at".into(), Value::String(iso));
            }
            if patch.is_empty() {
                state.inv.snap_forms.get_mut(inv_id).unwrap().error =
                    Some("Tick at least one field to apply.".into());
                return Some(Task::none());
            }
            let Some(client) = state.auth.client.clone() else {
                return Some(Task::none());
            };
            state.inv.snap_forms.get_mut(inv_id).unwrap().bulk_edit =
                super::SnapBulkEdit::default();
            Some(super::op_task(state, async move {
                client
                    .update(
                        "investment_snapshots",
                        &format!("id={}", sam_desktop_core::budget::in_ids_query(&ids)),
                        &Value::Object(patch),
                    )
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                Ok(None)
            }))
        }
        Message::SnapToggleRow(snap_id) => {
            if !state.snap_selected.remove(snap_id) {
                state.snap_selected.insert(snap_id.clone());
            }
            Some(Task::none())
        }
        Message::SnapToggleAll(_inv_id, ids) => {
            let all = !ids.is_empty() && ids.iter().all(|id| state.snap_selected.contains(id));
            for id in ids {
                if all {
                    state.snap_selected.remove(id);
                } else {
                    state.snap_selected.insert(id.clone());
                }
            }
            Some(Task::none())
        }
        Message::SnapClearSelection => {
            state.snap_selected.clear();
            Some(Task::none())
        }
        Message::SnapStartEdit(inv_id, snap_id) => {
            if let Some(s) = state.data.snapshots.iter().find(|s| &s.id == snap_id) {
                let f = state.inv.snap_forms.entry(inv_id.clone()).or_default();
                f.edit_draft = SnapDraft {
                    total_cost: s.total_cost.to_string(),
                    total_market_value: s.total_market_value.to_string(),
                    exchange_rate: s.exchange_rate.to_string(),
                    recorded_at: iso_to_local_input_value(&s.recorded_at),
                };
                f.editing_id = Some(snap_id.clone());
            }
            Some(Task::none())
        }
        Message::SnapCancelEdit(inv_id) => {
            state
                .inv
                .snap_forms
                .entry(inv_id.clone())
                .or_default()
                .editing_id = None;
            Some(Task::none())
        }
        Message::SnapSaveEdit(inv_id) => {
            let Some(f) = state.inv.snap_forms.get(inv_id) else {
                return Some(Task::none());
            };
            let Some(edit_id) = f.editing_id.clone() else {
                return Some(Task::none());
            };
            let draft = f.edit_draft.clone();
            let (cost, mv, rate, recorded_at) = match super::validate_snap_draft(&draft) {
                Ok(v) => v,
                Err(e) => {
                    state.inv.snap_forms.get_mut(inv_id).unwrap().error = Some(e);
                    return Some(Task::none());
                }
            };
            let Some(client) = state.auth.client.clone() else {
                return Some(Task::none());
            };
            state.inv.snap_forms.get_mut(inv_id).unwrap().editing_id = None;
            Some(super::op_task(state, async move {
                let body = json!({ "total_cost": cost, "total_market_value": mv, "exchange_rate": rate, "recorded_at": recorded_at });
                client
                    .update("investment_snapshots", &format!("id=eq.{edit_id}"), &body)
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                Ok(None)
            }))
        }
        Message::SnapAskDelete(_inv_id, snap_id) => {
            state.confirm = Some(super::ConfirmSpec {
                title: "Delete snapshot".into(),
                body: "Delete this snapshot?".into(),
                confirm_label: "Delete".into(),
                action: super::ConfirmAction::DeleteRow {
                    table: "investment_snapshots",
                    id: snap_id.clone(),
                },
            });
            Some(Task::none())
        }
        Message::SnapAskBulkDelete(inv_id) => {
            let sorted = sorted_snapshots_for(state, inv_id);
            let ids: Vec<String> = sorted
                .iter()
                .map(|s| s.id.clone())
                .filter(|id| state.snap_selected.contains(id))
                .collect();
            if ids.is_empty() {
                return Some(Task::none());
            }
            let n = ids.len();
            state.confirm = Some(super::ConfirmSpec {
                title: "Delete selected snapshots".into(),
                body: format!(
                    "Delete {n} selected {}?",
                    if n == 1 { "snapshot" } else { "snapshots" }
                ),
                confirm_label: format!("Delete {n}"),
                action: super::ConfirmAction::BulkDeleteRows {
                    table: "investment_snapshots",
                    ids,
                },
            });
            Some(Task::none())
        }
        _ => None,
    }
}

fn validate_or_record(state: &mut State, d: &InvDraft) -> Result<(f64, f64, f64, String), ()> {
    match super::validate_inv_draft(d) {
        Ok(v) => Ok(v),
        Err(e) => {
            state.inv.bulk_status = Some((false, e.clone()));
            Err(())
        }
    }
}

fn apply_inv_field(d: &mut InvDraft, field: &InvField, value: &str, force_cad_one: bool) {
    match field {
        InvField::Name => d.name = value.to_string(),
        InvField::Kind => d.kind = value.to_string(),
        InvField::Currency => {
            let cur = Currency::from_str_loose(value).unwrap_or(Currency::CAD);
            d.currency = cur;
            if cur == Currency::CAD && force_cad_one {
                d.exchange_rate = "1".into();
            }
        }
        InvField::Cost => d.total_cost = value.to_string(),
        InvField::MarketValue => d.total_market_value = value.to_string(),
        InvField::Fx => d.exchange_rate = value.to_string(),
        InvField::UpdatedAt => d.updated_at = value.to_string(),
    }
}

fn apply_inv_bulk_field(be: &mut super::InvBulkEdit, field: &InvField, value: &str) {
    match field {
        InvField::Name | InvField::Kind => be.r#type = value.to_string(),
        InvField::Currency => {
            be.currency = Currency::from_str_loose(value).unwrap_or(Currency::CAD)
        }
        InvField::Cost => be.total_cost = value.to_string(),
        InvField::MarketValue => be.total_market_value = value.to_string(),
        InvField::Fx => be.exchange_rate = value.to_string(),
        InvField::UpdatedAt => be.updated_at = value.to_string(),
    }
}

fn apply_snap_field(d: &mut SnapDraft, field: &SnapField, value: &str) {
    match field {
        SnapField::Cost => d.total_cost = value.to_string(),
        SnapField::MarketValue => d.total_market_value = value.to_string(),
        SnapField::Fx => d.exchange_rate = value.to_string(),
        SnapField::RecordedAt => d.recorded_at = value.to_string(),
    }
}

fn open_mass_form(state: &mut State) {
    state.inv.mass_drafts.clear();
    for inv in &state.data.investments {
        state.inv.mass_drafts.insert(
            inv.id.clone(),
            (
                inv.total_cost.to_string(),
                inv.total_market_value.to_string(),
                inv.exchange_rate.to_string(),
            ),
        );
    }
    state.inv.mass_recorded_at = now_local_input_value();
}

fn mass_save_task(state: &mut State) -> Task<Message> {
    if state.inv.mass_recorded_at.is_empty() {
        state.inv.bulk_status = Some((false, "Recorded at is required.".into()));
        return Task::none();
    }
    struct Parsed {
        id: String,
        name: String,
        cost: f64,
        mv: f64,
        fx: f64,
    }
    let mut parsed = Vec::new();
    for inv in &state.data.investments {
        let Some((c, m, f)) = state.inv.mass_drafts.get(&inv.id) else {
            state.inv.bulk_status = Some((false, format!("{}: missing values.", inv.name)));
            return Task::none();
        };
        let Some(cost) = parse_non_neg_float(c) else {
            state.inv.bulk_status = Some((false, format!("{}: total cost must be ≥ 0.", inv.name)));
            return Task::none();
        };
        let Some(mv) = parse_non_neg_float(m) else {
            state.inv.bulk_status =
                Some((false, format!("{}: market value must be ≥ 0.", inv.name)));
            return Task::none();
        };
        let fx = if inv.currency == Currency::CAD {
            1.0
        } else {
            let Some(fx) = parse_pos_float(f) else {
                state.inv.bulk_status =
                    Some((false, format!("{}: exchange rate must be > 0.", inv.name)));
                return Task::none();
            };
            fx
        };
        parsed.push(Parsed {
            id: inv.id.clone(),
            name: inv.name.clone(),
            cost,
            mv,
            fx,
        });
    }
    let Some(iso) = local_input_value_to_iso(&state.inv.mass_recorded_at) else {
        state.inv.bulk_status = Some((false, "Invalid recorded at.".into()));
        return Task::none();
    };
    let Some(client) = state.auth.client.clone() else {
        return Task::none();
    };
    state.mutating = true;
    let investments_meta: Vec<(String, String)> = state
        .data
        .investments
        .iter()
        .map(|i| (i.id.clone(), i.name.clone()))
        .collect();
    Task::perform(
        async move {
            let uid = client.user_id().await;
            let snaps: Vec<Value> = parsed
                .iter()
                .map(|p| super::snapshot_payload(&uid, &p.id, p.cost, p.mv, p.fx, &iso))
                .collect();
            client
                .insert("investment_snapshots", &Value::Array(snaps))
                .await
                .map_err(|e| friendly_mutation_error(&e.to_string()))?;
            let mut failed: Vec<String> = Vec::new();
            let mut first_err = String::new();
            for p in &parsed {
                let body = json!({ "total_cost": p.cost, "total_market_value": p.mv, "exchange_rate": p.fx, "updated_at": iso });
                if let Err(e) = client
                    .update("investments", &format!("id=eq.{}", p.id), &body)
                    .await
                {
                    if first_err.is_empty() {
                        first_err = friendly_mutation_error(&e.to_string());
                    }
                    failed.push(p.name.clone());
                }
            }
            let _ = investments_meta;
            if !failed.is_empty() {
                return Err(format!(
                    "Snapshots saved, but updating {} failed: {}",
                    failed.join(", "),
                    first_err
                ));
            }
            Ok(())
        },
        Message::InvMassSaved,
    )
}

fn sorted_snapshots_for(state: &State, inv_id: &str) -> Vec<InvestmentSnapshot> {
    let mut list: Vec<InvestmentSnapshot> = state
        .data
        .snapshots
        .iter()
        .filter(|s| s.investment_id == inv_id)
        .cloned()
        .collect();
    list.sort_by(|a, b| b.recorded_at.cmp(&a.recorded_at));
    list
}

// ── Views ─────────────────────────────────────────────────────────────────────

impl State {
    pub fn investments_view(&self) -> Element<'_, Message> {
        let dark = self.dark;
        let t = theme::tokens(dark);
        let inv_ui = &self.inv;

        let toggle = widgets::segmented(
            &[
                ("Single".into(), inv_ui.single_mode),
                ("Bulk paste".into(), !inv_ui.single_mode),
            ],
            |i| Message::InvAddMode(i == 0),
            dark,
        );

        let mut add_col = column![row![
            text("Add investment")
                .size(15)
                .font(theme::font(Weight::Semibold))
                .color(t.text_primary)
                .width(Length::Fill),
            toggle,
        ]
        .align_y(Alignment::Center),]
        .spacing(14);

        if let Some((ok, msg)) = &inv_ui.bulk_status {
            add_col = add_col.push(widgets::banner(
                msg,
                if *ok {
                    BannerKind::Success
                } else {
                    BannerKind::Error
                },
                dark,
            ));
        }

        if inv_ui.single_mode {
            add_col = add_col.push(inv_form_view(&inv_ui.draft, InvFormKind::Add, dark));
            add_col = add_col.push(row![
                iced::widget::Space::new().width(Length::Fill),
                button(
                    text(if self.mutating { "Adding…" } else { "Add" })
                        .size(13)
                        .font(theme::font(Weight::Semibold))
                )
                .style(move |_, s| theme::primary_button(dark, s))
                .padding([7, 20])
                .on_press_maybe(if self.mutating {
                    None
                } else {
                    Some(Message::InvAddSubmit)
                }),
            ]);
        } else {
            add_col = add_col.push(text("One row per line: name, type, currency (CAD|USD), total_cost, total_market_value, exchange_rate, updated_at. Tab- or comma-separated. updated_at can be an ISO timestamp or YYYY-MM-DDTHH:MM. CAD rows always store rate=1. An initial snapshot is created for each row.").size(12).color(t.text_secondary));
            add_col = add_col.push(native_editor(
                &inv_ui.bulk_text,
                "TFSA Wealthsimple\tStocks\tCAD\t10000\t11250\t1\t2026-04-01T09:00",
                135.0,
                dark,
                Message::InvBulkPasteText,
            ));
            let text_val = inv_ui.bulk_text.clone();
            if !text_val.trim().is_empty() {
                match parse_bulk_investments(&text_val) {
                    Ok(rows) => {
                        let items: Vec<String> = rows
                            .iter()
                            .take(8)
                            .map(|r| {
                                format!(
                                    "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                                    r.name,
                                    r.kind,
                                    r.currency.as_str(),
                                    r.total_cost,
                                    r.total_market_value,
                                    r.exchange_rate,
                                    format_cad(r.total_market_value * r.exchange_rate)
                                )
                            })
                            .collect();
                        add_col = add_col.push(preview_lines(rows.len(), items, dark, t));
                    }
                    Err(e) => {
                        add_col = add_col.push(widgets::banner(
                            &format!("Preview error — line {}: {}", e.line, e.message),
                            BannerKind::Warning,
                            dark,
                        ))
                    }
                }
            }
            add_col = add_col.push(row![
                iced::widget::Space::new().width(Length::Fill),
                button(
                    text("Insert all")
                        .size(13)
                        .font(theme::font(Weight::Semibold))
                )
                .style(move |_, s| theme::primary_button(dark, s))
                .padding([7, 20])
                .on_press(Message::InvBulkSubmit),
            ]);
        }

        let mut table_col = column![row![
            text("Investments")
                .size(15)
                .font(theme::font(Weight::Semibold))
                .color(t.text_primary)
                .width(Length::Fill),
            button(
                text(if inv_ui.mass_open {
                    "Hide snapshot all"
                } else {
                    "Snapshot all"
                })
                .size(12)
                .font(theme::font(Weight::Medium))
            )
            .style(move |_, s| theme::push_button(dark, s))
            .padding([6, 12])
            .on_press_maybe(if self.data.investments.is_empty() {
                None
            } else {
                Some(Message::InvMassToggle)
            }),
        ]
        .align_y(Alignment::Center),]
        .spacing(12);

        if inv_ui.mass_open && !self.data.investments.is_empty() {
            table_col = table_col.push(mass_form_view(self, dark, t));
        }

        if !inv_ui.selected.is_empty() {
            table_col = table_col.push(inv_bulk_bar(self, dark, t));
        }

        if self.data.investments.is_empty() {
            table_col = table_col.push(
                container(
                    text("No entries yet — add one above.")
                        .size(13)
                        .color(t.text_secondary),
                )
                .height(90)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
            );
        } else {
            let all_ids: Vec<String> = self.data.investments.iter().map(|i| i.id.clone()).collect();
            let all_sel = all_ids.iter().all(|id| inv_ui.selected.contains(id));
            let header = row![
                checkbox(all_sel)
                    .on_toggle(move |_| Message::InvToggleAll)
                    .size(15)
                    .style(move |_, s| theme::checkbox_style(dark, s)),
                text("").size(11).width(Length::Fixed(24.0)),
                inv_hdr("Name", 150.0, false, t),
                inv_hdr("Type", 90.0, false, t),
                inv_hdr("Cur", 46.0, false, t),
                inv_hdr("Cost", 100.0, true, t),
                inv_hdr("Market value", 110.0, true, t),
                inv_hdr("FX", 56.0, true, t),
                inv_hdr("Value (CAD)", 115.0, true, t),
                inv_hdr("Updated", 135.0, false, t),
                text("").width(Length::Fixed(96.0)),
            ]
            .width(Length::Fill)
            .spacing(6)
            .padding(Padding {
                top: 6.0,
                right: 4.0,
                bottom: 8.0,
                left: 4.0,
            })
            .align_y(Alignment::Center);

            let mut row_items: Vec<Element<'_, Message>> = Vec::new();
            for inv in &self.data.investments {
                row_items.push(inv_row(self, inv, dark, t));
                if inv_ui.expanded.contains(&inv.id) {
                    row_items.push(self.snapshot_history_view(&inv.id));
                }
            }
            let scroll = iced::widget::scrollable(column(row_items).spacing(4))
                .height(Length::Fixed(540.0))
                .width(Length::Fill)
                .style(move |_, s| theme::scrollable_style(dark, s));
            table_col = table_col.push(column![header, widgets::hr(dark), scroll].spacing(0));
        }

        column![widgets::card(add_col, dark), widgets::card(table_col, dark)]
            .spacing(20)
            .into()
    }

    fn snapshot_history_view<'a>(&'a self, inv_id: &'a str) -> Element<'a, Message> {
        let dark = self.dark;
        let t = theme::tokens(dark);
        snapshot_history_view_impl(self, inv_id, dark, t)
    }
}

fn snapshot_history_view_impl<'a>(
    state: &'a State,
    inv_id: &'a str,
    dark: bool,
    t: Tokens,
) -> Element<'a, Message> {
    let f = match state.inv.snap_forms.get(inv_id) {
        Some(f) => f,
        None => return container(text("")).into(),
    };
    let mut col = column![row![
        text("Snapshot history")
            .size(13)
            .font(theme::font(Weight::Semibold))
            .color(t.text_primary)
            .width(Length::Fill),
        button(
            text(if f.show_add {
                "Cancel"
            } else {
                "Add backfill snapshot"
            })
            .size(12)
            .color(t.accent)
        )
        .style(move |_, s| theme::link_button(dark, s))
        .padding([2, 6])
        .on_press(Message::SnapToggleAdd(inv_id.to_string())),
    ]
    .align_y(Alignment::Center),]
    .spacing(10);

    if let Some(err) = &f.error {
        col = col.push(widgets::banner(err, BannerKind::Error, dark));
    }

    if f.show_add {
        let toggle = widgets::segmented(
            &[
                ("Single".into(), f.single_mode),
                ("Bulk paste".into(), !f.single_mode),
            ],
            {
                let id = inv_id.to_string();
                move |i| Message::SnapSetAddMode(id.clone(), i == 0)
            },
            dark,
        );
        let mut box_col =
            column![row![iced::widget::Space::new().width(Length::Fill), toggle].spacing(8)]
                .spacing(10);
        if f.single_mode {
            box_col = box_col.push(
                row![
                    snap_field_input(
                        "Total cost",
                        &f.draft.total_cost,
                        inv_id,
                        SnapFormKind::Add,
                        SnapField::Cost,
                        dark
                    ),
                    snap_field_input(
                        "Market value",
                        &f.draft.total_market_value,
                        inv_id,
                        SnapFormKind::Add,
                        SnapField::MarketValue,
                        dark
                    ),
                    snap_field_input(
                        "FX → CAD",
                        &f.draft.exchange_rate,
                        inv_id,
                        SnapFormKind::Add,
                        SnapField::Fx,
                        dark
                    ),
                    snap_field_input(
                        "Recorded at",
                        &f.draft.recorded_at,
                        inv_id,
                        SnapFormKind::Add,
                        SnapField::RecordedAt,
                        dark
                    ),
                    button(text("Save").size(12).font(theme::font(Weight::Semibold)))
                        .style(move |_, s| theme::primary_button(dark, s))
                        .padding([7, 14])
                        .on_press(Message::SnapAddSubmit(inv_id.to_string())),
                ]
                .spacing(8)
                .align_y(Alignment::End),
            );
        } else {
            box_col = box_col.push(text("One row per line: recorded_at, total_cost, total_market_value, exchange_rate. Tab- or comma-separated.").size(11).color(t.text_secondary));
            box_col = box_col.push(native_editor(
                &f.bulk_text,
                "2026-03-01T16:00\t10000\t10500\t1",
                105.0,
                dark,
                {
                    let id = inv_id.to_string();
                    move |v| Message::SnapBulkPasteText(id.clone(), v)
                },
            ));
            box_col = box_col.push(row![
                iced::widget::Space::new().width(Length::Fill),
                button(text("Insert").size(12).font(theme::font(Weight::Semibold)))
                    .style(move |_, s| theme::primary_button(dark, s))
                    .padding([5, 14])
                    .on_press(Message::SnapBulkSubmit(inv_id.to_string())),
            ]);
        }
        col = col.push(
            container(box_col)
                .padding(10)
                .width(Length::Fill)
                .style(move |_| theme::code_block(dark)),
        );
    }

    let sorted = sorted_snapshots_for(state, inv_id);
    let ids: Vec<String> = sorted.iter().map(|s| s.id.clone()).collect();
    let all_sel = !ids.is_empty() && ids.iter().all(|id| state.snap_selected.contains(id));

    if state.snap_selected.iter().any(|id| ids.contains(id)) {
        let count = state
            .snap_selected
            .iter()
            .filter(|id| ids.contains(id))
            .count();
        let mut bulk_col = column![row![
            text(format!("{count} selected"))
                .size(12)
                .font(theme::font(Weight::Semibold))
                .color(t.accent),
            iced::widget::Space::new().width(Length::Fill),
            button(
                text(if f.bulk_edit_open {
                    "Hide edit"
                } else {
                    "Edit fields"
                })
                .size(11)
            )
            .style(move |_, s| theme::push_button(dark, s))
            .padding([3, 8])
            .on_press(Message::SnapToggleBulkEdit(inv_id.to_string())),
            button(text("Delete").size(11))
                .style(move |_, s| theme::danger_button(dark, s))
                .padding([3, 8])
                .on_press(Message::SnapAskBulkDelete(inv_id.to_string())),
            button(text("Clear").size(11))
                .style(move |_, s| theme::push_button(dark, s))
                .padding([3, 8])
                .on_press(Message::SnapClearSelection),
        ]
        .spacing(6)
        .align_y(Alignment::Center),]
        .spacing(8);
        if f.bulk_edit_open {
            let be = &f.bulk_edit;
            let mk =
                |label: &str, set: bool, field: SnapField, value: &str| -> Element<'_, Message> {
                    column![
                        checkbox(set)
                            .label(label.to_string())
                            .on_toggle({
                                let id = inv_id.to_string();
                                move |v| Message::SnapBulkToggle(id.clone(), field, v)
                            })
                            .size(14)
                            .style(move |_, s| theme::checkbox_style(dark, s)),
                        text_input("", value)
                            .on_input({
                                let id = inv_id.to_string();
                                move |v| {
                                    Message::SnapDraftField(
                                        id.clone(),
                                        SnapFormKind::BulkEdit,
                                        field,
                                        v,
                                    )
                                }
                            })
                            .style(move |_, s| theme::text_input_style(dark, s))
                            .padding(5)
                            .size(11),
                    ]
                    .spacing(3)
                    .into()
                };
            bulk_col = bulk_col.push(
                column![
                    row![
                        mk(
                            "Total cost",
                            be.set_cost,
                            SnapField::Cost,
                            &be.draft.total_cost
                        ),
                        mk(
                            "Market value",
                            be.set_mv,
                            SnapField::MarketValue,
                            &be.draft.total_market_value
                        ),
                        mk("FX", be.set_fx, SnapField::Fx, &be.draft.exchange_rate),
                        mk(
                            "Recorded at",
                            be.set_time,
                            SnapField::RecordedAt,
                            &be.draft.recorded_at
                        ),
                    ]
                    .spacing(8),
                    row![
                        iced::widget::Space::new().width(Length::Fill),
                        button(text("Apply").size(11))
                            .style(move |_, s| theme::primary_button(dark, s))
                            .padding([4, 12])
                            .on_press(Message::SnapBulkApply(inv_id.to_string())),
                    ],
                ]
                .spacing(6),
            );
        }
        col = col.push(
            container(bulk_col)
                .padding(8)
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.accent_soft.into()),
                    border: Border {
                        color: t.accent,
                        width: 0.5,
                        radius: theme::rounded(6.0),
                    },
                    ..Default::default()
                }),
        );
    }

    if sorted.is_empty() {
        col = col.push(text("No snapshots yet.").size(12).color(t.text_secondary));
    } else {
        let mut rows = Vec::new();
        for s in &sorted {
            if f.editing_id.as_deref() == Some(s.id.as_str()) {
                rows.push(
                    container(
                        column![
                            row![
                                snap_field_input(
                                    "Total cost",
                                    &f.edit_draft.total_cost,
                                    inv_id,
                                    SnapFormKind::Edit,
                                    SnapField::Cost,
                                    dark
                                ),
                                snap_field_input(
                                    "Market value",
                                    &f.edit_draft.total_market_value,
                                    inv_id,
                                    SnapFormKind::Edit,
                                    SnapField::MarketValue,
                                    dark
                                ),
                                snap_field_input(
                                    "FX",
                                    &f.edit_draft.exchange_rate,
                                    inv_id,
                                    SnapFormKind::Edit,
                                    SnapField::Fx,
                                    dark
                                ),
                                snap_field_input(
                                    "Recorded at",
                                    &f.edit_draft.recorded_at,
                                    inv_id,
                                    SnapFormKind::Edit,
                                    SnapField::RecordedAt,
                                    dark
                                ),
                            ]
                            .spacing(8),
                            row![
                                iced::widget::Space::new().width(Length::Fill),
                                button(text("Cancel").size(11))
                                    .style(move |_, s| theme::push_button(dark, s))
                                    .padding([4, 10])
                                    .on_press(Message::SnapCancelEdit(inv_id.to_string())),
                                button(text("Save").size(11))
                                    .style(move |_, s| theme::primary_button(dark, s))
                                    .padding([4, 12])
                                    .on_press(Message::SnapSaveEdit(inv_id.to_string())),
                            ]
                            .spacing(6),
                        ]
                        .spacing(6),
                    )
                    .padding(8)
                    .style(move |_| theme::code_block(dark))
                    .into(),
                );
            } else {
                let id_cb = s.id.clone();
                let id_edit = s.id.clone();
                let id_del = s.id.clone();
                rows.push(
                    row![
                        checkbox(state.snap_selected.contains(&s.id))
                            .on_toggle(move |_| Message::SnapToggleRow(id_cb.clone()))
                            .size(14)
                            .style(move |_, s| theme::checkbox_style(dark, s)),
                        text(format_local_datetime(&s.recorded_at))
                            .size(11)
                            .width(Length::Fill),
                        text(format_cad(s.total_cost))
                            .size(11)
                            .width(Length::Fixed(115.0))
                            .align_x(iced::alignment::Horizontal::Right),
                        text(format_cad(s.total_market_value))
                            .size(11)
                            .width(Length::Fixed(115.0))
                            .align_x(iced::alignment::Horizontal::Right),
                        text(s.exchange_rate.to_string())
                            .size(11)
                            .width(Length::Fixed(56.0))
                            .align_x(iced::alignment::Horizontal::Right),
                        text(format_cad(s.cad_value()))
                            .size(11)
                            .width(Length::Fixed(115.0))
                            .align_x(iced::alignment::Horizontal::Right),
                        row![
                            button(text("Edit").size(11).color(t.accent))
                                .style(move |_, s| theme::link_button(dark, s))
                                .padding([1, 4])
                                .on_press(Message::SnapStartEdit(
                                    inv_id.to_string(),
                                    id_edit.clone()
                                )),
                            button(text("Delete").size(11).color(t.danger))
                                .style(move |_, s| theme::link_button(dark, s))
                                .padding([1, 4])
                                .on_press(Message::SnapAskDelete(
                                    inv_id.to_string(),
                                    id_del.clone()
                                )),
                        ]
                        .width(Length::Fixed(95.0))
                        .spacing(2),
                    ]
                    .spacing(6)
                    .padding([5, 2])
                    .align_y(Alignment::Center)
                    .into(),
                );
            }
        }
        col = col.push(
            row![
                checkbox(all_sel)
                    .on_toggle(move |_| Message::SnapToggleAll(inv_id.to_string(), ids.clone()))
                    .size(14)
                    .style(move |_, s| theme::checkbox_style(dark, s)),
                text("Select all").size(11).color(t.text_secondary),
            ]
            .spacing(6),
        );
        col = col.push(column(rows).spacing(2));
    }

    container(col)
        .padding(12)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(theme::tokens(dark).code_bg.into()),
            border: Border {
                color: t.separator,
                width: 1.0,
                radius: theme::rounded(8.0),
            },
            ..Default::default()
        })
        .into()
}

fn inv_form_view<'a>(d: &InvDraft, kind: InvFormKind, dark: bool) -> Element<'a, Message> {
    let t = theme::tokens(dark);
    let mk = |label: &str, val: &str, field: InvField, placeholder: &str| -> Element<'_, Message> {
        column![
            text(label.to_string()).size(11).color(t.text_secondary),
            text_input(placeholder, val)
                .on_input(move |v| Message::InvDraftField(kind, field, v))
                .style(move |_, s| theme::text_input_style(dark, s))
                .padding(7)
                .size(12)
                .width(Length::Fill),
        ]
        .spacing(4)
        .width(Length::Fill)
        .into()
    };
    let cur_picker: Element<'_, Message> = column![
        text("Currency").size(11).color(t.text_secondary),
        pick_list(
            vec!["CAD".to_string(), "USD".to_string()],
            Some(d.currency.as_str().to_string()),
            move |s: String| { Message::InvDraftField(kind, InvField::Currency, s) }
        )
        .style(move |_, s| theme::pick_list_style(dark, s))
        .padding(7)
        .text_size(12)
        .width(Length::Fill),
    ]
    .spacing(4)
    .width(Length::Fill)
    .into();

    let fx_value = if d.currency == Currency::CAD {
        "1"
    } else {
        &d.exchange_rate
    };
    let fx_field = column![
        text("FX → CAD").size(11).color(t.text_secondary),
        text_input("", fx_value)
            .on_input_maybe(if d.currency == Currency::CAD {
                None
            } else {
                Some(move |v: String| Message::InvDraftField(kind, InvField::Fx, v))
            })
            .style(move |_, s| theme::text_input_style(dark, s))
            .padding(7)
            .size(12)
            .width(Length::Fill),
    ]
    .spacing(4)
    .width(Length::Fill);

    column![
        row![
            mk("Name", &d.name, InvField::Name, "Name"),
            mk("Type", &d.kind, InvField::Kind, "Type"),
            cur_picker,
            mk("Total cost", &d.total_cost, InvField::Cost, "0"),
        ]
        .spacing(10),
        row![
            mk(
                "Total market value",
                &d.total_market_value,
                InvField::MarketValue,
                "0"
            ),
            fx_field,
            mk(
                "Updated at (YYYY-MM-DDTHH:MM)",
                &d.updated_at,
                InvField::UpdatedAt,
                "2026-01-01T09:00"
            ),
            iced::widget::Space::new().width(Length::Fill),
        ]
        .spacing(10),
    ]
    .spacing(10)
    .into()
}

fn inv_row<'a>(state: &State, inv: &Investment, dark: bool, t: Tokens) -> Element<'a, Message> {
    let ui = &state.inv;
    if ui.editing_id.as_deref() == Some(inv.id.as_str()) {
        return container(
            column![
                inv_form_view(&ui.edit_draft, InvFormKind::Edit, dark),
                row![
                    iced::widget::Space::new().width(Length::Fill),
                    button(text("Cancel").size(12))
                        .style(move |_, s| theme::push_button(dark, s))
                        .padding([5, 12])
                        .on_press(Message::InvCancelEdit),
                    button(text("Save").size(12).font(theme::font(Weight::Semibold)))
                        .style(move |_, s| theme::primary_button(dark, s))
                        .padding([5, 14])
                        .on_press(Message::InvSaveEdit),
                ]
                .spacing(8),
            ]
            .spacing(10),
        )
        .padding(10)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.code_bg.into()),
            border: Border {
                color: t.accent,
                width: 1.0,
                radius: theme::rounded(6.0),
            },
            ..Default::default()
        })
        .into();
    }

    let is_open = ui.expanded.contains(&inv.id);
    let checked = ui.selected.contains(&inv.id);
    row![
        checkbox(checked)
            .on_toggle({
                let id = inv.id.clone();
                move |_| Message::InvToggleRow(id.clone())
            })
            .size(15)
            .style(move |_, s| theme::checkbox_style(dark, s)),
        container(
            button(text(if is_open { "▾" } else { "▸" }).size(12))
                .style(move |_, s| theme::link_button(dark, s))
                .padding([2, 2])
                .on_press(Message::InvToggleExpand(inv.id.clone())),
        )
        .width(Length::Fixed(24.0)),
        inv_cell(&inv.name, 150.0, false, t.text_primary),
        inv_cell(&inv.kind, 90.0, false, t.text_primary),
        inv_cell(inv.currency.as_str(), 46.0, false, t.text_primary),
        inv_cell(&format!("{}", inv.total_cost), 100.0, true, t.text_primary),
        inv_cell(
            &format!("{}", inv.total_market_value),
            110.0,
            true,
            t.text_primary
        ),
        inv_cell(&inv.exchange_rate.to_string(), 56.0, true, t.text_primary),
        inv_cell(&format_cad(inv.cad_value()), 115.0, true, t.text_primary),
        inv_cell(
            &format_local_datetime(&inv.updated_at),
            135.0,
            false,
            t.text_secondary
        ),
        row![
            button(text("Edit").size(11).color(t.accent))
                .style(move |_, s| theme::link_button(dark, s))
                .padding([2, 4])
                .on_press(Message::InvStartEdit(inv.id.clone())),
            button(text("Delete").size(11).color(t.danger))
                .style(move |_, s| theme::link_button(dark, s))
                .padding([2, 4])
                .on_press(Message::InvAskDelete(inv.id.clone())),
        ]
        .width(Length::Fixed(96.0))
        .spacing(2),
    ]
    .width(Length::Fill)
    .spacing(6)
    .padding([7, 4])
    .align_y(Alignment::Center)
    .into()
}

fn inv_hdr(s: &str, w: f32, right: bool, t: Tokens) -> Element<'static, Message> {
    let mut tx = text(s.to_string())
        .size(10)
        .font(theme::font(Weight::Semibold))
        .color(t.text_secondary);
    if right {
        tx = tx
            .width(Length::Fixed(w))
            .align_x(iced::alignment::Horizontal::Right);
    } else if w > 0.0 {
        tx = tx.width(Length::Fixed(w));
    }
    tx.into()
}

fn inv_cell(s: &str, w: f32, right: bool, color: Color) -> Element<'static, Message> {
    let mut tx = text(s.to_string()).size(11).color(color);
    if right {
        tx = tx
            .width(Length::Fixed(w))
            .align_x(iced::alignment::Horizontal::Right);
    } else if w > 0.0 {
        tx = tx.width(Length::Fixed(w));
    }
    tx.into()
}

fn mass_form_view<'a>(state: &'a State, dark: bool, t: Tokens) -> Element<'a, Message> {
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    for inv in &state.data.investments {
        let (c, m, f) = state
            .inv
            .mass_drafts
            .get(&inv.id)
            .cloned()
            .unwrap_or_else(|| {
                (
                    inv.total_cost.to_string(),
                    inv.total_market_value.to_string(),
                    inv.exchange_rate.to_string(),
                )
            });
        let before = inv.cad_value();
        let fx_val = if inv.currency == Currency::CAD {
            "1".to_string()
        } else {
            f.clone()
        };
        let after = match (
            parse_non_neg_float(&m),
            if inv.currency == Currency::CAD {
                Some(1.0)
            } else {
                parse_pos_float(&fx_val)
            },
        ) {
            (Some(mv), Some(fx)) => Some(mv * fx),
            _ => None,
        };
        let delta = after.map(|a| a - before).unwrap_or(0.0);
        let changed_c = c != inv.total_cost.to_string();
        let changed_m = m != inv.total_market_value.to_string();
        let id1 = inv.id.clone();
        let id2 = inv.id.clone();
        let id_fx = inv.id.clone();
        rows.push(
            row![
                text(inv.name.clone()).size(12).width(Length::Fill),
                text(inv.currency.as_str())
                    .size(11)
                    .width(Length::Fixed(48.0)),
                text_input("", &c)
                    .on_input(move |v| Message::InvMassField(id1.clone(), "cost".into(), v))
                    .style(move |_, s| if changed_c {
                        highlighted_input(dark, s)
                    } else {
                        theme::text_input_style(dark, s)
                    })
                    .padding(5)
                    .size(12)
                    .width(Length::Fixed(115.0)),
                text_input("", &m)
                    .on_input(move |v| Message::InvMassField(id2.clone(), "mv".into(), v))
                    .style(move |_, s| if changed_m {
                        highlighted_input(dark, s)
                    } else {
                        theme::text_input_style(dark, s)
                    })
                    .padding(5)
                    .size(12)
                    .width(Length::Fixed(115.0)),
                text_input("", &fx_val)
                    .on_input_maybe(if inv.currency == Currency::CAD {
                        None
                    } else {
                        Some(move |v: String| Message::InvMassField(id_fx.clone(), "fx".into(), v))
                    })
                    .style(move |_, s| theme::text_input_style(dark, s))
                    .padding(5)
                    .size(11)
                    .width(Length::Fixed(56.0)),
                row![
                    text(after.map(format_cad).unwrap_or_else(|| "—".into())).size(12),
                    if delta.abs() > 1e-9 {
                        text(format!(
                            "({}{})",
                            if delta > 0.0 { "+" } else { "-" },
                            format_cad(delta.abs())
                        ))
                        .size(10)
                        .color(if delta > 0.0 {
                            t.success
                        } else {
                            t.danger
                        })
                    } else {
                        text("").size(10)
                    },
                ]
                .width(Length::Fixed(185.0))
                .spacing(3),
            ]
            .spacing(8)
            .padding([5, 2])
            .align_y(Alignment::Center)
            .into(),
        );
    }

    let col = column![
        row![
            text(format!(
                "Update whatever changed, then save to snapshot all {} investments at once.",
                state.data.investments.len()
            ))
            .size(12)
            .color(t.text_secondary)
            .width(Length::Fill),
            snap_field_static(
                "Recorded at",
                &state.inv.mass_recorded_at,
                Message::InvMassRecordedAt,
                dark
            ),
        ]
        .spacing(12)
        .align_y(Alignment::End),
        row![
            text("Name")
                .size(11)
                .color(t.text_secondary)
                .width(Length::Fill),
            text("Cur")
                .size(11)
                .color(t.text_secondary)
                .width(Length::Fixed(48.0)),
            text("Total cost")
                .size(11)
                .color(t.text_secondary)
                .width(Length::Fixed(115.0)),
            text("Market value")
                .size(11)
                .color(t.text_secondary)
                .width(Length::Fixed(115.0)),
            text("FX")
                .size(11)
                .color(t.text_secondary)
                .width(Length::Fixed(56.0)),
            text("Value (CAD)")
                .size(11)
                .color(t.text_secondary)
                .width(Length::Fixed(185.0)),
        ]
        .spacing(8),
        column(rows).spacing(2),
        row![
            iced::widget::Space::new().width(Length::Fill),
            button(text("Cancel").size(12))
                .style(move |_, s| theme::push_button(dark, s))
                .padding([5, 12])
                .on_press(Message::InvMassClose),
            button(
                text(format!("Snapshot {}", state.data.investments.len()))
                    .size(12)
                    .font(theme::font(Weight::Semibold))
            )
            .style(move |_, s| theme::primary_button(dark, s))
            .padding([5, 14])
            .on_press(Message::InvMassSave),
        ]
        .spacing(8),
    ]
    .spacing(10);

    container(col)
        .padding(12)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.accent_soft.into()),
            border: Border {
                color: t.accent,
                width: 0.6,
                radius: theme::rounded(8.0),
            },
            ..Default::default()
        })
        .into()
}

fn highlighted_input(
    dark: bool,
    status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
    let mut s = theme::text_input_style(dark, status);
    s.border.color = theme::tokens(dark).accent;
    s
}

fn snap_field_input<'a>(
    label: &str,
    value: &str,
    inv_id: &str,
    kind: SnapFormKind,
    field: SnapField,
    dark: bool,
) -> Element<'a, Message> {
    let t = theme::tokens(dark);
    let id = inv_id.to_string();
    column![
        text(label.to_string()).size(11).color(t.text_secondary),
        text_input("", value)
            .on_input(move |v| Message::SnapDraftField(id.clone(), kind, field, v))
            .style(move |_, s| theme::text_input_style(dark, s))
            .padding(6)
            .size(12)
            .width(Length::Fill),
    ]
    .spacing(3)
    .width(Length::Fill)
    .into()
}

fn snap_field_static<'a>(
    label: &str,
    value: &str,
    on_input: impl Fn(String) -> Message + 'a,
    dark: bool,
) -> Element<'a, Message> {
    let t = theme::tokens(dark);
    column![
        text(label.to_string()).size(11).color(t.text_secondary),
        text_input("", value)
            .on_input(on_input)
            .style(move |_, s| theme::text_input_style(dark, s))
            .padding(6)
            .size(12)
            .width(Length::Fixed(175.0)),
    ]
    .spacing(3)
    .into()
}

fn inv_bulk_bar(state: &State, dark: bool, t: Tokens) -> Element<'_, Message> {
    let be = &state.inv.bulk_edit;
    let mut col = column![row![
        text(format!("{} selected", state.inv.selected.len()))
            .size(13)
            .font(theme::font(Weight::Semibold))
            .color(t.accent),
        iced::widget::Space::new().width(Length::Fill),
        button(
            text(if be_open(state) {
                "Hide edit"
            } else {
                "Edit fields"
            })
            .size(12)
        )
        .style(move |_, s| theme::push_button(dark, s))
        .padding([4, 10])
        .on_press(Message::InvToggleBulkEdit),
        button(text("Delete selected").size(12))
            .style(move |_, s| theme::danger_button(dark, s))
            .padding([4, 10])
            .on_press(Message::InvAskBulkDelete),
        button(text("Clear").size(12))
            .style(move |_, s| theme::push_button(dark, s))
            .padding([4, 10])
            .on_press(Message::InvClearSelection),
    ]
    .spacing(8)
    .align_y(Alignment::Center),]
    .spacing(10);

    if be_open(state) {
        let mk =
            |label: &str, set: bool, field: InvBulkField, value: &str| -> Element<'_, Message> {
                column![
                    checkbox(set)
                        .label(label.to_string())
                        .on_toggle(move |v| Message::InvBulkToggle(field, v))
                        .size(14)
                        .style(move |_, s| theme::checkbox_style(dark, s)),
                    text_input("", value)
                        .on_input(move |v| Message::InvBulkValue(field, v))
                        .style(move |_, s| theme::text_input_style(dark, s))
                        .padding(5)
                        .size(12),
                ]
                .spacing(3)
                .into()
            };
        let cur_picker: Element<'_, Message> = column![
            checkbox(be.set_currency)
                .label("Currency")
                .on_toggle(|v| Message::InvBulkToggle(InvBulkField::Currency, v))
                .size(14)
                .style(move |_, s| theme::checkbox_style(dark, s)),
            pick_list(
                vec!["CAD".to_string(), "USD".to_string()],
                Some(be.currency.as_str().to_string()),
                |s: String| Message::InvDraftField(InvFormKind::Bulk, InvField::Currency, s)
            )
            .style(move |_, s| theme::pick_list_style(dark, s))
            .padding(5)
            .text_size(12),
        ]
        .spacing(3)
        .into();

        col = col.push(
            column![
                row![
                    mk("Type", be.set_type, InvBulkField::Type, &be.r#type),
                    cur_picker,
                    mk(
                        "Total cost",
                        be.set_total_cost,
                        InvBulkField::Cost,
                        &be.total_cost
                    ),
                    mk(
                        "Total market value",
                        be.set_total_market_value,
                        InvBulkField::MarketValue,
                        &be.total_market_value
                    ),
                ]
                .spacing(10),
                row![
                    mk(
                        "FX → CAD",
                        be.set_exchange_rate,
                        InvBulkField::Fx,
                        &be.exchange_rate
                    ),
                    mk(
                        "Updated at",
                        be.set_updated_at,
                        InvBulkField::UpdatedAt,
                        &be.updated_at
                    ),
                    iced::widget::Space::new().width(Length::Fill),
                    button(text("Apply").size(12).font(theme::font(Weight::Semibold)))
                        .style(move |_, s| theme::primary_button(dark, s))
                        .padding([6, 14])
                        .on_press(Message::InvBulkApply),
                ]
                .spacing(10)
                .align_y(Alignment::End),
            ]
            .spacing(8),
        );
    }

    container(col)
        .padding(12)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.accent_soft.into()),
            border: Border {
                color: t.accent,
                width: 0.5,
                radius: theme::rounded(8.0),
            },
            ..Default::default()
        })
        .into()
}

fn be_open(state: &State) -> bool {
    state.inv.bulk_edit_open
}

fn preview_lines(
    count: usize,
    items: Vec<String>,
    dark: bool,
    t: Tokens,
) -> Element<'static, Message> {
    let mut col = column![text(format!("Preview — {} rows", count))
        .size(11)
        .font(theme::font(Weight::Semibold))
        .color(t.text_secondary)]
    .spacing(3);
    for line in items {
        col = col.push(
            text(line)
                .font(theme::mono_font())
                .size(11)
                .color(t.text_primary),
        );
    }
    container(col)
        .padding(10)
        .width(Length::Fill)
        .style(move |_| theme::code_block(dark))
        .into()
}
