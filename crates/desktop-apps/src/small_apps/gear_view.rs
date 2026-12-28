use std::collections::{BTreeMap, BTreeSet};

use iced::border::Border;
use iced::font::Weight;
use iced::widget::{button, column, container, pick_list, row, text, text_input};
use iced::{Alignment, Color, Element, Length, Padding};
use sam_desktop_core::theme::{self, Tokens};
use sam_desktop_core::widgets;
use sam_desktop_core::wwm::model::{build_by_id, group_label, panel_fields, BUILDS, LEVELS};
use sam_desktop_core::wwm::payoff::{format_change, format_dps, is_priced};
use sam_desktop_core::wwm::types::{
    active_set, affix_fills, all_affixes, compare_to_target, equipped_gears, format_rate,
    matched_affix_ids, set_stats, set_view, slot_target_usage, target_usage, Gear, SetStats,
    WwmGearTrackerData, AFFIX_GROUPS, GEAR_SLOTS, MAX_AFFIXES,
};

use super::gear::{AffixOption, GearMsg, GearTabId, GearUi};

const GAME_SLOT_ROWS: [[&str; 4]; 2] = [
    ["主武器", "副武器", "头盔", "胸甲"],
    ["环", "佩", "胫甲", "腕甲"],
];

impl GearUi {
    pub fn view<'a>(&'a self, dark: bool) -> Element<'a, GearMsg> {
        let t = theme::tokens(dark);
        let Some(doc) = &self.draft else {
            let content: Element<'_, GearMsg> = if self.loading {
                text("加载中…").size(14).color(t.text_secondary).into()
            } else {
                column![
                    text("无法加载数据")
                        .size(16)
                        .font(theme::font(Weight::Semibold)),
                    text(
                        self.load_error
                            .clone()
                            .unwrap_or_else(|| "未知错误。".into())
                    )
                    .size(13)
                    .color(t.danger),
                    button(text("重试").size(13))
                        .style(move |_, s| theme::primary_button(dark, s))
                        .padding([7, 16])
                        .on_press(GearMsg::RetryLoad),
                ]
                .spacing(12)
                .into()
            };
            return container(widgets::card(content, dark)).padding(24).into();
        };

        let active = active_set(doc);
        let view_data = set_view(doc, active);
        let stats = set_stats(&view_data);
        let hero = hero_view(self, &view_data, active.name.as_str(), &stats, dark, t);

        let set_bar = gear_set_bar(self, dark, t);
        let tab_bar = gear_tab_bar(self, dark, t);

        let body: Element<'_, GearMsg> = match self.tab {
            GearTabId::Gear => gear_tab_view(self, &view_data, dark, t),
            GearTabId::Compare => compare_tab_view(self, &view_data, dark, t),
            GearTabId::Payoff => payoff_tab_view(self, &view_data, dark, t),
        };

        column![
            hero,
            container(column![set_bar, tab_bar, body].spacing(20)).padding(Padding {
                top: 20.0,
                right: 24.0,
                bottom: 40.0,
                left: 24.0
            }),
        ]
        .spacing(0)
        .into()
    }
}

fn hero_view(
    ui: &GearUi,
    view_data: &WwmGearTrackerData,
    set_name: &str,
    stats: &SetStats,
    _dark: bool,
    _t: Tokens,
) -> Element<'static, GearMsg> {
    let rate_str = format_rate(stats.filled, stats.required);
    let fills = affix_fills(view_data);
    let dps_info = ui.derived.as_ref().map(|d| d.current_dps);
    let dps_line = match dps_info {
        Some(d) => format!(
            "{} DPS {} · DPS 毕业率 {:.1}%",
            build_by_id(&view_data.dps.build).name,
            format_dps(d.dps),
            d.graduation_rate
        ),
        None => format!("{} · 计算中…", build_by_id(&view_data.dps.build).name),
    };

    let status_line = if stats.required > 0 {
        format!(
            "{}/{} 条目标词条已满足 · 穿戴 {} 件 · {}",
            stats.filled,
            stats.required,
            stats.pieces,
            if stats.graduated {
                "已毕业".to_string()
            } else {
                format!("还差 {} 条", stats.remaining)
            }
        )
    } else {
        "尚未设定目标配装".to_string()
    };

    let left = column![
        text(set_name.to_string())
            .size(13)
            .font(theme::font(Weight::Semibold))
            .color(theme::SLATE_HERO_TEXT),
        row![
            text(rate_str)
                .size(56)
                .font(theme::font(Weight::Bold))
                .color(Color::WHITE),
            text("毕业率").size(17).color(theme::SLATE_HERO_MUTED),
        ]
        .spacing(12)
        .align_y(Alignment::End),
        text(status_line).size(13).color(theme::SLATE_HERO_TEXT),
        text(dps_line).size(12).color(theme::SLATE_HERO_MUTED),
    ]
    .spacing(8);

    let right: Element<'_, GearMsg> = if fills.is_empty() {
        text("在「配装对比」中设定每个部位想要的词条。")
            .size(12)
            .color(theme::SLATE_HERO_MUTED)
            .into()
    } else {
        let mut grid_rows = Vec::new();
        for chunk in fills.chunks(3) {
            let mut r = row![].spacing(1);
            for fill in chunk {
                let done = fill.counted >= fill.needed;
                let bg = if done {
                    Color::from_rgb8(0x02, 0x2c, 0x22)
                } else {
                    Color::from_rgb8(0x0f, 0x17, 0x2a)
                };
                let fg = if done {
                    Color::from_rgb8(0xa7, 0xf3, 0xd0)
                } else {
                    Color::from_rgb8(0xe2, 0xe8, 0xf0)
                };
                r = r.push(
                    container(
                        row![
                            text(fill.affix.clone())
                                .size(11)
                                .color(fg)
                                .width(Length::Fill),
                            text(format!("{}/{}", fill.counted, fill.needed))
                                .size(11)
                                .color(fg),
                        ]
                        .spacing(4),
                    )
                    .padding(Padding {
                        top: 6.0,
                        right: 10.0,
                        bottom: 6.0,
                        left: 10.0,
                    })
                    .width(Length::Fixed(170.0))
                    .height(Length::Fixed(32.0))
                    .style(move |_| container::Style {
                        background: Some(bg.into()),
                        ..Default::default()
                    }),
                );
            }
            for _ in chunk.len()..3 {
                r = r.push(
                    container(text("").size(11))
                        .padding(Padding {
                            top: 6.0,
                            right: 10.0,
                            bottom: 6.0,
                            left: 10.0,
                        })
                        .width(Length::Fixed(170.0))
                        .height(Length::Fixed(32.0))
                        .style(|_| container::Style {
                            background: Some(Color::from_rgb8(0x0f, 0x17, 0x2a).into()),
                            ..Default::default()
                        }),
                );
            }
            grid_rows.push(r.into());
        }
        container(column(grid_rows).spacing(1))
            .width(Length::Fixed(512.0))
            .style(|_| container::Style {
                background: Some(Color::from_rgb8(0x33, 0x41, 0x55).into()),
                border: Border {
                    color: Color::from_rgb8(0x33, 0x41, 0x55),
                    width: 1.0,
                    radius: theme::rounded(6.0),
                },
                ..Default::default()
            })
            .into()
    };

    let share = if stats.required > 0 {
        (stats.filled as f32 / stats.required as f32).min(1.0)
    } else {
        0.0
    };
    let bar = widgets::stacked_two_tone_bar(
        share,
        0.0,
        Color::from_rgb8(0x60, 0xa5, 0xfa),
        Color::TRANSPARENT,
        Color::from_rgba(1.0, 1.0, 1.0, 0.12),
        8.0,
    );

    container(
        column![
            container(
                column![
                    text("RANDOM SMALL APPS").size(10).font(theme::font(Weight::Semibold)).color(theme::SLATE_HERO_MUTED),
                    text("燕云十六声 · 装备词条").size(25).font(theme::font(Weight::Bold)).color(Color::WHITE),
                    text("在「配装对比」中设定每个部位想要的词条，记录每件装备调律出的词条。毕业率按当前穿戴的装备计算：整套目标配装每种词条共需几条，由所有穿戴装备共同满足，不论在哪个部位；超出的部分不计，也不能弥补其他词条的缺口。可以追踪多套配装：每套各有目标、穿戴与面板，装备共用。")
                        .size(12)
                        .color(theme::SLATE_HERO_TEXT)
                        .wrapping(text::Wrapping::Word),
                ]
                .spacing(8),
            )
            .padding(Padding { top: 22.0, right: 26.0, bottom: 8.0, left: 26.0 }),
            container(row![left.width(Length::Fill), right].spacing(24).align_y(Alignment::End))
                .padding(Padding { top: 8.0, right: 26.0, bottom: 22.0, left: 26.0 }),
            bar,
        ]
        .spacing(0),
    )
    .width(Length::Fill)
    .style(|_| theme::hero_bg())
    .into()
}

