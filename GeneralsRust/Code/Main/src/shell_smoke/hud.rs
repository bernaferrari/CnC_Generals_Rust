//! HUD / multi-consumer selection residual honesty.

#![allow(unused_imports)]

use super::ControlBarSelection;
use super::host::HostSession;
use super::imports::*;

pub(super) fn evaluate_selection(host: &HostSession, logic: &GameLogic) -> (bool, bool, ControlBarSelection) {
    let select_id = host.select_id;
    let hud = &host.hud;
    let pres = &host.pres;
    let ui_state = &host.ui_state;
    let rts = &host.rts;
    let command_panel = &host.command_panel;
    let map_loaded = host.map_loaded;
    let skirmish_config_ok = host.skirmish_config_ok;
    // HUD + multi-consumer selection panel health from presentation after dual-tick.
    if let Some(id) = select_id {
        let infos = hud.selected_unit_infos();
        let snap_infos = pres.selected_unit_display_infos();
        let hud_hit = infos.iter().any(|u| {
            u.object_id == id && u.health_current > 0.0 && u.health_maximum >= u.health_current
        });
        let snap_hit = snap_infos
            .iter()
            .any(|u| u.object_id == id && u.health_current > 0.0);
        let ids_ok = hud.selected_unit_ids().contains(&id);
        let minimap_ok = !pres.hud_minimap_units().is_empty() || !map_loaded;
        let panel = hud.selection_panel();
        let panel_ok =
            panel.visible && panel.has_positive_health() && panel.primary_object_id == Some(id);
        #[cfg(feature = "game_client")]
        let control_bar = {
            use game_client::core::game_client::ClientInputAuthority;

            let mut bar = game_client::gui::control_bar::ControlBar::new();
            let mut client = game_client::core::GameClient::new_with_input_authority(
                ClientInputAuthority::NativeHosted,
            )
            .expect("owned headless ControlBar client");
            client.set_in_game_ui_subsystem(
                game_client::core::subsystems::InGameUISubsystem::default(),
            );
            client.with_ui_effects(None, |effects| {
                pres.apply_to_control_bar(&mut bar, effects)
            });
            match bar.selection_panel_health() {
                Some((hp, max)) if hp > 0.0 && max >= hp => ControlBarSelection::Healthy,
                _ => ControlBarSelection::Invalid,
            }
        };
        // Fail-closed: no ControlBar without game_client — do not tautology-pass.
        #[cfg(not(feature = "game_client"))]
        let control_bar = ControlBarSelection::Unavailable;
        let ui_ok = ui_state.selection_panel.has_positive_health()
            && ui_state.selection_panel.primary_object_id == Some(id);
        let rts_ok =
            rts.selection_panel().has_positive_health() && rts.selected_ids().contains(&id);
        let cmd_ok = command_panel.is_visible()
            && command_panel.selection_panel().has_positive_health()
            && command_panel.selected_ids().contains(&id);
        (
            hud_hit && snap_hit && ids_ok && minimap_ok && panel_ok,
            ui_ok && rts_ok && cmd_ok,
            control_bar,
        )
    } else {
        // No objects (absent-map synthetic host): still require resource apply path.
        let empty_ok = hud.selected_unit_ids().is_empty()
            && !hud.selection_panel().visible
            && (pres.local.supplies > 0 || skirmish_config_ok);
        let consumers_empty = !ui_state.selection_panel.visible
            && rts.selected_ids().is_empty()
            && !command_panel.is_visible();
        (empty_ok, empty_ok && consumers_empty, ControlBarSelection::NoSelection)
    }
}
