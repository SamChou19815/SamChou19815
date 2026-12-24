//! The view: a pure function from [`State`] to an [`Element`] tree. Layout and
//! chrome follow native macOS patterns: an inline unified toolbar with a
//! centered segmented control, an inset-pill source-list sidebar, toolbar
//! actions, and standard AppKit-style push buttons.

use iced::font::Weight;
use iced::widget::scrollable::Scrollbar;
use iced::widget::text::{Span, Wrapping};
use iced::widget::{
    button, checkbox, column, container, mouse_area, rich_text, row, rule, scrollable, span, stack,
    text, text_editor, text_input, tooltip, Space,
};
use iced::{Alignment, Border, Color, Element, Font, Length, Padding};

use super::theme;
use super::{Dialog, Message, State, NOTES_TAB, TABS};

pub fn view(state: &State) -> Element<'_, Message> {
    let dark = state.dark;
    let body = match state.tab {
        NOTES_TAB => notes_tab(state),
        _ => graph_tab(state),
    };
    let app = container(
        column![
            toolbar(state),
            rule::horizontal(1.0).style(move |_theme| theme::rule(dark)),
            container(body)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_theme| theme::solid_background(dark)),
        ]
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_theme| theme::window_container(dark));

    match dialog(state) {
        Some(card_el) => overlay(app.into(), card_el, dark),
        None => app.into(),
    }
}

fn label(content: impl Into<String>, size: f32, color: Color) -> Element<'static, Message> {
    text(content.into()).size(size).color(color).into()
}

fn weighted_label(
    content: impl Into<String>,
    size: f32,
    weight: Weight,
    color: Color,
) -> Element<'static, Message> {
    text(content.into())
        .size(size)
        .font(theme::font(weight))
        .color(color)
        .into()
}

fn hairline_v(dark: bool) -> Element<'static, Message> {
    container(Space::new().width(1.0).height(Length::Fill))
        .width(1.0)
        .height(Length::Fill)
        .style(move |_theme| container::Style {
            background: Some(theme::tokens(dark).separator.into()),
            ..Default::default()
        })
        .into()
}

// --- buttons ------------------------------------------------------------------

fn push_button(label: &str, message: Message, dark: bool) -> Element<'static, Message> {
    button(text(label.to_string()).size(13.0))
        .on_press(message)
        .padding(Padding::new(4.0).left(11.0).right(11.0))
        .style(move |_theme, status| theme::push_button(dark, status))
        .into()
}

fn primary_button(label: &str, message: Message, dark: bool) -> Element<'static, Message> {
    button(text(label.to_string()).size(13.0))
        .on_press(message)
        .padding(Padding::new(4.0).left(13.0).right(13.0))
        .style(move |_theme, status| theme::primary_button(dark, status))
        .into()
}

fn danger_filled_button(label: &str, message: Message, dark: bool) -> Element<'static, Message> {
    button(text(label.to_string()).size(13.0))
        .on_press(message)
        .padding(Padding::new(4.0).left(13.0).right(13.0))
        .style(move |_theme, status| theme::danger_button(dark, status))
        .into()
}

fn toolbar_text_button(
    label: &str,
    message: Message,
    text_color: Color,
    weight: Weight,
    dark: bool,
) -> Element<'static, Message> {
    let label_el = container(text(label.to_string()).size(12.5).font(theme::font(weight)))
        .height(23.0)
        .align_y(Alignment::Center);
    button(label_el)
        .on_press(message)
        .padding(Padding::new(0.0).left(9.0).right(9.0))
        .style(move |_theme, status| theme::toolbar_button(dark, text_color, status))
        .into()
}

fn with_tooltip(
    content: Element<'static, Message>,
    tip: &str,
    dark: bool,
) -> Element<'static, Message> {
    let text_color = theme::tokens(dark).text_primary;
    tooltip(
        content,
        container(text(tip.to_string()).size(11.5).color(text_color)).padding(1.0),
        iced::widget::tooltip::Position::Bottom,
    )
    .gap(8.0)
    .padding(6.0)
    .style(move |_theme| theme::tooltip(dark))
    .into()
}

// --- unified toolbar ----------------------------------------------------------

