//! Unified native macOS mega app combining In-Canada, Budget, and all Random
//! Small Apps in one pure-Rust window with one AppKit menu bar and source list.

use std::path::PathBuf;
use std::sync::Arc;

use iced::keyboard::{self, key::Named, Key};
use iced::widget::{column, container, row, text};
use iced::{event, window, Element, Event, Length, Padding, Subscription, Task};
use sam_desktop_core::auth::AuthMsg;
use sam_desktop_core::menu::{install_native_menu, menu_poll_subscription, MenuActionSpec};
use sam_desktop_core::theme::{self};

use crate::{budget, chrome, in_canada, small_apps};

const ICON_PNG: &[u8] =
    include_bytes!("../../../packages/www/public/app-icons/random-small-apps-512.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    InCanada,
    Budget,
    SmallApps,
}

#[derive(Debug, Clone)]
enum Message {
    Ic(in_canada::Message),
    Budget(budget::Message),
    Rsa(small_apps::Message),
    NavInCanada(in_canada::ViewTab),
    NavBudget(budget::BudgetTab),
    NavSmallApps(small_apps::SmallTab),
    NextGroup { back: bool },
    SignOutAll,
    DarkMode(bool),
    WindowOpened(window::Id),
    MenuEvents(Vec<String>),
    KeyPressed(Key, keyboard::Modifiers),
    CloseRequested,
    RequestScreenshot,
    ScreenshotReady(Arc<window::Screenshot>),
}

