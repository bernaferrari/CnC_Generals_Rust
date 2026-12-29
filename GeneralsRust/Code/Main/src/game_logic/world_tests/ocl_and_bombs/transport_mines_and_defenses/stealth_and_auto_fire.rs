use super::*;

#[test]
fn stealth_not_auto_targeted_until_detected() {
    use crate::ai_decisions::AIDecisionSystem;

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    game_logic.definitions.templates.get_mut("TestInfantry").unwrap().stealth.stealth_update =
        Some(crate::game_logic::object::StealthUpdateData {
            stealth_delay_frames: 0,
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        });

    let attacker_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker");
    {
        let a = game_logic.host_object_mut(attacker_id).unwrap();
        crate::fixture_content::arm_with_stats(
            a,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 150.0,
                ..Default::default()
            },
        );
    }

    let stealth_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("stealthed");
    {
        let s = game_logic.host_object_mut(stealth_id).unwrap();
        s.apply_grant_stealth(0);
        s.set_status_detected(false);
    }

    // No detector: auto-target search must skip stealthed unit.
    let found = AIDecisionSystem::find_best_target(
        &game_logic,
        attacker_id,
        Vec3::ZERO,
        Team::China,
        200.0,
        false,
        true,
        false,
    );
    assert!(
        found.is_none(),
        "stealthed+undetected must not be auto-targeted"
    );
    assert!(
        AIDecisionSystem::find_nearest_enemy(&game_logic, Vec3::ZERO, Team::China, 200.0).is_none(),
        "nearest-enemy must ignore stealthed+undetected"
    );

    // Spawn detector near stealthed unit.
    let detector_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(25.0, 0.0, 0.0))
        .expect("detector");
    {
        let d = game_logic.host_object_mut(detector_id).unwrap();
        d.sensors.detector.enabled = true;
        d.sensors.detector.range = 50.0;
    }

    game_logic.update_stealth_and_detection().unwrap();
    game_logic.update_stealth_and_detection().unwrap();

    let stealth = game_logic.host_object(stealth_id).unwrap();
    assert!(
        stealth.status.detected,
        "detector in range must mark stealthed unit detected"
    );
    assert!(
        !stealth.is_effectively_stealthed(),
        "detected stealthed unit is no longer effectively stealthed"
    );
    assert!(
        stealth.is_targetable_by_enemy_of(Team::China),
        "detected unit must become targetable"
    );

    let found_after = AIDecisionSystem::find_best_target(
        &game_logic,
        attacker_id,
        Vec3::ZERO,
        Team::China,
        200.0,
        false,
        true,
        false,
    );
    assert_eq!(
        found_after,
        Some(stealth_id),
        "after detection, stealthed unit becomes auto-targetable"
    );
}

/// C++ firing does not touch STEALTHED directly: the inherited
/// DefaultThingTemplate StealthUpdate (FIRING_PRIMARY/SECONDARY/TERTIARY)
/// destalths on its next update via `allowedToStealth`
/// (StealthUpdate.cpp:324-362, 717-752).
#[test]
fn stealth_fire_breaks_stealth() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    game_logic.definitions.templates.get_mut("TestInfantry").unwrap().stealth.stealth_update =
        Some(crate::game_logic::object::StealthUpdateData {
            innate_stealth: false,
            granted_by_special_power: true,
            forbidden_conditions: crate::game_logic::object::StealthForbiddenConditions::FIRING_WEAPON,
            ..Default::default()
        });

    let shooter_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("shooter");
    let target_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(10.0, 0.0, 0.0))
        .expect("target");

    {
        let _ = game_logic.host_object_mut(shooter_id).unwrap();
        let s = game_logic.objects.get_mut(&shooter_id).unwrap();
        s.apply_grant_stealth(game_logic.timing.frame);
        crate::fixture_content::arm_with_stats(
            s,
            crate::game_logic::Weapon {
                damage: 5.0,
                range: 100.0,
                reload_time: 0.5,
                // ready immediately
                ..Default::default()
            },
        );
        s.armament.weapon.as_mut().unwrap().last_fire_time = -1.0;
        assert!(s.fire_at(
            target_id,
            0.0,
            game_logic.timing.frame,
            &mut game_logic.weapons.combat_system,
            &mut game_logic.events.attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        ));
    }
    game_logic
        .objects
        .get_mut(&shooter_id)
        .unwrap()
        .set_status_firing_weapon(true);
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        !game_logic.host_object(shooter_id).unwrap().status.stealthed,
        "firing destalths on the next StealthUpdate"
    );
}

