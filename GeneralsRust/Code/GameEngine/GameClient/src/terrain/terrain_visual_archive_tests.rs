//! Detached logical and visual terrain admission.
use crate::terrain::tree_buffer::TreeRandom;
use generals_game_domain::terrain::{MAX_TREES, ScorchMark, TerrainVisualArchive, TreeSaveRecord};
use generals_sim::terrain::{
    PreparedTerrainVisual, WaterGridState, capture_terrain_visual_archive,
    prepare_terrain_visual_archive,
};
use glam::Mat4;

fn capture_archive(
    terrain: &gamelogic::terrain::TerrainLogic,
    native_water: Option<&WaterGridState>,
    scorches: Option<&[ScorchMark]>,
    tree_records: Vec<TreeSaveRecord>,
) -> TerrainVisualArchive {
    capture_terrain_visual_archive(
        native_water.unwrap_or_else(|| terrain.regions().water_grid_state()),
        scorches,
        tree_records,
    )
}

fn prepare_archive(
    terrain: &gamelogic::terrain::TerrainLogic,
    archive: &TerrainVisualArchive,
) -> Result<PreparedTerrainVisual, String> {
    prepare_terrain_visual_archive(
        terrain.regions().water_grid_state(),
        archive,
    )
}

fn admit_water(prepared: &PreparedTerrainVisual, terrain: &mut gamelogic::terrain::TerrainLogic) {
    terrain
        .regions_mut()
        .restore_water_grid_state(prepared.grid().clone());
}

struct NoTreeDraws;

impl TreeRandom for NoTreeDraws {
    fn int_range(&mut self, _: i32, _: i32) -> i32 {
        panic!("empty TREE slot consumed an integer draw");
    }

    fn real_range(&mut self, _: f32, _: f32) -> f32 {
        panic!("empty TREE slot consumed a real draw");
    }
}

fn terrain(raw: u8, enabled: bool) -> gamelogic::terrain::TerrainLogic {
    let mut owner = gamelogic::terrain::TerrainLogic::new();
    owner
        .try_load_map_geometry({
            let mut map = game_engine::map_data::MapData::new();
            map.width = 2;
            map.height = 2;
            map.heightmap = vec![raw; 4];
            if enabled {
                map.waypoints.push(game_engine::map_data::MapWaypoint {
                    id: 1,
                    name: "WaveGuide1".into(),
                    location: glam::Vec3::new(0., 0., 0.),
                    path_label1: String::new(),
                    path_label2: String::new(),
                    path_label3: String::new(),
                    bi_directional: false,
                });
            }
            map
        })
        .unwrap();
    let mut definitions = game_engine::common::ini::ini_game_data::GlobalData::new();
    definitions.vertex_water_available_maps[0] = "owned_water.map".into();
    definitions.vertex_water_x_grid_cells[0] = 1;
    definitions.vertex_water_y_grid_cells[0] = 1;
    owner.new_map_with_water_configuration(false, "owned_water.map", Some(&definitions), None);
    owner
}
#[test]
fn visual_archive_restores_water_without_changing_receiving_heights() {
    crate::test_support::ensure_ambient_host();
    let a = terrain(40, true);
    let b = terrain(90, false);
    let mark = ScorchMark {
        location: [10., 20., 3.],
        radius: 5.,
        scorch_type: 2,
    };
    let a_archive = capture_archive(&a, None, Some(&[mark]), Vec::new());
    let b_archive = capture_archive(&b, None, None, Vec::new());
    let a_prepared = prepare_archive(&a, &a_archive).unwrap();
    let b_prepared = prepare_archive(&b, &b_archive).unwrap();
    assert_eq!(a_prepared.scorches(), Some([mark].as_slice()));
    assert!(a_prepared.grid().enabled);
    assert_eq!(
        b_prepared.scorches(),
        None,
        "logical-only save must not invent a native clear"
    );
    assert!(!b_prepared.grid().enabled);
    assert_eq!(a.logic_height_map_bytes(), &[40; 4]);
    assert_eq!(b.logic_height_map_bytes(), &[90; 4]);
    let mut receiving_a = terrain(1, true);
    let mut receiving_b = terrain(2, false);
    admit_water(&b_prepared, &mut receiving_b);
    admit_water(&a_prepared, &mut receiving_a);
    assert_eq!(receiving_a.logic_height_map_bytes(), &[1; 4]);
    assert!(receiving_a.regions().water_grid_state().enabled);
    assert_eq!(receiving_b.logic_height_map_bytes(), &[2; 4]);
    assert!(!receiving_b.regions().water_grid_state().enabled);
    let explicit_clear = capture_archive(&b, None, Some(&[]), Vec::new());
    assert_eq!(
        prepare_archive(&b, &explicit_clear)
            .unwrap()
            .scorches(),
        Some([].as_slice())
    );
}

