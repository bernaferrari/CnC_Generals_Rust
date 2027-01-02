//! Effect lists: runs the authored sounds, particles, lights and marks of an `FXList`.
//!
//! The lists themselves are parsed and stored by `game_engine::common::ini::ini_fx_list`.
//! Ported from `GameClient/FXList.cpp`.

mod dynamic_lights;
mod light_scene;
mod particles;
mod runtime;
mod sound;

pub use dynamic_lights::{
    DisplayDynamicLight, DisplayLightPulse, do_the_dynamic_light, far_atten_factor,
    light_pulse_too_small,
};
pub use light_scene::DisplayLightScene;
pub use particles::{ParticleSpawn, spawn_particle_effect};
pub use runtime::{
    FxObservation, FxRayRequest, FxSource, FxTracerRequest, GameClientFxRuntime,
    execute_fx_with_runtime,
};
pub use sound::submit_sound_fx_with_policy;

use generals_game_domain::primitives::{Coord3D, Matrix3D};

#[cfg(test)]
mod tests;
