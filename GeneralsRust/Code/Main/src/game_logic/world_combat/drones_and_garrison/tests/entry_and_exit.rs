use super::*;

#[test]
fn heal_contain_auto_exit_walks_exit_path() {
    use crate::game_logic::{ContainAdmission, ContainModuleKind, ContainModuleMetadata};
    let mut logic = GameLogic::new();
    logic
        .roster.players
        .insert(0, Player::new(0, Team::USA, "USA", true));
    let mut pad = ThingTemplate::new("AmericaBarracks");
    pad.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::HealPad)
        .set_health(800.0);
    pad.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Heal,
        slots: Some(10),
        admission: ContainAdmission::InfantryOnly,
        frames_for_full_heal: Some(0),
        ..ContainModuleMetadata::default()
    };
    logic.definitions.templates.insert("AmericaBarracks".into(), pad);
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    let barracks = logic
        .create_object("AmericaBarracks", Team::USA, Vec3::ZERO)
        .unwrap();
    let ranger_id = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    if let Some(r) = logic.host_object_mut(ranger_id) {
        r.active_body_ledger.health.current = 20.0;
        r.owner_player_id = Some(0);
    }
    assert!(
        logic
            .host_object_mut(barracks)
            .unwrap()
            .add_occupant(ranger_id)
    );
    if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(ranger_id) {
        r.set_contained_by_with_partition_owner(Some(barracks), true, fixture_partition_r);
    }
    logic.economy.infrastructure.tunnel_network.stamp_contained_by_frame(ranger_id, 0);
    logic.timing.frame = 1;
    let _ = logic.update_support_states(&[ranger_id], 1.0 / 30.0);
    let r = logic.host_object(ranger_id).unwrap();
    assert!(r.transit.contained_by.is_none());
    assert!(
        matches!(r.ai_state(), AIState::Moving),
        "HealContain auto-exit must follow ExitStart/End, not Idle on an 8-unit circle"
    );
    assert!(r.status.moving);
}

#[test]
fn open_contain_exit_path_cycles_numbered_like_cpp() {
    let mut t = ThingTemplate::new("HV_EXIT");
    t.add_kind_of(KindOf::Vehicle);
    t.set_health(200.0);
    let mut obj = crate::game_logic::Object::new(t, crate::game_logic::ObjectId(1), Team::USA);
    obj.set_position(Vec3::new(10.0, 0.0, 4.0));
    obj.set_orientation(0.0);
    let origin = obj.get_position();
    let logic = GameLogic::new();
    let (s1, e1, n1) = logic.open_contain_exit_path(&obj, Default::default(), 3, None);
    assert_eq!(n1.saved(), 2, "C++ m_whichExitPath cycles 1→2 after ExitStart01");
    assert!((s1 - origin).length() < 0.01, "missing bone → hull start");
    assert!(
        (e1 - origin).length() > 8.0,
        "missing bone → forward ExitEnd, not Idle ring: e1={e1:?}"
    );
    let (_, _, n2) = logic.open_contain_exit_path(&obj, n1, 3, None);
    assert_eq!(n2.saved(), 3);
    let (_, _, n3) = logic.open_contain_exit_path(&obj, n2, 3, None);
    assert_eq!(n3.saved(), 1);
    let (_, e_single, next_single) = logic.open_contain_exit_path(
        &obj,
        generals_sim::containment_exit::ExitPathCursor::from_saved(1),
        1,
        None,
    );
    assert_eq!(next_single.saved(), 1);
    assert!((e_single - origin).length() > 8.0);
}

