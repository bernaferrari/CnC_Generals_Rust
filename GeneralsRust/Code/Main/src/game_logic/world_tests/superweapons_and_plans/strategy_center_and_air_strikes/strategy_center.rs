use super::*;

fn admit_strategy_center_gun_weapon_catalog(logic: &mut GameLogic) {
    let catalog = generals_sim::weapon::WeaponCatalog::from_ini_sources([(
        STRATEGY_CENTER_GUN_WEAPON_INI,
        generals_sim::weapon::WeaponDefinitionLoadType::Normal,
    )])
    .expect("StrategyCenterGun catalog");
    logic.rules.combat_rules.weapon_definition_base = Some(catalog.clone());
    logic.rules.combat_rules.weapon_definitions = Some(catalog);
}

#[test]
fn strategy_center_turret_mood_matrix_sleep_passive() {
    use crate::game_logic::host_strategy_center::{
        HostAiAttitude, HostBattlePlan, STRATEGY_CENTER_FIRE_PITCH_DEG,
        STRATEGY_CENTER_GUN_MIN_RANGE, STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG,
        STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG, strategy_center_turret_bone_drawable,
        strategy_center_vision_object_spawn_enabled_in_retail,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    let mut sc_template = ThingTemplate::new("AmericaStrategyCenter");
    sc_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSStrategyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0);
    game_logic
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), sc_template);
    if !game_logic.roster.players.contains_key(&0) {
        game_logic.add_player(Player::new(0, Team::USA, "USA", true));
    }

    let sc_id = game_logic
        .create_object("AmericaStrategyCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("strategy center");
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::Bombardment, Some(sc_id),));
    advance_battle_plan_door_to_active(&mut game_logic);

    let enemy_id = game_logic
        .create_object(
            "TestTank",
            Team::GLA,
            Vec3::new(STRATEGY_CENTER_GUN_MIN_RANGE + 50.0, 0.0, 0.0),
        )
        .expect("enemy");

    // --- Sleep: IgnoreAll → no mood-target acquire ---
    let frame = game_logic.timing.frame;
    {
        let sc = game_logic.host_object_mut(sc_id).expect("sc");
        sc.targeting.target = None;
        sc.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        sc.set_status_attacking(false);
        sc.turrets.turret_ai.turret_mood_target = false;
        sc.set_ai_attitude(HostAiAttitude::Sleep);
        sc.condition.damage.last_damage_source = None;
        sc.turrets.turret_ai.turret_angle_deg = STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG;
        sc.turrets.turret_ai.turret_pitch_deg = STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG;
        sc.turrets.turret_ai.turret_idle_scanning = false;
        sc.turrets.turret_ai.turret_holding = false;
        sc.turrets.turret_ai.turret_idle_recentering = false;
    }
    let frame = game_logic.timing.frame;
    let _ = game_logic.tick_turret_state_machine(sc_id, frame as f32 * LOGIC_FRAME_TIMESTEP, frame);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    {
        let sc = game_logic.host_object(sc_id).expect("sc");
        assert!(
            !sc.turrets.turret_ai.turret_mood_target,
            "Sleep mood residual must not auto-acquire"
        );
        assert!(sc.targeting.target.is_none());
    }

    // --- Passive without last damage: WaitForAttack blocks free acquire ---
    let frame = game_logic.timing.frame;
    {
        let sc = game_logic.host_object_mut(sc_id).expect("sc");
        sc.set_ai_attitude(HostAiAttitude::Passive);
        sc.condition.damage.last_damage_source = None;
        sc.turrets.turret_ai.turret_mood_target = false;
        sc.targeting.target = None;
        sc.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        sc.set_status_attacking(false);
    }
    let frame = game_logic.timing.frame;
    let _ = game_logic.tick_turret_state_machine(sc_id, frame as f32 * LOGIC_FRAME_TIMESTEP, frame);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    {
        let sc = game_logic.host_object(sc_id).expect("sc");
        assert!(
            !sc.turrets.turret_ai.turret_mood_target,
            "Passive without last damage must not free-acquire"
        );
    }

    // --- Passive with last damage source = enemy → retaliate residual ---
    let frame = game_logic.timing.frame;
    {
        let sc = game_logic.host_object_mut(sc_id).expect("sc");
        sc.set_ai_attitude(HostAiAttitude::Passive);
        sc.condition.damage.last_damage_source = Some(enemy_id);
        sc.turrets.turret_ai.turret_mood_target = false;
        sc.targeting.target = None;
        sc.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        sc.set_status_attacking(false);
    }
    let frame = game_logic.timing.frame;
    let _ = game_logic.tick_turret_state_machine(sc_id, frame as f32 * LOGIC_FRAME_TIMESTEP, frame);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    {
        let sc = game_logic.host_object(sc_id).expect("sc");
        assert!(
            sc.turrets.turret_ai.turret_mood_target,
            "Passive WaitForAttack residual must retaliate vs last damage source"
        );
        {
            assert_eq!(sc.targeting.target, Some(enemy_id));
        }
        assert!(
            (sc.turrets.turret_ai.turret_pitch_deg - STRATEGY_CENTER_FIRE_PITCH_DEG).abs() < 0.01,
            "passive retaliate aims FirePitch, got {}",
            sc.turrets.turret_ai.turret_pitch_deg
        );
        // Bone pitch drawable residual from TurretAI angles.
        let bone = strategy_center_turret_bone_drawable(sc.turrets.turret_ai.turret_angle_deg, sc.turrets.turret_ai.turret_pitch_deg);
        assert!((bone.pitch_deg - STRATEGY_CENTER_FIRE_PITCH_DEG).abs() < 0.01);
        assert!(
            bone.is_natural,
            "mood acquisition leaves the initial natural pose unchanged"
        );
        assert_eq!(sc.turrets.turret_ai.turret_target_id, Some(enemy_id));
        assert_eq!(
            sc.turrets.turret_ai.turret_substate,
            crate::game_logic::object::TurretSubState::Aim
        );
    }

    // VisionObjectName createVisionObject disabled in retail C++.
    assert!(!strategy_center_vision_object_spawn_enabled_in_retail());
}

