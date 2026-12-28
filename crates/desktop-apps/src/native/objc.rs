#![allow(non_snake_case)]
use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::runtime::{AnyObject, Sel};
use objc2::{define_class, msg_send, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSControlTextEditingDelegate, NSEvent, NSImage, NSMenu,
    NSMenuItem, NSOutlineView, NSOutlineViewDataSource, NSOutlineViewDelegate, NSTableColumn,
    NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSToolbar, NSToolbarDelegate,
    NSToolbarItem, NSToolbarItemIdentifier, NSView, NSWindow, NSWindowDelegate,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSNotification, NSObject, NSSize, NSSortDescriptor, NSTimer,
};

use super::shell;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct UiTarget;

    unsafe impl NSObjectProtocol for UiTarget {}
    unsafe impl NSControlTextEditingDelegate for UiTarget {}

    unsafe impl NSTableViewDataSource for UiTarget {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn numberOfRowsInTableView(&self, table_view: &NSTableView) -> isize {
            super::table_row_count(table_view.tag())
        }

        #[unsafe(method(tableView:sortDescriptorsDidChange:))]
        fn tableView_sortDescriptorsDidChange(
            &self,
            table_view: &NSTableView,
            _old_descriptors: &NSArray<NSSortDescriptor>,
        ) {
            super::on_table_sort(table_view);
        }
    }

    unsafe impl NSTableViewDelegate for UiTarget {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn tableView_viewForTableColumn_row(
            &self,
            table_view: &NSTableView,
            table_column: Option<&NSTableColumn>,
            row: isize,
        ) -> Option<Retained<NSView>> {
            super::build_table_cell(table_view, table_column, row)
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn tableViewSelectionDidChange(&self, notification: &NSNotification) {
            super::on_table_selection_changed(notification);
        }
    }

    unsafe impl NSOutlineViewDataSource for UiTarget {
        #[unsafe(method(outlineView:numberOfChildrenOfItem:))]
        unsafe fn outlineView_numberOfChildrenOfItem(
            &self,
            _outline_view: &NSOutlineView,
            item: Option<&AnyObject>,
        ) -> isize {
            super::sidebar_num_children(item)
        }

        #[unsafe(method_id(outlineView:child:ofItem:))]
        unsafe fn outlineView_child_ofItem(
            &self,
            _outline_view: &NSOutlineView,
            index: isize,
            item: Option<&AnyObject>,
        ) -> Retained<AnyObject> {
            super::sidebar_child(item, index)
        }

        #[unsafe(method(outlineView:isItemExpandable:))]
        unsafe fn outlineView_isItemExpandable(
            &self,
            _outline_view: &NSOutlineView,
            item: &AnyObject,
        ) -> bool {
            super::sidebar_is_expandable(item)
        }
    }

    unsafe impl NSOutlineViewDelegate for UiTarget {
        #[unsafe(method_id(outlineView:viewForTableColumn:item:))]
        unsafe fn outlineView_viewForTableColumn_item(
            &self,
            outline_view: &NSOutlineView,
            _table_column: Option<&NSTableColumn>,
            item: &AnyObject,
        ) -> Option<Retained<NSView>> {
            super::build_sidebar_cell(outline_view, item)
        }

        #[unsafe(method(outlineView:isGroupItem:))]
        unsafe fn outlineView_isGroupItem(
            &self,
            _outline_view: &NSOutlineView,
            item: &AnyObject,
        ) -> bool {
            super::sidebar_is_expandable(item)
        }

        #[unsafe(method(outlineView:shouldSelectItem:))]
        fn outlineView_shouldSelectItem(
            &self,
            _outline_view: &NSOutlineView,
            item: &AnyObject,
        ) -> bool {
            !super::sidebar_is_expandable(item)
        }

        #[unsafe(method(outlineViewSelectionDidChange:))]
        fn outlineViewSelectionDidChange(&self, notification: &NSNotification) {
            super::on_sidebar_selection(notification);
        }
    }

    unsafe impl NSToolbarDelegate for UiTarget {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn toolbar_itemForItemIdentifier_willBeInsertedIntoToolbar(
            &self,
            _toolbar: &NSToolbar,
            item_identifier: &NSToolbarItemIdentifier,
            _flag: bool,
        ) -> Option<Retained<NSToolbarItem>> {
            shell::make_toolbar_item(self, item_identifier)
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn toolbarDefaultItemIdentifiers(
            &self,
            _toolbar: &NSToolbar,
        ) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            shell::toolbar_identifiers()
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn toolbarAllowedItemIdentifiers(
            &self,
            _toolbar: &NSToolbar,
        ) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            shell::toolbar_identifiers()
        }
    }

    unsafe impl NSWindowDelegate for UiTarget {
        #[unsafe(method(windowShouldClose:))]
        fn windowShouldClose(&self, sender: &NSWindow) -> bool {
            super::on_window_should_close(sender)
        }
    }

    unsafe impl NSApplicationDelegate for UiTarget {
        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn applicationShouldTerminateAfterLastWindowClosed(&self, _sender: &NSApplication) -> bool {
            true
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn applicationShouldHandleReopen(&self, _sender: &NSApplication, _has_visible_windows: bool) -> bool {
            super::on_reopen();
            true
        }
    }

    impl UiTarget {
        #[unsafe(method(samAction:))]
        fn sam_action(&self, sender: Option<&AnyObject>) {
            super::on_action(sender);
        }

        #[unsafe(method(doubleAction:))]
        fn double_action(&self, sender: Option<&AnyObject>) {
            super::on_double_click(sender);
        }

        #[unsafe(method(menuCommand:))]
        fn menu_command(&self, sender: Option<&AnyObject>) {
            super::on_menu_item_action(sender);
        }

        #[unsafe(method(timerTick:))]
        fn timer_tick(&self, _timer: &NSTimer) {
            super::on_timer_tick();
        }

        #[unsafe(method(textChanged:))]
        fn text_changed(&self, notification: &NSNotification) {
            super::on_text_changed(notification);
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            super::validate_menu_item(item)
        }

        #[unsafe(method(validateToolbarItem:))]
        fn validate_toolbar_item(&self, item: &NSToolbarItem) -> bool {
            super::validate_toolbar_item(item)
        }

        #[unsafe(method(validateUserInterfaceItem:))]
        fn validate_user_interface_item(&self, item: &AnyObject) -> bool {
            let _ = item;
            true
        }

        #[unsafe(method(toggleSidebarCustom:))]
        fn toggle_sidebar_custom(&self, _sender: Option<&AnyObject>) {
            shell::toggle_sidebar();
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _notification: &NSNotification) {}
    }
);

impl UiTarget {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

#[derive(Default)]
pub struct StackSpec {
    pub items: RefCell<Vec<(Retained<NSView>, Option<f64>)>>,
    pub gap: std::cell::Cell<f64>,
    pub pad: std::cell::Cell<f64>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = StackSpec]
    pub struct VBoxView;

    impl VBoxView {
        #[unsafe(method(setFrame:))]
        fn set_frame(&self, f: objc2_foundation::NSRect) {
            let _: () = unsafe { msg_send![super(self), setFrame: f] };
            self.relayout_now();
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.relayout_now();
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            let _: () = unsafe { msg_send![super(self), layout] };
            self.relayout_now();
        }

        #[unsafe(method(resizeSubviewsWithOldSize:))]
        fn resize_subviews(&self, old_size: NSSize) {
            let _: () = unsafe { msg_send![super(self), resizeSubviewsWithOldSize: old_size] };
            self.relayout_now();
        }
    }
);

impl VBoxView {
    pub fn new_view(mtm: MainThreadMarker, pad: f64, gap: f64) -> Retained<Self> {
        let spec = StackSpec {
            items: RefCell::new(Vec::new()),
            gap: std::cell::Cell::new(gap),
            pad: std::cell::Cell::new(pad),
        };
        let this = mtm.alloc::<Self>().set_ivars(spec);
        let this: Retained<Self> = unsafe {
            msg_send![super(this), initWithFrame: objc2_foundation::NSRect { origin: objc2_foundation::NSPoint { x: 0.0, y: 0.0 }, size: NSSize { width: 100.0, height: 100.0 } }]
        };
        this
    }

    pub fn set_edge_padding(&self, pad: f64, gap: f64) {
        self.ivars().pad.set(pad);
        self.ivars().gap.set(gap);
        self.relayout_now();
    }

    pub fn add_flex(&self, view: &NSView, h: Option<f64>) {
        self.addSubview(view);
        self.ivars()
            .items
            .borrow_mut()
            .push((super::kit::retain_view(view), h));
        self.relayout_now();
    }

    pub fn relayout_now(&self) {
        let b = self.bounds();
        let pad = self.ivars().pad.get();
        let gap = self.ivars().gap.get();
        let items = self.ivars().items.borrow();
        let n = items.len();
        if n == 0 {
            return;
        }
        let mut fixed_sum = 0.0;
        let mut flex_count = 0usize;
        for (_, h) in items.iter() {
            match h {
                Some(v) => fixed_sum += *v,
                None => flex_count += 1,
            }
        }
        let gaps = gap * (n.saturating_sub(1)) as f64;
        let avail = (b.size.height - 2.0 * pad - gaps - fixed_sum).max(0.0);
        let flex_h = if flex_count > 0 {
            avail / flex_count as f64
        } else {
            0.0
        };
        let width = (b.size.width - 2.0 * pad).max(0.0);
        let mut y_top = b.size.height - pad;
        for (view, h) in items.iter() {
            let rh = h.unwrap_or(flex_h);
            view.setFrame(super::kit::rect(pad, y_top - rh, width, rh));
            y_top -= rh + gap;
        }
    }
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = StackSpec]
    pub struct HBoxView;

    impl HBoxView {
        #[unsafe(method(setFrame:))]
        fn set_frame(&self, f: objc2_foundation::NSRect) {
            let _: () = unsafe { msg_send![super(self), setFrame: f] };
            self.relayout_now();
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.relayout_now();
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            let _: () = unsafe { msg_send![super(self), layout] };
            self.relayout_now();
        }

        #[unsafe(method(resizeSubviewsWithOldSize:))]
        fn resize_subviews(&self, old_size: NSSize) {
            let _: () = unsafe { msg_send![super(self), resizeSubviewsWithOldSize: old_size] };
            self.relayout_now();
        }
    }
);

