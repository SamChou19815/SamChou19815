use std::path::PathBuf;
use std::sync::Arc;

use chrono::{Datelike, NaiveDate};
use iced::border::Border;
use iced::font::Weight;
use iced::keyboard::{self, Key};
use iced::widget::{button, column, container, row, scrollable, text, text_input};
use iced::{
    keyboard::key::Named, window, Alignment, Color, Element, Length, Padding, Subscription, Task,
};
use sam_desktop_core::auth::{AccessPolicy, AuthMsg, AuthState};
use sam_desktop_core::date::{format_date, format_long_date, parse_date};
use sam_desktop_core::in_canada::{
    build_stops, compute_progress, count_days_in_canada, last_recorded_day,
    normalize_missing_lines, parse_travel_days, project_eligibility, DayCounts, Stop, TravelDays,
    PRE_PR_CREDIT_CAP, TARGET_DAYS, WINDOW_YEARS,
};
use sam_desktop_core::menu::{install_native_menu, MenuActionSpec};
use sam_desktop_core::multiline::native_editor;
use sam_desktop_core::supabase::Supabase;
use sam_desktop_core::theme::{self, BannerKind, Tokens};
use sam_desktop_core::widgets;
use serde_json::{json, Value};

use crate::chrome;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewTab {
    Counter,
    TravelEditor,
}

#[derive(Debug, Clone)]
pub enum Message {
    Auth(AuthMsg),
    Loaded(Result<(String, String), String>),
    DraftPrDate(String),
    ClearPrDate,
    DraftText(String),
    DiscardDraft,
    Save,
    Saved(Result<(), String>),
    Reload,
    SelectTab(ViewTab),
    SelectStop(String),
    ClearBanner(u64),
    DarkMode(bool),
    MenuEvents(Vec<String>),
    KeyPressed(Key, keyboard::Modifiers),
    WindowOpened(window::Id),
    DragWindow,
    CloseRequested,
    TickClock,
    RequestScreenshot,
    ScreenshotReady(Arc<window::Screenshot>),
}

pub struct State {
    pub auth: AuthState,
    pub dark: bool,
    pub tab: ViewTab,
    loading_data: bool,
    data_error: Option<String>,
    today: NaiveDate,
    saved_text: String,
    draft_text: String,
    saved_pr_date: String,
    draft_pr_date: String,
    travel_key: String,
    saving: bool,
    banner: Option<(BannerKind, String)>,
    banner_gen: u64,
    pub main_id: Option<window::Id>,
    pub embedded: bool,
    menu_installed: bool,
    screenshot_path: Option<PathBuf>,
    screenshot_done: bool,
}

impl State {
    fn dirty(&self) -> bool {
        self.draft_text != self.saved_text || self.draft_pr_date != self.saved_pr_date
    }

    fn pr_date(&self) -> Option<NaiveDate> {
        parse_date(&self.saved_pr_date)
    }

    fn as_of_and_travelling(&self) -> (NaiveDate, bool) {
        let stops = build_stops(
            self.today,
            self.pr_date(),
            &parse_travel_days(&self.saved_text).away,
        );
        let found = stops
            .iter()
            .find(|s| s.key == self.travel_key)
            .and_then(|s| s.date);
        match found {
            Some(d) => (d, self.travel_key != "today"),
            None => (self.today, false),
        }
    }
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
        "https://developersam.com/in-canada",
    );
    let screenshot_path = parse_screenshot_arg();
    (
        State {
            auth,
            dark,
            tab: ViewTab::Counter,
            loading_data: false,
            data_error: None,
            today: sam_desktop_core::date::today(),
            saved_text: String::new(),
            draft_text: String::new(),
            saved_pr_date: String::new(),
            draft_pr_date: String::new(),
            travel_key: "today".to_string(),
            saving: false,
            banner: None,
            banner_gen: 0,
            main_id: None,
            embedded: false,
            menu_installed: false,
            screenshot_path,
            screenshot_done: false,
        },
        auth_task.map(Message::Auth),
    )
}

