use iced::font::Weight;
use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Color, Element, Length, Task};
use sam_desktop_core::budget::charts::{self, ExpenseTier};
use sam_desktop_core::budget::{format_cad, RangePreset};
use sam_desktop_core::date::format_date;
use sam_desktop_core::theme::{self, Tokens};
use sam_desktop_core::widgets::{self, LineSeries};

use super::{Message, State};

const BIG_PALETTE: [&str; 6] = charts::EXPENSE_PALETTE;
const PALETTE: [&str; 10] = charts::PALETTE;

pub fn update_dashboard(state: &mut State, msg: &Message) -> Option<Task<Message>> {
    match msg {
        Message::RangePresetSelected(preset) => {
            let all_start = state.all_start;
            if *preset == RangePreset::Custom {
                let start_s = format_date(state.range.start);
                let end_s = format_date(state.range.end);
                state.custom_start = start_s;
                state.custom_end = end_s;
                state.range.preset = RangePreset::Custom;
            } else {
                state.range = sam_desktop_core::budget::range_from_preset(*preset, all_start);
            }
            Some(Task::none())
        }
        Message::CustomRangeField { is_start, value } => {
            if *is_start {
                state.custom_start = value.clone();
            } else {
                state.custom_end = value.clone();
            }
            let s = sam_desktop_core::date::parse_date(&state.custom_start);
            let e = sam_desktop_core::date::parse_date(&state.custom_end);
            if let (Some(s), Some(e)) = (s, e) {
                state.range = sam_desktop_core::budget::TimeRange {
                    start: s,
                    end: e,
                    preset: RangePreset::Custom,
                };
            }
            Some(Task::none())
        }
        Message::MonthlyViewChart(chart) => {
            state.monthly_chart_view = *chart;
            Some(Task::none())
        }
        _ => None,
    }
}

