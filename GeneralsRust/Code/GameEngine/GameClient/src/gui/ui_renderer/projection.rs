//! Presentation overlay retention, screen-HUD isolation, and host window
//! projection for `UIRenderer`.

use std::collections::HashMap;
use std::sync::Arc;

use wgpu::TextureView;

use super::draw::{QueuedUiDraw, UIFrameBuffers};
use super::{
    TextLayout, UIBlendMode, UIRect, UIRenderer, UIVertex, WindowImage, WindowOutput, WindowPaint,
};

#[derive(Default)]
pub(super) struct WindowProjection {
    pub(super) start: Option<usize>,
    pub(super) controls: Vec<(usize, i32)>,
    pub(super) images: Vec<(usize, WindowImage)>,
    pub(super) defer_images: bool,
    pub(super) labels: Vec<(usize, TextLayout, Box<str>, bool)>,
    pub(super) video: HashMap<TextureView, (u32, u32, Vec<u8>)>,
}

/// Screen-space InGameUI::postDraw output belongs to the last client update.
/// Retain it between faster host repaints without rerunning the HUD clock.
#[derive(Default)]
pub(super) struct ScreenHud {
    pub(super) world_epoch: u64,
    pub(super) buffers: UIFrameBuffers,
    pub(super) projection: WindowProjection,
}

impl WindowImage {
    fn vertices(&self) -> [UIVertex; 4] {
        let UIRect {
            x,
            y,
            width,
            height,
        } = self.rect;
        let uv = self.uv;
        let (u, v, r, b) = (uv.x, uv.y, uv.x + uv.width, uv.y + uv.height);
        let coords = if self.rotated {
            [[r, v], [r, b], [u, b], [u, v]]
        } else {
            [[u, v], [r, v], [r, b], [u, b]]
        };
        let points = [
            [x, y],
            [x + width, y],
            [x + width, y + height],
            [x, y + height],
        ];
        std::array::from_fn(|i| UIVertex {
            position: [points[i][0], points[i][1], 0.0],
            tex_coord: coords[i],
            color: self.color,
        })
    }
}

impl UIRenderer {
    /// Main can present the same Client postDraw several times. Retire even
    /// an empty replacement so completed buildings immediately lose the label.
    /// Only swap queued data, leaving the GPU upload scratch on the renderer.
    pub(crate) fn finish_client_presentation(&mut self) {
        self.clear_client_presentation();
        let src = &mut self.frame_buffers;
        let dst = &mut self.presentation;
        std::mem::swap(&mut dst.construction, &mut src.construction);
        std::mem::swap(&mut dst.queued_vertices, &mut src.queued_vertices);
        std::mem::swap(&mut dst.queued_indices, &mut src.queued_indices);
        std::mem::swap(&mut dst.queued_draws, &mut src.queued_draws);
        std::mem::swap(&mut dst.draw_commands, &mut src.draw_commands);
    }

    pub(crate) fn clear_client_presentation(&mut self) {
        if !self.presentation.queued_draws.is_empty() {
            // Retained glyph quads address atlas pages. Age them only when
            // their last possible repaint is over, even at 120+ Hz.
            self.text_atlas.end_frame();
        }
        self.presentation.clear_all();
    }

    /// Replay the completed Client batch before the per-present windows,
    /// cursor and display layers. Sorting and GPUI projection mutate only
    /// the working copy, never the saved command order or texture handles.
    pub fn begin_presentation_overlay_frame(&mut self) {
        self.begin_overlay_frame();
        let src = &self.presentation;
        let dst = &mut self.frame_buffers;
        let vertex_base = dst.queued_vertices.len() as u32;
        let index_base = dst.queued_indices.len() as u32;
        let draw_base = dst.queued_draws.len();
        dst.construction
            .extend(src.construction.iter().cloned().map(|mut label| {
                label.first_draw += draw_base;
                label
            }));
        dst.queued_vertices.extend_from_slice(&src.queued_vertices);
        dst.queued_indices
            .extend(src.queued_indices.iter().map(|i| i + vertex_base));
        dst.queued_draws
            .extend(src.queued_draws.iter().cloned().map(|mut draw| {
                draw.index_start += index_base;
                draw
            }));
        dst.draw_commands.extend_from_slice(&src.draw_commands);
    }

    /// Enable projection for exactly this host and world. The default path
    /// queues the same calls on the normal WGPU frame.
    pub fn set_screen_hud_projection(&mut self, world_epoch: Option<u64>) {
        if self.screen_hud.as_ref().map(|hud| hud.world_epoch) != world_epoch {
            // A render-only wake may be the first frame after Ctrl+Shift+H.
            // The classic batch includes screen text that GPUI now owns.
            self.clear_client_presentation();
            self.screen_hud = world_epoch.map(|world_epoch| {
                Box::new(ScreenHud {
                    world_epoch,
                    ..Default::default()
                })
            });
        }
    }

    /// Use the regular clipped text and quad paths, but isolate the HUD from
    /// adjacent world-space selection, floating text and animation commands.
    pub(crate) fn paint_screen_hud(&mut self, paint: impl FnOnce(&mut Self)) {
        let Some(mut hud) = self.screen_hud.take() else {
            return paint(self);
        };
        hud.buffers.clear_all();
        hud.projection.labels.clear();
        hud.projection.video.clear();
        std::mem::swap(&mut self.frame_buffers, &mut hud.buffers);
        std::mem::swap(&mut self.projection, &mut hud.projection);
        self.begin_window_projection();
        self.projection.defer_images = false;
        paint(self);
        std::mem::swap(&mut self.projection, &mut hud.projection);
        std::mem::swap(&mut self.frame_buffers, &mut hud.buffers);
        self.screen_hud = Some(hud);
    }

