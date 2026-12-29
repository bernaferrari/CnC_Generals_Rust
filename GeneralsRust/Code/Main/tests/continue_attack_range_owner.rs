use generals_sim::weapon::WeaponDefinition as WeaponTemplate;
use generals_main::command_executor::CommandExecutor;
use generals_main::command_system::{CommandType, GameCommand, ModifierKeys};
use generals_main::game_logic::{GameLogic, KindOf, ObjectId, Player, Team};
use glam::Vec3;
use std::time::UNIX_EPOCH;

#[path = "common/player_slots.rs"]
mod player_slots;

fn world(range: f32, weapon_name: &str) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
    world_with_weapon_bonus(range, weapon_name, 0.0, None, None, false)
}

#[test]
fn selected_attack_order_does_not_teleport_either_session() {
    let (mut owner, attacker, target, _) = world(0.0, "OrderMovementWeapon");
    let (mut peer, peer_attacker, peer_target, _) = world(0.0, "OrderMovementWeapon");
    assert_eq!((attacker, target), (peer_attacker, peer_target));
    for game in [&mut owner, &mut peer] {
        assert!(game.set_registered_object_position(target, Vec3::new(500.0, 0.0, 20.0)));
        game.select_objects_no_sound(1, vec![attacker]);
    }
    let start = owner.host_object(attacker).unwrap().get_position();
    owner.command_attack(1, target);
    assert_eq!(owner.host_object(attacker).unwrap().targeting.target, Some(target));
    assert_eq!(owner.host_object(attacker).unwrap().get_position(), start);
    assert_eq!(peer.host_object(attacker).unwrap().get_position(), start);
}

fn world_with_weapon_bonus(
    range: f32,
    weapon_name: &str,
    scatter: f32,
    extra_radius: Option<f32>,
    extra_damage: Option<f32>,
    secondary_splash: bool,
) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
    world_with_upgrade_damage(
        range,
        weapon_name,
        scatter,
        extra_radius,
        extra_damage,
        secondary_splash,
        None,
        None,
    )
}

fn world_with_upgrade_damage(
    range: f32,
    weapon_name: &str,
    scatter: f32,
    extra_radius: Option<f32>,
    extra_damage: Option<f32>,
    secondary_splash: bool,
    upgrade_damage: Option<u32>,
    laser_name: Option<&str>,
) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
    let mut game = GameLogic::new();
    if let Some(percent) = upgrade_damage {
        game.admit_combat_bonus_ini_sources([format!(
            "GameData\n WeaponBonus = PLAYER_UPGRADE DAMAGE {percent}%\nEnd\n"
        )])
        .unwrap();
    }
    game.admit_object_ini_sources([("ContinueRange.ini".into(),
        format!("Object ChainAttacker\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface AI\n End\n WeaponSet\n Conditions = NONE\n Weapon = PRIMARY {weapon_name}\n End\nEnd\nObject ChainVictim\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 10\n InitialHealth = 10\n End\nEnd\nObject BoundaryPathBlock\n KindOf = STRUCTURE IMMOBILE\n Geometry = CYLINDER\n GeometryMajorRadius = 20\n GeometryHeight = 10\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n"))]).unwrap();
    game.definitions.templates
        .get_mut("ChainVictim")
        .unwrap()
        .add_kind_of(KindOf::Attackable);
    let mut weapon = WeaponTemplate::new(weapon_name.into());
    weapon.primary_damage = 100.0;
    weapon.attack_range = 200.0;
    weapon.continue_attack_range = range;
    weapon.scatter_radius = scatter;
    if let Some(laser_name) = laser_name {
        weapon.laser_name = laser_name.into();
    }
    if extra_radius.is_some() || extra_damage.is_some() {
        use generals_sim::weapon::{WeaponBonus, WeaponBonusConditionType, WeaponBonusField, WeaponBonusSet};
        let mut bonus = WeaponBonus::new();
        if let Some(radius) = extra_radius {
            weapon.primary_damage_radius = 5.0;
            bonus.set_field(WeaponBonusField::Radius, radius);
        }
        if let Some(damage) = extra_damage {
            weapon.primary_damage = 10.0;
            bonus.set_field(WeaponBonusField::Damage, damage);
        }
        let mut set = WeaponBonusSet::new();
        set.set_bonus(WeaponBonusConditionType::SoloHumanEasy, bonus);
        weapon.extra_bonus = Some(set);
    }
    if secondary_splash {
        weapon.primary_damage_radius = 2.0;
        weapon.secondary_damage_radius = 15.0;
        weapon.secondary_damage = 4.0;
        if scatter > 0.0 {
            weapon.scatter_target_scalar = 1.0;
            weapon.scatter_targets = vec![gamelogic::weapon::Coord2D::new(20.0, 0.0)];
        }
    }
    weapon.projectile_name = "NONE".into();
    game.admit_receiving_weapon_snapshot(vec![(weapon_name.into(), weapon)])
        .unwrap();
    let mut owner = Player::new(1, Team::USA, "Owner", true);
    owner.alliance_team = 1;
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    game.add_player(owner);
    game.add_player(enemy);
    let attacker = game
        .create_object_for_player("ChainAttacker", 1, Vec3::new(20.0, 0.0, 20.0))
        .unwrap();
    // C++ human-controlled units ignore mood. Disable idle auto-acquisition so
    // these tests observe the explicit attack and its weapon continuation.
    game.host_object_mut(attacker)
        .unwrap()
        .orders.auto_acquire_idle_bits = 0;
    game.host_object_mut(attacker).unwrap().armament.bonuses.solo = 16;
    game.host_object_mut(attacker)
        .unwrap()
        .armament.upgrades.weapon_bonus_player_upgrade = upgrade_damage.is_some();
    let first = game
        .create_object_for_player("ChainVictim", 2, Vec3::new(40.0, 0.0, 20.0))
        .unwrap();
    let next = game
        .create_object_for_player("ChainVictim", 2, Vec3::new(50.0, 0.0, 20.0))
        .unwrap();
    (game, attacker, first, next)
}