impl HBoxView {
    pub fn set_edge_padding(&self, pad: f64, gap: f64) {
        self.ivars().pad.set(pad);
        self.ivars().gap.set(gap);
        self.relayout_now();
    }

    pub fn new_view(mtm: MainThreadMarker, pad: f64, gap: f64) -> Retained<Self> {
        let spec = StackSpec {
            items: RefCell::new(Vec::new()),
            gap: std::cell::Cell::new(gap),
            pad: std::cell::Cell::new(pad),
        };
        let this = mtm.alloc::<Self>().set_ivars(spec);
        let this: Retained<Self> = unsafe {
            msg_send![super(this), initWithFrame: super::kit::rect(0.0, 0.0, 100.0, 100.0)]
        };
        this
    }

    pub fn add_flex(&self, view: &NSView, w: Option<f64>) {
        self.addSubview(view);
        self.ivars()
            .items
            .borrow_mut()
            .push((super::kit::retain_view(view), w));
        self.relayout_now();
    }

    pub fn relayout_now(&self) {
        let b = self.bounds();
        let pad = self.ivars().pad.get();
        let gap = self.ivars().gap.get();
        let items = self.ivars().items.borrow();
        let n = items.len();
        if n == 0 {
            return;
        }
        let mut fixed_sum = 0.0;
        let mut flex_count = 0usize;
        for (_, w) in items.iter() {
            match w {
                Some(v) => fixed_sum += *v,
                None => flex_count += 1,
            }
        }
        let gaps = gap * (n.saturating_sub(1)) as f64;
        let avail = (b.size.width - 2.0 * pad - gaps - fixed_sum).max(0.0);
        let flex_w = if flex_count > 0 {
            avail / flex_count as f64
        } else {
            0.0
        };
        let mut x = pad;
        for (view, w) in items.iter() {
            let rw = w.unwrap_or(flex_w);
            let ch = view.frame().size.height;
            let _rh = if ch > 0.0 {
                ch.min((b.size.height - 2.0 * pad).max(ch.min(b.size.height)))
                    .min(b.size.height)
            } else {
                b.size.height - 2.0 * pad
            };
            let rh = if ch >= b.size.height - 2.0 * pad - 0.5 {
                (b.size.height - 2.0 * pad).max(0.0)
            } else {
                ch.min(b.size.height)
            };
            let y = ((b.size.height - rh) / 2.0).max(0.0);
            view.setFrame(super::kit::rect(x, y, rw, rh));
            x += rw + gap;
        }
    }
}