fn load_data(client: &Supabase) -> Task<Message> {
    let client = client.clone();
    Task::perform(
        async move {
            let uid = client.user_id().await;
            let rows: Vec<Value> = client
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
        },
        Message::Loaded,
    )
}

pub fn update(state: &mut State, message: Message) -> Task<Message> {
    if !state.menu_installed && !state.embedded {
        state.menu_installed = true;
        install_native_menu(
            "In-Canada",
            chrome::common_file_menu("Save"),
            vec![
                MenuActionSpec::new("nav.counter", "Counter", Some("Cmd+1")),
                MenuActionSpec::new("nav.travel", "Travel & PR Dates", Some("Cmd+2")),
                MenuActionSpec::new("nav.today", "Back to Today", Some("Cmd+T")),
            ],
            Vec::new(),
        );
    }
    match message {
        Message::Auth(m) => {
            let was_ready = state.auth.is_ready();
            let t = state.auth.update(m).map(Message::Auth);
            if !was_ready && state.auth.is_ready() {
                state.loading_data = true;
                state.data_error = None;
                if let Some(c) = state.auth.client.clone() {
                    return Task::batch(vec![t, load_data(&c)]);
                }
            }
            t
        }
        Message::Loaded(Ok((text, pr))) => {
            state.loading_data = false;
            state.data_error = None;
            state.saved_text = text.clone();
            state.draft_text = text.clone();
            state.saved_pr_date = pr.clone();
            state.draft_pr_date = pr;
            Task::none()
        }
        Message::Loaded(Err(e)) => {
            state.loading_data = false;
            state.data_error = Some(e);
            Task::none()
        }
        Message::DraftPrDate(v) => {
            state.draft_pr_date = v;
            Task::none()
        }
        Message::ClearPrDate => {
            state.draft_pr_date.clear();
            Task::none()
        }
        Message::DraftText(v) => {
            state.draft_text = v;
            Task::none()
        }
        Message::DiscardDraft => {
            state.draft_text = state.saved_text.clone();
            state.draft_pr_date = state.saved_pr_date.clone();
            Task::none()
        }
        Message::Save => save_task(state),
        Message::Saved(Ok(())) => {
            state.saving = false;
            let normalized = normalize_missing_lines(&state.draft_text);
            state.saved_text = normalized.clone();
            state.draft_text = normalized;
            state.saved_pr_date = state.draft_pr_date.trim().to_string();
            state.draft_pr_date = state.saved_pr_date.clone();
            show_banner(state, BannerKind::Success, "Saved.")
        }
        Message::Saved(Err(e)) => {
            state.saving = false;
            state.banner = Some((BannerKind::Error, e));
            Task::none()
        }
        Message::Reload => {
            if let Some(c) = state.auth.client.clone() {
                state.loading_data = true;
                state.data_error = None;
                return load_data(&c);
            }
            Task::none()
        }
        Message::SelectTab(t) => {
            state.tab = t;
            Task::none()
        }
        Message::SelectStop(key) => {
            state.travel_key = key;
            Task::none()
        }
        Message::ClearBanner(gen) => {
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
                    "app.save" => tasks.push(update(state, Message::Save)),
                    "app.reload" => tasks.push(update(state, Message::Reload)),
                    "nav.counter" => state.tab = ViewTab::Counter,
                    "nav.travel" => state.tab = ViewTab::TravelEditor,
                    "nav.today" => state.travel_key = "today".to_string(),
                    _ => {}
                }
            }
            Task::batch(tasks)
        }
        Message::KeyPressed(key, mods) => {
            if mods.command() {
                if let Key::Character(c) = &key {
                    match c.to_lowercase().as_str() {
                        "s" => return update(state, Message::Save),
                        "r" => return update(state, Message::Reload),
                        "1" => state.tab = ViewTab::Counter,
                        "2" => state.tab = ViewTab::TravelEditor,
                        _ => {}
                    }
                }
            } else if matches!(key, Key::Named(Named::Escape)) {
                state.travel_key = "today".to_string();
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
        Message::TickClock => {
            let now = sam_desktop_core::date::today();
            if now != state.today {
                state.today = now;
            }
            Task::none()
        }
        Message::RequestScreenshot => {
            if state.embedded {
                return Task::none();
            }
            if state.screenshot_done {
                return Task::none();
            }
            if let Some(id) = state.main_id {
                state.screenshot_done = true;
                return chrome::capture_task(id).map(|s| Message::ScreenshotReady(Arc::new(s)));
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

fn save_task(state: &mut State) -> Task<Message> {
    if !state.dirty() || state.saving || state.loading_data {
        return Task::none();
    }
    let Some(client) = state.auth.client.clone() else {
        return Task::none();
    };
    let normalized = normalize_missing_lines(&state.draft_text);
    let pr = if state.draft_pr_date.trim().is_empty() {
        None
    } else {
        Some(state.draft_pr_date.trim().to_string())
    };
    state.saving = true;
    state.banner = None;
    Task::perform(
        async move {
            let uid = client.user_id().await;
            let body = json!({
                "user_id": uid,
                "missing_days": normalized,
                "pr_date": pr,
                "updated_at": chrono::Utc::now().to_rfc3339(),
            });
            client
                .upsert("in_canada", &body, "user_id")
                .await
                .map_err(|e| e.to_string())
        },
        Message::Saved,
    )
}

fn show_banner(state: &mut State, kind: BannerKind, msg: &str) -> Task<Message> {
    state.banner_gen += 1;
    let gen = state.banner_gen;
    state.banner = Some((kind, msg.to_string()));
    Task::perform(
        async move {
            tokio::time::sleep(std::time::Duration::from_secs(4)).await;
            gen
        },
        Message::ClearBanner,
    )
}

pub fn local_subscription(_state: &State) -> Subscription<Message> {
    iced::time::every(std::time::Duration::from_secs(30)).map(|_| Message::TickClock)
}

pub fn view_main(state: &State) -> Element<'_, Message> {
    if !state.auth.is_ready() {
        return state
            .auth
            .view(
                state.dark,
                "In-Canada",
                "Sign in to view the counter.",
                "This app is restricted to its owner.",
            )
            .map(Message::Auth);
    }

    let t = theme::tokens(state.dark);
    let mut trailing = row![].spacing(10);
    if state.dirty() {
        trailing = trailing.push(text("Unsaved changes").size(12).color(t.text_secondary));
    }
    trailing = trailing.push(
        button(
            text(if state.saving { "Saving…" } else { "Save" })
                .size(12)
                .font(theme::font(Weight::Semibold)),
        )
        .style(move |_, s| theme::primary_button(state.dark, s))
        .padding([5, 14])
        .on_press_maybe(if state.saving || !state.dirty() || state.loading_data {
            None
        } else {
            Some(Message::Save)
        }),
    );
    let tab_label = match state.tab {
        ViewTab::Counter => "Counter",
        ViewTab::TravelEditor => "Travel & PR Dates",
    };
    let toolbar = chrome::top_toolbar(
        "In-Canada",
        Some(&format!(
            "{tab_label} · {}",
            state.auth.signed_in_email.clone().unwrap_or_default()
        )),
        trailing.into(),
        Message::DragWindow,
        state.dark,
    );

    let main_content: Element<'_, Message> =
        if state.loading_data && state.saved_text.is_empty() && state.saved_pr_date.is_empty() {
            container(text("Loading…").size(14).color(t.text_secondary))
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .into()
        } else if let Some(err) = &state.data_error {
            container(
                column![
                    text("Could not load data")
                        .size(16)
                        .font(theme::font(Weight::Semibold))
                        .color(t.text_primary),
                    widgets::banner(err, BannerKind::Error, state.dark),
                    button(text("Retry").size(13))
                        .style(move |_, s| theme::push_button(state.dark, s))
                        .padding([6, 14])
                        .on_press(Message::Reload),
                ]
                .spacing(12)
                .max_width(480.0),
            )
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
        } else {
            let body: Element<'_, Message> = match state.tab {
                ViewTab::Counter => counter_view(state, t),
                ViewTab::TravelEditor => travel_editor_view(state, t),
            };
            let inner = container(body).max_width(1060.0).width(Length::Fill);
            let centered = container(inner)
                .width(Length::Fill)
                .center_x(Length::Fill)
                .padding(Padding {
                    top: 24.0,
                    right: 24.0,
                    bottom: 40.0,
                    left: 24.0,
                });
            scrollable(centered)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_, s| theme::scrollable_style(state.dark, s))
                .into()
        };

    let mut right_items = column![toolbar];
    if let Some((kind, msg)) = &state.banner {
        right_items = right_items.push(container(widgets::banner(msg, *kind, state.dark)).padding(
            Padding {
                top: 10.0,
                right: 24.0,
                bottom: 0.0,
                left: 24.0,
            },
        ));
    }
    right_items = right_items.push(main_content);
    container(right_items.height(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| theme::window_container(state.dark))
        .into()
}

fn counter_view(state: &State, t: Tokens) -> Element<'_, Message> {
    let days = parse_travel_days(&state.saved_text);
    let pr = state.pr_date();
    let (as_of, travelling) = state.as_of_and_travelling();
    let progress = compute_progress(as_of, pr, &days.away);
    let eligible = project_eligibility(as_of, pr, &days.away);
    let stats = count_days_in_canada(as_of, &days.away);
    let stops = build_stops(state.today, pr, &days.away);

    let eyebrow = if travelling {
        format!("IN-CANADA DAYS COUNTER · AS OF {}", format_date(as_of))
    } else {
        "IN-CANADA DAYS COUNTER".to_string()
    };

    let hero_left = column![
        text(eyebrow)
            .size(11)
            .font(theme::font(Weight::Semibold))
            .color(if travelling {
                Color::from_rgb8(0x93, 0xc5, 0xfd)
            } else {
                theme::SLATE_HERO_MUTED
            }),
        row![
            row![
                text(format!("{:.2}", progress.percent))
                    .size(60)
                    .font(theme::font(Weight::Bold))
                    .color(Color::WHITE),
                text("%")
                    .size(30)
                    .font(theme::font(Weight::Bold))
                    .color(Color::from_rgb8(0x94, 0xa3, 0xb8)),
            ]
            .spacing(3)
            .align_y(Alignment::End),
            text("toward citizenship")
                .size(17)
                .color(theme::SLATE_HERO_MUTED),
        ]
        .spacing(14)
        .align_y(Alignment::End),
        text(format!(
            "{} of {} days credited · {} to go",
            chrome::fmt_int(progress.total),
            chrome::fmt_int(TARGET_DAYS),
            chrome::fmt_int(progress.remaining)
        ))
        .size(14)
        .color(theme::SLATE_HERO_TEXT),
    ]
    .spacing(10);

    let already_eligible = eligible.is_some_and(|e| e <= as_of);
    let hero_right = column![
        text(if already_eligible {
            "STATUS"
        } else {
            "PROJECTED ELIGIBILITY"
        })
        .size(11)
        .font(theme::font(Weight::Semibold))
        .color(theme::SLATE_HERO_MUTED),
        text(if already_eligible {
            "Eligible now".to_string()
        } else {
            eligible.map(format_date).unwrap_or_else(|| "—".to_string())
        })
        .size(26)
        .font(theme::font(Weight::Semibold))
        .color(Color::WHITE),
        text(format!(
            "Counting since {}",
            format_long_date(sam_desktop_core::in_canada::start_date())
        ))
        .size(12)
        .color(theme::SLATE_HERO_MUTED),
    ]
    .spacing(6);

    let mut legend_row = row![legend_swatch(
        format!(
            "Pre-PR credit — {} days at ½, capped at {PRE_PR_CREDIT_CAP}",
            chrome::fmt_int(progress.pre_pr_days)
        ),
        Color::from_rgb8(0x60, 0xa5, 0xfa),
        Some(Color::from_rgb8(0x94, 0xa3, 0xb8))
    ),]
    .spacing(20);
    if !state.saved_pr_date.is_empty() {
        legend_row = legend_row.push(legend_swatch(
            format!(
                "Days as a PR — {} at full rate",
                chrome::fmt_int(progress.pr_days)
            ),
            Color::from_rgb8(0x34, 0xd3, 0x99),
            Some(Color::from_rgb8(0x94, 0xa3, 0xb8)),
        ));
    }

    let pre_pct = (progress.pre_pr_credit as f32 / TARGET_DAYS as f32).min(1.0);
    let pr_pct = (1.0 - pre_pct).min(progress.pr_days as f32 / TARGET_DAYS as f32);
    let hero_bar = widgets::stacked_two_tone_bar(
        pre_pct,
        pr_pct,
        Color::from_rgb8(0x60, 0xa5, 0xfa),
        Color::from_rgb8(0x34, 0xd3, 0x99),
        Color::from_rgba(1.0, 1.0, 1.0, 0.1),
        12.0,
    );

    let hero = container(column![
        container(
            row![hero_left.width(Length::Fill), hero_right]
                .spacing(24)
                .align_y(Alignment::End)
        )
        .padding(Padding {
            top: 28.0,
            right: 28.0,
            bottom: 20.0,
            left: 28.0
        }),
        container(legend_row).padding(Padding {
            top: 0.0,
            right: 28.0,
            bottom: 22.0,
            left: 28.0
        }),
        hero_bar,
    ])
    .width(Length::Fill)
    .style(|_| theme::hero_bg());

    let mut tt_col = column![text("TIME TRAVEL")
        .size(11)
        .font(theme::font(Weight::Semibold))
        .color(t.text_secondary)]
    .spacing(8);
    let selected_key = if travelling {
        state.travel_key.as_str()
    } else {
        "today"
    };
    for chunk in stops.chunks(5) {
        let mut r = row![].spacing(8);
        for stop in chunk {
            r = r.push(stop_button(stop, selected_key, state.today, state.dark));
        }
        tt_col = tt_col.push(r);
    }

    let rule_text = format!(
        "{} days of physical presence in the last {WINDOW_YEARS} years. Days before permanent residency count as half a day each, up to {PRE_PR_CREDIT_CAP} days of credit; days from the PR date onward count in full. {}",
        chrome::fmt_int(TARGET_DAYS),
        if state.saved_pr_date.is_empty() {
            format!("Without a PR date every tracked day counts as half a day, so the total is capped at {PRE_PR_CREDIT_CAP} — set the date in Travel & PR Dates to count full days.")
        } else {
            "The projected date assumes you stay in Canada from now on, apart from any planned days away listed below.".to_string()
        }
    );

    let stats_card = widgets::card(
        calendar_and_stats(&stats, as_of, &days, &state.saved_pr_date, state.dark, t),
        state.dark,
    );

    column![
        hero,
        tt_col,
        text(rule_text)
            .size(13)
            .color(t.text_secondary)
            .wrapping(text::Wrapping::Word)
            .line_height(1.45),
        stats_card,
    ]
    .spacing(22)
    .into()
}

fn calendar_and_stats<'a>(
    stats: &DayCounts,
    as_of: NaiveDate,
    days: &TravelDays,
    pr_date_str: &str,
    dark: bool,
    t: Tokens,
) -> Element<'a, Message> {
    let mut r = row![
        stat_box("Days in Canada", chrome::fmt_int(stats.days_in_canada), t),
        stat_box("Days away", chrome::fmt_int(stats.missing_days_count), t),
        stat_box("Total days", chrome::fmt_int(stats.total_days), t),
    ]
    .spacing(36);
    if stats.planned_away_count > 0 {
        r = r.push(stat_box(
            "Planned days away",
            chrome::fmt_int(stats.planned_away_count),
            t,
        ));
    }
    column![
        r,
        widgets::hr(dark),
        calendar_view(as_of, days, pr_date_str, dark, t),
    ]
    .spacing(18)
    .into()
}