#[test]
fn actual_damage_uses_each_sessions_authored_upgrade_bonus() {
    let (mut weak, attacker, target, _) = world_with_upgrade_damage(
        0.0,
        "SharedUpgradeWeapon",
        0.0,
        None,
        Some(1.0),
        false,
        Some(50),
        None,
    );
    let (mut full, peer_attacker, peer_target, _) = world_with_upgrade_damage(
        0.0,
        "SharedUpgradeWeapon",
        0.0,
        None,
        Some(1.0),
        false,
        Some(200),
        None,
    );
    assert_eq!((attacker, target), (peer_attacker, peer_target));
    assert!(weak.unit_command_attack(attacker, target).unwrap());
    assert!(full.unit_command_attack(attacker, target).unwrap());
    for _ in 0..100 {
        weak.tick_logic_frame(1.0 / 30.0, None, Some(1));
        full.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if weak
            .host_object(target)
            .is_none_or(|object| object.active_body_ledger.health.current < 10.0)
            && full
                .host_object(target)
                .is_none_or(|object| !object.is_alive())
        {
            break;
        }
    }
    assert_eq!(weak.host_object(target).unwrap().active_body_ledger.health.current, 5.0);
    assert!(
        full.host_object(target)
            .is_none_or(|object| !object.is_alive())
    );
}

#[test]
fn actual_splash_uses_the_firing_sessions_weapon_radius_bonus() {
    let (mut wide, attacker, target, nearby) =
        world_with_weapon_bonus(0.0, "SharedBonusWeapon", 0.0, Some(3.0), None, false);
    let (mut narrow, peer_attacker, peer_target, peer_nearby) =
        world_with_weapon_bonus(0.0, "SharedBonusWeapon", 0.0, Some(1.0), None, false);
    assert_eq!(
        (attacker, target, nearby),
        (peer_attacker, peer_target, peer_nearby)
    );
    // Keep the victim's bounding sphere smaller than the five-unit base radius
    // so only the expanded radius reaches the victim ten units from impact.
    wide.host_object_mut(nearby).unwrap().display.selection_radius = 1.0;
    narrow
        .host_object_mut(peer_nearby)
        .unwrap()
        .display.selection_radius = 1.0;
    assert!(wide.unit_command_attack(attacker, target).unwrap());
    assert!(narrow.unit_command_attack(attacker, target).unwrap());
    for _ in 0..100 {
        wide.tick_logic_frame(1.0 / 30.0, None, Some(1));
        narrow.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if wide
            .host_object(target)
            .is_none_or(|object| !object.is_alive())
            && narrow
                .host_object(target)
                .is_none_or(|object| !object.is_alive())
        {
            break;
        }
    }
    assert!(
        wide.host_object(target)
            .is_none_or(|object| !object.is_alive())
    );
    assert!(
        narrow
            .host_object(target)
            .is_none_or(|object| !object.is_alive())
    );
    assert!(
        wide.host_object(nearby)
            .is_none_or(|object| !object.is_alive())
    );
    assert_eq!(
        narrow.host_object(peer_nearby).unwrap().active_body_ledger.health.current,
        10.0
    );
}

#[test]
fn actual_weapon_damage_uses_the_firing_sessions_extra_bonus() {
    let (mut weak, attacker, target, _) =
        world_with_weapon_bonus(0.0, "SharedDamageWeapon", 0.0, None, Some(0.5), false);
    let (mut full, peer_attacker, peer_target, _) =
        world_with_weapon_bonus(0.0, "SharedDamageWeapon", 0.0, None, Some(1.0), false);
    assert_eq!((attacker, target), (peer_attacker, peer_target));
    assert!(weak.unit_command_attack(attacker, target).unwrap());
    assert!(full.unit_command_attack(attacker, target).unwrap());
    for _ in 0..100 {
        weak.tick_logic_frame(1.0 / 30.0, None, Some(1));
        full.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if weak
            .host_object(target)
            .is_none_or(|object| object.active_body_ledger.health.current < 10.0)
            && full
                .host_object(target)
                .is_none_or(|object| !object.is_alive())
        {
            break;
        }
    }
    assert!(
        full.host_object(target)
            .is_none_or(|object| !object.is_alive())
    );
    assert_eq!(weak.host_object(target).unwrap().active_body_ledger.health.current, 5.0);
}

#[test]
fn secondary_splash_damage_uses_the_firing_sessions_bonus() {
    let (mut weak, attacker, target, nearby) =
        world_with_weapon_bonus(0.0, "SharedSecondary", 0.0, None, Some(0.5), true);
    let (mut full, peer_attacker, peer_target, peer_nearby) =
        world_with_weapon_bonus(0.0, "SharedSecondary", 0.0, None, Some(1.0), true);
    assert_eq!(
        (attacker, target, nearby),
        (peer_attacker, peer_target, peer_nearby)
    );
    weak.host_object_mut(nearby).unwrap().display.selection_radius = 1.0;
    full.host_object_mut(peer_nearby).unwrap().display.selection_radius = 1.0;
    assert!(weak.unit_command_attack(attacker, target).unwrap());
    assert!(full.unit_command_attack(attacker, target).unwrap());
    for _ in 0..100 {
        weak.tick_logic_frame(1.0 / 30.0, None, Some(1));
        full.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if weak
            .host_object(target)
            .is_none_or(|object| object.active_body_ledger.health.current < 10.0)
            && full
                .host_object(target)
                .is_none_or(|object| !object.is_alive())
        {
            break;
        }
    }
    assert_eq!(weak.host_object(target).unwrap().active_body_ledger.health.current, 5.0);
    assert!(
        full.host_object(target)
            .is_none_or(|object| !object.is_alive())
    );
    assert_eq!(weak.host_object(nearby).unwrap().active_body_ledger.health.current, 8.0);
    assert_eq!(full.host_object(peer_nearby).unwrap().active_body_ledger.health.current, 6.0);
}

