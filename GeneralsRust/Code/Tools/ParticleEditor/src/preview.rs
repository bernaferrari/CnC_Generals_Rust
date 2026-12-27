//! Preview Module
//!
//! Handles real-time particle system preview and rendering.

use crate::particles::{Coord3D, ParticleSystem};
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke};

/// Particle preview system
#[derive(Debug, Clone)]
pub struct ParticlePreview {
    pub is_enabled: bool,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub camera_distance: f32,
    pub camera_rotation: f32,
    pub show_grid: bool,
    pub show_axes: bool,
}

impl ParticlePreview {
    pub fn new() -> Self {
        Self {
            is_enabled: true,
            viewport_width: 800,
            viewport_height: 600,
            camera_distance: 10.0,
            camera_rotation: 0.0,
            show_grid: true,
            show_axes: true,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, system: Option<&ParticleSystem>, current_time: f32) {
        if !self.is_enabled {
            return;
        }
        ui.group(|ui| {
            if let Some(system) = system {
                // Preview controls
                ui.horizontal(|ui| {
                    ui.label("Camera Distance:");
                    ui.add(egui::Slider::new(&mut self.camera_distance, 1.0..=50.0));
                });

                ui.horizontal(|ui| {
                    ui.label("Camera Rotation:");
                    ui.add(egui::Slider::new(&mut self.camera_rotation, 0.0..=360.0).suffix("°"));
                });

                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.show_grid, "Show Grid");
                    ui.checkbox(&mut self.show_axes, "Show Axes");
                });

                ui.separator();

                // System info
                ui.label(format!("System: {}", system.info.name));
                ui.label(format!("Particles: {}", system.particles.len()));
                ui.label(format!("Time: {:.2}s", current_time));
                ui.label(format!("Active: {}", system.is_active));

                ui.separator();

                // Preview viewport
                let preview_size =
                    egui::vec2(ui.available_width(), ui.available_height().max(300.0));

                let (response, painter) =
                    ui.allocate_painter(preview_size, egui::Sense::click_and_drag());

                let rect = response.rect;
                self.viewport_width = rect.width() as u32;
                self.viewport_height = rect.height() as u32;

                // Draw viewport background
                painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(20, 20, 25));

                self.draw_scene(&painter, rect, system);

                // Handle camera controls
                if response.dragged() {
                    let delta = response.drag_delta();
                    self.camera_rotation = (self.camera_rotation + delta.x * 0.5).rem_euclid(360.);
                    self.camera_distance = (self.camera_distance - delta.y * 0.1).clamp(1.0, 50.0);
                }

                if response.hovered() {
                    ui.ctx().input(|i| {
                        let scroll_delta = i.smooth_scroll_delta;
                        self.camera_distance -= scroll_delta.y * 0.1;
                        self.camera_distance = self.camera_distance.clamp(1.0, 50.0);
                    });
                }
            } else {
                ui.label("No particle system loaded");
                ui.allocate_space(egui::vec2(ui.available_width(), 300.0));
            }
        });
    }

    // Generals uses Z up. Project the grid, axes and particles through one
    // orthographic camera with a fixed elevation and an adjustable azimuth.
    fn project(&self, center: Pos2, p: Coord3D) -> Pos2 {
        let (sin, cos) = self.camera_rotation.to_radians().sin_cos();
        let across = cos * p.x - sin * p.y;
        let depth = sin * p.x + cos * p.y;
        center + egui::vec2(across, depth * 0.5 - p.z * 0.866_025_4) * (100. / self.camera_distance)
    }

    fn draw_scene(&self, painter: &Painter, rect: Rect, system: &ParticleSystem) {
        let point = |x, y, z| self.project(rect.center(), Coord3D { x, y, z });
        if self.show_grid {
            for i in -10..=10 {
                let d = i as f32 * 2.;
                let stroke = Stroke::new(0.5, Color32::from_gray(50));
                painter.line_segment([point(d, -20., 0.), point(d, 20., 0.)], stroke);
                painter.line_segment([point(-20., d, 0.), point(20., d, 0.)], stroke);
            }
        }
        if self.show_axes {
            for (end, name, color) in [
                (point(5., 0., 0.), "X", Color32::RED),
                (point(0., 5., 0.), "Y", Color32::GREEN),
                (point(0., 0., 5.), "Z", Color32::LIGHT_BLUE),
            ] {
                painter.line_segment([rect.center(), end], Stroke::new(2., color));
                painter.text(
                    end,
                    egui::Align2::LEFT_BOTTOM,
                    name,
                    egui::FontId::proportional(12.),
                    color,
                );
            }
        }
        for particle in &system.particles {
            let pos = self.project(rect.center(), particle.info.pos);
            let radius = particle.info.size * 50. / self.camera_distance;
            if particle.is_culled || !pos.is_finite() || !radius.is_finite() || radius <= 0. {
                continue;
            }
            let color = particle.current_color;
            painter.circle_filled(
                pos,
                radius.max(1.),
                Color32::from_rgba_unmultiplied(
                    (color.red * 255.) as u8,
                    (color.green * 255.) as u8,
                    (color.blue * 255.) as u8,
                    (particle.current_alpha * 255.) as u8,
                ),
            );
        }
    }
}

#[test]
fn presentation_regression_particle_projection_tracks_z_and_camera_rotation() {
    let mut preview = ParticlePreview::new();
    let center = Pos2::ZERO;
    let x = Coord3D {
        x: 1.,
        ..Default::default()
    };
    let z = Coord3D {
        z: 1.,
        ..Default::default()
    };
    assert!(preview.project(center, z).y < 0.);
    assert!(preview.project(center, x).x > 0.);
    preview.camera_rotation = 90.;
    assert!(preview.project(center, x).x.abs() < 0.001);
    assert!(preview.project(center, x).y > 0.);
}

impl Default for ParticlePreview {
    fn default() -> Self {
        Self::new()
    }
}
