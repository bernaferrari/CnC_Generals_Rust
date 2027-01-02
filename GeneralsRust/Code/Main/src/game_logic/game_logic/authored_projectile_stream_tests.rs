//! C++ Weapon.cpp:203,288,2388-2418: streams belong to the exact firing
//! WeaponTemplate. Empty is authoritative; no other WeaponSet slot is queried.
//! Actual parsed Weapon.ini -> admitted Object -> accepted shot -> materialize
//! -> ordinary simulation tick, without shot/stream-registry injection.
use super::*;
use crate::game_logic::object::WeaponLockType;

const PRIMARY: &str = "AuthoredStreamPrimaryWeapon";
const SECONDARY: &str = "AuthoredStreamSecondaryWeapon";
const TERTIARY: &str = "AuthoredStreamTertiaryWeapon";
const EMPTY_DRAGON: &str = "AuthoredDragonFlameExplicitEmptyStream";
const OMITTED_DRAGON: &str = "AuthoredDragonFlameDefaultEmptyStream";
const EMPTY_SECONDARY: &str = "AuthoredEmptySecondaryStreamWeapon";
const EMPTY_TERTIARY: &str = "AuthoredEmptyTertiaryStreamWeapon";
const PRIMARY_STREAM: &str = "AuthoredPrimaryProjectileStream";
const SECONDARY_STREAM: &str = "AuthoredSecondaryProjectileStream";
const TERTIARY_STREAM: &str = "AuthoredTertiaryProjectileStream";

