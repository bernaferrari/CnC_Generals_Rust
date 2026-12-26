use super::*;

#[test]
fn native_mirror_observer_admits_creation_and_both_transform_phases_before_first_draw() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    let mut entry = tests::presentation_drawable_sync_for_test(
        42,
        19,
        "ObserverOwned",
        true,
        false,
        [3., 5., 7.],
        0.25,
    );
    entry.model_condition_bits = 1 << game_engine::common::bit_flags::ModelConditionFlags::MOVING;
    let mut phases = Vec::new();
    let result = client
        .sync_presentation_drawables_observed([entry.clone()], 321, |event| match event {
            PresentationDrawableMutation::TerrainPropAdded { .. }
            | PresentationDrawableMutation::TerrainTreeAdded { .. } => {}
            PresentationDrawableMutation::Creating {
                initial_transform,
                sync_ms,
                ..
            } => {
                assert_eq!(sync_ms, 321);
                assert_eq!(initial_transform, crate::drawable::Matrix4::identity());
                phases.push("create");
            }
            PresentationDrawableMutation::TransformInstalled { transform, .. } => {
                // Custom Matrix4 is row-major and this native mirror already uses
                // Main's Y-up: no source-coordinate swap belongs in this fact.
                assert_eq!(
                    [
                        transform.elements[0][3],
                        transform.elements[1][3],
                        transform.elements[2][3]
                    ],
                    [3., 5., 7.]
                );
                phases.push("transform");
            }
            PresentationDrawableMutation::ConditionsMarked { bits, .. } => {
                assert_ne!(bits & entry.model_condition_bits, 0);
                phases.push("conditions");
            }
            PresentationDrawableMutation::Destroyed { .. } => {
                panic!("new binding cannot retire itself")
            }
        })
        .unwrap();
    assert_eq!(result, (1, 0, 0));
    assert_eq!(phases, ["create", "transform", "transform", "conditions"]);
    entry.position = [11., 13., 17.];
    // After creation, publish just the setter that changes the installed pose.
    // Conditions must still reach the renderer on a stationary frame.
    for (sync_ms, yaw, changed) in [(900, 0.25, true), (933, 0.75, true), (966, 0.75, false)] {
        phases.clear();
        entry.orientation = yaw;
        let expected = Matrix4::translation(Vector3::new(11., 13., 17.))
            .mul(&Matrix4::rotation_y(yaw));
        let result = client
            .sync_presentation_drawables_observed([entry.clone()], sync_ms, |event| match event {
                PresentationDrawableMutation::TransformInstalled { transform, .. } => {
                    assert_eq!(transform, expected);
                    phases.push("transform");
                }
                PresentationDrawableMutation::ConditionsMarked { bits, .. } => {
                    assert_ne!(bits & entry.model_condition_bits, 0);
                    phases.push("conditions");
                }
                _ => panic!("ordinary sync must not recreate/retire the receiving binding"),
            })
            .unwrap();
        assert_eq!(result, (0, 1, 0));
        if changed {
            assert_eq!(phases, ["transform", "conditions"]);
        } else {
            assert_eq!(phases, ["conditions"]);
        }
    }
    phases.clear();
    client
        .sync_presentation_drawables_observed(
            Vec::<PresentationDrawableSync>::new(),
            1000,
            |event| match event {
                PresentationDrawableMutation::Destroyed {
                    object_id,
                    host_epoch,
                    terrain_tracks,
                } => {
                    assert!(terrain_tracks.is_empty());
                    assert_eq!((host_epoch, object_id), (19, 42));
                    phases.push("destroy");
                }
                _ => panic!("empty roster only retires existing bindings"),
            },
        )
        .unwrap();
    assert_eq!(phases, ["destroy"]);
}
