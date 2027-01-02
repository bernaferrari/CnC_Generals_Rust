use super::*;

#[test]
fn dozer_mine_clear_disarms_enemy_mine_safely() {
    use crate::game_logic::host_mines::{
        DOZER_MINE_CLEAR_PRE_ATTACK_FRAMES, DOZER_MINE_CLEAR_RANGE,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_dozer_template(&mut game_logic);

    let mine_id = game_logic
        .place_land_mine(Team::GLA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("enemy mine");
    assert_eq!(game_logic.mine_places(), 1);

    let dozer_id = game_logic
        .create_object(
            "TestDozer",
            Team::USA,
            Vec3::new(DOZER_MINE_CLEAR_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("dozer");
    if let Some(d) = game_logic.host_object_mut(dozer_id) {
        d.set_weapon_condition_at_frame(8, true, 0);
    }
    let health_before = game_logic.host_object(dozer_id).unwrap().active_body_ledger.health.current;
    assert!(
        game_logic
            .host_object(dozer_id)
            .unwrap()
            .is_kind_of(KindOf::Worker),
        "TestDozer must be Worker residual for mine clear"
    );

    game_logic.timing.frame = 1;
    game_logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        game_logic.mine_clears(),
        0,
        "PreAttackDelay must hold the first frame"
    );

    game_logic.timing.frame = 1 + DOZER_MINE_CLEAR_PRE_ATTACK_FRAMES;
    game_logic.update_mines_and_demo_traps().unwrap();

    assert_eq!(
        game_logic.mine_clears(),
        1,
        "dozer must clear enemy mine after PreAttackDelay"
    );
    assert_eq!(
        game_logic.mine_proximity_detonations(),
        0,
        "clear must not detonate"
    );
    assert!(
        game_logic.mine_places() > 0
        && game_logic.mine_clears() > 0,
        "place+clear honesty path"
    );

    if let Some(mine) = game_logic.host_object(mine_id) {
        assert!(
            mine.effects.mine_data
                .as_ref()
                .map(|d| d.detonated || !d.is_active())
                .unwrap_or(true)
                || mine.status.destroyed,
            "cleared mine must be inactive"
        );
    }

    let dozer = game_logic.host_object(dozer_id).expect("dozer after clear");
    assert!(dozer.is_alive(), "dozer must survive clear");
    assert!(
        !dozer.status.destroyed,
        "dozer must not be marked destroyed"
    );
    assert_eq!(
        dozer.active_body_ledger.health.current, health_before,
        "dozer must take no damage from safe clear"
    );
}

#[test]
fn dozer_mine_clear_approaches_then_clears() {
    use crate::game_logic::host_mines::{
        DOZER_MINE_CLEAR_PRE_ATTACK_FRAMES, DOZER_MINE_CLEAR_RANGE, DOZER_MINE_CLEAR_SCAN_RANGE,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_dozer_template(&mut game_logic);

    let mine_id = game_logic
        .place_land_mine(Team::GLA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("mine");

    let approach_dist = (DOZER_MINE_CLEAR_RANGE + DOZER_MINE_CLEAR_SCAN_RANGE) * 0.5;
    assert!(approach_dist > DOZER_MINE_CLEAR_RANGE);
    assert!(approach_dist < DOZER_MINE_CLEAR_SCAN_RANGE);

    let dozer_id = game_logic
        .create_object("TestDozer", Team::USA, Vec3::new(approach_dist, 0.0, 0.0))
        .expect("dozer");
    if let Some(d) = game_logic.host_object_mut(dozer_id) {
        d.set_weapon_condition_at_frame(8, true, 0);
    }

    game_logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        game_logic.mine_clears(),
        0,
        "not in clear range yet"
    );
    {
        let dozer = game_logic.host_object(dozer_id).unwrap();
        assert!(
            dozer.movement.target_position.is_some(),
            "must have move target toward mine"
        );
        {
            assert_eq!(dozer.ai_state(), AIState::Moving, "must approach mine");
        }
    }

    {
        let ai_entry_frame = game_logic.timing.frame;
        let (dozer, fixture_partition_dozer) =
            game_logic.host_object_and_partition_mut(dozer_id).unwrap();
        dozer.set_position_with_partition_owner(
            Vec3::new(DOZER_MINE_CLEAR_RANGE * 0.25, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_dozer,
        );
        dozer.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic.timing.frame = 10;
    game_logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        game_logic.mine_clears(),
        0,
        "PreAttackDelay must hold after entering range"
    );

    game_logic.timing.frame = 10 + DOZER_MINE_CLEAR_PRE_ATTACK_FRAMES;
    game_logic.update_mines_and_demo_traps().unwrap();

    assert_eq!(game_logic.mine_clears(), 1);
    assert_eq!(game_logic.mine_proximity_detonations(), 0);
    assert!(game_logic.host_object(dozer_id).unwrap().is_alive());
    if let Some(mine) = game_logic.host_object(mine_id) {
        assert!(mine.effects.mine_data.as_ref().map(|d| d.detonated).unwrap_or(true));
    }
}

#[test]
fn dozer_mine_clear_skips_ally_mine() {
    use crate::game_logic::host_mines::DOZER_MINE_CLEAR_RANGE;

    let mut game_logic = GameLogic::new();
    ensure_test_dozer_template(&mut game_logic);

    let mine_id = game_logic
        .place_land_mine(Team::USA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("ally mine");
    let _dozer_id = game_logic
        .create_object(
            "TestDozer",
            Team::USA,
            Vec3::new(DOZER_MINE_CLEAR_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("dozer");

    game_logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(game_logic.mine_clears(), 0);
    assert_eq!(game_logic.mine_proximity_detonations(), 0);
    let mine = game_logic.host_object(mine_id).unwrap();
    assert!(
        mine.effects.mine_data
            .as_ref()
            .map(|d| d.is_active())
            .unwrap_or(false),
        "ally mine must remain active"
    );
}

#[test]
fn dozer_mine_clear_infantry_still_triggers() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mine_id = game_logic
        .place_land_mine(Team::GLA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("mine");
    let trigger = game_logic
        .host_object(mine_id)
        .unwrap()
        .effects.mine_data
        .as_ref()
        .unwrap()
        .trigger_range;
    let _enemy = game_logic
        .create_object(
            "TestInfantry",
            Team::USA,
            Vec3::new(trigger * 0.25, 0.0, 0.0),
        )
        .expect("infantry");

    game_logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(game_logic.mine_clears(), 0);
    assert_eq!(game_logic.mine_proximity_detonations(), 1);
}

#[test]
fn land_mine_trips_on_vehicle_geometry_contact() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mine_id = game_logic
        .place_land_mine(Team::USA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("mine");
    let trigger = game_logic
        .host_object(mine_id)
        .unwrap()
        .effects.mine_data
        .as_ref()
        .unwrap()
        .trigger_range;
    assert!((trigger - 30.0).abs() < 0.01);

    // Center 20 wu away: retail 30wu pad + victim 8 overlaps.
    let enemy_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .expect("vehicle");
    {
        let e = game_logic.host_object_mut(enemy_id).unwrap();
        e.display.selection_radius = 8.0;
        e.template_mut().geometry.geometry_info.authored = true;
        e.template_mut().geometry.geometry_info.major_radius = 8.0;
        e.template_mut().geometry.geometry_info.minor_radius = 8.0;
        e.template_mut().add_kind_of(KindOf::Vehicle);
    }

    game_logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        game_logic.mine_proximity_detonations(),
        1,
        "geometry contact must trip the pad"
    );
}

#[test]
fn land_mine_does_not_trip_when_geometry_misses() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let _mine_id = game_logic
        .place_land_mine(Team::USA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("mine");
    let enemy_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("vehicle");
    {
        let e = game_logic.host_object_mut(enemy_id).unwrap();
        e.display.selection_radius = 8.0;
        e.template_mut().geometry.geometry_info.authored = true;
        e.template_mut().geometry.geometry_info.major_radius = 8.0;
        e.template_mut().geometry.geometry_info.minor_radius = 8.0;
        e.template_mut().add_kind_of(KindOf::Vehicle);
    }

    game_logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        game_logic.mine_proximity_detonations(),
        0,
        "non-overlapping geometry must not trip"
    );
}

#[test]
fn dozer_mine_clear_defuses_demo_trap_without_detonation() {
    use crate::game_logic::host_mines::DOZER_MINE_CLEAR_PRE_ATTACK_FRAMES;

    let mut game_logic = GameLogic::new();
    ensure_test_dozer_template(&mut game_logic);

    let trap_id = game_logic
        .place_demo_trap(Team::GLA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("trap");
    // Outside TriggerDetonationRange 40, inside dozer scan 100.
    let dozer_id = game_logic
        .create_object("TestDozer", Team::USA, Vec3::new(50.0, 0.0, 0.0))
        .expect("dozer");
    if let Some(d) = game_logic.host_object_mut(dozer_id) {
        d.set_weapon_condition_at_frame(8, true, 0);
    }

    assert!(
        game_logic
            .host_object(trap_id)
            .unwrap()
            .is_disarmable_mine(),
        "demo trap is a DISARM target"
    );
    assert!(
        game_logic.clear_mine_internal(trap_id, dozer_id).unwrap(),
        "DISARM must defuse demo traps"
    );
    assert_eq!(game_logic.mine_clears(), 1);
    assert_eq!(
        game_logic.mine_proximity_detonations(),
        0,
        "defuse must not splash"
    );

    game_logic.timing.frame = 1;
    game_logic.update_mines_and_demo_traps().unwrap();
    game_logic.timing.frame = 1 + DOZER_MINE_CLEAR_PRE_ATTACK_FRAMES;
    game_logic.update_mines_and_demo_traps().unwrap();

    let gone_or_dead = game_logic
        .host_object(trap_id)
        .is_none_or(|t| t.status.destroyed || !t.is_alive());
    assert!(gone_or_dead, "defused demo trap must be destroyed");
}

#[test]
fn china_regen_pad_survives_disarm_and_refills() {
    use crate::game_logic::host_mines::{
        MINE_AUTO_HEAL_AMOUNT, MINE_AUTO_HEAL_START_DELAY_FRAMES, MINE_MIN_HEALTH,
        STANDARD_MINE_NUM_VIRTUAL,
    };
    let mut logic = GameLogic::new();
    let mine_id = logic
        .place_land_mine_named(
            "ChinaStandardMine",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
            None,
        )
        .expect("pad");
    {
        let m = logic.host_object(mine_id).unwrap();
        assert!(m.effects.mine_data.as_ref().unwrap().regenerates);
        assert_eq!(
            m.effects.mine_data.as_ref().unwrap().virtual_mines_remaining,
            STANDARD_MINE_NUM_VIRTUAL
        );
    }
    assert!(logic.clear_mine_internal(mine_id, ObjectId(999)).unwrap());
    let pad = logic.host_object(mine_id).expect("regen pad kept");
    assert!(pad.is_alive(), "China pad must survive disarm");
    assert!(!pad.status.destroyed);
    assert!((pad.active_body_ledger.health.current - MINE_MIN_HEALTH).abs() < 1e-3);
    assert_eq!(pad.effects.mine_data.as_ref().unwrap().virtual_mines_remaining, 0);

    logic.timing.frame = 0;
    logic.update_mines_and_demo_traps().unwrap();
    logic.timing.frame = MINE_AUTO_HEAL_START_DELAY_FRAMES;
    logic.update_mines_and_demo_traps().unwrap();
    let after = logic.host_object(mine_id).unwrap();
    assert!(
        after.active_body_ledger.health.current + 1e-3 >= MINE_MIN_HEALTH + MINE_AUTO_HEAL_AMOUNT,
        "AutoHeal must refill the pad (hp={})",
        after.active_body_ledger.health.current
    );
}

#[test]
fn weapon_fire_trips_virtual_mines_on_health_band() {
    let mut logic = GameLogic::new();
    let mine_id = logic
        .place_land_mine_named(
            "ChinaStandardMine",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
            None,
        )
        .expect("pad");
    {
        let (m, health_events) = logic.host_object_and_health_events_mut(mine_id).unwrap();
        m.active_body_ledger.health.current = 50.0;
        m.active_body_ledger.health.maximum = 100.0;
        if let Some(md) = m.effects.mine_data.as_mut() {
            md.last_synced_health = Some(100.0);
        }
    }
    logic.update_mines_and_demo_traps().unwrap();
    assert!(
        logic.mine_proximity_detonations() >= 1,
        "health-band drop must detonateOnce"
    );
    let left = logic
        .host_object(mine_id)
        .and_then(|o| o.effects.mine_data.as_ref().map(|m| m.virtual_mines_remaining))
        .unwrap_or(0);
    assert!(left < 8, "virtual count must drop, left={left}");
}

#[test]
fn lethal_weapon_hit_chain_detonates_virtual_mines() {
    use crate::game_logic::host_mines::{MINE_MIN_HEALTH, STANDARD_MINE_NUM_VIRTUAL};
    let mut logic = GameLogic::new();
    let mine_id = logic
        .place_land_mine_named(
            "ChinaStandardMine",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
            None,
        )
        .expect("pad");
    {
        let (m, health_events) = logic.host_object_and_health_events_mut(mine_id).unwrap();
        m.active_body_ledger.health.current = 100.0;
        m.active_body_ledger.health.maximum = 100.0;
        if let Some(md) = m.effects.mine_data.as_mut() {
            md.last_synced_health = Some(100.0);
        }
        let killed = m.take_damage_from(100.0, None, 0, health_events);
        assert!(!killed, "lethal hit must not silently destroy the pad");
        assert!(!m.status.destroyed);
        assert!(m.active_body_ledger.health.current <= 0.0);
    }
    logic.update_mines_and_demo_traps().unwrap();
    assert!(
        logic.mine_proximity_detonations() >= STANDARD_MINE_NUM_VIRTUAL,
        "lethal hit must chain-detonate remaining virtuals, got {}",
        logic.mine_proximity_detonations()
    );
    let pad = logic.host_object(mine_id).expect("regen pad kept");
    assert!(
        pad.is_alive(),
        "China regen pad must survive at MIN_HEALTH after chain"
    );
    assert!((pad.active_body_ledger.health.current - MINE_MIN_HEALTH).abs() < 1e-3);
    assert_eq!(pad.effects.mine_data.as_ref().unwrap().virtual_mines_remaining, 0);
}

#[test]
fn sold_demo_trap_stops_proximity_scan() {
    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    let trap_id = logic
        .place_demo_trap(Team::GLA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("trap");
    let _enemy = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("enemy");
    {
        let trap = logic.host_object_mut(trap_id).unwrap();
        trap.set_status_sold(true);
    }
    logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        logic.mine_proximity_detonations(),
        0,
        "sold DemoTrapUpdate must return before proximity scan"
    );
    let trap = logic.host_object(trap_id).expect("trap kept");
    assert!(trap.is_alive());
    assert!(!trap.effects.mine_data.as_ref().unwrap().detonated);
}

#[test]
fn land_mine_trips_neutral_unit() {
    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    let mine_id = logic
        .place_land_mine(Team::China, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("mine");
    let trigger = logic
        .host_object(mine_id)
        .unwrap()
        .effects.mine_data
        .as_ref()
        .unwrap()
        .trigger_range;
    let _civ = logic
        .create_object(
            "TestInfantry",
            Team::Neutral,
            Vec3::new(trigger * 0.25, 0.0, 0.0),
        )
        .expect("neutral");
    logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        logic.mine_proximity_detonations(),
        1,
        "neutral must trip land mines"
    );
}

#[test]
fn emp_mine_neutron_unmans_vehicle_and_kills_infantry() {
    use crate::game_logic::host_mines::HostMineData;
    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    let mine_id = logic
        .place_land_mine(Team::China, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("emp pad");
    if let Some(obj) = logic.host_object_mut(mine_id) {
        obj.effects.mine_data = Some(Box::new(HostMineData::land_mine_for_template("ChinaEMPMine")));
    }
    let inf = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .expect("infantry");
    let tank = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .expect("tank");
    {
        let t = logic.host_object_mut(tank).unwrap();
        t.template_mut().kind_of.remove(&KindOf::Infantry);
        t.template_mut().add_kind_of(KindOf::Vehicle);
        t.active_body_ledger.health.current = 400.0;
        t.active_body_ledger.health.maximum = 400.0;
    }
    logic.update_mines_and_demo_traps().unwrap();
    let inf_dead = logic
        .host_object(inf)
        .is_none_or(|o| o.status.destroyed || !o.is_alive());
    assert!(inf_dead, "neutron blast must kill infantry");
    let tank_obj = logic.host_object(tank).expect("tank remains");
    assert!(tank_obj.is_unmanned(), "neutron blast must unman vehicles");
    assert_eq!(tank_obj.team, Team::Neutral);
    assert!(
        (tank_obj.active_body_ledger.health.current - 400.0).abs() < 0.01,
        "EMP pad must not deal 100 HE to vehicles"
    );
}

#[test]
fn demo_trap_proximity_uses_height_not_aircraft_kind() {
    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    let trap_id = logic
        .place_demo_trap(Team::GLA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("trap");
    let jumper = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(10.0, 5.0, 0.0))
        .expect("jumper");
    logic.update_mines_and_demo_traps().unwrap();
    assert!(
        logic
            .host_object(trap_id)
            .and_then(|t| t.effects.mine_data.as_ref())
            .is_some_and(|d| !d.demo_trap_warning_armed() && !d.detonated),
        "paratrooper / jump-jet above terrain must not trip"
    );
    let _ = jumper;
    let chinook = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("chinook");
    {
        let c = logic.host_object_mut(chinook).unwrap();
        c.template_mut().add_kind_of(KindOf::Aircraft);
        c.status.airborne_target = false;
    }
    logic.update_mines_and_demo_traps().unwrap();
    assert!(
        logic
            .host_object(trap_id)
            .and_then(|t| t.effects.mine_data.as_ref())
            .is_some_and(|d| d.demo_trap_warning_armed()),
        "landed aircraft must trip demo trap"
    );
}

#[test]
fn bored_dozer_arms_mine_clearing_weaponset() {
    use crate::game_logic::host_mines::HostMineKind;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    ensure_test_dozer_template(&mut logic);
    let mid = logic
        .place_land_mine(Team::GLA, Vec3::new(10.0, 0.0, 0.0), None)
        .expect("mine");
    let _ = mid;
    let did = logic
        .create_object("TestDozer", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("dozer");
    let ai_entry_frame = logic.timing.frame;
    if let Some(o) = logic.host_object_mut(did) {
        o.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.orders.idle_since_frame = 1;
        assert!(!o.test_weapon_condition(8));
    }
    logic.timing.frame = 1 + crate::game_logic::host_repair::DOZER_BORED_TIME_FRAMES;
    let _ = logic.update_dozer_bored_repair();
    let d = logic.host_object(did).expect("d");
    assert!(
        d.test_weapon_condition(8),
        "idle dozer must arm WEAPONSET_MINE_CLEARING_DETAIL"
    );
    let _ = HostMineKind::LandMine;
}

#[test]
fn cluster_mines_drop_variance_offsets_field() {
    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::China);
    let producer = logic
        .create_object("TestInfantry", Team::China, Vec3::new(-100.0, 0.0, -100.0))
        .expect("minefield producer");
    // C++ DeliverPayloadAIUpdate.cpp:721-726 consumes the shared logic stream
    // X then Y. Script the first draw high and the second low; C++ horizontal
    // Y is host horizontal Z.
    logic.timing.logic_random.script_unit_real(1.0);
    logic.timing.logic_random.script_unit_real(0.0);
    let click = Vec3::new(100.0, 0.0, 200.0);
    let ids = logic.place_cluster_mines(Team::China, click, Some(producer));
    assert!(!ids.is_empty());
    assert_eq!(logic.timing.logic_random.script_remaining(), 0);
    for id in ids {
        let pos = logic.host_object(id).expect("placed mine").get_position();
        assert!(
            (pos.x - 120.0).abs() < 0.01 && (pos.z - 180.0).abs() < 0.01,
            "scripted shared-stream draws must place the field at +20 host X / -20 host Z, got {pos:?}"
        );
    }
}

#[test]
fn authored_virtual_mine_places_neutron_emitter_before_charge_is_consumed() {
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};

    let mut world = GameLogic::new();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![0; 1024];
    map.boundaries = vec![glam::IVec2::new(32, 32)];
    world.services.world_services.terrain().write().unwrap().map_state_mut().admit_geometry(map).unwrap();
    world.initialize_receiving_partition_grid().unwrap();
    admit_fixture_content(
        &mut world,
        &[
            FixtureObject::new("RenamedVirtualPad")
                .kind_of("MINE IMMOBILE")
                .health(100.0)
                .field("Geometry = Cylinder")
                .field("GeometryMajorRadius = 30.0")
                .module(
                    "Behavior = MinefieldBehavior Mine\nDetonationWeapon = PadPulseWeapon\n\
                     NumVirtualMines = 2\nRegenerates = Yes\nEnd",
                ),
            FixtureObject::new("RenamedGroundPulse")
                .kind_of("UNATTACKABLE")
                .health(1000.0)
                .module(
                    "Behavior = HeightDieUpdate Height\nTargetHeight = 100.0\n\
                     OnlyWhenMovingDown = No\nSnapToGroundOnDeath = Yes\nEnd",
                )
                .module(
                    "Behavior = NeutronBlastBehavior Pulse\nBlastRadius = 20.0\n\
                     AffectAirborne = No\nAffectAllies = No\nEnd",
                ),
            FixtureObject::new("PadPulseTarget")
                .kind_of("VEHICLE SELECTABLE")
                .health(400.0),
        ],
        &[FixtureWeapon::new("PadPulseWeapon")
            .damage(1.0)
            .radius(10.0)
            .damage_type("EXPLOSION")
            .field("ProjectileObject = RenamedGroundPulse")
            .field("WeaponSpeed = 0.01")
            .field("RadiusDamageAffects = ENEMIES NEUTRALS")],
    );
    use crate::game_logic::{Player, PlayerSideRole};
    let mut neutral = Player::new(0, Team::Neutral, "Neutral", false);
    neutral.map_side.role = PlayerSideRole::Neutral;
    neutral.map_side.map_player_name.clear();
    world.add_player(neutral);
    for (id, team) in [(1, Team::China), (2, Team::USA)] {
        let mut player = Player::new(id, team, "mine fixture", id == 1);
        player.alliance_team = id as i32;
        world.add_player(player);
    }
    let pad_pos = Vec3::new(100.0, 0.0, 100.0);
    let target_pos = pad_pos + Vec3::new(3.0, 0.0, 0.0);
    let pad = world.create_object_for_player("RenamedVirtualPad", 1, pad_pos).unwrap();
    let target = world.create_object_for_player("PadPulseTarget", 2, target_pos).unwrap();
    world.update_mines_and_demo_traps().unwrap();

    let mine = world.host_object(pad).unwrap().effects.mine_data.as_ref().unwrap();
    assert_eq!(mine.virtual_mines_remaining, 1);
    let emitters: Vec<_> = world.host_objects().registered_values()
        .filter(|object| object.identity.template_name == "RenamedGroundPulse")
        .map(|object| (object.id, object.get_position(), object.work.producer_id))
        .collect();
    assert_eq!(emitters.len(), 1, "authored temporary weapon must create its no-flight projectile");
    assert_eq!(emitters[0].1, target_pos);
    assert_eq!(emitters[0].2, Some(pad));
    assert_eq!(world.host_object(target).unwrap().active_body_ledger.health.current, 400.0);
    assert!(!world.host_object(target).unwrap().is_unmanned());

    world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..3 {
        let _ = world.update_with_dt(1.0 / 30.0);
    }
    assert_eq!(world.host_object(target).unwrap().active_body_ledger.health.current, 400.0);
    assert!(world.host_object(target).unwrap().is_unmanned());
    assert_eq!(world.host_object(target).unwrap().team, Team::Neutral);
}

#[test]
fn authored_minefield_pad_fires_detonation_weapon_and_spends_one_charge() {
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};

    let mut world = GameLogic::new();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![0; 1024];
    map.boundaries = vec![glam::IVec2::new(32, 32)];
    world.services.world_services.terrain().write().unwrap().map_state_mut().admit_geometry(map).unwrap();
    world.initialize_receiving_partition_grid().unwrap();
    admit_fixture_content(
        &mut world,
        &[
            FixtureObject::new("RenamedMinefieldPad")
                .kind_of("MINE IMMOBILE")
                .health(100.0)
                .field("Geometry = Cylinder")
                .field("GeometryMajorRadius = 10.0")
                .module(
                    "Behavior = MinefieldBehavior Mine\nDetonationWeapon = PadCustomShot\n\
                     NumVirtualMines = 2\nRegenerates = Yes\nEnd",
                ),
            FixtureObject::new("PadBlastVictim")
                .kind_of("VEHICLE SELECTABLE")
                .health(400.0),
            FixtureObject::new("PadOutOfRange")
                .kind_of("VEHICLE SELECTABLE")
                .health(400.0),
        ],
        &[FixtureWeapon::new("PadCustomShot")
            .damage(31.0)
            .radius(5.0)
            .damage_type("LAND_MINE")
            .field("SecondaryDamage = 11")
            .field("SecondaryDamageRadius = 20")
            .field("ProjectileObject = NONE")
            .field("WeaponSpeed = 999999")
            .field("RadiusDamageAffects = ENEMIES")],
    );
    use crate::game_logic::{Player, PlayerSideRole};
    let mut neutral = Player::new(0, Team::Neutral, "Neutral", false);
    neutral.map_side.role = PlayerSideRole::Neutral;
    neutral.map_side.map_player_name.clear();
    world.add_player(neutral);
    for (id, team) in [(1, Team::China), (2, Team::USA)] {
        let mut player = Player::new(id, team, "mine fixture", id == 1);
        player.alliance_team = id as i32;
        world.add_player(player);
    }
    let pad_pos = Vec3::new(100.0, 0.0, 100.0);
    let pad = world.create_object_for_player("RenamedMinefieldPad", 1, pad_pos).unwrap();
    let victim = world
        .create_object_for_player("PadBlastVictim", 2, pad_pos + Vec3::new(3.0, 0.0, 0.0))
        .unwrap();
    // Beyond contact reach (mine trigger 30 + victim circle) and beyond the
    // authored secondary ring: must stay untouched by the real blast.
    let out_of_range = world
        .create_object_for_player("PadOutOfRange", 2, pad_pos + Vec3::new(60.0, 0.0, 0.0))
        .unwrap();
    let data = world.host_object(pad).unwrap().effects.mine_data.as_ref().unwrap();
    assert_eq!(data.num_virtual_mines, 2);
    assert!(data.regenerates);

    world.update_mines_and_demo_traps().unwrap();

    let victim = world.host_object(victim).unwrap();
    assert_eq!(
        victim.active_body_ledger.health.current,
        369.0,
        "authored DetonationWeapon delivers exactly its PrimaryDamage"
    );
    assert_eq!(victim.condition.damage.last_damage_source, Some(pad));
    assert_eq!(world.host_object(out_of_range).unwrap().active_body_ledger.health.current, 400.0);
    let pad = world.host_object(pad).unwrap();
    let mine = pad.effects.mine_data.as_ref().unwrap();
    assert_eq!(mine.virtual_mines_remaining, 1);
    // C++ detonateOnce drains the pad to fraction * max health (>= MIN_HEALTH).
    assert_eq!(pad.active_body_ledger.health.current, 50.0);
}

#[test]
fn authored_minefield_without_detonation_weapon_spends_charge_silently() {
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};

    let mut world = GameLogic::new();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![0; 1024];
    map.boundaries = vec![glam::IVec2::new(32, 32)];
    world.services.world_services.terrain().write().unwrap().map_state_mut().admit_geometry(map).unwrap();
    world.initialize_receiving_partition_grid().unwrap();
    admit_fixture_content(
        &mut world,
        &[
            // Retail name on purpose: the bound MinefieldBehavior, not the
            // name-inferred standardmine profile, owns data.
            FixtureObject::new("ChinaStandardMine")
                .kind_of("MINE IMMOBILE")
                .health(100.0)
                .field("Geometry = Cylinder")
                .field("GeometryMajorRadius = 10.0")
                .module("Behavior = MinefieldBehavior Mine\nEnd"),
            FixtureObject::new("SilentMineVisitor")
                .kind_of("VEHICLE SELECTABLE")
                .health(400.0),
        ],
        &[] as &[FixtureWeapon],
    );
    use crate::game_logic::{Player, PlayerSideRole};
    let mut neutral = Player::new(0, Team::Neutral, "Neutral", false);
    neutral.map_side.role = PlayerSideRole::Neutral;
    neutral.map_side.map_player_name.clear();
    world.add_player(neutral);
    for (id, team) in [(1, Team::China), (2, Team::USA)] {
        let mut player = Player::new(id, team, "mine fixture", id == 1);
        player.alliance_team = id as i32;
        world.add_player(player);
    }
    let pad_pos = Vec3::new(100.0, 0.0, 100.0);
    let pad = world.create_object_for_player("ChinaStandardMine", 1, pad_pos).unwrap();
    let visitor = world
        .create_object_for_player("SilentMineVisitor", 2, pad_pos + Vec3::new(3.0, 0.0, 0.0))
        .unwrap();
    {
        let pad_obj = world.host_object(pad).unwrap();
        let mine = pad_obj.effects.mine_data.as_ref().unwrap();
        // MinefieldBehaviorModuleData ctor defaults: 1 charge, no regen/scoot;
        // the name-inferred standardmine profile must not leak through.
        assert_eq!(mine.num_virtual_mines, 1);
        assert_eq!(mine.virtual_mines_remaining, 1);
        assert!(!mine.regenerates);
        assert_eq!(mine.scoot_from_starting_point_time, 0);
        assert_eq!(mine.detonation_damage, 0.0);
        assert_eq!(mine.detonation_radius, 0.0);
        assert_eq!(pad_obj.active_body_ledger.health.current, 100.0);
    }

    world.update_mines_and_demo_traps().unwrap();

    assert_eq!(
        world.host_object(visitor).unwrap().active_body_ledger.health.current,
        400.0,
        "a missing DetonationWeapon spends the charge with no blast"
    );
    let pad_obj = world.host_object(pad).unwrap();
    assert_eq!(
        pad_obj.effects.mine_data.as_ref().unwrap().virtual_mines_remaining,
        0
    );
    assert!(
        pad_obj.status.destroyed,
        "last charge consumed: C++ requests destroyObject on the pad"
    );
}

#[test]
fn authored_minefield_placement_preserves_admitted_pad_data() {
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};

    let mut world = GameLogic::new();
    admit_fixture_content(
        &mut world,
        &[
            FixtureObject::new("ChinaStandardMine")
                .kind_of("MINE IMMOBILE")
                .health(100.0)
                .field("Geometry = Cylinder")
                .field("GeometryMajorRadius = 10.0")
                .module(
                    "Behavior = MinefieldBehavior Mine\nNumVirtualMines = 2\n\
                     Regenerates = No\nRepeatDetonateMoveThresh = 9\nEnd",
                ),
            // Authored lookalike with no mine behavior: C++ placeMineAt still
            // creates it, but adds no mine module, flags, or weapon strip.
            FixtureObject::new("ChinaClusterMine")
                .kind_of("IMMOBILE")
                .health(100.0),
            FixtureObject::new("MinePlanter")
                .kind_of("VEHICLE SELECTABLE")
                .health(400.0),
        ],
        &[] as &[FixtureWeapon],
    );
    use crate::game_logic::{Player, PlayerSideRole};
    let mut neutral = Player::new(0, Team::Neutral, "Neutral", false);
    neutral.map_side.role = PlayerSideRole::Neutral;
    neutral.map_side.map_player_name.clear();
    world.add_player(neutral);
    let mut player = Player::new(1, Team::China, "mine fixture", true);
    player.alliance_team = 1;
    world.add_player(player);

    let planter_pos = Vec3::new(100.0, 0.0, 100.0);
    let producer = world
        .create_object_for_player("MinePlanter", 1, planter_pos)
        .unwrap();
    let pad_pos = planter_pos + Vec3::new(50.0, 0.0, 0.0);
    let pad = world
        .place_land_mine_named("ChinaStandardMine", Team::China, pad_pos, Some(producer))
        .unwrap();
    let lookalike = world
        .place_land_mine_named("ChinaClusterMine", Team::China, pad_pos, Some(producer))
        .unwrap();

    let pad_obj = world.host_object(pad).unwrap();
    let mine = pad_obj.effects.mine_data.as_ref().unwrap();
    // Bound admission (MinefieldBehaviorModuleData + authored fields), not the
    // standardmine name profile's 8/regen/scoot inference.
    assert_eq!(mine.num_virtual_mines, 2);
    assert_eq!(mine.virtual_mines_remaining, 2);
    assert!(!mine.regenerates);
    assert_eq!(mine.repeat_detonate_move_thresh, 9.0);
    assert_eq!(mine.scoot_from_starting_point_time, 0);
    assert!(!mine.is_scooting());
    assert_eq!(mine.producer_id, Some(producer));
    assert_eq!(pad_obj.work.producer_id, Some(producer));
    assert_eq!(pad_obj.get_position(), pad_pos);

    let lookalike = world.host_object(lookalike).unwrap();
    assert!(lookalike.effects.mine_data.is_none());
    assert!(!lookalike.is_disarmable_mine());
}
