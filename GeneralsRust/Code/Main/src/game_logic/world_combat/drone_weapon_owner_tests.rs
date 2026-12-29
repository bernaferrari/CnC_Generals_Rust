//! Deployed/slaved callers use the ordinary installed weapon lifecycle.
use crate::game_logic::{
    AIState, DeployStyleMetadata, GameLogic, KindOf, ObjectId, Player, Team, ThingTemplate,
};
use glam::Vec3;
const SOURCE: ObjectId = ObjectId(1);
const TARGET: ObjectId = ObjectId(2);

fn world(deployed: bool, pre_delay: f32) -> GameLogic {
    let mut game = GameLogic::new();
    let mut source_player = Player::new(0, Team::USA, "source", true);
    source_player.alliance_team = 0;
    game.add_player(source_player);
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
        template.ai.deploy_style_metadata = Some(DeployStyleMetadata {
            unpack_time_frames: 3,
            turrets_function_only_when_deployed: true,
            ..Default::default()
        });
    }
    game.definitions.templates
        .insert(template.name.clone(), template.clone());
    // Factory admission installs the authored DeployStyle runtime; an inert
    // Object constructor deliberately has no update-module callbacks.
    let source_id = game
        .create_object_for_player(&template.name, 0, Vec3::ZERO)
        .unwrap();
    assert_eq!(source_id, SOURCE);
    let source = game.host_object_mut(source_id).unwrap();
    assert_eq!(source.armament.weapon.as_ref().unwrap().ammo, Some(2));
    assert!(source.set_weapon_barrel_count_for_slot(0, 3));
    let mut template = ThingTemplate::new("OwnedDroneVictim");
    template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    game.definitions.templates
        .insert(template.name.clone(), template.clone());
    let target_id = game
        .create_object_for_player("OwnedDroneVictim", 1, Vec3::new(90.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(target_id, TARGET);
    game.timing.frame = 30;
    game
}
fn ammo(game: &GameLogic) -> Option<u32> {
    game.host_object(SOURCE)
        .unwrap()
        .armament.weapon
        .as_ref()
        .unwrap()
        .ammo
}
fn health(game: &GameLogic) -> f32 {
    game.host_object(TARGET).unwrap().active_body_ledger.health.current
}
fn delayed(game: &GameLogic) -> usize {
    crate::game_logic::combat::live_projectileless_delayed_count_for_test(&game.weapons.combat_system)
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
        .try_sentry_drone_fire_with_effects(
            SOURCE,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("receiving projectile admission failed");
    assert_eq!(ammo(&game), Some(2));
    assert_eq!(delayed(&game), 0);
    assert!(!game.host_object(SOURCE).unwrap().deploy_style_allows_fire());
    for frame in 31..=33 {
        game.timing.frame = frame;
        game.tick_deploy_style_updates();
    }
    game
        .try_sentry_drone_fire_with_effects(
            SOURCE,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("receiving projectile admission failed");
    assert!(game.host_object(SOURCE).unwrap().deploy_style_allows_fire());
    assert_eq!(ammo(&game), Some(2));
    game.timing.frame = 47;
    game
        .try_sentry_drone_fire_with_effects(
            SOURCE,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("receiving projectile admission failed");
    assert_eq!(ammo(&game), Some(2));
    game.timing.frame = 48;
    game
        .try_sentry_drone_fire_with_effects(
            SOURCE,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("receiving projectile admission failed");
    assert_eq!(ammo(&game), Some(1));
    assert_eq!(game.observations.combat.sentry_drone_auto_fires, 1);
    assert_eq!(delayed(&game), 1);
    assert_eq!(health(&game), 100.0);
    assert_ne!(
        game.host_object(SOURCE)
            .unwrap()
            .weapon_barrel_cursor_for_snapshot(0),
        before
    );
    game.timing.frame = 49;
    game
        .try_sentry_drone_fire_with_effects(
            SOURCE,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("receiving projectile admission failed");
    assert_eq!(ammo(&game), Some(1));
    assert_eq!(game.observations.combat.sentry_drone_auto_fires, 1);
    game.timing.frame = 58;
    game.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(health(&game), 100.0);
    game.timing.frame = 59;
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
    game.timing.frame = 31;
    game.update_combat(&[SOURCE], 1.0 / 30.0).unwrap();
    crate::game_logic::combat::drain_pending_projectiles(
        &mut game.weapons.combat_system,
        game.objects.read(),
        game.timing.frame,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    assert_eq!(ammo(&game), Some(1));
    assert_eq!(game.observations.combat.hellfire_drone_auto_fires, 1);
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
    game.timing.frame = 32;
    game.update_combat(&[SOURCE], 0.0).unwrap();
    crate::game_logic::combat::drain_pending_projectiles(
        &mut game.weapons.combat_system,
        game.objects.read(),
        game.timing.frame,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    assert_eq!(ammo(&game), Some(1));
    assert_eq!(game.observations.combat.hellfire_drone_auto_fires, 1);
    game.timing.frame = 41;
    game.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(health(&game), 100.0);
    game.timing.frame = 42;
    game.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(health(&game), 63.0);
    game.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(health(&game), 63.0);
    assert_eq!(ammo(&peer), Some(2));
    assert_eq!(health(&peer), 100.0);
}

fn auto_fire_target(game: &GameLogic) -> Option<ObjectId> {
    super::super::auto_fire::closest_enemy(game, game.host_object(SOURCE).unwrap(), None)
        .map(|(id, _)| id)
}

#[test]
fn auto_fire_uses_controller_diplomacy_and_live_visibility() {
    use crate::game_logic::host_defection_helper::HostDefectionHelperData;
    use game_engine::common::game_common::Relationship;

    let mut game = world(true, 0.0);
    game.roster.players.get_mut(&0).unwrap().alliance_team = -1;
    assert_eq!(auto_fire_target(&game), None, "unaffiliated neutral");
    game.roster
        .players
        .get_mut(&0)
        .unwrap()
        .set_map_relationship(1, Relationship::Allies);
    assert_eq!(auto_fire_target(&game), None, "cross-faction ally");
    game.roster
        .players
        .get_mut(&0)
        .unwrap()
        .set_map_relationship(1, Relationship::Enemies);
    game.host_object_mut(TARGET).unwrap().team = Team::USA;
    assert_eq!(auto_fire_target(&game), Some(TARGET), "same-faction enemy");

    game.host_object_mut(TARGET).unwrap().status.stealthed = true;
    assert_eq!(auto_fire_target(&game), None);
    game.host_object_mut(TARGET).unwrap().status.detected = true;
    assert_eq!(auto_fire_target(&game), Some(TARGET));
    for id in [TARGET, SOURCE] {
        game.host_object_mut(id)
            .unwrap()
            .abilities
            .interactions
            .defection_helper = Some(HostDefectionHelperData {
            undetected_defector: true,
            ..Default::default()
        });
        assert_eq!(auto_fire_target(&game), None);
        game.host_object_mut(id).unwrap().blow_defector_cover();
        assert_eq!(auto_fire_target(&game), Some(TARGET));
    }
    game.host_object_mut(TARGET)
        .unwrap()
        .status
        .under_construction = true;
    assert_eq!(auto_fire_target(&game), None);
    game.host_object_mut(TARGET)
        .unwrap()
        .status
        .under_construction = false;
    game.host_object_mut(TARGET).unwrap().status.off_map = true;
    assert_eq!(auto_fire_target(&game), None);
    game.host_object_mut(TARGET).unwrap().status.off_map = false;
    game.host_object_mut(TARGET)
        .unwrap()
        .status
        .effectively_dead = true;
    assert_eq!(auto_fire_target(&game), None);
}

#[test]
fn auto_fire_preserves_registration_ties_and_includes_unpublished_movers() {
    let mut game = world(true, 0.0);
    let newer = game
        .create_object_for_player("OwnedDroneVictim", 1, Vec3::new(-90., 0., 0.))
        .unwrap();
    assert_eq!(auto_fire_target(&game), Some(newer));
    let mut last = newer;
    for index in 0..64 {
        let far = Vec3::new(
            400. + (index % 8) as f32 * 40.,
            0.,
            (index / 8) as f32 * 40.,
        );
        last = game
            .create_object_for_player("OwnedDroneVictim", 1, far)
            .unwrap();
    }
    let mut effects = crate::game_logic::ScriptPresentationEffects::default();
    game.update_owned_partition_with_effects(&mut effects)
        .unwrap();
    assert_eq!(
        game.partition_manager.registered_count(),
        game.objects.registered_len()
    );
    assert_eq!(auto_fire_target(&game), Some(newer));
    assert!(game.set_owned_object_position_with_effects(
        last,
        Vec3::new(40., 0., 0.),
        31,
        &mut effects
    ));
    assert_eq!(auto_fire_target(&game), Some(last));
}
