pub mod gear;
mod gear_view;
pub mod json_editor;

use std::path::PathBuf;
use std::sync::Arc;

use iced::font::Weight;
use iced::keyboard::{self, Key};
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{window, Element, Length, Padding, Subscription, Task};
use sam_desktop_core::auth::{AccessPolicy, AuthMsg, AuthState};
use sam_desktop_core::menu::{install_native_menu, MenuActionSpec};
use sam_desktop_core::theme::{self};
use sam_desktop_core::widgets;
use sam_desktop_core::wwm::types::WwmDocument;

use crate::chrome;

const ICON_WWM: &[u8] =
    include_bytes!("../../../../packages/www/public/app-icons/wwm-gear-tracker.svg");
const ICON_JSON: &[u8] = include_bytes!("../../../../packages/www/public/app-icons/edit-json.svg");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmallTab {
    Launcher,
    Gear,
    JsonEditor,
}

#[derive(Debug, Clone)]
pub enum Message {
    Auth(AuthMsg),
    Gear(gear::GearMsg),
    Json(json_editor::JsonMsg),
    SelectTab(SmallTab),
    MenuEvents(Vec<String>),
    KeyPressed(Key, keyboard::Modifiers),
    DarkMode(bool),
    WindowOpened(window::Id),
    DragWindow,
    CloseRequested,
    CloseAfterFlush,
    RequestScreenshot,
    ScreenshotReady(Arc<window::Screenshot>),
}

pub struct State {
    pub auth: AuthState,
    pub dark: bool,
    pub embedded: bool,
    pub tab: SmallTab,
    pub gear: gear::GearUi,
    gear_in_flight: Option<WwmDocument>,
    json: json_editor::JsonUi,
    pub main_id: Option<window::Id>,
    menu_installed: bool,
    screenshot_path: Option<PathBuf>,
    screenshot_done: bool,
}

fn parse_screenshot_arg() -> Option<PathBuf> {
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

fn initial_tab() -> SmallTab {
    let args: Vec<String> = std::env::args().collect();
    let val = args
        .windows(2)
        .find(|w| w[0] == "--tab")
        .map(|w| w[1].as_str())
        .or_else(|| args.iter().find_map(|a| a.strip_prefix("--tab=")));
    match val {
        Some("gear") | Some("wwm") => SmallTab::Gear,
        Some("json") => SmallTab::JsonEditor,
        _ => SmallTab::Launcher,
    }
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
        AccessPolicy::OwnerOnly,
        false,
        "https://developersam.com/random-small-apps",
    );
    (
        State {
            auth,
            dark,
            embedded: false,
            tab: initial_tab(),
            gear: {
                let mut g = gear::GearUi::default();
                let args: Vec<String> = std::env::args().collect();
                let gt = args
                    .windows(2)
                    .find(|w| w[0] == "--gear-tab")
                    .map(|w| w[1].as_str())
                    .unwrap_or("");
                g.tab = match gt {
                    "compare" => gear::GearTabId::Compare,
                    "payoff" => gear::GearTabId::Payoff,
                    _ => gear::GearTabId::Gear,
                };
                g
            },
            gear_in_flight: None,
            json: json_editor::JsonUi::default(),
            main_id: None,
            menu_installed: false,
            screenshot_path: parse_screenshot_arg(),
            screenshot_done: false,
        },
        auth_task.map(Message::Auth),
    )
}

fn ensure_active_tool_loaded(state: &mut State) -> Task<Message> {
    let Some(client) = state.auth.client.clone() else {
        return Task::none();
    };
    match state.tab {
        SmallTab::Launcher => Task::none(),
        SmallTab::Gear => {
            let t1 = gear::ensure_loaded(&mut state.gear, &client).map(Message::Gear);
            Task::batch(vec![t1])
        }
        SmallTab::JsonEditor => {
            json_editor::ensure_loaded(&mut state.json, &client).map(Message::Json)
        }
    }
}