fn gear_set_bar<'a>(ui: &'a GearUi, dark: bool, t: Tokens) -> Element<'a, GearMsg> {
    let Some(doc) = &ui.draft else {
        return column![].into();
    };
    let active = active_set(doc);
    let active_idx = doc.sets.iter().position(|s| s.id == active.id).unwrap_or(0);

    let controls: Element<'_, GearMsg> = if let Some(renaming) = &ui.renaming_set {
        row![
            text_input("配装名称", renaming)
                .on_input(GearMsg::RenameInput)
                .on_submit(GearMsg::CommitRename)
                .style(move |_, s| theme::text_input_style(dark, s))
                .padding(7)
                .size(13)
                .width(Length::Fixed(170.0)),
            button(text("完成").size(12))
                .style(move |_, s| theme::primary_button(dark, s))
                .padding([6, 12])
                .on_press(GearMsg::CommitRename),
            button(text("取消").size(12))
                .style(move |_, s| theme::push_button(dark, s))
                .padding([6, 12])
                .on_press(GearMsg::CancelRename),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
    } else {
        let small_btn = |label: &str, msg: Option<GearMsg>| -> Element<'_, GearMsg> {
            button(text(label.to_string()).size(12))
                .style(move |_, s| theme::push_button(dark, s))
                .padding([5, 11])
                .on_press_maybe(msg)
                .into()
        };
        row![
            small_btn("新建配装", Some(GearMsg::AddSet)),
            small_btn("复制", Some(GearMsg::CopySet)),
            small_btn(
                "前移",
                if active_idx > 0 {
                    Some(GearMsg::MoveSet(-1))
                } else {
                    None
                }
            ),
            small_btn(
                "后移",
                if active_idx + 1 < doc.sets.len() {
                    Some(GearMsg::MoveSet(1))
                } else {
                    None
                }
            ),
            small_btn("重命名", Some(GearMsg::StartRenameSet)),
            small_btn(
                "删除",
                if doc.sets.len() > 1 {
                    Some(GearMsg::AskDeleteSet)
                } else {
                    None
                }
            ),
        ]
        .spacing(6)
        .into()
    };

    let mut summary_rows: Vec<Element<'_, GearMsg>> = Vec::new();
    let mut flat_idx = 0usize;
    for chunk in doc.sets.chunks(4) {
        let mut r = row![].spacing(8);
        for set in chunk {
            let my_index = flat_idx;
            flat_idx += 1;
            let is_active = set.id == active.id;
            let summary = ui
                .derived
                .as_ref()
                .and_then(|d| d.set_summaries.get(my_index));
            let (rate, _build_name, dps_rate) = match summary {
                Some(s) => (s.rate.clone(), s.build_name.clone(), s.dps_rate),
                None => {
                    let v = set_view(doc, set);
                    let st = set_stats(&v);
                    (
                        format_rate(st.filled, st.required),
                        build_by_id(&set.dps.build).name.to_string(),
                        0.0,
                    )
                }
            };
            let dps_rate_txt = if summary.is_some() {
                format!("{dps_rate:.1}%")
            } else {
                "…".to_string()
            };
            let build_lbl = build_by_id(&set.dps.build).name;
            let card_inner = column![
                row![
                    text(set.name.clone())
                        .size(12)
                        .font(theme::font(Weight::Semibold)),
                    text(build_lbl.to_string()).size(11).color(t.text_secondary),
                ]
                .spacing(8),
                text(format!("毕业率 {rate} · DPS毕业率 {dps_rate_txt}"))
                    .size(11)
                    .color(t.text_secondary),
            ]
            .spacing(3);
            r = r.push(
                button(card_inner)
                    .style(move |_, s| set_card_style(dark, is_active, s))
                    .padding(Padding {
                        top: 8.0,
                        right: 12.0,
                        bottom: 8.0,
                        left: 12.0,
                    })
                    .width(Length::Fixed(235.0))
                    .on_press(GearMsg::SetSelected(set.id.clone())),
            );
        }
        summary_rows.push(r.into());
    }

    column![
        row![
            text("配装选择")
                .size(13)
                .font(theme::font(Weight::Semibold))
                .color(t.text_primary),
            iced::widget::Space::new().width(Length::Fill),
            controls,
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        column(summary_rows).spacing(8),
    ]
    .spacing(10)
    .into()
}

