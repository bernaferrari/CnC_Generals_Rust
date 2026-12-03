use generals_main::save_load::{Snapshot, WORLD_SNAPSHOT_BINCODE_VERSION, WorldSnapshot, XferLoad};
use std::io::Cursor;

#[test]
fn oversized_typed_world_frame_is_rejected_before_reading_its_body() {
    let mut frame = WORLD_SNAPSHOT_BINCODE_VERSION.to_le_bytes().to_vec();
    frame.extend_from_slice(b"WSNP");
    frame.extend_from_slice(
        &(u32::try_from(generals_save::MAX_SAVE_BYTES).unwrap() + 1).to_le_bytes(),
    );
    let mut receiver = WorldSnapshot::default();
    receiver.frame_number = 17;
    let error = receiver
        .xfer(&mut XferLoad::new(Cursor::new(frame)))
        .unwrap_err();
    assert!(
        error.to_string().contains("exceeds maximum save size"),
        "{error}"
    );
    assert_eq!(receiver.frame_number, 17);
}