#[test]
fn walk_unit_via_open_contain_exit_cycles_humvee_paths() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("HV_CYCLE");
    t.add_kind_of(KindOf::Vehicle);
    t.set_health(200.0);
    t.transport.contain_module = crate::game_logic::ContainModuleMetadata {
        kind: crate::game_logic::ContainModuleKind::Transport,
        slots: Some(5),
        ..Default::default()
    };
    logic.definitions.templates.insert("HV_CYCLE".into(), t);
    let mut p = ThingTemplate::new("HV_CYCLE_P");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("HV_CYCLE_P".into(), p);
    let transport = logic
        .create_object("HV_CYCLE", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    {
        logic
            .host_object_mut(transport)
            .unwrap()
            .install_humvee_transport();
    }
    let a = logic
        .create_object("HV_CYCLE_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("HV_CYCLE_P", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    let rally = Vec3::new(93.0, 3.0, 51.0);
    logic.host_object_mut(transport).unwrap().transit.passengers.open_contain_rally_point = Some(rally);
    logic.walk_unit_via_open_contain_exit(a, transport);
    let passenger = logic.host_object(a).unwrap();
    let path = passenger.movement.path.coords();
    assert_eq!(path.len(), 4);
    assert_eq!(path[1], path[2], "OpenContain repeats the adjusted exit end");
    assert_eq!(path[3], rally, "the rally point stays unadjusted");
    assert_eq!(
        logic.host_object(transport).unwrap().transit.passengers.exit_path_cursor.saved(),
        2,
        "first rider consumes ExitStart01"
    );
    logic.walk_unit_via_open_contain_exit(b, transport);
    assert_eq!(
        logic.host_object(transport).unwrap().transit.passengers.exit_path_cursor.saved(),
        3,
        "second rider consumes ExitStart02"
    );
    assert_eq!(logic.host_object(a).unwrap().ai_state(), AIState::Moving);
    assert_eq!(logic.host_object(b).unwrap().ai_state(), AIState::Moving);
}

#[test]
fn walk_unit_via_open_contain_exit_resets_mood_and_plays_template_audio() {
    // execute_exit walk resets next_mood_check_time
    // and admits receiving onRemoving SoundExit + SoundFallingFromPlane.
    use crate::game_logic::containment_audio_test_support as audio;
    let mut logic = GameLogic::new();
    audio::admit(
        &mut logic,
        r#"
Object MOOD_HV
 KindOf = VEHICLE
 SoundExit = MoodExit
 Behavior = TransportContain ContainTag
  Slots = 5
 End
 Body = ActiveBody BodyTag
  MaxHealth = 200
  InitialHealth = 200
 End
End
Object MOOD_HV_P
 KindOf = INFANTRY
 SoundFallingFromPlane = MoodFalling
 Body = ActiveBody BodyTag
  MaxHealth = 100
  InitialHealth = 100
 End
End
"#,
    );
    let mut output = audio::manager(&["MoodExit", "MoodFalling"]);
    logic.timing.frame = 77;
    let mut t = logic.definitions.templates.remove("MOOD_HV").unwrap();
    t.add_kind_of(KindOf::Vehicle);
    t.set_health(200.0);
    t.transport.contain_module = crate::game_logic::ContainModuleMetadata {
        kind: crate::game_logic::ContainModuleKind::Transport,
        slots: Some(5),
        ..Default::default()
    };
    logic.definitions.templates.insert("MOOD_HV".into(), t);
    let mut p = logic.definitions.templates.remove("MOOD_HV_P").unwrap();
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("MOOD_HV_P".into(), p);
    let transport = logic
        .create_object("MOOD_HV", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let rider = logic
        .create_object("MOOD_HV_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    if let Some((u, fixture_partition_u)) = logic.host_object_and_partition_mut(rider) {
        u.orders.next_mood_check_time = 9999;
        u.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_u);
    }
    logic.walk_unit_via_open_contain_exit_with_effects(
        rider,
        transport,
        &mut crate::game_logic::ScriptPresentationEffects {
            audio: Some(&mut output),
            ..Default::default()
},
    );
    let u = logic.host_object(rider).unwrap();
    assert_eq!(u.orders.next_mood_check_time, 77);
    assert_eq!(u.ai_state(), AIState::Moving);
    audio::assert_events(&output, &[("MoodExit", transport), ("MoodFalling", rider)]);
}

#[test]
fn walk_unit_via_open_contain_exit_airborne_falls_without_invented_hull_kick() {
    // C++ onRemoving setAllowToFall when above terrain.
    // KeepContainerVelocityOnExit defaults false; do not invent hull motive.
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("AIR_DROP_T");
    t.add_kind_of(KindOf::Aircraft);
    t.set_health(200.0);
    t.transport.contain_module = crate::game_logic::ContainModuleMetadata {
        kind: crate::game_logic::ContainModuleKind::Transport,
        slots: Some(8),
        ..Default::default()
    };
    logic.definitions.templates.insert("AIR_DROP_T".into(), t);
    let mut p = ThingTemplate::new("AIR_DROP_P");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("AIR_DROP_P".into(), p);
    let transport = logic
        .create_object("AIR_DROP_T", Team::USA, Vec3::new(0.0, 20.0, 0.0))
        .unwrap();
    {
        let h = logic.host_object_mut(transport).unwrap();
        h.status.airborne_target = true;
        h.movement.velocity = Vec3::new(12.0, 0.0, 0.0);
    }
    let rider = logic
        .create_object("AIR_DROP_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    if let Some((u, fixture_partition_u)) = logic.host_object_and_partition_mut(rider) {
        u.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_u);
    }
    logic.walk_unit_via_open_contain_exit(rider, transport);
    let u = logic.host_object(rider).unwrap();
    assert!(u.motion.physics_motion.allow_to_fall);
    assert_eq!(u.motion.physics.motive_force_expires, 0);
    assert_eq!(u.motion.physics.pending_velocity_change, Vec3::ZERO);
}

