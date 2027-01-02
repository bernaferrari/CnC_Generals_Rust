//! CPP ScriptConditions1443–1540: consume this engine's first matching event.
use crate::game_logic::InterpreterFixture as _;
use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use crate::game_logic::ScriptInterpreter;

const PLAYER: &str = "OwnedEventPlayer";
const SOURCE: &str = "OwnedEventSource";
const EVENT: &str = "OwnedEventName";

fn world() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.battle.bounds.world_min = Vec3::ZERO;
    world.battle.bounds.world_max = Vec3::splat(1000.0);
    world.add_player(Player::new(1, Team::USA, PLAYER, true).with_script_identity(PLAYER));
    let mut template = ThingTemplate::new("OwnedEventInfantry");
    template.add_kind_of(KindOf::Infantry).set_health(100.0);
    world.definitions.templates.insert(template.name.clone(), template);
    let id = world
        .create_object_for_player("OwnedEventInfantry", 1, Vec3::ZERO)
        .unwrap();
    world.host_object_mut(id).unwrap().identity.name = SOURCE.into();
    world.initialize_receiving_named_cache_for_fixture();
    (world, id)
}

fn condition(kind: ConditionType, player: &str, event: &str, source: Option<&str>) -> Condition {
    let mut condition = Condition::new(kind);
    condition
        .add_parameter(Parameter::with_string(ParameterType::Side, player.into()))
        .unwrap();
    condition
        .add_parameter(Parameter::with_string(
            if matches!(
                kind,
                ConditionType::PlayerBuiltUpgrade | ConditionType::PlayerBuiltUpgradeFromNamed
            ) {
                ParameterType::Upgrade
            } else {
                ParameterType::SpecialPower
            },
            event.into(),
        ))
        .unwrap();
    if let Some(source) = source {
        condition
            .add_parameter(Parameter::with_string(ParameterType::Unit, source.into()))
            .unwrap();
    }
    condition
}

fn engine(condition: Condition) -> ScriptInterpreter {
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(condition)));
    let mut action = ScriptAction::new(ScriptActionType::IncrementCounter);
    action
        .add_parameter(Parameter::with_int(ParameterType::Int, 1))
        .unwrap();
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Counter,
            "EventObserved".into(),
        ))
        .unwrap();
    let mut script = Script::new();
    script.script_name = "ObserveOwnedPlayerEvent".into();
    script.is_one_shot = false;
    script.condition = Some(Box::new(branch));
    script.action = Some(Box::new(action));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let mut engine = crate::game_logic::detached_script_interpreter();
    engine.frame_mut().variables.set_counter("EventObserved", 0).unwrap();
    engine
        .install_script_list(0, Some(Box::new(list)), |lo, _| lo, |_| None)
        .unwrap();
    engine
}

fn tick(engine: &ScriptInterpreter, world: &mut GameLogic) -> i32 {
    engine
        .advance_frame_on(world.timing.frame, &mut HostScriptExecutionDriver::with_interpreter(world, engine))
        .unwrap();
    world.timing.frame += 1;
    engine.frame().variables.counter("EventObserved").unwrap().value
}

fn notify(
    engine: &ScriptInterpreter,
    kind: ConditionType,
    player: usize,
    event: &str,
    source: ObjectId,
) {
    match kind {
        ConditionType::PlayerTriggeredSpecialPower
        | ConditionType::PlayerTriggeredSpecialPowerFromNamed => {
            engine.events().record_player_event(generals_sim::scripting::events::PlayerEventKind::PowerTriggered, player, event, source.0)
        }
        ConditionType::PlayerMidwaySpecialPower
        | ConditionType::PlayerMidwaySpecialPowerFromNamed => {
            engine.events().record_player_event(generals_sim::scripting::events::PlayerEventKind::PowerMidway, player, event, source.0)
        }
        ConditionType::PlayerCompletedSpecialPower
        | ConditionType::PlayerCompletedSpecialPowerFromNamed => {
            engine.events().record_player_event(generals_sim::scripting::events::PlayerEventKind::PowerCompleted, player, event, source.0)
        }
        ConditionType::PlayerBuiltUpgrade | ConditionType::PlayerBuiltUpgradeFromNamed => {
            engine.events().record_player_event(generals_sim::scripting::events::PlayerEventKind::UpgradeCompleted, player, event, source.0)
        }
        _ => panic!("not a player event"),
    }
}

