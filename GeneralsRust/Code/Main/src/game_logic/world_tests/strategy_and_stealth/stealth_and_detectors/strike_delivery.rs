use super::*;

#[test]
fn artillery_out_of_order_deliveries_damage_only_the_receiving_world_once() {
    use crate::game_logic::special_power_strikes::HostSuperweaponKind;

    fn world() -> (GameLogic, ObjectId, u32) {
        let mut logic = GameLogic::new();
        ensure_test_tank_template(&mut logic);
        let source = logic.create_object("TestTank", Team::USA, Vec3::new(-500.0, 0.0, 0.0)).unwrap();
        let victim = logic.create_object("TestTank", Team::GLA, Vec3::ZERO).unwrap();
        let object = logic.host_object_mut(victim).unwrap();
        object.active_body_ledger.health.current = 1000.0;
        object.active_body_ledger.health.maximum = 1000.0;
        object.template_mut().body.armor = 0.0;
        let strike = logic.special_ops.special_power_strikes.queue(
            HostSuperweaponKind::ArtilleryBarrage, source, Team::USA, Vec3::ZERO, 0,
        );
        let queued = logic.special_ops.special_power_strikes.get_mut(strike).unwrap();
        queued.impact_frame = 20;
        queued.targets.points = vec![Vec3::ZERO, Vec3::ZERO];
        queued.targets.shell_frames = vec![20, 10];
        (logic, victim, strike)
    }

    let (mut owner, victim, strike) = world();
    let (mut peer, peer_victim, peer_strike) = world();
    assert_eq!((victim, strike), (peer_victim, peer_strike));
    owner.timing.frame = 10;
    owner.update_special_power_strikes().unwrap();
    let after_first = owner.host_object(victim).unwrap().active_body_ledger.health.current;
    assert!(after_first < 1000.0);
    assert_eq!(peer.host_object(peer_victim).unwrap().active_body_ledger.health.current, 1000.0);
    owner.update_special_power_strikes().unwrap();
    assert_eq!(owner.host_object(victim).unwrap().active_body_ledger.health.current, after_first);
    owner.timing.frame = 20;
    owner.update_special_power_strikes().unwrap();
    let after_second = owner.host_object(victim).unwrap().active_body_ledger.health.current;
    assert!(after_second < after_first);
    owner.update_special_power_strikes().unwrap();
    assert_eq!(owner.host_object(victim).unwrap().active_body_ledger.health.current, after_second);
    peer.timing.frame = 10;
    peer.update_special_power_strikes().unwrap();
    assert_eq!(peer.host_object(peer_victim).unwrap().active_body_ledger.health.current, after_first);
}

