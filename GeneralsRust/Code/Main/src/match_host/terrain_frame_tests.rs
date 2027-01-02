//! W3DTerrainVisual.cpp:571–583 loads terrain at map admission. Repeated
//! command queries must retain immutable samples from their own match.
use super::{GameLogic, HeadlessSkirmish};
use crate::presentation_frame::{CommandFrame, PresentationRuntimeHeightmap};
use std::sync::Arc;

fn skirmish(height: u8) -> HeadlessSkirmish {
    let logic = GameLogic::new();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 4;
    map.height = 4;
    map.heightmap = vec![height; 16];
    logic
        .services
        .world_services
        .terrain()
        .write()
        .unwrap()
        .map_state_mut().admit_geometry(map).unwrap();
    HeadlessSkirmish { logic }
}

fn terrain(commands: &CommandFrame) -> &Arc<PresentationRuntimeHeightmap> {
    commands
        .frame()
        .world_env
        .runtime_heightmap
        .as_ref()
        .unwrap()
}

fn ground(commands: &CommandFrame) -> f32 {
    commands
        .frame()
        .world_env
        .sample_gameplay_terrain_height(15., 15.)
        .unwrap()
}

#[test]
fn command_frames_reuse_their_own_map_across_previews_and_ticks() {
    let mut a = skirmish(8);
    let mut b = skirmish(24);
    let first = a.build_command_frame(0, vec![]).unwrap();
    let peer = b.preview_commands(0, vec![]).unwrap();
    assert!(!Arc::ptr_eq(terrain(&first), terrain(&peer)));
    assert_eq!((ground(&first), ground(&peer)), (5., 15.));

    let preview = a.preview_commands(0, vec![]).unwrap();
    assert!(Arc::ptr_eq(terrain(&first), terrain(&preview)));
    a.advance();
    let advanced = a.build_command_frame(0, vec![]).unwrap();
    assert_eq!(advanced.frame().frame.0, first.frame().frame.0 + 1);
    assert!(Arc::ptr_eq(terrain(&first), terrain(&advanced)));
    drop(a);
    let published = b.build_command_frame(0, vec![]).unwrap();
    assert!(Arc::ptr_eq(terrain(&peer), terrain(&published)));
    assert_eq!((ground(&advanced), ground(&published)), (5., 15.));
}

#[test]
fn same_tick_height_restore_invalidates_only_when_samples_change() {
    let mut game = skirmish(8);
    let before = game.build_command_frame(0, vec![]).unwrap();
    let saved = generals_sim::terrain::TerrainHeightMapSnapshot {
        width: 4,
        height: 4,
        border: 0,
        samples: vec![16; 16],
    };
    let restore = |game: &HeadlessSkirmish| {
        game.logic()
            .services
            .world_services
            .terrain()
            .write()
            .unwrap()
            .height_map_mut()
            .restore_saved(&saved)
            .unwrap();
    };
    restore(&game);
    let changed = game.preview_commands(0, vec![]).unwrap();
    assert!(!Arc::ptr_eq(terrain(&before), terrain(&changed)));
    restore(&game);
    let after = game.build_command_frame(0, vec![]).unwrap();
    assert!(Arc::ptr_eq(terrain(&changed), terrain(&after)));
    assert_eq!(before.frame().frame, after.frame().frame);
    assert_eq!((ground(&before), ground(&after)), (5., 10.));
}
