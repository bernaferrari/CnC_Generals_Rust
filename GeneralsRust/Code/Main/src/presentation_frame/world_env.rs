use super::*;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_game_data::{
    GlobalData as AuthoredGlobalData, MAX_GLOBAL_LIGHTS, TIME_OF_DAY_COUNT,
    TerrainLighting as AuthoredTerrainLighting, TimeOfDay,
};
use generals_sim::terrain::TerrainGeometry;
use std::sync::Arc;

use crate::read_or_recover;

/// GameData light frozen for Main's WGPU presentation path.
///
/// `light_pos` deliberately stays in the authored C++ W3D coordinate basis
/// (X/Y/Z, Z-up). Consumers that render in Main's Y-up basis must call
/// [`Self::render_light_pos`] rather than silently treating authored values as
/// WGPU coordinates. C++ `W3DDisplay::setTimeOfDay` loops all
/// `LightEnvironmentClass::MAX_LIGHTS` object lights and scales infantry copies.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct PresentationPrimaryGlobalLight {
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    pub light_pos: [f32; 3],
    /// `NumberGlobalLights` admits this object-scene directional light.
    /// Terrain still receives its authored index-zero values, matching the
    /// existing Display/TerrainVisual path even when no object light is live.
    pub object_light_active: bool,
}

impl PresentationPrimaryGlobalLight {
    fn from_authored(source: &AuthoredTerrainLighting, object_light_active: bool) -> Self {
        Self {
            ambient: [source.ambient.r, source.ambient.g, source.ambient.b],
            diffuse: [source.diffuse.r, source.diffuse.g, source.diffuse.b],
            light_pos: [source.light_pos.x, source.light_pos.y, source.light_pos.z],
            object_light_active,
        }
    }

    fn from_row(row: [f32; 9], object_light_active: bool) -> Self {
        Self {
            ambient: [row[0], row[1], row[2]],
            diffuse: [row[3], row[4], row[5]],
            light_pos: [row[6], row[7], row[8]],
            object_light_active,
        }
    }

    /// Convert authored C++ W3D X/Y/Z (Z-up) to Main's X/Z/Y (Y-up) render
    /// basis. This is the same conversion used for dynamic W3D scene lights.
    #[inline]
    pub fn render_light_pos(self) -> [f32; 3] {
        [self.light_pos[0], self.light_pos[2], self.light_pos[1]]
    }

    /// C++ `W3DScene::updateFixedLightEnvironments` infantry copy: scale
    /// ambient/diffuse and cap each channel at 1.0.
    #[inline]
    pub fn scaled_for_infantry(self, scale: f32) -> Self {
        Self {
            ambient: [
                (self.ambient[0] * scale).min(1.0),
                (self.ambient[1] * scale).min(1.0),
                (self.ambient[2] * scale).min(1.0),
            ],
            diffuse: [
                (self.diffuse[0] * scale).min(1.0),
                (self.diffuse[1] * scale).min(1.0),
                (self.diffuse[2] * scale).min(1.0),
            ],
            ..self
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct FrozenGlobalLights {
    object: [PresentationPrimaryGlobalLight; MAX_GLOBAL_LIGHTS],
    terrain: [PresentationPrimaryGlobalLight; MAX_GLOBAL_LIGHTS],
    infantry_scale: f32,
}

#[cfg(test)]
fn infantry_light_scale_for(global_data: &AuthoredGlobalData, time_index: usize) -> f32 {
    // C++ W3DScene.cpp:856-860 — script override wins when not -1.
    if global_data.lighting.script_override_infantry_light_scale != -1.0 {
        global_data.lighting.script_override_infantry_light_scale
    } else {
        global_data
            .lighting.infantry_light_scale
            .get(time_index)
            .copied()
            .unwrap_or(1.5)
    }
}

#[cfg(test)]
fn freeze_all_game_data_lighting(global_data: &AuthoredGlobalData) -> Option<FrozenGlobalLights> {
    let time_index = match global_data.lighting.time_of_day {
        TimeOfDay::Invalid => return None,
        time_of_day => time_of_day as usize,
    };
    if time_index >= TIME_OF_DAY_COUNT {
        return None;
    }
    let active = global_data
        .lighting.num_global_lights
        .clamp(0, MAX_GLOBAL_LIGHTS as i32) as usize;
    let mut object = [PresentationPrimaryGlobalLight::default(); MAX_GLOBAL_LIGHTS];
    let mut terrain = [PresentationPrimaryGlobalLight::default(); MAX_GLOBAL_LIGHTS];
    for i in 0..MAX_GLOBAL_LIGHTS {
        object[i] = PresentationPrimaryGlobalLight::from_authored(
            &global_data.lighting.terrain_objects_lighting[time_index][i],
            i < active,
        );
        terrain[i] = PresentationPrimaryGlobalLight::from_authored(
            &global_data.lighting.terrain_lighting[time_index][i],
            i < active,
        );
    }
    Some(FrozenGlobalLights {
        object,
        terrain,
        infantry_scale: infantry_light_scale_for(global_data, time_index),
    })
}

/// Freeze the exact primary GameData lighting pair for the active authored
/// time of day. Unknown/invalid time-of-day state is deliberately omitted:
/// callers preserve any explicit map metadata rather than inventing a name or
/// time-based lighting fallback.
#[cfg(test)]
pub(crate) fn freeze_primary_game_data_lighting(
    global_data: &AuthoredGlobalData,
) -> Option<(
    PresentationPrimaryGlobalLight,
    PresentationPrimaryGlobalLight,
)> {
    let frozen = freeze_all_game_data_lighting(global_data)?;
    Some((frozen.object[0], frozen.terrain[0]))
}

fn freeze_receiving_lighting(logic: &GameLogic) -> Option<FrozenGlobalLights> {
    let rules = logic.lighting_rules();
    let index = match rules.time_of_day {
        TimeOfDay::Invalid => return None,
        time => time as usize,
    };
    let count = rules.num_global_lights.clamp(0, MAX_GLOBAL_LIGHTS as i32) as usize;
    let object = std::array::from_fn(|i| {
        PresentationPrimaryGlobalLight::from_authored(&rules.objects[index][i], i < count)
    });
    let terrain = std::array::from_fn(|i| {
        PresentationPrimaryGlobalLight::from_authored(&rules.terrain[index][i], i < count)
    });
    let infantry_scale = if rules.infantry_override != -1.0 {
        rules.infantry_override
    } else {
        rules.infantry_light_scale[index]
    };
    Some(FrozenGlobalLights {
        object,
        terrain,
        infantry_scale,
    })
}

/// Terrain lighting for a detached map candidate, taken from its own world.
pub(crate) fn freeze_receiving_terrain_lights(
    logic: &GameLogic,
) -> [Option<PresentationPrimaryGlobalLight>; MAX_GLOBAL_LIGHTS] {
    let frozen = freeze_receiving_lighting(logic);
    std::array::from_fn(|index| frozen.as_ref().map(|lights| lights.terrain[index]))
}

fn light_from_map_channels(
    ambient: Option<[f32; 3]>,
    diffuse: Option<[f32; 3]>,
    light_pos: Option<[f32; 3]>,
) -> Option<PresentationPrimaryGlobalLight> {
    Some(PresentationPrimaryGlobalLight {
        ambient: ambient?,
        diffuse: diffuse?,
        light_pos: light_pos?,
        object_light_active: true,
    })
}

fn merge_map_and_frozen_lights(
    meta: Option<&crate::game_logic::script_loader::MapMetadata>,
    frozen: Option<FrozenGlobalLights>,
) -> (
    [Option<PresentationPrimaryGlobalLight>; MAX_GLOBAL_LIGHTS],
    [Option<PresentationPrimaryGlobalLight>; MAX_GLOBAL_LIGHTS],
    Option<f32>,
) {
    let mut object_global_lights = [None; MAX_GLOBAL_LIGHTS];
    let mut terrain_global_lights = [None; MAX_GLOBAL_LIGHTS];
    if let Some(frozen) = frozen {
        for i in 0..MAX_GLOBAL_LIGHTS {
            object_global_lights[i] = Some(frozen.object[i]);
            terrain_global_lights[i] = Some(frozen.terrain[i]);
        }
    }
    if let Some(map_object) = meta.and_then(|m| {
        light_from_map_channels(
            m.objects_ambient_color,
            m.objects_sun_color,
            m.objects_sun_direction,
        )
    }) {
        object_global_lights[0] = Some(map_object);
    }
    if let Some(map_terrain) =
        meta.and_then(|m| light_from_map_channels(m.ambient_color, m.sun_color, m.sun_direction))
    {
        terrain_global_lights[0] = Some(map_terrain);
    }
    if let Some(m) = meta {
        for (i, row) in m.objects_extra_lights.iter().take(2).enumerate() {
            object_global_lights[i + 1] =
                Some(PresentationPrimaryGlobalLight::from_row(*row, true));
        }
        for (i, row) in m.terrain_extra_lights.iter().take(2).enumerate() {
            terrain_global_lights[i + 1] =
                Some(PresentationPrimaryGlobalLight::from_row(*row, true));
        }
    }
    let infantry_light_scale = frozen.map(|f| f.infantry_scale);
    (
        object_global_lights,
        terrain_global_lights,
        infantry_light_scale,
    )
}

pub use generals_game_domain::terrain::RoadSegment as PresentationRoadSegment;

/// Compact bridge segment (start/end world xyz, width, template).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PresentationBridgeSegment {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub width: f32,
    pub template_name: String,
}

/// World/environment identity frozen for the render pass.
///
/// Lets lighting / shell / map-name / bounds / heightmap-hint / roads consumers avoid
/// re-locking live `GameLogic` mid-frame when a presentation snapshot is set.
/// Fail-closed: not a full SAGE heightmap mesh or dirty-rect road stream.
/// Frozen terrain source-tile class for visual bake without live GameLogic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PresentationTerrainTextureClass {
    pub first_tile: i32,
    pub num_tiles: i32,
    pub width: i32,
    pub name: String,
}

/// Serializable copy of the per-blend metadata used by a runtime heightmap.
///
/// `BlendTileInfo` belongs to the optional GameClient crate, while a
/// `PresentationRuntimeHeightmap` must also be representable without that
/// feature.  Keep the snapshot-owned form here so a presentation frame does
/// not discard the alpha/flip metadata needed to rebuild its terrain mesh.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresentationBlendTileInfo {
    pub blend_ndx: i32,
    pub horiz: u8,
    pub vert: u8,
    pub right_diagonal: u8,
    pub left_diagonal: u8,
    pub inverted: u8,
    pub long_diagonal: u8,
    pub custom_blend_edge_class: i32,
}