fn toolbar(state: &State) -> Element<'_, Message> {
    let dark = state.dark;
    let t = theme::tokens(dark);
    let segments: Vec<Element<'_, Message>> = TABS
        .iter()
        .enumerate()
        .map(|(index, title)| segment_button(title, index == state.tab, index, dark))
        .collect();
    let segmented = container(row(segments).spacing(1.0))
        .padding(1.5)
        .style(move |_theme| theme::segment_track(dark));

    let centered = container(segmented)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill);

    let left_buttons: Vec<Element<'_, Message>> = vec![with_tooltip(
        toolbar_text_button(
            "+ New Note",
            Message::AddNode,
            t.text_primary,
            Weight::Normal,
            dark,
        ),
        "New Note (⌘N)",
        dark,
    )];

    let danger_label = if dark {
        iced::color!(0xff6b63)
    } else {
        t.danger
    };
    let right_buttons: Vec<Element<'_, Message>> = if state.tab == NOTES_TAB {
        if state.editing.is_some() {
            vec![toolbar_text_button(
                "Done",
                Message::NoteClosed,
                t.accent,
                Weight::Semibold,
                dark,
            )]
        } else if let Some(node) = state.selected_node() {
            let id = node.id;
            vec![
                toolbar_text_button(
                    "Edit",
                    Message::StartEditing,
                    t.text_primary,
                    Weight::Normal,
                    dark,
                ),
                toolbar_text_button(
                    "Rename",
                    Message::Rename(id),
                    t.text_primary,
                    Weight::Normal,
                    dark,
                ),
                toolbar_text_button(
                    "Link…",
                    Message::LinkClicked,
                    t.text_primary,
                    Weight::Normal,
                    dark,
                ),
                toolbar_text_button(
                    "Delete",
                    Message::AskDelete(id),
                    danger_label,
                    Weight::Normal,
                    dark,
                ),
            ]
        } else {
            Vec::new()
        }
    } else {
        vec![
            toolbar_text_button(
                "Shuffle",
                Message::ShuffleLayout,
                t.text_primary,
                Weight::Normal,
                dark,
            ),
            toolbar_text_button(
                "Fit View",
                Message::FitView,
                t.text_primary,
                Weight::Normal,
                dark,
            ),
        ]
    };

    // On macOS fullsize content view, traffic lights sit ~14.9pt below the
    // window top; a 30.5pt toolbar puts its centered 23pt controls on that
    // exact centerline.
    let left_inset: f32 = if cfg!(target_os = "macos") {
        70.0
    } else {
        12.0
    };
    let edge_row = container(
        row![
            Space::new().width(left_inset),
            row(left_buttons).spacing(4.0).align_y(Alignment::Center),
            Space::new().width(Length::Fill),
            row(right_buttons).spacing(4.0).align_y(Alignment::Center),
        ]
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_y(Alignment::Center);

    container(
        stack![centered, edge_row]
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(30.5)
    .padding(Padding::new(0.0).right(10.0))
    .style(move |_theme| theme::toolbar(dark))
    .into()
}

fn segment_button(
    title: &str,
    active: bool,
    index: usize,
    dark: bool,
) -> Element<'static, Message> {
    button(
        text(title.to_string())
            .size(12.0)
            .font(theme::font(if active {
                Weight::Semibold
            } else {
                Weight::Normal
            }))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(iced::alignment::Vertical::Center),
    )
    .on_press(Message::TabSelected(index))
    .width(78.0)
    .height(20.0)
    .padding(0)
    .style(move |_theme, status| theme::segment_button(dark, active, status))
    .into()
}

// --- notes tab ----------------------------------------------------------------

fn notes_tab(state: &State) -> Element<'_, Message> {
    row![sidebar(state), hairline_v(state.dark), details(state)]
        .height(Length::Fill)
        .width(Length::Fill)
        .into()
}

