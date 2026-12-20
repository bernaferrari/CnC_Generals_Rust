//! Deployed/slaved callers use the ordinary installed weapon lifecycle.
use crate::game_logic::{
    AIState, DeployStyleMetadata, GameLogic, KindOf, ObjectId, Player, Team, ThingTemplate,
};
use glam::Vec3;
const SOURCE: ObjectId = ObjectId(1);
const TARGET: ObjectId = ObjectId(2);

fn world(deployed: bool, pre_delay: f32) -> GameLogic {
    let mut game = GameLogic::new();
    game.add_player(Player::new(0, Team::USA, "source", true));
    let mut target_player = Player::new(1, Team::China, "target", false);
    target_player.alliance_team = 1;
    game.add_player(target_player);
    // These are controlled projectileless variants, not the retail Hellfire
    // missile. Weapon.cpp:998-1006 uses distance / WeaponSpeed for their
    // delayed damage. Each world owns the weapon definition it fires.
    let weapon_name = if deployed {
        "OwnedSentryDelayedWeapon"
    } else {
        crate::game_logic::host_slave_drones::HELLFIRE_MISSILE_WEAPON
    };
    let mut weapon = generals_sim::weapon::WeaponDefinition::new(weapon_name.into());
    weapon.primary_damage = 37.0;
    weapon.attack_range = 200.0;
    weapon.clip_size = 2;
    weapon.min_delay_between_shots = 30;
    weapon.max_delay_between_shots = 30;
    weapon.weapon_speed = 9.0;
    weapon.pre_attack_delay = (pre_delay * 30.0) as i32;
    weapon.projectile_name = "NONE".into();
    game.admit_receiving_weapon_snapshot(vec![(weapon_name.into(), weapon)]).unwrap();
    let mut template = ThingTemplate::new(if deployed {
        "OwnedDroneShot"
    } else {
        "AmericaVehicleHellfireDrone"
    });
    template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable);
    template.set_primary_weapon_name(weapon_name);
    if deployed {
        template.deploy_style_metadata = Some(DeployStyleMetadata {
            unpack_time_frames: 3,
            turrets_function_only_when_deployed: true,
            ..Default::default()
        });
    }
    game.templates
        .insert(template.name.clone(), template.clone());
    // Factory admission installs the authored DeployStyle runtime; an inert
    // Object constructor deliberately has no update-module callbacks.
    let source_id = game
        .create_object_for_player(&template.name, 0, Vec3::ZERO)
        .unwrap();
    assert_eq!(source_id, SOURCE);
    let source = game.host_object_mut(source_id).unwrap();
    assert_eq!(source.weapon.as_ref().unwrap().ammo, Some(2));
    assert!(source.set_weapon_barrel_count_for_slot(0, 3));
    let mut template = ThingTemplate::new("OwnedDroneVictim");
    template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    game.templates
        .insert(template.name.clone(), template.clone());
    let target_id = game
        .create_object_for_player("OwnedDroneVictim", 1, Vec3::new(90.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(target_id, TARGET);
    game.frame = 30;
    game
}
fn ammo(game: &GameLogic) -> Option<u32> {
    game.host_object(SOURCE)
        .unwrap()
        .weapon
        .as_ref()
        .unwrap()
        .ammo
}
fn health(game: &GameLogic) -> f32 {
    game.host_object(TARGET).unwrap().health.current
}
fn delayed(game: &GameLogic) -> usize {
    crate::game_logic::combat::live_projectileless_delayed_count_for_test(&game.combat_system)
}

#[test]
fn sentry_requires_real_deploy_then_weapon_windup_and_commits_one_delayed_shot() {
    let mut game = world(true, 0.5);
    let peer = world(true, 0.5);
    let before = game
        .host_object(SOURCE)
        .unwrap()
        .weapon_barrel_cursor_for_snapshot(0);
    game
        .try_sentry_drone_residual_fire_with_effects(
            SOURCE,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("receiving projectile admission failed");
    assert_eq!(ammo(&game), Some(2));
    assert_eq!(delayed(&game), 0);
    assert!(!game.host_object(SOURCE).unwrap().deploy_style_allows_fire());
    for frame in 31..=33 {
        game.frame = frame;
        game.tick_deploy_style_updates();
    }
    game
        .try_sentry_drone_residual_fire_with_effects(
            SOURCE,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("receiving projectile admission failed");
    assert!(game.host_object(SOURCE).unwrap().deploy_style_allows_fire());
    assert_eq!(ammo(&game), Some(2));
    game.frame = 47;
    game
        .try_sentry_drone_residual_fire_with_effects(
            SOURCE,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("receiving projectile admission failed");
    assert_eq!(ammo(&game), Some(2));
    game.frame = 48;
    game
        .try_sentry_drone_residual_fire_with_effects(
            SOURCE,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("receiving projectile admission failed");
    assert_eq!(ammo(&game), Some(1));
    assert_eq!(game.sentry_drone_residual_auto_fires, 1);
    assert_eq!(delayed(&game), 1);
    assert_eq!(health(&game), 100.0);
    assert_ne!(
        game.host_object(SOURCE)
            .unwrap()
            .weapon_barrel_cursor_for_snapshot(0),
        before
    );
    game.frame = 49;
    game
        .try_sentry_drone_residual_fire_with_effects(
            SOURCE,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("receiving projectile admission failed");
    assert_eq!(ammo(&game), Some(1));
    assert_eq!(game.sentry_drone_residual_auto_fires, 1);
    game.frame = 58;
    game.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(health(&game), 100.0);
    game.frame = 59;
    game.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(health(&game), 63.0);
    assert_eq!(delayed(&game), 0);
    assert_eq!(ammo(&peer), Some(2));
    assert_eq!(health(&peer), 100.0);
}

#[test]
fn hellfire_projectileless_variant_consumes_once_and_deals_damage_at_impact_phase() {
    let mut game = world(false, 0.0);
    let peer = world(false, 0.0);
    let barrel = game
        .host_object(SOURCE)
        .unwrap()
        .weapon_barrel_cursor_for_snapshot(0);
    assert_eq!(
        game.attack_state_enter(SOURCE, TARGET),
        crate::game_logic::AttackMachineResult::Continue
    );
    // CPP AIM success enters FireWeapon; its body executes at the next real
    // update. Ordinary combat deliberately yields the admitted nested owner.
    let _ = game.update_combat(&[SOURCE], 1.0 / 30.0);
    game.tick_nested_attack_machines(&[SOURCE], 1.0, 30);
    assert_eq!(ammo(&game), Some(2));
    assert_eq!(
        game.host_object(SOURCE).unwrap().attack_substate(),
        crate::game_logic::AttackSubState::FireWeapon
    );
    assert_eq!(health(&game), 100.0);
    assert_eq!(delayed(&game), 0);
    game.frame = 31;
    let _ = game.update_combat(&[SOURCE], 1.0 / 30.0);
    game.tick_nested_attack_machines(&[SOURCE], 31.0 / 30.0, 31);
    crate::game_logic::combat::drain_pending_projectiles(
        &mut game.combat_system,
        game.objects.read(),
        game.frame,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    assert_eq!(ammo(&game), Some(1));
    assert_eq!(game.hellfire_drone_residual_auto_fires, 1);
    assert_eq!(
        game.host_object(SOURCE)
            .unwrap()
            .weapon_barrel_cursor_for_snapshot(0),
        Some(((barrel.unwrap().0 + 1) % 3, 1))
    );
    assert_eq!(
        game.host_object(SOURCE).unwrap().ai_state(),
        AIState::Attacking
    );
    assert_eq!(health(&game), 100.0);
    assert_eq!(delayed(&game), 1);
    game.frame = 32;
    let _ = game.update_combat(&[SOURCE], 1.0 / 30.0);
    game.tick_nested_attack_machines(&[SOURCE], 32.0 / 30.0, 32);
    crate::game_logic::combat::drain_pending_projectiles(
        &mut game.combat_system,
        game.objects.read(),
        game.frame,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    assert_eq!(ammo(&game), Some(1));
    assert_eq!(game.hellfire_drone_residual_auto_fires, 1);
    game.frame = 41;
    game.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(health(&game), 100.0);
    game.frame = 42;
    game.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(health(&game), 63.0);
    game.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(health(&game), 63.0);
    assert_eq!(ammo(&peer), Some(2));
    assert_eq!(health(&peer), 100.0);
}