#[test]
fn strategy_center_bombardment_turret_fire() {
    use crate::game_logic::host_strategy_center::{
        HostBattlePlan, STRATEGY_CENTER_GUN_DAMAGE, STRATEGY_CENTER_GUN_MIN_RANGE,
        STRATEGY_CENTER_GUN_RANGE,
    };

    let mut game_logic = GameLogic::new();

    // Retail Weapon.ini:129040 — WeaponSet::getAbleToUseWeaponAgainstTarget
    // resolves the authored template's DamageType/AntiMask from the receiving catalog.
    admit_strategy_center_gun_weapon_catalog(&mut game_logic);

    // Authored ProjectileObject fire spawns the retail shell object
    // (WeaponObjects.ini:542192 — KindOf PROJECTILE + MissileAIUpdate).
    game_logic.rules.combat_rules.projectile_definitions =
        crate::game_logic::projectile_definitions::fixture_projectile_definitions();
    game_logic.admit_default_locomotors_if_unadmitted();
    let mut shell_tpl = ThingTemplate::new("StrategyCenterArtilleryShell");
    shell_tpl
        .add_kind_of(KindOf::Projectile)
        .add_kind_of(KindOf::Aircraft)
        .set_health(100.0);
    game_logic
        .definitions.templates
        .insert("StrategyCenterArtilleryShell".to_string(), shell_tpl);

    let mut sc_template = ThingTemplate::new("AmericaStrategyCenter");
    sc_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSStrategyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0)
        // Retail FactionBuilding.ini:305730-305734 — WeaponSet Conditions=None
        // authors PRIMARY StrategyCenterGun so WeaponSet::getAbleToUseWeapon-
        // AgainstTarget resolves the template's DamageType/AntiMask.
        .set_primary_weapon_name(
            crate::game_logic::host_strategy_center::STRATEGY_CENTER_GUN_WEAPON,
        );
    game_logic
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), sc_template);

    ensure_test_tank_template(&mut game_logic);

    // Ensure USA player exists for player_id_for_team residual gate.
    if !game_logic.roster.players.contains_key(&0) {
        game_logic.add_player(Player::new(0, Team::USA, "USA", true));
    } else if let Some(p) = game_logic.roster.players.get_mut(&0) {
        p.team = Team::USA;
    }

    let sc_id = game_logic
        .create_object("AmericaStrategyCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("strategy center");
    rest_strategy_center_turret_at_natural_pose(&mut game_logic, sc_id);

    // Retail WeaponSet Conditions=None always binds StrategyCenterGun;
    // Bombardment gates the turret residual, not weapon presence.
    {
        let sc = game_logic.host_object(sc_id).expect("sc");
        assert!(sc.armament.weapon.is_some(), "authored PRIMARY bound at create");
        assert!(
            !game_logic.strategy_center_bombardment_turret_active(sc_id),
            "turret residual inactive without Bombardment"
        );
    }

    // Enemy in range band (min 100, max 400).
    let enemy_id = game_logic
        .create_object(
            "TestTank",
            Team::GLA,
            Vec3::new(STRATEGY_CENTER_GUN_MIN_RANGE + 50.0, 0.0, 0.0),
        )
        .expect("enemy");
    {
        let e = game_logic.host_object_mut(enemy_id).expect("enemy");
        e.active_body_ledger.health.current = e.active_body_ledger.health.maximum; // full
    }
    let enemy_hp_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;

    // Too-close enemy (inside min range) must not be preferred when
    // a legal in-band target exists; still create for range-band honesty.
    let close_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .expect("close enemy");
    let close_hp_before = game_logic.host_object(close_id).unwrap().active_body_ledger.health.current;

    // PartitionManager::update fills the dirty cells so the shell's detonation
    // splash lookup can find both enemies (retail ticks it every frame).
    game_logic
        .update_owned_partition_with_effects(&mut Default::default())
        .expect("partition drain");

    assert_eq!(game_logic.battle_plans().turret_fire_count(), 0);

    // Activate Bombardment → equip StrategyCenterGun only after unpack ACTIVE.
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::Bombardment, Some(sc_id),));
    assert!(
        !game_logic.strategy_center_bombardment_turret_active(sc_id),
        "turret residual must stay gated during UNPACKING"
    );
    advance_battle_plan_door_to_active(&mut game_logic);
    {
        let sc = game_logic.host_object(sc_id).expect("sc");
        let w = sc
            .armament.weapon
            .as_ref()
            .expect("Bombardment ACTIVE must equip StrategyCenterGun");
        assert!(
            (w.damage - STRATEGY_CENTER_GUN_DAMAGE).abs() < 0.001,
            "StrategyCenterGun damage residual 200"
        );
        assert!(
            (w.range - STRATEGY_CENTER_GUN_RANGE).abs() < 0.001,
            "StrategyCenterGun range residual 400"
        );
        assert!(
            (w.min_range - STRATEGY_CENTER_GUN_MIN_RANGE).abs() < 0.001,
            "StrategyCenterGun min range residual 100"
        );
    }

    // Fire residual (force readiness: last_fire_time far past).
    let frame = game_logic.timing.frame;
    {
        let sc = game_logic.host_object_mut(sc_id).expect("sc");
        if let Some(w) = sc.armament.weapon.as_mut() {
            w.last_fire_time = -100.0;
        }
        sc.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    // Natural angles before fire.
    {
        use crate::game_logic::host_strategy_center::{
            STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG, STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
            turret_angles_are_natural,
        };
        let sc = game_logic.host_object(sc_id).expect("sc");
        assert!(
            turret_angles_are_natural(sc.turrets.turret_ai.turret_angle_deg, sc.turrets.turret_ai.turret_pitch_deg),
            "turret residual starts at NaturalTurretAngle/Pitch"
        );
        assert!((sc.turrets.turret_ai.turret_angle_deg - STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG).abs() < 0.01);
        assert!((sc.turrets.turret_ai.turret_pitch_deg - STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG).abs() < 0.01);
    }

    for _ in 0..90 {
        let frame = game_logic.timing.frame;
        let _ =
            game_logic.tick_turret_state_machine(sc_id, frame as f32 * LOGIC_FRAME_TIMESTEP, frame);
        game_logic
            .tick_battle_plan_door()
            .expect("valid battle-plan test state");
        // Authored StrategyCenterArtilleryShell WeaponSpeed 150 — drain the
        // projectile flight so its impact damage lands like retail.
        step_authored_combat(&mut game_logic, &[sc_id, enemy_id, close_id]);
        if game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current < enemy_hp_before {
            break;
        }
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
    }

    assert!(
        game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current < enemy_hp_before,
        "the authored StrategyCenterGun discharge must fire and damage its target"
    );
    // Pitch/yaw aim: after fire, angles leave natural toward target.
    {
        use crate::game_logic::host_strategy_center::{
            STRATEGY_CENTER_FIRE_PITCH_DEG, turret_angles_are_natural,
        };
        let sc = game_logic.host_object(sc_id).expect("sc");
        assert!(
            !turret_angles_are_natural(sc.turrets.turret_ai.turret_angle_deg, sc.turrets.turret_ai.turret_pitch_deg),
            "fire residual must aim turret off NaturalTurretAngle"
        );
        assert!(
            (sc.turrets.turret_ai.turret_pitch_deg - STRATEGY_CENTER_FIRE_PITCH_DEG).abs() < 0.01,
            "FirePitch residual 45"
        );
    }

    let enemy_hp_after = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    {
        assert!(
            enemy_hp_after < enemy_hp_before - 50.0,
            "in-range enemy must take authored StrategyCenterGun damage, before={enemy_hp_before} after={enemy_hp_after}"
        );
    }

    // Close enemy may take splash if within 25 of impact (impact is on far enemy at x=150).
    // At x=20 vs impact x=150 → no splash. Must remain undamaged by min-range gate.
    let close_hp_after = game_logic.host_object(close_id).unwrap().active_body_ledger.health.current;
    assert!(
        (close_hp_after - close_hp_before).abs() < 0.001,
        "min-range residual must not target close enemy as primary"
    );

    // Switch to HoldTheLine → PACKING clears turret residual immediately.
    // Ensure turret is natural (busy + pitch/yaw) so pack starts without recenter.
    let frame = game_logic.timing.frame;
    {
        use crate::game_logic::host_strategy_center::{
            STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG, STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
        };
        let sc = game_logic.host_object_mut(sc_id).expect("sc");
        sc.targeting.target = None;
        sc.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        sc.set_status_attacking(false);
        sc.turrets.turret_ai.turret_angle_deg = STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG;
        sc.turrets.turret_ai.turret_pitch_deg = STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG;
        if let Some(w) = sc.armament.weapon.as_mut() {
            w.last_fire_time = -100.0;
        }
    }
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::HoldTheLine, Some(sc_id),));
    {
        let sc = game_logic.host_object(sc_id).expect("sc");
        assert!(
            sc.armament.weapon.is_none(),
            "PACKING residual must disable StrategyCenterGun"
        );
    }
}

