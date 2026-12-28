use chrono::Datelike;
use std::sync::Arc;

use iced::font::Weight;
use iced::widget::{column, container, row, text};
use iced::{Color, Element, Length, Task};
use sam_desktop_core::budget::fire::{
    self, clamp_horizon, first_withdraw_year, format_years, monte_carlo_simulate, num_or,
    real_return, simulate, years_to_reach, McInput,
};
use sam_desktop_core::budget::format_cad;
use sam_desktop_core::theme::{self, Tokens};
use sam_desktop_core::widgets::{self, LineSeries};

use super::{FireField, Message, State};

pub fn update_fire(state: &mut State, msg: &Message) -> Option<Task<Message>> {
    match msg {
        Message::FireField(field, value) => {
            let f = &mut state.fire;
            match field {
                FireField::AnnualExpenses => f.annual_expenses = value.clone(),
                FireField::WithdrawalRate => f.withdrawal_rate = value.clone(),
                FireField::Portfolio => f.portfolio = value.clone(),
                FireField::AnnualSavings => f.annual_savings = value.clone(),
                FireField::ExpectedReturn => f.expected_return = value.clone(),
                FireField::Inflation => f.inflation = value.clone(),
                FireField::CurrentAge => f.current_age = value.clone(),
                FireField::RetireAge => f.retire_age = value.clone(),
                FireField::CoastStartAge => f.coast_start_age = value.clone(),
                FireField::EndAge => f.end_age = value.clone(),
                FireField::McStdDev => f.mc_std_dev = value.clone(),
                FireField::McNumSims => f.mc_num_sims = value.clone(),
            }
            if *field != FireField::WithdrawalRate {
                return Some(schedule_mc_task(state));
            }
            Some(Task::none())
        }
        Message::FireMcDone(gen, result) => {
            if state.fire.mc_gen == *gen {
                state.fire.mc_result = result.clone();
                state.fire.mc_running = false;
            }
            Some(Task::none())
        }
        _ => None,
    }
}

pub(crate) fn schedule_mc_task(state: &mut State) -> Task<Message> {
    let f = &mut state.fire;
    f.mc_gen += 1;
    let gen = f.mc_gen;
    if f.portfolio.parse::<f64>().map(|p| p <= 0.0).unwrap_or(true)
        || f.annual_expenses
            .parse::<f64>()
            .map(|e| e <= 0.0)
            .unwrap_or(true)
    {
        f.mc_result = None;
        f.mc_running = false;
        return Task::none();
    }
    let pv = num_or(&f.portfolio, 0.0);
    let exp = num_or(&f.annual_expenses, 0.0);
    let r = real_return(&f.expected_return, &f.inflation);
    let age = num_or(&f.current_age, 0.0);
    let horizon = clamp_horizon(num_or(&f.end_age, 0.0) - age);
    let accum = (num_or(&f.coast_start_age, 0.0) - age).round().max(0.0) as i32;
    let coast = (num_or(&f.retire_age, 0.0) - age.max(num_or(&f.coast_start_age, 0.0)))
        .round()
        .max(0.0) as i32;
    let sd = num_or(&f.mc_std_dev, 12.0) / 100.0;
    let ns = (num_or(&f.mc_num_sims, 10000.0)
        .round()
        .clamp(100.0, 50000.0)) as usize;
    let sav = num_or(&f.annual_savings, 0.0);
    f.mc_running = true;

    Task::perform(
        async move {
            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            let result = monte_carlo_simulate(&McInput {
                start_portfolio: pv,
                accumulation_years: accum,
                annual_contribution: sav,
                coast_years: coast,
                annual_withdrawal: exp,
                real_return: r,
                real_std_dev: sd,
                horizon_years: horizon,
                num_sims: ns,
            });
            (gen, result.map(Arc::new))
        },
        |(g, res)| Message::FireMcDone(g, res),
    )
}

impl State {
    pub fn fire_view(&self) -> Element<'_, Message> {
        let dark = self.dark;
        let t = theme::tokens(dark);
        let today = sam_desktop_core::date::today();
        let year = today.year() - 1;
        let defaults = fire::compute_defaults(
            &self.data.expenses,
            &self.data.incomes,
            &self.data.investments,
            today,
        );
        let has_last_year_data = defaults.annual_expenses > 0.0 || defaults.annual_income > 0.0;

