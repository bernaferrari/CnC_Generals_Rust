use super::*;

#[test]
fn detector_scan_uses_player_relationship_not_team_enum() {
    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.alliance_team = 7;
    let mut china = Player::new(1, Team::China, "China ally", false);
    china.alliance_team = 7;
    let mut gla = Player::new(2, Team::GLA, "GLA enemy", false);
    gla.alliance_team = 9;
    logic.add_player(usa);
    logic.add_player(china);
    logic.add_player(gla);

    ensure_test_infantry_template(&mut logic);
    logic.definitions.templates.get_mut("TestInfantry").unwrap().stealth.stealth_update =
        Some(crate::game_logic::object::StealthUpdateData {
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        });
    let det = logic
        .create_object_for_player("TestInfantry", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("detector");
    let ally = logic
        .create_object_for_player("TestInfantry", 1, Vec3::new(10.0, 0.0, 0.0))
        .expect("allied stealth");
    let enemy = logic
        .create_object_for_player("TestInfantry", 2, Vec3::new(10.0, 0.0, 0.0))
        .expect("enemy stealth");

    if let Some(o) = logic.host_object_mut(det) {
        o.sensors.detector.enabled = true;
        o.sensors.detector.range = 50.0;
        o.sensors.detector.rate_frames = 0;
    }
    for id in [ally, enemy] {
        if let Some(o) = logic.host_object_mut(id) {
            o.apply_grant_stealth(0);
            o.status.detected = false;
        }
    }

    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    logic.timing.frame = 2;
    logic.update_stealth_and_detection().unwrap();

    assert!(
        !logic
            .host_object(ally)
            .map(|o| o.status.detected)
            .unwrap_or(true),
        "allied stealthed unit must stay hidden (ALLOW_ENEMIES|NEUTRAL)"
    );
    assert!(
        logic
            .host_object(enemy)
            .map(|o| o.status.detected)
            .unwrap_or(false),
        "enemy stealthed unit must be marked detected"
    );
}

#[test]
fn detector_scan_requires_same_map_status_for_direct_targets() {
    let mut logic = GameLogic::new();
    logic.override_world_size(512.0, 512.0);
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_infantry_template(&mut logic);
    logic
        .definitions.templates
        .get_mut("TestInfantry")
        .unwrap()
        .stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        ..Default::default()
    });

    let detector = logic
        .create_object_for_player("TestInfantry", 0, Vec3::ZERO)
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.sensors.detector.enabled = true;
        o.sensors.detector.range = 400.0;
        o.sensors.detector.rate_frames = 0;
    }

    let on_map = logic
        .create_object_for_player("TestInfantry", 2, Vec3::new(10.0, 0.0, 0.0))
        .expect("on-map stealth");
    let boundary = logic
        .create_object_for_player("TestInfantry", 2, Vec3::new(256.0, 0.0, 0.0))
        .expect("strict-boundary stealth");
    let off_map = logic
        .create_object_for_player("TestInfantry", 2, Vec3::new(300.0, 0.0, 0.0))
        .expect("off-map stealth");
    for id in [on_map, boundary, off_map] {
        logic.host_object_mut(id).unwrap().apply_grant_stealth(0);
    }
    assert!(!logic.host_object(on_map).unwrap().status.off_map);
    assert!(logic.host_object(boundary).unwrap().status.off_map);
    assert!(logic.host_object(off_map).unwrap().status.off_map);

    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    logic.timing.frame = 2;
    logic.update_stealth_and_detection().unwrap();

    assert!(
        logic.host_object(on_map).unwrap().status.detected,
        "same-map stealth inside range must be detected"
    );
    assert!(
        !logic.host_object(boundary).unwrap().status.detected,
        "strict-boundary stealth is off-map and must not match an on-map detector"
    );
    assert!(
        !logic.host_object(off_map).unwrap().status.detected,
        "off-map stealth must not match an on-map detector"
    );
}

