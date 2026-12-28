use std::collections::BTreeSet;

use iced::border::Border;
use iced::font::Weight;
use iced::widget::{button, checkbox, column, container, row, text, text_input};
use iced::{Alignment, Color, Element, Length, Padding, Task};
use sam_desktop_core::budget::{
    build_pairing, format_cad, friendly_mutation_error, matches_search, parse_bulk_expenses,
    parse_bulk_incomes, parse_non_neg_float, Draft, Expense, Income,
};
use sam_desktop_core::multiline::native_editor;
use sam_desktop_core::theme::{self, BannerKind, Tokens};
use sam_desktop_core::widgets;
use serde_json::{json, Map, Value};

use super::{DraftTarget, FieldId, LedgerForm, LedgerKind, Message, State};

fn form_for(state: &mut State, kind: LedgerKind) -> &mut LedgerForm {
    match kind {
        LedgerKind::Expense => &mut state.expense_form,
        LedgerKind::Income => &mut state.income_form,
    }
}

fn form_ref(state: &State, kind: LedgerKind) -> &LedgerForm {
    match kind {
        LedgerKind::Expense => &state.expense_form,
        LedgerKind::Income => &state.income_form,
    }
}

fn ledger_table(kind: LedgerKind) -> &'static str {
    match kind {
        LedgerKind::Expense => "expenses",
        LedgerKind::Income => "incomes",
    }
}

fn visible_ids(state: &State, kind: LedgerKind) -> Vec<String> {
    let form = form_ref(state, kind);
    match kind {
        LedgerKind::Expense => state
            .data
            .expenses
            .iter()
            .filter(|r| matches_expense(r, &form.search))
            .map(|r| r.id.clone())
            .collect(),
        LedgerKind::Income => state.data.incomes.iter().map(|r| r.id.clone()).collect(),
    }
}

fn matches_expense(row: &Expense, query: &str) -> bool {
    if query.trim().is_empty() {
        return true;
    }
    let fields = vec![
        row.date.clone(),
        row.name.clone(),
        row.category.clone(),
        format!("{}", row.amount),
        row.notes.clone().unwrap_or_default(),
    ];
    matches_search(&fields, query)
}