#[test]
fn original_water_enabled_mismatch_is_rejected_against_receiving_map() {
    crate::test_support::ensure_ambient_host();
    let source = terrain(40, true);
    let receiving = terrain(90, false);
    let archive = capture_archive(&source, None, None, Vec::new());
    assert!(
        prepare_archive(&receiving, &archive)
            .unwrap_err()
            .contains("enabled flag")
    );
    assert_eq!(receiving.logic_height_map_bytes(), &[90; 4]);
    assert!(!receiving.regions().water_grid_state().enabled);
}

#[test]
fn actual_waveguide_configuration_uses_explicit_definitions_and_optional_delivery() {
    crate::test_support::ensure_ambient_host();
    let mut definitions = game_engine::common::ini::ini_game_data::GlobalData::new();
    definitions.vertex_water_available_maps[0] = "owned_water.map".into();
    definitions.vertex_water_x_grid_cells[0] = 2;
    definitions.vertex_water_y_grid_cells[0] = 3;
    let mut receiver = terrain(40, true);
    let mut events = Vec::new();
    receiver.new_map_with_water_configuration(
        false,
        "owned_water.map",
        Some(&definitions),
        Some(&mut |grid| events.push((grid.enabled, grid.resolution))),
    );
    assert_eq!(events.len(), 1);
    assert!(events[0].0);
    assert_eq!((events[0].1.0, events[0].1.1), (2., 3.));
    let before = receiver.regions().water_grid_state().clone();
    receiver.new_map_with_water_configuration(
        false,
        "missing_settings.map",
        Some(&definitions),
        Some(&mut |_| panic!("missing settings must not notify native receiver")),
    );
    assert!(receiver.regions().grid_requested());
    assert_eq!(receiver.regions().water_grid_state(), &before);
    let mut no_waveguide = terrain(90, false);
    no_waveguide.regions_mut().restore_water_grid_state(before);
    let mut disabled = Vec::new();
    no_waveguide.new_map_with_water_configuration(
        false,
        "owned_water.map",
        Some(&definitions),
        Some(&mut |grid| disabled.push(grid.enabled)),
    );
    assert_eq!(disabled, [false]);
    assert!(!no_waveguide.regions().grid_requested());
}

#[test]
fn prepared_native_admission_changes_only_receiving_visual_and_preserves_unobserved_scorches() {
    crate::test_support::ensure_ambient_host();
    use crate::terrain::{HeightMap, terrain_visual::TerrainVisualImpl};
    let source = terrain(40, true);
    let mark = ScorchMark {
        location: [10., 20., 3.],
        radius: 5.,
        scorch_type: 2,
    };
    let archive = capture_archive(&source, None, Some(&[mark]), Vec::new());
    let prepared = prepare_archive(&source, &archive).unwrap();
    let mut a = TerrainVisualImpl::new();
    let mut b = TerrainVisualImpl::new();
    a.load_heightmap_from_data(HeightMap::new(2, 2, 0., 10.), None, None)
        .unwrap();
    b.load_heightmap_from_data(HeightMap::new(2, 2, 0., 10.), None, None)
        .unwrap();
    let foreign = ScorchMark {
        location: [30., 40., 5.],
        radius: 9.,
        scorch_type: 1,
    };
    b.add_scorch(foreign.location, foreign.radius, foreign.scorch_type);
    a.apply_saved_terrain_visual(&prepared, &mut NoTreeDraws);
    assert!(a.water_grid_enabled());
    assert!(!b.water_grid_enabled());
    assert_eq!(a.scorch_marks(), [mark]);
    assert_eq!(b.scorch_marks(), [foreign]);
    let absent = capture_archive(&source, None, None, Vec::new());
    a.apply_saved_terrain_visual(
        &prepare_archive(&source, &absent).unwrap(),
        &mut NoTreeDraws,
    );
    assert_eq!(
        a.scorch_marks(),
        [mark],
        "omitting the scorch observation preserves receiving marks"
    );
    let clear = capture_archive(&source, None, Some(&[]), Vec::new());
    a.apply_saved_terrain_visual(
        &prepare_archive(&source, &clear).unwrap(),
        &mut NoTreeDraws,
    );
    assert!(a.scorch_marks().is_empty());
    assert_eq!(b.scorch_marks(), [foreign]);
}