impl State {
    pub fn dashboard_view(&self) -> Element<'_, Message> {
        let dark = self.dark;
        let t = theme::tokens(dark);
        let presets = [
            RangePreset::Month,
            RangePreset::M3,
            RangePreset::M6,
            RangePreset::M12,
            RangePreset::Ytd,
            RangePreset::All,
            RangePreset::Custom,
        ];
        let mut preset_row = row![].spacing(6);
        for p in presets {
            let active = self.range.preset == p;
            preset_row = preset_row.push(
                button(text(p.label()).size(12).font(theme::font(Weight::Medium)))
                    .style(move |_, s| {
                        if active {
                            theme::primary_button(dark, s)
                        } else {
                            theme::push_button(dark, s)
                        }
                    })
                    .padding([6, 12])
                    .on_press(Message::RangePresetSelected(p)),
            );
        }
        let mut range_section = column![row![
            iced::widget::Space::new().width(Length::Fill),
            preset_row,
        ]
        .align_y(Alignment::Center),]
        .spacing(8);
        if self.range.preset == RangePreset::Custom {
            range_section = range_section.push(
                row![
                    iced::widget::Space::new().width(Length::Fill),
                    text("From").size(12).color(t.text_secondary),
                    iced::widget::text_input("YYYY-MM-DD", &self.custom_start)
                        .on_input(|value| Message::CustomRangeField {
                            is_start: true,
                            value
                        })
                        .style(move |_, s| theme::text_input_style(dark, s))
                        .padding(6)
                        .size(12)
                        .width(Length::Fixed(130.0)),
                    text("to").size(12).color(t.text_secondary),
                    iced::widget::text_input("YYYY-MM-DD", &self.custom_end)
                        .on_input(|value| Message::CustomRangeField {
                            is_start: false,
                            value
                        })
                        .style(move |_, s| theme::text_input_style(dark, s))
                        .padding(6)
                        .size(12)
                        .width(Length::Fixed(130.0)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }

        let range = self.range;
        let (income, expense, net, invest) = charts::range_stats(
            range,
            &self.data.incomes,
            &self.data.expenses,
            &self.data.investments,
        );
        let tile_label = range.preset.tile_label();
        let tiles = row![
            stat_tile(format!("Income ({tile_label})"), format_cad(income), dark),
            stat_tile(
                format!("Expenses ({tile_label})"),
                format_cad(expense),
                dark
            ),
            stat_tile(format!("Net ({tile_label})"), format_cad(net), dark),
            stat_tile("Investments (CAD)".into(), format_cad(invest), dark),
        ]
        .spacing(14);

        // Monthly summary
        let rows = charts::compute_monthly_totals(range, &self.data.incomes, &self.data.expenses);
        let toggle = widgets::segmented(
            &[
                ("Table".into(), !self.monthly_chart_view),
                ("Chart".into(), self.monthly_chart_view),
            ],
            |i| Message::MonthlyViewChart(i == 1),
            dark,
        );
        let mut monthly_col = column![row![
            text("Monthly summary")
                .size(15)
                .font(theme::font(Weight::Semibold))
                .color(t.text_primary)
                .width(Length::Fill),
            toggle,
        ]
        .align_y(Alignment::Center),]
        .spacing(14);

        if rows.is_empty() {
            monthly_col = monthly_col.push(
                container(text("No months in range.").size(13).color(t.text_secondary))
                    .height(120)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
            );
        } else if self.monthly_chart_view {
            monthly_col = monthly_col.push(monthly_totals_chart(&rows, dark));
        } else {
            let mut table_rows: Vec<Element<'_, Message>> = Vec::new();
            for (m, inc, exp, n) in &rows {
                table_rows.push(
                    row![
                        cell_text(m.clone(), t.text_primary, false, Length::Fill),
                        cell_text(
                            format_cad(*inc),
                            Color::from_rgb8(0x05, 0x96, 0x69),
                            true,
                            Length::Fixed(150.0)
                        ),
                        cell_text(
                            format_cad(*exp),
                            Color::from_rgb8(0xdc, 0x26, 0x26),
                            true,
                            Length::Fixed(150.0)
                        ),
                        cell_text(
                            format_cad(*n),
                            net_color(*n, dark),
                            true,
                            Length::Fixed(150.0)
                        ),
                    ]
                    .width(Length::Fill)
                    .padding([6, 10])
                    .into(),
                );
            }
            let view_h = (table_rows.len().min(10) as f32 * 34.0).max(40.0);
            let list = iced::widget::scrollable(column(table_rows).spacing(0))
                .height(Length::Fixed(view_h))
                .width(Length::Fill)
                .style(move |_, s| theme::scrollable_style(dark, s));
            let header = row![
                header_text("Month", t, Length::Fill),
                header_right("Income", t, 150.0),
                header_right("Expenses", t, 150.0),
                header_right("Net", t, 150.0),
            ]
            .width(Length::Fill)
            .padding([6, 10]);

            let sum_inc: f64 = rows.iter().map(|r| r.1).sum();
            let sum_exp: f64 = rows.iter().map(|r| r.2).sum();
            let sum_net: f64 = rows.iter().map(|r| r.3).sum();
            let footer = row![
                cell_text("Total".into(), t.text_primary, true, Length::Fill),
                cell_text(
                    format_cad(sum_inc),
                    Color::from_rgb8(0x05, 0x96, 0x69),
                    true,
                    Length::Fixed(150.0)
                ),
                cell_text(
                    format_cad(sum_exp),
                    Color::from_rgb8(0xdc, 0x26, 0x26),
                    true,
                    Length::Fixed(150.0)
                ),
                cell_text(
                    format_cad(sum_net),
                    net_color(sum_net, dark),
                    true,
                    Length::Fixed(150.0)
                ),
            ]
            .width(Length::Fill)
            .padding([8, 10]);

            monthly_col = monthly_col.push(
                column![header, widgets::hr(dark), list, widgets::hr(dark), footer,].spacing(0),
            );
        }

        // Charts card
        let mut charts_col = column![text("Charts")
            .size(16)
            .font(theme::font(Weight::Semibold))
            .color(t.text_primary)]
        .spacing(22);
        charts_col = charts_col.push(expense_tier_chart(
            range,
            &self.data.expenses,
            ExpenseTier::Big,
            dark,
            t,
        ));
        charts_col = charts_col.push(expense_tier_chart(
            range,
            &self.data.expenses,
            ExpenseTier::Regular,
            dark,
            t,
        ));
        charts_col = charts_col.push(expense_tier_chart(
            range,
            &self.data.expenses,
            ExpenseTier::Other,
            dark,
            t,
        ));

        // Cumulative cash flow
        let (cf_labels, cf_values) =
            charts::cash_flow_series(range, &self.data.incomes, &self.data.expenses);
        let cf_series = vec![LineSeries {
            name: "Cash flow".into(),
            color: sam_desktop_core::widgets::pal_color(PALETTE[0]),
            values: cf_values.iter().map(|v| Some(*v)).collect(),
        }];
        charts_col = charts_col.push(chart_section(
            "Cumulative cash flow",
            widgets::chart_canvas(
                widgets::LineChart {
                    labels: cf_labels,
                    series: cf_series,
                    references: Vec::new(),
                    dark,
                    draw_points: false,
                },
                280.0,
            ),
            vec![(
                "Cash flow".into(),
                sam_desktop_core::widgets::pal_color(PALETTE[0]),
            )],
            dark,
            t,
        ));

        // Investment value
        let (iv_labels, iv_values) =
            charts::investment_value_series(range, &self.data.snapshots, &self.data.investments);
        let iv_color = sam_desktop_core::widgets::pal_color(PALETTE[6]);
        let iv_series = vec![LineSeries {
            name: "Market value (CAD)".into(),
            color: iv_color,
            values: iv_values.iter().map(|v| Some(*v)).collect(),
        }];
        charts_col = charts_col.push(chart_section(
            "Investment market value over time",
            widgets::chart_canvas(
                widgets::LineChart {
                    labels: iv_labels,
                    series: iv_series,
                    references: Vec::new(),
                    dark,
                    draw_points: false,
                },
                280.0,
            ),
            vec![("Market value (CAD)".into(), iv_color)],
            dark,
            t,
        ));

        // 3 donuts
        let inc_pie = charts::income_by_source(range, &self.data.incomes);
        let exp_pie = charts::expenses_by_category(range, &self.data.expenses);
        let alloc = charts::allocation_by_type(&self.data.investments);
        let donuts = row![
            donut_card(
                "Income by category",
                inc_pie,
                &charts::INCOME_PALETTE,
                "No income in range.",
                dark,
                t
            ),
            donut_card(
                "Expenses by category",
                exp_pie,
                &charts::EXPENSE_PALETTE,
                "No expenses in range.",
                dark,
                t
            ),
            donut_card(
                "Current allocation by type",
                alloc,
                &PALETTE,
                "No investments yet.",
                dark,
                t
            ),
        ]
        .spacing(24);
        charts_col = charts_col.push(donuts);

        column![
            range_section,
            tiles,
            widgets::card(monthly_col, dark),
            widgets::card(charts_col, dark),
        ]
        .spacing(20)
        .into()
    }
}

fn net_color(net: f64, dark: bool) -> Color {
    if net > 0.0 {
        if dark {
            Color::from_rgb8(0x34, 0xd3, 0x99)
        } else {
            Color::from_rgb8(0x05, 0x96, 0x69)
        }
    } else if net < 0.0 {
        if dark {
            Color::from_rgb8(0xf8, 0x71, 0x71)
        } else {
            Color::from_rgb8(0xdc, 0x26, 0x26)
        }
    } else {
        theme::tokens(dark).text_secondary
    }
}

fn stat_tile(label: String, value: String, dark: bool) -> Element<'static, Message> {
    widgets::card(
        column![
            text(value)
                .size(24)
                .font(theme::font(Weight::Bold))
                .color(Color::from_rgb8(0x3b, 0x82, 0xf6))
                .align_x(iced::alignment::Horizontal::Center),
            text(label)
                .size(12)
                .color(theme::tokens(dark).text_secondary)
                .align_x(iced::alignment::Horizontal::Center),
        ]
        .spacing(6)
        .width(Length::Fill),
        dark,
    )
}

fn monthly_totals_chart(rows: &[(String, f64, f64, f64)], dark: bool) -> Element<'static, Message> {
    let labels: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    let inc: Vec<f64> = rows.iter().map(|r| r.1).collect();
    let exp: Vec<f64> = rows.iter().map(|r| r.2).collect();
    let net: Vec<f64> = rows.iter().map(|r| r.3).collect();
    widgets::chart_canvas(
        widgets::BarChart {
            labels,
            series: vec![
                (
                    "Income".into(),
                    sam_desktop_core::widgets::pal_color("#10b981"),
                    inc,
                ),
                (
                    "Expenses".into(),
                    sam_desktop_core::widgets::pal_color("#ef4444"),
                    exp,
                ),
            ],
            stacked: false,
            line_overlay: Some((
                "Net".into(),
                sam_desktop_core::widgets::pal_color("#3b82f6"),
                net,
            )),
            dark,
        },
        300.0,
    )
}

