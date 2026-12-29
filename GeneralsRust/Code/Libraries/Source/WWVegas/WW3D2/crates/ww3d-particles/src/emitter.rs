//! Particle Emitter Implementation
//!
//! This module implements the ParticleEmitterClass which creates and manages
//! particle effects, emitting particles into a ParticleBuffer.

use super::buffer::{NewParticle, ParticleBuffer};
use glam::{Mat4, Quat, Vec3, Vec4Swizzles};
use std::num::NonZeroUsize;

/// Vec3 randomizer for position and velocity randomization
#[derive(Debug, Clone)]
pub struct Vec3Randomizer {
    pub min: Vec3,
    pub max: Vec3,
}

impl Vec3Randomizer {
    pub fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }

    pub fn randomize(&self) -> Vec3 {
        Vec3::new(
            rand::random::<f32>() * (self.max.x - self.min.x) + self.min.x,
            rand::random::<f32>() * (self.max.y - self.min.y) + self.min.y,
            rand::random::<f32>() * (self.max.z - self.min.z) + self.min.z,
        )
    }
}

/// A source owns its buffer until its final particles have expired.
#[derive(Debug)]
pub struct ParticleEmitter {
    interval_ms: u32,
    burst_size: NonZeroUsize,
    pending_burst: Option<NonZeroUsize>,
    launch: ParticleLaunch,
    emit_remainder: u32,
    previous_pose: Option<(Quat, Vec3)>,
    paused: bool,
    remaining: Option<usize>,
    limit: Option<NonZeroUsize>,
    pub name: String,
    pub remove_on_complete: bool,
    pub is_in_scene: bool,
    current_group_id: u8,
    buffer: ParticleBuffer,
    current_time_ms: u32,
    sync_time_ms: u32,
    current_transform: Mat4,
}

/// Timing and lifetime budget of one source. A missing limit means continuous emission.
#[derive(Debug, Clone, Copy)]
pub struct Emission {
    pub bursts_per_second: f32,
    pub burst_size: NonZeroUsize,
    pub particle_limit: Option<NonZeroUsize>,
}

/// Initial velocity, spread and motion inherited from the moving source.
#[derive(Debug, Clone, Default)]
pub struct ParticleLaunch {
    pub position_spread: Option<Vec3Randomizer>,
    pub velocity_spread: Option<Vec3Randomizer>,
    pub velocity: Vec3,
    pub outward_velocity: f32,
    pub velocity_inherit_factor: f32,
}

impl ParticleEmitter {
    /// Start a source with its own particle storage and animation curves.
    pub fn new(emission: Emission, launch: ParticleLaunch, buffer: ParticleBuffer) -> Self {
        let rate = emission.bursts_per_second;
        let emit_rate_ms = if rate.is_finite() && rate > 0.0 {
            ((1000.0 / rate) as u32).max(1)
        } else {
            1000
        };
        Self {
            interval_ms: emit_rate_ms,
            burst_size: emission.burst_size,
            pending_burst: None,
            launch,
            emit_remainder: 0,
            previous_pose: None,
            paused: false,
            remaining: emission.particle_limit.map(NonZeroUsize::get),
            limit: emission.particle_limit,
            name: String::new(),
            remove_on_complete: false,
            is_in_scene: false,
            current_group_id: 0,
            buffer,
            current_time_ms: 0,
            sync_time_ms: 0,
            current_transform: Mat4::IDENTITY,
        }
    }

    /// Reset the emitter
    pub fn reset(&mut self) {
        self.emit_remainder = 0;
        self.previous_pose = None;
        self.paused = false;
        self.pending_burst = None;
        self.remaining = self.limit.map(NonZeroUsize::get);
        self.buffer.is_emitter_dead = false;
        self.current_group_id = 0;
        self.current_time_ms = 0;
        self.sync_time_ms = 0;
        self.current_transform = Mat4::IDENTITY;
    }

    pub fn start(&mut self) {
        self.paused = false;
        self.current_group_id = self.current_group_id.wrapping_add(1);
        self.previous_pose = None;
    }

    pub fn stop(&mut self) {
        self.paused = true;
    }

    pub fn is_stopped(&self) -> bool {
        self.paused || self.is_complete()
    }

    /// Override the next burst and emit it on the next active frame.
    pub fn request_burst(&mut self, size: NonZeroUsize) {
        self.pending_burst = Some(size);
    }

