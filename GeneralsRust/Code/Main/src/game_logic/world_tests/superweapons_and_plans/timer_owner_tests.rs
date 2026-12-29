//! CPP LifetimeUpdate.cpp70–75 kills at its scheduled ordinary frame;
//! PoisonedBehavior.cpp84–163 applies a source-less UNRESISTABLE pulse and
//! retains the original next pulse while a new poison dose extends duration.
//! Parsed receiving Main timers; Poison still uses its fixed retail constants.
use super::*;
use crate::game_logic::combat::DamageType;
use crate::game_logic::game_logic::world_tick::heli_motion_tests::isolated_at;
use crate::game_logic::host_usa_pilot::HostDeathType;

fn run_isolated_owner(test: &str, run: impl FnOnce()) {
    isolated_at(module_path!(), test, run);
}

fn parsed_owner(world: &mut GameLogic, lifetime: bool) -> ObjectId {
    // C++ Object always joins an actual controlling Player's default Team.
    // A bare GameLogic is deliberately not a populated match roster.
    world.add_player(Player::new(0, Team::USA, "TimerOwner", true));
    let (name, text, class) = if lifetime {
        (
            "TimerOwnershipTimedDemo",
            r#"
Object TimerOwnershipTimedDemo
  KindOf = INFANTRY SELECTABLE CAN_ATTACK
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = LifetimeUpdate ModuleTag_Lifetime
    MinLifetime = 10000
    MaxLifetime = 10000
  End
End
"#,
            "LifetimeUpdate",
        )
    } else {
        (
            "TimerOwnershipPoisonVictim",
            r#"
Object TimerOwnershipPoisonVictim
  KindOf = INFANTRY SELECTABLE CAN_ATTACK
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = PoisonedBehavior ModuleTag_Poison
    PoisonDamageInterval = 100
    PoisonDuration = 3000
  End
End
"#,
            "PoisonedBehavior",
        )
    };
    let module = crate::assets::ReceivingObjectContent::from_sources([(
        "timer_owner.ini".to_owned(),
        text.to_owned(),
    )])
    .unwrap();
    let mut parser = crate::assets::IniParser::new();
    assert_eq!(
        parser.parse_ini_content(text, "timer_owner.ini").unwrap(),
        1
    );
    let definition = parser.get_definition(name).unwrap();
    let data = definition
        .behavior_modules
        .iter()
        .find(|module| module.class_name == class)
        .unwrap();
    if lifetime {
        assert_eq!(data.attribute("MinLifetime"), Some("10000"));
        assert_eq!(data.attribute("MaxLifetime"), Some("10000"));
    } else {
        assert_eq!(data.attribute("PoisonDamageInterval"), Some("100"));
        assert_eq!(data.attribute("PoisonDuration"), Some("3000"));
        assert_eq!(
            crate::game_logic::host_poisoned_behavior::poison_interval_frames(),
            3
        );
        assert_eq!(
            crate::game_logic::host_poisoned_behavior::poison_duration_frames(),
            90
        );
    }
    // Lifetime uses the authored module attributes. Poison uses fixed retail constants.
    world.admit_receiving_module_content(module).unwrap();
    assert!(world.definitions.templates[name].is_kind_of(KindOf::Infantry));
    let id = world.create_object_for_player(name, 0, Vec3::ZERO).unwrap();
    let owner = world.host_object(id).unwrap();
    assert_eq!(owner.owner_player_id, Some(0));
    assert!(
        owner.identity.team_instance_id.is_some(),
        "actual receiving default Team"
    );
    assert_eq!(owner.active_body_ledger.health.current, 100.0);
    assert_eq!(owner.active_body_ledger.health.maximum, 100.0);
    assert_eq!(owner.identity.template_name, name);
    assert!(!owner.status.on_die_started);
    assert!(world.objects_to_destroy.iter().all(|event| event.id != id));
    id
}

fn owned_update(world: &mut GameLogic) -> u32 {
    let before = world.getFrame();

    world.update();
    assert_eq!(world.getFrame(), before + 1);
    world.complete_presentation_observations();
    before
}