#[test]
fn strategy_center_gun_scatter_misses_infantry() {
    use crate::game_logic::host_strategy_center::{
        HostBattlePlan, STRATEGY_CENTER_GUN_MIN_RANGE, STRATEGY_CENTER_GUN_SCATTER,
        STRATEGY_CENTER_GUN_SCATTER_VS_INFANTRY,
    };

    let mut logic = GameLogic::new();

    // Authored ProjectileObject fire spawns the retail shell object
    // (WeaponObjects.ini:542192 — KindOf PROJECTILE + MissileAIUpdate).
    // Install the profile and admit the locomotor catalog before Object
    // content so the shell's SET_NORMAL binding resolves.
    logic.rules.combat_rules.projectile_definitions =
        crate::game_logic::projectile_definitions::fixture_projectile_definitions();
    logic.admit_default_locomotors_if_unadmitted();
    let mut shell_tpl = ThingTemplate::new("StrategyCenterArtilleryShell");
    shell_tpl
        .add_kind_of(KindOf::Projectile)
        .add_kind_of(KindOf::Aircraft)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("StrategyCenterArtilleryShell".to_string(), shell_tpl);

    ensure_test_infantry_template(&mut logic);
    ensure_test_tank_template(&mut logic);

    // Same receiving catalog admission as the Bombardment fixture: the owned
    // world catalog is the production WeaponSet source, not a scoped legacy store.
    admit_strategy_center_gun_weapon_catalog(&mut logic);

    let mut sc_template = ThingTemplate::new("AmericaStrategyCenter");
    sc_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSStrategyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0)
        // Retail FactionBuilding.ini:305730-305734 — WeaponSet Conditions=None
        // authors PRIMARY StrategyCenterGun.
        .set_primary_weapon_name(
            crate::game_logic::host_strategy_center::STRATEGY_CENTER_GUN_WEAPON,
        );
    logic
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), sc_template);

    if !logic.roster.players.contains_key(&0) {
        logic.add_player(Player::new(0, Team::USA, "USA", true));
    } else if let Some(p) = logic.roster.players.get_mut(&0) {
        p.team = Team::USA;
    }

    let sc_id = logic
        .create_object(
            "AmericaStrategyCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("strategy center");
    rest_strategy_center_turret_at_natural_pose(&mut logic, sc_id);

    let inf = logic
        .create_object(
            "TestInfantry",
            Team::GLA,
            glam::Vec3::new(STRATEGY_CENTER_GUN_MIN_RANGE + 50.0, 0.0, 0.0),
        )
        .expect("inf");
    if let Some(o) = logic.objects.get_mut(&inf) {
        o.set_selection_radius(0.5);
    }
    // PartitionManager::update fills the dirty cells so the shell's detonation
    // splash lookup can find the infantry (retail ticks it every frame).
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .expect("partition drain");

    assert!(logic.activate_battle_plan(0, HostBattlePlan::Bombardment, Some(sc_id)));
    advance_battle_plan_door_to_active(&mut logic);
    assert!(logic.host_object(sc_id).unwrap().armament.weapon.is_some());

    if let Some(o) = logic.objects.get_mut(&sc_id) {
        if let Some(w) = o.armament.weapon.as_mut() {
            w.last_fire_time = -100.0;
        }
    }

    let mut infantry_scatter_seen = false;
    for _ in 0..90 {
        let frame = logic.timing.frame;
        let _ = logic.tick_turret_state_machine(sc_id, frame as f32 * LOGIC_FRAME_TIMESTEP, frame);
        logic
            .tick_battle_plan_door()
            .expect("valid battle-plan test state");
        logic.update_combat(&[sc_id, inf], LOGIC_FRAME_TIMESTEP).expect("combat frame");
        let victim_pos = logic.objects[&inf].get_position();
        if let Some(shot) = logic
            .weapons.combat_system
            .projectiles_snapshot()
            .iter()
            .find(|shot| shot.projectile_object_name == "StrategyCenterArtilleryShell")
        {
            assert_eq!(
                shot.target_id, None,
                "positive ScatterRadius makes Weapon.cpp aim at a coordinate rather than the victim"
            );
            let offset = shot.target_position - victim_pos;
            assert!(
                glam::Vec2::new(offset.x, offset.z).length() > 0.1,
                "the live logic-RNG scatter goal differs from the infantry position"
            );
            infantry_scatter_seen = true;
        }
        logic.apply_owned_projectileless_delayed_damage().unwrap();
        let _ = logic.update_owned_projectile_impacts(LOGIC_FRAME_TIMESTEP).unwrap();
        if infantry_scatter_seen {
            break;
        }
        logic.timing.frame = logic.timing.frame.saturating_add(1);
    }

    assert!(
        infantry_scatter_seen,
        "authored StrategyCenterGun scatter must be visible on the projectile flight"
    );
    for _ in 0..120 {
        if logic.weapons.combat_system.projectile_count() == 0 { break; }
        let _ = logic.update_owned_projectile_impacts(LOGIC_FRAME_TIMESTEP).unwrap();
    }
    assert!((STRATEGY_CENTER_GUN_SCATTER - 15.0).abs() < 0.01);
    assert!((STRATEGY_CENTER_GUN_SCATTER_VS_INFANTRY - 15.0).abs() < 0.01);

    // Non-infantry still exercises scatter (base radius 15) and can hit splash.
    let _ = logic.mark_object_for_destruction(inf, None);
    logic.process_destroy_list();
    let tank = logic
        .create_object(
            "TestTank",
            Team::GLA,
            glam::Vec3::new(STRATEGY_CENTER_GUN_MIN_RANGE + 50.0, 0.0, 0.0),
        )
        .expect("tank");
    if let Some(o) = logic.objects.get_mut(&sc_id) {
        if let Some(w) = o.armament.weapon.as_mut() {
            w.last_fire_time = -100.0;
        }
    }
    let mut vehicle_scatter_seen = false;
    for _ in 0..240 {
        let frame = logic.timing.frame;
        let _ = logic.tick_turret_state_machine(sc_id, frame as f32 * LOGIC_FRAME_TIMESTEP, frame);
        logic
            .tick_battle_plan_door()
            .expect("valid battle-plan test state");
        logic.update_combat(&[sc_id, tank], LOGIC_FRAME_TIMESTEP).expect("combat frame");
        let victim_pos = logic.objects[&tank].get_position();
        if let Some(shot) = logic
            .weapons.combat_system
            .projectiles_snapshot()
            .iter()
            .find(|shot| shot.projectile_object_name == "StrategyCenterArtilleryShell")
        {
            assert_eq!(shot.target_id, None);
            let offset = shot.target_position - victim_pos;
            assert!(
                glam::Vec2::new(offset.x, offset.z).length() > 0.1,
                "vehicle target still consumes base ScatterRadius on the authored projectile"
            );
            vehicle_scatter_seen = true;
        }
        logic.apply_owned_projectileless_delayed_damage().unwrap();
        let _ = logic.update_owned_projectile_impacts(LOGIC_FRAME_TIMESTEP).unwrap();
        if vehicle_scatter_seen {
            break;
        }
        logic.timing.frame = logic.timing.frame.saturating_add(1);
    }

    assert!(
        vehicle_scatter_seen,
        "vehicle target still peels base ScatterRadius through the live projectile"
    );
    let _ = tank;
}