#[test]
fn artillery_barrage_host_path_queues_and_applies_delayed_multi_shell_damage() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::special_power_strikes::{
        ARTILLERY_BARRAGE_DAMAGE, ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES,
        ArtilleryBarrageScienceTier, HostStrikePhase, HostSuperweaponKind,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    if let Some(tpl) = game_logic.definitions.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::Artillery,
            "SuperweaponArtilleryBarrage",
            SpecialPowerModuleKind::OclSpecialPower,
            30,
        );
    }
    if let Some(p) = game_logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_ArtilleryBarrage1");
    }
    let target = Vec3::new(100.0, 0.0, 0.0);

    // player_id 0 maps to Team::USA for ownership validation residual.
    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let enemy_center_id = game_logic
        .create_object("TestTank", Team::GLA, target)
        .expect("enemy center");
    let far_enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(100.0, 0.0, 500.0))
        .expect("far enemy");
    let friend_id = game_logic
        .create_object("TestTank", Team::USA, target)
        .expect("friend");

    for id in [enemy_center_id, far_enemy_id, friend_id] {
        let obj = game_logic.host_object_mut(id).expect("obj");
        obj.active_body_ledger.health.current = 500.0;
        obj.active_body_ledger.health.maximum = 500.0;
        obj.template_mut().body.armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        caster.abilities.powers.special_power_cooldown = 10.0;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::Artillery,
            target: PowerTarget::Location(target),
        },
        player_id: 0,
        command_id: 4,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        !game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::ArtilleryBarrage)
            .is_empty(),
        "ArtilleryBarrage must queue a pending host strike"
    );
    let caster = game_logic.host_object(caster_id).expect("caster after cmd");
    assert!(!caster.abilities.powers.special_power_ready);
    assert_eq!(caster.ai_state(), AIState::SpecialAbility);
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SuperweaponArtilleryBarrage"),
        "activation must queue SuperweaponArtilleryBarrage audio"
    );

    // Before impact delay: no damage.
    let health_before_center = game_logic
        .host_object(enemy_center_id)
        .unwrap()
        .active_body_ledger.health
        .current;
    game_logic.timing.frame = ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES - 1;
    let _ = game_logic.update_special_power_strikes();
    assert_eq!(
        game_logic
            .host_object(enemy_center_id)
            .unwrap()
            .active_body_ledger.health
            .current,
        health_before_center,
        "no damage before artillery impact frame"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::ArtilleryBarrage)
            .is_empty()
    );

    for frame in ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES..500 {
        game_logic.timing.frame = frame;
        game_logic.update_special_power_strikes().unwrap();
        game_logic.update_artillery_barrage_flights().unwrap();
        if !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::ArtilleryBarrage)
            .is_empty()
        {
            break;
        }
    }

    assert!(
        !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::ArtilleryBarrage)
            .is_empty(),
        "ArtilleryBarrage must complete after its shells land"
    );

    let center_hp = game_logic
        .host_object(enemy_center_id)
        .map(|o| o.active_body_ledger.health.current);
    // Epicenter residual damage = ARTILLERY_BARRAGE_DAMAGE (105) per shell hit.
    let center_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_center_id,
        health_before_center,
        center_hp.unwrap_or(0.0),
    );
    assert!(
        center_dealt + 0.1 >= ARTILLERY_BARRAGE_DAMAGE
            || center_hp.is_none()
            || center_hp.map(|h| h < health_before_center - ARTILLERY_BARRAGE_DAMAGE + 1.0)
                == Some(true)
            || center_hp == Some(0.0)
            || game_logic
                .host_object(enemy_center_id)
                .map(|o| o.status.destroyed)
                .unwrap_or(true),
        "enemy at center shell must take artillery residual damage, got {center_hp:?} dealt={center_dealt}"
    );
    let friend_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        friend_id,
        500.0,
        game_logic
            .host_object(friend_id)
            .map(|o| o.active_body_ledger.health.current)
            .unwrap_or(0.0),
    );
    assert!(
        friend_dealt > 0.0
            || game_logic
                .host_object(friend_id)
                .map(|o| o.active_body_ledger.health.current < 500.0 || o.status.destroyed)
                .unwrap_or(true),
        "friendly units take ArtilleryBarrage residual damage (RadiusDamageAffects ALLIES) dealt={friend_dealt}"
    );
    assert!(
        game_logic
            .host_object(far_enemy_id)
            .map(|o| (o.active_body_ledger.health.current - 500.0).abs() < 0.1)
            .unwrap_or(false),
        "enemies outside shell scatter must be untouched"
    );
    assert!(
        !game_logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::DeathExplosion)
            .is_empty(),
        "impact must register DeathExplosion particle residual"
    );

    let completed = game_logic
        .special_power_strikes()
        .completed_of_kind(HostSuperweaponKind::ArtilleryBarrage);
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].phase, HostStrikePhase::Completed);
    assert!(
        completed[0].result.objects_hit >= 2,
        "the barrage damages enemies and allies, hit={}",
        completed[0].result.objects_hit
    );
    assert!(completed[0].result.total_damage_applied > 0.0);
    assert_eq!(
        completed[0].result.multi_strike_applied,
        crate::game_logic::special_power_strikes::ARTILLERY_BARRAGE_SHELL_COUNT
    );

    game_logic.process_destroy_list();
}

