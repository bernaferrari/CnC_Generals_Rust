//! Drawable System - Rendering and Scene Management
//!
//! This module provides the drawable system for the Command & Conquer Generals game client,
//! handling 3D objects, 2D sprites, UI elements, and their rendering properties.
//!
//! The system is organized around several key components:
//! - `Drawable` trait for all renderable objects
//! - `DrawableManager` for scene graph management and culling
//! - Various drawable types (models, sprites, particles, UI elements)
//! - Animation and effect systems
//! - Z-ordering and transparency management
//!
//! # Architecture
//!
//! The drawable system follows a modular design where:
//! - All renderable objects implement the `Drawable` trait
//! - The `DrawableManager` maintains the scene graph and handles:
//!   - Spatial organization and culling
//!   - Drawing order (Z-depth, transparency)
//!   - Animation and update systems
//!   - Memory management and lifecycle
//!
//! # Examples
//!
//! ```rust
//! use crate::drawable::{Drawable, DrawableManager, DrawableType};
//! use crate::core::math::{Vector3, Matrix4};
//!
//! // Create a drawable manager
//! let mut manager = DrawableManager::new();
//!
//! // Add a drawable object
//! let drawable_id = manager.create_drawable(DrawableType::Model {
//!     model_name: "tank.w3d".to_string(),
//!     position: Vector3::new(0.0, 0.0, 0.0),
//!     scale: 1.0,
//! });
//!
//! // Update and render
//! manager.update(delta_time, logic_frame);
//! manager.render(&view_matrix, &projection_matrix);
//! ```

pub mod drawable;
pub mod drawable_draw_pipeline;
pub mod drawable_manager;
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

pub use drawable_manager::{DrawLayer, DrawableManager, Frustum, RenderPass, RenderStats, Vector4};
pub use logic_visual_hooks::{ensure_logic_draw_hooks, lookup_w3d_client_bone};
pub use shroud_state::{
    ClientShroudVisibility, DrawableShroudClearState, SceneShroudDecision, evaluate_ghost_scene,
    evaluate_non_drawable_scene, evaluate_objectless_drawable_scene, pushes_projected_shroud_pass,
};
pub use update::{
    AnimatedParticleSysBoneClientUpdateModule, BeaconClientUpdateModule,
    BeaconClientUpdateModuleData, LaserUpdateModule, LaserUpdateModuleData, SwayClientUpdateModule,
    register_native_client_update_modules,
};