#[test]
fn detector_scan_same_map_status_is_equality_not_on_map_only() {
    let mut logic = GameLogic::new();
    logic.override_world_size(512.0, 512.0);
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_infantry_template(&mut logic);
    logic
        .definitions.templates
        .get_mut("TestInfantry")
        .unwrap()
        .stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        ..Default::default()
    });

    let detector = logic
        .create_object_for_player("TestInfantry", 0, Vec3::new(300.0, 0.0, 0.0))
        .expect("off-map detector");
    if let Some(o) = logic.host_object_mut(detector) {
        assert!(o.status.off_map, "fixture detector must start off-map");
        o.sensors.detector.enabled = true;
        o.sensors.detector.range = 50.0;
        o.sensors.detector.rate_frames = 0;
    }

    let off_map = logic
        .create_object_for_player("TestInfantry", 2, Vec3::new(310.0, 0.0, 0.0))
        .expect("off-map stealth");
    let on_map = logic
        .create_object_for_player("TestInfantry", 2, Vec3::new(251.0, 0.0, 0.0))
        .expect("on-map stealth");
    for id in [off_map, on_map] {
        logic.host_object_mut(id).unwrap().apply_grant_stealth(0);
    }
    assert!(logic.host_object(off_map).unwrap().status.off_map);
    assert!(!logic.host_object(on_map).unwrap().status.off_map);

    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    logic.timing.frame = 2;
    logic.update_stealth_and_detection().unwrap();

    assert!(
        logic.host_object(off_map).unwrap().status.detected,
        "SameMapStatus admits two off-map objects; it is not PartitionFilterOnMap"
    );
    assert!(
        !logic.host_object(on_map).unwrap().status.detected,
        "an off-map detector must reject an on-map target"
    );
}

#[test]
fn detector_scan_applies_same_map_status_to_garrison_container_not_rider() {
    let mut logic = GameLogic::new();
    logic.override_world_size(512.0, 512.0);
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_garrison_template(&mut logic);
    ensure_test_infantry_template(&mut logic);

    let mut rider_tpl = ThingTemplate::new("GLAInfantryRebelStealthModule");
    rider_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::StealthGarrison)
        .set_health(100.0);
    rider_tpl.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("GLAInfantryRebelStealthModule".into(), rider_tpl);

    let detector = logic
        .create_object_for_player("TestInfantry", 2, Vec3::ZERO)
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.sensors.detector.enabled = true;
        o.sensors.detector.range = 400.0;
        o.sensors.detector.rate_frames = 15;
    }

    let make_garrison = |logic: &mut GameLogic, x: f32| {
        let bunker = logic
            .create_object("TestBunker", Team::Neutral, Vec3::new(x, 0.0, 0.0))
            .expect("garrison container");
        let rider = logic
            .create_object_for_player("GLAInfantryRebelStealthModule", 0, Vec3::ZERO)
            .expect("stealth-module rider");
        assert!(logic.host_object_mut(bunker).unwrap().add_occupant(rider));
        // An occupant can retain a stale in-world OFF_MAP bit while enclosed;
        // C++ nevertheless applies SameMapStatus only to the container candidate.
        logic.host_object_mut(rider).unwrap().status.off_map = false;
        (bunker, rider)
    };
    let (on_bunker, on_rider) = make_garrison(&mut logic, 10.0);
    let (off_bunker, off_rider) = make_garrison(&mut logic, 300.0);
    assert!(!logic.host_object(on_bunker).unwrap().status.off_map);
    assert!(logic.host_object(off_bunker).unwrap().status.off_map);

    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();

    assert!(
        logic.host_object(on_rider).unwrap().sensors.stealth_update.detection_expires_frame > logic.timing.frame,
        "same-map container must admit its stealth-module riders"
    );
    assert_eq!(
        logic
            .host_object(off_rider)
            .unwrap()
            .sensors.stealth_update.detection_expires_frame,
        0,
        "off-map container must be rejected before C++ inspects its riders"
    );
}

