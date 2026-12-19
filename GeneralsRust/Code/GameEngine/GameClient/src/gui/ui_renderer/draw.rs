//! Frame command batching, scissor handling, primitive drawing, and WGPU
//! render-pass recording for `UIRenderer`.

use std::sync::Arc;

use glam::Vec2;
use wgpu::{IndexFormat, RenderPass, TextureView};

use super::pipelines::{PipelineKind, UIInstance, UIUniforms};
use super::textures::get_or_insert_texture_bind_group;
use super::{
    RenderStats, Result, UIBlendMode, UIDrawCommand, UIRect, UIRenderer, UIVertex, construction,
};

/// Per-frame CPU-side UI command state.
///
/// The Main host updates some presentation UI (selection bars and drawable
/// icon UI) before the WGPU post-scene overlay pass starts. Those commands
/// belong to the upcoming frame, not the previous one. Keeping the frame
/// state separate makes that distinction explicit without borrowing the
/// renderer through a global/raw-pointer re-entry path.
#[derive(Debug, Clone)]
pub(super) struct QueuedUiDraw {
    pub(super) index_start: u32,
    pub(super) index_count: u32,
    pub(super) texture: Option<Arc<TextureView>>,
    pub(super) blend_mode: UIBlendMode,
    pub(super) scissor_rect: Option<UIRect>,
    pub(super) z_order: f32,
}

#[derive(Default)]
pub(super) struct UIFrameBuffers {
    pub(super) construction: Vec<construction::Label>,
    pub(super) draw_commands: Vec<UIDrawCommand>,
    pub(super) queued_draws: Vec<QueuedUiDraw>,
    pub(super) queued_vertices: Vec<UIVertex>,
    pub(super) queued_indices: Vec<u32>,
    pub(super) sorted_indices: Vec<u32>,
    pub(super) vertex_data: Vec<UIVertex>,
    pub(super) index_data: Vec<u32>,
    pub(super) instance_data: Vec<UIInstance>,
    pub(super) command_ranges: Vec<(u32, u32)>,
    pub(super) open: bool,
}

impl UIFrameBuffers {
    pub(super) fn try_push_draw_command(&mut self, command: UIDrawCommand) -> bool {
        if self.draw_commands.len() >= UIRenderer::MAX_DRAW_COMMANDS_PER_FRAME {
            return false;
        }
        self.draw_commands.push(command);
        true
    }

    #[inline]
    fn reserve_draw(
        &mut self,
        vertex_count: usize,
        index_count: u32,
        texture: Option<Arc<TextureView>>,
        blend_mode: UIBlendMode,
        z_order: f32,
    ) -> Option<u32> {
        if self.queued_draws.len() >= UIRenderer::MAX_DRAW_COMMANDS_PER_FRAME {
            return None;
        }
        if !UIRenderer::vertex_budget_allows(self.queued_vertices.len(), vertex_count) {
            return None;
        }
        let base_vertex = self.queued_vertices.len() as u32;
        let index_start = self.queued_indices.len() as u32;
        self.queued_draws.push(QueuedUiDraw {
            index_start,
            index_count,
            texture,
            blend_mode,
            scissor_rect: None,
            z_order,
        });
        Some(base_vertex)
    }

    /// Append a quad (`4` vertices, `6` pre-offset indices) directly into the
    /// persistent frame buffers with zero heap allocations.
    #[inline]
    fn push_quad(
        &mut self,
        vertices: [UIVertex; 4],
        texture: Option<Arc<TextureView>>,
        blend_mode: UIBlendMode,
        z_order: f32,
    ) {
        let Some(base_vertex) = self.reserve_draw(4, 6, texture, blend_mode, z_order) else {
            return;
        };
        self.queued_vertices.extend_from_slice(&vertices);
        self.queued_indices.extend_from_slice(&[
            base_vertex,
            base_vertex + 1,
            base_vertex + 2,
            base_vertex,
            base_vertex + 2,
            base_vertex + 3,
        ]);
    }