#[test]
fn mounted_dragon_flame_collides_with_an_enemy_and_passes_an_ally() {
    use super::patriot_retail_battery_tests::{base_ini, definition};
    use crate::assets::ini_template_loader::{
        WeaponDefinitionLoadType, parse_weapon_definitions_ini_into,
    };
    use generals_sim::weapon::WeaponCollideMask;

    let weapon = definition(&base_ini("Weapon.ini"), "Weapon DragonTankFlameWeapon");
    let projectile = definition(
        &base_ini("Object/WeaponObjects.ini"),
        "Object DragonTankFlameProjectile",
    );
    let locomotor = definition(
        &base_ini("Locomotor.ini"),
        "Locomotor DragonTankFlameLocomotor",
    );
    let mut weapons = HashMap::new();
    assert_eq!(
        parse_weapon_definitions_ini_into(&mut weapons, &weapon, WeaponDefinitionLoadType::Normal),
        1
    );
    let rules = weapons.remove("dragontankflameweapon").unwrap();
    assert_eq!(
        rules.collide_mask.bits(),
        WeaponCollideMask::ENEMIES | WeaponCollideMask::STRUCTURES
            | WeaponCollideMask::WALLS | WeaponCollideMask::SHRUBBERY,
    );
    let setup = || {
        let mut world = GameLogic::new();
        let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
        locomotors.apply_source(&locomotor).unwrap();
        world.admit_locomotor_definitions(locomotors).unwrap();
        world.admit_receiving_module_content_with_weapons(
            crate::assets::ReceivingObjectContent::from_sources([
                ("WeaponObjects.ini".into(), projectile.clone()),
                ("dragon-collision-fixture.ini".into(), r#"
Object DragonCollisionShooter
  KindOf = VEHICLE CAN_ATTACK
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface AI
  End
  WeaponSet
    Conditions = None
    Weapon = PRIMARY DragonTankFlameWeapon
  End
End
Object DragonCollisionVehicle
  KindOf = VEHICLE
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Geometry = Sphere
  GeometryMajorRadius = 3
  GeometryIsSmall = Yes
End
"#.into()),
            ]).unwrap(),
            Some(
                generals_sim::weapon::WeaponCatalog::from_named_definitions([
                    (rules.name.clone(), rules.clone()),
                ]).unwrap(),
            ),
        ).unwrap();
        for (id, alliance) in [(1, 1), (2, 2), (3, 1)] {
            let mut player = Player::new(id, Team::China, &format!("Dragon collision {id}"), id == 1);
            player.alliance_team = alliance;
            world.add_player(player);
        }
        world.timing.frame = 100;
        let shooter = world.create_object_for_player(
            "DragonCollisionShooter", 1, Vec3::new(20.0, 20.0, 20.0),
        ).unwrap();
        let goal = Vec3::new(80.0, 20.0, 20.0);
        (world, shooter, goal)
    };
    // A force-fired coordinate has no victim. Resolve the retail flight and
    // its detonation before checking the air above the exposed water.
    let (mut river, dragon, aim) = setup();
    crate::game_logic::atmosphere::river(&mut river);
    river.unit_command_attack_position(dragon, aim, 1).unwrap();
    river.update_combat(&[dragon], 1./30.).unwrap();
    river.drain_pending_projectiles_into_combat();
    assert_eq!(river.weapons.combat_system.projectile_count(), 1);
    assert!(river.battle.environment.atmosphere.parcels().is_empty());
    for _ in 0..18 {
        river.timing.frame += 1;
        river.update_owned_projectile_impacts(1./30.).unwrap();
        river.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    }
    assert!(river.battle.environment.atmosphere.parcels().iter().any(|p| p.vapor > 0.), "{:?}", river.battle.environment.atmosphere);

    // The actual impact, with no synthetic clouds added, cuts a firing
    // lane across the river. An observer above the bank still has a view.
    let mist = river.battle.environment.atmosphere.parcels().iter().find(|p| p.vapor > 0.).unwrap();
    let across = Vec3::Z * 40.;
    assert!(river.battle.environment.atmosphere.screens(mist.center - across, mist.center + across));
    let high = mist.center + Vec3::Y * 50.;
    assert!(!river.battle.environment.atmosphere.screens(high - across, high + across));

    let make_world = || {
        let (mut world, shooter, goal) = setup();
        let target = world.create_object_for_player("DragonCollisionVehicle", 2, goal).unwrap();
        let source = world.objects.get_mut(&shooter).unwrap();
        assert!(source.is_alive());
        assert_eq!(source.authored_weapon_name_for_slot(0), Some("DragonTankFlameWeapon"));
        source.set_active_weapon_slot(0);
        assert!(source.set_weapon_lock(0, WeaponLockType::LockedPermanently));
        source.set_prev_victim_pos(Some(goal));
        source.set_max_shots_to_fire(1);
        let source = &world.objects[&shooter];
        let victim = &world.objects[&target];
        assert!(victim.is_alive());
        assert!(source.is_within_attack_range_for_slot(0, victim), "{:?}", source.armament.slot(0));
        assert!(source.can_fire_with_solo_set(10.0, &world.rules.combat_rules.solo_weapon_bonus_set));
        assert_eq!(
            world.attack_fire_weapon_update(shooter, target, 10.0),
            AttackFireResult::Success
        );
        world.drain_pending_projectiles_into_combat();
        let shots = world.weapons.combat_system.projectiles_snapshot();
        assert_eq!(shots.len(), 1);
        let id = shots[0].id;
        assert_eq!(shots[0].projectile_object_name, "DragonTankFlameProjectile");
        assert!(shots[0].missile_motion.is_some());
        assert_eq!(world.objects[&id].owner_player_id, Some(1));
        (world, target, id)
    };

    let dt = 1.0 / 30.0;
    let (mut clear, target, id) = make_world();
    assert!(clear.update_owned_projectile_impacts(dt).unwrap().is_empty());
    let clear_shot = &clear.weapons.combat_system.get_projectiles()[&id];
    assert!(clear_shot.is_warhead_armed());
    let contact = clear_shot.position;
    assert!(contact.distance(clear.objects[&target].get_position()) > 10.0);

    for (controller, offset, collision) in [
        (2, Vec3::ZERO, true),
        (3, Vec3::ZERO, false),
        (2, Vec3::Z * 5.25, false),
    ] {
        let (mut world, target, shot) = make_world();
        assert_eq!(shot, id);
        let blocker = world
            .create_object_for_player("DragonCollisionVehicle", controller, contact + offset)
            .unwrap();
        let physical_contact =
            host_geom_collides(&clear.objects[&id], &world.objects[&blocker]).is_some();
        assert_eq!(physical_contact, offset == Vec3::ZERO);
        assert_eq!(
            world.object_relationship(&world.objects[&shot], &world.objects[&blocker]),
            if controller == 2 {
                game_engine::common::game_common::Relationship::Enemies
            } else {
                game_engine::common::game_common::Relationship::Allies
            }
        );
        world.update_owned_projectile_impacts(dt).unwrap();
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        let detonated = world.objects[&shot].status.no_collisions;
        assert_eq!(detonated, collision, "controller {controller} crossing the flame");
        assert_eq!(world.objects[&blocker].active_body_ledger.health.current, if collision { 90.0 } else { 100.0 });
        assert_eq!(world.objects[&target].active_body_ledger.health.current, 100.0);
        if collision {
            world.timing.frame += 1;
            world.update_owned_projectile_impacts(dt).unwrap();
            world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
            assert_eq!(world.objects[&blocker].active_body_ledger.health.current, 90.0);
        }
    }
}

#[test]
fn mounted_projectile_draw_preserves_the_shell_model_and_invisible_flame() {
    use crate::presentation_frame::PresentationFrame;

    let source = super::patriot_retail_battery_tests::base_ini("Object/WeaponObjects.ini");
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content(&source, "WeaponObjects.ini").unwrap();
    let mut world = GameLogic::new();
    for name in ["BattleMasterTankShell", "OverlordTankShell", "DragonTankFlameProjectile"] {
        let row = parser.get_definition(name).unwrap();
        let template = GameLogic::build_template_from_object_definition(name, row, None);
        world.get_templates_mut().insert(name.into(), template);
        let combat = world.combat_system_mut();
        let id = combat.fire_projectile(
            Vec3::ZERO,
            Vec3::X * 100.0,
            &Weapon::default(),
            ObjectId(100),
            None,
            30.0,
        );
        combat.projectile_mut(id).unwrap().projectile_object_name = name.into();
    }

    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let draws = frame.projectile_render_inputs();
    assert_eq!(draws.len(), 2);
    for name in ["BattleMasterTankShell", "OverlordTankShell"] {
        let shell = draws.iter().find(|draw| draw.projectile_object_name == name).unwrap();
        assert!(shell.model_key.eq_ignore_ascii_case("AVTankShel"), "{shell:?}");
    }
    assert!(frame.effects.projectiles.iter().any(|projectile| {
        projectile.projectile_object_name == "DragonTankFlameProjectile"
            && projectile.model_key.eq_ignore_ascii_case("NULL")
            && projectile.model_hidden
    }));
}

fn stream_world(slots: [&str; 3], missing_projectile: bool) -> GameLogic {
    use crate::assets::ini_template_loader::{
        WeaponDefinitionLoadType, parse_weapon_definitions_ini_into,
    };
    use crate::fixture_content::FixtureObject;
    let mut rows = HashMap::new();
    assert_eq!(
        parse_weapon_definitions_ini_into(
            &mut rows,
            "Weapon AuthoredDragonFlameExplicitEmptyStream\n ProjectileStreamName = PreviouslyAuthoredProjectileStream\nEnd\n",
            WeaponDefinitionLoadType::Normal,
        ),
        1
    );
    assert_eq!(
        rows[&EMPTY_DRAGON.to_ascii_lowercase()].projectile_stream_name,
        "PreviouslyAuthoredProjectileStream"
    );
    let rules = [
        (PRIMARY, Some(PRIMARY_STREAM)),
        (SECONDARY, Some(SECONDARY_STREAM)),
        (TERTIARY, Some(TERTIARY_STREAM)),
        (EMPTY_DRAGON, Some("")),
        (OMITTED_DRAGON, None),
        (EMPTY_SECONDARY, Some("")),
        (EMPTY_TERTIARY, Some("")),
    ];
    let mut ini = String::new();
    for (name, stream) in rules {
        ini.push_str(&format!(
            "Weapon {name}\n  PrimaryDamage = 7\n  PrimaryDamageRadius = 0\n  AttackRange = 200\n  DamageType = SMALL_ARMS\n  ProjectileObject = AuthoredStreamLiveProjectile\n  WeaponSpeed = 30\n  DelayBetweenShots = 1000\n  ClipSize = 8\n  ClipReloadTime = 1000\n  PreAttackDelay = 0\n  AntiGround = Yes\n"
        ));
        if let Some(stream) = stream {
            ini.push_str(&format!("  ProjectileStreamName = \"{stream}\"\n"));
        }
        ini.push_str("End\n");
    }
    assert_eq!(
        parse_weapon_definitions_ini_into(
            &mut rows,
            &ini,
            WeaponDefinitionLoadType::CreateOverrides,
        ),
        rules.len()
    );
    for (name, stream) in rules {
        let definition = &rows[&name.to_ascii_lowercase()];
        assert_eq!(definition.projectile_stream_name, stream.unwrap_or(""));
        assert_eq!(definition.projectile_name, "AuthoredStreamLiveProjectile");
        assert_eq!(
            definition.weapon_speed.to_bits(),
            (30.0f32 * (1.0f32 / 30.0f32)).to_bits()
        );
        assert_eq!(definition.clip_size, 8);
        assert_eq!(definition.attack_range, 200.0);
    }
    if missing_projectile {
        rows.get_mut(&PRIMARY.to_ascii_lowercase())
            .unwrap()
            .projectile_name = "UnresolvedHostDragonFlameStreamContract".into();
    }
    let objects = [
        FixtureObject::new("AuthoredStreamLiveProjectile")
            .kind_of("PROJECTILE")
            .health(1.0)
            .field("Locomotor = SET_NORMAL MissileDefenderMissileLocomotor")
            .module("Behavior = PhysicsBehavior ModuleTag_Physics\n Mass = 1\nEnd")
            .module("Behavior = MissileAIUpdate ModuleTag_Flight\n IgnitionDelay = 0\n InitialVelocity = 30\n TryToFollowTarget = Yes\nEnd"),
        FixtureObject::new("AuthoredStreamShooter")
            .kind_of("INFANTRY CAN_ATTACK")
            .health(100.0)
            .module("Behavior = AIUpdateInterface ModuleTag_ShooterAI\nEnd")
            .weapon("PRIMARY", slots[0])
            .weapon("SECONDARY", slots[1])
            .weapon("TERTIARY", slots[2]),
        FixtureObject::new("AuthoredStreamTarget")
            .kind_of("INFANTRY")
            .health(100.0),
    ];
    let content = objects.iter().map(FixtureObject::ini).collect::<String>();
    let mut world = GameLogic::new();
    world
        .admit_locomotor_definitions(crate::fixture_content::retail_locomotors_with_missile_flight())
        .expect("Locomotor catalog admitted before Object content");
    world
        .admit_receiving_module_content_with_weapons(
            crate::assets::ReceivingObjectContent::from_sources([
                ("authored-stream-content.ini".into(), content),
            ])
            .unwrap(),
            Some(generals_sim::weapon::WeaponCatalog::from_named_definitions(rows).unwrap()),
        )
        .unwrap();
    world
}

fn prepare_world(
    slots: [&str; 3],
    selected: u8,
    missing_projectile: bool,
) -> (GameLogic, ObjectId, ObjectId) {
    let mut world = stream_world(slots, missing_projectile);
    let source = world
        .create_object("AuthoredStreamShooter", Team::USA, Vec3::new(0.0, 20.0, 0.0))
        .unwrap();
    let target = world
        .create_object(
            "AuthoredStreamTarget",
            Team::China,
            Vec3::new(30.0, 0.0, 0.0),
        )
        .unwrap();
    assert!(
        world.objects[&target].armament.weapon.is_none(),
        "actual target admission honors explicit unarmed rules"
    );
    world.set_current_frame(100);
    let target_position = world.objects[&target].get_position();
    {
        let shooter = world.objects.get_mut(&source).unwrap();
        for slot in 0..3u8 {
            assert_eq!(
                shooter.authored_weapon_name_for_slot(slot),
                Some(slots[usize::from(slot)])
            );
            assert_eq!(shooter.armament.slot(slot).unwrap().ammo, Some(8));
        }
        // A real player-selected slot, not a fabricated queue or registry entry.
        shooter.set_active_weapon_slot(selected);
        assert!(shooter.set_weapon_lock(selected, WeaponLockType::LockedPermanently));
        shooter.set_prev_victim_pos(Some(target_position));
        assert_eq!(shooter.armament.selected_slot(), Some(selected));
    }
    (world, source, target)
}

fn fire_and_tick(slots: [&str; 3], selected: u8) -> (GameLogic, ObjectId, ObjectId) {
    let (mut world, source, target) = prepare_world(slots, selected, false);
    assert!(
        world.objects[&source].is_within_attack_range_for_slot(selected, &world.objects[&target])
    );
    assert_eq!(
        world.attack_fire_weapon_update(source, target, 10.0),
        AttackFireResult::Success
    );
    assert_eq!(
        world.objects[&source].weapon_discharge_marker().weapon_slot,
        selected
    );
    assert_eq!(world.objects[&source].armament.firing.last_fire_slot, selected);
    for slot in 0..3u8 {
        assert_eq!(
            world.objects[&source].armament.slot(slot).unwrap().ammo,
            Some(if slot == selected { 7 } else { 8 })
        );
    }
    world.drain_pending_projectiles_into_combat();
    assert_eq!(world.weapons.combat_system.projectile_count(), 1);
    assert!(world.projectile_stream_snapshot().is_empty());
    {
        let projectiles = world.weapons.combat_system.projectiles_snapshot();
        let shot = projectiles[0];
        assert_eq!(shot.historic_weapon_key, slots[usize::from(selected)]);
        assert_eq!(shot.projectile_object_name, "AuthoredStreamLiveProjectile");
        assert_eq!(shot.shooter_id, source);
        assert_eq!(shot.target_id, Some(target));
        assert_eq!(shot.damage, 7.0);
    }
    let _ = world.update_with_dt(1.0 / 30.0);
    assert_eq!(world.timing.frame, 101, "actual ordinary simulation advanced once");
    assert_eq!(
        world.weapons.combat_system.projectile_count(),
        1,
        "slow accepted projectile still flies"
    );
    assert_eq!(
        world.objects[&target].active_body_ledger.health.current, 100.0,
        "stream observation precedes real impact"
    );
    assert_eq!(world.objects[&source].armament.firing.active_weapon_slot, selected);
    (world, source, target)
}

fn assert_stream_case(slots: [&str; 3], selected: u8, expected: Option<&str>) {
    let (world, source, target) = fire_and_tick(slots, selected);
    let streams = world.projectile_stream_snapshot();
    match expected {
        None => assert!(
            streams.is_empty(),
            "CPP exact empty template must not create stream; got {streams:?}"
        ),
        Some(expected) => {
            assert_eq!(streams.len(), 1);
            let (owner, name, points, victim) = &streams[0];
            assert_eq!(*owner, source);
            assert_eq!(name, expected);
            assert!(!points.is_empty());
            assert_eq!(*victim, Some(target));
        }
    }
}

#[test]
fn authored_explicit_empty_dragon_stream_never_uses_substring_seed() {
    assert_stream_case([EMPTY_DRAGON, SECONDARY, TERTIARY], 0, None);
}

#[test]
fn authored_default_empty_dragon_stream_never_uses_substring_seed() {
    assert_stream_case([OMITTED_DRAGON, SECONDARY, TERTIARY], 0, None);
}

#[test]
fn authored_empty_secondary_stream_never_inherits_primary_or_tertiary() {
    assert_stream_case([PRIMARY, EMPTY_SECONDARY, TERTIARY], 1, None);
}

#[test]
fn authored_empty_tertiary_stream_never_inherits_primary_or_secondary() {
    assert_stream_case([PRIMARY, SECONDARY, EMPTY_TERTIARY], 2, None);
}

#[test]
fn authored_secondary_stream_uses_exact_accepted_weapon_template() {
    assert_stream_case([PRIMARY, SECONDARY, TERTIARY], 1, Some(SECONDARY_STREAM));
}

#[test]
fn authored_tertiary_stream_uses_exact_accepted_weapon_template() {
    assert_stream_case([PRIMARY, SECONDARY, TERTIARY], 2, Some(TERTIARY_STREAM));
}

#[test]
fn unresolved_authored_projectile_commits_delayed_damage_without_stream() {
    use crate::game_logic::combat::live_projectileless_delayed_count_for_test;

    // WeaponTemplate::postProcessLoad leaves m_projectileTmpl null for this
    // unresolved name. Weapon.cpp takes the projectileless delivery branch.
    let (mut world, source, target) = prepare_world([PRIMARY, SECONDARY, TERTIARY], 0, true);
    let marker = world.objects[&source].weapon_discharge_marker().sequence;
    assert_eq!(
        world.attack_fire_weapon_update(source, target, 10.0),
        AttackFireResult::Success
    );
    for slot in 0..3u8 {
        assert_eq!(
            world.objects[&source].armament.slot(slot).unwrap().ammo,
            Some(if slot == 0 { 7 } else { 8 })
        );
    }
    assert_eq!(
        world.objects[&source].weapon_discharge_marker().sequence,
        marker + 1
    );
    world.drain_pending_projectiles_into_combat();
    assert_eq!(world.weapons.combat_system.projectile_count(), 0);
    assert_eq!(live_projectileless_delayed_count_for_test(&world.weapons.combat_system), 1);
    world.set_current_frame(101);
    world.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(world.objects[&target].active_body_ledger.health.current, 100.0);
    world.set_current_frame(200);
    world.apply_owned_projectileless_delayed_damage().unwrap();
    assert!(world.objects[&target].active_body_ledger.health.current < 100.0);
    assert_eq!(live_projectileless_delayed_count_for_test(&world.weapons.combat_system), 0);
    assert!(world.projectile_stream_snapshot().is_empty());
}

#[test]
fn receiving_stream_launch_binding_survives_override_and_encoded_save_load() {
    // Launch-time stream binding must outlive later Weapon.ini overrides. Full
    // WorldSnapshot capture now requires admitted ReceivingBaseAI; PJST + live
    // combat projectiles prove the same residual without that gate.
    let (mut world, source, target) = fire_and_tick([PRIMARY, SECONDARY, TERTIARY], 1);
    let binding = world.weapons.combat_system.projectiles_snapshot()[0]
        .stream_binding
        .clone()
        .unwrap();
    assert_eq!(binding.slot, 1);
    assert_eq!(binding.name, SECONDARY_STREAM);
    world
        .apply_receiving_weapon_overrides(&[format!(
            "Weapon {SECONDARY}\n ProjectileStreamName = ChangedAfterLaunch\nEnd\n"
        )])
        .unwrap();
    assert_eq!(
        world.weapons.combat_system.projectiles_snapshot()[0]
            .stream_binding
            .as_ref(),
        Some(&binding),
        "override must not rewrite the accepted shot binding"
    );
    let record = crate::save_load::snapshot::projectile_stream_persist::capture_record(&world)
        .unwrap();
    // Clear and restore streams from PJST while the in-flight projectile keeps
    // its launch binding (C++ Weapon::m_projectileStreamID / stream name).
    world.weapons.weapon_fire.projectile_streams.clear();
    assert!(world.projectile_stream_snapshot().is_empty());
    crate::save_load::snapshot::projectile_stream_persist::apply_record(record, &mut world)
        .unwrap();
    // Re-seed from live projectiles through the ordinary tick.
    let _ = world.update_with_dt(1.0 / 30.0);
    assert_eq!(world.weapons.combat_system.projectile_count(), 1, "the launch must still be in flight");
    let streams = world.projectile_stream_snapshot();
    assert_eq!(streams.len(), 1);
    assert_eq!(streams[0].0, source);
    assert_eq!(streams[0].1, SECONDARY_STREAM);
    assert_eq!(streams[0].3, Some(target));
    assert_eq!(
        world.weapons.combat_system.projectiles_snapshot()[0]
            .stream_binding
            .as_ref(),
        Some(&binding)
    );
    assert_eq!(world.objects[&target].active_body_ledger.health.current, 100.0);
    assert_eq!(
        world.objects[&source].armament.slot(1).unwrap().ammo,
        Some(7)
    );
}

#[test]
fn accepted_queued_stream_survives_restore_and_weapon_selection_in_same_id_worlds() {
    let slots = [PRIMARY, SECONDARY, TERTIARY];
    let (mut first, first_source, first_target) = prepare_world(slots, 1, false);
    let (mut second, second_source, second_target) =
        prepare_world([PRIMARY, TERTIARY, SECONDARY], 1, false);
    assert_eq!((first_source, first_target), (second_source, second_target));

    for (world, source, target, fired_slot, stream_name) in [
        (&mut first, first_source, first_target, 1, SECONDARY_STREAM),
        (&mut second, second_source, second_target, 1, TERTIARY_STREAM),
    ] {
        let shooter = world.objects.get_mut(&source).unwrap();
        let (_, accepted) = shooter
            .prepare_passive_weapon_shot(
                fired_slot,
                target,
                10.0,
                true,
                world.timing.frame,
                shooter.get_position(),
                &mut world.weapons.combat_system.fire_sound_loop_events,
                &mut world.events.attack_events,
                Some(&world.rules.combat_rules.projectile_definitions),
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            )
            .expect("accept an authored projectile");
        crate::game_logic::combat::queue_projectile(&mut world.weapons.combat_system, accepted);
        assert_eq!(world.weapons.combat_system.projectile_count(), 0);

        let pending = world.weapons.combat_system.pending_combat_snapshot();
        let bytes = generals_save::codec::encode(&pending).unwrap();
        assert_eq!(world.weapons.combat_system.take_pending_projectiles().len(), 1);
        world.weapons.combat_system.restore_pending_combat(&generals_save::codec::decode_exact(&bytes).unwrap());
        let shooter = world.objects.get_mut(&source).unwrap();
        assert!(shooter.set_weapon_lock(0, WeaponLockType::LockedPermanently));
        shooter.set_active_weapon_slot(0);
        shooter.set_max_shots_to_fire(0);

        world.drain_pending_projectiles_into_combat();
        let _ = world.update_with_dt(1.0 / 30.0);
        let streams = world.projectile_stream_snapshot();
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].0, source);
        assert_eq!(streams[0].1, stream_name);
        let projectiles = world.weapons.combat_system.projectiles_snapshot();
        assert_eq!(projectiles.len(), 1);
        assert_eq!(projectiles[0].stream_binding.as_ref().unwrap().slot, fired_slot);
    }
}

