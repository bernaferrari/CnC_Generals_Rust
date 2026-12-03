//! Host GameLogic tests — `scatter_and_chain`.
#![allow(unused_imports, non_snake_case, unused_variables, dead_code)]
use super::super::*;
use super::helpers::*;

#[test]
fn continue_attack_range_chains_to_nearby_same_team_target() {
    ensure_host_weapon_store();
    let mut logic = GameLogic::new();
    {
        let mut tmpl = ThingTemplate::new("ContAtk");
        tmpl.primary_weapon_name = Some("DozerMineDisarmingWeapon".into());
        tmpl.add_kind_of(KindOf::Vehicle);
        tmpl.add_kind_of(KindOf::Attackable);
        logic.templates.insert("ContAtk".into(), tmpl);
        let mut tm = ThingTemplate::new("ContMine");
        tm.add_kind_of(KindOf::Attackable);
        tm.experience_value = 5.0;
        logic.templates.insert("ContMine".into(), tm);
    }
    let atk = logic
        .create_object("ContAtk", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("atk");
    let mine1 = logic
        .create_object("ContMine", Team::GLA, glam::Vec3::new(10.0, 0.0, 0.0))
        .expect("m1");
    let mine2 = logic
        .create_object("ContMine", Team::GLA, glam::Vec3::new(40.0, 0.0, 0.0))
        .expect("m2");
    // Far mine outside ContinueAttackRange 100.
    let mine_far = logic
        .create_object("ContMine", Team::GLA, glam::Vec3::new(500.0, 0.0, 0.0))
        .expect("mfar");
    if let Some(o) = logic.objects.get_mut(&atk) {
        crate::fixture_content::arm_with_stats(
            o,
            crate::game_logic::Weapon {
                damage: 999.0,
                range: 50.0,
                reload_time: 0.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -100.0;
        o.target = Some(mine1);
        o.set_ai_state(
            AIState::Attacking,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
    }
    for id in [mine1, mine2, mine_far] {
        if let Some(o) = logic.objects.get_mut(&id) {
            o.health.current = 1.0;
            o.health.maximum = 1.0;
        }
    }
    // C++ PartitionManager::update runs every frame and fills cells; the
    // fixture must drain the dirty queue before the chain scan can see them.
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    // Direct kill path via helper (combat path may miss mines without AntiMine).
    let pos = logic.objects.get(&mine1).unwrap().get_position();
    let team = logic.objects.get(&mine1).unwrap().team;
    logic.mark_object_for_destruction(mine1, Some(Team::USA));
    // Force dead flag for is_alive filter.
    if let Some(o) = logic.objects.get_mut(&mine1) {
        o.health.current = 0.0;
    }

    assert!(logic.try_continue_attack_after_kill(atk, mine1, pos, 100.0, team,));
    // Under AI_DECISION_AUTHORITY (default), continue-attack logs AttackTarget and
    // leaves host target untouched for GameWorld writeback.
    {
        let next = logic.objects.get(&atk).and_then(|a| a.target);
        assert_eq!(next, Some(mine2), "must chain to nearer same-team mine");
    }
    // Outside range: no continue.

    if let Some(o) = logic.objects.get_mut(&atk) {
        o.target = None;
        o.stop_attack(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    }
    let far_pos = logic.objects.get(&mine_far).unwrap().get_position();
    // Only far mine left as candidate if we pretend mine2 also dead.
    if let Some(o) = logic.objects.get_mut(&mine2) {
        o.health.current = 0.0;
    }
    assert!(!logic.try_continue_attack_after_kill(
        atk,
        mine2,
        glam::Vec3::new(40.0, 0.0, 0.0),
        100.0,
        team,
    ));
    let _ = far_pos;
    assert!(
        logic.objects.get(&atk).and_then(|a| a.target).is_none(),
        "far mine outside range must not be acquired"
    );
    assert!(
        !logic.objects[&atk].status.attacking,
        "out-of-range continuation must leave the canonical attacker stopped"
    );
    // continue_or_stop stops when nothing in range
    logic.continue_or_stop_after_kill(
        atk,
        mine2,
        glam::Vec3::new(40.0, 0.0, 0.0),
        team,
        Some("DozerMineDisarmingWeapon"),
    );
    let a = logic.objects.get(&atk).unwrap();
    assert!(matches!(a.ai_state(), AIState::Idle) || a.target.is_none());
}

#[test]
fn fire_base_shell_scatters_vs_infantry() {
    use crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for_with;
    use crate::game_logic::host_fire_base::FIRE_BASE_SCATTER_VS_INFANTRY;

    // Weapon.cpp:952-996 samples ScatterRadiusVsInfantry before projectile
    // construction, and Weapon.cpp:1124-1135 drops the victim object only on
    // a positive scatter roll. DumbProjectileBehavior.cpp:304-328 then owns
    // the GenericTankShell launch; there is no Fire-Base-specific scatter
    // branch in the C++ oracle.
    for (first_draw, expect_scatter) in [(0, false), (0x8000_0000, true)] {
        let (mut logic, source, infantry) = world_for_with(
            "FireBaseHowitzerGun",
            "GenericTankShell",
            "TomahawkMissileLocomotor",
            |_, _, objects_ini| {
                *objects_ini = objects_ini.replace(
                    "Object PatriotRegressionTarget\nKindOf = VEHICLE SELECTABLE",
                    "Object PatriotRegressionTarget\nKindOf = INFANTRY SELECTABLE",
                );
            },
        );
        let infantry_position = logic.objects[&infantry].get_position();
        logic.objects.get_mut(&source).unwrap().set_max_shots_to_fire(1);
        logic.logic_random.script_raw([first_draw; 16]);
        assert_eq!(
            logic.attack_fire_weapon_update(source, infantry, 10.0),
            crate::game_logic::AttackFireResult::Success
        );
        logic.drain_pending_projectiles_into_combat();
        let shots = logic.combat_system.projectiles_snapshot();
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0].projectile_object_name, "GenericTankShell");
        assert!(matches!(
            shots[0].flight,
            Some(crate::game_logic::weapon_bootstrap::HostProjectileFlight::Dumb(_))
        ));
        assert_eq!(shots[0].target_id, (!expect_scatter).then_some(infantry));
        let offset = shots[0].target_position - infantry_position;
        let horizontal = glam::Vec2::new(offset.x, offset.z).length();
        if expect_scatter {
            assert!(horizontal > 0.01, "positive scatter roll must move the aim");
        } else {
            assert!(horizontal <= 0.01, "zero scatter roll keeps the victim aim");
        }
        assert!(horizontal <= FIRE_BASE_SCATTER_VS_INFANTRY + 0.01);
    }
}
#[test]
fn tomahawk_missile_scatters_vs_infantry() {
    use crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for_with;
    use crate::game_logic::host_tomahawk::TOMAHAWK_SCATTER_VS_INFANTRY;

    // Weapon.cpp:1091-1127 samples ScatterRadiusVsInfantry generically before
    // projectile construction; MissileAIUpdate.cpp:251-270 receives either the
    // object or the scattered coordinate. There is no Tomahawk-specific scatter
    // branch in the C++ oracle.
    for (first_draw, expect_scatter) in [(0, false), (0x8000_0000, true)] {
        let (mut logic, source, infantry) = world_for_with(
            "TomahawkMissileWeapon",
            "TomahawkMissile",
            "TomahawkMissileLocomotor",
            |_, _, objects_ini| {
                *objects_ini = objects_ini.replace(
                    "Object PatriotRegressionTarget\nKindOf = VEHICLE SELECTABLE",
                    "Object PatriotRegressionTarget\nKindOf = INFANTRY SELECTABLE",
                );
            },
        );
        let infantry_position = logic.objects[&infantry].get_position();
        logic.objects.get_mut(&source).unwrap().set_max_shots_to_fire(1);
        logic.logic_random.script_raw([first_draw; 16]);
        assert_eq!(
            logic.attack_fire_weapon_update(source, infantry, 10.0),
            crate::game_logic::AttackFireResult::Continue,
            "retail PreAttackDelay = 250ms"
        );
        logic.frame += 8;
        assert_eq!(
            logic.attack_fire_weapon_update(source, infantry, 10.3),
            crate::game_logic::AttackFireResult::Success
        );
        logic.drain_pending_projectiles_into_combat();
        let shots = logic.combat_system.projectiles_snapshot();
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0].projectile_object_name, "TomahawkMissile");
        assert_eq!(shots[0].target_id, (!expect_scatter).then_some(infantry));
        let offset = shots[0].target_position - infantry_position;
        let horizontal = glam::Vec2::new(offset.x, offset.z).length();
        if expect_scatter {
            assert!(horizontal > 0.01, "positive scatter roll must move the aim");
        } else {
            assert!(horizontal <= 0.01, "zero scatter roll keeps the victim aim");
        }
        assert!(horizontal <= TOMAHAWK_SCATTER_VS_INFANTRY + 0.01);
    }
}

#[test]
fn retail_patriot_infantry_scatter_only_drops_tracking_on_a_positive_roll() {
    use crate::game_logic::game_logic::accepted_projectile_owner_tests::
        patriot_retail_battery_tests::world_with_infantry_target;

    // The retail battery's primary weapon authors ScatterRadiusVsInfantry = 10.
    for (first_draw, expected_offset) in [(0, 0.0), (0x8000_0000, 5.0)] {
        let (mut world, battery, infantry) = world_with_infantry_target();
        let infantry_position = world.host_object(infantry).unwrap().get_position();
        let assets = world.application_assets().unwrap();
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(assets.as_ref()),
            ..Default::default()
        };
        // The whole accepted-fire operation can also draw for other authored
        // phases. Keep the scatter inputs fixed in this flight test.
        world.logic_random.script_raw([first_draw; 16]);
        assert_eq!(
            world.attack_fire_weapon_update_with_effects(battery, infantry, 10.0, &mut effects),
            crate::game_logic::AttackFireResult::Success,
        );
        let shots = world.combat_system.projectiles_snapshot();
        assert_eq!(shots.len(), 1);
        let missile = &shots[0];
        assert_eq!(missile.projectile_object_name, "PatriotMissile");
        assert!(missile.missile_motion.is_some());
        assert_eq!(missile.target_id, (expected_offset == 0.0).then_some(infantry));
        let offset = missile.target_position - infantry_position;
        assert!((glam::Vec2::new(offset.x, offset.z).length() - expected_offset).abs() < 1e-4);
        assert!(world.logic_random.script_remaining() <= 14);
    }
}