fn calendar_view<'a>(
    today: NaiveDate,
    travel: &TravelDays,
    pr_date_str: &str,
    dark: bool,
    t: Tokens,
) -> Element<'a, Message> {
    let last_planned = last_recorded_day(travel);
    let end = last_planned.filter(|d| *d > today).unwrap_or(today);
    let start = sam_desktop_core::in_canada::start_date();
    let months = months_in_range(start, end);
    let has_planned = last_planned.is_some_and(|d| d > today);

    let mut legend = row![
        legend_swatch(
            "In Canada".into(),
            Color::from_rgb8(0x4a, 0xde, 0x80),
            Some(t.text_secondary)
        ),
        legend_swatch(
            "Departure / arrival".into(),
            Color::from_rgb8(0x84, 0xcc, 0x16),
            Some(t.text_secondary)
        ),
        legend_swatch(
            "Outside Canada".into(),
            Color::from_rgb8(0xf8, 0x71, 0x71),
            Some(t.text_secondary)
        ),
    ]
    .spacing(14);
    if has_planned {
        legend = legend.push(outlined_legend(
            "Planned away".into(),
            Color::from_rgb8(0xf8, 0x71, 0x71),
            dark,
        ));
    }
    if !pr_date_str.is_empty() {
        legend = legend.push(outlined_legend("Became a PR".into(), t.accent, dark));
    }

    let mut cal_col = column![
        text("Calendar View")
            .size(13)
            .font(theme::font(Weight::Semibold))
            .color(t.text_primary),
        legend,
    ]
    .spacing(12);

    for chunk in months.chunks(4) {
        let mut r = row![].spacing(18);
        for &(y, m) in chunk {
            r = r.push(month_calendar(y, m, today, travel, pr_date_str, dark, t));
        }
        cal_col = cal_col.push(r);
    }
    cal_col.into()
}