fn sidebar(state: &State) -> Element<'_, Message> {
    let dark = state.dark;
    let t = theme::tokens(dark);
    let needle = state.filter.to_lowercase();
    let rows: Vec<Element<'_, Message>> = state
        .graph
        .nodes
        .iter()
        .filter(|node| {
            needle.is_empty()
                || node.title.to_lowercase().contains(&needle)
                || node.markdown.to_lowercase().contains(&needle)
        })
        .map(|node| note_row(node, state))
        .collect();

    let list: Element<'_, Message> = if rows.is_empty() {
        container(
            column![
                label("No matching notes", 12.5, t.text_secondary),
                label("Try another search term.", 11.5, t.text_tertiary),
            ]
            .spacing(4.0),
        )
        .width(Length::Fill)
        .padding(Padding::new(24.0).left(8.0).right(8.0))
        .into()
    } else {
        column(rows)
            .spacing(2.0)
            .width(Length::Fill)
            .padding(Padding::new(0.0).bottom(6.0))
            .into()
    };

    // Geometry: sidebar outer left pad 10, right pad 0, width 252.
    // Scrollbar lane = width 4 + 2*margin 2 + spacing 4 = 12pt on the right.
    // -> row pills span x = 10..240 (252 - 12).
    // Search wrapper right pad 12 -> search field also spans x = 10..240.
    // Search text pad left 8, header pad left 8, row button pad left 8 -> all text at x = 18.
    let header = row![
        weighted_label("Notes", 11.5, Weight::Normal, t.text_secondary),
        Space::new().width(Length::Fill),
        label(state.graph.nodes.len().to_string(), 11.5, t.text_tertiary),
    ]
    .align_y(Alignment::Center)
    .padding(Padding {
        top: 0.0,
        right: 12.0,
        bottom: 0.0,
        left: 8.0,
    });

    let search = container(
        text_input("Search", &state.filter)
            .on_input(Message::SearchChanged)
            .size(12.5)
            .padding(Padding {
                top: 4.0,
                bottom: 4.0,
                left: 8.0,
                right: 8.0,
            })
            .style(move |_theme, status| theme::text_input_style(dark, status)),
    )
    .width(Length::Fill)
    .padding(Padding {
        top: 0.0,
        right: 12.0,
        bottom: 0.0,
        left: 0.0,
    });

    let footer_text: Element<'_, Message> = match &state.status {
        Some((msg, is_error)) => text(msg.clone())
            .size(10.5)
            .color(if *is_error {
                t.danger
            } else {
                t.text_secondary
            })
            .wrapping(Wrapping::None)
            .into(),
        None => label(
            format!(
                "{} notes · {} links",
                state.graph.nodes.len(),
                state.graph.edges.len()
            ),
            10.5,
            t.text_tertiary,
        ),
    };
    let footer = container(footer_text)
        .width(Length::Fill)
        .height(22.0)
        .align_y(Alignment::Center)
        .center_x(Length::Fill)
        .padding(Padding {
            top: 0.0,
            right: 12.0,
            bottom: 0.0,
            left: 0.0,
        });

    let pane = column![
        search,
        header,
        scrollable(list)
            .width(Length::Fill)
            .height(Length::Fill)
            .direction(scrollable::Direction::Vertical(
                Scrollbar::new()
                    .width(4.0)
                    .scroller_width(4.0)
                    .margin(2.0)
                    .spacing(4.0),
            ))
            .style(move |_theme, status| theme::scrollable_style(dark, status)),
        footer,
    ]
    .spacing(8.0)
    .width(Length::Fill)
    .height(Length::Fill);

    container(pane)
        .width(252.0)
        .height(Length::Fill)
        .padding(Padding {
            top: 10.0,
            right: 0.0,
            bottom: 4.0,
            left: 10.0,
        })
        .style(move |_theme| theme::sidebar(dark))
        .into()
}

fn note_row<'a>(
    node: &'a super::super::knowledge_graph::Node,
    state: &'a State,
) -> Element<'a, Message> {
    let dark = state.dark;
    let t = theme::tokens(dark);
    let selected = state.selected == Some(node.id);

    let title = text(node.title.clone())
        .size(13.0)
        .font(theme::font(if selected {
            Weight::Semibold
        } else {
            Weight::Normal
        }))
        .color(t.text_primary)
        .wrapping(Wrapping::None)
        .width(Length::Fill);

    let raw_snippet = snippet(&node.markdown);
    let is_blank = raw_snippet.is_empty();
    let preview_text = if is_blank {
        "No additional text".to_string()
    } else {
        truncate_chars(&raw_snippet, 34)
    };
    let preview = text(preview_text)
        .size(11.0)
        .font(if is_blank {
            theme::italic_font()
        } else {
            theme::default_font()
        })
        .color(if selected {
            t.on_selection_secondary
        } else {
            t.text_tertiary
        })
        .wrapping(Wrapping::None)
        .width(Length::Fill);

    button(column![title, preview].spacing(3.0).width(Length::Fill))
        .on_press(Message::SelectNode(node.id))
        .width(Length::Fill)
        .padding(Padding {
            top: 6.0,
            bottom: 6.0,
            left: 8.0,
            right: 8.0,
        })
        .style(move |_theme, status| theme::note_row(dark, selected, status))
        .into()
}

