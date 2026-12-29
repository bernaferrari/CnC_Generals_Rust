use super::*;

/// C++ selects HighlanderBody only from the authored Body module; a NatureProp
/// style template name without that Body must not install the clamp.
#[test]
fn unauthored_tree_named_template_does_not_install_highlander_body() {
    let mut game_logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("Tree01UnauthoredBody");
    tpl.add_kind_of(KindOf::Structure).set_health(50.0);
    game_logic.definitions.templates.insert("Tree01UnauthoredBody".into(), tpl);
    let id = game_logic
        .create_object("Tree01UnauthoredBody", Team::Neutral, Vec3::ZERO)
        .expect("tree");
    assert!(
        !game_logic.host_object(id).unwrap().condition.damage.highlander_body,
        "template-name peel must not stand in for authored Body = HighlanderBody"
    );
}

#[test]
fn authored_highlander_body_installs_without_template_name_peel() {
    let mut game_logic = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(
        &mut game_logic,
        &[crate::fixture_content::FixtureObject::new("PlainAuthoredRock")
            .kind_of("STRUCTURE")
            .module("Body = HighlanderBody RockBody\n MaxHealth = 50\n InitialHealth = 50\nEnd")],
    );
    let id = game_logic
        .create_object("PlainAuthoredRock", Team::Neutral, Vec3::ZERO)
        .expect("rock");
    assert!(game_logic.host_object(id).unwrap().condition.damage.highlander_body);
}

#[test]
fn highlander_body_clamps_normal_and_penalty_damage_unresistable_kills() {
    let mut game_logic = GameLogic::new();
    // Ensure template + highlander install.
    crate::fixture_content::admit_fixture_objects(
        &mut game_logic,
        &[crate::fixture_content::FixtureObject::new("TreeHighlanderTest")
            .kind_of("STRUCTURE IMMOBILE")
            .module("Body = HighlanderBody TreeBody\n MaxHealth = 50\n InitialHealth = 50\nEnd")],
    );
    let id = game_logic
        .create_object("TreeHighlanderTest", Team::Neutral, Vec3::ZERO)
        .expect("tree");
    {
        let o = game_logic.host_object_mut(id).unwrap();
        assert!(
            o.condition.damage.highlander_body,
            "create_object must install HighlanderBody"
        );
        o.template_mut().body.armor = 0.0;
        o.active_body_ledger.health.maximum = 50.0;
        o.active_body_ledger.health.current = 50.0;
    }
    let killed = {
        let (o, health_events) = game_logic.host_object_and_health_events_mut(id).unwrap();
        o.take_damage_from_typed(
            999.0,
            None,
            crate::game_logic::combat::DamageType::Explosive,
            0,
            health_events,
        )
    };
    assert!(!killed);
    let o = game_logic.host_object(id).unwrap();
    assert!(o.is_alive());
    assert!(
        (o.active_body_ledger.health.current - 1.0).abs() < 0.01,
        "highlander must leave 1 HP, got {}",
        o.active_body_ledger.health.current
    );

    // C++ HighlanderBody::attemptDamage clamps every lethal type except the
    // literal DAMAGE_UNRESISTABLE comparison.  OverchargeBehavior uses
    // DAMAGE_PENALTY, so it belongs on the clamped side rather than sharing
    // the unresistable bypass.
    let penalty_id = game_logic
        .create_object("TreeHighlanderTest", Team::Neutral, Vec3::X * 10.0)
        .expect("penalty highlander");
    {
        let penalty = game_logic.host_object_mut(penalty_id).unwrap();
        assert!(penalty.condition.damage.highlander_body);
        penalty.template_mut().body.armor = 0.0;
        penalty.active_body_ledger.health.maximum = 50.0;
        penalty.active_body_ledger.health.current = 50.0;
    }
    let penalty_killed = {
        let (penalty, health_events) = game_logic
            .host_object_and_health_events_mut(penalty_id)
            .unwrap();
        penalty.take_damage_from_typed(
            999.0,
            None,
            crate::game_logic::combat::DamageType::Penalty,
            0,
            health_events,
        )
    };
    assert!(
        !penalty_killed,
        "DAMAGE_PENALTY must not bypass HighlanderBody's one-HP floor"
    );
    let penalty = game_logic.host_object(penalty_id).unwrap();
    assert!(penalty.is_alive());
    assert!(
        (penalty.active_body_ledger.health.current - 1.0).abs() < 0.01,
        "DAMAGE_PENALTY must leave one HP, got {}",
        penalty.active_body_ledger.health.current
    );

    // UNRESISTABLE kills.
    let killed2 = {
        let (o, health_events) = game_logic.host_object_and_health_events_mut(id).unwrap();
        o.take_damage_from_typed(
            10.0,
            None,
            crate::game_logic::combat::DamageType::Unresistable,
            0,
            health_events,
        )
    };
    assert!(killed2);
}

