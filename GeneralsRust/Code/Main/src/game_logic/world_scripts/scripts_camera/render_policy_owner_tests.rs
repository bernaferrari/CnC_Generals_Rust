use crate::game_logic::{GameLogic, Player, Team};
use crate::presentation_frame::PresentationWorldEnv;
use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
use game_engine::common::ini::ini_game_data::{LightingContentRules, TimeOfDay};
use game_engine::common::ini::ini_game_lod::DynamicGameLODLevel;
use gamelogic::system::engine_stores::with_world_services;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};

fn world(name: &str, infantry_scale: f32) -> GameLogic {
    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, name, true).with_script_identity(name));
    let mut light = LightingContentRules::default();
    light.time_of_day = TimeOfDay::Night;
    light.infantry_light_scale[TimeOfDay::Night as usize] = infantry_scale;
    world.admit_lighting_rules_base(light);
    let common = world.services.world_services.common();
    common
        .system
        .runtime_global_data
        .write()
        .writable
        .enable_dynamic_lod = true;
    let mut lod = common.ini.game_lod.write();
    for (settings, threshold) in lod.dynamic_game_lod_info.iter_mut().zip([10, 20, 30, 40]) {
        settings.min_fps = threshold;
    }
    drop(lod);
    world
}

fn action(kind: ScriptActionType, param: Parameter) -> ScriptAction {
    let mut action = ScriptAction::new(kind);
    action.add_parameter(param).unwrap();
    action
}

fn install(
    engine: &crate::game_logic::ScriptInterpreter,
    actions: impl IntoIterator<Item = ScriptAction>,
) {
    let mut follow = action(
        ScriptActionType::SetFlag,
        Parameter::with_string(ParameterType::Flag, "RenderPolicyReachedNext".into()),
    );
    follow
        .add_parameter(Parameter::with_int(ParameterType::Boolean, 1))
        .unwrap();
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.condition = Some(Box::new(condition));
    script.is_one_shot = true;
    for action in actions.into_iter().chain([follow]) {
        script.append_action(Box::new(action));
    }
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    engine
        .install_script_list(1, Some(Box::new(list)), |lo, _| lo, |_| None)
        .unwrap();
}

fn run(world: &mut GameLogic, actions: impl IntoIterator<Item = ScriptAction>) {
    world
        .with_script_execution(|engine, world| {
            engine.frame_mut().variables.set_flag("RenderPolicyReachedNext", false).unwrap();
            install(engine, actions);
            world.advance_script_frame_with(engine).unwrap();
            assert!(engine.frame().variables.flag("RenderPolicyReachedNext").unwrap().value);
        })
        .unwrap();
}

fn lod(world: &GameLogic) -> DynamicGameLODLevel {
    world
        .services.world_services
        .common()
        .ini
        .game_lod
        .read()
        .get_dynamic_lod_level()
}

fn scale(world: &GameLogic) -> f32 {
    PresentationWorldEnv::from_logic(world).infantry_scale()
}

fn cap(value: i32) -> ScriptAction {
    action(
        ScriptActionType::OptionsSetParticleCapMode,
        Parameter::with_int(ParameterType::Int, value),
    )
}

fn cinematic_policy() -> [ScriptAction; 2] {
    [
        action(
            ScriptActionType::SetInfantryLightingOverride,
            Parameter::with_real(ParameterType::Real, 2.25),
        ),
        cap(0),
    ]
}

#[test]
fn authored_render_policy_reaches_only_its_draw_owner_and_survives_save() {
    const SAVED_PLAYER: &str = "RenderSource";
    let mut source = world(SAVED_PLAYER, 1.5);
    let peer = world("RenderPeer", 1.25);
    let foreign = peer.services.world_services.clone();
    with_world_services(&foreign, || {
        assert_eq!(scale(&source), 1.5);
        assert_eq!(scale(&peer), 1.25);
        run(&mut source, cinematic_policy());
        peer.apply_draw_dynamic_lod(25.0);
        source.apply_draw_dynamic_lod(25.0);
        assert_eq!(lod(&source), DynamicGameLODLevel::VeryHigh);
        assert_eq!(lod(&peer), DynamicGameLODLevel::Medium);
        assert_eq!(scale(&source), 2.25);
        assert_eq!(scale(&peer), 1.25);

        let builder = SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&source).unwrap();
        assert!(!saved.world_runtime.show_dynamic_lod);
        let encoded = generals_save::codec::encode(&saved).unwrap();
        let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
        let mut restored = world(SAVED_PLAYER, 1.75);
        restored
            .with_script_execution(|engine, _| install(engine, cinematic_policy()))
            .unwrap();
        builder
            .restore_from_snapshot(&decoded, &mut restored)
            .unwrap();
        assert_eq!(scale(&restored), 2.25);
        restored.apply_draw_dynamic_lod(25.0);
        assert_eq!(lod(&restored), DynamicGameLODLevel::VeryHigh);

        run(
            &mut source,
            [
                ScriptAction::new(ScriptActionType::ResetInfantryLightingOverride),
                cap(-2),
            ],
        );
        assert_eq!(scale(&source), 1.5);
        source.apply_draw_dynamic_lod(25.0);
        assert_eq!(lod(&source), DynamicGameLODLevel::Medium);
        source
            .services.world_services
            .common()
            .system
            .runtime_global_data
            .write()
            .writable
            .enable_dynamic_lod = false;
        source.apply_draw_dynamic_lod(25.0);
        assert_eq!(lod(&source), DynamicGameLODLevel::VeryHigh);
        assert_eq!(lod(&peer), DynamicGameLODLevel::Medium);

        restored.reset();
        assert!(restored.show_dynamic_lod());
        assert_eq!(scale(&restored), 1.75);
        assert_eq!(scale(&peer), 1.25);
    });
}