pub fn update_ledger(state: &mut State, msg: &Message) -> Option<Task<Message>> {
    match msg {
        Message::LedgerAddMode(kind, single) => {
            form_for(state, *kind).single_mode = *single;
            Some(Task::none())
        }
        Message::LedgerDraftField(kind, target, field, value) => {
            let (f12, f21) = match kind {
                LedgerKind::Expense => (
                    build_pairing(
                        &state.data.expenses,
                        |r| Some(r.name.as_str()),
                        |r| Some(r.category.as_str()),
                    ),
                    build_pairing(
                        &state.data.expenses,
                        |r| Some(r.category.as_str()),
                        |r| Some(r.name.as_str()),
                    ),
                ),
                LedgerKind::Income => (
                    build_pairing(
                        &state.data.incomes,
                        |r| Some(r.name.as_str()),
                        |r| Some(r.source.as_deref().unwrap_or("")),
                    ),
                    build_pairing(
                        &state.data.incomes,
                        |r| Some(r.source.as_deref().unwrap_or("")),
                        |r| Some(r.name.as_str()),
                    ),
                ),
            };
            let form = form_for(state, *kind);
            let draft = if *target == DraftTarget::Add {
                &mut form.draft
            } else {
                &mut form.edit_draft
            };
            match field {
                FieldId::Name => *draft = draft.with_first(value, &f12),
                FieldId::CatSrc => *draft = draft.with_second(value, &f21),
                FieldId::Amount => draft.amount = value.clone(),
                FieldId::Date => draft.date = value.clone(),
                FieldId::Notes => draft.notes = value.clone(),
            }
            Some(Task::none())
        }
        Message::LedgerBulkText(kind, text) => {
            let form = form_for(state, *kind);
            form.bulk_text = text.clone();
            form.bulk_status = None;
            Some(Task::none())
        }
        Message::LedgerSearch(value) => {
            state.expense_form.search = value.clone();
            let vis: BTreeSet<String> = visible_ids(state, LedgerKind::Expense)
                .into_iter()
                .collect();
            state.expense_form.selected.retain(|id| vis.contains(id));
            Some(Task::none())
        }
        Message::LedgerToggleRow(kind, id) => {
            let form = form_for(state, *kind);
            if !form.selected.remove(id) {
                form.selected.insert(id.clone());
            }
            Some(Task::none())
        }
        Message::LedgerToggleAll(kind) => {
            let ids = visible_ids(state, *kind);
            let form = form_for(state, *kind);
            let all_selected = !ids.is_empty() && ids.iter().all(|id| form.selected.contains(id));
            for id in ids {
                if all_selected {
                    form.selected.remove(&id);
                } else {
                    form.selected.insert(id);
                }
            }
            Some(Task::none())
        }
        Message::LedgerClearSelection(kind) => {
            form_for(state, *kind).selected.clear();
            Some(Task::none())
        }
        Message::LedgerStartEdit(kind, id) => {
            match kind {
                LedgerKind::Expense => {
                    if let Some(row) = state.data.expenses.iter().find(|r| &r.id == id).cloned() {
                        state.expense_form.editing_id = Some(id.clone());
                        state.expense_form.edit_draft = Draft {
                            name: row.name,
                            category_or_source: row.category,
                            amount: row.amount.to_string(),
                            date: row.date,
                            notes: row.notes.unwrap_or_default(),
                            auto_filled: None,
                        };
                    }
                }
                LedgerKind::Income => {
                    if let Some(row) = state.data.incomes.iter().find(|r| &r.id == id).cloned() {
                        state.income_form.editing_id = Some(id.clone());
                        state.income_form.edit_draft = Draft {
                            name: row.name,
                            category_or_source: row.source.unwrap_or_default(),
                            amount: row.amount.to_string(),
                            date: row.date,
                            notes: row.notes.unwrap_or_default(),
                            auto_filled: None,
                        };
                    }
                }
            }
            Some(Task::none())
        }
        Message::LedgerCancelEdit(kind) => {
            form_for(state, *kind).editing_id = None;
            Some(Task::none())
        }
        Message::LedgerSaveEdit(kind) => {
            let (form_draft, editing_id) = {
                let form = form_ref(state, *kind);
                (form.edit_draft.clone(), form.editing_id.clone())
            };
            let Some(id) = editing_id else {
                return Some(Task::none());
            };
            let name = form_draft.name.trim().to_string();
            let cat = form_draft.category_or_source.trim().to_string();
            let amount = parse_non_neg_float(&form_draft.amount);
            let valid = match kind {
                LedgerKind::Expense => {
                    !name.is_empty()
                        && !cat.is_empty()
                        && amount.is_some()
                        && !form_draft.date.is_empty()
                }
                LedgerKind::Income => {
                    !name.is_empty() && amount.is_some() && !form_draft.date.is_empty()
                }
            };
            if !valid {
                form_for(state, *kind).table_error = Some(
                    match kind {
                        LedgerKind::Expense => {
                            "Name, category, amount (≥ 0), and date are required."
                        }
                        LedgerKind::Income => "Name, amount (≥ 0), and date are required.",
                    }
                    .to_string(),
                );
                return Some(Task::none());
            }
            let Some(client) = state.auth.client.clone() else {
                return Some(Task::none());
            };
            let notes = if form_draft.notes.trim().is_empty() {
                Value::Null
            } else {
                Value::String(form_draft.notes.trim().to_string())
            };
            let body = match kind {
                LedgerKind::Expense => {
                    json!({ "name": name, "category": cat, "amount": amount.unwrap_or(0.0), "date": form_draft.date, "notes": notes })
                }
                LedgerKind::Income => {
                    json!({ "name": name, "source": if cat.is_empty() { Value::Null } else { Value::String(cat) }, "amount": amount.unwrap_or(0.0), "date": form_draft.date, "notes": notes })
                }
            };
            let table = ledger_table(*kind);
            let kind_copy = *kind;
            form_for(state, kind_copy).editing_id = None;
            Some(crate::budget::op_task(state, async move {
                client
                    .update(table, &format!("id=eq.{id}"), &body)
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                Ok(None)
            }))
        }
        Message::LedgerAddSubmit(kind) => {
            let draft = form_ref(state, *kind).draft.clone();
            let name = draft.name.trim().to_string();
            let cat = draft.category_or_source.trim().to_string();
            let amount = parse_non_neg_float(&draft.amount);
            let valid = match kind {
                LedgerKind::Expense => {
                    !name.is_empty()
                        && !cat.is_empty()
                        && amount.is_some()
                        && !draft.date.is_empty()
                }
                LedgerKind::Income => {
                    !name.is_empty() && amount.is_some() && !draft.date.is_empty()
                }
            };
            if !valid {
                form_for(state, *kind).table_error = Some(
                    match kind {
                        LedgerKind::Expense => {
                            "Name, category, amount (≥ 0), and date are required."
                        }
                        LedgerKind::Income => "Name, amount (≥ 0), and date are required.",
                    }
                    .to_string(),
                );
                return Some(Task::none());
            }
            let Some(client) = state.auth.client.clone() else {
                return Some(Task::none());
            };
            let notes = if draft.notes.trim().is_empty() {
                Value::Null
            } else {
                Value::String(draft.notes.trim().to_string())
            };
            let body = match kind {
                LedgerKind::Expense => {
                    json!({ "user_id": null, "name": name, "category": cat, "amount": amount, "date": draft.date, "notes": notes })
                }
                LedgerKind::Income => {
                    json!({ "user_id": null, "name": name, "source": if cat.is_empty() { Value::Null } else { Value::String(cat) }, "amount": amount, "date": draft.date, "notes": notes })
                }
            };
            let table = ledger_table(*kind);
            let kind_copy = *kind;
            form_for(state, kind_copy).draft = Draft::default();
            form_for(state, kind_copy).table_error = None;
            Some(crate::budget::op_task(state, async move {
                let uid = client.user_id().await;
                let mut body = body;
                body["user_id"] = Value::String(uid);
                client
                    .insert(table, &body)
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                Ok(None)
            }))
        }
        Message::LedgerBulkSubmit(kind) => {
            let text = form_ref(state, *kind).bulk_text.clone();
            if text.trim().is_empty() {
                form_for(state, *kind).bulk_status =
                    Some((false, "Paste at least one row first.".into()));
                return Some(Task::none());
            }
            let (count, payloads) = match kind {
                LedgerKind::Expense => match parse_bulk_expenses(&text) {
                    Ok(rows) => (
                        rows.len(),
                        rows.iter().map(|r| r.to_json("")).collect::<Vec<Value>>(),
                    ),
                    Err(e) => {
                        form_for(state, *kind).bulk_status = Some((false, e.to_string()));
                        return Some(Task::none());
                    }
                },
                LedgerKind::Income => match parse_bulk_incomes(&text) {
                    Ok(rows) => (
                        rows.len(),
                        rows.iter().map(|r| r.to_json("")).collect::<Vec<Value>>(),
                    ),
                    Err(e) => {
                        form_for(state, *kind).bulk_status = Some((false, e.to_string()));
                        return Some(Task::none());
                    }
                },
            };
            if count == 0 {
                form_for(state, *kind).bulk_status =
                    Some((false, "Paste at least one row first.".into()));
                return Some(Task::none());
            }
            let Some(client) = state.auth.client.clone() else {
                return Some(Task::none());
            };
            let table = ledger_table(*kind);
            let form = form_for(state, *kind);
            form.bulk_text = String::new();
            form.bulk_status = None;
            Some(crate::budget::op_task(state, async move {
                let uid = client.user_id().await;
                let mut filled = payloads;
                for item in &mut filled {
                    item["user_id"] = Value::String(uid.clone());
                }
                client
                    .insert(table, &Value::Array(filled))
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                Ok(Some(format!(
                    "Inserted {} {}.",
                    count,
                    if count == 1 { "row" } else { "rows" }
                )))
            }))
        }
        Message::LedgerAskDeleteRow(kind, id) => {
            let noun = match kind {
                LedgerKind::Expense => "this expense?",
                LedgerKind::Income => "this income entry?",
            };
            state.confirm = Some(super::ConfirmSpec {
                title: "Delete entry".into(),
                body: format!("Delete {noun}? This cannot be undone."),
                confirm_label: "Delete".into(),
                action: super::ConfirmAction::DeleteRow {
                    table: ledger_table(*kind),
                    id: id.clone(),
                },
            });
            Some(Task::none())
        }
        Message::LedgerAskBulkDelete(kind) => {
            let selected = selected_ids(state, *kind);
            if selected.is_empty() {
                return Some(Task::none());
            }
            let n = selected.len();
            let noun = if n == 1 { "item" } else { "items" };
            state.confirm = Some(super::ConfirmSpec {
                title: "Delete selected".into(),
                body: format!("Delete {n} selected {noun}? This cannot be undone."),
                confirm_label: format!("Delete {n}"),
                action: super::ConfirmAction::BulkDeleteRows {
                    table: ledger_table(*kind),
                    ids: selected,
                },
            });
            Some(Task::none())
        }
        Message::LedgerToggleBulkEdit(kind) => {
            let form = form_for(state, *kind);
            form.bulk_edit_open = !form.bulk_edit_open;
            Some(Task::none())
        }
        Message::BulkEditValue(kind, field, value) => {
            let be = &mut form_for(state, *kind).bulk_edit;
            match field {
                FieldId::Name => be.name = value.clone(),
                FieldId::CatSrc => be.cat_src = value.clone(),
                FieldId::Amount => be.amount = value.clone(),
                FieldId::Date => be.date = value.clone(),
                FieldId::Notes => be.notes = value.clone(),
            }
            Some(Task::none())
        }
        Message::LedgerBulkToggle(kind, field, val) => {
            let be = &mut form_for(state, *kind).bulk_edit;
            match field {
                FieldId::Name => be.set_name = *val,
                FieldId::CatSrc => be.set_cat_src = *val,
                FieldId::Amount => be.set_amount = *val,
                FieldId::Date => be.set_date = *val,
                FieldId::Notes => be.set_notes = *val,
            }
            Some(Task::none())
        }
        Message::LedgerBulkApply(kind) => {
            let ids = selected_ids(state, *kind);
            if ids.is_empty() {
                return Some(Task::none());
            }
            let be = form_ref(state, *kind).bulk_edit.clone();
            let mut patch = Map::new();
            if be.set_name {
                let v = be.name.trim();
                if v.is_empty() {
                    form_for(state, *kind).table_error = Some("Name cannot be blank.".into());
                    return Some(Task::none());
                }
                patch.insert("name".into(), Value::String(v.into()));
            }
            if be.set_cat_src {
                let v = be.cat_src.trim();
                if *kind == LedgerKind::Expense && v.is_empty() {
                    form_for(state, *kind).table_error = Some("Category cannot be blank.".into());
                    return Some(Task::none());
                }
                let key = if *kind == LedgerKind::Expense {
                    "category"
                } else {
                    "source"
                };
                patch.insert(
                    key.into(),
                    if v.is_empty() {
                        Value::Null
                    } else {
                        Value::String(v.into())
                    },
                );
            }
            if be.set_amount {
                let Some(a) = parse_non_neg_float(&be.amount) else {
                    form_for(state, *kind).table_error = Some("Amount must be ≥ 0.".into());
                    return Some(Task::none());
                };
                patch.insert("amount".into(), json!(a));
            }
            if be.set_date {
                if be.date.is_empty() {
                    form_for(state, *kind).table_error = Some("Date is required.".into());
                    return Some(Task::none());
                }
                patch.insert("date".into(), Value::String(be.date));
            }
            if be.set_notes {
                let v = be.notes.trim();
                patch.insert(
                    "notes".into(),
                    if v.is_empty() {
                        Value::Null
                    } else {
                        Value::String(v.into())
                    },
                );
            }
            if patch.is_empty() {
                form_for(state, *kind).table_error =
                    Some("Tick at least one field to apply.".into());
                return Some(Task::none());
            }
            let Some(client) = state.auth.client.clone() else {
                return Some(Task::none());
            };
            let table = ledger_table(*kind);
            form_for(state, *kind).bulk_edit = super::BulkEditForm::default();
            form_for(state, *kind).table_error = None;
            Some(crate::budget::op_task(state, async move {
                client
                    .update(
                        table,
                        &format!("id={}", sam_desktop_core::budget::in_ids_query(&ids)),
                        &Value::Object(patch),
                    )
                    .await
                    .map_err(|e| friendly_mutation_error(&e.to_string()))?;
                Ok(None)
            }))
        }
        _ => None,
    }
}

