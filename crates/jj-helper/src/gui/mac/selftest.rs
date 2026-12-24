use std::fs;
use std::time::{Duration, Instant};

use objc2_app_kit::NSApplication;

use crate::ops::Op;

use super::cmd;

impl super::Controller {
    pub fn tick_selftest(&self) {
        let mut advance = false;
        self.with_core(|c| {
            if let Some(st) = c.selftest.as_mut() {
                if st.timer.elapsed() > Duration::from_secs(150) {
                    let _ = fs::write(
                        st.dir.join("result.txt"),
                        format!("FAIL timeout at step {}\n", st.step),
                    );
                    std::process::exit(2);
                }
                let done_path = st.dir.join(format!("{}.done", st.stage_name));
                if st.ready_written
                    && (done_path.exists() || st.timer.elapsed() > Duration::from_secs(25))
                {
                    advance = true;
                }
            }
        });

        if advance {
            self.with_core(|c| {
                if let Some(st) = c.selftest.as_mut() {
                    st.step += 1;
                    st.timer = Instant::now();
                    st.ready_written = false;
                    st.substep = 0;
                }
            });
            return;
        }

        let debug_line = self.with_core(|c| {
            format!("step={} jobs={} graph_loading={} sel={:?} diff_len={} dw={} visible={} dw_text={} preview={}
",
                c.selftest.as_ref().map(|s| s.step).unwrap_or(99),
                c.jobs.len(), c.graph_loading, c.selected_id,
                c.current_diff_text.len(),
                c.diff_window.is_some(),
                c.diff_window.as_ref().map(|d| d.window.isVisible()).unwrap_or(false),
                c.diff_window.as_ref().map(|d| d.text_view.string().length()).unwrap_or(0),
                c.preview.is_some())
        });
        if let Some(dir) = self.with_core(|c| c.selftest.as_ref().map(|s| s.dir.clone())) {
            let _ = fs::write(dir.join("status.txt"), debug_line);
        }
        let (step, elapsed, mutate, initial_loaded) = self.with_core(|c| match &c.selftest {
            Some(st) => (
                st.step,
                st.timer.elapsed().as_secs_f64(),
                st.mutate,
                c.initial_loaded,
            ),
            None => (0, 0.0, false, true),
        });
        if self.with_core(|c| c.selftest.is_none()) {
            return;
        }

        if !initial_loaded {
            return;
        }

        match step {
            0 if elapsed > 2.0 => {
                self.set_appearance(cmd::APPEARANCE_DARK);
                if std::env::var_os("JJ_HELPER_GUI_SELFTEST_FAKE_PR").is_some() {
                    self.inject_test_pr_for_bookmark("feat/api");
                }
                let pick = self.with_core(|c| {
                    let mc = c.main_canvas.borrow();
                    mc.graph
                        .nodes
                        .iter()
                        .find(|n| !n.immutable && n.bookmarks.iter().any(|b| b == "feat/api"))
                        .or_else(|| {
                            mc.graph.nodes.iter().find(|n| {
                                !n.is_wc && !n.immutable && !n.bookmarks.is_empty() && !n.landed
                            })
                        })
                        .or_else(|| {
                            mc.graph
                                .nodes
                                .iter()
                                .find(|n| !n.immutable && !n.title.is_empty())
                        })
                        .or_else(|| mc.graph.nodes.iter().find(|n| !n.is_wc))
                        .map(|n| n.id.clone())
                });
                if let Some(id) = pick {
                    self.select_node(&id, false, false);
                }
                self.switch_inspector_tab(0);
                self.mark_ready("01-main-dark");
            }
            1 => {
                self.set_appearance(cmd::APPEARANCE_LIGHT);
                self.mark_ready("02-main-light");
            }
            2 => {
                self.set_appearance(cmd::APPEARANCE_DARK);
                if elapsed < 0.3 {
                    return;
                }
                self.open_rebase_preview_for_test();
                self.mark_ready("03-preview-dark");
            }
            3 => {
                self.set_appearance(cmd::APPEARANCE_LIGHT);
                self.mark_ready("04-preview-light");
            }
            4 => {
                self.set_appearance(cmd::APPEARANCE_DARK);
                self.close_preview();
                if elapsed < 0.4 {
                    return;
                }
                if !self.with_core(|c| {
                    c.diff_window
                        .as_ref()
                        .map(|d| d.window.isVisible())
                        .unwrap_or(false)
                }) {
                    self.handle_command(cmd::OPEN_DIFF_WINDOW, "", None);
                    return;
                }
                let has_text = self.with_core(|c| {
                    c.diff_window
                        .as_ref()
                        .map(|d| d.text_view.string().length() > 10)
                        .unwrap_or(false)
                });
                if has_text && elapsed > 1.2 {
                    self.mark_ready("05-diff-window");
                }
            }
            5 => {
                if !mutate {
                    self.finish_selftest("PASS\n");
                    return;
                }
                // Real end-to-end mutations on a disposable jj repository.
                self.run_mutation_selftest_step(elapsed);
            }
            _ => {}
        }
    }

