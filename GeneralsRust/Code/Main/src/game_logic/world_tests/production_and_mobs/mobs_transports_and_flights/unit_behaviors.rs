use super::*;

#[test]
fn active_shroud_upgrade_sets_shroud_range() {
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let id = logic
        .create_object("TestTank", Team::USA, Vec3::ZERO)
        .expect("tank");
    assert_eq!(logic.host_object(id).unwrap().sensors.vision.shroud_range, 0.0);
    assert!(logic.apply_active_shroud_upgrade(id, 175.0));
    assert!((logic.host_object(id).unwrap().sensors.vision.shroud_range - 175.0).abs() < 0.01);
    assert!(logic.behavior.behavior_modules.active_shroud_upgrade_reg.applies >= 1);
}

#[test]
fn animation_steering_battle_bus_turn_conditions() {
    use crate::game_logic::host_animation_steering::{
        BATTLE_BUS_MIN_TRANSITION_FRAMES, BATTLE_BUS_MIN_TRANSITION_MS,
    };
    use generals_sim::object::animation_steering::{PhysicsTurningType, SteeringAnimation};

    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "battle-bus-steering.ini".into(),
            format!(
                "Object GLAVehicleBattleBus
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 220
  InitialHealth = 220
 End
 Behavior = PhysicsBehavior Physics
 End
 Behavior = AnimationSteeringUpdate Steering
  MinTransitionTime = {BATTLE_BUS_MIN_TRANSITION_MS}
 End
End
"
            ),
        )])
        .expect("authored Battle Bus steering");
    let id = logic
        .create_object("GLAVehicleBattleBus", Team::GLA, Vec3::ZERO)
        .expect("bus");
    assert!(logic.host_object(id).unwrap().display.collapse.animation_steering.is_some());
    assert!(logic.behavior.behavior_modules.animation_steering_reg.installed >= 1);

    {
        let o = logic.host_object_mut(id).unwrap();
        o.motion.physics.physics_turning = PhysicsTurningType::TurnNegative;
    }
    logic.set_current_frame(0);
    logic.update_animation_steering();
    assert_eq!(
        logic.host_object(id).and_then(|o| o
            .display.collapse.animation_steering
            .as_ref()
            .map(|a| a.current_turn_anim)),
        Some(SteeringAnimation::CenterToRight)
    );

    {
        let o = logic.host_object_mut(id).unwrap();
        o.motion.physics.physics_turning = PhysicsTurningType::TurnNone;
    }
    logic.set_current_frame(u64::from(BATTLE_BUS_MIN_TRANSITION_FRAMES));
    logic.update_animation_steering();
    assert_eq!(
        logic.host_object(id).and_then(|o| o
            .display.collapse.animation_steering
            .as_ref()
            .map(|a| a.current_turn_anim)),
        Some(SteeringAnimation::RightToCenter)
    );
    assert_eq!(logic.behavior.behavior_modules.animation_steering_reg.transitions, 2);
}