    /// Set the current transform for the emitter
    pub fn set_transform(&mut self, transform: Mat4) {
        self.current_transform = transform;
    }

    /// Drive the optional engine sync clock (ms). 0 disables sync override.
    pub fn set_sync_time(&mut self, sync_time_ms: u32) {
        self.sync_time_ms = sync_time_ms;
    }

    pub fn update(&mut self, delta_time_ms: u32) {
        if self.is_stopped() {
            return;
        }

        let mut frame_time = delta_time_ms;
        let previous_time = self.current_time_ms;
        let sync_time = self.sync_time_ms;

        if sync_time != 0 {
            self.current_time_ms = sync_time;
            if previous_time != 0 {
                frame_time = sync_time.saturating_sub(previous_time);
            }
        } else {
            self.current_time_ms = self.current_time_ms.saturating_add(delta_time_ms);
        }
        let current_transform = self.current_transform;
        let current_quat = Quat::from_mat4(&current_transform);
        let current_origin = current_transform.w_axis.xyz();

        let (prev_quat, prev_origin) = self
            .previous_pose
            .replace((current_quat, current_origin))
            .unwrap_or((current_quat, current_origin));
        let Some(batch) = self.schedule(frame_time) else {
            return;
        };
        let inherited = (current_origin - prev_origin)
            * (self.launch.velocity_inherit_factor / frame_time.max(1) as f32);

        // The queue overwrites its oldest entries. Sample only particles that
        // can survive that overwrite, even after a long pause or huge burst.
        let first = batch.count.saturating_sub(self.buffer.queue_limit() as u64);
        for index in first..batch.count {
            let age = batch.age_ms(index);
            let blend = 1.0 - age as f32 / frame_time.max(1) as f32;
            let particle = self.launch.spawn(
                prev_quat.slerp(current_quat, blend),
                prev_origin.lerp(current_origin, blend),
                inherited,
                self.current_group_id,
                self.current_time_ms.saturating_sub(age),
            );
            self.buffer.add_new_particle(particle);
        }
    }

    fn schedule(&mut self, frame_ms: u32) -> Option<BurstBatch> {
        let interval = u64::from(self.interval_ms);
        let elapsed = u64::from(self.emit_remainder) + u64::from(frame_ms);
        let override_size = self.pending_burst.take();
        let elapsed = if override_size.is_some() {
            elapsed.max(interval)
        } else {
            elapsed
        };
        let bursts = elapsed / interval;
        self.emit_remainder = (elapsed % interval) as u32;
        if bursts == 0 {
            return None;
        }

        let first_size = override_size.unwrap_or(self.burst_size).get() as u64;
        let regular_size = self.burst_size.get() as u64;
        let mut count = first_size.saturating_add((bursts - 1).saturating_mul(regular_size));
        if let Some(left) = &mut self.remaining {
            count = count.min(*left as u64);
            *left -= count as usize;
            if *left == 0 {
                self.buffer.emitter_is_dead();
            }
        }
        Some(BurstBatch {
            count,
            first_size,
            regular_size,
            interval,
            elapsed,
        })
    }

    /// Get max particles
    pub fn get_max_particles(&self) -> usize {
        self.limit.map_or(0, NonZeroUsize::get)
    }

    /// Check if emitter is complete
    pub fn is_complete(&self) -> bool {
        self.remaining == Some(0)
    }

    pub fn buffer(&self) -> &ParticleBuffer {
        &self.buffer
    }

    pub fn buffer_mut(&mut self) -> &mut ParticleBuffer {
        &mut self.buffer
    }

    pub(crate) fn ready_to_remove(&self) -> bool {
        self.remove_on_complete && self.buffer.is_complete()
    }
}

struct BurstBatch {
    count: u64,
    first_size: u64,
    regular_size: u64,
    interval: u64,
    elapsed: u64,
}

impl BurstBatch {
    fn age_ms(&self, index: u64) -> u32 {
        let burst = if index < self.first_size {
            0
        } else {
            1 + (index - self.first_size) / self.regular_size
        };
        // Only due bursts are scheduled. The oldest is at most one frame old.
        (self.elapsed - (burst + 1) * self.interval) as u32
    }
}

