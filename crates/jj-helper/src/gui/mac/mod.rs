//! Rust-native AppKit implementation of `jj-helper --gui`. Objective-C FFI is
//! isolated in this module tree; the rest of jj-helper keeps `unsafe_code = "deny"`.
#![allow(unused_unsafe)]
#![allow(deprecated)]

mod actions;
mod canvas;
mod diff;
mod flow;
mod selftest;
mod setup;
mod widgets;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command as ProcessCommand, Stdio};
use std::rc::Rc;
use std::sync::{mpsc, Arc};
use std::time::Instant;

use anyhow::{Context, Result};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{
    define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSBezierPath, NSButton,
    NSColor, NSControlTextEditingDelegate, NSImage, NSPopUpButton, NSProgressIndicator,
    NSScrollView, NSSearchField, NSSegmentedControl, NSSplitView, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSTextField, NSTextView, NSToolbar,
    NSToolbarDelegate, NSView, NSWindow, NSWindowDelegate,
};
use objc2_foundation::{
    NSArray, NSInteger, NSNotification, NSObject, NSObjectProtocol, NSProcessInfo, NSString,
    NSTimer,
};

use crate::dag::Dag;
use crate::github::{GitHub, PrInfo};
use crate::jj::Jj;
use crate::ops::Op;
use crate::stack::Plan;

use self::canvas::{CanvasData, CanvasEvent, GraphCanvasView};
use self::widgets::rect;

pub fn run(jj: Jj, cfg: super::Config) -> Result<()> {
    reexec_in_app_bundle()?;

    let mtm = MainThreadMarker::new().expect("AppKit must run on main thread");
    let process_info = NSProcessInfo::processInfo();
    process_info.setProcessName(&ns("JJ Helper"));
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let icon = make_app_icon(mtm);
    unsafe { app.setApplicationIconImage(Some(&icon)) };

    let controller = Controller::new(jj, cfg, mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
    app.run();
    Ok(())
}

fn ns(s: &str) -> Retained<NSString> {
    widgets::ns(s)
}

fn reexec_in_app_bundle() -> Result<()> {
    if std::env::var_os("JJ_HELPER_NATIVE_APP").is_some() {
        return Ok(());
    }
    let exe = std::env::current_exe().context("locate jj-helper executable")?;
    let bytes = fs::read(&exe).unwrap_or_default();
    let plist = bundle_plist();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    plist.hash(&mut hasher);
    let hash = hasher.finish();
    let base = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|h| h.join("Library/Caches"))
        .unwrap_or_else(std::env::temp_dir);
    let bundle = base
        .join("jj-helper")
        .join(format!("rust-app-{hash:016x}"))
        .join("JJ Helper.app");
    let dest = bundle.join("Contents/MacOS/JJ Helper");

    if !dest.exists() {
        let macos_dir = bundle.join("Contents/MacOS");
        fs::create_dir_all(&macos_dir)
            .with_context(|| format!("create app bundle at {}", bundle.display()))?;
        let tmp_exe = macos_dir.join(format!(".jj-helper-{}.tmp", std::process::id()));
        fs::write(&tmp_exe, &bytes)?;
        let mut perms = fs::metadata(&tmp_exe)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&tmp_exe, perms)?;
        if fs::rename(&tmp_exe, &dest).is_err() {
            fs::copy(&tmp_exe, &dest)?;
            let _ = fs::remove_file(&tmp_exe);
        }
        let tmp_plist = bundle.join("Contents/Info.plist.tmp");
        fs::write(&tmp_plist, plist.as_bytes())?;
        fs::rename(&tmp_plist, bundle.join("Contents/Info.plist")).ok();
    }

    let err = ProcessCommand::new(&dest)
        .args(std::env::args_os().skip(1))
        .env("JJ_HELPER_NATIVE_APP", "1")
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .exec();
    Err(err).with_context(|| format!("launch bundled native app at {}", dest.display()))
}

fn bundle_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDisplayName</key><string>JJ Helper</string>
  <key>CFBundleExecutable</key><string>JJ Helper</string>
  <key>CFBundleIdentifier</key><string>com.developersam.jj-helper</string>
  <key>CFBundleName</key><string>JJ Helper</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{}</string>
  <key>CFBundleVersion</key><string>{}</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
