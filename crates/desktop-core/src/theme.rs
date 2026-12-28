//! macOS semantic design tokens and widget styles (AppKit colors, SF Pro system
//! font, native push buttons, segmented controls, cards, pickers).

use iced::border::{Border, Radius};
use iced::font::{Font, Style as FontStyle, Weight};
use iced::widget::{
    button, checkbox, container, pick_list, progress_bar, rule, scrollable, text_editor, text_input,
};
use iced::{color, theme, Background, Color, Shadow, Theme, Vector};

pub const ACCENT_LIGHT: Color = color!(0x007aff);
pub const ACCENT_DARK: Color = color!(0x0a84ff);
pub const SLATE_HERO: Color = color!(0x0f172a);
pub const SLATE_HERO_MUTED: Color = color!(0x94a3b8);
pub const SLATE_HERO_TEXT: Color = color!(0xe2e8f0);

#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub window_bg: Color,
    pub content_bg: Color,
    pub sidebar_bg: Color,
    pub toolbar_bg: Color,
    pub elevated_bg: Color,
    pub field_bg: Color,
    pub code_bg: Color,
    pub hover_bg: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_tertiary: Color,
    pub separator: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub selection_bg: Color,
    pub push_bg: Color,
    pub push_hover: Color,
    pub push_pressed: Color,
    pub push_border: Color,
    pub push_shadow: Color,
    pub segment_track: Color,
    pub segment_active: Color,
    pub segment_shadow: Color,
    pub chip_bg: Color,
    pub chip_hover: Color,
    pub scrollbar: Color,
    pub scrollbar_hover: Color,
    pub danger: Color,
    pub danger_soft: Color,
    pub success: Color,
    pub success_soft: Color,
    pub warning: Color,
    pub warning_soft: Color,
    pub dim: Color,
    pub shadow: Color,
}

pub fn tokens(dark: bool) -> Tokens {
    if dark {
        Tokens {
            window_bg: color!(0x1e1e1e),
            content_bg: color!(0x232324),
            sidebar_bg: color!(0x282829),
            toolbar_bg: color!(0x2c2c2e),
            elevated_bg: color!(0x2d2d2f),
            field_bg: color!(0x1f1f20),
            code_bg: color!(0x262628),
            hover_bg: color!(0x3a3a3e),
            text_primary: color!(0xf2f2f7),
            text_secondary: color!(0xa1a1a8),
            text_tertiary: color!(0x7d7d86),
            separator: Color::from_rgba(1.0, 1.0, 1.0, 0.11),
            accent: ACCENT_DARK,
            accent_soft: Color::from_rgba(0.04, 0.52, 1.0, 0.24),
            selection_bg: color!(0x3d6fb6),
            push_bg: color!(0x3a3a3e),
            push_hover: color!(0x47474d),
            push_pressed: color!(0x2e2e32),
            push_border: color!(0x1b1b1d),
            push_shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.25),
            segment_track: color!(0x242425),
            segment_active: color!(0x636366),
            segment_shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.28),
            chip_bg: color!(0x343437),
            chip_hover: color!(0x414146),
            scrollbar: color!(0x5c5c62),
            scrollbar_hover: color!(0x7a7a82),
            danger: color!(0xff453a),
            danger_soft: Color::from_rgba(1.0, 0.27, 0.23, 0.16),
            success: color!(0x30d158),
            success_soft: Color::from_rgba(0.19, 0.82, 0.35, 0.18),
            warning: color!(0xffd60a),
            warning_soft: Color::from_rgba(1.0, 0.84, 0.04, 0.16),
            dim: Color::from_rgba(0.0, 0.0, 0.0, 0.48),
            shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
        }
    } else {
        Tokens {
            window_bg: color!(0xffffff),
            content_bg: color!(0xf5f5f7),
            sidebar_bg: color!(0xefeff3),
            toolbar_bg: color!(0xf7f7f9),
            elevated_bg: color!(0xffffff),
            field_bg: color!(0xffffff),
            code_bg: color!(0xf7f7f9),
            hover_bg: color!(0xe8e8ee),
            text_primary: color!(0x1d1d1f),
            text_secondary: color!(0x6e6e73),
            text_tertiary: color!(0x86868b),
            separator: Color::from_rgba(0.0, 0.0, 0.0, 0.10),
            accent: ACCENT_LIGHT,
            accent_soft: color!(0xe8f2ff),
            selection_bg: color!(0x007aff),
            push_bg: color!(0xffffff),
            push_hover: color!(0xf5f5f8),
            push_pressed: color!(0xe5e5ea),
            push_border: color!(0xd1d1d6),
            push_shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.05),
            segment_track: color!(0xe9e9ed),
            segment_active: color!(0xffffff),
            segment_shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.12),
            chip_bg: color!(0xececf1),
            chip_hover: color!(0xe0e0e8),
            scrollbar: color!(0xb8b8c0),
            scrollbar_hover: color!(0x92929c),
            danger: color!(0xd70015),
            danger_soft: color!(0xffeaea),
            success: color!(0x248a3d),
            success_soft: color!(0xe6f7ea),
            warning: color!(0xb25000),
            warning_soft: color!(0xfff5db),
            dim: Color::from_rgba(0.0, 0.0, 0.0, 0.28),
            shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.12),
        }
    }
}