impl ParticleLaunch {
    fn spawn(
        &self,
        interp_quat: Quat,
        interp_origin: Vec3,
        emitter_velocity: Vec3,
        current_group_id: u8,
        spawn_timestamp: u32,
    ) -> NewParticle {
        // Generate position with randomization
        let local_position = self
            .position_spread
            .as_ref()
            .map_or(Vec3::ZERO, Vec3Randomizer::randomize);

        // Transform position to world space
        let position = interp_quat.mul_vec3(local_position) + interp_origin;

        // Generate velocity
        let mut velocity = self.velocity;

        // Add outward velocity if specified
        if self.outward_velocity != 0.0 {
            let outward_dir = if local_position.length_squared() > 0.0 {
                local_position.normalize()
            } else {
                Vec3::X
            };
            velocity += outward_dir * self.outward_velocity;
        }

        // Add velocity randomization
        if let Some(vel_rand) = &self.velocity_spread {
            velocity += vel_rand.randomize();
        }

        // Transform velocity to world space
        let mut velocity = interp_quat.mul_vec3(velocity);

        // Add velocity inheritance from emitter movement
        velocity += emitter_velocity;

        NewParticle {
            position,
            velocity,
            timestamp: spawn_timestamp,
            group_id: current_group_id,
        }
    }
}

use std::sync::atomic::Ordering;

impl ParticleEmitter {
    /// Get default remove on complete setting
    pub fn default_remove_on_complete(runtime: &crate::process_state::ParticlesState) -> bool {
        runtime.default_remove_on_complete.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FrameMode, ParticleBufferSettings, ParticleCurves, RenderMode};
    use std::time::Duration;

    fn source(limit: Option<NonZeroUsize>) -> ParticleEmitter {
        let emission = Emission {
            bursts_per_second: 10.0,
            burst_size: NonZeroUsize::new(2).expect("nonzero burst"),
            particle_limit: limit,
        };
        let settings = ParticleBufferSettings {
            capacity: NonZeroUsize::new(8).expect("nonzero capacity"),
            acceleration: -Vec3::Y,
            lifetime: Duration::from_millis(1500),
            start_delay: Duration::ZERO,
            render_mode: RenderMode::QuadParticles,
            frame_mode: FrameMode::Frame2x2,
            ping_pong: true,
        };
        let mut curves = ParticleCurves::default();
        curves.rotation.set_orient_random(0.25);
        ParticleEmitter::new(
            emission,
            ParticleLaunch::default(),
            ParticleBuffer::new(settings, curves),
        )
    }

    #[test]
    fn final_burst_is_truncated_and_reset_replenishes_the_budget() {
        let mut finite = source(NonZeroUsize::new(3));
        let mut continuous = source(None);
        finite.update(99);
        assert_eq!(finite.remaining, Some(3));
        finite.update(1);
        assert_eq!(finite.remaining, Some(1));
        continuous.update(200);
        finite.update(100);
        assert!(finite.is_complete());
        assert_eq!(finite.remaining, Some(0));
        assert!(!continuous.is_complete());
        finite.reset();
        assert_eq!(finite.remaining, Some(3));
        assert!(!finite.is_complete());
        let buffer = finite.buffer();
        assert!(!buffer.is_emitter_dead);
        assert!(buffer.ping_pong_enabled);
        assert_eq!(buffer.max_age_ms, 1500);
        assert_eq!(buffer.rotation_property.orient_random, 0.25);
    }

    #[test]
    fn long_frame_charges_the_full_budget_but_only_queues_the_newest_particles() {
        let mut emitter = source(NonZeroUsize::new(1000));
        emitter.update(u32::MAX);
        assert!(emitter.is_complete());
        emitter.buffer_mut().update(0);
        assert_eq!(emitter.buffer().get_active_count(), 8);
    }

    #[test]
    fn auto_removal_waits_for_the_last_visible_particle() {
        let mut emitter = source(NonZeroUsize::new(1));
        emitter.remove_on_complete = true;
        emitter.request_burst(NonZeroUsize::MIN);
        emitter.update(0);
        assert!(emitter.is_complete());
        assert!(!emitter.ready_to_remove());
        emitter.buffer_mut().update(1499);
        assert!(!emitter.ready_to_remove());
        emitter.buffer_mut().update(1);
        assert!(emitter.ready_to_remove());
    }
}
