use super::*;

/// C++ ActionManager.cpp:1696-1710 + Object.cpp:6111-6132.
#[test]
fn defector_rejects_structure_contained_and_unfinished() {
    let mut logic = GameLogic::new();
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let mut tank = ThingTemplate::new("TestTank");
    tank.add_kind_of(KindOf::Vehicle).set_health(200.0);
    logic.definitions.templates.insert("TestTank".into(), tank);
    let mut barracks = ThingTemplate::new("GLABarracks");
    barracks.add_kind_of(KindOf::Structure).set_health(800.0);
    logic.definitions.templates.insert("GLABarracks".into(), barracks);

    let caster = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::ZERO)
        .unwrap();
    let building = logic
        .create_object("GLABarracks", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let unfinished = logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.host_object_mut(unfinished) {
        o.set_status_under_construction(true);
        o.work.construction.percent = 0.2;
    }
    let contained = logic
        .create_object("TestTank", Team::GLA, Vec3::new(60.0, 0.0, 0.0))
        .unwrap();
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(contained) {
        o.set_contained_by_with_partition_owner(Some(building), true, fixture_partition_o);
    }
    let sold = logic
        .create_object("TestTank", Team::GLA, Vec3::new(70.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.host_object_mut(sold) {
        o.set_status_sold(true);
    }

    assert!(!logic.activate_defector(caster, building));
    assert_eq!(logic.host_object(building).unwrap().team, Team::GLA);
    assert!(!logic.activate_defector(caster, unfinished));
    assert_eq!(logic.host_object(unfinished).unwrap().team, Team::GLA);
    assert!(!logic.activate_defector(caster, contained));
    assert_eq!(logic.host_object(contained).unwrap().team, Team::GLA);
    assert!(!logic.activate_defector(caster, sold));
    assert_eq!(logic.host_object(sold).unwrap().team, Team::GLA);
}

/// C++ Object.cpp:6167-6192 — idle + VoiceDefect + kickOutOnCapture.
#[test]
fn defector_idles_and_kicks_cargo() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    logic
        .get_player_mut(0)
        .unwrap()
        .set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    humvee.add_kind_of(KindOf::Vehicle).set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);

    let caster = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::ZERO)
        .unwrap();
    let victim = logic
        .create_object("AmericaVehicleHumvee", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let cargo = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::GLA,
            Vec3::new(42.0, 0.0, 0.0),
        )
        .unwrap();
    if let Some((v, attack_events)) = logic.host_object_and_attack_events_mut(victim) {
        v.set_ai_state(
            AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        v.set_target(
            Some(caster),
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        v.set_status_attacking(true);
        v.transit.occupants.push(cargo);
    }
    if let Some((c, fixture_partition_c)) = logic.host_object_and_partition_mut(cargo) {
        c.set_contained_by_with_partition_owner(Some(victim), true, fixture_partition_c);
    }

    assert!(logic.activate_defector(caster, victim));
    let v = logic.host_object(victim).unwrap();
    assert_eq!(v.team, Team::USA);
    assert!(matches!(v.ai_state(), AIState::Idle));
    assert!(!v.status.attacking);
    assert!(v.targeting.target.is_none());
    assert!(v.is_undetected_defector());
    // C++ TransportContain::onCapture kicks via orderAllPassengersToExit —
    // an async walk-out over subsequent frames, not an instant clear.
    for _ in 0..40 {
        logic.update();
    }
    let rider = logic.host_object(cargo).unwrap();
    assert!(rider.transit.contained_by.is_none());
    assert_eq!(rider.team, Team::GLA);
}

#[test]
fn defector_uses_authored_special_power_detection_time() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    logic
        .get_player_mut(0)
        .unwrap()
        .set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    let mut caster_tpl = ThingTemplate::new("DefectorCaster");
    caster_tpl.add_kind_of(KindOf::Structure).set_health(1000.0);
    caster_tpl.powers.defector_detection_frames = Some(123);
    logic.definitions.templates.insert("DefectorCaster".into(), caster_tpl);
    let mut victim_tpl = ThingTemplate::new("GLATechnical");
    victim_tpl.add_kind_of(KindOf::Vehicle).set_health(200.0);
    logic.definitions.templates.insert("GLATechnical".into(), victim_tpl);
    let caster = logic
        .create_object("DefectorCaster", Team::USA, Vec3::ZERO)
        .unwrap();
    let victim = logic
        .create_object("GLATechnical", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    assert!(logic.activate_defector(caster, victim));
    assert_eq!(logic.special_ops.tactical_powers.defector_special.last_detection_frames, 123);
}