#[test]
fn strategy_center_stealth_detector_enable() {
    use crate::game_logic::host_strategy_center::{
        HostBattlePlan, STRATEGY_CENTER_STEALTH_DETECTION_RANGE,
        STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES,
    };

    let mut game_logic = GameLogic::new();
    // DetectionRange 500 needs both targets inside the strict playable extent;
    // the default 512x512 fixture world would reject x=400/600 as off-map.
    game_logic.override_world_size(2000.0, 2000.0);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::China);

    let mut sc_template = ThingTemplate::new("AmericaStrategyCenter");
    sc_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSStrategyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0);
    sc_template.vision.sight_range = 400.0;
    game_logic.definitions.templates.get_mut("TestTank").unwrap().stealth.stealth_update =
        Some(crate::game_logic::object::StealthUpdateData {
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        });
    game_logic
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), sc_template);

    let sc_id = game_logic
        .create_object("AmericaStrategyCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("strategy center");
    {
        // InitiallyDisabled residual: Strategy Center is not a detector until S&D.
        let sc = game_logic.host_object_mut(sc_id).expect("sc");
        sc.sensors.detector.enabled = false;
        sc.sensors.detector.range = 0.0;
        sc.identity.object_type = ObjectType::Building;
    }

    // Stealthed enemy inside DetectionRange 500.
    let near_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(400.0, 0.0, 0.0))
        .expect("near stealthed");
    {
        let frame = game_logic.timing.frame;
        let e = game_logic.host_object_mut(near_id).expect("near");
        e.apply_grant_stealth(frame);
        assert!(e.is_effectively_stealthed());
    }
    // Stealthed enemy outside DetectionRange 500.
    let far_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(600.0, 0.0, 0.0))
        .expect("far stealthed");
    {
        let frame = game_logic.timing.frame;
        let e = game_logic.host_object_mut(far_id).expect("far");
        e.apply_grant_stealth(frame);
    }
    assert!(!game_logic.host_object(sc_id).unwrap().status.off_map);
    assert!(!game_logic.host_object(near_id).unwrap().status.off_map);
    assert!(!game_logic.host_object(far_id).unwrap().status.off_map);

    // Without S&D: detector off → no residual detect.
    assert!(!game_logic.host_object(sc_id).unwrap().sensors.detector.enabled);
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        game_logic
            .host_object(near_id)
            .unwrap()
            .is_effectively_stealthed(),
        "InitiallyDisabled residual must not detect before S&D"
    );

    // Activate SearchAndDestroy → DetectionRange 500 + is_detector after ACTIVE.
    assert_eq!(game_logic.battle_plans().stealth_detector_enable_count(), 0);
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::SearchAndDestroy, Some(sc_id),));
    assert!(
        !game_logic.host_object(sc_id).unwrap().sensors.detector.enabled,
        "StealthDetector must wait for unpack ACTIVE residual"
    );
    advance_battle_plan_door_to_active(&mut game_logic);
    assert_eq!(
        game_logic.battle_plans().stealth_detector_enable_count(),
        1,
        "S&D ACTIVE must enable StealthDetector residual"
    );
    {
        let sc = game_logic.host_object(sc_id).expect("sc");
        assert!(sc.sensors.detector.enabled, "S&D must enable StealthDetector residual");
        assert!(
            (sc.sensors.detector.range - STRATEGY_CENTER_STEALTH_DETECTION_RANGE).abs() < 0.1,
            "DetectionRange residual must be 500, got {}",
            sc.sensors.detector.range
        );
        assert_eq!(
            sc.sensors.detector.rate_frames, STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES,
            "DetectionRate residual must be 15 frames"
        );
        assert_eq!(
            sc.sensors.detector.next_scan_frame, 0,
            "setSDEnabled residual first scan must be immediate"
        );
    }

    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        game_logic.stealth_detector_rate_scans() > 0,
        "DetectionRate residual must record a scan"
    );
    assert!(game_logic.host_object(near_id).unwrap().is_effectively_stealthed());
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        !game_logic
            .host_object(near_id)
            .unwrap()
            .is_effectively_stealthed(),
        "near stealthed enemy must be detected at DetectionRange 500"
    );
    assert!(
        game_logic
            .host_object(far_id)
            .unwrap()
            .is_effectively_stealthed(),
        "far stealthed enemy beyond 500 must remain undetected"
    );
    // After first scan, next DetectionRate wake is frame + 15.
    {
        let sc = game_logic.host_object(sc_id).expect("sc");
        assert_eq!(
            sc.sensors.detector.next_scan_frame,
            game_logic.timing.frame + STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES,
            "DetectionRate residual must sleep 15 frames after scan"
        );
    }

    // Leave S&D → PACKING setSDEnabled(false) residual.
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::Bombardment, Some(sc_id),));
    {
        let sc = game_logic.host_object(sc_id).expect("sc");
        assert!(
            !sc.sensors.detector.enabled,
            "PACKING residual must disable StealthDetector"
        );
        assert!(
            sc.sensors.detector.range.abs() < 0.1,
            "PACKING residual must clear DetectionRange residual"
        );
        assert_eq!(
            sc.sensors.detector.rate_frames, 0,
            "PACKING residual must clear DetectionRate residual"
        );
    }
    assert!(
        game_logic.battle_plans().stealth_detector_disable_count() >= 1,
        "must record StealthDetector disable honesty"
    );

    // A new grant does not clear detection; wait for the existing timer.
    {
        let frame = game_logic.timing.frame;
        let e = game_logic.host_object_mut(near_id).expect("near");
        e.apply_grant_stealth(frame);
    }
    game_logic.timing.frame = game_logic.host_object(near_id).unwrap().sensors.stealth_update.detection_expires_frame;
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        game_logic
            .host_object(near_id)
            .unwrap()
            .is_effectively_stealthed(),
        "disabled StealthDetector residual must not detect"
    );
}

