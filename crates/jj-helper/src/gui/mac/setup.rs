use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{mpsc, Arc};
use std::time::Instant;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSAutoresizingMaskOptions, NSBackingStoreType, NSBorderType, NSBox, NSBoxType,
    NSColor, NSControlSize, NSEventModifierFlags, NSImage, NSMenu, NSMenuItem, NSPopUpButton,
    NSProgressIndicator, NSProgressIndicatorStyle, NSScrollView, NSSearchField, NSSegmentStyle,
    NSSegmentSwitchTracking, NSSegmentedControl, NSSplitView, NSSplitViewDividerStyle,
    NSTableColumn, NSTableView, NSTableViewSelectionHighlightStyle, NSTableViewStyle,
    NSTextAlignment, NSToolbar, NSToolbarDisplayMode, NSToolbarItem, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindow, NSWindowStyleMask, NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSRect, NSString, NSTimer};

use crate::github::GitHub;

use super::canvas::{CanvasData, GraphCanvasView};
use super::widgets::{
    make_button, make_label, make_text_view, mono_font, ns, rect, system_font, sz, ColumnView,
};
use super::{cmd, CoreState};

type InspectorParts = (
    Retained<NSView>,
    Retained<NSSegmentedControl>,
    Retained<ColumnView>,
    Retained<NSScrollView>,
    Retained<NSView>,
    Retained<NSPopUpButton>,
    Retained<super::NSTextView>,
);

impl super::Controller {
    pub fn init_core(
        &self,
        jj: super::super::Jj,
        cfg: super::super::Config,
        _mtm: MainThreadMarker,
    ) {
        let (gh, gh_error) = match GitHub::for_remote(&jj, &cfg.remote) {
            Ok(g) => (Some(Arc::new(g)), None),
            Err(e) => (None, Some(format!("{e:#}"))),
        };
        let trunk_branch = jj.trunk_branch();
        let root_path = jj.workspace_root().ok();
        if let Some(p) = &root_path {
            let _ = std::env::set_current_dir(p);
        }
        let root = root_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let root_name = root_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        let revset = cfg.revset.clone();
        let initial_revset = cfg.revset.clone();
        let core = CoreState {
            jj,
            cfg,
            gh,
            gh_error,
            revset,
            initial_revset,
            trunk_branch,
            root,
            root_name,
            dag: crate::dag::Dag::default(),
            prs: HashMap::new(),
            selected_id: None,
            graph_loading: false,
            graph_gen: 0,
            pr_loading: false,
            pr_gen: 0,
            files: vec![],
            files_for: String::new(),
            files_req: 0,
            diff_req: 0,
            next_req: 1,
            current_diff_text: String::new(),
            current_diff_title: String::new(),
            diff_path: String::new(),
            open_window_diff_req: None,
            jobs: HashMap::new(),
            next_job: 1,
            last_fetch: Instant::now(),
            last_refresh: Instant::now(),
            activity: Vec::new(),
            status_msg: "Loading repository…".into(),
            status_bad: false,
            sidebar_rows: Vec::new(),
            selected_sidebar: "smartlog".into(),
            tx,
            rx,
            main_canvas: Rc::new(RefCell::new(CanvasData::default())),
            events: Rc::new(RefCell::new(Vec::new())),
            diff_window: None,
            preview: None,
            pending_split_node: None,
            log_window: None,
            shortcuts_window: None,
            timer: None,
            suppress_table_callbacks: false,
            selftest: std::env::var_os("JJ_HELPER_GUI_SELFTEST_DIR").map(|d| {
                super::SelfTestState {
                    dir: std::path::PathBuf::from(d),
                    step: 0,
                    timer: Instant::now(),
                    ready_written: false,
                    stage_name: String::new(),
                    mutate: std::env::var_os("JJ_HELPER_GUI_SELFTEST_MUTATE").is_some(),
                    initial_count: 0,
                    substep: 0,
                }
            }),
            columns_initialized: false,
            initial_loaded: false,
            appearance: 0,
            sidebar_collapsed: false,
            inspector_collapsed: false,
            submit_preview_req: 0,
            toolbar_tags: Vec::new(),
            aux1: String::new(),
            aux2: String::new(),
            window: None,
            split: None,
            sidebar_table: None,
            graph_view: None,
            graph_scroll: None,
            revset_label: None,
            count_label: None,
            status_label: None,
            right_status_label: None,
            spinner: None,
            search_field: None,
            inspector_container: None,
            details_scroll: None,
            diff_container: None,
            inspector_segment: None,
            details_col: None,
            diff_popup: None,
            diff_text: None,
            files_table: None,
            desc_field: None,
            desc_body: None,
            window_content: None,
        };
        *self.ivars().core.borrow_mut() = Some(core);
    }