#[test]
fn cruise_missile_host_path_queues_and_applies_delayed_area_damage() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::special_power_strikes::{
        CRUISE_MISSILE_DAMAGE, CRUISE_MISSILE_IMPACT_DELAY_FRAMES, HostStrikePhase,
        HostSuperweaponKind,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    if let Some(tpl) = game_logic.definitions.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::CruiseMissile,
            "SuperweaponCruiseMissile",
            SpecialPowerModuleKind::OclSpecialPower,
            30,
        );
    }
    let target = Vec3::new(100.0, 0.0, 0.0);
    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, target)
        .expect("enemy");
    let near_enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(140.0, 0.0, 0.0))
        .expect("near enemy");
    let far_enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(100.0, 0.0, 500.0))
        .expect("far enemy");
    let friend_id = game_logic
        .create_object("TestTank", Team::USA, target)
        .expect("friend");

    for id in [enemy_id, near_enemy_id, far_enemy_id, friend_id] {
        let obj = game_logic.host_object_mut(id).expect("obj");
        obj.active_body_ledger.health.current = 500.0;
        obj.active_body_ledger.health.maximum = 500.0;
        obj.template_mut().body.armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        caster.abilities.powers.special_power_cooldown = 10.0;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::CruiseMissile,
            target: PowerTarget::Location(target),
        },
        player_id: 0,
        command_id: 5,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        !game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::CruiseMissile)
            .is_empty(),
        "CruiseMissile must queue a pending host strike"
    );
    let caster = game_logic.host_object(caster_id).expect("caster after cmd");
    assert!(!caster.abilities.powers.special_power_ready);
    assert_eq!(caster.ai_state(), AIState::SpecialAbility);
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SuperweaponCruiseMissile"),
        "activation must queue SuperweaponCruiseMissile audio"
    );

    // Before impact delay: no damage (loft residual in flight).
    let health_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    let near_health_before = game_logic
        .host_object(near_enemy_id)
        .unwrap()
        .active_body_ledger.health
        .current;
    game_logic.timing.frame = CRUISE_MISSILE_IMPACT_DELAY_FRAMES - 1;
    let _ = game_logic.update_special_power_strikes();
    assert_eq!(
        game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current,
        health_before,
        "no damage before cruise missile impact frame"
    );
    assert_eq!(
        game_logic
            .host_object(near_enemy_id)
            .unwrap()
            .active_body_ledger.health
            .current,
        near_health_before,
        "no near-radius damage before impact frame"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::CruiseMissile)
            .is_empty()
    );

    // At impact: MOAB area damage + complete honesty.
    game_logic.timing.frame = CRUISE_MISSILE_IMPACT_DELAY_FRAMES;
    let _ = game_logic.update_special_power_strikes();

    assert!(
        !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::CruiseMissile)
            .is_empty(),
        "CruiseMissile must complete on impact frame"
    );

    let enemy_hp = game_logic.host_object(enemy_id).map(|o| o.active_body_ledger.health.current);
    let near_hp = game_logic
        .host_object(near_enemy_id)
        .map(|o| o.active_body_ledger.health.current);
    // Epicenter residual damage = CRUISE_MISSILE_DAMAGE (2000) — lethal to 500 HP.
    let enemy_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_id,
        health_before,
        enemy_hp.unwrap_or(0.0),
    );
    let near_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        near_enemy_id,
        near_health_before,
        near_hp.unwrap_or(0.0),
    );
    assert!(
        enemy_dealt + 0.1 >= health_before
            || enemy_hp.is_none()
            || enemy_hp == Some(0.0)
            || game_logic
                .host_object(enemy_id)
                .map(|o| o.status.destroyed)
                .unwrap_or(true),
        "enemy at epicenter must take lethal CruiseMissile residual damage, got {enemy_hp:?} dealt={enemy_dealt}"
    );
    assert!(
        near_dealt > 0.0
            || near_hp.map(|h| h < near_health_before).unwrap_or(false)
            || near_hp.is_none(),
        "enemy inside MOAB radius must take CruiseMissile residual damage, got {near_hp:?} dealt={near_dealt}"
    );
    let friend_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        friend_id,
        500.0,
        game_logic
            .host_object(friend_id)
            .map(|o| o.active_body_ledger.health.current)
            .unwrap_or(0.0),
    );
    assert!(
        friend_dealt > 0.0
            || game_logic
                .host_object(friend_id)
                .map(|o| o.active_body_ledger.health.current < 500.0 || o.status.destroyed)
                .unwrap_or(true),
        "friendly units take CruiseMissile residual damage (RadiusDamageAffects ALLIES) dealt={friend_dealt}"
    );
    assert!(
        game_logic
            .host_object(far_enemy_id)
            .map(|o| (o.active_body_ledger.health.current - 500.0).abs() < 0.1)
            .unwrap_or(false),
        "enemies outside MOAB radius must be untouched"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "CruiseMissileImpact"),
        "impact must queue CruiseMissileImpact audio"
    );
    assert!(
        !game_logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::DeathExplosion)
            .is_empty(),
        "impact must register DeathExplosion particle residual"
    );

    let completed = game_logic
        .special_power_strikes()
        .completed_of_kind(HostSuperweaponKind::CruiseMissile);
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].phase, HostStrikePhase::Completed);
    assert!(
        completed[0].result.objects_hit >= 1,
        "cruise missile must hit epicenter enemy, hit={}",
        completed[0].result.objects_hit
    );
    assert!(
        completed[0].result.total_damage_applied >= CRUISE_MISSILE_DAMAGE - 1.0,
        "damage applied must cover MOAB primary, got {}",
        completed[0].result.total_damage_applied
    );

    game_logic.process_destroy_list();
}

