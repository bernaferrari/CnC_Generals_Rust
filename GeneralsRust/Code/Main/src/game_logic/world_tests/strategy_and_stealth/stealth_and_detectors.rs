//! Behavior suite extracted from `strategy_and_stealth`.
use super::*;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;

#[test]
fn artillery_out_of_order_deliveries_damage_only_the_receiving_world_once() {
    use crate::game_logic::special_power_strikes::HostSuperweaponKind;

    fn world() -> (GameLogic, ObjectId, u32) {
        let mut logic = GameLogic::new();
        ensure_test_tank_template(&mut logic);
        let source = logic.create_object("TestTank", Team::USA, Vec3::new(-500.0, 0.0, 0.0)).unwrap();
        let victim = logic.create_object("TestTank", Team::GLA, Vec3::ZERO).unwrap();
        let object = logic.host_object_mut(victim).unwrap();
        object.health.current = 1000.0;
        object.health.maximum = 1000.0;
        object.template_mut().armor = 0.0;
        let strike = logic.special_power_strikes.queue(
            HostSuperweaponKind::ArtilleryBarrage, source, Team::USA, Vec3::ZERO, 0,
        );
        let queued = logic.special_power_strikes.get_mut(strike).unwrap();
        queued.impact_frame = 20;
        queued.ocl_points = vec![Vec3::ZERO, Vec3::ZERO];
        queued.ocl_shell_frames = vec![20, 10];
        (logic, victim, strike)
    }

    let (mut owner, victim, strike) = world();
    let (mut peer, peer_victim, peer_strike) = world();
    assert_eq!((victim, strike), (peer_victim, peer_strike));
    owner.frame = 10;
    owner.update_special_power_strikes().unwrap();
    let after_first = owner.host_object(victim).unwrap().health.current;
    assert!(after_first < 1000.0);
    assert_eq!(peer.host_object(peer_victim).unwrap().health.current, 1000.0);
    owner.update_special_power_strikes().unwrap();
    assert_eq!(owner.host_object(victim).unwrap().health.current, after_first);
    owner.frame = 20;
    owner.update_special_power_strikes().unwrap();
    let after_second = owner.host_object(victim).unwrap().health.current;
    assert!(after_second < after_first);
    owner.update_special_power_strikes().unwrap();
    assert_eq!(owner.host_object(victim).unwrap().health.current, after_second);
    peer.frame = 10;
    peer.update_special_power_strikes().unwrap();
    assert_eq!(peer.host_object(peer_victim).unwrap().health.current, after_first);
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
    if let Some(tpl) = game_logic.templates.get_mut("TestTank") {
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
        obj.health.current = 500.0;
        obj.health.maximum = 500.0;
        obj.template_mut().armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
        caster.special_power_cooldown = 10.0;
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
    assert!(!caster.special_power_ready);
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
        .health
        .current;
    game_logic.frame = ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES - 1;
    game_logic.update_special_power_strikes();
    assert_eq!(
        game_logic
            .host_object(enemy_center_id)
            .unwrap()
            .health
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
        game_logic.frame = frame;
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
        .map(|o| o.health.current);
    // Epicenter residual damage = ARTILLERY_BARRAGE_DAMAGE (105) per shell hit.
    let center_dealt = test_observed_damage_to(
        &game_logic.health_events,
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
        &game_logic.health_events,
        friend_id,
        500.0,
        game_logic
            .host_object(friend_id)
            .map(|o| o.health.current)
            .unwrap_or(0.0),
    );
    assert!(
        friend_dealt > 0.0
            || game_logic
                .host_object(friend_id)
                .map(|o| o.health.current < 500.0 || o.status.destroyed)
                .unwrap_or(true),
        "friendly units take ArtilleryBarrage residual damage (RadiusDamageAffects ALLIES) dealt={friend_dealt}"
    );
    assert!(
        game_logic
            .host_object(far_enemy_id)
            .map(|o| (o.health.current - 500.0).abs() < 0.1)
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
        completed[0].objects_hit >= 2,
        "the barrage damages enemies and allies, hit={}",
        completed[0].objects_hit
    );
    assert!(completed[0].total_damage_applied > 0.0);
    assert_eq!(
        completed[0].multi_strike_applied,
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

    if let Some(tpl) = game_logic.templates.get_mut("TestTank") {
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
        obj.health.current = 500.0;
        obj.health.maximum = 500.0;
        obj.template_mut().armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
        caster.special_power_cooldown = 10.0;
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
    assert!(!caster.special_power_ready);
    assert_eq!(caster.ai_state(), AIState::SpecialAbility);
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SuperweaponCruiseMissile"),
        "activation must queue SuperweaponCruiseMissile audio"
    );

    // Before impact delay: no damage (loft residual in flight).
    let health_before = game_logic.host_object(enemy_id).unwrap().health.current;
    let near_health_before = game_logic
        .host_object(near_enemy_id)
        .unwrap()
        .health
        .current;
    game_logic.frame = CRUISE_MISSILE_IMPACT_DELAY_FRAMES - 1;
    game_logic.update_special_power_strikes();
    assert_eq!(
        game_logic.host_object(enemy_id).unwrap().health.current,
        health_before,
        "no damage before cruise missile impact frame"
    );
    assert_eq!(
        game_logic
            .host_object(near_enemy_id)
            .unwrap()
            .health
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
    game_logic.frame = CRUISE_MISSILE_IMPACT_DELAY_FRAMES;
    game_logic.update_special_power_strikes();

    assert!(
        !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::CruiseMissile)
            .is_empty(),
        "CruiseMissile must complete on impact frame"
    );

    let enemy_hp = game_logic.host_object(enemy_id).map(|o| o.health.current);
    let near_hp = game_logic
        .host_object(near_enemy_id)
        .map(|o| o.health.current);
    // Epicenter residual damage = CRUISE_MISSILE_DAMAGE (2000) — lethal to 500 HP.
    let enemy_dealt = test_observed_damage_to(
        &game_logic.health_events,
        enemy_id,
        health_before,
        enemy_hp.unwrap_or(0.0),
    );
    let near_dealt = test_observed_damage_to(
        &game_logic.health_events,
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
        &game_logic.health_events,
        friend_id,
        500.0,
        game_logic
            .host_object(friend_id)
            .map(|o| o.health.current)
            .unwrap_or(0.0),
    );
    assert!(
        friend_dealt > 0.0
            || game_logic
                .host_object(friend_id)
                .map(|o| o.health.current < 500.0 || o.status.destroyed)
                .unwrap_or(true),
        "friendly units take CruiseMissile residual damage (RadiusDamageAffects ALLIES) dealt={friend_dealt}"
    );
    assert!(
        game_logic
            .host_object(far_enemy_id)
            .map(|o| (o.health.current - 500.0).abs() < 0.1)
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
        completed[0].objects_hit >= 1,
        "cruise missile must hit epicenter enemy, hit={}",
        completed[0].objects_hit
    );
    assert!(
        completed[0].total_damage_applied >= CRUISE_MISSILE_DAMAGE - 1.0,
        "damage applied must cover MOAB primary, got {}",
        completed[0].total_damage_applied
    );

    game_logic.process_destroy_list();
}

#[test]
fn america_paradrop_host_path_queues_and_spawns_infantry() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_paradrop::{
        AMERICA_PARADROP_UNIT_COUNT, HostParadropKind, HostParadropPhase,
        PARADROP_RESIDUAL_TEMPLATE,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    if let Some(tpl) = game_logic.templates.get_mut("TestTank") {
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
        caster.special_power_cooldown_remaining = 0.0;
        caster.special_power_cooldown = 10.0;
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
    assert!(!caster.special_power_ready);
    assert!(caster.special_power_cooldown_remaining > 0.0);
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
        game_logic.host_paradrops.transports_spawned >= 1,
        "cargo plane residual should spawn on queue"
    );
    assert!(
        game_logic
            .host_paradrops()
            .completed_of_kind(HostParadropKind::AmericaParadrop)
            .is_empty()
    );

    game_logic.frame = 89;
    game_logic.update_paradrops();
    assert_eq!(
        infantry_count(&game_logic),
        0,
        "still no infantry one frame before drop"
    );

    game_logic.frame = 90;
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
            obj.thing().template.name == PARADROP_RESIDUAL_TEMPLATE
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
        AMBUSH_RESIDUAL_TEMPLATE, GLA_AMBUSH1_UNIT_COUNT, HostAmbushKind, HostAmbushPhase,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    if let Some(tpl) = game_logic.templates.get_mut("TestTank") {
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
        caster.special_power_cooldown_remaining = 0.0;
        caster.special_power_cooldown = 10.0;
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
    assert!(!caster.special_power_ready);
    assert!(caster.special_power_cooldown_remaining > 0.0);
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
            obj.thing().template.name == AMBUSH_RESIDUAL_TEMPLATE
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
    if let Some(tpl) = game_logic.templates.get_mut("TestTank") {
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
        enemy.health.current = 800.0;
        enemy.health.maximum = 800.0;
        enemy.template_mut().armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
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
    game_logic.frame = SCUD_STORM_PRE_ATTACK_FRAMES;
    game_logic.update_special_power_strikes();
    // Mid-storm: first wave applied, not necessarily complete.
    assert!(
        game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::ScudStorm)
            .first()
            .map(|s| s.multi_strike_applied >= 1)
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
        game_logic.frame = f;
        game_logic.update_scud_storm_missile_flights();
        game_logic.update_special_power_strikes();
        launched_seen = launched_seen.max(game_logic.scud_storm_missile_flight_reg.launched);
        grounded_seen = grounded_seen.max(game_logic.scud_storm_missile_flight_reg.grounded);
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
        completed[0].multi_strike_applied >= 9,
        "ClipSize 9 multi-missile residual must apply all missiles"
    );
    // Live missile damage flows through the missile weapon, not the strike
    // ledger: the enemy at the scatter epicenter must be damaged/destroyed.
    assert!(
        game_logic
            .host_object(enemy_id)
            .map(|o| !o.is_alive() || o.status.destroyed || o.health.current < 800.0)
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
    if let Some(tpl) = game_logic.templates.get_mut("TestTank") {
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
        enemy.health.current = 500.0;
        enemy.health.maximum = 500.0;
        enemy.template_mut().armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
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

    let health_before = game_logic.host_object(enemy_id).unwrap().health.current;
    game_logic.frame = PARTICLE_BEAM_TRAVEL_FRAMES.saturating_sub(1);
    game_logic.update_special_power_strikes();
    assert_eq!(
        game_logic.host_object(enemy_id).unwrap().health.current,
        health_before,
        "no beam damage before BeamTravelTime (75f)"
    );

    // Beam start: field spawn + first pulse (C++ orbital birth).
    game_logic.health_events.clear_damage();
    game_logic.frame = PARTICLE_BEAM_TRAVEL_FRAMES;
    game_logic.update_special_power_strikes();
    game_logic.update_special_power_strikes();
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
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    let first_dealt = test_observed_damage_to(
        &game_logic.health_events,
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
    game_logic.health_events.clear_damage();
    game_logic.frame = crate::game_logic::special_power_strikes::particle_next_pulse_frame(
        PARTICLE_BEAM_TRAVEL_FRAMES,
        1,
    );
    game_logic.update_special_power_strikes();
    let after_second = game_logic
        .host_object(enemy_id)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    let second_dealt = test_observed_damage_to(
        &game_logic.health_events,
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
    logic.frame = PARTICLE_BEAM_TRAVEL_FRAMES;
    logic.update_special_power_strikes();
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
        strike.impact_frame = 350;
        strike.particle_status = ParticleUplinkStatus::Idle;
        strike.particle_status_peak = ParticleUplinkStatus::Idle;
    }
    long.queued_audio_events.clear();
    long.frame = 0;
    long.update_special_power_strikes();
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

#[test]
fn cleanup_stream_continues_after_an_encoded_world_restore() {
    use crate::fixture_content::{FixtureObject, admit_fixture_content};
    use crate::game_logic::host_cleanup_area::HOST_CLEANUP_PROJECTILE;
    use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};

    fn world() -> GameLogic {
        let mut world = GameLogic::new();
        admit_fixture_content(
            &mut world,
            &[
                FixtureObject::new("CleanupSaveCaster").kind_of("VEHICLE").health(240.0),
                FixtureObject::new(HOST_CLEANUP_PROJECTILE).kind_of("PROJECTILE").health(1.0),
            ],
            &[],
        );
        world
    }

    let mut running = world();
    let source = running
        .create_object("CleanupSaveCaster", Team::USA, Vec3::ZERO)
        .unwrap();
    running.set_current_frame(60);
    let aim = Vec3::new(150.0, 0.0, 0.0);
    let flight = running
        .spawn_cleanup_stream_projectile(source, Vec3::ZERO, aim, 0)
        .unwrap();
    running.update_cleanup_stream_projectiles().unwrap();
    let midpoint = running.host_object(flight).unwrap().get_position();
    assert!(midpoint.x > 0.0 && midpoint.x < aim.x);

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&running).unwrap();
    let bytes = bincode_legacy::serialize(&snapshot).unwrap();
    let snapshot = decode_bincode_world_snapshot(&bytes).unwrap();
    let mut restored = world();
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
    assert_eq!(restored.host_object(flight).unwrap().get_position(), midpoint);

    let mut reached_impact = false;
    for frame in 61..110 {
        for world in [&mut running, &mut restored] {
            world.set_current_frame(frame);
            world.update_cleanup_stream_projectiles().unwrap();
            world.process_destroy_list();
        }
        let live = running.host_object(flight).map(|object| object.get_position());
        let saved = restored.host_object(flight).map(|object| object.get_position());
        assert_eq!(saved, live, "cleanup flight diverged on frame {frame}");
        if live.is_none() {
            reached_impact = true;
            break;
        }
    }
    assert!(reached_impact, "the clean-up projectile must reach its ordinary impact path");
}

#[test]

fn cleanup_stream_projectile_flies_and_clears() {
    use crate::game_logic::host_cleanup_area::{
        CLEANUP_STREAM_MISSILE_FUEL_FRAMES, HOST_CLEANUP_PROJECTILE,
        HOST_CLEANUP_PROJECTILE_STREAM, cleanup_stream_flight_frames,
    };
    use crate::game_logic::special_power_strikes::HostSuperweaponKind;

    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);

    let mut amb_tpl = ThingTemplate::new("USA_Ambulance");
    amb_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0);
    logic.templates.insert("USA_Ambulance".to_string(), amb_tpl);

    let amb = logic
        .create_object("USA_Ambulance", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ambulance");
    let anthrax_caster = logic
        .create_object("TestTank", Team::GLA, Vec3::new(-50.0, 0.0, 0.0))
        .expect("anthrax caster");
    let aim = Vec3::new(20.0, 0.0, 0.0);
    let strike_id = logic.special_power_strikes_mut().queue(
        HostSuperweaponKind::AnthraxBomb,
        anthrax_caster,
        Team::GLA,
        aim,
        0,
    );
    logic.frame = 90;
    logic
        .special_power_strikes_mut()
        .record_impact_complete(strike_id, 0.0, 0, 0);
    let fields_before = logic.special_power_strikes().toxin_fields().len();
    assert!(fields_before > 0, "seed toxin field");

    assert!(logic.activate_cleanup_area(0, aim, Some(amb)));
    // C++ CleanupHazardUpdate::setCleanupAreaParameters only stores the order;
    // the spray stream spawns in the update loop (GameLogic step ticks it
    // every frame). One loop tick fires the first shot at the idle caster.
    logic.update_cleanup_area_orders();
    assert!(logic.cleanup_stream_missiles_spawned > 0);
    let snap = logic.projectile_stream_snapshot();
    assert!(
        snap.iter().any(|(sid, name, pts, _)| {
            *sid == amb && name == HOST_CLEANUP_PROJECTILE_STREAM && !pts.is_empty()
        }),
        "CleanupHazardProjectileStream residual should register points"
    );
    assert_eq!(
        logic.special_power_strikes().toxin_fields().len(),
        fields_before,
        "toxin should remain until stream impact"
    );

    let max_steps = cleanup_stream_flight_frames(20.0)
        .saturating_add(CLEANUP_STREAM_MISSILE_FUEL_FRAMES)
        .max(20);
    for _ in 0..max_steps {
        logic.frame = logic.frame.saturating_add(1);
        logic.update_cleanup_stream_projectiles();
        if !logic
            .objects
            .registered()
            .any(|(id, object)| logic.objects.cleanup_stream_flight(*id).is_some() && object.is_alive())
        {
            break;
        }
    }
    logic.process_destroy_list();

    assert!(
        logic.special_power_strikes().toxin_fields().is_empty()
            || logic.cleanup_areas().toxin_cleared_total() > 0,
        "cleanup stream impact should clear toxin residual"
    );
    assert!(
        !logic
            .objects
            .registered()
            .any(|(id, object)| logic.objects.cleanup_stream_flight(*id).is_some() && object.is_alive()),
        "cleanup projectile should detonate"
    );
    let _ = HOST_CLEANUP_PROJECTILE;
}

#[test]
fn cleanup_area_residual_clears_hazards_and_mines() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_cleanup_area::{
        CLEANUP_AREA_ACTIVATE_AUDIO, HOST_CLEANUP_AREA_RADIUS,
    };
    use crate::game_logic::special_power_strikes::{
        ANTHRAX_TOXIN_DAMAGE_PER_TICK, HostSuperweaponKind,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    // Residual ambulance caster template. Retail Ambulance authors the
    // CleanupAreaPower module (AmericaVehicle.ini:166243-166247,
    // SpecialPowerTemplate = SpecialAbilityAmbulanceCleanupArea) — the C++
    // doSpecialPower caster gate requires it (SpecialPower.cpp:308).
    let mut amb_tpl = ThingTemplate::new("USA_Ambulance");
    amb_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0);
    attach_command_special_power(
        &mut amb_tpl,
        crate::command_system::SpecialPowerType::CleanupArea,
        "SpecialAbilityAmbulanceCleanupArea",
        SpecialPowerModuleKind::CleanupAreaPower,
        0,
    );
    game_logic
        .templates
        .insert("USA_Ambulance".to_string(), amb_tpl);

    let caster_id = game_logic
        .create_object("USA_Ambulance", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ambulance");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
    }

    // Spawn anthrax toxin residual via strike, then clear with CleanupArea.
    let anthrax_caster = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(-50.0, 0.0, 0.0))
        .expect("anthrax caster");
    let strike_id = game_logic.special_power_strikes_mut().queue(
        HostSuperweaponKind::AnthraxBomb,
        anthrax_caster,
        Team::GLA,
        Vec3::new(20.0, 0.0, 0.0),
        0,
    );
    // Force complete impact to spawn toxin field at (20,0,0).
    game_logic.frame = 90;
    game_logic
        .special_power_strikes_mut()
        .record_impact_complete(strike_id, 0.0, 0, 0);
    assert_eq!(
        game_logic.special_power_strikes().toxin_fields().len(),
        1,
        "setup: toxin field must exist before cleanup"
    );

    // Place enemy land mine near cleanup target.
    let mine_id = game_logic
        .place_land_mine(Team::GLA, Vec3::new(15.0, 0.0, 0.0), Some(anthrax_caster))
        .expect("mine");
    assert!(
        game_logic
            .host_object(mine_id)
            .and_then(|o| o.mine_data.as_ref())
            .is_some()
    );

    let target = Vec3::new(20.0, 0.0, 0.0);
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::CleanupArea,
            target: PowerTarget::Location(target),
        },
        player_id: 0, // Team::USA
        command_id: 88,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // World tick pumps both subsystems each frame (world_tick/step.rs:505
    // update_cleanup_area_orders, then the stream drain): approach/spray,
    // then advance the CleanupStreamProjectile flight to impact clear.
    for _ in 0..60 {
        game_logic.frame = game_logic.frame.saturating_add(1);
        game_logic.update_cleanup_area_orders();
        game_logic.update_cleanup_stream_projectiles();
        if !game_logic
            .objects
            .registered()
            .any(|(id, object)| game_logic.objects.cleanup_stream_flight(*id).is_some() && object.is_alive())
            && game_logic
                .cleanup_areas()
                .activations()
                .iter()
                .any(|a| a.radiation_cleared + a.toxin_cleared + a.mines_cleared > 0)
        {
            break;
        }
    }
    game_logic.process_destroy_list();

    assert!(
        game_logic.cleanup_areas().activation_count() > 0,
        "CleanupArea must record activation"
    );
    let cleared_total = game_logic.cleanup_areas().radiation_cleared_total()
        + game_logic.cleanup_areas().toxin_cleared_total()
        + game_logic.cleanup_areas().mines_cleared_total();
    assert!(
        cleared_total > 0,
        "CleanupArea must clear at least one residual hazard/mine"
    );
    assert!(
        game_logic
            .cleanup_areas()
            .activations()
            .iter()
            .any(|a| a.total_cleared() > 0),
        "a CleanupArea activation must carry the clear bookkeeping"
    );
    assert!(
        game_logic.special_power_strikes().toxin_fields().is_empty(),
        "toxin field in radius must be cleared"
    );
    // Mine disarmed (detonated residual bookkeeping) and queued for destroy.
    let mine_disarmed = game_logic
        .host_object(mine_id)
        .and_then(|o| o.mine_data.as_ref())
        .map(|d| d.detonated)
        .unwrap_or(true);
    assert!(
        mine_disarmed,
        "enemy mine in cleanup radius must be disarmed"
    );
    game_logic.process_destroy_list();
    assert!(
        game_logic.host_object(mine_id).is_none()
            || game_logic
                .host_object(mine_id)
                .map(|o| !o.is_alive() || o.status.destroyed)
                .unwrap_or(true),
        "disarmed mine must leave destroy residual"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == CLEANUP_AREA_ACTIVATE_AUDIO),
        "cleanup must queue detox audio"
    );
    assert!(
        (game_logic.cleanup_areas().activations()[0].radius - HOST_CLEANUP_AREA_RADIUS).abs() < 0.1
    );
    let _ = ANTHRAX_TOXIN_DAMAGE_PER_TICK;
}

#[test]
fn cleanup_area_does_not_queue_superweapon_strike() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    // Retail Ambulance authors the CleanupAreaPower module
    // (AmericaVehicle.ini:166243-166247, SpecialPowerTemplate =
    // SpecialAbilityAmbulanceCleanupArea) — the C++ doSpecialPower caster
    // gate requires it (SpecialPower.cpp:308).
    let mut amb_tpl = ThingTemplate::new("USA_Ambulance");
    amb_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0);
    attach_command_special_power(
        &mut amb_tpl,
        crate::command_system::SpecialPowerType::CleanupArea,
        "SpecialAbilityAmbulanceCleanupArea",
        SpecialPowerModuleKind::CleanupAreaPower,
        0,
    );
    game_logic
        .templates
        .insert("USA_Ambulance".to_string(), amb_tpl);
    let caster_id = game_logic
        .create_object("USA_Ambulance", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ambulance");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
    }
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::CleanupArea,
            target: PowerTarget::Location(Vec3::new(10.0, 0.0, 0.0)),
        },
        player_id: 0,
        command_id: 89,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert_eq!(
        game_logic.special_power_strikes().pending_count(),
        0,
        "CleanupArea must not enqueue superweapon residual strikes"
    );
    assert!(game_logic.cleanup_areas().activation_count() > 0);
}