pub fn font(weight: Weight) -> Font {
    #[cfg(target_os = "macos")]
    let family = iced::font::Family::Name("Helvetica Neue");
    #[cfg(not(target_os = "macos"))]
    let family = iced::font::Family::Name("Helvetica Neue");
    Font {
        family,
        weight,
        ..Font::DEFAULT
    }
}

pub fn mono_font() -> Font {
    Font::with_name("Menlo")
}

pub fn default_font() -> Font {
    font(Weight::Normal)
}

pub fn italic_font() -> Font {
    Font {
        style: FontStyle::Italic,
        ..font(Weight::Normal)
    }
}

pub fn theme_for(dark: bool) -> Theme {
    let t = tokens(dark);
    Theme::custom(
        if dark { "macOS Dark" } else { "macOS Light" },
        theme::Palette {
            background: t.content_bg,
            text: t.text_primary,
            primary: t.accent,
            success: t.success,
            danger: t.danger,
            warning: t.warning,
        },
    )
}

pub fn is_dark_mode(mode: iced::theme::Mode) -> bool {
    matches!(mode, iced::theme::Mode::Dark)
}

pub fn rounded(r: f32) -> Radius {
    Radius {
        top_left: r,
        top_right: r,
        bottom_right: r,
        bottom_left: r,
    }
}

fn bg(c: Color) -> Option<Background> {
    Some(c.into())
}

pub fn window_container(dark: bool) -> container::Style {
    container::Style {
        background: bg(tokens(dark).window_bg),
        ..Default::default()
    }
}

pub fn content_container(dark: bool) -> container::Style {
    container::Style {
        background: bg(tokens(dark).content_bg),
        ..Default::default()
    }
}

pub fn toolbar(dark: bool) -> container::Style {
    let t = tokens(dark);
    container::Style {
        background: bg(t.toolbar_bg),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: Radius::default(),
        },
        ..Default::default()
    }
}

pub fn sidebar(dark: bool) -> container::Style {
    container::Style {
        background: bg(tokens(dark).sidebar_bg),
        ..Default::default()
    }
}

pub fn card(dark: bool) -> container::Style {
    let t = tokens(dark);
    container::Style {
        background: bg(t.elevated_bg),
        border: Border {
            color: t.separator,
            width: 1.0,
            radius: rounded(10.0),
        },
        shadow: Shadow {
            color: t.shadow,
            offset: Vector::new(0.0, 1.0),
            blur_radius: 3.0,
        },
        ..Default::default()
    }
}

pub fn card_highlighted(dark: bool, accent: Color) -> container::Style {
    let mut s = card(dark);
    s.border.color = accent;
    s
}