#[test]
fn native_water_motion_is_captured_from_the_supplied_visual() {
    crate::test_support::ensure_ambient_host();
    use crate::terrain::terrain_visual::TerrainVisualImpl;
    let logical = terrain(40, true);
    let mut native = TerrainVisualImpl::new();
    native.admit_water_state(logical.regions().water_grid_state());
    native.set_water_attenuation_factors(1.0, 0.0, 0.0, 1.0);
    native.add_water_velocity(0.0, 0.0, 3.0, 17.0);
    let observed = native.capture_water_state();
    assert!(
        !observed.mesh_motion.is_empty(),
        "actual native velocity producer"
    );
    assert!(logical.regions().water_grid_state().mesh_motion.is_empty());
    let typed =
        capture_archive(&logical, Some(&observed), Some(&[]), Vec::new());
    assert!(!typed.water_cells.is_empty());
    let prepared = prepare_archive(&logical, &typed).unwrap();
    assert_eq!(prepared.grid().mesh_motion, observed.mesh_motion);
    let logical_archive = capture_archive(&logical, None, None, Vec::new());
    let logical_prepared = prepare_archive(&logical, &logical_archive).unwrap();
    assert!(logical_prepared.grid().mesh_motion.is_empty());
    let mut receiver = TerrainVisualImpl::new();
    receiver.admit_water_state(logical.regions().water_grid_state());
    let mut peer = TerrainVisualImpl::new();
    peer.admit_water_state(logical.regions().water_grid_state());
    let peer_before = peer.capture_water_state();
    let before = receiver.capture_water_state();
    let mut invalid = typed.clone();
    invalid.water_cells.push(typed.water_cells[0]);
    assert!(prepare_archive(&logical, &invalid).is_err());
    assert_eq!(
        receiver.capture_water_state(),
        before,
        "validation failure leaves native motion untouched"
    );
    receiver.apply_saved_terrain_visual(&prepared, &mut NoTreeDraws);
    assert_eq!(
        receiver.capture_water_state().mesh_motion,
        observed.mesh_motion
    );
    assert_eq!(peer.capture_water_state(), peer_before);
}

#[test]
fn native_water_admission_and_recapture_preserves_complete_source_status_byte() {
    crate::test_support::ensure_ambient_host();
    use crate::terrain::terrain_visual::TerrainVisualImpl;
    let mut logical = terrain(40, true);
    logical.regions_mut().water_grid_state_mut().mesh_motion.insert(
        (0, 0),
        generals_sim::terrain::WaterGridMeshMotion {
            velocity: 3.0,
            status: 0x82,
            preferred_height: 17,
        },
    );
    let mut visual = TerrainVisualImpl::new();
    visual.admit_water_state(logical.regions().water_grid_state());
    assert_eq!(
        visual.capture_water_state().mesh_motion[&(0, 0)].status,
        0x82
    );
    visual.set_water_attenuation_factors(1.0, 0.0, 0.0, 1.0);
    visual.add_water_velocity(0.0, 0.0, 2.0, 19.0);
    assert_eq!(
        visual.capture_water_state().mesh_motion[&(0, 0)].status,
        0x83,
        "C++ BitSet preserves accepted upper status bits"
    );
}

