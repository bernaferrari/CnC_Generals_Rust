use super::*;

#[test]
fn test_control_bar_scheme_creation() {
    let scheme = ControlBarScheme::new("TestScheme".to_string());
    assert_eq!(scheme.get_name(), "testscheme");
    assert_eq!(scheme.screen_width, 1024);
    assert_eq!(scheme.screen_height, 768);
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
    assert_eq!(scheme.command_bar_border_color, 0xff7c_3e00);
    assert_eq!(
        scheme
            .scheme_images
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
            assert_eq!(parsed.unwrap().scheme_images[0].layer, 0);
        }
    }
}

#[test]
fn test_control_bar_scheme_resolution_support() {
    let scheme = ControlBarScheme::new("TestScheme".to_string());
    assert!(scheme.supports_resolution(1024, 768));
    assert!(!scheme.supports_resolution(1280, 720));
}

#[test]
fn test_control_bar_scheme_aspect_ratio() {
    let scheme = ControlBarScheme::new("TestScheme".to_string());
    let aspect_ratio = scheme.get_aspect_ratio();
    assert_eq!(aspect_ratio, 1024.0 / 768.0);
}

#[test]
fn test_control_bar_scheme_area_checks() {
    let scheme = ControlBarScheme::new("TestScheme".to_string());

    // Test control bar area (default: x=0, y=568, w=1024, h=200)
    assert!(scheme.is_in_control_bar(100, 600));
    assert!(scheme.is_in_control_bar(0, 568));
    assert!(!scheme.is_in_control_bar(-1, 600));
    assert!(!scheme.is_in_control_bar(100, 567));

    // Test minimap area (default: x=10, y=578, w=160, h=120)
    assert!(scheme.is_in_minimap(50, 600));
    assert!(scheme.is_in_minimap(10, 578));
    assert!(!scheme.is_in_minimap(5, 600));
    assert!(!scheme.is_in_minimap(50, 577));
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
    scheme.screen_width = 0;
    assert!(scheme.validate().is_err());
}

#[test]
fn test_control_bar_scheme_validation_invalid_colors() {
    let mut scheme = ControlBarScheme::new("TestScheme".to_string());
    scheme.text_color_r = 2.0; // Invalid color value
    assert!(scheme.validate().is_err());
}