    /// Begin the subsequent winRepaint commands for the UI host.
    /// Earlier scene annotations and world-space effects stay on WGPU.
    pub fn begin_window_projection(&mut self) {
        self.projection.start = Some(self.frame_buffers.queued_draws.len());
        self.projection.defer_images = true;
        self.projection.controls.clear();
        self.projection.images.clear();
    }

    /// Reserve the original draw position so even a rejected sprite keeps its
    /// scissor and relative order. Only rejected sprites need GPU geometry.
    pub(crate) fn project_image(&mut self, texture: &Arc<TextureView>, image: WindowImage) -> bool {
        if self.projection.start.is_none()
            || !self.projection.defer_images
            || image.blend == UIBlendMode::Additive
            || image.rect.width <= 0.0
            || image.rect.height <= 0.0
            || image.uv.width <= 0.0
            || image.uv.height <= 0.0
        {
            return false;
        }
        let draws = &mut self.frame_buffers.queued_draws;
        if draws.len() < Self::MAX_DRAW_COMMANDS_PER_FRAME {
            let blend_mode = image.blend;
            self.projection.images.push((draws.len(), image));
            draws.push(QueuedUiDraw {
                index_start: 0,
                index_count: 0,
                texture: Some(texture.clone()),
                blend_mode,
                scissor_rect: None,
                z_order: 0.0,
            });
        }
        true
    }

    /// Consecutive controls can share a GPU command boundary. Keep their
    /// callback order, including controls before or after all ordinary draws.
    pub(crate) fn mark_projected_control(&mut self, id: i32) -> bool {
        if self.projection.start.is_none() {
            return false;
        }
        self.projection
            .controls
            .push((self.frame_buffers.queued_draws.len(), id));
        true
    }

    /// Deliver callback output in repaint order, retaining unsupported GPU
    /// resources in the original pass. Text is always owned by the host.
    pub fn project_windows(&mut self, mut accept: impl FnMut(WindowOutput<'_>) -> bool) {
        let Some(start) = self.projection.start.take() else {
            return;
        };
        if let Some(hud) = &self.screen_hud {
            // Only text and the blinking military subtitle cursor are emitted
            // in the screen-space portion of postDraw. Keep their exact order.
            let mut labels = hud.projection.labels.iter().peekable();
            for (i, draw) in hud.buffers.queued_draws.iter().enumerate() {
                let offset = draw.index_start as usize;
                let text = labels
                    .next_if(|(key, ..)| *key == i)
                    .map(|(_, layout, family, bold)| (layout, family.as_ref(), *bold));
                accept(WindowOutput::Paint(WindowPaint {
                    vertices: &hud.buffers.queued_vertices,
                    indices: &hud.buffers.queued_indices
                        [offset..offset + draw.index_count as usize],
                    texture: draw.texture.as_deref(),
                    video: None,
                    text,
                    blend: draw.blend_mode,
                    clip: draw.scissor_rect,
                }));
            }
        }
        let buffers = &mut self.frame_buffers;
        let mut labels = self.projection.labels.iter().peekable();
        let mut controls = self.projection.controls.iter().copied().peekable();
        let mut index = 0;
        let mut images = self.projection.images.iter().peekable();
        buffers.queued_draws.retain_mut(|draw| {
            let i = index;
            index += 1;
            if i < start {
                return true;
            }
            while let Some((_, id)) = controls.next_if(|(key, _)| *key == i) {
                accept(WindowOutput::Control(id));
            }
            if let Some((_, image)) = images.next_if(|(key, _)| *key == i) {
                let texture = draw
                    .texture
                    .as_deref()
                    .expect("projected image has a texture");
                if accept(WindowOutput::Image(image, texture, draw.scissor_rect))
                    || !Self::vertex_budget_allows(buffers.queued_vertices.len(), 4)
                {
                    return false;
                }
                let base = buffers.queued_vertices.len() as u32;
                draw.index_start = buffers.queued_indices.len() as u32;
                draw.index_count = 6;
                buffers.queued_vertices.extend(image.vertices());
                buffers
                    .queued_indices
                    .extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
                return true;
            }
            let text = labels
                .next_if(|(key, ..)| *key == i)
                .map(|(_, layout, family, bold)| (layout, family.as_ref(), *bold));
            let texture = draw
                .texture
                .as_deref()
                .filter(|view| *view != self.default_texture.as_ref());
            let video = texture
                .and_then(|view| self.projection.video.get(view))
                .map(|(w, h, data)| (*w, *h, data.as_slice()));
            let offset = draw.index_start as usize;
            !accept(WindowOutput::Paint(WindowPaint {
                vertices: &buffers.queued_vertices,
                indices: &buffers.queued_indices[offset..offset + draw.index_count as usize],
                texture,
                video,
                text,
                blend: draw.blend_mode,
                clip: draw.scissor_rect,
            })) && text.is_none()
        });
        for (_, id) in controls {
            accept(WindowOutput::Control(id));
        }
    }
}
