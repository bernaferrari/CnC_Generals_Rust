use generals_main::game_logic::ScriptInterpreter;
use generals_sim::scripting::program::executor::ScriptActionDispatcher;
use generals_sim::scripting::context::ScriptContext;
use generals_main::game_logic::{GameLogic, Player, Team};
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList, THIS_PLAYER,
};
use std::cell::RefCell;

fn action(kind: ScriptActionType, player: Option<&str>, value: Option<Parameter>) -> ScriptAction {
    let mut action = ScriptAction::new(kind);
    if let Some(player) = player {
        action
            .add_parameter(Parameter::with_string(ParameterType::Side, player.into()))
            .unwrap();
    }
    if let Some(value) = value {
        action.add_parameter(value).unwrap();
    }
    action
}

fn run(world: &mut GameLogic, side: usize, actions: Vec<ScriptAction>) {
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "RankOwner".into();
    script.condition = Some(Box::new(condition));
    script.is_one_shot = true;
    for action in actions {
        script.append_action(Box::new(action));
    }
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let engine = generals_main::game_logic::detached_script_interpreter();
    engine
        .install_script_list(side, Some(Box::new(list)), |lo, _| lo, |_| None)
        .unwrap();
    world
        .advance_script_frame_with(&engine)
        .unwrap();
}

fn world(name: &str) -> GameLogic {
    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, name, false).with_script_identity(name));
    world
}

fn integer(value: i32) -> Parameter {
    Parameter::with_int(ParameterType::Int, value)
}

#[test]
fn authored_rank_cap_leaves_the_standalone_roster_unchanged() {
    let mut recipient = world("Recipient");
    let roster = std::sync::Arc::clone(recipient.core_player_roster());
    let standalone_limit = roster.read().unwrap().rank_level_limit();
    run(
        &mut recipient,
        1,
        vec![action(
            ScriptActionType::PlayerSetRanklevellimit,
            None,
            Some(integer(2)),
        )],
    );
    assert_eq!(recipient.rank_level_limit(), 2);
    assert_eq!(roster.read().unwrap().rank_level_limit(), standalone_limit);
}

#[test]
fn standalone_rank_action_cannot_leak_into_a_later_world() {
    // Standalone Core dispatch used to leave a request in TLS. An unrelated
    // Main action then drained that request into whichever world ran next.
    let services = gamelogic::system::engine_stores::new_world_services();
    let engine = generals_main::game_logic::new_script_interpreter(services.common());
    let context = RefCell::new(ScriptContext::at_frame(0));
    ScriptActionDispatcher::new(&engine, &context)
        .execute_action(&action(
            ScriptActionType::PlayerSetRanklevellimit,
            None,
            Some(integer(3)),
        ))
        .unwrap();
    assert_eq!(services.players().read().unwrap().rank_level_limit(), 3);

    let mut recipient = world("Recipient");
    run(
        &mut recipient,
        0,
        vec![action(
            ScriptActionType::PlayerEnableUnitConstruction,
            Some(THIS_PLAYER),
            None,
        )],
    );
    assert_eq!(recipient.rank_level_limit(), 1000);
}