#[test]
fn strategy_center_stealth_detector_detection_rate() {
    use crate::game_logic::host_strategy_center::{
        HostBattlePlan, STRATEGY_CENTER_STEALTH_DETECTION_HOLD_FRAMES,
        STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    game_logic.definitions.templates.get_mut("TestTank").unwrap().stealth.stealth_update =
        Some(crate::game_logic::object::StealthUpdateData {
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        });
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::China);

    let mut sc_template = ThingTemplate::new("AmericaStrategyCenter");
    sc_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSStrategyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0);
    sc_template.vision.sight_range = 400.0;
    game_logic
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), sc_template);

    let sc_id = game_logic
        .create_object("AmericaStrategyCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("strategy center");
    {
        let sc = game_logic.host_object_mut(sc_id).expect("sc");
        sc.sensors.detector.enabled = false;
        sc.sensors.detector.range = 0.0;
        sc.identity.object_type = ObjectType::Building;
    }

    let enemy_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(200.0, 0.0, 0.0))
        .expect("stealthed enemy");
    {
        let frame = game_logic.timing.frame;
        let e = game_logic.host_object_mut(enemy_id).expect("enemy");
        e.apply_grant_stealth(frame);
    }

    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::SearchAndDestroy, Some(sc_id),));
    advance_battle_plan_door_to_active(&mut game_logic);

    // Frame 0: immediate first DetectionRate residual scan.
    game_logic.timing.frame = 0;
    let scans_before = game_logic.stealth_detector_rate_scans();
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        game_logic.stealth_detector_rate_scans() > scans_before,
        "first DetectionRate residual scan must fire immediately"
    );
    {
        let e = game_logic.host_object(enemy_id).expect("enemy");
        assert!(!e.status.detected, "the scan only marks the detection timer");
        assert_eq!(
            e.sensors.stealth_update.detection_expires_frame, STRATEGY_CENTER_STEALTH_DETECTION_HOLD_FRAMES,
            "markAsDetected(rate+1) residual hold must be 16 frames"
        );
    }
    game_logic.timing.frame = 1;
    game_logic.update_stealth_and_detection().unwrap();
    assert!(game_logic.host_object(enemy_id).unwrap().status.detected);
    {
        let sc = game_logic.host_object(sc_id).expect("sc");
        assert_eq!(
            sc.sensors.detector.next_scan_frame, STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES,
            "next scan residual at frame 15"
        );
    }

    // Mid-rate frames: detector sleeps — no new rate scan.
    let scans_after_first = game_logic.stealth_detector_rate_scans();
    game_logic.timing.frame = 7;
    game_logic.update_stealth_and_detection().unwrap();
    assert_eq!(
        game_logic.stealth_detector_rate_scans(),
        scans_after_first,
        "DetectionRate residual must not re-scan mid-sleep"
    );

    // Next DetectionRate wake at frame 15.
    game_logic.timing.frame = STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES;
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        game_logic.stealth_detector_rate_scans() > scans_after_first,
        "DetectionRate residual must re-scan after 15 frames"
    );
    {
        let e = game_logic.host_object(enemy_id).expect("enemy");
        assert!(
            e.status.detected,
            "rate re-scan must refresh detected residual"
        );
        assert_eq!(
            e.sensors.stealth_update.detection_expires_frame,
            STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES
                + STRATEGY_CENTER_STEALTH_DETECTION_HOLD_FRAMES,
            "refresh hold residual = scan_frame + rate + 1"
        );
    }
}

