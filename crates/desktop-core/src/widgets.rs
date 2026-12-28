//! Reusable native-looking layout pieces and Retina canvas charts.

use iced::alignment::{Horizontal, Vertical};
use iced::font::Weight;
use iced::mouse;
use iced::widget::canvas::{self, Canvas, Frame, Geometry, Path, Stroke, Text};
use iced::widget::{button, column, container, row, rule, scrollable, stack, text};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, Theme};

use crate::budget::{format_cad, format_cad_compact};
use crate::theme::{self, BannerKind};

pub fn card<'a, M: 'a>(content: impl Into<Element<'a, M>>, dark: bool) -> Element<'a, M> {
    container(content.into())
        .padding(18)
        .width(Length::Fill)
        .style(move |_| theme::card(dark))
        .into()
}

pub fn muted_text<'a, M: 'a>(s: impl Into<String>, dark: bool, size: f32) -> Element<'a, M> {
    let c = theme::tokens(dark).text_secondary;
    text(s.into()).size(size).color(c).into()
}

pub fn banner<'a, M: 'a>(msg: &str, kind: BannerKind, dark: bool) -> Element<'a, M> {
    let t = theme::tokens(dark);
    container(text(msg.to_string()).size(13).color(match kind {
        BannerKind::Info => t.accent,
        BannerKind::Success => t.success,
        BannerKind::Error => t.danger,
        BannerKind::Warning => t.warning,
    }))
    .padding([8, 12])
    .width(Length::Fill)
    .style(move |_| theme::banner_soft(dark, kind))
    .into()
}

pub fn labeled_input<'a, M: Clone + 'a>(
    label: &str,
    placeholder: &str,
    value: &str,
    on_input: impl Fn(String) -> M + 'a,
    dark: bool,
) -> Element<'a, M> {
    let t = theme::tokens(dark);
    let on_input = move |s: String| on_input(s);
    column![
        text(label.to_string()).size(12).color(t.text_secondary),
        iced::widget::text_input(placeholder, value)
            .on_input(on_input)
            .style(move |_, s| theme::text_input_style(dark, s))
            .padding(7)
            .size(13)
            .width(Length::Fill),
    ]
    .spacing(4)
    .into()
}

pub fn segmented<'a, M: Clone + 'a>(
    options: &[(String, bool)],
    on_select: impl Fn(usize) -> M + 'a,
    dark: bool,
) -> Element<'a, M> {
    let messages: Vec<M> = (0..options.len()).map(&on_select).collect();
    let mut r = row![].spacing(2);
    for ((label, active), msg) in options.iter().zip(messages) {
        let active = *active;
        r = r.push(
            button(text(label.clone()).size(12))
                .style(move |_, s| theme::segment_button(dark, active, s))
                .padding([5, 11])
                .on_press(msg),
        );
    }
    container(r)
        .padding(2)
        .style(move |_| theme::segment_track(dark))
        .into()
}

#[allow(clippy::too_many_arguments)]
pub fn confirm_overlay<'a, M: Clone + 'a>(
    base: Element<'a, M>,
    title: &str,
    body: &str,
    confirm_label: &str,
    danger: bool,
    on_cancel: M,
    on_confirm: M,
    dark: bool,
) -> Element<'a, M> {
    let t = theme::tokens(dark);
    let card_el = container(
        column![
            text(title.to_string())
                .size(15)
                .font(theme::font(Weight::Semibold))
                .color(t.text_primary),
            text(body.to_string())
                .size(13)
                .color(t.text_secondary)
                .wrapping(text::Wrapping::Word),
            row![
                iced::widget::Space::new().width(Length::Fill),
                button(text("Cancel").size(13))
                    .style(move |_, s| theme::push_button(dark, s))
                    .padding([6, 14])
                    .on_press(on_cancel),
                button(
                    text(confirm_label.to_string())
                        .size(13)
                        .font(theme::font(Weight::Semibold))
                )
                .style(move |_, s| if danger {
                    theme::danger_button(dark, s)
                } else {
                    theme::primary_button(dark, s)
                })
                .padding([6, 14])
                .on_press(on_confirm),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        ]
        .spacing(14),
    )
    .width(380)
    .padding(20)
    .style(move |_| theme::card(dark));

    let overlay = container(
        container(card_el)
            .center_x(Length::Fill)
            .center_y(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_| theme::dimmed(dark));

    stack![base, overlay].into()
}

pub fn legend_wrap<'a, M: 'a>(
    items: &[(String, Color)],
    dark: bool,
    per_row: usize,
) -> Element<'a, M> {
    let t = theme::tokens(dark);
    let mut col = column![].spacing(4);
    for chunk in items.chunks(per_row.max(1)) {
        let mut r = row![].spacing(14);
        for (name, color) in chunk {
            let c = *color;
            r = r.push(
                row![
                    container(text("").size(1))
                        .width(10)
                        .height(10)
                        .style(move |_| container::Style {
                            background: Some(c.into()),
                            border: iced::Border {
                                color: Color::TRANSPARENT,
                                width: 0.0,
                                radius: theme::rounded(3.0)
                            },
                            ..Default::default()
                        }),
                    text(name.clone()).size(11).color(t.text_secondary),
                ]
                .spacing(5)
                .align_y(Vertical::Center),
            );
        }
        col = col.push(r);
    }
    col.into()
}

