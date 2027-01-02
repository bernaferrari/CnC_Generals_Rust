//! A headless retail skirmish for the release gates: authored data, a real
//! map, completed frames, menu sounds and a particle effect.

use crate::game_logic::GameLogic;
use crate::map_frame_scenario::resolve_first_map;
use crate::presentation_frame::PresentationFrame;
use crate::skirmish_config::{apply_skirmish_config_with_multiplayer_settings, golden_skirmish_config_in};
use generals_sim::GameLogicError::Configuration;

#[cfg(feature = "game_client")]
mod retail;
#[cfg(feature = "game_client")]
pub use retail::run_retail_presentation_smoke;

const MAPS: &[&str] = &[
    "windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
    "../windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
    "Maps/Lone Eagle/Lone Eagle.map",
    "Lone Eagle",
];

#[derive(Debug, Clone)]
pub struct ShellSmokeResult {
    pub map_loaded: bool,
    pub frames_advanced: u32,
    pub presentation_ok: bool,
    pub session_ok: bool,
    pub detail: String,
}

impl ShellSmokeResult {
    pub fn status(&self) -> &'static str {
        if self.session_ok { "success" } else { "partial" }
    }
}

pub fn format_shell_smoke_report(r: &ShellSmokeResult) -> String {
    format!("shell_smoke status={} detail={}", r.status(), r.detail)
}

pub fn run_shell_smoke(frames: u32) -> generals_sim::GameLogicResult<ShellSmokeResult> {
    let mut logic = GameLogic::new();
    // Mounting the archives still uses the application's service scope.
    logic.with_own_services_mut(|logic| run_session(logic, frames))
}

fn run_session(
    logic: &mut GameLogic,
    frames: u32,
) -> generals_sim::GameLogicResult<ShellSmokeResult> {
    // GameEngine::init brings up TheFileSystem, then loads GameData, Locomotor,
    // PlayerTemplate, Multiplayer and Object INI before any NewGame
    // (GameEngine.cpp:281-329, 428-458); NewGame requires that admitted content.
    {
        let common = logic.services.world_services.common();
        let mut files = common
            .application
            .file_system
            .lock()
            .map_err(|error| Configuration(format!("cannot lock the filesystem: {error}")))?;
        crate::subsystem_manager::FileSystemSubsystem::mount_common_files(&mut files, &common.application)
            .map_err(|error| Configuration(error.to_string()))?;
    }
    crate::match_host::RetailWorldDefinitions::load()
        .map_err(|error| Configuration(error.to_string()))?
        .admit(logic)
        .map_err(Configuration)?;

    let setup = &logic.definitions.player_setup;
    let settings = setup
        .multiplayer_definitions
        .clone()
        .filter(|settings| !settings.color_definitions.is_empty() && settings.got_default_starting_money)
        .ok_or_else(|| Configuration("the multiplayer colors or starting money are missing".into()))?;
    let templates = setup
        .player_template_definitions
        .as_ref()
        .ok_or_else(|| Configuration("the player templates are missing".into()))?;
    let map = resolve_first_map(MAPS);
    let map_name = map.as_ref().map_or("HostSyntheticMap", |(name, _)| name);
    let mut config = golden_skirmish_config_in(map_name, templates);
    config.rules.starting_cash = i32::try_from(settings.default_starting_money.count_money())
        .map_err(|_| Configuration("the authored starting money is out of range".into()))?;
    config.rules.fog_of_war = settings.is_shroud_in_multiplayer;
    let players_ok = apply_skirmish_config_with_multiplayer_settings(logic, &config, &settings).is_ok()
        && logic.get_players().len() >= 2
        && logic.host_ai_player_count() >= 1
        && logic.skirmish_rules().fog_of_war == settings.is_shroud_in_multiplayer;
    let map_loaded =
        map.as_ref().is_some_and(|(_, path)| logic.load_map(&path.display().to_string()));

    let publish = |logic: &mut GameLogic, with_victory| {
        PresentationFrame::try_publish(logic, 0, None, with_victory).map_err(Configuration)
    };
    let first = publish(logic, false)?;
    let mut frames_ok = first.frame.0 == logic.get_frame();
    let frame_before = logic.get_frame();
    for _ in 0..frames.max(1) {
        let next_frame = logic.get_frame().wrapping_add(1);
        logic.update();
        logic.complete_presentation_observations();
        logic.headless_camera_view_offer(33)?;
        frames_ok &= publish(logic, true)?.frame.0 == next_frame;
    }
    let frames_advanced = logic.get_frame().saturating_sub(frame_before);
    frames_ok &= frames_advanced == frames.max(1);

    // A neutral prop must not stand in for a selectable local army object.
    let unit = logic
        .host_objects()
        .registered_values()
        .find(|o| o.owner_player_id == Some(0) && o.is_alive() && o.is_selectable())
        .map(|o| o.id);
    if let Some(id) = unit {
        logic.select_objects(0, vec![id]);
    }
    let frame = publish(logic, true)?;
    let selection_ok = match unit {
        Some(id) => frame.objects.selected_for_ui(&frame.selected).map(|o| o.id).eq([id]),
        None => !map_loaded && frame.selected.is_empty(),
    };
    let presentation_ok = frames_ok
        && frame.frame.0 == logic.get_frame()
        && fog_grid_matches_its_size(&frame)
        && (frame.alive_object_count() > 0 || !map_loaded)
        && !frame.objects.iter().any(|o| {
            // Map-authored audio emitters (`Amb_*`: `Draw = W3DDefaultDraw`, no
            // model) are drawn as nothing by design; any other object without a
            // model is a presentation gap.
            let drawn_as_nothing = logic.host_object(o.id).is_some_and(|object| {
                object
                    .get_template()
                    .authored_draw_models_for_conditions(0)
                    .is_some_and(|models| models.is_empty())
            });
            o.visual.model_key.is_none() && !o.destroyed && !drawn_as_nothing
        });
    Ok(ShellSmokeResult {
        map_loaded,
        frames_advanced,
        presentation_ok,
        session_ok: players_ok && selection_ok && presentation_ok && (map.is_none() || map_loaded),
        detail: format!(
            "frames={frames_advanced} map_loaded={map_loaded} players={players_ok} \
             selection={selection_ok} presentation={presentation_ok}"
        ),
    })
}

fn fog_grid_matches_its_size(frame: &PresentationFrame) -> bool {
    let grid = frame.fow_grid();
    !grid.active
        || (grid.cell_count() > 0
            && grid.cell_count() == (grid.width as usize).saturating_mul(grid.height as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skirmish_advances_and_publishes_every_frame() {
        let result = run_shell_smoke(10).unwrap();
        assert_eq!(result.frames_advanced, 10, "{}", result.detail);
        assert!(result.session_ok, "{}", result.detail);
    }
}