impl Default for PresentationBlendTileInfo {
    fn default() -> Self {
        // Match `game_client::terrain::textures::BlendTileInfo::new()`.
        Self {
            blend_ndx: 0,
            horiz: 0,
            vert: 0,
            right_diagonal: 0,
            left_diagonal: 0,
            inverted: 0,
            long_diagonal: 0,
            custom_blend_edge_class: -1,
        }
    }
}

impl PresentationBlendTileInfo {
    #[cfg(feature = "game_client")]
    fn from_game_client(tile: &game_client::terrain::textures::BlendTileInfo) -> Self {
        Self {
            blend_ndx: tile.blend_ndx,
            horiz: tile.horiz,
            vert: tile.vert,
            right_diagonal: tile.right_diagonal,
            left_diagonal: tile.left_diagonal,
            inverted: tile.inverted,
            long_diagonal: tile.long_diagonal,
            custom_blend_edge_class: tile.custom_blend_edge_class,
        }
    }

    #[cfg(feature = "game_client")]
    fn to_game_client(&self) -> game_client::terrain::textures::BlendTileInfo {
        game_client::terrain::textures::BlendTileInfo {
            blend_ndx: self.blend_ndx,
            horiz: self.horiz,
            vert: self.vert,
            right_diagonal: self.right_diagonal,
            left_diagonal: self.left_diagonal,
            inverted: self.inverted,
            long_diagonal: self.long_diagonal,
            custom_blend_edge_class: self.custom_blend_edge_class,
        }
    }
}

/// Frozen runtime heightmap for terrain-visual bake without live GameLogic.
/// Mirrors all `game_client::terrain::height_map::HeightMap` data used by the
/// terrain bake, including secondary blend metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PresentationRuntimeHeightmap {
    /// Immutable provenance: samples were frozen from the receiving Core byte grid.
    /// Historical and authored synthetic payloads retain their existing mapping.
    #[serde(default)]
    pub source_byte_heights: bool,
    pub width: u32,
    pub height: u32,
    pub heights: Vec<f32>,
    pub max_height: f32,
    pub scale: f32,
    pub min_height: f32,
    #[serde(default)]
    pub lowest_ground: f32,
    pub height_range: f32,
    pub border_size: i32,
    pub tile_ndxes: Vec<i16>,
    pub blend_tile_ndxes: Vec<i16>,
    #[serde(default)]
    pub extra_blend_tile_ndxes: Vec<i16>,
    /// C++ `m_blendedTiles`, required to recover normal extra-blend alpha and
    /// winding information after the immutable presentation hand-off.
    #[serde(default)]
    pub blended_tiles: Vec<PresentationBlendTileInfo>,
    /// C++ `m_extraBlendedTiles`, the fallback metadata bank for extra blend.
    #[serde(default)]
    pub extra_blended_tiles: Vec<PresentationBlendTileInfo>,
    #[serde(default)]
    pub cliff_info: Vec<crate::game_logic::script_loader::CliffInfo>,
    #[serde(default)]
    pub cliff_info_ndxes: Vec<i16>,
    #[serde(default)]
    pub adjust_cliff_textures: bool,
    pub draw_origin_x: i32,
    pub draw_origin_y: i32,
    pub draw_width: i32,
    pub draw_height: i32,
}