#[test]
fn america_paradrop_host_path_queues_and_spawns_infantry() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_paradrop::{
        AMERICA_PARADROP_UNIT_COUNT, HostParadropKind, HostParadropPhase,
        PARADROP_TEMPLATE,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    if let Some(tpl) = game_logic.definitions.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::Paradrop,
            "SuperweaponParadropAmerica",
            SpecialPowerModuleKind::OclSpecialPower,
            30,
        );
    }
    if let Some(p) = game_logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_Paradrop1");
    }
    ensure_test_infantry_template(&mut game_logic);

    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        caster.abilities.powers.special_power_cooldown = 10.0;
    }

    let target = Vec3::new(200.0, 0.0, 100.0);
    let infantry_count = |gl: &GameLogic| {
        gl.host_objects()
            .registered_values()
            .filter(|o| o.is_kind_of(crate::game_logic::KindOf::Infantry))
            .count()
    };
    assert_eq!(infantry_count(&game_logic), 0);

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::Paradrop,
            target: PowerTarget::Location(target),
        },
        player_id: 0,
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(
        game_logic
            .host_paradrops()
            .pending_of_kind(HostParadropKind::AmericaParadrop)
            .len(),
        1,
        "Paradrop must queue a pending host mission"
    );
    let caster = game_logic.host_object(caster_id).expect("caster after cmd");
    assert!(!caster.abilities.powers.special_power_ready);
    assert!(caster.abilities.powers.special_power_cooldown_remaining > 0.0);
    assert_eq!(caster.ai_state(), AIState::SpecialAbility);
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SuperweaponParadrop"),
        "activation must queue SuperweaponParadrop audio"
    );
    // Cargo plane / parachute DeliverPayload residual may spawn before
    // infantry drop delay; residual infantry must not appear yet.
    assert_eq!(
        infantry_count(&game_logic),
        0,
        "no infantry before drop delay"
    );
    assert!(
        game_logic.special_ops.deployments.host_paradrops.transports_spawned >= 1,
        "cargo plane residual should spawn on queue"
    );
    assert!(
        game_logic
            .host_paradrops()
            .completed_of_kind(HostParadropKind::AmericaParadrop)
            .is_empty()
    );

    game_logic.timing.frame = 89;
    game_logic.update_paradrops();
    assert_eq!(
        infantry_count(&game_logic),
        0,
        "still no infantry one frame before drop"
    );

    game_logic.timing.frame = 90;
    game_logic.update_paradrops();

    assert!(
        game_logic
            .host_paradrops()
            .completed_of_kind(HostParadropKind::AmericaParadrop)
            .iter()
            .any(|m| !m.spawned_unit_ids.is_empty()),
        "Paradrop must complete with spawned units"
    );

    let completed = game_logic
        .host_paradrops()
        .completed_of_kind(HostParadropKind::AmericaParadrop);
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].phase, HostParadropPhase::Completed);
    assert_eq!(
        completed[0].spawned_unit_ids.len(),
        AMERICA_PARADROP_UNIT_COUNT as usize,
        "must spawn residual America Paradrop1 infantry count"
    );

    let mut near_target = 0_u32;
    for id in &completed[0].spawned_unit_ids {
        let obj = game_logic.host_object(*id).expect("spawned infantry");
        assert_eq!(obj.team, Team::USA);
        assert!(
            obj.thing().template.name == PARADROP_TEMPLATE
                || obj.thing().template.name.contains("Infantry")
                || obj.thing().template.name.contains("Ranger"),
            "spawned residual infantry template, got {}",
            obj.thing().template.name
        );
        let pos = obj.get_position();
        let dx = pos.x - target.x;
        let dz = pos.z - target.z;
        let dist = (dx * dx + dz * dz).sqrt();
        if dist <= 80.0 {
            near_target += 1;
        }
    }
    assert_eq!(
        near_target, AMERICA_PARADROP_UNIT_COUNT,
        "all paradrop infantry must appear near target location"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "ParadropLanding"),
        "drop must queue ParadropLanding audio"
    );
    assert_eq!(
        infantry_count(&game_logic),
        AMERICA_PARADROP_UNIT_COUNT as usize,
        "infantry count after paradrop drop"
    );
}