fn set_card_style(
    dark: bool,
    active: bool,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let t = theme::tokens(dark);
    let background = if active {
        t.accent_soft
    } else {
        match status {
            iced::widget::button::Status::Hovered => t.hover_bg,
            _ => t.elevated_bg,
        }
    };
    iced::widget::button::Style {
        text_color: t.text_primary,
        background: Some(background.into()),
        border: Border {
            color: if active { t.accent } else { t.push_border },
            width: 1.0,
            radius: theme::rounded(8.0),
        },
        shadow: Default::default(),
        snap: true,
    }
}

fn gear_tab_bar<'a>(ui: &'a GearUi, dark: bool, t: Tokens) -> Element<'a, GearMsg> {
    let tabs = [
        (GearTabId::Gear, "我的装备"),
        (GearTabId::Compare, "配装对比"),
        (GearTabId::Payoff, "收益分析"),
    ];
    let mut r = row![].spacing(4);
    for (id, label) in tabs {
        let active = ui.tab == id;
        r = r.push(
            button(text(label).size(13).font(theme::font(if active {
                Weight::Semibold
            } else {
                Weight::Medium
            })))
            .style(move |_, s| {
                let mut st = theme::toolbar_button(dark, s);
                st.text_color = if active { t.accent } else { t.text_secondary };
                st
            })
            .padding([7, 14])
            .on_press(GearMsg::TabSelected(id)),
        );
    }

    let status: Element<'_, GearMsg> = if ui.saving {
        text("保存中…").size(12).color(t.text_secondary).into()
    } else if let Some((err, _)) = &ui.save_failure {
        row![
            text(format!("保存失败：{err}")).size(12).color(t.danger),
            button(
                text("重试")
                    .size(12)
                    .font(theme::font(Weight::Semibold))
                    .color(t.danger)
            )
            .style(move |_, s| theme::link_button(dark, s))
            .padding([3, 8])
            .on_press(GearMsg::RetrySave),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
    } else {
        text(if is_dirty_gear(ui) {
            "即将保存…"
        } else {
            "已自动保存"
        })
        .size(12)
        .color(t.text_secondary)
        .into()
    };

    container(
        row![r, iced::widget::Space::new().width(Length::Fill), status,].align_y(Alignment::Center),
    )
    .padding(Padding {
        top: 2.0,
        right: 0.0,
        bottom: 8.0,
        left: 0.0,
    })
    .width(Length::Fill)
    .style(move |_| {
        let mut s = theme::toolbar(dark);
        s.border = Border {
            color: t.separator,
            width: 0.0,
            radius: theme::rounded(0.0),
        };
        s
    })
    .into()
}

fn is_dirty_gear(ui: &GearUi) -> bool {
    super::gear::is_dirty(ui)
}

fn gear_tab_view<'a>(
    ui: &'a GearUi,
    view_data: &WwmGearTrackerData,
    dark: bool,
    t: Tokens,
) -> Element<'a, GearMsg> {
    let mut col: iced::widget::Column<'_, GearMsg> = column![].spacing(16);
    if let Some(form) = &ui.gear_form {
        let _ = form;
        col = col.push(gear_form_view(ui, view_data, dark, t));
    } else {
        let mut top = row![];
        if view_data.gears.is_empty() {
            top = top.push(text("还没有装备。先在「配装对比」中设定每个部位想要的词条，再添加装备并填入调律出的词条。同一部位可以录入多件。").size(12).color(t.text_secondary).width(Length::Fill));
        } else {
            top = top.push(iced::widget::Space::new().width(Length::Fill));
        }
        top = top.push(
            button(
                text("添加装备")
                    .size(13)
                    .font(theme::font(Weight::Semibold)),
            )
            .style(move |_, s| theme::primary_button(dark, s))
            .padding([8, 16])
            .on_press(GearMsg::StartAddGear(GEAR_SLOTS[0].to_string())),
        );
        col = col.push(top.align_y(Alignment::Center));
    }

    let needed_by = target_usage(&view_data.target);
    let mut good_ids_map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for g in &view_data.gears {
        good_ids_map.insert(g.id.clone(), matched_affix_ids(g, &view_data.target));
    }

    // Also-worn-by map when multiple sets exist.
    let multi_sets = ui.draft.as_ref().map(|d| d.sets.len() > 1).unwrap_or(false);
    let mut worn_elsewhere: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if multi_sets {
        if let Some(doc) = &ui.draft {
            let active = active_set(doc);
            for set in &doc.sets {
                if set.id == active.id {
                    continue;
                }
                for id in &set.worn {
                    worn_elsewhere
                        .entry(id.clone())
                        .or_default()
                        .push(set.name.clone());
                }
            }
        }
    }

    for row_slots in GAME_SLOT_ROWS {
        let mut r: iced::widget::Row<'_, GearMsg> = row![].spacing(12).align_y(Alignment::Start);
        for slot in row_slots {
            let mut slot_col = column![slot_header(slot, view_data, dark, t)]
                .spacing(8)
                .width(Length::Fill);
            let mut pieces: Vec<&Gear> =
                view_data.gears.iter().filter(|g| g.slot == slot).collect();
            pieces.sort_by(|x, y| {
                let gx = good_ids_map.get(&x.id).map(|s| s.len()).unwrap_or(0);
                let gy = good_ids_map.get(&y.id).map(|s| s.len()).unwrap_or(0);
                gy.cmp(&gx)
                    .then_with(|| (y.equipped as u8).cmp(&(x.equipped as u8)))
            });
            if pieces.is_empty() {
                slot_col = slot_col.push(
                    button(
                        text("未录入")
                            .size(12)
                            .color(t.text_tertiary)
                            .width(Length::Fill)
                            .align_x(iced::alignment::Horizontal::Center),
                    )
                    .style(move |_, s| theme::push_button(dark, s))
                    .padding(18)
                    .width(Length::Fill)
                    .on_press(GearMsg::StartAddGear(slot.to_string())),
                );
            } else {
                for g in pieces {
                    let good_set = good_ids_map.get(&g.id).cloned().unwrap_or_default();
                    let swap = if g.equipped {
                        None
                    } else {
                        ui.derived
                            .as_ref()
                            .and_then(|d| d.gear_swaps.get(&g.id).copied())
                    };
                    let also = if multi_sets {
                        Some(worn_elsewhere.get(&g.id).cloned().unwrap_or_default())
                    } else {
                        None
                    };
                    slot_col = slot_col.push(gear_card_view(
                        g,
                        &needed_by,
                        &good_set,
                        swap.as_ref(),
                        also,
                        dark,
                        t,
                    ));
                }
            }
            r = r.push(slot_col);
        }
        col = col.push(r.width(Length::Fill));
    }
    col.into()
}

