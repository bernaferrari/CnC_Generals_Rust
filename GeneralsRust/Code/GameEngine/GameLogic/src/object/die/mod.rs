//! Die Module base traits, wrappers, and shared data re-exports.
//!
//! Concrete runtime die modules under `object/die/` were retired; INI module
//! data parsing remains on `generals_sim::object::{die_module_data, die_name_data,
//! rebuild_hole_expose_die}` and is wired through `contain_module_overrides`.


/// C++ GlobalData.cpp:810 default `m_gravity = -1.0f`.
pub(crate) fn current_gravity() -> f32 {
    game_engine::common::ini::get_global_data()
        .map(|data| data.read().gravity)
        .unwrap_or(-1.0)
}

/// C++ Thing.cpp:312 `getHeightAboveTerrain() > -(3*3)*m_gravity`.
pub(crate) fn is_significantly_above_terrain_height(
    height_above_terrain: f32,
    gravity: f32,
) -> bool {
    height_above_terrain > -(3.0 * 3.0) * gravity
}