#[test]
fn player_event_action_walk_calibration() {
    let (mut world, _) = world();
    assert_eq!(
        tick(
            &engine(Condition::new(ConditionType::ConditionTrue)),
            &mut world
        ),
        1
    );
}

#[test]
fn all_player_event_kinds_are_immediate_and_one_shot() {
    for (kind, source) in [
        (ConditionType::PlayerTriggeredSpecialPower, None),
        (ConditionType::PlayerMidwaySpecialPower, None),
        (ConditionType::PlayerCompletedSpecialPower, None),
        (ConditionType::PlayerBuiltUpgrade, None),
        (
            ConditionType::PlayerTriggeredSpecialPowerFromNamed,
            Some(SOURCE),
        ),
        (
            ConditionType::PlayerMidwaySpecialPowerFromNamed,
            Some(SOURCE),
        ),
        (
            ConditionType::PlayerCompletedSpecialPowerFromNamed,
            Some(SOURCE),
        ),
        (ConditionType::PlayerBuiltUpgradeFromNamed, Some(SOURCE)),
    ] {
        let (mut world, id) = world();
        let engine = engine(condition(kind, PLAYER, EVENT, source));
        notify(&engine, kind, 1, EVENT, id);
        assert_eq!(
            tick(&engine, &mut world),
            1,
            "{kind:?} must consume own event"
        );
        assert_eq!(
            tick(&engine, &mut world),
            1,
            "{kind:?} must not remain true"
        );
    }
}

#[test]
fn player_events_select_driving_world_and_engine_with_identical_ids() {
    let (mut first, id) = world();
    let (mut second, second_id) = world();
    assert_eq!(id, second_id);
    second.roster.players.get_mut(&1).unwrap().map_side.map_player_name = "ForeignPlayer".into();
    second.host_object_mut(id).unwrap().identity.name = "ForeignSource".into();
    let kind = ConditionType::PlayerTriggeredSpecialPowerFromNamed;
    let first_engine = engine(condition(kind, PLAYER, EVENT, Some(SOURCE)));
    let second_engine = engine(condition(kind, PLAYER, EVENT, Some(SOURCE)));
    notify(&first_engine, kind, 1, EVENT, id);
    notify(&second_engine, kind, 1, EVENT, id);
    assert_eq!(tick(&second_engine, &mut second), 0);
    assert_eq!(
        tick(&first_engine, &mut first),
        1,
        "must use driving owner, not shared PlayerList"
    );
    assert!(second_engine.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::PowerTriggered, 1, EVENT, ((id.0) != 0).then_some(id.0), false));
    notify(&first_engine, kind, 1, EVENT, id);
    assert!(first_engine.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::PowerTriggered, 1, EVENT, ((id.0) != 0).then_some(id.0), false));
    second.reset();
    assert_eq!(tick(&first_engine, &mut first), 2);
    assert_eq!(tick(&first_engine, &mut first), 2);
}

#[test]
fn missing_player_does_not_consume_event() {
    let (mut world, id) = world();
    let kind = ConditionType::PlayerBuiltUpgrade;
    let original = engine(condition(kind, "AbsentPlayer", EVENT, None));
    notify(&original, kind, 1, EVENT, id);
    assert_eq!(tick(&original, &mut world), 0);
    assert!(original.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::UpgradeCompleted, 1, EVENT, ((id.0) != 0).then_some(id.0), false));
    world.roster.players.get_mut(&1).unwrap().map_side.map_player_name = "AbsentPlayer".into();
    // C++ caches the failed lookup in this condition's SIDE parameter.
    assert_eq!(tick(&original, &mut world), 0);
    assert!(original.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::UpgradeCompleted, 1, EVENT, ((id.0) != 0).then_some(id.0), false));
    let fresh = engine(condition(kind, "AbsentPlayer", EVENT, None));
    fresh.restore_archive_continuation(&original.capture_continuation(Vec::new()));
    assert_eq!(tick(&fresh, &mut world), 1);
    assert_eq!(tick(&fresh, &mut world), 1);
}

#[test]
fn missing_or_wrong_source_does_not_consume_event() {
    let (mut world, id) = world();
    let kind = ConditionType::PlayerCompletedSpecialPowerFromNamed;
    let engine = engine(condition(kind, PLAYER, EVENT, Some("AbsentSource")));
    notify(&engine, kind, 1, EVENT, id);
    assert_eq!(tick(&engine, &mut world), 0);
    assert!(engine.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::PowerCompleted, 1, EVENT, ((id.0) != 0).then_some(id.0), false));
    world.host_object_mut(id).unwrap().identity.name = "AbsentSource".into();
    assert!(world.add_receiving_named_script_object(id));
    assert_eq!(tick(&engine, &mut world), 1);
    assert_eq!(tick(&engine, &mut world), 1);
}