fn months_in_range(start: NaiveDate, end: NaiveDate) -> Vec<(i32, u32)> {
    let mut out = Vec::new();
    let mut y = start.year();
    let mut m = start.month();
    while (y, m) <= (end.year(), end.month()) {
        out.push((y, m));
        if m == 12 {
            y += 1;
            m = 1;
        } else {
            m += 1;
        }
    }
    out
}

fn month_calendar<'a>(
    year: i32,
    month: u32,
    today: NaiveDate,
    travel: &TravelDays,
    pr_date_str: &str,
    _dark: bool,
    t: Tokens,
) -> Element<'a, Message> {
    let month_name = match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    };
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(today);
    let days_in_month = sam_desktop_core::date::end_of_month(first).day();
    let start_weekday = first.weekday().num_days_from_sunday();

    let mut slots: Vec<Option<u32>> = (0..start_weekday).map(|_| None).collect();
    for day in 1..=days_in_month {
        slots.push(Some(day));
    }
    while !slots.len().is_multiple_of(7) {
        slots.push(None);
    }
    let mut week_rows: Vec<Element<'_, Message>> = Vec::new();
    for chunk in slots.chunks(7) {
        let mut r = row![].spacing(1);
        for slot in chunk {
            r = r.push(day_cell(*slot, year, month, today, travel, pr_date_str, t));
        }
        week_rows.push(r.into());
    }
    let weekdays = row![
        weekday_hdr("S", t),
        weekday_hdr("M", t),
        weekday_hdr("T", t),
        weekday_hdr("W", t),
        weekday_hdr("T", t),
        weekday_hdr("F", t),
        weekday_hdr("S", t),
    ]
    .spacing(1);

    column![
        text(format!("{month_name} {year}"))
            .size(11)
            .font(theme::font(Weight::Medium))
            .color(t.text_secondary),
        weekdays,
        column(week_rows).spacing(1),
    ]
    .spacing(2)
    .into()
}

