use game_engine::common::system::upgrade::get_upgrade_center;
use gamelogic::system::load_map_ini_ui_overrides_from_contents;

#[test]
fn map_ini_create_overrides_applies_command_set_and_upgrade() -> Result<(), String> {
    use gamelogic::system::engine_stores::{new_world_services, with_world_services};
    with_world_services(&new_world_services(), check_map_overrides)
}

fn check_map_overrides() -> Result<(), String> {
    {
        let services = game_engine::common::common_services::common_services();
        let mut ui = services.ini.ui_defs.write();
        let bar = &mut ui.control_bar;
        bar.new_command_button("Command_ConstructAmericaPowerPlant".to_string());
        bar.new_command_button("Command_ConstructAmericaBarracks".to_string());
    }

    let mixed = "\
Object SomeUnit
  KindOf = STRUCTURE
End

CommandSet MapIniDozerCommandSet
  1 = Command_ConstructAmericaPowerPlant
  2 = Command_ConstructAmericaBarracks
End

Upgrade MapIniRangerCapture
  DisplayName = MapOverrideCapture
End

Weather
  SnowEnabled = Yes
End
";
    let applied = load_map_ini_ui_overrides_from_contents(mixed)
        .map_err(|error| format!("map.ini CREATE_OVERRIDES dispatch failed: {error}"))?;
    assert!(applied >= 2, "expected CommandSet+Upgrade, got {applied}");

    let ui_guard = game_engine::common::common_services::common_services()
        .ini
        .ui_defs
        .read_arc();
    let manager = &ui_guard.command_set;
    let set = manager
        .find_command_set_resolved("MapIniDozerCommandSet")
        .ok_or("map.ini CommandSet override must apply")?;
    assert_eq!(
        set.get_button_at_position(0).map(String::as_str),
        Some("Command_ConstructAmericaPowerPlant")
    );
    assert_eq!(
        set.get_button_at_position(1).map(String::as_str),
        Some("Command_ConstructAmericaBarracks")
    );

    let center = get_upgrade_center();
    let center = center.read().map_err(|_| "upgrade center poisoned")?;
    let upgrade = center
        .find_upgrade("MapIniRangerCapture")
        .ok_or("map.ini Upgrade CREATE_OVERRIDES must apply")?;
    assert_eq!(upgrade.get_display_name().as_str(), "MapOverrideCapture");

    // A map.ini-only upgrade gets its own fresh bit from the one canonical
    // center (C++ newUpgrade), never a colliding fallback bit 0.
    let mask = upgrade.get_mask().bits();
    assert_eq!(mask.count_ones(), 1);
    assert_ne!(mask, 1, "bit 0 belongs to Upgrade_Veterancy_VETERAN");
    for other in center.get_all_upgrades() {
        if other.get_name().as_str() != "MapIniRangerCapture" {
            assert_eq!(
                other.get_mask().bits() & mask,
                0,
                "{} shares the bit",
                other.get_name()
            );
        }
    }
    drop(center);
    assert_eq!(
        gamelogic::upgrade::upgrade_mask_for_name("MapIniRangerCapture").bits(),
        mask,
        "GameLogic resolves the same store"
    );
    Ok(())
}