#[test]
fn scattered_secondary_splash_uses_the_firing_sessions_bonus() {
    let (mut weak, attacker, target, nearby) =
        world_with_weapon_bonus(0.0, "SharedScatterSecondary", 1.0, None, Some(0.5), true);
    let (mut full, peer_attacker, peer_target, peer_nearby) =
        world_with_weapon_bonus(0.0, "SharedScatterSecondary", 1.0, None, Some(1.0), true);
    assert_eq!(
        (attacker, target, nearby),
        (peer_attacker, peer_target, peer_nearby)
    );
    weak.host_object_mut(nearby).unwrap().display.selection_radius = 1.0;
    full.host_object_mut(peer_nearby).unwrap().display.selection_radius = 1.0;
    assert!(weak.unit_command_attack(attacker, target).unwrap());
    assert!(full.unit_command_attack(attacker, target).unwrap());
    for _ in 0..100 {
        weak.tick_logic_frame(1.0 / 30.0, None, Some(1));
        full.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if weak.host_object(nearby).unwrap().active_body_ledger.health.current < 10.0
            && full.host_object(peer_nearby).unwrap().active_body_ledger.health.current < 10.0
        {
            break;
        }
    }
    assert_eq!(weak.host_object(target).unwrap().active_body_ledger.health.current, 10.0);
    assert_eq!(full.host_object(peer_target).unwrap().active_body_ledger.health.current, 10.0);
    assert_eq!(weak.host_object(nearby).unwrap().active_body_ledger.health.current, 8.0);
    assert_eq!(full.host_object(peer_nearby).unwrap().active_body_ledger.health.current, 6.0);
}

#[test]
fn ground_attack_uses_the_firing_sessions_damage_bonus() {
    // Weapon.cpp::dealDamageInternal uses only the explicit victim when both
    // radii are zero. A position shot has no explicit victim, even at its center.
    // Give this ground shot a radius so it can actually damage the target.
    let (mut weak, attacker, target, _) =
        world_with_weapon_bonus(0.0, "SharedGroundDamage", 0.0, Some(1.0), Some(0.5), false);
    let (mut full, peer_attacker, peer_target, _) =
        world_with_weapon_bonus(0.0, "SharedGroundDamage", 0.0, Some(1.0), Some(1.0), false);
    assert_eq!((attacker, target), (peer_attacker, peer_target));
    for session in [&mut weak, &mut full] {
        CommandExecutor::new(session, 1)
            .execute_command(GameCommand {
                command_type: CommandType::AttackPosition {
                    location: Some(Vec3::new(40.0, 0.0, 20.0)),
                    max_shots: 1,
                },
                player_id: 1,
                command_id: 1,
                timestamp: UNIX_EPOCH,
                selected_units: vec![attacker],
                modifier_keys: ModifierKeys::default(),
            })
            .unwrap();
        let source = session.host_object(attacker).unwrap();
        assert_eq!(source.targeting.target, None);
        assert_eq!(source.targeting.target_location, Some(Vec3::new(40.0, 0.0, 20.0)));
    }
    for _ in 0..100 {
        weak.tick_logic_frame(1.0 / 30.0, None, Some(1));
        full.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if weak
            .host_object(target)
            .is_none_or(|object| object.active_body_ledger.health.current < 10.0)
            && full
                .host_object(target)
                .is_none_or(|object| !object.is_alive())
        {
            break;
        }
    }
    assert!(
        full.host_object(target)
            .is_none_or(|object| !object.is_alive())
    );
    assert_eq!(weak.host_object(target).unwrap().active_body_ledger.health.current, 5.0);
}