fn hex_color(hex: &str) -> Color {
    let h = hex.trim_start_matches('#');
    let r = u8::from_str_radix(h.get(0..2).unwrap_or("00"), 16).unwrap_or(0);
    let g = u8::from_str_radix(h.get(2..4).unwrap_or("00"), 16).unwrap_or(0);
    let b = u8::from_str_radix(h.get(4..6).unwrap_or("00"), 16).unwrap_or(0);
    Color::from_rgb8(r, g, b)
}

pub fn pal_color(hex: &str) -> Color {
    hex_color(hex)
}

pub fn stacked_two_tone_bar<'a, M: 'a>(
    left_share: f32,
    right_share: f32,
    left: Color,
    right: Color,
    bg: Color,
    height: f32,
) -> Element<'a, M> {
    Canvas::new(StackedBar {
        left_share,
        right_share,
        left,
        right,
        bg,
    })
    .width(Length::Fill)
    .height(height)
    .into()
}

struct StackedBar {
    left_share: f32,
    right_share: f32,
    left: Color,
    right: Color,
    bg: Color,
}

impl<M> canvas::Program<M> for StackedBar {
    type State = ();
    fn draw(
        &self,
        _s: &(),
        r: &Renderer,
        _t: &Theme,
        bounds: Rectangle<f32>,
        _c: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(r, bounds.size());
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), self.bg);
        let w = bounds.size().width;
        let lw = (w * self.left_share.clamp(0.0, 1.0)).max(0.0);
        if lw > 0.0 {
            frame.fill_rectangle(
                Point::ORIGIN,
                Size::new(lw, bounds.size().height),
                self.left,
            );
        }
        let rw = (w * self.right_share.clamp(0.0, 1.0 - self.left_share)).max(0.0);
        if rw > 0.0 {
            frame.fill_rectangle(
                Point::new(lw, 0.0),
                Size::new(rw, bounds.size().height),
                self.right,
            );
        }
        vec![frame.into_geometry()]
    }
}

#[derive(Debug, Clone, Default)]
pub struct HoverState {
    index: Option<usize>,
}

pub struct LineSeries {
    pub name: String,
    pub color: Color,
    pub values: Vec<Option<f64>>,
}

pub struct LineChart {
    pub labels: Vec<String>,
    pub series: Vec<LineSeries>,
    pub references: Vec<(usize, Color)>,
    pub dark: bool,
    pub draw_points: bool,
}

