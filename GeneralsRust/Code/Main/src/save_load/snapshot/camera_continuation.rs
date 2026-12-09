//! Camera state captured by the logic and native input owners.
use crate::cnc_game_engine::NativeCameraContinuation;
use crate::game_logic::{GameLogic, LogicCameraContinuation};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

/// The driving world's camera continuation and optional native input state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraContinuationSnapshot {
    pub(crate) logic: LogicCameraContinuation,
    pub(crate) native: Option<NativeCameraContinuation>,
}

pub(super) struct Decoded {
    pub logic: LogicCameraContinuation,
    pub native: Option<NativeCameraContinuation>,
}
fn invalid(message: impl Into<String>) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("camera continuation: {}", message.into()))
}
pub(super) fn decode(
    snapshot: Option<&CameraContinuationSnapshot>,
) -> SaveLoadResult<Option<Decoded>> {
    snapshot
        .map(|record| {
            let logic = &record.logic;
            logic.validate_archive().map_err(invalid)?;
            if let Some(native) = &record.native {
                native.validate().map_err(invalid)?;
                native.validate_logic_continuation(logic).map_err(invalid)?;
            }
            Ok(Decoded {
                logic: logic.clone(),
                native: record.native.clone(),
            })
        })
        .transpose()
}
pub(super) fn capture(world: &GameLogic) -> SaveLoadResult<CameraContinuationSnapshot> {
    Ok(CameraContinuationSnapshot {
        logic: world.capture_logic_camera_continuation().map_err(invalid)?,
        native: None,
    })
}
/// Writes the native sidecar into the typed field, validating it against the
/// already-captured logic continuation.
pub(crate) fn write_native_camera_continuation(
    snapshot: &mut super::WorldSnapshot,
    native: NativeCameraContinuation,
) -> SaveLoadResult<()> {
    let record = snapshot
        .camera_continuation
        .as_mut()
        .ok_or_else(|| invalid("missing logic record"))?;
    let logic = &record.logic;
    native.validate().map_err(invalid)?;
    native.validate_logic_continuation(logic).map_err(invalid)?;
    record.native = Some(native);
    Ok(())
}
/// No persisted flag is needed: the decoded versioned owner record is canonical.
pub(crate) fn read_owned_session_camera(snapshot: &super::WorldSnapshot) -> SaveLoadResult<bool> {
    Ok(decode(snapshot.camera_continuation.as_ref())?
        .is_some())
}

pub(crate) fn read_native_camera_continuation(
    snapshot: &super::WorldSnapshot,
) -> SaveLoadResult<Option<NativeCameraContinuation>> {
    Ok(decode(snapshot.camera_continuation.as_ref())?.and_then(|decoded| decoded.native))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_continuation_invalid_candidate_preserves_live_owner() {
        let mut source = GameLogic::new();
        source.queue_pending_camera_zoom(0.75, 3.0);
        let mut snapshot = super::super::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let record = snapshot.camera_continuation.as_mut().unwrap();
        let mut invalid = serde_json::to_value(&record.logic).unwrap();
        invalid["owned_extras"]["camera_settings"]["effective_max"] = serde_json::json!(-1.0);
        record.logic = serde_json::from_value(invalid).unwrap();
        let mut receiver = GameLogic::new();
        receiver.queue_pending_camera_zoom(1.5, 7.0);
        let before = receiver.capture_camera_continuation().unwrap();
        assert!(
            super::super::SnapshotBuilder::new()
                .restore_from_snapshot(&snapshot, &mut receiver)
                .is_err()
        );
        assert_eq!(receiver.capture_camera_continuation().unwrap(), before);
    }
    #[test]
    fn camera_continuation_survives_direct_world_bincode() {
        let world = GameLogic::new();
        let snapshot = super::super::SnapshotBuilder::new()
            .create_world_snapshot(&world)
            .unwrap();
        let expected = world.capture_camera_continuation().unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let snapshot: super::super::WorldSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
        assert_eq!(
            generals_save::codec::encode(&snapshot.camera_continuation.as_ref().unwrap().logic)
                .unwrap(),
            generals_save::codec::encode(&world.capture_logic_camera_continuation().unwrap()).unwrap()
        );
        let mut restored = GameLogic::new();
        super::super::SnapshotBuilder::new()
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();
        assert_eq!(restored.capture_camera_continuation().unwrap(), expected);
    }
}
