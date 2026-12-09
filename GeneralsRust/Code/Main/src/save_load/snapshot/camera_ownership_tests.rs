//! Camera values belong to detached save candidates, never a process-wide pending slot.
use super::*;

fn camera(offset: f32) -> CameraPersist {
    CameraPersist {
        angle: 0.5 + offset,
        position: [1000.0 + offset, 2000.0, 3000.0],
        target: [10.0 + offset, 30.0, 20.0],
        zoom: 0.75 + offset,
    }
}

#[test]
fn camera_owned_source_view_sidecar_round_trips_as_typed_admission_metadata() {
    // The sidecar used to be `#[serde(skip)]` admission metadata invisible to
    // the native record; it is now a typed archive field, so it must serialize
    // distinctly and round-trip without touching the native camera pose.
    let mut persist = WorldRuntimeSnapshot::default();
    camera(0.0).write_to(&mut persist);
    let without = generals_save::codec::encode(&persist).unwrap();
    persist.tactical_view_camera = Some(TacticalViewPersist {
        angle: 2.0,
        position: [99.0, 88.0, 77.0],
    });
    let with = generals_save::codec::encode(&persist).unwrap();
    assert_ne!(with, without);
    let decoded: WorldRuntimeSnapshot = generals_save::codec::decode_exact(&with).unwrap();
    assert_eq!(decoded.camera(), Some(camera(0.0)));
    assert_eq!(
        decoded.tactical_view_camera,
        Some(TacticalViewPersist {
            angle: 2.0,
            position: [99.0, 88.0, 77.0],
        })
    );
    let decoded_without: WorldRuntimeSnapshot = generals_save::codec::decode_exact(&without).unwrap();
    assert_eq!(decoded_without.camera(), Some(camera(0.0)));
    assert_eq!(decoded_without.tactical_view_camera, None);
}

#[test]
fn camera_owned_parse_capture_restore_interleaving_never_publishes_to_peer() {
    let mut a = GameLogic::new();
    let mut b = GameLogic::new();
    let mut saved_a = capture_world_runtime(&a);
    let mut saved_b = capture_world_runtime(&b);
    camera(0.0).write_to(&mut saved_a);
    camera(1.0).write_to(&mut saved_b);
    let source_a = generals_save::codec::encode(&saved_a).unwrap();
    let source_b = generals_save::codec::encode(&saved_b).unwrap();
    let saved_a: WorldRuntimeSnapshot = generals_save::codec::decode_exact(&source_a).unwrap();
    let saved_b: WorldRuntimeSnapshot = generals_save::codec::decode_exact(&source_b).unwrap();
    restore_world_runtime(&saved_b, &mut b).unwrap();
    // Logic-only capture cannot consume either another world's camera or its own
    // detached native record: the engine explicitly supplies that view at save.
    assert_eq!(capture_world_runtime(&a).camera(), None);
    assert_eq!(capture_world_runtime(&b).camera(), None);
    restore_world_runtime(&saved_a, &mut a).unwrap();
    assert_eq!(capture_world_runtime(&b).camera(), None);
    assert_eq!(saved_a.camera(), Some(camera(0.0)));
    assert_eq!(saved_b.camera(), Some(camera(1.0)));
    assert_ne!(source_a, source_b);
    assert_eq!(
        generals_save::codec::encode(&saved_a).unwrap(),
        source_a
    );
}