fn selected_ids(state: &State, kind: LedgerKind) -> Vec<String> {
    let form = form_ref(state, kind);
    let visible = visible_ids(state, kind);
    visible
        .into_iter()
        .filter(|id| form.selected.contains(id))
        .collect()
}

fn ledger_for_text(field: &str, kind: LedgerKind) -> String {
    match field {
        "category" if kind == LedgerKind::Income => "source".into(),
        other => other.to_string(),
    }
}

pub(super) fn ledger_draft_input<'a>(
    label: &str,
    placeholder: &'a str,
    value: &'a str,
    kind: LedgerKind,
    target: DraftTarget,
    field: FieldId,
    dark: bool,
) -> Element<'a, Message> {
    let t = theme::tokens(dark);
    let lbl = ledger_for_text(label, kind);
    column![
        text(lbl).size(12).color(t.text_secondary),
        text_input(placeholder, value)
            .on_input(move |v| Message::LedgerDraftField(kind, target, field, v))
            .style(move |_, s| theme::text_input_style(dark, s))
            .padding(7)
            .size(13)
            .width(Length::Fill),
    ]
    .spacing(4)
    .width(Length::Fill)
    .into()
}

impl State {
    pub fn ledger_view(&self, kind: LedgerKind) -> Element<'_, Message> {
        let dark = self.dark;
        let t = theme::tokens(dark);
        let form = form_ref(self, kind);
        let rows_count = match kind {
            LedgerKind::Expense => self.data.expenses.len(),
            LedgerKind::Income => self.data.incomes.len(),
        };