struct PlotArea {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

impl PlotArea {
    fn x_for(&self, idx: usize, count: usize) -> f32 {
        if count <= 1 {
            return self.left + self.width * 0.5;
        }
        self.left + self.width * (idx as f32 / (count - 1) as f32)
    }
}

fn nice_step(span: f32, target: usize) -> f32 {
    let raw = span / target.max(1) as f32;
    let mag = 10f32.powf(raw.log10().floor());
    let norm = raw / mag;
    let nice = if norm < 1.5 {
        1.0
    } else if norm < 3.0 {
        2.0
    } else if norm < 7.0 {
        5.0
    } else {
        10.0
    };
    nice * mag
}

fn nice_bounds(values: impl Iterator<Item = f64>) -> (f32, f32) {
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for v in values {
        if v.is_finite() {
            min = min.min(v);
            max = max.max(v);
        }
    }
    if !min.is_finite() || !max.is_finite() {
        return (0.0, 100.0);
    }
    if (max - min).abs() < 1e-9 {
        let pad = (min.abs() * 0.1).max(1.0);
        return ((min - pad) as f32, (max + pad) as f32);
    }
    let step = nice_step((max - min) as f32, 4);
    let lo = (min as f32 / step).floor() * step;
    let hi = (max as f32 / step).ceil() * step;
    if (hi - lo).abs() < 1e-6 {
        (lo - 1.0, hi + 1.0)
    } else {
        (lo, hi)
    }
}

fn draw_axes(
    frame: &mut Frame,
    area: &PlotArea,
    labels: &[String],
    lo: f32,
    hi: f32,
    t: theme::Tokens,
) {
    let step = nice_step(hi - lo, 4);
    let mut tick = (lo / step).ceil() * step;
    while tick <= hi + step * 0.01 {
        let y = area.top + area.height - ((tick - lo) / (hi - lo).max(1e-6)) * area.height;
        frame.stroke(
            &Path::line(
                Point::new(area.left, y),
                Point::new(area.left + area.width, y),
            ),
            Stroke {
                width: 1.0,
                style: canvas::Style::Solid(t.separator),
                ..Default::default()
            },
        );
        frame.fill_text(Text {
            content: format_cad_compact(tick as f64),
            position: Point::new(area.left - 8.0, y),
            color: t.text_secondary,
            size: 10.5.into(),
            align_x: Horizontal::Right.into(),
            align_y: Vertical::Center,
            ..Text::default()
        });
        tick += step;
    }
    let n = labels.len();
    let max_ticks = ((area.width / 70.0).max(2.0)) as usize;
    let stride = (n / max_ticks).max(1);
    for i in (0..n).step_by(stride) {
        let x = if n <= 1 {
            area.left + area.width * 0.5
        } else {
            area.left + area.width * (i as f32 / (n - 1) as f32)
        };
        let align: Horizontal = if i == 0 {
            Horizontal::Left
        } else if i + 1 >= n {
            Horizontal::Right
        } else {
            Horizontal::Center
        };
        frame.fill_text(Text {
            content: labels[i].clone(),
            position: Point::new(x, area.top + area.height + 8.0),
            color: t.text_secondary,
            size: 10.5.into(),
            align_x: align.into(),
            align_y: Vertical::Top,
            ..Text::default()
        });
    }
}

fn draw_tooltip(
    frame: &mut Frame,
    bounds: Rectangle<f32>,
    pos: Point,
    title: &str,
    rows: &[(Color, String, String)],
    dark: bool,
) {
    let t = theme::tokens(dark);
    let w = 205.0_f32.min(bounds.width - 12.0).max(120.0);
    let h = (title_height(title) + rows.len() as f32 * 18.0 + 14.0)
        .min(bounds.height - 12.0)
        .max(40.0);
    let mut x = pos.x + 14.0;
    if x + w > bounds.width - 4.0 {
        x = (pos.x - w - 14.0).max(4.0);
    }
    let mut y = pos.y - h * 0.5;
    y = y.clamp(6.0, (bounds.height - h - 6.0).max(6.0));

    let bg = Path::rounded_rectangle(Point::new(x, y), Size::new(w, h), 6.0.into());
    frame.fill(&bg, t.elevated_bg);
    frame.stroke(
        &bg,
        Stroke {
            width: 1.0,
            style: canvas::Style::Solid(t.separator),
            ..Default::default()
        },
    );
    frame.fill_text(Text {
        content: title.to_string(),
        position: Point::new(x + 10.0, y + 8.0),
        color: t.text_primary,
        size: 11.5.into(),
        font: theme::font(Weight::Semibold),
        ..Text::default()
    });
    for (i, (c, name, val)) in rows.iter().enumerate() {
        let ry = y + 32.0 + i as f32 * 18.0;
        if ry > y + h - 6.0 {
            break;
        }
        frame.fill(&Path::circle(Point::new(x + 13.0, ry + 5.0), 3.0), *c);
        frame.fill_text(Text {
            content: truncate(name, 15),
            position: Point::new(x + 21.0, ry),
            color: t.text_secondary,
            size: 10.5.into(),
            ..Text::default()
        });
        frame.fill_text(Text {
            content: val.clone(),
            position: Point::new(x + w - 9.0, ry),
            color: t.text_primary,
            size: 10.5.into(),
            font: theme::font(Weight::Semibold),
            align_x: Horizontal::Right.into(),
            ..Text::default()
        });
    }
}

fn title_height(_t: &str) -> f32 {
    22.0
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max - 1).collect::<String>())
    }
}