        let f = &self.fire;
        let exp = num_or(&f.annual_expenses, 0.0);
        let wr = num_or(&f.withdrawal_rate, 0.0) / 100.0;
        let pv = num_or(&f.portfolio, 0.0);
        let sav = num_or(&f.annual_savings, 0.0);
        let r = real_return(&f.expected_return, &f.inflation);
        let age = num_or(&f.current_age, 0.0);
        let retire = num_or(&f.retire_age, 0.0);
        let end = num_or(&f.end_age, 0.0);
        let horizon_years = clamp_horizon(end - age);
        let years_to_retire = (retire - age).max(0.0);
        let growth = (1.0 + r).powf(years_to_retire);
        let fire_number = if wr > 0.0 { exp / wr } else { f64::INFINITY };
        let coast_target = if growth > 0.0 {
            fire_number / growth
        } else {
            f64::INFINITY
        };

        let mut intro_col = column![
            text("FIRE planning").size(15).font(theme::font(Weight::Semibold)).color(t.text_primary),
            text(format!("Numbers below are pre-filled from your {year} totals (income, expenses) and current investment value, but you can edit any field to explore scenarios. All amounts are in CAD."))
                .size(12)
                .color(t.text_secondary)
                .wrapping(text::Wrapping::Word),
        ].spacing(6);
        if !has_last_year_data {
            intro_col = intro_col.push(widgets::banner(&format!("No income or expense rows found for {year}. Defaults are zeroed — fill in the fields manually."), sam_desktop_core::theme::BannerKind::Warning, dark));
        }

        let shared = widgets::card(
            column![
                card_header("Shared inputs", "Edit once — these values feed every calculator below.", dark),
                grid4(&[
                    ("Annual expenses (last 12 mo)".into(), f.annual_expenses.clone(), FireField::AnnualExpenses),
                    ("Withdrawal rate (%)".into(), f.withdrawal_rate.clone(), FireField::WithdrawalRate),
                    ("Current investments".into(), f.portfolio.clone(), FireField::Portfolio),
                    (format!("Annual savings ({year})"), f.annual_savings.clone(), FireField::AnnualSavings),
                ], dark),
                grid4(&[
                    ("Nominal return (% / yr)".into(), f.expected_return.clone(), FireField::ExpectedReturn),
                    ("Inflation (% / yr)".into(), f.inflation.clone(), FireField::Inflation),
                ], dark),
                text("All amounts (FIRE number, gap, projection chart) are shown in today's dollars. Calculations use the real return derived from your nominal return and inflation: (1 + nominal) / (1 + inflation) − 1.")
                    .size(11)
                    .color(t.text_secondary),
            ]
            .spacing(12),
            dark,
        );

        let gap = (fire_number - pv).max(0.0);
        let years = years_to_reach(pv, fire_number, sav, r);
        let classic = widgets::card(
            column![
                card_header("FIRE", &format!("Portfolio big enough to fund your annual expenses ({}) indefinitely at your {}% withdrawal rate.", format_cad(exp), f.withdrawal_rate), dark),
                grid_results(&[
                    ("FIRE number".into(), format_cad(fire_number), None),
                    ("Gap from today".into(), format_cad(gap), None),
                    ("Years to FIRE".into(), format_years(years), None),
                ], dark),
            ]
            .spacing(14),
            dark,
        );

        let projected = pv * growth;
        let gap2 = (coast_target - pv).max(0.0);
        let surplus = (pv - coast_target).max(0.0);
        let coast = widgets::card(
            column![
                card_header("Coast FIRE", "The lump sum you need invested today so it grows into your full FIRE number by retirement, even if you stop contributing. These four ages drive every timeline below: contributions continue until the coast-start age, the portfolio coasts (no contributions, no withdrawals) until the retirement age, then withdrawals run until the plan-until age.", dark),
                grid4(&[
                    ("Current age".into(), f.current_age.clone(), FireField::CurrentAge),
                    ("Coast start age".into(), f.coast_start_age.clone(), FireField::CoastStartAge),
                    ("Retirement age (withdrawals begin)".into(), f.retire_age.clone(), FireField::RetireAge),
                    ("Plan-until age".into(), f.end_age.clone(), FireField::EndAge),
                ], dark),
                grid_results(&[
                    ("FIRE number (at retirement)".into(), format_cad(fire_number), None),
                    ("Coast FIRE target (today)".into(), format_cad(coast_target), None),
                    (if surplus > 0.0 { "Surplus over target".into() } else { "Gap to target".into() }, format_cad(if surplus > 0.0 { surplus } else { gap2 }), None),
                    (format!("Projected at age {}", retire.round() as i64), format_cad(projected), None),
                ], dark),
            ]
            .spacing(14),
            dark,
        );

