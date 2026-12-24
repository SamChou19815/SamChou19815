use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBezierPath, NSColor, NSEvent, NSEventModifierFlags, NSPasteboard,
    NSPasteboardTypeString, NSTextAlignment, NSView,
};
use objc2_foundation::{NSObjectProtocol, NSPoint};

use crate::dag::Preview;
use crate::github::PrInfo;

use super::super::model::{pr_for, GraphModel, GuiNode};
use super::widgets::{draw_text, measure_text, pt, rect, sz};

pub struct CanvasData {
    pub graph: GraphModel,
    pub prs: HashMap<String, PrInfo>,
    pub selected: Option<String>,
    pub source: Option<String>,
    pub matching: Option<HashSet<String>>,
    pub empty_message: String,
}

impl Default for CanvasData {
    fn default() -> Self {
        Self {
            graph: GraphModel::default(),
            prs: HashMap::new(),
            selected: None,
            source: None,
            matching: None,
            empty_message: "Loading repository…".to_string(),
        }
    }
}

pub enum CanvasEvent {
    Escape,
    Select(String),
    Activate(String),
    Context(String, NSPoint),
    Shortcut(char, String),
    Space(String),
    Drop(String, String, NSPoint),
}

pub struct CanvasIvars {
    pub data: Rc<RefCell<CanvasData>>,
    pub events: Rc<RefCell<Vec<(usize, CanvasEvent)>>>,
    pub canvas_id: usize,
    pub hover: RefCell<Option<String>>,
    pub drag: RefCell<Option<(String, NSPoint)>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = CanvasIvars]
    #[name = "JJHGraphCanvasView"]
    pub struct GraphCanvasView;

    unsafe impl NSObjectProtocol for GraphCanvasView {}

    impl GraphCanvasView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: objc2_foundation::NSRect) {
            self.draw_graph(dirty);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if let Some(w) = self.window() {
                w.makeFirstResponder(Some(self));
            }
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            if let Some(n) = self.node_at(p.y) {
                self.push(CanvasEvent::Select(n.id.clone()));
                self.ivars().drag.borrow_mut().replace((n.id.clone(), p));
                if event.clickCount() >= 2 {
                    self.push(CanvasEvent::Activate(n.id.clone()));
                }
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            if self.ivars().drag.borrow().is_some() {
                if let Some((_, cur)) = self.ivars().drag.borrow_mut().as_mut() {
                    *cur = p;
                }
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            let drag = self.ivars().drag.borrow_mut().take();
            if let Some((src, cur)) = drag {
                let target = self.node_at(p.y).map(|n| n.id.clone());
                if let Some(dst) = target.filter(|t| t != &src && (p.x - cur.x).abs() + (p.y - cur.y).abs() < 10000.0) {
                    let source_node = self.ivars().data.borrow();
                    let moved_far = source_node.graph.node(&src).map(|n| {
                        let row_y = 8.0 + n.row as f64 * 46.0 + 23.0;
                        (p.y - row_y).abs() > 24.0
                    }).unwrap_or(true);
                    drop(source_node);
                    if moved_far {
                        self.push(CanvasEvent::Drop(src, dst, p));
                    }
                }
            }
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            if let Some(w) = self.window() {
                w.makeFirstResponder(Some(self));
            }
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            if let Some(n) = self.node_at(p.y) {
                let id = n.id.clone();
                self.push(CanvasEvent::Select(id.clone()));
                self.push(CanvasEvent::Context(id, p));
            }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            let id = self.node_at(p.y).map(|n| n.id.clone());
            if *self.ivars().hover.borrow() != id {
                self.ivars().hover.replace(id);
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(copy:))]
        fn copy_selected(&self, _sender: &AnyObject) {
            let change_id = self.ivars().data.borrow().selected.as_ref()
                .and_then(|id| self.ivars().data.borrow().graph.node(id).map(|n| n.change_id.clone()));
            if let Some(cid) = change_id {
                let pb = NSPasteboard::generalPasteboard();
                pb.clearContents();
                unsafe { pb.setString_forType(&super::widgets::ns(&cid), NSPasteboardTypeString) };
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if self.handle_key(event) {
                return;
            }
            let _: () = unsafe { msg_send![super(self), keyDown: event] };
        }
    }
);

impl GraphCanvasView {
    pub fn new(
        data: Rc<RefCell<CanvasData>>,
        events: Rc<RefCell<Vec<(usize, CanvasEvent)>>>,
        canvas_id: usize,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let alloc = Self::alloc(mtm).set_ivars(CanvasIvars {
            data,
            events,
            canvas_id,
            hover: RefCell::new(None),
            drag: RefCell::new(None),
        });
        let v: Retained<Self> =
            unsafe { msg_send![super(alloc), initWithFrame: rect(0.0, 0.0, 900.0, 600.0)] };
        v.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        v
    }

    fn push(&self, ev: CanvasEvent) {
        self.ivars()
            .events
            .borrow_mut()
            .push((self.ivars().canvas_id, ev));
    }

    pub fn fit_size(&self) {
        let parent = unsafe { self.superview() };
        let sw = parent
            .as_ref()
            .map(|v| v.bounds().size.width)
            .unwrap_or(900.0)
            .max(360.0);
        let sh = parent
            .as_ref()
            .map(|v| v.bounds().size.height)
            .unwrap_or(400.0);
        let total_h =
            (8.0 + self.ivars().data.borrow().graph.nodes.len() as f64 * 46.0 + 24.0).max(sh);
        let cur = self.frame().size;
        if (cur.width - sw).abs() > 0.5 || (cur.height - total_h).abs() > 0.5 {
            self.setFrameSize(sz(sw, total_h));
        }
    }

    fn node_at(&self, y: f64) -> Option<GuiNode> {
        let data = self.ivars().data.borrow();
        if y < 8.0 {
            return None;
        }
        let row = ((y - 8.0) / 46.0) as usize;
        data.graph.nodes.get(row).cloned()
    }

    fn lane_metrics(&self, max_lanes: usize) -> (f64, f64, f64) {
        let lanes = max_lanes.max(1) as f64;
        let step = (150.0 / lanes).min(18.0);
        let area_w = 12.0 + step * lanes + 10.0;
        (step, area_w, area_w + 8.0)
    }

    fn draw_graph(&self, dirty: objc2_foundation::NSRect) {
        NSColor::textBackgroundColor().setFill();
        NSBezierPath::fillRect(dirty);

        let data = self.ivars().data.borrow();
        if data.graph.nodes.is_empty() {
            let font = super::widgets::system_font(14.0, 0.0);
            draw_text(
                &data.empty_message,
                rect(32.0, 90.0, self.bounds().size.width - 64.0, 26.0),
                &font,
                &NSColor::secondaryLabelColor(),
                NSTextAlignment::Center,
            );
            return;
        }

        let visible = self.visibleRect();
        let first_row = (((visible.origin.y - 8.0) / 46.0).floor() as isize - 2).max(0) as usize;
        let last_row = (((visible.origin.y + visible.size.height - 8.0) / 46.0).ceil() as usize
            + 2)
        .min(data.graph.nodes.len() - 1);
        if first_row > last_row {
            return;
        }

        let (step, _, text_x) = self.lane_metrics(data.graph.max_lanes);
        let row_center = |row: usize| 8.0 + row as f64 * 46.0 + 23.0;
        let lane_x = |lane: usize| 12.0 + (lane as f64 + 0.5) * step;
        let pos_of = |id: &str| {
            data.graph
                .node(id)
                .map(|n| pt(lane_x(n.lane), row_center(n.row)))
        };
        let selected_id = data.selected.clone();
        let is_key = self.window().map(|w| w.isKeyWindow()).unwrap_or(true);
        let hover = self.ivars().hover.borrow().clone();

        // Row backgrounds.
        for n in &data.graph.nodes[first_row..=last_row] {
            let y = 8.0 + n.row as f64 * 46.0 + 2.0;
            let rr = rect(5.0, y, self.bounds().size.width - 10.0, 42.0);
            let is_sel = selected_id.as_deref() == Some(n.id.as_str());
            if is_sel {
                let bg = if is_key {
                    NSColor::selectedContentBackgroundColor()
                } else {
                    NSColor::unemphasizedSelectedContentBackgroundColor()
                };
                bg.setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rr, 6.0, 6.0).fill();
            } else if data.source.as_deref() == Some(n.id.as_str()) {
                NSColor::systemOrangeColor()
                    .colorWithAlphaComponent(0.14)
                    .setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rr, 6.0, 6.0).fill();
            } else if hover.as_deref() == Some(n.id.as_str()) {
                NSColor::labelColor()
                    .colorWithAlphaComponent(0.05)
                    .setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rr, 6.0, 6.0).fill();
            }
        }

        // Edges with smooth cubic curves.
        let palette = lane_colors();
        for e in &data.graph.edges {
            let Some(from_n) = data.graph.node(&e.from) else {
                continue;
            };
            let Some(to_n) = data.graph.node(&e.to) else {
                continue;
            };
            if to_n.row < first_row || from_n.row > last_row + 1 {
                continue;
            }
            let (Some(p0), Some(p1)) = (pos_of(&e.from), pos_of(&e.to)) else {
                continue;
            };
            let path = NSBezierPath::bezierPath();
            path.moveToPoint(pt(p0.x, p0.y + 7.0));
            let end = pt(p1.x, p1.y - 7.0);
            let mid_y = (p0.y + end.y) / 2.0;
            path.curveToPoint_controlPoint1_controlPoint2(end, pt(p0.x, mid_y), pt(end.x, mid_y));
            let ghost = e.ghost || from_n.preview == Some(Preview::Ghost);
            let color = if ghost || to_n.landed {
                NSColor::tertiaryLabelColor().colorWithAlphaComponent(0.6)
            } else {
                palette[e.from_lane % palette.len()].colorWithAlphaComponent(0.72)
            };
            color.setStroke();
            path.setLineWidth(1.8);
            if e.elided || ghost {
                let dash: [f64; 2] = [4.0, 3.0];
                unsafe { path.setLineDash_count_phase(dash.as_ptr(), 2, 0.0) };
            } else {
                unsafe { path.setLineDash_count_phase(std::ptr::null(), 0, 0.0) };
            }
            path.stroke();
        }

        // Nodes and row text.
        for n in &data.graph.nodes[first_row..=last_row] {
            self.draw_node_row(n, text_x, step, is_key, &data);
        }

        // Floating internal drag chip.
        if let Some((id, p)) = self.ivars().drag.borrow().as_ref() {
            let origin_row = data
                .graph
                .node(id)
                .map(|n| row_center(n.row))
                .unwrap_or(p.y);
            if (p.y - origin_row).abs() > 24.0 {
                let r = rect(p.x - 90.0, p.y - 16.0, 220.0, 30.0);
                NSColor::controlBackgroundColor().setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, 8.0, 8.0).fill();
                let label = data
                    .graph
                    .node(id)
                    .map(|n| format!("{}  {}", n.short_change, n.title))
                    .unwrap_or_default();
                let text: String = label.chars().take(34).collect();
                draw_text(
                    &text,
                    rect(
                        r.origin.x + 10.0,
                        r.origin.y + 5.0,
                        r.size.width - 20.0,
                        20.0,
                    ),
                    &super::widgets::system_font(12.0, 0.3),
                    &NSColor::labelColor(),
                    NSTextAlignment::Left,
                );
            }
        }
    }

    fn draw_node_row(&self, n: &GuiNode, text_x: f64, _step: f64, is_key: bool, data: &CanvasData) {
        let row_y = 8.0 + n.row as f64 * 46.0;
        let cy = row_y + 23.0;
        let row_rect = rect(5.0, row_y + 2.0, self.bounds().size.width - 10.0, 42.0);
        let is_sel = data.selected.as_deref() == Some(n.id.as_str());
        let halo = if is_sel {
            if is_key {
                NSColor::selectedContentBackgroundColor()
            } else {
                NSColor::unemphasizedSelectedContentBackgroundColor()
            }
        } else {
            NSColor::textBackgroundColor()
        };
        // Compute lane center consistently with draw_graph.
        let step = self.lane_metrics(data.graph.max_lanes).0;
        let center = pt(12.0 + (n.lane as f64 + 0.5) * step, cy);
        draw_glyph(n, center, &halo);
        if is_sel {
            NSColor::whiteColor().setStroke();
            let outer = NSBezierPath::bezierPathWithOvalInRect(rect(
                center.x - 7.2,
                center.y - 7.2,
                14.4,
                14.4,
            ));
            outer.setLineWidth(1.6);
            outer.stroke();
        }

        let meta_font = super::widgets::mono_font(11.5, 0.0);
        let meta_bold = super::widgets::mono_font(11.5, 0.3);
        let time_font = super::widgets::system_font(11.5, 0.0);
        let white = NSColor::whiteColor();
        let white_soft = white.colorWithAlphaComponent(0.85);
        let secondary = if is_sel {
            white_soft.clone()
        } else {
            NSColor::secondaryLabelColor()
        };
        let right_edge = row_rect.origin.x + row_rect.size.width - 10.0;

        // Right metadata drawn right-to-left with measured exact widths.
        let mut rx = right_edge;
        let (pre, post) = change_parts(&n.short_change, n.change_prefix_len);
        if !post.is_empty() {
            let w = measure_text(&post, &meta_font, NSTextAlignment::Left);
            draw_text(
                &post,
                rect(rx - w, cy - 10.0, w + 1.0, 20.0),
                &meta_font,
                &secondary,
                NSTextAlignment::Left,
            );
            rx -= w;
        }
        if !pre.is_empty() {
            let w = measure_text(&pre, &meta_bold, NSTextAlignment::Left);
            let color = if is_sel {
                white.clone()
            } else {
                NSColor::systemPurpleColor()
            };
            draw_text(
                &pre,
                rect(rx - w, cy - 10.0, w + 1.0, 20.0),
                &meta_bold,
                &color,
                NSTextAlignment::Left,
            );
            rx -= w;
        }
        if !n.relative_time.is_empty() {
            let tw = measure_text(&n.relative_time, &time_font, NSTextAlignment::Left);
            draw_text(
                &n.relative_time,
                rect(rx - tw - 12.0, cy - 10.0, tw + 1.0, 20.0),
                &time_font,
                &secondary,
                NSTextAlignment::Left,
            );
            rx -= tw + 12.0;
        }
        let text_max_right = rx - 16.0;

        // Pills.
        let pill_font = super::widgets::system_font(10.5, 0.35);
        let mut x = text_x;
        let mut pills: Vec<(String, Retained<NSColor>, Retained<NSColor>)> = Vec::new();
        if n.conflict {
            pills.push((
                "Conflict".into(),
                NSColor::systemRedColor(),
                NSColor::systemRedColor(),
            ));
        }
        if n.is_wc {
            pills.push((
                "Working copy".into(),
                NSColor::systemBlueColor(),
                NSColor::systemBlueColor(),
            ));
        }
        for b in &n.bookmarks {
            pills.push((
                b.clone(),
                NSColor::systemBlueColor(),
                NSColor::systemBlueColor(),
            ));
        }
        if let Some(pr) = pr_for(n, &data.prs).filter(|_| !n.landed) {
            let mut label = format!("#{}", pr.number);
            if pr.state == crate::github::PrState::Merged {
                label.push_str(" merged");
            } else if pr.draft {
                label.push_str(" draft");
            }
            if pr.is_open() {
                if pr.review_decision.as_deref() == Some("APPROVED") {
                    label.push_str(" ✓");
                }
                if let Some(s) = &pr.stack {
                    label.push_str(&format!(" · {}/{}", s.position, s.size));
                }
            }
            let c = pr_color(pr);
            pills.push((label, c.clone(), c));
        }
        for (text, fg, _tint) in pills.into_iter().take(6) {
            let tw = measure_text(&text, &pill_font, NSTextAlignment::Left);
            let pw = tw + 12.0;
            if x + pw > text_max_right - 120.0 {
                break;
            }
            let pr = rect(x, cy - 9.0, pw, 18.0);
            let (bg, text_color) = if is_sel {
                (white.colorWithAlphaComponent(0.22), white.clone())
            } else {
                (fg.colorWithAlphaComponent(0.14), fg.clone())
            };
            bg.setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(pr, 4.0, 4.0).fill();
            draw_text(
                &text,
                rect(x + 6.0, cy - 9.0, tw + 2.0, 18.0),
                &pill_font,
                &text_color,
                NSTextAlignment::Left,
            );
            x += pw + 5.0;
        }
        if x > text_x {
            x += 6.0;
        }

        let mut title = if n.title.is_empty() {
            "Describe…".to_string()
        } else {
            n.title.clone()
        };
        if n.empty && n.preview != Some(Preview::New) {
            title = format!("(empty) {title}");
        }
        let title_font = super::widgets::system_font(13.0, 0.3);
        let title_color = if is_sel {
            white.clone()
        } else if n.landed || n.preview == Some(Preview::Ghost) {
            NSColor::secondaryLabelColor()
        } else if n.title.is_empty() {
            NSColor::tertiaryLabelColor()
        } else {
            NSColor::labelColor()
        };
        let title_w = measure_text(&title, &title_font, NSTextAlignment::Left)
            .min((text_max_right - x).max(20.0));
        draw_text(
            &title,
            rect(x, cy - 11.0, (text_max_right - x).max(20.0), 22.0),
            &title_font,
            &title_color,
            NSTextAlignment::Left,
        );

        if let Some(note) = &n.note {
            let nx = x + title_w + 10.0;
            if nx < text_max_right - 20.0 {
                let note_color = if is_sel {
                    white
                } else {
                    preview_color(n.preview)
                };
                draw_text(
                    note,
                    rect(nx, cy - 10.0, text_max_right - nx, 20.0),
                    &super::widgets::system_font(11.5, 0.2),
                    &note_color,
                    NSTextAlignment::Left,
                );
            }
        }
    }

    fn handle_key(&self, event: &NSEvent) -> bool {
        let mods = event.modifierFlags() & NSEventModifierFlags::DeviceIndependentFlagsMask;
        if mods.contains(NSEventModifierFlags::Command) {
            let count = self.ivars().data.borrow().graph.nodes.len();
            match event.keyCode() {
                126 if count > 0 => {
                    let id = self.ivars().data.borrow().graph.nodes[0].id.clone();
                    self.push(CanvasEvent::Select(id));
                    return true;
                }
                125 if count > 0 => {
                    let id = self.ivars().data.borrow().graph.nodes[count - 1].id.clone();
                    self.push(CanvasEvent::Select(id));
                    return true;
                }
                _ => return false,
            }
        }
        let move_by = |delta: isize, this: &Self| {
            let data = this.ivars().data.borrow();
            let len = data.graph.nodes.len() as isize;
            if len == 0 {
                return;
            }
            let cur = data
                .selected
                .as_ref()
                .and_then(|s| data.graph.nodes.iter().position(|n| &n.id == s))
                .unwrap_or(0) as isize;
            let next = (cur + delta).clamp(0, len - 1) as usize;
            this.push(CanvasEvent::Select(data.graph.nodes[next].id.clone()));
        };
        match event.keyCode() {
            125 => {
                move_by(1, self);
                return true;
            }
            126 => {
                move_by(-1, self);
                return true;
            }
            121 => {
                move_by(10, self);
                return true;
            }
            116 => {
                move_by(-10, self);
                return true;
            }
            115 => {
                move_by(-100_000, self);
                return true;
            }
            119 => {
                move_by(100_000, self);
                return true;
            }
            36 | 76 => {
                if let Some(id) = self.ivars().data.borrow().selected.clone() {
                    let n = self.ivars().data.borrow().graph.node(&id).cloned();
                    if let Some(n) = n {
                        self.push(CanvasEvent::Context(
                            id,
                            pt(160.0, 8.0 + n.row as f64 * 46.0 + 23.0),
                        ));
                    }
                }
                return true;
            }
            49 => {
                if let Some(id) = self.ivars().data.borrow().selected.clone() {
                    self.push(CanvasEvent::Space(id));
                }
                return true;
            }
            _ => {}
        }
        if event.keyCode() == 53 {
            self.push(CanvasEvent::Escape);
            return true;
        }
        if !mods.contains(NSEventModifierFlags::Control)
            && !mods.contains(NSEventModifierFlags::Option)
        {
            if let Some(chars) = event.charactersIgnoringModifiers() {
                let s = chars.to_string();
                if s.chars().count() == 1 {
                    let c = s.chars().next().unwrap().to_ascii_lowercase();
                    if c == 'j' || c == 'k' || c == 'g' {
                        match c {
                            'j' => move_by(1, self),
                            'k' => move_by(-1, self),
                            _ => move_by(-100_000, self),
                        }
                        return true;
                    }
                    if matches!(
                        c,
                        'e' | 'n' | 'd' | 'r' | 's' | 'a' | 'b' | 'x' | 'o' | 'f' | '?'
                    ) {
                        if let Some(id) = self.ivars().data.borrow().selected.clone() {
                            self.push(CanvasEvent::Shortcut(c, id));
                        }
                        return true;
                    }
                }
            }
        }
        false
    }
}

