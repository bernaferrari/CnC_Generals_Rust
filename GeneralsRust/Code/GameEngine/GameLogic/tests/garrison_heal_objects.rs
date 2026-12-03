use gamelogic::object::contain::garrison_heal_single_amount;

#[test]
fn garrison_heal_single_amount_slivers_then_snaps() {
    assert!((garrison_heal_single_amount(80.0, 0, 60.0) - (80.0 / 60.0)).abs() < 0.0001);
    assert!((garrison_heal_single_amount(80.0, 60, 60.0) - 80.0).abs() < 0.0001);
    // CPP GarrisonContain::healSingleObject (GarrisonContain.cpp:1138-1144):
    // frame - containedByFrame (0) >= framesForFullHeal (0) takes the completed
    // branch, so a zero authored duration snaps to full max health immediately
    // rather than dividing by zero or healing nothing.
    assert_eq!(garrison_heal_single_amount(80.0, 0, 0.0), 80.0);
}