#[test]
fn zero_radius_ground_shot_consumes_its_shot_without_a_direct_victim() {
    let (mut game, attacker, target, _) =
        world_with_weapon_bonus(0.0, "ZeroRadiusGroundDamage", 0.0, None, Some(1.0), false);
    CommandExecutor::new(&mut game, 1)
        .execute_command(GameCommand {
            command_type: CommandType::AttackPosition {
                location: Some(Vec3::new(40.0, 0.0, 20.0)),
                max_shots: 1,
            },
            player_id: 1,
            command_id: 1,
            timestamp: UNIX_EPOCH,
            selected_units: vec![attacker],
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    for _ in 0..100 {
        game.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if game.host_object(attacker).unwrap().armament.firing.max_shots_to_fire == 0 {
            break;
        }
    }
    assert_eq!(game.host_object(attacker).unwrap().armament.firing.max_shots_to_fire, 0);
    assert_eq!(game.host_object(target).unwrap().active_body_ledger.health.current, 10.0);
}

#[test]
fn instant_laser_scatter_uses_the_receiving_weapon_definition() {
    // Weapon.cpp:1008–1032 drops the direct victim only for a laser miss.
    let laser_world = |scatter| {
        world_with_upgrade_damage(
            0.0,
            "SharedScatterWeapon",
            scatter,
            None,
            None,
            false,
            None,
            Some("ScatterCheckBeam"),
        )
    };
    let (mut scattered, attacker, target, _) = laser_world(10_000.0);
    let (mut accurate, peer_attacker, peer_target, _) = laser_world(0.0);
    assert_eq!((attacker, target), (peer_attacker, peer_target));
    assert!(scattered.unit_command_attack(attacker, target).unwrap());
    assert!(accurate.unit_command_attack(attacker, target).unwrap());
    for _ in 0..100 {
        scattered.tick_logic_frame(1.0 / 30.0, None, Some(1));
        accurate.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if accurate
            .host_object(target)
            .is_none_or(|victim| !victim.is_alive())
        {
            break;
        }
    }
    assert!(
        accurate
            .host_object(target)
            .is_none_or(|victim| !victim.is_alive())
    );
    assert_eq!(scattered.host_object(target).unwrap().active_body_ledger.health.current, 10.0);
}

#[test]
fn killed_target_continuation_uses_receiving_weapon_range() {
    let (mut chaining, attacker, first, next) = world(100.0, "SharedChainWeapon");
    let (mut no_chain, peer_attacker, peer_first, peer_next) = world(0.0, "SharedChainWeapon");
    assert_eq!(
        (attacker, first, next),
        (peer_attacker, peer_first, peer_next)
    );
    assert!(chaining.unit_command_attack(attacker, first).unwrap());
    assert!(no_chain.unit_command_attack(attacker, first).unwrap());
    for _ in 0..100 {
        chaining.tick_logic_frame(1.0 / 30.0, None, Some(1));
        no_chain.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if chaining
            .host_object(first)
            .is_none_or(|victim| !victim.is_alive())
        {
            break;
        }
    }
    assert_eq!(chaining.host_object(attacker).unwrap().targeting.target, Some(next));
    assert!(
        chaining
            .host_object(first)
            .is_none_or(|victim| !victim.is_alive()),
        "first victim must have died before continuation"
    );
    assert_ne!(no_chain.host_object(attacker).unwrap().targeting.target, Some(next));
}

#[test]
fn lethal_shot_continuation_excludes_exact_range_boundary() {
    for (range, candidate_x, expected) in [
        (10.0, 50.0, false),
        (10.0, 49.0, true),
        (0.0, 49.0, false),
    ] {
        let (mut game, attacker, first, next) = world(range, "BoundaryChainWeapon");
        assert!(game.set_registered_object_position(next, Vec3::new(candidate_x, 0.0, 20.0)));
        assert!(game.unit_command_attack(attacker, first).unwrap());
        for _ in 0..100 {
            game.tick_logic_frame(1.0 / 30.0, None, Some(1));
            if game.host_object(first).is_none_or(|victim| !victim.is_alive()) {
                break;
            }
        }
        assert!(
            game.host_object(first).is_none_or(|victim| !victim.is_alive()),
            "the first shot must be lethal"
        );
        assert_eq!(
            game.host_object(attacker).unwrap().targeting.target == Some(next),
            expected,
            "range {range}, candidate x {candidate_x}"
        );
    }
}

#[test]
fn continuation_compares_pending_moves_with_published_targets() {
    for (incoming_x, published_x, incoming_wins) in [
        (30.0, 50.0, false), // A tie keeps the published target.
        (35.0, 50.0, true),  // The pending move is closer.
        (25.0, 500.0, true), // The old cell still contains a target that left.
    ] {
        let (mut game, attacker, first, published) = world(30.0, "MovingChainWeapon");
        let incoming = game
            .create_object_for_player("ChainVictim", 2, Vec3::new(500.0, 0.0, 20.0))
            .unwrap();
        game.tick_logic_frame(1.0 / 30.0, None, Some(1));
        let cells = game.object_ids_near(Vec3::new(40.0, 0.0, 20.0), 30.0);
        assert!(cells.contains(&published));
        assert!(!cells.contains(&incoming));

        assert!(game.set_registered_object_position(incoming, Vec3::new(incoming_x, 0.0, 20.0)));
        assert!(game.set_registered_object_position(published, Vec3::new(published_x, 0.0, 20.0)));
        assert!(game.unit_command_attack(attacker, first).unwrap());
        game.tick_logic_frame(1.0 / 30.0, None, Some(1));
        assert!(
            game.host_object(first)
                .is_none_or(|victim| !victim.is_alive())
        );
        let expected = if incoming_wins { incoming } else { published };
        assert_eq!(
            game.host_object(attacker).unwrap().targeting.target,
            Some(expected)
        );
    }
}

#[test]
fn authored_zero_overrides_seeded_continue_range() {
    let (mut game, attacker, first, next) = world(0.0, "WorkerDisarm");
    let snapshot = generals_main::save_load::SnapshotBuilder::new()
        .create_world_snapshot(&game)
        .unwrap();
    let (mut restored, _, _, _) = world(0.0, "WorkerDisarm");
    generals_main::save_load::SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    for session in [&mut game, &mut restored] {
        assert!(session.unit_command_attack(attacker, first).unwrap());
        for _ in 0..100 {
            session.tick_logic_frame(1.0 / 30.0, None, Some(1));
            if session
                .host_object(first)
                .is_none_or(|victim| !victim.is_alive())
            {
                break;
            }
        }
        assert!(
            session
                .host_object(first)
                .is_none_or(|victim| !victim.is_alive())
        );
        assert_ne!(session.host_object(attacker).unwrap().targeting.target, Some(next));
    }
}

#[test]
fn attack_position_selects_nearest_target_or_limits_ground_shots() {
    fn order(game: &mut GameLogic, attacker: ObjectId, position: Vec3) {
        CommandExecutor::new(game, 1)
            .execute_command(GameCommand {
                command_type: CommandType::AttackPosition {
                    location: Some(position),
                    max_shots: 7,
                },
                player_id: 1,
                command_id: 1,
                timestamp: UNIX_EPOCH,
                selected_units: vec![attacker],
                modifier_keys: ModifierKeys::default(),
            })
            .unwrap();
    }
    let (mut owned, attacker, first, next) = world(100.0, "SharedChainWeapon");
    let (mut peer, peer_attacker, peer_first, peer_next) = world(0.0, "SharedChainWeapon");
    owned.tick_logic_frame(1.0 / 30.0, None, Some(1));
    peer.tick_logic_frame(1.0 / 30.0, None, Some(1));
    assert_eq!(
        (attacker, first, next),
        (peer_attacker, peer_first, peer_next)
    );
    assert!(
        owned
            .object_ids_near(Vec3::new(43.0, 0.0, 20.0), 100.0)
            .contains(&first),
        "target registered in receiving partition"
    );
    owned.host_object_mut(first).unwrap().status.stealthed = true;
    order(&mut owned, attacker, Vec3::new(43.0, 0.0, 20.0));
    assert_eq!(owned.host_object(attacker).unwrap().targeting.target, Some(first));
    assert!(!owned.host_object(attacker).unwrap().status.weapon.ignoring_stealth);
    assert_eq!(owned.host_object(attacker).unwrap().armament.firing.max_shots_to_fire, 7);
    assert!(!owned.host_object(attacker).unwrap().targeting.force_attack);
    assert_eq!(peer.host_object(attacker).unwrap().targeting.target, None);
    order(&mut peer, attacker, Vec3::new(43.0, 0.0, 20.0));
    assert_eq!(peer.host_object(attacker).unwrap().targeting.target, None);
    assert_eq!(peer.host_object(attacker).unwrap().armament.firing.max_shots_to_fire, 7);
    // The nearest candidate is exactly at the 100-unit boundary; C++ uses
    // a strict distance comparison and therefore falls through to one shot.
    order(&mut owned, attacker, Vec3::new(150.0, 0.0, 20.0));
    assert_eq!(owned.host_object(attacker).unwrap().targeting.target, None);
    assert_eq!(owned.host_object(attacker).unwrap().armament.firing.max_shots_to_fire, 1);
}

#[test]
fn continuation_preserves_attack_entry_position_through_save_load() {
    let (mut source, attacker, victim, next) = world(30.0, "OriginalPositionWeapon");
    assert!(source.unit_command_attack(attacker, victim).unwrap());
    let builder = generals_main::save_load::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let ai = serde_json::to_value(saved.objects[&attacker].modules.base_ai.as_ref().unwrap()).unwrap();
    assert_eq!(
        ai["continuation"]["attack_original_victim_pos"],
        serde_json::json!([40.0, 0.0, 20.0])
    );
    let (mut restored, peer_attacker, peer_victim, peer_next) =
        world(30.0, "OriginalPositionWeapon");
    assert_eq!(
        (attacker, victim, next),
        (peer_attacker, peer_victim, peer_next)
    );
    builder
        .restore_from_snapshot(&saved, &mut restored)
        .unwrap();
    // A detached continuation with a different entry position must search
    // around that position, even though the current victim is unchanged.
    let mut shifted_save: generals_main::save_load::snapshot::WorldSnapshot =
        generals_save::codec::decode_exact(&generals_save::codec::encode(&saved).unwrap()).unwrap();
    let mut shifted_ai = ai;
    shifted_ai["continuation"]["attack_original_victim_pos"] =
        serde_json::json!([120.0, 0.0, 20.0]);
    shifted_save
        .objects
        .get_mut(&attacker)
        .unwrap()
        .modules
        .base_ai = Some(serde_json::from_value(shifted_ai).unwrap());
    let (mut shifted, _, _, _) = world(30.0, "OriginalPositionWeapon");
    builder
        .restore_from_snapshot(&shifted_save, &mut shifted)
        .unwrap();
    for _ in 0..100 {
        source.tick_logic_frame(1.0 / 30.0, None, Some(1));
        restored.tick_logic_frame(1.0 / 30.0, None, Some(1));
        shifted.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if source.host_object(victim).is_none_or(|o| !o.is_alive())
            && restored.host_object(victim).is_none_or(|o| !o.is_alive())
            && shifted.host_object(victim).is_none_or(|o| !o.is_alive())
        {
            break;
        }
    }
    assert!(source.host_object(victim).is_none_or(|o| !o.is_alive()));
    assert!(restored.host_object(victim).is_none_or(|o| !o.is_alive()));
    assert_eq!(source.host_object(attacker).unwrap().targeting.target, Some(next));
    assert_eq!(restored.host_object(attacker).unwrap().targeting.target, Some(next));
    assert_ne!(shifted.host_object(attacker).unwrap().targeting.target, Some(next));
}

#[test]
fn continuation_selects_the_victims_player_not_a_same_faction_peer() {
    let (mut world, attacker, victim, next) = world(100.0, "ContinueOwnerWeapon");
    let mut other = Player::new(3, Team::GLA, "OtherGLA", false);
    other.alliance_team = 2;
    world.add_player(other);
    let decoy = world
        .create_object_for_player("ChainVictim", 3, Vec3::new(44.0, 0.0, 20.0))
        .unwrap();
    assert!(world.unit_command_attack(attacker, victim).unwrap());
    for _ in 0..100 {
        world.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if world
            .host_object(victim)
            .is_none_or(|object| !object.is_alive())
        {
            break;
        }
    }
    assert!(
        world
            .host_object(victim)
            .is_none_or(|object| !object.is_alive())
    );
    assert_eq!(world.host_object(attacker).unwrap().targeting.target, Some(next));
    assert!(world.host_object(decoy).unwrap().is_alive());
}

#[test]
fn mood_enemy_search_uses_each_objects_owned_off_map_status() {
    use generals_main::game_logic::find_enemy_flags;

    let (mut small, attacker, victim, candidate) = world(100.0, "MoodMapStatusWeapon");
    let (mut large, peer_attacker, peer_victim, peer_candidate) =
        world(100.0, "MoodMapStatusWeapon");
    assert_eq!(
        (attacker, victim, candidate),
        (peer_attacker, peer_victim, peer_candidate)
    );
    for (session, victim) in [(&mut small, victim), (&mut large, peer_victim)] {
        session
            .host_object_mut(victim)
            .unwrap()
            .status
            .effectively_dead = true;
    }
    small.override_world_size(100.0, 100.0);
    large.override_world_size(200.0, 200.0);
    let find = |session: &GameLogic| {
        session.find_closest_enemy(attacker, 200.0, find_enemy_flags::CAN_ATTACK)
    };
    // The strict C++ boundary excludes x=50 in the first world, but not its peer.
    assert_eq!(find(&small), None);
    assert_eq!(find(&large), Some(candidate));
    // At x=20 the source is now off-map too, so the two off-map objects match.
    small.override_world_size(40.0, 100.0);
    assert_eq!(find(&small), Some(candidate));
    assert_eq!(
        find(&large),
        Some(candidate),
        "peer status remains unchanged"
    );
}

#[test]
fn continuation_uses_each_worlds_off_map_status_after_boundary_change_and_restore() {
    let (mut small, attacker, victim, candidate) = world(100.0, "MapStatusWeapon");
    let (mut large, peer_attacker, peer_victim, peer_candidate) = world(100.0, "MapStatusWeapon");
    assert_eq!(
        (attacker, victim, candidate),
        (peer_attacker, peer_victim, peer_candidate)
    );
    // The candidate is exactly at x=50: outside the C++ strict extent for the
    // 100-wide world, but inside the independently owned 200-wide world.
    small.override_world_size(100.0, 100.0);
    large.override_world_size(200.0, 200.0);
    let builder = generals_main::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&small).unwrap();
    let (mut restored, _, _, _) = world(100.0, "MapStatusWeapon");
    restored.override_world_size(100.0, 100.0);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    // A native sub-threshold move across the boundary preserves the previous
    // object bit even though its position is outside the strict extent.
    let (mut transient, _, _, _) = world(100.0, "MapStatusWeapon");
    transient.override_world_size(100.0, 100.0);
    assert!(transient.set_registered_object_position(candidate, Vec3::new(49.9, 0.0, 20.0)));
    assert!(transient.set_registered_object_position(candidate, Vec3::new(49.997, 0.0, 20.0)));
    assert!(transient.set_registered_object_position(candidate, Vec3::new(50.003, 0.0, 20.0)));
    let transient_snapshot = builder.create_world_snapshot(&transient).unwrap();
    let (mut restored_transient, _, _, _) = world(100.0, "MapStatusWeapon");
    restored_transient.override_world_size(100.0, 100.0);
    builder
        .restore_from_snapshot(&transient_snapshot, &mut restored_transient)
        .unwrap();
    // Observe the candidate through the mood filter before exercising the
    // attack continuation. The nearer victim is excluded only for this query.
    for session in [
        &mut small,
        &mut large,
        &mut restored,
        &mut restored_transient,
    ] {
        session
            .host_object_mut(victim)
            .unwrap()
            .status
            .effectively_dead = true;
    }
    let find = |session: &GameLogic| {
        session.find_closest_enemy(
            attacker,
            200.0,
            generals_main::game_logic::find_enemy_flags::CAN_ATTACK,
        )
    };
    assert_eq!(find(&small), None);
    assert_eq!(find(&large), Some(candidate));
    assert_eq!(find(&restored), None);
    assert_eq!(find(&restored_transient), Some(candidate));
    for session in [
        &mut small,
        &mut large,
        &mut restored,
        &mut restored_transient,
    ] {
        session
            .host_object_mut(victim)
            .unwrap()
            .status
            .effectively_dead = false;
    }
    for session in [
        &mut small,
        &mut large,
        &mut restored,
        &mut restored_transient,
    ] {
        assert!(session.unit_command_attack(attacker, victim).unwrap());
    }
    for _ in 0..100 {
        for session in [
            &mut small,
            &mut large,
            &mut restored,
            &mut restored_transient,
        ] {
            session.tick_logic_frame(1.0 / 30.0, None, Some(1));
        }
        if [&small, &large, &restored, &restored_transient]
            .into_iter()
            .all(|session| session.host_object(victim).is_none_or(|o| !o.is_alive()))
        {
            break;
        }
    }
    for session in [&small, &large, &restored, &restored_transient] {
        assert!(session.host_object(victim).is_none_or(|o| !o.is_alive()));
    }
    assert_ne!(small.host_object(attacker).unwrap().targeting.target, Some(candidate));
    assert_eq!(large.host_object(attacker).unwrap().targeting.target, Some(candidate));
    assert_eq!(
        restored_transient.host_object(attacker).unwrap().targeting.target,
        Some(candidate)
    );
    assert_ne!(
        restored.host_object(attacker).unwrap().targeting.target,
        Some(candidate)
    );
}

// Map admission owns the neutral side and ReplayObserver. Keep those
// controllers and their shroud slots intact in both snapshot worlds.
fn add_boundary_players(game: &mut GameLogic) -> [u32; 2] {
    let [owner_id, enemy_id] = player_slots::free_player_ids(game);
    let mut owner = Player::new(owner_id, Team::USA, "Owner", true)
        .with_script_identity("BoundaryOwner");
    owner.alliance_team = 1;
    let mut enemy = Player::new(enemy_id, Team::GLA, "Enemy", false)
        .with_script_identity("BoundaryEnemy");
    enemy.alliance_team = 2;
    game.add_player(owner);
    game.add_player(enemy);
    assert!(game.select_local_player(Some(owner_id)));
    [owner_id, enemy_id]
}

fn switched_boundary_worlds() -> (GameLogic, GameLogic, ObjectId, ObjectId, ObjectId) {
    use game_engine::common::system::DataChunkOutput;

    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("boundary.map");
    let mut map = DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 4);
    // The active boundary is 100 x 100 while the full map is 990 x 990.
    for value in [101, 101, 1, 2, 10, 10, 99, 99, 10201] {
        map.write_int(value);
    }
    for _ in 0..10201 {
        map.write_byte(0);
    }
    map.close_data_chunk();
    std::fs::write(&path, map.into_ckmp_bytes()).unwrap();

    let (mut session, _, _, _) = world(200.0, "MapBoundaryWeapon");
    assert!(session.load_map(path.to_str().unwrap()));
    session
        .definitions.templates
        .get_mut("ChainVictim")
        .unwrap()
        .add_kind_of(KindOf::Attackable);
    let mut weapon = WeaponTemplate::new("MapBoundaryWeapon".into());
    weapon.primary_damage = 100.0;
    weapon.attack_range = 200.0;
    weapon.continue_attack_range = 200.0;
    weapon.projectile_name = "NONE".into();
    session
        .admit_receiving_weapon_snapshot(vec![("MapBoundaryWeapon".into(), weapon.clone())])
        .unwrap();
    let [owner_id, enemy_id] = add_boundary_players(&mut session);
    let attacker = session
        .create_object_for_player("ChainAttacker", owner_id, Vec3::new(20.0, 0.0, 20.0))
        .unwrap();
    session
        .host_object_mut(attacker)
        .unwrap()
        .orders.auto_acquire_idle_bits = 0;
    session.host_object_mut(attacker).unwrap().armament.bonuses.solo = 16;
    session
        .host_object_mut(attacker)
        .unwrap()
        .sensors.vision.shroud_clearing_range = 20.0;
    let victim = session
        .create_object_for_player("ChainVictim", enemy_id, Vec3::new(30.0, 0.0, 20.0))
        .unwrap();
    let candidate = session
        .create_object_for_player("ChainVictim", enemy_id, Vec3::new(150.0, 0.0, 20.0))
        .unwrap();
    session
        .host_object_mut(candidate)
        .unwrap()
        .sensors.vision.shroud_clearing_range = 20.0;
    session
        .create_object_for_player("BoundaryPathBlock", owner_id, Vec3::new(75.0, 0.0, 75.0))
        .unwrap();
    let path_before_switch = session.snapshot_pathfinding_passability();
    let (path_origin, _) = session.world_bounds();
    let obstacle_x = ((75.0 - path_origin.x) / 10.0) as i32;
    let obstacle_y = ((75.0 - path_origin.z) / 10.0) as i32;
    assert!(
        session.is_pathfinding_static_blocked(obstacle_x, obstacle_y),
        "fixture structure must occupy the receiving pathfinder before switching"
    );
    let builder = generals_main::save_load::SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&session).unwrap();
    let grid = snapshot
        .shroud
        .grid
        .as_ref()
        .expect("admitted partition grid");
    // PartitionManager.cpp:2586-2587 REAL_TO_INT_CEIL: integral k -> k+1.
    let expected_cells =
        u32::try_from(game_engine::base_type::real_to_int_ceil(100.0 / grid.cell_size)).unwrap();
    assert_eq!((grid.width, grid.height), (expected_cells, expected_cells));
    snapshot.world_runtime.terrain_active_boundary = 1;
    let (mut restored, _, _, _) = world(200.0, "MapBoundaryWeapon");
    assert!(restored.load_map(path.to_str().unwrap()));
    restored
        .definitions.templates
        .get_mut("ChainVictim")
        .unwrap()
        .add_kind_of(KindOf::Attackable);
    restored
        .admit_receiving_weapon_snapshot(vec![("MapBoundaryWeapon".into(), weapon)])
        .unwrap();
    assert_eq!(add_boundary_players(&mut restored), [owner_id, enemy_id]);
    let before_rejection = builder.create_world_snapshot(&restored).unwrap();
    assert!(
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .is_err()
    );
    let after_rejection = builder.create_world_snapshot(&restored).unwrap();
    assert_eq!(before_rejection.shroud, after_rejection.shroud);
    assert_eq!(
        before_rejection.world_runtime.terrain_active_boundary,
        after_rejection.world_runtime.terrain_active_boundary
    );
    assert_eq!(
        builder
            .create_world_snapshot(&session)
            .unwrap()
            .world_runtime
            .terrain_active_boundary,
        0
    );
    snapshot.world_runtime.terrain_active_boundary = 0;
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(
        builder
            .create_world_snapshot(&restored)
            .unwrap()
            .world_runtime
            .terrain_active_boundary,
        0
    );
    assert_eq!(
        builder
            .create_world_snapshot(&session)
            .unwrap()
            .world_runtime
            .terrain_active_boundary,
        0
    );
    assert!(restored.unit_command_attack(attacker, victim).unwrap());
    for _ in 0..100 {
        restored.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if restored
            .host_object(victim)
            .is_none_or(|object| !object.is_alive())
        {
            break;
        }
    }
    assert!(
        restored
            .host_object(victim)
            .is_none_or(|object| !object.is_alive())
    );
    assert_ne!(
        restored.host_object(attacker).unwrap().targeting.target,
        Some(candidate)
    );
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    // Positive control on the same admitted map and original boundary: the
    // candidate outside the boundary remains excluded, but this one is on-map.
    let on_map_candidate = restored
        .create_object_for_player("ChainVictim", enemy_id, Vec3::new(50.0, 0.0, 20.0))
        .unwrap();
    assert!(restored.unit_command_attack(attacker, victim).unwrap());
    for _ in 0..100 {
        restored.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if restored
            .host_object(victim)
            .is_none_or(|object| !object.is_alive())
        {
            break;
        }
    }
    assert!(
        restored
            .host_object(victim)
            .is_none_or(|object| !object.is_alive())
    );
    assert_eq!(
        restored.host_object(attacker).unwrap().targeting.target,
        Some(on_map_candidate)
    );
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    let peer_shroud_before_switch = builder.create_world_snapshot(&restored).unwrap().shroud;
    // Run the authored action through the receiving script driver, then save
    // its real boundary and partition continuation for the other session.
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };
    let mut action = ScriptAction::new(ScriptActionType::MapSwitchBorder);
    action
        .add_parameter(Parameter::with_int(ParameterType::Boundary, 1))
        .unwrap();
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "SwitchBoundary".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(condition));
    script.action = Some(Box::new(action));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    engine
        .set_script_list_for_player(0, Some(Box::new(scripts)))
        .unwrap();
    session
        .update_local_script_engine_with_owner(&engine)
        .unwrap();
    let switched = builder.create_world_snapshot(&session).unwrap();
    assert_eq!(
        session.snapshot_pathfinding_passability(),
        path_before_switch,
        "re-admission must preserve the existing pathfinder grid"
    );
    assert_eq!(switched.world_runtime.terrain_active_boundary, 1);
    for object in [candidate, attacker, victim] {
        assert!(
            !switched.objects[&object].lifecycle.is_off_map(),
            "object must be on the expanded map"
        );
    }
    let grid = switched.shroud.grid.as_ref().unwrap();
    let large_cells =
        u32::try_from(game_engine::base_type::real_to_int_ceil(990.0 / grid.cell_size)).unwrap();
    assert_eq!((grid.width, grid.height), (large_cells, large_cells));
    for (position, player) in [(20.0_f32, owner_id), (150.0_f32, enemy_id)] {
        let x = (position / grid.cell_size).floor() as usize;
        let y = (20.0 / grid.cell_size).floor() as usize;
        assert!(
            grid.cells[y * grid.width as usize + x].current_shroud[player as usize] < 0,
            "the object's look must be restored by the boundary callback"
        );
    }
    let peer_before_restore = builder.create_world_snapshot(&restored).unwrap();
    assert_eq!(peer_before_restore.world_runtime.terrain_active_boundary, 0);
    assert_eq!(peer_before_restore.shroud, peer_shroud_before_switch);
    builder
        .restore_from_snapshot(&switched, &mut restored)
        .unwrap();
    let loaded = builder.create_world_snapshot(&restored).unwrap();
    assert_eq!(loaded.world_runtime.terrain_active_boundary, 1);
    assert_eq!(loaded.shroud.grid.as_ref().unwrap().width, large_cells);
    (session, restored, attacker, victim, candidate)
}