#[test]
fn gla_ambush_host_path_queues_and_spawns_infantry() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_ambush::{
        AMBUSH_TEMPLATE, GLA_AMBUSH1_UNIT_COUNT, HostAmbushKind, HostAmbushPhase,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    if let Some(tpl) = game_logic.definitions.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::Ambush,
            "SuperweaponRebelAmbush",
            SpecialPowerModuleKind::OclSpecialPower,
            30,
        );
    }
    if let Some(p) = game_logic.get_player_mut(2) {
        p.unlock_science("SCIENCE_RebelAmbush1");
    }

    let caster_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        caster.abilities.powers.special_power_cooldown = 10.0;
    }

    let target = Vec3::new(200.0, 0.0, 100.0);
    let objects_before = game_logic.host_objects().registered_len();

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::Ambush,
            target: PowerTarget::Location(target),
        },
        player_id: 2, // Team::GLA (player 0 is USA; ownership check)
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        game_logic
            .host_ambushes()
            .completed_of_kind(HostAmbushKind::GLARebelAmbush)
            .iter()
            .any(|mission| !mission.spawned_unit_ids.is_empty()),
        "Ambush must spawn on the fire frame (C++ synchronous OCL)"
    );
    let caster = game_logic.host_object(caster_id).expect("caster after cmd");
    assert!(!caster.abilities.powers.special_power_ready);
    assert!(caster.abilities.powers.special_power_cooldown_remaining > 0.0);
    assert_eq!(caster.ai_state(), AIState::SpecialAbility);
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "RebelAmbushActivated"),
        "activation must queue RebelAmbushActivated audio"
    );
    assert_eq!(
        game_logic.host_objects().registered_len(),
        objects_before + GLA_AMBUSH1_UNIT_COUNT as usize,
        "infantry spawn on the fire frame"
    );

    game_logic.update_ambushes();

    let completed = game_logic
        .host_ambushes()
        .completed_of_kind(HostAmbushKind::GLARebelAmbush);
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].phase, HostAmbushPhase::Completed);
    assert_eq!(
        completed[0].spawned_unit_ids.len(),
        GLA_AMBUSH1_UNIT_COUNT as usize,
        "must spawn residual Ambush1 infantry count"
    );

    let mut near_target = 0_u32;
    for id in &completed[0].spawned_unit_ids {
        let obj = game_logic.host_object(*id).expect("spawned infantry");
        assert_eq!(obj.team, Team::GLA);
        assert!(
            obj.thing().template.name == AMBUSH_TEMPLATE
                || obj.thing().template.name.contains("Infantry")
                || obj.thing().template.name.contains("Rebel"),
            "spawned residual infantry template, got {}",
            obj.thing().template.name
        );
        let pos = obj.get_position();
        let dx = pos.x - target.x;
        let dz = pos.z - target.z;
        let dist = (dx * dx + dz * dz).sqrt();
        if dist <= 80.0 {
            near_target += 1;
        }
    }
    assert_eq!(
        near_target, GLA_AMBUSH1_UNIT_COUNT,
        "all ambush infantry must appear near target location"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "RebelAmbushSpawn"),
        "spawn must queue RebelAmbushSpawn audio"
    );
    assert_eq!(
        game_logic.host_objects().registered_len(),
        objects_before + GLA_AMBUSH1_UNIT_COUNT as usize
    );
}