impl PresentationRuntimeHeightmap {
    #[cfg(feature = "game_client")]
    pub fn from_height_map(hm: &game_client::terrain::height_map::HeightMap) -> Self {
        Self {
            source_byte_heights: false,
            width: hm.width,
            height: hm.height,
            heights: hm.heights.clone(),
            max_height: hm.max_height,
            scale: hm.scale,
            min_height: hm.min_height,
            lowest_ground: hm.lowest_ground,
            height_range: hm.height_range,
            border_size: hm.border_size,
            tile_ndxes: hm.tile_ndxes.clone(),
            blend_tile_ndxes: hm.blend_tile_ndxes.clone(),
            extra_blend_tile_ndxes: hm.extra_blend_tile_ndxes.clone(),
            blended_tiles: hm
                .blended_tiles
                .iter()
                .map(PresentationBlendTileInfo::from_game_client)
                .collect(),
            extra_blended_tiles: hm
                .extra_blended_tiles
                .iter()
                .map(PresentationBlendTileInfo::from_game_client)
                .collect(),
            cliff_info: hm.cliff_info.iter().map(crate::game_logic::script_loader::CliffInfo::from_game_client).collect(),
            cliff_info_ndxes: hm.cliff_info_ndxes.clone(),
            adjust_cliff_textures: hm.adjust_cliff_textures,
            draw_origin_x: hm.draw_origin_x,
            draw_origin_y: hm.draw_origin_y,
            draw_width: hm.draw_width,
            draw_height: hm.draw_height,
        }
    }

    #[cfg(feature = "game_client")]
    pub fn to_height_map(&self) -> game_client::terrain::height_map::HeightMap {
        game_client::terrain::height_map::HeightMap {
            width: self.width,
            height: self.height,
            heights: self.heights.clone(),
            max_height: self.max_height,
            scale: self.scale,
            min_height: self.min_height,
            lowest_ground: self.lowest_ground,
            height_range: self.height_range,
            border_size: self.border_size,
            tile_ndxes: self.tile_ndxes.clone(),
            blend_tile_ndxes: self.blend_tile_ndxes.clone(),
            extra_blend_tile_ndxes: self.extra_blend_tile_ndxes.clone(),
            blended_tiles: self
                .blended_tiles
                .iter()
                .map(PresentationBlendTileInfo::to_game_client)
                .collect(),
            extra_blended_tiles: self
                .extra_blended_tiles
                .iter()
                .map(PresentationBlendTileInfo::to_game_client)
                .collect(),
            cliff_info: self.cliff_info.iter().map(|entry| entry.to_game_client()).collect(),
            cliff_info_ndxes: self.cliff_info_ndxes.clone(),
            adjust_cliff_textures: self.adjust_cliff_textures,
            draw_origin_x: self.draw_origin_x,
            draw_origin_y: self.draw_origin_y,
            draw_width: self.draw_width,
            draw_height: self.draw_height,
        }
    }

    pub fn is_usable(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.heights.len() == (self.width as usize).saturating_mul(self.height as usize)
    }

    /// C++ `m_extraBlendTilePositions`: `i | (j << 16)` for cells with extra blend.
    pub fn extra_blend_tile_positions(&self) -> Vec<u32> {
        let width = self.width as i32;
        let height = self.height as i32;
        if width < 2 || height < 2 {
            return Vec::new();
        }
        let mut positions = Vec::new();
        for j in 0..(height - 1) {
            for i in 0..(width - 1) {
                let ndx = (j * width + i) as usize;
                if self.extra_blend_tile_ndxes.get(ndx).copied().unwrap_or(0) > 0 {
                    positions.push((i as u32) | ((j as u32) << 16));
                }
            }
        }
        positions
    }
}

/// C++ PolygonTrigger water geometry in its authored X/Y ground, Z height basis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PresentationWaterArea {
    pub points: Vec<[f32; 3]>,
    pub is_river: bool,
    pub river_start: i32,
}

impl PresentationWaterArea {
    fn from_trigger(trigger: &game_engine::polygon_trigger::PolygonTrigger) -> Option<Self> {
        if !trigger.is_water_area() || trigger.get_num_points() <= 2 {
            return None;
        }
        let mut points = Vec::with_capacity(trigger.get_num_points() as usize);
        for i in 0..trigger.get_num_points() {
            let point = trigger.get_point(i)?;
            points.push([point.x as f32, point.y as f32, point.z as f32]);
        }
        Some(Self {
            points,
            is_river: trigger.is_river(),
            river_start: trigger.get_river_start(),
        })
    }

    #[cfg(feature = "game_client")]
    pub fn to_terrain_water_area(&self) -> game_client::terrain::terrain_visual::TerrainWaterArea {
        game_client::terrain::terrain_visual::TerrainWaterArea {
            // Main's WGPU terrain uses Y-up and X/Z ground.
            points: self.points.iter().map(|[x, y, z]| [*x, *z, *y]).collect(),
            is_river: self.is_river,
            river_start: self.river_start,
        }
    }
}