#[test]
fn walk_unit_via_open_contain_exit_keep_velocity_applies_authored_kick() {
    // Leftover/C++ kick only when KeepContainerVelocityOnExit is Yes.
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("KEEP_VEL_T");
    t.add_kind_of(KindOf::Vehicle);
    t.set_health(200.0);
    t.transport.contain_module = crate::game_logic::ContainModuleMetadata {
        kind: crate::game_logic::ContainModuleKind::Transport,
        slots: Some(5),
        keep_container_velocity_on_exit: true,
        ..Default::default()
    };
    logic.definitions.templates.insert("KEEP_VEL_T".into(), t);
    let mut p = ThingTemplate::new("KEEP_VEL_P");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("KEEP_VEL_P".into(), p);
    let transport = logic
        .create_object("KEEP_VEL_T", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    {
        logic.host_object_mut(transport).unwrap().movement.velocity = Vec3::new(9.0, 0.0, 0.0);
    }
    let rider = logic
        .create_object("KEEP_VEL_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    if let Some((u, fixture_partition_u)) = logic.host_object_and_partition_mut(rider) {
        u.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_u);
    }
    logic.walk_unit_via_open_contain_exit(rider, transport);
    let u = logic.host_object(rider).unwrap();
    assert_eq!(
        u.motion.physics.motive_force_expires,
        crate::game_logic::MOTIVE_FRAMES_RESIDUAL
    );
    assert!((u.motion.physics.pending_velocity_change.x - 9.0).abs() < 1e-4);
    assert!(!u.motion.physics_motion.allow_to_fall);
}

#[test]
fn walk_unit_via_open_contain_exit_opens_and_closes_door() {
    // Leftover DoorOpenTime default 1 flashes OPENING then CLOSING.
    use crate::game_logic::host_enum_table_residual::{
        door_1_closing_model_bit, door_1_opening_model_bit,
    };
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("DOOR_HV");
    t.add_kind_of(KindOf::Vehicle);
    t.set_health(200.0);
    t.transport.contain_module = crate::game_logic::ContainModuleMetadata {
        kind: crate::game_logic::ContainModuleKind::Transport,
        slots: Some(5),
        ..Default::default()
    };
    logic.definitions.templates.insert("DOOR_HV".into(), t);
    let mut p = ThingTemplate::new("DOOR_HV_P");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("DOOR_HV_P".into(), p);
    let transport = logic
        .create_object("DOOR_HV", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let rider = logic
        .create_object("DOOR_HV_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    if let Some((u, fixture_partition_u)) = logic.host_object_and_partition_mut(rider) {
        u.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_u);
    }
    logic.walk_unit_via_open_contain_exit(rider, transport);
    let open_b = door_1_opening_model_bit();
    let close_b = door_1_closing_model_bit();
    let bits = logic.host_object(transport).unwrap().model_condition_bits;
    assert_ne!(
        bits & (1u128 << open_b),
        0,
        "exit must leftover-open the door"
    );
    assert_eq!(bits & (1u128 << close_b), 0);
    assert_eq!(
        logic.host_object(transport).unwrap().transit.passengers.containment_door.remaining(),
        1,
        "C++ default DoorOpenTime is 1 frame"
    );
    // GameLogic::registerObject schedules a module's first update no earlier
    // than frame 1, so OpenContain::update runs from frame 1 on.
    logic.timing.frame = 1;
    let _ = logic.update_support_states(&[transport, rider], 1.0 / 30.0);
    let bits = logic.host_object(transport).unwrap().model_condition_bits;
    assert_eq!(
        bits & (1u128 << open_b),
        0,
        "next OpenContain::update closes"
    );
    assert_ne!(bits & (1u128 << close_b), 0);
    assert_eq!(
        logic.host_object(transport).unwrap().transit.passengers.containment_door.remaining(),
        0
    );
}

#[test]
fn walk_unit_via_open_contain_exit_skips_garrison_door_bits() {
    // C++ GarrisonContain::exitObjectViaDoor never sets DoorOpenTime bits.
    use crate::game_logic::host_enum_table_residual::door_1_opening_model_bit;
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "DOOR_BUNKER".into(),
        garrison_template("DOOR_BUNKER", false, true),
    );
    logic
        .definitions.templates
        .insert("DOOR_BUNKER_P".into(), infantry_template("DOOR_BUNKER_P"));
    let bunker = logic
        .create_object("DOOR_BUNKER", Team::Neutral, Vec3::ZERO)
        .unwrap();
    let rider = logic
        .create_object("DOOR_BUNKER_P", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    logic.host_object_mut(bunker).unwrap().transit.passengers.open_contain_rally_point =
        Some(Vec3::new(100.0, 0.0, 12.0));
    logic.host_object_mut(rider).unwrap().motion.collision.ignore_collisions_until_frame = 73;
    logic.walk_unit_via_open_contain_exit(rider, bunker);
    let passenger = logic.host_object(rider).unwrap();
    assert_eq!(passenger.movement.path.coords().len(), 2);
    assert_eq!(passenger.motion.collision.ignore_collisions_until_frame, 73);
    let bits = logic.host_object(bunker).unwrap().model_condition_bits;
    assert_eq!(bits & (1u128 << door_1_opening_model_bit()), 0);
}