fn day_cell<'a>(
    day: Option<u32>,
    year: i32,
    month: u32,
    today: NaiveDate,
    travel: &TravelDays,
    pr_date_str: &str,
    t: Tokens,
) -> Element<'a, Message> {
    let Some(day) = day else {
        return cell_box(None, t.text_tertiary, None, None, false, t.accent);
    };
    let date = NaiveDate::from_ymd_opt(year, month, day).unwrap_or(today);
    let is_away = travel.away.contains(&date);
    let is_travel = travel.travel.contains(&date);
    let is_future = date > today;
    let start_date = sam_desktop_core::in_canada::start_date();
    let (bg_c, fg_c, border_c) = if date < start_date {
        (None, t.text_tertiary, None)
    } else if is_future {
        if is_away {
            (
                None,
                Color::from_rgb8(0xef, 0x44, 0x44),
                Some(Color::from_rgb8(0xf8, 0x71, 0x71)),
            )
        } else if is_travel {
            (
                None,
                Color::from_rgb8(0x65, 0xa3, 0x0d),
                Some(Color::from_rgb8(0x84, 0xcc, 0x16)),
            )
        } else {
            (None, t.text_tertiary, None)
        }
    } else if is_away {
        (Some(Color::from_rgb8(0xf8, 0x71, 0x71)), Color::WHITE, None)
    } else if is_travel {
        (Some(Color::from_rgb8(0x84, 0xcc, 0x16)), Color::WHITE, None)
    } else {
        (Some(Color::from_rgb8(0x4a, 0xde, 0x80)), Color::WHITE, None)
    };
    let is_pr = format_date(date) == pr_date_str;
    cell_box(Some(day as i64), fg_c, bg_c, border_c, is_pr, t.accent)
}