fn slot_header(
    slot: &str,
    view_data: &WwmGearTrackerData,
    dark: bool,
    t: Tokens,
) -> Element<'static, GearMsg> {
    let count = view_data.gears.iter().filter(|g| g.slot == slot).count();
    row![
        row![
            text(slot.to_string())
                .size(14)
                .font(theme::font(Weight::Semibold))
                .color(t.text_primary),
            if count > 1 {
                text(format!("{count} 件")).size(11).color(t.text_secondary)
            } else {
                text("").size(11)
            },
        ]
        .spacing(5)
        .align_y(Alignment::End)
        .width(Length::Fill),
        button(text("＋").size(14).color(t.accent))
            .style(move |_, s| theme::link_button(dark, s))
            .padding([2, 6])
            .on_press(GearMsg::StartAddGear(slot.to_string())),
    ]
    .align_y(Alignment::Center)
    .into()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Match,
    Plain,
    Empty,
    Missing,
}

fn affix_stack(
    rows: Vec<(String, String, Tone)>,
    dark: bool,
    t: Tokens,
) -> Element<'static, GearMsg> {
    let mut padded = rows;
    while padded.len() < MAX_AFFIXES {
        padded.push(("—".into(), String::new(), Tone::Empty));
    }
    let mut col = column![].spacing(1);
    for (label, detail, tone) in padded.into_iter().take(MAX_AFFIXES) {
        let (bg, fg) = match tone {
            Tone::Match if dark => (
                Color::from_rgb8(0x13, 0x30, 0x26),
                Color::from_rgb8(0x6e, 0xe7, 0xb7),
            ),
            Tone::Match => (
                Color::from_rgb8(0xec, 0xfd, 0xf5),
                Color::from_rgb8(0x06, 0x5f, 0x46),
            ),
            Tone::Missing if dark => (
                Color::from_rgba(0.6, 0.1, 0.1, 0.35),
                Color::from_rgb8(0xfc, 0xa5, 0xa5),
            ),
            Tone::Missing => (t.danger_soft, t.danger),
            Tone::Plain => (Color::TRANSPARENT, t.text_primary),
            Tone::Empty => (Color::TRANSPARENT, t.text_tertiary),
        };
        let mut inner = row![text(label).size(12).color(fg).width(Length::Fill)];
        if !detail.is_empty() {
            inner = inner.push(
                text(detail)
                    .size(11)
                    .color(fg)
                    .width(Length::Fixed(64.0))
                    .align_x(iced::alignment::Horizontal::Right),
            );
        }
        col = col.push(
            container(inner.width(Length::Fill))
                .padding(Padding {
                    top: 6.0,
                    right: 8.0,
                    bottom: 6.0,
                    left: 8.0,
                })
                .height(Length::Fixed(30.0))
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(bg.into()),
                    ..Default::default()
                }),
        );
    }
    container(col)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(
                if dark {
                    Color::from_rgb8(0x33, 0x33, 0x38)
                } else {
                    t.separator
                }
                .into(),
            ),
            border: Border {
                color: t.separator,
                width: 1.0,
                radius: theme::rounded(6.0),
            },
            ..Default::default()
        })
        .into()
}

fn change_color(pct: f64, t: Tokens) -> Color {
    if pct.abs() < 0.005 {
        t.text_secondary
    } else if pct > 0.0 {
        t.success
    } else {
        t.danger
    }
}

fn gear_card_view(
    gear: &Gear,
    needed_by: &BTreeMap<String, usize>,
    good_ids: &BTreeSet<String>,
    swap: Option<&sam_desktop_core::wwm::payoff::DpsChange>,
    also_worn_by: Option<Vec<String>>,
    dark: bool,
    t: Tokens,
) -> Element<'static, GearMsg> {
    let good = gear
        .affixes
        .iter()
        .filter(|a| good_ids.contains(&a.id))
        .count();
    let badge_bg = if good > 0 { t.success } else { t.text_tertiary };
    let mut rows = Vec::new();
    for rolled in &gear.affixes {
        let counts = good_ids.contains(&rolled.id);
        rows.push((
            rolled.affix.clone(),
            if rolled.value.is_empty() {
                String::new()
            } else {
                rolled.value.clone()
            },
            if counts { Tone::Match } else { Tone::Plain },
        ));
    }
    for _ in gear.affixes.len()..gear.affix_count {
        rows.push(("未调律".into(), String::new(), Tone::Empty));
    }

    let mut summary = row![text(if needed_by.is_empty() {
        "未设目标配装".into()
    } else {
        format!("{good} 条符合目标")
    })
    .size(11)
    .color(t.text_secondary)];
    if let Some(swap) = swap {
        summary = summary.push(
            text(format!(" · 换上 {}", format_change(swap.percent, 2)))
                .size(11)
                .font(theme::font(Weight::Semibold))
                .color(change_color(swap.percent, t)),
        );
    }

    let score_badge: Element<'_, GearMsg> = container(
        text(format!("{}/{}", good, gear.affix_count))
            .size(11)
            .font(theme::font(Weight::Bold))
            .color(Color::WHITE),
    )
    .padding([2, 7])
    .style(move |_| container::Style {
        background: Some(badge_bg.into()),
        border: Border {
            radius: theme::rounded(5.0),
            ..Default::default()
        },
        ..Default::default()
    })
    .into();
    let equipped_badge: Element<'_, GearMsg> = if gear.equipped {
        container(text("已穿戴").size(10).color(t.success))
            .padding([2, 6])
            .style(move |_| container::Style {
                background: Some(t.success_soft.into()),
                border: Border {
                    radius: theme::rounded(4.0),
                    ..Default::default()
                },
                ..Default::default()
            })
            .into()
    } else {
        container(text("")).into()
    };
    let mut col = column![
        row![
            text(gear.name.clone())
                .size(14)
                .font(theme::font(Weight::Semibold))
                .color(t.text_primary)
                .width(Length::Fill),
            equipped_badge,
            score_badge,
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        iced::widget::progress_bar(
            0.0..=1.0,
            if gear.affix_count > 0 {
                (good as f32 / gear.affix_count as f32).min(1.0)
            } else {
                0.0
            }
        )
        .girth(Length::Fixed(6.0))
        .style(move |_| theme::progress_bar_style(dark, t.success)),
        summary,
    ]
    .spacing(6);

    if let Some(names) = also_worn_by {
        let line = if names.is_empty() {
            " ".to_string()
        } else if gear.equipped {
            format!("也穿戴于 {}", names.join("、"))
        } else {
            format!("{} 穿戴中", names.join("、"))
        };
        col = col.push(text(line).size(10).color(t.text_secondary));
    }

    col = col.push(affix_stack(rows, dark, t)).push(
        row![
            small_card_btn(
                if gear.equipped { "卸下" } else { "穿戴" },
                Some(GearMsg::ToggleEquipped(gear.id.clone())),
                false,
                dark
            ),
            small_card_btn(
                "编辑",
                Some(GearMsg::StartEditGear(gear.id.clone())),
                false,
                dark
            ),
            small_card_btn(
                "删除",
                Some(GearMsg::DeleteGear(gear.id.clone())),
                true,
                dark
            ),
        ]
        .spacing(6),
    );

    widgets::card(col, dark)
}

