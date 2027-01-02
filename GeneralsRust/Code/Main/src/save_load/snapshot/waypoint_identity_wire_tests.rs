//! Encoded waypoint ownership and receiver validation regressions.
use super::*;
fn world() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.add_player(crate::game_logic::Player::new(
        1,
        crate::game_logic::Team::USA,
        "Wire",
        true,
    ));
    let template = crate::game_logic::ThingTemplate::new("WaypointWire");
    world.definitions.templates.insert(template.name.clone(), template);
    let id = world
        .create_object_for_player("WaypointWire", 1, Vec3::ZERO)
        .unwrap();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 4;
    map.height = 4;
    map.heightmap = vec![0; 16];
    map.waypoints
        .push(game_engine::map_data::MapWaypoint {
            id: 0,
            name: String::new(),
            location: glam::Vec3::new(0., 0., 0.),
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .map_state_mut().admit_geometry(map).unwrap();
    (world, id)
}
#[test]
fn malformed_waypoint_identity_rejects_before_any_live_ai_order_mutation() {
    let (mut source, id) = world();
    source
        .host_object_mut(id)
        .unwrap()
        .stamp_pending_waypoint(0, [String::new(), String::new(), String::new()]);
    let mut current = current_tmai_payload(&source);
    assert_eq!(
        current.waypoints[0].pending,
        Some(0),
        "ID zero is distinct from no pointer"
    );
    current.waypoints[0].receiver = 0;
    let (mut receiving, receiving_id) = world();
    assert_eq!(receiving_id, id);
    receiving
        .host_object_mut(id)
        .unwrap()
        .stamp_pending_waypoint(77, ["Keep".into(), "".into(), "".into()]);
    assert!(restore_test_team_record(current, &mut receiving).is_err());
    assert_eq!(
        receiving.host_object(id).unwrap().motion.navigation.pending_waypoint_id,
        Some(77)
    );
    assert_eq!(
        receiving.host_object(id).unwrap().motion.navigation.pending_waypoint_labels,
        ["Keep", "", ""]
    );
}

#[test]
fn malformed_path_cursor_rejects_before_live_mutation() {
    let (mut source, id) = world();
    source.host_object_mut(id).unwrap().movement.set_path_coords(vec![Vec3::ZERO, Vec3::X]);
    let mut payload = current_tmai_payload(&source);
    payload.orders[0].path_cursor_ordinal = 3;
    let (mut receiver, receiver_id) = world();
    assert_eq!(receiver_id, id);
    receiver.host_object_mut(id).unwrap().motion.navigation.requested_destination = Some(Vec3::Z);
    assert!(restore_test_team_record(payload, &mut receiver).is_err());
    assert_eq!(receiver.host_object(id).unwrap().motion.navigation.requested_destination, Some(Vec3::Z));
}

#[test]
fn receiving_graph_missing_or_changed_waypoint_rejects_before_mutating_live_ai() {
    let (mut source, id) = world();
    source
        .host_object_mut(id)
        .unwrap()
        .stamp_pending_waypoint(0, [String::new(), String::new(), String::new()]);
    let current = current_tmai_payload(&source);
    for changed_slots in [false, true] {
        let mut corrupt = current.clone();
        if changed_slots {
            corrupt.orders[0].pending_waypoint_labels[0] = "Forged".into();
        } else {
            corrupt.waypoints[0].pending = Some(99);
        }
        let (mut receiving, peer_id) = world();
        assert_eq!(id, peer_id);
        receiving
            .host_object_mut(id)
            .unwrap()
            .stamp_pending_waypoint_labels(["Keep"]);
        assert!(restore_test_team_record(corrupt, &mut receiving).is_err());
        assert_eq!(
            receiving.host_object(id).unwrap().motion.navigation.pending_waypoint_labels,
            ["Keep"]
        );
        assert_eq!(
            receiving.host_object(id).unwrap().motion.navigation.completed_waypoint_id,
            None
        );
    }
}

#[test]
fn full_snapshot_waypoint_preflight_uses_incoming_ids_and_preserves_live_receiver_on_error() {
    for changed_slots in [false, true] {
        assert_full_snapshot_waypoint_preflight_preserves_receiver(|payload| {
            if changed_slots {
                payload.orders[0].pending_waypoint_labels[0] = "Forged".into();
            } else {
                payload.waypoints[0].pending = Some(99);
            }
        });
    }
}

#[test]
fn full_snapshot_rejects_duplicate_zero_and_unknown_orders_before_retirement() {
    for corruption in 0..3 {
        assert_full_snapshot_waypoint_preflight_preserves_receiver(|payload| {
            if corruption == 0 {
                let mut duplicate = payload.orders[0].clone();
                duplicate.pending_waypoint_labels[0] = "ForgedByLaterDuplicate".into();
                payload.orders.push(duplicate);
            } else {
                // Validate every saved order even without a waypoint row.
                payload.waypoints.clear();
                payload.orders[0].object_id = if corruption == 1 { 0 } else { 999 };
            }
        });
    }
}

fn assert_full_snapshot_waypoint_preflight_preserves_receiver(
    corrupt: impl FnOnce(&mut AiTeamRecordSnapshot),
) {
    let (mut source, incoming_id) = world();
    source
        .host_object_mut(incoming_id)
        .unwrap()
        .stamp_pending_waypoint(0, [String::new(), String::new(), String::new()]);
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let snapshot_bytes = generals_save::codec::encode(&snapshot).unwrap();
    let mut malformed =
        crate::save_load::snapshot::decode_bincode_world_snapshot(&snapshot_bytes).unwrap();
    corrupt(malformed.lifecycle_records.ai_teams.as_mut().unwrap());
    let bytes = generals_save::codec::encode(&malformed).unwrap();
    // Deliberately bypass archive decode validation so the restore preflight
    // itself proves that receiver identity/Terrain checks precede mutation.
    let malformed: crate::save_load::snapshot::WorldSnapshot =
        generals_save::codec::decode_exact(&bytes).unwrap();
    let (mut receiving, old_id) = world();
    receiving.destroy_object(old_id).unwrap();
    receiving.process_destroy_list();
    receiving.set_next_object_id_for_restore(ObjectId(77));
    let outgoing = receiving
        .create_object_for_player("WaypointWire", 1, Vec3::ZERO)
        .unwrap();
    assert_eq!(outgoing, ObjectId(77));
    receiving.host_object_mut(outgoing).unwrap().active_body_ledger.health.current = 43.;
    receiving.get_player_mut(1).unwrap().resources.supplies = 1337;
    receiving.set_current_frame(412);
    receiving.set_receiving_time_of_day(game_engine::common::ini::TimeOfDay::Night);
    let token = receiving
        .host_object(outgoing)
        .unwrap()
        .display.visual_draw_identity_token
        .clone();
    let error = builder
        .restore_from_snapshot(&malformed, &mut receiving)
        .unwrap_err();
    assert!(error.to_string().contains("TMAI"), "{error}");
    assert_eq!(receiving.get_current_frame(), 412);
    assert_eq!(receiving.get_player(1).unwrap().resources.supplies, 1337);
    assert_eq!(
        receiving.lighting_rules().time_of_day,
        game_engine::common::ini::TimeOfDay::Night
    );
    assert_eq!(
        receiving
            .host_objects()
            .registered_keys()
            .copied()
            .collect::<Vec<_>>(),
        [outgoing]
    );
    let actor = receiving.host_object(outgoing).unwrap();
    assert_eq!(actor.active_body_ledger.health.current, 43.);
    assert!(std::sync::Arc::ptr_eq(
        &token,
        &actor.display.visual_draw_identity_token
    ));
    assert!(receiving.host_object(incoming_id).is_none());
    assert_eq!(
        receiving
            .services.world_services
            .terrain()
            .read()
            .unwrap()
            .waypoints()
            .by_id(0)
            .unwrap()
            .get_path_label1(),
        ""
    );
    // Same incoming graph, different outgoing IDs: valid admission must use snapshot IDs.
    builder
        .restore_from_snapshot(&snapshot, &mut receiving)
        .unwrap();
    assert!(receiving.host_object(outgoing).is_none());
    assert_eq!(
        receiving
            .host_object(incoming_id)
            .unwrap()
            .motion.navigation.pending_waypoint_id,
        Some(0)
    );
}
