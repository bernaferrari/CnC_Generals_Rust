use super::super::*;

fn transport_world() -> (GameLogic, ObjectId, ObjectId) {
    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "First", true));
    world.add_player(Player::new(2, Team::USA, "Second", true));
    let mut transport = ThingTemplate::new("AmericaVehicleHumvee");
    transport.add_kind_of(KindOf::Vehicle).set_health(300.0);
    let mut passenger = ThingTemplate::new("AmericaInfantryRanger");
    passenger.add_kind_of(KindOf::Infantry).set_health(100.0);
    world
        .definitions.templates
        .insert("AmericaVehicleHumvee".into(), transport);
    world
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), passenger);
    let transport = world
        .create_object_for_player("AmericaVehicleHumvee", 1, glam::Vec3::ZERO)
        .unwrap();
    let passenger = world
        .create_object_for_player("AmericaInfantryRanger", 1, glam::Vec3::ZERO)
        .unwrap();
    assert!(
        world
            .objects
            .get_mut(&transport)
            .unwrap()
            .add_occupant(passenger)
    );
    world.set_fixture_object_contained_by(passenger, Some(transport));
    let frame = world.timing.frame;
    world.objects.get_mut(&transport).unwrap().set_ai_state(
        AIState::Moving,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    (world, transport, passenger)
}

fn garrison_world() -> (GameLogic, ObjectId, ObjectId) {
    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "First", true));
    world.add_player(Player::new(2, Team::USA, "Second", true));
    let mut garrison = ThingTemplate::new("OwnerGarrison");
    garrison
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0);
    garrison.transport.contain_module = crate::game_logic::ContainModuleMetadata {
        kind: crate::game_logic::ContainModuleKind::Garrison,
        slots: Some(4),
        ..Default::default()
    };
    let mut passenger = ThingTemplate::new("OwnerGarrisonPassenger");
    passenger.add_kind_of(KindOf::Infantry).set_health(100.0);
    world.definitions.templates.insert("OwnerGarrison".into(), garrison);
    world
        .definitions.templates
        .insert("OwnerGarrisonPassenger".into(), passenger);
    let garrison = world
        .create_object_for_player("OwnerGarrison", 1, glam::Vec3::ZERO)
        .unwrap();
    let passenger = world
        .create_object_for_player("OwnerGarrisonPassenger", 1, glam::Vec3::ZERO)
        .unwrap();
    assert!(
        world
            .objects
            .get_mut(&garrison)
            .unwrap()
            .add_occupant(passenger)
    );
    world.set_fixture_object_contained_by(passenger, Some(garrison));
    // A garrisoned rider's AI is parked inside the container (the state the
    // garrison enter path stamps); capture must not disturb it.
    let frame = world.timing.frame;
    world.objects.get_mut(&passenger).unwrap().set_ai_state(
        AIState::Garrisoned,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    (world, garrison, passenger)
}

#[test]
fn same_faction_owner_change_idles_and_orders_exit_only_in_receiving_world() {
    let (mut world, transport, passenger) = transport_world();
    let (peer, peer_transport, _) = transport_world();
    let (object, events, partition) = world
        .host_object_ownership_partition_mut(transport)
        .unwrap();
    object.set_team_and_owner_with_partition_owner(Team::USA, Some(2), events, partition);
    let _ = world.on_capture_object_owned(transport, Team::USA, Team::USA, true);
    assert_eq!(world.objects[&transport].ai_state(), AIState::Idle);
    assert!(world.objects[&transport].transport_movement().pending_evacuate);
    assert_eq!(world.objects[&passenger].transit.contained_by, Some(transport));
    assert_eq!(world.roster.players[&2].statistics.objects_captured(), 0);
    assert_eq!(world.roster.players[&1].statistics.objects_captured(), 0);
    assert_eq!(peer.objects[&peer_transport].ai_state(), AIState::Moving);
    assert!(!peer.objects[&peer_transport].transport_movement().pending_evacuate);
    assert_eq!(peer.roster.players[&2].statistics.objects_captured(), 0);
}

#[test]
fn same_owner_unit_team_callback_preserves_orders_without_scoring_or_evacuation() {
    let (mut world, transport, passenger) = transport_world();
    world
        .objects
        .get_mut(&transport)
        .unwrap()
        .set_script_unsellable(true);
    let _ = world.on_capture_object_owned(transport, Team::USA, Team::USA, false);
    assert_eq!(world.objects[&transport].ai_state(), AIState::Moving);
    assert!(!world.objects[&transport].transport_movement().pending_evacuate);
    assert_eq!(world.objects[&passenger].transit.contained_by, Some(transport));
    assert_eq!(world.roster.players[&1].statistics.objects_captured(), 0);
}

#[test]
fn defect_post_voice_phase_ejects_immediately_after_capture_walk_order() {
    let (mut world, transport, passenger) = transport_world();
    world
        .on_capture_kick_passengers_owned_with_effects(transport, true, &mut Default::default())
        .expect("capture passengers fixture requires a receiving Team");
    assert!(world.objects[&transport].transport_movement().pending_evacuate);
    assert_eq!(world.objects[&passenger].transit.contained_by, Some(transport));
    world.on_defect_kick_passengers_owned_with_effects(transport, &mut Default::default());
    assert_eq!(world.objects[&passenger].transit.contained_by, None);
    assert!(
        !world.objects[&transport]
            .contained_units()
            .contains(&passenger)
    );
}

#[test]
fn ordinary_garrison_on_capture_keeps_occupants_but_defect_kicks_them_immediately() {
    let (mut world, garrison, passenger) = garrison_world();
    let (object, events, partition) = world.host_object_ownership_partition_mut(garrison).unwrap();
    object.set_team_and_owner_with_partition_owner(Team::USA, Some(2), events, partition);
    let _ = world.on_capture_object_owned(garrison, Team::USA, Team::USA, true);
    assert_eq!(world.objects[&garrison].contained_units(), vec![passenger]);
    assert_eq!(world.objects[&passenger].transit.contained_by, Some(garrison));
    assert_eq!(world.objects[&passenger].ai_state(), AIState::Garrisoned);

    // Object::defect separately checks isKickOutOnCapture (OpenContain's
    // default is TRUE) and calls removeAllContained immediately.
    world.on_defect_kick_passengers_owned_with_effects(garrison, &mut Default::default());
    assert!(world.objects[&garrison].contained_units().is_empty());
    assert_eq!(world.objects[&passenger].transit.contained_by, None);
}