pub fn hero_bg() -> container::Style {
    container::Style {
        background: bg(SLATE_HERO),
        ..Default::default()
    }
}

pub fn code_block(dark: bool) -> container::Style {
    let t = tokens(dark);
    container::Style {
        background: bg(t.code_bg),
        border: Border {
            color: t.separator,
            width: 1.0,
            radius: rounded(7.0),
        },
        ..Default::default()
    }
}

pub fn banner_soft(dark: bool, kind: BannerKind) -> container::Style {
    let t = tokens(dark);
    let (b, c) = match kind {
        BannerKind::Info => (t.accent_soft, t.accent),
        BannerKind::Success => (t.success_soft, t.success),
        BannerKind::Error => (t.danger_soft, t.danger),
        BannerKind::Warning => (t.warning_soft, t.warning),
    };
    container::Style {
        background: bg(b),
        border: Border {
            color: c,
            width: 0.5,
            radius: rounded(8.0),
        },
        text_color: Some(c),
        ..Default::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    Info,
    Success,
    Error,
    Warning,
}

pub fn tooltip(dark: bool) -> container::Style {
    let t = tokens(dark);
    container::Style {
        background: bg(t.elevated_bg),
        border: Border {
            color: t.separator,
            width: 1.0,
            radius: rounded(8.0),
        },
        text_color: Some(t.text_primary),
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.25),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 14.0,
        },
        ..Default::default()
    }
}

pub fn dimmed(dark: bool) -> container::Style {
    container::Style {
        background: bg(tokens(dark).dim),
        ..Default::default()
    }
}

pub fn rule(dark: bool) -> rule::Style {
    rule::Style {
        color: tokens(dark).separator,
        radius: Radius::default(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}

pub fn push_button(dark: bool, status: button::Status) -> button::Style {
    let t = tokens(dark);
    let background = match status {
        button::Status::Active => t.push_bg,
        button::Status::Hovered => t.push_hover,
        button::Status::Pressed => t.push_pressed,
        button::Status::Disabled => t.chip_bg,
    };
    button::Style {
        text_color: if matches!(status, button::Status::Disabled) {
            t.text_tertiary
        } else {
            t.text_primary
        },
        background: bg(background),
        border: Border {
            color: t.push_border,
            width: 1.0,
            radius: rounded(6.0),
        },
        shadow: Shadow {
            color: t.push_shadow,
            offset: Vector::new(0.0, 0.5),
            blur_radius: 1.0,
        },
        snap: true,
    }
}

pub fn primary_button(dark: bool, status: button::Status) -> button::Style {
    let t = tokens(dark);
    let background = match status {
        button::Status::Active => t.accent,
        button::Status::Hovered => {
            if dark {
                color!(0x2993ff)
            } else {
                color!(0x1c85ff)
            }
        }
        button::Status::Pressed => {
            if dark {
                color!(0x0071e8)
            } else {
                color!(0x0066d6)
            }
        }
        button::Status::Disabled => t.chip_bg,
    };
    button::Style {
        text_color: if matches!(status, button::Status::Disabled) {
            t.text_tertiary
        } else {
            Color::WHITE
        },
        background: bg(background),
        border: Border {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.15),
            width: 0.5,
            radius: rounded(6.0),
        },
        shadow: Shadow {
            color: t.push_shadow,
            offset: Vector::new(0.0, 0.5),
            blur_radius: 1.0,
        },
        snap: true,
    }
}

pub fn danger_button(dark: bool, status: button::Status) -> button::Style {
    let t = tokens(dark);
    let background = match status {
        button::Status::Active => t.danger,
        button::Status::Hovered => {
            if dark {
                color!(0xe0433a)
            } else {
                color!(0xc40012)
            }
        }
        button::Status::Pressed => {
            if dark {
                color!(0xb92d25)
            } else {
                color!(0xb30010)
            }
        }
        button::Status::Disabled => t.chip_bg,
    };
    button::Style {
        text_color: if matches!(status, button::Status::Disabled) {
            t.text_tertiary
        } else {
            Color::WHITE
        },
        background: bg(background),
        border: Border {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.18),
            width: 0.5,
            radius: rounded(6.0),
        },
        shadow: Shadow {
            color: t.push_shadow,
            offset: Vector::new(0.0, 0.5),
            blur_radius: 1.0,
        },
        snap: true,
    }
}

