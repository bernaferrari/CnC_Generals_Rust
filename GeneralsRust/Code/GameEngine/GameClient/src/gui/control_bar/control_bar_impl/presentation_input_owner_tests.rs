// Local live-host fixture for ControlBarCommand.cpp:329-343. C++ reads the
// selected object's controlling Player; these selections belong to the local
// player. RequiredScience, rather than ScienceVec, supplies the hide source.
#[test]
fn presentation_input_owner_sciences_do_not_cross_bars() {
    crate::test_support::ensure_ambient_host();
    use game_engine::common::rts::science::{ScienceInfo, get_science_store_mut, init_science_store};
    const SCIENCE: i32 = 2_147_400_001;
    if get_science_store().is_none() {
        init_science_store();
    }
    get_science_store_mut()
        .unwrap()
        .add_science(ScienceInfo::new(SCIENCE, "ScienceOwnerIsolation"));
    let mut first = ControlBar::new();
    let mut second = ControlBar::new();
    first.apply_presentation_science_hide_names(&["scienceownerisolation".to_owned()]);
    second.apply_presentation_science_hide_names(&[]);
    assert!(
        first.presentation_player_has_required_science(SCIENCE),
        "the first bar's science remains owned after the second bar receives its inputs"
    );
    assert!(!second.presentation_player_has_required_science(SCIENCE));
    first.apply_presentation_science_hide_names(&[]);
    second.apply_presentation_science_hide_names(&["ScienceOwnerIsolation".to_owned()]);
    assert!(
        !first.presentation_player_has_required_science(SCIENCE),
        "the first bar must not inherit the second bar's science"
    );
    assert!(second.presentation_player_has_required_science(SCIENCE));
}

