use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::sel;
use objc2_app_kit::{
    NSAlert, NSAlertStyle, NSBackingStoreType, NSBezelStyle, NSBorderType, NSButton, NSButtonType,
    NSColor, NSComboBox, NSControl, NSControlStateValueOff, NSControlStateValueOn, NSFont,
    NSFontWeightRegular, NSFontWeightSemibold, NSImage, NSLineBreakMode, NSModalResponseOK,
    NSPopUpButton, NSProgressIndicator, NSProgressIndicatorStyle, NSScrollView, NSSearchField,
    NSSegmentedControl, NSTableColumn, NSTableViewColumnAutoresizingStyle,
    NSTableViewGridLineStyle, NSTableViewRowSizeStyle, NSTableViewStyle, NSTextAlignment,
    NSTextField, NSTextView, NSView, NSViewController, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    MainThreadMarker, NSAttributedStringKey, NSDictionary, NSPoint, NSRect, NSSize,
    NSSortDescriptor, NSString,
};

use super::objc::{target_as_any, CanvasView, HBoxView, MenuTableView, UiTarget, VBoxView};

pub type Mtm = MainThreadMarker;

pub fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect {
        origin: NSPoint { x, y },
        size: NSSize {
            width: w.max(0.0),
            height: h.max(0.0),
        },
    }
}

pub fn font(size: f64, weight: objc2_app_kit::NSFontWeight) -> Retained<NSFont> {
    NSFont::systemFontOfSize_weight(size, weight)
}

pub fn regular_font(size: f64) -> Retained<NSFont> {
    font(size, unsafe { NSFontWeightRegular })
}

pub fn semibold_font(size: f64) -> Retained<NSFont> {
    font(size, unsafe { NSFontWeightSemibold })
}

pub fn mono_font(size: f64) -> Retained<NSFont> {
    NSFont::monospacedSystemFontOfSize_weight(size, unsafe { NSFontWeightRegular })
}

pub fn tabular_font(size: f64) -> Retained<NSFont> {
    NSFont::monospacedDigitSystemFontOfSize_weight(size, unsafe { NSFontWeightRegular })
}

pub fn symbol(name: &str, mtm: Mtm) -> Option<Retained<NSImage>> {
    let _ = mtm;
    let img =
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(name), Some(&ns(name)))?;
    img.setTemplate(true);
    Some(img)
}

pub fn label(
    mtm: Mtm,
    text: &str,
    size: f64,
    color: &NSColor,
    weight: objc2_app_kit::NSFontWeight,
) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&ns(text), mtm);
    l.setFont(Some(&font(size, weight)));
    l.setTextColor(Some(color));
    let lh = size + 5.0;
    l.setFrameSize(NSSize {
        width: 100.0,
        height: lh,
    });
    l.cell()
        .unwrap()
        .setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    l
}

pub fn label_right(
    mtm: Mtm,
    text: &str,
    size: f64,
    color: &NSColor,
    weight: objc2_app_kit::NSFontWeight,
) -> Retained<NSTextField> {
    let l = label(mtm, text, size, color, weight);
    l.setAlignment(NSTextAlignment::Right);
    l
}

pub fn label_center(
    mtm: Mtm,
    text: &str,
    size: f64,
    color: &NSColor,
    weight: objc2_app_kit::NSFontWeight,
) -> Retained<NSTextField> {
    let l = label(mtm, text, size, color, weight);
    l.setAlignment(NSTextAlignment::Center);
    l
}

pub fn secondary(mtm: Mtm, text: &str, size: f64) -> Retained<NSTextField> {
    label(mtm, text, size, &NSColor::secondaryLabelColor(), unsafe {
        NSFontWeightRegular
    })
}

pub fn primary(mtm: Mtm, text: &str, size: f64) -> Retained<NSTextField> {
    label(mtm, text, size, &NSColor::labelColor(), unsafe {
        NSFontWeightRegular
    })
}

pub fn heading(mtm: Mtm, text: &str, size: f64) -> Retained<NSTextField> {
    label(mtm, text, size, &NSColor::labelColor(), unsafe {
        NSFontWeightSemibold
    })
}

