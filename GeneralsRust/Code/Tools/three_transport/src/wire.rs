//! JSON wire protocol between `generals-three-bridge` and `GeneralsThree`.
//!
//! Coordinate convention: **every position, direction, polygon, and matrix on
//! the wire is already converted to Y-up, X/Z ground** (matching Three.js and
//! `GeneralsRust`'s active `W3DMesh` / `PresentationFrame` world basis).

use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Summary returned by `GET /api/status`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(any(test, feature = "test-support"), derive(Default))]
pub struct WireStatus {
    pub ok: bool,
    pub map_path: String,
    pub map_name: String,
    pub retail_root: Option<String>,
    pub frame: u32,
    pub sim_paused: bool,
    pub sim_speed: f32,
    pub object_count: usize,
    pub loaded_archives: Vec<String>,
    pub model_count: usize,
    pub texture_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(Default))]
pub struct WireWorld {
    pub world_revision: u64,
    pub map_name: String,
    pub map_path: String,
    pub world_min: [f32; 3],
    pub world_max: [f32; 3],
    pub initial_camera_position: Option<[f32; 3]>,
    pub is_snow: bool,
    pub is_night: bool,
    pub heightmap: Option<WireHeightmap>,
    pub texture_classes: Vec<WireTerrainTextureClass>,
    pub road_segments: Vec<WireRoadSegment>,
    pub bridge_segments: Vec<WireBridgeSegment>,
    pub water_areas: Vec<WireWaterArea>,
    pub water_rules: WireWaterRules,
    pub authored_scorches: Vec<WireScorch>,
    #[serde(default)]
    pub props: Vec<WireWorldProp>,
    pub lighting: WireLighting,
    pub fog: WireFog,
    pub skybox_enabled: bool,
    pub skybox_textures: Option<[String; 5]>,
    pub clear_alpha: u8,
    pub fog_alpha: u8,
    pub infantry_light_scale: f32,
    pub use_3way_terrain_blends: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireHeightmap {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub border_size: i32,
    pub min_height: f32,
    pub max_height: f32,
    pub height_range: f32,
    pub draw_origin_x: i32,
    pub draw_origin_y: i32,
    pub draw_width: i32,
    pub draw_height: i32,
    /// Base64 little-endian `f32[]` of length `width * height`.
    pub heights_b64: String,
    /// Base64 little-endian `i16[]` of length `width * height`.
    pub tile_ndxes_b64: String,
    /// Base64 little-endian `i16[]` of length `width * height`.
    pub blend_tile_ndxes_b64: String,
    /// Base64 little-endian `i16[]` of length `width * height`.
    pub extra_blend_tile_ndxes_b64: String,
    pub blended_tiles: Vec<WireBlendTileInfo>,
    pub extra_blended_tiles: Vec<WireBlendTileInfo>,
    pub cliff_info_ndxes_b64: String,
    pub adjust_cliff_textures: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireBlendTileInfo {
    pub blend_ndx: i32,
    pub horiz: u8,
    pub vert: u8,
    pub right_diagonal: u8,
    pub left_diagonal: u8,
    pub inverted: u8,
    pub long_diagonal: u8,
    pub custom_blend_edge_class: i32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireTerrainTextureClass {
    pub first_tile: i32,
    pub num_tiles: i32,
    pub width: i32,
    pub name: String,
    /// Resolved texture filename inside the mounted BIG archives, if found.
    pub resolved_texture: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireRoadSegment {
    pub template_name: String,
    pub texture_name: Option<String>,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub width: f32,
    pub width_in_texture: f32,
    pub road_type_id: u32,
    pub start_is_angled: bool,
    pub start_is_join: bool,
    pub end_is_angled: bool,
    pub end_is_join: bool,
    pub curve_radius: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireBridgeSegment {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub width: f32,
    pub template_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireWaterArea {
    /// Polygon points converted to Y-up `[x, height, z]`.
    pub points: Vec<[f32; 3]>,
    pub is_river: bool,
    pub river_start: i32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(Default))]
pub struct WireWaterRules {
    pub water_height: f32,
    pub surface_color: [f32; 4],
    pub standing_water_color: [f32; 4],
    pub transparent_water_depth: f32,
    pub min_water_opacity: f32,
    pub additive_blending: bool,
    pub standing_water_texture: String,
    pub water_texture: String,
    pub water_repeat_count: i32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireScorch {
    pub location: [f32; 3],
    pub radius: f32,
    pub kind: i32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireWorldProp {
    pub template_name: String,
    pub model_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texture_override: Option<String>,
    pub position: [f32; 3],
    pub orientation: f32,
    pub scale: f32,
    pub is_tree: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireGlobalLight {
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    /// Direction/position already converted to Y-up render basis.
    pub direction: [f32; 3],
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(Default))]
pub struct WireLighting {
    pub sun_direction: [f32; 3],
    pub sun_color: [f32; 3],
    pub ambient_color: [f32; 3],
    pub object_lights: Vec<WireGlobalLight>,
    pub terrain_lights: Vec<WireGlobalLight>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(Default))]
pub struct WireFog {
    pub enabled: bool,
    pub color: [f32; 3],
    pub start: f32,
    pub end: f32,
}

// ---------------------------------------------------------------------------
// Per-tick PresentationFrame payload
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireBridgeDamage {
    pub index: usize,
    pub state: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(Default))]
pub struct WireFrame {
    pub contamination: Vec<[f32; 7]>,
    pub bridge_damage: Vec<WireBridgeDamage>,
    pub world_revision: u64,
    pub frame: u32,
    pub time_seconds: f32,
    pub sim_paused: bool,
    pub sim_speed: f32,
    pub local_player_id: u32,
    pub fow_shell_bypass: bool,
    pub objects: Vec<WireObject>,
    pub projectiles: Vec<WireProjectile>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub nuclear_bursts: Vec<WireNuclearBurst>,
    /// An empty list distinguishes a clear battlefield from a legacy pack.
    pub damage_fields: Vec<WireDamageField>,
    /// An empty history tells viewers to skip legacy death-event inference.
    pub destructions: Vec<WireDestruction>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missile_wakes: Vec<WireMissileWake>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ground_blasts: Vec<WireGroundBlast>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wind_xz: Option<[f32; 2]>,
    pub particle_systems: Vec<WireParticleSystem>,
    pub laser_beams: Vec<WireLaserBeam>,
    pub scene_lines: Vec<WireSceneLine>,
    pub projectile_streams: Vec<WireProjectileStream>,
    pub floating_texts: Vec<WireFloatingText>,
    pub events: Vec<WireEvent>,
    pub dynamic_lights: Vec<WireDynamicLight>,
    /// Sent when the shroud revision changes (or on first frame / reconnect).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fow_grid: Option<Arc<WireFowGrid>>,
    pub fow_revision: u64,
    pub camera_commands: WireCameraCommands,
    pub hud: WireHud,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireNuclearBurst {
    pub id: u32,
    pub center: [f32; 3],
    pub elapsed_ticks: u32,
    pub lifetime_ticks: u32,
    pub front_radius: f32,
    pub front_strength: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireDamageField {
    pub id: u64,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toxin_tier: Option<&'static str>,
    pub center: [f32; 3],
    pub radius: f32,
    pub spawn_frame: u32,
    pub expires_frame: u32,
    pub damage_per_tick: f32,
    pub tick_interval_frames: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_tick_frame: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireDestruction {
    pub id: u32,
    pub object_type: &'static str,
    pub team_color: [f32; 4],
    pub frame: u32,
    pub position: [f32; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orientation: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mesh_scale: Option<f32>,
    pub template_name: String,
    pub model_key: String,
    pub is_structure: bool,
    pub is_tree: bool,
    pub radius: f32,
    pub height: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<[f32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub death_type: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WireMissileWake {
    pub id: u32,
    pub scale: f32,
    /// Y-up nozzle positions and absolute logic ticks, oldest first.
    pub points: Vec<(f32, f32, f32, u32)>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireGroundBlast {
    pub id: u64,
    pub center: [f32; 3],
    pub radius: f32,
    pub spawn_frame: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireDrawSubObjectVis {
    pub name: String,
    pub hidden: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireDrawModel {
    pub module_index: u32,
    pub model_key: String,
    pub animation_name: Option<String>,
    pub animation_mode: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub weapons: Vec<WireWeaponSlot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recoil: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub turrets: Vec<WireTurret>,
    pub sub_object_visibility: Vec<WireDrawSubObjectVis>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WireWeaponSlot {
    pub slot: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fire: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recoil: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub muzzle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireTurret {
    pub alternate: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yaw: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pitch: Option<String>,
    pub yaw_offset: f32,
    pub pitch_offset: f32,
}

/// Host armor response and collision geometry at the end of a scene pack.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WirePreviewDefense {
    pub explosion: f32,
    pub flame: f32,
    pub radiation: f32,
    pub toxin: f32,
    pub airborne: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center_height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sphere_radius: Option<f32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireObject {
    pub id: u32,
    pub template_name: String,
    pub model_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_defense: Option<Box<WirePreviewDefense>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_tree: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ash: Option<f32>,
    pub draw_models: Vec<WireDrawModel>,
    pub position: [f32; 3],
    pub orientation: f32,
    pub velocity: [f32; 3],
    pub mesh_scale: f32,
    pub team: String,
    pub owner_player_id: Option<u32>,
    pub team_color: [f32; 4],
    pub health_current: f32,
    pub health_max: f32,
    pub health_fraction: f32,
    pub selected: bool,
    pub selection_radius: f32,
    pub selection_flash_remaining: u32,
    pub selection_flash_color: Option<[f32; 3]>,
    pub veterancy: String,
    pub object_type: String,
    pub building_type: Option<String>,
    pub is_unit: bool,
    pub is_structure: bool,
    pub under_construction: bool,
    pub construction_percent: f32,
    pub max_height_above_position: f32,
    pub destroyed: bool,
    pub moving: bool,
    pub attacking: bool,
    pub is_firing_weapon: bool,
    pub body_damage_state: u8,
    pub fow_alpha: f32,
    pub is_explored: f32,
    pub presentation_opacity: f32,
    pub effectively_stealthed: bool,
    pub disguised: bool,
    pub turret_angle_deg: f32,
    pub turret_pitch_deg: f32,
    pub alt_turret_angle_deg: f32,
    pub alt_turret_pitch_deg: f32,
    pub topple_lean_radians: f32,
    pub topple_dir: [f32; 2],
    pub local_lean: [f32; 2],
    pub float_yaw: f32,
    pub float_pitch: f32,
    pub float_enabled: bool,
    pub shadows_enabled: bool,
    pub shadow_type_bits: u32,
    pub radar_active: bool,
    pub production_door_phase: u8,
    pub status_tint: [f32; 3],
    pub move_destination: Option<[f32; 3]>,
    pub rally_point: Option<[f32; 3]>,
    pub production_queue: Vec<WireProductionItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireProductionItem {
    pub template_name: String,
    pub progress: f32,
    pub total_time: f32,
    pub cost_supplies: u32,
    pub is_upgrade: bool,
    pub progress_ratio: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireProjectile {
    pub id: u32,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub target_position: [f32; 3],
    pub model_key: String,
    pub projectile_object_name: String,
    pub model_hidden: bool,
    pub exhaust_name: String,
    pub is_homing: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireParticleSystem {
    pub id: u32,
    pub kind: String,
    pub template_name: String,
    pub position: [f32; 3],
    pub spawned_frame: u32,
    pub active: bool,
    pub fx_list_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireLaserBeam {
    pub beam_index: u32,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub inner_color: [f32; 4],
    pub texture_name: String,
    pub scroll_offset: f32,
    pub segments: Vec<WireLaserSegment>,
    pub soft_edge: Option<WireLaserSoftEdge>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireLaserSegment {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub width: f32,
    pub tile_factor: f32,
    pub scroll_offset: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireLaserSoftEdge {
    pub num_beams: u32,
    pub inner_width: f32,
    pub outer_width: f32,
    pub outer_color: [f32; 4],
    pub tiling_scalar: f32,
    pub scroll_rate: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireSceneLine {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub width: f32,
    pub color: [f32; 4],
    pub texture_name: String,
    pub tile_factor: f32,
    pub scroll_rate: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireProjectileStream {
    pub shooter_id: u32,
    pub points: Vec<[f32; 3]>,
    pub texture_name: String,
    pub width: f32,
    pub tile_factor: f32,
    pub scroll_rate: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireFloatingText {
    pub kind: String,
    pub text: String,
    pub position: [f32; 3],
    pub color: [u8; 4],
    pub spawn_frame: u32,
    pub timeout_frame: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireEvent {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shot: Option<WireShot>,
    pub object_id: Option<u32>,
    pub target_id: Option<u32>,
    pub position: Option<[f32; 3]>,
    pub amount: Option<f32>,
    pub template_name: Option<String>,
    pub destroyed: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WireShot {
    pub slot: u8,
    pub barrel: u8,
    pub sequence: u64,
    pub frame: u32,
    /// A missing plan is distinct from a plan with no admitted Draw targets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modules: Option<Vec<u32>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireDynamicLight {
    pub position: [f32; 3],
    pub color: [f32; 3],
    pub radius: f32,
    pub intensity: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(Default))]
pub struct WireFowGrid {
    pub active: bool,
    pub grid_width: u32,
    pub grid_height: u32,
    pub texture_width: u32,
    pub texture_height: u32,
    /// World X/Z origin of logical cell `(0, 0)`.
    pub origin_xz: [f32; 2],
    pub cell_size_xz: [f32; 2],
    pub clear_alpha: u8,
    pub fog_alpha: u8,
    pub shroud_alpha: u8,
    pub shroud_color: [u8; 3],
    /// Base64 R8 texels (`texture_width * texture_height`).
    pub texels_b64: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WireCameraCommands {
    pub focus: Option<[f32; 3]>,
    pub zoom: Option<[f32; 2]>,
    pub pitch: Option<[f32; 2]>,
    pub rotate: Option<[f32; 2]>,
    pub shakers: Vec<WireCameraShaker>,
    pub bw_mode: Option<(bool, i32)>,
    pub fade_type: u8,
    pub fade_intensity: f32,
    pub fade_diffuse: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireCameraShaker {
    pub epicenter: [f32; 3],
    pub amplitude: f32,
    pub duration: f32,
    pub radius: f32,
}

pub use generals_presentation::command::CommandAim;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub source_id: u32,
    pub name: String,
    pub label: String,
    pub kind: &'static str,
    pub target: CommandAim,
    pub enabled: bool,
    pub status: &'static str,
    pub progress: Option<f32>,
    pub cost: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(Default))]
pub struct WireHud {
    pub actions: Vec<Action>,
    pub rank: u32,
    pub rank_progress: i32,
    pub promotion_points: i32,
    pub total_play_time_seconds: f32,
    pub local_player_id: u32,
    pub local_team: String,
    pub local_team_base_position: Option<[f32; 3]>,
    pub local_supplies: u32,
    pub local_power: i32,
    pub local_power_produced: i32,
    pub local_power_consumed: i32,
    pub local_color_rgb: [u8; 3],
    pub local_is_alive: bool,
    pub radar_ui_enabled: bool,
    pub selected: Vec<u32>,
    pub players: Vec<WirePlayerInfo>,
    pub can_make_cameos: Vec<WireCameo>,
    pub can_make_producer_id: Option<u32>,
    pub superweapon_timers: Vec<WireSuperweaponTimer>,
    pub match_over: bool,
    pub victory_label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WirePlayerInfo {
    pub id: u32,
    pub name: String,
    pub team: String,
    pub alliance_team: i32,
    pub is_alive: bool,
    pub is_local: bool,
    pub is_ai: bool,
    pub color_rgb: [u8; 3],
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireCameo {
    pub template_name: String,
    pub can_make: u32,
    pub build_cost: Option<u32>,
    pub available: bool,
    pub help_status: Option<String>,
    pub buildable_hidden: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireSuperweaponTimer {
    pub name: String,
    pub template_name: String,
    pub recharge_time: f32,
    pub remaining: f32,
    pub unlocked: bool,
    pub ready: bool,
}

// ---------------------------------------------------------------------------
// W3D Model payload (already converted to Y-up render basis)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireW3DModel {
    pub name: String,
    pub resolved_from: String,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub meshes: Vec<WireW3DMesh>,
    pub hierarchy: Option<WireW3DHierarchy>,
    pub hlod_sub_objects: Vec<WireW3DHlodSubObject>,
    pub animations: Vec<WireW3DAnimation>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireW3DMesh {
    pub name: String,
    pub container_name: String,
    pub vertex_count: usize,
    pub index_count: usize,
    /// Base64 little-endian `f32[vertex_count * 3]`.
    pub positions_b64: String,
    /// Base64 little-endian `f32[vertex_count * 3]`.
    pub normals_b64: String,
    /// Base64 little-endian `f32[vertex_count * 2]`.
    pub uvs_b64: String,
    /// Base64 little-endian `f32[vertex_count * 4]`.
    pub colors_b64: String,
    /// Base64 little-endian `u32[index_count]`.
    pub indices_b64: String,
    /// Optional base64 little-endian `u16[vertex_count]` bone indices for SKIN meshes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bone_indices_b64: Option<String>,
    pub is_skin: bool,
    pub is_camera_aligned: bool,
    pub is_camera_oriented: bool,
    pub is_two_sided: bool,
    pub is_house_color_mesh: bool,
    pub has_explicit_vertex_colors: bool,
    pub local_transform: [f32; 16],
    pub material: WireW3DMaterial,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireW3DMaterial {
    pub name: String,
    pub diffuse: [f32; 3],
    pub specular: [f32; 3],
    pub emissive: [f32; 3],
    pub shininess: f32,
    pub opacity: f32,
    pub blend_mode: String,
    pub alpha_test: bool,
    pub alpha_ref: f32,
    pub texture_name: Option<String>,
    pub uses_zhc_texture: bool,
    pub u_per_sec: f32,
    pub v_per_sec: f32,
    pub u_scale: f32,
    pub v_scale: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireW3DHierarchy {
    pub name: String,
    pub pivots: Vec<WireW3DPivot>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireW3DPivot {
    pub name: String,
    pub parent_index: i32,
    /// Conjugated Y-up local matrix (column-major 16 floats).
    pub local_matrix: [f32; 16],
    /// Conjugated Y-up bind-pose global matrix (column-major 16 floats).
    pub bind_global_matrix: [f32; 16],
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireW3DHlodSubObject {
    pub mesh_name: String,
    pub bone_index: u32,
    pub is_aggregate: bool,
    pub is_emitter: bool,
    pub is_dazzle: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireW3DAnimation {
    pub name: String,
    pub frame_rate: u32,
    pub num_frames: u32,
    /// Pre-sampled bone global matrices (column-major 16 floats) per keyframe,
    /// capped for compact prototyping transfer.
    pub pivot_count: usize,
    pub sample_frames: Vec<f32>,
    /// Base64 little-endian `f32[sample_frames.len() * pivot_count * 16]`.
    pub global_matrices_b64: String,
}

// ---------------------------------------------------------------------------
// Inbound client commands (WS / POST)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ClientCommand {
    Action {
        #[serde(rename = "sourceId")]
        source_id: u32,
        name: String,
        location: Option<[f32; 3]>,
        #[serde(rename = "targetId")]
        target_id: Option<u32>,
    },
    Select {
        ids: Vec<u32>,
        #[serde(default)]
        additive: bool,
    },
    Move {
        ids: Vec<u32>,
        destination: [f32; 3],
    },
    AttackMove {
        ids: Vec<u32>,
        destination: [f32; 3],
    },
    AttackTarget {
        ids: Vec<u32>,
        #[serde(rename = "targetId")]
        target_id: u32,
    },
    Stop {
        ids: Vec<u32>,
    },
    Guard {
        ids: Vec<u32>,
        position: [f32; 3],
    },
    BuildStructure {
        #[serde(rename = "builderIds")]
        builder_ids: Vec<u32>,
        #[serde(rename = "templateName")]
        template_name: String,
        location: [f32; 3],
    },
    TrainUnit {
        #[serde(rename = "producerId")]
        producer_id: u32,
        #[serde(rename = "templateName")]
        template_name: String,
        #[serde(default = "default_one")]
        quantity: u32,
    },
    Sell {
        #[serde(rename = "objectId")]
        object_id: u32,
    },
    SimControl {
        paused: Option<bool>,
        speed: Option<f32>,
        step: Option<u32>,
    },
    LoadMap {
        #[serde(rename = "mapPath")]
        map_path: String,
        seed: Option<u32>,
    },
    RequestWorld,
}

fn default_one() -> u32 {
    1
}

/// HTTP and reconnects need the current shroud. Live subscribers receive
/// only changes. Both views share the same immutable actors and effects.
#[derive(Debug, Clone, Serialize)]
pub struct PublishedFrame {
    #[serde(flatten)]
    frame: Arc<WireFrame>,
    #[serde(rename = "fowGrid", skip_serializing_if = "Option::is_none")]
    retained_grid: Option<Arc<WireFowGrid>>,
}

impl PublishedFrame {
    pub fn new(frame: Arc<WireFrame>) -> Self {
        Self {
            frame,
            retained_grid: None,
        }
    }

    /// Install the full snapshot and return a cheap stream delta. Never carry
    /// a grid across a map change or an explicit shroud deactivation.
    pub fn publish(&mut self, next: Arc<WireFrame>) -> Self {
        self.retained_grid = if next.fow_grid.is_none()
            && next.world_revision == self.frame.world_revision
            && next.fow_revision == self.frame.fow_revision
        {
            self.frame
                .fow_grid
                .clone()
                .or_else(|| self.retained_grid.take())
        } else {
            None
        };
        self.frame = Arc::clone(&next);
        Self::new(next)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ServerMessage {
    Frame {
        data: PublishedFrame,
    },
    #[serde(rename_all = "camelCase")]
    WorldChanged {
        world_revision: u64,
        map_path: String,
    },
    Ack {
        command: String,
        ok: bool,
        detail: Option<String>,
    },
    Error {
        message: String,
    },
}