#[test]
fn deploy_style_sentry_must_unpack_before_fire_and_pack_before_move() {
    let mut game_logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("AmericaVehicleSentryDrone");
    tpl.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(300.0);
    // The source behavior, rather than the retail template identity, grants
    // DeployStyle authority.  Keep this fixture deliberately name-agnostic.
    tpl.ai.deploy_style_metadata = Some(crate::game_logic::DeployStyleMetadata {
        pack_time_frames: 30,
        unpack_time_frames: 30,
        ..Default::default()
    });
    game_logic
        .definitions.templates
        .insert("AmericaVehicleSentryDrone".into(), tpl);
    let id = game_logic
        .create_object(
            "AmericaVehicleSentryDrone",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("sentry");
    {
        let o = game_logic.host_object_mut(id).unwrap();
        assert!(o.squad.deploy_style.is_some(), "install DeployStyle residual");
        assert!(o.deploy_style_allows_move());
        assert!(!o.deploy_style_allows_fire());
    }
    // Fire blocked until unpack completes.
    assert!(!game_logic.ensure_deploy_style_ready_to_fire(id));
    assert!(game_logic.behavior.behavior_modules.deploy_style_reg.deploys > 0);
    // Advance unpack 30 frames.
    for f in 1..=30 {
        game_logic.timing.frame = f;
        game_logic.tick_deploy_style_updates();
    }
    assert!(
        game_logic.ensure_deploy_style_ready_to_fire(id),
        "ready to attack after unpack"
    );
    assert!(game_logic.host_object(id).unwrap().is_deployed());

    // Move while deployed starts pack and blocks path.
    assert!(!game_logic.assign_unit_path(id, Vec3::new(100.0, 0.0, 0.0), &[]));
    assert!(game_logic.behavior.behavior_modules.deploy_style_reg.undeploys > 0);
    // Pack completes → can path.
    let start = game_logic.timing.frame;
    for f in 1..=30 {
        game_logic.timing.frame = start + f;
        game_logic.tick_deploy_style_updates();
    }
    assert!(
        game_logic
            .host_object(id)
            .unwrap()
            .deploy_style_allows_move()
    );
    assert!(game_logic.assign_unit_path(id, Vec3::new(100.0, 0.0, 0.0), &[]));
}

#[test]
fn deploy_style_plays_authored_deploy_and_undeploy_sounds() {
    use crate::game_logic::audio_dispatch_impl::{
        clear_test_template_voices, set_test_per_unit_sound,
    };
    use crate::game_logic::host_deploy_style::{
        DEPLOY_STYLE_DEPLOY_AUDIO, DEPLOY_STYLE_UNDEPLOY_AUDIO,
    };

    clear_test_template_voices();
    set_test_per_unit_sound(
        "AmericaVehicleSentryDrone",
        DEPLOY_STYLE_DEPLOY_AUDIO,
        "SentryDroneDeploy",
    );
    set_test_per_unit_sound(
        "AmericaVehicleSentryDrone",
        DEPLOY_STYLE_UNDEPLOY_AUDIO,
        "SentryDroneUndeploy",
    );
    let mut game_logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("AmericaVehicleSentryDrone");
    tpl.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(300.0);
    tpl.ai.deploy_style_metadata = Some(crate::game_logic::DeployStyleMetadata {
        pack_time_frames: 30,
        unpack_time_frames: 30,
        ..Default::default()
    });
    game_logic
        .definitions.templates
        .insert("AmericaVehicleSentryDrone".into(), tpl);
    let id = game_logic
        .create_object(
            "AmericaVehicleSentryDrone",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("sentry");

    assert!(!game_logic.ensure_deploy_style_ready_to_fire(id));
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| { e.event_type == "SentryDroneDeploy" && e.object_id == Some(id) }),
        "Deploy must play the authored per-unit event: {:?}",
        game_logic.queued_audio_events
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != DEPLOY_STYLE_DEPLOY_AUDIO),
        "must not queue the Deploy slot token: {:?}",
        game_logic.queued_audio_events
    );

    for f in 1..=30 {
        game_logic.timing.frame = f;
        game_logic.tick_deploy_style_updates();
    }
    assert!(game_logic.ensure_deploy_style_ready_to_fire(id));
    game_logic.queued_audio_events.clear();
    assert!(!game_logic.assign_unit_path(id, Vec3::new(100.0, 0.0, 0.0), &[]));
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| { e.event_type == "SentryDroneUndeploy" && e.object_id == Some(id) }),
        "Undeploy must play the authored per-unit event: {:?}",
        game_logic.queued_audio_events
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != DEPLOY_STYLE_UNDEPLOY_AUDIO),
        "must not queue the Undeploy slot token: {:?}",
        game_logic.queued_audio_events
    );
    clear_test_template_voices();
}