        let title = match kind {
            LedgerKind::Expense => "Add expense",
            LedgerKind::Income => "Add income",
        };
        let toggle = widgets::segmented(
            &[
                ("Single".into(), form.single_mode),
                ("Bulk paste".into(), !form.single_mode),
            ],
            move |i| Message::LedgerAddMode(kind, i == 0),
            dark,
        );

        let mut add_col = column![row![
            text(title)
                .size(15)
                .font(theme::font(Weight::Semibold))
                .color(t.text_primary)
                .width(Length::Fill),
            toggle,
        ]
        .align_y(Alignment::Center),]
        .spacing(14);

        if form.single_mode {
            let cat_label = if kind == LedgerKind::Expense {
                "Category"
            } else {
                "Source (optional)"
            };
            add_col = add_col.push(
                row![
                    ledger_draft_input(
                        "Name",
                        "Name",
                        &form.draft.name,
                        kind,
                        DraftTarget::Add,
                        FieldId::Name,
                        dark
                    ),
                    ledger_draft_input(
                        cat_label,
                        cat_label,
                        &form.draft.category_or_source,
                        kind,
                        DraftTarget::Add,
                        FieldId::CatSrc,
                        dark
                    ),
                    ledger_draft_input(
                        "Amount (CAD)",
                        "0.00",
                        &form.draft.amount,
                        kind,
                        DraftTarget::Add,
                        FieldId::Amount,
                        dark
                    ),
                    ledger_draft_input(
                        "Date",
                        "YYYY-MM-DD",
                        &form.draft.date,
                        kind,
                        DraftTarget::Add,
                        FieldId::Date,
                        dark
                    ),
                    ledger_draft_input(
                        "Notes",
                        "Optional",
                        &form.draft.notes,
                        kind,
                        DraftTarget::Add,
                        FieldId::Notes,
                        dark
                    ),
                ]
                .spacing(10),
            );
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
                    Some(Message::LedgerAddSubmit(kind))
                }),
            ]);
        } else {
            let help = match kind {
                LedgerKind::Expense => "One row per line: date, name, category, amount, notes (optional). Tab- or comma-separated. Date must be YYYY-MM-DD.",
                LedgerKind::Income => "One row per line: date, name, source (optional), amount, notes (optional). Tab- or comma-separated. Date must be YYYY-MM-DD.",
            };
            let placeholder = match kind {
                LedgerKind::Expense => "2026-04-01\tGroceries\tFood\t52.10\tWeekly run",
                LedgerKind::Income => "2026-04-01\tSalary\tEmployer\t5000\tApril paycheque",
            };
            add_col = add_col.push(text(help).size(12).color(t.text_secondary));
            add_col = add_col.push(native_editor(
                &form.bulk_text,
                placeholder,
                135.0,
                dark,
                move |s| Message::LedgerBulkText(kind, s),
            ));
            let text_val = form.bulk_text.clone();
            if !text_val.trim().is_empty() {
                match kind {
                    LedgerKind::Expense => match parse_bulk_expenses(&text_val) {
                        Ok(parsed) => {
                            add_col = add_col.push(preview_box_expense(&parsed, dark, t));
                        }
                        Err(e) => {
                            add_col = add_col.push(widgets::banner(
                                &format!("Preview error — line {}: {}", e.line, e.message),
                                BannerKind::Warning,
                                dark,
                            ))
                        }
                    },
                    LedgerKind::Income => match parse_bulk_incomes(&text_val) {
                        Ok(parsed) => add_col = add_col.push(preview_box_income(&parsed, dark, t)),
                        Err(e) => {
                            add_col = add_col.push(widgets::banner(
                                &format!("Preview error — line {}: {}", e.line, e.message),
                                BannerKind::Warning,
                                dark,
                            ))
                        }
                    },
                }
            }
            if let Some((ok, msg)) = &form.bulk_status {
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
            add_col = add_col.push(row![
                iced::widget::Space::new().width(Length::Fill),
                button(
                    text("Insert all")
                        .size(13)
                        .font(theme::font(Weight::Semibold))
                )
                .style(move |_, s| theme::primary_button(dark, s))
                .padding([7, 20])
                .on_press(Message::LedgerBulkSubmit(kind)),
            ]);
        }

        // Table card
        let mut table_col = column![text(if kind == LedgerKind::Expense {
            "Expenses"
        } else {
            "Income"
        })
        .size(15)
        .font(theme::font(Weight::Semibold))
        .color(t.text_primary),]
        .spacing(12);

        let vis_ids = visible_ids(self, kind);
        let all_selected =
            !vis_ids.is_empty() && vis_ids.iter().all(|id| form.selected.contains(id));

        if kind == LedgerKind::Expense {
            let mut search_row = row![container(
                text_input("Search name, category, notes, date, amount…", &form.search)
                    .on_input(Message::LedgerSearch)
                    .style(move |_, s| theme::text_input_style(dark, s))
                    .padding(7)
                    .size(13)
                    .width(Length::Fill),
            )
            .max_width(480.0),]
            .spacing(10)
            .align_y(Alignment::Center);
            if !form.search.trim().is_empty() {
                search_row = search_row.push(
                    text(format!("{} of {} match", vis_ids.len(), rows_count))
                        .size(12)
                        .color(t.text_secondary),
                );
                if !vis_ids.is_empty() && !all_selected {
                    search_row = search_row.push(
                        button(
                            text(format!("Select all {}", vis_ids.len()))
                                .size(12)
                                .color(t.accent),
                        )
                        .style(move |_, s| theme::push_button(dark, s))
                        .padding([5, 10])
                        .on_press(Message::LedgerToggleAll(kind)),
                    );
                }
            }
            table_col = table_col.push(search_row);
        }

        if let Some(err) = &form.table_error {
            table_col = table_col.push(widgets::banner(err, BannerKind::Error, dark));
        }

        let selected_count = form.selected.len();
        if selected_count > 0 {
            table_col = table_col.push(bulk_bar_view(self, kind, selected_count));
        }

        if rows_count == 0 {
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
        } else if vis_ids.is_empty() {
            table_col = table_col.push(
                container(
                    text(format!(
                        "No {} match “{}”.",
                        if kind == LedgerKind::Expense {
                            "expenses"
                        } else {
                            "income entries"
                        },
                        form.search.trim()
                    ))
                    .size(13)
                    .color(t.text_secondary),
                )
                .height(90)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
            );
        } else {
            let cat_hdr = if kind == LedgerKind::Expense {
                "Category"
            } else {
                "Source"
            };
            let header = row![
                checkbox(all_selected)
                    .on_toggle(move |_| Message::LedgerToggleAll(kind))
                    .size(15)
                    .style(move |_, s| theme::checkbox_style(dark, s)),
                ledger_header_text("Date", 96.0, t, false),
                ledger_header_text("Name", 0.0, t, false),
                ledger_header_text(cat_hdr, 130.0, t, false),
                ledger_header_text("Amount", 115.0, t, true),
                ledger_header_text("Notes", 170.0, t, false),
                text("").size(11).width(Length::Fixed(100.0)),
            ]
            .width(Length::Fill)
            .spacing(8)
            .padding(Padding {
                top: 6.0,
                right: 6.0,
                bottom: 8.0,
                left: 6.0,
            })
            .align_y(Alignment::Center);

            let mut row_els: Vec<Element<'_, Message>> = Vec::new();
            match kind {
                LedgerKind::Expense => {
                    for r in self
                        .data
                        .expenses
                        .iter()
                        .filter(|r| matches_expense(r, &form.search))
                    {
                        row_els.push(expense_row(r, form, dark, t));
                    }
                }
                LedgerKind::Income => {
                    for r in &self.data.incomes {
                        row_els.push(income_row(r, form, dark, t));
                    }
                }
            }
            let table_scroll = iced::widget::scrollable(column(row_els).spacing(0))
                .height(Length::Fixed(500.0))
                .width(Length::Fill)
                .style(move |_, s| theme::scrollable_style(dark, s));
            table_col = table_col.push(column![header, widgets::hr(dark), table_scroll].spacing(0));
        }

        column![widgets::card(add_col, dark), widgets::card(table_col, dark)]
            .spacing(20)
            .into()
    }
}