#[test]
fn concurrent_primary_and_secondary_streams_stay_distinct() {
    // C++ Weapon.cpp:2388 — each Weapon owns m_projectileStreamID. A dual-slot
    // firer must keep two ribbons instead of collapsing onto the shooter.
    let (mut world, source, target) = prepare_world([PRIMARY, SECONDARY, TERTIARY], 0, false);
    for slot in [0u8, 1u8] {
        {
            let shooter = world.objects.get_mut(&source).unwrap();
            assert!(shooter.set_weapon_lock(slot, WeaponLockType::LockedPermanently));
            shooter.set_active_weapon_slot(slot);
            assert_eq!(shooter.armament.selected_slot(), Some(slot));
        }
        assert_eq!(
            world.attack_fire_weapon_update(source, target, 10.0),
            AttackFireResult::Success,
            "slot {slot} must fire"
        );
    }
    world.drain_pending_projectiles_into_combat();
    assert_eq!(world.weapons.combat_system.projectile_count(), 2);
    let bindings: Vec<_> = world
        .weapons.combat_system
        .projectiles_snapshot()
        .into_iter()
        .map(|p| {
            p.stream_binding
                .clone()
                .expect("accepted shot keeps stream binding")
        })
        .collect();
    assert!(
        bindings.iter().any(|b| b.slot == 0 && b.name == PRIMARY_STREAM),
        "missing primary binding: {bindings:?}"
    );
    assert!(
        bindings.iter().any(|b| b.slot == 1 && b.name == SECONDARY_STREAM),
        "missing secondary binding: {bindings:?}"
    );
    let _ = world.update_with_dt(1.0 / 30.0);
    let mut streams = world.projectile_stream_snapshot();
    streams.sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(
        streams.len(),
        2,
        "per-Weapon streams must not collapse: {streams:?}"
    );
    let names: Vec<&str> = streams.iter().map(|s| s.1.as_str()).collect();
    assert!(names.contains(&PRIMARY_STREAM), "{names:?}");
    assert!(names.contains(&SECONDARY_STREAM), "{names:?}");
    assert!(streams.iter().all(|s| s.0 == source));
    assert!(streams.iter().all(|s| s.3 == Some(target)));
}