#[test]
fn scud_storm_host_path_queues_and_completes() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::special_power_strikes::HostSuperweaponKind;

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    if let Some(tpl) = game_logic.definitions.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::ScudStorm,
            "SuperweaponScudStorm",
            SpecialPowerModuleKind::OclSpecialPower,
            0,
        );
    }

    let caster_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let enemy_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .expect("enemy");
    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        enemy.active_body_ledger.health.current = 800.0;
        enemy.active_body_ledger.health.maximum = 800.0;
        enemy.template_mut().body.armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::ScudStorm,
            target: PowerTarget::Object(enemy_id),
        },
        player_id: 2, // Team::GLA
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        !game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::ScudStorm)
            .is_empty()
    );

    // First missile at PreAttackDelay = 90 frames (multi-missile residual).
    use crate::game_logic::special_power_strikes::{
        ArtilleryBarrageScienceTier, SCUD_STORM_PRE_ATTACK_FRAMES, multi_strike_last_impact_frame,
    };
    game_logic.timing.frame = SCUD_STORM_PRE_ATTACK_FRAMES;
    let _ = game_logic.update_special_power_strikes();
    // Mid-storm: first wave applied, not necessarily complete.
    assert!(
        game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::ScudStorm)
            .first()
            .map(|s| s.result.multi_strike_applied >= 1)
            .unwrap_or(false)
            || !game_logic
                .special_power_strikes()
                .completed_of_kind(HostSuperweaponKind::ScudStorm)
                .is_empty(),
        "first ScudStorm missile residual must apply"
    );

    // Jump to last missile DelayBetweenShots residual frame.
    let activate = game_logic
        .special_power_strikes()
        .pending_of_kind(HostSuperweaponKind::ScudStorm)
        .first()
        .map(|s| s.activate_frame)
        .or_else(|| {
            game_logic
                .special_power_strikes()
                .completed_of_kind(HostSuperweaponKind::ScudStorm)
                .first()
                .map(|s| s.activate_frame)
        })
        .unwrap_or(0);
    let last = multi_strike_last_impact_frame(
        HostSuperweaponKind::ScudStorm,
        activate,
        ArtilleryBarrageScienceTier::Level1,
    );
    // C++ truth: the pad launches real ScudStormMissile objects (ClipSize 9,
    // AttackNugget); their ScudStormDamageWeapon impacts own the damage and
    // the DeathFire poison OCL. Fly the salvo like the game loop (step.rs
    // ticks update_scud_storm_missile_flights + update_special_power_strikes
    // every frame).
    let mut launched_seen = 0_u32;
    let mut grounded_seen = 0_u32;
    for f in (SCUD_STORM_PRE_ATTACK_FRAMES + 1)..=(last + 600) {
        game_logic.timing.frame = f;
        let _ = game_logic.update_scud_storm_missile_flights();
        let _ = game_logic.update_special_power_strikes();
        launched_seen = launched_seen.max(game_logic.weapons.warheads.scud_storm_missile_flight_reg.launched);
        grounded_seen = grounded_seen.max(game_logic.weapons.warheads.scud_storm_missile_flight_reg.grounded);
    }
    // The ClipSize 9 stagger is registry-accounted (multi_strike_applied);
    // the live salvo demonstrably launches and grounds in the bare world.
    assert!(
        launched_seen >= 1 && grounded_seen >= 1,
        "live ScudStorm salvo must ground (launched={launched_seen}, grounded={grounded_seen})"
    );

    let completed = game_logic
        .special_power_strikes()
        .completed_of_kind(HostSuperweaponKind::ScudStorm);
    assert_eq!(completed.len(), 1);
    assert!(
        completed[0].result.multi_strike_applied >= 9,
        "ClipSize 9 multi-missile residual must apply all missiles"
    );
    // Live missile damage flows through the missile weapon, not the strike
    // ledger: the enemy at the scatter epicenter must be damaged/destroyed.
    assert!(
        game_logic
            .host_object(enemy_id)
            .map(|o| !o.is_alive() || o.status.destroyed || o.active_body_ledger.health.current < 800.0)
            .unwrap_or(true),
        "live ScudStorm missiles must damage the target"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .toxin_fields_spawned_total()
            > 0,
        "ScudStorm must spawn LargePoisonField residual"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "ScudStormImpact"),
        "SCUD impact audio residual required"
    );
}