pub fn danger_outline_button(dark: bool, status: button::Status) -> button::Style {
    let mut s = push_button(dark, status);
    let t = tokens(dark);
    s.text_color = if matches!(status, button::Status::Disabled) {
        t.text_tertiary
    } else {
        t.danger
    };
    if status == button::Status::Hovered {
        s.background = bg(t.danger_soft);
    }
    s
}

pub fn link_button(dark: bool, status: button::Status) -> button::Style {
    let t = tokens(dark);
    button::Style {
        text_color: if matches!(status, button::Status::Disabled) {
            t.text_tertiary
        } else {
            t.accent
        },
        background: bg(match status {
            button::Status::Hovered => t.hover_bg,
            button::Status::Pressed => t.push_pressed,
            _ => Color::TRANSPARENT,
        }),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: rounded(5.0),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn segment_button(dark: bool, active: bool, status: button::Status) -> button::Style {
    let t = tokens(dark);
    button::Style {
        text_color: if active || matches!(status, button::Status::Hovered) {
            t.text_primary
        } else {
            t.text_secondary
        },
        background: if active {
            bg(t.segment_active)
        } else {
            bg(match status {
                button::Status::Pressed => t.hover_bg,
                _ => Color::TRANSPARENT,
            })
        },
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: rounded(5.0),
        },
        shadow: if active {
            Shadow {
                color: t.segment_shadow,
                offset: Vector::new(0.0, 0.5),
                blur_radius: 1.5,
            }
        } else {
            Shadow::default()
        },
        snap: true,
    }
}

pub fn segment_track(dark: bool) -> container::Style {
    container::Style {
        background: bg(tokens(dark).segment_track),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: rounded(7.0),
        },
        ..Default::default()
    }
}