#[test]
fn animation_steering_uses_the_receiving_authored_module_and_duration() {
    use crate::save_load::{SnapshotBuilder, WorldSnapshot};
    use generals_sim::object::animation_steering::{PhysicsTurningType, SteeringAnimation};

    let fixture = |milliseconds| {
        let mut world = GameLogic::new();
        let source = format!(
            "Object ModSteeringTransport
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 220
  InitialHealth = 220
 End
 Behavior = PhysicsBehavior Physics
 End
 Behavior = AnimationSteeringUpdate Steering
  MinTransitionTime = {milliseconds}
 End
End
Object BattleBusNamedDecoy
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 220
  InitialHealth = 220
 End
 Behavior = PhysicsBehavior Physics
 End
End
"
        );
        world
            .admit_object_ini_sources([("steering-fixture.ini".into(), source)])
            .unwrap();
        let id = world
            .create_object("ModSteeringTransport", Team::GLA, Vec3::ZERO)
            .unwrap();
        let decoy = world
            .create_object("BattleBusNamedDecoy", Team::GLA, Vec3::X)
            .unwrap();
        assert!(world.host_object(decoy).unwrap().display.collapse.animation_steering.is_none());
        (world, id)
    };
    let (mut owner, id) = fixture(45);
    let (mut peer, peer_id) = fixture(80);
    assert_eq!(id, peer_id);
    for (world, expected_frames) in [(&mut owner, 2), (&mut peer, 3)] {
        let object = world.host_object_mut(id).unwrap();
        let data = object.display.collapse.animation_steering.as_ref().expect("authored steering");
        assert_eq!(data.transition_frames, expected_frames);
        object.motion.physics.physics_turning = PhysicsTurningType::TurnNegative;
        object.display.visuals.has_drawable = false;
        world.update_animation_steering();
        let object = world.host_object_mut(id).unwrap();
        assert_eq!(
            object.display.collapse.animation_steering.as_ref().unwrap().current_turn_anim,
            SteeringAnimation::Invalid
        );
        object.display.visuals.has_drawable = true;
        world.update_animation_steering();
        let object = world.host_object_mut(id).unwrap();
        let data = object.display.collapse.animation_steering.as_ref().unwrap();
        assert_eq!(data.current_turn_anim, SteeringAnimation::CenterToRight);
        assert_eq!(data.next_transition_frame, expected_frames);
        object.motion.physics.physics_turning = PhysicsTurningType::TurnNone;
        world.set_current_frame(2);
        world.update_animation_steering();
    }
    let turn = |world: &GameLogic| {
        world.host_object(id).unwrap().display.collapse.animation_steering.as_ref().unwrap().current_turn_anim
    };
    assert_eq!(turn(&owner), SteeringAnimation::RightToCenter);
    assert_eq!(turn(&peer), SteeringAnimation::CenterToRight);

    let builder = SnapshotBuilder::new();
    let bytes = builder.create_world_snapshot(&peer).unwrap().to_bytes().unwrap();
    let saved = WorldSnapshot::from_bytes(&bytes).unwrap();
    let (mut receiving, _) = fixture(80);
    builder.restore_from_snapshot(&saved, &mut receiving).unwrap();
    assert_eq!(turn(&receiving), SteeringAnimation::CenterToRight);

    for world in [&mut peer, &mut receiving] {
        world.set_current_frame(3);
        world.update_animation_steering();
        assert_eq!(turn(world), SteeringAnimation::RightToCenter);
    }
    assert_eq!(turn(&owner), SteeringAnimation::RightToCenter);
}

#[test]
fn passengers_fire_upgrade_helix_battle_bunker() {
    use crate::game_logic::host_passengers_fire_upgrade::UPGRADE_HELIX_BATTLE_BUNKER;

    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("ChinaHelix");
    tpl.set_health(300.0);
    logic.definitions.templates.insert("ChinaHelix".to_string(), tpl);
    let id = logic
        .create_object("ChinaHelix", Team::China, Vec3::ZERO)
        .expect("helix");
    {
        let o = logic.host_object_mut(id).unwrap();
        o.transit.passengers.is_helix_transport = true;
        o.transit.passengers.passengers_allowed_to_fire = false;
    }
    let n = logic
        .apply_passengers_fire_upgrade_to_team(Team::China.into(), UPGRADE_HELIX_BATTLE_BUNKER);
    assert!(n >= 1);
    assert!(logic.host_object(id).unwrap().transit.passengers.passengers_allowed_to_fire);
    assert!(logic.behavior.behavior_modules.passengers_fire_upgrade_reg.applies >= 1);
}