pub fn title_label(mtm: Mtm, text: &str) -> Retained<NSTextField> {
    label(mtm, text, 20.0, &NSColor::labelColor(), unsafe {
        NSFontWeightSemibold
    })
}

pub fn text_field(
    mtm: Mtm,
    initial: &str,
    placeholder: &str,
    width: f64,
    tag: isize,
    target: &UiTarget,
) -> Retained<NSTextField> {
    let f = NSTextField::initWithFrame(mtm.alloc::<NSTextField>(), rect(0.0, 0.0, width, 24.0));
    f.setStringValue(&ns(initial));
    f.setPlaceholderString(Some(&ns(placeholder)));
    f.setFont(Some(&regular_font(13.0)));
    f.setTag(tag);
    wire_control(&f, target_as_any(target));
    f
}

pub fn secure_field(
    mtm: Mtm,
    initial: &str,
    placeholder: &str,
    width: f64,
    tag: isize,
    target: &UiTarget,
) -> Retained<NSTextField> {
    let sf = objc2_app_kit::NSSecureTextField::initWithFrame(
        mtm.alloc::<objc2_app_kit::NSSecureTextField>(),
        rect(0.0, 0.0, width, 24.0),
    );
    let f: Retained<NSTextField> = unsafe { Retained::cast_unchecked(sf) };
    f.setStringValue(&ns(initial));
    f.setPlaceholderString(Some(&ns(placeholder)));
    f.setFont(Some(&regular_font(13.0)));
    f.setTag(tag);
    wire_control(&f, target_as_any(target));
    f
}

pub fn search_field(
    mtm: Mtm,
    initial: &str,
    placeholder: &str,
    width: f64,
    tag: isize,
    target: &UiTarget,
) -> Retained<NSSearchField> {
    let f = NSSearchField::initWithFrame(mtm.alloc::<NSSearchField>(), rect(0.0, 0.0, width, 24.0));
    f.setStringValue(&ns(initial));
    f.setPlaceholderString(Some(&ns(placeholder)));
    f.setFont(Some(&regular_font(13.0)));
    f.setTag(tag);
    wire_control(&f, target_as_any(target));
    f
}

pub fn combo_box(
    mtm: Mtm,
    initial: &str,
    items: &[String],
    width: f64,
    tag: isize,
    target: &UiTarget,
) -> Retained<NSComboBox> {
    let c = NSComboBox::initWithFrame(mtm.alloc::<NSComboBox>(), rect(0.0, 0.0, width, 24.0));
    c.setUsesDataSource(false);
    for item in items {
        unsafe { c.addItemWithObjectValue(&ns(item)) };
    }
    c.setStringValue(&ns(initial));
    c.setFont(Some(&regular_font(13.0)));
    c.setCompletes(true);
    c.setNumberOfVisibleItems(12);
    c.setTag(tag);
    wire_control(&c, target_as_any(target));
    c
}

pub fn wire_control(c: &NSControl, target: &AnyObject) {
    unsafe {
        c.setTarget(Some(target));
        c.setAction(Some(sel!(samAction:)));
    }
}

pub fn button(mtm: Mtm, title: &str, tag: isize, target: &UiTarget) -> Retained<NSButton> {
    let b = unsafe {
        NSButton::buttonWithTitle_target_action(
            &ns(title),
            Some(target_as_any(target)),
            Some(sel!(samAction:)),
            mtm,
        )
    };
    b.setBezelStyle(NSBezelStyle::Push);
    b.setTag(tag);
    b.setFont(Some(&regular_font(13.0)));
    b.sizeToFit();
    let mut size = b.frame().size;
    size.height = 26.0;
    b.setFrameSize(size);
    b
}

pub fn default_button(mtm: Mtm, title: &str, tag: isize, target: &UiTarget) -> Retained<NSButton> {
    let b = button(mtm, title, tag, target);
    b.setKeyEquivalent(&ns("\r"));
    b
}