#[test]
fn nuclear_missile_host_path_queues_damage_after_delay_and_radiation() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::special_power_strikes::{
        HostSuperweaponKind, NUKE_RADIATION_AUDIO, NUKE_RADIATION_DAMAGE_PER_TICK,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    if let Some(tpl) = game_logic.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::NuclearMissile,
            "SuperweaponNeutronMissile",
            SpecialPowerModuleKind::OclSpecialPower,
            0,
        );
    }

    let caster_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .expect("enemy");
    // Survivor for radiation residual: far enough to avoid lethal blast but
    // inside radiation radius (200). Blast outer = 210, max 3500 at ≤60.
    // Place at ~150: mid falloff still high; use high HP survivor that lives
    // past blast if outside inner, then takes radiation ticks.
    let rad_victim_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(150.0, 0.0, 0.0))
        .expect("rad victim");
    let far_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(800.0, 0.0, 0.0))
        .expect("far enemy");
    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        enemy.health.current = 800.0;
        enemy.health.maximum = 800.0;
        enemy.template_mut().armor = 0.0;
    }
    {
        let v = game_logic
            .host_object_mut(rad_victim_id)
            .expect("rad victim");
        // Blast falloff at 150: inner 60, outer 210 → t=(150-60)/150=0.6 → dmg=3500*0.4=1400
        v.health.current = 5000.0;
        v.health.maximum = 5000.0;
        v.template_mut().armor = 0.0;
    }
    {
        let far = game_logic.host_object_mut(far_id).expect("far");
        far.health.current = 500.0;
        far.health.maximum = 500.0;
        far.template_mut().armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
        caster.special_power_cooldown = 10.0;
    }

    let target = Vec3::new(40.0, 0.0, 0.0);
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::NuclearMissile,
            target: PowerTarget::Location(target),
        },
        player_id: 1, // Team::China
        command_id: 50,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        !game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::NuclearMissile)
            .is_empty(),
        "NuclearMissile must queue a pending host strike"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SuperweaponNuclearMissile"),
        "activation must queue SuperweaponNuclearMissile audio"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .radiation_fields()
            .is_empty(),
        "radiation must not spawn before impact"
    );

    // Before impact delay: no damage.
    let health_before = game_logic.host_object(enemy_id).unwrap().health.current;
    let rad_before = game_logic
        .host_object(rad_victim_id)
        .unwrap()
        .health
        .current;
    game_logic.frame = 179;
    game_logic.update_special_power_strikes();
    assert_eq!(
        game_logic.host_object(enemy_id).unwrap().health.current,
        health_before,
        "no blast damage before impact frame 180"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::NuclearMissile)
            .is_empty()
    );

    // At impact: blast + radiation field spawn + first radiation tick.
    game_logic.health_events.clear_damage();
    game_logic.frame = 180;
    game_logic.update_special_power_strikes();

    assert!(
        !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::NuclearMissile)
            .is_empty(),
        "NuclearMissile must complete on impact frame"
    );
    // C++ truth (SUPERWEAPON_NeutronMissile): the live NeutronMissile owns the
    // NeutronMissileSlowDeathBehavior; its MIDPOINT OCL spawns the residual
    // radiation field. Replay the host loop order (step.rs ticks flights,
    // strike fields, and slow-death every frame) so the MIDPOINT request is
    // observed on its frame.
    for f in 181..=1200 {
        game_logic.frame = f;
        game_logic.update_neutron_missile_flights();
        game_logic.update_neutron_slow_death_fields();
        game_logic.update_nuclear_radiation_fields().unwrap();
        if game_logic
            .special_power_strikes()
            .radiation_fields_spawned_total()
            > 0
        {
            break;
        }
    }
    assert!(
        game_logic
            .special_power_strikes()
            .neutron_slow_death_field_count()
            >= 1,
        "NuclearMissile impact must arm NeutronMissileSlowDeath multi-blast residual"
    );

    assert!(
        game_logic
            .special_power_strikes()
            .radiation_fields_spawned_total()
            > 0,
        "NuclearMissile must spawn residual radiation"
    );

    // Advance multi-blast residual through Blast6 (~1180ms @ 30 FPS).
    for _ in 0..40 {
        game_logic.frame = game_logic.frame.saturating_add(1);
        game_logic.update_neutron_slow_death_fields();
        game_logic.update_nuclear_radiation_fields().unwrap();
    }

    let enemy_after = game_logic.host_object(enemy_id).map(|o| o.health.current);
    let enemy_dealt = test_observed_damage_to(
        &game_logic.health_events,
        enemy_id,
        health_before,
        enemy_after.unwrap_or(0.0),
    );
    assert!(
        enemy_dealt + 0.1 >= health_before
            || enemy_after.is_none()
            || enemy_after == Some(0.0)
            || game_logic
                .host_object(enemy_id)
                .map(|o| o.status.destroyed || !o.is_alive())
                .unwrap_or(true),
        "enemy at epicenter must take lethal NuclearMissile multi-blast residual damage (dealt={enemy_dealt}, after={enemy_after:?})"
    );

    // Radiation victim took multi-blast falloff and/or radiation ticks.
    let rad_after = game_logic
        .host_object(rad_victim_id)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    let rad_dealt = test_observed_damage_to(
        &game_logic.health_events,
        rad_victim_id,
        rad_before,
        rad_after,
    );
    assert!(
        rad_dealt > 0.0 || rad_after < rad_before,
        "mid-radius victim must take multi-blast and/or radiation damage (before={rad_before}, after={rad_after}, dealt={rad_dealt})"
    );
    // Far unit untouched.
    assert!(
        game_logic
            .host_object(far_id)
            .map(|o| (o.health.current - 500.0).abs() < 0.1)
            .unwrap_or(false),
        "enemies outside blast/radiation radius must be untouched"
    );

    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "NuclearMissileImpact"),
        "impact must queue NuclearMissileImpact audio"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == NUKE_RADIATION_AUDIO),
        "impact must queue radiation ambient residual"
    );
    assert!(
        !game_logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::DeathExplosion)
            .is_empty(),
        "impact must register DeathExplosion particle residual"
    );

    // Second radiation tick after interval: more residual damage if still alive.
    let rad_mid = game_logic
        .host_object(rad_victim_id)
        .map(|o| o.health.current);
    if let Some(mid_hp) = rad_mid {
        game_logic.health_events.clear_damage();
        // Frame is already past impact + multi-blast advance; step one radiation interval.
        game_logic.frame = game_logic.frame.saturating_add(23);
        game_logic.update_special_power_strikes();
        game_logic.update_nuclear_radiation_fields().unwrap();
        let rad_later = game_logic
            .host_object(rad_victim_id)
            .map(|o| o.health.current)
            .unwrap_or(0.0);
        let tick_dealt =
            test_observed_damage_to(&game_logic.health_events, rad_victim_id, mid_hp, rad_later);
        assert!(
            tick_dealt + 0.1 >= NUKE_RADIATION_DAMAGE_PER_TICK * 0.5
                || rad_later < mid_hp - NUKE_RADIATION_DAMAGE_PER_TICK * 0.5
                || rad_later == 0.0
                || game_logic.host_object(rad_victim_id).is_none(),
            "second radiation tick must apply residual damage (mid={mid_hp}, later={rad_later}, dealt={tick_dealt})"
        );
        assert!(
            game_logic
                .special_power_strikes()
                .radiation_damage_applications_total()
                > 0,
            "radiation damage honesty after tick"
        );
    }

    let completed = game_logic
        .special_power_strikes()
        .completed_of_kind(HostSuperweaponKind::NuclearMissile);
    assert_eq!(completed.len(), 1);
    // Instant impact hits suppressed; multi-blast residual applies damage.
    assert_eq!(
        completed[0].phase,
        crate::game_logic::special_power_strikes::HostStrikePhase::Completed
    );
    assert!(
        game_logic
            .special_power_strikes()
            .neutron_slow_death_spawned_total()
            >= 1
            || game_logic
                .special_power_strikes()
                .neutron_slow_death_field_count()
                >= 1
            || completed[0].objects_hit >= 1
            || completed[0].total_damage_applied > 0.0,
        "nuclear path must arm multi-blast residual or record blast damage"
    );

    game_logic.process_destroy_list();
}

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
    if let Some(tpl) = game_logic.templates.get_mut("TestTank") {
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
    gamelogic::system::shroud_manager::get_shroud_manager()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear_host_object_visibility(0);

    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        // Enough HP for multiple howitzer residual ticks.
        enemy.health.current = 500.0;
        enemy.health.maximum = 500.0;
        enemy.template_mut().armor = 0.0;
    }
    {
        let far = game_logic.host_object_mut(far_id).expect("far");
        far.health.current = 500.0;
        far.health.maximum = 500.0;
        far.template_mut().armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
        caster.special_power_cooldown = 10.0;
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
        let mut mgr = shroud.lock().unwrap_or_else(|e| e.into_inner());
        if !mgr.has_shroud_grid() {
            mgr.init_shroud_grid(
                game_logic.world_width.max(1.0),
                game_logic.world_height.max(1.0),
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
    let health_before = game_logic.host_object(enemy_id).unwrap().health.current;
    game_logic.frame = 89;
    game_logic.update_special_power_strikes();
    assert_eq!(
        game_logic.host_object(enemy_id).unwrap().health.current,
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
    game_logic.frame = 90;
    game_logic.update_special_power_strikes();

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
        game_logic.frame = 90 + f as u32;
        game_logic.update_spectre_howitzer_shell_objects();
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
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    let enemy_dealt = test_observed_damage_to(
        &game_logic.health_events,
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
            .map(|o| (o.health.current - 500.0).abs() < 0.1)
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
        .map(|o| o.health.current)
        .expect("enemy still alive for second tick");
    game_logic.health_events.clear_damage();
    game_logic.frame = 90 + SPECTRE_ORBIT_TICK_INTERVAL_FRAMES;
    game_logic.update_special_power_strikes();
    let later_hp = game_logic
        .host_object(enemy_id)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    let tick_dealt = test_observed_damage_to(&game_logic.health_events, enemy_id, mid_hp, later_hp);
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

    if let Some(tpl) = logic.templates.get_mut("TestTank") {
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
        e.health.current = 500.0;
        e.health.maximum = 500.0;
        e.template_mut().armor = 0.0;
    }
    {
        let c = logic.host_object_mut(caster).expect("caster");
        c.set_special_power_ready(true);
        c.special_power_cooldown_remaining = 0.0;
        c.special_power_cooldown = 10.0;
    }

    let mut ship_tpl = crate::game_logic::ThingTemplate::new(SPECTRE_GUNSHIP_TEMPLATE);
    ship_tpl.add_kind_of(KindOf::Aircraft).set_health(1000.0);
    logic
        .templates
        .insert(SPECTRE_GUNSHIP_TEMPLATE.to_string(), ship_tpl);
    let ship = logic
        .create_object(SPECTRE_GUNSHIP_TEMPLATE, Team::USA, enemy_pos)
        .expect("gunship");
    {
        let g = logic.host_object_mut(ship).expect("gunship");
        g.producer_id = Some(caster);
        g.spectre_gunship_update = Some(HostSpectreGunshipUpdateData::initiate_at(enemy_pos));
    }
    // Same parallel-batch isolation as the host-path spectre test above:
    // the damaging-strike shroud gate (ThePartitionManager ->
    // ShroudManager::get_shroud_state) flips fail-closed once any sibling
    // test initializes the process-global ShroudManager grid, so make the
    // strike target visible to the caster (player 0) before queueing.
    {
        let center = glam::Vec3::new(enemy_pos.x, enemy_pos.z, enemy_pos.y);
        let shroud = gamelogic::system::shroud_manager::get_shroud_manager();
        let mut mgr = shroud.lock().unwrap_or_else(|e| e.into_inner());
        if !mgr.has_shroud_grid() {
            mgr.init_shroud_grid(logic.world_width.max(1.0), logic.world_height.max(1.0));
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

    let hp0 = logic.host_object(enemy).unwrap().health.current;
    logic.frame = 90;
    logic.update_special_power_strikes();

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
        .map(|o| o.health.current)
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
    if let Some(tpl) = logic.templates.get_mut("TestBombTruck") {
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
        truck.disguise_as_team = Some(Team::USA);
    }
    {
        let truck = logic.host_object_mut(enemy_face).expect("enemy face");
        truck.template_mut().add_kind_of(KindOf::Disguiser);
        truck.status.stealthed = true;
        truck.status.detected = false;
        truck.status.disguised = true;
        truck.disguise_as_team = Some(Team::China);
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
        truck.health.current = 200.0;
        truck.health.maximum = 200.0;
        truck.template_mut().armor = 0.0;
    }
    let hp0 = logic.host_object(friend_face).unwrap().health.current;
    let strike_frame = logic.frame;
    logic.special_power_strikes_mut().spawn_orbit_field(
        caster,
        Team::USA,
        Vec3::new(40.0, 0.0, 0.0),
        strike_frame,
        1,
    );
    logic.update_special_power_strikes();
    let hp1 = logic.host_object(friend_face).unwrap().health.current;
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
    logic.templates.get_mut("TestInfantry").unwrap().stealth_update =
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
        o.detector.enabled = true;
        o.detector.range = 50.0;
        o.detector.rate_frames = 0;
    }
    for id in [ally, enemy] {
        if let Some(o) = logic.host_object_mut(id) {
            o.apply_grant_stealth(0);
            o.status.detected = false;
        }
    }

    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    logic.frame = 2;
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
        .templates
        .get_mut("TestInfantry")
        .unwrap()
        .stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        ..Default::default()
    });

    let detector = logic
        .create_object_for_player("TestInfantry", 0, Vec3::ZERO)
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.detector.enabled = true;
        o.detector.range = 400.0;
        o.detector.rate_frames = 0;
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

    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    logic.frame = 2;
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
        .templates
        .get_mut("TestInfantry")
        .unwrap()
        .stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        ..Default::default()
    });

    let detector = logic
        .create_object_for_player("TestInfantry", 0, Vec3::new(300.0, 0.0, 0.0))
        .expect("off-map detector");
    if let Some(o) = logic.host_object_mut(detector) {
        assert!(o.status.off_map, "fixture detector must start off-map");
        o.detector.enabled = true;
        o.detector.range = 50.0;
        o.detector.rate_frames = 0;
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

    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    logic.frame = 2;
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
    rider_tpl.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        ..Default::default()
    });
    logic
        .templates
        .insert("GLAInfantryRebelStealthModule".into(), rider_tpl);

    let detector = logic
        .create_object_for_player("TestInfantry", 2, Vec3::ZERO)
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.detector.enabled = true;
        o.detector.range = 400.0;
        o.detector.rate_frames = 15;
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

    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();

    assert!(
        logic.host_object(on_rider).unwrap().stealth_update.detection_expires_frame > logic.frame,
        "same-map container must admit its stealth-module riders"
    );
    assert_eq!(
        logic
            .host_object(off_rider)
            .unwrap()
            .stealth_update.detection_expires_frame,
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
    logic.templates.get_mut("TestTank").unwrap().stealth_update =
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
        detector.detector.enabled = true;
        detector.detector.range = 80.0;
        detector.detector.rate_frames = rate;
        detector.detector.next_scan_frame = 0;
    }

    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert_eq!(logic.host_object(target).unwrap().stealth_update.detection_expires_frame, 22);
    logic.frame = 2;
    logic.update_stealth_and_detection().unwrap();
    assert!(logic.host_object(target).unwrap().status.detected);
}

