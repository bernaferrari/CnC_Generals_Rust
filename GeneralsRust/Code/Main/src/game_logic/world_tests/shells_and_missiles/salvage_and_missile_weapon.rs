//! Host GameLogic tests — salvage and missile weapon residuals.
#![allow(unused_imports, non_snake_case, unused_variables)]
use super::*;

#[test]
fn tomahawk_single_shot_clip_reloads_after_210_frames() {
    use crate::game_logic::host_tomahawk::TOMAHAWK_MISSILE_WEAPON;
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let rule = gamelogic::weapon::with_weapon_store(|store| {
        store.find_weapon_template(TOMAHAWK_MISSILE_WEAPON).map(|rule| rule.shared_definition().as_ref().clone())
    })
    .unwrap()
    .expect("Tomahawk weapon definition");
    let mut game = GameLogic::new();
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors
        .apply_source(
            r#"
Locomotor TomahawkMissileLocomotor
  Surfaces = AIR
  Speed = 200
  MinSpeed = 100
  Acceleration = 675
  Braking = 0
  TurnRate = 540
  MaxThrustAngle = 45
  AllowAirborneMotiveForce = Yes
  Appearance = THRUST
  CloseEnoughDist3D = No
End
"#,
        )
        .unwrap();
    game.admit_locomotor_definitions(locomotors).unwrap();
    game.admit_receiving_weapon_snapshot(vec![(TOMAHAWK_MISSILE_WEAPON.into(), rule)])
        .unwrap();
    game.admit_object_ini_sources([(
        "tomahawk-clip.ini".into(),
        "Object ClipTomahawk
 KindOf = VEHICLE CAN_ATTACK
 WeaponSet
  Conditions = None
  Weapon = PRIMARY TomahawkMissileWeapon
 End
 Body = ActiveBody Body
  MaxHealth = 1000
  InitialHealth = 1000
 End
 Behavior = AIUpdateInterface AI
 End
End
Object ClipTarget
 KindOf = VEHICLE
 Body = ActiveBody Body
  MaxHealth = 1000
  InitialHealth = 1000
 End
End
Object TomahawkMissile
 KindOf = PROJECTILE BALLISTIC_MISSILE
 Body = ActiveBody Body
  MaxHealth = 200
  InitialHealth = 100
 End
 Behavior = PhysicsBehavior Physics
  Mass = 1
 End
 Behavior = MissileAIUpdate Flight
  TryToFollowTarget = Yes
  FuelLifetime = 4000
  IgnitionDelay = 0
  InitialVelocity = 50
  DistanceToTravelBeforeTurning = 80
  DistanceToTargetBeforeDiving = 100
  DistanceToTargetForLock = 10
 End
 Locomotor = SET_NORMAL TomahawkMissileLocomotor
End
".into(),
    )])
    .unwrap();
    game.add_player(Player::new(0, Team::USA, "Shooter", true));
    game.add_player(Player::new(1, Team::GLA, "Target", false));
    let shooter = game.create_object_for_player("ClipTomahawk", 0, Vec3::ZERO).unwrap();
    let target = game.create_object_for_player("ClipTarget", 1, Vec3::new(200.0, 0.0, 0.0)).unwrap();

    game.set_current_frame(50);
    assert!(!game.fire_owned_passive_weapon(shooter, target, 0, Vec3::ZERO));
    game.set_current_frame(58);
    assert!(game.fire_owned_passive_weapon(shooter, target, 0, Vec3::ZERO));
    game.set_current_frame(267);
    assert!(!game.fire_owned_passive_weapon(shooter, target, 0, Vec3::ZERO));
    game.set_current_frame(268);
    assert!(!game.fire_owned_passive_weapon(shooter, target, 0, Vec3::ZERO));
    game.set_current_frame(276);
    assert!(game.fire_owned_passive_weapon(shooter, target, 0, Vec3::ZERO));
}

