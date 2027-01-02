//! Runs a real headless skirmish session and checks its presentation/UI consumers.
mod helpers;
mod host;
mod hud;
mod imports;

mod maps;
mod report;
mod result;
#[cfg(feature = "game_client")]
mod retail;

mod shell;
pub use report::format_shell_smoke_report;
pub use result::{ControlBarSelection, ShellSmokeResult};
#[cfg(feature = "game_client")]
pub use retail::run_retail_presentation_smoke;

pub fn run_shell_smoke(frames: u32) -> generals_sim::GameLogicResult<ShellSmokeResult> {
    let mut logic = crate::game_logic::GameLogic::new();
    // Standalone archive mounting and menu localization still use the application's service scope.
    logic.with_own_services_mut(|logic| run_shell_session(logic, frames))
}

fn run_shell_session(
    logic: &mut crate::game_logic::GameLogic,
    frames: u32,
) -> generals_sim::GameLogicResult<ShellSmokeResult> {
    let host = host::run_host_session(logic, frames)?;
    let (hud_selection_ok, selection_consumers_ok, control_bar_selection) =
        hud::evaluate_selection(&host, logic);
    let screen_skirmish_ok = shell::menu_navigation_works();
    let host_path_ok = host.host_constructed
        && host.skirmish_config_ok
        && host.menu_config_ok
        && host.frames_ok
        && host.presentation_ok
        && hud_selection_ok
        && selection_consumers_ok
        && matches!(control_bar_selection, ControlBarSelection::Healthy | ControlBarSelection::NoSelection)
        && screen_skirmish_ok
        && (!host.map_resolved || host.map_loaded);
    let mut out = ShellSmokeResult {
        hud_selection_ok,
        selection_consumers_ok,
        control_bar_selection,
        session_ok: host_path_ok,
        status: if host_path_ok { "success" } else { "partial" },
        detail: format!(
            "frames={} map_loaded={} selection={} consumers={} control_bar_selection={control_bar_selection:?} menu_navigation={} presentation={}",
            host.frames_advanced,
            host.map_loaded,
            hud_selection_ok,
            selection_consumers_ok,
            screen_skirmish_ok,
            host.presentation_ok
        ),
        ..ShellSmokeResult::default()
    };
    out.host_constructed = host.host_constructed;
    out.skirmish_config_ok = host.skirmish_config_ok;
    out.menu_config_ok = host.menu_config_ok;
    out.map_resolved = host.map_resolved;
    out.map_loaded = host.map_loaded;
    out.frames_advanced = host.frames_advanced;
    out.frames_ok = host.frames_ok;
    out.presentation_ok = host.presentation_ok;
    out.screen_skirmish_ok = screen_skirmish_ok;
    Ok(out)
}

#[cfg(test)]
mod tests;