    /// Append a triangle (`3` vertices, `3` pre-offset indices) with zero heap allocations.
    #[inline]
    fn push_triangle(
        &mut self,
        vertices: [UIVertex; 3],
        texture: Option<Arc<TextureView>>,
        blend_mode: UIBlendMode,
        z_order: f32,
    ) {
        let Some(base_vertex) = self.reserve_draw(3, 3, texture, blend_mode, z_order) else {
            return;
        };
        self.queued_vertices.extend_from_slice(&vertices);
        self.queued_indices
            .extend_from_slice(&[base_vertex, base_vertex + 1, base_vertex + 2]);
    }

    /// Append an arbitrary mesh directly into the persistent frame buffers with zero heap allocations.
    #[allow(clippy::too_many_arguments)]
    fn push_mesh(
        &mut self,
        positions: &[[f32; 2]],
        uvs: &[[f32; 2]],
        indices: &[u32],
        color: [f32; 4],
        texture: Option<Arc<TextureView>>,
        blend_mode: UIBlendMode,
        z_order: f32,
    ) {
        let Some(base_vertex) = self.reserve_draw(
            positions.len(),
            indices.len() as u32,
            texture,
            blend_mode,
            z_order,
        ) else {
            return;
        };
        self.queued_vertices
            .extend(positions.iter().zip(uvs.iter()).map(|(pos, uv)| UIVertex {
                position: [pos[0], pos[1], z_order],
                tex_coord: *uv,
                color,
            }));
        self.queued_indices
            .extend(indices.iter().map(|&idx| base_vertex + idx));
    }

    fn clear_scratch(&mut self) {
        self.vertex_data.clear();
        self.index_data.clear();
        self.sorted_indices.clear();
        self.instance_data.clear();
        self.command_ranges.clear();
    }

    pub(super) fn clear_all(&mut self) {
        self.construction.clear();
        self.draw_commands.clear();
        self.queued_draws.clear();
        self.queued_vertices.clear();
        self.queued_indices.clear();
        self.clear_scratch();
    }

    /// Start a self-contained frame, dropping all previously queued work.
    pub(super) fn begin_fresh(&mut self) {
        self.clear_all();
        self.open = true;
    }

    /// Start Main's post-scene overlay frame.
    ///
    /// A closed frame may already contain presentation commands emitted during
    /// the update phase. Preserve those commands so the WND traversal can
    /// append to them. An already-open frame was abandoned (for example by a
    /// prior UI failure), so discard it rather than leaking stale commands.
    pub(super) fn begin_overlay(&mut self) {
        if self.open {
            self.clear_all();
        } else {
            self.clear_scratch();
        }
        self.open = true;
    }

    pub(super) fn end(&mut self) {
        self.clear_all();
        self.open = false;
    }
}

/// Diagnostic output is bounded independently for each receiving renderer.
#[derive(Default)]
pub(super) struct UiDiagnosticsState {
    empty_overlay_logs: u8,
}

impl UiDiagnosticsState {
    pub(super) fn should_log_empty_overlay(&mut self) -> bool {
        if self.empty_overlay_logs >= 5 {
            return false;
        }
        self.empty_overlay_logs += 1;
        true
    }
}

#[inline]
fn quad_vertices(rect: UIRect, tex_rect: UIRect, color: [f32; 4], z_order: f32) -> [UIVertex; 4] {
    [
        UIVertex {
            position: [rect.x, rect.y, z_order],
            tex_coord: [tex_rect.x, tex_rect.y],
            color,
        },
        UIVertex {
            position: [rect.x + rect.width, rect.y, z_order],
            tex_coord: [tex_rect.x + tex_rect.width, tex_rect.y],
            color,
        },
        UIVertex {
            position: [rect.x + rect.width, rect.y + rect.height, z_order],
            tex_coord: [tex_rect.x + tex_rect.width, tex_rect.y + tex_rect.height],
            color,
        },
        UIVertex {
            position: [rect.x, rect.y + rect.height, z_order],
            tex_coord: [tex_rect.x, tex_rect.y + tex_rect.height],
            color,
        },
    ]
}

