//! Shared helpers for explicit detached legacy lifecycle migration fixtures.
//! Current writers store typed lifecycle records; these helpers construct the
//! canonical positional input that the one-shot in-memory migration accepts.

use generals_main::save_load::snapshot::WorldSnapshot;
use std::ops::Range;

pub fn detach_lifecycle_records(snapshot: &mut WorldSnapshot) {
    let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
    detached.extend_from_slice(&snapshot.lifecycle_tail);
    snapshot.lifecycle_records = Default::default();
    snapshot.lifecycle_tail = detached;
}

pub fn record_range(snapshot: &WorldSnapshot, tag: &[u8; 4]) -> Range<usize> {
    generals_main::save_load::snapshot::LifecycleRecordSnapshots::legacy_record_range(
        &snapshot.lifecycle_tail,
        tag,
    )
    .unwrap_or_else(|| {
        panic!(
            "canonical detached lifecycle bytes contain {}",
            String::from_utf8_lossy(tag)
        )
    })
}
