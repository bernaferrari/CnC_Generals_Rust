//! Actual Main group requests preserve selected-layer height without Core discovery.
use crate::game_logic::pathfinding::GridPos;
use crate::game_logic::{GameLogic, ObjectId, Team};
use glam::Vec3;

fn member_world() -> GameLogic {
    let fixture_locomotor_source = "Locomotor HqGroupHeightLocomotor\n  Surfaces = GROUND\n  Speed = 30\n  Appearance = TREADS\nEnd\n";
    let objects = "
Object HqGroupHeightMember
  KindOf = VEHICLE SELECTABLE
  Geometry = CYLINDER
  GeometryMajorRadius = 1
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface ModuleTag_AI
  End
  Locomotor = SET_NORMAL HqGroupHeightLocomotor
End
Object GenericBridge
  KindOf = STRUCTURE BRIDGE IMMOBILE
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 300
    InitialHealth = 300
  End
End
";
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "hq_group_height.ini".into(),
        objects.into(),
    )])
    .unwrap();
    let mut world = GameLogic::new();
    crate::fixture_content::author_locomotors(&mut world, fixture_locomotor_source);
    world.admit_receiving_module_content(content).unwrap();
    world
}

fn map_bytes(raw: u8, with_bridge: bool, slope: bool) -> Vec<u8> {
    let mut out = game_engine::common::system::DataChunkOutput::new();
    out.open_data_chunk("HeightMapData", 3);
    for value in [21, 21, 1, 441] {
        out.write_int(value);
    }
    for _y in 0..21 {
        for x in 0..21 {
            out.write_byte(if slope { x * 8 } else { raw });
        }
    }
    out.close_data_chunk();
    if with_bridge {
        out.open_data_chunk("ObjectsList", 3);
        use game_engine::map_object::{FLAG_BRIDGE_POINT1, FLAG_BRIDGE_POINT2};
        for (x, flags) in [(20.0, FLAG_BRIDGE_POINT1), (80.0, FLAG_BRIDGE_POINT2)] {
            out.open_data_chunk("Object", 3);
            for value in [x, 50.0, 0.0, 0.0] {
                out.write_real(value);
            }
            out.write_int(flags as i32);
            out.write_ascii_string("HqGroupHeightBridge");
            out.close_data_chunk();
        }
        out.close_data_chunk();
    }
    out.into_ckmp_bytes()
}

fn native_world(
    path: &std::path::Path,
    raw: u8,
    with_bridge: bool,
    wall: f32,
    slope: bool,
) -> (GameLogic, ObjectId) {
    std::fs::write(path, map_bytes(raw, with_bridge, slope)).unwrap();
    eprintln!("group height fixture constructing {}", path.display());
    let mut world = member_world();
    if with_bridge {
        crate::fixture_content::bridge_art::attach(
            &mut world,
            path.parent().unwrap(),
            ["HqGroupHeightBridge".to_owned()],
            [-10.0, 10.0],
            0.0,
            1.0,
        );
    }
    world.set_ai_definition_base(game_engine::common::ini::AIData {
        wall_height: wall,
        ..Default::default()
    });
    eprintln!("group height fixture admitting {}", path.display());
    assert!(world.load_map(path.to_str().unwrap()));
    eprintln!("group height fixture admitted {}", path.display());
    let raw_height = if slope { 75.0 } else { raw as f32 * 0.625 };
    let id = world
        .create_object(
            "HqGroupHeightMember",
            Team::USA,
            Vec3::new(140.0, raw_height, 140.0),
        )
        .unwrap();
    assert_eq!(world.objects[&id].body_initial_health(), 100.0);
    assert_eq!(world.objects[&id].active_body_ledger.health.current, 100.0);
    assert!(world.objects[&id].is_alive());
    assert!(
        crate::game_logic::PathfindingGrid::is_doing_ground_movement(
            world.host_object(id).unwrap()
        )
    );
    world.pathfinding_system.grid.add_wall_piece(
        900,
        Vec3::new(50.0, wall, 120.0),
        0.0,
        30.0,
        20.0,
    );
    world.pathfinding_system.grid.allocate_and_classify_wall_layer();
    (world, id)
}

fn with_foreign_held(run: impl FnOnce()) {
    let foreign = gamelogic::system::engine_stores::new_for_world();
    let terrain = foreign.services().terrain().write().unwrap();
    let ai = foreign.ai().write().unwrap();
    gamelogic::system::engine_stores::with_active_stores(&foreign, run);
    drop((terrain, ai));
}