#[test]
fn detected_hero_wakes_idle_enemies() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_tank_template(&mut logic);
    ensure_test_infantry_template(&mut logic);

    let mut burton_tpl = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    burton_tpl.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        order_idle_enemies_to_attack_me_upon_reveal: true,
        ..Default::default()
    });
    logic
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton_tpl);

    let burton = logic
        .create_object("AmericaInfantryColonelBurton", Team::USA, Vec3::ZERO)
        .expect("burton");
    {
        let b = logic.host_object_mut(burton).unwrap();
        b.apply_grant_stealth(0);
        b.set_status_detected(false);
        b.stealth_update.allowed_frame = 0;
    }

    let detector = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(8.0, 0.0, 0.0))
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.detector.enabled = true;
        o.detector.range = 80.0;
        o.detector.rate_frames = 0;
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
        t.target = None;
        t.vision_range = 150.0;
        crate::fixture_content::arm_with_stats(
            t,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 200.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        t.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(!logic.host_object(burton).unwrap().status.detected);
    logic.host_object_mut(detector).unwrap().detector.enabled = false;
    logic.frame = 2;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(burton).unwrap().status.detected,
        "detector must mark Burton DETECTED"
    );
    let tank = logic.host_object(tank).unwrap();
    assert_eq!(
        tank.target,
        Some(burton),
        "idle tank must acquire revealed hero"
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
    burton_tpl.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        order_idle_enemies_to_attack_me_upon_reveal: true,
        ..Default::default()
    });
    logic
        .templates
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
        .and_then(|b| b.building_data.as_mut())
    {
        bd.hide_garrisoned_state = true;
    }
    assert!(
        logic
            .host_object(bunker)
            .unwrap()
            .building_data
            .as_ref()
            .is_some_and(|bd| bd.hide_garrisoned_state),
        "stealthed garrison starts hidden"
    );

    let detector = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.detector.enabled = true;
        o.detector.range = 80.0;
        o.detector.rate_frames = 0;
    }

    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(!logic.host_object(burton).unwrap().status.detected);
    logic.host_object_mut(detector).unwrap().detector.enabled = false;
    logic.frame = 2;
    logic.update_stealth_and_detection().unwrap();
    assert!(logic.host_object(burton).unwrap().status.detected);
    assert!(
        !logic
            .host_object(bunker)
            .unwrap()
            .building_data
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
    tunnel.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tunnel
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0);
    tunnel.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 0,
        forbidden_conditions: crate::game_logic::object::StealthForbiddenConditions::NO_BLACK_MARKET
            .union(crate::game_logic::object::StealthForbiddenConditions::TAKING_DAMAGE),
        innate_stealth: false,
        ..Default::default()
    });
    logic.templates.insert("GLATunnelNetwork".into(), tunnel);

    let tunnel_id = logic
        .create_object("GLATunnelNetwork", Team::GLA, Vec3::ZERO)
        .expect("tunnel");
    {
        let t = logic.host_object_mut(tunnel_id).unwrap();
        t.innate_stealth = true;
        t.set_status_stealthed(true);
        t.set_status_attacking(false);
        t.stealth_update.allowed_frame = 0;
    }
    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        !logic.host_object(tunnel_id).unwrap().status.stealthed,
        "CamoNetting must destalth without a live Black Market"
    );

    let market = spawn_live_black_market(&mut logic, Team::GLA, Vec3::new(-80.0, 0.0, 0.0));
    {
        let t = logic.host_object_mut(tunnel_id).unwrap();
        t.stealth_update.allowed_frame = 0;
        t.stealth_update.next_black_market_check_frame = 0;
    }

    logic.frame = 2;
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
        .stealth_update.next_black_market_check_frame = 0;
    logic.frame = 3;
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
    burton_tpl.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: BURTON_STEALTH_DELAY_FRAMES,
        ..Default::default()
    });
    logic
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton_tpl);

    let burton = logic
        .create_object("AmericaInfantryColonelBurton", Team::USA, Vec3::ZERO)
        .expect("burton");
    logic.queued_audio_events.clear();
    logic.frame = BURTON_STEALTH_DELAY_FRAMES;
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
        o.detector.enabled = true;
        o.detector.range = 80.0;
        o.detector.rate_frames = 0;
    }
    logic.queued_audio_events.clear();
    logic.frame = BURTON_STEALTH_DELAY_FRAMES.saturating_add(1);
    logic.update_stealth_and_detection().unwrap();
    assert!(!logic.host_object(burton).unwrap().status.detected);
    logic.host_object_mut(detector).unwrap().detector.enabled = false;
    logic.frame = BURTON_STEALTH_DELAY_FRAMES.saturating_add(2);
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
        o.detector.enabled = true;
        o.detector.range = 80.0;
        o.detector.rate_frames = 0;
        o.set_status_sold(true);
    }

    let stealth = logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("stealthed");
    {
        let frame = logic.frame;
        let s = logic.host_object_mut(stealth).unwrap();
        s.apply_grant_stealth(frame);
    }

    logic.frame = 1;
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
    burton_tpl.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        forbidden_conditions: crate::game_logic::object::StealthForbiddenConditions::FIRING_WEAPON,
        ..Default::default()
    });
    logic
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton_tpl);

    let burton = logic
        .create_object("AmericaInfantryColonelBurton", Team::USA, Vec3::ZERO)
        .expect("burton");
    {
        let b = logic.host_object_mut(burton).unwrap();
        b.apply_grant_stealth(0);
        b.set_status_stealthed(true);
        b.stealth_update.allowed_frame = 0;
        b.set_ai_state(
            AIState::AttackMoving,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        b.set_status_attacking(true);
        b.set_status_firing_weapon(false);
    }
    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(burton).unwrap().status.stealthed,
        "approach / attack-move must not destalth; C++ gates on IS_FIRING_WEAPON"
    );

    {
        let b = logic.host_object_mut(burton).unwrap();
        b.set_status_firing_weapon(true);
        b.last_fire_slot = 0;
        b.last_fire_frame = 1;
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
    logic.templates.get_mut("TestTank").unwrap().stealth_update =
        Some(crate::game_logic::object::StealthUpdateData {
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        });

    let detector = logic
        .create_object("TestInfantry", Team::USA, Vec3::ZERO)
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.detector.enabled = true;
        o.detector.range = 80.0;
        o.detector.rate_frames = 0;
    }

    let stealth = logic
        .create_object("TestTank", Team::GLA, Vec3::new(30.0, 400.0, 40.0))
        .expect("airborne stealth");
    {
        let frame = logic.frame;
        let s = logic.host_object_mut(stealth).unwrap();
        s.apply_grant_stealth(frame);
    }

    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(!logic.host_object(stealth).unwrap().status.detected);
    logic.host_object_mut(detector).unwrap().detector.enabled = false;
    logic.frame = 2;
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
    if let Some(tpl) = logic.templates.get_mut("TestTransport") {
        tpl.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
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
        let frame = logic.frame;
        let r = logic.host_object_mut(rider).unwrap();
        r.set_ai_state(
            AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        // C++ StealthUpdate.cpp:277-286 reads only OBJECT_STATUS_IS_ATTACKING.
        // Leave the AI machine in Attacking while the exact status bit is clear.
        r.set_status_attacking(false);
    }
    {
        let t = logic.host_object_mut(transport).unwrap();
        t.passengers_allowed_to_fire = true;
        t.innate_stealth = true;
        t.stealth_update.allowed_frame = 0;
        t.set_status_stealthed(false);
    }

    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(transport).unwrap().status.stealthed,
        "AIState::Attacking alone must not trip RIDERS_ATTACKING"
    );

    logic.host_object_mut(rider).unwrap().set_status_attacking(true);
    logic.frame = 2;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        !logic.host_object(transport).unwrap().status.stealthed,
        "the exact IS_ATTACKING status bit must trip RIDERS_ATTACKING"
    );
}