#[test]
fn native_tree_slot_round_trips_source_fields_and_deleted_rows_in_admission_order() {
    use crate::terrain::{
        TreeModuleData, TreeSphere, W3DToppleState, terrain_visual::TerrainVisualImpl,
    };
    use glam::{Vec3, Vec4};

    let logical = terrain(40, false);
    let mut visual = TerrainVisualImpl::new();
    let module = TreeModuleData {
        model_name: "Oak".into(),
        texture_name: "Oak.tga".into(),
        ..Default::default()
    };
    for (id, position) in [(42, Vec3::new(1., 2., 3.)), (7, Vec3::new(4., 5., 6.))] {
        visual.add_tree(
            id,
            position,
            2.,
            0.,
            0.,
            module.clone(),
            TreeSphere::default(),
        );
    }
    let tree = visual.tree_buffer_mut().tree_mut(0).unwrap();
    tree.sin = 0.6;
    tree.cos = 0.8;
    tree.angular_velocity = 0.125;
    tree.angular_acceleration = 0.25;
    tree.topple_direction = Vec3::new(-0.5, 0.75, 0.);
    tree.topple_state = W3DToppleState::Fogged;
    tree.angular_accumulation = 0.5;
    tree.options = 0x03;
    tree.matrix = Mat4::from_cols(
        Vec4::new(1., 2., 3., 0.),
        Vec4::new(4., 5., 6., 0.),
        Vec4::new(7., 8., 9., 0.),
        Vec4::new(10., 11., 12., 1.),
    );
    tree.sink_frames_left = 31;
    visual.tree_buffer_mut().remove_tree(7);

    let authored = visual.capture_tree_records();
    assert_eq!(authored.len(), 2);
    assert_eq!(authored[0].drawable_id, 42);
    assert_eq!(authored[1].drawable_id, 7);
    assert!(authored[1].model_name.is_empty() && authored[1].model_texture.is_empty());
    let mark = ScorchMark {
        location: [10., 20., 3.],
        radius: 5.,
        scorch_type: 2,
    };
    let archive =
        capture_archive(&logical, None, Some(&[mark]), authored.clone());
    let prepared = prepare_archive(&logical, &archive).unwrap();
    assert_eq!(prepared.tree_records(), authored);
    assert_eq!(prepared.scorches(), Some([mark].as_slice()));

    struct LowestTreeDraw;
    impl TreeRandom for LowestTreeDraw {
        fn int_range(&mut self, min: i32, _: i32) -> i32 {
            min
        }
        fn real_range(&mut self, min: f32, _: f32) -> f32 {
            min
        }
    }

    let mut receiver = TerrainVisualImpl::new();
    receiver.add_tree(1, Vec3::ZERO, 1., 0., 0., module, TreeSphere::default());
    receiver.apply_saved_terrain_visual(&prepared, &mut LowestTreeDraw);
    // C++ re-creates recognized tree types at yaw zero and omits deleted rows.
    // Angular accumulation starts anew even when the other topple fields resume.
    let mut continued = authored[0].clone();
    continued.sin = 0.0;
    continued.cos = 1.0;
    continued.angular_accumulation = 0.0;
    assert_eq!(receiver.capture_tree_records(), [continued.clone()]);
    assert_eq!(receiver.scorch_marks(), [mark]);

    let mut malformed = archive.clone();
    malformed.tree_records[0].matrix.x_axis.w = 1.;
    let error = prepare_archive(&logical, &malformed).unwrap_err();
    assert!(error.contains("non-affine"), "{error}");
    malformed.tree_records = vec![authored[0].clone(); MAX_TREES + 1];
    let error = prepare_archive(&logical, &malformed).unwrap_err();
    assert!(error.contains("TREE count"), "{error}");
    assert_eq!(receiver.capture_tree_records(), [continued]);
    assert_eq!(logical.logic_height_map_bytes(), &[40; 4]);
}

#[test]
fn restore_drops_outgoing_wash_and_accepts_same_tick_incoming_sources() {
    use crate::terrain::terrain_visual::{SurfaceDeposits, SurfaceView, TerrainVisualImpl};
    crate::test_support::ensure_ambient_host();
    let source = terrain(40, true);
    let archive = capture_archive(&source, None, Some(&[]), Vec::new());
    let prepared = prepare_archive(&source, &archive).unwrap();
    let view = SurfaceView::new(Mat4::IDENTITY);
    let mut visual = TerrainVisualImpl::new();
    visual.set_surface_detail(true, false);
    let outgoing = [0., 30., 0., 24.];
    let mut history = SurfaceDeposits::default();
    history.advance(60).unwrap().push(outgoing);
    visual.present_surface_wakes(view, view.select([outgoing]), None, &history);
    assert!(visual.has_rotor_wash());

    visual.apply_saved_terrain_visual(&prepared, &mut NoTreeDraws);
    assert!(!visual.has_rotor_wash());
    let incoming = [8., 30., 0., 24.];
    let mut history = SurfaceDeposits::default();
    history.advance(60).unwrap().push(incoming);
    visual.present_surface_wakes(view, view.select([]), None, &history);
    let flow = visual.surface_airflow(glam::Vec2::ZERO);
    let deposits: Vec<_> = flow.dust_sources().map(|s| s.0).collect();
    assert_eq!(deposits, [incoming]);
}