pub fn cancel_button(mtm: Mtm, title: &str, tag: isize, target: &UiTarget) -> Retained<NSButton> {
    let b = button(mtm, title, tag, target);
    b.setKeyEquivalent(&ns("\u{1b}"));
    b
}

pub fn checkbox(
    mtm: Mtm,
    title: &str,
    checked: bool,
    tag: isize,
    target: &UiTarget,
) -> Retained<NSButton> {
    let b = unsafe {
        NSButton::buttonWithTitle_target_action(
            &ns(title),
            Some(target_as_any(target)),
            Some(sel!(samAction:)),
            mtm,
        )
    };
    b.setButtonType(NSButtonType::Switch);
    b.setState(if checked {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    b.setTag(tag);
    b.setFont(Some(&regular_font(13.0)));
    b.sizeToFit();
    let mut size = b.frame().size;
    size.height = 20.0;
    b.setFrameSize(size);
    b
}

pub fn segmented(
    mtm: Mtm,
    items: &[&str],
    selected: isize,
    tag: isize,
    target: &UiTarget,
) -> Retained<NSSegmentedControl> {
    let s = NSSegmentedControl::initWithFrame(
        mtm.alloc::<NSSegmentedControl>(),
        rect(0.0, 0.0, 300.0, 26.0),
    );
    s.setSegmentCount(items.len() as isize);
    for (i, item) in items.iter().enumerate() {
        s.setLabel_forSegment(&ns(item), i as isize);
    }
    s.setSelectedSegment(selected);
    s.setFont(Some(&regular_font(12.0)));
    s.setTag(tag);
    wire_control(&s, target_as_any(target));
    s.sizeToFit();
    let mut sz = s.frame().size;
    sz.height = 26.0;
    s.setFrameSize(sz);
    s
}

pub fn popup(
    mtm: Mtm,
    items: &[String],
    selected_index: usize,
    tag: isize,
    target: &UiTarget,
    width: f64,
) -> Retained<NSPopUpButton> {
    let p = NSPopUpButton::initWithFrame_pullsDown(
        mtm.alloc::<NSPopUpButton>(),
        rect(0.0, 0.0, width, 26.0),
        false,
    );
    for item in items {
        p.addItemWithTitle(&ns(item));
    }
    if items.is_empty() {
        p.addItemWithTitle(&ns(""));
        p.selectItemAtIndex(0);
    } else {
        let idx = selected_index.min(items.len() - 1);
        p.selectItemAtIndex(idx as isize);
    }
    p.setFont(Some(&regular_font(13.0)));
    p.setTag(tag);
    wire_control(&p, target_as_any(target));
    p.setFrameSize(NSSize {
        width,
        height: 26.0,
    });
    p
}

pub fn progress_bar(mtm: Mtm, value: f64) -> Retained<NSProgressIndicator> {
    let p = NSProgressIndicator::initWithFrame(
        mtm.alloc::<NSProgressIndicator>(),
        rect(0.0, 0.0, 200.0, 8.0),
    );
    p.setStyle(NSProgressIndicatorStyle::Bar);
    p.setIndeterminate(false);
    p.setMinValue(0.0);
    p.setMaxValue(100.0);
    p.setDoubleValue(value.clamp(0.0, 100.0));
    p
}

pub fn separator_line(mtm: Mtm, horizontal: bool) -> Retained<NSView> {
    let frame = if horizontal {
        rect(0.0, 0.0, 100.0, 1.0)
    } else {
        rect(0.0, 0.0, 1.0, 100.0)
    };
    let b = objc2_app_kit::NSBox::initWithFrame(mtm.alloc::<objc2_app_kit::NSBox>(), frame);
    b.setBoxType(objc2_app_kit::NSBoxType::Separator);
    b.setFrameSize(frame.size);
    // NSBox is an NSView; cast safely via Retained cast
    let view: Retained<NSView> = unsafe { Retained::cast_unchecked(b) };
    view
}

pub fn vbox(mtm: Mtm) -> Retained<VBoxView> {
    VBoxView::new_view(mtm, 0.0, 8.0)
}

pub fn hbox(mtm: Mtm) -> Retained<HBoxView> {
    HBoxView::new_view(mtm, 0.0, 8.0)
}

pub fn visual_effect_sidebar(mtm: Mtm) -> Retained<NSVisualEffectView> {
    let v = NSVisualEffectView::initWithFrame(
        mtm.alloc::<NSVisualEffectView>(),
        rect(0.0, 0.0, 220.0, 600.0),
    );
    v.setMaterial(NSVisualEffectMaterial::Sidebar);
    v.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    v.setState(NSVisualEffectState::FollowsWindowActiveState);
    v
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Label,
    Secondary,
    Tertiary,
    Red,
    Green,
    Blue,
}

impl Tone {
    pub fn color(self) -> Retained<NSColor> {
        match self {
            Self::Label => NSColor::labelColor(),
            Self::Secondary => NSColor::secondaryLabelColor(),
            Self::Tertiary => NSColor::tertiaryLabelColor(),
            Self::Red => NSColor::systemRedColor(),
            Self::Green => NSColor::systemGreenColor(),
            Self::Blue => NSColor::systemBlueColor(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ColDef {
    pub id: &'static str,
    pub title: &'static str,
    pub width: f64,
    pub min_width: f64,
    pub align: NSTextAlignment,
    pub sortable: bool,
}

impl ColDef {
    pub const fn new(
        id: &'static str,
        title: &'static str,
        width: f64,
        align: NSTextAlignment,
    ) -> Self {
        let mw = if width * 0.6 > 50.0 {
            width * 0.6
        } else {
            50.0
        };
        Self {
            id,
            title,
            width,
            min_width: mw,
            align,
            sortable: true,
        }
    }
    pub const fn unsorted(mut self) -> Self {
        self.sortable = false;
        self
    }
}

#[derive(Debug, Clone)]
pub enum Cell {
    Text {
        text: String,
        tone: Tone,
        semibold: bool,
        mono: bool,
    },
    Check {
        on: bool,
        cmd_tag: isize,
        row_key: String,
    },
}

impl Cell {
    pub fn text(s: impl Into<String>) -> Self {
        Self::Text {
            text: s.into(),
            tone: Tone::Label,
            semibold: false,
            mono: false,
        }
    }
    pub fn tone(s: impl Into<String>, tone: Tone) -> Self {
        Self::Text {
            text: s.into(),
            tone,
            semibold: false,
            mono: false,
        }
    }
    pub fn bold(s: impl Into<String>) -> Self {
        Self::Text {
            text: s.into(),
            tone: Tone::Label,
            semibold: true,
            mono: false,
        }
    }
    pub fn num(s: impl Into<String>, tone: Tone) -> Self {
        Self::Text {
            text: s.into(),
            tone,
            semibold: false,
            mono: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TableData {
    pub rows: Vec<Vec<Cell>>,
    pub ids: Vec<String>,
}

pub fn make_table(
    mtm: Mtm,
    tag: isize,
    cols: &[ColDef],
    target: &UiTarget,
    multi_select: bool,
    style: NSTableViewStyle,
) -> (Retained<NSScrollView>, Retained<MenuTableView>) {
    let table = MenuTableView::new_table(mtm, rect(0.0, 0.0, 800.0, 400.0));
    table.setTag(tag);
    table.setStyle(style);
    unsafe {
        table.setDataSource(Some(objc2::runtime::ProtocolObject::from_ref(target)));
    }
    unsafe {
        table.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(target)));
    }
    table.setUsesAlternatingRowBackgroundColors(true);
    table.setAllowsMultipleSelection(multi_select);
    table.setAllowsColumnReordering(style != NSTableViewStyle::SourceList);
    table.setAllowsColumnResizing(style != NSTableViewStyle::SourceList);
    table.setColumnAutoresizingStyle(if style == NSTableViewStyle::SourceList {
        NSTableViewColumnAutoresizingStyle::FirstColumnOnlyAutoresizingStyle
    } else {
        NSTableViewColumnAutoresizingStyle::LastColumnOnlyAutoresizingStyle
    });
    table.setGridStyleMask(if style == NSTableViewStyle::SourceList {
        NSTableViewGridLineStyle::GridNone
    } else {
        NSTableViewGridLineStyle::SolidHorizontalGridLineMask
    });
    table.setRowSizeStyle(NSTableViewRowSizeStyle::Default);
    table.setRowHeight(24.0);
    table.setIntercellSpacing(NSSize {
        width: 12.0,
        height: 2.0,
    });
    if style == NSTableViewStyle::SourceList {
        table.setHeaderView(None);
    }
    unsafe {
        table.setTarget(Some(target));
        table.setDoubleAction(Some(sel!(doubleAction:)));
    }
    for c in cols {
        let col = NSTableColumn::initWithIdentifier(mtm.alloc::<NSTableColumn>(), &ns(c.id));
        col.setTitle(&ns(c.title));
        col.setWidth(c.width);
        col.setMinWidth(c.min_width);
        col.setEditable(false);
        col.setResizingMask(objc2_app_kit::NSTableColumnResizingOptions::UserResizingMask);
        col.headerCell().setAlignment(c.align);
        if c.sortable && style != NSTableViewStyle::SourceList {
            let sd = NSSortDescriptor::sortDescriptorWithKey_ascending(Some(&ns(c.id)), true);
            col.setSortDescriptorPrototype(Some(&sd));
        }
        table.addTableColumn(&col);
    }
    table.sizeLastColumnToFit();
    let scroll =
        NSScrollView::initWithFrame(mtm.alloc::<NSScrollView>(), rect(0.0, 0.0, 800.0, 400.0));
    scroll.setDocumentView(Some(&table));
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(style != NSTableViewStyle::SourceList);
    scroll.setAutohidesScrollers(true);
    scroll.setBorderType(if style == NSTableViewStyle::SourceList {
        NSBorderType::NoBorder
    } else {
        NSBorderType::BezelBorder
    });
    scroll.setDrawsBackground(style != NSTableViewStyle::SourceList);
    scroll.setBackgroundColor(&NSColor::textBackgroundColor());
    (scroll, table)
}

pub fn make_text_view(
    mtm: Mtm,
    text: &str,
    mono: bool,
    font_size: f64,
) -> (Retained<NSScrollView>, Retained<NSTextView>) {
    let scroll = NSTextView::scrollableTextView(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(true);
    scroll.setBackgroundColor(&NSColor::textBackgroundColor());
    scroll.setBorderType(NSBorderType::BezelBorder);
    let tv = scroll
        .documentView()
        .and_then(|v| v.downcast::<NSTextView>().ok())
        .unwrap_or_else(|| {
            let fallback =
                NSTextView::initWithFrame(mtm.alloc::<NSTextView>(), rect(0.0, 0.0, 400.0, 300.0));
            scroll.setDocumentView(Some(&fallback));
            fallback
        });
    tv.setString(&ns(text));
    tv.setRichText(false);
    let tv_fnt = if mono {
        mono_font(font_size)
    } else {
        regular_font(font_size)
    };
    tv.setFont(Some(&tv_fnt));
    tv.setTextColor(Some(&NSColor::textColor()));
    tv.setBackgroundColor(&NSColor::textBackgroundColor());
    tv.setDrawsBackground(true);
    tv.setUsesFindBar(true);
    tv.setAllowsUndo(true);
    tv.setAutomaticQuoteSubstitutionEnabled(false);
    tv.setAutomaticDashSubstitutionEnabled(false);
    tv.setAutomaticTextReplacementEnabled(false);
    tv.setAutomaticSpellingCorrectionEnabled(false);
    tv.setContinuousSpellCheckingEnabled(false);
    (scroll, tv)
}

pub fn alert_ok(mtm: Mtm, title: &str, body: &str, ok_title: &str) {
    let a = NSAlert::new(mtm);
    a.setAlertStyle(NSAlertStyle::Informational);
    a.setMessageText(&ns(title));
    a.setInformativeText(&ns(body));
    a.addButtonWithTitle(&ns(ok_title));
    a.runModal();
}

pub fn alert_error(mtm: Mtm, title: &str, body: &str) {
    let a = NSAlert::new(mtm);
    a.setAlertStyle(NSAlertStyle::Warning);
    a.setMessageText(&ns(title));
    a.setInformativeText(&ns(body));
    a.addButtonWithTitle(&ns("OK"));
    a.runModal();
}

pub fn confirm(mtm: Mtm, title: &str, body: &str, ok_title: &str, destructive: bool) -> bool {
    let a = NSAlert::new(mtm);
    a.setAlertStyle(if destructive {
        NSAlertStyle::Critical
    } else {
        NSAlertStyle::Informational
    });
    a.setMessageText(&ns(title));
    a.setInformativeText(&ns(body));
    let ok = a.addButtonWithTitle(&ns(ok_title));
    if destructive {
        ok.setHasDestructiveAction(true);
    }
    a.addButtonWithTitle(&ns("Cancel"));
    a.runModal() == NSModalResponseOK
}

pub fn prompt_text(
    mtm: Mtm,
    target: &UiTarget,
    title: &str,
    label_text: &str,
    initial: &str,
    ok_title: &str,
) -> Option<String> {
    let a = NSAlert::new(mtm);
    a.setAlertStyle(NSAlertStyle::Informational);
    a.setMessageText(&ns(title));
    a.addButtonWithTitle(&ns(ok_title));
    a.addButtonWithTitle(&ns("Cancel"));
    let stack = vbox(mtm);
    stack.set_edge_padding(0.0, 4.0);
    stack.add_flex(
        &label(
            mtm,
            label_text,
            12.0,
            &NSColor::secondaryLabelColor(),
            unsafe { NSFontWeightRegular },
        ),
        Some(18.0),
    );
    let f = text_field(mtm, initial, "", 300.0, 0, target);
    stack.add_flex(&f, Some(24.0));
    stack.setFrameSize(NSSize {
        width: 320.0,
        height: 46.0,
    });
    stack.relayout_now();
    a.setAccessoryView(Some(&stack));
    let ret = a.runModal();
    let v = f.stringValue().to_string();
    if ret == NSModalResponseOK {
        Some(v)
    } else {
        None
    }
}

pub fn copy_string_to_pasteboard(s: &str) {
    let pb = objc2_app_kit::NSPasteboard::generalPasteboard();
    pb.clearContents();
    unsafe { pb.setString_forType(&ns(s), objc2_app_kit::NSPasteboardTypeString) };
}

pub fn read_clipboard_string() -> Option<String> {
    let pb = objc2_app_kit::NSPasteboard::generalPasteboard();
    unsafe { pb.stringForType(objc2_app_kit::NSPasteboardTypeString) }.map(|s| s.to_string())
}

pub fn make_view_controller(mtm: Mtm, view: &NSView) -> Retained<NSViewController> {
    let vc = NSViewController::new(mtm);
    vc.setView(view);
    vc
}

pub fn backing_buffered() -> NSBackingStoreType {
    objc2_app_kit::NSBackingStoreType::Buffered
}

pub fn make_window(mtm: Mtm, width: f64, height: f64) -> Retained<NSWindow> {
    let w = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            mtm.alloc::<NSWindow>(),
            rect(0.0, 0.0, width, height),
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable,
            backing_buffered(),
            false,
        )
    };
    unsafe { w.setReleasedWhenClosed(false) };
    w
}

pub fn make_sheet_window(mtm: Mtm, title: &str, width: f64, height: f64) -> Retained<NSWindow> {
    let w = make_window(mtm, width, height);
    w.setTitle(&ns(title));
    w.setToolbarStyle(objc2_app_kit::NSWindowToolbarStyle::Automatic);
    w
}

#[derive(Default)]
pub struct BuiltRefs {
    pub labels: std::collections::BTreeMap<String, Retained<NSTextField>>,
    pub progress: std::collections::BTreeMap<String, Retained<NSProgressIndicator>>,
    pub tables: std::collections::BTreeMap<isize, Retained<MenuTableView>>,
    pub text_views: std::collections::BTreeMap<String, Retained<NSTextView>>,
    pub text_roles: std::collections::BTreeMap<usize, String>,
    pub canvases: Vec<Retained<CanvasView>>,
    pub buttons: std::collections::BTreeMap<String, Retained<NSButton>>,
}

impl BuiltRefs {
    pub fn add_button(&mut self, key: &str, b: &Retained<NSButton>) {
        self.buttons.insert(key.to_string(), b.clone());
    }
    pub fn add_label(&mut self, key: &str, label: &Retained<NSTextField>) {
        self.labels.insert(key.to_string(), label.clone());
    }
    pub fn add_progress(&mut self, key: &str, bar: &Retained<NSProgressIndicator>) {
        self.progress.insert(key.to_string(), bar.clone());
    }
    pub fn add_table(&mut self, tag: isize, table: &Retained<MenuTableView>) {
        self.tables.insert(tag, table.clone());
    }
    pub fn add_text_view(&mut self, role: &str, tv: &Retained<NSTextView>) {
        self.text_views.insert(role.to_string(), tv.clone());
        self.text_roles
            .insert(Retained::as_ptr(tv) as usize, role.to_string());
    }
}

pub fn as_any<T>(r: &T) -> &AnyObject {
    unsafe { &*(r as *const T as *const AnyObject) }
}

pub fn autorelease_to_view<T: objc2::Message>(obj: Retained<T>) -> Retained<NSView> {
    unsafe { Retained::cast_unchecked(obj) }
}

use objc2_app_kit::{
    NSBezierPath, NSFontAttributeName, NSForegroundColorAttributeName, NSStringDrawing,
};

pub fn draw_str(text: &str, x: f64, y: f64, font: &NSFont, color: &NSColor) {
    let attrs = NSDictionary::<NSAttributedStringKey, AnyObject>::from_slices(
        &unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] },
        &[as_any(font), as_any(color)],
    );
    let s = ns(text);
    unsafe { s.drawAtPoint_withAttributes(NSPoint { x, y }, Some(&attrs)) };
}

pub fn measure_str(text: &str, font: &NSFont) -> NSSize {
    let attrs = NSDictionary::<NSAttributedStringKey, AnyObject>::from_slices(
        &unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] },
        &[as_any(font), as_any(&*NSColor::labelColor())],
    );
    let s = ns(text);
    unsafe { s.sizeWithAttributes(Some(&attrs)) }
}

pub fn draw_str_right(text: &str, right_x: f64, y: f64, font: &NSFont, color: &NSColor) {
    let sz = measure_str(text, font);
    draw_str(text, right_x - sz.width, y, font, color);
}

pub fn draw_str_center(text: &str, center_x: f64, y: f64, font: &NSFont, color: &NSColor) {
    let sz = measure_str(text, font);
    draw_str(text, center_x - sz.width / 2.0, y, font, color);
}

pub fn fill_round(rect: NSRect, radius: f64, color: &NSColor) {
    color.setFill();
    let p = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius);
    p.fill();
}

pub fn stroke_round(rect: NSRect, radius: f64, color: &NSColor, width: f64) {
    color.setStroke();
    let p = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius);
    p.setLineWidth(width);
    p.stroke();
}

pub fn draw_hline(y: f64, x0: f64, x1: f64, color: &NSColor) {
    color.setStroke();
    let p = NSBezierPath::bezierPath();
    p.setLineWidth(1.0);
    p.moveToPoint(NSPoint { x: x0, y });
    p.lineToPoint(NSPoint { x: x1, y });
    p.stroke();
}

pub fn alpha_color(c: &NSColor, alpha: f64) -> Retained<NSColor> {
    c.colorWithAlphaComponent(alpha)
}

pub fn ns_view_of<T: objc2::Message>(v: Retained<T>) -> Retained<NSView> {
    unsafe { Retained::cast_unchecked(v) }
}

pub fn retain_view(v: &NSView) -> Retained<NSView> {
    unsafe { Retained::retain(v as *const NSView as *mut NSView).unwrap() }
}
