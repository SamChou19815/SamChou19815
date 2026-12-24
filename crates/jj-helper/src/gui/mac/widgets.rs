use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBezelStyle, NSBorderType, NSButton, NSColor, NSFont,
    NSFontAttributeName, NSForegroundColorAttributeName, NSLineBreakMode, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName, NSScrollView, NSStringDrawing, NSTextAlignment, NSTextField,
    NSTextView, NSView,
};
use objc2_foundation::{
    NSAttributedStringKey, NSDictionary, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};

pub fn pt(x: f64, y: f64) -> NSPoint {
    NSPoint::new(x, y)
}

pub fn sz(w: f64, h: f64) -> NSSize {
    NSSize::new(w, h)
}

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(pt(x, y), sz(w, h))
}

pub fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

pub fn as_any<T: objc2::Message>(obj: &T) -> &AnyObject {
    unsafe { &*(obj as *const T as *const AnyObject) }
}

pub fn system_font(size: f64, weight: f64) -> Retained<NSFont> {
    NSFont::systemFontOfSize_weight(size, weight)
}

pub fn mono_font(size: f64, weight: f64) -> Retained<NSFont> {
    NSFont::monospacedSystemFontOfSize_weight(size, weight)
}

pub fn make_label(
    text: &str,
    font: Retained<NSFont>,
    color: Retained<NSColor>,
    wrap: bool,
) -> Retained<NSTextField> {
    let mtm = MainThreadMarker::new().expect("main thread");
    let label = NSTextField::labelWithString(&ns(text), mtm);
    label.setFont(Some(&font));
    label.setTextColor(Some(&color));
    label.setEditable(false);
    label.setSelectable(!wrap);
    label.setDrawsBackground(false);
    label.setBezeled(false);
    if let Some(cell) = label.cell() {
        cell.setWraps(wrap);
        cell.setLineBreakMode(if wrap {
            NSLineBreakMode::ByWordWrapping
        } else {
            NSLineBreakMode::ByTruncatingTail
        });
    }
    if wrap {
        label.setMaximumNumberOfLines(0);
    }
    label
}

pub fn make_field(
    initial: &str,
    placeholder: &str,
    editable: bool,
    font: Retained<NSFont>,
) -> Retained<NSTextField> {
    let mtm = MainThreadMarker::new().expect("main thread");
    let field =
        unsafe { NSTextField::initWithFrame(NSTextField::alloc(mtm), rect(0.0, 0.0, 300.0, 24.0)) };
    field.setBezeled(true);
    field.setDrawsBackground(true);
    field.setEditable(editable);
    field.setSelectable(true);
    field.setFont(Some(&font));
    field.setStringValue(&ns(initial));
    if !placeholder.is_empty() {
        field.setPlaceholderString(Some(&ns(placeholder)));
    }
    field
}

pub fn make_button(
    title: &str,
    target: &AnyObject,
    action: Sel,
    tag: isize,
    mtm: MainThreadMarker,
) -> Retained<NSButton> {
    let b = unsafe {
        NSButton::buttonWithTitle_target_action(&ns(title), Some(target), Some(action), mtm)
    };
    b.setBezelStyle(NSBezelStyle::Rounded);
    b.setTag(tag);
    b.setFont(Some(&system_font(12.0, 0.0)));
    b
}

pub fn make_checkbox(
    title: &str,
    target: &AnyObject,
    tag: isize,
    mtm: MainThreadMarker,
) -> Retained<NSButton> {
    let b = unsafe {
        NSButton::checkboxWithTitle_target_action(
            &ns(title),
            Some(target),
            Some(sel!(onCommand:)),
            mtm,
        )
    };
    b.setTag(tag);
    b.setFont(Some(&system_font(12.0, 0.0)));
    b
}

pub fn make_text_view(
    text: &str,
    mono: bool,
    font_size: f64,
    editable: bool,
) -> (Retained<NSScrollView>, Retained<NSTextView>) {
    let mtm = MainThreadMarker::new().expect("main thread");
    let tv =
        unsafe { NSTextView::initWithFrame(NSTextView::alloc(mtm), rect(0.0, 0.0, 700.0, 400.0)) };
    tv.setEditable(editable);
    tv.setSelectable(true);
    tv.setRichText(!mono || editable);
    let font = if mono {
        mono_font(font_size, 0.0)
    } else {
        system_font(font_size, 0.0)
    };
    tv.setFont(Some(&font));
    tv.setTextContainerInset(sz(10.0, 8.0));
    tv.setUsesFindBar(true);
    tv.setIncrementalSearchingEnabled(true);
    tv.setString(&ns(text));

    let scroll = unsafe {
        NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(0.0, 0.0, 700.0, 300.0))
    };
    scroll.setDocumentView(Some(&tv));
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(mono && !editable);
    scroll.setAutohidesScrollers(true);
    scroll.setBorderType(NSBorderType::BezelBorder);
    scroll.setDrawsBackground(true);
    scroll.setBackgroundColor(&NSColor::textBackgroundColor());
    if mono && !editable {
        if let Some(container) = unsafe { tv.textContainer() } {
            container.setWidthTracksTextView(false);
            container.setContainerSize(sz(20000.0, 2_000_000.0));
        }
        tv.setHorizontallyResizable(true);
    }
    (scroll, tv)
}

