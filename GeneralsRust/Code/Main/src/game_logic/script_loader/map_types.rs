// C++ ownership: MapObject/SidesList/WorldHeightMap record types shared by map loading.

/// Minimal object placement extracted from a chunky map.
#[derive(Debug, Clone)]
pub struct PlacedObject {
    pub template: String,
    /// C++ MapObject flags. Kept with the original record index for save bindings.
    pub flags: u32,
    pub name: Option<String>,
    pub position: Coord3D,
    pub rotation: Option<f32>,
    pub team_name: Option<String>,
    pub player_id: Option<u32>,
    pub upgrade: Option<String>,
    /// C++ Dict `objectUnsellable` / OBJECT_STATUS_SCRIPT_UNSELLABLE.
    pub unsellable: Option<bool>,
    /// C++ Dict `objectEnabled` / OBJECT_STATUS_SCRIPT_DISABLED when false.
    pub enabled: Option<bool>,
    /// C++ Dict `objectPowered` / OBJECT_STATUS_SCRIPT_UNPOWERED when false.
    pub powered: Option<bool>,
    /// C++ Dict `objectIndestructible` / ActiveBody::setIndestructible.
    pub indestructible: Option<bool>,

    /// C++ Dict `objectWeather` (`Object.cpp:3595-3605`): 0 follow map, 1 force
    /// `MODELCONDITION_SNOW` clear, 2 force set. Missing key is follow.
    pub object_weather: Option<i32>,
    /// Typed C++ MapObject Dict. Live spawn calls leftover
    /// `update_obj_values_from_map_properties` from this bag.
    pub properties: Dict,
}

impl PlacedObject {
    /// GameLogic.cpp:1791 skips these records when it creates game Objects.
    pub(crate) fn is_terrain_endpoint(&self) -> bool {
        use game_engine::map_object::{FLAG_BRIDGE_FLAGS, FLAG_ROAD_FLAGS};
        self.flags & (FLAG_BRIDGE_FLAGS | FLAG_ROAD_FLAGS) != 0
    }

    /// C++ MapObject MO_SCORCH classification and authored parameters.
    /// Coordinates retain source XYZ; observing definitions has no native effects.
    pub(crate) fn terrain_scorch(&self) -> Option<([f32; 3], f32, i32)> {
        use game_engine::common::dict::DictType;
        use game_engine::common::name_key_generator::NameKeyGenerator;
        let key = NameKeyGenerator::name_to_key("scorchType");
        self.properties.get_type(key)?;
        let kind = match self.properties.get_type(key) {
            Some(DictType::Int) => self.properties.get_int(key),
            Some(DictType::Real) => self.properties.get_real(key) as i32,
            _ => 0,
        };
        let key = NameKeyGenerator::name_to_key("objectRadius");
        let radius = match self.properties.get_type(key) {
            Some(DictType::Real) => self.properties.get_real(key),
            Some(DictType::Int) => self.properties.get_int(key) as f32,
            _ => 0.0,
        };
        Some((
            [self.position.x, self.position.y, self.position.z],
            radius,
            kind,
        ))
    }
}

/// C++ SidesList build-list entry (skirmish army / base placements).
#[derive(Debug, Clone)]
pub struct SideBuildEntry {
    pub building_name: String,
    pub template: String,
    pub position: Coord3D,
    pub angle: f32,
    pub initially_built: bool,
    pub num_rebuilds: i32,
    /// Side index in SidesList (0..N).
    pub side_index: u32,
    pub script_name: Option<String>,
    pub health: Option<i32>,
    pub whiner: Option<bool>,
    pub unsellable: Option<bool>,
    pub repairable: Option<bool>,
}

/// Immutable placement data used throughout map installation and subsequent frames.
#[derive(Debug)]
pub(crate) struct InstalledMapSettings {
    pub(crate) metadata: MapMetadata,
    pub(crate) prewarm_template_names: std::sync::Arc<[String]>,
}

impl InstalledMapSettings {
    pub(crate) fn new(metadata: MapMetadata) -> Self {
        // Prewarm uses the first 256 nonempty placements, including duplicates.
        let prewarm_template_names = metadata
            .objects
            .iter()
            .map(|object| object.template.trim())
            .filter(|name| !name.is_empty())
            .take(256)
            .map(str::to_owned)
            .collect();
        Self {
            metadata,
            prewarm_template_names,
        }
    }
}