#[test]
fn continuation_uses_authored_active_terrain_boundary() {
    let _ = switched_boundary_worlds();
}

#[test]
fn attack_continues_after_authored_boundary_switch() {
    let (mut session, _restored, attacker, victim, candidate) = switched_boundary_worlds();
    let can_attack = session.get_able_to_attack_specific_object(
        attacker,
        candidate,
        generals_main::game_logic::AbleToAttackType::NewTarget,
        true,
    );
    assert!(
        matches!(
            can_attack,
            generals_main::game_logic::CanAttackResult::Possible
                | generals_main::game_logic::CanAttackResult::PossibleAfterMoving
        ),
        "candidate attackability: {can_attack:?}"
    );
    assert!(session.unit_command_attack(attacker, victim).unwrap());
    let actor = session.host_object(attacker).unwrap();
    let selected = actor
        .armament.selected_slot()
        .expect("attacker has a selected weapon");
    assert_eq!(
        actor.weapon_name_for_slot(selected),
        Some("MapBoundaryWeapon")
    );
    for _ in 0..100 {
        session.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if session
            .host_object(victim)
            .is_none_or(|object| !object.is_alive())
        {
            break;
        }
    }
    assert!(
        session
            .host_object(victim)
            .is_none_or(|object| !object.is_alive())
    );
    assert_eq!(
        session.host_object(attacker).unwrap().targeting.target,
        Some(candidate)
    );
}