        let mc_card = self.mc_card(pv, exp, age, r, horizon_years, dark, t);

        // Combined projection
        let years_retire_usize = years_to_retire.round().max(0.0) as i32;
        let coast_horizon = clamp_horizon((years_to_retire + 1.0).max(end - age));
        let classic_sim = simulate(pv, r, horizon_years, sav, exp, |_y, p| p >= fire_number);
        let coast_sim = simulate(pv, r, coast_horizon, 0.0, exp, |y, _p| {
            (y as f64) >= years_to_retire
        });
        let classic_switch = first_withdraw_year(&classic_sim);
        let max_year = classic_sim
            .iter()
            .chain(coast_sim.iter())
            .map(|s| s.year)
            .max()
            .unwrap_or(0);
        let mut labels = Vec::new();
        let mut c_vals = Vec::new();
        let mut k_vals = Vec::new();
        for y in 0..=max_year {
            labels.push(y.to_string());
            c_vals.push(
                classic_sim
                    .iter()
                    .find(|s| s.year == y)
                    .map(|s| s.portfolio.round()),
            );
            k_vals.push(
                coast_sim
                    .iter()
                    .find(|s| s.year == y)
                    .map(|s| s.portfolio.round()),
            );
        }
        let c_blue = Color::from_rgb8(0x3b, 0x82, 0xf6);
        let k_purple = Color::from_rgb8(0x8b, 0x5c, 0xf6);
        let mut refs = Vec::new();
        for (sw, col) in [
            (classic_switch, c_blue),
            (Some(years_retire_usize), k_purple),
        ] {
            if let Some(sw) = sw {
                if sw > 0 && sw <= max_year {
                    refs.push((sw as usize, col));
                }
            }
        }
        let combined = widgets::card(
            column![
                card_header("Combined projection", "Portfolio trajectories under each FIRE flavor, in today's dollars. Vertical markers show when each strategy switches from accumulation to withdrawal.", dark),
                widgets::legend_wrap(&[("FIRE".into(), c_blue), ("Coast FIRE".into(), k_purple)], dark, 4),
                widgets::chart_canvas(
                    widgets::LineChart {
                        labels,
                        series: vec![
                            LineSeries { name: "FIRE".into(), color: c_blue, values: c_vals },
                            LineSeries { name: "Coast FIRE".into(), color: k_purple, values: k_vals },
                        ],
                        references: refs,
                        dark,
                        draw_points: false,
                    },
                    380.0,
                ),
            ]
            .spacing(10),
            dark,
        );