fn small_card_btn<'a>(
    label: &str,
    msg: Option<GearMsg>,
    danger: bool,
    dark: bool,
) -> Element<'a, GearMsg> {
    button(
        text(label.to_string())
            .size(11)
            .font(theme::font(Weight::Medium)),
    )
    .style(move |_, s| {
        if danger {
            theme::danger_outline_button(dark, s)
        } else {
            theme::push_button(dark, s)
        }
    })
    .padding([5, 4])
    .width(Length::Fill)
    .on_press_maybe(msg)
    .into()
}

fn affix_options(
    value: &str,
    wanted: &BTreeMap<String, usize>,
    empty_label: Option<&str>,
    reroll: Option<&[String]>,
) -> Vec<AffixOption> {
    let mut out = Vec::new();
    if let Some(el) = empty_label {
        out.push(AffixOption {
            affix: String::new(),
            label: el.to_string(),
        });
    }
    let affix_list = all_affixes();
    for (pos, aff) in affix_list.iter().enumerate() {
        let n = wanted.get(*aff).copied().unwrap_or(0);
        let mut label = if n > 0 {
            if n > 1 {
                format!("{aff}（目标 ×{n}）")
            } else {
                format!("{aff}（目标）")
            }
        } else {
            aff.to_string()
        };
        if *aff != value {
            if let Some(notes) = reroll {
                if let Some(note) = notes.get(pos) {
                    if !note.is_empty() {
                        label = format!("{label}  {note}");
                    }
                }
            }
        }
        out.push(AffixOption {
            affix: aff.to_string(),
            label,
        });
    }
    out
}