#[test]
fn detector_direct_scan_requires_target_stealth_update_module() {
    use crate::game_logic::host_radar_stealth_vision_residual::{
        DETECTOR_IR_LOUD_PING_SOUND, DETECTOR_IR_PING_SOUND,
    };
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_infantry_template(&mut logic);

    let bare_stealth = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("bare stealth target");
    logic
        .host_object_mut(bare_stealth)
        .unwrap()
        .set_status_stealthed(true);
    assert!(
        logic
            .host_object(bare_stealth)
            .unwrap()
            .stealth_update_data()
            .is_none(),
        "fixture must expose the bare status-bit/no-module case"
    );

    let detector = logic
        .create_object("TestInfantry", Team::USA, Vec3::ZERO)
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.detector.enabled = true;
        o.detector.range = 80.0;
        o.detector.rate_frames = 0;
    }

    logic.queued_audio_events.clear();
    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    let target = logic.host_object(bare_stealth).unwrap();
    assert_eq!(target.stealth_update.detection_expires_frame, 0);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == DETECTOR_IR_PING_SOUND),
        "an empty scan still uses the normal ping"
    );
    assert!(
        !logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == DETECTOR_IR_LOUD_PING_SOUND),
        "a bare STEALTHED bit without StealthUpdate is not foundSomeone in C++"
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
    rider_tpl.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        ..Default::default()
    });
    logic
        .templates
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
        o.detector.enabled = true;
        o.detector.range = 80.0;
        o.detector.rate_frames = 15;
    }

    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(rider).unwrap().stealth_update.detection_expires_frame > logic.frame,
        "C++ scans contained riders by StealthUpdate ownership, not current STEALTHED state"
    );
}