        column![
            widgets::card(intro_col, dark),
            shared,
            classic,
            coast,
            mc_card,
            combined
        ]
        .spacing(20)
        .into()
    }

    #[allow(clippy::too_many_arguments)]
    fn mc_card<'a>(
        &self,
        pv: f64,
        exp: f64,
        age: f64,
        r: f64,
        horizon_years: i32,
        dark: bool,
        t: Tokens,
    ) -> Element<'a, Message> {
        let f = &self.fire;
        let eff_accum = (num_or(&f.coast_start_age, 0.0) - age).round().max(0.0) as i32;
        let eff_accum = eff_accum.clamp(0, horizon_years);
        let eff_coast = (num_or(&f.retire_age, 0.0) - age.max(num_or(&f.coast_start_age, 0.0)))
            .round()
            .max(0.0) as i32;
        let eff_coast = eff_coast.max(0).min((horizon_years - eff_accum).max(0));
        let withdraw_years = (horizon_years - eff_accum - eff_coast).max(0);

        let mut col = column![
            card_header("Monte Carlo Simulation", "Estimates the probability your portfolio survives retirement withdrawals by running thousands of simulations with random annual returns. Starts from your current portfolio, contributes annual savings until the coast-start age, then coasts (no contributions, no withdrawals) until the retirement age, then withdraws your annual expenses each year. The withdrawal rate set in the shared inputs above is not used here — instead, the effective withdrawal rate (annual expenses ÷ median portfolio at retirement) is reported below. Based on the Trinity Study (Cooley, Hubbard & Walz, 1998) and Bengen (1994).", dark),
            grid_custom(&[
                FieldCell::Result("Starting portfolio (today)".into(), format_cad(pv), None),
                FieldCell::Result("Accumulate / coast / withdraw years".into(), format!("{eff_accum} / {eff_coast} / {withdraw_years} yr"), None),
                FieldCell::Input("Real return std dev (%)".into(), f.mc_std_dev.clone(), FireField::McStdDev),
                FieldCell::Input("Number of simulations".into(), f.mc_num_sims.clone(), FireField::McNumSims),
            ], dark),
        ]
        .spacing(14);

        if pv <= 0.0 || exp <= 0.0 {
            col = col.push(text("Set a current portfolio (>$0) and annual expenses (>$0) to run the simulation.").size(13).color(t.warning));
            return widgets::card(col, dark);
        }

        if let Some(mc) = &f.mc_result {
            let success_color = if mc.success_rate >= 0.9 {
                t.success
            } else if mc.success_rate >= 0.7 {
                t.warning
            } else {
                t.danger
            };
            col = col.push(grid_results(
                &[
                    (
                        "Success rate".into(),
                        format!("{:.1}%", mc.success_rate * 100.0),
                        Some(success_color),
                    ),
                    (
                        "Effective withdrawal rate".into(),
                        format!("{:.2}%", mc.effective_withdrawal_rate * 100.0),
                        None,
                    ),
                    (
                        "Median portfolio at retirement".into(),
                        format_cad(mc.median_retire_portfolio),
                        None,
                    ),
                    (
                        "Median ending portfolio".into(),
                        format_cad(mc.median_end),
                        None,
                    ),
                    (
                        "10th percentile ending".into(),
                        format_cad(mc.p10_end),
                        None,
                    ),
                    ("5th percentile ending".into(), format_cad(mc.p5_end), None),
                    ("4th percentile ending".into(), format_cad(mc.p4_end), None),
                    ("3rd percentile ending".into(), format_cad(mc.p3_end), None),
                    ("2nd percentile ending".into(), format_cad(mc.p2_end), None),
                    ("1st percentile ending".into(), format_cad(mc.p1_end), None),
                ],
                dark,
            ));
            col = col.push(text("Success rate = percentage of simulations where the portfolio survived the full horizon. Std dev of ~15–20% approximates historical equity volatility; ~10–12% for a balanced portfolio. All values are in today's dollars.").size(11).color(t.text_secondary));

            type PSpec = (
                &'static str,
                Color,
                fn(&sam_desktop_core::budget::fire::McPercentile) -> f64,
            );
            let specs: [PSpec; 8] = [
                ("Median", Color::from_rgb8(0x3b, 0x82, 0xf6), |p| p.p50),
                ("25th percentile", Color::from_rgb8(0x60, 0xa5, 0xfa), |p| {
                    p.p25
                }),
                ("10th percentile", Color::from_rgb8(0x93, 0xc5, 0xfd), |p| {
                    p.p10
                }),
                ("5th percentile", Color::from_rgb8(0xfe, 0xca, 0xca), |p| {
                    p.p5
                }),
                ("4th percentile", Color::from_rgb8(0xfc, 0xa5, 0xa5), |p| {
                    p.p4
                }),
                ("3rd percentile", Color::from_rgb8(0xf8, 0x71, 0x71), |p| {
                    p.p3
                }),
                ("2nd percentile", Color::from_rgb8(0xef, 0x44, 0x44), |p| {
                    p.p2
                }),
                ("1st percentile", Color::from_rgb8(0xb9, 0x1c, 0x1c), |p| {
                    p.p1
                }),
            ];
            let mut labels = Vec::new();
            let mut series = Vec::new();
            for (name, c, pick) in specs {
                series.push(LineSeries {
                    name: name.to_string(),
                    color: c,
                    values: mc
                        .percentiles
                        .iter()
                        .map(|p| Some(pick(p).round()))
                        .collect(),
                });
            }
            for p in &mc.percentiles {
                labels.push(p.year.to_string());
            }
            col = col.push(widgets::legend_wrap(
                &series
                    .iter()
                    .map(|s| (s.name.clone(), s.color))
                    .collect::<Vec<_>>(),
                dark,
                4,
            ));
            col = col.push(widgets::chart_canvas(
                widgets::LineChart {
                    labels,
                    series,
                    references: Vec::new(),
                    dark,
                    draw_points: false,
                },
                320.0,
            ));
        } else if f.mc_running {
            col = col.push(text("Simulating…").size(13).color(t.text_secondary));
        }
        let _ = r;
        widgets::card(col, dark)
    }
}

