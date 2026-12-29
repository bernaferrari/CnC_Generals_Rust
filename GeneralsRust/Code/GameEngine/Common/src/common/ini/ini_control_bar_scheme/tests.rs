use super::*;

#[test]
fn test_control_bar_scheme_creation() {
    let scheme = ControlBarScheme::new("TestScheme".to_string());
    assert_eq!(scheme.get_name(), "testscheme");
    assert_eq!(scheme.layout.screen_width, 1024);
    assert_eq!(scheme.layout.screen_height, 768);
}

fn parse_scheme_fixture(name: &str, image_layers: &[i32]) -> ControlBarScheme {
    use crate::common::common_services::{CommonServices, with_common_services};
    use std::sync::Arc;

    let root = tempfile::tempdir().unwrap();
    let mut source =
        format!("ControlBarScheme {name}\n CommandBarBorderColor R:124 G:62 B:0 A:255\n");
    for (index, layer) in image_layers.iter().enumerate() {
        source.push_str(&format!(
                "ImagePart\n  Position = 0 0\n  Size = 8 8\n  ImageName = Layer{index}\n  Layer = {layer}\nEnd\n"
            ));
    }
    source.push_str("End\n");
    let path = root.path().join("ControlBarScheme.ini");
    std::fs::write(&path, source).unwrap();

    let common = Arc::new(CommonServices::new());
    with_common_services(&common, || {
        let mut ini = INI::new();
        ini.load(&path, INILoadType::Overwrite).unwrap();
        get_control_bar_scheme_manager()
            .unwrap()
            .read()
            .find_scheme(name)
            .unwrap()
            .clone()
    })
}

#[test]
fn control_bar_scheme_ini_keeps_valid_image_layers() {
    let name = format!("TestImageLayers_{}", std::process::id());
    let scheme = parse_scheme_fixture(&name, &[0, 3, 5]);
    assert_eq!(scheme.skin.command_bar_border_color, 0xff7c_3e00);
    assert_eq!(
        scheme
            .skin.scheme_images
            .iter()
            .map(|image| image.layer)
            .collect::<Vec<_>>(),
        vec![0, 3, 5]
    );
}

#[test]
fn control_bar_scheme_ini_matches_cpp_invalid_layer_diagnostic_and_fallback() {
    for invalid_layer in [-1, 6] {
        let name = format!(
            "TestInvalidImageLayer_{}_{}",
            std::process::id(),
            invalid_layer
        );
        let parsed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            parse_scheme_fixture(&name, &[invalid_layer])
        }));

        if cfg!(debug_assertions) {
            assert!(
                parsed.is_err(),
                "debug parse should assert on invalid layer"
            );
        } else {
            assert_eq!(parsed.unwrap().skin.scheme_images[0].layer, 0);
        }
    }
}

#[test]
fn test_control_bar_scheme_colors() {
    let mut scheme = ControlBarScheme::new("TestScheme".to_string());

    // Test default colors
    let (r, g, b, a) = scheme.get_text_color();
    assert_eq!((r, g, b, a), (1.0, 1.0, 1.0, 1.0));

    // Test setting colors
    scheme.set_text_color(0.5, 0.6, 0.7, 0.8);
    let (r, g, b, a) = scheme.get_text_color();
    assert_eq!((r, g, b, a), (0.5, 0.6, 0.7, 0.8));
}

#[test]
fn test_control_bar_scheme_validation_valid() {
    let scheme = ControlBarScheme::new("TestScheme".to_string());
    assert!(scheme.validate().is_ok());
}

#[test]
fn test_control_bar_scheme_validation_invalid_dimensions() {
    let mut scheme = ControlBarScheme::new("TestScheme".to_string());
    scheme.layout.screen_width = 0;
    assert!(scheme.validate().is_err());
}

#[test]
fn test_control_bar_scheme_validation_invalid_colors() {
    let mut scheme = ControlBarScheme::new("TestScheme".to_string());
    scheme.text_color.r = 2.0; // Invalid color value
    assert!(scheme.validate().is_err());
}

