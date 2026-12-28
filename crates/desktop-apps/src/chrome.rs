use iced::font::Weight;
use iced::widget::{button, container, mouse_area, row, text};
use iced::{window, Alignment, Element, Length, Size, Task, Theme};
use sam_desktop_core::menu::{self, MenuActionSpec};
use sam_desktop_core::theme;

pub fn decode_icon(png_bytes: &[u8]) -> Option<window::icon::Icon> {
    let img = image::load_from_memory(png_bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    window::icon::from_rgba(img.into_raw(), w, h).ok()
}

pub fn window_settings(
    width: f32,
    height: f32,
    min_w: f32,
    min_h: f32,
    png_icon: &[u8],
) -> window::Settings {
    let args: Vec<String> = std::env::args().collect();
    let num_arg = |name: &str| -> Option<f32> {
        args.windows(2)
            .find(|w| w[0] == name)
            .and_then(|w| w[1].parse().ok())
            .or_else(|| {
                args.iter()
                    .find_map(|a| a.strip_prefix(&format!("{name}=")))
                    .and_then(|v| v.parse().ok())
            })
    };
    let width = num_arg("--width").unwrap_or(width);
    let height = num_arg("--height").unwrap_or(height);
    let min_w = min_w.min(width);
    let min_h = min_h.min(height);
    let settings = window::Settings {
        size: Size::new(width, height),
        min_size: Some(Size::new(min_w, min_h)),
        icon: decode_icon(png_icon),
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    let settings = window::Settings {
        platform_specific: window::settings::PlatformSpecific {
            title_hidden: true,
            titlebar_transparent: true,
            fullsize_content_view: true,
        },
        ..settings
    };
    settings
}

pub fn app_theme(dark: bool) -> Theme {
    theme::theme_for(dark)
}

pub fn app_style(dark: bool, _theme: &Theme) -> iced::theme::Style {
    let t = theme::tokens(dark);
    iced::theme::Style {
        background_color: t.content_bg,
        text_color: t.text_primary,
    }
}

pub fn toolbar_style(dark: bool) -> container::Style {
    let t = theme::tokens(dark);
    let mut s = theme::toolbar(dark);
    s.border = iced::border::Border {
        color: t.separator,
        width: 1.0,
        radius: iced::border::Radius::default(),
    };
    s
}

pub fn traffic_light_spacer() -> iced::widget::Space {
    iced::widget::Space::new()
        .width(Length::Fixed(72.0))
        .height(Length::Fixed(1.0))
}

pub fn top_toolbar<'a, M: Clone + 'a>(
    title: &str,
    subtitle: Option<&str>,
    trailing: Element<'a, M>,
    on_drag: M,
    dark: bool,
) -> Element<'a, M> {
    let t = theme::tokens(dark);
    let mut title_col = iced::widget::column![text(title.to_string())
        .size(13)
        .font(theme::font(Weight::Semibold))
        .color(t.text_primary)];
    if let Some(sub) = subtitle {
        title_col = title_col.push(text(sub.to_string()).size(11).color(t.text_secondary));
    }
    let bar = row![title_col.width(Length::Fill).spacing(1), trailing,]
        .spacing(10)
        .align_y(Alignment::Center)
        .padding(iced::Padding {
            top: 8.0,
            right: 18.0,
            bottom: 8.0,
            left: 18.0,
        })
        .height(Length::Fixed(52.0));

    mouse_area(
        container(bar)
            .width(Length::Fill)
            .style(move |_| toolbar_style(dark)),
    )
    .on_press(on_drag)
    .into()
}

pub fn sidebar_container<'a, M: 'a>(
    content: Element<'a, M>,
    dark: bool,
    width: f32,
) -> Element<'a, M> {
    let t = theme::tokens(dark);
    container(content)
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .style(move |_| {
            let mut s = theme::sidebar(dark);
            s.border = iced::border::Border {
                color: t.separator,
                width: 1.0,
                radius: iced::border::Radius::default(),
            };
            s
        })
        .into()
}

pub fn sidebar_header<'a, M: 'a>(label: &str, dark: bool) -> Element<'a, M> {
    let t = theme::tokens(dark);
    container(
        text(label.to_string())
            .size(11)
            .font(theme::font(Weight::Semibold))
            .color(t.text_tertiary),
    )
    .padding(iced::Padding {
        top: 4.0,
        right: 12.0,
        bottom: 6.0,
        left: 12.0,
    })
    .into()
}

pub fn sidebar_item<'a, M: Clone + 'a>(
    label: &str,
    detail: Option<&str>,
    selected: bool,
    on_press: M,
    dark: bool,
) -> Element<'a, M> {
    let t = theme::tokens(dark);
    let label_color = if selected {
        iced::Color::WHITE
    } else {
        t.text_primary
    };
    let sub_color = if selected {
        iced::Color::from_rgba(1.0, 1.0, 1.0, 0.8)
    } else {
        t.text_secondary
    };
    let mut inner = iced::widget::column![text(label.to_string())
        .size(13)
        .font(theme::font(Weight::Medium))
        .color(label_color)]
    .spacing(2);
    if let Some(d) = detail {
        inner = inner.push(text(d.to_string()).size(11).color(sub_color));
    }
    button(inner)
        .width(Length::Fill)
        .style(move |_, s| theme::sidebar_row(dark, selected, s))
        .padding(iced::Padding {
            top: 7.0,
            right: 10.0,
            bottom: 7.0,
            left: 10.0,
        })
        .on_press(on_press)
        .into()
}

pub fn sidebar_traffic_space<'a, M: 'a>() -> Element<'a, M> {
    container(text(""))
        .height(Length::Fixed(34.0))
        .width(Length::Fill)
        .into()
}

pub fn common_file_menu(save_label: &str) -> Vec<MenuActionSpec> {
    vec![
        MenuActionSpec::new("app.save", save_label, Some("Cmd+S")),
        MenuActionSpec::new("app.reload", "Reload", Some("Cmd+R")),
    ]
}

pub fn menu_poll_subscription<M: 'static + Send + Clone>(
    map: fn(Vec<String>) -> M,
) -> iced::Subscription<M> {
    menu::menu_poll_subscription().map(map)
}

pub fn fmt_int(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

pub fn capture_task(id: window::Id) -> Task<iced::window::Screenshot> {
    window::screenshot(id)
}

pub fn save_screenshot(png_path: &std::path::Path, shot: &iced::window::Screenshot) {
    let rgba: &[u8] = shot.rgba.as_ref();
    let (w, h) = (shot.size.width, shot.size.height);
    let _ = image::save_buffer(png_path, rgba, w, h, image::ColorType::Rgba8);
}

pub fn close_main<M>(id: window::Id) -> Task<M> {
    window::close(id)
}

pub fn drag_task<M>(id: window::Id) -> Task<M> {
    window::drag(id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn window_icon_decodes_from_app_png() {
        let png =
            include_bytes!("../../../packages/www/public/app-icons/random-small-apps-512.png");
        assert!(super::decode_icon(png).is_some());
        assert!(super::decode_icon(b"not a png").is_none());
    }
}
