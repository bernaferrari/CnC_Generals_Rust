use crate::game_logic::pathfinding::{GridPos, PathGoalUpdate, PathPositionFootprint};
use crate::game_logic::{AIState, GameLogic, ObjectAudio, Player};
use crate::save_load::snapshot::SnapshotBuilder;
use crate::save_load::SaveLoadError;
use generals_game_domain::{ObjectId, Team};
use glam::Vec3;
use generals_sim::pathfinding::PathfindLayerEnum;

fn tunnel_world(capacity: i32) -> (GameLogic, ObjectId, ObjectId) {
    let mut logic = GameLogic::new();
    logic.admit_tunnel_capacity_baseline(capacity);
    logic.add_player(Player::new(1, Team::GLA, "TunnelGLA", true));
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("SavedTunnelEntrance")
                .kind_of("STRUCTURE SELECTABLE")
                .health(500.0)
                .module("Behavior = TunnelContain Tunnel\nEnd"),
            crate::fixture_content::FixtureObject::new("SavedTunnelInfantry")
                .kind_of("INFANTRY SELECTABLE")
                .health(100.0)
                .walker(),
        ],
    );
    let entrance = logic
        .create_object("SavedTunnelEntrance", Team::GLA, Vec3::ZERO)
        .unwrap();
    let rider = logic
        .create_object("SavedTunnelInfantry", Team::GLA, Vec3::ZERO)
        .unwrap();
    (logic, entrance, rider)
}

fn enter_tunnel(logic: &mut GameLogic, rider: ObjectId, entrance: ObjectId) {
    let object = logic.host_object_mut(rider).unwrap();
    object.targeting.target = Some(entrance);
    object.set_ai_state(
        AIState::Entering,
        0,
        &mut ObjectAudio::record(&mut Vec::new()),
    );
    logic.try_physics_collide(rider, entrance, 1.0).unwrap();
    assert_eq!(logic.host_object(rider).unwrap().transit.contained_by, Some(entrance));
}

fn occupied_tunnel_source() -> (GameLogic, ObjectId, ObjectId) {
    let (mut source, entrance, rider) = tunnel_world(3);
    enter_tunnel(&mut source, rider, entrance);
    (source, entrance, rider)
}

#[test]
fn tunnel_saved_passenger_is_removed_from_world_membership_after_restore() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "tunnel_saved_passenger_is_removed_from_world_membership_after_restore",
        || {
            let (source, entrance, rider) = occupied_tunnel_source();
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            assert!(
                snapshot
                    .tunnel_network
                    .is_in_network(1, rider),
                "the live shared player pool must be captured"
            );

            let (mut receiving, restored_entrance, restored_rider) = tunnel_world(2);
            assert_eq!((entrance, rider), (restored_entrance, restored_rider));
            builder
                .restore_from_snapshot(&snapshot, &mut receiving)
                .unwrap();

            assert!(
                receiving
                    .tunnel_network_registry()
                    .is_in_network(1, rider)
            );
            let rider_object = receiving.host_object(rider).unwrap();
            assert_eq!(rider_object.transit.contained_by, Some(entrance));
            assert!(rider_object.status.masked);
            assert!(rider_object.display.appearance.drawable_hidden);
            let (_, partition) = receiving.host_objects_and_partition_mut();
            assert!(!partition.is_registered(rider.0));
            assert!(partition.is_registered(entrance.0));
        },
    );
}