"#,
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_VERSION")
    )
}

fn make_app_icon(_mtm: MainThreadMarker) -> Retained<NSImage> {
    let image = NSImage::initWithSize(
        NSImage::alloc(),
        objc2_foundation::NSSize::new(128.0, 128.0),
    );
    image.lockFocus();
    NSColor::systemBlueColor().setFill();
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        rect(6.0, 6.0, 116.0, 116.0),
        26.0,
        26.0,
    )
    .fill();
    NSColor::whiteColor().setStroke();
    let main_line = NSBezierPath::bezierPath();
    main_line.moveToPoint(widgets::pt(42.0, 92.0));
    main_line.lineToPoint(widgets::pt(42.0, 34.0));
    main_line.setLineWidth(7.0);
    main_line.stroke();
    let branch = NSBezierPath::bezierPath();
    branch.moveToPoint(widgets::pt(42.0, 52.0));
    branch.curveToPoint_controlPoint1_controlPoint2(
        widgets::pt(84.0, 84.0),
        widgets::pt(42.0, 78.0),
        widgets::pt(84.0, 56.0),
    );
    branch.lineToPoint(widgets::pt(84.0, 84.0));
    branch.setLineWidth(6.0);
    branch.stroke();
    NSColor::whiteColor().setFill();
    for (x, y, r) in [(42.0, 94.0, 11.0), (84.0, 86.0, 10.0), (42.0, 34.0, 10.0)] {
        NSBezierPath::bezierPathWithOvalInRect(rect(x - r, y - r, r * 2.0, r * 2.0)).fill();
    }
    image.unlockFocus();
    image
}

#[derive(Clone)]
pub struct FileEntry {
    pub status: String,
    pub path: String,
}

pub struct ActiveJob {
    pub title: String,
    pub background: bool,
    pub log: Vec<String>,
}

pub struct InterdiffOption {
    pub label: String,
    pub from: String,
    pub to: String,
    pub title: String,
}

pub enum SidebarRow {
    Header(String),
    Item {
        id: String,
        title: String,
        icon: String,
        detail: String,
        revset: Option<String>,
    },
}

pub enum PendingAction {
    Op(Op),
    Submit(Box<Plan>),
    Ship { pr: Box<PrInfo>, node_id: String },
}

pub struct PreviewState {
    pub split: Retained<NSSplitView>,
    pub window: Retained<NSWindow>,
    pub before_data: Rc<RefCell<CanvasData>>,
    pub after_data: Rc<RefCell<CanvasData>>,
    pub before_view: Retained<GraphCanvasView>,
    pub after_view: Retained<GraphCanvasView>,
    pub title_label: Retained<NSTextField>,
    pub detail_label: Retained<NSTextField>,
    pub scope_seg: Retained<NSSegmentedControl>,
    pub placement_seg: Retained<NSSegmentedControl>,
    pub target_label: Retained<NSTextField>,
    pub target_popup: Retained<NSPopUpButton>,
    pub ghost_check: Retained<NSButton>,
    pub error_label: Retained<NSTextField>,
    pub info_text: Retained<NSTextView>,
    pub run_btn: Retained<NSButton>,
    pub candidates: Vec<String>,
    pub current_op: Option<Op>,
    pub pending: Option<PendingAction>,
    pub kind: String,
    pub can_ghosts: bool,
    pub targetable: bool,
    pub request_id: u64,
}

pub struct DiffWindowState {
    pub window: Retained<NSWindow>,
    pub search: Retained<NSSearchField>,
    pub title_label: Retained<NSTextField>,
    pub text_view: Retained<NSTextView>,
    pub follow_check: Retained<NSButton>,
    pub font_size: f64,
}