pub fn update(state: &mut State, message: Message) -> Task<Message> {
    if !state.menu_installed && !state.embedded {
        state.menu_installed = true;
        install_native_menu(
            "Random Small Apps",
            vec![
                MenuActionSpec::new("app.save", "Save Now", Some("Cmd+S")),
                MenuActionSpec::new("app.reload", "Reload", Some("Cmd+R")),
            ],
            vec![
                MenuActionSpec::new("nav.launcher", "Launcher", Some("Cmd+0")),
                MenuActionSpec::new("nav.gear", "燕云十六声 · 装备词条", Some("Cmd+1")),
                MenuActionSpec::new("nav.json", "JSON Editor", Some("Cmd+2")),
            ],
            Vec::new(),
        );
    }

    match message {
        Message::Auth(m) => {
            let t = state.auth.update(m).map(Message::Auth);
            let load = ensure_active_tool_loaded(state);
            Task::batch(vec![t, load])
        }
        Message::Gear(m) => {
            // Reload JSON editor from fresh data after gear autosave completes so JSON editor stays in sync.
            let t = gear::update(
                &mut state.gear,
                m,
                state.auth.client.clone(),
                &mut state.gear_in_flight,
            )
            .map(Message::Gear);
            if state.tab == SmallTab::Gear && !state.auth.is_ready() {
                return t;
            }
            t
        }
        Message::Json(m) => {
            let reload_gear = matches!(m, json_editor::JsonMsg::Saved(_, Ok(())));
            let t = json_editor::update(&mut state.json, m, state.auth.client.clone())
                .map(Message::Json);
            if reload_gear {
                // Refresh gear tracker draft from server if user isn't mid-edit.
                if let Some(c) = state.auth.client.clone() {
                    if !gear::is_dirty(&state.gear) {
                        state.gear.draft = None;
                        state.gear.saved = None;
                        let g = gear::reload_now(&mut state.gear, &c).map(Message::Gear);
                        return Task::batch(vec![t, g]);
                    }
                }
            }
            t
        }
        Message::SelectTab(tab) => {
            state.tab = tab;
            let load = if let Some(client) = state.auth.client.clone() {
                match tab {
                    SmallTab::Launcher => Task::none(),
                    SmallTab::Gear => {
                        if gear::is_dirty(&state.gear) {
                            Task::none()
                        } else {
                            gear::reload_now(&mut state.gear, &client).map(Message::Gear)
                        }
                    }
                    SmallTab::JsonEditor => {
                        json_editor::reload_now(&mut state.json, &client).map(Message::Json)
                    }
                }
            } else {
                Task::none()
            };
            Task::batch(vec![
                load,
                iced::widget::operation::scroll_to(
                    "small-apps-scroll",
                    iced::widget::scrollable::AbsoluteOffset {
                        x: None,
                        y: Some(0.0),
                    },
                ),
            ])
        }
        Message::MenuEvents(ids) => {
            let mut tasks = Vec::new();
            for id in ids {
                match id.as_str() {
                    "app.save" => {
                        if state.tab == SmallTab::JsonEditor && state.auth.is_ready() {
                            tasks.push(
                                json_editor::update(
                                    &mut state.json,
                                    json_editor::JsonMsg::Save,
                                    state.auth.client.clone(),
                                )
                                .map(Message::Json),
                            );
                        } else if let Some(c) = state.auth.client.clone() {
                            tasks.push(
                                gear::save_now(&mut state.gear, &c, &mut state.gear_in_flight)
                                    .map(Message::Gear),
                            );
                        }
                    }
                    "app.reload" => {
                        if state.auth.is_ready() {
                            if state.tab == SmallTab::JsonEditor {
                                tasks.push(
                                    json_editor::reload_now(
                                        &mut state.json,
                                        &state.auth.client.clone().unwrap(),
                                    )
                                    .map(Message::Json),
                                );
                            } else if let Some(c) = state.auth.client.clone() {
                                tasks
                                    .push(gear::reload_now(&mut state.gear, &c).map(Message::Gear));
                            }
                        }
                    }
                    "nav.launcher" => {
                        tasks.push(update(state, Message::SelectTab(SmallTab::Launcher)))
                    }
                    "nav.gear" => tasks.push(update(state, Message::SelectTab(SmallTab::Gear))),
                    "nav.json" => {
                        tasks.push(update(state, Message::SelectTab(SmallTab::JsonEditor)))
                    }
                    _ => {}
                }
            }
            Task::batch(tasks)
        }
        Message::KeyPressed(key, mods) => {
            if mods.command() {
                if let Key::Character(c) = &key {
                    match c.as_str() {
                        "s" => return update(state, Message::MenuEvents(vec!["app.save".into()])),
                        "r" => {
                            return update(state, Message::MenuEvents(vec!["app.reload".into()]))
                        }
                        "0" => return update(state, Message::SelectTab(SmallTab::Launcher)),
                        "1" => return update(state, Message::SelectTab(SmallTab::Gear)),
                        "2" => return update(state, Message::SelectTab(SmallTab::JsonEditor)),
                        _ => {}
                    }
                }
            } else if matches!(key, Key::Named(iced::keyboard::key::Named::Escape)) {
                if state.gear.confirm_delete_set {
                    state.gear.confirm_delete_set = false;
                } else if state.gear.gear_form.is_some() {
                    state.gear.gear_form = None;
                }
            }
            Task::none()
        }
        Message::DarkMode(dark) => {
            state.dark = dark;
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
            if gear::is_dirty(&state.gear) || state.gear.saving {
                state.gear.dirty_close_requested = true;
                if let Some(c) = state.auth.client.clone() {
                    let flush = gear::save_now(&mut state.gear, &c, &mut state.gear_in_flight)
                        .map(Message::Gear);
                    let delayed_close = Task::perform(
                        async {
                            tokio::time::sleep(std::time::Duration::from_millis(900)).await;
                        },
                        |_| Message::CloseAfterFlush,
                    );
                    return Task::batch(vec![flush, delayed_close]);
                }
            }
            if let Some(id) = state.main_id {
                return chrome::close_main(id);
            }
            Task::none()
        }
        Message::CloseAfterFlush => {
            state.gear.dirty_close_requested = false;
            if let Some(id) = state.main_id {
                return chrome::close_main(id);
            }
            Task::none()
        }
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
    }
}