#[test]
fn oversized_boundary_rejection_leaves_the_receiving_session_unchanged() {
    use game_engine::common::system::DataChunkOutput;
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };

    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("oversized-boundary.map");
    let mut map = DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 4);
    for value in [101, 101, 1, 2, 10, 10, 2_000_000, 2_000_000, 10201] {
        map.write_int(value);
    }
    for _ in 0..10201 {
        map.write_byte(0);
    }
    map.close_data_chunk();
    std::fs::write(&path, map.into_ckmp_bytes()).unwrap();

    let (mut session, _, _, _) = world(200.0, "BoundaryAllocationWeapon");
    assert!(session.load_map(path.to_str().unwrap()));
    let [owner_id] = player_slots::free_player_ids(&session);
    session.add_player(
        Player::new(owner_id, Team::USA, "Owner", true).with_script_identity("BoundaryOwner"),
    );
    let retained = session
        .create_object_for_player("ChainVictim", owner_id, Vec3::new(30.0, 0.0, 20.0))
        .unwrap();
    let retained_position = session.host_object(retained).unwrap().get_position();
    session.ensure_replay_observer_player();
    let builder = generals_main::save_load::SnapshotBuilder::new();
    let before = builder.create_world_snapshot(&session).unwrap();
    let mut action = ScriptAction::new(ScriptActionType::MapSwitchBorder);
    action
        .add_parameter(Parameter::with_int(ParameterType::Boundary, 1))
        .unwrap();
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "OversizedBoundary".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(condition));
    script.action = Some(Box::new(action));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    engine
        .set_script_list_for_player(0, Some(Box::new(scripts)))
        .unwrap();
    assert!(
        session
            .update_local_script_engine_with_owner(&engine)
            .is_err()
    );
    let after = builder.create_world_snapshot(&session).unwrap();
    assert_eq!(
        after.world_runtime.terrain_active_boundary,
        before.world_runtime.terrain_active_boundary
    );
    assert_eq!(after.shroud, before.shroud);
    assert_eq!(after.objects.len(), before.objects.len());
    assert_eq!(
        session.host_object(retained).unwrap().get_position(),
        retained_position
    );
}