#[test]
fn walk_unit_via_open_contain_exit_door_open_time_zero_skips() {
    // DeliverPayloadAIUpdate authors DoorOpenTime=0 to opt out.
    use crate::game_logic::host_enum_table_residual::door_1_opening_model_bit;
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("DOOR_ZERO");
    t.add_kind_of(KindOf::Vehicle);
    t.set_health(200.0);
    t.transport.contain_module = crate::game_logic::ContainModuleMetadata {
        kind: crate::game_logic::ContainModuleKind::Transport,
        slots: Some(5),
        door_open_time: 0,
        ..Default::default()
    };
    logic.definitions.templates.insert("DOOR_ZERO".into(), t);
    let mut p = ThingTemplate::new("DOOR_ZERO_P");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("DOOR_ZERO_P".into(), p);
    let transport = logic
        .create_object("DOOR_ZERO", Team::USA, Vec3::ZERO)
        .unwrap();
    let rider = logic
        .create_object("DOOR_ZERO_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    logic.walk_unit_via_open_contain_exit(rider, transport);
    let c = logic.host_object(transport).unwrap();
    assert_eq!(c.transit.passengers.containment_door.remaining(), 0);
    assert_eq!(
        c.model_condition_bits & (1u128 << door_1_opening_model_bit()),
        0
    );
}

#[test]
fn walk_unit_via_open_contain_exit_copies_layer_and_gates_allow_to_fall() {
    // Leftover set_layer(owner) + temp setAllowToFall(false).
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("LAYER_HV");
    t.add_kind_of(KindOf::Vehicle);
    t.set_health(200.0);
    t.transport.contain_module = crate::game_logic::ContainModuleMetadata {
        kind: crate::game_logic::ContainModuleKind::Transport,
        slots: Some(5),
        door_open_time: 0,
        ..Default::default()
    };
    logic.definitions.templates.insert("LAYER_HV".into(), t);
    let mut p = ThingTemplate::new("LAYER_HV_P");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("LAYER_HV_P".into(), p);
    let transport = logic
        .create_object("LAYER_HV", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    {
        let h = logic.host_object_mut(transport).unwrap();
        h.motion.pathfind_layer = 3;
    }
    let rider = logic
        .create_object("LAYER_HV_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    if let Some((u, fixture_partition_u)) = logic.host_object_and_partition_mut(rider) {
        u.motion.physics_motion.allow_to_fall = true;
        u.motion.pathfind_layer = 1;
        u.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_u);
    }
    logic.walk_unit_via_open_contain_exit(rider, transport);
    let u = logic.host_object(rider).unwrap();
    assert_eq!(u.motion.pathfind_layer, 3, "rider must copy container layer");
    assert!(
        u.motion.physics_motion.allow_to_fall,
        "allowToFall restored after pathfind gate (hull not airborne)"
    );
    assert_eq!(u.ai_state(), AIState::Moving);
}

#[test]
fn play_container_enter_sound_drains_template_sound_enter() {
    // The live entry operation admits the receiving template SoundEnter exactly once.
    use crate::game_logic::containment_audio_test_support as audio;
    let mut logic = GameLogic::new();
    audio::admit(
        &mut logic,
        "Object ENTER_AUD\nKindOf = VEHICLE\nSoundEnter = EnterAuthored\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = TransportContain ContainTag\nSlots = 1\nEnd\nEnd\n",
    );
    let mut output = audio::manager(&["EnterAuthored"]);
    let mut t = logic.definitions.templates.remove("ENTER_AUD").unwrap();
    t.add_kind_of(KindOf::Vehicle);
    t.transport.contain_module = crate::game_logic::ContainModuleMetadata {
        kind: crate::game_logic::ContainModuleKind::Transport,
        slots: Some(1),
        ..Default::default()
    };
    logic.definitions.templates.insert("ENTER_AUD".into(), t);
    let transport = logic
        .create_object("ENTER_AUD", Team::USA, Vec3::ZERO)
        .unwrap();
    logic.play_container_enter_sound(
        transport,
        &mut crate::game_logic::ScriptPresentationEffects {
            audio: Some(&mut output),
            ..Default::default()
},
    );
    audio::assert_events(&output, &[("EnterAuthored", transport)]);
}