// Retail WeaponObjects.ini puts the uranium WeaponBonusUpgrade on the shell,
// not on the Overlord. DumbProjectileBehavior.cpp:318-321 retains launcher
// flags; :517 detonates with those flags plus the projectile's current flags.
fn uranium_projectile_world() -> (GameLogic, ObjectId, ObjectId) {
    const SHELL: &str = "Object OverlordTankShell\nKindOf = PROJECTILE\n\
        Body = ActiveBody ShellBody\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
        Behavior = DumbProjectileBehavior Flight\nFirstHeight = 10\nSecondHeight = 10\n\
        FirstPercentIndent = 50%\nSecondPercentIndent = 90%\nEnd\n\
        Behavior = PhysicsBehavior Physics\nMass = 0.01\nEnd\n\
        Behavior = WeaponBonusUpgrade Uranium\nTriggeredBy = Upgrade_ChinaUraniumShells\nEnd\nEnd\n";
    const CARRIERS: &str = "\nObject CustomOverlordGunCarrier\nKindOf = VEHICLE SELECTABLE CAN_ATTACK\n\
        Body = ActiveBody BodyTag\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\n\
        WeaponSet\nConditions = None\nWeapon = PRIMARY OverlordTankGun\nEnd\n\
        Behavior = AIUpdateInterface CarrierAI\nEnd\nEnd\n\
        Object ChinaTankOverlord\nKindOf = VEHICLE SELECTABLE CAN_ATTACK\n\
        Body = ActiveBody BodyTag\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\n\
        WeaponSet\nConditions = None\nWeapon = PRIMARY AlternateUraniumGun\nEnd\n\
        Behavior = AIUpdateInterface CarrierAI\nEnd\nEnd\n\
        Object UraniumProjectileTarget\nKindOf = VEHICLE SELECTABLE CAN_ATTACK\n\
        Body = ActiveBody BodyTag\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\n\
        Behavior = AIUpdateInterface TargetAI\nEnd\n\
        Geometry = Sphere\nGeometryMajorRadius = 0\nEnd\n";
    let object_content = format!("{SHELL}{CARRIERS}");
    let mut parser = crate::assets::ini_parser::IniParser::new();
    parser.parse_ini_content(&object_content, "uranium-projectile.ini").unwrap();
    let objects: Vec<_> = parser.get_all_definitions().iter()
        .map(|(name, row)| (name.clone(), row.clone())).collect();
    let mut weapons = HashMap::new();
    crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
        &mut weapons,
        "Weapon OverlordTankGun\nPrimaryDamage = 80\nPrimaryDamageRadius = 5\n\
         SecondaryDamage = 20\nSecondaryDamageRadius = 10\nAttackRange = 175\n\
         DamageType = ARMOR_PIERCING\nProjectileObject = OverlordTankShell\n\
         WeaponSpeed = 30\nRadiusDamageAffects = ALLIES ENEMIES NEUTRALS\nDelayBetweenShots = 300\nClipSize = 2\n\
         ClipReloadTime = 2000\nAntiGround = Yes\nWeaponBonus = PLAYER_UPGRADE DAMAGE 125%\nEnd\n\
         Weapon AlternateUraniumGun\nPrimaryDamage = 40\nPrimaryDamageRadius = 5\n\
         AttackRange = 175\nDamageType = ARMOR_PIERCING\nProjectileObject = OverlordTankShell\n\
         WeaponSpeed = 30\nClipSize = 2\nAntiGround = Yes\nWeaponBonus = PLAYER_UPGRADE DAMAGE 150%\nEnd\n",
        crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
    );
    let mut world = GameLogic::new();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![0; 1024];
    map.boundaries = vec![glam::IVec2::new(32, 32)];
    world.services.world_services.terrain().write().unwrap().map_state_mut().admit_geometry(map).unwrap();
    world.initialize_receiving_partition_grid().unwrap();
    for (id, team) in [(0, Team::China), (1, Team::China), (2, Team::GLA)] {
        let mut player = Player::new(id, team, "uranium test", id == 0);
        player.alliance_team = id as i32;
        world.add_player(player);
    }
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut world, "Upgrade_ChinaUraniumShells", "PLAYER", 0, 1,
    );
    world.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([
            ("uranium-projectile.ini".into(), object_content),
        ]).unwrap(),
    ).unwrap();
    world.admit_weapon_content_snapshot(
        weapons.into_values().map(|rule| (rule.name.clone(), rule)).collect(),
        &objects,
    ).unwrap();
    let source = world.create_object_for_player("CustomOverlordGunCarrier", 0, Vec3::ZERO).unwrap();
    let target = world.create_object_for_player("UraniumProjectileTarget", 2, Vec3::new(30.0, 0.0, 0.0)).unwrap();
    world.timing.frame = 100;
    let target_pos = world.objects[&target].get_position();
    world.objects.get_mut(&source).unwrap().set_prev_victim_pos(Some(target_pos));
    (world, source, target)
}