fn bulk_bar_view(state: &State, kind: LedgerKind, count: usize) -> Element<'_, Message> {
    let dark = state.dark;
    let t = theme::tokens(dark);
    let form = form_ref(state, kind);
    let noun = if count == 1 {
        match kind {
            LedgerKind::Expense => "expense",
            LedgerKind::Income => "income entry",
        }
    } else {
        match kind {
            LedgerKind::Expense => "expenses",
            LedgerKind::Income => "income entries",
        }
    };

    let mut col = column![row![
        text(format!("{count} selected"))
            .size(13)
            .font(theme::font(Weight::Semibold))
            .color(t.accent),
        iced::widget::Space::new().width(Length::Fill),
        button(
            text(if form.bulk_edit_open {
                "Hide edit"
            } else {
                "Edit fields"
            })
            .size(12)
        )
        .style(move |_, s| theme::push_button(dark, s))
        .padding([4, 10])
        .on_press(Message::LedgerToggleBulkEdit(kind)),
        button(
            text("Delete selected")
                .size(12)
                .font(theme::font(Weight::Semibold))
        )
        .style(move |_, s| theme::danger_button(dark, s))
        .padding([4, 12])
        .on_press(Message::LedgerAskBulkDelete(kind)),
        button(text("Clear").size(12))
            .style(move |_, s| theme::push_button(dark, s))
            .padding([4, 10])
            .on_press(Message::LedgerClearSelection(kind)),
    ]
    .spacing(8)
    .align_y(Alignment::Center),]
    .spacing(10);

    if form.bulk_edit_open {
        let be = &form.bulk_edit;
        let mk_be = |label: &str, set: bool, field: FieldId, value: &str| -> Element<'_, Message> {
            column![
                checkbox(set)
                    .label(label.to_string())
                    .on_toggle(move |v| Message::LedgerBulkToggle(kind, field, v))
                    .size(15)
                    .style(move |_, s| theme::checkbox_style(dark, s)),
                text_input("", value)
                    .on_input(move |v| Message::BulkEditValue(kind, field, v))
                    .style(move |_, s| theme::text_input_style(dark, s))
                    .padding(6)
                    .size(12),
            ]
            .spacing(4)
            .into()
        };
        let cat_label = if kind == LedgerKind::Expense {
            "Category"
        } else {
            "Source"
        };
        col = col.push(
            column![
                text(format!("Tick a checkbox to apply that field to all {count} selected {noun}. Unticked fields stay unchanged.")).size(11).color(t.text_secondary),
                row![
                    mk_be("Name", be.set_name, FieldId::Name, &be.name),
                    mk_be(cat_label, be.set_cat_src, FieldId::CatSrc, &be.cat_src),
                    mk_be("Amount (CAD)", be.set_amount, FieldId::Amount, &be.amount),
                ].spacing(10),
                row![
                    mk_be("Date", be.set_date, FieldId::Date, &be.date),
                    mk_be("Notes", be.set_notes, FieldId::Notes, &be.notes),
                    button(text("Apply").size(12).font(theme::font(Weight::Semibold)))
                        .style(move |_, s| theme::primary_button(dark, s))
                        .padding([6, 14])
                        .on_press(Message::LedgerBulkApply(kind)),
                ].spacing(10).align_y(Alignment::End),
            ]
            .spacing(8),
        );
    }

    container(col)
        .padding(12)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(theme::tokens(dark).accent_soft.into()),
            border: Border {
                color: theme::tokens(dark).accent,
                width: 0.6,
                radius: theme::rounded(8.0),
            },
            ..Default::default()
        })
        .into()
}