    fn inject_test_pr_for_bookmark(&self, bookmark: &str) {
        use crate::github::{CheckSignal, PrInfo, PrState, Review, StackInfo};
        self.with_core(|c| {
            let node = c
                .main_canvas
                .borrow()
                .graph
                .nodes
                .iter()
                .find(|n| n.bookmarks.iter().any(|b| b == bookmark))
                .cloned();
            if let Some(n) = node {
                let pr = PrInfo {
                    number: 1234,
                    node_id: "node1234".into(),
                    title: if n.title.is_empty() {
                        "Add login endpoint".into()
                    } else {
                        n.title.clone()
                    },
                    url: "https://github.com/example/repo/pull/1234".into(),
                    body: String::new(),
                    state: PrState::Open,
                    draft: false,
                    head_ref: bookmark.into(),
                    base_ref: "feat/core".into(),
                    head_oid: n.commit_id.clone(),
                    review_decision: Some("APPROVED".into()),
                    reviews: vec![
                        Review {
                            login: "alice".into(),
                            oid: n.commit_id.clone(),
                            state: "APPROVED".into(),
                        },
                        Review {
                            login: "bob".into(),
                            oid: n.commit_id.clone(),
                            state: "COMMENTED".into(),
                        },
                    ],
                    checks: Some("SUCCESS".into()),
                    signals: vec![
                        CheckSignal {
                            name: "build / test".into(),
                            state: "SUCCESS".into(),
                        },
                        CheckSignal {
                            name: "clippy".into(),
                            state: "SUCCESS".into(),
                        },
                        CheckSignal {
                            name: "e2e-macos".into(),
                            state: "IN_PROGRESS".into(),
                        },
                    ],
                    merge_queue: None,
                    stack: Some(StackInfo {
                        number: 42,
                        size: 3,
                        position: 2,
                    }),
                };
                c.prs.insert(bookmark.to_string(), pr.clone());
                c.main_canvas
                    .borrow_mut()
                    .prs
                    .insert(bookmark.to_string(), pr);
            }
        });
    }

    fn mark_ready(&self, name: &str) {
        self.with_core(|c| {
            if let Some(st) = c.selftest.as_mut() {
                if !st.ready_written {
                    let _ = fs::write(st.dir.join(format!("{name}.ready")), b"ready");
                    st.ready_written = true;
                    st.stage_name = name.to_string();
                    st.timer = Instant::now();
                }
            }
        });
    }

    fn finish_selftest(&self, msg: &str) {
        let dir = self.with_core(|c| c.selftest.as_ref().map(|s| s.dir.clone()));
        if let Some(dir) = dir {
            let _ = fs::write(dir.join("result.txt"), msg);
            let mtm = self.mtm();
            unsafe { NSApplication::sharedApplication(mtm).terminate(None) };
        }
    }