pub enum BgMsg {
    GraphLoaded {
        gen: u64,
        reason: String,
        result: Result<(Dag, String, String, String), String>,
    },
    PrsLoaded {
        gen: u64,
        result: Result<HashMap<String, PrInfo>, String>,
    },
    FilesLoaded {
        req: u64,
        commit_id: String,
        result: Result<Vec<FileEntry>, String>,
    },
    DiffLoaded {
        req: u64,
        title: String,
        open_window: bool,
        result: Result<String, String>,
    },
    SubmitPlanned {
        req: u64,
        result: Result<Plan, String>,
    },
    TextLoaded {
        title: String,
        result: Result<String, String>,
    },
    InterdiffOptions {
        items: Vec<InterdiffOption>,
    },
    JobLog {
        id: u64,
        line: String,
    },
    JobDone {
        id: u64,
        result: Result<String, String>,
    },
}

pub struct SelfTestState {
    pub dir: PathBuf,
    pub step: u32,
    pub timer: Instant,
    pub ready_written: bool,
    pub stage_name: String,
    pub mutate: bool,
    pub initial_count: usize,
    pub substep: u32,
}

pub struct CoreState {
    pub jj: Jj,
    pub cfg: super::Config,
    pub gh: Option<Arc<GitHub>>,
    pub gh_error: Option<String>,
    pub revset: String,
    pub initial_revset: String,
    pub trunk_branch: String,
    pub root: String,
    pub root_name: String,
    pub dag: Dag,
    pub prs: HashMap<String, PrInfo>,
    pub selected_id: Option<String>,
    pub graph_loading: bool,
    pub graph_gen: u64,
    pub pr_loading: bool,
    pub pr_gen: u64,
    pub files: Vec<FileEntry>,
    pub files_for: String,
    pub files_req: u64,
    pub diff_req: u64,
    pub next_req: u64,
    pub current_diff_text: String,
    pub current_diff_title: String,
    pub diff_path: String,
    pub open_window_diff_req: Option<u64>,
    pub jobs: HashMap<u64, ActiveJob>,
    pub next_job: u64,
    pub last_fetch: Instant,
    pub last_refresh: Instant,
    pub activity: Vec<String>,
    pub status_msg: String,
    pub status_bad: bool,
    pub sidebar_rows: Vec<SidebarRow>,
    pub selected_sidebar: String,
    pub tx: mpsc::Sender<BgMsg>,
    pub rx: mpsc::Receiver<BgMsg>,
    pub main_canvas: Rc<RefCell<CanvasData>>,
    pub events: Rc<RefCell<Vec<(usize, CanvasEvent)>>>,
    pub diff_window: Option<DiffWindowState>,
    pub preview: Option<PreviewState>,
    pub pending_split_node: Option<String>,
    pub log_window: Option<(Retained<NSWindow>, Retained<NSTextView>)>,
    pub shortcuts_window: Option<Retained<NSWindow>>,
    pub timer: Option<Retained<NSTimer>>,
    pub selftest: Option<SelfTestState>,
    pub suppress_table_callbacks: bool,
    pub columns_initialized: bool,
    pub initial_loaded: bool,
    pub appearance: isize,
    pub sidebar_collapsed: bool,
    pub inspector_collapsed: bool,
    pub submit_preview_req: u64,
    pub toolbar_tags: Vec<(usize, isize)>,
    pub aux1: String,
    pub aux2: String,

    pub window: Option<Retained<NSWindow>>,
    pub split: Option<Retained<NSSplitView>>,
    pub sidebar_table: Option<Retained<NSTableView>>,
    pub graph_view: Option<Retained<GraphCanvasView>>,
    pub graph_scroll: Option<Retained<NSScrollView>>,
    pub revset_label: Option<Retained<NSTextField>>,
    pub count_label: Option<Retained<NSTextField>>,
    pub status_label: Option<Retained<NSTextField>>,
    pub right_status_label: Option<Retained<NSTextField>>,
    pub spinner: Option<Retained<NSProgressIndicator>>,
    pub search_field: Option<Retained<NSSearchField>>,
    pub inspector_container: Option<Retained<NSView>>,
    pub details_scroll: Option<Retained<NSScrollView>>,
    pub diff_container: Option<Retained<NSView>>,
    pub inspector_segment: Option<Retained<NSSegmentedControl>>,
    pub details_col: Option<Retained<widgets::ColumnView>>,
    pub diff_popup: Option<Retained<NSPopUpButton>>,
    pub diff_text: Option<Retained<NSTextView>>,
    pub files_table: Option<Retained<NSTableView>>,
    pub desc_field: Option<Retained<NSTextField>>,
    pub desc_body: Option<Retained<NSTextView>>,
    pub window_content: Option<Retained<NSView>>,
}