#[test]
fn enemy_near_wall_sets_model_condition_on_scan() {
    let mut logic = GameLogic::new();
    let mut wall_tpl = crate::game_logic::ThingTemplate::new("AmericaWallSegment");
    wall_tpl.set_health(1000.0);
    logic
        .definitions.templates
        .insert("AmericaWallSegment".to_string(), wall_tpl);
    ensure_test_infantry_template(&mut logic);

    let wall = logic
        .create_object("AmericaWallSegment", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("wall");
    {
        logic.host_object_mut(wall).unwrap().sensors.vision.vision_range = 200.0;
        if let Some(en) = logic.host_objects_mut().proximity_updates_mut(wall).and_then(|state| state.enemy_near.as_mut()) {
            en.vision_range = 200.0;
            en.scan_delay = 0;
        }
    }
    assert!(logic.host_objects().proximity_updates(wall).unwrap().enemy_near.is_some());

    let enemy = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("enemy");
    let _ = enemy;

    logic.update_enemy_near();
    assert!(
        logic
            .host_objects().proximity_updates(wall)
            .and_then(|state| state
                .enemy_near
                .as_ref()
                .map(|e| e.enemy_near && e.model_enemy_near))
            .unwrap_or(false),
        "enemy in vision must set ENEMYNEAR residual"
    );
    assert!(logic.host_object(wall).unwrap().shows_enemy_near());
}

#[test]
fn base_regenerate_structure_heals_after_delay() {
    use crate::game_logic::host_base_regenerate::{
        BASE_REGEN_DELAY_FRAMES, BASE_REGEN_HEAL_RATE_FRAMES,
    };

    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "base-regen-mobs.ini".into(),
            "Object AmericaCommandCenter\nKindOf = STRUCTURE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nBehavior = BaseRegenerateUpdate RegenTag\nEnd\nEnd\n".into(),
        )])
        .unwrap();
    let id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("cc");
    assert!(logic.host_object(id).unwrap().condition.healing.base_regenerate.is_some());
    assert!(logic.behavior.behavior_modules.base_regenerate_reg.installed >= 1);

    {
        let o = logic.host_object_mut(id).unwrap();
        o.active_body_ledger.health.current = 500.0;
        o.status.under_construction = false;
    }
    logic.set_current_frame(0);
    logic.notify_base_regenerate_damage(id, false);
    // Immediately after damage: still delayed.
    logic.update_base_regenerate().unwrap();
    let mid = logic.host_object(id).unwrap().active_body_ledger.health.current;
    assert!(
        (mid - 500.0).abs() < 0.01,
        "no heal during delay, got {mid}"
    );

    // After delay, heal ticks.
    let wake = BASE_REGEN_DELAY_FRAMES;
    logic.set_current_frame(u64::from(wake));
    logic.update_base_regenerate().unwrap();
    let after = logic.host_object(id).unwrap().active_body_ledger.health.current;
    assert!(after > 500.0, "must heal after delay (after={after})");
    assert!(logic.behavior.behavior_modules.base_regenerate_reg.heal_ticks >= 1);
    let _ = BASE_REGEN_HEAL_RATE_FRAMES;
}