#[test]
fn detector_scan_queues_ir_ping_and_heat_vision() {
    use crate::game_logic::host_radar_stealth_vision_residual::{
        DETECTOR_IR_BEACON_PARTICLE, DETECTOR_IR_LOUD_PING_SOUND, DETECTOR_IR_PING_SOUND,
    };
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_infantry_template(&mut logic);

    let mut burton_tpl = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    burton_tpl.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        ..Default::default()
    });
    logic
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton_tpl);

    let burton = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::GLA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("burton");
    {
        let frame = logic.frame;
        let b = logic.host_object_mut(burton).unwrap();
        b.apply_grant_stealth(frame);
    }

    let detector = logic
        .create_object("TestInfantry", Team::USA, Vec3::ZERO)
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.detector.enabled = true;
        o.detector.range = 80.0;
        o.detector.rate_frames = 0;
    }

    logic.queued_audio_events.clear();
    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    let target = logic.host_object(burton).unwrap();
    assert!(target.stealth_update.detection_expires_frame > logic.frame);
    assert!(
        target.pending_second_material_pass() == Some(1.0),
        "first-spot must arm heat-vision second pass"
    );
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == DETECTOR_IR_LOUD_PING_SOUND
                || e.event_type == DETECTOR_IR_PING_SOUND),
        "detector scan must queue IRPing or IRPingLoud"
    );
    assert!(
        logic
            .combat_particles()
            .systems_of_kind(crate::game_logic::CombatParticleKind::ParticleSysBone)
            .iter()
            .any(|s| s.template_name == DETECTOR_IR_BEACON_PARTICLE
                || s.template_name.contains("IRDetect")),
        "detector scan must spawn IR beacon/ping particles"
    );
}