fn change_parts(s: &str, prefix_len: usize) -> (String, String) {
    if s == "(new)" {
        return (s.to_string(), String::new());
    }
    let chars: Vec<char> = s.chars().collect();
    let p = prefix_len.clamp(1, chars.len());
    (chars[..p].iter().collect(), chars[p..].iter().collect())
}

fn lane_colors() -> Vec<Retained<NSColor>> {
    vec![
        NSColor::systemBlueColor(),
        NSColor::systemPurpleColor(),
        NSColor::systemTealColor(),
        NSColor::systemIndigoColor(),
        NSColor::systemOrangeColor(),
        NSColor::systemPinkColor(),
        NSColor::systemGreenColor(),
    ]
}

fn pr_color(pr: &PrInfo) -> Retained<NSColor> {
    match pr.state {
        crate::github::PrState::Merged => NSColor::systemPurpleColor(),
        crate::github::PrState::Closed => NSColor::systemRedColor(),
        crate::github::PrState::Open if pr.draft => NSColor::secondaryLabelColor(),
        crate::github::PrState::Open => NSColor::systemGreenColor(),
    }
}

fn preview_color(p: Option<Preview>) -> Retained<NSColor> {
    match p {
        Some(
            Preview::SquashTarget
            | Preview::New
            | Preview::WcDestination
            | Preview::BookmarkNew
            | Preview::Ship,
        ) => NSColor::systemGreenColor(),
        Some(Preview::Submit) => NSColor::systemPurpleColor(),
        Some(Preview::Rewritten) => NSColor::systemOrangeColor(),
        _ => NSColor::systemTealColor(),
    }
}