    pub fn setup_ui(&self) {
        let mtm = self.mtm();
        self.build_menus(mtm);
        let target = self.any_target();

        let mask = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(0.0, 0.0, 1400.0, 860.0),
                mask,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&ns("JJ Helper"));
        window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        window.setContentMinSize(sz(1040.0, 640.0));
        window.setDelegate(Some(ProtocolObject::from_ref(self)));
        window.setAcceptsMouseMovedEvents(true);

        let toolbar = unsafe {
            NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &ns("JJHelperNativeToolbar"))
        };
        toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
        toolbar.setDelegate(Some(ProtocolObject::from_ref(self)));
        toolbar.setAllowsUserCustomization(false);
        window.setToolbar(Some(&toolbar));

        let content = window.contentView().expect("window has content view");
        let cw = content.bounds().size.width;
        let ch = content.bounds().size.height;

        let split =
            unsafe { NSSplitView::initWithFrame(NSSplitView::alloc(mtm), content.bounds()) };
        split.setVertical(true);
        split.setDividerStyle(NSSplitViewDividerStyle::Thin);
        split.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        content.addSubview(&split);

        // Sidebar: native source list in vibrancy material.
        let sidebar_bg = NSVisualEffectView::initWithFrame(
            NSVisualEffectView::alloc(mtm),
            rect(0.0, 0.0, 220.0, ch),
        );
        sidebar_bg.setMaterial(NSVisualEffectMaterial::Sidebar);
        sidebar_bg.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        sidebar_bg.setState(NSVisualEffectState::FollowsWindowActiveState);
        sidebar_bg.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);

        let sidebar_table = unsafe {
            NSTableView::initWithFrame(NSTableView::alloc(mtm), rect(0.0, 0.0, 218.0, ch - 28.0))
        };
        let sc1 = table_col("name", 150.0, mtm);
        let sc2 = table_col("meta", 48.0, mtm);
        sidebar_table.addTableColumn(&sc1);
        sidebar_table.addTableColumn(&sc2);
        sidebar_table.setHeaderView(None);
        sidebar_table.setRowHeight(26.0);
        sidebar_table.setStyle(NSTableViewStyle::SourceList);
        sidebar_table.setSelectionHighlightStyle(NSTableViewSelectionHighlightStyle::SourceList);
        sidebar_table.setAllowsMultipleSelection(false);
        sidebar_table.setAllowsColumnSelection(false);
        unsafe {
            sidebar_table.setDataSource(Some(ProtocolObject::from_ref(self)));
            sidebar_table.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        unsafe { sidebar_table.setTarget(Some(target)) };
        let sidebar_scroll = make_table_scroll(&sidebar_table, ch - 28.0, false);
        sidebar_scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        sidebar_bg.addSubview(&sidebar_scroll);
        let sidebar_footer = make_label(
            "",
            system_font(11.0, 0.0),
            NSColor::secondaryLabelColor(),
            false,
        );
        sidebar_footer.setFrame(rect(12.0, 5.0, 196.0, 17.0));
        sidebar_footer.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        sidebar_bg.addSubview(&sidebar_footer);
        split.addSubview(&sidebar_bg);

        // Center smartlog pane.
        let center = NSView::initWithFrame(NSView::alloc(mtm), rect(220.0, 0.0, cw - 560.0, ch));
        center.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        let top_bar = NSVisualEffectView::initWithFrame(
            NSVisualEffectView::alloc(mtm),
            rect(0.0, ch - 36.0, center.frame().size.width, 36.0),
        );
        top_bar.setMaterial(NSVisualEffectMaterial::HeaderView);
        top_bar.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
        top_bar.setState(NSVisualEffectState::FollowsWindowActiveState);
        top_bar.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        let revset_label = make_label(
            "Loading…",
            mono_font(11.5, 0.0),
            NSColor::secondaryLabelColor(),
            false,
        );
        revset_label.setFrame(rect(14.0, 9.0, center.frame().size.width - 140.0, 20.0));
        revset_label.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        top_bar.addSubview(&revset_label);
        let revset_btn = make_button("Revset…", target, sel!(onCommand:), cmd::CUSTOM_REVSET, mtm);
        revset_btn.setFrame(rect(center.frame().size.width - 110.0, 4.0, 100.0, 28.0));
        revset_btn.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        revset_btn.setControlSize(NSControlSize::Small);
        top_bar.addSubview(&revset_btn);
        center.addSubview(&top_bar);

        let main_canvas = self.with_core(|c| c.main_canvas.clone());
        let events = self.with_core(|c| c.events.clone());
        let graph_view = GraphCanvasView::new(main_canvas, events, 0, mtm);
        let graph_scroll = unsafe {
            NSScrollView::initWithFrame(
                NSScrollView::alloc(mtm),
                rect(0.0, 26.0, center.frame().size.width, ch - 62.0),
            )
        };
        graph_scroll.setDocumentView(Some(&graph_view));
        graph_scroll.setHasVerticalScroller(true);
        graph_scroll.setHasHorizontalScroller(true);
        graph_scroll.setAutohidesScrollers(true);
        graph_scroll.setDrawsBackground(true);
        graph_scroll.setBackgroundColor(&NSColor::textBackgroundColor());
        graph_scroll.setBorderType(NSBorderType::NoBorder);
        graph_scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        center.addSubview(&graph_scroll);

        let status_bar = NSView::initWithFrame(
            NSView::alloc(mtm),
            rect(0.0, 0.0, center.frame().size.width, 26.0),
        );
        status_bar.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        let status_sep = separator(mtm);
        status_sep.setFrame(rect(0.0, 25.0, center.frame().size.width, 1.0));
        status_sep.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        status_bar.addSubview(&status_sep);
        let spinner = unsafe {
            NSProgressIndicator::initWithFrame(
                NSProgressIndicator::alloc(mtm),
                rect(10.0, 5.0, 16.0, 16.0),
            )
        };
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setControlSize(NSControlSize::Small);
        unsafe { spinner.startAnimation(None) };
        status_bar.addSubview(&spinner);
        let status_label = make_label(
            "Loading repository…",
            system_font(11.5, 0.0),
            NSColor::secondaryLabelColor(),
            false,
        );
        status_label.setFrame(rect(32.0, 4.0, center.frame().size.width - 350.0, 18.0));
        status_label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        status_bar.addSubview(&status_label);
        let right_status_label = make_label(
            "",
            system_font(11.0, 0.0),
            NSColor::secondaryLabelColor(),
            false,
        );
        right_status_label.setAlignment(NSTextAlignment::Right);
        right_status_label.setFrame(rect(center.frame().size.width - 310.0, 4.0, 300.0, 18.0));
        right_status_label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        status_bar.addSubview(&right_status_label);
        center.addSubview(&status_bar);
        split.addSubview(&center);

        // Right inspector with Details / Changes segment.
        let (
            inspector_container,
            inspector_segment,
            details_col,
            details_scroll,
            diff_container,
            diff_popup,
            diff_text,
        ) = self.build_inspector_container(rect(cw - 340.0, 0.0, 340.0, ch), target, mtm);
        inspector_container.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        split.addSubview(&inspector_container);

        self.with_core(|c| {
            c.window = Some(window.clone());
            c.split = Some(split.clone());
            c.sidebar_table = Some(sidebar_table.clone());
            c.graph_view = Some(graph_view.clone());
            c.graph_scroll = Some(graph_scroll.clone());
            c.revset_label = Some(revset_label.clone());
            c.status_label = Some(status_label.clone());
            c.right_status_label = Some(right_status_label.clone());
            c.spinner = Some(spinner.clone());
            c.inspector_container = Some(inspector_container.clone());
            c.inspector_segment = Some(inspector_segment.clone());
            c.details_col = Some(details_col.clone());
            c.details_scroll = Some(details_scroll.clone());
            c.diff_container = Some(diff_container.clone());
            c.diff_popup = Some(diff_popup.clone());
            c.diff_text = Some(diff_text.clone());
            c.window_content = Some(content.clone());
        });

        // Store footer label in count_label slot to avoid another field.
        self.with_core(|c| c.count_label = Some(sidebar_footer.clone()));

        window.center();
        window.makeKeyAndOrderFront(None);
        NSApplication::sharedApplication(mtm).activate();

        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                0.08,
                target,
                sel!(tick:),
                None,
                true,
            )
        };
        self.with_core(|c| c.timer = Some(timer));
        self.start_load_graph("initial");
        self.load_prs();
    }

    pub fn build_inspector_container(
        &self,
        frame: objc2_foundation::NSRect,
        target: &AnyObject,
        mtm: MainThreadMarker,
    ) -> InspectorParts {
        let container = NSView::initWithFrame(NSView::alloc(mtm), frame);
        let w = frame.size.width;
        let h = frame.size.height;
        let segment = unsafe {
            NSSegmentedControl::initWithFrame(
                NSSegmentedControl::alloc(mtm),
                rect(12.0, h - 34.0, w - 24.0, 24.0),
            )
        };
        segment.setSegmentCount(2);
        segment.setLabel_forSegment(&ns("Details"), 0);
        segment.setLabel_forSegment(&ns("Changes"), 1);
        segment.setTrackingMode(NSSegmentSwitchTracking::SelectOne);
        segment.setSelectedSegment(0);
        segment.setSegmentStyle(NSSegmentStyle::Rounded);
        unsafe {
            segment.setTarget(Some(target));
            segment.setAction(Some(sel!(onCommand:)));
        }
        segment.setTag(cmd::INSPECTOR_SEGMENT);
        segment.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        container.addSubview(&segment);

        let details_col = ColumnView::new(mtm);
        details_col.setFrame(NSRect::new(
            objc2_foundation::NSPoint::new(0.0, 0.0),
            sz(w, 1200.0),
        ));
        let details_scroll = make_table_scroll_ns(&details_col, rect(0.0, 0.0, w, h - 42.0));
        details_scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        container.addSubview(&details_scroll);

        let diff_container = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, w, h - 42.0));
        diff_container.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        let dcw = diff_container.frame().size.width;
        let dch = diff_container.frame().size.height;
        let diff_bar = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, dch - 40.0, dcw, 40.0));
        diff_bar.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        let diff_popup = unsafe {
            NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                rect(10.0, 7.0, dcw - 130.0, 26.0),
                false,
            )
        };
        diff_popup.setBezelStyle(objc2_app_kit::NSBezelStyle::Rounded);
        diff_popup.addItemWithTitle(&ns("All files"));
        unsafe {
            diff_popup.setTarget(Some(target));
            diff_popup.setAction(Some(sel!(onCommand:)));
        }
        diff_popup.setTag(cmd::DIFF_PICK_FILE);
        diff_popup.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        diff_bar.addSubview(&diff_popup);
        let open_win_btn = make_button(
            "Open Window",
            target,
            sel!(onCommand:),
            cmd::OPEN_DIFF_WINDOW,
            mtm,
        );
        open_win_btn.setFrame(rect(dcw - 114.0, 5.0, 104.0, 28.0));
        open_win_btn.setControlSize(NSControlSize::Small);
        open_win_btn.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        diff_bar.addSubview(&open_win_btn);
        diff_container.addSubview(&diff_bar);

        let (diff_scroll, diff_text) = make_text_view("", true, 11.5, false);
        diff_scroll.setFrame(rect(0.0, 0.0, dcw, dch - 40.0));
        diff_scroll.setBorderType(NSBorderType::NoBorder);
        diff_scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        diff_container.addSubview(&diff_scroll);
        diff_container.setHidden(true);
        container.addSubview(&diff_container);

        (
            container,
            segment,
            details_col,
            details_scroll,
            diff_container,
            diff_popup,
            diff_text,
        )
    }

    pub fn toolbar_identifiers(&self) -> Retained<NSArray<NSString>> {
        let ids = [
            "sidebar",
            "fetch",
            "push",
            "undo",
            "redo",
            "NSToolbarFlexibleSpaceItemIdentifier",
            "submit",
            "search",
            "activity",
            "refresh",
            "inspector",
        ];
        let items: Vec<Retained<NSString>> = ids.iter().map(|s| ns(s)).collect();
        NSArray::from_retained_slice(&items)
    }

    pub fn make_toolbar_item(&self, id: &NSString) -> Option<Retained<NSToolbarItem>> {
        let mtm = self.mtm();
        let s = id.to_string();
        if s == "NSToolbarFlexibleSpaceItemIdentifier" {
            let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), id);
            return Some(item);
        }
        let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), id);
        item.setLabel(&ns(match s.as_str() {
            "sidebar" => "Sidebar",
            "fetch" => "Fetch",
            "push" => "Push",
            "undo" => "Undo",
            "redo" => "Redo",
            "submit" => "Submit",
            "search" => "Filter",
            "activity" => "Activity",
            "refresh" => "Refresh",
            "inspector" => "Inspector",
            _ => "Action",
        }));
        if s == "search" {
            let search = unsafe {
                NSSearchField::initWithFrame(NSSearchField::alloc(mtm), rect(0.0, 0.0, 220.0, 26.0))
            };
            search.setPlaceholderString(Some(&ns("Filter commits")));
            search.setContinuous(true);
            search.setSendsSearchStringImmediately(true);
            unsafe {
                search.setTarget(Some(self.any_target()));
                search.setAction(Some(sel!(onCommand:)));
            }
            search.setTag(cmd::SEARCH);
            item.setView(Some(&search));
            item.setMinSize(sz(170.0, 26.0));
            item.setMaxSize(sz(280.0, 28.0));
            self.with_core(|c| c.search_field = Some(search));
            return Some(item);
        }

        let (icon, tag) = match s.as_str() {
            "sidebar" => ("sidebar.leading", cmd::TOGGLE_SIDEBAR),
            "fetch" => ("arrow.triangle.2.circlepath", cmd::FETCH),
            "push" => ("arrow.up", cmd::PUSH),
            "undo" => ("arrow.uturn.backward", cmd::UNDO),
            "redo" => ("arrow.uturn.forward", cmd::REDO),
            "submit" => ("arrow.triangle.pull", cmd::SUBMIT),
            "activity" => ("terminal", cmd::ACTIVITY),
            "refresh" => ("arrow.clockwise", cmd::REFRESH),
            "inspector" => ("sidebar.trailing", cmd::TOGGLE_INSPECTOR),
            _ => ("circle", cmd::REFRESH),
        };
        if let Some(img) =
            NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(icon), Some(&ns(&s)))
        {
            img.setTemplate(true);
            item.setImage(Some(&img));
        }
        unsafe {
            item.setTarget(Some(self.any_target()));
            item.setAction(Some(sel!(onCommand:)));
        }
        item.setToolTip(Some(&ns(&item.label().to_string())));
        let ptr = &*item as *const NSToolbarItem as usize;
        self.with_core(|c| c.toolbar_tags.push((ptr, tag)));
        Some(item)
    }

    pub fn build_menus(&self, mtm: MainThreadMarker) {
        let main_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns(""));
        let app_name = "JJ Helper";
        let main_target = self.any_target();

        // Application menu.
        let app_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns(app_name));
        app_menu.addItem(&self.menu_item(
            "About JJ Helper",
            None,
            Some(sel!(orderFrontStandardAboutPanel:)),
            "",
            0,
            0,
            mtm,
        ));
        app_menu.addItem(&menu_sep(mtm));
        app_menu.addItem(&self.menu_item(
            "Settings…",
            Some(main_target),
            Some(sel!(onCommand:)),
            ",",
            NSEventModifierFlags::Command.0 as isize,
            cmd::SETTINGS,
            mtm,
        ));
        app_menu.addItem(&menu_sep(mtm));
        app_menu.addItem(&self.menu_item(
            "Quit JJ Helper",
            None,
            Some(sel!(terminate:)),
            "q",
            NSEventModifierFlags::Command.0 as isize,
            0,
            mtm,
        ));
        add_submenu(&main_menu, &app_menu, app_name, mtm);

        // File / repository menu.
        let file_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns("Repository"));
        self.add_cmd_item(
            &file_menu,
            "Open Repository…",
            cmd::OPEN_REPO,
            "o",
            NSEventModifierFlags::Command.0 as isize,
            mtm,
        );
        self.add_cmd_item(
            &file_menu,
            "Reload Smartlog",
            cmd::REFRESH,
            "r",
            NSEventModifierFlags::Command.0 as isize,
            mtm,
        );
        self.add_cmd_item(
            &file_menu,
            "Fetch from Remote",
            cmd::FETCH,
            "f",
            (NSEventModifierFlags::Command | NSEventModifierFlags::Shift).0 as isize,
            mtm,
        );
        self.add_cmd_item(
            &file_menu,
            "Push All Bookmarks",
            cmd::PUSH,
            "p",
            (NSEventModifierFlags::Command | NSEventModifierFlags::Shift).0 as isize,
            mtm,
        );
        self.add_cmd_item(
            &file_menu,
            "Set Revset…",
            cmd::CUSTOM_REVSET,
            "l",
            NSEventModifierFlags::Command.0 as isize,
            mtm,
        );
        file_menu.addItem(&menu_sep(mtm));
        self.add_cmd_item(
            &file_menu,
            "Undo jj Operation",
            cmd::UNDO,
            "z",
            NSEventModifierFlags::Command.0 as isize,
            mtm,
        );
        self.add_cmd_item(
            &file_menu,
            "Redo jj Operation",
            cmd::REDO,
            "z",
            (NSEventModifierFlags::Command | NSEventModifierFlags::Shift).0 as isize,
            mtm,
        );
        file_menu.addItem(&menu_sep(mtm));
        self.add_cmd_item(
            &file_menu,
            "Clean Up Shipped PRs…",
            cmd::CLEANUP,
            "",
            0,
            mtm,
        );
        self.add_cmd_item(
            &file_menu,
            "Toggle Auto-Rebase After Fetch",
            cmd::TOGGLE_AUTO_REBASE,
            "",
            0,
            mtm,
        );
        add_submenu(&main_menu, &file_menu, "Repository", mtm);

        // Standard Edit menu (text undo/copy/paste stay native).
        let edit_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns("Edit"));
        edit_menu.addItem(&self.menu_item(
            "Undo",
            None,
            Some(sel!(undo:)),
            "z",
            NSEventModifierFlags::Command.0 as isize,
            0,
            mtm,
        ));
        edit_menu.addItem(&self.menu_item(
            "Redo",
            None,
            Some(sel!(redo:)),
            "Z",
            NSEventModifierFlags::Command.0 as isize | NSEventModifierFlags::Shift.0 as isize,
            0,
            mtm,
        ));
        edit_menu.addItem(&menu_sep(mtm));
        edit_menu.addItem(&self.menu_item(
            "Cut",
            None,
            Some(sel!(cut:)),
            "x",
            NSEventModifierFlags::Command.0 as isize,
            0,
            mtm,
        ));
        edit_menu.addItem(&self.menu_item(
            "Copy",
            None,
            Some(sel!(copy:)),
            "c",
            NSEventModifierFlags::Command.0 as isize,
            0,
            mtm,
        ));
        edit_menu.addItem(&self.menu_item(
            "Paste",
            None,
            Some(sel!(paste:)),
            "v",
            NSEventModifierFlags::Command.0 as isize,
            0,
            mtm,
        ));
        edit_menu.addItem(&self.menu_item(
            "Select All",
            None,
            Some(sel!(selectAll:)),
            "a",
            NSEventModifierFlags::Command.0 as isize,
            0,
            mtm,
        ));
        edit_menu.addItem(&menu_sep(mtm));
        self.add_cmd_item(
            &edit_menu,
            "Filter Commits…",
            cmd::SEARCH,
            "f",
            NSEventModifierFlags::Command.0 as isize,
            mtm,
        );
        self.add_cmd_item(&edit_menu, "Copy Change ID", cmd::COPY_CHANGE, "", 0, mtm);
        self.add_cmd_item(&edit_menu, "Copy Commit ID", cmd::COPY_COMMIT, "", 0, mtm);
        add_submenu(&main_menu, &edit_menu, "Edit", mtm);

        // Actions menu.
        let actions = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns("Actions"));
        self.add_cmd_item(
            &actions,
            "Edit Change (@ Moves Here)",
            cmd::EDIT,
            "e",
            NSEventModifierFlags::Command.0 as isize,
            mtm,
        );
        self.add_cmd_item(
            &actions,
            "New Change on Top",
            cmd::NEW,
            "n",
            NSEventModifierFlags::Command.0 as isize,
            mtm,
        );
        self.add_cmd_item(
            &actions,
            "Describe…",
            cmd::DESCRIBE,
            "d",
            NSEventModifierFlags::Command.0 as isize,
            mtm,
        );
        self.add_cmd_item(
            &actions,
            "Set Bookmark…",
            cmd::BOOKMARK,
            "b",
            NSEventModifierFlags::Command.0 as isize,
            mtm,
        );
        actions.addItem(&menu_sep(mtm));
        self.add_cmd_item(
            &actions,
            "Rebase…",
            cmd::REBASE,
            "r",
            (NSEventModifierFlags::Command | NSEventModifierFlags::Shift).0 as isize,
            mtm,
        );
        self.add_cmd_item(&actions, "Rebase on Trunk", cmd::REBASE_TRUNK, "", 0, mtm);
        self.add_cmd_item(
            &actions,
            "Squash into Parent",
            cmd::SQUASH,
            "s",
            (NSEventModifierFlags::Command | NSEventModifierFlags::Shift).0 as isize,
            mtm,
        );
        self.add_cmd_item(&actions, "Squash into…", cmd::SQUASH_INTO, "", 0, mtm);
        self.add_cmd_item(&actions, "Insert New Before", cmd::NEW_BEFORE, "", 0, mtm);
        self.add_cmd_item(&actions, "Insert New After", cmd::NEW_AFTER, "", 0, mtm);
        self.add_cmd_item(&actions, "Split by Files…", cmd::SPLIT, "", 0, mtm);
        self.add_cmd_item(&actions, "Duplicate", cmd::DUPLICATE, "", 0, mtm);
        self.add_cmd_item(&actions, "Revert onto…", cmd::REVERT, "", 0, mtm);
        self.add_cmd_item(
            &actions,
            "Abandon…",
            cmd::ABANDON,
            "a",
            (NSEventModifierFlags::Command | NSEventModifierFlags::Shift).0 as isize,
            mtm,
        );
        self.add_cmd_item(
            &actions,
            "Abandon with Descendants…",
            cmd::ABANDON_TREE,
            "",
            0,
            mtm,
        );
        actions.addItem(&menu_sep(mtm));
        self.add_cmd_item(
            &actions,
            "Show Diff Window",
            cmd::OPEN_DIFF_WINDOW,
            "d",
            (NSEventModifierFlags::Command | NSEventModifierFlags::Shift).0 as isize,
            mtm,
        );
        self.add_cmd_item(&actions, "Interdiff…", cmd::INTERDIFF, "", 0, mtm);
        self.add_cmd_item(&actions, "Evolution Log", cmd::EVOLOG, "", 0, mtm);
        add_submenu(&main_menu, &actions, "Actions", mtm);

        // GitHub menu. Land intentionally stays a Details-pane button, never a shortcut.
        let gh_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns("GitHub"));
        self.add_cmd_item(
            &gh_menu,
            "Create / Update Pull Request…",
            cmd::SUBMIT,
            "u",
            NSEventModifierFlags::Command.0 as isize,
            mtm,
        );
        self.add_cmd_item(
            &gh_menu,
            "Submit Stack from Here…",
            cmd::SUBMIT_STACK,
            "",
            0,
            mtm,
        );
        self.add_cmd_item(
            &gh_menu,
            "Open PR on GitHub",
            cmd::OPEN_PR,
            "o",
            NSEventModifierFlags::Command.0 as isize,
            mtm,
        );
        add_submenu(&main_menu, &gh_menu, "GitHub", mtm);

        // View menu.
        let view_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns("View"));
        self.add_cmd_item(
            &view_menu,
            "Toggle Sidebar",
            cmd::TOGGLE_SIDEBAR,
            "s",
            (NSEventModifierFlags::Command | NSEventModifierFlags::Control).0 as isize,
            mtm,
        );
        self.add_cmd_item(
            &view_menu,
            "Toggle Inspector",
            cmd::TOGGLE_INSPECTOR,
            "i",
            (NSEventModifierFlags::Command | NSEventModifierFlags::Option).0 as isize,
            mtm,
        );
        view_menu.addItem(&menu_sep(mtm));
        let appearance_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns("Appearance"));
        self.add_cmd_item(
            &appearance_menu,
            "Match System Appearance",
            cmd::APPEARANCE_SYSTEM,
            "",
            0,
            mtm,
        );
        self.add_cmd_item(
            &appearance_menu,
            "Light Appearance",
            cmd::APPEARANCE_LIGHT,
            "",
            0,
            mtm,
        );
        self.add_cmd_item(
            &appearance_menu,
            "Dark Appearance",
            cmd::APPEARANCE_DARK,
            "",
            0,
            mtm,
        );
        add_submenu(&view_menu, &appearance_menu, "Appearance", mtm);
        add_submenu(&main_menu, &view_menu, "View", mtm);

        // Window menu.
        let win_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns("Window"));
        win_menu.addItem(&self.menu_item(
            "Minimize",
            None,
            Some(sel!(miniaturize:)),
            "m",
            NSEventModifierFlags::Command.0 as isize,
            0,
            mtm,
        ));
        win_menu.addItem(&self.menu_item("Zoom", None, Some(sel!(zoom:)), "", 0, 0, mtm));
        add_submenu(&main_menu, &win_menu, "Window", mtm);

        // Help menu.
        let help_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns("Help"));
        self.add_cmd_item(
            &help_menu,
            "Keyboard Shortcuts",
            cmd::SHORTCUTS,
            "?",
            NSEventModifierFlags::Command.0 as isize | NSEventModifierFlags::Shift.0 as isize,
            mtm,
        );
        self.add_cmd_item(&help_menu, "Jujutsu Operation Log", cmd::OP_LOG, "", 0, mtm);
        self.add_cmd_item(
            &help_menu,
            "Operation Activity…",
            cmd::ACTIVITY,
            "l",
            (NSEventModifierFlags::Command | NSEventModifierFlags::Shift).0 as isize,
            mtm,
        );
        add_submenu(&main_menu, &help_menu, "Help", mtm);

        NSApplication::sharedApplication(mtm).setMainMenu(Some(&main_menu));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn menu_item(
        &self,
        title: &str,
        target: Option<&AnyObject>,
        action: Option<Sel>,
        key: &str,
        mask_bits: isize,
        tag: isize,
        mtm: MainThreadMarker,
    ) -> Retained<NSMenuItem> {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &ns(title),
                action,
                &ns(key),
            )
        };
        if let Some(t) = target {
            unsafe { item.setTarget(Some(t)) };
        }
        if mask_bits != 0 {
            item.setKeyEquivalentModifierMask(NSEventModifierFlags(mask_bits as usize));
        }
        item.setTag(tag);
        item
    }

    pub fn add_cmd_item(
        &self,
        menu: &NSMenu,
        title: &str,
        tag: isize,
        key: &str,
        mask_bits: isize,
        mtm: MainThreadMarker,
    ) {
        let target = self.any_target();
        menu.addItem(&self.menu_item(
            title,
            Some(target),
            Some(sel!(onCommand:)),
            key,
            mask_bits,
            tag,
            mtm,
        ));
    }
}