fn expense_tier_chart<'a>(
    range: sam_desktop_core::budget::TimeRange,
    expenses: &[sam_desktop_core::budget::Expense],
    tier: ExpenseTier,
    dark: bool,
    t: Tokens,
) -> Element<'a, Message> {
    let title = match tier {
        ExpenseTier::Big => "Big spending categories (rent + travel)",
        ExpenseTier::Regular => {
            "Regular expense categories (grocery + dining + transportation + utility)"
        }
        ExpenseTier::Other => "Other spending categories",
    };
    let data = charts::monthly_expense_by_category(range, expenses, tier);
    if data.series.is_empty() {
        return column![
            text(title.to_string())
                .size(13)
                .font(theme::font(Weight::Medium))
                .color(t.text_primary),
            container(
                text(format!("No {} spending categories in range.", tier.label()))
                    .size(13)
                    .color(t.text_secondary)
            )
            .height(180)
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        ]
        .spacing(8)
        .into();
    }

    if tier == ExpenseTier::Big {
        let series: Vec<_> = data
            .series
            .iter()
            .enumerate()
            .map(|(i, (cat, vals))| {
                (
                    cat.clone(),
                    sam_desktop_core::widgets::pal_color(BIG_PALETTE[i % BIG_PALETTE.len()]),
                    vals.clone(),
                )
            })
            .collect();
        let legend: Vec<_> = series.iter().map(|(n, c, _)| (n.clone(), *c)).collect();
        chart_section(
            title,
            widgets::chart_canvas(
                widgets::BarChart {
                    labels: data.months,
                    series,
                    stacked: true,
                    line_overlay: None,
                    dark,
                },
                280.0,
            ),
            legend,
            dark,
            t,
        )
    } else {
        let series: Vec<_> = data
            .series
            .iter()
            .enumerate()
            .map(|(i, (cat, vals))| LineSeries {
                name: cat.clone(),
                color: sam_desktop_core::widgets::pal_color(PALETTE[i % PALETTE.len()]),
                values: vals.iter().map(|v| Some(*v)).collect(),
            })
            .collect();
        let legend: Vec<_> = series.iter().map(|s| (s.name.clone(), s.color)).collect();
        chart_section(
            title,
            widgets::chart_canvas(
                widgets::LineChart {
                    labels: data.months,
                    series,
                    references: Vec::new(),
                    dark,
                    draw_points: false,
                },
                280.0,
            ),
            legend,
            dark,
            t,
        )
    }
}