#[test]
fn test_control_bar_scheme_manager() {
    let mut manager = ControlBarSchemeManager::new();
    assert_eq!(manager.count(), 0);

    // Add a scheme
    let scheme = manager.new_control_bar_scheme("TestScheme".to_string());
    scheme.layout.screen_width = 1280;

    assert_eq!(manager.count(), 1);

    // Find the scheme
    let found = manager.find_scheme("TestScheme");
    assert!(found.is_some());
    assert_eq!(found.unwrap().layout.screen_width, 1280);

    // Set active scheme
    assert!(manager.set_active_scheme("TestScheme".to_string()).is_ok());
    let active = manager.get_active_scheme();
    assert!(active.is_some());
    assert_eq!(active.unwrap().layout.screen_width, 1280);
}

#[test]
fn marker_base_is_captured_once_before_stage_motion() {
    let mut manager = ControlBarSchemeManager::new();
    manager.capture_marker_base_once(6, 476);
    manager.capture_marker_base_once(6, 576);
    assert!(manager.marker_base_captured());
    assert_eq!(
        manager.get_background_marker_pos(),
        ICoord2D { x: 6, y: 476 }
    );
    assert_eq!(
        manager.get_foreground_marker_pos(),
        ICoord2D { x: 6, y: 476 }
    );
    manager.clear();
    assert!(!manager.marker_base_captured());
    assert_eq!(manager.get_background_marker_pos(), ICoord2D { x: 0, y: 0 });
}

#[test]
fn field_table_recognizes_cpp_fixed_hud_button_tokens() {
    // C++ ControlBarScheme.cpp:55-138 field table. These tokens feed
    // ControlBarScheme::init (ControlBarScheme.cpp:401-662) which binds
    // the fixed HUD button art (options / idle worker / beacon /
    // communicator / general / toggle / queue / exp bar); dropping any of
    // them silently leaves the matching ControlBar.wnd button unbound.
    let cpp_tokens = [
        "QueueButtonImage",
        "RightHUDImage",
        "OptionsButtonEnable",
        "OptionsButtonHightlited",
        "OptionsButtonPushed",
        "OptionsButtonDisabled",
        "IdleWorkerButtonEnable",
        "IdleWorkerButtonHightlited",
        "IdleWorkerButtonPushed",
        "IdleWorkerButtonDisabled",
        "BuddyButtonEnable",
        "BuddyButtonHightlited",
        "BuddyButtonPushed",
        "BuddyButtonDisabled",
        "BeaconButtonEnable",
        "BeaconButtonHightlited",
        "BeaconButtonPushed",
        "BeaconButtonDisabled",
        "GeneralButtonEnable",
        "GeneralButtonHightlited",
        "GeneralButtonPushed",
        "GeneralButtonDisabled",
        "UAttackButtonEnable",
        "UAttackButtonHightlited",
        "UAttackButtonPushed",
        "MinMaxButtonEnable",
        "MinMaxButtonHightlited",
        "MinMaxButtonPushed",
        "ToggleButtonUpIn",
        "ToggleButtonUpOn",
        "ToggleButtonUpPushed",
        "ToggleButtonDownIn",
        "ToggleButtonDownOn",
        "ToggleButtonDownPushed",
        "GenBarButtonIn",
        "GenBarButtonOn",
        "MinMaxUL",
        "MinMaxLR",
        "GeneralUL",
        "GeneralLR",
        "UAttackUL",
        "UAttackLR",
        "OptionsUL",
        "OptionsLR",
        "WorkerUL",
        "WorkerLR",
        "ChatUL",
        "ChatLR",
        "BeaconUL",
        "BeaconLR",
        "PowerBarUL",
        "PowerBarLR",
        "MoneyUL",
        "MoneyLR",
        "CommandMarkerImage",
        "ExpBarForegroundImage",
        "PowerPurchaseImage",
        "GenArrow",
    ];
    for token in cpp_tokens {
        assert!(
            CONTROL_BAR_SCHEME_FIELDS
                .iter()
                .any(|field| field.token.eq_ignore_ascii_case(token)),
            "ControlBarScheme field table is missing C++ token {token}"
        );
    }
}