#[test]
fn stinger_scatter_misses_infantry_residual() {
    use crate::game_logic::host_base_defense::{
        STINGER_PRIMARY_WEAPON, STINGER_SCATTER_RADIUS_VS_INFANTRY,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut logic = GameLogic::new();
    // Authored StingerMissile flies MissileAIUpdate on its authored locomotor;
    // install the projectile profile first so locomotor admission binds it.
    logic.projectile_definitions =
        crate::game_logic::projectile_definitions::fixture_projectile_definitions();
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors
        .apply_source(
            r#"
Locomotor StingerMissileLocomotor
  Surfaces = AIR
  Speed = 400
  MinSpeed = 120
  Acceleration = 900
  Braking = 0
  TurnRate = 625
  MaxThrustAngle = 60
  AllowAirborneMotiveForce = Yes
  Appearance = THRUST
  CloseEnoughDist3D = No
End
"#,
        )
        .unwrap();
    logic.admit_locomotor_definitions(locomotors).unwrap();
    let mut stinger_tpl = ThingTemplate::new("GLAStingerSite");
    stinger_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::FSBaseDefense)
        // Retail GLAStingerSite is a hive: SPAWNS_ARE_THE_WEAPONS +
        // SpawnBehavior (SpawnTemplateName = GLAInfantryStingerSoldier),
        // FactionBuilding.ini — the hive cannot fire with zero live spawns.
        .add_kind_of(KindOf::SpawnsAreTheWeapons)
        .set_health(1000.0)
        .set_primary_weapon_name(STINGER_PRIMARY_WEAPON);
    logic
        .templates
        .insert("GLAStingerSite".to_string(), stinger_tpl);
    let mut soldier_tpl = ThingTemplate::new("GLAInfantryStingerSoldier");
    soldier_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(50.0);
    logic
        .templates
        .insert("GLAInfantryStingerSoldier".to_string(), soldier_tpl);
    // StingerMissileWeapon is a ProjectileObject weapon (Weapon.ini
    // ProjectileObject = StingerMissile); authored fire must spawn the missile.
    let mut missile_tpl = ThingTemplate::new("StingerMissile");
    missile_tpl
        .add_kind_of(KindOf::Projectile)
        .add_kind_of(KindOf::Aircraft)
        .set_health(100.0);
    logic
        .templates
        .insert("StingerMissile".to_string(), missile_tpl);
    ensure_test_infantry_template(&mut logic);
    ensure_test_tank_template(&mut logic);

    let stinger = logic
        .create_object("GLAStingerSite", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("stinger");
    // C++ SpawnBehavior spawns the soldier children on build; the residual
    // hive refuses to fire while it has zero live spawns.
    for i in 0..3 {
        let soldier_id = logic
            .create_object(
                "GLAInfantryStingerSoldier",
                Team::GLA,
                glam::Vec3::new(5.0 + i as f32, 0.0, 0.0),
            )
            .expect("stinger soldier");
        let birth = logic
            .host_object(soldier_id)
            .expect("soldier obj")
            .visual_object_generation;
        logic
            .host_object_mut(stinger)
            .unwrap()
            .remember_spawn_behavior_child(soldier_id, birth, None);
    }

    if let Some(s) = logic.objects.get_mut(&stinger) {
        if let Some(w) = s.weapon.as_mut() {
            w.last_fire_time = -10.0;
        }
    }
    let inf = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::new(50.0, 0.0, 0.0))
        .expect("inf");
    if let Some(o) = logic.objects.get_mut(&inf) {
        o.set_selection_radius(0.5);
    }

    let mut saw_apply = false;
    for f in 0..80u32 {
        logic.frame = f;
        step_authored_combat(&mut logic, &[stinger, inf]);
        if logic.stinger_scatter_applied > 0 {
            saw_apply = true;
        }
        if logic.stinger_scatter_misses > 0 {
            break;
        }
    }
    assert!(
        saw_apply || logic.stinger_site_residual_ground_fires > 0,
        "stinger residual should engage infantry (applied={}, ground={})",
        logic.stinger_scatter_applied,
        logic.stinger_site_residual_ground_fires
    );
    assert!((STINGER_SCATTER_RADIUS_VS_INFANTRY - 10.0).abs() < 0.01);

    // Vehicle path still damages (no infantry scatter gate).
    let tank = logic
        .create_object("TestTank", Team::USA, glam::Vec3::new(40.0, 0.0, 0.0))
        .expect("tank");
    logic.mark_object_for_destruction(inf, None);
    logic.process_destroy_list();
    if let Some(s) = logic.objects.get_mut(&stinger) {
        if let Some(w) = s.weapon.as_mut() {
            w.last_fire_time = -10.0;
        }
    }
    let hp_before = logic.host_object(tank).unwrap().health.current;
    for f in 80..160u32 {
        logic.frame = f;
        step_authored_combat(&mut logic, &[stinger, tank]);
    }
    let hp_after = logic
        .host_object(tank)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    assert!(
        hp_after < hp_before || logic.stinger_site_residual_ground_fires > 0,
        "stinger must still engage vehicles (hp {}->{})",
        hp_before,
        hp_after
    );
    assert!(
        logic.stinger_scatter_applied > 0
            || logic.stinger_scatter_misses > 0
            || logic.stinger_site_residual_ground_fires > 0
    );
}

