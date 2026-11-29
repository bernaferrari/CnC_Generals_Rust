/*
**  Command & Conquer Generals Zero Hour™
**  Copyright 2025 Electronic Arts Inc.
*/

//! W3D Particle System Bridge
//!
//! Connects the C++-parity particle system (effects::particle_manager, effects::particle_system)
//! to the WGPU rendering pipeline (effects::particle_renderer).
//!
//! PARITY_NOTE: The C++ W3DParticleSystemManager (W3DParticleSys.h/.cpp) manages
//! render buffers (position, RGBA, size, angle) and dispatches rendering via
//! PointGroupClass for particles and StreakLineClass for streaks. This bridge
//! performs the equivalent data flow: collecting particle data from active
//! ParticleSystem instances and submitting it to the ParticleRenderer.

use crate::effects::decals::DecalRenderItem;
use crate::effects::particle_manager::ParticleSystemManager;
use crate::effects::particle_renderer::{ParticleRenderer, ParticleUniforms};
use crate::system::smudge::get_smudge_manager;
use game_engine::common::random_value::RandomState;

/// W3D Particle System Bridge
///
/// Manages the per-frame data flow from particle system simulation to GPU rendering.
/// In C++, this is W3DParticleSystemManager::doParticles() + queueParticleRender().
pub struct W3DParticleSystemBridge {
    /// Whether the particle system is ready to render (set by queueParticleRender)
    ready_to_render: bool,
    /// Last frame's on-screen particle count (from C++ getOnScreenParticleCount)
    on_screen_particle_count: i32,
}

impl W3DParticleSystemBridge {
    /// Create a new W3D particle system bridge.
    pub fn new() -> Self {
        Self {
            ready_to_render: false,
            on_screen_particle_count: 0,
        }
    }

    /// Queue particle rendering (matches C++ W3DParticleSystemManager::queueParticleRender)
    ///
    /// Called from the flush/render pipeline to signal that particle data should
    /// be collected and submitted for rendering this frame.
    pub fn queue_particle_render(&mut self) {
        self.ready_to_render = true;
    }

    /// Execute particle rendering (matches C++ W3DParticleSystemManager::doParticles)
    ///
    /// Collects particle data from all active systems and submits it to the
    /// particle renderer. In C++, this:
    /// 1. Iterates all particle systems (skip DRAWABLE type)
    /// 2. For smudge systems: collect into SmudgeSet, render at end
    /// 3. For streak systems: fill pos/size/RGBA buffers, render via StreakLineClass
    /// 4. For particle/volume systems: fill buffers, render via PointGroupClass
    /// 5. Apply frustum culling
    ///
    /// PARITY_NOTE: Full heat-distortion post-process support still requires the
    /// global C++ m_useHeatEffects path; smudge particles are rendered as terrain
    /// decals until that pass exists.
    pub fn do_particles(
        &mut self,
        particle_manager: &ParticleSystemManager,
        renderer: &mut ParticleRenderer,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        depth_view: &wgpu::TextureView,
        uniforms: &ParticleUniforms,
        client_random: &mut RandomState,
        tracer_ray_input: &crate::effects::particle_renderer::TracerRayFxRenderInput<'_>,
        ground_height: Option<&crate::effects::particle_renderer::ParticleGroundHeight<'_>>,
    ) {
        if !self.ready_to_render {
            return;
        }
        self.ready_to_render = false;

        // Visible-box cull is applied by the caller (Display::draw) before
        // this function takes a shared manager borrow.

        let systems: Vec<_> = particle_manager.all_particle_systems().collect();

        // C++ fills smudges during the system loop, draws point groups, then
        // `W3DSmudgeManager::render`. Live `render_particles` does the same
        // SMUD*/SMUDGE `addSmudgeToSet` feed; draw the set afterwards.
        renderer.render_particles_with_smudge_manager(
            encoder,
            view,
            depth_view,
            &systems,
            uniforms,
            client_random,
            smudge_manager,
        );

        let smudges = collect_manager_smudge_render_items_on(smudge_manager);
        if !smudges.is_empty() {
            renderer.render_decals_with_ground_height(
                encoder, view, depth_view, &smudges, uniforms, ground_height,
            );
        }
        renderer.render_tracer_and_ray_fx(encoder, view, depth_view, uniforms, tracer_ray_input);

        // C++ W3DParticleSys.cpp:328/351 — publish source point-group count, not
        // expanded volume-layer / billboard instance statistics.
        self.on_screen_particle_count = renderer.stats.source_particle_count as i32;
    }

    /// Get the number of particles rendered last frame (matches C++ getOnScreenParticleCount)
    pub fn get_on_screen_particle_count(&self) -> i32 {
        self.on_screen_particle_count
    }

    /// Check if ready to render (matches C++ m_readyToRender)
    pub fn is_ready_to_render(&self) -> bool {
        self.ready_to_render
    }
}

fn collect_manager_smudge_render_items() -> Vec<DecalRenderItem> {
    let __smudge = get_smudge_manager();
    let Ok(manager) = __smudge.lock() else {
        return Vec::new();
    };
    manager.collect_decal_render_items()
}

impl Default for W3DParticleSystemBridge {
    fn default() -> Self {
        Self::new()
    }
}
