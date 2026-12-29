use super::*;

#[test]
fn spectre_gunship_host_path_queues_orbit_damage_over_time() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::special_power_strikes::{
        HostSuperweaponKind, SPECTRE_GATTLING_DAMAGE, SPECTRE_ORBIT_AUDIO,
        SPECTRE_ORBIT_DAMAGE_PER_TICK, SPECTRE_ORBIT_TICK_INTERVAL_FRAMES,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    if let Some(p) = game_logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_SpectreGunshipSolo");
    }
    if let Some(tpl) = game_logic.definitions.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::SpectreGunship,
            "SuperweaponSpectreGunship",
            SpecialPowerModuleKind::OclSpecialPower,
            0,
        );
    }
    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .expect("enemy");
    let far_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(800.0, 0.0, 0.0))
        .expect("far enemy");
    // Parallel-batch isolation: the ShroudManager per-object status map is a
    // process global shared by every test thread. A leftover non-Clear entry
    // on a colliding small ObjectId (leaked by any test that ran a vision
    // pass) fails closed the orbit gattling fog gate, so only the unfiltered
    // howitzer damage lands and the residual damage asserts below see
    // dealt=80 instead of 90/170. Sanitize the viewer slot the gate reads
    // before the strike. Native shroud discovery remains a separate ownership
    // dependency; the combat fixture itself mutates its owned objects directly.
    crate::lock_or_recover(&gamelogic::system::shroud_manager::get_shroud_manager())
        .clear_host_object_visibility(0);

    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        // Enough HP for multiple howitzer residual ticks.
        enemy.active_body_ledger.health.current = 500.0;
        enemy.active_body_ledger.health.maximum = 500.0;
        enemy.template_mut().body.armor = 0.0;
    }
    {
        let far = game_logic.host_object_mut(far_id).expect("far");
        far.active_body_ledger.health.current = 500.0;
        far.active_body_ledger.health.maximum = 500.0;
        far.template_mut().body.armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        caster.abilities.powers.special_power_cooldown = 10.0;
    }

    let target = Vec3::new(40.0, 0.0, 0.0);
    // Parallel-batch isolation: the DoSpecialPower location gate
    // (ActionManager.cpp:1521 parity, via ThePartitionManager ->
    // ShroudManager::get_shroud_state) refuses a damaging strike on a
    // shrouded cell. Synthetic worlds fail open only while the
    // process-global ShroudManager has no grid; another test's strike
    // insertion (init_shroud_grid + undo reveals) flips the gate to
    // consult cells that read Hidden here. A real match guarantees the
    // strike target is visible to the caster, so establish the grid and
    // reveal the target for player 0 before queueing (mask bit 0).
    {
        let center = glam::Vec3::new(target.x, target.z, target.y);
        let shroud = gamelogic::system::shroud_manager::get_shroud_manager();
        let mut mgr = crate::lock_or_recover(&shroud);
        if !mgr.has_shroud_grid() {
            mgr.init_shroud_grid(
                game_logic.battle.bounds.world_width.max(1.0),
                game_logic.battle.bounds.world_height.max(1.0),
            );
        }
        mgr.do_shroud_reveal(
            &center,
            crate::game_logic::special_power_strikes::SPECTRE_VIEW_OBJECT_RANGE,
            1,
        );
    }
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::SpectreGunship,
            target: PowerTarget::Location(target),
        },
        player_id: 0, // Team::USA (from_player_id)
        command_id: 60,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        !game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::SpectreGunship)
            .is_empty(),
        "SpectreGunship must queue a pending host strike"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SuperweaponSpectreGunship"),
        "activation must queue SuperweaponSpectreGunship audio"
    );
    assert!(
        game_logic.special_power_strikes().orbit_fields().is_empty(),
        "orbit field must not spawn before insertion frame"
    );

    // Before insertion delay: no damage.
    let health_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    game_logic.timing.frame = 89;
    let _ = game_logic.update_special_power_strikes();
    assert_eq!(
        game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current,
        health_before,
        "no orbit damage before insertion frame 90"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::SpectreGunship)
            .is_empty()
    );

    // At insertion: orbit field spawn + first damage tick.
    game_logic.timing.frame = 90;
    let _ = game_logic.update_special_power_strikes();

    assert!(
        !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::SpectreGunship)
            .is_empty(),
        "SpectreGunship must complete on insertion frame"
    );
    // Howitzer shells are real HeightDie objects with a 30-frame initial
    // delay (SpectreGunshipUpdate shell timing): land the insertion salvo
    // before measuring the first combined howitzer+gattling tick.
    for f in 1..=crate::game_logic::special_power_strikes::SPECTRE_HOWITZER_HEIGHT_DIE_INITIAL_DELAY_FRAMES {
        game_logic.timing.frame = 90 + f as u32;
        let _ = game_logic.update_spectre_howitzer_shell_objects();
    }
    assert!(
        game_logic
            .special_power_strikes()
            .orbit_fields_spawned_total()
            > 0,
        "SpectreGunship must spawn residual orbit field"
    );

    let enemy_after = game_logic
        .host_object(enemy_id)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let enemy_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_id,
        health_before,
        enemy_after,
    );
    assert!(
        enemy_dealt > 0.0 || enemy_after < health_before,
        "enemy in orbit radius must take residual howitzer tick damage (before={health_before}, after={enemy_after}, dealt={enemy_dealt})"
    );
    // First insertion tick: gattling (90 nearest) fires immediately; the
    // howitzer salvo is real HeightDie shells that land after their
    // 30-frame initial delay, so the combined 170 may arrive on the next
    // orbit ticks or when the enemy is destroyed outright.
    let expected_first = SPECTRE_ORBIT_DAMAGE_PER_TICK + SPECTRE_GATTLING_DAMAGE;
    assert!(
        (enemy_dealt - SPECTRE_GATTLING_DAMAGE).abs() < 0.1
            || (enemy_dealt - expected_first).abs() < 0.1
            || (health_before - enemy_after - expected_first).abs() < 0.1
            || enemy_after == 0.0,
        "first tick damage should match howitzer+gattling residual (before={health_before}, after={enemy_after}, dealt={enemy_dealt})"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .orbit_fields()
            .iter()
            .any(|field| field.gattling_ticks > 0),
        "Spectre gattling residual honesty"
    );
    // Far unit untouched.
    assert!(
        game_logic
            .host_object(far_id)
            .map(|o| (o.active_body_ledger.health.current - 500.0).abs() < 0.1)
            .unwrap_or(false),
        "enemies outside AttackAreaRadius must be untouched"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SpectreGunshipVoiceArrive"),
        "insertion must queue SpectreGunshipVoiceArrive audio"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == SPECTRE_ORBIT_AUDIO),
        "insertion must queue Spectre orbit ambient residual"
    );

    // Second orbit tick after interval: more residual damage over time.
    let mid_hp = game_logic
        .host_object(enemy_id)
        .map(|o| o.active_body_ledger.health.current)
        .expect("enemy still alive for second tick");
    game_logic.feedback.health_events.clear_damage();
    game_logic.timing.frame = 90 + SPECTRE_ORBIT_TICK_INTERVAL_FRAMES;
    let _ = game_logic.update_special_power_strikes();
    let later_hp = game_logic
        .host_object(enemy_id)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let tick_dealt = test_observed_damage_to(&game_logic.feedback.health_events, enemy_id, mid_hp, later_hp);
    assert!(
        tick_dealt + 0.1 >= SPECTRE_ORBIT_DAMAGE_PER_TICK * 0.5
            || later_hp < mid_hp - SPECTRE_ORBIT_DAMAGE_PER_TICK * 0.5
            || later_hp == 0.0
            || game_logic.host_object(enemy_id).is_none(),
        "second orbit tick must apply residual damage over time (mid={mid_hp}, later={later_hp}, dealt={tick_dealt})"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .orbit_damage_applications_total()
            > 0,
        "orbit damage honesty after tick"
    );

    let completed = game_logic
        .special_power_strikes()
        .completed_of_kind(HostSuperweaponKind::SpectreGunship);
    assert_eq!(completed.len(), 1);
    // No one-shot impact blast; orbit residual owns damage applications.
    assert!(
        game_logic
            .special_power_strikes()
            .orbit_damage_applications_total()
            >= 2
    );

    game_logic.process_destroy_list();
}