#[test]
fn boundary_observer_uses_authored_player_name_not_display_label() {
    use game_engine::common::system::DataChunkOutput;
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };

    fn switch(session: &mut GameLogic) {
        let mut action = ScriptAction::new(ScriptActionType::MapSwitchBorder);
        action
            .add_parameter(Parameter::with_int(ParameterType::Boundary, 1))
            .unwrap();
        let mut condition = OrCondition::new();
        condition
            .set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
        let mut script = Script::new();
        script.script_name = "ObserverBoundary".into();
        script.is_one_shot = true;
        script.condition = Some(Box::new(condition));
        script.action = Some(Box::new(action));
        let mut scripts = ScriptList::new();
        scripts.append_script(Box::new(script));
        let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
        engine
            .set_script_list_for_player(0, Some(Box::new(scripts)))
            .unwrap();
        session
            .update_local_script_engine_with_owner(&engine)
            .unwrap();
    }

    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("observer-boundary.map");
    let mut map = DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 4);
    for value in [101, 101, 1, 2, 10, 10, 99, 99, 10201] {
        map.write_int(value);
    }
    for _ in 0..10201 {
        map.write_byte(0);
    }
    map.close_data_chunk();
    std::fs::write(&path, map.into_ckmp_bytes()).unwrap();
    let make_session = || {
        let (mut session, _, _, _) = world(200.0, "ObserverIdentityWeapon");
        assert!(session.load_map(path.to_str().unwrap()));
        session
    };
    let mut actual = make_session();
    let observer_id = actual.ensure_replay_observer_player();
    assert!(actual.set_player_name(observer_id, "Observer display"));
    let mut display_collision = make_session();
    assert_eq!(display_collision.ensure_replay_observer_player(), observer_id);
    assert!(display_collision.set_player_name(observer_id, "Observer display"));
    let [decoy_id] = player_slots::free_player_ids(&display_collision);
    let mut decoy = Player::new(decoy_id, Team::USA, "ReplayObserver", false)
        .with_script_identity("replayobserver");
    decoy.is_observer = true;
    display_collision.add_player(decoy);
    let builder = generals_main::save_load::SnapshotBuilder::new();
    let peer_before = builder.create_world_snapshot(&display_collision).unwrap();
    switch(&mut actual);
    let switched = builder.create_world_snapshot(&actual).unwrap();
    let grid = switched.shroud.grid.as_ref().unwrap();
    assert!(
        grid.cells
            .iter()
            .all(|cell| cell.current_shroud[observer_id as usize] < 0),
        "authored ReplayObserver must retain full visibility"
    );
    assert_eq!(
        builder
            .create_world_snapshot(&display_collision)
            .unwrap()
            .shroud,
        peer_before.shroud
    );
    switch(&mut display_collision);
    let collision = builder.create_world_snapshot(&display_collision).unwrap();
    let cells = &collision.shroud.grid.as_ref().unwrap().cells;
    assert!(
        cells.iter().all(|cell| cell.current_shroud[observer_id as usize] < 0),
        "the real observer keeps full visibility alongside the decoy"
    );
    assert!(
        cells.iter().any(|cell| cell.current_shroud[decoy_id as usize] >= 0),
        "a display label alone must not select the observer"
    );
    let mut reloaded = make_session();
    assert_eq!(reloaded.ensure_replay_observer_player(), observer_id);
    assert!(reloaded.set_player_name(observer_id, "Observer display"));
    builder
        .restore_from_snapshot(&switched, &mut reloaded)
        .unwrap();
    assert_eq!(
        builder.create_world_snapshot(&reloaded).unwrap().shroud,
        switched.shroud
    );
}