pub fn local_subscription(_state: &State) -> Subscription<Message> {
    iced::time::every(std::time::Duration::from_millis(200))
        .map(|_| Message::Gear(gear::GearMsg::AutosaveTick))
}

pub fn view_main(state: &State) -> Element<'_, Message> {
    let t = theme::tokens(state.dark);
    let (title, subtitle) = match state.tab {
        SmallTab::Launcher => ("Random Small Apps", "Small personal tools"),
        SmallTab::Gear => ("燕云十六声 · 装备词条", "装备词条 · 毕业率 · DPS 收益"),
        SmallTab::JsonEditor => ("JSON Editor", "Random Small Apps · Raw document"),
    };

    let mut trailing = row![];
    if let Some(email) = &state.auth.signed_in_email {
        trailing = trailing.push(text(email.clone()).size(11).color(t.text_secondary));
    } else {
        trailing = trailing.push(
            text("Sign in to load your data")
                .size(11)
                .color(t.text_secondary),
        );
    }
    let toolbar = chrome::top_toolbar(
        title,
        Some(subtitle),
        trailing.into(),
        Message::DragWindow,
        state.dark,
    );

    let content: Element<'_, Message> = match state.tab {
        SmallTab::Launcher => launcher_view(state, t),
        SmallTab::Gear | SmallTab::JsonEditor => {
            if !state.auth.is_ready() {
                let (t_title, prompt) = match state.tab {
                    SmallTab::Gear => ("燕云十六声 · 装备词条", "Sign in to track your gear."),
                    _ => ("JSON Editor", "Sign in to edit app data."),
                };
                state
                    .auth
                    .view(
                        state.dark,
                        t_title,
                        prompt,
                        "This app is restricted to its owner.",
                    )
                    .map(Message::Auth)
            } else {
                let body: Element<'_, Message> = match state.tab {
                    SmallTab::Gear => state.gear.view(state.dark).map(Message::Gear),
                    SmallTab::JsonEditor => {
                        json_editor::view(&state.json, state.dark).map(Message::Json)
                    }
                    SmallTab::Launcher => launcher_view(state, t),
                };
                let centered = container(container(body).max_width(1160.0).width(Length::Fill))
                    .width(Length::Fill)
                    .center_x(Length::Fill);
                scrollable(centered)
                    .id("small-apps-scroll")
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(move |_, s| theme::scrollable_style(state.dark, s))
                    .into()
            }
        }
    };

    let base: Element<'_, Message> = container(
        column![toolbar, content]
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_| theme::window_container(state.dark))
    .into();

    if state.gear.confirm_delete_set {
        let name = state
            .gear
            .draft
            .as_ref()
            .map(|d| sam_desktop_core::wwm::types::active_set(d).name.clone())
            .unwrap_or_default();
        return widgets::confirm_overlay(
            base,
            "删除配装",
            &format!("删除配装「{name}」？装备本身不会被删除。"),
            "删除",
            true,
            Message::Gear(gear::GearMsg::CancelConfirm),
            Message::Gear(gear::GearMsg::ConfirmDeleteSet),
            state.dark,
        );
    }
    base
}