#[test]
fn overlapping_detectors_each_refresh_detection() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_infantry_template(&mut logic);
    ensure_test_tank_template(&mut logic);
    logic.definitions.templates.get_mut("TestTank").unwrap().stealth.stealth_update =
        Some(crate::game_logic::object::StealthUpdateData {
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        });
    let target = logic.create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0)).unwrap();
    logic.host_object_mut(target).unwrap().apply_grant_stealth(0);
    for rate in [5, 20] {
        let detector = logic.create_object("TestInfantry", Team::USA, Vec3::ZERO).unwrap();
        let detector = logic.host_object_mut(detector).unwrap();
        detector.sensors.detector.enabled = true;
        detector.sensors.detector.range = 80.0;
        detector.sensors.detector.rate_frames = rate;
        detector.sensors.detector.next_scan_frame = 0;
    }

    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert_eq!(logic.host_object(target).unwrap().sensors.stealth_update.detection_expires_frame, 22);
    logic.timing.frame = 2;
    logic.update_stealth_and_detection().unwrap();
    assert!(logic.host_object(target).unwrap().status.detected);
}

#[test]
fn detected_hero_wakes_idle_enemies() {
    let mut logic = GameLogic::new();
    // TAiData zero-initializes guard range factors until content loads; retail
    // AIData authors the outer/inner factors this acquisition scan requires.
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_inner_modifier_ai: 1.1,
        guard_outer_modifier_ai: 1.333,
        aggressive_range_modifier: 1.5,
        ..Default::default()
    });
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.alliance_team = 0;
    logic.add_player(usa);
    let mut gla = Player::new(2, Team::GLA, "GLA", false);
    gla.alliance_team = 1;
    logic.add_player(gla);
    ensure_test_tank_template(&mut logic);
    ensure_test_infantry_template(&mut logic);
    // C++ mood acquisition requires an authored AIUpdateInterface whose
    // AutoAcquireEnemiesWhenIdle bits permit idle acquisition; the bare shared
    // tank fixture authors neither by default.
    let test_tank = logic.definitions.templates.get_mut("TestTank").unwrap();
    test_tank.set_authored_ai_update_interface(Some(true));
    test_tank.ai.auto_acquire_enemies_when_idle =
        game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;

    let mut burton_tpl = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    burton_tpl.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        order_idle_enemies_to_attack_me_upon_reveal: true,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("AmericaInfantryColonelBurton".into(), burton_tpl);

    let burton = logic
        .create_object("AmericaInfantryColonelBurton", Team::USA, Vec3::ZERO)
        .expect("burton");
    {
        let b = logic.host_object_mut(burton).unwrap();
        b.apply_grant_stealth(0);
        b.set_status_detected(false);
        b.sensors.stealth_update.allowed_frame = 0;
    }

    let detector = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(8.0, 0.0, 0.0))
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.sensors.detector.enabled = true;
        o.sensors.detector.range = 80.0;
        o.sensors.detector.rate_frames = 0;
    }

    let tank = logic
        .create_object("TestTank", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .expect("idle tank");
    {
        let t = logic.host_object_mut(tank).unwrap();
        t.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        t.targeting.target = None;
        t.sensors.vision.vision_range = 150.0;
        crate::fixture_content::arm_with_stats(
            t,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 200.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        t.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(!logic.host_object(burton).unwrap().status.detected);
    // The first continuous scan only starts the detection timer; the owning
    // StealthUpdate reconciles OBJECT_STATUS_DETECTED on the next frame. Keep
    // the detector enabled so that frame's repeated scan performs the C++ wake
    // after the target has become acquireable.
    logic.timing.frame = 2;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(burton).unwrap().status.detected,
        "detector must mark Burton DETECTED"
    );
    assert!(
        logic.host_object(tank).unwrap().orders.next_mood_check_time == logic.timing.frame
            && logic.host_object(tank).unwrap().orders.randomly_offset_mood_check,
        "detection must wake the idle tank's mood check rather than force-targeting"
    );
    // Canonical post-command update runs stealth/detection before idle mood
    // acquisition. This focused stealth entry point only performs the first
    // half, so advance that same frame's woken mood check explicitly.
    logic.tick_mood_auto_acquire_for_test(&[tank]);
    let tank = logic.host_object(tank).unwrap();
    assert_eq!(
        tank.targeting.target,
        Some(burton),
        "woken idle tank must mood-acquire the detected hero"
    );
    assert_eq!(tank.ai_state(), AIState::Attacking);
}

#[test]
fn detected_stealth_garrison_unhides_building() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_garrison_template(&mut logic);
    ensure_test_infantry_template(&mut logic);

    let mut burton_tpl = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::StealthGarrison)
        .set_health(200.0);
    burton_tpl.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        order_idle_enemies_to_attack_me_upon_reveal: true,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("AmericaInfantryColonelBurton".into(), burton_tpl);

    let bunker = logic
        .create_object("TestBunker", Team::Neutral, Vec3::ZERO)
        .expect("bunker");
    let burton = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(2.0, 0.0, 0.0),
        )
        .expect("burton");
    {
        let (b, fixture_partition_b) = logic.host_object_and_partition_mut(burton).unwrap();
        b.apply_grant_stealth(0);
        b.set_status_detected(false);
        b.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_b);
    }
    assert!(logic.host_object_mut(bunker).unwrap().add_occupant(burton));
    if let Some(bd) = logic
        .host_object_mut(bunker)
        .and_then(|b| b.work.building_data.as_mut())
    {
        bd.hide_garrisoned_state = true;
    }
    assert!(
        logic
            .host_object(bunker)
            .unwrap()
            .work.building_data
            .as_ref()
            .is_some_and(|bd| bd.hide_garrisoned_state),
        "stealthed garrison starts hidden"
    );

    let detector = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.sensors.detector.enabled = true;
        o.sensors.detector.range = 80.0;
        o.sensors.detector.rate_frames = 0;
    }

    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(!logic.host_object(burton).unwrap().status.detected);
    logic.host_object_mut(detector).unwrap().sensors.detector.enabled = false;
    logic.timing.frame = 2;
    logic.update_stealth_and_detection().unwrap();
    assert!(logic.host_object(burton).unwrap().status.detected);
    assert!(
        !logic
            .host_object(bunker)
            .unwrap()
            .work.building_data
            .as_ref()
            .is_some_and(|bd| bd.hide_garrisoned_state),
        "detected occupant must unhide garrison"
    );
}