#[test]
fn test_control_bar_scheme_manager() {
    let mut manager = ControlBarSchemeManager::new();
    assert_eq!(manager.count(), 0);

    // Add a scheme
    let scheme = manager.new_control_bar_scheme("TestScheme".to_string());
    scheme.screen_width = 1280;

    assert_eq!(manager.count(), 1);

    // Find the scheme
    let found = manager.find_scheme("TestScheme");
    assert!(found.is_some());
    assert_eq!(found.unwrap().screen_width, 1280);

    // Set active scheme
    assert!(manager.set_active_scheme("TestScheme".to_string()).is_ok());
    let active = manager.get_active_scheme();
    assert!(active.is_some());
    assert_eq!(active.unwrap().screen_width, 1280);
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
fn control_bar_scheme_manager_preserves_cpp_list_order() {
    let mut manager = ControlBarSchemeManager::new();

    manager.new_control_bar_scheme("FirstScheme".to_string());
    manager.new_control_bar_scheme("SecondScheme".to_string());
    manager.new_control_bar_scheme("ThirdScheme".to_string());

    let names: Vec<&str> = manager
        .get_scheme_names()
        .into_iter()
        .map(String::as_str)
        .collect();
    assert_eq!(names, vec!["firstscheme", "secondscheme", "thirdscheme"]);

    manager
        .new_control_bar_scheme("SecondScheme".to_string())
        .screen_width = 1600;
    let names_after_overwrite: Vec<&str> = manager
        .get_scheme_names()
        .into_iter()
        .map(String::as_str)
        .collect();
    assert_eq!(
        names_after_overwrite,
        vec!["firstscheme", "secondscheme", "thirdscheme"]
    );
    assert_eq!(
        manager
            .find_scheme("SecondScheme")
            .map(|scheme| scheme.screen_width),
        Some(1600)
    );

    assert!(manager.remove_scheme("FirstScheme").is_some());
    let names_after_remove: Vec<&str> = manager
        .get_scheme_names()
        .into_iter()
        .map(String::as_str)
        .collect();
    assert_eq!(names_after_remove, vec!["secondscheme", "thirdscheme"]);
}

#[test]
fn control_bar_scheme_resolution_ties_keep_cpp_list_order() {
    let mut manager = ControlBarSchemeManager::new();

    let first = manager.new_control_bar_scheme("FirstMatch".to_string());
    first.screen_width = 1024;
    first.screen_height = 768;

    let second = manager.new_control_bar_scheme("SecondMatch".to_string());
    second.screen_width = 1024;
    second.screen_height = 768;

    let found = manager.find_scheme_for_resolution(1024, 768);
    assert!(found.is_some());
    assert_eq!(found.unwrap().get_name(), "firstmatch");
}

#[test]
fn test_control_bar_scheme_manager_resolution_matching() {
    let mut manager = ControlBarSchemeManager::new();

    // Add schemes for different resolutions
    let scheme1 = manager.new_control_bar_scheme("1024x768".to_string());
    scheme1.screen_width = 1024;
    scheme1.screen_height = 768;

    let scheme2 = manager.new_control_bar_scheme("1280x720".to_string());
    scheme2.screen_width = 1280;
    scheme2.screen_height = 720;

    // Test exact match
    let found = manager.find_scheme_for_resolution(1024, 768);
    assert!(found.is_some());
    assert_eq!(found.unwrap().get_name(), "1024x768");

    // Test no exact match (should find closest aspect ratio)
    let found = manager.find_scheme_for_resolution(1920, 1080);
    assert!(found.is_some());
    // 1920/1080 = 1.77, 1280/720 = 1.77, 1024/768 = 1.33
    // So 1280x720 should be closer
    assert_eq!(found.unwrap().get_name(), "1280x720");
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
    assert_eq!(scheme.queue_button_image, "SCBigButton");
    assert_eq!(scheme.options_button_enable, "SAOptions");
    assert_eq!(scheme.options_button_hightlited, "SAOptionsH");
    assert_eq!(scheme.idle_worker_button_enable, "SAWorker");
    assert_eq!(scheme.general_button_enable, "SAGeneral");
    assert_eq!(scheme.exp_bar_foreground_image, "SAExpBar");
    assert_eq!((scheme.options_ul.x, scheme.options_ul.y), (184, 490));
    assert_eq!((scheme.options_lr.x, scheme.options_lr.y), (220, 514));
    assert_eq!((scheme.general_ul.x, scheme.general_ul.y), (719, 432));
    assert_eq!((scheme.general_lr.x, scheme.general_lr.y), (799, 463));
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
                manager.find_scheme("CustomAmerica").unwrap().side,
                "America"
            );
            assert_eq!(
                manager.find_scheme("QuotedObserver").unwrap().side,
                "Observer"
            );
            assert_eq!(manager.find_scheme("ClearedSide").unwrap().side, "");
        }
        {
            let mut manager = manager_handle.write();
            let overwritten = manager.new_control_bar_scheme("CustomAmerica".to_string());
            assert_eq!(overwritten.side, "");
        }
    });
}

#[test]
fn set_active_scheme_for_side_prefers_side_field_and_highest_creation_res() {
    let mut manager = ControlBarSchemeManager::new();

    let low = manager.new_control_bar_scheme("CustomLow".to_string());
    low.side = "America".to_string();
    low.screen_creation_res = ICoord2D { x: 800, y: 600 };

    let high_first = manager.new_control_bar_scheme("CustomHighFirst".to_string());
    high_first.side = "AMERICA".to_string();
    high_first.screen_creation_res = ICoord2D { x: 1024, y: 768 };

    let high_second = manager.new_control_bar_scheme("CustomHighSecond".to_string());
    high_second.side = "america".to_string();
    high_second.screen_creation_res = ICoord2D { x: 1024, y: 768 };

    // Even a legacy-named scheme with empty side must not beat an explicit side match.
    let legacy = manager.new_control_bar_scheme("America8x6".to_string());
    legacy.screen_creation_res = ICoord2D { x: 1600, y: 1200 };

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
    obs_small.side = "Observer".to_string();
    obs_small.screen_creation_res = ICoord2D { x: 800, y: 600 };

    let obs_large = manager.new_control_bar_scheme("ObsLarge".to_string());
    obs_large.side = "observer".to_string();
    obs_large.screen_creation_res = ICoord2D { x: 1280, y: 1024 };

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
    wrong_side.side = "China".to_string();

    let subfaction = manager.new_control_bar_scheme("AmericaSW".to_string());
    subfaction.side = "AmericaSuperWeaponGeneral".to_string();

    assert!(manager.set_active_scheme_for_side("America").is_err());
    assert!(manager.get_active_scheme().is_none());

    // Legacy schemes with empty side still resolve via prefix in scheme_order, then <side>8x6.
    let prefix_first = manager.new_control_bar_scheme("GLACustomA".to_string());
    prefix_first.side = String::new();
    let prefix_second = manager.new_control_bar_scheme("GLACustomB".to_string());
    prefix_second.side = String::new();

    assert!(manager.set_active_scheme_for_side("GLA").is_ok());
    assert_eq!(
        manager.get_active_scheme().unwrap().get_name(),
        "glacustoma"
    );

    let exact_legacy = manager.new_control_bar_scheme("GLA8x6".to_string());
    exact_legacy.side = String::new();

    assert!(manager.set_active_scheme_for_side("GLA").is_ok());
    assert_eq!(manager.get_active_scheme().unwrap().get_name(), "gla8x6");
}