fn gear_form_view<'a>(
    ui: &'a GearUi,
    view_data: &WwmGearTrackerData,
    dark: bool,
    t: Tokens,
) -> Element<'a, GearMsg> {
    let form = match ui.gear_form.as_ref() {
        Some(f) => f,
        None => return column![].into(),
    };
    let wanted = slot_target_usage(&view_data.target, &form.slot);
    let mut col = column![
        text(if form.initial_id.is_none() {
            "添加装备"
        } else {
            "编辑装备"
        })
        .size(15)
        .font(theme::font(Weight::Semibold))
        .color(t.text_primary),
        row![
            column![
                text("名称").size(12).color(t.text_secondary),
                text_input("默认名称", &form.name)
                    .on_input(GearMsg::FormName)
                    .style(move |_, s| theme::text_input_style(dark, s))
                    .padding(8)
                    .size(13)
                    .width(Length::Fill),
            ]
            .spacing(4)
            .width(Length::Fill),
            column![
                text("部位").size(12).color(t.text_secondary),
                pick_list(
                    GEAR_SLOTS.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                    Some(form.slot.clone()),
                    GearMsg::FormSlot
                )
                .style(move |_, s| theme::pick_list_style(dark, s))
                .padding(8)
                .text_size(13)
                .width(Length::Fill),
            ]
            .spacing(4)
            .width(Length::Fixed(150.0)),
            column![
                text("词条数").size(12).color(t.text_secondary),
                pick_list(
                    vec![
                        "1".to_string(),
                        "2".to_string(),
                        "3".to_string(),
                        "4".to_string(),
                        "5".to_string()
                    ],
                    Some(form.affix_count.to_string()),
                    |s: String| GearMsg::FormAffixCount(s)
                )
                .style(move |_, s| theme::pick_list_style(dark, s))
                .padding(8)
                .text_size(13)
                .width(Length::Fixed(90.0)),
            ]
            .spacing(4),
        ]
        .spacing(12),
        text("已调律词条").size(12).color(t.text_secondary),
    ]
    .spacing(12);

    let mut rows_col = column![].spacing(8);
    let limit = form.affixes.len().min(form.affix_count);
    for (i, rolled) in form.affixes.iter().enumerate().take(limit) {
        let notes = ui
            .derived
            .as_ref()
            .and_then(|d| d.form_preview.as_ref())
            .and_then(|p| p.reroll_notes.get(i))
            .map(Vec::as_slice);
        let opts = affix_options(&rolled.affix, &wanted, None, notes);
        let selected = opts.iter().find(|o| o.affix == rolled.affix).cloned();
        rows_col = rows_col.push(
            row![
                pick_list(opts, selected, move |o: AffixOption| {
                    GearMsg::FormAffixChanged(i, o.affix)
                })
                .style(move |_, s| theme::pick_list_style(dark, s))
                .padding(7)
                .text_size(12)
                .width(Length::Fill),
                text_input("数值（空为满值）", &rolled.value)
                    .on_input(move |v| GearMsg::FormValueChanged(i, v))
                    .style(move |_, s| theme::text_input_style(dark, s))
                    .padding(7)
                    .size(12)
                    .width(Length::Fixed(140.0)),
                button(text("✕").size(14).color(t.text_tertiary))
                    .style(move |_, s| theme::link_button(dark, s))
                    .padding([4, 8])
                    .on_press(GearMsg::FormRemoveAffix(i)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    col = col.push(rows_col);
    col = col.push(
        row![
            button(text("添加词条").size(12))
                .style(move |_, s| theme::push_button(dark, s))
                .padding([6, 12])
                .on_press_maybe(if form.affixes.len() < form.affix_count {
                    Some(GearMsg::FormAddAffix)
                } else {
                    None
                }),
            text(format!(
                "已调律 {}/{} 条",
                form.affixes.len().min(form.affix_count),
                form.affix_count
            ))
            .size(12)
            .color(t.text_secondary),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    );

    if let Some(preview) = ui.derived.as_ref().and_then(|d| d.form_preview.as_ref()) {
        let ch = preview.live_change;
        col = col.push(
            container(
                text(format!(
                    "{}：DPS {} · {} → {} · DPS 毕业率 {:.1}% → {:.1}%",
                    preview.live_label,
                    format_change(ch.percent, 2),
                    format_dps(ch.before.dps),
                    format_dps(ch.after.dps),
                    ch.before.graduation_rate,
                    ch.after.graduation_rate
                ))
                .size(12)
                .color(change_color(ch.percent, t)),
            )
            .padding(10)
            .width(Length::Fill)
            .style(move |_| theme::code_block(dark)),
        );
    }

    col = col.push(
        row![
            iced::widget::Space::new().width(Length::Fill),
            button(text("取消").size(13))
                .style(move |_, s| theme::push_button(dark, s))
                .padding([7, 16])
                .on_press(GearMsg::CancelGearForm),
            button(
                text(if form.initial_id.is_none() {
                    "添加"
                } else {
                    "保存修改"
                })
                .size(13)
                .font(theme::font(Weight::Semibold))
            )
            .style(move |_, s| theme::primary_button(dark, s))
            .padding([7, 18])
            .on_press(GearMsg::FormSubmit),
        ]
        .spacing(10),
    );

    widgets::card(col, dark)
}

fn compare_tab_view(
    ui: &GearUi,
    view_data: &WwmGearTrackerData,
    dark: bool,
    t: Tokens,
) -> Element<'static, GearMsg> {
    let _ = 0;
    let comparisons = compare_to_target(view_data);
    let stats = set_stats(view_data);
    let has_target = stats.required > 0;

    let mut top_buttons = row![];
    if ui.compare_editing {
        top_buttons = top_buttons.push(
            button(text("以当前穿戴为目标").size(12))
                .style(move |_, s| theme::push_button(dark, s))
                .padding([7, 14])
                .on_press(GearMsg::CopyWornToTarget),
        );
    }
    top_buttons = top_buttons.push(
        button(
            text(if ui.compare_editing {
                "完成"
            } else {
                "编辑目标配装"
            })
            .size(12)
            .font(theme::font(Weight::Semibold)),
        )
        .style(move |_, s| theme::primary_button(dark, s))
        .padding([7, 14])
        .on_press(GearMsg::ToggleTargetEdit),
    );

    let mut col: iced::widget::Column<'static, GearMsg> = column![widgets::card(
        row![
            column![
                text("当前穿戴 vs 目标配装")
                    .size(12)
                    .color(t.text_secondary),
                text(format_rate(stats.filled, stats.required))
                    .size(34)
                    .font(theme::font(Weight::Bold))
                    .color(t.text_primary),
                text(if has_target {
                    format!(
                        "{}/{} 条目标词条已满足 · {}",
                        stats.filled,
                        stats.required,
                        if stats.graduated {
                            "已毕业".into()
                        } else {
                            format!("还差 {} 条", stats.remaining)
                        }
                    )
                } else {
                    "还没有目标配装。设定每个部位想要的词条，或以当前穿戴为起点。".into()
                })
                .size(12)
                .color(t.text_secondary),
            ]
            .spacing(6)
            .width(Length::Fill),
            top_buttons.align_y(Alignment::End),
        ]
        .align_y(Alignment::End),
        dark,
    ),]
    .spacing(16);

    for row_slots in GAME_SLOT_ROWS {
        let mut r: iced::widget::Row<'_, GearMsg> = row![].spacing(12).align_y(Alignment::Start);
        for slot in row_slots {
            let comparison = comparisons.iter().find(|c| c.slot == slot);
            let mut cell_col = column![text(slot.to_string())
                .size(14)
                .font(theme::font(Weight::Semibold))
                .color(t.text_primary)]
            .spacing(8)
            .width(Length::Fill);
            if let Some(comp) = comparison {
                if ui.compare_editing {
                    let mut editor_col = column![].spacing(6);
                    for row in 0..MAX_AFFIXES {
                        let val = comp.target.get(row).map(String::as_str).unwrap_or("");
                        let opts = affix_options(val, &BTreeMap::new(), Some("（空）"), None);
                        let selected = opts.iter().find(|o| o.affix == val).cloned();
                        editor_col = editor_col.push(
                            pick_list(opts, selected, {
                                let s = slot.to_string();
                                move |o: AffixOption| {
                                    GearMsg::TargetSlotAffix(s.clone(), row, o.affix)
                                }
                            })
                            .style(move |_, s| theme::pick_list_style(dark, s))
                            .padding(6)
                            .text_size(11)
                            .width(Length::Fill),
                        );
                    }
                    cell_col = cell_col.push(widgets::card(editor_col, dark));
                } else {
                    let mut rows = Vec::new();
                    for aff in &comp.matched {
                        rows.push((aff.clone(), "✓".into(), Tone::Match));
                    }
                    let n = comp.missing.len().max(comp.extra.len());
                    for i in 0..n {
                        let want = comp.missing.get(i);
                        let have = comp.extra.get(i);
                        match (want, have) {
                            (Some(w), Some(h)) => {
                                rows.push((format!("缺 {w}"), h.clone(), Tone::Missing))
                            }
                            (Some(w), None) => {
                                rows.push((format!("缺 {w}"), String::new(), Tone::Missing))
                            }
                            (None, Some(h)) => rows.push((h.clone(), "目标外".into(), Tone::Plain)),
                            (None, None) => {}
                        }
                    }
                    let done = !comp.target.is_empty() && comp.missing.is_empty();
                    let inner = column![
                        row![
                            text(
                                comp.worn
                                    .as_ref()
                                    .map(|g| g.name.as_str())
                                    .unwrap_or("未穿戴")
                                    .to_string()
                            )
                            .size(13)
                            .font(theme::font(Weight::Semibold))
                            .color(t.text_primary)
                            .width(Length::Fill),
                            text(if !comp.target.is_empty() {
                                format!("{}/{}", comp.matched.len(), comp.target.len())
                            } else {
                                "未设目标".into()
                            })
                            .size(11)
                            .color(t.text_secondary),
                        ]
                        .align_y(Alignment::Center),
                        affix_stack(rows, dark, t),
                    ]
                    .spacing(10);
                    let _ = done;
                    cell_col = cell_col.push(widgets::card(inner, dark));
                }
            }
            r = r.push(cell_col);
        }
        col = col.push(r.width(Length::Fill));
    }

    if !ui.compare_editing {
        let wanted_by = target_usage(&view_data.target);
        let worn_by = sam_desktop_core::wwm::types::affix_usage(&equipped_gears(view_data));
        let fills = affix_fills(view_data);
        let counted_by: BTreeMap<String, usize> =
            fills.iter().map(|f| (f.affix.clone(), f.counted)).collect();
        let mut affix_rows = Vec::new();
        for (_, group) in AFFIX_GROUPS {
            for aff in group.iter().copied() {
                if wanted_by.contains_key(aff) || worn_by.contains_key(aff) {
                    affix_rows.push(aff);
                }
            }
        }
        if !affix_rows.is_empty() {
            let mut tbl = column![row![
                text("词条")
                    .size(11)
                    .color(t.text_secondary)
                    .width(Length::Fill),
                text("目标")
                    .size(11)
                    .color(t.text_secondary)
                    .width(Length::Fixed(80.0)),
                text("满足")
                    .size(11)
                    .color(t.text_secondary)
                    .width(Length::Fixed(80.0)),
                text("穿戴")
                    .size(11)
                    .color(t.text_secondary)
                    .width(Length::Fixed(80.0)),
            ]
            .spacing(8),]
            .spacing(4);
            for aff in affix_rows {
                let wanted = wanted_by.get(aff).copied().unwrap_or(0);
                let counted = counted_by.get(aff).copied().unwrap_or(0);
                let have = worn_by.get(aff).copied().unwrap_or(0);
                let c_col = if wanted == 0 {
                    t.text_secondary
                } else if counted >= wanted {
                    t.success
                } else {
                    t.danger
                };
                tbl = tbl.push(
                    row![
                        text(aff.to_string())
                            .size(12)
                            .color(t.text_primary)
                            .width(Length::Fill),
                        text(wanted.to_string())
                            .size(12)
                            .color(t.text_primary)
                            .width(Length::Fixed(80.0)),
                        text(counted.to_string())
                            .size(12)
                            .color(c_col)
                            .width(Length::Fixed(80.0)),
                        text(have.to_string())
                            .size(12)
                            .color(t.text_secondary)
                            .width(Length::Fixed(80.0)),
                    ]
                    .spacing(8)
                    .padding([5, 0]),
                );
            }
            col = col.push(widgets::card(
                column![
                    text("词条")
                        .size(14)
                        .font(theme::font(Weight::Semibold))
                        .color(t.text_primary),
                    tbl
                ]
                .spacing(10),
                dark,
            ));
        }
    }

    col.into()
}

fn payoff_tab_view<'a>(
    ui: &'a GearUi,
    view_data: &WwmGearTrackerData,
    dark: bool,
    t: Tokens,
) -> Element<'a, GearMsg> {
    let info = build_by_id(&view_data.dps.build);
    let fields = panel_fields(info);
    let dps = ui.derived.as_ref().map(|d| d.current_dps);
    let entered = view_data.dps.panels.get(info.id);
    let is_preset = entered.map(|m| m.is_empty()).unwrap_or(true);

    let build_names: Vec<String> = BUILDS.iter().map(|b| b.name.to_string()).collect();
    let level_opts: Vec<String> = LEVELS.iter().map(|l| l.to_string()).collect();

    let mut top_right = row![
        column![
            text("流派").size(11).color(t.text_secondary),
            pick_list(
                build_names,
                Some(info.name.to_string()),
                GearMsg::BuildSelected
            )
            .style(move |_, s| theme::pick_list_style(dark, s))
            .padding(7)
            .text_size(12)
            .width(Length::Fixed(130.0)),
        ]
        .spacing(3),
        column![
            text("角色等级").size(11).color(t.text_secondary),
            pick_list(
                level_opts,
                Some(view_data.dps.level.to_string()),
                GearMsg::LevelSelected
            )
            .style(move |_, s| theme::pick_list_style(dark, s))
            .padding(7)
            .text_size(12)
            .width(Length::Fixed(100.0)),
        ]
        .spacing(3),
    ]
    .spacing(8)
    .align_y(Alignment::End);

    if ui.editing_panel {
        top_right = top_right.push(
            button(text("恢复毕业面板").size(12))
                .style(move |_, s| theme::push_button(dark, s))
                .padding([7, 12])
                .on_press_maybe(if !is_preset {
                    Some(GearMsg::ResetPanelToPreset)
                } else {
                    None
                }),
        );
    }
    top_right = top_right.push(
        button(
            text(if ui.editing_panel {
                "完成"
            } else {
                "编辑面板"
            })
            .size(12)
            .font(theme::font(Weight::Semibold)),
        )
        .style(move |_, s| theme::primary_button(dark, s))
        .padding([7, 14])
        .on_press(GearMsg::TogglePanelEdit),
    );

    let mut top_col = column![row![
        column![
            text(format!("{} · 当前面板", info.name))
                .size(12)
                .color(t.text_secondary),
            text(dps.map(|d| format_dps(d.dps)).unwrap_or_else(|| "…".into()))
                .size(34)
                .font(theme::font(Weight::Bold))
                .color(t.text_primary),
            text(
                format!(
                    "DPS 毕业率 {}",
                    dps.map(|d| format!("{:.1}%", d.graduation_rate))
                        .unwrap_or_else(|| "…".into())
                ) + if is_preset {
                    " · 正在使用计算器的毕业面板，填入自己的面板后收益更准"
                } else {
                    ""
                }
            )
            .size(12)
            .color(t.text_secondary),
        ]
        .spacing(4)
        .width(Length::Fill),
        top_right,
    ]
    .spacing(16)
    .align_y(Alignment::End),]
    .spacing(14);

    if ui.editing_panel {
        let mut inner = top_col;
        inner = inner.push(text(format!("填入穿着当前装备时游戏内的{}面板，每个流派分别保存。所有收益都以此为基准：去掉一条词条就从面板中减去它，换上一条就加上它。灰色的项目当前不影响计算。", info.name)).size(12).color(t.text_secondary));

        let mut groups: Vec<String> = Vec::new();
        for f in fields {
            if !groups.contains(&f.group) {
                groups.push(f.group.clone());
            }
        }
        for group in groups {
            let group_fields: Vec<_> = fields.iter().filter(|f| f.group == group).collect();
            let mut grid: iced::widget::Column<'_, GearMsg> = column![].spacing(8);
            for chunk in group_fields.chunks(4) {
                let mut r: iced::widget::Row<'_, GearMsg> = row![].spacing(10);
                for f in chunk {
                    let inert = ui
                        .derived
                        .as_ref()
                        .map(|d| d.inert.contains(&f.path))
                        .unwrap_or(false);
                    let label = if f.percent || f.raw_percent {
                        format!("{} %", f.label)
                    } else {
                        f.label.clone()
                    };
                    let current: &str = ui
                        .panel_inputs
                        .get(&f.path)
                        .map(String::as_str)
                        .unwrap_or("0");
                    let path = f.path.clone();
                    let field_col: Element<'_, GearMsg> = column![
                        text(label).size(11).color(if inert {
                            t.text_tertiary
                        } else {
                            t.text_secondary
                        }),
                        text_input("", current)
                            .on_input(move |v| GearMsg::PanelFieldInput(path.clone(), v))
                            .style(move |_, s| theme::text_input_style(dark, s))
                            .padding(6)
                            .size(12)
                            .width(Length::Fill),
                    ]
                    .spacing(4)
                    .width(Length::Fill)
                    .into();
                    r = r.push(field_col);
                }
                for _ in chunk.len()..4 {
                    r = r.push(iced::widget::Space::new().width(Length::Fill));
                }
                grid = grid.push(r);
            }
            inner = inner.push(
                column![
                    text(group_label(&group))
                        .size(12)
                        .font(theme::font(Weight::Semibold))
                        .color(t.text_primary),
                    grid
                ]
                .spacing(8),
            );
        }
        top_col = inner;
    }

    let mut col = column![widgets::card(top_col, dark)].spacing(16);

    // 换一条词条
    let mut worn_col = column![
        text("换一条词条").size(14).font(theme::font(Weight::Semibold)).color(t.text_primary),
        text("穿戴装备上的每条词条：去掉它损失多少，以及调律成哪条满值词条收益最大。未填数值的词条按满值计算。").size(12).color(t.text_secondary),
    ].spacing(6);

    let worn = ui
        .derived
        .as_ref()
        .map(|d| d.payoff_worn.as_slice())
        .unwrap_or(&[]);
    if worn.is_empty() {
        worn_col = worn_col.push(
            text(if ui.derived.is_none() {
                "计算中…"
            } else {
                "还没有穿戴的装备词条。"
            })
            .size(12)
            .color(t.text_secondary),
        );
    } else {
        let mut rows_col = column![row![
            text("装备")
                .size(11)
                .color(t.text_secondary)
                .width(Length::Fixed(200.0)),
            text("词条")
                .size(11)
                .color(t.text_secondary)
                .width(Length::Fixed(160.0)),
            text("去掉")
                .size(11)
                .color(t.text_secondary)
                .width(Length::Fixed(95.0)),
            text("最佳替换")
                .size(11)
                .color(t.text_secondary)
                .width(Length::Fill),
            text("替换收益")
                .size(11)
                .color(t.text_secondary)
                .width(Length::Fixed(100.0)),
        ]
        .spacing(8),]
        .spacing(4);
        for w in worn {
            let best_name = w
                .best
                .as_ref()
                .map(|(a, amt, _)| format!("{a} {amt}"))
                .unwrap_or_else(|| "—".into());
            let best_pct = w.best.as_ref().map(|(_, _, c)| c.percent).unwrap_or(0.0);
            rows_col = rows_col.push(
                row![
                    text(format!("{} {}", w.gear.slot, w.gear.name))
                        .size(12)
                        .color(t.text_primary)
                        .width(Length::Fixed(200.0)),
                    text(if is_priced(view_data, &w.rolled.affix) {
                        format!("{} {}", w.rolled.affix, trim_amount(w.amount))
                    } else {
                        w.rolled.affix.clone()
                    })
                    .size(12)
                    .color(t.text_primary)
                    .width(Length::Fixed(160.0)),
                    text(format_change(w.removal.percent, 2))
                        .size(12)
                        .color(change_color(w.removal.percent, t))
                        .width(Length::Fixed(95.0)),
                    text(best_name)
                        .size(12)
                        .color(t.text_primary)
                        .width(Length::Fill),
                    text(if w.best.is_some() {
                        format_change(best_pct, 2)
                    } else {
                        "—".into()
                    })
                    .size(12)
                    .font(theme::font(Weight::Semibold))
                    .color(change_color(best_pct, t))
                    .width(Length::Fixed(100.0)),
                ]
                .spacing(8)
                .padding([6, 0]),
            );
        }
        worn_col = worn_col.push(rows_col);
    }
    col = col.push(widgets::card(worn_col, dark));

    // 多一条满值词条
    let marginals = ui
        .derived
        .as_ref()
        .map(|d| d.payoff_marginals.as_slice())
        .unwrap_or(&[]);
    let mut marg_col = column![
        text("多一条满值词条")
            .size(14)
            .font(theme::font(Weight::Semibold))
            .color(t.text_primary),
        text(format!(
            "在当前面板上再加一条 {} 级满值词条的收益。精准、会心、会意按判定抗性折算后计入面板。",
            view_data.dps.level
        ))
        .size(12)
        .color(t.text_secondary),
    ]
    .spacing(6);
    let mut m_rows = column![row![
        text("词条")
            .size(11)
            .color(t.text_secondary)
            .width(Length::Fill),
        text("满值")
            .size(11)
            .color(t.text_secondary)
            .width(Length::Fixed(90.0)),
        text("DPS")
            .size(11)
            .color(t.text_secondary)
            .width(Length::Fixed(110.0)),
        text("DPS 毕业率")
            .size(11)
            .color(t.text_secondary)
            .width(Length::Fixed(110.0)),
    ]
    .spacing(8),]
    .spacing(3);
    for m in marginals {
        let grad_diff = format_change(
            m.change.after.graduation_rate - m.change.before.graduation_rate,
            2,
        )
        .replace('%', "");
        m_rows = m_rows.push(
            row![
                text(m.affix.clone())
                    .size(12)
                    .color(t.text_primary)
                    .width(Length::Fill),
                text(trim_amount(m.amount))
                    .size(12)
                    .color(t.text_secondary)
                    .width(Length::Fixed(90.0)),
                text(format_change(m.change.percent, 2))
                    .size(12)
                    .font(theme::font(Weight::Semibold))
                    .color(change_color(m.change.percent, t))
                    .width(Length::Fixed(110.0)),
                text(grad_diff)
                    .size(12)
                    .color(change_color(m.change.percent, t))
                    .width(Length::Fixed(110.0)),
            ]
            .spacing(8)
            .padding([5, 0]),
        );
    }
    marg_col = marg_col.push(m_rows);
    let main_weapon_label = fields
        .iter()
        .find(|f| f.path == format!("weaponBonus.{}", info.main_weapon))
        .map(|f| f.label.as_str())
        .unwrap_or(info.main_weapon);
    marg_col = marg_col.push(text(format!("公式与数据取自 wherewindsmeetcalculator.com 的{}计算器，套装、心法等设定沿用其默认配置。武学增效按{}计；体、御、气血、防御等不影响输出的词条不参与计算，计算器公式未用到的项（如部分流派的首领增伤）收益为零。", info.name, main_weapon_label)).size(11).color(t.text_secondary));
    col = col.push(widgets::card(marg_col, dark));

    col.into()
}

fn trim_amount(v: f64) -> String {
    format!("{v}")
}