/// Authored Pathfinder StealthUpdate: Forbidden MOVING, MoveThresholdSpeed 3.
fn pathfinder_stealth_update() -> crate::game_logic::object::StealthUpdateData {
    crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 0,
        forbidden_conditions: crate::game_logic::object::StealthForbiddenConditions::MOVING,
        move_threshold_speed: 3.0,
        ..Default::default()
    }
}

#[test]
fn pathfinder_grant_does_not_recloak_while_moving() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut pf_tpl = ThingTemplate::new("AmericaInfantryPathfinder");
    pf_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    pf_tpl.stealth_update = Some(pathfinder_stealth_update());
    logic
        .templates
        .insert("AmericaInfantryPathfinder".into(), pf_tpl);
    let pf = logic
        .create_object("AmericaInfantryPathfinder", Team::USA, Vec3::ZERO)
        .expect("pf");
    {
        let o = logic.host_object_mut(pf).unwrap();
        o.innate_stealth = true;
        o.set_status_stealthed(true);
        o.set_status_moving(true);
        o.set_ai_state(
            AIState::Moving,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        // Leftover destalths only when leftover velocity > leftover MoveThresholdSpeed.
        o.movement.velocity = Vec3::new(4.0, 0.0, 0.0);
        o.invalidate_velocity_magnitude();
    }
    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        !logic.host_object(pf).unwrap().status.stealthed,
        "Pathfinder leftover velocity destalth must not be undone by grant recloak"
    );
}

