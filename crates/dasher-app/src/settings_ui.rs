//! The settings bar and the output (composed text) bar.

use eframe::egui::{self, Color32, RichText};

use crate::app::DasherApp;

impl DasherApp {
    pub fn settings_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let pause_label = if self.paused {
                "▶ resume"
            } else {
                "⏸ pause"
            };
            if ui
                .button(pause_label)
                .on_hover_text("Space toggles too")
                .clicked()
            {
                self.paused = !self.paused;
            }

            ui.add(
                egui::Slider::new(&mut self.params.speed, 0.2..=4.0)
                    .text("speed")
                    .fixed_decimals(1),
            );

            ui.separator();

            if ui
                .button("⎌ undo")
                .on_hover_text("Backspace, or steer left of the crosshair")
                .clicked()
            {
                self.undo();
            }
            if ui.button("📋 copy").clicked() {
                ui.ctx().copy_text(self.editor.output.clone());
            }
            if ui.button("🗑 clear text").clicked() {
                self.clear_output();
            }

            ui.separator();

            if ui
                .button("reset word history")
                .on_hover_text(
                    self.usage
                        .path()
                        .map(|p| format!("clears usage counts in {}", p.display()))
                        .unwrap_or_else(|| "clears in-memory usage counts".to_string()),
                )
                .clicked()
            {
                self.reset_history();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(
                        "steer right of the line to zoom in · left to undo · click works too",
                    )
                    .size(11.0)
                    .color(Color32::from_gray(120)),
                );
            });
        });
    }

    pub fn output_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("▍").color(Color32::from_gray(90)));
            let mut text = egui::text::LayoutJob::default();
            text.append(
                &self.editor.output,
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::monospace(20.0),
                    color: Color32::from_gray(235),
                    ..Default::default()
                },
            );
            let composing = self.editor.composing();
            if !composing.is_empty() {
                text.append(
                    composing,
                    0.0,
                    egui::TextFormat {
                        font_id: egui::FontId::monospace(20.0),
                        color: Color32::from_rgb(255, 205, 80),
                        ..Default::default()
                    },
                );
            }
            if self.editor.output.is_empty() && composing.is_empty() {
                text.append(
                    "steer into a letter to start writing…",
                    0.0,
                    egui::TextFormat {
                        font_id: egui::FontId::monospace(20.0),
                        color: Color32::from_gray(90),
                        ..Default::default()
                    },
                );
            }
            ui.label(text);
        });
        ui.add_space(2.0);
    }
}