fn absorb_legacy_draw_commands(buffers: &mut UIFrameBuffers) {
    if buffers.draw_commands.is_empty() {
        return;
    }
    let legacy = std::mem::take(&mut buffers.draw_commands);
    for command in legacy {
        if !UIRenderer::vertex_budget_allows(buffers.queued_vertices.len(), command.vertices.len())
        {
            break;
        }
        let base_vertex = buffers.queued_vertices.len() as u32;
        let index_start = buffers.queued_indices.len() as u32;
        buffers.queued_vertices.extend_from_slice(&command.vertices);
        buffers
            .queued_indices
            .extend(command.indices.iter().map(|&idx| base_vertex + idx));
        buffers.queued_draws.push(QueuedUiDraw {
            index_start,
            index_count: command.indices.len() as u32,
            texture: command.texture,
            blend_mode: command.blend_mode,
            scissor_rect: command.scissor_rect,
            z_order: command.z_order,
        });
    }
}

fn sort_queued_draws(buffers: &mut UIFrameBuffers) -> bool {
    let needs_sort = buffers
        .queued_draws
        .windows(2)
        .any(|pair| pair[0].z_order > pair[1].z_order);
    if !needs_sort {
        return false;
    }
    buffers.queued_draws.sort_by(|a, b| {
        a.z_order
            .partial_cmp(&b.z_order)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    buffers.sorted_indices.clear();
    buffers.command_ranges.clear();
    for cmd in &buffers.queued_draws {
        let start = buffers.sorted_indices.len() as u32;
        let src_start = cmd.index_start as usize;
        let src_end = src_start + cmd.index_count as usize;
        buffers
            .sorted_indices
            .extend_from_slice(&buffers.queued_indices[src_start..src_end]);
        buffers.command_ranges.push((start, cmd.index_count));
    }
    true
}

fn logical_scissor_to_pixels(
    scissor_rect: Option<UIRect>,
    screen_size: (u32, u32),
    target_size: (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    let Some(scissor) = scissor_rect else {
        return Some((0, 0, target_size.0, target_size.1));
    };
    // UI coordinates are logical; scissors are attachment pixels.
    let scale_x = target_size.0 as f32 / screen_size.0.max(1) as f32;
    let scale_y = target_size.1 as f32 / screen_size.1.max(1) as f32;
    let left = (scissor.x * scale_x).max(0.0);
    let top = (scissor.y * scale_y).max(0.0);
    let right = (scissor.x + scissor.width) * scale_x;
    let bottom = (scissor.y + scissor.height) * scale_y;
    if !(right > left && bottom > top) {
        return None;
    }
    let x0 = left.floor();
    let y0 = top.floor();
    let x1 = right.min(target_size.0 as f32).ceil();
    let y1 = bottom.min(target_size.1 as f32).ceil();
    if !(x1 > x0 && y1 > y0) {
        return None;
    }
    Some((x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32))
}

impl UIRenderer {
    /// Textured rect with an explicit blend mode (C++ `DrawImageMode`).
    pub fn draw_textured_rect_ex(
        &mut self,
        rect: UIRect,
        texture: Arc<TextureView>,
        color: [f32; 4],
        tex_rect: Option<UIRect>,
        blend_mode: UIBlendMode,
        z_order: f32,
    ) {
        let tex_rect = tex_rect.unwrap_or(UIRect::new(0.0, 0.0, 1.0, 1.0));
        let vertices = quad_vertices(rect, tex_rect, color, z_order);
        self.frame_buffers
            .push_quad(vertices, Some(texture), blend_mode, z_order);
    }

    /// Arbitrary textured mesh (C++ `Add_Tri` rotate-90 path).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_textured_mesh(
        &mut self,
        positions: &[[f32; 2]],
        uvs: &[[f32; 2]],
        indices: &[u32],
        texture: Arc<TextureView>,
        color: [f32; 4],
        blend_mode: UIBlendMode,
        z_order: f32,
    ) {
        if positions.len() != uvs.len() || positions.is_empty() {
            return;
        }
        self.frame_buffers.push_mesh(
            positions,
            uvs,
            indices,
            color,
            Some(texture),
            blend_mode,
            z_order,
        );
    }

    #[allow(dead_code)]
    fn push_draw_command(&mut self, command: UIDrawCommand) {
        let _ = self.frame_buffers.try_push_draw_command(command);
    }

    /// Add a rectangle draw command
    pub fn draw_rect(&mut self, rect: UIRect, color: [f32; 4], z_order: f32) {
        let vertices = quad_vertices(rect, UIRect::new(0.0, 0.0, 1.0, 1.0), color, z_order);
        self.frame_buffers
            .push_quad(vertices, None, UIBlendMode::Alpha, z_order);
    }

    /// Add a textured rectangle draw command
    pub fn draw_textured_rect(
        &mut self,
        rect: UIRect,
        texture: Arc<TextureView>,
        color: [f32; 4],
        tex_rect: Option<UIRect>,
        z_order: f32,
    ) {
        self.draw_textured_rect_ex(rect, texture, color, tex_rect, UIBlendMode::Alpha, z_order);
    }

    /// Draw a rectangle outline
    pub fn draw_rect_outline(
        &mut self,
        rect: UIRect,
        thickness: f32,
        color: [f32; 4],
        z_order: f32,
    ) {
        // Top edge
        self.draw_rect(
            UIRect::new(rect.x, rect.y, rect.width, thickness),
            color,
            z_order,
        );
        // Bottom edge
        self.draw_rect(
            UIRect::new(
                rect.x,
                rect.y + rect.height - thickness,
                rect.width,
                thickness,
            ),
            color,
            z_order,
        );
        // Left edge
        self.draw_rect(
            UIRect::new(rect.x, rect.y, thickness, rect.height),
            color,
            z_order,
        );
        // Right edge
        self.draw_rect(
            UIRect::new(
                rect.x + rect.width - thickness,
                rect.y,
                thickness,
                rect.height,
            ),
            color,
            z_order,
        );
    }

    /// Draw a line segment with thickness.
    pub fn draw_line(
        &mut self,
        start: Vec2,
        end: Vec2,
        thickness: f32,
        color: [f32; 4],
        z_order: f32,
    ) {
        self.draw_line_gradient(start, end, thickness, color, color, z_order);
    }

    pub fn draw_line_gradient(
        &mut self,
        start: Vec2,
        end: Vec2,
        thickness: f32,
        start_color: [f32; 4],
        end_color: [f32; 4],
        z_order: f32,
    ) {
        let dir = end - start;
        let length = dir.length();
        if length <= f32::EPSILON {
            return;
        }
        let normal = Vec2::new(-dir.y, dir.x).normalize() * (thickness * 0.5);

        let p0 = start + normal;
        let p1 = start - normal;
        let p2 = end - normal;
        let p3 = end + normal;

        let vertices = [
            UIVertex {
                position: [p0.x, p0.y, z_order],
                tex_coord: [0.0, 0.0],
                color: start_color,
            },
            UIVertex {
                position: [p1.x, p1.y, z_order],
                tex_coord: [0.0, 1.0],
                color: start_color,
            },
            UIVertex {
                position: [p2.x, p2.y, z_order],
                tex_coord: [1.0, 1.0],
                color: end_color,
            },
            UIVertex {
                position: [p3.x, p3.y, z_order],
                tex_coord: [1.0, 0.0],
                color: end_color,
            },
        ];

        self.frame_buffers.push_quad(
            vertices,
            Some(self.default_texture.clone()),
            UIBlendMode::Alpha,
            z_order,
        );
    }

    /// Draw a solid triangle.
    pub fn draw_triangle(&mut self, p0: Vec2, p1: Vec2, p2: Vec2, color: [f32; 4], z_order: f32) {
        let vertices = [
            UIVertex {
                position: [p0.x, p0.y, z_order],
                tex_coord: [0.0, 0.0],
                color,
            },
            UIVertex {
                position: [p1.x, p1.y, z_order],
                tex_coord: [0.0, 0.0],
                color,
            },
            UIVertex {
                position: [p2.x, p2.y, z_order],
                tex_coord: [0.0, 0.0],
                color,
            },
        ];

        self.frame_buffers
            .push_triangle(vertices, None, UIBlendMode::Alpha, z_order);
    }

    pub(super) fn apply_scissor_from(&mut self, first: usize, scissor: Option<UIRect>) {
        for cmd in &mut self.frame_buffers.queued_draws[first..] {
            cmd.scissor_rect = scissor;
        }
    }

    /// Draw a filled rectangle with scissor support (convenience wrapper)
    pub fn draw_rect_with_scissor(
        &mut self,
        rect: UIRect,
        color: [f32; 4],
        scissor: Option<UIRect>,
    ) -> Result<()> {
        self.draw_rect(rect, color, 0.0);
        if let Some(ref mut cmd) = self.frame_buffers.queued_draws.last_mut() {
            cmd.scissor_rect = scissor;
        }
        Ok(())
    }

    /// Draw a rectangle outline with scissor support (convenience wrapper)
    pub fn draw_rect_outline_with_scissor(
        &mut self,
        rect: UIRect,
        thickness: f32,
        color: [f32; 4],
        scissor: Option<UIRect>,
    ) -> Result<()> {
        self.draw_rect_outline(rect, thickness, color, 0.0);
        // Apply scissor to the last 4 commands (the 4 edges)
        let len = self.frame_buffers.queued_draws.len();
        if len >= 4 {
            self.apply_scissor_from(len - 4, scissor);
        }
        Ok(())
    }

    /// Render to a target matching the configured logical UI size.
    pub fn render(&mut self, render_pass: &mut RenderPass) -> Result<()> {
        self.render_with_target_size(render_pass, self.screen_size)
    }

    /// Render logical UI coordinates into the actual attachment extent in pixels.
    pub fn render_with_target_size(
        &mut self,
        render_pass: &mut RenderPass,
        target_size: (u32, u32),
    ) -> Result<()> {
        if target_size.0 == 0
            || target_size.1 == 0
            || (self.frame_buffers.queued_draws.is_empty()
                && self.frame_buffers.draw_commands.is_empty())
        {
            self.last_frame_stats = RenderStats::default();
            return Ok(());
        }
        self.prepare_construction_labels(target_size);

        let uniforms = UIUniforms {
            view_projection: self.view_projection.to_cols_array_2d(),
            screen_size: [self.screen_size.0 as f32, self.screen_size.1 as f32],
            time: self.current_time,
            _padding: 0.0,
        };
        self.queue
            .write_buffer(&self.uniform_buffer, 0, bytemuck::cast_slice(&[uniforms]));

        // Absorb any legacy UIDrawCommands pushed directly in tests.
        absorb_legacy_draw_commands(&mut self.frame_buffers);

        let mut stats = RenderStats::default();
        #[cfg(not(target_arch = "wasm32"))]
        let start_time = crate::ClientInstant::now();
        #[cfg(target_arch = "wasm32")]
        let start_time = web_time::Instant::now();

        let use_sorted_indices = sort_queued_draws(&mut self.frame_buffers);
        let required_vertices = self.frame_buffers.queued_vertices.len();
        let required_indices = if use_sorted_indices {
            self.frame_buffers.sorted_indices.len()
        } else {
            self.frame_buffers.queued_indices.len()
        };
        stats.vertices_rendered = required_vertices as u32;
        stats.triangles_rendered = (required_indices / 3) as u32;

        if required_vertices > 0
            && required_indices > 0
            && self.ensure_geometry_buffer_capacity_for(required_vertices, required_indices)
        {
            self.queue.write_buffer(
                &self.vertex_buffer,
                0,
                bytemuck::cast_slice(&self.frame_buffers.queued_vertices),
            );
            let indices_slice: &[u32] = if use_sorted_indices {
                &self.frame_buffers.sorted_indices
            } else {
                &self.frame_buffers.queued_indices
            };
            self.queue
                .write_buffer(&self.index_buffer, 0, bytemuck::cast_slice(indices_slice));

            render_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            render_pass.set_bind_group(1, &self.default_texture_bind_group, &[]);
            render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            render_pass.set_index_buffer(self.index_buffer.slice(..), IndexFormat::Uint32);

            let mut current_pipeline: Option<PipelineKind> = None;
            let mut current_texture: Option<Arc<TextureView>> = None;
            let mut current_scissor: Option<(u32, u32, u32, u32)> = None;
            // R11: consecutive commands with the same pipeline, texture and
            // scissor whose index spans are contiguous become one draw; the
            // primitives keep their order, so blending is unchanged.
            type DrawKey = (PipelineKind, usize, (u32, u32, u32, u32));
            let mut pending: Option<(DrawKey, u32, u32)> = None;
            let flush = |render_pass: &mut RenderPass,
                         pending: &mut Option<(DrawKey, u32, u32)>,
                         stats: &mut RenderStats| {
                if let Some((_, start, count)) = pending.take()
                    && count > 0
                {
                    render_pass.draw_indexed(start..start + count, 0, 0..1);
                    stats.draw_calls += 1;
                }
            };

            for (cmd_idx, command) in self.frame_buffers.queued_draws.iter().enumerate() {
                let (start, count) = if use_sorted_indices {
                    self.frame_buffers.command_ranges[cmd_idx]
                } else {
                    (command.index_start, command.index_count)
                };
                let (pipeline, pipeline_kind) = self
                    .pipelines
                    .select(command.texture.is_some(), command.blend_mode);
                let Some(scissor) =
                    logical_scissor_to_pixels(command.scissor_rect, self.screen_size, target_size)
                else {
                    continue;
                };
                let texture_key = command
                    .texture
                    .as_ref()
                    .map_or(0, |texture| Arc::as_ptr(texture) as usize);
                let key: DrawKey = (pipeline_kind, texture_key, scissor);
                if let Some((pending_key, pending_start, pending_count)) = pending.as_mut()
                    && *pending_key == key
                    && *pending_start + *pending_count == start
                {
                    *pending_count += count;
                    continue;
                }
                flush(render_pass, &mut pending, &mut stats);

                if current_pipeline != Some(pipeline_kind) {
                    render_pass.set_pipeline(pipeline);
                    current_pipeline = Some(pipeline_kind);
                }

                match &command.texture {
                    Some(texture) => {
                        let texture_changed = current_texture
                            .as_ref()
                            .is_none_or(|current| !Arc::ptr_eq(current, texture));
                        if texture_changed {
                            let texture_bind_group = get_or_insert_texture_bind_group(
                                &mut self.texture_bind_groups,
                                &self.device,
                                &self.texture_bind_group_layout,
                                &self.linear_sampler,
                                texture.as_ref(),
                            );
                            render_pass.set_bind_group(1, texture_bind_group, &[]);
                            current_texture = Some(texture.clone());
                            stats.texture_switches += 1;
                        }
                    }
                    None => {
                        if current_texture.is_some() {
                            render_pass.set_bind_group(1, &self.default_texture_bind_group, &[]);
                            current_texture = None;
                        }
                    }
                }

                if current_scissor != Some(scissor) {
                    render_pass.set_scissor_rect(scissor.0, scissor.1, scissor.2, scissor.3);
                    current_scissor = Some(scissor);
                }
                pending = Some((key, start, count));
            }
            flush(render_pass, &mut pending, &mut stats);
        }

        stats.render_time_ms = start_time.elapsed().as_secs_f32() * 1000.0;
        self.last_frame_stats = stats;

        Ok(())
    }
}
