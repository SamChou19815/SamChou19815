//! Native macOS menu bar via `muda` (AppKit `NSMenu`) with cross-platform no-op
//! fallbacks so workspace CI on other platforms compiles cleanly.
//!
//! Edit clipboard accelerators (⌘C/⌘V/⌘X/⌘A) are intentionally left out of the
//! menu bar so AppKit does not swallow them before text inputs see them.

use std::time::Duration;

use iced::{time, Subscription};

#[derive(Debug, Clone)]
pub struct MenuActionSpec {
    pub id: String,
    pub label: String,
    pub accel: Option<String>,
}

impl MenuActionSpec {
    pub fn new(id: &str, label: &str, accel: Option<&str>) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            accel: accel.map(str::to_string),
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::cell::RefCell;

    use muda::accelerator::Accelerator;
    use muda::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};

    use super::MenuActionSpec;

    struct NativeMenus {
        _root: Menu,
        _submenus: Vec<Submenu>,
        _items: Vec<MenuItem>,
    }

    thread_local! {
        static MENUS: RefCell<Option<NativeMenus>> = const { RefCell::new(None) };
    }

    fn accel(s: &str) -> Option<Accelerator> {
        s.parse::<Accelerator>().ok()
    }

    pub fn install(
        app_name: &str,
        file_items: Vec<MenuActionSpec>,
        view_items: Vec<MenuActionSpec>,
        extra_menus: Vec<(String, Vec<MenuActionSpec>)>,
    ) -> bool {
        MENUS.with(|slot| {
            if slot.borrow().is_some() {
                return false;
            }
            let root = Menu::new();
            let mut submenus: Vec<Submenu> = Vec::new();
            let mut items: Vec<MenuItem> = Vec::new();

            let app_menu = Submenu::new(app_name, true);
            let _ = app_menu.append(&PredefinedMenuItem::about(None, None));
            let _ = app_menu.append(&PredefinedMenuItem::separator());
            let _ = app_menu.append(&PredefinedMenuItem::services(None));
            let _ = app_menu.append(&PredefinedMenuItem::separator());
            let _ = app_menu.append(&PredefinedMenuItem::hide(None));
            let _ = app_menu.append(&PredefinedMenuItem::hide_others(None));
            let _ = app_menu.append(&PredefinedMenuItem::show_all(None));
            let _ = app_menu.append(&PredefinedMenuItem::separator());
            let _ = app_menu.append(&PredefinedMenuItem::quit(None));
            let _ = root.append(&app_menu);
            submenus.push(app_menu);

            if !file_items.is_empty() {
                let file_menu = Submenu::new("File", true);
                for spec in &file_items {
                    let item = MenuItem::with_id(
                        MenuId::new(&spec.id),
                        &spec.label,
                        true,
                        spec.accel.as_deref().and_then(accel),
                    );
                    let _ = file_menu.append(&item);
                    items.push(item);
                }
                let _ = file_menu.append(&PredefinedMenuItem::separator());
                let _ = file_menu.append(&PredefinedMenuItem::close_window(Some("Close Window")));
                let _ = root.append(&file_menu);
                submenus.push(file_menu);
            }

            if !view_items.is_empty() {
                let view_menu = Submenu::new("View", true);
                for spec in &view_items {
                    let item = MenuItem::with_id(
                        MenuId::new(&spec.id),
                        &spec.label,
                        true,
                        spec.accel.as_deref().and_then(accel),
                    );
                    let _ = view_menu.append(&item);
                    items.push(item);
                }
                let _ = view_menu.append(&PredefinedMenuItem::separator());
                let _ = view_menu.append(&PredefinedMenuItem::fullscreen(None));
                let _ = root.append(&view_menu);
                submenus.push(view_menu);
            }

            for (title, entries) in extra_menus {
                if entries.is_empty() {
                    continue;
                }
                let menu = Submenu::new(&title, true);
                for spec in entries {
                    let item = MenuItem::with_id(
                        MenuId::new(&spec.id),
                        &spec.label,
                        true,
                        spec.accel.as_deref().and_then(accel),
                    );
                    let _ = menu.append(&item);
                    items.push(item);
                }
                let _ = root.append(&menu);
                submenus.push(menu);
            }

            let window_menu = Submenu::new("Window", true);
            let _ = window_menu.append(&PredefinedMenuItem::minimize(None));
            let _ = window_menu.append(&PredefinedMenuItem::zoom(None));
            let _ = window_menu.append(&PredefinedMenuItem::separator());
            let _ = window_menu.append(&PredefinedMenuItem::bring_all_to_front(None));
            let _ = root.append(&window_menu);

            root.init_for_nsapp();
            submenus.push(window_menu);
            *slot.borrow_mut() = Some(NativeMenus {
                _root: root,
                _submenus: submenus,
                _items: items,
            });
            true
        })
    }

    pub fn set_item_enabled(id: &str, enabled: bool) {
        MENUS.with(|slot| {
            if let Some(menus) = slot.borrow().as_ref() {
                for item in &menus._items {
                    if item.id().0 == id {
                        item.set_enabled(enabled);
                    }
                }
            }
        });
    }

    pub fn poll_events() -> Vec<String> {
        let mut ids = Vec::new();
        for event in MenuEvent::receiver().try_iter() {
            ids.push(event.id.0.clone());
        }
        ids
    }
}

pub fn install_native_menu(
    app_name: &str,
    file_items: Vec<MenuActionSpec>,
    view_items: Vec<MenuActionSpec>,
    extra_menus: Vec<(String, Vec<MenuActionSpec>)>,
) -> bool {
    #[cfg(target_os = "macos")]
    {
        platform::install(app_name, file_items, view_items, extra_menus)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app_name, file_items, view_items, extra_menus);
        false
    }
}

pub fn set_item_enabled(id: &str, enabled: bool) {
    #[cfg(target_os = "macos")]
    platform::set_item_enabled(id, enabled);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (id, enabled);
    }
}

pub fn poll_menu_events() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        platform::poll_events()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

pub fn menu_poll_subscription() -> Subscription<Vec<String>> {
    time::every(Duration::from_millis(60)).map(|_| poll_menu_events())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn menu_accelerators_parse() {
        for s in ["Cmd+S", "Cmd+R", "Cmd+Alt+1", "Ctrl+Tab"] {
            assert!(
                s.parse::<muda::accelerator::Accelerator>().is_ok(),
                "failed to parse {s}"
            );
        }
    }
}