#[test]
fn duplicate_events_remove_only_first_matching_source() {
    let (mut world, id) = world();
    let kind = ConditionType::PlayerMidwaySpecialPowerFromNamed;
    let engine = engine(condition(kind, PLAYER, EVENT, Some(SOURCE)));
    let other = ObjectId(id.0 + 100);
    notify(&engine, kind, 1, EVENT, other);
    notify(&engine, kind, 1, EVENT, id);
    notify(&engine, kind, 1, EVENT, id);
    assert_eq!(tick(&engine, &mut world), 1);
    assert_eq!(tick(&engine, &mut world), 2);
    assert_eq!(tick(&engine, &mut world), 2);
    assert!(engine.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::PowerMidway, 1, EVENT, ((other.0) != 0).then_some(other.0), false));
    assert!(!engine.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::PowerMidway, 1, EVENT, ((id.0) != 0).then_some(id.0), false));
}

#[test]
fn unnamed_event_accepts_any_source_without_requiring_live_object() {
    let (mut world, _) = world();
    let kind = ConditionType::PlayerBuiltUpgrade;
    let engine = engine(condition(kind, PLAYER, EVENT, None));
    notify(&engine, kind, 1, EVENT, ObjectId(99999));
    assert_eq!(tick(&engine, &mut world), 1);
    assert_eq!(tick(&engine, &mut world), 1);
}

#[test]
fn exact_authored_names_and_literal_event_names_are_preserved() {
    let (mut world, id) = world();
    world.roster.players.get_mut(&1).unwrap().map_side.map_player_name = "AuthoredEventPlayer".into();
    let kind = ConditionType::PlayerTriggeredSpecialPowerFromNamed;
    let display_engine = engine(condition(kind, PLAYER, EVENT, Some(SOURCE)));
    notify(&display_engine, kind, 1, EVENT, id);
    assert_eq!(tick(&display_engine, &mut world), 0);
    assert!(display_engine.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::PowerTriggered, 1, EVENT, ((id.0) != 0).then_some(id.0), false));
    let own_engine = engine(condition(
        kind,
        "AuthoredEventPlayer",
        generals_sim::scripting::program::LOCAL_PLAYER,
        Some(SOURCE),
    ));
    notify(
        &own_engine,
        kind,
        1,
        generals_sim::scripting::program::LOCAL_PLAYER,
        id,
    );
    assert_eq!(tick(&own_engine, &mut world), 1);
    let wrong_case = engine(condition(kind, "authoredeventplayer", EVENT, Some(SOURCE)));
    notify(&wrong_case, kind, 1, EVENT, id);
    assert_eq!(tick(&wrong_case, &mut world), 0);
}

#[test]
fn local_player_alias_resolves_within_driving_world() {
    let (mut world, id) = world();
    let kind = ConditionType::PlayerBuiltUpgrade;
    let engine = engine(condition(
        kind,
        generals_sim::scripting::program::LOCAL_PLAYER,
        EVENT,
        None,
    ));
    notify(&engine, kind, 1, EVENT, id);
    assert_eq!(tick(&engine, &mut world), 1);
}

#[test]
fn pending_player_event_tail_restores_future_consumption() {
    let (mut world, id) = world();
    let kind = ConditionType::PlayerCompletedSpecialPowerFromNamed;
    let original = engine(condition(kind, PLAYER, EVENT, Some(SOURCE)));
    notify(&original, kind, 1, EVENT, id);
    notify(&original, kind, 1, EVENT, id);
    let tail = original.capture_continuation(Vec::new());
    assert_eq!(tick(&original, &mut world), 1);
    let restored = engine(condition(kind, PLAYER, EVENT, Some(SOURCE)));
    restored.restore_archive_continuation(&tail);
    assert_eq!(tick(&restored, &mut world), 1);
    assert_eq!(tick(&restored, &mut world), 2);
    assert_eq!(tick(&restored, &mut world), 2);
    assert!(original.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::PowerCompleted, 1, EVENT, ((id.0) != 0).then_some(id.0), false));
}

