//! Particle System Manager
//!
//! This module provides a manager class that implements the ParticleSystem trait
//! for integration with the renderer scene system.

use super::buffer::{FrameMode, RenderMode};
use super::emitter::ParticleEmitter;
use super::properties::*;
use super::sorting_renderer::{BoundingSphere, SortingRenderer};
use glam::{Mat4, Vec3};
use std::sync::Arc;
use wgpu::{Device, Queue, RenderPass};

/// Particle system manager that implements the ParticleSystem trait
#[derive(Debug)]
pub struct ParticleSystemManager {
    pub emitters: Vec<ParticleEmitter>,
    pub sorting_renderer: SortingRenderer,
    pub device: Arc<Device>,
    pub queue: Arc<Queue>,
    world_view_matrix: Mat4,
}

impl ParticleSystemManager {
    /// Create a new particle system manager
    pub fn new(device: Arc<Device>, queue: Arc<Queue>) -> Self {
        let sorting_renderer = SortingRenderer::new(device.clone(), queue.clone());

        Self {
            emitters: Vec::new(),
            sorting_renderer,
            device,
            queue,
            world_view_matrix: Mat4::IDENTITY,
        }
    }

    /// Add an emitter to the system
    pub fn add_emitter(&mut self, emitter: ParticleEmitter) {
        self.emitters.push(emitter);
    }

    /// Get the number of emitters
    pub fn emitter_count(&self) -> usize {
        self.emitters.len()
    }

}

impl super::ParticleSystem for ParticleSystemManager {
    fn update(&mut self, delta_time_ms: u32) {
        // Update particle emitters and their buffers
        for emitter in &mut self.emitters {
            emitter.update(delta_time_ms);
            if let Some(buffer) = emitter.get_buffer_mut() {
                buffer.update(delta_time_ms);
            }
        }

        // Remove completed emitters if they have auto-remove enabled
        self.emitters
            .retain(|emitter| !(emitter.is_complete() && emitter.is_remove_on_complete_enabled()));
    }

    fn emit(&mut self, transform: Mat4) {
        for emitter in &mut self.emitters {
            emitter.set_transform(transform);
        }
    }

    fn render<'pass>(&'pass mut self, _render_pass: &mut RenderPass<'pass>) {
        // Collect particle geometry for sorting
        self.collect_particle_geometry();

        // Flush sorted particle geometry
        self.sorting_renderer.flush();
    }

    fn active_particle_count(&self) -> usize {
        self.emitters
            .iter()
            .filter_map(|emitter| emitter.get_buffer().map(|buffer| buffer.get_active_count()))
            .sum()
    }

    fn sorting_enabled(&self) -> bool {
        self.sorting_renderer.is_triangle_draw_enabled()
    }

    fn enable_sorting(&mut self, enable: bool) {
        self.sorting_renderer.enable_triangle_draw(enable);
    }

    fn sorting_stats(&self) -> (usize, usize, usize) {
        (
            self.sorting_renderer.get_sorted_node_count(),
            self.sorting_renderer.get_total_polygon_count(),
            self.sorting_renderer.get_total_vertex_count(),
        )
    }
}

impl ParticleSystemManager {
    /// Collect particle geometry and submit to sorting renderer
    fn collect_particle_geometry(&mut self) {
        for emitter in &mut self.emitters {
            if let Some(buffer) = emitter.get_buffer() {
                if buffer.get_active_count() > 0 {
                    if let Some(geometry) = buffer.sorting_geometry_snapshot() {
                        let Ok(polygon_count) = u16::try_from(geometry.indices.len()) else {
                            continue;
                        };
                        let Ok(vertex_count) = u16::try_from(geometry.vertices.len()) else {
                            continue;
                        };
                        let sphere = buffer.get_bounding_sphere();
                        let bounding_sphere = BoundingSphere::new(sphere.center, sphere.radius);

                        self.sorting_renderer.insert_indexed_triangles(
                            bounding_sphere,
                            0,
                            polygon_count,
                            0,
                            vertex_count,
                            &geometry.vertices,
                            &geometry.indices,
                            &self.world_view_matrix,
                        );
                    }
                }
            }
        }
    }
}
