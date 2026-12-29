use super::*;
use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
use crate::presentation_frame::camera::clip::CameraClipRules;
fn map_file(dir: &std::path::Path, draw: bool) -> String {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("Clip.map");
    let mut data = game_engine::common::system::DataChunkOutput::new();
    data.open_data_chunk("GlobalLighting", 1);
    data.write_int(2);
    for _ in 0..4 {
        for _ in 0..2 {
            for n in [0.1, 0.2, 0.3, 0.8, 0.8, 0.8, 0., 0., -1.] {
                data.write_real(n);
            }
        }
    }
    data.close_data_chunk();
    std::fs::write(&path, data.into_ckmp_bytes()).unwrap();
    std::fs::write(
        dir.join("Map.ini"),
        format!(
            "GameData\n DrawEntireTerrain = {}\n ShakeNormalIntensity = 11\n End\n",
            if draw { "No" } else { "Yes" }
        ),
    )
    .unwrap();
    // Solo.ini follows Map.ini in the actual receiving definition loader.
    std::fs::write(
        dir.join("Solo.ini"),
        format!(
            "GameData\n DrawEntireTerrain = {}\n ShakeNormalIntensity = {}\n End\n",
            if draw { "Yes" } else { "No" },
            if draw { 7 } else { 3 }
        ),
    )
    .unwrap();
    path.to_str().unwrap().into()
}
fn setup(world: &mut GameLogic) {
    world.view.session_view.target = Vec3::new(1000., 0., 1000.);
    world
        .view.session_view
        .camera
        .native_camera
        .initialize_map(0., 300., 37.5, 0.);
    world.add_object(Object::new(
        ThingTemplate::new("ClipOwner"),
        ObjectId(42),
        Team::USA,
    ));
}
fn far_is_extended(world: &GameLogic) -> bool {
    let p = world.view.session_view.camera.projection_matrix * glam::Vec4::new(0., 0., -2000., 1.);
    p.z < p.w
}
#[test]
fn actual_receiving_map_clip_rules_ignore_foreign_map_and_ambient_definition() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "actual_receiving_map_clip_rules_ignore_foreign_map_and_ambient_definition",
        || {
            let temp = tempfile::tempdir().unwrap();
            let a_path = map_file(&temp.path().join("A"), false);
            let b_path = map_file(&temp.path().join("B"), true);
            let mut a = GameLogic::new();
            let mut b = GameLogic::new();
            // Admit the same empty object baseline as the lighting-only map
            // fixtures. Bare worlds have no receiving template definitions.
            for world in [&mut a, &mut b] {
                world.admit_object_ini_sources(std::iter::empty()).unwrap();
                world.start_new_game(crate::game_logic::GameMode::Shell).unwrap();
            }
            a.admit_camera_application_clip(CameraClipRules {
                draw_entire_terrain: true,
            });
            b.admit_camera_application_clip(CameraClipRules::default());
            assert!(a.load_map(&a_path));
            assert!(b.load_map(&b_path));
            assert_eq!(
                a.view.session_view
                    .camera
                    .shake_policy
                    .current()
                    .shake_normal_intensity,
                3.
            );
            assert_eq!(
                b.view.session_view
                    .camera
                    .shake_policy
                    .current()
                    .shake_normal_intensity,
                7.
            );
            setup(&mut a);
            setup(&mut b);
            assert!(
                !a.view.session_view
                    .camera
                    .clip_policy
                    .current()
                    .draw_entire_terrain
            );
            assert!(
                b.view.session_view
                    .camera
                    .clip_policy
                    .current()
                    .draw_entire_terrain
            );
            // A real foreign global differs deliberately; production kernel must not read it.
            let old = game_engine::common::global_data::read().terrain.draw_entire_terrain;
            game_engine::common::global_data::write().terrain.draw_entire_terrain = true;
            let b_before = b.capture_camera_continuation().unwrap();
            a.commit_native_camera_with_effects(&mut Default::default())
                .unwrap();
            assert!(!far_is_extended(&a));
            assert_eq!(b_before, b.capture_camera_continuation().unwrap());
            b.commit_native_camera_with_effects(&mut Default::default())
                .unwrap();
            assert!(far_is_extended(&b));
            let a_before = a.capture_camera_continuation().unwrap();
            b.reset();
            assert_eq!(
                b.view.session_view
                    .camera
                    .shake_policy
                    .current()
                    .shake_normal_intensity,
                1.
            );
            assert!(
                !b.view.session_view
                    .camera
                    .clip_policy
                    .current()
                    .draw_entire_terrain
            );
            assert_eq!(a_before, a.capture_camera_continuation().unwrap());
            a.reset();
            assert_eq!(
                a.view.session_view
                    .camera
                    .shake_policy
                    .current()
                    .shake_normal_intensity,
                1.
            );
            assert!(
                a.view.session_view
                    .camera
                    .clip_policy
                    .current()
                    .draw_entire_terrain
            );
            game_engine::common::global_data::write().terrain.draw_entire_terrain = old;
        },
    );
}
#[test]
fn typed_record_preserves_pending_clip_inputs() {
    let mut source = GameLogic::new();
    setup(&mut source);
    source
        .commit_native_camera_with_effects(&mut Default::default())
        .unwrap();
    assert!(!far_is_extended(&source));
    source.admit_camera_map_clip(CameraClipRules {
        draw_entire_terrain: true,
    });
    source
        .admit_camera_map_shake(game_engine::common::ini::ini_game_data::CameraShakeRules {
            max_shake_range: 543.,
            ..Default::default()
        })
        .unwrap();
    let saved_shake = source.view.session_view.camera.shake_policy;
    let installed = source.view.session_view.camera.projection_matrix;
    let bytes = source.capture_camera_continuation().unwrap();
    let peer = GameLogic::new();
    let peer_before = peer.capture_camera_continuation().unwrap();
    let mut restored = GameLogic::new();
    restored
        .admit_camera_continuation(GameLogic::decode_camera_continuation(&bytes).unwrap())
        .unwrap();
    assert_eq!(restored.view.session_view.camera.projection_matrix, installed);
    assert_eq!(restored.view.session_view.camera.shake_policy, saved_shake);
    assert!(
        restored
            .view.session_view
            .camera
            .clip_policy
            .current()
            .draw_entire_terrain
    );
    restored
        .commit_native_camera_with_effects(&mut Default::default())
        .unwrap();
    assert!(far_is_extended(&restored));
    assert_eq!(peer_before, peer.capture_camera_continuation().unwrap());
}