fn ledger_header_text(s: &str, width: f32, t: Tokens, right: bool) -> Element<'static, Message> {
    let mut tx = text(s.to_string())
        .size(11)
        .font(theme::font(Weight::Semibold))
        .color(t.text_secondary);
    if right {
        tx = tx
            .width(Length::Fixed(width))
            .align_x(iced::alignment::Horizontal::Right);
    } else if width > 0.0 {
        tx = tx.width(Length::Fixed(width));
    } else {
        tx = tx.width(Length::Fill);
    }
    tx.into()
}

fn expense_row<'a>(
    r: &'a Expense,
    form: &'a LedgerForm,
    dark: bool,
    t: Tokens,
) -> Element<'a, Message> {
    let checked = form.selected.contains(&r.id);
    if form.editing_id.as_deref() == Some(r.id.as_str()) {
        return edit_row_container(LedgerKind::Expense, &form.edit_draft, dark);
    }
    row![
        checkbox(checked)
            .on_toggle(move |_| Message::LedgerToggleRow(LedgerKind::Expense, r.id.clone()))
            .size(15)
            .style(move |_, s| theme::checkbox_style(dark, s)),
        cell(r.date.clone(), t.text_primary, 96.0, false),
        cell(r.name.clone(), t.text_primary, 0.0, true),
        cell(r.category.clone(), t.text_primary, 130.0, false),
        cell_right(format_cad(r.amount), t.text_primary, 115.0),
        cell(
            r.notes.clone().unwrap_or_default(),
            t.text_secondary,
            170.0,
            false
        ),
        row![
            button(text("Edit").size(12).color(t.accent))
                .style(move |_, s| theme::link_button(dark, s))
                .padding([2, 5])
                .on_press(Message::LedgerStartEdit(LedgerKind::Expense, r.id.clone())),
            button(text("Delete").size(12).color(t.danger))
                .style(move |_, s| theme::link_button(dark, s))
                .padding([2, 5])
                .on_press(Message::LedgerAskDeleteRow(
                    LedgerKind::Expense,
                    r.id.clone()
                )),
        ]
        .width(Length::Fixed(100.0))
        .spacing(2),
    ]
    .width(Length::Fill)
    .spacing(8)
    .padding([8, 6])
    .align_y(Alignment::Center)
    .into()
}