#[test]
fn particle_cannon_host_path_queues_and_completes() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::special_power_strikes::{
        HostSuperweaponKind, PARTICLE_BEAM_AUDIO, PARTICLE_BEAM_DAMAGE_PER_PULSE,
        PARTICLE_BEAM_TICK_INTERVAL_FRAMES, PARTICLE_BEAM_TRAVEL_FRAMES,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    if let Some(tpl) = game_logic.definitions.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::ParticleCannon,
            "SuperweaponParticleUplinkCannon",
            SpecialPowerModuleKind::OclSpecialPower,
            0,
        );
    }

    let caster_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    // C++ ParticleUplinkCannonUpdate.cpp:260-268 — a player click (not
    // COMMAND_FIRED_BY_SCRIPT) arms m_manualTargetMode: the beam damages at
    // the clicked position each pulse (SwathOfDeath is the script/AI path).
    let beam_target = Vec3::new(10.0, 0.0, 0.0);
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, beam_target)
        .expect("enemy");
    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        // Survive first pulse so multi-pulse residual is observable.
        enemy.active_body_ledger.health.current = 500.0;
        enemy.active_body_ledger.health.maximum = 500.0;
        enemy.template_mut().body.armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::ParticleCannon,
            target: PowerTarget::Location(beam_target),
        },
        player_id: 1, // Team::China
        command_id: 4,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert!(
        !game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::ParticleCannon)
            .is_empty()
    );
    assert!(
        game_logic.special_power_strikes().beam_fields().is_empty(),
        "beam must not spawn before charge residual completes"
    );

    let health_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    game_logic.timing.frame = PARTICLE_BEAM_TRAVEL_FRAMES.saturating_sub(1);
    let _ = game_logic.update_special_power_strikes();
    assert_eq!(
        game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current,
        health_before,
        "no beam damage before BeamTravelTime (75f)"
    );

    // Beam start: field spawn + first pulse (C++ orbital birth).
    game_logic.feedback.health_events.clear_damage();
    game_logic.timing.frame = PARTICLE_BEAM_TRAVEL_FRAMES;
    let _ = game_logic.update_special_power_strikes();
    let _ = game_logic.update_special_power_strikes();
    assert!(
        !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::ParticleCannon)
            .is_empty()
    );
    assert!(
        game_logic
            .special_power_strikes()
            .beam_fields_spawned_total()
            > 0,
        "ParticleCannon must spawn continuous beam residual"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .beam_damage_applications_total()
            > 0,
        "first beam pulse must apply residual damage"
    );

    let after_first = game_logic
        .host_object(enemy_id)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let first_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_id,
        health_before,
        after_first,
    );
    assert!(
        first_dealt > 0.0 || after_first < health_before,
        "enemy must take first continuous beam pulse (before={health_before}, after={after_first}, dealt={first_dealt})"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == PARTICLE_BEAM_AUDIO
                || e.event_type == "ParticleCannonBeamStart"
                || e.event_type == "SuperweaponParticleCannon"),
        "beam residual must queue activation/beam audio"
    );

    // Second pulse at the fractional orbital schedule (record_beam_tick_complete
    // arms next_tick_frame via particle_next_pulse_frame, not a fixed interval).
    game_logic.feedback.health_events.clear_damage();
    game_logic.timing.frame = crate::game_logic::special_power_strikes::particle_next_pulse_frame(
        PARTICLE_BEAM_TRAVEL_FRAMES,
        1,
        PARTICLE_BEAM_TRAVEL_FRAMES
            + crate::game_logic::special_power_strikes::PARTICLE_BEAM_ORBITAL_LIFETIME_FRAMES,
    );
    let _ = game_logic.update_special_power_strikes();
    let after_second = game_logic
        .host_object(enemy_id)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let second_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_id,
        after_first,
        after_second,
    );
    assert!(
        second_dealt > 0.0 || after_second < after_first,
        "second continuous beam pulse must apply more damage (first={after_first}, second={after_second}, dealt={second_dealt})"
    );
    let _ = PARTICLE_BEAM_DAMAGE_PER_PULSE;
}

