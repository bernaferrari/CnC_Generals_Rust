use game_client_rust::{
    system::SubsystemInterface,
    terrain::{
        TILE_BYTES_PER_PIXEL, TREE_TILE_DATA_LEN, TerrainTrackHeightProvider, TerrainTracksConfig,
        TreeModuleData, TreeRegion2D, TreeSphere, TreeTgaHeader, TreeTileImageSpec, TreeTypeMesh,
        blit_tree_tile_into_atlas, do_lighting, do_tree_atlas_mip, generate_box_mip_chain,
        height_map::HeightMap,
        terrain_visual::{
            TerrainBibOwnerKind, TerrainSourceTileClass, TerrainVisualImpl, TerrainVisualMotion,
        },
        textures::{BlendTileInfo, FLIPPED_MASK, TileData},
    },
};
use game_engine::common::common_services::CommonServicesScope;
use glam::{Mat4, Vec2, Vec3};
use image::{Rgba, RgbaImage};

struct FlatTrackTerrain;

impl TerrainTrackHeightProvider for FlatTrackTerrain {
    fn ground_height_and_normal(&self, _x: f32, _y: f32) -> (f32, Vec3) {
        (10.0, Vec3::Z)
    }
}

fn track_config(max_edges: usize) -> TerrainTracksConfig {
    TerrainTracksConfig {
        max_terrain_tracks: 2,
        max_tank_track_edges: max_edges,
        max_tank_track_opaque_edges: max_edges / 2,
        max_tank_track_fade_delay: 100,
        make_track_marks: true,
    }
}

fn loaded_visual_with_border() -> TerrainVisualImpl {
    let mut heightmap = HeightMap::new(6, 6, 255.0, 1.0);
    heightmap.border_size = 1;
    heightmap.set_raw_height(2, 3, 100);
    heightmap.set_raw_height(3, 3, 120);

    let mut visual = TerrainVisualImpl::new();
    visual
        .load_heightmap_from_data(heightmap, None, None)
        .expect("runtime heightmap should load");
    visual
}

#[test]
fn raw_map_height_returns_zero_without_loaded_logic_map() {
    let mut visual = TerrainVisualImpl::new();

    assert_eq!(visual.get_raw_map_height(1, 2), 0);
    visual.set_raw_map_height(1, 2, 80);
    assert_eq!(visual.get_raw_map_height(1, 2), 0);
}

fn option_names(names: &[Option<String>; 5]) -> [Option<&str>; 5] {
    std::array::from_fn(|i| names[i].as_deref())
}

#[test]
fn skybox_replacement_tracks_initial_and_current_names_without_gpu() {
    let mut visual = TerrainVisualImpl::new();
    let old = ["old0", "old1", "old2", "old3", "old4"];
    let first = ["new0", "new1", "new2", "new3", "new4"];
    let second = ["new0", "alt1", "new2", "alt3", "new4"];

    visual.replace_skybox_textures(&old, &first).unwrap();
    assert_eq!(
        option_names(visual.initial_skybox_texture_names()),
        [
            Some("old0"),
            Some("old1"),
            Some("old2"),
            Some("old3"),
            Some("old4")
        ]
    );
    assert_eq!(
        option_names(visual.current_skybox_texture_names()),
        [
            Some("new0"),
            Some("new1"),
            Some("new2"),
            Some("new3"),
            Some("new4")
        ]
    );

    visual.replace_skybox_textures(&old, &second).unwrap();
    assert_eq!(
        option_names(visual.initial_skybox_texture_names()),
        [
            Some("old0"),
            Some("old1"),
            Some("old2"),
            Some("old3"),
            Some("old4")
        ]
    );
    assert_eq!(
        option_names(visual.current_skybox_texture_names()),
        [
            Some("new0"),
            Some("alt1"),
            Some("new2"),
            Some("alt3"),
            Some("new4")
        ]
    );
}

