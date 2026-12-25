// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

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
