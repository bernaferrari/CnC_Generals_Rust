use game_engine::common::rts::score_keeper::{
    KindOf, KindOfMaskType, MAX_PLAYER_COUNT, ScoreKeeper,
};

fn scoring_unit_mask() -> KindOfMaskType {
    let mut mask = KindOfMaskType::new();
    mask.set(KindOf::Vehicle);
    mask.set(KindOf::Score);
    mask
}

#[test]
fn score_keeper_snapshot_preserves_full_score_state() {
    let mut source = ScoreKeeper::new();
    let unit_mask = scoring_unit_mask();

    source.reset(4);
    source.add_money_earned(5000);
    source.add_money_spent(1250);
    source.add_object_built("Tank", &unit_mask, false);
    source.add_object_destroyed("BossDozer", &unit_mask, 12, false);
    source.add_object_lost("LostTank", &unit_mask, false);
    source.calculate_score();

    assert_eq!(MAX_PLAYER_COUNT, 16);
    let snapshot = source.snapshot();

    let loaded = ScoreKeeper::from_snapshot(&snapshot);

    assert_eq!(loaded.get_total_money_earned(), 5000);
    assert_eq!(loaded.get_total_money_spent(), 1250);
    assert_eq!(loaded.get_total_units_built(), 1);
    assert_eq!(loaded.get_total_units_destroyed(), 1);
    assert_eq!(loaded.get_total_units_lost(), 1);
    assert_eq!(loaded.get_total_objects_built("Tank"), 1);
    assert_eq!(
        loaded.get_objects_destroyed_for_player(12).unwrap()["BossDozer"],
        1
    );
    assert_eq!(loaded.get_objects_lost_map()["LostTank"], 1);
}