fn snippet(markdown: &str) -> String {
    markdown
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with("```"))
        .map(|line| {
            line.trim_start_matches(['-', '*', '+', '>'])
                .trim()
                .replace("**", "")
                .replace('`', "")
        })
        .unwrap_or_default()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn details(state: &State) -> Element<'_, Message> {
    let dark = state.dark;
    let t = theme::tokens(dark);
    let inner: Element<'_, Message> = match state.selected_node() {
        Some(node) => {
            let editing = state.editing == Some(node.id);
            let neighbors: Vec<(u64, String)> = state
                .graph
                .neighbors(node.id)
                .into_iter()
                .filter_map(|id| {
                    state
                        .graph
                        .nodes
                        .iter()
                        .find(|other| other.id == id)
                        .map(|other| (id, other.title.clone()))
                })
                .collect();

            let mut chips: Vec<Element<'_, Message>> = Vec::new();
            for (id, title) in &neighbors {
                chips.push(
                    button(text(title.clone()).size(12.0))
                        .on_press(Message::SelectNode(*id))
                        .padding(Padding::new(3.5).left(9.0).right(9.0))
                        .style(move |_theme, status| theme::chip(dark, status))
                        .into(),
                );
            }

            let links_section: Element<'_, Message> = if chips.is_empty() {
                label("No linked notes", 12.0, t.text_tertiary)
            } else {
                row(chips)
                    .spacing(6.0)
                    .align_y(Alignment::Center)
                    .wrap()
                    .into()
            };

            let body: Element<'_, Message> = if editing {
                text_editor(&state.draft)
                    .on_action(Message::NoteEdited)
                    .font(theme::font(Weight::Normal))
                    .size(14.0)
                    .line_height(iced::widget::text::LineHeight::Relative(1.45))
                    .placeholder("Write Markdown…")
                    .padding(0)
                    .height(Length::Fill)
                    .style(move |_theme, status| theme::text_editor_style(dark, status))
                    .into()
            } else if node.markdown.trim().is_empty() {
                container(
                    column![
                        label("Nothing written yet.", 14.0, t.text_secondary),
                        Space::new().height(8.0),
                        push_button("Start Writing", Message::StartEditing, dark),
                    ]
                    .spacing(2.0),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .style(move |_theme| container::Style {
                    background: Some(t.code_bg.into()),
                    border: Border {
                        color: t.separator,
                        width: 1.0,
                        radius: theme::rounded(8.0),
                    },
                    ..Default::default()
                })
                .padding(16.0)
                .into()
            } else {
                scrollable(markdown(&node.markdown, &node.title, dark))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .direction(scrollable::Direction::Vertical(
                        Scrollbar::new()
                            .width(6.0)
                            .scroller_width(5.0)
                            .margin(2.0)
                            .spacing(4.0),
                    ))
                    .style(move |_theme, status| theme::scrollable_style(dark, status))
                    .into()
            };

            column![
                text(&node.title)
                    .size(24.0)
                    .font(theme::font(Weight::Semibold))
                    .line_height(iced::widget::text::LineHeight::Relative(1.2))
                    .color(t.text_primary)
                    .width(Length::Fill),
                Space::new().height(10.0),
                links_section,
                Space::new().height(14.0),
                rule::horizontal(1.0).style(move |_theme| theme::rule(dark)),
                Space::new().height(14.0),
                body,
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        }
        None => empty_state(
            "No Note Selected",
            "Choose a note in the sidebar, or create a new one.",
            dark,
        ),
    };

    container(inner)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(Padding {
            top: 22.0,
            right: 28.0,
            bottom: 22.0,
            left: 28.0,
        })
        .style(move |_theme| theme::window_container(dark))
        .into()
}

// --- markdown -----------------------------------------------------------------

type TextSpan = Span<'static, (), Font>;