/// Residual: USA Tomahawk dual-radius long-range missile.
#[test]
fn tomahawk_dual_radius_missile() {
    use crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for;
    use crate::game_logic::host_tomahawk::{
        TOMAHAWK_MIN_RANGE, TOMAHAWK_PRIMARY_DAMAGE, TOMAHAWK_RANGE,
    };

    // Weapon.cpp:1077-1165 fires the weapon's authored ProjectileObject through
    // the generic projectile interface; Weapon.cpp damage radius ownership then
    // applies primary/secondary radius damage at detonation. The old direct
    // Tomahawk spawn helper is not part of that C++ path.
    let (mut game_logic, tom_id, enemy) = world_for(
        "TomahawkMissileWeapon",
        "TomahawkMissile",
        "TomahawkMissileLocomotor",
    );
    {
        let t = game_logic.host_object(tom_id).expect("tomahawk");
        let rule = t.selected_native_weapon_rule(0).expect("authored primary");
        assert!((rule.primary_damage - TOMAHAWK_PRIMARY_DAMAGE).abs() < 0.01);
        assert!((rule.attack_range - TOMAHAWK_RANGE).abs() < 1.0);
        assert!((rule.minimum_attack_range - TOMAHAWK_MIN_RANGE).abs() < 1.0);
        let prim = t.armament.weapon.as_ref().expect("missile");
        assert!((prim.reload_time - 1.0 / 30.0).abs() < 0.001);
        assert_eq!(prim.clip_size, 1);
        assert!((prim.clip_reload_time - 7.0).abs() < 0.001);
    }

    let target_pos = game_logic.objects[&enemy].get_position();
    let near_splash = game_logic
        .create_object_for_player(
            "PatriotRegressionTarget",
            1,
            target_pos + Vec3::new(8.0, 0.0, 0.0),
        )
        .expect("primary ring");
    let mid_splash = game_logic
        .create_object_for_player(
            "PatriotRegressionTarget",
            1,
            target_pos + Vec3::new(18.0, 0.0, 0.0),
        )
        .expect("secondary ring");
    let hp_before: Vec<_> = [enemy, near_splash, mid_splash]
        .into_iter()
        .map(|id| game_logic.objects[&id].active_body_ledger.health.current)
        .collect();

    game_logic
        .objects
        .get_mut(&tom_id)
        .unwrap()
        .set_max_shots_to_fire(1);
    assert_eq!(
        game_logic.attack_fire_weapon_update(tom_id, enemy, 10.0),
        crate::game_logic::AttackFireResult::Continue,
        "retail PreAttackDelay = 250ms"
    );
    game_logic.timing.frame += 8;
    assert_eq!(
        game_logic.attack_fire_weapon_update(tom_id, enemy, 10.3),
        crate::game_logic::AttackFireResult::Success
    );
    game_logic.drain_pending_projectiles_into_combat();
    assert_eq!(game_logic.weapons.combat_system.projectile_count(), 1);
    assert_eq!(
        game_logic.weapons.combat_system.projectiles_snapshot()[0].projectile_object_name,
        "TomahawkMissile"
    );

    for _ in 0..300 {
        if game_logic.weapons.combat_system.projectile_count() == 0 {
            break;
        }
        let _ = game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    assert_eq!(
        game_logic.weapons.combat_system.projectile_count(),
        0,
        "retail MissileAIUpdate flight must reach detonation"
    );
    game_logic.process_destroy_list();

    let hp_after: Vec<_> = [enemy, near_splash, mid_splash]
        .into_iter()
        .map(|id| game_logic.objects[&id].active_body_ledger.health.current)
        .collect();
    assert!(
        hp_after[0] < hp_before[0] - 100.0,
        "tomahawk primary damage ~150 (before={} after={})",
        hp_before[0],
        hp_after[0]
    );
    assert!(
        hp_after[1] < hp_before[1],
        "primary radius hits unit at 8 (before={} after={})",
        hp_before[1],
        hp_after[1]
    );
    assert!(
        hp_after[2] < hp_before[2],
        "secondary radius hits unit at 18 (before={} after={})",
        hp_before[2],
        hp_after[2]
    );
}

/// Residual: China Battlemaster tank gun + Uranium Shells damage + horde/nationalism ROF.

/// Residual: America Fire Base howitzer primary-radius splash.
#[test]
fn fire_base_howitzer() {
    use crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for;
    use crate::game_logic::host_fire_base::{
        FIRE_BASE_DAMAGE, FIRE_BASE_MIN_RANGE, FIRE_BASE_RANGE,
    };

    // The howitzer shot is ordinary authored weapon content:
    // Weapon.cpp:397-405 binds ProjectileObject = GenericTankShell,
    // Weapon.cpp:1077-1165 constructs it generically, and detonation owns the
    // radius damage. No Fire-Base-named splash helper exists in the C++ path.
    let (mut game_logic, fb_id, enemy) = world_for(
        "FireBaseHowitzerGun",
        "GenericTankShell",
        "TomahawkMissileLocomotor",
    );
    {
        let fb = game_logic.host_object(fb_id).expect("fire base weapon carrier");
        let rule = fb.selected_native_weapon_rule(0).expect("authored primary");
        assert!((rule.primary_damage - FIRE_BASE_DAMAGE).abs() < 0.01);
        assert!((rule.attack_range - FIRE_BASE_RANGE).abs() < 1.0);
        assert!((rule.minimum_attack_range - FIRE_BASE_MIN_RANGE).abs() < 1.0);
        let prim = fb.armament.weapon.as_ref().expect("howitzer");
        assert!((prim.reload_time - 2.0).abs() < 0.05);
        assert!(!prim.can_target_air);
    }

    let target_pos = game_logic.objects[&enemy].get_position();
    let near_splash = game_logic
        .create_object_for_player(
            "PatriotRegressionTarget",
            1,
            target_pos + Vec3::new(8.0, 0.0, 0.0),
        )
        .expect("primary ring");
    let enemy_hp_before = game_logic.objects[&enemy].active_body_ledger.health.current;
    let near_hp_before = game_logic.objects[&near_splash].active_body_ledger.health.current;

    game_logic
        .objects
        .get_mut(&fb_id)
        .unwrap()
        .set_max_shots_to_fire(1);
    assert_eq!(
        game_logic.attack_fire_weapon_update(fb_id, enemy, 10.0),
        crate::game_logic::AttackFireResult::Success
    );
    game_logic.drain_pending_projectiles_into_combat();
    assert_eq!(game_logic.weapons.combat_system.projectile_count(), 1);
    assert_eq!(
        game_logic.weapons.combat_system.projectiles_snapshot()[0].projectile_object_name,
        "GenericTankShell"
    );
    for _ in 0..180 {
        if game_logic.weapons.combat_system.projectile_count() == 0 {
            break;
        }
        let _ = game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    assert_eq!(
        game_logic.weapons.combat_system.projectile_count(),
        0,
        "authored GenericTankShell must reach detonation"
    );
    game_logic.process_destroy_list();

    let enemy_hp_after = game_logic.objects[&enemy].active_body_ledger.health.current;
    assert!(
        enemy_hp_after < enemy_hp_before - 40.0,
        "fire base primary damage ~75 (before={enemy_hp_before} after={enemy_hp_after})"
    );
    let near_hp_after = game_logic.objects[&near_splash].active_body_ledger.health.current;
    assert!(
        near_hp_after < near_hp_before,
        "primary radius residual must hit unit at 8 (before={near_hp_before} after={near_hp_after})"
    );
}