struct State {
    dark: bool,
    group: Group,
    ic: in_canada::State,
    budget: budget::State,
    rsa: small_apps::State,
    main_id: Option<window::Id>,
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

fn arg_value(flag: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
        .or_else(|| {
            args.iter()
                .find_map(|a| a.strip_prefix(&format!("{flag}=")).map(str::to_string))
        })
}

fn boot() -> (State, Task<Message>) {
    let dark = match std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
    {
        Ok(out) => String::from_utf8_lossy(&out.stdout).trim() == "Dark",
        Err(_) => false,
    };
    let (ic, ic_task) = in_canada::boot_embedded();
    let (budget_s, b_task) = budget::boot_embedded();
    let (rsa, r_task) = small_apps::boot_embedded();

    let group = match arg_value("--section").as_deref() {
        Some("budget") => Group::Budget,
        Some("smallapps") | Some("random") => Group::SmallApps,
        _ => Group::InCanada,
    };

    let mut state = State {
        dark,
        group,
        ic,
        budget: budget_s,
        rsa,
        main_id: None,
        menu_installed: false,
        screenshot_path: parse_screenshot_arg(),
        screenshot_done: false,
    };

    let mut tasks = vec![
        ic_task.map(Message::Ic),
        b_task.map(Message::Budget),
        r_task.map(Message::Rsa),
        iced::system::theme().map(|m| Message::DarkMode(matches!(m, iced::theme::Mode::Dark))),
    ];

    // Optional initial sub-tab selection (also used by screenshot tests).
    if let Some(tab_arg) = arg_value("--tab") {
        match group {
            Group::InCanada => {
                let vt = if matches!(tab_arg.as_str(), "travel" | "editor") {
                    in_canada::ViewTab::TravelEditor
                } else {
                    in_canada::ViewTab::Counter
                };
                let t = in_canada::update(&mut state.ic, in_canada::Message::SelectTab(vt));
                tasks.push(t.map(Message::Ic));
            }
            Group::Budget => {
                let bt = match tab_arg.as_str() {
                    "expenses" => Some(budget::BudgetTab::Expenses),
                    "income" => Some(budget::BudgetTab::Income),
                    "investments" => Some(budget::BudgetTab::Investments),
                    "fire" => Some(budget::BudgetTab::Fire),
                    "dashboard" => Some(budget::BudgetTab::Dashboard),
                    _ => None,
                };
                if let Some(bt) = bt {
                    let t = budget::update(&mut state.budget, budget::Message::SelectTab(bt));
                    tasks.push(t.map(Message::Budget));
                }
            }
            Group::SmallApps => {
                let st = match tab_arg.as_str() {
                    "gear" => Some(small_apps::SmallTab::Gear),
                    "json" => Some(small_apps::SmallTab::JsonEditor),
                    "launcher" | "all" => Some(small_apps::SmallTab::Launcher),
                    "compare" | "payoff" => Some(small_apps::SmallTab::Gear),
                    _ => None,
                };
                if let Some(st) = st {
                    let t = small_apps::update(&mut state.rsa, small_apps::Message::SelectTab(st));
                    tasks.push(t.map(Message::Rsa));
                }
                match tab_arg.as_str() {
                    "compare" => state.rsa.gear.tab = small_apps::gear::GearTabId::Compare,
                    "payoff" => state.rsa.gear.tab = small_apps::gear::GearTabId::Payoff,
                    _ => {}
                }
            }
        }
    }

    (state, Task::batch(tasks))
}

fn forward_key_to_active(state: &mut State, key: Key, mods: keyboard::Modifiers) -> Task<Message> {
    match state.group {
        Group::InCanada => {
            in_canada::update(&mut state.ic, in_canada::Message::KeyPressed(key, mods))
                .map(Message::Ic)
        }
        Group::Budget => budget::update(&mut state.budget, budget::Message::KeyPressed(key, mods))
            .map(Message::Budget),
        Group::SmallApps => {
            small_apps::update(&mut state.rsa, small_apps::Message::KeyPressed(key, mods))
                .map(Message::Rsa)
        }
    }
}

fn broadcast_dark(state: &mut State, dark: bool) -> Task<Message> {
    state.dark = dark;
    let t1 = in_canada::update(&mut state.ic, in_canada::Message::DarkMode(dark));
    let t2 = budget::update(&mut state.budget, budget::Message::DarkMode(dark));
    let t3 = small_apps::update(&mut state.rsa, small_apps::Message::DarkMode(dark));
    Task::batch(vec![
        t1.map(Message::Ic),
        t2.map(Message::Budget),
        t3.map(Message::Rsa),
    ])
}

fn update(state: &mut State, message: Message) -> Task<Message> {
    if !state.menu_installed {
        state.menu_installed = true;
        install_native_menu(
            "Sam Apps",
            vec![
                MenuActionSpec::new("app.save", "Save", Some("Cmd+S")),
                MenuActionSpec::new("app.reload", "Reload", Some("Cmd+R")),
            ],
            vec![
                MenuActionSpec::new("view.section.incanada", "In-Canada", Some("Cmd+Alt+1")),
                MenuActionSpec::new("view.section.budget", "Budget", Some("Cmd+Alt+2")),
                MenuActionSpec::new(
                    "view.section.smallapps",
                    "Random Small Apps",
                    Some("Cmd+Alt+3"),
                ),
                MenuActionSpec::new("view.next", "Next Section", Some("Ctrl+Tab")),
            ],
            vec![(
                "Account".to_string(),
                vec![MenuActionSpec::new("account.signout", "Sign Out", None)],
            )],
        );
    }

    match message {
        Message::Ic(m) => in_canada::update(&mut state.ic, m).map(Message::Ic),
        Message::Budget(m) => budget::update(&mut state.budget, m).map(Message::Budget),
        Message::Rsa(m) => small_apps::update(&mut state.rsa, m).map(Message::Rsa),
        Message::NavInCanada(tab) => {
            state.group = Group::InCanada;
            in_canada::update(&mut state.ic, in_canada::Message::SelectTab(tab)).map(Message::Ic)
        }
        Message::NavBudget(tab) => {
            state.group = Group::Budget;
            budget::update(&mut state.budget, budget::Message::SelectTab(tab)).map(Message::Budget)
        }
        Message::NavSmallApps(tab) => {
            state.group = Group::SmallApps;
            small_apps::update(&mut state.rsa, small_apps::Message::SelectTab(tab))
                .map(Message::Rsa)
        }
        Message::NextGroup { back } => {
            state.group = match (state.group, back) {
                (Group::InCanada, false) => Group::Budget,
                (Group::Budget, false) => Group::SmallApps,
                (Group::SmallApps, false) => Group::InCanada,
                (Group::InCanada, true) => Group::SmallApps,
                (Group::Budget, true) => Group::InCanada,
                (Group::SmallApps, true) => Group::Budget,
            };
            Task::none()
        }
        Message::SignOutAll => {
            let t1 = in_canada::update(&mut state.ic, in_canada::Message::Auth(AuthMsg::SignOut));
            let t2 = budget::update(&mut state.budget, budget::Message::Auth(AuthMsg::SignOut));
            let t3 =
                small_apps::update(&mut state.rsa, small_apps::Message::Auth(AuthMsg::SignOut));
            Task::batch(vec![
                t1.map(Message::Ic),
                t2.map(Message::Budget),
                t3.map(Message::Rsa),
            ])
        }
        Message::DarkMode(dark) => broadcast_dark(state, dark),
        Message::WindowOpened(id) => {
            state.main_id = Some(id);
            let t1 = in_canada::update(&mut state.ic, in_canada::Message::WindowOpened(id));
            let t2 = budget::update(&mut state.budget, budget::Message::WindowOpened(id));
            let t3 = small_apps::update(&mut state.rsa, small_apps::Message::WindowOpened(id));
            Task::batch(vec![
                t1.map(Message::Ic),
                t2.map(Message::Budget),
                t3.map(Message::Rsa),
            ])
        }
        Message::MenuEvents(ids) => {
            let mut tasks = Vec::new();
            for id in ids {
                match id.as_str() {
                    "app.save" => match state.group {
                        Group::InCanada => tasks.push(
                            in_canada::update(&mut state.ic, in_canada::Message::Save)
                                .map(Message::Ic),
                        ),
                        Group::Budget => {}
                        Group::SmallApps => tasks.push(
                            small_apps::update(
                                &mut state.rsa,
                                small_apps::Message::MenuEvents(vec!["app.save".into()]),
                            )
                            .map(Message::Rsa),
                        ),
                    },
                    "app.reload" => match state.group {
                        Group::InCanada => tasks.push(
                            in_canada::update(&mut state.ic, in_canada::Message::Reload)
                                .map(Message::Ic),
                        ),
                        Group::Budget => tasks.push(
                            budget::update(&mut state.budget, budget::Message::Refresh)
                                .map(Message::Budget),
                        ),
                        Group::SmallApps => tasks.push(
                            small_apps::update(
                                &mut state.rsa,
                                small_apps::Message::MenuEvents(vec!["app.reload".into()]),
                            )
                            .map(Message::Rsa),
                        ),
                    },
                    "view.section.incanada" => {
                        tasks.push(update(state, Message::NavInCanada(state.ic.tab)))
                    }
                    "view.section.budget" => {
                        tasks.push(update(state, Message::NavBudget(state.budget.tab)))
                    }
                    "view.section.smallapps" => {
                        tasks.push(update(state, Message::NavSmallApps(state.rsa.tab)))
                    }
                    "view.next" => tasks.push(update(state, Message::NextGroup { back: false })),
                    "account.signout" => tasks.push(update(state, Message::SignOutAll)),
                    _ => {}
                }
            }
            Task::batch(tasks)
        }
        Message::KeyPressed(key, mods) => {
            if matches!(key, Key::Named(Named::Tab)) && mods.control() {
                return update(state, Message::NextGroup { back: mods.shift() });
            }
            if mods.command() && mods.alt() {
                if let Key::Character(c) = &key {
                    match c.as_str() {
                        "1" => return update(state, Message::NavInCanada(state.ic.tab)),
                        "2" => return update(state, Message::NavBudget(state.budget.tab)),
                        "3" => return update(state, Message::NavSmallApps(state.rsa.tab)),
                        _ => {}
                    }
                }
            }
            forward_key_to_active(state, key, mods)
        }
        Message::CloseRequested => match state.group {
            Group::InCanada => in_canada::update(&mut state.ic, in_canada::Message::CloseRequested)
                .map(Message::Ic),
            Group::Budget => budget::update(&mut state.budget, budget::Message::CloseRequested)
                .map(Message::Budget),
            Group::SmallApps => {
                small_apps::update(&mut state.rsa, small_apps::Message::CloseRequested)
                    .map(Message::Rsa)
            }
        },
        Message::RequestScreenshot => {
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

fn subscription(state: &State) -> Subscription<Message> {
    let mut subs = vec![
        menu_poll_subscription().map(Message::MenuEvents),
        iced::system::theme_changes()
            .map(|m| Message::DarkMode(matches!(m, iced::theme::Mode::Dark))),
        window::open_events().map(Message::WindowOpened),
        in_canada::local_subscription(&state.ic).map(Message::Ic),
        budget::local_subscription(&state.budget).map(Message::Budget),
        small_apps::local_subscription(&state.rsa).map(Message::Rsa),
        event::listen_with(|ev: Event, status: event::Status, _| match ev {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if status == event::Status::Ignored =>
            {
                Some(Message::KeyPressed(key, modifiers))
            }
            Event::Window(window::Event::CloseRequested) => Some(Message::CloseRequested),
            _ => None,
        }),
    ];
    if state.screenshot_path.is_some() {
        subs.push(
            iced::time::every(std::time::Duration::from_millis(4500))
                .map(|_| Message::RequestScreenshot),
        );
    }
    Subscription::batch(subs)
}

fn view(state: &State) -> Element<'_, Message> {
    let t = theme::tokens(state.dark);

    let mut side = column![
        chrome::sidebar_traffic_space(),
        chrome::sidebar_header("In-Canada", state.dark),
        chrome::sidebar_item(
            "Counter",
            None,
            state.group == Group::InCanada && state.ic.tab == in_canada::ViewTab::Counter,
            Message::NavInCanada(in_canada::ViewTab::Counter),
            state.dark,
        ),
        chrome::sidebar_item(
            "Travel & PR Dates",
            None,
            state.group == Group::InCanada && state.ic.tab == in_canada::ViewTab::TravelEditor,
            Message::NavInCanada(in_canada::ViewTab::TravelEditor),
            state.dark,
        ),
        chrome::sidebar_header("Budget", state.dark),
    ]
    .spacing(4)
    .padding(Padding {
        top: 0.0,
        right: 8.0,
        bottom: 0.0,
        left: 8.0,
    });

    // Budget items with row-count subtitles when loaded.
    let budget_items = [
        (budget::BudgetTab::Dashboard, "Overview & charts"),
        (budget::BudgetTab::Expenses, "Ledger & bulk tools"),
        (budget::BudgetTab::Income, "Income entries"),
        (budget::BudgetTab::Investments, "Holdings & snapshots"),
        (budget::BudgetTab::Fire, "FIRE & Monte Carlo"),
    ];
    for (tab, detail) in budget_items {
        let detail_owned: String = match tab {
            budget::BudgetTab::Expenses if !state.budget.data.expenses.is_empty() => format!(
                "{} rows",
                chrome::fmt_int(state.budget.data.expenses.len() as i64)
            ),
            budget::BudgetTab::Income if !state.budget.data.incomes.is_empty() => format!(
                "{} rows",
                chrome::fmt_int(state.budget.data.incomes.len() as i64)
            ),
            budget::BudgetTab::Investments if !state.budget.data.investments.is_empty() => format!(
                "{} holdings",
                chrome::fmt_int(state.budget.data.investments.len() as i64)
            ),
            _ => detail.to_string(),
        };
        side = side.push(chrome::sidebar_item(
            tab.label(),
            Some(&detail_owned),
            state.group == Group::Budget && state.budget.tab == tab,
            Message::NavBudget(tab),
            state.dark,
        ));
    }

    side = side.push(chrome::sidebar_header("Random Small Apps", state.dark));
    side = side.push(chrome::sidebar_item(
        "所有小应用",
        Some("Launcher"),
        state.group == Group::SmallApps && state.rsa.tab == small_apps::SmallTab::Launcher,
        Message::NavSmallApps(small_apps::SmallTab::Launcher),
        state.dark,
    ));
    side = side.push(chrome::sidebar_item(
        "装备词条",
        Some("燕云十六声 · DPS"),
        state.group == Group::SmallApps && state.rsa.tab == small_apps::SmallTab::Gear,
        Message::NavSmallApps(small_apps::SmallTab::Gear),
        state.dark,
    ));
    side = side.push(chrome::sidebar_item(
        "JSON Editor",
        Some("Raw document"),
        state.group == Group::SmallApps && state.rsa.tab == small_apps::SmallTab::JsonEditor,
        Message::NavSmallApps(small_apps::SmallTab::JsonEditor),
        state.dark,
    ));

    side = side.push(container(text("")).height(Length::Fill).width(Length::Fill));

    let shared_email = state
        .budget
        .auth
        .signed_in_email
        .clone()
        .or_else(|| state.ic.auth.signed_in_email.clone())
        .or_else(|| state.rsa.auth.signed_in_email.clone());
    if let Some(email) = shared_email {
        side = side.push(
            container(text(email).size(11).color(t.text_secondary))
                .padding(Padding {
                    top: 0.0,
                    right: 12.0,
                    bottom: 14.0,
                    left: 12.0,
                })
                .width(Length::Fill),
        );
    }

    let main: Element<'_, Message> = match state.group {
        Group::InCanada => in_canada::view_main(&state.ic).map(Message::Ic),
        Group::Budget => budget::view_main(&state.budget).map(Message::Budget),
        Group::SmallApps => small_apps::view_main(&state.rsa).map(Message::Rsa),
    };

    container(
        row![
            chrome::sidebar_container(side.into(), state.dark, 232.0),
            container(main).width(Length::Fill).height(Length::Fill),
        ]
        .height(Length::Fill),
    )
    .style(move |_| theme::window_container(state.dark))
    .into()
}

fn app_title(state: &State) -> String {
    match state.group {
        Group::InCanada => "In-Canada — Sam Apps".to_string(),
        Group::Budget => format!("Budget · {} — Sam Apps", state.budget.tab.label()),
        Group::SmallApps => match state.rsa.tab {
            small_apps::SmallTab::Launcher => "Random Small Apps — Sam Apps".to_string(),
            small_apps::SmallTab::Gear => "装备词条 — Sam Apps".to_string(),
            small_apps::SmallTab::JsonEditor => "JSON Editor — Sam Apps".to_string(),
        },
    }
}

fn app_theme(state: &State) -> iced::Theme {
    chrome::app_theme(state.dark)
}

fn app_style(state: &State, theme: &iced::Theme) -> iced::theme::Style {
    chrome::app_style(state.dark, theme)
}

pub fn run() -> anyhow::Result<()> {
    iced::application(boot, update, view)
        .title(app_title)
        .theme(app_theme)
        .style(app_style)
        .default_font(theme::default_font())
        .antialiasing(true)
        .subscription(subscription)
        .window(chrome::window_settings(
            1360.0, 880.0, 1060.0, 640.0, ICON_PNG,
        ))
        .run()
        .map_err(|e| anyhow::anyhow!("opening Sam Apps window: {e}"))
}
