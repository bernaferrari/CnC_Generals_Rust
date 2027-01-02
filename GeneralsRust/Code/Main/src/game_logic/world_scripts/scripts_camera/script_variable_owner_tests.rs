use super::{GameLogic, script_execution_driver::HostScriptExecutionDriver};
use game_engine::common::random_value::{SessionRandom, with_session_random};
use generals_sim::scripting::context::ScriptContext;
use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};

fn random_timer(name: &str, low: i32, high: i32) -> ScriptAction {
    let mut action = ScriptAction::new(ScriptActionType::SetRandomTimer);
    action
        .add_parameter(Parameter::with_string(ParameterType::Counter, name.into()))
        .unwrap();
    for bound in [low, high] {
        action
            .add_parameter(Parameter::with_int(ParameterType::Int, bound))
            .unwrap();
    }
    action
}

#[test]
fn authored_random_timers_draw_from_the_receiving_world_in_order() {
    let mut receiving = GameLogic::new();
    let peer = GameLogic::new();
    receiving.timing.logic_random.seed_random(37);
    peer.timing.logic_random.seed_random(93);
    let expected = SessionRandom::from_state(receiving.timing.logic_random.snapshot());
    let peer_before = peer.timing.logic_random.seed_words();
    let engine = receiving.take_script_interpreter().unwrap();

    let frames = random_timer("frames", 3, 90);
    let mut seconds = ScriptAction::new(ScriptActionType::SetRandomMsecTimer);
    seconds
        .add_parameter(Parameter::with_string(
            ParameterType::Counter,
            "seconds".into(),
        ))
        .unwrap();
    for bound in [0.1, 3.0] {
        seconds
            .add_parameter(Parameter::with_real(ParameterType::Real, bound))
            .unwrap();
    }
    let mut equal_bounds = ScriptAction::new(ScriptActionType::SetRandomMsecTimer);
    equal_bounds
        .add_parameter(Parameter::with_string(
            ParameterType::Counter,
            "fixed".into(),
        ))
        .unwrap();
    for _ in 0..2 {
        equal_bounds
            .add_parameter(Parameter::with_real(ParameterType::Real, f32::INFINITY))
            .unwrap();
    }

    with_session_random(&peer.timing.logic_random, || {
        let mut driver = HostScriptExecutionDriver::with_interpreter(&mut receiving, &engine);
        for action in [&frames, &seconds, &equal_bounds] {
            engine
                .friend_execute_action_with_driver_checked(
                    action,
                    None,
                    ScriptContext::at_frame(0),
                    &mut driver,
                )
                .unwrap();
        }
    });

    assert_eq!(
        peer.timing.logic_random.seed_words(),
        peer_before,
        "borrowed script advanced the peer stream"
    );
    assert_eq!(
        engine.frame().variables.counter("frames").unwrap().value,
        expected.next_int(3, 90)
    );
    // C++ ScriptEngine.cpp:6722-6727 routes the millisecond bounds through the
    // integer draw: 0.1/3.0 truncate to 0/3 and whole seconds come back.
    let random_seconds = expected.next_int(0, 3) as f32;
    assert_eq!(
        engine.frame().variables.counter("seconds").unwrap().value,
        game_engine::base_type::real_to_int_ceil((random_seconds * 1000.0) * 0.03)
    );
    assert_eq!(engine.frame().variables.counter("fixed").unwrap().value, i32::MIN);
    // The equal-bounds timer still consumes its draw: both infinities convert
    // to the x87 integer-indefinite value, leaving a non-zero wrapping span.
    assert_eq!(expected.next_int(i32::MIN, i32::MIN), i32::MIN);
    assert_eq!(receiving.timing.logic_random.seed_words(), expected.seed_words());
}