#[test]
fn deploy_style_missing_unit_sound_stays_silent() {
    use crate::game_logic::audio_dispatch_impl::clear_test_template_voices;
    use crate::game_logic::host_deploy_style::{
        DEPLOY_STYLE_DEPLOY_AUDIO, DEPLOY_STYLE_UNDEPLOY_AUDIO,
    };

    clear_test_template_voices();
    let mut game_logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("SilentDeployer");
    tpl.add_kind_of(KindOf::Vehicle).set_health(100.0);
    tpl.ai.deploy_style_metadata = Some(crate::game_logic::DeployStyleMetadata {
        pack_time_frames: 10,
        unpack_time_frames: 10,
        ..Default::default()
    });
    game_logic.definitions.templates.insert("SilentDeployer".into(), tpl);
    let id = game_logic
        .create_object("SilentDeployer", Team::USA, Vec3::ZERO)
        .expect("deployer");
    assert!(!game_logic.ensure_deploy_style_ready_to_fire(id));
    assert!(
        game_logic.queued_audio_events.iter().all(|e| {
            e.event_type != DEPLOY_STYLE_DEPLOY_AUDIO && e.event_type != "SilentDeployerDeploy"
        }),
        "missing UnitSpecificSounds.Deploy must stay silent: {:?}",
        game_logic.queued_audio_events
    );
    let _ = DEPLOY_STYLE_UNDEPLOY_AUDIO;
}

