// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_bit_string() {
        crate::test_support::ensure_ambient_host();
        let mut bits: u32 = 0;
        parse_bit_string("ENABLED+HIDDEN", &mut bits, WINDOW_STATUS_NAMES);
        assert_ne!(bits & (1 << 3), 0); // ENABLED
        assert_ne!(bits & (1 << 4), 0); // HIDDEN
    }

    #[test]
    fn test_parse_bit_string_null() {
        crate::test_support::ensure_ambient_host();
        let mut bits: u32 = 0xFFFF;
        parse_bit_string("NULL", &mut bits, WINDOW_STATUS_NAMES);
        assert_eq!(bits, 0xFFFF); // NULL should not change bits
    }

    #[test]
    fn test_scan_helpers() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(scan_bool("1"), Some(true));
        assert_eq!(scan_bool("0"), Some(false));
        assert_eq!(scan_int("42"), Some(42));
        assert_eq!(scan_unsigned_int("100"), Some(100u32));
        assert_eq!(scan_short("-10"), Some(-10i16));
    }

    #[test]
    fn test_script_action_parse_show_window() {
        crate::test_support::ensure_ambient_host();
        let action = ScriptAction::parse_from_ini("ShowWindow", r#""MyWindow""#).unwrap();
        assert_eq!(action, ScriptAction::ShowWindow("MyWindow".to_string()));
    }

    #[test]
    fn test_script_action_parse_hide_window() {
        crate::test_support::ensure_ambient_host();
        let action = ScriptAction::parse_from_ini("HideWindow", r#""MyWindow""#).unwrap();
        assert_eq!(action, ScriptAction::HideWindow("MyWindow".to_string()));
    }

    #[test]
    fn test_script_action_parse_animate_window() {
        crate::test_support::ensure_ambient_host();
        let action =
            ScriptAction::parse_from_ini("AnimateWindow", r#""MyWindow", "FadeIn""#).unwrap();
        assert_eq!(
            action,
            ScriptAction::AnimateWindow {
                window_name: "MyWindow".to_string(),
                animation_type: "FadeIn".to_string(),
            }
        );
    }

    #[test]
    fn test_script_action_parse_fade_window() {
        crate::test_support::ensure_ambient_host();
        let action = ScriptAction::parse_from_ini("FadeWindow", r#""MyWindow", 500"#).unwrap();
        assert_eq!(
            action,
            ScriptAction::FadeWindow {
                window_name: "MyWindow".to_string(),
                duration_ms: 500,
            }
        );
    }

    #[test]
    fn test_script_action_parse_set_window_text() {
        crate::test_support::ensure_ambient_host();
        let action =
            ScriptAction::parse_from_ini("SetWindowText", r#""MyWindow", "Hello""#).unwrap();
        assert_eq!(
            action,
            ScriptAction::SetWindowText {
                window_name: "MyWindow".to_string(),
                text: "Hello".to_string(),
            }
        );
    }

    #[test]
    fn test_script_action_parse_play_sound() {
        crate::test_support::ensure_ambient_host();
        let action = ScriptAction::parse_from_ini("PlaySound", r#""ButtonSound""#).unwrap();
        assert_eq!(action, ScriptAction::PlaySound("ButtonSound".to_string()));
    }

    #[test]
    fn test_script_action_parse_run_process_animate_window() {
        crate::test_support::ensure_ambient_host();
        let action =
            ScriptAction::parse_from_ini("RunProcessAnimateWindow", r#""MyWindow", "SlideIn""#)
                .unwrap();
        assert_eq!(
            action,
            ScriptAction::RunProcessAnimateWindow {
                window_name: "MyWindow".to_string(),
                process_name: "SlideIn".to_string(),
            }
        );
    }

    #[test]
    fn test_script_action_parse_unknown() {
        crate::test_support::ensure_ambient_host();
        assert!(ScriptAction::parse_from_ini("UnknownAction", "value").is_none());
    }

    #[test]
    fn test_callback_registry() {
        crate::test_support::ensure_ambient_host();
        let mut registry = ScriptCallbackRegistry::new();
        let called = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let called_clone = called.clone();
        registry.register_layout_init("TestInit", move |_layout, effects| {
            called_clone.store(true, std::sync::atomic::Ordering::Relaxed);
        });

        let cb = registry.get_layout_init("TestInit").unwrap();
        let layout = WindowLayout::new("test".to_string());
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            cb(&layout, effects);
        });
        assert!(called.load(std::sync::atomic::Ordering::Relaxed));

        assert!(registry.get_layout_init("None").is_none());
        assert!(registry.get_layout_init("[None]").is_none());
    }

    #[test]
    fn test_callback_registry_win_system() {
        crate::test_support::ensure_ambient_host();
        use crate::gui::game_window::WindowMsgHandled;
        let mut registry = ScriptCallbackRegistry::new();
        registry.register_win_system("TestSystem", |_win, _msg, _d1, _d2| {
            WindowMsgHandled::Ignored
        });
        let cb = registry.get_win_system("TestSystem").unwrap();
        let _ = cb;
        assert!(registry.get_win_system("Nonexistent").is_none());
    }

    #[cfg(not(feature = "online_ui"))]
    #[test]
    fn deferred_online_callbacks_remain_registered_and_fail_closed() {
        crate::test_support::ensure_ambient_host();
        let mut registry = ScriptCallbackRegistry::new();
        registry.populate_defaults();

        // The .wnd lexicon must still resolve these names in the supported
        // offline build, even though their transport-dependent bodies are
        // deliberately no-ops until the network milestone lands.
        for name in [
            "WOLLoginMenuSystem",
            "WOLGameSetupMenuSystem",
            "WOLBuddyOverlaySystem",
            "GameSpyPlayerInfoOverlaySystem",
            "PopupHostGameSystem",
        ] {
            assert!(registry.get_win_system(name).is_some(), "missing {name}");
        }
        for name in [
            "WOLLoginMenuInit",
            "WOLGameSetupMenuInit",
            "WOLBuddyOverlayInit",
            "GameSpyPlayerInfoOverlayInit",
            "PopupHostGameInit",
        ] {
            assert!(registry.get_layout_init(name).is_some(), "missing {name}");
        }
    }

    /// C++ FunctionLexicon.cpp gameWinSystemTable WOL block order
    /// (lines 91-106) plus the immediately following popup names.
    #[cfg(feature = "online_ui")]
    const ONLINE_SYSTEM_NAMES: &[&str] = &[
        "WOLLadderScreenSystem",
        "WOLLoginMenuSystem",
        "WOLLocaleSelectSystem",
        "WOLLobbyMenuSystem",
        "WOLGameSetupMenuSystem",
        "WOLMapSelectMenuSystem",
        "WOLBuddyOverlaySystem",
        "WOLBuddyOverlayRCMenuSystem",
        "RCGameDetailsMenuSystem",
        "GameSpyPlayerInfoOverlaySystem",
        "WOLMessageWindowSystem",
        "WOLQuickMatchMenuSystem",
        "WOLWelcomeMenuSystem",
        "WOLStatusMenuSystem",
        "WOLQMScoreScreenSystem",
        "WOLCustomScoreScreenSystem",
        "NetworkDirectConnectSystem",
        "PopupHostGameSystem",
        "PopupJoinGameSystem",
        "PopupLadderSelectSystem",
    ];

    #[cfg(feature = "online_ui")]
    #[test]
    fn online_ui_binds_concrete_wol_gamespy_callbacks_in_lexicon_order() {
        crate::test_support::ensure_ambient_host();
        let mut registry = ScriptCallbackRegistry::new();
        registry.populate_defaults();

        for name in ONLINE_SYSTEM_NAMES {
            assert!(
                registry.get_win_system(name).is_some(),
                "missing online system {name}"
            );
        }
        for name in [
            "WOLLoginMenuInit",
            "WOLWelcomeMenuInit",
            "WOLLobbyMenuInit",
            "WOLGameSetupMenuInit",
            "WOLBuddyOverlayInit",
            "GameSpyPlayerInfoOverlayInit",
            "PopupHostGameInit",
        ] {
            assert!(registry.get_layout_init(name).is_some(), "missing {name}");
        }

        let mut win = GameWindow::new();
        let login = registry.get_win_system("WOLLoginMenuSystem").unwrap();
        assert_eq!(
            login(&win, WindowMessage::Create, 0, 0),
            WindowMsgHandled::Handled
        );
        assert_eq!(
            login(&win, WindowMessage::User(1), 0, 0),
            WindowMsgHandled::Ignored
        );
    }

    #[test]
    fn create_system_callback_survives_registry_replace() {
        crate::test_support::ensure_ambient_host();
        use std::sync::atomic::{AtomicUsize, Ordering};

        let mut registry = ScriptCallbackRegistry::new();
        let hits = std::sync::Arc::new(AtomicUsize::new(0));
        let hits_for_cb = hits.clone();
        registry.register_win_system("OwnedSystem", move |_win, _msg, _d1, _d2| {
            hits_for_cb.fetch_add(1, Ordering::Relaxed);
            WindowMsgHandled::Handled
        });

        let created = registry.create_system_callback("OwnedSystem").unwrap();

        // Replacing the lexicon entry must not invalidate already-resolved
        // callbacks (C++ function pointers stay valid).
        registry.register_win_system("OwnedSystem", |_win, _msg, _d1, _d2| {
            WindowMsgHandled::Ignored
        });

        let mut win = GameWindow::new();
        assert_eq!(
            crate::gui::game_window::WindowEventEffects::with_standalone(|effects| created(&mut win, WindowMessage::Create, 0, 0, effects)),
            WindowMsgHandled::Handled
        );
        assert_eq!(hits.load(Ordering::Relaxed), 1);

        let replacement = registry.create_system_callback("OwnedSystem").unwrap();
        assert_eq!(
            crate::gui::game_window::WindowEventEffects::with_standalone(|effects| replacement(&mut win, WindowMessage::Create, 0, 0, effects)),
            WindowMsgHandled::Ignored
        );
        assert_eq!(hits.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn create_input_callback_survives_registry_drop() {
        crate::test_support::ensure_ambient_host();
        use std::sync::atomic::{AtomicUsize, Ordering};

        let hits = std::sync::Arc::new(AtomicUsize::new(0));
        let created = {
            let mut registry = ScriptCallbackRegistry::new();
            let hits_for_cb = hits.clone();
            registry.register_win_input("OwnedInput", move |_win, _msg, _d1, _d2| {
                hits_for_cb.fetch_add(1, Ordering::Relaxed);
                WindowMsgHandled::Handled
            });
            registry.create_input_callback("OwnedInput").unwrap()
            // registry dropped here
        };

        let mut win = GameWindow::new();
        assert_eq!(
            crate::gui::game_window::WindowEventEffects::with_standalone(|effects| created(&mut win, WindowMessage::LeftDown, 0, 0, effects)),
            WindowMsgHandled::Handled
        );
        assert_eq!(hits.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn create_tooltip_and_draw_callbacks_survive_registry_replace() {
        crate::test_support::ensure_ambient_host();
        use std::sync::atomic::{AtomicUsize, Ordering};

        let mut registry = ScriptCallbackRegistry::new();
        let tooltip_hits = std::sync::Arc::new(AtomicUsize::new(0));
        let draw_hits = std::sync::Arc::new(AtomicUsize::new(0));
        let tooltip_for_cb = tooltip_hits.clone();
        let draw_for_cb = draw_hits.clone();

        registry.register_win_tooltip("OwnedTooltip", move |_win, time, _mouse| {
            tooltip_for_cb.fetch_add(time as usize, Ordering::Relaxed);
        });
        registry.register_win_draw("OwnedDraw", move |_win, _inst, _draw_context| {
            draw_for_cb.fetch_add(1, Ordering::Relaxed);
        });

        let tooltip = registry.create_tooltip_callback("OwnedTooltip").unwrap();
        let draw = registry.create_draw_callback("OwnedDraw").unwrap();

        registry.register_win_tooltip("OwnedTooltip", |_win, _time, _mouse| {});
        registry.register_win_draw("OwnedDraw", |_win, _inst, _draw_context| {});

        let mut win = GameWindow::new();
        let inst = WindowInstanceData::default();
        tooltip(&win, 7, &mut crate::input::Mouse::new());
        { let mut __dc = crate::gui::window_draw_context::WindowDrawContext::new(None, Default::default()); draw(&win, &inst, &mut __dc); }
        assert_eq!(tooltip_hits.load(Ordering::Relaxed), 7);
        assert_eq!(draw_hits.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn main_menu_callbacks_are_wired_to_registry() {
        crate::test_support::ensure_ambient_host();
        let mut registry = ScriptCallbackRegistry::new();
        registry.populate_defaults();

        assert!(registry.get_win_system("MainMenuSystem").is_some());
        assert!(registry.get_win_input("MainMenuInput").is_some());
        assert!(registry.get_layout_init("MainMenuInit").is_some());
        assert!(registry.get_layout_update("MainMenuUpdate").is_some());
        assert!(registry.get_layout_shutdown("MainMenuShutdown").is_some());
    }

    #[test]
    fn ime_draw_callbacks_are_wired_with_instance_data() {
        crate::test_support::ensure_ambient_host();
        let mut registry = ScriptCallbackRegistry::new();
        registry.populate_defaults();

        assert!(registry.get_win_draw("IMECandidateMainDraw").is_some());
        assert!(registry.get_win_draw("IMECandidateTextAreaDraw").is_some());
        assert!(
            registry
                .create_draw_callback("IMECandidateMainDraw")
                .is_some()
        );
        assert!(
            registry
                .create_draw_callback("IMECandidateTextAreaDraw")
                .is_some()
        );
    }

    #[test]
    fn menu_callback_trait_adapters_are_wired_to_registry() {
        crate::test_support::ensure_ambient_host();
        let mut registry = ScriptCallbackRegistry::new();
        registry.populate_defaults();

        for name in [
            "SinglePlayerMenu",
            "OptionsMenu",
            "MapSelectMenu",
            "CreditsMenu",
            "LanLobbyMenu",
        ] {
            assert!(registry.get_win_system(&format!("{name}System")).is_some());
            assert!(registry.get_win_input(&format!("{name}Input")).is_some());
            assert!(registry.get_layout_init(&format!("{name}Init")).is_some());
            assert!(
                registry
                    .get_layout_update(&format!("{name}Update"))
                    .is_some()
            );
            assert!(
                registry
                    .get_layout_shutdown(&format!("{name}Shutdown"))
                    .is_some()
            );
        }
    }

    #[test]
    fn singleton_callback_adapters_are_wired_to_registry() {
        crate::test_support::ensure_ambient_host();
        let mut registry = ScriptCallbackRegistry::new();
        registry.populate_defaults();

        for name in [
            "MessageBoxSystem",
            "QuitMessageBoxSystem",
            "ExtendedMessageBoxSystem",
            "ControlBarSystem",
            "ControlBarObserverSystem",
            "InGameChatSystem",
            "DisconnectControlSystem",
            "EstablishConnectionsControlSystem",
            "DiplomacySystem",
            "IdleWorkerSystem",
        ] {
            assert!(registry.get_win_system(name).is_some());
        }

        for name in [
            "ControlBarInput",
            "InGameChatInput",
            "DisconnectControlInput",
            "EstablishConnectionsControlInput",
            "DiplomacyInput",
            "LeftHUDInput",
        ] {
            assert!(registry.get_win_input(name).is_some());
        }
    }

    #[test]
    fn main_menu_adapter_uses_legacy_gadget_message_ids() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(legacy_main_menu_message(WindowMessage::Create), 1);
        assert_eq!(legacy_main_menu_message(WindowMessage::InputFocus), 23);
        assert_eq!(
            legacy_main_menu_message(WindowMessage::GadgetMouseEntering),
            16390
        );
        assert_eq!(
            legacy_main_menu_message(WindowMessage::GadgetMouseLeaving),
            16391
        );
        assert_eq!(
            legacy_main_menu_message(WindowMessage::GadgetSelected),
            16392
        );
    }

    #[test]
    fn test_window_defaults_reset() {
        crate::test_support::ensure_ambient_host();
        let mut defaults = WindowDefaults::default();
        defaults.text_color = 0xFF0000;
        let reset = WindowDefaults::reset();
        assert_eq!(reset.text_color, 0);
    }

    #[test]
    fn test_window_defaults_set_color() {
        crate::test_support::ensure_ambient_host();
        let mut defaults = WindowDefaults::default();
        defaults.set_color("ENABLEDCOLOR", 0x11223344);
        assert_eq!(defaults.enabled_color, 0x11223344);
        defaults.set_color("TEXTCOLOR", 0xAABBCCDD);
        assert_eq!(defaults.text_color, 0xAABBCCDD);
    }

    #[test]
    fn test_script_block_parse() {
        crate::test_support::ensure_ambient_host();
        let entries = vec![
            ("ScriptName".to_string(), "\"TestBlock\"".to_string()),
            ("ShowWindow".to_string(), "\"Win1\"".to_string()),
            ("HideWindow".to_string(), "\"Win2\"".to_string()),
        ];
        let block = ScriptBlock::parse_from_ini(&entries).unwrap();
        assert_eq!(block.name, "TestBlock");
        assert_eq!(block.actions.len(), 2);
        assert_eq!(
            block.actions[0],
            ScriptAction::ShowWindow("Win1".to_string())
        );
        assert_eq!(
            block.actions[1],
            ScriptAction::HideWindow("Win2".to_string())
        );
    }

    #[test]
    fn test_script_block_empty_name_returns_none() {
        crate::test_support::ensure_ambient_host();
        let entries: Vec<(String, String)> =
            vec![("ShowWindow".to_string(), "\"Win1\"".to_string())];
        assert!(ScriptBlock::parse_from_ini(&entries).is_none());
    }

    #[test]
    fn test_script_engine_execute_script_block() {
        crate::test_support::ensure_ambient_host();
        let mut engine = WindowScriptEngine::new();
        let block = ScriptBlock {
            name: "TestScript".to_string(),
            actions: vec![
                ScriptAction::ShowWindow("Win1".to_string()),
                ScriptAction::PlaySound("Click".to_string()),
            ],
        };
        engine.register_script_block(block);

        let actions = engine.execute_script_block("TestScript");
        assert_eq!(actions.len(), 2);

        let missing = engine.execute_script_block("NoSuchScript");
        assert!(missing.is_empty());
    }

    #[test]
    fn test_script_engine_apply_defaults() {
        crate::test_support::ensure_ambient_host();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("DefaultText.wnd");
        std::fs::write(
            &path,
            concat!(
                "TEXTCOLOR=187 204 221 170;\n",
                "FONT=NAME:\"Arial\", SIZE:12, BOLD:0;\n",
                "WINDOW\nWINDOWTYPE=USER;\nNAME=\"DefaultText\";\n",
                "SCREENRECT=0 0 100 100;\nEND\n",
            ),
        )
        .unwrap();
        let engine = WindowScriptEngine::new();
        let parsed = engine.load_window_layout(&path).unwrap();
        assert_eq!(parsed.windows.len(), 1);
        let def = &parsed.windows[0];
        assert_eq!(def.enabled_text.color, 0xAABBCCDD);
        assert_eq!(def.disabled_text.color, 0xAABBCCDD);
        assert_eq!(def.hilite_text.color, 0xAABBCCDD);
        assert_eq!(def.enabled_text.border_color, 0xAABBCCDD);
        assert_eq!(def.disabled_text.border_color, 0xAABBCCDD);
        assert_eq!(def.hilite_text.border_color, 0xAABBCCDD);

        let mut manager = super::super::window_manager::WindowManager::new();
        let info = manager
            .test_create_windows_from_script(path.to_str().unwrap())
            .unwrap();
        let window = info.windows[0].borrow();
        let data = window.instance_data();
        assert_eq!(data.enabled_text.color, 0xAABBCCDD);
        assert_eq!(data.disabled_text.color, 0xAABBCCDD);
        assert_eq!(data.hilite_text.color, 0xAABBCCDD);
        assert!(data.font.is_some());
        let font = data.font.as_ref().unwrap();
        assert_eq!(font.name, "Arial");
        assert_eq!(font.size, 12);
        assert!(!font.bold);
    }

    #[test]
    fn test_script_engine_apply_defaults_respects_explicit() {
        crate::test_support::ensure_ambient_host();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ExplicitText.wnd");
        std::fs::write(
            &path,
            concat!(
                "TEXTCOLOR=17 17 17 17;\n",
                "FONT=NAME:\"Arial\", SIZE:12, BOLD:0;\n",
                "WINDOW\nWINDOWTYPE=USER;\nNAME=\"ExplicitText\";\n",
                "SCREENRECT=0 0 100 100;\n",
                "TEXTCOLOR=ENABLED:0 0 0 255, ENABLEDBORDER:255 255 255 0, ",
                "DISABLED:17 17 17 17, DISABLEDBORDER:0 0 0 0, ",
                "HILITE:0 0 0 0, HILITEBORDER:255 255 255 0;\n",
                "FONT=NAME:\"Courier\", SIZE:18, BOLD:1;\nEND\n",
            ),
        )
        .unwrap();
        let engine = WindowScriptEngine::new();
        let parsed = engine.load_window_layout(&path).unwrap();
        let def = &parsed.windows[0];
        // Explicit packed zero and transparent white are real authored colors.
        assert_eq!(def.enabled_text.color, 0xFF000000);
        assert_eq!(def.disabled_text.color, 0x11111111);
        assert_eq!(def.hilite_text.color, 0);
        assert_eq!(
            def.enabled_text.border_color,
            super::super::game_window::WIN_COLOR_UNDEFINED
        );
        assert_eq!(def.disabled_text.border_color, 0);
        assert_eq!(
            def.hilite_text.border_color,
            super::super::game_window::WIN_COLOR_UNDEFINED
        );

        let mut manager = super::super::window_manager::WindowManager::new();
        let info = manager
            .test_create_windows_from_script(path.to_str().unwrap())
            .unwrap();
        let window = info.windows[0].borrow();
        let data = window.instance_data();
        assert_eq!(data.enabled_text.color, 0xFF000000);
        assert_eq!(data.disabled_text.color, 0x11111111);
        assert_eq!(data.hilite_text.color, 0);
        assert_eq!(
            data.enabled_text.border_color,
            super::super::game_window::WIN_COLOR_UNDEFINED
        );
        assert_eq!(data.disabled_text.border_color, 0);
        assert_eq!(
            data.hilite_text.border_color,
            super::super::game_window::WIN_COLOR_UNDEFINED
        );
        let font = data.font.as_ref().unwrap();
        assert_eq!(font.name, "Courier");
        assert_eq!(font.size, 18);
        assert!(font.bold);
    }

    #[test]
    fn test_engine_apply_default_color() {
        crate::test_support::ensure_ambient_host();
        let mut engine = WindowScriptEngine::new();
        engine.apply_default_color("TEXTCOLOR", "255 128 64 255");
        assert_ne!(engine.defaults.text_color, 0);
        // Reconstruct: R=255 G=128 B=64 A=255
        let expected = pack_color([255, 128, 64, 255]);
        assert_eq!(engine.defaults.text_color, expected);
    }

    #[test]
    fn test_engine_apply_default_color_transparent() {
        crate::test_support::ensure_ambient_host();
        let mut engine = WindowScriptEngine::new();
        engine.apply_default_color("TEXTCOLOR", "TRANSPARENT");
        assert_eq!(
            engine.defaults.text_color,
            super::super::game_window::WIN_COLOR_UNDEFINED
        );
    }

    #[test]
    fn test_split_csv() {
        crate::test_support::ensure_ambient_host();
        let parts = split_csv(r#""Win1", "AnimType""#);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0], r#""Win1""#);
        assert_eq!(parts[1], r#""AnimType""#);
    }

    #[test]
    fn test_unquote() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(unquote(r#""hello""#), "hello");
        assert_eq!(unquote("hello"), "hello");
        assert_eq!(unquote(r#"""#), "");
    }
}