#[test]
fn default_auto_heal_trainable_heals_after_start_delay() {
    // C++ AutoHealBehavior.cpp:205-219 self-heal; :136-157 onDamage StartHealingDelay.
    use crate::game_logic::host_heal::{
        DEFAULT_AUTO_HEAL_AMOUNT, DEFAULT_AUTO_HEAL_START_DELAY_FRAMES,
    };

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("USA_Ranger");
    tpl.add_kind_of(KindOf::Infantry).set_health(100.0);
    tpl.veterancy.is_trainable = true;
    logic.definitions.templates.insert("USA_Ranger".to_string(), tpl);
    let id = logic
        .create_object("USA_Ranger", Team::USA, Vec3::ZERO)
        .expect("ranger");
    assert!(
        logic.host_object(id).unwrap().condition.healing.default_auto_heal.is_some(),
        "trainable units inherit ModuleTag_DefaultAutoHealBehavior"
    );

    // Retail: the module is inactive until the TriggeredBy
    // Upgrade_Veterancy_ELITE/HEROIC upgrade fires — an unpromoted unit never
    // self-heals, even well past StartHealingDelay.
    {
        let o = logic.host_object_mut(id).unwrap();
        o.active_body_ledger.health.current = 50.0;
        if let Some(ah) = o.condition.healing.default_auto_heal.as_mut() {
            ah.on_damage(0);
        }
    }
    logic.set_current_frame(0);
    logic.update_default_auto_heal().unwrap();
    logic.set_current_frame(u64::from(DEFAULT_AUTO_HEAL_START_DELAY_FRAMES));
    logic.update_default_auto_heal().unwrap();
    let rookie_health = logic.host_object(id).unwrap().active_body_ledger.health.current;
    assert!(
        (rookie_health - 50.0).abs() < 0.01,
        "inactive module must never heal unpromoted units, got {rookie_health}"
    );

    // Promotion to elite activates the module (C++ onVeterancyLevelChanged →
    // updateUpgradeModules → upgradeImplementation); the wake is
    // UPDATE_SLEEP_NONE — the activation frame itself cannot pulse.
    let promote_frame = u64::from(DEFAULT_AUTO_HEAL_START_DELAY_FRAMES);
    logic.host_object_mut(id).unwrap().veterancy.experience.level =
        crate::game_logic::VeterancyLevel::Elite;
    logic.set_current_frame(promote_frame + 1);
    logic.update_default_auto_heal().unwrap();
    {
        let activated = logic.host_object(id).unwrap();
        assert!(
            activated.condition.healing.default_auto_heal.as_ref().unwrap().upgrade_active,
            "elite rank must activate the veterancy self-heal module"
        );
        assert!(
            (activated.active_body_ledger.health.current - 50.0).abs() < 0.01,
            "activation frame cannot pulse (UPDATE_SLEEP_NONE wake)"
        );
    }
    logic.set_current_frame(promote_frame + 2);
    logic.update_default_auto_heal().unwrap();
    let after = logic.host_object(id).unwrap().active_body_ledger.health.current;
    assert!(
        (after - (50.0 + DEFAULT_AUTO_HEAL_AMOUNT)).abs() < 0.01,
        "elite self-heal pulse one frame after activation (after={after})"
    );

    // Full health sleeps forever; later combat must restart StartHealingDelay.
    {
        let o = logic.host_object_mut(id).unwrap();
        o.active_body_ledger.health.current = o.active_body_ledger.health.maximum;
    }
    logic.update_default_auto_heal().unwrap();
    let damage_frame = logic.timing.frame;
    {
        let o = logic.host_object_mut(id).unwrap();
        o.active_body_ledger.health.current = 50.0;
        if let Some(ah) = o.condition.healing.default_auto_heal.as_mut() {
            ah.on_damage(damage_frame);
        }
    }
    logic.update_default_auto_heal().unwrap();
    let after_second_hit = logic.host_object(id).unwrap().active_body_ledger.health.current;
    assert!(
        (after_second_hit - 50.0).abs() < 0.01,
        "onDamage must re-arm StartHealingDelay after full-health sleep"
    );
    logic.set_current_frame(
        u64::from(logic.timing.frame) + u64::from(DEFAULT_AUTO_HEAL_START_DELAY_FRAMES),
    );
    logic.update_default_auto_heal().unwrap();
    let after_restart = logic.host_object(id).unwrap().active_body_ledger.health.current;
    assert!(
        (after_restart - (50.0 + DEFAULT_AUTO_HEAL_AMOUNT)).abs() < 0.01,
        "self-heal must restart after later combat (after={after_restart})"
    );

    let mut building = ThingTemplate::new("AmericaCommandCenter");
    building.add_kind_of(KindOf::Structure).set_health(1000.0);
    building.veterancy.is_trainable = false;
    logic
        .definitions.templates
        .insert("AmericaCommandCenter".to_string(), building);
    let cc = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("cc");
    assert!(
        logic.host_object(cc).unwrap().condition.healing.default_auto_heal.is_none(),
        "C++ drops DefaultAutoHeal when !isTrainable"
    );
}

#[test]
fn status_bits_upgrade_booby_trap_sets_bit() {
    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    tpl.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tpl.set_health(400.0);
    logic.definitions.templates.insert("GLATunnelNetwork".to_string(), tpl);
    let id = logic
        .create_object("GLATunnelNetwork", Team::GLA, Vec3::ZERO)
        .expect("net");
    assert!(
        !logic
            .host_object(id)
            .unwrap()
            .has_object_status_bit("BOOBY_TRAPPED")
    );

    let n = logic.apply_status_bits_upgrade_to_team(Team::GLA.into(), "Upgrade_GLABoobyTrap");
    assert!(n >= 1);
    assert!(
        logic
            .host_object(id)
            .unwrap()
            .has_object_status_bit("BOOBY_TRAPPED")
    );
    assert!(logic.behavior.behavior_modules.status_bits_upgrade_reg.applies >= 1);
}

