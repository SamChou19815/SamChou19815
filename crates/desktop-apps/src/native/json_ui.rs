use objc2::rc::Retained;
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView};
use serde_json::{json, Value};

pub use crate::small_apps::json_editor::EDITABLE_APPS;

use super::ids::*;
use super::kit::*;
use super::objc::UiTarget;
use super::state::{start_json_load, start_json_save, AppState};

pub fn build_json(s: &AppState, refs: &mut BuiltRefs, _target: &UiTarget) -> Retained<NSView> {
    let mtm = s.mtm;
    let root = NSView::initWithFrame(mtm.alloc::<NSView>(), rect(0.0, 0.0, 900.0, 600.0));
    let (scroll, tv) = make_text_view(mtm, &s.json.text, true, 12.5);
    tv.setFont(Some(&mono_font(12.5)));
    scroll.setBorderType(NSBorderType::NoBorder);
    scroll.setFrame(root.bounds());
    scroll.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    refs.add_text_view("json.text", &tv);
    root.addSubview(&scroll);
    root
}

pub fn ensure_json_loaded(s: &mut AppState) {
    let loaded_current = s.json.loaded_for.as_deref() == Some(s.json.app_id.as_str());
    if loaded_current || s.json.loading {
        return;
    }
    if let Some(client) = &s.auth.client {
        s.json.loading = true;
        s.json.status = None;
        s.json_gen = s.json_gen.wrapping_add(1);
        let gen = s.json_gen;
        start_json_load(client, s.json.app_id.clone(), gen);
    }
}

pub fn reload_json(s: &mut AppState) -> bool {
    if let Some(client) = &s.auth.client {
        s.json.loading = true;
        s.json.status = None;
        s.json_gen = s.json_gen.wrapping_add(1);
        let gen = s.json_gen;
        start_json_load(client, s.json.app_id.clone(), gen);
        return true;
    }
    false
}

fn to_editable_text(data: &Value) -> String {
    let v = if data.is_null() {
        json!({})
    } else {
        data.clone()
    };
    format!(
        "{}\n",
        serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".into())
    )
}

pub fn handle_json_pure_action(
    s: &mut AppState,
    tag: isize,
    sender: Option<&objc2::runtime::AnyObject>,
) -> Option<super::state::Effects> {
    use super::state::Effects;
    let mut eff = Effects::default();
    match tag {
        JSON_APP_POPUP => {
            if let Some(p) = sender.and_then(|o| o.downcast_ref::<objc2_app_kit::NSPopUpButton>()) {
                let idx = p.indexOfSelectedItem() as usize;
                if let Some((id, _)) = EDITABLE_APPS.get(idx) {
                    s.json.app_id = id.to_string();
                    s.json.status = None;
                    reload_json(s);
                }
            }
            eff.toolbar = true;
            eff.refresh_labels = true;
        }
        JSON_FORMAT => {
            if let Ok(v) = serde_json::from_str::<Value>(&s.json.text) {
                let formatted = to_editable_text(&v);
                s.json.dirty = formatted != s.json.text;
                s.json.text = formatted.clone();
                eff.sync_text.push(("json.text".into(), formatted));
                s.json.status = Some((true, "Formatted.".into()));
            } else {
                let err = serde_json::from_str::<Value>(&s.json.text)
                    .err()
                    .map(|e| e.to_string())
                    .unwrap_or_default();
                s.json.status = Some((false, format!("Invalid JSON: {err}")));
            }
            eff.refresh_labels = true;
        }
        JSON_COPY => {
            copy_string_to_pasteboard(&s.json.text);
            s.json.status = Some((true, "Copied to clipboard.".into()));
            eff.refresh_labels = true;
        }
        JSON_PASTE => {
            if let Some(cb) = read_clipboard_string() {
                s.json.text = cb.clone();
                s.json.dirty = true;
                eff.sync_text.push(("json.text".into(), cb));
                eff.refresh_labels = true;
            }
        }
        _ => return None,
    }
    Some(eff)
}

pub fn save_json(s: &mut AppState) -> bool {
    if s.json.saving {
        return false;
    }
    let Ok(value) = serde_json::from_str::<Value>(&s.json.text) else {
        s.json.status = Some((false, "Cannot save: document is not valid JSON.".into()));
        return true;
    };
    let Some(client) = s.auth.client.clone() else {
        return false;
    };
    s.json.saving = true;
    s.json.status = None;
    s.json_gen = s.json_gen.wrapping_add(1);
    let gen = s.json_gen;
    start_json_save(&client, s.json.app_id.clone(), value, gen);
    true
}

use objc2_app_kit::NSBorderType;