#[test]
fn cached_condition_player_mask_selects_the_named_event_slot() {
    let (mut world, id) = world();
    world.add_player(Player::new(3, Team::USA, "Other", true).with_script_identity("Other"));
    let kind = ConditionType::PlayerCompletedSpecialPowerFromNamed;
    let mut predicate = condition(kind, "Other", EVENT, Some(SOURCE));
    predicate.parameters[0]
        .as_mut()
        .unwrap()
        .cache_condition_player_mask(Some(1 << 1));
    let engine = engine(predicate);
    notify(&engine, kind, 1, EVENT, id);
    notify(&engine, kind, 3, EVENT, id);
    assert_eq!(tick(&engine, &mut world), 1);
    assert_eq!(tick(&engine, &mut world), 1);
    assert!(engine.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::PowerCompleted, 3, EVENT, ((id.0) != 0).then_some(id.0), false));
    assert!(!engine.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::PowerCompleted, 1, EVENT, ((id.0) != 0).then_some(id.0), false));
}

#[test]
fn this_object_identity_and_prepared_binding_admission_are_explicit() {
    use generals_sim::scripting::driver::ScriptExecutionDriver;
    use generals_sim::scripting::world::ScriptOwnerQuery;
    let (mut world, id) = world();
    {
        let mut driver = HostScriptExecutionDriver::new(&mut world);
        let this_object = generals_sim::scripting::program::THIS_OBJECT;
        assert_eq!(
            driver.script_event_player_slot(PLAYER, 0, None),
            ScriptOwnerQuery::Present(1)
        );
        assert_eq!(
            driver.named_object_id(this_object, Some(id.0)),
            ScriptOwnerQuery::Present(id.0)
        );
        assert_eq!(
            driver.named_object_id(this_object, Some(99999)),
            ScriptOwnerQuery::Missing
        );
        assert_eq!(
            driver.named_object_id("", None),
            ScriptOwnerQuery::Missing
        );
    }
    world.rules.match_rules.game_mode = GameMode::Skirmish;
    assert_eq!(
        HostScriptExecutionDriver::new(&mut world).script_event_player_slot(PLAYER, 0, None),
        ScriptOwnerQuery::Present(1)
    );
}

#[test]
fn actual_research_completion_notifies_only_its_owned_interpreter_and_named_producer() {
    let (mut owner, id) = world();
    let (mut peer, peer_id) = world();
    assert_eq!(id, peer_id);
    owner.install_script_interpreter(engine(condition(
        ConditionType::PlayerBuiltUpgradeFromNamed,
        PLAYER,
        EVENT,
        Some(SOURCE),
    )));
    peer.install_script_interpreter(engine(condition(
        ConditionType::PlayerBuiltUpgradeFromNamed,
        PLAYER,
        EVENT,
        Some(SOURCE),
    )));
    owner.host_apply_upgrade_production_completions(vec![(Team::USA, EVENT.into(), id)]);
    assert!(owner.get_player(1).unwrap().has_unlocked_upgrade(EVENT));
    assert!(!peer.get_player(1).unwrap().has_unlocked_upgrade(EVENT));
    assert_eq!(
        peer.with_script_execution(|engine, world| tick(engine, world)),
        Some(0)
    );
    assert_eq!(
        owner.with_script_execution(|engine, world| tick(engine, world)),
        Some(1)
    );
    assert_eq!(
        owner.with_script_execution(|engine, world| tick(engine, world)),
        Some(1)
    );
}

#[test]
fn research_completion_uses_supplied_interpreter_during_bounded_owner_operation() {
    let (mut owner, id) = world();
    owner.install_script_interpreter(engine(condition(
        ConditionType::PlayerBuiltUpgradeFromNamed,
        PLAYER,
        EVENT,
        Some(SOURCE),
    )));
    owner
        .with_script_execution(|engine, world| {
            assert!(world.scenario.scripting.session_scripts.is_none());
            world.host_apply_upgrade_production_completions_with_interpreter(
                engine,
                vec![(Team::USA, EVENT.into(), id)],
            );
            assert!(world.get_player(1).unwrap().has_unlocked_upgrade(EVENT));
            assert!(engine.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::UpgradeCompleted, 1, EVENT, ((id.0) != 0).then_some(id.0), false));
            assert_eq!(tick(engine, world), 1);
            assert!(!engine.events().has_player_event(generals_sim::scripting::events::PlayerEventKind::UpgradeCompleted, 1, EVENT, ((id.0) != 0).then_some(id.0), false));
        })
        .unwrap();
}
