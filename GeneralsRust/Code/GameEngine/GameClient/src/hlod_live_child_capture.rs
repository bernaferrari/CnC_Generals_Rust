//! Renderer-owned HLOD live-child capture for fog ghosts.
//!
//! C++ `W3DGhostObject.cpp:64-128`:
//! - `update` Clone()s the live RenderObj; child vis/transforms are whatever
//!   the live hierarchy currently shows after this frame's anim/bone apply.
//! - HLOD anim is frozen via Peek_Animation_And_Info / Set_Animation(frame)
//!   (mode/mult discarded → MANUAL).
//! - `disableUVAnimations` walks live HLOD children: MESH +
//!   `MAPPER_ID_LINEAR_OFFSET` → UV pin; name contains `"MUZZLEFX"` → hidden.
//!
//! This adapter walks a live `HlodInstance` read-only. UV-disable is recorded
//! on the captured state only — shared prototypes are never mutated.

use crate::render_bridge::{BoneOverride, DrawSubmission, SubObjectVisibility};
use gamelogic::object::draw::w3d_model_draw::HlodLiveChildState;
use generals_sim::w3d_ghost::{Matrix3x4, RenderSubObjectSnapshot};
use ww3d_assets::AssetManager;
use ww3d_assets::prototypes::{HlodInstance, MeshPrototype};

/// C++ `TextureMapperClass::MAPPER_ID_LINEAR_OFFSET` (`mapper.h:29`).
pub const MAPPER_ID_LINEAR_OFFSET: u32 = 1;

#[cfg(test)]
mod tests {
    use super::*;
    use ww3d_assets::assets::RenderObj;
    use ww3d_assets::prototypes::{HlodLodEntry, HlodPrototype, HlodSubObject};

    fn hlod_with_one_missing_child() -> (AssetManager, Box<dyn RenderObj>) {
        let mut assets = AssetManager::new();
        assets.add_prototype(
            "PRESENT_CHILD".into(),
            Box::new(MeshPrototype::new("PRESENT_CHILD".into())),
        );
        assets.add_prototype(
            "GHOST_HLOD".into(),
            Box::new(HlodPrototype {
                name: "GHOST_HLOD".into(),
                hierarchy_name: "MISSING_HIERARCHY".into(),
                version: 1,
                lods: vec![HlodLodEntry {
                    max_screen_size: f32::MAX,
                    models: vec![
                        HlodSubObject {
                            name: "PRESENT_CHILD".into(),
                            bone_index: 0,
                        },
                        HlodSubObject {
                            name: "MISSING_CHILD".into(),
                            bone_index: 1,
                        },
                    ],
                }],
                aggregates: Vec::new(),
                proxy_entries: Vec::new(),
            }),
        );
        let object = assets.create_instance("GHOST_HLOD").expect("HLOD instance");
        (assets, object)
    }

}
