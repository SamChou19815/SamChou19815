use iced::font::Weight;
use iced::widget::{button, column, container, pick_list, row, text};
use iced::{Alignment, Element, Length, Padding, Task};
use sam_desktop_core::multiline::native_editor;
use sam_desktop_core::supabase::Supabase;
use sam_desktop_core::theme::{self, BannerKind};
use sam_desktop_core::widgets;
use serde_json::{json, Value};

pub const EDITABLE_APPS: &[(&str, &str)] = &[("wwm-gear-tracker", "燕云十六声 · 装备词条")];

#[derive(Debug, Clone)]
pub enum JsonMsg {
    AppSelected(String),
    EditorText(String),
    Loaded(u64, Result<Option<Value>, String>),
    Format,
    Reload,
    Save,
    Saved(u64, Result<(), String>),
    ClearInfo(u64),
}

pub struct JsonUi {
    pub app_id: String,
    pub text: String,
    pub loaded_for: Option<String>,
    pub loading: bool,
    pub saving: bool,
    pub request_gen: u64,
    pub message: Option<(bool, String)>,
}

impl Default for JsonUi {
    fn default() -> Self {
        Self {
            app_id: EDITABLE_APPS[0].0.to_string(),
            text: String::new(),
            loaded_for: None,
            loading: false,
            saving: false,
            request_gen: 0,
            message: None,
        }
    }
}

fn to_editable_text(data: &Value) -> String {
    let v = if data.is_null() {
        json!({})
    } else {
        data.clone()
    };
    format!(
        "{}\n",
        serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".into())
    )
}

fn parse_current(ui: &JsonUi) -> Result<Value, String> {
    serde_json::from_str::<Value>(&ui.text).map_err(|e| e.to_string())
}

fn fetch_doc(
    client: &Supabase,
    app_id: &str,
) -> impl std::future::Future<Output = Result<Option<Value>, String>> {
    let c = client.clone();
    let app_id = app_id.to_string();
    async move {
        let uid = c.user_id().await;
        let query = format!("select=data&user_id=eq.{uid}&app_id=eq.{app_id}&limit=1");
        let rows: Vec<Value> = c
            .select("random_small_apps", &query)
            .await
            .map_err(|e| e.to_string())?;
        Ok(rows.into_iter().next().and_then(|r| r.get("data").cloned()))
    }
}

pub fn update(ui: &mut JsonUi, msg: JsonMsg, client: Option<Supabase>) -> Task<JsonMsg> {
    match msg {
        JsonMsg::AppSelected(label) => {
            if let Some((id, _)) = EDITABLE_APPS.iter().find(|(_, name)| *name == label) {
                ui.app_id = id.to_string();
                ui.message = None;
                if let Some(c) = client {
                    return load_task(ui, &c);
                }
            }
            Task::none()
        }
        JsonMsg::EditorText(text) => {
            ui.text = text;
            Task::none()
        }
        JsonMsg::Loaded(gen, Ok(data)) => {
            if gen != ui.request_gen {
                return Task::none();
            }
            ui.loading = false;
            ui.loaded_for = Some(ui.app_id.clone());
            ui.text = to_editable_text(&data.unwrap_or(Value::Null));
            Task::none()
        }
        JsonMsg::Loaded(gen, Err(e)) => {
            if gen != ui.request_gen {
                return Task::none();
            }
            ui.loading = false;
            ui.message = Some((false, e));
            Task::none()
        }
        JsonMsg::Format => {
            if let Ok(v) = parse_current(ui) {
                ui.text = to_editable_text(&v);
            }
            Task::none()
        }
        JsonMsg::Reload => {
            ui.message = None;
            if let Some(c) = client {
                return load_task(ui, &c);
            }
            Task::none()
        }
        JsonMsg::Save => {
            if ui.saving {
                return Task::none();
            }
            let value = match parse_current(ui) {
                Ok(v) => v,
                Err(_) => return Task::none(),
            };
            let Some(c) = client else { return Task::none() };
            ui.saving = true;
            ui.message = None;
            let app_id = ui.app_id.clone();
            let gen = ui.request_gen;
            Task::perform(
                async move {
                    let uid = c.user_id().await;
                    let body = json!({
                        "user_id": uid,
                        "app_id": app_id,
                        "data": value,
                        "updated_at": chrono::Utc::now().to_rfc3339(),
                    });
                    c.upsert("random_small_apps", &body, "user_id,app_id")
                        .await
                        .map_err(|e| e.to_string())
                },
                move |res| JsonMsg::Saved(gen, res),
            )
        }
        JsonMsg::Saved(_, Ok(())) => {
            ui.saving = false;
            ui.message = Some((true, "Saved.".into()));
            Task::perform(
                async {
                    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                    0u64
                },
                JsonMsg::ClearInfo,
            )
        }
        JsonMsg::Saved(_, Err(e)) => {
            ui.saving = false;
            ui.message = Some((false, e));
            Task::none()
        }
        JsonMsg::ClearInfo(_) => {
            if ui.message.as_ref().is_some_and(|(ok, _)| *ok) {
                ui.message = None;
            }
            Task::none()
        }
    }
}