fn uranium_launch(world: &mut GameLogic, source: ObjectId, target: ObjectId) {
    // The fire path puts the carrier in Attacking. Limit this test to the
    // accepted shell while ordinary ticks keep running the carrier's AI.
    world.objects.get_mut(&source).unwrap().set_max_shots_to_fire(1);
    assert_eq!(world.attack_fire_weapon_update(source, target, 10.0), AttackFireResult::Success);
    world.drain_pending_projectiles_into_combat();
    assert_eq!(world.weapons.combat_system.projectile_count(), 1);
    assert!(!world.objects[&source].has_max_shots_remaining());
    assert_eq!(world.objects[&target].active_body_ledger.health.current, 1000.0);
}

fn uranium_impact(world: &mut GameLogic, target: ObjectId) -> f32 {
    let shell_id = world.weapons.combat_system.projectiles_snapshot()[0].id;
    for _ in 0..300 {
        let _ = world.update_with_dt(1.0 / 30.0);
        let shots = world.weapons.combat_system.get_projectiles();
        if shots.is_empty() {
            let health = world.objects[&target].active_body_ledger.health.current;
            for _ in 0..30 {
                let _ = world.update_with_dt(1.0 / 30.0);
                assert_eq!(world.weapons.combat_system.projectile_count(), 0);
                assert_eq!(world.objects[&target].active_body_ledger.health.current, health);
            }
            return 1000.0 - health;
        }
        assert_eq!(shots.len(), 1);
        assert!(shots.contains_key(&shell_id), "the original shell must still be in flight");
        assert_eq!(world.objects[&target].active_body_ledger.health.current, 1000.0, "damage must retire the shell");
    }
    panic!("shell {shell_id:?} must actually arrive");
}

