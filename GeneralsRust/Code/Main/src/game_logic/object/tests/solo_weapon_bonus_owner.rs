use super::*;

#[test]
fn explicit_solo_set_is_authoritative_and_neutral_when_missing_condition() {
    let mut object = make_ground_unit("SoloBonusOwner", 4, KindOf::Infantry);
    object.armament.bonuses.solo = 16;
    let entry = |value| game_engine::common::ini::ini_game_data::WeaponBonusEntry {
        condition: "SOLO_HUMAN_EASY".into(),
        field: "DAMAGE".into(),
        value,
    };
    let mut first = GameLogic::new();
    let mut second = GameLogic::new();
    first.admit_weapon_bonus_entries(&[entry(1.5)]);
    second.admit_weapon_bonus_entries(&[entry(2.0)]);
    let first_fields = object.weapon_bonus_fields_with_name(
        None,
        Some("AbsentExtraWeapon"),
        Some(&first.rules.combat_rules.solo_weapon_bonus_set),
    );
    let second_fields = object.weapon_bonus_fields_with_name(
        None,
        Some("AbsentExtraWeapon"),
        Some(&second.rules.combat_rules.solo_weapon_bonus_set),
    );
    assert_eq!(first_fields.0, 1.5);
    assert_eq!(second_fields.0, 2.0);
    let empty = generals_sim::weapon::WeaponBonusSet::new();
    assert_eq!(
        object
            .weapon_bonus_fields_with_name(None, Some("AbsentExtraWeapon"), Some(&empty))
            .0,
        1.0,
        "explicit empty session set must not fall back to a global SOLO bonus"
    );
}