#[test]
fn field_table_parses_america8x6_button_art_and_slots() {
    let mut scheme = ControlBarScheme::default();
    for field in CONTROL_BAR_SCHEME_FIELDS {
        let args: &[&str] = match field.token.to_ascii_lowercase().as_str() {
            "queuebuttonimage" => &["SCBigButton"],
            "optionsbuttonenable" => &["SAOptions"],
            "optionsbuttonhightlited" => &["SAOptionsH"],
            "idleworkerbuttonenable" => &["SAWorker"],
            "generalbuttonenable" => &["SAGeneral"],
            "expbarforegroundimage" => &["SAExpBar"],
            "optionsul" => &["X:184", "Y:490"],
            "optionslr" => &["X:220", "Y:514"],
            "generalul" => &["X:719", "Y:432"],
            "generallr" => &["X:799", "Y:463"],
            _ => continue,
        };
        (field.parse)(&mut INI::new(), &mut scheme, args)
            .unwrap_or_else(|err| panic!("parse {} failed: {err:?}", field.token));
    }
    assert_eq!(scheme.indicators.queue_button_image, "SCBigButton");
    assert_eq!(scheme.options_button.normal, "SAOptions");
    assert_eq!(scheme.options_button.highlighted, "SAOptionsH");
    assert_eq!(scheme.idle_worker_button.normal, "SAWorker");
    assert_eq!(scheme.general_button.normal, "SAGeneral");
    assert_eq!(scheme.indicators.exp_bar_foreground_image, "SAExpBar");
    assert_eq!((scheme.anchors.options_ul.x, scheme.anchors.options_ul.y), (184, 490));
    assert_eq!((scheme.anchors.options_lr.x, scheme.anchors.options_lr.y), (220, 514));
    assert_eq!((scheme.anchors.general_ul.x, scheme.anchors.general_ul.y), (719, 432));
    assert_eq!((scheme.anchors.general_lr.x, scheme.anchors.general_lr.y), (799, 463));
}

#[test]
fn parse_scheme_side_field_from_ini_and_overwrite_clears_side() {
    use crate::common::common_services::{CommonServices, with_common_services};
    use std::sync::Arc;

    assert!(
        CONTROL_BAR_SCHEME_FIELDS
            .iter()
            .any(|field| field.token.eq_ignore_ascii_case("Side")),
        "ControlBarScheme field table is missing C++ token Side"
    );

    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("ControlBarScheme.ini");
    let source = "\
ControlBarScheme CustomAmerica
  Side = America
End
ControlBarScheme QuotedObserver
  Side = \"Observer\"
End
ControlBarScheme ClearedSide
  Side = America
  Side =
End
";
    std::fs::write(&path, source).unwrap();

    let common = Arc::new(CommonServices::new());
    with_common_services(&common, || {
        let mut ini = INI::new();
        ini.load(&path, INILoadType::Overwrite).unwrap();
        let manager_handle = get_control_bar_scheme_manager().unwrap();
        {
            let manager = manager_handle.read();
            assert_eq!(
                manager.find_scheme("CustomAmerica").unwrap().skin.side,
                "America"
            );
            assert_eq!(
                manager.find_scheme("QuotedObserver").unwrap().skin.side,
                "Observer"
            );
            assert_eq!(manager.find_scheme("ClearedSide").unwrap().skin.side, "");
        }
        {
            let mut manager = manager_handle.write();
            let overwritten = manager.new_control_bar_scheme("CustomAmerica".to_string());
            assert_eq!(overwritten.skin.side, "");
        }
    });
}

#[test]
fn set_active_scheme_for_side_prefers_side_field_and_highest_creation_res() {
    let mut manager = ControlBarSchemeManager::new();

    let low = manager.new_control_bar_scheme("CustomLow".to_string());
    low.skin.side = "America".to_string();
    low.layout.screen_creation_res = ICoord2D { x: 800, y: 600 };

    let high_first = manager.new_control_bar_scheme("CustomHighFirst".to_string());
    high_first.skin.side = "AMERICA".to_string();
    high_first.layout.screen_creation_res = ICoord2D { x: 1024, y: 768 };

    let high_second = manager.new_control_bar_scheme("CustomHighSecond".to_string());
    high_second.skin.side = "america".to_string();
    high_second.layout.screen_creation_res = ICoord2D { x: 1024, y: 768 };

    // Even a legacy-named scheme with empty side must not beat an explicit side match.
    let legacy = manager.new_control_bar_scheme("America8x6".to_string());
    legacy.layout.screen_creation_res = ICoord2D { x: 1600, y: 1200 };

    assert!(manager.set_active_scheme_for_side("america").is_ok());
    assert_eq!(
        manager.get_active_scheme().unwrap().get_name(),
        "customhighfirst"
    );
}