impl<M: 'static> canvas::Program<M> for LineChart {
    type State = HoverState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        let pos = cursor.position_in(bounds);
        let old = state.index;
        match event {
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                state.index = pos.and_then(|p| {
                    if self.labels.is_empty() {
                        return None;
                    }
                    let area = PlotArea {
                        left: 64.0,
                        top: 14.0,
                        width: (bounds.width - 80.0).max(1.0),
                        height: (bounds.height - 46.0).max(1.0),
                    };
                    if p.x < area.left - 8.0 || p.x > area.left + area.width + 8.0 {
                        return None;
                    }
                    let frac = ((p.x - area.left) / area.width).clamp(0.0, 1.0);
                    Some((frac * (self.labels.len() - 1) as f32).round() as usize)
                });
            }
            iced::Event::Mouse(mouse::Event::CursorLeft) => state.index = None,
            _ => return None,
        }
        if state.index != old {
            Some(canvas::Action::request_redraw())
        } else {
            None
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        r: &Renderer,
        _t: &Theme,
        bounds: Rectangle<f32>,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let t = theme::tokens(self.dark);
        let mut frame = Frame::new(r, bounds.size());
        let area = PlotArea {
            left: 64.0,
            top: 14.0,
            width: (bounds.width - 80.0).max(1.0),
            height: (bounds.height - 46.0).max(1.0),
        };
        let lo_hi = nice_bounds(
            self.series
                .iter()
                .flat_map(|s| s.values.iter().flatten().copied()),
        );
        draw_axes(&mut frame, &area, &self.labels, lo_hi.0, lo_hi.1, t);
        let y_of = |v: f64| {
            area.top + area.height
                - ((v as f32 - lo_hi.0) / (lo_hi.1 - lo_hi.0).max(1e-6)) * area.height
        };

        for &(idx, c) in &self.references {
            if idx < self.labels.len() {
                let x = area.x_for(idx, self.labels.len());
                let mut y = area.top;
                while y < area.top + area.height {
                    frame.stroke(
                        &Path::line(
                            Point::new(x, y),
                            Point::new(x, (y + 4.0).min(area.top + area.height)),
                        ),
                        Stroke {
                            width: 1.2,
                            style: canvas::Style::Solid(Color { a: 0.55, ..c }),
                            ..Default::default()
                        },
                    );
                    y += 7.5;
                }
            }
        }

        for s in &self.series {
            let mut started = false;
            let path = Path::new(|b| {
                for (i, v) in s.values.iter().enumerate() {
                    if let Some(val) = v {
                        if val.is_finite() {
                            let p = Point::new(area.x_for(i, self.labels.len()), y_of(*val));
                            if !started {
                                b.move_to(p);
                                started = true;
                            } else {
                                b.line_to(p);
                            }
                        }
                    }
                }
            });
            frame.stroke(
                &path,
                Stroke {
                    width: 2.0,
                    style: canvas::Style::Solid(s.color),
                    ..Default::default()
                },
            );
        }

        if let Some(idx) = state.index {
            if idx < self.labels.len() {
                let x = area.x_for(idx, self.labels.len());
                let guide = Path::line(
                    Point::new(x, area.top),
                    Point::new(x, area.top + area.height),
                );
                frame.stroke(
                    &guide,
                    Stroke {
                        width: 1.0,
                        style: canvas::Style::Solid(t.separator),
                        ..Default::default()
                    },
                );
                let mut rows = Vec::new();
                for s in &self.series {
                    if let Some(Some(v)) = s.values.get(idx) {
                        frame.fill(&Path::circle(Point::new(x, y_of(*v)), 3.5), s.color);
                        rows.push((s.color, s.name.clone(), format_cad(*v)));
                    }
                }
                let pos = cursor
                    .position_in(bounds)
                    .unwrap_or(Point::new(x, area.top + 40.0));
                if !rows.is_empty() {
                    draw_tooltip(&mut frame, bounds, pos, &self.labels[idx], &rows, self.dark);
                }
            }
        }

        vec![frame.into_geometry()]
    }
}

pub struct BarChart {
    pub labels: Vec<String>,
    pub series: Vec<(String, Color, Vec<f64>)>,
    pub stacked: bool,
    pub line_overlay: Option<(String, Color, Vec<f64>)>,
    pub dark: bool,
}