#[test]
fn strategy_center_battle_plan_door_animation() {
    use crate::game_logic::host_strategy_center::{
        BATTLE_PLAN_ANIMATION_FRAMES, HostBattlePlan, HostBattlePlanDoor, HostBattlePlanTransition,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    let mut sc_template = ThingTemplate::new("AmericaStrategyCenter");
    sc_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSStrategyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0);
    game_logic
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), sc_template);

    let sc_id = game_logic
        .create_object("AmericaStrategyCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("strategy center");
    rest_strategy_center_turret_at_natural_pose(&mut game_logic, sc_id);
    let ally_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("ally");
    {
        let u = game_logic.host_object_mut(ally_id).expect("ally");
        crate::fixture_content::arm_with_stats(
            u,
            crate::game_logic::Weapon {
                damage: 20.0,
                range: 100.0,
                reload_time: 0.1,
                ..Default::default()
            },
        );
        u.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    assert_eq!(game_logic.battle_plans().door_transition_count(), 0);

    // First select Bombardment: door OPENING residual; army buffs deferred.
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::Bombardment, Some(sc_id),));
    assert_eq!(
        game_logic.battle_plans().door_transition_count(),
        1,
        "door residual must start on plan select"
    );
    {
        let state = game_logic
            .battle_plans()
            .door_state_for_center(sc_id)
            .expect("door state");
        assert_eq!(state.status, HostBattlePlanTransition::Unpacking);
        assert_eq!(state.door, HostBattlePlanDoor::Door1Opening);
        assert_eq!(
            state.next_ready_frame,
            game_logic.timing.frame + BATTLE_PLAN_ANIMATION_FRAMES
        );
    }
    assert!(
        !game_logic
            .host_object(ally_id)
            .unwrap()
            .armament.bonuses.battle_plan_bombardment,
        "army buff residual must wait for unpack ACTIVE"
    );
    assert_eq!(game_logic.battle_plans().door_active_count(), 0);

    // Advance AnimationTime frames → WAITING_TO_CLOSE + setBattlePlan.
    game_logic.timing.frame = game_logic
        .timing.frame
        .saturating_add(BATTLE_PLAN_ANIMATION_FRAMES);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    assert_eq!(
        game_logic.battle_plans().door_active_count(),
        1,
        "door residual must reach ACTIVE after AnimationTime"
    );
    assert!(
        game_logic
            .host_object(ally_id)
            .unwrap()
            .armament.bonuses.battle_plan_bombardment,
        "ACTIVE residual must apply Bombardment army buffs"
    );
    {
        let state = game_logic
            .battle_plans()
            .door_state_for_center(sc_id)
            .expect("door state");
        assert_eq!(state.status, HostBattlePlanTransition::Active);
        assert_eq!(state.door, HostBattlePlanDoor::Door1WaitingToClose);
    }

    // Plan switch → PACKING door1 CLOSING residual; clears buffs immediately.
    let pack_frame = game_logic.timing.frame;
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::HoldTheLine, Some(sc_id),));
    {
        let state = game_logic
            .battle_plans()
            .door_state_for_center(sc_id)
            .expect("door state");
        assert_eq!(state.status, HostBattlePlanTransition::Packing);
        assert_eq!(state.door, HostBattlePlanDoor::Door1Closing);
        assert_eq!(
            state.next_ready_frame,
            pack_frame + BATTLE_PLAN_ANIMATION_FRAMES
        );
    }
    assert!(
        !game_logic
            .host_object(ally_id)
            .unwrap()
            .has_battle_plan_bonus(),
        "PACKING residual must clear army buffs (setBattlePlan NONE)"
    );

    // Pack complete enters IDLE for that update; with TransitionIdleTime 0
    // the next update begins unpacking HoldTheLine DOOR_2 OPENING.
    game_logic.timing.frame = pack_frame.saturating_add(BATTLE_PLAN_ANIMATION_FRAMES);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    {
        let state = game_logic
            .battle_plans()
            .door_state_for_center(sc_id)
            .expect("door state");
        assert_eq!(state.status, HostBattlePlanTransition::Idle);
        assert_eq!(state.door, HostBattlePlanDoor::None);
    }
    game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    {
        let state = game_logic
            .battle_plans()
            .door_state_for_center(sc_id)
            .expect("door state");
        assert_eq!(state.status, HostBattlePlanTransition::Unpacking);
        assert_eq!(state.door, HostBattlePlanDoor::Door2Opening);
    }

    // SearchAndDestroy door residual DOOR_3 after Active.
    game_logic.timing.frame = game_logic
        .timing.frame
        .saturating_add(BATTLE_PLAN_ANIMATION_FRAMES);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    // HoldTheLine now ACTIVE.
    assert!(
        game_logic
            .host_object(ally_id)
            .unwrap()
            .armament.bonuses.battle_plan_hold_the_line
    );
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::SearchAndDestroy, Some(sc_id),));
    // Pack HoldTheLine door2 closing first.
    {
        let state = game_logic
            .battle_plans()
            .door_state_for_center(sc_id)
            .expect("door state");
        assert_eq!(state.door, HostBattlePlanDoor::Door2Closing);
    }
    game_logic.timing.frame = game_logic
        .timing.frame
        .saturating_add(BATTLE_PLAN_ANIMATION_FRAMES);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    {
        let state = game_logic
            .battle_plans()
            .door_state_for_center(sc_id)
            .expect("door state");
        assert_eq!(state.status, HostBattlePlanTransition::Idle);
        assert_eq!(state.door, HostBattlePlanDoor::None);
    }
    game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    {
        let state = game_logic
            .battle_plans()
            .door_state_for_center(sc_id)
            .expect("door state");
        assert_eq!(state.status, HostBattlePlanTransition::Unpacking);
        assert_eq!(state.door, HostBattlePlanDoor::Door3Opening);
    }
}