#[test]
fn set_active_scheme_for_side_empty_falls_back_to_observer() {
    let mut manager = ControlBarSchemeManager::new();

    let obs_small = manager.new_control_bar_scheme("ObsSmall".to_string());
    obs_small.skin.side = "Observer".to_string();
    obs_small.layout.screen_creation_res = ICoord2D { x: 800, y: 600 };

    let obs_large = manager.new_control_bar_scheme("ObsLarge".to_string());
    obs_large.skin.side = "observer".to_string();
    obs_large.layout.screen_creation_res = ICoord2D { x: 1280, y: 1024 };

    assert!(manager.set_active_scheme_for_side("").is_ok());
    assert_eq!(manager.get_active_scheme().unwrap().get_name(), "obslarge");

    assert!(manager.set_active_scheme_for_side("   ").is_ok());
    assert_eq!(manager.get_active_scheme().unwrap().get_name(), "obslarge");
}

#[test]
fn set_active_scheme_for_side_legacy_fallback_only_for_empty_scheme_side() {
    let mut manager = ControlBarSchemeManager::new();

    // Explicit non-matching side must not be hijacked by name-prefix or <side>8x6 fallback.
    let wrong_side = manager.new_control_bar_scheme("America8x6".to_string());
    wrong_side.skin.side = "China".to_string();

    let subfaction = manager.new_control_bar_scheme("AmericaSW".to_string());
    subfaction.skin.side = "AmericaSuperWeaponGeneral".to_string();

    assert!(manager.set_active_scheme_for_side("America").is_err());
    assert!(manager.get_active_scheme().is_none());

    // Legacy schemes with empty side still resolve via prefix in scheme_order, then <side>8x6.
    let prefix_first = manager.new_control_bar_scheme("GLACustomA".to_string());
    prefix_first.skin.side = String::new();
    let prefix_second = manager.new_control_bar_scheme("GLACustomB".to_string());
    prefix_second.skin.side = String::new();

    assert!(manager.set_active_scheme_for_side("GLA").is_ok());
    assert_eq!(
        manager.get_active_scheme().unwrap().get_name(),
        "glacustoma"
    );

    let exact_legacy = manager.new_control_bar_scheme("GLA8x6".to_string());
    exact_legacy.skin.side = String::new();

    assert!(manager.set_active_scheme_for_side("GLA").is_ok());
    assert_eq!(manager.get_active_scheme().unwrap().get_name(), "gla8x6");
}

#[test]
fn set_active_scheme_for_side_falls_back_to_default_scheme() {
    let mut manager = ControlBarSchemeManager::new();

    let _default = manager.new_control_bar_scheme("Default".to_string());
    let china = manager.new_control_bar_scheme("China8x6".to_string());
    china.skin.side = "China".to_string();
    let gla = manager.new_control_bar_scheme("GLACustom".to_string());
    gla.skin.side = String::new();

    assert_eq!(manager.set_active_scheme_for_side("America"), Ok(()));
    assert_eq!(
        manager.get_active_scheme().map(ControlBarScheme::get_name),
        Some("default")
    );

    assert_eq!(manager.set_active_scheme_for_side("China"), Ok(()));
    assert_eq!(
        manager.get_active_scheme().map(ControlBarScheme::get_name),
        Some("china8x6")
    );

    assert_eq!(manager.set_active_scheme_for_side("GLA"), Ok(()));
    assert_eq!(
        manager.get_active_scheme().map(ControlBarScheme::get_name),
        Some("glacustom")
    );
}