#[test]
fn reversed_timer_draw_continues_after_world_snapshot_restore() {
    use crate::save_load::SnapshotBuilder;

    let mut source = GameLogic::new();
    let peer = GameLogic::new();
    source.set_logic_random_seed(37);
    peer.timing.logic_random.seed_random(93);
    let expected = SessionRandom::from_state(source.timing.logic_random.snapshot());
    let peer_before = peer.timing.logic_random.seed_words();
    let run = |world: &mut GameLogic, action: &ScriptAction| {
        world
            .with_script_execution(|engine, receiving| {
                let mut driver = HostScriptExecutionDriver::with_interpreter(receiving, engine);
                with_session_random(&peer.timing.logic_random, || {
                    engine
                        .friend_execute_action_with_driver_checked(
                            action,
                            None,
                            ScriptContext::at_frame(0),
                            &mut driver,
                        )
                        .unwrap();
                });
            })
            .unwrap();
    };
    let timer = |world: &GameLogic, name: &str| {
        world
            .script_interpreter()
            .unwrap()
            .frame()
            .variables
            .counter(name)
            .unwrap()
            .value
    };

    let mut first = random_timer("reversed", 15, 6);
    first.next_action = Some(Box::new(random_timer("zero span", 7, 6)));
    run(&mut source, &first);
    let reversed = 15i32.wrapping_add((expected.next_u32() % 4_294_967_288) as i32);
    assert_eq!(timer(&source, "reversed"), reversed);
    assert_eq!(timer(&source, "zero span"), 6);
    assert_eq!(source.timing.logic_random.seed_words(), expected.seed_words());

    let builder = SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let encoded = generals_save::codec::encode(&saved).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&encoded).unwrap();
    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(timer(&restored, "reversed"), reversed);
    assert_eq!(timer(&restored, "zero span"), 6);
    assert_eq!(restored.timing.logic_random.seed_words(), expected.seed_words());

    let following = 20 + (expected.next_u32() % 11) as i32;
    let next = random_timer("following", 20, 30);
    for world in [&mut source, &mut restored] {
        run(world, &next);
        assert_eq!(timer(world, "following"), following);
        assert_eq!(world.timing.logic_random.seed_words(), expected.seed_words());
    }
    assert_eq!(peer.timing.logic_random.seed_words(), peer_before);
}

#[test]
fn kind_priority_matches_the_receiving_worlds_templates() {
    use crate::game_logic::{KindOf, ThingTemplate};

    let make_world = |kind| {
        let mut world = GameLogic::new();
        let mut template = ThingTemplate::new("SharedUnit");
        template.add_kind_of(kind);
        world.definitions.templates.insert("SharedUnit".into(), template);
        world
    };
    let mut owner = make_world(KindOf::Infantry);
    let mut peer = make_world(KindOf::Vehicle);
    let action_for = |set: &str, kind: &str| {
        let mut action = ScriptAction::new(ScriptActionType::SetAttackPriorityKindOf);
        for parameter in [
            Parameter::with_string(ParameterType::AttackPrioritySet, set.into()),
            Parameter::with_string(ParameterType::KindOfParam, kind.into()),
            Parameter::with_int(ParameterType::Int, 29),
        ] {
            action.add_parameter(parameter).unwrap();
        }
        action
    };
    let actions = [
        action_for("Priority", "INFANTRY"),
        action_for("Legacy unit", "UNIT"),
    ];
    for world in [&mut owner, &mut peer] {
        world
            .with_script_execution(|engine, receiving| {
                let mut driver = HostScriptExecutionDriver::with_interpreter(receiving, engine);
                for action in &actions {
                    engine
                        .friend_execute_action_with_driver_checked(
                            action,
                            None,
                            ScriptContext::at_frame(0),
                            &mut driver,
                        )
                        .unwrap();
                }
            })
            .unwrap();
    }
    let priority = |world: &GameLogic, set: &str| {
        let priorities = world.script_interpreter().unwrap().attack_priorities();
        let entry = priorities.get(set).unwrap();
        assert_eq!(entry.name, set);
        entry.get_priority("SharedUnit")
    };
    assert_eq!(priority(&owner, "Priority"), 29);
    assert_eq!(priority(&peer, "Priority"), 1);
    assert_eq!(priority(&owner, "Legacy unit"), 29);
    assert_eq!(priority(&peer, "Legacy unit"), 29);
}