#[test]
fn stealth_detection_expires() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    game_logic.definitions.templates.get_mut("TestInfantry").unwrap().stealth.stealth_update =
        Some(crate::game_logic::object::StealthUpdateData {
            stealth_delay_frames: 0,
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        });

    let stealth_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("stealth");
    game_logic.host_object_mut(stealth_id).unwrap().apply_grant_stealth(0);
    game_logic.mark_stealth_detected(stealth_id, 5);
    assert!(!game_logic.host_object(stealth_id).unwrap().status.detected);

    game_logic.timing.frame = 4;
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        game_logic.host_object(stealth_id).unwrap().status.detected,
        "must remain detected before expiry frame"
    );

    game_logic.timing.frame = 5;
    game_logic.update_stealth_and_detection().unwrap();
    let stealth = game_logic.host_object(stealth_id).unwrap();
    assert!(
        !stealth.status.detected && stealth.status.stealthed,
        "detected clears at expiry; stealthed may remain"
    );
    assert!(stealth.is_effectively_stealthed());
}

#[test]
fn base_defense_patriot_auto_fires_without_attack_object() {
    // Use the retail powered battery and missile content: a frame's combat
    // phase launches a projectile, it does not apply the warhead immediately.
    let (mut game_logic, patriot_id, enemy_id) =
        crate::game_logic::game_logic::accepted_projectile_owner_tests::
            patriot_retail_battery_tests::world();

    {
        let p = game_logic.host_object(patriot_id).expect("patriot obj");
        assert!(
            p.armament.weapon.is_some(),
            "Patriot must bind residual primary weapon"
        );
        assert!(
            p.armament.secondary_weapon.is_some(),
            "Patriot must bind residual AA secondary"
        );
        assert!(
            p.can_attack(),
            "Patriot residual must be able to attack when armed"
        );
        assert!(
            crate::game_logic::host_base_defense::is_base_defense_structure(
                &p.identity.template_name,
                p.is_kind_of(KindOf::Structure),
                p.is_kind_of(KindOf::FSBaseDefense),
            ),
            "USA_Patriot must classify as base defense residual"
        );
        // No AttackObject: stay Idle with no target.
        assert_eq!(p.ai_state(), AIState::Idle);
        assert!(p.targeting.target.is_none());
    }
    {
        let p = game_logic.host_object_mut(patriot_id).unwrap();
        if let Some(w) = p.armament.weapon.as_mut() {
            w.last_fire_time = -10.0;
        }
    }

    let enemy_hp_before = game_logic
        .host_object(enemy_id)
        .map(|e| e.active_body_ledger.health.current)
        .unwrap_or(0.0);
    game_logic.feedback.health_events.clear_damage();

    // Drive whole logic frames with the receiving asset owner, including
    // acquisition, projectile admission, physics and collision callbacks.
    let assets = game_logic.application_assets().expect("retail W3D owner");
    let mut observed_owned_flight = false;
    for _ in 0..80 {
        let effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(assets.as_ref()),
            ..Default::default()
        };
        game_logic.tick_logic_frame_with_script_effects(
            LOGIC_FRAME_TIMESTEP, None, None, effects, |_| {}, |_| {},
        );
        observed_owned_flight |= game_logic.weapons.combat_system.projectiles_snapshot()
            .iter().any(|projectile| projectile.missile_motion.is_some());
    }
    assert!(observed_owned_flight, "auto-fire must admit a real Patriot missile flight");

    let enemy_hp_after = game_logic
        .host_object(enemy_id)
        .map(|e| e.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let logged = game_logic.feedback.health_events.drain_damage();
    let log_hit = logged
        .iter()
        .any(|e| e.target == enemy_id && e.amount > 0.0);
    assert!(
        enemy_hp_after < enemy_hp_before || log_hit,
        "Patriot residual auto-fire must damage nearby enemy without AttackObject (before={enemy_hp_before}, after={enemy_hp_after}, log_hit={log_hit})"
    );
    assert!(
        game_logic.base_defense_fires() > 0,
        "expected residual fire counter > 0"
    );
    assert!(
        game_logic.patriot_ground_fires() > 0,
        "expected Patriot ground residual fire counter > 0"
    );
}