fn flush_plain(spans: &mut Vec<TextSpan>, plain: &mut String) {
    if !plain.is_empty() {
        spans.push(span(std::mem::take(plain)));
    }
}

fn inline_spans(source: &str) -> Vec<TextSpan> {
    let mut spans: Vec<TextSpan> = Vec::new();
    let mut plain = String::new();
    let mut rest = source;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = after.find("**") {
                flush_plain(&mut spans, &mut plain);
                spans.push(span(after[..end].to_string()).font(theme::font(Weight::Semibold)));
                rest = &after[end + 2..];
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                flush_plain(&mut spans, &mut plain);
                spans.push(
                    span(after[..end].to_string())
                        .font(theme::mono_font())
                        .size(12.5),
                );
                rest = &after[end + 1..];
                continue;
            }
        }
        if rest.starts_with('*') && !rest.starts_with("**") {
            let after = &rest[1..];
            if let Some(end) = after.find('*') {
                if end > 0 {
                    flush_plain(&mut spans, &mut plain);
                    spans.push(span(after[..end].to_string()).font(theme::italic_font()));
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        let ch = rest.chars().next().unwrap_or_default();
        plain.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    flush_plain(&mut spans, &mut plain);
    if spans.is_empty() {
        spans.push(span(String::new()));
    }
    spans
}

fn markdown(source: &str, title: &str, dark: bool) -> Element<'static, Message> {
    let t = theme::tokens(dark);
    let mut items: Vec<Element<'static, Message>> = Vec::new();
    let mut list_buf: Vec<Element<'static, Message>> = Vec::new();
    let mut fence_lines: Vec<String> = Vec::new();
    let mut in_fence = false;

    let flush_list = |items: &mut Vec<Element<'static, Message>>,
                      list_buf: &mut Vec<Element<'static, Message>>| {
        if !list_buf.is_empty() {
            items.push(
                column(std::mem::take(list_buf))
                    .spacing(4.0)
                    .width(Length::Fill)
                    .into(),
            );
        }
    };

    for raw in source.lines() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") {
            if in_fence {
                flush_list(&mut items, &mut list_buf);
                if !fence_lines.is_empty() {
                    let code_col: Element<'static, Message> = column(
                        std::mem::take(&mut fence_lines)
                            .into_iter()
                            .map(|l| {
                                text(if l.is_empty() { " ".to_string() } else { l })
                                    .size(12.5)
                                    .font(theme::mono_font())
                                    .color(t.text_primary)
                                    .into()
                            })
                            .collect::<Vec<Element<'static, Message>>>(),
                    )
                    .spacing(3.0)
                    .into();
                    items.push(
                        container(code_col)
                            .width(Length::Fill)
                            .padding(Padding::new(10.0).left(12.0).right(12.0))
                            .style(move |_theme| theme::code_block(dark))
                            .into(),
                    );
                }
            }
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            fence_lines.push(raw.to_string());
            continue;
        }

        let numbered = trimmed.split_once(' ').filter(|(num, _)| {
            num.len() >= 2
                && num.ends_with('.')
                && num[..num.len() - 1].chars().all(|c| c.is_ascii_digit())
        });

        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            let marker = container(text("•").size(13.0).color(t.accent))
                .width(18.0)
                .height(20.0)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center);
            list_buf.push(
                row![
                    marker,
                    rich_text(inline_spans(rest))
                        .font(theme::font(Weight::Normal))
                        .size(14.0)
                        .color(t.text_primary)
                        .line_height(iced::widget::text::LineHeight::Relative(1.45))
                        .width(Length::Fill),
                ]
                .spacing(4.0)
                .align_y(Alignment::Start)
                .into(),
            );
            continue;
        }
        if let Some((num, rest)) = numbered {
            let marker = container(
                text(num.to_string())
                    .size(13.0)
                    .font(theme::font(Weight::Medium))
                    .color(t.text_secondary),
            )
            .width(22.0)
            .height(20.0)
            .align_y(Alignment::Center);
            list_buf.push(
                row![
                    marker,
                    rich_text(inline_spans(rest))
                        .font(theme::font(Weight::Normal))
                        .size(14.0)
                        .color(t.text_primary)
                        .line_height(iced::widget::text::LineHeight::Relative(1.45))
                        .width(Length::Fill),
                ]
                .spacing(4.0)
                .align_y(Alignment::Start)
                .into(),
            );
            continue;
        }

        flush_list(&mut items, &mut list_buf);

        let item: Element<'static, Message> = if trimmed.starts_with('#') {
            let level = trimmed.chars().take_while(|c| *c == '#').count().min(6);
            let content = trimmed.trim_start_matches('#').trim_start();
            if level == 1 && items.is_empty() && content.trim() == title.trim() {
                continue;
            }
            let (size, weight) = match level {
                1 => (20.0, Weight::Semibold),
                2 => (17.0, Weight::Semibold),
                _ => (15.0, Weight::Semibold),
            };
            container(
                rich_text(inline_spans(content))
                    .font(theme::font(weight))
                    .size(size)
                    .color(t.text_primary)
                    .line_height(iced::widget::text::LineHeight::Relative(1.25))
                    .width(Length::Fill),
            )
            .padding(Padding::new(4.0).top(if items.is_empty() { 0.0 } else { 6.0 }))
            .into()
        } else if let Some(rest) = trimmed.strip_prefix('>') {
            row![
                container(Space::new())
                    .width(3.0)
                    .height(Length::Fill)
                    .style(move |_theme| theme::quote_bar(dark)),
                rich_text(inline_spans(rest.trim_start()))
                    .font(theme::font(Weight::Normal))
                    .size(14.0)
                    .color(t.text_secondary)
                    .line_height(iced::widget::text::LineHeight::Relative(1.45))
                    .width(Length::Fill),
            ]
            .spacing(12.0)
            .align_y(Alignment::Start)
            .into()
        } else if trimmed.is_empty() {
            continue;
        } else {
            rich_text(inline_spans(raw))
                .font(theme::font(Weight::Normal))
                .size(14.0)
                .color(t.text_primary)
                .line_height(iced::widget::text::LineHeight::Relative(1.45))
                .width(Length::Fill)
                .into()
        };
        items.push(item);
    }
    flush_list(&mut items, &mut list_buf);

    column(items)
        .spacing(9.0)
        .width(Length::Fill)
        .padding(Padding::new(0.0).right(6.0))
        .into()
}

