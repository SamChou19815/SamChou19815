//! macOS semantic design tokens and widget styles. Light and dark palettes
//! follow AppKit's window, sidebar, control, label, and system accent colors.

use iced::border::{Border, Radius};
use iced::font::{Font, Style as FontStyle, Weight};
use iced::widget::{button, container, rule, scrollable, text_editor, text_input};
use iced::{color, theme, Background, Color, Shadow, Theme, Vector};

pub const ACCENT_LIGHT: Color = color!(0x007aff);
pub const ACCENT_DARK: Color = color!(0x0a84ff);

#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub window_bg: Color,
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
    pub on_selection_secondary: Color,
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
    pub edge: Color,
    pub node: Color,
    pub grid: Color,
    pub halo: Color,
    pub dim: Color,
    pub danger: Color,
}

pub fn tokens(dark: bool) -> Tokens {
    if dark {
        Tokens {
            window_bg: color!(0x202020),
            sidebar_bg: color!(0x262626),
            toolbar_bg: color!(0x202020),
            elevated_bg: color!(0x2e2e30),
            field_bg: color!(0x2f2f30),
            code_bg: color!(0x29292c),
            hover_bg: color!(0x323237),
            text_primary: color!(0xededf0),
            text_secondary: color!(0x98989d),
            text_tertiary: color!(0x808087),
            separator: Color::from_rgba(1.0, 1.0, 1.0, 0.10),
            accent: ACCENT_DARK,
            accent_soft: color!(0x1d3b63),
            selection_bg: color!(0x434344),
            on_selection_secondary: color!(0xc8c8cd),
            push_bg: color!(0x3a3a3e),
            push_hover: color!(0x47474d),
            push_pressed: color!(0x2e2e32),
            push_border: color!(0x1b1b1d),
            push_shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.25),
            segment_track: color!(0x2f2f30),
            segment_active: color!(0x5a5a60),
            segment_shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.28),
            chip_bg: color!(0x2f2f30),
            chip_hover: color!(0x3d3d42),
            scrollbar: color!(0x55555a),
            scrollbar_hover: color!(0x707077),
            edge: color!(0x424248),
            node: color!(0x98989f),
            grid: color!(0x2c2c31),
            halo: Color::from_rgba(0.039, 0.518, 1.0, 0.25),
            dim: Color::from_rgba(0.0, 0.0, 0.0, 0.48),
            danger: color!(0xd6362c),
        }
    } else {
        Tokens {
            window_bg: color!(0xffffff),
            sidebar_bg: color!(0xececef),
            toolbar_bg: color!(0xececef),
            elevated_bg: color!(0xffffff),
            field_bg: color!(0xffffff),
            code_bg: color!(0xf5f5f7),
            hover_bg: color!(0xe0e0e5),
            text_primary: color!(0x1d1d1f),
            text_secondary: color!(0x6e6e73),
            text_tertiary: color!(0x86868b),
            separator: Color::from_rgba(0.0, 0.0, 0.0, 0.10),
            accent: ACCENT_LIGHT,
            accent_soft: color!(0xdcecff),
            selection_bg: color!(0xdcdce2),
            on_selection_secondary: color!(0x4a4a4f),
            push_bg: color!(0xffffff),
            push_hover: color!(0xf6f6f8),
            push_pressed: color!(0xe6e6ea),
            push_border: color!(0xc8c8ce),
            push_shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.06),
            segment_track: color!(0xdfdfe4),
            segment_active: color!(0xffffff),
            segment_shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.12),
            chip_bg: color!(0xf0f0f3),
            chip_hover: color!(0xe4e4ea),
            scrollbar: color!(0xb4b4bc),
            scrollbar_hover: color!(0x8e8e96),
            edge: color!(0xc8c8d0),
            node: color!(0x8e8e93),
            grid: color!(0xe6e6ea),
            halo: Color::from_rgba(0.0, 0.478, 1.0, 0.20),
            dim: Color::from_rgba(0.0, 0.0, 0.0, 0.28),
            danger: color!(0xd70015),
        }
    }
}

/// AppKit system font (SF Pro). `System Font` is the English family name
/// fontdb registers for `/System/Library/Fonts/SFNS.ttf`, whose variable
/// weight axis cosmic-text drives for medium/semibold/bold.
pub fn font(weight: Weight) -> Font {
    #[cfg(target_os = "macos")]
    let family = iced::font::Family::Name("System Font");
    #[cfg(not(target_os = "macos"))]
    let family = iced::font::Family::SansSerif;
    Font {
        family,
        weight,
        ..Font::DEFAULT
    }
}

pub fn mono_font() -> Font {
    Font::MONOSPACE
}

pub fn italic_font() -> Font {
    Font {
        style: FontStyle::Italic,
        ..font(Weight::Normal)
    }
}

pub fn default_font() -> Font {
    font(Weight::Normal)
}

pub fn theme_for(dark: bool) -> Theme {
    let t = tokens(dark);
    Theme::custom(
        if dark { "macOS Dark" } else { "macOS Light" },
        theme::Palette {
            background: t.window_bg,
            text: t.text_primary,
            primary: t.accent,
            success: color!(0x28c840),
            danger: t.danger,
            warning: t.accent,
        },
    )
}