fn lifetime_case() {
    let mut world = GameLogic::new();

    let start = world.getFrame();
    let id = parsed_owner(&mut world, true);
    let owner = world.host_object(id).unwrap();
    assert!(owner.life.demise.lifetime_update.is_none(), "no competing legacy timer");
    let crate::game_logic::native_lifecycle::NativeLifecycleState::Lifetime {
        die_frame: due,
        active,
    } = owner.life.native_lifecycle.as_ref().unwrap().states[0]
    else {
        panic!("authored LifetimeUpdate")
    };
    assert!(active);
    let due = due.frame();
    assert_eq!(due, start + 300);
    while world.getFrame() < due {
        let owner = world.host_object(id).unwrap();
        assert_eq!(owner.active_body_ledger.health.current, 100.0);
        assert!(
            !owner.status.on_die_started,
            "CPP Lifetime hasn't executed its due frame yet"
        );
        let before = owned_update(&mut world);
        assert!(before < due);
        let owner = world
            .host_object(id)
            .expect("Lifetime survives before due execution");
        assert!(
            !owner.status.on_die_started,
            "diagnostic timer cannot kill a frame early"
        );
        assert!(world.objects_to_destroy.iter().all(|event| event.id != id));
    }
    // LifetimeUpdate::update executes kill() on frame300; C++ kill is lethal
    // damage, not destroyObject. This definition has no SlowDeath finalizer, so
    // the dead object remains registered after the one-shot timer fires.
    assert_eq!(owned_update(&mut world), due);
    assert_eq!(world.getFrame(), due + 1);
    let owner = world
        .host_object(id)
        .expect("Lifetime kill does not itself call destroyObject");
    assert_eq!(owner.active_body_ledger.health.current, 0.0);
    assert!(owner.status.on_die_started);
    assert!(owner.status.effectively_dead);
    assert!(!owner.is_alive());
    let crate::game_logic::native_lifecycle::NativeLifecycleState::Lifetime {
        die_frame,
        active: false,
    } = owner.life.native_lifecycle.as_ref().unwrap().states[0]
    else {
        panic!("the original Lifetime deadline is consumed exactly once")
    };
    assert_eq!(die_frame.frame(), due);
    assert!(world.objects_to_destroy.iter().all(|event| event.id != id));

    // A later ordinary update cannot replay the consumed kill deadline or
    // re-enter onDie. Preserve the actual actor/deadline observations.
    assert_eq!(owned_update(&mut world), due + 1);
    assert_eq!(world.getFrame(), due + 2);
    let owner = world.host_object(id).expect("no finalizer was authored");
    assert_eq!(owner.active_body_ledger.health.current, 0.0);
    assert!(owner.status.on_die_started && owner.status.effectively_dead);
    assert!(!owner.is_alive());
    assert!(matches!(
        owner.life.native_lifecycle.as_ref().unwrap().states[0],
        crate::game_logic::native_lifecycle::NativeLifecycleState::Lifetime {
            die_frame, active: false
        } if die_frame.frame() == due
    ));
}

#[test]
fn lifetime_kills_on_its_initial_deadline() {
    run_isolated_owner("lifetime_kills_on_its_initial_deadline", lifetime_case);
}

fn infect(world: &mut GameLogic, id: ObjectId, amount: f32) {
    let frame = world.getFrame();
    assert!(
        frame > 0,
        "this packet excludes the preexisting frame0 deferred-anchor policy"
    );
    let (owner, health_events) = world.host_object_and_health_events_mut(id).unwrap();
    assert!(!owner.take_damage_from_typed_death_at_frame(
        amount,
        None,
        DamageType::Toxin,
        HostDeathType::Poisoned,
        frame,
        health_events,
    ));
    let owner = world.host_object(id).unwrap();
    let poison = owner.condition.damage.poisoned_behavior.as_ref().unwrap();
    assert!(owner.is_poison_tinted());
    assert!(poison.is_active());
    assert!(!poison.needs_frame_sync);
    assert_eq!(poison.poison_damage_amount, amount);
    assert_eq!(poison.death_type, HostDeathType::Poisoned);
    assert_eq!(poison.poison_overall_stop_frame, frame + 90);
}