// --- graph tab ------------------------------------------------------------------

fn graph_tab(state: &State) -> Element<'_, Message> {
    let dark = state.dark;
    if state.graph.nodes.is_empty() {
        return empty_state(
            "Nothing to Visualize",
            "Create a note first to see the graph.",
            dark,
        );
    }
    super::canvas::view(&state.canvas)
}

// --- dialogs --------------------------------------------------------------------

fn dialog(state: &State) -> Option<Element<'_, Message>> {
    let dark = state.dark;
    let t = theme::tokens(dark);
    match &state.dialog {
        Dialog::None => None,
        Dialog::TitleForm { editing, value } => {
            let field = text_input("Note title", value)
                .id(super::title_input())
                .on_input(Message::TitleChanged)
                .on_submit(Message::TitleSubmitted)
                .size(13.0)
                .padding(Padding::new(6.0).left(10.0).right(10.0))
                .style(move |_theme, status| theme::text_input_style(dark, status));
            let body = column![
                weighted_label(
                    if editing.is_some() {
                        "Rename Note"
                    } else {
                        "New Note"
                    },
                    16.0,
                    Weight::Semibold,
                    t.text_primary,
                ),
                field,
                row![
                    Space::new().width(Length::Fill),
                    push_button("Cancel", Message::DialogCancelled, dark),
                    primary_button(
                        if editing.is_some() {
                            "Rename"
                        } else {
                            "Create"
                        },
                        Message::TitleSubmitted,
                        dark,
                    ),
                ]
                .spacing(8.0)
                .align_y(Alignment::Center),
            ]
            .spacing(14.0)
            .width(Length::Fill)
            .into();
            Some(card(body, dark))
        }
        Dialog::LinkPicker { highlight } => {
            let selected_id = state.selected?;
            let selected_title = state
                .selected_node()
                .map(|n| n.title.clone())
                .unwrap_or_default();
            let items: Vec<Element<'_, Message>> = state
                .graph
                .nodes
                .iter()
                .filter(|node| node.id != selected_id)
                .enumerate()
                .map(|(index, node)| {
                    let linked = state.graph.is_linked(selected_id, node.id);
                    let highlighted = index == *highlight;
                    let accent = t.accent;
                    let field_bg = t.field_bg;
                    let border_color = t.separator;
                    let text_primary = t.text_primary;
                    let box_el = iced::widget::checkbox(linked)
                        .label(node.title.clone())
                        .on_toggle(move |_| Message::ToggleLink(node.id))
                        .size(15.0)
                        .spacing(10.0)
                        .text_size(13.0)
                        .font(theme::default_font())
                        .text_wrapping(Wrapping::None)
                        .width(Length::Fill)
                        .style(move |_theme, _status| checkbox::Style {
                            background: if linked {
                                accent.into()
                            } else {
                                field_bg.into()
                            },
                            icon_color: Color::WHITE,
                            border: Border {
                                color: if linked { accent } else { border_color },
                                width: 1.0,
                                radius: theme::rounded(4.5),
                            },
                            text_color: Some(text_primary),
                        });
                    let bg = if highlighted {
                        Some(t.accent_soft.into())
                    } else {
                        None
                    };
                    container(box_el)
                        .width(Length::Fill)
                        .padding(Padding::new(5.0).left(10.0).right(10.0))
                        .style(move |_theme| container::Style {
                            background: bg,
                            border: Border {
                                color: Color::TRANSPARENT,
                                width: 0.0,
                                radius: theme::rounded(6.0),
                            },
                            ..Default::default()
                        })
                        .into()
                })
                .collect();
            let count = items.len();
            let list_height = (count as f32 * 34.0).clamp(36.0, 320.0);
            let body = column![
                weighted_label("Link Notes", 16.0, Weight::Semibold, t.text_primary),
                label(
                    format!("Toggle links for “{selected_title}”."),
                    12.0,
                    t.text_secondary,
                ),
                scrollable(column(items).spacing(2.0).width(Length::Fill))
                    .width(Length::Fill)
                    .height(Length::Fixed(list_height))
                    .direction(scrollable::Direction::Vertical(
                        Scrollbar::new()
                            .width(6.0)
                            .scroller_width(5.0)
                            .margin(2.0)
                            .spacing(4.0),
                    ))
                    .style(move |_theme, status| theme::scrollable_style(dark, status)),
                row![
                    Space::new().width(Length::Fill),
                    primary_button("Done", Message::DialogCancelled, dark),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(12.0)
            .width(Length::Fill)
            .into();
            Some(card(body, dark))
        }
        Dialog::ConfirmDelete { id } => {
            let title = state
                .graph
                .nodes
                .iter()
                .find(|node| node.id == *id)
                .map(|node| node.title.clone())
                .unwrap_or_default();
            let body = column![
                weighted_label(
                    format!("Delete “{title}”?"),
                    16.0,
                    Weight::Semibold,
                    t.text_primary,
                ),
                label(
                    "This note and all of its links will be permanently removed.",
                    13.0,
                    t.text_secondary,
                ),
                Space::new().height(4.0),
                row![
                    Space::new().width(Length::Fill),
                    push_button("Cancel", Message::DialogCancelled, dark),
                    danger_filled_button("Delete", Message::ConfirmDelete, dark),
                ]
                .spacing(8.0)
                .align_y(Alignment::Center),
            ]
            .spacing(10.0)
            .width(Length::Fill)
            .into();
            Some(card(body, dark))
        }
    }
}

fn overlay<'a>(
    app: Element<'a, Message>,
    card_el: Element<'a, Message>,
    dark: bool,
) -> Element<'a, Message> {
    let backdrop = mouse_area(
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| theme::dimmed(dark)),
    )
    .on_press(Message::DialogCancelled);

    let card_layer = container(mouse_area(card_el).on_press(Message::Ignore))
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill);

    stack![app, backdrop, card_layer]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn card(body: Element<'_, Message>, dark: bool) -> Element<'_, Message> {
    container(body)
        .style(move |_theme| theme::card(dark))
        .padding(20)
        .width(Length::Fixed(380.0))
        .into()
}

fn empty_state(title: &str, hint: &str, dark: bool) -> Element<'static, Message> {
    let t = theme::tokens(dark);
    let body = column![
        label(title.to_string(), 17.0, t.text_secondary),
        label(hint.to_string(), 13.0, t.text_tertiary),
    ]
    .spacing(8.0)
    .align_x(Alignment::Center);
    container(body)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
}