fn income_row<'a>(
    r: &'a Income,
    form: &'a LedgerForm,
    dark: bool,
    t: Tokens,
) -> Element<'a, Message> {
    let checked = form.selected.contains(&r.id);
    if form.editing_id.as_deref() == Some(r.id.as_str()) {
        return edit_row_container(LedgerKind::Income, &form.edit_draft, dark);
    }
    row![
        checkbox(checked)
            .on_toggle(move |_| Message::LedgerToggleRow(LedgerKind::Income, r.id.clone()))
            .size(15)
            .style(move |_, s| theme::checkbox_style(dark, s)),
        cell(r.date.clone(), t.text_primary, 96.0, false),
        cell(r.name.clone(), t.text_primary, 0.0, true),
        cell(
            r.source.clone().unwrap_or_default(),
            t.text_primary,
            130.0,
            false
        ),
        cell_right(format_cad(r.amount), t.text_primary, 115.0),
        cell(
            r.notes.clone().unwrap_or_default(),
            t.text_secondary,
            170.0,
            false
        ),
        row![
            button(text("Edit").size(12).color(t.accent))
                .style(move |_, s| theme::link_button(dark, s))
                .padding([2, 5])
                .on_press(Message::LedgerStartEdit(LedgerKind::Income, r.id.clone())),
            button(text("Delete").size(12).color(t.danger))
                .style(move |_, s| theme::link_button(dark, s))
                .padding([2, 5])
                .on_press(Message::LedgerAskDeleteRow(
                    LedgerKind::Income,
                    r.id.clone()
                )),
        ]
        .width(Length::Fixed(100.0))
        .spacing(2),
    ]
    .width(Length::Fill)
    .spacing(8)
    .padding([8, 6])
    .align_y(Alignment::Center)
    .into()
}