impl<M: 'static> canvas::Program<M> for BarChart {
    type State = HoverState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        let old = state.index;
        match event {
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                state.index = cursor.position_in(bounds).and_then(|p| {
                    if self.labels.is_empty() || p.x < 60.0 || p.x > bounds.width - 12.0 {
                        return None;
                    }
                    let w = (bounds.width - 76.0).max(1.0) / self.labels.len() as f32;
                    let idx = ((p.x - 64.0) / w).floor() as isize;
                    if idx >= 0 && (idx as usize) < self.labels.len() {
                        Some(idx as usize)
                    } else {
                        None
                    }
                });
            }
            iced::Event::Mouse(mouse::Event::CursorLeft) => state.index = None,
            _ => return None,
        }
        if state.index != old {
            Some(canvas::Action::request_redraw())
        } else {
            None
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        r: &Renderer,
        _t: &Theme,
        bounds: Rectangle<f32>,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let t = theme::tokens(self.dark);
        let mut frame = Frame::new(r, bounds.size());
        let area = PlotArea {
            left: 64.0,
            top: 14.0,
            width: (bounds.width - 80.0).max(1.0),
            height: (bounds.height - 46.0).max(1.0),
        };
        let all_vals: Vec<f64> = self
            .series
            .iter()
            .flat_map(|s| s.2.iter().copied())
            .chain(self.line_overlay.iter().flat_map(|o| o.2.iter().copied()))
            .collect();
        let (lo, hi) = if self.stacked {
            (
                0.0,
                nice_bounds(all_vals.into_iter().chain(std::iter::once(0.0))).1,
            )
        } else {
            nice_bounds(all_vals.into_iter().chain(std::iter::once(0.0)))
        };
        let lo = lo.min(0.0);
        let hi = hi.max(lo + 1.0);
        draw_axes(&mut frame, &area, &self.labels, lo, hi, t);
        let y_of = |v: f64| area.top + area.height - ((v as f32 - lo) / (hi - lo)) * area.height;
        let n = self.labels.len().max(1);
        let slot_w = area.width / n as f32;
        let base_y = y_of(0.0);

        for i in 0..n {
            let cx = area.left + slot_w * (i as f32 + 0.5);
            if self.stacked {
                let mut acc_pos = 0.0;
                for (_, c, vals) in &self.series {
                    let v = vals.get(i).copied().unwrap_or(0.0).max(0.0);
                    let y1 = y_of(acc_pos);
                    let y2 = y_of(acc_pos + v);
                    let h = (y1 - y2).max(0.0);
                    if h > 0.0 {
                        frame.fill_rectangle(
                            Point::new(cx - slot_w * 0.32, y2),
                            Size::new(slot_w * 0.64, h),
                            *c,
                        );
                    }
                    acc_pos += v;
                }
            } else {
                let k = self.series.len().max(1) as f32;
                let bw = (slot_w * 0.7 / k).max(1.0);
                for (j, (_, c, vals)) in self.series.iter().enumerate() {
                    let v = vals.get(i).copied().unwrap_or(0.0);
                    let yv = y_of(v);
                    let top = yv.min(base_y);
                    let h = (yv - base_y).abs().max(0.5);
                    let x = cx - slot_w * 0.35 + j as f32 * bw;
                    frame.fill_rectangle(Point::new(x, top), Size::new(bw - 1.0, h), *c);
                }
            }
        }

        if let Some((_, c, vals)) = &self.line_overlay {
            let path = Path::new(|b| {
                for (i, v) in vals.iter().enumerate() {
                    let x = area.left + slot_w * (i as f32 + 0.5);
                    if i == 0 {
                        b.move_to(Point::new(x, y_of(*v)));
                    } else {
                        b.line_to(Point::new(x, y_of(*v)));
                    }
                }
            });
            frame.stroke(
                &path,
                Stroke {
                    width: 1.8,
                    style: canvas::Style::Solid(*c),
                    ..Default::default()
                },
            );
        }

        if let Some(idx) = state.index {
            if idx < self.labels.len() {
                let mut rows: Vec<_> = self
                    .series
                    .iter()
                    .map(|(name, c, vals)| {
                        (
                            *c,
                            name.clone(),
                            format_cad(vals.get(idx).copied().unwrap_or(0.0)),
                        )
                    })
                    .collect();
                if let Some((name, c, vals)) = &self.line_overlay {
                    rows.push((
                        *c,
                        name.clone(),
                        format_cad(vals.get(idx).copied().unwrap_or(0.0)),
                    ));
                }
                let pos = cursor
                    .position_in(bounds)
                    .unwrap_or(Point::new(area.left + 40.0, area.top + 40.0));
                draw_tooltip(&mut frame, bounds, pos, &self.labels[idx], &rows, self.dark);
            }
        }
        vec![frame.into_geometry()]
    }
}