#[test]
fn camo_netting_destalths_without_black_market() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));
    let mut tunnel = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    tunnel.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tunnel
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0);
    tunnel.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 0,
        forbidden_conditions: crate::game_logic::object::StealthForbiddenConditions::NO_BLACK_MARKET
            .union(crate::game_logic::object::StealthForbiddenConditions::TAKING_DAMAGE),
        innate_stealth: false,
        ..Default::default()
    });
    logic.definitions.templates.insert("GLATunnelNetwork".into(), tunnel);

    let tunnel_id = logic
        .create_object("GLATunnelNetwork", Team::GLA, Vec3::ZERO)
        .expect("tunnel");
    {
        let t = logic.host_object_mut(tunnel_id).unwrap();
        t.sensors.concealment.innate_stealth = true;
        t.set_status_stealthed(true);
        t.set_status_attacking(false);
        t.sensors.stealth_update.allowed_frame = 0;
    }
    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        !logic.host_object(tunnel_id).unwrap().status.stealthed,
        "CamoNetting must destalth without a live Black Market"
    );

    let market = spawn_live_black_market(&mut logic, Team::GLA, Vec3::new(-80.0, 0.0, 0.0));
    {
        let t = logic.host_object_mut(tunnel_id).unwrap();
        t.sensors.stealth_update.allowed_frame = 0;
        t.sensors.stealth_update.next_black_market_check_frame = 0;
    }

    logic.timing.frame = 2;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(tunnel_id).unwrap().status.stealthed,
        "CamoNetting recloaks when a live Black Market exists"
    );

    if let Some(m) = logic.host_object_mut(market) {
        m.set_status_sold(true);
    }
    // C++ re-checks NO_BLACK_MARKET only once m_nextBlackMarketCheckFrame
    // has passed (StealthUpdate.cpp:280-292); make the check due.
    logic
        .host_object_mut(tunnel_id)
        .unwrap()
        .sensors.stealth_update.next_black_market_check_frame = 0;
    logic.timing.frame = 3;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        !logic.host_object(tunnel_id).unwrap().status.stealthed,
        "selling the Black Market must destalth CamoNetting"
    );
}