#[test]
fn auto_fire_commits_its_target_before_the_frame_is_published() {
    let mut logic = GameLogic::new();

    // Ordering hazard (R6): do NOT create a second GameLogic after this
    // point — a fresh instance republishes all-off defaults and would strip
    // the authority snapshot the deep readers below consult.
    ensure_test_tank_template(&mut logic);
    let attacker = logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("atk");
    let victim = logic
        .create_object("TestTank", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .expect("vic");
    // Arm attacker with a residual weapon for apply_damage path.
    {
        let o = logic.host_object_mut(attacker).unwrap();
        crate::fixture_content::arm_with_stats(
            o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 200.0,
                min_range: 0.0,
                reload_time: 0.1,
                clip_size: 0,
                clip_reload_time: 0.0,
                can_target_air: false,
                can_target_ground: true,
                projectile_speed: 0.0,
                pre_attack_delay: 0.0,
                splash_radius: 0.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }
    assert!(logic.host_object(attacker).unwrap().targeting.target.is_none());
    let weapon = logic.host_object(attacker).and_then(|o| o.armament.weapon.clone());
    let pos = logic.host_object(attacker).unwrap().get_position();
    let _ = logic
        .auto_fire_apply_damage(attacker, victim, 10.0, pos, weapon.as_ref(), 0)
        .unwrap();
    assert_eq!(logic.host_object(attacker).unwrap().targeting.target, Some(victim));
    let frame =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let actor = frame.objects.iter().find(|row| row.id == attacker).unwrap();
    assert_eq!(actor.orders.attack_target, Some(victim));
}

/// CamoNetting StealthUpgrade grants CAN_STEALTH (StealthUpgrade.cpp:27-42);
/// the structures' authored StealthUpdate (InnateStealth No, ATTACKING
/// USING_ABILITY TAKING_DAMAGE, OrderIdleEnemiesToAttackMeUponReveal) then
/// cloaks after StealthDelay and reveals on its next update
/// (StealthUpdate.cpp:234-401, 717-752, 846-912).
#[test]
fn camo_netting_structure_attack_and_damage_reveal() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_upgrades::{
        CAMO_NETTING_FRIENDLY_OPACITY_MAX, CAMO_NETTING_FRIENDLY_OPACITY_MIN,
        CAMO_NETTING_STEALTH_DELAY_FRAMES, HostUpgradeKind, UPGRADE_GLA_CAMO_NETTING,
    };
    use crate::game_logic::object::{StealthForbiddenConditions as C, StealthUpdateData};

    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::GLA, "GLA", true);
    player.resources.supplies = 5000;
    game_logic.add_player(player);
    ensure_test_barracks_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);

    for name in ["GLATunnelNetwork", "GLAStingerSite"] {
        let mut t = crate::game_logic::ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .add_kind_of(KindOf::FSBaseDefense)
            .set_health(1000.0);
        t.stealth.stealth_upgrades = vec![crate::game_logic::UpgradeMuxTriggers {
            triggered_by: vec!["Upgrade_GLACamoNetting".into()],
            ..Default::default()
        }];
        t.stealth.stealth_update = Some(StealthUpdateData {
            stealth_delay_frames: CAMO_NETTING_STEALTH_DELAY_FRAMES,
            forbidden_conditions: C::ATTACKING
                .union(C::USING_ABILITY)
                .union(C::TAKING_DAMAGE),
            friendly_opacity_min: CAMO_NETTING_FRIENDLY_OPACITY_MIN,
            friendly_opacity_max: CAMO_NETTING_FRIENDLY_OPACITY_MAX,
            order_idle_enemies_to_attack_me_upon_reveal: true,
            innate_stealth: false,
            ..Default::default()
        });
        game_logic.definitions.templates.insert(name.to_string(), t);
    }

    let barracks_id = game_logic
        .create_object("TestBarracks", Team::GLA, Vec3::new(-80.0, 0.0, 0.0))
        .expect("barracks");
    let tunnel_id = game_logic
        .create_object("GLATunnelNetwork", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("tunnel");
    let stinger_id = game_logic
        .create_object("GLAStingerSite", Team::GLA, Vec3::new(100.0, 0.0, 0.0))
        .expect("stinger");
    for _ in 0..32 {
        game_logic.update();
    }
    for id in [tunnel_id, stinger_id] {
        assert!(
            !game_logic.host_object(id).unwrap().sensors.concealment.innate_stealth,
            "InnateStealth No: no CAN_STEALTH before the upgrade"
        );
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_GLA_CAMO_NETTING.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![barracks_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // C++ ProductionUpdate.cpp:686-704 advances research once per logic frame.
    game_logic.update();
    for _ in 0..HostUpgradeKind::CamoNetting.retail_research_frames() {
        game_logic.update();
    }
    assert!(
        game_logic
            .roster.players
            .get(&0)
            .is_some_and(|player| player.has_unlocked_upgrade(UPGRADE_GLA_CAMO_NETTING)),
        "producer research must complete before exercising CamoNetting stealth"
    );

    // While CAN_STEALTH was clear every update re-armed StealthDelay.
    for id in [tunnel_id, stinger_id] {
        let o = game_logic.host_object(id).unwrap();
        assert!(o.sensors.concealment.innate_stealth, "StealthUpgrade sets CAN_STEALTH");
        assert!(!o.status.stealthed, "cloak waits StealthDelay");
        assert!(o.sensors.stealth_update.allowed_frame > game_logic.timing.frame);
    }
    let cloak_at = game_logic
        .host_object(tunnel_id)
        .map(|o| o.sensors.stealth_update.allowed_frame)
        .unwrap_or(0);
    game_logic.timing.frame = cloak_at;
    game_logic.update_stealth_and_detection().unwrap();
    for id in [tunnel_id, stinger_id] {
        let o = game_logic.host_object(id).unwrap();
        assert!(o.status.stealthed, "cloaks once StealthDelay elapsed");
        assert!(
            o.display.appearance.camo_friendly_opacity >= CAMO_NETTING_FRIENDLY_OPACITY_MIN - 0.01
                && o.display.appearance.camo_friendly_opacity <= CAMO_NETTING_FRIENDLY_OPACITY_MAX + 0.01,
            "friendly pulse stays within FriendlyOpacityMin..Max, got {}",
            o.display.appearance.camo_friendly_opacity
        );
    }

    // TAKING_DAMAGE: the next update reveals and re-arms StealthDelay.
    let _ = game_logic.apply_host_damage(tunnel_id, 10.0).unwrap();
    game_logic.update_stealth_and_detection().unwrap();
    {
        let o = game_logic.host_object(tunnel_id).unwrap();
        assert!(!o.status.stealthed, "damage reveals CamoNetting structure");
        assert!(o.sensors.stealth_update.allowed_frame > game_logic.timing.frame);
    }

    // ATTACKING: IS_FIRING_WEAPON reveals.
    game_logic.timing.frame += 1;
    {
        let s = game_logic.host_object_mut(stinger_id).unwrap();
        s.set_status_firing_weapon(true);
    }
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        !game_logic.host_object(stinger_id).unwrap().status.stealthed,
        "firing reveals CamoNetting structure"
    );

    // USING_ABILITY: forbids stealth even once the delay has elapsed.
    {
        let s = game_logic.host_object_mut(stinger_id).unwrap();
        s.set_status_firing_weapon(false);
        s.set_status_using_ability(true);
    }
    game_logic.timing.frame = game_logic
        .host_object(stinger_id)
        .unwrap()
        .sensors.stealth_update.allowed_frame;
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        !game_logic.host_object(stinger_id).unwrap().status.stealthed,
        "using an ability keeps CamoNetting structure revealed"
    );

    // Idle + StealthDelay elapsed: the tunnel re-cloaks.
    {
        let t = game_logic.host_object_mut(tunnel_id).unwrap();
        t.active_body_ledger.last_damage_timestamp = None;
    }
    game_logic.timing.frame = game_logic
        .host_object(tunnel_id)
        .unwrap()
        .sensors.stealth_update.allowed_frame
        .max(game_logic.timing.frame);
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        game_logic.host_object(tunnel_id).unwrap().status.stealthed,
        "idle after StealthDelay re-cloaks CamoNetting structure"
    );

    // markAsDetected wakes idle enemies that see the structure.
    let enemy_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .expect("enemy tank");
    {
        let e = game_logic.host_object_mut(enemy_id).unwrap();
        e.targeting.target = None;
        e.sensors.vision.vision_range = 300.0;
        crate::fixture_content::arm_with_stats(
            e,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 200.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        e.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }
    game_logic.mark_stealth_detected(tunnel_id, 0);
    assert!(!game_logic.host_object(tunnel_id).unwrap().status.detected);
    assert!(game_logic.host_object(tunnel_id).unwrap().sensors.stealth_update.detection_expires_frame > game_logic.timing.frame);
    // C++ wakeUpAndAttemptToTarget only arms the mood check; normal
    // auto-acquire decides engagement. No direct force-targeting.
    let enemy_after = game_logic.host_object(enemy_id).unwrap();
    assert!(
        enemy_after.orders.next_mood_check_time == game_logic.timing.frame
            && enemy_after.orders.randomly_offset_mood_check
            && enemy_after.targeting.target.is_none(),
        "OrderIdleEnemiesToAttackMeUponReveal wakes the idle enemy mood check"
    );
}