pub struct DonutChart {
    pub items: Vec<(String, f64, Color)>,
    pub dark: bool,
}

impl<M: 'static> canvas::Program<M> for DonutChart {
    type State = ();

    fn draw(
        &self,
        _s: &(),
        r: &Renderer,
        _t: &Theme,
        bounds: Rectangle<f32>,
        _c: mouse::Cursor,
    ) -> Vec<Geometry> {
        let t = theme::tokens(self.dark);
        let mut frame = Frame::new(r, bounds.size());
        let total: f64 = self.items.iter().map(|(_, v, _)| *v).sum();
        let cx = bounds.width * 0.5;
        let cy = bounds.height * 0.5;
        let outer = (bounds.width.min(bounds.height) * 0.36).max(20.0);
        let inner = outer * 0.62;
        let mut angle = -std::f32::consts::FRAC_PI_2;
        for (_name, value, color) in &self.items {
            if *value <= 0.0 || total <= 0.0 {
                continue;
            }
            let sweep = (*value as f32 / total as f32) * std::f32::consts::TAU;
            let start = angle;
            let end = angle + sweep.max(0.001);
            let steps = ((sweep / std::f32::consts::TAU) * 180.0).ceil().max(2.0) as usize;
            let path = Path::new(|b| {
                b.move_to(Point::new(
                    cx + outer * start.cos(),
                    cy + outer * start.sin(),
                ));
                for s in 1..=steps {
                    let a = start + (end - start) * (s as f32 / steps as f32);
                    b.line_to(Point::new(cx + outer * a.cos(), cy + outer * a.sin()));
                }
                for s in (0..=steps).rev() {
                    let a = start + (end - start) * (s as f32 / steps as f32);
                    b.line_to(Point::new(cx + inner * a.cos(), cy + inner * a.sin()));
                }
                b.close();
            });
            frame.fill(&path, *color);

            let pct = *value / total;
            if pct >= 0.05 {
                let mid = (start + end) * 0.5;
                let lr = outer + 22.0;
                let lx = cx + lr * mid.cos();
                let ly = cy + lr * mid.sin();
                frame.fill_text(Text {
                    content: format_cad_compact(*value),
                    position: Point::new(lx, ly),
                    color: *color,
                    size: 11.0.into(),
                    align_x: if mid.cos() >= 0.0 {
                        Horizontal::Left
                    } else {
                        Horizontal::Right
                    }
                    .into(),
                    align_y: Vertical::Center,
                    ..Text::default()
                });
            }
            angle = end;
        }
        frame.fill_text(Text {
            content: format_cad_compact(total),
            position: Point::new(cx, cy),
            color: t.text_primary,
            size: 13.0.into(),
            font: theme::font(Weight::Semibold),
            align_x: Horizontal::Center.into(),
            align_y: Vertical::Center,
            ..Text::default()
        });
        vec![frame.into_geometry()]
    }
}

pub fn donut_widget<'a, M: 'a + 'static>(
    items: Vec<(String, f64, Color)>,
    dark: bool,
    height: f32,
) -> Element<'a, M> {
    let total: f64 = items.iter().map(|(_, v, _)| *v).sum();
    let detail: Vec<String> = items
        .iter()
        .map(|(n, v, _)| {
            let pct = if total > 0.0 { v / total * 100.0 } else { 0.0 };
            format!("{n} — {} ({pct:.1}%)", format_cad(*v))
        })
        .collect();
    let t = theme::tokens(dark);
    let legend: Vec<Element<'_, M>> = detail
        .into_iter()
        .map(|line| text(line).size(11).color(t.text_secondary).into())
        .collect();
    column![
        Canvas::new(DonutChart { items, dark })
            .width(Length::Fill)
            .height(height),
        column(legend).spacing(3),
    ]
    .spacing(8)
    .into()
}

pub fn chart_canvas<'a, M: 'a, P: canvas::Program<M> + 'a>(
    program: P,
    height: f32,
) -> Element<'a, M> {
    Canvas::new(program)
        .width(Length::Fill)
        .height(height)
        .into()
}

pub fn scroll_column<'a, M: 'a>(content: impl Into<Element<'a, M>>, dark: bool) -> Element<'a, M> {
    scrollable(content.into())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_, s| theme::scrollable_style(dark, s))
        .into()
}

pub fn hr<'a, M: 'a>(dark: bool) -> Element<'a, M> {
    rule::horizontal(1.0)
        .style(move |_| theme::rule(dark))
        .into()
}