pub fn add_submenu(main: &NSMenu, sub: &NSMenu, title: &str, mtm: MainThreadMarker) {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &ns(title),
            None,
            &ns(""),
        )
    };
    item.setSubmenu(Some(sub));
    main.addItem(&item);
}

pub fn menu_sep(mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    NSMenuItem::separatorItem(mtm)
}

pub fn separator(mtm: MainThreadMarker) -> Retained<NSBox> {
    let b = NSBox::initWithFrame(NSBox::alloc(mtm), rect(0.0, 0.0, 100.0, 1.0));
    b.setBoxType(NSBoxType::Separator);
    b
}

pub fn table_col(id: &str, width: f64, mtm: MainThreadMarker) -> Retained<NSTableColumn> {
    let col = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns(id));
    col.setWidth(width);
    col.setMinWidth(width.min(40.0));
    col
}

pub fn make_table_scroll(table: &NSTableView, h: f64, bordered: bool) -> Retained<NSScrollView> {
    let mtm = MainThreadMarker::new().unwrap();
    let scroll =
        unsafe { NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(0.0, 0.0, 300.0, h)) };
    scroll.setDocumentView(Some(table));
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(false);
    scroll.setAutohidesScrollers(true);
    scroll.setBorderType(if bordered {
        NSBorderType::BezelBorder
    } else {
        NSBorderType::NoBorder
    });
    scroll.setDrawsBackground(bordered);
    scroll
}

pub fn make_table_scroll_ns(
    doc: &NSView,
    frame: objc2_foundation::NSRect,
) -> Retained<NSScrollView> {
    let mtm = MainThreadMarker::new().unwrap();
    let scroll = unsafe { NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame) };
    scroll.setDocumentView(Some(doc));
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(false);
    scroll.setAutohidesScrollers(true);
    scroll.setBorderType(NSBorderType::NoBorder);
    scroll.setDrawsBackground(true);
    scroll.setBackgroundColor(&NSColor::textBackgroundColor());
    scroll
}
