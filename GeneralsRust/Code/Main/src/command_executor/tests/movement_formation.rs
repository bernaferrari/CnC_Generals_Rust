use super::dispatch_test_command;

#[test]
fn follow_waypoint_path_assigns_multi_point_path() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("WP_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("WP_V".to_string(), tpl);
    let id = logic.create_object("WP_V", Team::USA, Vec3::ZERO).unwrap();
    let wps = vec![
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(20.0, 0.0, 10.0),
        Vec3::new(30.0, 0.0, 0.0),
    ];
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_follow_waypoint_path(&[id], &wps, true, false).unwrap() == CommandResult::Success);
    }
    let o = logic.host_object(id).unwrap();
    assert!(
        !o.movement.path.is_empty() || o.movement.target_position.is_some(),
        "should have path or target"
    );
}

#[test]
fn attack_position_own_location_and_max_shots() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("AP_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.add_kind_of(KindOf::Attackable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("AP_V".to_string(), tpl);
    let id = logic
        .create_object("AP_V", Team::USA, Vec3::new(5.0, 0.0, 7.0))
        .unwrap();
    {
        let u = logic.host_object_mut(id).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            u,
            0,
            Weapon {
                damage: 10.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_attack_ground(&[id], None, 3).unwrap() == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert_eq!(u.ai_state(), AIState::AttackingGround);
    assert_eq!(u.armament.firing.max_shots_to_fire, 3);
    // AIStates.cpp:686 builds AI_ATTACK_POSITION as AIAttackState(follow=false,
    // attackingObject=false, forceAttacking=false): a ground target is not a
    // forced object attack.
    assert!(!u.targeting.force_attack);
}

#[test]
fn attack_position_continue_range_uses_owned_map_status_across_worlds_and_restore() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType};
    use crate::game_logic::{GameLogic, KindOf, ObjectId, Player, Team};
    use crate::save_load::SnapshotBuilder;
    use generals_sim::weapon::WeaponDefinition as WeaponTemplate;
    use glam::Vec3;

    fn session(width: f32) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        world.override_world_size(400.0, 400.0);
        world.add_player(Player::new(1, Team::USA, "Owner", true));
        world.add_player(Player::new(2, Team::GLA, "Enemy", false));
        world.get_player_mut(1).unwrap().set_map_relationship(
            2, game_engine::common::game_common::Relationship::Enemies,
        );
        world.admit_object_ini_sources([("ContinuePosition.ini".into(), r#"
Object ContinuePositionAttacker
 KindOf = INFANTRY SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = AIUpdateInterface AI
 End
 WeaponSet
  Conditions = NONE
  Weapon = PRIMARY ContinuePositionWeapon
 End
End
Object ContinuePositionEnemy
 KindOf = INFANTRY SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 100
  InitialHealth = 100
 End
End
"#.into())]).unwrap();
        world.definitions.templates.get_mut("ContinuePositionEnemy").unwrap().add_kind_of(KindOf::Attackable);
        let mut weapon = WeaponTemplate::new("ContinuePositionWeapon".into());
        weapon.primary_damage = 100.0;
        weapon.attack_range = 200.0;
        weapon.continue_attack_range = 100.0;
        weapon.projectile_name = "NONE".into();
        world.admit_receiving_weapon_snapshot(vec![("ContinuePositionWeapon".into(), weapon)]).unwrap();
        let source = world.create_object_for_player(
            "ContinuePositionAttacker", 1, Vec3::new(90.0, 0.0, 50.0),
        ).unwrap();
        let transient = world.create_object_for_player(
            "ContinuePositionEnemy", 2, Vec3::new(99.997, 0.0, 50.0),
        ).unwrap();
        let outside = world.create_object_for_player(
            "ContinuePositionEnemy", 2, Vec3::new(100.03, 0.0, 50.0),
        ).unwrap();
        world.override_world_size(width, width);
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        // C++ reactToTransformChange ignores individual changes <= 0.01.
        assert!(world.set_registered_object_position(transient, Vec3::new(100.003, 0.0, 50.0)));
        (world, source, transient, outside)
    }

    fn order(world: &mut GameLogic, source: ObjectId) {
        let result = CommandExecutor::new(world, 1).execute_command(dispatch_test_command(
            CommandType::AttackPosition {
                location: Some(Vec3::new(100.028, 0.0, 50.0)), max_shots: 3,
            }, 1, vec![source],
        )).unwrap();
        assert_eq!(result, CommandResult::Success);
    }

    let (mut first, source, transient, outside) = session(200.0);
    let (mut second, source2, transient2, outside2) = session(400.0);
    assert_eq!((source, transient, outside), (source2, transient2, outside2));
    assert!(!first.host_object(transient).unwrap().status.off_map);
    assert!(first.host_object(outside).unwrap().status.off_map);
    assert!(!second.host_object(outside).unwrap().status.off_map);
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&first).unwrap();
    let (mut restored, _, _, _) = session(200.0);
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
    assert!(!restored.host_object(transient).unwrap().status.off_map);
    assert!(restored.host_object(outside).unwrap().status.off_map);
    order(&mut first, source);
    order(&mut second, source);
    order(&mut restored, source);
    assert_eq!(first.host_object(source).unwrap().targeting.target, Some(transient));
    assert_eq!(second.host_object(source).unwrap().targeting.target, Some(outside));
    assert_eq!(restored.host_object(source).unwrap().targeting.target, Some(transient));
    assert_eq!(first.host_object(source).unwrap().armament.firing.max_shots_to_fire, 3);
    assert!(first.set_registered_object_position(transient, Vec3::new(100.02, 0.0, 50.0)));
    assert!(first.host_object(transient).unwrap().status.off_map);
    assert!(!second.host_object(transient).unwrap().status.off_map);
}

mod spawn_attack {
    use super::dispatch_test_command;
    use crate::command_executor::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType};
    use crate::game_logic::{GameLogic, ObjectId, Player, Team, Weapon};
    use crate::save_load::SnapshotBuilder;
    use game_engine::common::game_common::Relationship;
    use glam::Vec3;

    pub(super) fn session(
        invert_free_will: bool,
    ) -> (GameLogic, ObjectId, [ObjectId; 2], [ObjectId; 2]) {
        let mut world = GameLogic::new();
        let source = r#"
Object OrderLockedNest
  KindOf = STRUCTURE SELECTABLE
  Body = ActiveBody Body
    MaxHealth = 200
    InitialHealth = 200
  End
  Behavior = AIUpdateInterface Brain
  End
  Behavior = DefaultProductionExitUpdate Exit
  End
  Behavior = SpawnBehavior Spawn
    OneShot = Yes
    SpawnNumber = 1
    SpawnTemplateName = OrderSpawnChild
    SlavesHaveFreeWill = No
  End
End
Object OrderFreeNest
  KindOf = STRUCTURE SELECTABLE
  Body = ActiveBody Body
    MaxHealth = 200
    InitialHealth = 200
  End
  Behavior = AIUpdateInterface Brain
  End
  Behavior = DefaultProductionExitUpdate Exit
  End
  Behavior = SpawnBehavior Spawn
    OneShot = Yes
    SpawnNumber = 1
    SpawnTemplateName = OrderSpawnChild
    SlavesHaveFreeWill = Yes
  End
End
Object OrderSpawnChild
  KindOf = VEHICLE SELECTABLE
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface Brain
  End
End
Object OrderVictim
  KindOf = INFANTRY SELECTABLE
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface Brain
  End
End
"#;
        let source = if invert_free_will {
            source
                .replace("SlavesHaveFreeWill = No", "SlavesHaveFreeWill = InvertedLocked")
                .replace("SlavesHaveFreeWill = Yes", "SlavesHaveFreeWill = No")
                .replace("SlavesHaveFreeWill = InvertedLocked", "SlavesHaveFreeWill = Yes")
        } else {
            source.to_owned()
        };
        world
            .admit_object_ini_sources([("SpawnOrders.ini".into(), source)])
            .unwrap();
        world.add_player(Player::new(1, Team::USA, "Owner", true));
        world.add_player(Player::new(2, Team::GLA, "Enemy", false));
        world.get_player_mut(1).unwrap().set_map_relationship(2, Relationship::Enemies);
        let victim = world
            .create_object_for_player("OrderVictim", 2, Vec3::new(50.0, 0.0, 0.0))
            .unwrap();
        let locked = world
            .create_object_for_player("OrderLockedNest", 1, Vec3::ZERO)
            .unwrap();
        let free = world
            .create_object_for_player("OrderFreeNest", 1, Vec3::new(0.0, 0.0, 5.0))
            .unwrap();
        // SpawnBehavior::update creates the OneShot child on the first logic
        // frame through the nest's ExitInterface (SpawnBehavior.cpp:186-247).
        world.timing.frame = 1;
        world
            .update_spawn_behavior_with_effects(&mut Default::default())
            .unwrap();
        let child = |world: &GameLogic, parent| {
            world.host_object(parent).unwrap().life.spawn_behavior.child_births()[0].0
        };
        let children = [child(&world, locked), child(&world, free)];
        for id in [children[0], children[1], locked, free] {
            let actor = world.host_object_mut(id).unwrap();
            actor.set_status_disabled_held(false);
            crate::fixture_content::arm_slot_with_stats(
                actor,
                0,
                Weapon {
                    damage: 10.0,
                    range: 200.0,
                    can_target_ground: true,
                    ..Weapon::default()
                },
            );
        }
        (world, victim, [locked, free], children)
    }

    #[test]
    fn direct_attack_leaves_plans_on_riders_and_command_locked_units() {
        use crate::command_executor::TaskEffect;
        let (mut world, target_id, parents, _) = session(false);
        let attack = CommandType::AttackObject { target_id };
        let task = TaskEffect::of(&attack);
        assert_eq!(task.recipients(&world, &parents).as_ref(), parents);
        world.host_object_mut(parents[0]).unwrap().set_status_disabled_held(true);
        world.host_object_mut(parents[1]).unwrap().orders.forbid_player_commands = true;
        assert!(task.recipients(&world, &parents).is_empty());
        let command = dispatch_test_command(attack, 1, parents.to_vec());
        assert_eq!(
            CommandExecutor::new(&mut world, 1).execute_command(command).unwrap(),
            CommandResult::CannotAttackTarget
        );
    }

    #[test]
    fn queued_attack_rechecks_captured_and_allied_targets_before_forwarding() {
        let (mut live, victim, parents, children) = session(false);
        let attack = dispatch_test_command(
            CommandType::AttackObject { target_id: victim },
            1,
            parents.to_vec(),
        );
        live.queue_command(attack.clone());
        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&live).unwrap();
        let (mut restored, ..) = session(false);
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();

        // Both worlds accepted the same hostile order. Diplomacy changes in
        // one, while we capture the target in the other before dispatch.
        live.get_player_mut(1)
            .unwrap()
            .set_map_relationship(2, Relationship::Allies);
        assert!(restored.transfer_object_to_player(victim, 1).unwrap());
        assert_eq!(restored.host_object(victim).unwrap().owner_player_id, Some(1));
        for world in [&mut live, &mut restored] {
            assert_eq!(world.command_queue.len(), 1);
            assert_eq!(world.command_queue.front(), Some(&attack));
            world.process_commands();
            assert!(world.command_queue.is_empty());
            for id in parents.into_iter().chain(children) {
                let unit = world.host_object(id).unwrap();
                assert_eq!(unit.targeting.target, None);
                assert!(!unit.targeting.force_attack);
            }
            let mut issue = |command| {
                CommandExecutor::new(world, 1)
                    .execute_command(dispatch_test_command(command, 1, parents.to_vec()))
                    .unwrap()
            };
            assert_eq!(
                issue(CommandType::Attack { target_id: victim }),
                CommandResult::CannotAttackTarget,
            );
            assert_eq!(
                issue(CommandType::ForceAttackObject { target_id: victim }),
                CommandResult::Success,
            );
            let child = world.host_object(children[0]).unwrap();
            assert_eq!(child.targeting.target, Some(victim));
            assert!(child.targeting.force_attack);
            assert_eq!(world.host_object(children[1]).unwrap().targeting.target, None);
        }
    }
}

