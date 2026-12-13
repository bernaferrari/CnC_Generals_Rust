//! Construction labels belong to the world pass in both WND and GPUI.
//! Preserve their postDraw ordering, but shape text only when the actual
//! attachment size is known, including the first frame after a monitor move.
use super::*;
use std::hash::{Hash, Hasher};

#[derive(Clone)]
pub(super) struct Label {
    pub(super) first_draw: usize,
    center: Vec2,
    text: Arc<str>,
}

impl UIRenderer {
    /// Apply before rasterization so the glyph atlas retains native pixels.
    pub fn set_construction_text_scale(&mut self, scale: f32) {
        self.construction_text_scale = scale.clamp(1., 1.5);
    }

    pub(crate) fn draw_construction_label(&mut self, center: Vec2, text: &str) {
        let first_draw = self.frame_buffers.queued_draws.len();
        if text.is_empty()
            || first_draw + 2 > Self::MAX_DRAW_COMMANDS_PER_FRAME
            || !Self::vertex_budget_allows(self.frame_buffers.queued_vertices.len(), 8)
        {
            return;
        }
        // Reserve shadow and foreground before the window projection starts.
        for _ in 0..2 {
            self.draw_rect(UIRect::new(0., 0., 0., 0.), [0.; 4], 0.);
        }
        self.frame_buffers.construction.push(Label {
            first_draw,
            center,
            text: text.into(),
        });
    }

    pub(super) fn prepare_construction_labels(&mut self, target: (u32, u32)) {
        if self.frame_buffers.construction.is_empty() {
            return;
        }
        let density = Vec2::new(
            target.0 as f32 / self.screen_size.0.max(1) as f32,
            target.1 as f32 / self.screen_size.1.max(1) as f32,
        );
        let mut labels = std::mem::take(&mut self.frame_buffers.construction);
        for label in labels.drain(..) {
            let Some(slot) = self.construction_ink(&label.text, density.y * self.construction_text_scale) else {
                continue;
            };
            let uv = slot.uv.unwrap_or(UIRect::new(0., 0., 1., 1.));
            let origin = (label.center * density).round() + Vec2::new(slot.quad.x, slot.quad.y);
            let size = Vec2::new(slot.quad.width, slot.quad.height * 0.5);
            for layer in 0..2 {
                let buffers = &mut self.frame_buffers;
                let draw = &mut buffers.queued_draws[label.first_draw + layer];
                draw.texture = Some(slot.texture.clone());
                let base = buffers.queued_indices[draw.index_start as usize] as usize;
                for (vertex, corner) in buffers.queued_vertices[base..base + 4].iter_mut().zip([
                    Vec2::ZERO,
                    Vec2::X,
                    Vec2::ONE,
                    Vec2::Y,
                ]) {
                    let p = (origin + size * corner) / density;
                    vertex.position = [p.x, p.y, 0.];
                    vertex.tex_coord = [
                        uv.x + uv.width * corner.x,
                        uv.y + uv.height * 0.5 * (layer as f32 + corner.y),
                    ];
                    vertex.color = [1.; 4];
                }
            }
        }
        self.frame_buffers.construction = labels;
    }

    fn construction_ink(&mut self, text: &str, density: f32) -> Option<text_atlas::TextAtlasEntry> {
        let em = super::super::font::font_pixel_size(10) as f32 * density.clamp(0.5, 4.);
        let mut key = std::collections::hash_map::DefaultHasher::new();
        ("construction", text, em.to_bits()).hash(&mut key);
        let key = key.finish();
        if let Some(entry) = self.text_atlas.get(key) {
            return Some(entry);
        }
        let attrs = Attrs::new()
            .family(Family::Name("Arial"))
            .weight(if density >= 1.5 {
                Weight::BOLD
            } else {
                Weight::NORMAL
            });
        let raster = self
            .font_runtime
            .get_mut()
            .expect("UIRenderer font runtime poisoned")
            .raster_text(
                text,
                &attrs,
                Metrics::new(em, em * 1.2),
                (2048, (em * 1.2).ceil() as u32),
                Wrap::None,
                TextColor::rgba(255, 255, 255, 255),
            );
        if raster.pixels.is_empty() {
            return None;
        }
        // Pack both masks together. Keep only ink and its outline instead of
        // caching a screen-wide strip for every percentage and screen width.
        let [left, top, right, bottom] = raster.ink_bounds;
        let radius = (em / 16.).round().max(1.) as i32;
        let pad = radius + 1;
        let width = right - left + 1 + 2 * pad;
        let height = bottom - top + 1 + 2 * pad;
        let quad = UIRect::new(
            (left - pad - raster.logical_size.0 / 2) as f32,
            (top - pad) as f32,
            width as f32,
            (height * 2) as f32,
        );
        let mut pixels = vec![0u8; (width * height * 8) as usize];
        let index = |x: i32, y: i32| ((y * width + x) * 4) as usize;
        for (x, y, src) in raster.pixels {
            let (x, y) = (x - left + pad, y - top + pad);
            let i = index(x, y + height);
            composite_glyph_pixel(&mut pixels[i..i + 4], src);
            // Fine dark contour and a slightly deeper baseline shadow,
            // with no opaque background over the construction animation.
            for dy in -radius..=radius + 1 {
                for dx in -radius..=radius {
                    if dx * dx + dy * dy > radius * radius + 1 && (dy <= 0 || dx.abs() >= radius) {
                        continue;
                    }
                    let i = index(x + dx, y + dy) + 3;
                    let opacity = if dy > 0 { 0.9 } else { 0.68 };
                    pixels[i] = pixels[i].max((src[3] as f32 * opacity) as u8);
                }
            }
        }
        let upload = UiTextureUpload {
            device: &self.device,
            queue: &self.queue,
            default_texture: &self.default_texture,
        };
        Some(self.text_atlas.insert(
            &self.device,
            &self.queue,
            key,
            quad,
            &pixels,
            |width, height, pixels| upload.create_rgba(width, height, pixels),
        ))
    }
}
