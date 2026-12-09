//! Source-authored inherited behavior fields through the actual registered data factory.
use super::*;
#[test]
fn strict_minefield_admits_original_upgrade_mux_and_leaf_values_in_one_body() {
    use crate::object::behavior::generate_minefield_behavior::GenerateMinefieldBehaviorModuleData;
    let mut factory = catalog();
    let body = "TriggeredBy = Upgrade_ChinaMines\nMineName = ChinaMine\nRequiresAllTriggers = Yes\nDistanceAroundObject = 12.5\nRandomJitter = 20%\nEnd\n";
    let data = parse(
        &mut factory,
        ModuleType::Behavior,
        "GenerateMinefieldBehavior",
        body,
    )
    .expect("actual minefield inherited UpgradeMux plus leaf");
    let data = data
        .as_any()
        .downcast_ref::<GenerateMinefieldBehaviorModuleData>()
        .expect("actual typed minefield");
    assert_eq!(
        data.upgrade_mux_data.definition
            .activation_upgrade_names
            .iter()
            .map(|n| n.as_str())
            .collect::<Vec<_>>(),
        ["Upgrade_ChinaMines"]
    );
    assert!(data.upgrade_mux_data.definition.requires_all_triggers);
    assert_eq!(data.mine_name, "ChinaMine");
    assert_eq!(data.distance_around_object, 12.5);
    assert_eq!(data.random_jitter, 0.2);
    assert!(
        parse(
            &mut factory,
            ModuleType::Behavior,
            "GenerateMinefieldBehavior",
            "TriggeredBy = Upgrade_ChinaMines\nUnknownMinefield = 1\nEnd\n"
        )
        .is_err()
    );
}
#[test]
fn strict_autoheal_accepts_original_real_f_suffix_and_rejects_nonnumeric_radius() {
    use crate::object::behavior::auto_heal_behavior::AutoHealBehaviorModuleData;
    let mut factory = catalog();
    let data = parse(
        &mut factory,
        ModuleType::Behavior,
        "AutoHealBehavior",
        "Radius = 100.0f\nEnd\n",
    )
    .expect("actual AutoHeal genuine f-suffixed radius");
    let data = data
        .as_any()
        .downcast_ref::<AutoHealBehaviorModuleData>()
        .expect("actual typed AutoHeal");
    assert_eq!(data.radius, 100.0);
    assert!(
        parse(
            &mut factory,
            ModuleType::Behavior,
            "AutoHealBehavior",
            "Radius = badf\nEnd\n"
        )
        .is_err()
    );
}