fn launcher_view(state: &State, t: theme::Tokens) -> Element<'_, Message> {
    let card1 = launcher_card(
        ICON_WWM,
        "燕云十六声 · 装备词条",
        "设定目标配装，记录每件装备的词条，计算毕业率并与目标配装对比。",
        SmallTab::Gear,
        state.dark,
        t,
    );
    let card2 = launcher_card(
        ICON_JSON,
        "JSON Editor",
        "Manually edit any small app's saved JSON document.",
        SmallTab::JsonEditor,
        state.dark,
        t,
    );

    let inner = container(
        column![
            text("Random Small Apps").size(26).font(theme::font(Weight::Bold)).color(t.text_primary),
            text("Small personal tools. Each one keeps its whole state as a single JSON document per account — sign in from the app itself to load yours.")
                .size(13)
                .color(t.text_secondary)
                .wrapping(text::Wrapping::Word),
            row![card1, card2].width(Length::Fill).spacing(16),
        ]
        .spacing(18),
    )
    .max_width(960.0)
    .width(Length::Fill);

    container(inner)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .padding(Padding {
            top: 48.0,
            right: 32.0,
            bottom: 32.0,
            left: 32.0,
        })
        .style(move |_| theme::content_container(state.dark))
        .into()
}

fn launcher_button_style(
    dark: bool,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let mut s = theme::card(dark);
    let mut b = iced::widget::button::Style {
        text_color: theme::tokens(dark).text_primary,
        background: s.background.take(),
        border: s.border,
        shadow: s.shadow,
        snap: true,
    };
    if matches!(status, iced::widget::button::Status::Hovered) {
        b.border.color = theme::tokens(dark).accent;
    }
    b
}

fn launcher_card<'a>(
    icon_bytes: &'static [u8],
    title: &str,
    tagline: &str,
    tab: SmallTab,
    dark: bool,
    t: theme::Tokens,
) -> Element<'a, Message> {
    let icon = iced::widget::svg(iced::widget::svg::Handle::from_memory(icon_bytes))
        .width(Length::Fixed(52.0))
        .height(Length::Fixed(52.0));
    button(
        row![
            icon,
            column![
                text(title.to_string())
                    .size(16)
                    .font(theme::font(Weight::Semibold))
                    .color(t.text_primary),
                text(tagline.to_string())
                    .size(12)
                    .color(t.text_secondary)
                    .wrapping(text::Wrapping::Word),
            ]
            .spacing(6)
            .width(Length::Fill),
        ]
        .spacing(14)
        .width(Length::Fill),
    )
    .style(move |_, status| launcher_button_style(dark, status))
    .padding(20)
    .width(Length::Fill)
    .on_press(Message::SelectTab(tab))
    .into()
}
