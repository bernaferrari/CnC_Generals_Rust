//! Exercise actual fire admission, shot commitment, and delivery together.
use super::*;
use crate::system::engine_stores::{WorldServices, new_world_services, with_world_services};
use crate::weapon::{WeaponStore, WeaponTemplate, WeaponTemplateSet};
use std::sync::atomic::Ordering;

type Actor = Arc<RwLock<Object>>;

fn set_frame(world: &WorldServices, frame: u32) {
    world
        .session_flags()
        .in_update_frame_plus_one
        .store(frame + 1, Ordering::Relaxed);
}

fn actor(world: &Arc<WorldServices>, id: ObjectID, x: f32) -> Actor {
    let mut object = Object::new_test(id, 100.0);
    object.bind_owner_world_for_test(world);
    object.set_prepared_position(&Coord3D::new(x, 0.0, 0.0));
    let handle = Arc::new(RwLock::new(object));
    world.object_registry().register_object(id, &handle);
    handle
}

fn arm(world: &Arc<WorldServices>, configure: impl FnOnce(&mut WeaponTemplate)) -> Actor {
    set_frame(world, 10);
    *world.weapon_store().write() = Some(WeaponStore::new());
    let source = actor(world, 1, 0.0);
    let mut rule = WeaponTemplate::new("TestWeapon".into());
    rule.attack_range = 200.0;
    rule.primary_damage = 25.0;
    rule.clip_size = 4;
    rule.min_delay_between_shots = 3;
    rule.max_delay_between_shots = 3;
    configure(&mut rule);
    let mut set = WeaponTemplateSet::new();
    set.weapon_templates[WeaponSlotType::Primary as usize] = Some(Arc::new(rule));
    {
        let mut source = source.write().unwrap();
        source.weapon_set.add_weapon_template_set(set);
        source.refresh_weapon_set().unwrap();
    }
    source
}

fn health(actor: &Actor) -> f32 {
    actor.read().unwrap().get_health()
}

#[test]
fn accepted_shots_use_the_owners_clock_and_victim_even_with_a_published_peer() {
    let owner = new_world_services();
    let peer = new_world_services();
    let source = arm(&owner, |_| {});
    let victim = actor(&owner, 2, 50.0);
    let other = actor(&peer, 2, 50.0);
    set_frame(&peer, 77);
    with_world_services(&peer, || {
        let mut source = source.write().unwrap();
        source.fire_current_weapon_at_target_id(2).unwrap();
        assert_eq!(source.get_last_shot_fired_frame(), 10);
        assert_eq!(health(&victim), 75.0);
        set_frame(&owner, 12);
        assert!(matches!(
            source.fire_current_weapon_at_target_id(2),
            Err(ObjectError::WeaponNotReady)
        ));
        assert_eq!(
            source
                .get_current_weapon()
                .unwrap()
                .0
                .get_remaining_ammo_at(12),
            3
        );
        set_frame(&owner, 13);
        source.fire_current_weapon_at_target_id(2).unwrap();
        assert_eq!(health(&victim), 50.0);
        assert_eq!(health(&other), 100.0);
    });
}

#[test]
fn a_delayed_shot_never_follows_a_recycled_target_id() {
    let world = new_world_services();
    let source = arm(&world, |rule| rule.weapon_speed = 10.0);
    let victim = actor(&world, 2, 45.0);
    let survivor = actor(&world, 3, 45.0);
    source
        .write()
        .unwrap()
        .fire_current_weapon_at_target_id(2)
        .unwrap();
    let replacement = actor(&world, 2, 45.0);
    set_frame(&world, 13);
    source
        .write()
        .unwrap()
        .fire_current_weapon_at_target_id(3)
        .unwrap();
    WeaponStore::resolve_due(&world, 17).unwrap();
    assert_eq!(health(&survivor), 100.0);
    WeaponStore::resolve_due(&world, 18).unwrap();
    assert_eq!(health(&survivor), 75.0);
    assert_eq!(health(&victim), 100.0);
    assert_eq!(health(&replacement), 100.0);
}