pub struct CanvasSpec {
    pub mode: std::cell::Cell<usize>,
    pub hits: RefCell<Vec<(objc2_foundation::NSRect, chrono::NaiveDate)>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = CanvasSpec]
    pub struct CanvasView;

    impl CanvasView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty_rect: objc2_foundation::NSRect) {
            let _: () = unsafe { msg_send![super(self), drawRect: dirty_rect] };
            super::on_draw_canvas(self, self.ivars().mode.get());
        }

        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let loc = event.locationInWindow();
            let pt = self.convertPoint_fromView(loc, None);
            super::on_canvas_click(self, pt);
        }
    }
);

impl CanvasView {
    pub fn new_canvas(mtm: MainThreadMarker, mode: usize) -> Retained<Self> {
        let spec = CanvasSpec {
            mode: std::cell::Cell::new(mode),
            hits: RefCell::new(Vec::new()),
        };
        let this = mtm.alloc::<Self>().set_ivars(spec);
        unsafe { msg_send![super(this), initWithFrame: super::kit::rect(0.0, 0.0, 600.0, 400.0)] }
    }

    pub fn set_mode(&self, mode: usize) {
        self.ivars().mode.set(mode);
        self.setNeedsDisplay(true);
    }

    pub fn set_hits(&self, hits: Vec<(objc2_foundation::NSRect, chrono::NaiveDate)>) {
        *self.ivars().hits.borrow_mut() = hits;
    }

