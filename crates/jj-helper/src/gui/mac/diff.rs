use objc2::rc::Retained;
use objc2_app_kit::{
    NSBackgroundColorAttributeName, NSColor, NSFontAttributeName, NSForegroundColorAttributeName,
    NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextView,
};
use objc2_foundation::{NSRange, NSString};

use super::widgets::{mono_font, ns};

pub fn apply_diff_text(tv: &NSTextView, text: &str, font_size: f64) {
    tv.setString(&ns(text));
    let Some(storage) = (unsafe { tv.textStorage() }) else {
        return;
    };
    let ns_full: Retained<NSString> = ns(text);
    let total = ns_full.length();
    let full_range = NSRange::new(0, total);
    let base_font = mono_font(font_size, 0.0);
    let bold_font = mono_font(font_size, 0.4);
    let style = NSMutableParagraphStyle::new();
    style.setLineSpacing(2.0);

    unsafe {
        storage.addAttribute_value_range(NSFontAttributeName, as_obj(&*base_font), full_range);
        storage.addAttribute_value_range(
            NSParagraphStyleAttributeName,
            as_obj(&*style),
            full_range,
        );
        storage.addAttribute_value_range(
            NSForegroundColorAttributeName,
            as_obj(&*NSColor::labelColor()),
            full_range,
        );
    }

    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let units = line.encode_utf16().count();
        let range = NSRange::new(offset, units);
        let (color, bold, bg) = line_style(body);
        let font = if bold { &bold_font } else { &base_font };
        unsafe {
            storage.addAttribute_value_range(
                NSForegroundColorAttributeName,
                as_obj(&*color),
                range,
            );
            storage.addAttribute_value_range(NSFontAttributeName, as_obj(&**font), range);
            if let Some(bg_color) = bg {
                storage.addAttribute_value_range(
                    NSBackgroundColorAttributeName,
                    as_obj(&*bg_color),
                    range,
                );
            }
        }
        offset += units;
    }
    tv.setNeedsDisplay(true);
}

fn as_obj<T: objc2::Message>(obj: &T) -> &objc2::runtime::AnyObject {
    unsafe { &*(obj as *const T as *const objc2::runtime::AnyObject) }
}

fn line_style(line: &str) -> (Retained<NSColor>, bool, Option<Retained<NSColor>>) {
    if line.starts_with("diff --git") {
        (NSColor::labelColor(), true, None)
    } else if line.starts_with("+++") || line.starts_with("---") {
        (NSColor::secondaryLabelColor(), true, None)
    } else if line.starts_with("@@") {
        (NSColor::systemBlueColor(), true, None)
    } else if line.starts_with('+') {
        (
            NSColor::systemGreenColor(),
            false,
            Some(NSColor::systemGreenColor().colorWithAlphaComponent(0.08)),
        )
    } else if line.starts_with('-') {
        (
            NSColor::systemRedColor(),
            false,
            Some(NSColor::systemRedColor().colorWithAlphaComponent(0.08)),
        )
    } else if line.starts_with("index ")
        || line.starts_with("new file")
        || line.starts_with("deleted file")
    {
        (NSColor::tertiaryLabelColor(), false, None)
    } else {
        (NSColor::labelColor(), false, None)
    }
}
