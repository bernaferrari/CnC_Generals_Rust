//! Draw an already-prepared batch without advancing the world or the animation clock.
//! W3DView.cpp1560–1574 redraws the locked drawable without another scene update.
use super::*;
use crate::rendering::frame_graph::FrameGraphNode;
use crate::rendering::mesh_system::MeshClass;

impl Renderer {
    /// Y-up world reflection and clip-space winding correction shared by
    /// the mesh and particle passes. water_sea.wgsl reverses the clip flip.
    pub fn sea_mirror_transforms(level: f32) -> (glam::Mat4, glam::Mat4) {
        use glam::{Mat4, Vec3};
        let flip = Mat4::from_scale(Vec3::new(1., -1., 1.));
        (Mat4::from_translation(Vec3::Y * (2. * level)) * flip, flip)
    }

    /// Composite a caller-owned batch using the receiving renderer's current
    /// camera and lighting. Existing color and depth are loaded; animation,
    /// frame queues, shadows, and the frame arena are not advanced or reset.
    ///
    /// Call only within the current engine-frame callback, after its filter and
    /// camera continuation. The caller prepares geometry once and decides which
    /// objects must be excluded from the preceding scene pass.
    pub fn render_mesh_batch_into_frame(
        &mut self,
        frame: &mut ww3d_engine::RenderFrame,
        meshes: &[Arc<MeshClass>],
    ) -> RendererResult<()> {
        if meshes.is_empty() {
            return Ok(());
        }
        self.record_mesh_batch(frame, meshes, None)
    }

    /// W3DWater.cpp:1411–1485. Render the receiving scene into the sea's
    /// private full-viewport target, even for an empty batch (clear stale
    /// objects). This never replaces the main camera or consumes its queues.
    pub fn render_sea_mirror(
        &mut self,
        frame: &mut ww3d_engine::RenderFrame,
        meshes: &[Arc<MeshClass>],
        level: f32,
        color: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) -> RendererResult<()> {
        self.record_mesh_batch(frame, meshes, Some((level, color, depth)))
    }

    fn record_mesh_batch(
        &mut self,
        frame: &mut ww3d_engine::RenderFrame,
        meshes: &[Arc<MeshClass>],
        mirror: Option<(f32, &wgpu::TextureView, &wgpu::TextureView)>,
    ) -> RendererResult<()> {
        let mut info = self.build_render_info()?;
        info.time = self.animation_coordinator.clock().elapsed_seconds();
        info.frame_count = self.animation_coordinator.frame_number() as u64;
        if let Some((level, _, _)) = mirror {
            // In the Y-up host, reflecting the view across y = level is
            // equivalent to reflecting the C++ camera basis and position.
            // Negate clip Y too, keeping the cached materials' culling intact.
            // water_sea.wgsl undoes the clip-space flip when sampling.
            use glam::Vec2;
            let (reflection, flip) = Self::sea_mirror_transforms(level);
            let camera = Arc::make_mut(&mut info.camera);
            let view = camera.get_view_matrix();
            let projection = camera.get_projection_matrix();
            camera.set_view_matrix(view * reflection);
            camera.set_projection_matrix(flip * projection);
            camera.set_viewport(Vec2::ZERO, Vec2::ONE);
            info.viewport = *camera.get_viewport();
            info.time = frame.timing.total_seconds();
            info.frame_count = frame.timing.frame_number;
        }
        let mut batch = FrameGraphNode::new(FrameGraphPass::Custom(0));
        batch.set_context(FrameGraphPassContext::from_render_info(
            FrameGraphPass::Custom(0),
            &info,
        ));
        batch.submit_scene_batch(meshes, |model| self.register_mesh(Arc::clone(model)))?;
        let prepared = batch.prepare(info.camera.get_position());
        let mut translucent = prepared.combined_translucent();
        translucent.extend(prepared.decals.iter().cloned());
        let arena = self
            .frame_uniform_arenas
            .get_mut(self.frame_uniform_index)
            .ok_or_else(|| W3DError::NotInitialized("frame uniform arenas uninitialised".into()))?;
        let main_color = frame.color_view_arc();
        let main_depth = frame.depth_view_arc();
        let (color, depth, size, color_load, depth_load) = match mirror {
            Some((_, color, depth)) => (
                color, Some(depth), (color.texture().width(), color.texture().height()),
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), wgpu::LoadOp::Clear(1.0),
            ),
            None => (
                main_color.as_ref(), main_depth.as_deref(), frame.size(),
                wgpu::LoadOp::Load, wgpu::LoadOp::Load,
            ),
        };
        {
            let mut pass = frame
                .encoder()
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(if mirror.is_some() { "WW3D Sea Mirror" } else { "WW3D Post-Filter Object Batch" }),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: color,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: color_load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: depth.map(|view| {
                        wgpu::RenderPassDepthStencilAttachment {
                            view,
                            depth_ops: Some(wgpu::Operations {
                                load: depth_load,
                                store: wgpu::StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }
                    }),
                    occlusion_query_set: None,
                    timestamp_writes: None,
                    multiview_mask: None,
                });
            set_batch_viewport(&mut pass, &info.camera, size);
            self.mesh_render_manager.render_pass(
                &mut pass,
                &prepared.opaque,
                &translucent,
                &info,
                arena,
            )?;
        }
        // Sorted polygon materials submit into the existing backend sorter.
        // Flush this batch before the caller paints UI, using load attachments.
        if self.mesh_render_manager.sorted_batch_count() > 0 {
            let mut pass = frame
                .encoder()
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("WW3D Object Batch Sorting Flush"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: color,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: depth.map(|view| {
                        wgpu::RenderPassDepthStencilAttachment {
                            view,
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }
                    }),
                    occlusion_query_set: None,
                    timestamp_writes: None,
                    multiview_mask: None,
                });
            set_batch_viewport(&mut pass, &info.camera, size);
            self.mesh_render_manager.flush_sorted(&mut pass);
        }
        Ok(())
    }
}

fn set_batch_viewport(
    pass: &mut wgpu::RenderPass<'_>,
    camera: &rendering::camera_system::CameraClass,
    (width, height): (u32, u32),
) {
    if width == 0 || height == 0 {
        return;
    }
    let viewport = camera.get_viewport();
    let x = viewport.min.x * width as f32;
    let y = viewport.min.y * height as f32;
    let w = ((viewport.max.x - viewport.min.x) * width as f32).max(1.0);
    let h = ((viewport.max.y - viewport.min.y) * height as f32).max(1.0);
    pass.set_viewport(x, y, w, h, 0.0, 1.0);
    let sx = (x as u32).min(width - 1);
    let sy = (y as u32).min(height - 1);
    pass.set_scissor_rect(
        sx,
        sy,
        (w as u32).clamp(1, width - sx),
        (h as u32).clamp(1, height - sy),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::camera_system::CameraClass;
    use crate::rendering::mesh_system::MeshModelClass;
    use ww3d_core::w3d_format::{W3dTriangleStruct, W3dVectorStruct};

}