/// Immutable authored map decal definition, not runtime scorch authority.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresentationTerrainScorch {
    pub location: [f32; 3],
    pub radius: f32,
    pub kind: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PresentationWorldEnv {
    /// GameData value captured from this receiving world.
    #[serde(default)]
    pub use_3way_terrain_blends: Option<i32>,
    #[serde(default)]
    pub terrain_definitions: Option<Arc<game_engine::common::ini::ini_terrain::TerrainTypes>>,
    /// Road art frozen from the same session as the map geometry.
    #[serde(default)]
    pub terrain_roads: Arc<game_engine::common::ini::ini_road::TerrainRoadPresentation>,
    #[serde(default)]
    pub terrain_motion: PresentationTerrainMotion,
    #[serde(default)]
    pub authored_scorches: Vec<PresentationTerrainScorch>,
    pub map_name: String,
    /// Snow weather residual for mesh model-condition SNOW bank.
    #[serde(default)]
    pub is_snow: bool,
    /// Raw TIME_OF_DAY_NIGHT observation (indicator colors, ambient sound),
    /// NOT gated by ForceModelsToFollowTimeOfDay.
    #[serde(default)]
    pub is_night: bool,
    /// Mesh model-condition NIGHT bank. C++ Object.cpp:2971-2973 only drives
    /// MODELCONDITION_NIGHT when ForceModelsToFollowTimeOfDay is set.
    #[serde(default)]
    pub night_model_condition: bool,
    pub world_min: [f32; 3],
    pub world_max: [f32; 3],
    pub heightmap_hint: Option<String>,
    /// Script/map skybox enable.
    pub skybox_enabled: bool,
    /// Optional skybox texture names (front, back, left, right, top).
    pub skybox_textures: Option<[String; 5]>,
    /// Optional trailing GlobalLighting word, packed as authored by the map.
    #[serde(default)]
    pub shadow_color_argb: Option<u32>,
    pub sun_direction: Option<[f32; 3]>,
    pub sun_color: Option<[f32; 3]>,
    pub ambient_color: Option<[f32; 3]>,
    pub fog_color: Option<[f32; 3]>,
    pub fog_start: Option<f32>,
    pub fog_end: Option<f32>,
    /// Frozen C++ GlobalData shroud levels used by the W3D fogged-light
    /// environment. These are presentation inputs, never a live FOW query.
    #[serde(default = "default_clear_alpha")]
    pub clear_alpha: u8,
    #[serde(default = "default_fog_alpha")]
    pub fog_alpha: u8,
    /// Primary `TerrainObjectsLighting*` GameData record for the active TOD.
    /// This is distinct from terrain lighting: C++ applies the former to the
    /// W3D scene and the latter to TerrainVisual.
    #[serde(default)]
    pub primary_object_lighting: Option<PresentationPrimaryGlobalLight>,
    /// Primary `TerrainLighting*` GameData record for the active TOD.
    #[serde(default)]
    pub primary_terrain_lighting: Option<PresentationPrimaryGlobalLight>,
    /// C++ `W3DDisplay::setTimeOfDay` loops 3 object-scene lights.
    #[serde(default)]
    pub object_global_lights: [Option<PresentationPrimaryGlobalLight>; MAX_GLOBAL_LIGHTS],
    /// Authored terrain lights 0..2 for TerrainVisual.
    #[serde(default)]
    pub terrain_global_lights: [Option<PresentationPrimaryGlobalLight>; MAX_GLOBAL_LIGHTS],
    /// Track-pool limits admitted from this world's GameData.
    #[serde(default)]
    pub terrain_track_rules: game_engine::common::ini::ini_game_data::TerrainTrackRules,
    /// Water plane and shoreline inputs from the receiving world's GameData.
    #[serde(default)]
    pub terrain_water_rules: game_engine::common::ini::ini_game_data::TerrainWaterRules,
    /// Effective Water.ini content for this receiving presentation.
    #[serde(default)]
    pub terrain_water: game_engine::common::ini::ini_water::WaterPresentation,
    /// C++ `m_scriptOverrideInfantryLightScale` or `m_infantryLightScale[tod]`.
    #[serde(default)]
    pub infantry_light_scale: Option<f32>,
    /// Placed-object count from last parsed map metadata (prewarm signature).
    pub map_object_count: u32,
    pub has_map_metadata: bool,
    /// First N map-object template names for model prewarm (observe path).
    /// Fail-closed: not full ThingTemplate graph.
    pub prewarm_template_names: Arc<[String]>,
    /// Coarse height samples for minimap/terrain (row-major, width×height).
    /// Fail-closed: not full SAGE heightmap mesh / bilinear retail sample grid.
    pub height_grid_w: u32,
    pub height_grid_h: u32,
    pub height_samples: Arc<[f32]>,
    /// True when at least one sample came from live terrain (not empty default).
    pub height_samples_from_terrain: bool,
    /// Map road segments frozen for terrain-road bake without live GameLogic.
    pub road_segments: Arc<[PresentationRoadSegment]>,
    /// Bridge segments frozen for terrain-road bake.
    pub bridge_segments: Vec<PresentationBridgeSegment>,
    /// Same authored order as bridge_segments. TerrainLogic prepends live bridges.
    #[serde(default)]
    pub bridge_damage: Vec<generals_sim::object::BodyDamageType>,
    /// Map water polygons frozen from this GameLogic instance for WGPU.
    #[serde(default)]
    pub water_areas: Vec<PresentationWaterArea>,
    /// Full runtime heightmap freeze for terrain-visual bake (no live GameLogic).
    pub runtime_heightmap: Option<Arc<PresentationRuntimeHeightmap>>,
    /// Terrain texture classes freeze for source-tile bake without live GameLogic.
    pub terrain_texture_classes: Vec<PresentationTerrainTextureClass>,
    /// Map InitialCameraPosition waypoint (C++ startNewGame lookAt), not the
    /// script MOVE_CAMERA_TO queue (`PresentationFrame.camera_focus`).
    #[serde(default)]
    pub initial_camera_position: Option<[f32; 3]>,
}

const COARSE_HEIGHT_GRID_WIDTH: u32 = 64;
const COARSE_HEIGHT_GRID_HEIGHT: u32 = 64;

#[derive(Clone)]
struct CoarseHeightGrid {
    samples: Arc<[f32]>,
    has_terrain: bool,
}