fn edit_row_container<'a>(kind: LedgerKind, draft: &'a Draft, dark: bool) -> Element<'a, Message> {
    container(
        column![
            row![
                ledger_draft_input(
                    "Date",
                    "YYYY-MM-DD",
                    &draft.date,
                    kind,
                    DraftTarget::Edit,
                    FieldId::Date,
                    dark
                ),
                ledger_draft_input(
                    "Name",
                    "Name",
                    &draft.name,
                    kind,
                    DraftTarget::Edit,
                    FieldId::Name,
                    dark
                ),
                ledger_draft_input(
                    if kind == LedgerKind::Expense {
                        "Category"
                    } else {
                        "Source"
                    },
                    "",
                    &draft.category_or_source,
                    kind,
                    DraftTarget::Edit,
                    FieldId::CatSrc,
                    dark
                ),
                ledger_draft_input(
                    "Amount",
                    "0.00",
                    &draft.amount,
                    kind,
                    DraftTarget::Edit,
                    FieldId::Amount,
                    dark
                ),
                ledger_draft_input(
                    "Notes",
                    "",
                    &draft.notes,
                    kind,
                    DraftTarget::Edit,
                    FieldId::Notes,
                    dark
                ),
            ]
            .spacing(8),
            row![
                iced::widget::Space::new().width(Length::Fill),
                button(text("Cancel").size(12))
                    .style(move |_, s| theme::push_button(dark, s))
                    .padding([5, 12])
                    .on_press(Message::LedgerCancelEdit(kind)),
                button(text("Save").size(12).font(theme::font(Weight::Semibold)))
                    .style(move |_, s| theme::primary_button(dark, s))
                    .padding([5, 14])
                    .on_press(Message::LedgerSaveEdit(kind)),
            ]
            .spacing(8),
        ]
        .spacing(8),
    )
    .padding(10)
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(theme::tokens(dark).code_bg.into()),
        border: Border {
            color: theme::tokens(dark).accent,
            width: 1.0,
            radius: theme::rounded(6.0),
        },
        ..Default::default()
    })
    .into()
}

fn cell_right(s: String, color: Color, width: f32) -> Element<'static, Message> {
    text(s)
        .size(12)
        .color(color)
        .width(Length::Fixed(width))
        .align_x(iced::alignment::Horizontal::Right)
        .into()
}

fn cell(s: String, color: Color, width: f32, fill: bool) -> Element<'static, Message> {
    let mut tx = text(s).size(12).color(color);
    if fill {
        tx = tx.width(Length::Fill);
    } else {
        tx = tx.width(Length::Fixed(width));
    }
    tx.into()
}

fn preview_box_expense(
    rows: &[sam_desktop_core::budget::BulkExpenseRow],
    dark: bool,
    t: Tokens,
) -> Element<'static, Message> {
    let items: Vec<String> = rows
        .iter()
        .take(8)
        .map(|r| {
            format!(
                "{}\t{}\t{}\t{}\t{}",
                r.date,
                r.name,
                r.category,
                format_cad(r.amount),
                r.notes.clone().unwrap_or_default()
            )
        })
        .collect();
    preview_container(rows.len(), items, dark, t)
}

fn preview_box_income(
    rows: &[sam_desktop_core::budget::BulkIncomeRow],
    dark: bool,
    t: Tokens,
) -> Element<'static, Message> {
    let items: Vec<String> = rows
        .iter()
        .take(8)
        .map(|r| {
            format!(
                "{}\t{}\t{}\t{}\t{}",
                r.date,
                r.name,
                r.source.clone().unwrap_or_default(),
                format_cad(r.amount),
                r.notes.clone().unwrap_or_default()
            )
        })
        .collect();
    preview_container(rows.len(), items, dark, t)
}

fn preview_container(
    count: usize,
    items: Vec<String>,
    dark: bool,
    t: Tokens,
) -> Element<'static, Message> {
    let mut col = column![text(format!(
        "Preview — {} {}",
        count,
        if count == 1 { "row" } else { "rows" }
    ))
    .size(11)
    .font(theme::font(Weight::Semibold))
    .color(t.text_secondary)]
    .spacing(4);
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