    fn open_rebase_preview_for_test(&self) {
        let candidate = self.with_core(|c| {
            let mc = c.main_canvas.borrow();
            let a = mc
                .graph
                .nodes
                .iter()
                .find(|n| !n.immutable && !n.is_wc)
                .or_else(|| mc.graph.nodes.iter().find(|n| n.is_wc))?;
            let parent = mc
                .graph
                .edges
                .iter()
                .find(|e| e.from == a.id)
                .map(|e| e.to.clone());
            let target = mc
                .graph
                .nodes
                .iter()
                .enumerate()
                .skip(2)
                .find(|(_, n)| {
                    Some(&n.id) != parent.as_ref() && n.id != a.id && !n.id.contains(':')
                })
                .map(|(_, n)| n.id.clone())
                .or_else(|| {
                    mc.graph
                        .nodes
                        .iter()
                        .find(|n| {
                            n.id != a.id && Some(&n.id) != parent.as_ref() && !n.id.contains(':')
                        })
                        .map(|n| n.id.clone())
                })?;
            Some((a.id.clone(), target))
        });
        if let Some((rev, target)) = candidate {
            self.preview_op_new(Op::Rebase {
                scope: crate::ops::Scope::Source,
                placement: crate::ops::Placement::Onto,
                rev,
                target,
            });
            let ok = self.with_core(|c| {
                c.preview
                    .as_ref()
                    .and_then(|p| p.pending.as_ref())
                    .is_some()
            });
            if ok {
                return;
            }
        }
        if let Some(wc) = self.with_core(|c| c.main_canvas.borrow().graph.wc_id()) {
            self.preview_op_new(Op::New { rev: wc });
        }
    }

    fn run_mutation_selftest_step(&self, elapsed: f64) {
        let (substep, initial_count) = self.with_core(|c| {
            let st = c.selftest.as_ref().unwrap();
            (st.substep, st.initial_count)
        });
        let busy = self.with_core(|c| c.graph_loading || !c.jobs.is_empty());
        let count = self.with_core(|c| c.main_canvas.borrow().graph.nodes.len());

        if elapsed > 25.0 {
            self.finish_selftest(&format!("FAIL mutation substep {substep} timed out (count {count}, expected initial {initial_count})\n"));
            return;
        }

        match substep {
            0 => {
                let (wc, n0) = self.with_core(|c| {
                    let mc = c.main_canvas.borrow();
                    (mc.graph.wc_id(), mc.graph.nodes.len())
                });
                self.with_core(|c| {
                    if let Some(st) = c.selftest.as_mut() {
                        st.initial_count = n0;
                    }
                });
                if let Some(wc) = wc {
                    self.preview_op_new(Op::New { rev: wc });
                    let has_pending = self.with_core(|c| {
                        c.preview
                            .as_ref()
                            .map(|p| p.pending.is_some())
                            .unwrap_or(false)
                    });
                    if has_pending {
                        self.execute_preview_run();
                        self.advance_substep();
                    } else {
                        self.finish_selftest("FAIL New preview had no pending action\n");
                    }
                } else {
                    self.finish_selftest("FAIL no working copy in temp repo\n");
                }
            }
            1 if !busy && count == initial_count + 1 => {
                // Bookmark the new working copy via a previewed BookmarkSet op.
                let target = self.with_core(|c| {
                    c.main_canvas.borrow().graph.wc_id().or_else(|| {
                        c.main_canvas
                            .borrow()
                            .graph
                            .nodes
                            .first()
                            .map(|n| n.id.clone())
                    })
                });
                if let Some(target) = target {
                    self.preview_op_new(Op::BookmarkSet {
                        name: "gui-selftest".into(),
                        target,
                    });
                    self.execute_preview_run();
                    self.advance_substep();
                }
            }
            2 if !busy => {
                let has_bm = self.with_core(|c| {
                    c.main_canvas
                        .borrow()
                        .graph
                        .nodes
                        .iter()
                        .any(|n| n.bookmarks.iter().any(|b| b == "gui-selftest"))
                });
                if has_bm {
                    self.run_op_now(Op::Undo);
                    self.advance_substep();
                }
            }
            3 if !busy => {
                self.run_op_now(Op::Undo);
                self.advance_substep();
            }
            4 if !busy => {
                let has_bm = self.with_core(|c| {
                    c.main_canvas
                        .borrow()
                        .graph
                        .nodes
                        .iter()
                        .any(|n| n.bookmarks.iter().any(|b| b == "gui-selftest"))
                });
                if !has_bm && count == initial_count {
                    self.finish_selftest("PASS\n");
                } else if elapsed > 4.0 {
                    self.advance_substep();
                }
            }
            _ => {}
        }
    }

    fn advance_substep(&self) {
        self.with_core(|c| {
            if let Some(st) = c.selftest.as_mut() {
                st.substep += 1;
                st.timer = Instant::now();
            }
        });
    }
}