impl CoarseHeightGrid {
    fn sample(
        (wmin, wmax): (glam::Vec3, glam::Vec3),
        mut height_at: impl FnMut(glam::Vec3) -> Option<f32>,
    ) -> Self {
        let span_x = (wmax.x - wmin.x).max(1.0);
        let span_z = (wmax.z - wmin.z).max(1.0);
        let mut samples =
            vec![0.0; (COARSE_HEIGHT_GRID_WIDTH * COARSE_HEIGHT_GRID_HEIGHT) as usize];
        let mut has_terrain = false;
        for (y, row) in samples
            .as_chunks_mut::<{ COARSE_HEIGHT_GRID_WIDTH as usize }>().0.iter_mut()
            .enumerate()
        {
            let v = (y as f32 + 0.5) / COARSE_HEIGHT_GRID_HEIGHT as f32;
            let z = wmin.z + v * span_z;
            for (x, height) in row.iter_mut().enumerate() {
                let u = (x as f32 + 0.5) / COARSE_HEIGHT_GRID_WIDTH as f32;
                let world = glam::Vec3::new(wmin.x + u * span_x, 0.0, z);
                if let Some(h) = height_at(world) {
                    *height = h;
                    has_terrain = true;
                }
            }
        }
        Self {
            samples: samples.into(),
            has_terrain,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CoarseBridgeDeck {
    bounds: [u32; 4],
    corners: [[u32; 3]; 4],
    rubble: bool,
}

impl CoarseBridgeDeck {
    fn from_bridge<Name, Layer: Copy>(bridge: &generals_sim::terrain::Bridge<Name, Layer>) -> Self {
        let bounds = bridge.get_bounds();
        let info = bridge.get_bridge_info();
        Self {
            bounds: [bounds.lo.x, bounds.lo.y, bounds.hi.x, bounds.hi.y].map(f32::to_bits),
            corners: [info.from_left, info.from_right, info.to_left, info.to_right]
                .map(|point| [point.x, point.y, point.z].map(f32::to_bits)),
            rubble: info.cur_damage_state == generals_sim::object::BodyDamageType::Rubble,
        }
    }
}

fn coarse_bridge_decks(
    geometry: &TerrainGeometry<AsciiString>,
) -> impl Iterator<Item = CoarseBridgeDeck> + '_ {
    geometry.bridges.iter().map(CoarseBridgeDeck::from_bridge)
}

pub(crate) struct CachedCoarseHeightGrid {
    owner: std::sync::Weak<std::sync::RwLock<gamelogic::terrain::TerrainLogic>>,
    height_revision: u64,
    bounds: [u32; 4],
    bridges: Vec<CoarseBridgeDeck>,
    grid: CoarseHeightGrid,
}

impl CachedCoarseHeightGrid {
    fn reuse(
        &self,
        owner: &Arc<std::sync::RwLock<gamelogic::terrain::TerrainLogic>>,
        geometry: &TerrainGeometry<AsciiString>,
        bounds: (glam::Vec3, glam::Vec3),
    ) -> Option<CoarseHeightGrid> {
        (self.owner.as_ptr() == Arc::as_ptr(owner)
            && self.height_revision == geometry.height_map.revision()
            && self.bounds == Self::bounds_key(bounds)
            // TerrainLogic's first matching span wins even when rubble.
            // Compare the live list in order, without allocating on a hit.
            && coarse_bridge_decks(geometry).eq(self.bridges.iter().copied()))
        .then(|| self.grid.clone())
    }

    fn new(
        owner: &Arc<std::sync::RwLock<gamelogic::terrain::TerrainLogic>>,
        geometry: &TerrainGeometry<AsciiString>,
        bounds: (glam::Vec3, glam::Vec3),
        grid: CoarseHeightGrid,
    ) -> Self {
        Self {
            owner: Arc::downgrade(owner),
            height_revision: geometry.height_map.revision(),
            bounds: Self::bounds_key(bounds),
            bridges: coarse_bridge_decks(geometry).collect(),
            grid,
        }
    }

    fn bounds_key((wmin, wmax): (glam::Vec3, glam::Vec3)) -> [u32; 4] {
        [wmin.x, wmin.z, wmax.x, wmax.z].map(f32::to_bits)
    }
}

/// W3DTerrainVisual keeps one WorldHeightMap for the admitted map. A match
/// freezes its projection after simulation updates and shares the immutable
/// payload with every viewer until heights, materials or cliff rules change.
#[derive(Debug, Default)]
pub(crate) struct PresentationTerrainCache {
    owner: std::sync::Weak<std::sync::RwLock<gamelogic::terrain::TerrainLogic>>,
    source: Option<std::sync::Weak<()>>,
    height_revision: u64,
    snapshot: Option<Arc<PresentationRuntimeHeightmap>>,
}

impl PresentationTerrainCache {
    pub(crate) fn invalidate(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn resolve(
        &mut self,
        logic: &GameLogic,
        height_map: &generals_sim::terrain::TerrainHeightMap,
    ) -> Option<Arc<PresentationRuntimeHeightmap>> {
        let owner = logic.services.world_services.terrain();
        let source = logic.terrain_projection_source();
        let adjust = logic.lighting_rules().adjust_cliff_textures;
        if self.owner.as_ptr() != Arc::as_ptr(owner)
            || self.height_revision != height_map.revision()
            || self.source.as_ref().map(std::sync::Weak::as_ptr) != source.map(Arc::as_ptr)
            || self.snapshot.as_ref().is_some_and(|map| map.adjust_cliff_textures != adjust)
        {
            self.snapshot = logic
                .terrain_heightmap_snapshot_with_height_map(height_map)
                .map(|mut snapshot| {
                    snapshot.adjust_cliff_textures = adjust;
                    Arc::new(snapshot)
                });
            self.owner = Arc::downgrade(owner);
            self.source = source.map(Arc::downgrade);
            self.height_revision = height_map.revision();
        }
        self.snapshot.clone()
    }
}

impl PresentationWorldEnv {
    pub fn from_logic(logic: &GameLogic) -> Self {
        Self::from_logic_with_runtime_heightmap(logic, None)
    }

    /// Read-only queries can supply a prior freeze. Without one they sample
    /// the current terrain once, leaving the match cache untouched.
    pub(crate) fn from_logic_with_runtime_heightmap(
        logic: &GameLogic,
        runtime_heightmap: Option<Arc<PresentationRuntimeHeightmap>>,
    ) -> Self {
        Self::from_logic_with_height_grid(logic, runtime_heightmap, None)
    }

    pub(super) fn from_receiving_logic(
        logic: &mut GameLogic,
        runtime_heightmap: Option<Arc<PresentationRuntimeHeightmap>>,
    ) -> Self {
        let bounds = logic.world_bounds();
        let (height_grid, runtime_heightmap) = {
            let owner = logic.services.world_services.terrain();
            let terrain = read_or_recover(owner);
            let geometry = terrain.geometry();
            let has_core_grid = geometry.height_map.has_height_map();
            let reused = logic
                .work.snapshot_cache.cached_coarse_height_grid
                .as_ref()
                .filter(|_| has_core_grid)
                .and_then(|cached| cached.reuse(owner, geometry, bounds));
            let height_grid = if let Some(grid) = reused {
                grid
            } else {
                let grid = CoarseHeightGrid::sample(bounds, |world| {
                    logic.terrain_height_with_geometry(world, geometry)
                });
                // Detached/no-map samplers have independent fallback sources.
                // Keep their exact current query and drop any unloaded grid.
                logic.work.snapshot_cache.cached_coarse_height_grid = has_core_grid
                    .then(|| CachedCoarseHeightGrid::new(owner, geometry, bounds, grid.clone()));
                grid
            };
            // Reuse this read loan. A second lock could observe a different
            // terrain revision or deadlock behind a pending writer.
            let runtime_heightmap = if runtime_heightmap.is_some() {
                runtime_heightmap
            } else {
                let mut cache = std::mem::take(&mut logic.work.snapshot_cache.terrain_heightmap);
                let frozen = cache.resolve(logic, &geometry.height_map);
                logic.work.snapshot_cache.terrain_heightmap = cache;
                frozen
            };
            (height_grid, runtime_heightmap)
        };
        Self::from_logic_with_height_grid(logic, runtime_heightmap, Some(height_grid))
    }

    fn from_logic_with_height_grid(
        logic: &GameLogic,
        runtime_heightmap: Option<Arc<PresentationRuntimeHeightmap>>,
        height_grid: Option<CoarseHeightGrid>,
    ) -> Self {
        let (wmin, wmax) = logic.world_bounds();
        let meta = logic.last_parsed_map_settings_ref();
        let heightmap_hint = logic
            .heightmap_hint()
            .and_then(|p| p.to_str().map(|s| s.to_string()))
            .or_else(|| {
                meta.as_ref()
                    .and_then(|m| m.heightmap_path.as_ref())
                    .and_then(|p| p.to_str().map(|s| s.to_string()))
            });
        let (height_grid, water_areas, runtime_heightmap, bridge_damage) = {
            let terrain = read_or_recover(logic.services.world_services.terrain());
            // Receiving frames already resolved both grids together, including
            // absence. Only an uncached read-only query needs a local freeze.
            let runtime_heightmap = if height_grid.is_some() {
                runtime_heightmap
            } else {
                runtime_heightmap.or_else(|| {
                    PresentationTerrainCache::default().resolve(logic, terrain.height_map())
                })
            };
            let height_grid = height_grid.unwrap_or_else(|| {
                CoarseHeightGrid::sample((wmin, wmax), |world| {
                    logic.terrain_height_with_geometry(world, terrain.geometry())
                })
            });
            // W3DWater::renderWater traverses the receiving region table in order.
            let water_areas = terrain
                .regions()
                .triggers()
                .get_triggers()
                .iter()
                .filter_map(PresentationWaterArea::from_trigger)
                .collect();
            let mut bridge_damage = vec![
                generals_sim::object::BodyDamageType::Pristine;
                terrain.map_state().authored_bridges().len()
            ];
            for bridge in terrain.geometry().bridges.iter() {
                let info = bridge.get_bridge_info();
                if let Some(state) = bridge_damage.get_mut(info.bridge_index as usize) {
                    *state = info.cur_damage_state;
                }
            }
            (height_grid, water_areas, runtime_heightmap, bridge_damage)
        };

        let bridge_segments: Vec<PresentationBridgeSegment> = logic
            .terrain_bridge_segments_snapshot()
            .into_iter()
            .map(
                |(start, end, width, template_name)| PresentationBridgeSegment {
                    start: start.to_array(),
                    end: end.to_array(),
                    width,
                    template_name,
                },
            )
            .collect();
        let terrain_texture_classes: Vec<PresentationTerrainTextureClass> = logic
            .terrain_texture_classes_snapshot()
            .into_iter()
            .map(|c| PresentationTerrainTextureClass {
                first_tile: c.first_tile,
                num_tiles: c.num_tiles,
                width: c.width,
                name: c.name,
            })
            .collect();

        let (is_snow, night_model_condition) = current_model_environment(logic);
        // Drawable.cpp:4143/4173 pick night indicator colors straight from
        // time-of-day, ignoring ForceModelsToFollowTimeOfDay.
        let is_night = matches!(logic.lighting_rules().time_of_day, TimeOfDay::Night);

        // C++ W3DDisplay::setTimeOfDay applies all 3 object lights; TerrainVisual
        // uses the terrain array. Map objects-lighting wins for units/shadows.
        let (object_global_lights, terrain_global_lights, infantry_light_scale) =
            merge_map_and_frozen_lights(None, freeze_receiving_lighting(logic));
        let primary_object_lighting = object_global_lights[0];
        let primary_terrain_lighting = terrain_global_lights[0];
        // Units/shadows: C++ W3DDisplay.cpp:2128 uses objects lighting, not terrain.
        let unit_light = primary_object_lighting;
        let lighting = logic.lighting_rules_baseline();
        let (clear_alpha, fog_alpha) = (lighting.clear_alpha, lighting.fog_alpha);
        Self {
            use_3way_terrain_blends: Some(logic.lighting_rules().use_3way_terrain_blends),
            terrain_motion: PresentationTerrainMotion::from_logic(logic),
            terrain_definitions: Some(Arc::clone(logic.effective_terrain_definitions())),
            terrain_roads: logic.terrain_road_presentation(),
            authored_scorches: meta
                .as_ref()
                .into_iter()
                .flat_map(|meta| &meta.authored_scorches)
                .map(|&(location, radius, kind)| PresentationTerrainScorch {
                    location,
                    radius,
                    kind,
                })
                .collect(),
            map_name: logic.get_current_map_name().trim().to_string(),
            is_snow,
            is_night,
            night_model_condition,
            world_min: [wmin.x, wmin.y, wmin.z],
            world_max: [wmax.x, wmax.y, wmax.z],
            heightmap_hint,
            skybox_enabled: logic.is_skybox_enabled(),
            skybox_textures: meta.as_ref().and_then(|m| m.skybox_textures.clone()),
            shadow_color_argb: meta.and_then(|m| m.shadow_color),
            sun_direction: unit_light
                .map(|l| l.light_pos)
                .or_else(|| meta.as_ref().and_then(|m| m.objects_sun_direction)),
            sun_color: unit_light
                .map(|l| l.diffuse)
                .or_else(|| meta.as_ref().and_then(|m| m.objects_sun_color)),
            ambient_color: unit_light
                .map(|l| l.ambient)
                .or_else(|| meta.as_ref().and_then(|m| m.objects_ambient_color)),
            // C++ SceneClass FogEnabled defaults false; GlobalLighting has no fog.
            fog_color: None,
            fog_start: None,
            fog_end: None,

            clear_alpha,
            fog_alpha,
            primary_object_lighting,
            primary_terrain_lighting,
            object_global_lights,
            terrain_global_lights,
            terrain_track_rules: logic.lighting_rules().terrain_tracks,
            terrain_water_rules: logic.lighting_rules().terrain_water_rules(),
            terrain_water: logic.lighting_rules().water_definitions.presentation(),
            infantry_light_scale,
            map_object_count: meta.as_ref().map(|m| m.objects.len() as u32).unwrap_or(0),
            has_map_metadata: meta.is_some(),
            prewarm_template_names: logic.prewarm_template_names(),
            height_grid_w: COARSE_HEIGHT_GRID_WIDTH,
            height_grid_h: COARSE_HEIGHT_GRID_HEIGHT,
            height_samples: height_grid.samples,
            height_samples_from_terrain: height_grid.has_terrain,
            road_segments: logic.terrain_road_segments(),
            bridge_segments,
            bridge_damage,
            water_areas,
            runtime_heightmap,
            terrain_texture_classes,
            initial_camera_position: meta
                .as_ref()
                .and_then(|m| m.initial_camera_position.map(|p| [p.x, p.y, p.z])),
        }
    }

    /// C++ `W3DScene::updateFixedLightEnvironments` ratio, frozen with the
    /// presentation frame so ghost rendering never reads live GlobalData.
    #[inline]
    pub fn fogged_light_fraction(&self) -> f32 {
        if self.clear_alpha == 0 {
            0.0
        } else {
            (self.fog_alpha as f32 / self.clear_alpha as f32).clamp(0.0, 1.0)
        }
    }

    /// C++ W3DScene.cpp:856-881 infantry light copies.
    #[inline]
    pub fn infantry_scale(&self) -> f32 {
        self.infantry_light_scale.unwrap_or(1.5)
    }

    #[inline]
    pub fn world_bounds_vec3(&self) -> (glam::Vec3, glam::Vec3) {
        (
            glam::Vec3::from_array(self.world_min),
            glam::Vec3::from_array(self.world_max),
        )
    }

    #[inline]
    pub fn fog_range(&self) -> Option<(f32, f32)> {
        self.fog_start.zip(self.fog_end)
    }

    /// Bilinear-ish nearest sample from the coarse height grid (world XZ).
    /// Returns None when the grid is empty / not from terrain.
    pub fn sample_height(&self, world_x: f32, world_z: f32) -> Option<f32> {
        if !self.height_samples_from_terrain
            || self.height_grid_w == 0
            || self.height_grid_h == 0
            || self.height_samples.is_empty()
        {
            return None;
        }
        let (wmin, wmax) = self.world_bounds_vec3();
        let span_x = (wmax.x - wmin.x).max(1.0);
        let span_z = (wmax.z - wmin.z).max(1.0);
        let u = ((world_x - wmin.x) / span_x).clamp(0.0, 1.0);
        let v = ((world_z - wmin.z) / span_z).clamp(0.0, 1.0);
        let x = ((u * (self.height_grid_w as f32 - 1.0)).round() as u32)
            .min(self.height_grid_w.saturating_sub(1));
        let y = ((v * (self.height_grid_h as f32 - 1.0)).round() as u32)
            .min(self.height_grid_h.saturating_sub(1));
        let idx = (y * self.height_grid_w + x) as usize;
        self.height_samples.get(idx).copied()
    }

    /// Original camera query against this immutable full-resolution map.
    /// Missing terrain remains absent; no coarse-grid or target-height fallback.
    pub fn sample_camera_terrain_height(&self, world_x: f32, world_z: f32) -> Option<f32> {
        super::camera_terrain::sample_camera_height(
            self.runtime_heightmap.as_ref()?,
            world_x,
            world_z,
        )
    }

    /// Sample the frozen terrain presented to the player. Core-byte payloads use
    /// original logical coordinates and triangle interpolation; synthetic payloads
    /// retain their authored world-bounds mapping.
    ///
    /// Mouse picking must use this snapshot rather than re-locking `GameLogic`:
    /// a command is interpreted against the world which was actually presented
    /// to the player.  The coarse height grid remains appropriate for minimap
    /// and diagnostic consumers, but is not accurate enough for a camera ray.
    pub fn sample_gameplay_terrain_height(&self, world_x: f32, world_z: f32) -> Option<f32> {
        let heightmap = self.runtime_heightmap.as_ref()?;
        if heightmap.source_byte_heights {
            return super::camera_terrain::sample_camera_height(heightmap, world_x, world_z);
        }
        if !heightmap.is_usable() {
            return None;
        }

        let border = heightmap.border_size.max(0) as u32;
        let playable_width = heightmap
            .width
            .saturating_sub(border.saturating_mul(2))
            .max(2) as f32;
        let playable_height = heightmap
            .height
            .saturating_sub(border.saturating_mul(2))
            .max(2) as f32;
        let (world_min, world_max) = self.world_bounds_vec3();
        let scale_x = (world_max.x - world_min.x) / (playable_width - 1.0);
        let scale_z = (world_max.z - world_min.z) / (playable_height - 1.0);
        if !scale_x.is_finite()
            || !scale_z.is_finite()
            || scale_x.abs() <= f32::EPSILON
            || scale_z.abs() <= f32::EPSILON
        {
            return None;
        }

        let max_x = heightmap.width.saturating_sub(1) as f32;
        let max_z = heightmap.height.saturating_sub(1) as f32;
        let sample_x = ((world_x - world_min.x) / scale_x + border as f32).clamp(0.0, max_x);
        let sample_z = ((world_z - world_min.z) / scale_z + border as f32).clamp(0.0, max_z);
        let x0 = sample_x.floor() as u32;
        let z0 = sample_z.floor() as u32;
        let x1 = (x0 + 1).min(heightmap.width.saturating_sub(1));
        let z1 = (z0 + 1).min(heightmap.height.saturating_sub(1));
        let tx = sample_x - x0 as f32;
        let tz = sample_z - z0 as f32;
        let at = |x: u32, z: u32| {
            heightmap
                .heights
                .get((z * heightmap.width + x) as usize)
                .copied()
        };
        let (h00, h10, h01, h11) = (at(x0, z0)?, at(x1, z0)?, at(x0, z1)?, at(x1, z1)?);
        let lower = h00 * (1.0 - tx) + h10 * tx;
        let upper = h01 * (1.0 - tx) + h11 * tx;
        let normalized = lower * (1.0 - tz) + upper * tz;
        let height = normalized * heightmap.max_height;
        height.is_finite().then_some(height)
    }

    /// Prewarm signature fragment (map|meta|objects|heightmap|shell) without live logic.
    pub fn prewarm_signature(&self, shell_bypass: bool) -> String {
        format!(
            "{}|meta:{}|objects:{}|heightmap:{}|shell:{}",
            self.map_name,
            self.has_map_metadata,
            self.map_object_count,
            self.heightmap_hint.as_deref().unwrap_or(""),
            shell_bypass
        )
    }
}

fn default_clear_alpha() -> u8 {
    255
}

fn default_fog_alpha() -> u8 {
    127
}

#[cfg(test)]
mod water_area_tests {
    use super::PresentationWaterArea;
    use game_engine::common::ascii_string::AsciiString;
    use glam::IVec3 as ICoord3D;
    use game_engine::polygon_trigger::PolygonTrigger;

    #[test]
    fn frozen_water_preserves_authored_vertices_and_river_metadata() {
        // C++ renderWater checks isWaterArea and points, but not shouldRender.
        let mut trigger = PolygonTrigger::new(
            7,
            AsciiString::from("Water Area"),
            vec![
                ICoord3D::new(-22, 577, 21),
                ICoord3D::new(-20, -694, 22),
                ICoord3D::new(1513, -696, 23),
            ],
        );
        trigger.set_water_area(true);
        trigger.set_river(true);
        trigger.set_river_start(2);
        trigger.set_should_render(false);

        let frozen = PresentationWaterArea::from_trigger(&trigger).expect("water area");
        assert_eq!(
            frozen.points,
            vec![
                [-22.0, 577.0, 21.0],
                [-20.0, -694.0, 22.0],
                [1513.0, -696.0, 23.0]
            ]
        );
        assert!(frozen.is_river);
        assert_eq!(frozen.river_start, 2);
        #[cfg(feature = "game_client")]
        assert_eq!(
            frozen.to_terrain_water_area().points[0],
            [-22.0, 21.0, 577.0]
        );
    }
}

#[cfg(test)]
mod lighting_parity_tests {
    use super::*;
    use game_engine::common::ini::ini_game_data::{Coord3D, RGBColor, TimeOfDay};

    #[test]
    fn freeze_applies_three_global_lights_and_infantry_scale() {
        // C++ W3DDisplay.cpp:2136 loops 3 lights; W3DScene.cpp:856-881 scales infantry.
        let mut data = AuthoredGlobalData::new();
        {
            data.lighting.time_of_day = TimeOfDay::Night;
            data.lighting.num_global_lights = 3;
            data.lighting.infantry_light_scale[TimeOfDay::Night as usize] = 1.5;
            data.lighting.script_override_infantry_light_scale = -1.0;
            for i in 0..MAX_GLOBAL_LIGHTS {
                let f = (i + 1) as f32;
                data.lighting.terrain_objects_lighting[TimeOfDay::Night as usize][i].ambient =
                    RGBColor::new(0.1 * f, 0.0, 0.0);
                data.lighting.terrain_objects_lighting[TimeOfDay::Night as usize][i].diffuse =
                    RGBColor::new(0.2 * f, 0.0, 0.0);
                data.lighting.terrain_objects_lighting[TimeOfDay::Night as usize][i].light_pos =
                    Coord3D::new(f, 0.0, 1.0);
                data.lighting.terrain_lighting[TimeOfDay::Night as usize][i].ambient =
                    RGBColor::new(0.01 * f, 0.0, 0.0);
            }
        }
        let frozen = freeze_all_game_data_lighting(&data).expect("night lights");
        assert!(frozen.object[0].object_light_active);
        assert!(frozen.object[1].object_light_active);
        assert!(frozen.object[2].object_light_active);
        assert!((frozen.object[1].ambient[0] - 0.2).abs() < 1e-5);
        assert!((frozen.object[2].diffuse[0] - 0.6).abs() < 1e-5);
        assert!((frozen.infantry_scale - 1.5).abs() < 1e-5);
        let scaled = frozen.object[0].scaled_for_infantry(frozen.infantry_scale);
        assert!((scaled.ambient[0] - 0.15).abs() < 1e-5);
    }

    #[test]
    fn world_env_prefers_map_objects_lighting_for_units() {
        // C++ W3DDisplay.cpp:2128 uses m_terrainObjectsLighting for units/shadows.
        let mut meta = crate::game_logic::script_loader::MapMetadata::default();
        meta.ambient_color = Some([0.1, 0.1, 0.1]);
        meta.sun_color = Some([0.2, 0.2, 0.2]);
        meta.sun_direction = Some([1.0, 0.0, 0.0]);
        meta.objects_ambient_color = Some([0.9, 0.8, 0.7]);
        meta.objects_sun_color = Some([0.15, 0.25, 0.35]);
        meta.objects_sun_direction = Some([9.0, 8.0, 7.0]);
        meta.objects_extra_lights = vec![
            [0.0, 0.0, 0.0, 0.4, 0.0, 0.0, 2.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 3.0, 0.0, 0.0],
        ];
        let (object_lights, terrain_lights, _) = merge_map_and_frozen_lights(Some(&meta), None);
        let unit = object_lights[0].expect("objects lighting");
        assert_eq!(unit.ambient, [0.9, 0.8, 0.7]);
        assert_eq!(unit.diffuse, [0.15, 0.25, 0.35]);
        assert_eq!(unit.light_pos, [9.0, 8.0, 7.0]);
        assert_eq!(terrain_lights[0].map(|l| l.ambient), Some([0.1, 0.1, 0.1]));
        assert_eq!(object_lights[1].map(|l| l.diffuse), Some([0.4, 0.0, 0.0]));
        assert_eq!(object_lights[2].map(|l| l.diffuse), Some([0.0, 0.5, 0.0]));
    }

    #[test]
    fn world_env_night_follows_receiving_time_of_day_not_weather_string() {
        use crate::game_logic::GameLogic;
        let mut logic = GameLogic::new();
        let mut rules = crate::game_logic::lighting_rules::LightingContentRules::default();
        rules.time_of_day = TimeOfDay::Night;
        logic.admit_lighting_rules_base(rules);
        let peer = GameLogic::new();
        let night = PresentationWorldEnv::from_logic(&logic);
        assert!(
            night.is_night,
            "TIME_OF_DAY_NIGHT stamps MODELCONDITION_NIGHT"
        );
        assert!(!PresentationWorldEnv::from_logic(&peer).is_night);
        logic.set_receiving_time_of_day(TimeOfDay::Afternoon);
        assert!(!PresentationWorldEnv::from_logic(&logic).is_night);
    }

    #[test]
    fn night_model_condition_follows_force_models_flag_not_raw_time_of_day() {
        use crate::game_logic::GameLogic;
        // Object.cpp:2971-2973: ForceModelsToFollowTimeOfDay = No keeps day
        // models even at TIME_OF_DAY_NIGHT, while Drawable.cpp:4143 still
        // picks night indicator colors straight from time-of-day.
        let mut logic = GameLogic::new();
        let mut rules = crate::game_logic::lighting_rules::LightingContentRules::default();
        rules.time_of_day = TimeOfDay::Night;
        rules.force_models_to_follow_time_of_day = false;
        logic.admit_lighting_rules_base(rules);
        let env = PresentationWorldEnv::from_logic(&logic);
        assert!(env.is_night, "indicator/ambient night is raw time-of-day");
        assert!(
            !env.night_model_condition,
            "MODELCONDITION_NIGHT stays clear when the force flag is off"
        );

        let mut following = GameLogic::new();
        let mut rules = crate::game_logic::lighting_rules::LightingContentRules::default();
        rules.time_of_day = TimeOfDay::Night;
        rules.force_models_to_follow_time_of_day = true;
        following.admit_lighting_rules_base(rules);
        assert!(PresentationWorldEnv::from_logic(&following).night_model_condition);
    }

    #[test]
    fn world_env_shroud_alphas_follow_the_receiving_rules_owner() {
        use crate::game_logic::{GameLogic, lighting_rules::LightingContentRules};
        let mut first = GameLogic::new();
        let mut first_rules = LightingContentRules::default();
        first_rules.clear_alpha = 201;
        first_rules.fog_alpha = 44;
        first.admit_lighting_rules_base(first_rules);

        let mut second = GameLogic::new();
        let mut second_rules = LightingContentRules::default();
        second_rules.clear_alpha = 123;
        second_rules.fog_alpha = 17;
        second.admit_lighting_rules_base(second_rules);

        let first_frame = PresentationWorldEnv::from_logic(&first);
        let second_frame = PresentationWorldEnv::from_logic(&second);
        assert_eq!((first_frame.clear_alpha, first_frame.fog_alpha), (201, 44));
        assert_eq!(
            (second_frame.clear_alpha, second_frame.fog_alpha),
            (123, 17)
        );
    }
}

/// Model condition weather/time observation, without a full presentation freeze.
pub(super) fn current_model_environment(logic: &GameLogic) -> (bool, bool) {
    let rules = logic.lighting_rules();
    let follow_weather = rules.force_models_to_follow_weather;
    // C++ Object.cpp:2971-2973 / Drawable.cpp:4353: MODELCONDITION_NIGHT is
    // only driven when ForceModelsToFollowTimeOfDay is set; otherwise models
    // keep their day variants even at TIME_OF_DAY_NIGHT.
    let is_night = rules.force_models_to_follow_time_of_day
        && matches!(rules.time_of_day, TimeOfDay::Night);
    let is_snow = follow_weather && logic.weather_state().is_snowy();
    (is_snow, is_night)
}

#[cfg(test)]
#[path = "coarse_height_grid_tests.rs"]
mod coarse_height_grid_tests;