pub fn sidebar_row(dark: bool, selected: bool, status: button::Status) -> button::Style {
    let t = tokens(dark);
    let (background, text_color) = if selected {
        (t.accent, Color::WHITE)
    } else {
        let b = match status {
            button::Status::Hovered => t.hover_bg,
            button::Status::Pressed => t.push_pressed,
            _ => Color::TRANSPARENT,
        };
        (b, t.text_primary)
    };
    button::Style {
        text_color,
        background: bg(background),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: rounded(6.0),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn chip_button(
    dark: bool,
    active: bool,
    dashed: bool,
    status: button::Status,
) -> button::Style {
    let t = tokens(dark);
    let (background, text_color, border_color) = if active {
        (t.accent, Color::WHITE, t.accent)
    } else {
        (
            match status {
                button::Status::Hovered => t.hover_bg,
                button::Status::Pressed => t.push_pressed,
                _ => t.elevated_bg,
            },
            if matches!(status, button::Status::Disabled) {
                t.text_tertiary
            } else {
                t.text_primary
            },
            if dashed { t.separator } else { t.push_border },
        )
    };
    button::Style {
        text_color,
        background: bg(background),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: rounded(7.0),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn toolbar_button(dark: bool, status: button::Status) -> button::Style {
    let t = tokens(dark);
    button::Style {
        text_color: if matches!(status, button::Status::Disabled) {
            t.text_tertiary
        } else {
            t.text_primary
        },
        background: bg(match status {
            button::Status::Hovered => t.hover_bg,
            button::Status::Pressed => t.push_pressed,
            _ => Color::TRANSPARENT,
        }),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: rounded(6.0),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn scrollable_style(dark: bool, status: scrollable::Status) -> scrollable::Style {
    let t = tokens(dark);
    let hovered = match status {
        scrollable::Status::Hovered {
            is_vertical_scrollbar_hovered,
            ..
        }
        | scrollable::Status::Dragged {
            is_vertical_scrollbar_dragged: is_vertical_scrollbar_hovered,
            ..
        } => is_vertical_scrollbar_hovered,
        scrollable::Status::Active { .. } => false,
    };
    let scroller = iced::widget::scrollable::Scroller {
        background: if hovered {
            t.scrollbar_hover
        } else {
            t.scrollbar
        }
        .into(),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: rounded(4.0),
        },
    };
    let rail = iced::widget::scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller,
    };
    scrollable::Style {
        container: Default::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
        auto_scroll: iced::widget::scrollable::AutoScroll {
            background: t.elevated_bg.into(),
            border: Border::default(),
            shadow: Default::default(),
            icon: t.text_secondary,
        },
    }
}

pub fn text_input_style(dark: bool, status: text_input::Status) -> text_input::Style {
    let t = tokens(dark);
    let focused = matches!(status, text_input::Status::Focused { .. });
    text_input::Style {
        background: t.field_bg.into(),
        border: Border {
            color: if focused {
                t.accent
            } else if matches!(status, text_input::Status::Hovered) {
                Color::from_rgba(t.accent.r, t.accent.g, t.accent.b, 0.45)
            } else {
                t.push_border
            },
            width: 1.0,
            radius: rounded(6.0),
        },
        icon: t.text_secondary,
        placeholder: t.text_tertiary,
        value: if matches!(status, text_input::Status::Disabled) {
            t.text_tertiary
        } else {
            t.text_primary
        },
        selection: Color::from_rgba(t.accent.r, t.accent.g, t.accent.b, 0.32),
    }
}

pub fn text_editor_style(dark: bool, status: text_editor::Status) -> text_editor::Style {
    let t = tokens(dark);
    text_editor::Style {
        background: t.field_bg.into(),
        border: Border {
            color: if matches!(status, text_editor::Status::Focused { .. }) {
                t.accent
            } else {
                t.push_border
            },
            width: 1.0,
            radius: rounded(6.0),
        },
        placeholder: t.text_tertiary,
        value: t.text_primary,
        selection: Color::from_rgba(t.accent.r, t.accent.g, t.accent.b, 0.32),
    }
}

pub fn pick_list_style(dark: bool, status: pick_list::Status) -> pick_list::Style {
    let t = tokens(dark);
    let active = pick_list::Style {
        text_color: t.text_primary,
        placeholder_color: t.text_tertiary,
        handle_color: t.text_secondary,
        background: t.field_bg.into(),
        border: Border {
            color: t.push_border,
            width: 1.0,
            radius: rounded(6.0),
        },
    };
    match status {
        pick_list::Status::Active => active,
        pick_list::Status::Hovered => pick_list::Style {
            border: Border {
                color: Color::from_rgba(t.accent.r, t.accent.g, t.accent.b, 0.6),
                ..active.border
            },
            ..active
        },
        pick_list::Status::Opened { .. } => pick_list::Style {
            border: Border {
                color: t.accent,
                ..active.border
            },
            ..active
        },
    }
}

pub fn progress_bar_style(dark: bool, accent: Color) -> progress_bar::Style {
    let t = tokens(dark);
    progress_bar::Style {
        background: t.segment_track.into(),
        bar: accent.into(),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: rounded(4.0),
        },
    }
}

pub fn checkbox_style(dark: bool, status: checkbox::Status) -> checkbox::Style {
    let t = tokens(dark);
    let checked = matches!(
        status,
        checkbox::Status::Active { is_checked: true }
            | checkbox::Status::Hovered { is_checked: true }
            | checkbox::Status::Disabled { is_checked: true }
    );
    checkbox::Style {
        background: if checked {
            t.accent.into()
        } else {
            t.field_bg.into()
        },
        icon_color: Color::WHITE,
        border: Border {
            color: if checked { t.accent } else { t.push_border },
            width: 1.0,
            radius: rounded(4.0),
        },
        text_color: Some(t.text_primary),
    }
}