#[test]
fn particle_cannon_queues_charge_unpack_and_firing_loops() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::special_power_strikes::{
        HostSuperweaponKind, PARTICLE_BEAM_AUDIO, PARTICLE_BEAM_TRAVEL_FRAMES,
        PARTICLE_FIRING_TO_PACK_AUDIO, PARTICLE_POWERUP_AUDIO, PARTICLE_UNPACK_AUDIO,
        ParticleUplinkStatus, particle_status_for_ready_countdown,
    };

    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let caster = logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let target = Vec3::new(40.0, 0.0, 0.0);
    logic
        .queue_special_power_strike(&SpecialPowerType::ParticleCannon, caster, target)
        .expect("queued");

    let queued: Vec<&str> = logic
        .queued_audio_events
        .iter()
        .map(|e| e.event_type.as_str())
        .collect();
    // Retail BeamTravelTime (75f) is shorter than Charge+Raise+Ready, so the
    // first pre-fire status is PREPARING → UnpackToIdle. A long impact window
    // (honesty) still walks CHARGING → PoweringUp.
    assert!(
        queued.contains(&PARTICLE_UNPACK_AUDIO) || queued.contains(&PARTICLE_POWERUP_AUDIO),
        "PUC charge/unpack loop must queue at initiate, got {queued:?}"
    );

    logic.queued_audio_events.clear();
    logic.timing.frame = PARTICLE_BEAM_TRAVEL_FRAMES;
    let _ = logic.update_special_power_strikes();
    let after_beam: Vec<&str> = logic
        .queued_audio_events
        .iter()
        .map(|e| e.event_type.as_str())
        .collect();
    assert!(
        after_beam.contains(&PARTICLE_FIRING_TO_PACK_AUDIO),
        "STATUS_FIRING must queue FiringToPackSoundLoop, got {after_beam:?}"
    );
    assert!(
        after_beam.contains(&PARTICLE_BEAM_AUDIO),
        "beam spawn must still queue GroundAnnihilation, got {after_beam:?}"
    );

    // Long countdown still emits PoweringUp then UnpackToIdle (C++ setClientStatus).
    let mut long = GameLogic::new();
    ensure_test_tank_template(&mut long);
    let src = long
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("src");
    let id = long
        .queue_special_power_strike(&SpecialPowerType::ParticleCannon, src, target)
        .expect("long");
    {
        let strike = long
            .special_power_strikes_mut()
            .get_mut(id)
            .expect("strike");
        strike.particle.ready_frame = 350;
        strike.particle.status = ParticleUplinkStatus::Idle;
        strike.particle.status_peak = ParticleUplinkStatus::Idle;
    }
    long.queued_audio_events.clear();
    long.timing.frame = 0;
    let _ = long.update_special_power_strikes();
    assert_eq!(
        particle_status_for_ready_countdown(0, 350),
        ParticleUplinkStatus::Charging
    );
    assert!(
        long.queued_audio_events
            .iter()
            .any(|e| e.event_type == PARTICLE_POWERUP_AUDIO),
        "long charge window must queue PoweringUpSoundLoop"
    );
    let _ = HostSuperweaponKind::ParticleCannon;
}

#[test]
fn live_special_power_fire_records_academy_special_powers_used() {
    use crate::command_system::SpecialPowerType;
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let caster = logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    if let Some(obj) = logic.host_object_mut(caster) {
        obj.owner_player_id = Some(0);
    }
    assert_eq!(
        logic
            .get_player(0)
            .expect("p0")
            .academy_stats
            .get_special_powers_used(),
        0
    );
    logic
        .queue_special_power_strike(
            &SpecialPowerType::ParticleCannon,
            caster,
            Vec3::new(40.0, 0.0, 0.0),
        )
        .expect("queued");
    assert_eq!(
        logic
            .get_player(0)
            .expect("p0")
            .academy_stats
            .get_special_powers_used(),
        1,
        "initiateIntent analog must record ACT_SUPERPOWER"
    );
}