fn poison_case() {
    let mut world = GameLogic::new();

    world.update();
    assert_eq!(world.getFrame(), 1);
    let id = parsed_owner(&mut world, false);
    infect(&mut world, id, 10.0);
    let owner = world.host_object(id).unwrap();
    assert_eq!(owner.active_body_ledger.health.current, 90.0);
    assert_eq!(
        owner
            .condition.damage.poisoned_behavior
            .as_ref()
            .unwrap()
            .poison_damage_frame,
        4
    );
    // At public clock4, frame4 is still awaiting ordinary execution. The
    // deadline assertion is after its execution (clock5), not a synthetic tick.
    while world.getFrame() < 4 {
        owned_update(&mut world);
        if world.getFrame() < 4 {
            assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.current, 90.0);
        }
    }
    for executing_frame in 4..=7 {
        assert_eq!(world.getFrame(), executing_frame);
        assert_eq!(owned_update(&mut world), executing_frame);
        let owner = world.host_object(id).unwrap();
        let expected_ticks = if executing_frame < 7 { 1 } else { 2 };
        assert_eq!(
            owner.active_body_ledger.health.current,
            90.0 - 10.0 * expected_ticks as f32,
            "one poison pulse every three logic frames"
        );
        assert_eq!(owner.condition.damage.last_damage_source, None);
        assert_eq!(owner.active_body_ledger.last_damage_info_type, Some(DamageType::Unresistable));
        let poison = owner.condition.damage.poisoned_behavior.as_ref().unwrap();
        assert_eq!(poison.tick_count, expected_ticks);
        assert_eq!(poison.total_dot_damage, 10.0 * expected_ticks as f32);
        assert_eq!(
            poison.poison_damage_amount, 10.0,
            "UNRESISTABLE doesn't reinfect"
        );
        assert_eq!(poison.poison_overall_stop_frame, 91);
        assert_eq!(
            poison.poison_damage_frame,
            if executing_frame < 7 { 7 } else { 10 }
        );
        assert!(owner.is_poison_tinted());
        assert!(!owner.status.on_die_started);
    }
}

#[test]
fn poison_applies_each_periodic_pulse_once_and_retains_tint() {
    run_isolated_owner(
        "poison_applies_each_periodic_pulse_once_and_retains_tint",
        poison_case,
    );
}

#[test]
fn reinfection_replaces_amount_without_postponing_pulse() {
    run_isolated_owner(
        "reinfection_replaces_amount_without_postponing_pulse",
        || {
            let mut world = GameLogic::new();

            world.update();
            let id = parsed_owner(&mut world, false);
            infect(&mut world, id, 10.0);
            while world.getFrame() < 5 {
                owned_update(&mut world);
            }
            assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.current, 80.0);
            infect(&mut world, id, 5.0);
            assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.current, 75.0);
            assert_eq!(
                world
                    .host_object(id)
                    .unwrap()
                    .condition.damage.poisoned_behavior
                    .as_ref()
                    .unwrap()
                    .poison_damage_frame,
                7
            );
            while world.getFrame() <= 7 {
                let before = owned_update(&mut world);
                let owner = world.host_object(id).unwrap();
                assert_eq!(owner.active_body_ledger.health.current, if before < 7 { 75.0 } else { 70.0 });
                let poison = owner.condition.damage.poisoned_behavior.as_ref().unwrap();
                assert_eq!(poison.poison_overall_stop_frame, 95);
                assert_eq!(poison.poison_damage_amount, 5.0);
                assert_eq!(poison.poison_damage_frame, if before < 7 { 7 } else { 10 });
                assert_eq!(poison.tick_count, if before < 7 { 1 } else { 2 });
                assert!(owner.is_poison_tinted());
            }
        },
    );
}

