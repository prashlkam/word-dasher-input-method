//! The eframe application: owns the core state, runs the frame loop, and
//! glues pointer input → dynamics → editor commits.

use std::ops::Range;
use std::time::Duration;

use dasher_core::model::{stage1_candidates, stage2_candidates};
use dasher_core::{
    dynamics, layout, Candidate, DynamicsParams, Editor, Stage, StepOutcome, Trie, UsageStore, View,
};
use eframe::egui;

use crate::canvas;
use crate::input::PointerState;

/// Bundled lexicon, embedded at build time.
const WORDS_EN: &str = include_str!("../../../assets/words_en.txt");

/// Minimum box fraction — small enough for ~45 candidates, large enough to steer.
const MIN_FRAC: f64 = 0.004;
/// Seconds between zoom-out undo triggers.
const UNDO_COOLDOWN: f32 = 0.45;

pub struct DasherApp {
    trie: Trie,
    pub usage: UsageStore,
    pub editor: Editor,
    pub view: View,
    pub params: DynamicsParams,
    pub paused: bool,
    pub candidates: Vec<Candidate>,
    pub ranges: Vec<Range<f64>>,
    total_pages: usize,
    undo_cooldown: f32,
    pointer: PointerState,
}

impl DasherApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let trie = Trie::from_tsv(WORDS_EN);
        log::info!("lexicon loaded: {} words", trie.len());

        let usage = match directories::ProjectDirs::from("", "", "word-dasher") {
            Some(dirs) => UsageStore::load(dirs.data_dir().join("usage.json")),
            None => {
                log::warn!("no data directory available; usage counts won't persist");
                UsageStore::in_memory()
            }
        };

        let mut app = Self {
            trie,
            usage,
            editor: Editor::new(),
            view: View::new(),
            params: DynamicsParams::default(),
            paused: true, // start paused so the world doesn't fly off instantly
            candidates: Vec::new(),
            ranges: Vec::new(),
            total_pages: 1,
            undo_cooldown: 0.0,
            pointer: PointerState::default(),
        };
        app.rebuild();
        app
    }

    /// Regenerate candidates + layout after any state change.
    fn rebuild(&mut self) {
        let (candidates, pages) = match self.editor.stage() {
            Stage::Letters => (stage1_candidates(), 1),
            Stage::Words { prefix } => {
                stage2_candidates(prefix, &self.trie, &self.usage, self.editor.page)
            }
        };
        let weights: Vec<f64> = candidates.iter().map(|c| c.weight).collect();
        self.ranges = layout::layout(&weights, MIN_FRAC);
        self.candidates = candidates;
        self.total_pages = pages;
    }

    fn commit(&mut self, idx: usize) {
        let kind = self.candidates[idx].kind.clone();
        self.editor.apply(&kind, &mut self.usage, self.total_pages);
        self.view.reset();
        self.rebuild();
    }

    pub fn undo(&mut self) {
        self.editor.undo(&mut self.usage);
        self.view.reset();
        self.rebuild();
    }

    pub fn clear_output(&mut self) {
        self.editor = Editor::new();
        self.view.reset();
        self.rebuild();
    }

    pub fn reset_history(&mut self) {
        self.usage.reset();
        self.rebuild();
    }
}

impl eframe::App for DasherApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.1);
        self.undo_cooldown = (self.undo_cooldown - dt).max(0.0);

        if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
            self.paused = !self.paused;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Backspace)) {
            self.undo();
        }

        egui::TopBottomPanel::top("settings").show(ctx, |ui| {
            self.settings_bar(ui);
        });
        egui::TopBottomPanel::top("output").show(ctx, |ui| {
            self.output_bar(ui);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let out = canvas::draw(
                ui,
                &self.candidates,
                &self.ranges,
                &self.view,
                &self.params,
                &mut self.pointer,
                self.paused,
                dt,
            );

            // Click = direct selection (always works, even while paused).
            if let Some(idx) = out.clicked {
                self.commit(idx);
            } else if !self.paused {
                if let Some((px, py)) = out.pointer {
                    match dynamics::step(
                        &mut self.view,
                        &self.ranges,
                        px,
                        py,
                        dt as f64,
                        &self.params,
                    ) {
                        StepOutcome::None => {}
                        StepOutcome::Commit(idx) => self.commit(idx),
                        StepOutcome::ZoomedOutRoot => {
                            if self.undo_cooldown <= 0.0 && self.editor.can_undo() {
                                self.undo();
                                self.undo_cooldown = UNDO_COOLDOWN;
                            }
                        }
                    }
                }
            }
        });

        self.usage.save_if_quiet(Duration::from_secs(2));
        // The world moves every frame while unpaused; keep repainting.
        ctx.request_repaint();
    }
}

impl Drop for DasherApp {
    fn drop(&mut self) {
        if self.usage.is_dirty() {
            if let Err(e) = self.usage.save() {
                log::warn!("failed to save usage store on exit: {e}");
            }
        }
    }
}