#[test]
fn skybox_reset_restores_current_names_to_initial_names() {
    let mut visual = TerrainVisualImpl::new();
    let old = ["old0", "old1", "old2", "old3", "old4"];
    let new = ["new0", "new1", "new2", "new3", "new4"];

    visual.replace_skybox_textures(&old, &new).unwrap();
    visual.reset().unwrap();

    assert_eq!(
        option_names(visual.initial_skybox_texture_names()),
        [
            Some("old0"),
            Some("old1"),
            Some("old2"),
            Some("old3"),
            Some("old4")
        ]
    );
    assert_eq!(
        option_names(visual.current_skybox_texture_names()),
        [
            Some("old0"),
            Some("old1"),
            Some("old2"),
            Some("old3"),
            Some("old4")
        ]
    );
}

#[test]
fn skybox_replace_does_not_abort_when_default_tga_faces_are_missing() {
    // C++ W3DTerrainVisual::replaceSkyboxTextures (W3DTerrainVisual.cpp:1135)
    // applies each face independently via WaterRenderObjClass::replaceSkyboxTexture.
    // Rust used to `?` the whole set, aborting bind-group refresh when TSMorning*.tga
    // is absent (retail ships DDS).
    let mut visual = TerrainVisualImpl::new();
    let old = ["", "", "", "", ""];
    let missing = [
        "TSMorningN.tga",
        "TSMorningE.tga",
        "TSMorningS.tga",
        "TSMorningW.tga",
        "TSMorningT.tga",
    ];
    visual
        .replace_skybox_textures(&old, &missing)
        .expect("missing faces must not abort replace_skybox_textures");
    assert_eq!(
        option_names(visual.current_skybox_texture_names()),
        [
            Some("TSMorningN.tga"),
            Some("TSMorningE.tga"),
            Some("TSMorningS.tga"),
            Some("TSMorningW.tga"),
            Some("TSMorningT.tga")
        ]
    );
}

#[test]
fn faction_bib_requires_loaded_heightmap_and_matches_cpp_corners() {
    let _common = CommonServicesScope::new();
    let mut visual = TerrainVisualImpl::new();
    let transform = Mat4::from_translation(glam::Vec3::new(100.0, 200.0, 0.0));

    assert!(!visual.add_faction_bib(
        42,
        TerrainBibOwnerKind::Object,
        transform,
        10.0,
        5.0,
        true,
        2.0,
        3.0,
        true,
        1.0,
    ));

    let mut visual = loaded_visual_with_border();
    assert!(visual.add_faction_bib(
        42,
        TerrainBibOwnerKind::Object,
        transform,
        10.0,
        5.0,
        true,
        2.0,
        3.0,
        true,
        1.0,
    ));

    let bib = &visual.terrain_bibs()[0];
    assert_eq!(bib.owner_id, 42);
    assert_eq!(bib.owner_kind, TerrainBibOwnerKind::Object);
    assert!(bib.highlight);
    assert_eq!(
        bib.corners,
        [
            [86.0, 191.0, 0.0],
            [116.0, 191.0, 0.0],
            [116.0, 209.0, 0.0],
            [86.0, 209.0, 0.0],
        ]
    );
}

#[test]
fn props_and_construction_removal_record_cpp_terrain_visual_calls() {
    let mut visual = TerrainVisualImpl::new();

    assert!(!visual.add_prop(10, [0.0, 0.0, 0.0], 0.0, 1.0, ""));
    assert!(visual.add_prop(11, [1.0, 1.0, 0.0], 0.25, 1.5, "TreeA"));
    assert!(visual.add_prop(12, [5.0, 5.0, 0.0], 0.5, 0.75, "TreeB"));
    assert_eq!(visual.terrain_props().len(), 2);

    visual.remove_trees_and_props_for_construction([0.0, 0.0, 0.0], 2.0, 2.0, true, 0.0);

    assert_eq!(visual.construction_removals().len(), 1);
    assert_eq!(visual.terrain_props().len(), 1);
    assert_eq!(visual.terrain_props()[0].model_name, "TreeB");
    assert_eq!(visual.terrain_props()[0].drawable_id, 12);
}