#[derive(Default)]
pub struct ColumnIvars {
    pub items: RefCell<Vec<(Retained<NSView>, f64)>>,
    pub laying: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ColumnIvars]
    #[name = "JJHColumnView"]
    pub struct ColumnView;

    unsafe impl NSObjectProtocol for ColumnView {}

    impl ColumnView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool { true }

        #[unsafe(method(layout))]
        fn layout_override(&self) {
            self.relayout();
        }
    }
);

impl ColumnView {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let alloc = Self::alloc(mtm).set_ivars(ColumnIvars::default());
        unsafe { msg_send![super(alloc), initWithFrame: rect(0.0, 0.0, 320.0, 200.0)] }
    }

    pub fn add<T: objc2::ClassType>(&self, view: &Retained<T>, height: f64) {
        let erased = upcast_retain(view);
        self.addSubview(&erased);
        self.ivars().items.borrow_mut().push((erased, height));
    }

    pub fn clear(&self) {
        self.ivars().items.borrow_mut().clear();
        for sub in self.subviews().iter() {
            sub.removeFromSuperview();
        }
    }

    pub fn relayout(&self) {
        if self.ivars().laying.replace(true) {
            return;
        }
        let items = self.ivars().items.borrow();
        let parent = unsafe { self.superview() };
        let w = parent
            .map(|s| s.bounds().size.width)
            .unwrap_or_else(|| self.bounds().size.width)
            .max(260.0);
        let pad = 14.0;
        let gap = 7.0;
        let inner = (w - pad * 2.0).max(40.0);
        let mut y = 12.0;
        for (view, h) in items.iter() {
            view.setFrame(rect(pad, y, inner, *h));
            view.setAutoresizingMask(NSAutoresizingMaskOptions::empty());
            view.layout();
            y += *h + gap;
        }
        let total = y + 14.0;
        drop(items);
        if (self.frame().size.height - total).abs() > 0.5 {
            self.setFrameSize(sz(w, total));
        }
        self.ivars().laying.set(false);
    }
}

#[derive(Default)]
pub struct RowIvars {
    pub items: RefCell<Vec<(Retained<NSView>, f64)>>,
    pub laying: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RowIvars]
    #[name = "JJHRowView"]
    pub struct RowView;

    unsafe impl NSObjectProtocol for RowView {}

    impl RowView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool { true }

        #[unsafe(method(layout))]
        fn layout_override(&self) {
            self.relayout();
        }
    }
);

impl RowView {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let alloc = Self::alloc(mtm).set_ivars(RowIvars::default());
        unsafe { msg_send![super(alloc), initWithFrame: rect(0.0, 0.0, 320.0, 32.0)] }
    }

    pub fn add<T: objc2::ClassType>(&self, view: &Retained<T>, weight: f64) {
        let erased = upcast_retain(view);
        self.addSubview(&erased);
        self.ivars().items.borrow_mut().push((erased, weight));
    }

    pub fn relayout(&self) {
        if self.ivars().laying.replace(true) {
            return;
        }
        let items = self.ivars().items.borrow();
        let n = items.len() as f64;
        if n > 0.0 {
            let gap = 8.0;
            let inner = (self.bounds().size.width - gap * (n - 1.0)).max(10.0);
            let total_weight: f64 = items.iter().map(|(_, w)| w).sum::<f64>().max(0.001);
            let mut x = 0.0;
            for (view, weight) in items.iter() {
                let w = (inner * (*weight / total_weight)).max(1.0);
                view.setFrame(rect(x, 0.0, w, self.bounds().size.height));
                view.layout();
                x += w + gap;
            }
        }
        self.ivars().laying.set(false);
    }
}

pub fn measure_text(text: &str, font: &NSFont, align: NSTextAlignment) -> f64 {
    let style = NSMutableParagraphStyle::new();
    style.setAlignment(align);
    style.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let color = NSColor::labelColor();
    let dict = unsafe {
        NSDictionary::<NSAttributedStringKey, AnyObject>::from_slices(
            &[
                NSFontAttributeName,
                NSForegroundColorAttributeName,
                NSParagraphStyleAttributeName,
            ],
            &[as_any(font), as_any(&*color), as_any(&*style)],
        )
    };
    let s = ns(text);
    unsafe { s.sizeWithAttributes(Some(&dict)).width }
}

pub fn draw_text(text: &str, r: NSRect, font: &NSFont, color: &NSColor, align: NSTextAlignment) {
    let style = NSMutableParagraphStyle::new();
    style.setAlignment(align);
    style.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let dict = unsafe {
        NSDictionary::<NSAttributedStringKey, AnyObject>::from_slices(
            &[
                NSFontAttributeName,
                NSForegroundColorAttributeName,
                NSParagraphStyleAttributeName,
            ],
            &[as_any(font), as_any(color), as_any(&*style)],
        )
    };
    let s = ns(text);
    unsafe { s.drawInRect_withAttributes(r, Some(&dict)) };
}

pub fn upcast_retain<T: objc2::ClassType>(view: &Retained<T>) -> Retained<NSView> {
    unsafe {
        Retained::from_raw(Retained::into_raw(view.clone()).cast::<NSView>())
            .expect("non-null NSView")
    }
}