#[test]
fn tunnel_postload_removes_re_admitted_group_partition_and_drawable_membership() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "tunnel_postload_removes_re_admitted_group_partition_and_drawable_membership",
        || {
            let (mut world, _, rider) = occupied_tunnel_source();
            // Model the reconstructed restore-time object: visible, partitioned,
            // group-owned, and pathfinder-registered before postload runs.
            world.change_owned_containment_world_membership(rider, true);
            let group = world.create_team_ai_group(&[rider.0]);
            assert_eq!(world.ai_group_id_of(rider), Some(group));
            world.pathfinding_system.map_ready = true;
            let (position, radius, layer) = {
                let rider_object = world.host_object(rider).unwrap();
                (
                    rider_object.get_position(),
                    rider_object.geometry_info().bounding_circle_radius(),
                    rider_object.motion.pathfind_layer,
                )
            };
            let position_cell = world.pathfinding_system.grid.update_path_position_cell(
                &PathPositionFootprint {
                    unit_id: rider.0,
                    radius,
                    layer,
                    on_ground: true,
                },
                (-1, -1),
                position,
            );
            let goal_cell = world.pathfinding_system.grid.update_path_goal_cell(PathGoalUpdate {
                unit_id: rider.0,
                radius,
                old_cell: (-1, -1),
                old_layer: layer,
                new_layer: layer,
                new_on_ground: true,
                goal: position + Vec3::new(20.0, 0.0, 0.0),
            });
            {
                let rider_object = world.host_object_mut(rider).unwrap();
                rider_object.motion.navigation.pathfind_cur_cell = position_cell;
                rider_object.motion.navigation.pathfind_goal_cell = goal_cell;
                rider_object.motion.navigation.pathfind_goal_layer = layer;
            }
            let layer_enum = PathfindLayerEnum::from_u32(layer as u32);
            assert_eq!(
                world.pathfinding_system.grid.position_unit_on_layer(
                    GridPos::new(position_cell.0, position_cell.1),
                    layer_enum,
                ),
                rider.0
            );
            assert_eq!(
                world.pathfinding_system.grid.goal_unit_on_layer(
                    GridPos::new(goal_cell.0, goal_cell.1),
                    layer_enum,
                ),
                rider.0
            );
            {
                let (_, partition) = world.host_objects_and_partition_mut();
                assert!(partition.is_registered(rider.0));
            }
            assert!(!world.host_object(rider).unwrap().display.appearance.drawable_hidden);

            world.finish_tunnel_network_postload().unwrap();

            assert_eq!(world.ai_group_id_of(rider), None);
            let (_, partition) = world.host_objects_and_partition_mut();
            assert!(!partition.is_registered(rider.0));
            assert!(world.host_object(rider).unwrap().display.appearance.drawable_hidden);
            assert_eq!(
                world.pathfinding_system.grid.position_unit_on_layer(
                    GridPos::new(position_cell.0, position_cell.1),
                    layer_enum,
                ),
                0
            );
            assert_eq!(
                world.pathfinding_system.grid.goal_unit_on_layer(
                    GridPos::new(goal_cell.0, goal_cell.1),
                    layer_enum,
                ),
                0
            );
            let rider_object = world.host_object(rider).unwrap();
            assert_eq!(rider_object.motion.navigation.pathfind_cur_cell, (-1, -1));
            assert_eq!(rider_object.motion.navigation.pathfind_goal_cell, (-1, -1));
        },
    );
}

#[test]
fn tunnel_snapshot_rejects_missing_postload_passenger_before_mutation() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "tunnel_snapshot_rejects_missing_postload_passenger_before_mutation",
        || {
            let (source, _, rider) = occupied_tunnel_source();
            let builder = SnapshotBuilder::new();
            let mut snapshot = builder.create_world_snapshot(&source).unwrap();
            snapshot.objects.remove(&rider);
            snapshot
                .lifecycle_records
                .object_order
                .retain(|id| *id != rider);

            let (mut receiving, _, _) = tunnel_world(2);
            let error = builder
                .restore_from_snapshot(&snapshot, &mut receiving)
                .unwrap_err();
            let expected = format!("tunnel tracker postload object {} missing", rider.0);
            assert!(
                matches!(&error, SaveLoadError::Corrupted(message) if message.as_str() == expected.as_str()),
                "unexpected error: {error}"
            );
            assert!(
                receiving.host_object(rider).is_some(),
                "validation must run before the receiving roster is retired"
            );
            let (_, partition) = receiving.host_objects_and_partition_mut();
            assert!(partition.is_registered(rider.0));
        },
    );
}