fn assert_member_heights(world: &mut GameLogic, id: ObjectId, raw: f32, deck: f32, wall: f32) {
    for (destination, expected_layer, expected_height) in [
        (Vec3::new(140.0, raw, 140.0), 1, raw),
        (Vec3::new(50.0, deck, 50.0), 2, deck),
        (Vec3::new(50.0, wall, 120.0), 15, wall),
    ] {
        assert_eq!(
            ({
                let ground_owner = world.services.world_services.terrain();
                let ground_loan = crate::read_or_recover(ground_owner);
                let ground_source =
                    crate::game_logic::pathfinding::PathfindingGround::receiving(ground_loan.geometry());
                world
                    .pathfinding_system
                    .grid
                    .layer_for_destination(destination, &ground_source)
            }) as u8,
            expected_layer
        );
        eprintln!("group height request layer{expected_layer} height{expected_height}");
        let adjusted = world.adjust_group_member_goal(id, destination, destination);
        eprintln!("group height resolved layer{expected_layer}: {adjusted:?}");
        assert_eq!(
            adjusted.y, expected_height,
            "actual owned layer {expected_layer}"
        );
        let grid = &world.pathfinding_system.grid;
        assert_eq!(world.host_object(id).unwrap().motion.navigation.pathfind_goal_layer, expected_layer);
        assert_eq!(
            world.host_object(id).unwrap().motion.navigation.pathfind_goal_cell,
            {
                let c = grid.world_to_grid(adjusted);
                (c.x, c.y)
            },
            "group goal receipt uses the actual adjusted destination"
        );
    }
}

#[test]
fn main_group_goals_use_driving_ground_bridge_and_wall_with_foreign_ai_held() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "main_group_goals_use_driving_ground_bridge_and_wall_with_foreign_ai_held",
        || {
            let temp = tempfile::tempdir().unwrap();
            let (mut first, id) =
                native_world(&temp.path().join("A.map"), 5, true, 21.0, false);
            let (mut other, other_id) =
                native_world(&temp.path().join("B.map"), 12, true, 55.0, false);
            assert_eq!(id, other_id);
            with_foreign_held(|| {
                // TerrainLogic samples both bridge ends and adds the
                // source quarter-unit deck lift.
                assert_member_heights(&mut first, id, 3.125, 3.375, 21.0);
                assert_member_heights(&mut other, other_id, 7.5, 7.75, 55.0);
                eprintln!("group height resetting B");
                other.reset();
                eprintln!("group height reset B; constructing inert owner");
                let _inert = GameLogic::new();
                eprintln!("group height inert owner constructed; rereading A");
                assert_member_heights(&mut first, id, 3.125, 3.375, 21.0);
            });
        },
    );
}

#[test]
fn group_selected_layer_clips_footprints_and_excludes_unlinked_or_buried_decks() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "group_selected_layer_clips_footprints_and_excludes_unlinked_or_buried_decks",
        || {
            let temp = tempfile::tempdir().unwrap();
            let (mut world, _) =
                native_world(&temp.path().join("Clip.map"), 5, true, 55.0, false);
            let grid = &mut world.pathfinding_system.grid;
            let bridge = Vec3::new(50.0, 99.0, 50.0);
            let wall = Vec3::new(50.0, 99.0, 120.0);
            let outside = Vec3::new(150.0, 99.0, 150.0);
            with_foreign_held(|| {
                assert_eq!(grid.layer_height_clipped(bridge, 2, 3.125), 3.375);
                assert_eq!(grid.layer_height_clipped(wall, 15, 3.125), 55.0);
                assert_eq!(grid.layer_height_clipped(outside, 2, 3.125), 3.125);
                assert_eq!(grid.layer_height_clipped(outside, 15, 3.125), 3.125);
                assert_eq!(
                    grid.layer_height_clipped(bridge, 2, 40.0),
                    40.0,
                    "buried deck does not replace raw terrain"
                );
                assert_eq!(grid.layer_height_clipped(outside, 1, 0.0), 0.0);
                assert_eq!(grid.layer_height_clipped(outside, 1, -7.0), -7.0);
                grid.deactivate_bridge_layer(2);
                assert_eq!(
                    grid.layer_height_clipped(bridge, 2, 3.125),
                    3.125,
                    "unlink removes selected layer's geometry"
                );
            });
        },
    );
}

#[test]
fn enhanced_group_slot_keeps_spacing_and_uses_its_own_slope_height() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "enhanced_group_slot_keeps_spacing_and_uses_its_own_slope_height",
        || {
            let temp = tempfile::tempdir().unwrap();
            let (mut world, id) = native_world(&temp.path().join("Slope.map"), 0, false, 0.0, true);
            assert!(world.rules.motion_rules.enhanced());
            with_foreign_held(|| {
                // The click was at x=80. This member's assigned position
                // lies three world units farther up the same ramp.
                let click = Vec3::new(80., 45., 80.);
                let slot = Vec3::new(83., click.y, 80.);
                let adjusted = world.adjust_group_member_goal(id, slot, click);
                assert_eq!((adjusted.x, adjusted.z), (slot.x, slot.z));
                assert!((adjusted.y - 46.5).abs() < 1e-5, "{adjusted:?}");
                let cell = world.pathfinding_system.grid.world_to_grid(slot);
                assert_eq!(
                    world.host_object(id).unwrap().motion.navigation.pathfind_goal_cell,
                    (cell.x, cell.y)
                );
            });
        },
    );
}

