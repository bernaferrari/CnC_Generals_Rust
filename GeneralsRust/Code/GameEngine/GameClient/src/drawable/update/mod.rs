//! Client update modules for drawables.

pub mod laser_update;
pub mod animated_particle_sys_bone_client_update;
pub mod beacon_client_update;
pub mod registration;
pub mod sway_client_update;

pub use laser_update::{LaserUpdateModule, LaserUpdateModuleData};

pub use animated_particle_sys_bone_client_update::AnimatedParticleSysBoneClientUpdateModule;
pub use beacon_client_update::BeaconClientUpdateModule;
pub use game_engine::common::thing::beacon_client_update::BeaconClientUpdateModuleData;
pub use registration::register_native_client_update_modules;
pub use sway_client_update::SwayClientUpdateModule;