#[derive(Default)]
pub struct ControllerIvars {
    pub core: RefCell<Option<CoreState>>,
}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = ControllerIvars]
    pub struct Controller;

    unsafe impl NSObjectProtocol for Controller {}

    unsafe impl NSApplicationDelegate for Controller {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn application_did_finish_launching(&self, _note: &NSNotification) {
            self.setup_ui();
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn should_terminate_after_last_window_closed(&self, _app: &NSApplication) -> bool {
            true
        }
    }

    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, note: &NSNotification) {
            let is_main = note
                .object()
                .and_then(|o| o.downcast::<NSWindow>().ok())
                .map(|w| {
                    self.with_core(|c| {
                        c.window
                            .as_ref()
                            .map(|main| std::ptr::eq(&*w, &**main))
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            if is_main {
                self.with_core(|c| {
                    if let Some(t) = &c.timer {
                        t.invalidate();
                    }
                });
                let mtm = self.mtm();
                unsafe { NSApplication::sharedApplication(mtm).terminate(None) };
            }
        }
    }

    unsafe impl NSToolbarDelegate for Controller {
        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn toolbar_default_items(&self, _t: &NSToolbar) -> Retained<NSArray<NSString>> {
            self.toolbar_identifiers()
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn toolbar_allowed_items(&self, _t: &NSToolbar) -> Retained<NSArray<NSString>> {
            self.toolbar_identifiers()
        }

        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn toolbar_item(
            &self,
            _toolbar: &NSToolbar,
            id: &NSString,
            _inserted: bool,
        ) -> Option<Retained<objc2_app_kit::NSToolbarItem>> {
            self.make_toolbar_item(id)
        }
    }

    unsafe impl NSControlTextEditingDelegate for Controller {}

    unsafe impl NSTableViewDataSource for Controller {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, table: &NSTableView) -> NSInteger {
            self.table_row_count(table)
        }
    }

    unsafe impl NSTableViewDelegate for Controller {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn table_view_for_row(
            &self,
            table: &NSTableView,
            col: Option<&objc2_app_kit::NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            self.table_cell_view(table, col, row)
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn should_select_row(&self, table: &NSTableView, row: NSInteger) -> bool {
            self.table_should_select(table, row)
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn table_selection_changed(&self, note: &NSNotification) {
            self.on_table_selection(note);
        }
    }

    impl Controller {
        #[unsafe(method(onCommand:))]
        fn on_command(&self, sender: &AnyObject) {
            let has_tag: bool = unsafe { msg_send![sender, respondsToSelector: sel!(tag)] };
            let tag: NSInteger = if has_tag {
                unsafe { msg_send![sender, tag] }
            } else {
                let ptr = sender as *const AnyObject as usize;
                self.with_core(|c| c.toolbar_tags.iter().find(|(p, _)| *p == ptr).map(|(_, t)| *t).unwrap_or(0))
            };
            let has_param: bool = unsafe { msg_send![sender, respondsToSelector: sel!(representedObject)] };
            let param = if has_param {
                let param_obj: Option<Retained<AnyObject>> = unsafe { msg_send![sender, representedObject] };
                param_obj
                    .and_then(|o| o.downcast::<NSString>().ok())
                    .map(|s| s.to_string())
                    .unwrap_or_default()
            } else { String::new() };
            self.handle_command(tag, &param, Some(sender));
        }

        #[unsafe(method(onTableDouble:))]
        fn on_table_double(&self, _sender: &AnyObject) {
            self.open_double_clicked_file();
        }

        #[unsafe(method(tick:))]
        fn tick(&self, _sender: &AnyObject) {
            self.tick_core();
        }
    }
);

impl Controller {
    fn new(jj: Jj, cfg: super::Config, mtm: MainThreadMarker) -> Retained<Self> {
        let alloc = Self::alloc(mtm).set_ivars(ControllerIvars {
            core: RefCell::new(None),
        });
        let obj: Retained<Self> = unsafe { msg_send![super(alloc), init] };
        obj.init_core(jj, cfg, mtm);
        obj
    }

    pub fn mtm(&self) -> MainThreadMarker {
        MainThreadMarker::new().expect("main thread")
    }

    pub fn any_target(&self) -> &AnyObject {
        unsafe { &*(self as *const Self as *const AnyObject) }
    }

    pub fn with_core<R>(&self, f: impl FnOnce(&mut CoreState) -> R) -> R {
        let mut slot = self.ivars().core.borrow_mut();
        f(slot.as_mut().expect("core initialized"))
    }
}

pub mod cmd {
    pub const TOGGLE_SIDEBAR: isize = 1;
    pub const TOGGLE_INSPECTOR: isize = 2;
    pub const FETCH: isize = 3;
    pub const PUSH: isize = 4;
    pub const UNDO: isize = 5;
    pub const REDO: isize = 6;
    pub const REFRESH: isize = 7;
    pub const SUBMIT: isize = 8;
    pub const SUBMIT_STACK: isize = 9;
    pub const SEARCH: isize = 10;
    pub const ACTIVITY: isize = 11;
    pub const OPEN_REPO: isize = 12;
    pub const CUSTOM_REVSET: isize = 13;
    pub const SETTINGS: isize = 14;
    pub const SHORTCUTS: isize = 15;
    pub const OP_LOG: isize = 16;

    pub const EDIT: isize = 20;
    pub const NEW: isize = 21;
    pub const NEW_BEFORE: isize = 22;
    pub const NEW_AFTER: isize = 23;
    pub const DESCRIBE: isize = 24;
    pub const BOOKMARK: isize = 25;
    pub const REBASE: isize = 26;
    pub const REBASE_TRUNK: isize = 27;
    pub const SQUASH: isize = 28;
    pub const SQUASH_INTO: isize = 29;
    pub const SPLIT: isize = 30;
    pub const DUPLICATE: isize = 31;
    pub const REVERT: isize = 32;
    pub const ABANDON: isize = 33;
    pub const ABANDON_TREE: isize = 34;
    pub const CLEANUP: isize = 35;
    pub const INTERDIFF: isize = 36;
    pub const EVOLOG: isize = 37;
    pub const SHOW_DIFF: isize = 38;
    pub const OPEN_DIFF_WINDOW: isize = 39;
    pub const OPEN_PR: isize = 40;
    pub const SHIP: isize = 41;
    pub const PREVIEW_DESC: isize = 42;
    pub const COPY_CHANGE: isize = 43;
    pub const COPY_COMMIT: isize = 44;
    pub const RENAME_BOOKMARK: isize = 45;
    pub const DELETE_BOOKMARK: isize = 46;
    pub const DROP_ACTION: isize = 47;

    pub const DIFF_PICK_FILE: isize = 50;
    pub const INSPECTOR_SEGMENT: isize = 51;

    pub const PREVIEW_SCOPE: isize = 60;
    pub const PREVIEW_PLACEMENT: isize = 61;
    pub const PREVIEW_TARGET: isize = 62;
    pub const PREVIEW_GHOSTS: isize = 63;
    pub const PREVIEW_RUN: isize = 64;
    pub const PREVIEW_CANCEL: isize = 65;

    pub const DIFF_COPY: isize = 71;
    pub const DIFF_FONT_PLUS: isize = 72;
    pub const DIFF_FONT_MINUS: isize = 73;
    pub const DIFF_FOLLOW: isize = 74;

    pub const APPEARANCE_SYSTEM: isize = 80;
    pub const APPEARANCE_LIGHT: isize = 81;
    pub const APPEARANCE_DARK: isize = 82;
    pub const TOGGLE_AUTO_REBASE: isize = 83;
    pub const DIFF_SEARCH: isize = 75;
}