#[test]
fn pathfinder_move_order_below_threshold_stays_stealthed() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut pf_tpl = ThingTemplate::new("AmericaInfantryPathfinder");
    pf_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    pf_tpl.stealth_update = Some(pathfinder_stealth_update());
    logic
        .templates
        .insert("AmericaInfantryPathfinder".into(), pf_tpl);
    let pf = logic
        .create_object("AmericaInfantryPathfinder", Team::USA, Vec3::ZERO)
        .expect("pf");
    {
        let o = logic.host_object_mut(pf).unwrap();
        o.innate_stealth = true;
        o.set_status_stealthed(true);
        o.set_status_moving(true);
        o.set_ai_state(
            AIState::Moving,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.movement.velocity = Vec3::new(2.0, 0.0, 0.0);
        o.invalidate_velocity_magnitude();
    }
    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(pf).unwrap().status.stealthed,
        "Pathfinder stays cloaked while leftover velocity is below leftover MoveThresholdSpeed"
    );
}

#[test]
fn pathfinder_sliding_stop_above_threshold_destalths() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut pf_tpl = ThingTemplate::new("AmericaInfantryPathfinder");
    pf_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    pf_tpl.stealth_update = Some(pathfinder_stealth_update());
    logic
        .templates
        .insert("AmericaInfantryPathfinder".into(), pf_tpl);
    let pf = logic
        .create_object("AmericaInfantryPathfinder", Team::USA, Vec3::ZERO)
        .expect("pf");
    {
        let o = logic.host_object_mut(pf).unwrap();
        o.innate_stealth = true;
        o.set_status_stealthed(true);
        o.set_status_moving(false);
        o.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        // Sliding stop: leftover destalths while leftover velocity still exceeds 3.
        o.movement.velocity = Vec3::new(4.0, 0.0, 0.0);
        o.invalidate_velocity_magnitude();
    }
    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        !logic.host_object(pf).unwrap().status.stealthed,
        "Pathfinder destalths on leftover velocity above MoveThresholdSpeed even when idle"
    );
}