#[test]
fn point_impact_applies_both_radii_and_skips_the_shooter() {
    let world = new_world_services();
    let source = arm(&world, |rule| {
        rule.primary_damage_radius = 5.0;
        rule.secondary_damage = 10.0;
        rule.secondary_damage_radius = 15.0;
    });
    let inner = actor(&world, 2, 12.0);
    let outer = actor(&world, 3, 22.0);
    let beyond = actor(&world, 4, 27.0);
    source
        .write()
        .unwrap()
        .fire_current_weapon_at_position(&Coord3D::new(10.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(health(&inner), 75.0);
    assert_eq!(health(&outer), 90.0);
    assert_eq!(health(&beyond), 100.0);
    assert_eq!(health(&source), 100.0);
}

#[test]
fn attack_machine_fires_and_clears_the_firing_flag_on_halt() {
    use crate::ai::states::AttackStateMachine;
    use crate::state_machine::StateReturnType;

    let world = new_world_services();
    let source = arm(&world, |_| {});
    let victim = actor(&world, 2, 45.0);
    let mut attack = AttackStateMachine::new(Arc::downgrade(&source), "Attack", false, true, false);
    attack.set_goal_object(Some(2));
    assert_eq!(attack.update(), StateReturnType::Continue);
    assert_eq!(health(&victim), 75.0);
    let firing = || {
        source
            .read()
            .unwrap()
            .test_status(ObjectStatusTypes::IsFiringWeapon)
    };
    assert!(firing());
    attack.halt().unwrap();
    assert!(!firing());
}

#[test]
fn a_fixed_shell_hits_the_original_point_even_if_the_target_moves() {
    use game_engine::common::thing::thing_factory::ThingFactory;

    let world = new_world_services();
    let mut templates = ThingFactory::new();
    assert_eq!(templates.load_ini_text(
        "Object Shell\n Behavior = DumbProjectileBehavior ModuleTag_Flight\n FirstHeight = 0\n End\nEnd\n"
    ), 1);
    *world.common().thing_factory.lock() = Some(templates);
    let source = arm(&world, |rule| {
        rule.projectile_name = "Shell".into();
        rule.weapon_speed = 10.0;
        rule.primary_damage_radius = 5.0;
    });
    let moving = actor(&world, 2, 50.0);
    let stationary = actor(&world, 3, 51.0);
    source
        .write()
        .unwrap()
        .fire_current_weapon_at_target_id(2)
        .unwrap();
    moving
        .write()
        .unwrap()
        .set_prepared_position(&Coord3D::new(80.0, 0.0, 0.0));
    WeaponStore::resolve_due(&world, 14).unwrap();
    assert_eq!(health(&stationary), 100.0);
    WeaponStore::resolve_due(&world, 15).unwrap();
    assert_eq!(health(&stationary), 75.0);
    assert_eq!(health(&moving), 100.0);
}

#[test]
fn firing_inside_the_game_loop_does_not_relock_the_driver() {
    let world = new_world_services();
    let source = arm(&world, |_| {});
    let victim = actor(&world, 2, 20.0);
    let driver = world.game_logic_mutex();
    let mut driver = driver.lock().unwrap();
    world
        .session_flags()
        .in_update_frame_plus_one
        .store(0, Ordering::Relaxed);
    driver.set_current_frame(42);
    let mut owner = source.write().unwrap();
    owner.fire_current_weapon_at_target_id(2).unwrap();
    assert_eq!(owner.get_last_shot_fired_frame(), driver.get_frame());
    assert_eq!(health(&victim), 75.0);
}

#[test]
fn blocked_blast_does_not_damage_earlier_victims_or_use_a_round() {
    let world = new_world_services();
    let source = arm(&world, |rule| rule.primary_damage_radius = 8.0);
    let first = actor(&world, 2, 40.0);
    let last = actor(&world, 3, 44.0);
    let guard = last.read().unwrap();
    let mut source = source.write().unwrap();
    assert!(source.fire_current_weapon_at_target_id(2).is_err());
    assert_eq!(health(&first), 100.0);
    assert_eq!(
        source
            .get_current_weapon()
            .unwrap()
            .0
            .get_remaining_ammo_at(10),
        4
    );
    drop(guard);
    source.fire_current_weapon_at_target_id(2).unwrap();
    assert_eq!(health(&first), 75.0);
    assert_eq!(health(&last), 75.0);
}

#[test]
fn one_blocked_hit_does_not_discard_other_due_shots() {
    let world = new_world_services();
    let source = arm(&world, |rule| rule.weapon_speed = 10.0);
    let first = actor(&world, 2, 75.0);
    let last = actor(&world, 3, 45.0);
    source
        .write()
        .unwrap()
        .fire_current_weapon_at_target_id(2)
        .unwrap();
    set_frame(&world, 13);
    source
        .write()
        .unwrap()
        .fire_current_weapon_at_target_id(3)
        .unwrap();
    let guard = first.read().unwrap();
    WeaponStore::resolve_due(&world, 18).unwrap();
    assert_eq!(health(&last), 75.0);
    drop(guard);
    WeaponStore::resolve_due(&world, 19).unwrap();
    assert_eq!(health(&first), 75.0);
    assert_eq!(health(&last), 75.0);
}

#[test]
fn scatter_pattern_offsets_once_then_reverts_to_direct_aim() {
    let world = new_world_services();
    let source = arm(&world, |rule| {
        rule.primary_damage_radius = 4.0;
        rule.scatter_target_scalar = 5.0;
        rule.scatter_targets = vec![generals_sim::weapon::Coord2D::new(2.0, 0.0)];
    });
    let intended = actor(&world, 2, 50.0);
    let offset = actor(&world, 3, 60.0);
    let mut source = source.write().unwrap();
    source.fire_current_weapon_at_target_id(2).unwrap();
    assert_eq!(health(&intended), 100.0);
    assert_eq!(health(&offset), 75.0);
    set_frame(&world, 13);
    source.fire_current_weapon_at_target_id(2).unwrap();
    assert_eq!(health(&intended), 75.0);
    assert_eq!(health(&offset), 75.0);
}

#[test]
fn retargeting_cancels_a_windup_and_rechecks_identity_before_shooting() {
    use crate::ai::states::AttackStateMachine;
    use crate::state_machine::StateReturnType;

    let world = new_world_services();
    let source = arm(&world, |rule| rule.pre_attack_delay = 3);
    let original = actor(&world, 2, 45.0);
    let other = actor(&world, 3, 60.0);
    let mut attack = AttackStateMachine::new(Arc::downgrade(&source), "Attack", false, true, false);
    attack.set_goal_object(Some(2));
    assert_eq!(attack.update(), StateReturnType::Continue);
    set_frame(&world, 12);
    attack.set_goal_object(Some(3));
    assert_eq!(attack.update(), StateReturnType::Continue);
    set_frame(&world, 13);
    assert_eq!(attack.update(), StateReturnType::Continue);
    assert_eq!(health(&original), 100.0);
    assert_eq!(health(&other), 100.0);
    let replacement = actor(&world, 3, 60.0);
    set_frame(&world, 15);
    assert_eq!(attack.update(), StateReturnType::Success);
    assert_eq!(health(&replacement), 100.0);
    assert!(!source.read().unwrap().is_attacking());
}

#[test]
fn public_ai_orders_count_only_accepted_shots_and_cancel_cleanly() {
    use crate::ai::{AiCommandInterface, AiCommandParams, AiCommandType, states::AIStateMachine};
    use crate::state_machine::StateReturnType;
    let world = new_world_services();
    let source = arm(&world, |rule| rule.primary_damage_radius = 4.0);
    let victim = actor(&world, 2, 45.0);
    let mut ai = AIStateMachine::new(Arc::downgrade(&source), "AI");
    let command = CommandSourceType::FromAi;
    assert!(ai.ai_attack_object(99, 2, command).is_err());
    ai.ai_attack_object(2, 2, command).unwrap();
    assert!(ai.is_in_attack_state());
    assert_eq!(ai.update(), StateReturnType::Continue);
    assert_eq!(health(&victim), 75.0);
    set_frame(&world, 12);
    assert_eq!(ai.update(), StateReturnType::Continue);
    assert_eq!(health(&victim), 75.0);
    set_frame(&world, 13);
    assert_eq!(ai.update(), StateReturnType::Success);
    assert_eq!(health(&victim), 50.0);
    assert!(ai.is_idle());
    ai.ai_attack_object(2, 2, command).unwrap();
    ai.ai_idle(command).unwrap();
    set_frame(&world, 16);
    ai.update();
    assert_eq!(health(&victim), 50.0);
    let mut ground = AiCommandParams::new(AiCommandType::AttackPosition, command);
    ground.pos = Coord3D::new(46.0, 0.0, 0.0);
    ai.ai_do_command(&ground).unwrap();
    assert_eq!(ai.update(), StateReturnType::Success);
    assert_eq!(health(&victim), 25.0);
}

#[test]
fn entry_can_start_prefire_one_frame_before_cooldown_ends() {
    let world = new_world_services();
    let source = arm(&world, |rule| {
        rule.pre_attack_delay = 2;
        rule.prefire_type = generals_sim::weapon::WeaponPrefireType::PrefirePerShot;
    });
    let victim = actor(&world, 2, 45.0);
    let mut source = source.write().unwrap();
    source.pre_fire_current_weapon(Some(2));
    set_frame(&world, 12);
    source.fire_current_weapon_at_target_id(2).unwrap();
    set_frame(&world, 14);
    source.pre_fire_current_weapon(Some(2));
    set_frame(&world, 15);
    assert!(matches!(
        source.fire_current_weapon_at_target_id(2),
        Err(ObjectError::WeaponNotReady)
    ));
    set_frame(&world, 16);
    source.fire_current_weapon_at_target_id(2).unwrap();
    assert_eq!(health(&victim), 50.0);
}

#[test]
fn tracker_spins_up_across_targets_then_coasts_and_refills_an_idle_clip() {
    use crate::common::types::WeaponBonusConditionFlags as Flags;
    let world = new_world_services();
    let source = arm(&world, |rule| {
        rule.continuous_fire_coast_frames = 2;
        rule.continuous_fire_one_shots_needed = 1;
        rule.continuous_fire_two_shots_needed = 2;
        rule.auto_reload_when_idle_frames = 8;
    });
    let _first = actor(&world, 2, 40.0);
    let _second = actor(&world, 3, 45.0);
    let mut source = source.write().unwrap();
    source.fire_current_weapon_at_target_id(2).unwrap();
    set_frame(&world, 13);
    source.fire_current_weapon_at_target_id(3).unwrap();
    assert!(
        source
            .get_weapon_bonus_condition()
            .contains(Flags::CONTINUOUS_FIRE_MEAN)
    );
    set_frame(&world, 16);
    source.fire_current_weapon_at_target_id(3).unwrap();
    assert!(
        source
            .get_weapon_bonus_condition()
            .contains(Flags::CONTINUOUS_FIRE_FAST)
    );
    set_frame(&world, 22);
    source.update_firing_tracker(22);
    assert!(
        !source
            .get_weapon_bonus_condition()
            .intersects(Flags::CONTINUOUS_FIRE_MEAN | Flags::CONTINUOUS_FIRE_FAST)
    );
    assert_eq!(
        source
            .get_current_weapon()
            .unwrap()
            .0
            .get_remaining_ammo_at(22),
        1
    );
    set_frame(&world, 24);
    source.update_firing_tracker(24);
    assert_eq!(
        source
            .get_current_weapon()
            .unwrap()
            .0
            .get_remaining_ammo_at(24),
        4
    );
}

fn launch_missile(world: &Arc<WorldServices>, fields: &str) -> (Actor, Actor) {
    use crate::contain_module_overrides::register_native_module_data_catalog;
    use game_engine::common::name_key_generator::NameKeyNamespace;
    use game_engine::common::thing::{module_factory::ModuleFactory, thing_factory::ThingFactory};

    let mut catalog = ModuleFactory::new_receiving(NameKeyNamespace::new());
    register_native_module_data_catalog(&mut catalog).unwrap();
    let mut templates = ThingFactory::new();
    let ini = format!(
        "Object Missile
        Behavior = MissileAIUpdate ModuleTag_Flight
            TryToFollowTarget = Yes
            KillSelfDelay = 50
            {fields}
        End
    End
    Object Trail
        Draw = W3DProjectileStreamDraw ModuleTag_Draw
            Texture = Trail.tga
            Width = 4
            MaxSegments = 5
        End
        Behavior = ProjectileStreamUpdate ModuleTag_Stream
        End
    End"
    );
    assert_eq!(
        templates.load_ini_text_with_module_factory(&ini, &mut catalog),
        2
    );
    *world.common().thing_factory.lock() = Some(templates);
    let source = arm(world, |rule| {
        rule.projectile_name = "Missile".into();
        rule.projectile_stream_name = "Trail".into();
        rule.weapon_speed = 10.0;
        rule.primary_damage_radius = 5.0;
    });
    let target = actor(world, 2, 100.0);
    source
        .write()
        .unwrap()
        .fire_current_weapon_at_target_id(2)
        .unwrap();
    (source, target)
}

#[test]
fn guided_shot_tracks_the_original_actor_and_releases_one_warhead() {
    let owner = new_world_services();
    let peer = new_world_services();
    let (_source, target) = launch_missile(&owner, "");
    let old_goal = actor(&owner, 20, 101.0);
    let other = actor(&peer, 2, 100.0);
    with_world_services(&peer, || {
        WeaponStore::resolve_due(&owner, 11).unwrap();
        target
            .write()
            .unwrap()
            .set_prepared_position(&Coord3D::new(90.0, 60.0, 0.0));
        WeaponStore::resolve_due(&owner, 14).unwrap();
        assert_eq!(health(&target), 100.0);
        assert!(WeaponStore::visible_projectile_streams(&peer).is_empty());
        // One projectile is a single vertex, not a drawable segment.
        assert!(WeaponStore::visible_projectile_streams(&owner).is_empty());
        for frame in 15..40 {
            WeaponStore::resolve_due(&owner, frame).unwrap();
        }
        assert_eq!(health(&target), 75.0);
        assert_eq!(health(&old_goal), 100.0);
        assert_eq!(health(&other), 100.0);
        assert!(WeaponStore::visible_projectile_streams(&owner).is_empty());
    });
}

#[test]
fn fuel_blast_hits_the_midflight_position_even_when_frames_are_skipped() {
    let world = new_world_services();
    let (_source, target) = launch_missile(
        &world,
        "IgnitionDelay = 50\n FuelLifetime = 50\n DetonateOnNoFuel = Yes",
    );
    let near = actor(&world, 20, 20.0);
    WeaponStore::resolve_due(&world, 13).unwrap();
    assert_eq!(health(&near), 100.0);
    WeaponStore::resolve_due(&world, 14).unwrap();
    assert_eq!(health(&near), 75.0);
    WeaponStore::resolve_due(&world, 40).unwrap();
    assert_eq!(health(&near), 75.0);
    assert_eq!(health(&target), 100.0);
}

#[test]
fn resetting_a_weapon_store_clears_live_flights_and_trails() {
    let world = new_world_services();
    let (source, target) = launch_missile(&world, "");
    WeaponStore::resolve_due(&world, 13).unwrap();
    set_frame(&world, 13);
    source
        .write()
        .unwrap()
        .fire_current_weapon_at_target_id(2)
        .unwrap();
    WeaponStore::resolve_due(&world, 14).unwrap();
    let trails = WeaponStore::visible_projectile_streams(&world);
    assert_eq!(trails.len(), 1);
    assert_eq!(trails[0].target_id, Some(2));
    assert_eq!(trails[0].geometry.lines[0].len(), 2);
    world
        .weapon_store()
        .write()
        .as_mut()
        .unwrap()
        .reset()
        .unwrap();
    WeaponStore::resolve_due(&world, 40).unwrap();
    assert!(WeaponStore::visible_projectile_streams(&world).is_empty());
    assert_eq!(health(&target), 100.0);
}

#[test]
fn a_missile_cannot_reacquire_a_recycled_target_id() {
    let world = new_world_services();
    let (_source, original) = launch_missile(&world, "");
    WeaponStore::resolve_due(&world, 11).unwrap();
    let replacement = actor(&world, 2, 90.0);
    WeaponStore::resolve_due(&world, 40).unwrap();
    assert_eq!(health(&original), 100.0);
    assert_eq!(health(&replacement), 100.0);
}