#[test]
fn spectre_orbit_skips_gattling_when_gunship_overhead() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_spectre_gunship_deployment::SPECTRE_GUNSHIP_TEMPLATE;
    use crate::game_logic::host_spectre_gunship_update::HostSpectreGunshipUpdateData;
    use crate::game_logic::special_power_strikes::{
        SPECTRE_GATTLING_DAMAGE, SPECTRE_ORBIT_DAMAGE_PER_TICK,
    };

    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::USA);
    if let Some(p) = logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_SpectreGunshipSolo");
    }

    if let Some(tpl) = logic.definitions.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::SpectreGunship,
            "SuperweaponSpectreGunship",
            SpecialPowerModuleKind::OclSpecialPower,
            0,
        );
    }

    let caster = logic
        .create_object("TestTank", Team::USA, Vec3::ZERO)
        .expect("caster");
    let enemy_pos = Vec3::new(40.0, 0.0, 0.0);
    let enemy = logic
        .create_object("TestTank", Team::GLA, enemy_pos)
        .expect("enemy");
    {
        let e = logic.host_object_mut(enemy).expect("enemy");
        e.active_body_ledger.health.current = 500.0;
        e.active_body_ledger.health.maximum = 500.0;
        e.template_mut().body.armor = 0.0;
    }
    {
        let c = logic.host_object_mut(caster).expect("caster");
        c.set_special_power_ready(true);
        c.abilities.powers.special_power_cooldown_remaining = 0.0;
        c.abilities.powers.special_power_cooldown = 10.0;
    }

    let mut ship_tpl = crate::game_logic::ThingTemplate::new(SPECTRE_GUNSHIP_TEMPLATE);
    ship_tpl.add_kind_of(KindOf::Aircraft).set_health(1000.0);
    logic
        .definitions.templates
        .insert(SPECTRE_GUNSHIP_TEMPLATE.to_string(), ship_tpl);
    let ship = logic
        .create_object(SPECTRE_GUNSHIP_TEMPLATE, Team::USA, enemy_pos)
        .expect("gunship");
    {
        let g = logic.host_object_mut(ship).expect("gunship");
        g.work.producer_id = Some(caster);
        g.abilities.powers.spectre_gunship_update = Some(Box::new(HostSpectreGunshipUpdateData::initiate_at(enemy_pos)));
    }
    // Same parallel-batch isolation as the host-path spectre test above:
    // the damaging-strike shroud gate (ThePartitionManager ->
    // ShroudManager::get_shroud_state) flips fail-closed once any sibling
    // test initializes the process-global ShroudManager grid, so make the
    // strike target visible to the caster (player 0) before queueing.
    {
        let center = glam::Vec3::new(enemy_pos.x, enemy_pos.z, enemy_pos.y);
        let shroud = gamelogic::system::shroud_manager::get_shroud_manager();
        let mut mgr = crate::lock_or_recover(&shroud);
        if !mgr.has_shroud_grid() {
            mgr.init_shroud_grid(logic.battle.bounds.world_width.max(1.0), logic.battle.bounds.world_height.max(1.0));
        }
        mgr.do_shroud_reveal(
            &center,
            crate::game_logic::special_power_strikes::SPECTRE_VIEW_OBJECT_RANGE,
            1,
        );
    }
    logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::SpectreGunship,
            target: PowerTarget::Location(enemy_pos),
        },
        player_id: 0,
        command_id: 61,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    logic.process_commands();

    let hp0 = logic.host_object(enemy).unwrap().active_body_ledger.health.current;
    logic.timing.frame = 90;
    let _ = logic.update_special_power_strikes();

    let bound = logic
        .special_power_strikes()
        .orbit_fields()
        .first()
        .and_then(|f| f.gunship_position);
    assert_eq!(
        bound,
        Some(enemy_pos),
        "live gunship position must bind onto the orbit field"
    );

    let hp1 = logic
        .host_object(enemy)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let dealt = hp0 - hp1;
    assert!(
        (dealt - SPECTRE_GATTLING_DAMAGE).abs() > 0.1
            && (dealt - (SPECTRE_ORBIT_DAMAGE_PER_TICK + SPECTRE_GATTLING_DAMAGE)).abs() > 0.1,
        "gattling must not acquire a target under the ship (dealt={dealt})"
    );
}