#[test]
fn tensile_formation_avalanche_damage_slide_and_rubble() {
    use crate::game_logic::host_tensile_formation::TENSILE_LIFE_MAX;

    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("AvalancheChunk");
    tpl.set_health(100.0);
    logic.definitions.templates.insert("AvalancheChunk".to_string(), tpl);

    let a = logic
        .create_object("AvalancheChunk", Team::Neutral, Vec3::new(0.0, 10.0, 0.0))
        .expect("chunk a");
    let b = logic
        .create_object("AvalancheChunk", Team::Neutral, Vec3::new(20.0, 10.0, 0.0))
        .expect("chunk b");
    assert!(logic.host_object(a).unwrap().has_tensile_formation());
    assert!(logic.host_object(b).unwrap().has_tensile_formation());
    assert!(logic.tensile_formation_registry().members_installed >= 2);

    // Damage A to BODY_DAMAGED residual → enable formation.
    {
        let o = logic.host_object_mut(a).unwrap();
        o.active_body_ledger.health.current = 50.0;
    }
    logic.set_current_frame(30);
    logic.update_tensile_formations();
    assert!(
        logic.tensile_formation_registry().enables > 0
            || logic
                .host_object(a)
                .and_then(|o| o.squad.tensile_formation.as_ref().map(|t| t.enabled))
                .unwrap_or(false),
        "damage must enable tensile formation"
    );
    // Advance life to rubble.
    {
        let o = logic.host_object_mut(a).unwrap();
        if let Some(tf) = o.squad.tensile_formation.as_mut() {
            tf.enabled = true;
            tf.life = TENSILE_LIFE_MAX;
        }
    }
    logic.set_current_frame(400);
    logic.update_tensile_formations();
    assert!(
        logic.tensile_formation_registry().rubbles > 0
            || logic
                .host_object(a)
                .and_then(|o| o.squad.tensile_formation.as_ref().map(|t| t.rubble))
                .unwrap_or(false),
        "life>300 must rubble"
    );
}

/// CPP TensileFormationUpdate.cpp:~243 life>300 →
/// `body->setDamageState(BODY_RUBBLE)` (ActiveBody.cpp:216-239 → internalChangeHealth
/// → effectivelyDead) with NO onDie / destroyObject. Drives the host tensile
/// update, not a bare internal_change_health call.
#[test]
fn tensile_update_rubble_sets_body_rubble_without_destroy_object() {
    use generals_sim::object::BodyDamageType;
    use crate::game_logic::host_tensile_formation::TENSILE_LIFE_MAX;

    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("AvalancheChunk");
    tpl.set_health(100.0);
    logic.definitions.templates.insert("AvalancheChunk".to_string(), tpl);
    let a = logic
        .create_object("AvalancheChunk", Team::Neutral, Vec3::new(0.0, 10.0, 0.0))
        .expect("chunk");
    {
        let o = logic.host_object_mut(a).unwrap();
        assert_ne!(o.active_body_ledger.body_damage_state, BodyDamageType::Rubble);
        let tf = o.squad.tensile_formation.as_mut().expect("tensile module");
        tf.enabled = true;
        tf.life = TENSILE_LIFE_MAX;
    }
    logic.set_current_frame(400);
    logic.update_tensile_formations();

    let o = logic
        .host_object(a)
        .expect("rubble object must remain present");
    assert!(
        o.squad.tensile_formation.as_ref().unwrap().rubble,
        "life>300 must rubble"
    );
    assert_eq!(
        o.active_body_ledger.body_damage_state,
        BodyDamageType::Rubble,
        "tensile rubble must setDamageState(BODY_RUBBLE)"
    );
    assert_eq!(o.active_body_ledger.health.current, 0.0);
    assert!(o.status.effectively_dead, "BODY_RUBBLE → effectivelyDead");
    assert!(!o.status.destroyed, "rubble is not destroyObject");
    assert!(!o.status.on_die_started, "rubble does not run onDie");
    assert!(!logic.has_pending_destroy_work());
    for _ in 0..3 {
        logic.complete_presentation_observations();
        let frame =
            crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0)
                .unwrap();
        let rubble = frame.objects.iter().find(|row| row.id == a).unwrap();
        assert_eq!(rubble.health_current, 0.0);
        assert_eq!(
            rubble.damage.body_damage_state,
            BodyDamageType::Rubble.ordinal()
        );
    }
    let owner = logic.host_object(a).unwrap();
    assert!(!owner.status.destroyed);
    assert!(!owner.status.on_die_started);
    assert!(!logic.has_pending_destroy_work());
}