#[test]
fn fire_base_scatter_misses_infantry_residual() {
    use crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for_with;
    use crate::game_logic::host_fire_base::FIRE_BASE_SCATTER_VS_INFANTRY;

    // Weapon.cpp:952-996 applies ScatterRadiusVsInfantry before constructing
    // the authored projectile. The target-kind predicate, not a Fire Base
    // residual helper, decides whether the victim object remains bound.
    for (infantry, expect_scatter) in [(true, true), (false, false)] {
        let (mut logic, source, target) = world_for_with(
            "FireBaseHowitzerGun",
            "GenericTankShell",
            "TomahawkMissileLocomotor",
            move |_, _, objects_ini| {
                if infantry {
                    *objects_ini = objects_ini.replace(
                        "Object PatriotRegressionTarget\nKindOf = VEHICLE SELECTABLE",
                        "Object PatriotRegressionTarget\nKindOf = INFANTRY SELECTABLE",
                    );
                }
            },
        );
        let target_pos = logic.objects[&target].get_position();
        logic.objects.get_mut(&source).unwrap().set_max_shots_to_fire(1);
        logic.logic_random.script_raw([0x8000_0000; 16]);
        assert_eq!(
            logic.attack_fire_weapon_update(source, target, 10.0),
            crate::game_logic::AttackFireResult::Success
        );
        logic.drain_pending_projectiles_into_combat();
        let shot = logic.combat_system.projectiles_snapshot()[0];
        assert_eq!(shot.target_id, (!expect_scatter).then_some(target));
        let offset = shot.target_position - target_pos;
        let horizontal = glam::Vec2::new(offset.x, offset.z).length();
        assert_eq!(horizontal > 0.01, expect_scatter);
        assert!(horizontal <= FIRE_BASE_SCATTER_VS_INFANTRY + 0.01);
    }
}
#[test]
fn tomahawk_scatter_misses_infantry_residual() {
    use crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for_with;
    use crate::game_logic::host_tomahawk::TOMAHAWK_SCATTER_VS_INFANTRY;

    // Weapon.cpp:952-996 samples scatter before Weapon.cpp:1077-1127 builds
    // the authored TomahawkMissile. MissileAIUpdate.cpp:191-275 then owns the
    // object or coordinate goal; there is no Tomahawk residual scatter owner.
    assert!((TOMAHAWK_SCATTER_VS_INFANTRY - 20.0).abs() < 0.01);
    for (infantry, expect_scatter) in [(true, true), (false, false)] {
        let (mut logic, source, target) = world_for_with(
            "TomahawkMissileWeapon",
            "TomahawkMissile",
            "TomahawkMissileLocomotor",
            move |_, _, objects_ini| {
                if infantry {
                    *objects_ini = objects_ini.replace(
                        "Object PatriotRegressionTarget\nKindOf = VEHICLE SELECTABLE",
                        "Object PatriotRegressionTarget\nKindOf = INFANTRY SELECTABLE",
                    );
                }
            },
        );
        let target_pos = logic.objects[&target].get_position();
        logic.objects.get_mut(&source).unwrap().set_max_shots_to_fire(1);
        logic.logic_random.script_raw([0x8000_0000; 16]);
        assert_eq!(
            logic.attack_fire_weapon_update(source, target, 10.0),
            crate::game_logic::AttackFireResult::Continue
        );
        logic.frame += 8;
        assert_eq!(
            logic.attack_fire_weapon_update(source, target, 10.3),
            crate::game_logic::AttackFireResult::Success
        );
        logic.drain_pending_projectiles_into_combat();
        let shot = logic.combat_system.projectiles_snapshot()[0];
        assert_eq!(shot.projectile_object_name, "TomahawkMissile");
        assert_eq!(shot.target_id, (!expect_scatter).then_some(target));
        let offset = shot.target_position - target_pos;
        let horizontal = glam::Vec2::new(offset.x, offset.z).length();
        assert_eq!(horizontal > 0.01, expect_scatter);
        assert!(horizontal <= TOMAHAWK_SCATTER_VS_INFANTRY + 0.01);
    }
}
#[test]
fn anthrax_scud_structure_uses_poison_armor() {
    // C++ ActiveBody::attemptDamage + StructureArmor POISON 1%.
    // Unresistable would deal 100x (200 HP vs 2 HP).
    use crate::game_logic::host_scud_launcher::SCUD_TOX_PRIMARY_DAMAGE;

    let mut logic = GameLogic::new();
    ensure_test_structure_template(&mut logic);
    let bldg = logic
        .create_object("TestBuilding", Team::USA, glam::Vec3::new(40.0, 0.0, 0.0))
        .expect("bldg");
    let hp_before = logic.host_object(bldg).unwrap().health.current;
    let impact = logic
        .objects
        .get(&bldg)
        .map(|o| o.get_position())
        .unwrap_or(glam::Vec3::new(40.0, 0.0, 0.0));
    let (hits, _) = logic.apply_scud_area_at(impact, None, Team::GLA, true).unwrap();
    let hp_after = logic
        .host_object(bldg)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    let dealt = hp_before - hp_after;
    assert!(hits > 0, "structure must be in scud toxin blast");
    assert!(
        (dealt - SCUD_TOX_PRIMARY_DAMAGE * 0.01).abs() < 0.05,
        "StructureArmor POISON 1% expected ~{}, got {dealt} (Unresistable would be {})",
        SCUD_TOX_PRIMARY_DAMAGE * 0.01,
        SCUD_TOX_PRIMARY_DAMAGE
    );
}
/// hq-2qedt.87.5: C++ Weapon.cpp FireFX plays at fire time only; impact uses
/// ProjectileDetonateFX. Neutron shell blast and infantry SCUD area impact
/// residuals must not spawn any WeaponMuzzleFlash (shooter or impact point).
#[test]
fn neutron_scud_residual_impact_spawns_no_muzzle_hq_2qedt_87_5() {
    use crate::game_logic::combat_particles::CombatParticleKind;
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut failures = Vec::new();
    for case in ["neutron", "scud", "scud_toxin"] {
        let mut logic = GameLogic::new();
        ensure_test_tank_template(&mut logic);
        let src = logic
            .create_object("TestTank", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
            .expect("shooter");
        let tank = logic
            .create_object("TestTank", Team::GLA, glam::Vec3::new(45.0, 0.0, 0.0))
            .expect("tank");
        let impact = logic.objects.get(&tank).unwrap().get_position();
        let count = |l: &GameLogic| {
            l.combat_particles()
                .systems_of_kind(CombatParticleKind::WeaponMuzzleFlash)
                .len()
        };
        let before = count(&logic);
        match case {
            "neutron" => {
                logic.apply_neutron_blast_at(impact, Team::USA, Some(src), false).unwrap();
            }
            "scud" => {
                let _ = logic.apply_scud_area_at(impact, Some(src), Team::USA, false);
            }
            _ => {
                let _ = logic.apply_scud_area_at(impact, Some(src), Team::USA, true);
            }
        }
        if count(&logic) != before {
            failures.push(case);
        }
    }
    assert!(
        failures.is_empty(),
        "impact residuals spawned a muzzle (C++ FireFX is fire-time only): {failures:?}"
    );
}

/// hq-2qedt.125: base-defense residual fire captures a pending visual
/// dispatch and records the accepted discharge (shared FireFX owner,
/// Weapon.cpp:923-939). C++ plays FireFX exactly once per accepted shot, so
/// the residual must not add a second muzzle on top of the shared owner.
#[test]
fn base_defense_fire_time_exactly_one_muzzle_per_shot_hq_2qedt_125() {
    use crate::game_logic::combat_particles::CombatParticleKind;
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut logic = GameLogic::new();
    let mut pat_tpl = crate::game_logic::ThingTemplate::new("Lazr_AmericaPatriotBattery");
    pat_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::FSBaseDefense)
        .set_health(1000.0)
        .set_primary_weapon_name("Lazr_PatriotMissileWeapon");
    logic
        .templates
        .insert("Lazr_AmericaPatriotBattery".to_string(), pat_tpl);
    ensure_test_tank_template(&mut logic);
    let pat = logic
        .create_object("Lazr_AmericaPatriotBattery", Team::USA, glam::Vec3::ZERO)
        .expect("patriot");
    if let Some(p) = logic.host_object_mut(pat) {
        p.set_status_under_construction(false);
        p.construction_percent = 100.0;
        if let Some(w) = p.weapon.as_mut() {
            w.last_fire_time = -10.0;
        }
    }
    let _enemy = logic
        .create_object("TestTank", Team::GLA, glam::Vec3::new(100.0, 0.0, 0.0))
        .expect("enemy");
    let muzzles = |l: &GameLogic| {
        l.combat_particles()
            .systems_of_kind(CombatParticleKind::WeaponMuzzleFlash)
            .iter()
            .filter(|e| e.source_object == Some(pat))
            .count()
    };
    logic.frame = 30;
    let mut fired = false;
    for _ in 0..30 {
        let before_fires = logic.base_defense_residual_fires();
        let before = muzzles(&logic);
        logic.try_base_defense_residual_fire(pat);
        if logic.base_defense_residual_fires() > before_fires {
            let after = muzzles(&logic);
            eprintln!("hq-2qedt.125 muzzles per accepted shot = {}", after - before);
            assert_eq!(after - before, 1, "exactly one fire-time muzzle per accepted shot");
            fired = true;
            break;
        }
        logic.frame = logic.frame.saturating_add(1);
    }
    assert!(fired, "base defense must fire");
}