    pub fn hit_test(&self, pt: objc2_foundation::NSPoint) -> Option<chrono::NaiveDate> {
        self.ivars()
            .hits
            .borrow()
            .iter()
            .find(|(r, _)| {
                pt.x >= r.origin.x
                    && pt.x <= r.origin.x + r.size.width
                    && pt.y >= r.origin.y
                    && pt.y <= r.origin.y + r.size.height
            })
            .map(|(_, d)| *d)
    }
}

define_class!(
    #[unsafe(super(NSTableView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct MenuTableView;

    impl MenuTableView {
        #[unsafe(method_id(menuForEvent:))]
        fn menu_for_event(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
            if let Some(m) = super::on_table_context_menu(self, event) {
                Some(m)
            } else {
                unsafe { msg_send![super(self), menuForEvent: event] }
            }
        }
    }
);

impl MenuTableView {
    pub fn new_table(mtm: MainThreadMarker, frame: objc2_foundation::NSRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

pub fn target_as_any(target: &UiTarget) -> &AnyObject {
    let p: *const UiTarget = target;
    unsafe { &*(p as *const AnyObject) }
}

pub fn make_menu(mtm: MainThreadMarker, title: &str) -> Retained<NSMenu> {
    NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &super::kit::ns(title))
}

pub fn make_menu_item(
    mtm: MainThreadMarker,
    title: &str,
    action: Option<Sel>,
    key: &str,
    target: Option<&UiTarget>,
) -> Retained<NSMenuItem> {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc::<NSMenuItem>(),
            &super::kit::ns(title),
            action,
            &super::kit::ns(key),
        )
    };
    if let Some(t) = target {
        unsafe { item.setTarget(Some(target_as_any(t))) };
    }
    item
}

#[allow(dead_code)]
pub fn unused_img(img: &NSImage) -> bool {
    img.isTemplate()
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct PanelBox;

    impl PanelBox {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: objc2_foundation::NSRect) {
            let b = self.bounds();
            objc2_app_kit::NSColor::controlBackgroundColor().setFill();
            let fill_p = objc2_app_kit::NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(b, 8.0, 8.0);
            fill_p.fill();
            objc2_app_kit::NSColor::separatorColor().setStroke();
            fill_p.setLineWidth(1.0);
            fill_p.stroke();
        }

        #[unsafe(method(setFrame:))]
        fn set_frame(&self, f: objc2_foundation::NSRect) {
            let _: () = unsafe { msg_send![super(self), setFrame: f] };
            self.relayout_panel();
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.relayout_panel();
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            let _: () = unsafe { msg_send![super(self), layout] };
            self.relayout_panel();
        }
    }
);

impl PanelBox {
    pub fn new_panel(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        unsafe { msg_send![super(this), initWithFrame: super::kit::rect(0.0, 0.0, 400.0, 100.0)] }
    }

    pub fn relayout_panel(&self) {
        let b = self.bounds();
        for i in 0..self.subviews().count() {
            let sv = self.subviews().objectAtIndex(i);
            sv.setFrame(super::kit::rect(
                14.0,
                12.0,
                (b.size.width - 28.0).max(0.0),
                (b.size.height - 24.0).max(0.0),
            ));
        }
    }
}