#[test]
fn prop_identity_and_full_pose_stay_with_the_receiving_visual() {
    let mut first = TerrainVisualImpl::new();
    let mut peer = TerrainVisualImpl::new();
    assert!(first.add_prop(42, [10.0, 20.0, 7.0], 0.5, 1.5, "Oak"));
    assert!(peer.add_prop(42, [100.0, 200.0, 17.0], 1.0, 2.0, "Rock"));
    assert_eq!(first.terrain_props()[0].drawable_id, 42);
    assert_eq!(first.terrain_props()[0].position, [10.0, 20.0, 7.0]);
    assert_eq!(peer.terrain_props()[0].drawable_id, 42);
    assert_eq!(peer.terrain_props()[0].position, [100.0, 200.0, 17.0]);
    let world = first.terrain_props()[0].render_world_transform();
    let origin = world.transform_point3(glam::Vec3::ZERO);
    assert_eq!(origin, glam::Vec3::new(10.0, 7.0, 20.0));
    let rotated = world.transform_vector3(glam::Vec3::X);
    assert!((rotated.x - 1.5 * 0.5f32.cos()).abs() < 1e-5);
    assert!((rotated.z - 1.5 * 0.5f32.sin()).abs() < 1e-5);
    first.remove_trees_and_props_for_construction([10.0, 20.0, 7.0], 3.0, 3.0, true, 0.0);
    assert!(first.terrain_props().is_empty());
    assert_eq!(peer.terrain_props()[0].model_name, "Rock");
}

#[test]
fn pending_prop_queue_is_world_owned_and_discards_old_epoch() {
    use game_client_rust::terrain::terrain_visual::TerrainPropQueue;
    use generals_presentation::draw::TerrainPropAddRequest;
    let request = |model: &str, x| TerrainPropAddRequest {
        drawable_id: 42,
        location: glam::Vec3::new(x, 20.0, 7.0),
        orientation: 0.5,
        scale: 1.5,
        model_name: model.into(),
    };
    let mut queue = TerrainPropQueue::default();
    let mut peer_queue = TerrainPropQueue::default();
    let mut terrain = TerrainVisualImpl::new();
    let mut peer = TerrainVisualImpl::new();
    queue.bind_epoch(1);
    assert!(queue.push(1, request("stale", 1.0)));
    queue.bind_epoch(2);
    assert!(queue.push(2, request("oak", 10.0)));
    assert!(!queue.push(1, request("late", 2.0)));
    peer_queue.bind_epoch(3);
    assert!(peer_queue.push(3, request("rock", 30.0)));
    queue.drain_into(&mut terrain);
    peer_queue.drain_into(&mut peer);
    assert_eq!(terrain.terrain_props().len(), 1);
    assert_eq!(terrain.terrain_props()[0].model_name, "oak");
    assert_eq!(peer.terrain_props()[0].model_name, "rock");
    assert_eq!(
        terrain.terrain_props()[0].drawable_id,
        peer.terrain_props()[0].drawable_id
    );
    assert!(!queue.push(1, request("late-after-drain", 3.0)));
    assert!(queue.push(2, request("discarded", 40.0)));
    queue.clear();
    queue.drain_into(&mut terrain);
    assert_eq!(terrain.terrain_props().len(), 1);
}

#[test]
fn terrain_visual_forwards_track_detail_to_owned_track_system() {
    let terrain = FlatTrackTerrain;
    let mut visual = TerrainVisualImpl::new();
    visual.set_terrain_tracks_detail_with_config(track_config(4));
    let handle = visual
        .terrain_tracks_mut()
        .bind_track(4.0, 10.0, "tracks.tga")
        .unwrap();
    visual
        .terrain_tracks_mut()
        .add_edge_to_track(handle, &terrain, 0.0, 0.0, 0);
    visual
        .terrain_tracks_mut()
        .add_edge_to_track(handle, &terrain, 20.0, 0.0, 1);

    visual.set_terrain_tracks_detail_with_config(track_config(6));

    assert_eq!(
        visual
            .terrain_tracks()
            .track(handle)
            .unwrap()
            .active_edge_count(),
        0
    );

    for i in 0..7 {
        visual
            .terrain_tracks_mut()
            .add_edge_to_track(handle, &terrain, i as f32 * 20.0, 0.0, i);
    }

    assert_eq!(
        visual
            .terrain_tracks()
            .track(handle)
            .unwrap()
            .active_edge_count(),
        6
    );
}

