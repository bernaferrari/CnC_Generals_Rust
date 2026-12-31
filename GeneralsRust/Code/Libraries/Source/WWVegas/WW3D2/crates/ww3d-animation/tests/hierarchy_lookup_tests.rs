use ww3d_animation::{BitChannelClass, HAnimClass, HRawAnimClass};

#[test]
fn sparse_visibility_binds_to_its_pivot_and_respects_the_authored_range() {
    let mut raw = HRawAnimClass::new("TEST.CLIP", "TEST", 4, 30);
    raw.add_bit_channel(BitChannelClass::try_new(2, 1, 1, 2, vec![0b10]).unwrap());
    let clip = HAnimClass::from_raw(raw.bind_to_hierarchy(3));

    assert!(!clip.has_visibility(1));
    assert!(clip.get_visibility(1, 1.0));
    assert!(clip.has_visibility(2));
    let visible = [0.0, 1.0, 2.0, 3.0].map(|frame| clip.get_visibility(2, frame));
    assert_eq!(visible, [true, false, true, true]);
}