#[test]
fn group_goal_samples_final_adjusted_xy_on_authored_cpp_height_plane() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "group_goal_samples_final_adjusted_xy_on_authored_cpp_height_plane",
        || {
            let temp = tempfile::tempdir().unwrap();
            let (mut world, id) = native_world(&temp.path().join("Slope.map"), 0, false, 0.0, true);
            // Classic movement snaps this request to a cell. The enhanced
            // planner's exact subcell destination is covered separately.
            world.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
            let requested = Vec3::new(83.0, 0.0, 80.0);
            with_foreign_held(|| {
                let adjusted = world.adjust_group_member_goal(id, requested, requested);
                assert_ne!(
                    adjusted.x, requested.x,
                    "fixture exercises actual cell adjustment"
                );
                // C++ BaseHeightMap byte arithmetic: the adjusted cell is
                // world(80,80), border1 gives sample x9, raw byte9*8=72,
                // and 72*0.625 is exactly 45. The old byte/255 presentation
                // projection introduced one ULP; it is no longer the owner.
                assert_eq!((adjusted.x, adjusted.z), (80.0, 80.0));
                assert_eq!(adjusted.y.to_bits(), 45.0_f32.to_bits());
                let analytic_height = 0.5 * adjusted.x + 5.0;
                assert_eq!(adjusted.y.to_bits(), analytic_height.to_bits());
                assert_ne!(
                    adjusted.y,
                    0.5 * requested.x + 5.0,
                    "pre-adjustment sampling must fail"
                );
            });
        },
    );
}

#[test]
fn group_goal_accepts_owned_zero_and_negative_cache_without_ambient_fallback() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "group_goal_accepts_owned_zero_and_negative_cache_without_ambient_fallback",
        || {
            let mut world = member_world();
            let id = world
                .create_object("HqGroupHeightMember", Team::USA, Vec3::ZERO)
                .unwrap();
            let width = world.pathfinding_system.grid.width();
            let height = world.pathfinding_system.grid.height();
            with_foreign_held(|| {
                for raw in [-7.0, 0.0] {
                    assert!(world.restore_terrain_heights_from_grid(
                        width as u32,
                        height as u32,
                        &vec![raw; (width * height) as usize],
                    ));
                    let requested = Vec3::new(80.0, raw, 80.0);
                    let adjusted = world.adjust_group_member_goal(id, requested, requested);
                    assert_eq!(
                        adjusted.y, raw,
                        "zero and negative samples are actual content"
                    );
                }
            });
        },
    );
}

#[test]
fn logical_extent_queue_admission_uses_driving_active_boundary_and_constructor_is_inert() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "logical_extent_queue_admission_uses_driving_active_boundary_and_constructor_is_inert",
        || {
            let common = std::sync::Arc::new(
                game_engine::common::common_services::CommonServices::new(),
            );
            game_engine::common::common_services::with_common_services(&common, || {
            fn admit_boundary(world: &mut GameLogic, cells: i32) {
                let mut data = game_engine::map_data::MapData::new();
                data.width = 32;
                data.height = 32;
                data.heightmap = vec![0; 32 * 32];
                data.boundaries = vec![glam::IVec2::new(cells, cells)];
                world
                    .services.world_services
                    .terrain()
                    .write()
                    .unwrap()
                    .load_map_geometry(data);
            }
            let mut first = GameLogic::new();
            let mut other = GameLogic::new();
            first.override_world_size(640.0, 640.0);
            other.override_world_size(640.0, 640.0);
            admit_boundary(&mut first, 12);
            admit_boundary(&mut other, 25);
            with_foreign_held(|| {
                let inert = GameLogic::new();
                let grid = &inert.pathfinding_system.grid;
                // Main declares512 units with10-unit path cells: ceil gives
                //52 storage cells, but floor-1 excludes the final partial cell.
                assert_eq!((grid.width(), grid.height()), (52, 52));
                assert!(grid.in_logical_extent(GridPos::new(0, 0)));
                assert!(grid.in_logical_extent(GridPos::new(50, 50)));
                assert!(!grid.in_logical_extent(GridPos::new(51, 51)));
                let _ = first.process_pathfind_queue();
                let _ = other.process_pathfind_queue();
                //640-unit Main world is centered at-320. Thus world0 is
                //cell32, and the CPP boundary hi-exclusive cell counts give
                //A32..43, B32..56, then A32..37 independently of query helpers.
                assert!(
                    !first
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(31, 31))
                );
                assert!(
                    first
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(32, 32))
                );
                assert!(
                    !other
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(31, 31))
                );
                assert!(
                    other
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(32, 32))
                );
                assert!(
                    !other
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(57, 57))
                );
                assert!(
                    first
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(43, 43))
                );
                assert!(
                    !first
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(44, 44))
                );
                assert!(
                    other
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(56, 56))
                );
                admit_boundary(&mut first, 6);
                let _ = first.process_pathfind_queue();
                assert!(
                    !first
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(31, 31))
                );
                assert!(
                    first
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(32, 32))
                );
                assert!(
                    first
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(37, 37))
                );
                assert!(
                    !first
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(38, 38))
                );
                assert!(
                    other
                        .pathfinding_system
                        .grid
                        .in_logical_extent(GridPos::new(56, 56))
                );
            });
            });
        },
    );
}
