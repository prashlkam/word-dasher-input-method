//! Pointer abstraction: mouse hover by default, arrow-key steering as an
//! accessibility fallback. Both yield a canvas-fraction position.

use eframe::egui;

/// Fraction of the canvas the keyboard pointer crosses per second.
const KEY_SPEED: f32 = 0.55;

pub struct PointerState {
    /// Virtual pointer position as canvas fractions.
    virt: egui::Vec2,
    /// True while the arrow keys are driving (mouse movement takes over).
    keyboard_active: bool,
}

impl Default for PointerState {
    fn default() -> Self {
        Self {
            virt: egui::vec2(0.5, 0.5),
            keyboard_active: false,
        }
    }
}

impl PointerState {
    /// Resolve the steering position for this frame, if any.
    pub fn resolve(&mut self, ui: &egui::Ui, rect: egui::Rect, dt: f32) -> Option<(f64, f64)> {
        let (arrows, mouse_moved, hover) = ui.input(|i| {
            let dir = egui::vec2(
                (i.key_down(egui::Key::ArrowRight) as i8 - i.key_down(egui::Key::ArrowLeft) as i8)
                    as f32,
                (i.key_down(egui::Key::ArrowDown) as i8 - i.key_down(egui::Key::ArrowUp) as i8)
                    as f32,
            );
            (dir, i.pointer.delta().length() > 0.0, i.pointer.hover_pos())
        });

        if arrows != egui::Vec2::ZERO {
            self.keyboard_active = true;
        }
        let mouse_frac = hover.filter(|p| rect.contains(*p)).map(|p| {
            egui::vec2(
                (p.x - rect.left()) / rect.width(),
                (p.y - rect.top()) / rect.height(),
            )
        });
        if mouse_moved && mouse_frac.is_some() {
            self.keyboard_active = false;
        }

        if self.keyboard_active {
            self.virt += arrows * KEY_SPEED * dt;
            self.virt = self.virt.clamp(egui::vec2(0.0, 0.0), egui::vec2(1.0, 1.0));
            Some((self.virt.x as f64, self.virt.y as f64))
        } else {
            // Sync the virtual pointer so keyboard takeover starts where the
            // mouse left off.
            if let Some(f) = mouse_frac {
                self.virt = f;
            }
            mouse_frac.map(|f| (f.x as f64, f.y as f64))
        }
    }

    pub fn keyboard_active(&self) -> bool {
        self.keyboard_active
    }

    pub fn virt(&self) -> egui::Vec2 {
        self.virt
    }
}