#[test]
fn same_id_poison_uses_each_worlds_dose_and_clock() {
    run_isolated_owner("same_id_poison_uses_each_worlds_dose_and_clock", || {
        let mut first = GameLogic::new();
        first.update();
        let first_id = parsed_owner(&mut first, false);
        infect(&mut first, first_id, 10.0);
        let mut second = GameLogic::new();
        for _ in 0..5 {
            second.update();
        }
        let second_id = parsed_owner(&mut second, false);
        assert_eq!(first_id, second_id);
        infect(&mut second, second_id, 5.0);
        for _ in 0..4 {
            owned_update(&mut second);
            owned_update(&mut first);
        }
        let a = first.host_object(first_id).unwrap();
        let b = second.host_object(second_id).unwrap();
        assert_eq!((first.getFrame(), second.getFrame()), (5, 9));
        assert_eq!(a.active_body_ledger.health.current, 80.0);
        assert_eq!(b.active_body_ledger.health.current, 90.0);
        assert_eq!(a.active_body_ledger.last_damage_timestamp, Some(4));
        assert_eq!(b.active_body_ledger.last_damage_timestamp, Some(8));
        assert_eq!(a.active_body_ledger.last_damage_info_type, Some(DamageType::Unresistable));
        assert_eq!(b.active_body_ledger.last_damage_info_type, Some(DamageType::Unresistable));
        assert_eq!(a.condition.damage.poisoned_behavior.as_ref().unwrap().poison_damage_frame, 7);
        assert_eq!(
            b.condition.damage.poisoned_behavior.as_ref().unwrap().poison_damage_frame,
            11
        );
        assert_eq!(
            a.condition.damage.poisoned_behavior
                .as_ref()
                .unwrap()
                .poison_overall_stop_frame,
            91
        );
        assert_eq!(
            b.condition.damage.poisoned_behavior
                .as_ref()
                .unwrap()
                .poison_overall_stop_frame,
            95
        );
        assert_eq!(a.condition.damage.poisoned_behavior.as_ref().unwrap().tick_count, 1);
        assert_eq!(b.condition.damage.poisoned_behavior.as_ref().unwrap().tick_count, 1);
        assert!(a.is_poison_tinted() && b.is_poison_tinted());
    });
}

fn parsed_custom_poison_owner(
    world: &mut GameLogic,
    interval_ms: u32,
    duration_ms: u32,
) -> ObjectId {
    world.add_player(Player::new(0, Team::USA, "TimerOwner", true));
    let name = "TimerOwnershipCustomPoisonVictim";
    let text = format!(
        r#"
Object {name}
  KindOf = INFANTRY SELECTABLE CAN_ATTACK
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = PoisonedBehavior ModuleTag_Poison
    PoisonDamageInterval = {interval_ms}
    PoisonDuration = {duration_ms}
  End
End
"#
    );
    let module = crate::assets::ReceivingObjectContent::from_sources([(
        "timer_owner_custom_poison.ini".to_owned(),
        text.clone(),
    )])
    .unwrap();
    world.admit_receiving_module_content(module).unwrap();
    world.create_object_for_player(name, 0, Vec3::ZERO).unwrap()
}

#[test]
fn poison_behavior_uses_authored_interval_and_duration() {
    run_isolated_owner("poison_behavior_uses_authored_interval_and_duration", || {
        let mut world = GameLogic::new();
        world.update();
        let id = parsed_custom_poison_owner(&mut world, 200, 1000);
        let frame = world.getFrame();
        let (owner, health_events) = world.host_object_and_health_events_mut(id).unwrap();
        assert!(!owner.take_damage_from_typed_death_at_frame(
            10.0,
            None,
            DamageType::Toxin,
            HostDeathType::Poisoned,
            frame,
            health_events,
        ));
        let owner = world.host_object(id).unwrap();
        let poison = owner.condition.damage.poisoned_behavior.as_ref().unwrap();
        // C++ INI::parseDurationUnsignedInt rounds milliseconds up to logic
        // frames: 200ms=6f and 1000ms=30f, not the retail 100ms/3000ms copy.
        assert_eq!(poison.poison_damage_frame, frame + 6);
        assert_eq!(poison.poison_overall_stop_frame, frame + 30);
        assert_eq!(owner.active_body_ledger.health.current, 90.0);
        while world.getFrame() < frame + 6 {
            owned_update(&mut world);
        }
        assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.current, 90.0);
        assert_eq!(owned_update(&mut world), frame + 6);
        assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.current, 80.0);
    });
}