#[test]
fn uranium_carrier_repeat_fire_uses_two_distinct_shells() {
    let (mut world, source, target) = uranium_projectile_world();
    assert_eq!(world.attack_fire_weapon_update(source, target, 10.0), AttackFireResult::Success);
    world.drain_pending_projectiles_into_combat();
    let shots = world.weapons.combat_system.projectiles_snapshot();
    assert_eq!(shots.len(), 1, "expected one shell from the accepted shot");
    let first_id = shots[0].id;
    let mut first_hit_frame = None;
    let mut second_id = None;
    for _ in 0..60 {
        let _ = world.update_with_dt(1.0 / 30.0);
        let shots = world.weapons.combat_system.get_projectiles();
        match world.objects[&target].active_body_ledger.health.current {
            1000.0 => {}
            920.0 if first_hit_frame.is_none() => {
                assert!(!shots.contains_key(&first_id));
                assert_eq!(shots.len(), 1, "the carrier's next shell is still in flight");
                first_hit_frame = Some(world.timing.frame);
                second_id = shots.keys().next().copied();
            }
            920.0 => {
                assert_eq!(shots.len(), 1);
                assert!(shots.contains_key(&second_id.unwrap()));
            }
            840.0 => {
                assert!(shots.is_empty());
                assert_eq!(world.timing.frame - first_hit_frame.unwrap(), 9);
                return;
            }
            health => panic!("unexpected health after firing two 80 HP shells: {health}"),
        }
    }
    panic!("both shells must arrive");
}