#[test]
fn water_grid_starts_disabled_after_init() {
    let visual = TerrainVisualImpl::new();

    assert!(!visual.water_grid_enabled());
}

#[test]
fn water_tracks_flush_is_called_from_live_water_record() {
    // C++ WaterTracksRenderSystem::flush is invoked from WaterRenderObjClass
    // (W3DWater.cpp / W3DWaterTracks.cpp). Live TerrainVisual must call it.
    use game_client_rust::terrain::WaterTrackType;
    let mut visual = TerrainVisualImpl::new();
    let handle = visual
        .water_tracks_mut()
        .bind_track(WaterTrackType::Pond)
        .expect("bind pond wake");
    visual.water_tracks_mut().track_mut(handle).unwrap().init(
        18.0,
        28.0,
        glam::Vec2::new(10.0, 20.0),
        glam::Vec2::new(10.0, 21.0),
        "wave256.tga",
        0,
    );
    visual.flush_water_tracks();
    let flush = visual.last_water_tracks_flush();
    assert!(
        !flush.vertices.is_empty(),
        "live water record must flush wakes"
    );
    assert!(!flush.indices.is_empty());
    assert_eq!(flush.ranges[0].texture_name, "wave256.tga");
}

#[test]
fn water_grid_velocity_only_applies_when_enabled_and_in_bounds() {
    let mut visual = TerrainVisualImpl::new();
    visual.set_water_grid_resolution(4.0, 4.0, 10.0);
    visual.set_water_transform(0.0, 0.0, 0.0, 5.0);
    visual.set_water_attenuation_factors(1.0, 0.0, 0.0, 10.0);

    visual.add_water_velocity(10.0, 10.0, 1.5, 7.0);
    assert!(visual.water_grid_state().point_motions.is_empty());
    assert!(visual.water_grid_state().velocity_events.is_empty());

    visual.enable_water_grid(true);
    visual.add_water_velocity(10.0, 10.0, 1.5, 7.0);
    visual.add_water_velocity(100.0, 10.0, 1.5, 7.0);

    assert_eq!(visual.water_grid_state().velocity_events.len(), 1);
    let center_motion = visual
        .water_grid_state()
        .point_motions
        .get(&(1, 1))
        .expect("center water vertex should be in motion");
    assert_eq!(center_motion.velocity, 1.5);
    assert_eq!(center_motion.preferred_height, 7.0);
    assert_ne!(center_motion.status & 0x01, 0);
}

fn tree_motion() -> TerrainVisualMotion {
    TerrainVisualMotion {
        sky: Default::default(),
        bolt: [0.; 4],
        paused: false,
        frame: 0,
        breeze: Default::default(),
        gravity: 0.0,
    }
}

/// C++ BaseHeightMap.cpp:618 `reset` → `clearAllScorches`.
#[test]
fn terrain_visual_reset_clears_all_scorches() {
    let mut visual = TerrainVisualImpl::new();
    let mut peer = TerrainVisualImpl::new();
    assert!(visual.add_scorch([12.0, 8.0, 0.0], 18.0, 2));
    assert!(peer.add_scorch([31.0, 25.0, 0.0], 7.0, 1));
    let peer_marks = peer.scorch_marks().to_vec();
    assert!(
        !visual.scorch_marks().is_empty(),
        "pre-reset scorches must exist so the clear is observable"
    );
    visual.reset().expect("TerrainVisual::reset");
    assert_eq!(
        visual.scorch_marks().len(),
        0,
        "hq-y8cc2: reset must call clearAllScorches on the receiving visual"
    );
    assert_eq!(
        peer.scorch_marks(),
        peer_marks.as_slice(),
        "peer scorches remain unchanged"
    );
}