#[test]
fn cloak_and_detect_play_stealth_on_off() {
    use crate::game_logic::host_colonel_burton::BURTON_STEALTH_DELAY_FRAMES;
    use crate::game_logic::object::{SOUND_STEALTH_OFF, SOUND_STEALTH_ON};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_infantry_template(&mut logic);

    let mut burton_tpl = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    burton_tpl.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: BURTON_STEALTH_DELAY_FRAMES,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("AmericaInfantryColonelBurton".into(), burton_tpl);

    let burton = logic
        .create_object("AmericaInfantryColonelBurton", Team::USA, Vec3::ZERO)
        .expect("burton");
    logic.queued_audio_events.clear();
    logic.timing.frame = BURTON_STEALTH_DELAY_FRAMES;
    logic.update_stealth_and_detection().unwrap();
    assert!(logic.host_object(burton).unwrap().status.stealthed);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == SOUND_STEALTH_ON && e.object_id == Some(burton)),
        "cloak must play StealthOn"
    );

    let detector = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(6.0, 0.0, 0.0))
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.sensors.detector.enabled = true;
        o.sensors.detector.range = 80.0;
        o.sensors.detector.rate_frames = 0;
    }
    logic.queued_audio_events.clear();
    logic.timing.frame = BURTON_STEALTH_DELAY_FRAMES.saturating_add(1);
    logic.update_stealth_and_detection().unwrap();
    assert!(!logic.host_object(burton).unwrap().status.detected);
    logic.host_object_mut(detector).unwrap().sensors.detector.enabled = false;
    logic.timing.frame = BURTON_STEALTH_DELAY_FRAMES.saturating_add(2);
    logic.update_stealth_and_detection().unwrap();
    assert!(logic.host_object(burton).unwrap().status.detected);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == SOUND_STEALTH_OFF && e.object_id == Some(burton)),
        "first DETECTED must play StealthOff"
    );
}

#[test]
fn sold_detector_stops_scanning() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_infantry_template(&mut logic);
    ensure_test_tank_template(&mut logic);

    let detector = logic
        .create_object("TestInfantry", Team::USA, Vec3::ZERO)
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.sensors.detector.enabled = true;
        o.sensors.detector.range = 80.0;
        o.sensors.detector.rate_frames = 0;
        o.set_status_sold(true);
    }

    let stealth = logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("stealthed");
    {
        let frame = logic.timing.frame;
        let s = logic.host_object_mut(stealth).unwrap();
        s.apply_grant_stealth(frame);
    }

    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        !logic.host_object(stealth).unwrap().status.detected,
        "sold detector must not destalth nearby units"
    );
}

