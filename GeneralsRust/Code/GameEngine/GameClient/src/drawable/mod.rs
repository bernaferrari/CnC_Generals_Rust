//! Everything the client draws in the world: the [`Drawable`] trait, its one implementation
//! [`BasicDrawable`], and the client update modules that animate it.

pub mod drawable;
pub mod logic_visual_hooks;
pub mod shroud_state;
pub mod update;

pub use crate::drawable_info::{DrawableInfo, ExtraRenderFlags};

// Re-export commonly used types
pub use drawable::{
    BasicDrawable, BoneData, Color, DrawModule, Drawable, DrawableDowncast, DrawableExt,
    DrawableId, DrawableOverlayData, DrawableStatus, DrawableType, DrawableXferVisualSnapshot,
    EnvelopeState, FXListRef, ICoord2D, INVALID_DRAWABLE_ID, IRegion2D, Icon, IconInfo, IconType,
    LocoInfo, LogicDrawModuleSnapshotAdapter, Matrix4, StealthLook, TerrainDecalType, TintEnvelope,
    TintStatus, Vector3, WheelInfo, capture_drawable_module_state, restore_drawable_module_state,
};

pub use logic_visual_hooks::{ensure_logic_draw_hooks, lookup_w3d_client_bone};
pub use shroud_state::{ClientShroudVisibility, DrawableShroudClearState, SceneShroudDecision, evaluate_ghost_scene, pushes_projected_shroud_pass};
pub use update::{
    AnimatedParticleSysBoneClientUpdateModule, BeaconClientUpdateModule,
    BeaconClientUpdateModuleData, LaserUpdateModule, LaserUpdateModuleData, SwayClientUpdateModule,
    register_native_client_update_modules,
};