#[test]
fn player_attack_forwards_only_locked_spawn_roster_after_restore() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType, WeaponSlot, WeaponTarget};
    use crate::game_logic::{GameLogic, ObjectId, Weapon};
    use crate::save_load::SnapshotBuilder;
    use glam::Vec3;
    use spawn_attack::session;

    fn order(world: &mut GameLogic, command: CommandType, parents: [ObjectId; 2]) {
        let result = CommandExecutor::new(world, 1)
            .execute_command(dispatch_test_command(command, 1, parents.to_vec()))
            .unwrap();
        assert_eq!(result, CommandResult::Success);
    }

    let (mut owner, victim, parents, children) = session(false);
    // The same numeric ObjectIds in an independent world may carry the opposite
    // authored free-will values. Neither roster nor module data may leak across.
    let (mut peer, peer_victim, peer_parents, peer_children) = session(true);
    assert_eq!(
        (victim, parents, children),
        (peer_victim, peer_parents, peer_children)
    );
    let ground = Vec3::new(30.0, 0.0, 20.0);
    order(
        &mut owner,
        CommandType::AttackPosition {
            location: Some(ground),
            max_shots: 3,
        },
        parents,
    );
    assert_eq!(
        owner.host_object(children[0]).unwrap().targeting.target_location,
        Some(ground)
    );
    assert_eq!(owner.host_object(children[0]).unwrap().armament.firing.max_shots_to_fire, 3);
    assert_eq!(owner.host_object(children[1]).unwrap().targeting.target_location, None);
    assert_eq!(peer.host_object(children[0]).unwrap().targeting.target_location, None);

    // Same IDs, different receiving authored values: in the peer the first
    // nest is free-will and the second is locked, so the same position order
    // reaches only the second child there while the owner's first child keeps
    // its independent locked order.
    order(
        &mut peer,
        CommandType::AttackPosition {
            location: Some(ground),
            max_shots: 3,
        },
        peer_parents,
    );
    assert_eq!(peer.host_object(children[0]).unwrap().targeting.target_location, None);
    assert_eq!(
        peer.host_object(children[1]).unwrap().targeting.target_location,
        Some(ground)
    );
    assert_eq!(
        owner.host_object(children[0]).unwrap().targeting.target_location,
        Some(ground)
    );

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let (mut restored, _, _, _) = session(false);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    // SpawnBehavior dispatches the AI command even if a child currently has
    // no usable weapon; attack-state admission is not a passenger preflight.
    restored.host_object_mut(children[0]).unwrap().armament.weapon = None;
    restored.events.attack_events.clear();
    order(
        &mut restored,
        CommandType::AttackObject { target_id: victim },
        parents,
    );
    assert_eq!(
        restored.host_object(children[0]).unwrap().targeting.target,
        Some(victim)
    );
    assert!(restored.host_object(children[0]).unwrap().targeting.force_attack);
    assert_eq!(restored.host_object(children[1]).unwrap().targeting.target, None);
    restored.events.attack_events.complete_boundary();
    let events = restored.events.attack_events.take_completed();
    let index = |id| events.iter().position(|event| event.attacker == id).unwrap();
    assert!(index(children[0]) < index(parents[0]));
    assert!(index(parents[0]) < index(parents[1]));

    // DoWeapon specialty order (GameLogicDispatch.cpp:557-582): every
    // selected member lock is attempted, then one shared unforced group
    // attack reaches the locked spawn roster with the finite limit. The
    // free-will roster is not forwarded.
    {
        let free_nest = restored.host_object_mut(parents[1]).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            free_nest,
            1,
            Weapon {
                damage: 10.0,
                range: 200.0,
                can_target_ground: true,
                ..Weapon::default()
            },
        );
        // The ordinary AttackObject witness deliberately disarmed the locked
        // child above; SpawnBehavior still forwards DoWeapon, and the finite
        // limit now lands on the re-armed slot.
        restored.host_object_mut(children[0]).unwrap().armament.weapon = Some(Weapon {
            damage: 10.0,
            range: 200.0,
            can_target_ground: true,
            ..Weapon::default()
        });
    }
    order(
        &mut restored,
        CommandType::DoWeapon {
            weapon_slot: WeaponSlot::Secondary,
            max_shots_to_fire: 2,
            target: WeaponTarget::Object(victim),
        },
        parents,
    );
    {
        let locked_child = restored.host_object(children[0]).unwrap();
        assert_eq!(locked_child.targeting.target, Some(victim));
        assert!(locked_child.targeting.force_attack);
        assert_eq!(locked_child.armament.firing.max_shots_to_fire, 2);
        assert_eq!(restored.host_object(children[1]).unwrap().targeting.target, None);
    }
    order(
        &mut restored,
        CommandType::DoWeapon {
            weapon_slot: WeaponSlot::Secondary,
            max_shots_to_fire: 4,
            target: WeaponTarget::Location(ground),
        },
        parents,
    );
    {
        let locked_child = restored.host_object(children[0]).unwrap();
        assert_eq!(locked_child.targeting.target_location, Some(ground));
        assert_eq!(locked_child.armament.firing.max_shots_to_fire, 4);
        assert_eq!(
            restored.host_object(children[1]).unwrap().targeting.target_location,
            None
        );
    }

    // Player group Stop runs AIGroup::groupIdle (AIGroup.cpp:2026-2087):
    // the member's own aiIdle, then orderSlavesToGoIdle on the exact
    // SpawnBehavior roster regardless of SlavesHaveFreeWill. The free-will
    // gate lives on the attack path, not the stop path.
    {
        // Put the free-will child in the same active attack state the
        // parent's forwarding produces for the locked child (fixture state
        // setup mirrors the garrisoned-occupant stop tests).
        let frame = restored.timing.frame;
        let (child, attack_events) = restored
            .host_object_and_attack_events_mut(children[1])
            .unwrap();
        child.set_target(
            Some(victim),
            frame,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        child.set_ai_state(
            crate::game_logic::AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert_eq!(
        restored.host_object(children[1]).unwrap().targeting.target,
        Some(victim)
    );
    order(&mut restored, CommandType::Stop, parents);
    for id in children {
        let child = restored.host_object(id).unwrap();
        assert_eq!(child.targeting.target, None);
        assert_eq!(
            child.orders.last_command_source,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER
        );
        assert_eq!(child.ai_state(), crate::game_logic::AIState::Idle);
    }
    assert_eq!(peer.host_object(children[0]).unwrap().targeting.target, None);
    assert_eq!(peer.host_object(children[1]).unwrap().targeting.target, None);

    order(
        &mut owner,
        CommandType::ForceAttackObject { target_id: victim },
        parents,
    );
    assert_eq!(owner.host_object(children[0]).unwrap().targeting.target, Some(victim));
    assert!(owner.host_object(children[0]).unwrap().targeting.force_attack);
    assert_eq!(owner.host_object(children[1]).unwrap().targeting.target, None);
    assert_eq!(peer.host_object(children[0]).unwrap().targeting.target, None);
    assert_eq!(peer.host_object(children[1]).unwrap().targeting.target, None);

    restored.destroy_object(children[0]).unwrap();
    restored.process_destroy_list();
    restored.events.attack_events.clear();
    order(
        &mut restored,
        CommandType::ForceAttackObject { target_id: victim },
        parents,
    );
    restored.events.attack_events.complete_boundary();
    assert!(restored.events.attack_events.take_completed().iter().all(|event| event.attacker != children[0]));
    assert!(peer.host_object(children[0]).is_some());
}

mod formation_and_guard;
mod commands_and_powers;
mod group_movement;