#[test]
fn stealth_attack_move_does_not_destalth() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut burton_tpl = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    burton_tpl.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        forbidden_conditions: crate::game_logic::object::StealthForbiddenConditions::FIRING_WEAPON,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("AmericaInfantryColonelBurton".into(), burton_tpl);

    let burton = logic
        .create_object("AmericaInfantryColonelBurton", Team::USA, Vec3::ZERO)
        .expect("burton");
    {
        let b = logic.host_object_mut(burton).unwrap();
        b.apply_grant_stealth(0);
        b.set_status_stealthed(true);
        b.sensors.stealth_update.allowed_frame = 0;
        b.set_ai_state(
            AIState::AttackMoving,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        b.set_status_attacking(true);
        b.set_status_firing_weapon(false);
    }
    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(burton).unwrap().status.stealthed,
        "approach / attack-move must not destalth; C++ gates on IS_FIRING_WEAPON"
    );

    {
        let b = logic.host_object_mut(burton).unwrap();
        b.set_status_firing_weapon(true);
        b.armament.firing.last_fire_slot = 0;
        b.armament.firing.last_fire_frame = 1;
    }
    logic.update_stealth_and_detection().unwrap();
    assert!(
        !logic.host_object(burton).unwrap().status.stealthed,
        "FIRING_PRIMARY must destalth Burton"
    );
}

#[test]
fn stealth_detector_uses_horizontal_range() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_infantry_template(&mut logic);
    ensure_test_tank_template(&mut logic);
    logic.definitions.templates.get_mut("TestTank").unwrap().stealth.stealth_update =
        Some(crate::game_logic::object::StealthUpdateData {
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        });

    let detector = logic
        .create_object("TestInfantry", Team::USA, Vec3::ZERO)
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.sensors.detector.enabled = true;
        o.sensors.detector.range = 80.0;
        o.sensors.detector.rate_frames = 0;
    }

    let stealth = logic
        .create_object("TestTank", Team::GLA, Vec3::new(30.0, 400.0, 40.0))
        .expect("airborne stealth");
    {
        let frame = logic.timing.frame;
        let s = logic.host_object_mut(stealth).unwrap();
        s.apply_grant_stealth(frame);
    }

    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(!logic.host_object(stealth).unwrap().status.detected);
    logic.host_object_mut(detector).unwrap().sensors.detector.enabled = false;
    logic.timing.frame = 2;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(stealth).unwrap().status.detected,
        "FROM_CENTER_2D must detect at XZ=50 even when 3D distance includes altitude"
    );
}

#[test]
fn riders_attacking_forbidden_requires_exact_attacking_status_not_ai_attack_state() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    ensure_test_transport_template(&mut logic);
    ensure_test_infantry_template(&mut logic);
    if let Some(tpl) = logic.definitions.templates.get_mut("TestTransport") {
        tpl.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
            stealth_delay_frames: 0,
            forbidden_conditions:
                crate::game_logic::object::StealthForbiddenConditions::RIDERS_ATTACKING,
            ..Default::default()
        });
    }

    let transport = logic
        .create_object("TestTransport", Team::USA, Vec3::ZERO)
        .expect("transport");
    let rider = logic
        .create_object("TestInfantry", Team::USA, Vec3::ZERO)
        .expect("rider");
    assert!(logic.host_object_mut(transport).unwrap().add_occupant(rider));
    {
        let frame = logic.timing.frame;
        let r = logic.host_object_mut(rider).unwrap();
        r.set_ai_state(
            AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        // C++ OpenContain.cpp:1528-1546 reads only OBJECT_STATUS_IS_ATTACKING.
        // Leave the AI machine in Attacking while the exact status bit is clear.
        r.set_status_attacking(false);
    }
    {
        let t = logic.host_object_mut(transport).unwrap();
        t.transit.passengers.passengers_allowed_to_fire = true;
        t.sensors.concealment.innate_stealth = true;
        t.sensors.stealth_update.allowed_frame = 0;
        t.set_status_stealthed(false);
    }

    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(transport).unwrap().status.stealthed,
        "AIState::Attacking alone must not trip RIDERS_ATTACKING"
    );

    logic
        .host_object_mut(rider)
        .unwrap()
        .set_status_firing_weapon(true);
    logic.timing.frame = 2;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(transport).unwrap().status.stealthed,
        "IS_FIRING_WEAPON without IS_ATTACKING must not trip RIDERS_ATTACKING"
    );

    logic.host_object_mut(rider).unwrap().set_status_attacking(true);
    logic.timing.frame = 3;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        !logic.host_object(transport).unwrap().status.stealthed,
        "the exact IS_ATTACKING status bit must trip RIDERS_ATTACKING"
    );
}