#[test]
fn strategy_center_delayed_set_battle_plan_and_turret_recenter() {
    use crate::game_logic::host_strategy_center::{
        BATTLE_PLAN_ANIMATION_FRAMES, BATTLE_PLAN_TURRET_RECENTER_FRAMES, HostBattlePlan,
        HostBattlePlanTransition,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    let mut sc_template = ThingTemplate::new("AmericaStrategyCenter");
    sc_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSStrategyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0);
    game_logic
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), sc_template);

    let sc_id = game_logic
        .create_object("AmericaStrategyCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("strategy center");
    let ally_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("ally");
    {
        let u = game_logic.host_object_mut(ally_id).expect("ally");
        crate::fixture_content::arm_with_stats(
            u,
            crate::game_logic::Weapon {
                damage: 20.0,
                range: 100.0,
                reload_time: 0.1,
                ..Default::default()
            },
        );
        u.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    assert_eq!(game_logic.battle_plans().delayed_active_apply_count(), 0);
    assert_eq!(game_logic.battle_plans().turret_recenter_count(), 0);

    // Select Bombardment — no buffs until ACTIVE.
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::Bombardment, Some(sc_id),));
    assert!(
        !game_logic
            .host_object(ally_id)
            .unwrap()
            .has_battle_plan_bonus()
    );
    advance_battle_plan_door_to_active(&mut game_logic);
    assert_eq!(game_logic.battle_plans().delayed_active_apply_count(), 1);
    assert!(
        game_logic
            .host_object(ally_id)
            .unwrap()
            .armament.bonuses.battle_plan_bombardment
    );
    assert!(game_logic.host_object(sc_id).unwrap().armament.weapon.is_some());

    // Make turret non-natural via pitch/yaw (off NaturalTurretAngle)
    // plus busy gate, then switch plan.
    let fire_time = game_logic.timing.frame as f32 * LOGIC_FRAME_TIMESTEP;
    let frame = game_logic.timing.frame;
    {
        use crate::game_logic::host_strategy_center::STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG;
        let sc = game_logic.host_object_mut(sc_id).expect("sc");
        sc.set_ai_state(
            AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        sc.set_status_attacking(true);
        sc.targeting.target = Some(ally_id);
        // 60° off natural → 30 frames at 2 deg/frame residual.
        sc.turrets.turret_ai.turret_angle_deg = STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG + 60.0;
        sc.turrets.turret_ai.turret_pitch_deg = 45.0;
        if let Some(w) = sc.armament.weapon.as_mut() {
            w.last_fire_time = fire_time;
        }
    }
    let switch_frame = game_logic.timing.frame;
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::HoldTheLine, Some(sc_id),));
    assert_eq!(
        game_logic.battle_plans().turret_recenter_count(),
        1,
        "non-natural Bombardment turret must start recenter residual"
    );
    {
        let state = game_logic
            .battle_plans()
            .door_state_for_center(sc_id)
            .expect("door");
        assert!(state.centering_turret);
        assert_eq!(state.status, HostBattlePlanTransition::Active);
        assert_eq!(
            state.next_ready_frame,
            switch_frame + BATTLE_PLAN_TURRET_RECENTER_FRAMES,
            "60° yaw delta → 30 frames at TurretTurnRate 60 deg/s"
        );
    }
    // During recenter: Bombardment buffs still active (not packed yet).
    assert!(
        game_logic
            .host_object(ally_id)
            .unwrap()
            .armament.bonuses.battle_plan_bombardment,
        "recenter residual must not clear army buffs until pack"
    );
    assert!(game_logic.host_object(sc_id).unwrap().armament.weapon.is_some());

    // Step recenter frames: turret angles advance toward natural each tick.
    // 60° at 2 deg/frame → exactly 30 steps to NaturalTurretAngle.
    {
        use crate::game_logic::host_strategy_center::turret_angles_are_natural;
        let mut last_angle = game_logic.host_object(sc_id).unwrap().turrets.turret_ai.turret_angle_deg;
        for step in 1..=BATTLE_PLAN_TURRET_RECENTER_FRAMES {
            game_logic.timing.frame = switch_frame.saturating_add(step);
            let centering = game_logic
                .battle_plans()
                .door_state_for_center(sc_id)
                .map(|s| s.centering_turret)
                .unwrap_or(false);
            assert!(centering, "must still be recentering at step {step}");
            if let Some(sc) = game_logic.host_object_mut(sc_id) {
                let (a, p) = crate::game_logic::host_strategy_center::step_turret_toward_natural(
                    sc.turrets.turret_ai.turret_angle_deg,
                    sc.turrets.turret_ai.turret_pitch_deg,
                );
                sc.turrets.turret_ai.turret_angle_deg = a;
                sc.turrets.turret_ai.turret_pitch_deg = p;
            }
            let a_now = game_logic.host_object(sc_id).unwrap().turrets.turret_ai.turret_angle_deg;
            // Angle should move toward natural (-90 from -30) or already natural.
            assert!(
                a_now <= last_angle + 0.01,
                "recenter residual must step yaw toward natural, {last_angle} → {a_now}"
            );
            last_angle = a_now;
        }
        // After full recenter frames, angles natural residual.
        assert!(
            turret_angles_are_natural(
                game_logic.host_object(sc_id).unwrap().turrets.turret_ai.turret_angle_deg,
                game_logic.host_object(sc_id).unwrap().turrets.turret_ai.turret_pitch_deg,
            ),
            "recenter residual must restore NaturalTurretAngle/Pitch, angle={} pitch={}",
            game_logic.host_object(sc_id).unwrap().turrets.turret_ai.turret_angle_deg,
            game_logic.host_object(sc_id).unwrap().turrets.turret_ai.turret_pitch_deg,
        );
    }

    // Recenter complete → PACKING clears buffs + paralyzes.
    // tick_battle_plan_door also steps angles once more (harmless at natural).
    game_logic.timing.frame = switch_frame.saturating_add(BATTLE_PLAN_TURRET_RECENTER_FRAMES);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    assert!(game_logic.battle_plans().pack_clear_count() >= 1);
    {
        let state = game_logic
            .battle_plans()
            .door_state_for_center(sc_id)
            .expect("door");
        assert_eq!(state.status, HostBattlePlanTransition::Packing);
        assert!(!state.centering_turret);
    }
    assert!(
        !game_logic
            .host_object(ally_id)
            .unwrap()
            .has_battle_plan_bonus(),
        "PACKING after recenter must clear army buffs"
    );
    assert!(game_logic.host_object(sc_id).unwrap().armament.weapon.is_none());
    assert!(
        game_logic
            .host_object(ally_id)
            .unwrap()
            .is_paralyzed_disabled(),
        "PACKING residual must paralyze army (setBattlePlan NONE)"
    );

    // Pack completes to IDLE; the next update starts unpack, then unpack
    // completes to HoldTheLine ACTIVE.
    game_logic.timing.frame = game_logic
        .timing.frame
        .saturating_add(BATTLE_PLAN_ANIMATION_FRAMES);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    game_logic.timing.frame = game_logic
        .timing.frame
        .saturating_add(BATTLE_PLAN_ANIMATION_FRAMES);
    game_logic
        .tick_battle_plan_door()
        .expect("valid battle-plan test state");
    assert!(
        game_logic
            .host_object(ally_id)
            .unwrap()
            .armament.bonuses.battle_plan_hold_the_line,
        "HoldTheLine buffs after full pack+unpack ACTIVE residual"
    );
    assert_eq!(
        game_logic.battle_plans().active_plan_for_player(0),
        Some(HostBattlePlan::HoldTheLine)
    );
}