fn weekday_hdr(s: &str, t: Tokens) -> Element<'static, Message> {
    text(s.to_string())
        .size(9)
        .color(t.text_tertiary)
        .width(Length::Fixed(20.0))
        .align_x(iced::alignment::Horizontal::Center)
        .into()
}

fn cell_box<'a>(
    day: Option<i64>,
    fg: Color,
    bg_c: Option<Color>,
    border_c: Option<Color>,
    is_pr: bool,
    accent: Color,
) -> Element<'a, Message> {
    let inner = container(if let Some(d) = day {
        text(d.to_string()).size(9).color(fg)
    } else {
        text("").size(9)
    })
    .width(Length::Fixed(20.0))
    .height(Length::Fixed(20.0))
    .center_x(Length::Fixed(20.0))
    .center_y(Length::Fixed(20.0))
    .style(move |_| container::Style {
        background: bg_c.map(Into::into),
        border: Border {
            color: border_c.unwrap_or(Color::TRANSPARENT),
            width: if border_c.is_some() { 1.0 } else { 0.0 },
            radius: theme::rounded(4.0),
        },
        ..Default::default()
    });
    if is_pr {
        return container(inner)
            .padding(1.5)
            .style(move |_| container::Style {
                background: Some(accent.into()),
                border: Border {
                    radius: theme::rounded(5.0),
                    ..Default::default()
                },
                ..Default::default()
            })
            .into();
    }
    inner.into()
}