fn draw_glyph(n: &GuiNode, c: NSPoint, halo: &NSColor) {
    halo.setFill();
    NSBezierPath::bezierPathWithOvalInRect(rect(c.x - 8.0, c.y - 8.0, 16.0, 16.0)).fill();

    match n.preview {
        Some(Preview::Ghost | Preview::SquashSource) => {
            NSColor::tertiaryLabelColor().setStroke();
            let ring = NSBezierPath::bezierPathWithOvalInRect(rect(c.x - 4.5, c.y - 4.5, 9.0, 9.0));
            ring.setLineWidth(1.4);
            ring.stroke();
            return;
        }
        Some(Preview::Hidden) => {
            NSColor::systemRedColor().setStroke();
            let ring =
                NSBezierPath::bezierPathWithOvalInRect(rect(c.x - 5.0, c.y - 5.0, 10.0, 10.0));
            ring.setLineWidth(1.8);
            ring.stroke();
            NSBezierPath::strokeLineFromPoint_toPoint(
                pt(c.x - 4.0, c.y + 4.0),
                pt(c.x + 4.0, c.y - 4.0),
            );
            return;
        }
        _ => {}
    }

    if n.landed {
        NSColor::tertiaryLabelColor().setStroke();
        NSBezierPath::bezierPathWithOvalInRect(rect(c.x - 4.5, c.y - 4.5, 9.0, 9.0)).stroke();
        return;
    }
    if n.is_wc || n.preview == Some(Preview::WcDestination) {
        NSColor::systemBlueColor().setFill();
        NSBezierPath::bezierPathWithOvalInRect(rect(c.x - 5.8, c.y - 5.8, 11.6, 11.6)).fill();
        return;
    }
    if matches!(
        n.preview,
        Some(Preview::New | Preview::SquashTarget | Preview::BookmarkNew)
    ) {
        NSColor::systemGreenColor().setStroke();
        let ring = NSBezierPath::bezierPathWithOvalInRect(rect(c.x - 5.2, c.y - 5.2, 10.4, 10.4));
        ring.setLineWidth(2.4);
        ring.stroke();
        return;
    }
    if matches!(n.preview, Some(Preview::Moved | Preview::MovedDescendant)) {
        NSColor::systemCyanColor().setFill();
        NSBezierPath::bezierPathWithOvalInRect(rect(c.x - 4.8, c.y - 4.8, 9.6, 9.6)).fill();
        return;
    }
    if n.conflict {
        NSColor::systemRedColor().setFill();
        draw_diamond(c, 5.8);
        return;
    }
    if n.immutable || n.trunk {
        NSColor::systemGreenColor().setFill();
        draw_diamond(c, 5.2);
        return;
    }
    NSColor::labelColor()
        .colorWithAlphaComponent(0.72)
        .setStroke();
    let ring = NSBezierPath::bezierPathWithOvalInRect(rect(c.x - 4.6, c.y - 4.6, 9.2, 9.2));
    ring.setLineWidth(1.7);
    ring.stroke();
    if n.truncated {
        NSColor::tertiaryLabelColor().setStroke();
        NSBezierPath::strokeLineFromPoint_toPoint(pt(c.x, c.y + 7.0), pt(c.x, c.y + 11.0));
    }
}

fn draw_diamond(c: NSPoint, r: f64) {
    let p = NSBezierPath::bezierPath();
    p.moveToPoint(pt(c.x, c.y - r));
    p.lineToPoint(pt(c.x + r, c.y));
    p.lineToPoint(pt(c.x, c.y + r));
    p.lineToPoint(pt(c.x - r, c.y));
    p.closePath();
    p.fill();
}