fn load_task(ui: &mut JsonUi, client: &Supabase) -> Task<JsonMsg> {
    ui.loading = true;
    ui.loaded_for = None;
    ui.request_gen += 1;
    let gen = ui.request_gen;
    let app_id = ui.app_id.clone();
    Task::perform(fetch_doc(client, &app_id), move |res| {
        JsonMsg::Loaded(gen, res)
    })
}

pub fn ensure_loaded(ui: &mut JsonUi, client: &Supabase) -> Task<JsonMsg> {
    if ui.loaded_for.as_deref() == Some(ui.app_id.as_str()) || ui.loading {
        return Task::none();
    }
    load_task(ui, client)
}

pub fn reload_now(ui: &mut JsonUi, client: &Supabase) -> Task<JsonMsg> {
    load_task(ui, client)
}

pub fn view<'a>(ui: &'a JsonUi, dark: bool) -> Element<'a, JsonMsg> {
    let t = theme::tokens(dark);
    let parsed = parse_current(ui);
    let load_error = ui
        .message
        .as_ref()
        .filter(|(ok, _)| !*ok)
        .map(|(_, m)| m.clone());
    let info = ui
        .message
        .as_ref()
        .filter(|(ok, _)| *ok)
        .map(|(_, m)| m.clone());

    let mut card_col = column![
        text("App").size(12).color(t.text_secondary),
        pick_list(
            EDITABLE_APPS
                .iter()
                .map(|(_, name)| name.to_string())
                .collect::<Vec<_>>(),
            EDITABLE_APPS
                .iter()
                .find(|(id, _)| *id == ui.app_id)
                .map(|(_, name)| name.to_string()),
            |name: String| JsonMsg::AppSelected(name),
        )
        .style(move |_, s| theme::pick_list_style(dark, s))
        .padding(8)
        .text_size(13)
        .width(Length::Fixed(280.0)),
    ]
    .spacing(6);

    if ui.loading && ui.loaded_for.is_none() {
        card_col =
            card_col.push(container(text("Loading…").size(13).color(t.text_secondary)).padding(20));
    } else if let Some(err) = &load_error {
        if ui.loaded_for.is_none() {
            card_col = card_col.push(widgets::banner(err, BannerKind::Error, dark));
            card_col = card_col.push(row![button(text("Retry").size(13))
                .style(move |_, s| theme::push_button(dark, s))
                .padding([6, 14])
                .on_press(JsonMsg::Reload),]);
        }
    }

    if ui.loaded_for.is_some() {
        card_col = card_col.push(native_editor(
            &ui.text,
            "{}",
            480.0,
            dark,
            JsonMsg::EditorText,
        ));
        if let Err(e) = &parsed {
            card_col = card_col.push(
                text(format!("Invalid JSON — {e}"))
                    .size(12)
                    .color(t.danger)
                    .font(theme::mono_font()),
            );
        }
        if let Some(err) = &load_error {
            card_col = card_col.push(widgets::banner(err, BannerKind::Error, dark));
        }
        if let Some(msg) = &info {
            card_col = card_col.push(widgets::banner(msg, BannerKind::Success, dark));
        }
        card_col = card_col.push(
            row![
                text(format!(
                    "{} lines · {} chars",
                    ui.text.split('\n').count(),
                    ui.text.len()
                ))
                .size(11)
                .color(t.text_secondary)
                .width(Length::Fill),
                button(text("Format").size(13))
                    .style(move |_, s| theme::push_button(dark, s))
                    .padding([7, 14])
                    .on_press_maybe(if parsed.is_ok() {
                        Some(JsonMsg::Format)
                    } else {
                        None
                    }),
                button(text("Reload").size(13))
                    .style(move |_, s| theme::push_button(dark, s))
                    .padding([7, 14])
                    .on_press(JsonMsg::Reload),
                button(
                    text(if ui.saving { "Saving…" } else { "Save" })
                        .size(13)
                        .font(theme::font(Weight::Semibold))
                )
                .style(move |_, s| theme::primary_button(dark, s))
                .padding([7, 18])
                .on_press_maybe(if parsed.is_ok() && !ui.saving {
                    Some(JsonMsg::Save)
                } else {
                    None
                }),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }

    column![
        container(
            column![
                text("Random Small Apps").size(11).font(theme::font(Weight::Semibold)).color(theme::SLATE_HERO_MUTED),
                text("JSON Editor").size(26).font(theme::font(Weight::Bold)).color(iced::Color::WHITE),
                text("Edit an app's saved document as raw JSON — an escape hatch for bulk fixes the app's own UI can't express. Editing is on you: apps tolerate unknown shapes on load by dropping what they don't recognize, so a careless edit can silently lose data.")
                    .size(13)
                    .color(theme::SLATE_HERO_TEXT)
                    .wrapping(text::Wrapping::Word),
            ]
            .spacing(10),
        )
        .padding(Padding { top: 24.0, right: 26.0, bottom: 24.0, left: 26.0 })
        .width(Length::Fill)
        .style(|_| theme::hero_bg()),
        widgets::card(card_col, dark),
    ]
    .spacing(20)
    .into()
}