#[test]
fn deploy_style_nuke_launcher_normal_attack_waits_for_range_and_unpack() {
    use crate::game_logic::host_deploy_style::HostDeployStyleState;

    let mut logic = GameLogic::new();
    let mut launcher = ThingTemplate::new("ChinaVehicleNukeLauncher");
    launcher
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(240.0);
    // Retail ChinaVehicleNukeLauncher has 3333ms Pack/Unpack, parsed with
    // C++ duration rounding into 100 logic frames. TurretsMustCenterBeforePacking
    // is live: READY_TO_ATTACK + move waits ALIGNING_TURRETS until natural.
    launcher.ai.deploy_style_metadata = Some(crate::game_logic::DeployStyleMetadata {
        pack_time_frames: 100,
        unpack_time_frames: 100,
        turrets_function_only_when_deployed: true,
        turrets_must_center_before_packing: true,
        manual_deploy_animations: true,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("ChinaVehicleNukeLauncher".to_string(), launcher);

    let mut target_template = ThingTemplate::new("DeployStyleTarget");
    target_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(500.0);
    logic
        .definitions.templates
        .insert("DeployStyleTarget".to_string(), target_template);

    let launcher_id = logic
        .create_object(
            "ChinaVehicleNukeLauncher",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("nuke launcher");
    // A WeaponSet slot is authored content (named, with an anti mask and damage
    // type); arm the instance from the stated stats instead of a nameless struct.
    crate::fixture_content::arm_with_stats(
        logic.host_object_mut(launcher_id).unwrap(),
        Weapon {
            damage: 30.0,
            range: 100.0,
            min_range: 0.0,
            // Start reloading: C++ DeployStyleAIUpdate checks current-weapon
            // range, not weapon readiness, before it begins unpacking.
            reload_time: 100.0,
            last_fire_time: 0.0,
            last_fire_frame: 0,
            ammo: None,
            clip_size: 0,
            clip_reload_time: 0.0,
            can_target_air: false,
            can_target_ground: true,
            // WeaponSpeed is a per-second velocity (INI::parseVelocityReal
            // divides by 30): delayInFrames = distance / speed (Weapon.cpp:1006).
            // 3000/s is 100 units per frame, so the 50-unit in-range shot has a
            // 0.5-frame delay and damages on the firing frame (Weapon.cpp:1036).
            projectile_speed: 3000.0,
            ..Default::default()
        },
    );
    let target_id = logic
        .create_object("DeployStyleTarget", Team::USA, Vec3::new(200.0, 0.0, 0.0))
        .expect("out-of-range target");
    let hp_before = logic.host_object(target_id).unwrap().active_body_ledger.health.current;
    let object_ids = [launcher_id, target_id];
    let mut last_ticked_frame = 0;
    let tick_through_frame = |logic: &mut GameLogic, last_frame: &mut u32, target_frame: u32| {
        // Preserve every logic-frame update like C++ does. Skipping frames
        // also skips AIM/FIRE transitions and turret alignment, so only
        // advancing the DeployStyle timer would not be a valid comparison.
        for frame in (*last_frame + 1)..=target_frame {
            logic.set_current_frame(frame.into());
            logic.tick_deploy_style_updates();
            let _ = logic.update_combat(&object_ids, LOGIC_FRAME_TIMESTEP);
        }
        *last_frame = target_frame;
    };

    // A normal player AttackObject remains accepted and approaches; it must
    // not begin the DeployStyle timer merely because the target is distant.
    assert!(
        logic
            .unit_command_attack(launcher_id, target_id)
            .expect("valid attack command fixture")
    );
    tick_through_frame(&mut logic, &mut last_ticked_frame, 1);
    let launcher_after_oor = logic.host_object(launcher_id).unwrap();
    assert_eq!(launcher_after_oor.targeting.target, Some(target_id));
    assert!(matches!(
        launcher_after_oor
            .squad.deploy_style
            .as_ref()
            .map(|deploy| deploy.state),
        Some(HostDeployStyleState::ReadyToMove)
    ));
    assert_eq!(
        logic.behavior.behavior_modules.deploy_style_reg.deploys, 0,
        "an out-of-range attack must preserve the approach instead of unpacking"
    );

    // Once the same pending attack is actually in range, C++ DeployStyle
    // begins its authored timer and blocks damage through the final frame.
    logic.set_fixture_object_position(target_id, Vec3::new(50.0, 0.0, 0.0));
    tick_through_frame(&mut logic, &mut last_ticked_frame, 2);
    assert!(matches!(
        logic
            .host_object(launcher_id)
            .and_then(|object| object.squad.deploy_style.as_ref())
            .map(|deploy| deploy.state),
        Some(HostDeployStyleState::Deploying)
    ));
    assert_eq!(
        logic.host_object(target_id).unwrap().active_body_ledger.health.current,
        hp_before,
        "the normal attack cannot fire while the launcher is unpacking"
    );

    // The deploy timer was allowed to begin while the weapon was reloading;
    // make the shot ready now so the remainder isolates the exact timer edge.
    if let Some(weapon) = logic
        .host_object_mut(launcher_id)
        .and_then(|launcher| launcher.armament.weapon.as_mut())
    {
        weapon.reload_time = 0.0;
        weapon.last_fire_time = -100.0;
        weapon.next_fire_frame = 0;
    }

    tick_through_frame(&mut logic, &mut last_ticked_frame, 101);
    assert_eq!(
        logic.host_object(target_id).unwrap().active_body_ledger.health.current,
        hp_before,
        "retail 100-frame unpack still blocks one frame before completion"
    );

    tick_through_frame(&mut logic, &mut last_ticked_frame, 102);
    assert!(
        logic.host_object(launcher_id).unwrap().is_deployed(),
        "the exact timer boundary enters ReadyToAttack"
    );
    assert_eq!(
        logic
            .host_object(launcher_id)
            .and_then(|launcher| launcher.armament.weapon.as_ref())
            .map(|weapon| weapon.last_fire_time),
        Some(102.0 * LOGIC_FRAME_TIMESTEP),
        "the retained attack discharges on the first frame ReadyToAttack"
    );
    // The complete GameLogic update resolves accepted shots after the nested
    // attack machine in its projectile phase. Reproduce those exact Phase 9
    // calls rather than expecting projectile damage during weapon acceptance.
    // This synthetic weapon has no ProjectileObject and its finite-speed shot
    // crosses the remaining range in less than one logic frame, so it follows
    // the projectileless delayed-damage path rather than becoming a
    // CombatSystem projectile. Production applies ready damage in this phase
    // after draining the fire queue.

    crate::game_logic::combat::drain_pending_projectiles(
        &mut logic.weapons.combat_system,
        logic.objects.read(),
        102,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    crate::game_logic::combat::apply_ready_projectileless_delayed_damage(
        &mut logic.weapons.combat_system,
        &mut logic.objects,
        102,
        Some(&logic.roster.players),
        &mut logic.feedback.health_events,
        &mut logic.events.ownership_events,
    );
    logic.weapons.combat_system.update_projectiles_with_relationships(
        LOGIC_FRAME_TIMESTEP,
        &mut logic.objects,
        Some(&mut logic.special_ops.countermeasures),
        102,
        Some(&logic.roster.players),
        Some(&logic.team_factory),
        &mut logic.feedback.health_events,
        &mut logic.events.ownership_events,
    );
    assert!(
        logic.host_object(target_id).unwrap().active_body_ledger.health.current < hp_before,
        "the accepted shot damages its target during the production projectile phase"
    );
}

#[test]
fn deploy_style_sentry_auto_target_loss_clears_pending_attack() {
    use crate::game_logic::host_deploy_style::HostDeployStyleState;

    let mut logic = GameLogic::new();
    let mut sentry = ThingTemplate::new("AmericaVehicleSentryDrone");
    sentry
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(300.0);
    sentry.ai.deploy_style_metadata = Some(crate::game_logic::DeployStyleMetadata {
        pack_time_frames: 30,
        unpack_time_frames: 30,
        turrets_function_only_when_deployed: true,
        turrets_must_center_before_packing: true,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("AmericaVehicleSentryDrone".to_string(), sentry);
    let mut target_template = ThingTemplate::new("DeployStyleAutoTarget");
    target_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("DeployStyleAutoTarget".to_string(), target_template);

    let sentry_id = logic
        .create_object(
            "AmericaVehicleSentryDrone",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("sentry");
    let target_id = logic
        .create_object(
            "DeployStyleAutoTarget",
            Team::GLA,
            Vec3::new(40.0, 0.0, 0.0),
        )
        .expect("auto target");
    {
        let sentry = logic.host_object_mut(sentry_id).unwrap();
        crate::fixture_content::arm_with_stats(
            sentry,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                min_range: 0.0,
                reload_time: 0.0,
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
        sentry.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
    }

    logic.set_current_frame(1);
    let _ = logic.update_combat(&[sentry_id, target_id], LOGIC_FRAME_TIMESTEP);
    let sentry_after_acquire = logic.host_object(sentry_id).unwrap();
    assert_eq!(sentry_after_acquire.targeting.target, Some(target_id));
    assert!(matches!(
        sentry_after_acquire
            .squad.deploy_style
            .as_ref()
            .map(|deploy| deploy.state),
        Some(HostDeployStyleState::Deploying)
    ));

    // The acquired enemy can disappear while the unit is still packing. The
    // next normal combat pass owns invalid-target cleanup; it must not leave a
    // stale target that fires when ReadyToAttack is eventually reached.
    assert!(logic.objects.remove(&target_id).is_some());
    logic.set_current_frame(2);
    logic.tick_deploy_style_updates();
    // DeployStyleAIUpdate.cpp:195-203 holds the machine in AI_BUSY for the whole
    // DEPLOY phase, so the unit is not Idle until the deploy completes; only the
    // pending attack (victim + engagement) is dropped meanwhile.
    let sentry_after_loss = logic.host_object(sentry_id).unwrap();
    assert!(sentry_after_loss.targeting.target.is_none());
    assert!(!sentry_after_loss.status.attacking);
    assert!(matches!(
        sentry_after_loss
            .squad.deploy_style
            .as_ref()
            .map(|deploy| deploy.state),
        Some(HostDeployStyleState::Deploying)
    ));
}

#[test]
fn deploy_style_must_center_turret_before_pack() {
    use crate::game_logic::host_deploy_style::HostDeployStyleState;

    let mut logic = GameLogic::new();
    let mut sentry = ThingTemplate::new("AmericaVehicleSentryDrone");
    sentry
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0);
    sentry.ai.deploy_style_metadata = Some(crate::game_logic::DeployStyleMetadata {
        pack_time_frames: 30,
        unpack_time_frames: 30,
        turrets_must_center_before_packing: true,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("AmericaVehicleSentryDrone".to_string(), sentry);

    let id = logic
        .create_object(
            "AmericaVehicleSentryDrone",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("sentry");
    {
        let obj = logic.host_object_mut(id).unwrap();
        obj.turrets.turret_ai.turret_enabled = true;
        obj.turrets.turret_ai.turret_turn_rate_rad = 0.1;
        obj.turrets.turret_ai.turret_angle_deg = 45.0;
        obj.turrets.turret_ai.turret_natural_angle_deg = 0.0;
        obj.turrets.turret_ai.turret_pitch_deg = 0.0;
        obj.turrets.turret_ai.turret_natural_pitch_deg = 0.0;
    }

    let ai_entry_frame = logic.timing.frame;
    logic.host_object_mut(id).unwrap().set_ai_state(
        AIState::Moving,
        ai_entry_frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.set_current_frame(0);
    assert!(
        logic
            .unit_command_toggle_deploy_style(id)
            .expect("checked deploy-style transition")
    );
    {
        let entered = logic.host_object(id).unwrap();
        assert_eq!(entered.ai_state(), AIState::Idle);
        assert!(!entered.orders.idle_mood_reset_pending);
    }
    logic.set_current_frame(30);
    logic.tick_deploy_style_updates();
    assert!(
        matches!(
            logic
                .host_object(id)
                .and_then(|o| o.squad.deploy_style.as_ref())
                .map(|d| d.state),
            Some(HostDeployStyleState::ReadyToAttack)
        ),
        "unpack must finish before the pack-align path"
    );
    assert!(logic.host_object(id).unwrap().is_deployed());

    {
        let obj = logic.host_object_mut(id).unwrap();
        obj.turrets.turret_ai.turret_angle_deg = 45.0;
    }
    logic.set_current_frame(31);
    assert!(
        logic
            .unit_command_toggle_deploy_style(id)
            .expect("checked deploy-style transition")
    );
    assert!(
        matches!(
            logic
                .host_object(id)
                .and_then(|o| o.squad.deploy_style.as_ref())
                .map(|d| d.state),
            Some(HostDeployStyleState::AligningTurrets)
        ),
        "TurretsMustCenterBeforePacking must enter ALIGNING_TURRETS"
    );
    assert!(
        logic.host_object(id).unwrap().is_deployed(),
        "ALIGNING stays DEPLOYED until UNDEPLOY"
    );

    logic.set_current_frame(32);
    logic.tick_deploy_style_updates();
    assert!(
        matches!(
            logic
                .host_object(id)
                .and_then(|o| o.squad.deploy_style.as_ref())
                .map(|d| d.state),
            Some(HostDeployStyleState::AligningTurrets)
        ),
        "off-natural turret must not pack"
    );

    {
        let obj = logic.host_object_mut(id).unwrap();
        obj.turrets.turret_ai.turret_angle_deg = 0.0;
    }
    logic.set_current_frame(33);
    logic.tick_deploy_style_updates();
    assert!(
        matches!(
            logic
                .host_object(id)
                .and_then(|o| o.squad.deploy_style.as_ref())
                .map(|d| d.state),
            Some(HostDeployStyleState::Undeploying)
        ),
        "isTurretInNaturalPosition must start UNDEPLOY"
    );
    assert!(
        !logic.host_object(id).unwrap().is_deployed(),
        "C++ setMyState(UNDEPLOY) clears OBJECT_STATUS_DEPLOYED immediately"
    );
}