#[test]
fn uranium_shell_upgrade_is_owner_scoped_at_launch_in_flight_and_after_load() {
    const UPGRADE: &str = "Upgrade_ChinaUraniumShells";
    let (mut unupgraded, source, target) = uranium_projectile_world();
    // Collision detonates at the shell position, not the target center
    // (DumbProjectileBehavior.cpp:500-517). A perpendicular offset stays
    // between the 5 and 10 radii even when contact occurs before the center.
    let unupgraded_splash = unupgraded.create_object_for_player(
        "UraniumProjectileTarget", 2, Vec3::new(30.0, 0.0, 7.0),
    ).unwrap();
    unupgraded.add_completed_player_upgrade(1, UPGRADE);
    uranium_launch(&mut unupgraded, source, target);
    assert_eq!(uranium_impact(&mut unupgraded, target), 80.0);
    assert_eq!(unupgraded.objects[&unupgraded_splash].active_body_ledger.health.current, 980.0);

    let (mut before, source, target) = uranium_projectile_world();
    let upgraded_splash = before.create_object_for_player(
        "UraniumProjectileTarget", 2, Vec3::new(30.0, 0.0, 7.0),
    ).unwrap();
    before.add_completed_player_upgrade(0, UPGRADE);
    assert!(!before.objects[&source].armament.upgrades.weapon_bonus_player_upgrade, "retail carrier has no upgrade module");
    uranium_launch(&mut before, source, target);
    let (mut independent, independent_source, independent_target) = uranium_projectile_world();
    uranium_launch(&mut independent, independent_source, independent_target);
    assert_eq!(uranium_impact(&mut independent, independent_target), 80.0);
    assert_eq!(uranium_impact(&mut before, target), 100.0);
    assert_eq!(before.objects[&upgraded_splash].active_body_ledger.health.current, 975.0);

    // The retail chassis name must not select the retail gun's 125% rule.
    // This carrier is born after research and authors a different 150% gun.
    let (mut mismatch, _, target) = uranium_projectile_world();
    mismatch.add_completed_player_upgrade(0, UPGRADE);
    let named = mismatch.create_object_for_player("ChinaTankOverlord", 0, Vec3::ZERO).unwrap();
    let target_pos = mismatch.objects[&target].get_position();
    mismatch.objects.get_mut(&named).unwrap().set_prev_victim_pos(Some(target_pos));
    uranium_launch(&mut mismatch, named, target);
    assert_eq!(uranium_impact(&mut mismatch, target), 60.0);

    // The flight module retains launcher conditions even if the launcher
    // loses them before the shell hits (DumbProjectileBehavior.cpp:319).
    let (mut captured, source, target) = uranium_projectile_world();
    captured.objects.get_mut(&source).unwrap().set_weapon_bonus_player_upgrade(true);
    uranium_launch(&mut captured, source, target);
    captured.objects.get_mut(&source).unwrap().set_weapon_bonus_player_upgrade(false);
    assert_eq!(uranium_impact(&mut captured, target), 100.0);

    let (mut flying, source, target) = uranium_projectile_world();
    uranium_launch(&mut flying, source, target);
    flying.add_completed_player_upgrade(0, UPGRADE);
    let builder = crate::save_load::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&flying).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let saved = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let (mut loaded, _, _) = uranium_projectile_world();
    builder.restore_from_snapshot(&saved, &mut loaded).unwrap();
    assert_eq!(uranium_impact(&mut flying, target), 100.0);
    assert_eq!(uranium_impact(&mut loaded, target), 100.0);

    let (mut before_load, source, target) = uranium_projectile_world();
    uranium_launch(&mut before_load, source, target);
    let saved = builder.create_world_snapshot(&before_load).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let saved = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let (mut loaded_before_upgrade, _, _) = uranium_projectile_world();
    builder.restore_from_snapshot(&saved, &mut loaded_before_upgrade).unwrap();
    loaded_before_upgrade.add_completed_player_upgrade(0, UPGRADE);
    assert_eq!(uranium_impact(&mut loaded_before_upgrade, target), 100.0);
}

#[test]
fn pending_shell_bonus_after_load_waits_for_receiving_materialization_phase() {
    use generals_sim::weapon::WeaponBonusConditionType;

    let (mut source_world, source, target) = uranium_projectile_world();
    source_world.add_completed_player_upgrade(0, "Upgrade_ChinaUraniumShells");
    let shooter = source_world.objects.get_mut(&source).unwrap();
    shooter.set_max_shots_to_fire(1);
    let muzzle = shooter.get_position();
    let (_, accepted) = shooter.prepare_passive_weapon_shot(
        game_engine::common::rts::action_manager::WeaponSlotType::Primary as u8,
        target,
        10.0,
        false,
        source_world.timing.frame,
        muzzle,
        &mut source_world.weapons.combat_system.fire_sound_loop_events,
        &mut source_world.events.attack_events,
        Some(&source_world.rules.combat_rules.projectile_definitions),
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    ).expect("authored shell accepted");
    crate::game_logic::combat::queue_projectile(&mut source_world.weapons.combat_system, accepted);
    source_world
        .materialize_owned_queued_projectiles_with_effects(&mut Default::default())
        .unwrap();
    let shot = source_world.weapons.combat_system.projectiles_snapshot()[0];
    let id = shot.id;
    assert!(!shot.projectile_upgrades_initialized);
    assert_eq!(shot.projectile_bonus_mask, 0);

    let builder = crate::save_load::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source_world).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let saved = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let (mut receiving, _, _) = uranium_projectile_world();
    builder.restore_from_snapshot(&saved, &mut receiving).unwrap();
    let shot = &receiving.weapons.combat_system.get_projectiles()[&id];
    assert!(!shot.projectile_upgrades_initialized);
    assert_eq!(shot.projectile_bonus_mask, 0);

    receiving.drain_pending_projectiles_into_combat();
    let shot = &receiving.weapons.combat_system.get_projectiles()[&id];
    assert!(shot.projectile_upgrades_initialized);
    assert_eq!(
        shot.projectile_bonus_mask,
        1u64 << WeaponBonusConditionType::PlayerUpgrade as u8,
    );
    assert!(!source_world.weapons.combat_system.get_projectiles()[&id].projectile_upgrades_initialized);
    assert_eq!(uranium_impact(&mut receiving, target), 100.0);
}

fn authored_neutron_shell_world(calls_kill: bool) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};
    use crate::game_logic::game_logic::PlayerSideRole;
    let detonate_calls_kill = if calls_kill { "Yes" } else { "No" };

    let mut world = GameLogic::new();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![0; 1024];
    map.boundaries = vec![glam::IVec2::new(32, 32)];
    world.services.world_services.terrain().write().unwrap().map_state_mut().admit_geometry(map).unwrap();
    world.initialize_receiving_partition_grid().unwrap();

    admit_fixture_content(
        &mut world,
        &[
            FixtureObject::new("AuthoredNeutronLauncher")
                .kind_of("VEHICLE SELECTABLE CAN_ATTACK")
                .health(100.0)
                .module("Behavior = AIUpdateInterface CarAI\nEnd")
                .armed("AuthoredNeutronWeapon"),
            FixtureObject::new("AuthoredNeutronTestShell")
                .kind_of("PROJECTILE")
                .health(100.0)
                .model("NeutronFixtureMesh")
                .module("Behavior = DestroyDie Retire\nEnd")
                .module(format!(
                    "Behavior = DumbProjectileBehavior Flight\nFirstHeight = 10\nSecondHeight = 10\n\
                     FirstPercentIndent = 50%\nSecondPercentIndent = 90%\n\
                     DetonateCallsKill = {detonate_calls_kill}\nEnd",
                ))
                .module("Behavior = PhysicsBehavior Physics\nMass = 0.01\nEnd")
                .module("Behavior = NeutronBlastBehavior Pulse\nBlastRadius = 15\nAffectAirborne = No\nEnd"),
            FixtureObject::new("AuthoredNeutronTestVehicle")
                .kind_of("VEHICLE SELECTABLE")
                .health(100.0)
                .field("Geometry = Sphere")
                .field("GeometryMajorRadius = 0"),
        ],
        &[FixtureWeapon::new("AuthoredNeutronWeapon")
            .damage(10.0)
            .radius(5.0)
            .range(120.0)
            .damage_type("EXPLOSION")
            .field("ProjectileObject = AuthoredNeutronTestShell")
            .field("WeaponSpeed = 30")
            .field("RadiusDamageAffects = ENEMIES")
            .field("AntiGround = Yes")
            .clip(1, 5000)],
    );
    for (id, team) in [(0, Team::China), (2, Team::GLA)] {
        let mut player = Player::new(id, team, "shell fixture", id == 0);
        player.alliance_team = id as i32;
        world.add_player(player);
    }
    let mut neutral = Player::new(9, Team::Neutral, "Neutral", false);
    neutral.map_side.role = PlayerSideRole::Neutral;
    neutral.map_side.map_player_name.clear();
    world.add_player(neutral);
    let source = world
        .create_object_for_player("AuthoredNeutronLauncher", 0, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    let target_position = Vec3::new(130.0, 0.0, 100.0);
    let target = world
        .create_object_for_player("AuthoredNeutronTestVehicle", 2, target_position)
        .unwrap();
    let nearby = world
        .create_object_for_player(
            "AuthoredNeutronTestVehicle", 2, target_position + Vec3::new(9.0, 0.0, 0.0),
        )
        .unwrap();
    world.timing.frame = 100;
    world.objects.get_mut(&source).unwrap().set_prev_victim_pos(Some(target_position));
    (world, source, target, nearby)
}

