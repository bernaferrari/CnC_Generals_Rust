use generals_main::game_logic::ScriptInterpreter;
use generals_main::game_logic::{GameLogic, Player, Team};
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList, THIS_PLAYER,
};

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

