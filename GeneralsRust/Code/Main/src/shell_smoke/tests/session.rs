use super::*;

fn assert_core(r: &ShellSmokeResult) {
    assert!(r.host_constructed, "host only after apply: {}", r.detail);
    assert!(r.skirmish_config_ok, "{}", r.detail);
    assert!(r.menu_config_ok, "{}", r.detail);
    assert!(r.frames_ok, "{}", r.detail);
    assert!(r.hud_selection_ok, "HUD selection residual: {}", r.detail);
    assert!(r.presentation_ok, "published simulation frame: {}", r.detail);

    assert!(
        r.selection_consumers_ok,
        "multi-consumer selection panel residual: {}",
        r.detail
    );
    assert!(
        r.screen_skirmish_ok,
        "shell→InGame screen residual: {}",
        r.detail
    );
    let expected = match (r.map_loaded, cfg!(feature = "game_client")) {
        (false, _) => ControlBarSelection::NoSelection,
        (true, true) => ControlBarSelection::Healthy,
        (true, false) => ControlBarSelection::Unavailable,
    };
    assert_eq!(r.control_bar_selection, expected, "{}", r.detail);
    if expected == ControlBarSelection::Unavailable {
        assert!(!r.session_ok, "missing client must not certify the shell");
        assert_eq!(r.status, "partial", "{}", r.detail);
    } else {
        assert!(r.session_ok, "{}", r.detail);
        assert_eq!(r.status, "success", "{}", r.detail);
    }
    assert_eq!(
        r.session_ok,
        r.status == "success",
        "session_ok must track success without overclaiming playable_claim"
    );
}

#[test]
fn skirmish_session_advances_and_updates_presentation_consumers() {
    let result = run_shell_smoke(10).unwrap();
    assert_eq!(result.frames_advanced, 10, "{}", result.detail);
    assert_core(&result);
}