fn card_header(title: &str, subtitle: &str, dark: bool) -> Element<'static, Message> {
    let t = theme::tokens(dark);
    column![
        text(title.to_string())
            .size(15)
            .font(theme::font(Weight::Semibold))
            .color(t.text_primary),
        text(subtitle.to_string())
            .size(12)
            .color(t.text_secondary)
            .wrapping(text::Wrapping::Word),
    ]
    .spacing(4)
    .into()
}

enum FieldCell {
    Input(String, String, FireField),
    Result(String, String, Option<Color>),
}

fn field_cell(cell: FieldCell, dark: bool) -> Element<'static, Message> {
    let t = theme::tokens(dark);
    match cell {
        FieldCell::Input(label, value, field) => column![
            text(label).size(12).color(t.text_secondary),
            iced::widget::text_input("", &value)
                .on_input(move |v| Message::FireField(field, v))
                .style(move |_, s| theme::text_input_style(dark, s))
                .padding(7)
                .size(13)
                .width(Length::Fill),
        ]
        .spacing(4)
        .into(),
        FieldCell::Result(label, value, color) => container(
            column![
                text(label).size(11).color(t.text_secondary),
                text(value)
                    .size(16)
                    .font(theme::font(Weight::Semibold))
                    .color(color.unwrap_or(t.accent)),
            ]
            .spacing(3),
        )
        .padding(10)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(theme::tokens(dark).code_bg.into()),
            border: iced::border::Border {
                color: t.separator,
                width: 1.0,
                radius: theme::rounded(7.0),
            },
            ..Default::default()
        })
        .into(),
    }
}

fn grid_custom(cells: &[FieldCell], dark: bool) -> Element<'static, Message> {
    let mut rows: Vec<Element<'static, Message>> = Vec::new();
    for chunk in cells.chunks(4) {
        let mut r = row![].spacing(10);
        for c in chunk {
            let (l, v, f, col) = match c {
                FieldCell::Input(a, b, f) => (a.clone(), b.clone(), Some(*f), None),
                FieldCell::Result(a, b, col) => (a.clone(), b.clone(), None, *col),
            };
            let cell = if let Some(f) = f {
                FieldCell::Input(l, v, f)
            } else {
                FieldCell::Result(l, v, col)
            };
            r = r.push(field_cell(cell, dark));
        }
        for _ in chunk.len()..4 {
            r = r.push(iced::widget::Space::new().width(Length::Fill));
        }
        rows.push(r.into());
    }
    column(rows).spacing(10).into()
}

fn grid4(specs: &[(String, String, FireField)], dark: bool) -> Element<'static, Message> {
    let cells: Vec<FieldCell> = specs
        .iter()
        .map(|(l, v, f)| FieldCell::Input(l.clone(), v.clone(), *f))
        .collect();
    grid_custom(&cells, dark)
}

fn grid_results(
    specs: &[(String, String, Option<Color>)],
    dark: bool,
) -> Element<'static, Message> {
    let cells: Vec<FieldCell> = specs
        .iter()
        .map(|(l, v, c)| FieldCell::Result(l.clone(), v.clone(), *c))
        .collect();
    let per_row = if cells.len() <= 3 { 3 } else { 4 };
    let mut rows: Vec<Element<'static, Message>> = Vec::new();
    for chunk in cells.chunks(per_row) {
        let mut r = row![].spacing(10);
        for c in chunk {
            let (l, v, col) = match c {
                FieldCell::Result(a, b, col) => (a.clone(), b.clone(), *col),
                _ => ("?".into(), "?".into(), None),
            };
            r = r.push(field_cell(FieldCell::Result(l, v, col), dark));
        }
        for _ in chunk.len()..per_row {
            r = r.push(iced::widget::Space::new().width(Length::Fill));
        }
        rows.push(r.into());
    }
    column(rows).spacing(10).into()
}
