//! Draw Modules - Visual representation of game objects
//!
//! Port of C++ DrawModule hierarchy from:
//! - /GeneralsMD/Code/GameEngine/Include/Common/DrawModule.h
//! - /GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/Module/
//!
//! Draw modules handle rendering, animation, and visual effects for game objects.
//! They are the client-side representation of objects in the game world.

pub mod client_visual;
pub mod draw_module;
pub mod drawable_archive;
pub mod w3d_debris_draw;
pub mod w3d_default_draw;
pub mod w3d_dependency_model_draw;
pub mod w3d_laser_draw;
#[path = "w3d_model_draw_impl/mod.rs"]
pub mod w3d_model_draw;
pub mod w3d_overlord_aircraft_draw;
pub mod w3d_overlord_tank_draw;
pub mod w3d_overlord_truck_draw;
pub mod w3d_police_car_draw;
pub mod w3d_projectile_stream_draw;
pub mod w3d_prop_draw;
pub mod w3d_rope_draw;
pub mod w3d_science_model_draw;
pub mod w3d_supply_draw;
pub mod w3d_tank_draw;
pub mod w3d_tank_truck_draw;
pub mod w3d_tracer_draw;
pub mod w3d_tree_draw;
pub mod w3d_truck_draw;

pub(crate) use client_visual::TerrainDecalClient;
pub(crate) use client_visual::TerrainTrackClient;
pub use client_visual::register_preload_asset_hook_in;
pub use client_visual::register_terrain_decal_client_in;
pub use client_visual::register_terrain_track_client_in;
pub use client_visual::register_texture_aspect_hook_in;
pub use client_visual::terrain_visual_clients_registered_in;
pub use draw_module::DrawModule;
pub(crate) use draw_module::TerrainDecalType;
pub use draw_module::TracerDrawInterface;
pub(crate) use draw_module::as_draw_module;
pub use draw_module::as_draw_module_mut;
pub(crate) use draw_module::draw_module_cast_token;
pub use w3d_debris_draw::W3DDebrisDraw;
pub(crate) use w3d_debris_draw::W3DDebrisDrawModuleData;
pub use w3d_default_draw::W3DDefaultDraw;
pub(crate) use w3d_default_draw::W3DDefaultDrawModuleData;
pub use w3d_dependency_model_draw::W3DDependencyModelDraw;
pub(crate) use w3d_dependency_model_draw::W3DDependencyModelDrawModuleData;
pub use w3d_laser_draw::W3DLaserDraw;
pub(crate) use w3d_laser_draw::W3DLaserDrawModuleData;
pub use w3d_model_draw::W3DModelDraw;
pub(crate) use w3d_model_draw::W3DModelDrawModuleData;
pub use w3d_model_draw::has_model_bounds_hook_in;
pub use w3d_model_draw::has_sub_object_name_hook_in;
pub use w3d_model_draw::register_pristine_bone_lookup_hook_in;
pub use w3d_model_draw::register_sub_object_name_hook_in;
pub use w3d_model_draw::register_model_bounds_hook_in;
pub use w3d_overlord_aircraft_draw::W3DOverlordAircraftDraw;
pub(crate) use w3d_overlord_aircraft_draw::W3DOverlordAircraftDrawModuleData;
pub use w3d_overlord_tank_draw::W3DOverlordTankDraw;
pub(crate) use w3d_overlord_tank_draw::W3DOverlordTankDrawModuleData;
pub use w3d_overlord_truck_draw::W3DOverlordTruckDraw;
pub(crate) use w3d_overlord_truck_draw::W3DOverlordTruckDrawModuleData;
pub use w3d_police_car_draw::W3DPoliceCarDraw;
pub(crate) use w3d_police_car_draw::W3DPoliceCarDrawModuleData;
pub use w3d_projectile_stream_draw::W3DProjectileStreamDraw;
pub use w3d_projectile_stream_draw::W3DProjectileStreamDrawModuleData;
pub use w3d_prop_draw::W3DPropDraw;
pub(crate) use w3d_prop_draw::W3DPropDrawModuleData;
pub use w3d_rope_draw::W3DRopeDraw;
pub(crate) use w3d_rope_draw::W3DRopeDrawModuleData;
pub use w3d_science_model_draw::W3DScienceModelDraw;
pub(crate) use w3d_science_model_draw::W3DScienceModelDrawModuleData;
pub use w3d_science_model_draw::science_of_model;
pub use w3d_supply_draw::W3DSupplyDraw;
pub(crate) use w3d_supply_draw::W3DSupplyDrawModuleData;
pub use w3d_tank_draw::W3DTankDraw;
pub(crate) use w3d_tank_draw::W3DTankDrawModuleData;
pub use w3d_tank_truck_draw::W3DTankTruckDraw;
pub(crate) use w3d_tank_truck_draw::W3DTankTruckDrawModuleData;
pub use w3d_tracer_draw::W3DTracerDraw;
pub(crate) use w3d_tracer_draw::W3DTracerDrawModuleData;
pub use w3d_tree_draw::W3DTreeDraw;
pub(crate) use w3d_tree_draw::W3DTreeDrawModuleData;
pub use w3d_truck_draw::{TruckVoice, W3DTruckDraw};
pub(crate) use w3d_truck_draw::W3DTruckDrawModuleData;