/// hq-2qedt.126: inferno fire zone (impact-time, from shell detonation / MIG
/// napalm) and Aurora bomb queue (called inside the accepted-shot path where
/// shared dispatch already plays FireFX) must not add a WeaponMuzzleFlash
/// owned by the shooter. C++ Weapon.cpp:923-939 plays FireFX once per shot at
/// fire time; impact plays DetonationFX/OCL (OCL_FireFieldSmall), launch has
/// no second muzzle. FireWall special power (no weapon FireFX dispatch) keeps
/// its single segment flame presentation.
#[test]
fn angry_mob_aurora_zone_launch_muzzle_ownership_hq_2qedt_126() {
    use crate::game_logic::combat_particles::CombatParticleKind;
    use crate::game_logic::host_aurora_bomb::HostAuroraBombKind;
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let muzzles = |l: &GameLogic, src: ObjectId| {
        l.combat_particles()
            .systems_of_kind(CombatParticleKind::WeaponMuzzleFlash)
            .iter()
            .filter(|e| e.source_object == Some(src))
            .count()
    };
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let src = logic
        .create_object("TestTank", Team::USA, glam::Vec3::ZERO)
        .expect("src");
    let impact = glam::Vec3::new(120.0, 0.0, 0.0);

    let b = muzzles(&logic, src);
    logic.spawn_inferno_fire_zone(src, Team::USA, impact, false);
    assert_eq!(muzzles(&logic, src) - b, 0, "inferno zone at impact must not spawn shooter muzzle");

    let b = muzzles(&logic, src);
    logic.queue_aurora_bomb(HostAuroraBombKind::Standard, src, Team::USA, impact);
    assert_eq!(muzzles(&logic, src) - b, 0, "aurora launch must not add a second muzzle over shared FireFX");

    let b = muzzles(&logic, src);
    if logic.activate_firewall(src, impact).is_some() {
        assert_eq!(muzzles(&logic, src) - b, 1, "firewall keeps exactly one segment flame presentation");
    }
}

