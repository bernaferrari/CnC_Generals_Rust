//! Draw-layer client contracts: terrain decal/track bindings, particle bone
//! runtime, and frozen draw records shared with the logic draw modules.
//!
//! Moved verbatim from `gamelogic::object::draw` under hq-z1ahpj.1. The
//! registration fns and live draw modules remain in gamelogic.

use generals_game_domain::primitives::{Coord3D, Matrix3D, ObjectID, Real};
use std::sync::Arc;

/// Description of a terrain decal to create or replace (C++ `Shadow::ShadowTypeInfo`).
#[derive(Clone, Debug)]
pub struct TerrainDecalDesc {
    pub object_id: ObjectID,
    pub texture_name: String,
    pub size_x: Real,
    pub size_y: Real,
    pub opacity: Real,
    /// Template `ShadowOffsetX/Y`. Scaled to UV in `addDecal`, not a world move.
    pub offset_x: Real,
    pub offset_y: Real,
    pub position: Coord3D,
    pub angle: Real,
    pub hidden: bool,
    pub shrouded: bool,
    pub shadow_enabled: bool,
    /// C++ `allocateShadows` / `addShadow` blob, not `setTerrainDecal` addDecal.
    pub is_unit_blob: bool,
    /// Template `getShadowType()` for `addShadow` only. Terrain decals stay alpha.
    pub shadow_type: u32,
}

/// GameClient implementation of projected terrain decals.
pub trait TerrainDecalClient: Send + Sync {
    fn set_decal(&self, desc: &TerrainDecalDesc);
    fn set_size(&self, object_id: ObjectID, x: Real, y: Real);
    fn set_opacity(&self, object_id: ObjectID, opacity: Real);
    fn set_pose(&self, object_id: ObjectID, position: Coord3D, angle: Real);
    fn set_shrouded(&self, object_id: ObjectID, shrouded: bool);
    fn set_shadow_enabled(&self, object_id: ObjectID, enabled: bool);
    fn release(&self, object_id: ObjectID);
    /// C++ `allocateShadows` → `addShadow`. Separate from `m_terrainDecal`.
    fn add_unit_shadow(&self, _desc: &TerrainDecalDesc) {}
    fn release_unit_shadow(&self, _object_id: ObjectID) {}
    /// C++ `m_shadow->enableShadowRender`. Does not touch `m_terrainDecal`.
    fn set_blob_render(&self, _object_id: ObjectID, _enabled: bool) {}
}

/// GameClient implementation of `TheTerrainTracksRenderObjClassSystem`.
pub trait TerrainTrackClient: Send + Sync {
    fn bind_track(&self, object_id: ObjectID, width: Real, texture: &str) -> Option<u32>;
    fn unbind_track(&self, handle: u32);
    fn add_edge(&self, handle: u32, x: Real, y: Real, sync_time: u32);
    fn add_cap(&self, handle: u32, x: Real, y: Real, sync_time: u32);
    fn set_airborne(&self, handle: u32);
}

/// One binding of a Draw module to a receiving terrain track slot. Equal
/// slot numbers can be reused after fade or belong to different terrains.
#[derive(Clone, Debug)]
pub struct NativeTerrainTrackBinding {
    slot: usize,
    identity: Arc<()>,
}

impl NativeTerrainTrackBinding {
    pub fn new(slot: usize) -> Self {
        Self { slot, identity: Arc::new(()) }
    }

    pub fn slot(&self) -> usize {
        self.slot
    }

    pub fn matches(&self, other: &Self) -> bool {
        self.slot == other.slot && Arc::ptr_eq(&self.identity, &other.identity)
    }
}

/// Keeps particle existence, bone queries, and writes in their original order.
/// Implementations borrow the receiving manager and Drawable pose; they must
/// not select a global object, particle manager, or another active session.
pub trait ClientParticleBoneRuntime {
    fn particle_system_exists(&mut self, id: u32) -> bool;
    fn bone_transform(&mut self, model: &str, bone_index: i32, name: &str) -> Option<Matrix3D>;
    /// Apply position, local Z rotation, world transform, then skip-parent=true.
    fn set_particle_bone_transform(
        &mut self,
        id: u32,
        position: &Coord3D,
        z_rotation: f32,
        transform: &Matrix3D,
    );
}

/// Preparation is separate from malformed factory/admission errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeStateParticlePreparation {
    Prepared(bool),
    /// This valid ObjectDraw interface has no native preparation implementation.
    UnsupportedModule,
    /// Authored behavior requires receiving services that are not supplied yet.
    Unsupported {
        animation_pose: bool,
        terrain_tracks: bool,
    },
}

/// One authored row from the installed RenderObj's current Draw state.
#[derive(Debug, Clone)]
pub struct InstalledStateParticleRow {
    pub template: String,
    pub bone_name: String,
    /// An absent name has the source Get_Bone_Index zero result.
    pub bone: Option<(i32, Matrix3D)>,
    /// The same installed bone in the receiving RenderObj's world space.
    pub world_bone: Option<Matrix3D>,
}

/// RGB color (no alpha)
#[derive(Debug, Clone, Copy)]
pub struct RGBColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RGBColor {
    pub fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn white() -> Self {
        Self::new(255, 255, 255)
    }

    pub fn black() -> Self {
        Self::new(0, 0, 0)
    }
}