/// Top-level metadata parsed from a map file.
#[derive(Debug, Clone, Default)]
pub struct MapMetadata {
    pub(crate) upgrade_definitions: Option<game_engine::common::system::upgrade::UpgradeCenter>,
    /// Ordered Map.ini/Solo.ini ParticleSystem sources owned by this candidate.
    pub(crate) particle_definition_overlays: Vec<String>,
    pub(crate) lighting: Option<crate::game_logic::lighting_rules::MapLighting>,
    pub(crate) armor_definitions:
        Option<std::sync::Arc<generals_sim::armor::ArmorDefinitions>>,
    pub(crate) terrain_definitions:
        Option<std::sync::Arc<game_engine::common::ini::ini_terrain::TerrainTypes>>,
    pub(crate) road_definitions: Option<game_engine::common::ini::ini_road::TerrainRoadCollection>,
    pub(crate) camera_clip_rules: Option<game_engine::common::ini::ini_game_data::CameraClipRules>,
    pub(crate) camera_shake_rules:
        Option<game_engine::common::ini::ini_game_data::CameraShakeRules>,
    pub(crate) camera_rules: Option<game_engine::common::ini::ini_game_data::CameraContentRules>,
    pub(crate) weather_definition_updates:
        Vec<game_engine::common::ini::ini_weather::WeatherSetting>,
    pub(crate) weather_definition: Option<game_engine::common::ini::ini_weather::WeatherSetting>,
    pub(crate) physics_rules: Option<game_engine::common::ini::ini_game_data::PhysicsContentRules>,
    pub(crate) production_energy:
        Option<game_engine::common::ini::ini_game_data::ProductionEnergyRules>,
    pub(crate) power_bar_rules: Option<game_engine::common::ini::ini_game_data::PowerBarRules>,
    pub(crate) body_auto_particle_rules:
        Option<game_engine::common::ini::ini_game_data::BodyAutoParticleRules>,
    /// Last GameData DefaultStartingCash from Map.ini then Solo.ini.
    pub default_starting_cash: Option<u32>,
    /// Typed authored decals captured while the decoder owns this Dict key
    /// namespace. Native/worker handoff readers never resolve these raw keys.
    pub authored_scorches: Vec<([f32; 3], f32, i32)>,
    pub objects: Vec<PlacedObject>,
    /// SidesList build-list entries (skirmish faction bases).
    pub side_builds: Vec<SideBuildEntry>,
    /// Player_N_Start / Player_N_Rally waypoints (name, position).
    pub start_waypoints: Vec<(String, Coord3D)>,
    pub world_min: Option<Coord3D>,
    pub world_max: Option<Coord3D>,
    pub initial_camera_position: Option<Coord3D>,
    /// Optional heightmap path located alongside the .map file (e.g. .hmp/.tga/.raw)
    pub heightmap_path: Option<PathBuf>,
    /// Optional skybox texture names (order: front, back, left, right, top)
    pub skybox_textures: Option<[String; 5]>,
    /// Optional Map.ini/Solo.ini GameData.DrawSkyBox initial draw gate.
    pub(crate) draw_sky_box: Option<bool>,
    pub ambient_color: Option<[f32; 3]>,
    pub sun_color: Option<[f32; 3]>,
    pub sky_color: Option<[f32; 3]>,
    pub sun_direction: Option<[f32; 3]>,
    pub fog_color: Option<[f32; 3]>,
    pub fog_start: Option<f32>,
    pub fog_end: Option<f32>,
    /// C++ `m_terrainObjectsLighting[tod][0]` — unit/shadow scene light.
    pub objects_ambient_color: Option<[f32; 3]>,
    pub objects_sun_color: Option<[f32; 3]>,
    pub objects_sun_direction: Option<[f32; 3]>,
    /// Extra object lights 1..2 for the map TOD (chunk v2+).
    pub objects_extra_lights: Vec<[f32; 9]>,
    /// Extra terrain lights 1..2 for the map TOD (chunk v3+).
    pub terrain_extra_lights: Vec<[f32; 9]>,
    /// C++ `WorldHeightMap.cpp:822-827`: trailing map-authored shadow tint ARGB
    /// from the `GlobalLighting` chunk (`TheW3DShadowManager->setShadowColor`).
    pub shadow_color: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct RuntimeWaypoint {
    pub id: u32,
    pub name: String,
    pub location: Coord3D,
    pub path_label1: String,
    pub path_label2: String,
    pub path_label3: String,
    pub bi_directional: bool,
}

#[derive(Debug, Clone)]
struct RuntimeMapObjectStub {
    template_name: String,
    location: Coord3D,
    flags: i32,
}

#[derive(Debug, Clone)]
pub struct RuntimeRoadSegment {
    pub template_name: String,
    pub from: Coord3D,
    pub to: Coord3D,
    pub width: f32,
    pub width_in_texture: f32,
    pub road_type_id: u32,
    pub start_is_angled: bool,
    pub start_is_join: bool,
    pub end_is_angled: bool,
    pub end_is_join: bool,
    pub curve_radius: f32,
}

impl From<RuntimeRoadSegment> for generals_game_domain::terrain::RoadSegment {
    fn from(road: RuntimeRoadSegment) -> Self {
        Self {
            template_name: road.template_name,
            from: [road.from.x, road.from.y, road.from.z],
            to: [road.to.x, road.to.y, road.to.z],
            width: road.width,
            width_in_texture: road.width_in_texture,
            road_type_id: road.road_type_id,
            start_is_angled: road.start_is_angled,
            start_is_join: road.start_is_join,
            end_is_angled: road.end_is_angled,
            end_is_join: road.end_is_join,
            curve_radius: road.curve_radius,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RuntimeSidesData {
    pub side_dicts: Vec<Dict>,
    pub team_dicts: Vec<Dict>,
    /// Build-list placements per side.
    pub side_builds: Vec<SideBuildEntry>,
}

/// Decoded `BlendTileData` fields needed by C++ terrain tile/color queries.
#[derive(Debug, Clone)]
pub struct BlendTileData {
    pub tile_ndxes: Vec<i16>,
    pub blend_tile_ndxes: Vec<i16>,
    /// C++ `m_extraBlendTileNdxes` (v6+). Parallel to `blend_tile_ndxes`.
    pub extra_blend_tile_ndxes: Vec<i16>,
    pub cliff_info_ndxes: Vec<i16>,
    /// C++ `m_cliffInfo[1..]`; index zero is implicit.
    pub cliff_info: Vec<CliffInfo>,
    pub texture_classes: Vec<BlendTileTextureClass>,
    /// C++ `m_edgeTextureClasses` (BlendTileData v4+).
    pub edge_texture_classes: Vec<BlendTileTextureClass>,
    /// C++ `m_blendedTiles[1..]` — horiz/vert/diagonal + inverted + edge class.
    pub blended_tiles: Vec<BlendTileInfo>,
    /// C++ `m_cellCliffState` (BlendTileData v7+): authored passable/impassable
    /// bitmap in the canonical `(width+7)/8`-bytes-per-row stride. `None` for
    /// pre-v7 maps, where C++ re-derives cliff flags from heights.
    pub cell_cliff_state: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CliffInfo {
    pub tile_index: i32,
    pub u: [f32; 4],
    pub v: [f32; 4],
    pub flip: bool,
    pub mutant: bool,
}

// WorldHeightMap slot zero covers the entire tile.
impl Default for CliffInfo {
    fn default() -> Self {
        Self {
            tile_index: 0,
            u: [0., 1., 1., 0.],
            v: [0., 0., 1., 1.],
            flip: false,
            mutant: false,
        }
    }
}

#[cfg(feature = "game_client")]
impl CliffInfo {
    pub(crate) fn to_game_client(self) -> game_client::terrain::TCliffInfo {
        game_client::terrain::TCliffInfo {
            tile_index: self.tile_index,
            u0: self.u[0], u1: self.u[1], u2: self.u[2], u3: self.u[3],
            v0: self.v[0], v1: self.v[1], v2: self.v[2], v3: self.v[3],
            flip: self.flip, mutant: self.mutant,
        }
    }

    pub(crate) fn from_game_client(info: &game_client::terrain::TCliffInfo) -> Self {
        Self {
            tile_index: info.tile_index,
            u: [info.u0, info.u1, info.u2, info.u3],
            v: [info.v0, info.v1, info.v2, info.v3],
            flip: info.flip, mutant: info.mutant,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BlendTileTextureClass {
    pub first_tile: i32,
    pub num_tiles: i32,
    pub width: i32,
    pub name: String,
}

/// C++ `TBlendTileInfo` (WorldHeightMap.h).
#[derive(Debug, Clone, Default)]
pub struct BlendTileInfo {
    pub blend_ndx: i32,
    pub horiz: u8,
    pub vert: u8,
    pub right_diagonal: u8,
    pub left_diagonal: u8,
    pub inverted: u8,
    pub long_diagonal: u8,
    pub custom_blend_edge_class: i32,
}

/// Result returned after decoding a map file.
pub struct MapScriptLoadResult {
    pub source_path: PathBuf,
    pub script_lists: Vec<ScriptList>,
    pub total_scripts: usize,
}

/// Existing map-bounds rule shared by early native admission and the later
/// world/pathfinder installation; object-only/mapless fallback remains later.
pub(crate) fn resolved_map_height_bounds(
    metadata: Option<&MapMetadata>,
    samples: Option<(i32, i32, i32)>,
) -> Option<(glam::Vec3, glam::Vec3)> {
    if let Some((min, max)) = metadata.and_then(|meta| meta.world_min.zip(meta.world_max)) {
        let min = glam::Vec3::new(min.x, min.y, min.z);
        let max = glam::Vec3::new(max.x, max.y, max.z);
        if (max.x - min.x).abs() >= 1.0 && (max.z - min.z).abs() >= 1.0 {
            return Some((min, max));
        }
    }
    samples.map(|(width, height, border)| {
        let width = (width - 2 * border).max(1) as f32;
        let height = (height - 2 * border).max(1) as f32;
        (
            glam::Vec3::ZERO,
            glam::Vec3::new(
                width * generals_sim::terrain::MAP_XY_FACTOR,
                0.0,
                height * generals_sim::terrain::MAP_XY_FACTOR,
            ),
        )
    })
}

#[cfg(test)]
mod authored_scorch_handoff_tests {
    use super::*;
    use game_engine::common::name_key_generator::NameKeyGenerator;

    #[test]
    fn typed_authored_scorch_handoff_does_not_resolve_receiving_dict_keys() {
        // The decoder owns the raw Dict namespace. Only typed authored data is
        // portable to the driving presentation owner after a startup worker.
        let (frozen, decoder_key) = std::thread::spawn(|| {
            let mut properties = Dict::new();
            let scorch_key = NameKeyGenerator::name_to_key("scorchType");
            properties.set_int(scorch_key, 3);
            properties.set_real(NameKeyGenerator::name_to_key("objectRadius"), 17.5);
            let object = PlacedObject {
                template: "Scorch".into(),
                flags: 0,
                name: None,
                position: Coord3D::new(11.0, 23.0, 7.0),
                rotation: None,
                team_name: None,
                player_id: None,
                upgrade: None,
                unsellable: None,
                enabled: None,
                powered: None,
                indestructible: None,
                object_weather: None,
                properties,
            };
            (
                object.terrain_scorch().expect("authored scorch"),
                scorch_key,
            )
        })
        .join()
        .expect("decoder thread");
        std::thread::spawn(move || {
            // A fresh receiving namespace deliberately allocates another name
            // first; this proves differing raw keys rather than relying on the
            // test harness thread's prior allocations.
            let _ = NameKeyGenerator::name_to_key("receivingOwnerUnrelatedDefinition");
            let _ = NameKeyGenerator::name_to_key("objectRadius");
            let receiving_key = NameKeyGenerator::name_to_key("scorchType");
            assert_ne!(receiving_key, decoder_key);
            let metadata = MapMetadata {
                authored_scorches: vec![frozen],
                ..Default::default()
            };
            assert_eq!(
                metadata.authored_scorches,
                vec![([11.0, 23.0, 7.0], 17.5, 3)]
            );
            assert!(
                metadata.objects.is_empty(),
                "no raw Dict is needed by receiving projection"
            );
        })
        .join()
        .expect("receiving thread");
    }
}