fn legend_swatch<'a>(
    label: String,
    color: Color,
    text_color: Option<Color>,
) -> Element<'a, Message> {
    let mut txt = text(label).size(11);
    if let Some(c) = text_color {
        txt = txt.color(c);
    }
    row![
        container(text(""))
            .width(10)
            .height(10)
            .style(move |_| container::Style {
                background: Some(color.into()),
                border: Border {
                    radius: theme::rounded(3.0),
                    ..Default::default()
                },
                ..Default::default()
            }),
        txt,
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}

fn outlined_legend<'a>(label: String, color: Color, dark: bool) -> Element<'a, Message> {
    row![
        container(text(""))
            .width(10)
            .height(10)
            .style(move |_| container::Style {
                border: Border {
                    color,
                    width: 1.5,
                    radius: theme::rounded(3.0)
                },
                ..Default::default()
            }),
        text(label)
            .size(11)
            .color(theme::tokens(dark).text_secondary),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}

fn stat_box(label: &str, value: String, t: Tokens) -> Element<'_, Message> {
    column![
        text(value)
            .size(30)
            .font(theme::font(Weight::Bold))
            .color(Color::from_rgb8(0x3b, 0x82, 0xf6)),
        text(label.to_string()).size(12).color(t.text_secondary),
    ]
    .spacing(4)
    .into()
}