/// C++ AIAttackFireWeaponState::update (AIStates.cpp:5225-5233) relies on
/// AIUpdateInterface::transferAttack (AIUpdate.cpp:4149-4151) also moving the
/// state-machine goal object when a killed victim hands off (CreateObjectDie).
#[test]
fn fire_callback_transfer_attack_updates_machine_goal_same_frame() {
    use crate::game_logic::host_create_object_die::HostCreateObjectDieData;
    let mut logic = GameLogic::new();
    for (name, structure) in [("XferAtk", false), ("XferBldg", true), ("XferHole", true)] {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Attackable).set_health(100.0);
        if structure {
            t.add_kind_of(KindOf::Structure);
        } else {
            t.add_kind_of(KindOf::Vehicle);
        }
        logic.templates.insert(name.into(), t);
    }
    let atk = logic
        .create_object("XferAtk", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("atk");
    let bldg = logic
        .create_object("XferBldg", Team::GLA, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("bldg");
    if let Some(o) = logic.objects.get_mut(&atk) {
        crate::fixture_content::arm_with_stats(
            o,
            crate::game_logic::Weapon {
                damage: 999.0,
                range: 100.0,
                reload_time: 0.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -100.0;
    }
    if let Some(o) = logic.objects.get_mut(&bldg) {
        o.create_object_die = Some(HostCreateObjectDieData {
            ocl_name: "OCL_XferHole".into(),
            spawn_templates: vec!["XferHole".into()],
            transfer_previous_health: true,
            fired: false,
        });
    }
    assert!(logic.unit_command_attack(atk, bldg).unwrap());
    for _ in 0..120 {
        logic.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if logic.objects.get(&bldg).is_none_or(|v| !v.is_alive()) {
            break;
        }
    }
    let hole = logic
        .objects
        .registered_values()
        .find(|o| o.template_name == "XferHole")
        .map(|o| o.id)
        .expect("CreateObjectDie hole spawned");
    let a = &logic.objects[&atk];
    assert_eq!(a.target, Some(hole), "transferAttack retargets host");
    assert_eq!(
        a.unit_ai_runtime.machine().goals.object,
        Some(hole),
        "attack machine goal must follow the transferred victim"
    );
}