pub fn rounded(radius: f32) -> Radius {
    Radius {
        top_left: radius,
        top_right: radius,
        bottom_right: radius,
        bottom_left: radius,
    }
}

fn bg(color: Color) -> Option<Background> {
    Some(color.into())
}

// --- containers -------------------------------------------------------------

pub fn window_container(dark: bool) -> container::Style {
    container::Style {
        background: bg(tokens(dark).window_bg),
        ..Default::default()
    }
}

pub fn toolbar(dark: bool) -> container::Style {
    container::Style {
        background: bg(tokens(dark).toolbar_bg),
        ..Default::default()
    }
}

pub fn sidebar(dark: bool) -> container::Style {
    container::Style {
        background: bg(tokens(dark).sidebar_bg),
        ..Default::default()
    }
}

pub fn solid_background(dark: bool) -> container::Style {
    container::Style {
        background: bg(tokens(dark).window_bg),
        ..Default::default()
    }
}

pub fn tooltip(dark: bool) -> container::Style {
    container::Style {
        background: bg(tokens(dark).elevated_bg),
        border: Border {
            color: tokens(dark).separator,
            width: 1.0,
            radius: rounded(6.0),
        },
        text_color: Some(tokens(dark).text_primary),
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.22),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 12.0,
        },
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
            radius: rounded(8.0),
        },
        ..Default::default()
    }
}

pub fn quote_bar(dark: bool) -> container::Style {
    container::Style {
        background: bg(tokens(dark).accent),
        border: Border {
            radius: rounded(1.5),
            ..Default::default()
        },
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
            radius: rounded(14.0),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, if dark { 0.55 } else { 0.22 }),
            offset: Vector::new(0.0, 16.0),
            blur_radius: 48.0,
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

// --- buttons ----------------------------------------------------------------

/// Standard AppKit push button: filled surface, hairline border, soft shadow,
/// 6-7px corner radius, and real hover/pressed feedback.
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
            radius: rounded(7.0),
        },
        shadow: Shadow {
            color: t.push_shadow,
            offset: Vector::new(0.0, 1.0),
            blur_radius: 1.5,
        },
        snap: true,
    }
}

pub fn primary_button(dark: bool, status: button::Status) -> button::Style {
    let t = tokens(dark);
    let base = t.accent;
    let background = match status {
        button::Status::Active => base,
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
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.16),
            width: 1.0,
            radius: rounded(7.0),
        },
        shadow: Shadow {
            color: t.push_shadow,
            offset: Vector::new(0.0, 1.0),
            blur_radius: 1.5,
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
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.20),
            width: 1.0,
            radius: rounded(7.0),
        },
        shadow: Shadow {
            color: t.push_shadow,
            offset: Vector::new(0.0, 1.0),
            blur_radius: 1.5,
        },
        snap: true,
    }
}

/// One segment of an NSSegmentedControl.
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

/// Source-list note row (background and text colors handled by view for
/// selected-state contrast).
pub fn note_row(dark: bool, selected: bool, status: button::Status) -> button::Style {
    let t = tokens(dark);
    let background = if selected {
        t.selection_bg
    } else {
        match status {
            button::Status::Hovered => t.hover_bg,
            button::Status::Pressed => t.push_pressed,
            _ => Color::TRANSPARENT,
        }
    };
    button::Style {
        text_color: t.text_primary,
        background: bg(background),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: rounded(8.0),
        },
        shadow: Shadow::default(),
        snap: false,
    }
}

/// Borderless toolbar button: transparent until hovered, like AppKit toolbar items.
pub fn toolbar_button(dark: bool, text_color: Color, status: button::Status) -> button::Style {
    let t = tokens(dark);
    button::Style {
        text_color: if matches!(status, button::Status::Disabled) {
            t.text_tertiary
        } else {
            text_color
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

pub fn chip(dark: bool, status: button::Status) -> button::Style {
    let t = tokens(dark);
    let background = match status {
        button::Status::Active => t.chip_bg,
        button::Status::Hovered | button::Status::Pressed => t.chip_hover,
        button::Status::Disabled => t.chip_bg,
    };
    button::Style {
        text_color: t.text_primary,
        background: bg(background),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: rounded(999.0),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

// --- scrollbars ---------------------------------------------------------------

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
            radius: rounded(3.0),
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

// --- inputs -------------------------------------------------------------------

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
                t.separator
            },
            width: 1.0,
            radius: rounded(7.0),
        },
        icon: t.text_secondary,
        placeholder: t.text_tertiary,
        value: t.text_primary,
        selection: Color::from_rgba(t.accent.r, t.accent.g, t.accent.b, 0.32),
    }
}

pub fn text_editor_style(dark: bool, _status: text_editor::Status) -> text_editor::Style {
    let t = tokens(dark);
    text_editor::Style {
        background: t.window_bg.into(),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: Radius::default(),
        },
        placeholder: t.text_tertiary,
        value: t.text_primary,
        selection: Color::from_rgba(t.accent.r, t.accent.g, t.accent.b, 0.32),
    }
}