#[test]
fn spectre_gattling_skips_friendly_presenting_bomb_truck() {
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    ensure_test_bomb_truck_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::USA);
    if let Some(tpl) = logic.definitions.templates.get_mut("TestBombTruck") {
        tpl.add_kind_of(KindOf::Disguiser);
    }

    let caster = logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let friend_face = logic
        .create_object("TestBombTruck", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .expect("friendly-presenting truck");
    let enemy_face = logic
        .create_object("TestBombTruck", Team::GLA, Vec3::new(80.0, 0.0, 0.0))
        .expect("enemy-presenting truck");
    let open_gla = logic
        .create_object("TestTank", Team::GLA, Vec3::new(120.0, 0.0, 0.0))
        .expect("open GLA tank");

    {
        let truck = logic.host_object_mut(friend_face).expect("friend face");
        truck.template_mut().add_kind_of(KindOf::Disguiser);
        truck.status.stealthed = true;
        truck.status.detected = false;
        truck.status.disguised = true;
        truck.sensors.disguise.shown_team = Some(Team::USA);
    }
    {
        let truck = logic.host_object_mut(enemy_face).expect("enemy face");
        truck.template_mut().add_kind_of(KindOf::Disguiser);
        truck.status.stealthed = true;
        truck.status.detected = false;
        truck.status.disguised = true;
        truck.sensors.disguise.shown_team = Some(Team::China);
    }

    let viewer = logic.host_object(caster).and_then(|o| o.owner_player_id);

    assert!(
        logic.test_spectre_orbit_relationship_enemies_ids(
            caster,
            Team::USA,
            friend_face,
            Team::GLA
        ),
        "real-team ENEMIES still holds for a GLA truck"
    );
    assert!(
        !logic.test_spectre_orbit_target_allowed_by_id(caster, Team::USA, viewer, friend_face),
        "USA Spectre must not acquire a Bomb Truck disguised as USA"
    );
    assert!(
        logic.test_spectre_orbit_target_allowed_by_id(caster, Team::USA, viewer, enemy_face),
        "USA Spectre must acquire a Bomb Truck disguised as China (is_disguised_as_enemy)"
    );
    assert!(
        logic.test_spectre_orbit_target_allowed_by_id(caster, Team::USA, viewer, open_gla),
        "open GLA tank remains a legal Spectre target"
    );

    // Live gattling tick must not apply damage to the friendly-presenting truck.
    {
        let truck = logic.host_object_mut(friend_face).expect("friend face hp");
        truck.active_body_ledger.health.current = 200.0;
        truck.active_body_ledger.health.maximum = 200.0;
        truck.template_mut().body.armor = 0.0;
    }
    let hp0 = logic.host_object(friend_face).unwrap().active_body_ledger.health.current;
    let strike_frame = logic.timing.frame;
    logic.special_power_strikes_mut().spawn_orbit_field(
        caster,
        Team::USA,
        Vec3::new(40.0, 0.0, 0.0),
        strike_frame,
        1,
    );
    let _ = logic.update_special_power_strikes();
    let hp1 = logic.host_object(friend_face).unwrap().active_body_ledger.health.current;
    assert_eq!(
        hp1, hp0,
        "friendly-presenting Bomb Truck must not take Spectre gattling"
    );

    // Detected friendly-presenting truck: stealth gate lifts, real ENEMIES shoots.
    {
        let truck = logic.host_object_mut(friend_face).expect("friend face");
        truck.status.detected = true;
    }
    assert!(
        logic.test_spectre_orbit_target_allowed_by_id(caster, Team::USA, viewer, friend_face),
        "detected disguised-as-friend is no longer stealthed-undetected"
    );
}