#[test]
fn set_active_scheme_for_side_falls_back_to_default_scheme() {
    let mut manager = ControlBarSchemeManager::new();

    let _default = manager.new_control_bar_scheme("Default".to_string());
    let china = manager.new_control_bar_scheme("China8x6".to_string());
    china.side = "China".to_string();
    let gla = manager.new_control_bar_scheme("GLACustom".to_string());
    gla.side = String::new();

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

#[test]
fn set_active_scheme_for_side_with_size_matches_small_suffix_and_fallbacks() {
    let mut manager = ControlBarSchemeManager::new();

    let america_full = manager.new_control_bar_scheme("AmericaFull".to_string());
    america_full.side = "America".to_string();
    america_full.screen_creation_res = ICoord2D { x: 1024, y: 768 };

    let small_low = manager.new_control_bar_scheme("AmericaSmallLow".to_string());
    small_low.side = "AmericaSmall".to_string();
    small_low.screen_creation_res = ICoord2D { x: 800, y: 600 };

    let small_high = manager.new_control_bar_scheme("AmericaSmallHigh".to_string());
    small_high.side = "americasmall".to_string();
    small_high.screen_creation_res = ICoord2D { x: 1280, y: 1024 };

    let small_tie = manager.new_control_bar_scheme("AmericaSmallTie".to_string());
    small_tie.side = "AMERICASMALL".to_string();
    small_tie.screen_creation_res = ICoord2D { x: 1280, y: 1024 };

    let observer = manager.new_control_bar_scheme("ObserverFull".to_string());
    observer.side = "Observer".to_string();
    observer.screen_creation_res = ICoord2D { x: 800, y: 600 };

    let small_only = manager.new_control_bar_scheme("OnlySmall".to_string());
    small_only.side = "Small".to_string();
    small_only.screen_creation_res = ICoord2D { x: 800, y: 600 };

    let default = manager.new_control_bar_scheme("Default".to_string());
    default.side = "Default".to_string();
    default.screen_creation_res = ICoord2D { x: 800, y: 600 };

    assert_eq!(
        manager.set_active_scheme_for_side_with_size("America", true),
        Ok(())
    );
    assert_eq!(
        manager.get_active_scheme().map(ControlBarScheme::get_name),
        Some("americasmallhigh")
    );

    assert_eq!(
        manager.set_active_scheme_for_side_with_size("America", false),
        Ok(())
    );
    assert_eq!(
        manager.get_active_scheme().map(ControlBarScheme::get_name),
        Some("americafull")
    );

    assert_eq!(
        manager.set_active_scheme_for_side_with_size("China", true),
        Ok(())
    );
    assert_eq!(
        manager.get_active_scheme().map(ControlBarScheme::get_name),
        Some("default")
    );

    // C++ ControlBarScheme.cpp:1085-1091 returns early on exact case-sensitive side match.
    assert_eq!(
        manager.set_active_scheme("AmericaSmallLow".to_string()),
        Ok(())
    );
    assert_eq!(
        manager.set_active_scheme_for_side_with_size("America", true),
        Ok(())
    );
    assert_eq!(
        manager.get_active_scheme().map(ControlBarScheme::get_name),
        Some("americasmalllow")
    );

    assert_eq!(
        manager.set_active_scheme_for_side_with_size("", false),
        Ok(())
    );
    assert_eq!(
        manager.get_active_scheme().map(ControlBarScheme::get_name),
        Some("observerfull")
    );

    // C++ ControlBarScheme.cpp:1082-1095 concatenates "Small" before checking isEmpty().
    assert_eq!(
        manager.set_active_scheme_for_side_with_size("", true),
        Ok(())
    );
    assert_eq!(
        manager.get_active_scheme().map(ControlBarScheme::get_name),
        Some("onlysmall")
    );

    assert!(manager.remove_scheme("Default").is_some());
    assert_eq!(
        manager.set_active_scheme_for_side_with_size("China", true),
        Err("No scheme for side")
    );
    assert!(manager.get_active_scheme().is_none());
}

#[test]
fn parse_anim_type_matches_cpp_lookup_table() {
    assert_eq!(AnimType::SlideRight as i32, 0);
    assert_eq!(parse_anim_type("SLIDE_RIGHT"), Some(AnimType::SlideRight));
    assert_eq!(parse_anim_type("slide_right"), Some(AnimType::SlideRight));
    assert_eq!(
        parse_anim_type("  Slide_Right  "),
        Some(AnimType::SlideRight)
    );
    assert_eq!(parse_anim_type("SLIDE_LEFT"), None);
    assert_eq!(parse_anim_type(""), None);
}

#[test]
fn duration_frames_from_ms_rounds_up_at_30_fps() {
    assert_eq!(duration_frames_from_ms(0), 0);
    assert_eq!(duration_frames_from_ms(1), 1);
    assert_eq!(duration_frames_from_ms(33), 1);
    assert_eq!(duration_frames_from_ms(34), 2);
    assert_eq!(duration_frames_from_ms(250), 8);
    assert_eq!(duration_frames_from_ms(500), 15);
    assert_eq!(duration_frames_from_ms(1000), 30);
}

#[test]
fn slide_right_progress_matches_cpp_anim_slide_right() {
    let final_pos = ICoord2D { x: 110, y: 99 };

    // Zero duration is a no-op.
    assert_eq!(
        slide_right_progress(
            ICoord2D { x: 10, y: 25 },
            ICoord2D { x: 5, y: 6 },
            final_pos,
            0,
            0,
        ),
        (ICoord2D { x: 10, y: 25 }, ICoord2D { x: 5, y: 6 }, 0)
    );

    // Frame 0 captures start_pos, interpolates x, and leaves y untouched.
    let (pos, start, frame) = slide_right_progress(
        ICoord2D { x: 10, y: 25 },
        ICoord2D { x: 0, y: 0 },
        final_pos,
        0,
        4,
    );
    assert_eq!(pos, ICoord2D { x: 35, y: 25 });
    assert_eq!(start, ICoord2D { x: 10, y: 25 });
    assert_eq!(frame, 1);

    let (pos, start, frame) = slide_right_progress(pos, start, final_pos, frame, 4);
    assert_eq!(
        (pos, start, frame),
        (ICoord2D { x: 60, y: 25 }, ICoord2D { x: 10, y: 25 }, 2)
    );

    let (pos, start, frame) = slide_right_progress(pos, start, final_pos, frame, 4);
    assert_eq!(
        (pos, start, frame),
        (ICoord2D { x: 85, y: 25 }, ICoord2D { x: 10, y: 25 }, 3)
    );

    let (pos, start, frame) = slide_right_progress(pos, start, final_pos, frame, 4);
    assert_eq!(
        (pos, start, frame),
        (ICoord2D { x: 110, y: 25 }, ICoord2D { x: 10, y: 25 }, 4)
    );

    // Wrap step restores both x and y to start_pos and resets frame to 0.
    assert_eq!(
        slide_right_progress(ICoord2D { x: pos.x, y: 40 }, start, final_pos, frame, 4),
        (ICoord2D { x: 10, y: 25 }, ICoord2D { x: 10, y: 25 }, 0)
    );

    // Integer division truncates toward zero.
    let (pos, start, frame) = slide_right_progress(
        ICoord2D { x: 0, y: 10 },
        ICoord2D { x: 0, y: 0 },
        ICoord2D { x: 10, y: 10 },
        0,
        3,
    );
    assert_eq!((pos, frame), (ICoord2D { x: 3, y: 10 }, 1));
    let (pos, _start, frame) =
        slide_right_progress(pos, start, ICoord2D { x: 10, y: 10 }, frame, 3);
    assert_eq!((pos, frame), (ICoord2D { x: 6, y: 10 }, 2));

    // Negative delta avoids unsigned wraparound.
    let (pos, start, frame) = slide_right_progress(
        ICoord2D { x: 100, y: 10 },
        ICoord2D { x: 0, y: 0 },
        ICoord2D { x: 0, y: 10 },
        0,
        4,
    );
    assert_eq!(
        (pos, start, frame),
        (ICoord2D { x: 75, y: 10 }, ICoord2D { x: 100, y: 10 }, 1)
    );
}