fn authored_detector_feedback_world() -> GameLogic {
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "USA", true));
    world.add_player(Player::new(2, Team::GLA, "GLA", false));
    world
        .admit_object_ini_sources([(
            "detector-feedback.ini".into(),
            "
Object DetectorFixture
  KindOf = INFANTRY
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = StealthDetectorUpdate DetectorTag
    DetectionRange = 80
    PingSound = FixtureQuiet
    LoudPingSound = FixtureLoud
  End
End
Object TestInfantry
  KindOf = INFANTRY
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
End
Object AmericaInfantryColonelBurton
  KindOf = INFANTRY SELECTABLE
  Body = ActiveBody BodyTag
    MaxHealth = 200
    InitialHealth = 200
  End
  Behavior = StealthUpdate StealthTag
    InnateStealth = No
    GrantedBySpecialPower = Yes
  End
End"
            .into(),
        )])
        .unwrap();
    world
}

#[test]
fn detector_direct_scan_requires_target_stealth_update_module() {
    let mut logic = authored_detector_feedback_world();
    let bare_stealth = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    logic
        .host_object_mut(bare_stealth)
        .unwrap()
        .set_status_stealthed(true);
    assert!(
        logic
            .host_object(bare_stealth)
            .unwrap()
            .stealth_update_data()
            .is_none()
    );

    logic
        .create_object("DetectorFixture", Team::USA, Vec3::ZERO)
        .unwrap();
    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    let target = logic.host_object(bare_stealth).unwrap();
    assert_eq!(target.sensors.stealth_update.detection_expires_frame, 0);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|event| event.event_type == "FixtureQuiet")
    );
    assert!(
        !logic
            .queued_audio_events
            .iter()
            .any(|event| event.event_type == "FixtureLoud")
    );
}

#[test]
fn detector_scans_stealth_module_riders_even_when_currently_unstealthed() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_garrison_template(&mut logic);
    ensure_test_infantry_template(&mut logic);

    let mut rider_tpl = ThingTemplate::new("GLAInfantryRebelStealthModule");
    rider_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::StealthGarrison)
        .set_health(100.0);
    rider_tpl.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("GLAInfantryRebelStealthModule".into(), rider_tpl);

    let bunker = logic
        .create_object("TestBunker", Team::Neutral, Vec3::ZERO)
        .expect("bunker");
    let rider = logic
        .create_object("GLAInfantryRebelStealthModule", Team::USA, Vec3::ZERO)
        .expect("stealth-module rider");
    assert!(logic.host_object_mut(bunker).unwrap().add_occupant(rider));
    assert!(
        !logic.host_object(rider).unwrap().status.stealthed,
        "fixture rider owns StealthUpdate but is not currently STEALTHED"
    );

    let detector = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.sensors.detector.enabled = true;
        o.sensors.detector.range = 80.0;
        o.sensors.detector.rate_frames = 15;
    }

    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(rider).unwrap().sensors.stealth_update.detection_expires_frame > logic.timing.frame,
        "C++ scans contained riders by StealthUpdate ownership, not current STEALTHED state"
    );
}

#[test]
fn detector_scan_queues_ir_ping_and_heat_vision() {
    let mut logic = authored_detector_feedback_world();
    let burton = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::GLA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .unwrap();
    logic
        .host_object_mut(burton)
        .unwrap()
        .apply_grant_stealth(0);
    logic
        .create_object("DetectorFixture", Team::USA, Vec3::ZERO)
        .unwrap();

    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    let target = logic.host_object(burton).unwrap();
    assert!(target.sensors.stealth_update.detection_expires_frame > logic.timing.frame);
    assert_eq!(target.pending_second_material_pass(), Some(1.0));
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|event| event.event_type == "FixtureLoud")
    );
}
