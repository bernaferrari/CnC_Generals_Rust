use super::*;
use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
use gamelogic::helpers::TheGameLogic;
use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};

fn authored_mode(mode: i32) -> ScriptAction {
    let mut action = ScriptAction::new(ScriptActionType::OptionsSetOcclusionMode);
    action
        .add_parameter(Parameter::with_int(ParameterType::Boolean, mode))
        .unwrap();
    action
}

fn dispatch(world: &mut GameLogic, action: &ScriptAction) -> generals_sim::GameLogicResult<()> {
    world
        .with_script_execution(|engine, world| {
            world.execute_checked_factory_actions_for_test(engine, action)
        })
        .expect("receiving world owns its script engine")
}

#[test]
fn behind_building_marker_script_and_save_use_the_receiving_world() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "behind_building_marker_script_and_save_use_the_receiving_world",
        || {
            let mut source = GameLogic::new();
            let mut restored = GameLogic::new();
            let peer = GameLogic::new();
            let builder = SnapshotBuilder::new();

            peer.with_own_services(|| {
                dispatch(&mut source, &authored_mode(0)).unwrap();
            });

            let saved = builder.create_world_snapshot(&source).unwrap();
            assert!(!saved.world_runtime.show_behind_building_markers);
            let encoded = generals_save::codec::encode(&saved).unwrap();
            let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
            peer.with_own_services(|| {
                builder
                    .restore_from_snapshot(&decoded, &mut restored)
                    .unwrap();
            });
            let saved_flag = |world: &GameLogic| {
                crate::save_load::snapshot::world_runtime_persist::capture_world_runtime(world)
                    .show_behind_building_markers
            };
            assert!(!saved_flag(&restored));
            assert!(saved_flag(&peer));
            let missing = ScriptAction::new(ScriptActionType::OptionsSetOcclusionMode);
            assert!(dispatch(&mut restored, &missing).is_err());
            assert!(!saved_flag(&restored));
            dispatch(&mut restored, &authored_mode(-2)).unwrap();
            assert!(saved_flag(&restored), "C++ enables every nonzero mode");
            assert!(!saved_flag(&source));
            source.reset();
            assert!(
                saved_flag(&source),
                "C++ reset restores the enabled default"
            );
        },
    );
}