#[test]
fn upgrade_die_removes_producer_drone_upgrade() {
    let mut game_logic = GameLogic::new();
    super::super::super::super::world_combat::slaved_update_tests::install_slave_fixture(
        &mut game_logic,
        crate::game_logic::host_slave_drones::SlaveDroneKind::Scout,
    );
    ensure_test_tank_template(&mut game_logic);
    // Humvee-like master.
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    humvee.set_primary_weapon_name("HumveeGun");
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(200.0);
    game_logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let master_id = game_logic
        .create_object("AmericaVehicleHumvee", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("humvee");
    // C++ Object::giveUpgrade sets the master bit before ObjectCreationUpgrade.
    game_logic
        .objects
        .get_mut(&master_id)
        .unwrap()
        .apply_upgrade_tag(crate::game_logic::host_slave_drones::UPGRADE_AMERICA_SCOUT_DRONE);
    let drone_id = game_logic
        .attach_slave_drone(
            master_id,
            crate::game_logic::host_slave_drones::SlaveDroneKind::Scout,
        )
        .expect("scout drone");
    {
        let m = game_logic.host_object(master_id).unwrap();
        assert!(
            m.has_upgrade_tag(crate::game_logic::host_slave_drones::UPGRADE_AMERICA_SCOUT_DRONE)
        );
    }
    {
        let d = game_logic.host_object(drone_id).unwrap();
        assert_eq!(d.work.producer_id, Some(master_id));
        assert!(d.life.death_effects.upgrade_die.is_some());
    }
    // Kill drone → UpgradeDie frees master upgrade.
    // The authored callback is onDie; direct destroyObject does not invoke it.
    let _ = game_logic.apply_owned_kill(
        drone_id,
        crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
    );
    assert!(
        game_logic
            .host_object(drone_id)
            .unwrap()
            .status
            .on_die_started
    );
    let m = game_logic.host_object(master_id).unwrap();
    assert!(
        !m.has_upgrade_tag(crate::game_logic::host_slave_drones::UPGRADE_AMERICA_SCOUT_DRONE),
        "UpgradeDie must remove producer upgrade"
    );
}

#[test]
fn attach_slave_drone_uses_authored_upgrade_die_without_kind_name_fallback() {
    // C++ UpgradeDie is bound only from the drone Object's authored module
    // (UpgradeDieModuleData::m_upgradeName); attach never names one by kind.
    use crate::game_logic::host_slave_drones::SlaveDroneKind;
    let mut game_logic = GameLogic::new();
    super::super::super::super::world_combat::slaved_update_tests::install_slave_fixture(
        &mut game_logic,
        SlaveDroneKind::Scout,
    );
    let name = SlaveDroneKind::Scout.template_name();
    // Drop only the authored Die modules; keep the admitted receiving
    // definition bound so create reuses this exact template.
    let definition = game_logic
        .definitions.object_content.receiving_object_definitions
        .as_ref()
        .and_then(|definitions| definitions.get(name))
        .cloned();
    let template = game_logic.definitions.templates.get_mut(name).expect("scout template");
    template.modules.native_die_declarations = None;
    if definition.is_some() {
        template.modules.receiving_object_definition = definition;
    }
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    game_logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let master_id = game_logic
        .create_object("AmericaVehicleHumvee", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("humvee");
    let drone_id = game_logic
        .attach_slave_drone(master_id, SlaveDroneKind::Scout)
        .expect("scout drone");
    assert!(
        game_logic.host_object(drone_id).unwrap().life.death_effects.upgrade_die.is_none(),
        "drone without authored UpgradeDie must not get a kind-name UpgradeDie"
    );
}