#[test]
fn poison_damage_does_not_infect_object_without_poisoned_behavior_module() {
    run_isolated_owner(
        "poison_damage_does_not_infect_object_without_poisoned_behavior_module",
        || {
            let mut world = GameLogic::new();
            world.add_player(Player::new(0, Team::USA, "TimerOwner", true));
            let name = "TimerOwnershipNoPoisonVictim";
            let text = r#"
Object TimerOwnershipNoPoisonVictim
  KindOf = INFANTRY SELECTABLE CAN_ATTACK
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
End
"#;
            let module = crate::assets::ReceivingObjectContent::from_sources([(
                "timer_owner_no_poison.ini".to_owned(),
                text.to_owned(),
            )])
            .unwrap();
            world.admit_receiving_module_content(module).unwrap();
            let id = world.create_object_for_player(name, 0, Vec3::ZERO).unwrap();
            world.update();
            let frame = world.getFrame();
            let (owner, health_events) = world.host_object_and_health_events_mut(id).unwrap();
            assert!(!owner.take_damage_from_typed_death_at_frame(
                10.0,
                None,
                DamageType::Toxin,
                HostDeathType::Poisoned,
                frame,
                health_events,
            ));
            assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.current, 90.0);
            assert!(world.host_object(id).unwrap().condition.damage.poisoned_behavior.is_none());
            assert!(!world.host_object(id).unwrap().is_poison_tinted());
            for _ in 0..12 {
                owned_update(&mut world);
            }
            let owner = world.host_object(id).unwrap();
            assert_eq!(owner.active_body_ledger.health.current, 90.0);
            assert!(owner.condition.damage.poisoned_behavior.is_none());
            assert!(!owner.is_poison_tinted());
        },
    );
}

#[test]
fn admitted_lifetime_consumes_one_wake_without_rebuilding_its_deadline() {
    run_isolated_owner(
        "admitted_lifetime_consumes_one_wake_without_rebuilding_its_deadline",
        || {
            let mut world = GameLogic::new();
            let id = parsed_owner(&mut world, true);
            use crate::game_logic::native_lifecycle::{NativeLifecycleState, NativeTimerAction};
            let owner = world.host_object_mut(id).unwrap();
            let runtime = owner.life.native_lifecycle.as_mut().unwrap();
            let NativeLifecycleState::Lifetime {
                die_frame: due,
                active: true,
            } = runtime.states[0]
            else {
                panic!("admitted authored timer");
            };
            // Bounded borrowed phase only. Public update cases above exercise
            // the continuation through the receiving Body and final destruction.
            assert_eq!(runtime.take_due_timer(0, due.frame() - 1), None);
            assert_eq!(
                runtime.take_due_timer(0, due.frame()),
                Some(NativeTimerAction::Kill)
            );
            assert!(
                matches!(runtime.states[0],NativeLifecycleState::Lifetime{die_frame,active:false} if die_frame==due)
            );
            assert_eq!(runtime.take_due_timer(0, due.frame()), None);
            assert_eq!(runtime.take_due_timer(0, due.frame() + 1), None);
            assert!(
                matches!(runtime.states[0],NativeLifecycleState::Lifetime{die_frame,active:false} if die_frame==due)
            );
            assert!(owner.life.demise.lifetime_update.is_none());
            // Returning the initial-kill request doesn't perform final destroy.
            assert!(!owner.status.on_die_started);
            assert_eq!(owner.active_body_ledger.health.current, 100.0);
            assert!(world.objects_to_destroy.iter().all(|event| event.id != id));
        },
    );
}