fn launch_authored_neutron_shell(world: &mut GameLogic, source: ObjectId, target: ObjectId) -> ObjectId {
    world.objects.get_mut(&source).unwrap().set_max_shots_to_fire(1);
    assert_eq!(world.attack_fire_weapon_update(source, target, 10.0), AttackFireResult::Success);
    world.drain_pending_projectiles_into_combat();
    assert_eq!(world.weapons.combat_system.projectile_count(), 1);
    world.weapons.combat_system.projectiles_snapshot()[0].id
}

#[test]
fn authored_shell_calls_neutron_die_once_after_impact_damage() {
    for calls_die in [true, false] {
        let (mut world, source, target, nearby) = authored_neutron_shell_world(calls_die);
        let shell = launch_authored_neutron_shell(&mut world, source, target);
        assert!(world.host_object(shell).is_some(), "both shell variants own their collision Object");
        let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        assert_eq!(frame.projectile_render_inputs().iter().filter(|item| item.id == shell).count(), 1);
        assert!(frame.poses.direct_host_drawables.iter().all(|item| item.object.id != shell));
        assert_eq!(world.objects[&nearby].active_body_ledger.health.current, 100.0);
        assert!(!world.objects[&nearby].is_unmanned());
        for _ in 0..300 {
            let _ = world.update_with_dt(1.0 / 30.0);
            if world.weapons.combat_system.projectile_count() == 0 {
                break;
            }
        }
        assert_eq!(world.weapons.combat_system.projectile_count(), 0);
        assert_eq!(world.objects[&target].active_body_ledger.health.current, 90.0);
        assert_eq!(world.objects[&nearby].active_body_ledger.health.current, 100.0);
        assert_eq!(world.objects[&target].is_unmanned(), calls_die);
        assert_eq!(world.objects[&nearby].is_unmanned(), calls_die);
        for _ in 0..30 {
            let _ = world.update_with_dt(1.0 / 30.0);
            assert_eq!(world.weapons.combat_system.projectile_count(), 0);
            assert_eq!(world.objects[&target].active_body_ledger.health.current, 90.0);
        }
    }
}

#[test]
fn authored_neutron_shell_reaches_the_same_impact_after_load() {
    let (mut world, source, target, nearby) = authored_neutron_shell_world(true);
    let shell = launch_authored_neutron_shell(&mut world, source, target);
    let _ = world.update_with_dt(1.0 / 30.0);
    let live = world.weapons.combat_system.projectiles_snapshot();
    assert_eq!(live.len(), 1);
    let saved_pos = live[0].position;
    assert_eq!(world.objects[&shell].get_position(), saved_pos);
    // Within the neutron pulse at the saved pose, outside the direct blast
    // and the uninterrupted shell's detonation at the target.
    let early_witness = world
        .create_object_for_player(
            "AuthoredNeutronTestVehicle",
            2,
            Vec3::new(saved_pos.x, 0.0, saved_pos.z + 9.0),
        )
        .unwrap();
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();

    let builder = crate::save_load::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&world).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let (mut restored, _, _, _) = authored_neutron_shell_world(true);
    builder.restore_from_snapshot(&decoded, &mut restored).unwrap();
    assert_eq!(restored.objects[&shell].get_position(), saved_pos);
    restored.checked_projectile_snapshot().unwrap();

    for tick in 1..=300 {
        let _ = world.update_with_dt(1.0 / 30.0);
        let _ = restored.update_with_dt(1.0 / 30.0);
        let remaining = world.weapons.combat_system.projectile_count();
        assert_eq!(restored.weapons.combat_system.projectile_count(), remaining, "tick {tick}");
        for id in [target, nearby, early_witness] {
            let live = &world.objects[&id];
            let loaded = &restored.objects[&id];
            assert_eq!(live.active_body_ledger.health.current, loaded.active_body_ledger.health.current, "tick {tick}, {id:?}");
            assert_eq!(live.is_unmanned(), loaded.is_unmanned(), "tick {tick}, {id:?}");
        }
        if remaining == 0 {
            assert!(tick > 1);
            break;
        }
        assert_eq!(world.objects[&shell].get_position(), restored.objects[&shell].get_position());
        assert_eq!(world.objects[&target].active_body_ledger.health.current, 100.0);
        assert!(!world.objects[&target].is_unmanned());
    }
    assert_eq!(world.weapons.combat_system.projectile_count(), 0);
    assert_eq!(world.objects[&target].active_body_ledger.health.current, 90.0);
    assert!(world.objects[&target].is_unmanned());
    assert!(world.objects[&nearby].is_unmanned());
    assert_eq!(world.objects[&early_witness].active_body_ledger.health.current, 100.0);
    assert!(!world.objects[&early_witness].is_unmanned());
}

#[test]
fn missing_projectile_actor_rejects_capture_and_rebind_without_panicking() {
    let (mut world, source, target, _) = authored_neutron_shell_world(true);
    let shell = launch_authored_neutron_shell(&mut world, source, target);
    assert!(world.checked_projectile_snapshot().is_ok());
    assert!(world.objects.remove(&shell).is_some());
    assert!(world.checked_projectile_snapshot().is_err());
    assert!(world.rebind_projectile_actor_births().is_err());
}
