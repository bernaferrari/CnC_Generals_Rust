//! CPU-side parity port for C++ `W3DDevice/GameClient/W3DTreeBuffer.cpp`.

use std::collections::HashMap;

use glam::{Mat4, Vec2, Vec3, Vec4};
pub use generals_game_domain::terrain::{MAX_TREES, TreeSaveRecord, W3DToppleState};

mod crown;

include!("tree_buffer/types.rs");
include!("tree_buffer/core_and_atlas.rs");
include!("tree_buffer/trees_and_collision.rs");
include!("tree_buffer/topple_and_draw.rs");
include!("tree_buffer/vertex_build.rs");
include!("tree_buffer/pose_atlas_and_lighting.rs");
include!("tree_buffer/tests.rs");

#[cfg(test)]
#[path = "tree_relief_tests.rs"]
mod tree_relief_tests;

include!("tree_buffer/game_fs_tree_tests.rs");