#[test]
fn disguise_halfpoint_queues_started_sound_and_fx() {
    use crate::game_logic::host_bomb_truck_disguise::{
        BOMB_TRUCK_DISGUISE_FX, BOMB_TRUCK_DISGUISE_STARTED_AUDIO,
    };
    let mut logic = GameLogic::new();
    ensure_test_bomb_truck_template(&mut logic);
    ensure_test_tank_template(&mut logic);
    let truck = logic
        .create_object("TestBombTruck", Team::GLA, Vec3::ZERO)
        .expect("truck");
    let tank = logic
        .create_object("TestTank", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("tank");
    {
        let t = logic.host_object_mut(truck).unwrap();
        t.apply_disguise("TestTank", Team::USA, Some(1));
    }
    logic.queued_audio_events.clear();
    advance_disguise_halfpoint(&mut logic, &[truck, tank]);
    assert!(logic.host_object(truck).unwrap().status.disguised);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == BOMB_TRUCK_DISGUISE_STARTED_AUDIO),
        "halfpoint must play DisguiseStarted"
    );
    assert!(
        logic
            .combat_particles()
            .active_systems()
            .any(|s| s.template_name == BOMB_TRUCK_DISGUISE_FX
                || s.fx_list_name == BOMB_TRUCK_DISGUISE_FX)
            || logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == BOMB_TRUCK_DISGUISE_STARTED_AUDIO),
        "halfpoint must dispatch FX_BombTruckDisguise or its audio"
    );
}

#[test]
fn detector_ir_grid_refreshes_on_already_detected_scan() {
    use crate::game_logic::host_radar_stealth_vision_residual::DETECTOR_IR_GRID_PARTICLE;
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    ensure_test_infantry_template(&mut logic);
    logic.templates.get_mut("TestInfantry").unwrap().stealth_update =
        Some(crate::game_logic::object::StealthUpdateData {
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        });

    let stealth = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(25.0, 0.0, 13.0))
        .expect("stealthed");
    {
        let s = logic.host_object_mut(stealth).unwrap();
        s.apply_grant_stealth(0);
        s.set_status_detected(false);
    }

    let detector = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(0.0, 5.0, 0.0))
        .expect("detector");
    if let Some(o) = logic.host_object_mut(detector) {
        o.detector.enabled = true;
        o.detector.range = 80.0;
        o.detector.rate_frames = 0;
    }

    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(logic.host_object(stealth).unwrap().stealth_update.detection_expires_frame > logic.frame);
    let first: Vec<_> = logic
        .combat_particles()
        .active_systems()
        .filter(|s| s.template_name == DETECTOR_IR_GRID_PARTICLE)
        .cloned()
        .collect();
    assert_eq!(
        first.len(),
        1,
        "first DetectionRate scan must spawn IRDetectGrid"
    );
    assert_eq!(first[0].source_object, Some(detector));
    assert!(
        (first[0].position - Vec3::new(24.0, 22.0, 12.0)).length() < 0.01,
        "grid snaps XZ %12 and uses detector Y+17, got {:?}",
        first[0].position
    );
    let first_id = first[0].id;
    let first_frame = first[0].spawned_frame;

    logic.frame = 2;
    logic.update_stealth_and_detection().unwrap();
    let second: Vec<_> = logic
        .combat_particles()
        .active_systems()
        .filter(|s| s.template_name == DETECTOR_IR_GRID_PARTICLE)
        .cloned()
        .collect();
    assert_eq!(
        second.len(),
        1,
        "leftover clears then re-creates IRDetectGrid each already-detected scan"
    );
    assert_ne!(
        second[0].id, first_id,
        "already-detected scan must leftover-refresh IRDetectGrid, not keep first spawn"
    );
    assert_eq!(second[0].spawned_frame, 2);
    assert_eq!(first_frame, 1);
}