fn stop_button<'a>(
    stop: &Stop,
    selected_key: &str,
    today: NaiveDate,
    dark: bool,
) -> Element<'a, Message> {
    let selected = stop.key == selected_key;
    let reachable = stop.date.is_some();
    let future = stop.date.is_some_and(|d| d > today);
    let c = container(
        column![
            text(stop.label.clone())
                .size(12)
                .font(theme::font(Weight::Semibold)),
            text(
                stop.date
                    .map(format_date)
                    .unwrap_or_else(|| "Out of reach".to_string())
            )
            .size(10)
            .color(if selected {
                Color::from_rgba(1.0, 1.0, 1.0, 0.85)
            } else {
                theme::tokens(dark).text_secondary
            }),
        ]
        .spacing(2),
    )
    .width(Length::Fixed(124.0));

    button(c)
        .style(move |_, s| theme::chip_button(dark, selected, future, s))
        .padding(Padding {
            top: 5.0,
            right: 9.0,
            bottom: 5.0,
            left: 9.0,
        })
        .on_press_maybe(if reachable {
            Some(Message::SelectStop(stop.key.clone()))
        } else {
            None
        })
        .into()
}

fn travel_editor_view(state: &State, t: Tokens) -> Element<'_, Message> {
    let pr_section = column![
        text("Permanent resident since").size(15).font(theme::font(Weight::Semibold)).color(t.text_primary),
        text("The date you became a permanent resident. Days before it count as half a day toward citizenship; days from it onward count in full.").size(12).color(t.text_secondary).wrapping(text::Wrapping::Word),
        row![
            text_input("YYYY-MM-DD", &state.draft_pr_date)
                .on_input(Message::DraftPrDate)
                .style(move |_, s| theme::text_input_style(state.dark, s))
                .padding(8)
                .size(13)
                .width(Length::Fixed(170.0)),
            button(text("Clear").size(12))
                .style(move |_, s| theme::link_button(state.dark, s))
                .padding([5, 10])
                .on_press_maybe(if state.draft_pr_date.is_empty() { None } else { Some(Message::ClearPrDate) }),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ]
    .spacing(10);

    let editor = native_editor(
        &state.draft_text,
        "2025-03-14 (D)\n2025-03-15\n2025-03-16 (A)",
        240.0,
        state.dark,
        Message::DraftText,
    );

    let travel_card = widgets::card(
        column![
            text("Days outside Canada").size(15).font(theme::font(Weight::Semibold)).color(t.text_primary),
            text("One date per line in YYYY-MM-DD format. These days are subtracted from the counter; future dates are planned trips, which push back the projected eligibility date. Mark the day you left with (D) and the day you came back with (A), e.g. 2025-03-14 (D): any part of a day spent in Canada counts as a full day, so these still count as in Canada.")
                .size(12)
                .color(t.text_secondary)
                .wrapping(text::Wrapping::Word),
            editor,
            row![
                text(if state.dirty() { "Unsaved changes" } else { "All changes saved" }).size(12).color(t.text_secondary),
                iced::widget::Space::new().width(Length::Fill),
                button(text("Discard").size(13))
                    .style(move |_, s| theme::push_button(state.dark, s))
                    .padding([6, 14])
                    .on_press_maybe(if state.dirty() { Some(Message::DiscardDraft) } else { None }),
                button(text(if state.saving { "Saving…" } else { "Save" }).size(13).font(theme::font(Weight::Semibold)))
                    .style(move |_, s| theme::primary_button(state.dark, s))
                    .padding([6, 18])
                    .on_press_maybe(if state.dirty() && !state.saving { Some(Message::Save) } else { None }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(14),
        state.dark,
    );

    column![widgets::card(pr_section, state.dark), travel_card]
        .spacing(20)
        .into()
}