fn chart_section<'a>(
    title: &str,
    chart: Element<'a, Message>,
    legend: Vec<(String, Color)>,
    dark: bool,
    t: Tokens,
) -> Element<'a, Message> {
    column![
        text(title.to_string())
            .size(13)
            .font(theme::font(Weight::Medium))
            .color(t.text_primary),
        widgets::legend_wrap(&legend, dark, 5),
        chart,
    ]
    .spacing(8)
    .into()
}

fn donut_card<'a>(
    title: &str,
    data: Vec<(String, f64)>,
    palette: &[&str],
    empty_msg: &str,
    dark: bool,
    t: Tokens,
) -> Element<'a, Message> {
    let content: Element<'_, Message> = if data.is_empty() {
        container(text(empty_msg.to_string()).size(12).color(t.text_secondary))
            .height(200)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
    } else {
        let items: Vec<(String, f64, Color)> = data
            .into_iter()
            .enumerate()
            .map(|(i, (n, v))| {
                (
                    n,
                    v,
                    sam_desktop_core::widgets::pal_color(palette[i % palette.len()]),
                )
            })
            .collect();
        widgets::donut_widget(items, dark, 210.0)
    };
    column![
        text(title.to_string())
            .size(13)
            .font(theme::font(Weight::Medium))
            .color(t.text_primary),
        content,
    ]
    .spacing(8)
    .width(Length::Fill)
    .into()
}

pub(crate) fn header_text(s: &str, t: Tokens, width: Length) -> Element<'static, Message> {
    text(s.to_string())
        .size(11)
        .font(theme::font(Weight::Semibold))
        .color(t.text_secondary)
        .width(width)
        .into()
}

pub(crate) fn header_right(s: &str, t: Tokens, width: f32) -> Element<'static, Message> {
    text(s.to_string())
        .size(11)
        .font(theme::font(Weight::Semibold))
        .color(t.text_secondary)
        .width(Length::Fixed(width))
        .align_x(iced::alignment::Horizontal::Right)
        .into()
}

pub(crate) fn cell_text(
    s: String,
    color: Color,
    semibold: bool,
    width: Length,
) -> Element<'static, Message> {
    let mut tx = text(s).size(12).color(color).width(width);
    if semibold {
        tx = tx.font(theme::font(Weight::Semibold));
    }
    tx.into()
}
