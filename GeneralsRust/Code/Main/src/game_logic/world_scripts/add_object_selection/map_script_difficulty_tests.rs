use super::*;

#[test]
fn map_script_admission_preserves_actual_difficulty_before_foundation() {
    use generals_game_domain::AIDifficulty;
    let mut owner = GameLogic::new();
    owner.prepare_native_command_difficulty(0);
    owner.script_interpreter().unwrap().frame_mut().difficulty = AIDifficulty::Hard;
    let mut peer = GameLogic::new();
    peer.prepare_native_command_difficulty(0);
    // Admission retains the actual receiving interpreter. Its difficulty
    // deliberately differs from the session's earlier Easy selection.
    let difficulty = owner
        .script_interpreter()
        .map(|engine| engine.frame().difficulty);
    let map = super::super::super::script_loader::ChunkyMap {
        source: std::path::PathBuf::from("no-authored-script-lists.map"),
        toc: std::collections::HashMap::from([(1, "UnrelatedMapData".into())]),
        body_offset: 0,
        bytes: [
            1u32.to_le_bytes().as_slice(),
            1u16.to_le_bytes().as_slice(),
            0i32.to_le_bytes().as_slice(),
        ]
        .concat(),
    };
    assert!(owner.admit_map_script_definitions_with_difficulty(
        "no-authored-script-lists.map",
        Some(&map),
        difficulty,
    ));
    assert_eq!(
        owner.script_interpreter().unwrap().frame().difficulty,
        AIDifficulty::Hard
    );
    assert!(owner.finish_map_script_foundation());
    assert_eq!(
        owner.script_interpreter().unwrap().frame().difficulty,
        AIDifficulty::Hard
    );
    assert_eq!(
        peer.script_interpreter().unwrap().frame().difficulty,
        AIDifficulty::Easy
    );
    // Direct callers keep their own actual interpreter value too.
    owner.scenario.scripts_loaded = false;
    owner.initialize_scripts_with_map_data("no-authored-script-lists.map", Some(&map));
    assert_eq!(
        owner.script_interpreter().unwrap().frame().difficulty,
        AIDifficulty::Hard
    );
}
