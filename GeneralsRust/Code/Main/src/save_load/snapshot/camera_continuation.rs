//! Native camera continuation as a typed WorldSnapshot field (v60+). The
//! historical CAMC positional record (tag + hex-framed payload) is gone;
//! logic and native payloads cross the wire as plain bincode byte fields
//! and are decoded/validated at use sites.
use crate::cnc_game_engine::{CnCGameEngine, NativeCameraContinuation};
use crate::game_logic::{GameLogic, LogicCameraContinuation};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

/// Encoded camera continuation: the driving world's logic payload plus the
/// optional native (engine-side) payload written after world capture.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraContinuationSnapshot {
    pub logic: Vec<u8>,
    /// Empty means no native sidecar was written.
    pub native: Vec<u8>,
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
            let logic = GameLogic::decode_camera_continuation(&record.logic).map_err(invalid)?;
            let native = (!record.native.is_empty())
                .then(|| CnCGameEngine::decode_camera_continuation(&record.native))
                .transpose()
                .map_err(invalid)?;
            if let Some(native) = &native {
                native
                    .validate_logic_continuation(&logic)
                    .map_err(invalid)?;
            }
            Ok(Decoded { logic, native })
        })
        .transpose()
}
pub(super) fn capture(world: &GameLogic) -> SaveLoadResult<CameraContinuationSnapshot> {
    Ok(CameraContinuationSnapshot {
        logic: world.capture_camera_continuation().map_err(invalid)?,
        native: Vec::new(),
    })
}
/// Writes the native sidecar into the typed field, validating it against the
/// already-captured logic continuation exactly like the CAMC splice did.
pub(crate) fn write_native_camera_continuation(
    snapshot: &mut super::WorldSnapshot,
    native: &[u8],
) -> SaveLoadResult<()> {
    let native_state = CnCGameEngine::decode_camera_continuation(native).map_err(invalid)?;
    let record = snapshot
        .camera_continuation
        .as_mut()
        .ok_or_else(|| invalid("missing logic record"))?;
    let logic = GameLogic::decode_camera_continuation(&record.logic).map_err(invalid)?;
    native_state
        .validate_logic_continuation(&logic)
        .map_err(invalid)?;
    record.native = native.to_vec();
    Ok(())
}
/// No persisted flag is needed: the decoded versioned owner record is canonical.
pub(crate) fn read_owned_session_camera(
    snapshot: &super::WorldSnapshot,
) -> SaveLoadResult<bool> {
    Ok(decode(snapshot.camera_continuation.as_ref())?
        .is_some_and(|state| state.logic.owned_camera_state().is_some()))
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
        snapshot.camera_continuation.as_mut().unwrap().logic = vec![99];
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
    fn camera_continuation_survives_direct_world_bincode_without_new_layout_fields() {
        let world = GameLogic::new();
        let snapshot = super::super::SnapshotBuilder::new()
            .create_world_snapshot(&world)
            .unwrap();
        let expected = world.capture_camera_continuation().unwrap();
        let bytes = bincode_legacy::serialize(&snapshot).unwrap();
        let snapshot: super::super::WorldSnapshot = bincode_legacy::deserialize(&bytes).unwrap();
        assert_eq!(
            snapshot.camera_continuation.as_ref().unwrap().logic,
            expected
        );
        let mut restored = GameLogic::new();
        super::super::SnapshotBuilder::new()
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();
        assert_eq!(restored.capture_camera_continuation().unwrap(), expected);
    }
}
