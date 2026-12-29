//! Single-player startup verification using mounted map scripts.
//!
//! The default gate runs the opening mission and its authored successor in
//! separate mounted worlds. Only a win observed in simulation counts as victory.
//! GEN_CAMPAIGN_HOST_SAFE=1 runs a separate non-campaign map smoke check.

use crate::game_logic::script_loader::find_map_file;
use crate::game_logic::victory_conditions::{MapVictoryRules, victory_rules_for_map};
use crate::game_logic::{GameLogic, GameMode};
#[cfg(test)]
use crate::game_logic::{Resources, victory_conditions::VictoryType};
use crate::map_frame_scenario::resolve_first_map;
#[cfg(test)]
use crate::save_load::campaign::{
    CampaignId, CampaignManager, MissionDifficulty, MissionInfo, MissionObjective, ObjectiveReward,
    ObjectiveTarget, ObjectiveType,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Preferred real campaign / challenge map identities (scripts + metadata).
pub const CAMPAIGN_MAP_CANDIDATES: &[&str] = &[
    "Maps/MD_USA01/MD_USA01.map",
    "Maps/MD_GLA01/MD_GLA01.map",
    "Maps/MD_CHI01/MD_CHI01.map",
    "Maps/GC_ChemGeneral/GC_ChemGeneral.map",
    "Maps/GC_TankGeneral/GC_TankGeneral.map",
];

/// Host-safe maps for full `load_map` when retail campaign assets are missing
/// or `GEN_CAMPAIGN_HOST_SAFE=1` is set.
pub const HOST_SAFE_MAP_CANDIDATES: &[&str] = &[
    "windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
    "Maps/Lone Eagle/Lone Eagle.map",
    "Lone Eagle",
    "windows_game/extracted_big_files/MapsZH/Maps/Dark Night/Dark Night.map",
    "Dark Night",
];

/// Two seconds of logic per mission in the default two-map smoke run.
pub const DEFAULT_CAMPAIGN_FRAME_ADVANCE: u32 = 60;

#[cfg(test)]
const MISSION_ID: &str = "GOLDEN_USA_01";
/// Non-default rule so campaign override is distinguishable from VictoryType::default().
#[cfg(test)]
const MISSION_VICTORY_RULE: &str = "nounits";

#[derive(Debug, Clone)]
pub struct GoldenCampaignResult {
    pub campaign_started: bool,
    pub mission_id: String,
    pub campaign_map_identity: String,
    pub campaign_map_resolved: Option<PathBuf>,
    pub campaign_scripts_resolved: bool,
    pub campaign_script_count: usize,
    pub scripts_installed: bool,
    /// Actual scripts installed into the SP ScriptEngine lists (post load_map).
    pub mission_scripts_installed_count: usize,
    pub scripts_tick_ok: bool,
    pub mission_script_counter: u32,
    pub host_map_identity: String,
    pub host_map_loaded: bool,
    pub single_player: bool,
    pub frames_requested: u32,
    pub frames_advanced: u32,
    pub frame_before: u32,
    pub frame_after: u32,
    pub object_count: usize,
    pub victory_rule_applied: bool,
    pub victory_eval_ok: bool,
    pub local_victory_observed: bool,
    /// First script subtitle that reached the receiving HUD, in logic frames.
    pub first_caption_frame: Option<u32>,
    pub first_caption_label: Option<String>,
    /// Objectives present on the SP world after map configure.
    pub objectives_loaded: bool,
    pub objective_count: usize,
    /// Nonempty Campaign.ini load-screen labels, separate from live objectives.
    pub briefing_objective_lines: usize,
    /// Live objectives observed after running the selected campaign map.
    pub objectives_from_campaign: bool,
    /// True when a retail MD_*/GC_* campaign map fully loaded via `load_map`.
    /// Default residual prefers retail load when maps resolve; false under
    /// host-safe opt-out or when assets are missing.
    pub retail_campaign_map_loaded: bool,
    /// True when production SP path advanced with scripts + victory path.
    /// Does **not** claim full retail campaign playthrough.
    pub campaign_playable_claim: bool,
    /// Honest offline sit-through: SinglePlayer start + map loaded + scripts tick
    /// + host named units visible. Does **not** flip shell/golden/executable
    /// `playable_claim`.
    pub campaign_sit_through_ok: bool,
    /// Host named units visible to script query after map load.
    pub named_units_visible: bool,
    /// Mesh asset residual honesty (common unit keys / scale / W3D search).
    /// Host-testable; does **not** claim campaign GPU mesh draw.
    pub mesh_asset_ok: bool,
    /// Presentation mesh-scale residual honesty (defaults + CINE peels).
    pub mesh_scale_presentation_ok: bool,
    /// GameClient CampaignManager INI playthrough (USA/GLA/China + all Challenge generals).
    pub client_campaign_playthrough_ok: bool,
    pub usa_mission_count: usize,
    pub challenge_map: String,
    pub challenge_campaign_count: usize,
    pub challenge_general_started: usize,
    pub status: String,
}

fn resolve_path_candidate(candidate: &str) -> Option<PathBuf> {
    let direct = Path::new(candidate);
    if direct.is_file() {
        return Some(direct.to_path_buf());
    }
    if let Ok(cwd) = std::env::current_dir() {
        let mut base = cwd.clone();
        for _ in 0..6 {
            let candidates = [
                base.join(candidate),
                base.join("windows_game")
                    .join("extracted_big_files")
                    .join("MapsZH")
                    .join("Maps")
                    .join(candidate)
                    .join(format!("{candidate}.map")),
                base.join("windows_game")
                    .join("extracted_big_files")
                    .join("MapsZH")
                    .join("Maps")
                    .join(candidate),
            ];
            for path in candidates {
                if path.is_file() {
                    return Some(path);
                }
            }
            match base.parent() {
                Some(parent) => base = parent.to_path_buf(),
                None => break,
            }
        }
    }
    find_map_file(candidate)
}

// A mounted MapsZH archive exposes Maps/<stem>/<stem>.map. Keep explicit
// paths and loose overrides ahead of that convention, including mod maps.
fn resolve_requested_mission(name: &str) -> Option<(String, PathBuf)> {
    if let Some(path) = resolve_path_candidate(name) {
        return Some((name.to_owned(), path));
    }
    let name = name.trim();
    if name.contains(['/', '\\']) {
        return None;
    }
    let stem = name.strip_suffix(".map").unwrap_or(name);
    if stem.is_empty() || !stem.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        return None;
    }
    let canonical = format!("Maps/{stem}/{stem}.map");
    resolve_path_candidate(&canonical).map(|path| (canonical, path))
}

fn resolve_first_existing(candidates: &[&str]) -> Option<(String, PathBuf)> {
    for candidate in candidates {
        if let Some(path) = resolve_path_candidate(candidate) {
            return Some((candidate.to_string(), path));
        }
    }
    resolve_first_map(candidates)
}

fn is_retail_campaign_identity(identity: &str) -> bool {
    let upper = identity.to_ascii_uppercase();
    upper.contains("MD_USA")
        || upper.contains("MD_GLA")
        || upper.contains("MD_CHI")
        || upper.contains("GC_")
        || upper.contains("TRAINING")
}

#[cfg(test)]
fn residual_primary_objectives() -> Vec<MissionObjective> {
    vec![
        MissionObjective {
            id: "destroy_gla_base".into(),
            description: "Destroy the GLA base".into(),
            objective_type: ObjectiveType::Destroy,
            target: ObjectiveTarget::Building("GLACommandCenter".into()),
            required_count: Some(1),
            current_count: 0,
            time_limit: None,
            reward: Some(ObjectiveReward::HonorPoints(100)),
        },
        MissionObjective {
            id: "secure_landing_zone".into(),
            description: "Secure the landing zone".into(),
            objective_type: ObjectiveType::Defend,
            target: ObjectiveTarget::Area(glam::Vec3::ZERO, 150.0),
            required_count: Some(1),
            current_count: 0,
            time_limit: None,
            reward: None,
        },
    ]
}

#[cfg(test)]
fn sample_mission(map_name: &str) -> MissionInfo {
    MissionInfo {
        id: MISSION_ID.into(),
        campaign_id: CampaignId::USACampaign,
        mission_number: 1,
        name: "Golden Campaign Residual".into(),
        description: "SinglePlayer campaign path residual".into(),
        map_name: map_name.into(),
        briefing_video: None,
        preview_image: None,
        required_missions: vec![],
        required_rank: None,
        required_honor_points: None,
        time_limit: Some(1800),
        starting_resources: Resources {
            supplies: 10_000,
            power: 0,
        },
        starting_units: vec![],
        tech_restrictions: vec![],
        special_rules: vec![],
        victory_rule: Some(MISSION_VICTORY_RULE.into()),
        primary_objectives: residual_primary_objectives(),
        secondary_objectives: vec![],
        bonus_objectives: vec![],
    }
}

#[cfg(test)]
fn register_mission(manager: &mut CampaignManager, map_name: &str) {
    manager
        .mission_definitions
        .insert(MISSION_ID.into(), sample_mission(map_name));
}

fn count_scripts_in_map(world: &GameLogic, path: &Path) -> (bool, usize) {
    let key = path.to_str().unwrap_or_default();
    match world.read_authored_map_scripts(key, None) {
        Ok(Some(result)) => (true, result.total_scripts),
        Ok(None) => (true, 0),
        Err(_) => (false, 0),
    }
}

/// Prefer retail MD_*/GC_* load by default (hang fixed; budgeted scripts).
/// Opt-out: `GEN_CAMPAIGN_HOST_SAFE=1` or `GEN_CAMPAIGN_FULL_LOAD=0`.
/// Explicit force: `GEN_CAMPAIGN_FULL_LOAD=1` (legacy).
pub fn prefer_retail_campaign_load() -> bool {
    if std::env::var("GEN_CAMPAIGN_HOST_SAFE").ok().as_deref() == Some("1") {
        return false;
    }
    match std::env::var("GEN_CAMPAIGN_FULL_LOAD").ok().as_deref() {
        Some("0") => false,
        Some("1") => true,
        _ => true,
    }
}

/// Run the campaign residual path.
///
/// When `map_name` is provided, it is preferred for campaign script resolution.
/// Full `load_map` **defaults to the retail campaign map** when it resolves
/// (safe after CALL_SUBROUTINE hang fix). Set `GEN_CAMPAIGN_HOST_SAFE=1` for
/// the Lone Eagle host-safe residual path.
pub fn run_golden_campaign(
    map_name: Option<&str>,
    frames: u32,
) -> generals_sim::GameLogicResult<GoldenCampaignResult> {
    let prefer_retail = prefer_retail_campaign_load();
    Ok(run_golden_campaign_ex(map_name, frames, prefer_retail)?)
}

// ScriptActions.cpp:191–233. Single-player outcomes come from the mission
// action paired with its end timer. Skirmish elimination is disabled here.
pub(crate) fn scripted_campaign_win(
    interpreter: &generals_sim::scripting::interpreter::ScriptInterpreter,
) -> bool {
    interpreter.frame().mission_timers.end_game_active()
        && interpreter.presentation().campaign_victorious()
}

/// Same as [`run_golden_campaign`] with an explicit full-retail-load flag
/// (avoids env races in unit tests).
pub fn run_golden_campaign_ex(
    map_name: Option<&str>,
    frames: u32,
    force_full_campaign: bool,
) -> generals_sim::GameLogicResult<GoldenCampaignResult> {
    Ok(run_campaign_mission(map_name, frames, force_full_campaign, false)?.0)
}

struct MissionLink {
    mission_id: String,
    map_name: String,
}

/// Exercise NextMission and the receiving campaign manager's checkpoint admission.
/// No victory, mission objective, or unlock is injected into either simulation.
#[cfg(feature = "game_client")]
fn restored_successor(logic: &GameLogic, mission_id: &str) -> Result<MissionLink, String> {
    use game_client::gui::campaign_manager::CampaignManager;

    let (campaign, mission) = mission_id
        .split_once('/')
        .ok_or_else(|| "campaign opening has no mounted mission identity".to_string())?;
    let local = logic
        .local_player_id()
        .and_then(|id| logic.get_player(id))
        .ok_or_else(|| format!("{mission_id} has no local player"))?;
    let mut outgoing = CampaignManager::new();
    outgoing.init();
    outgoing.set_campaign_and_mission(campaign, mission);
    outgoing.set_rank_points(local.skill_points);
    let next = outgoing
        .goto_next_mission()
        .ok_or_else(|| format!("{mission_id} has no NextMission"))?;
    let link = MissionLink {
        mission_id: format!("{campaign}/{}", next.name),
        map_name: next.map_name.replace('\\', "/"),
    };
    let state = outgoing.capture_logic_chunk_state();
    let mut receiving = CampaignManager::new();
    receiving.init();
    receiving.validate_logic_chunk_state(&state)?;
    receiving.apply_logic_chunk_state(state);
    let restored = receiving.capture_logic_chunk_state();
    if restored.rank_points != local.skill_points
        || format!("{}/{}", restored.campaign, restored.mission) != link.mission_id
        || receiving
            .get_current_map()
            .map(|map| map.replace('\\', "/"))
            .as_ref()
            != Some(&link.map_name)
    {
        return Err(format!(
            "campaign checkpoint did not retain the successor of {mission_id}"
        ));
    }
    Ok(link)
}

/// Run the two linked missions. The first world is dropped before mounting the next.
pub fn run_campaign_opening_route(
    frames: u32,
) -> generals_sim::GameLogicResult<[GoldenCampaignResult; 2]> {
    use generals_sim::GameLogicError::Configuration;
    let (opening, link) = run_campaign_mission(None, frames, true, true)?;
    let link = link.ok_or_else(|| Configuration("missing retail campaign successor".into()))?;
    let next = run_golden_campaign_ex(Some(&link.map_name), frames, true)?;
    if next.mission_id != link.mission_id
        || next.mission_id == opening.mission_id
        || next.campaign_map_resolved == opening.campaign_map_resolved
    {
        return Err(Configuration(format!(
            "expected a distinct successor {} on {}, received {} on {}",
            link.mission_id, link.map_name, next.mission_id, next.host_map_identity
        )));
    }
    Ok([opening, next])
}

fn run_campaign_mission(
    map_name: Option<&str>,
    frames: u32,
    force_full_campaign: bool,
    follow_link: bool,
) -> generals_sim::GameLogicResult<(GoldenCampaignResult, Option<MissionLink>)> {
    let frames = frames.max(1);
    let definitions = crate::parallel_harness::RetailWorldDefinitions::load_for_verification()
        .map_err(|error| generals_sim::GameLogicError::Configuration(error.to_string()))?;
    let mut logic = definitions
        .new_mounted_world()
        .map_err(generals_sim::GameLogicError::Configuration)?;
    // Preserve the demo's legacy loose-file source order without an ambient
    // OnceLock. Production engines receive the same ordered texts through the
    // startup archive/content loader.
    let map_victory_sources = ["Data/INI/MapVictoryRules.ini", "INI/MapVictoryRules.ini"]
        .into_iter()
        .filter_map(|path| std::fs::read_to_string(path).ok().map(|text| (path, text)))
        .collect::<Vec<_>>();
    let map_victory_rules = Arc::new(MapVictoryRules::from_ordered_sources(&map_victory_sources));

    let (campaign_resolved, (campaign_scripts_resolved, campaign_script_count)) = logic
        .with_own_services(|| {
            let resolved = match map_name {
                Some(name) => resolve_requested_mission(name),
                None => resolve_first_existing(CAMPAIGN_MAP_CANDIDATES),
            };
            let scripts = resolved
                .as_ref()
                .map_or((false, 0), |(_, path)| count_scripts_in_map(&logic, path));
            (resolved, scripts)
        });
    let (campaign_map_identity, campaign_map_path) = match &campaign_resolved {
        Some((id, path)) => (id.clone(), Some(path.clone())),
        None => ("<none>".into(), None),
    };

    // Default: retail campaign map load when available. Host-safe only when
    // force_full_campaign=false or retail assets missing.
    let host_resolved = logic.with_own_services(|| {
        if force_full_campaign {
            campaign_resolved
                .clone()
                .or_else(|| resolve_first_existing(HOST_SAFE_MAP_CANDIDATES))
        } else {
            resolve_first_existing(HOST_SAFE_MAP_CANDIDATES).or_else(|| campaign_resolved.clone())
        }
    });

    // Retail BoneFX uses the receiving source model for current authored bone
    // queries. A headless gate owns the same mounted content service as Main,
    // but deliberately does not initialize a WGPU texture/device subsystem.
    let pristine_assets = if host_resolved
        .as_ref()
        .is_some_and(|(identity, _)| is_retail_campaign_identity(identity))
    {
        let assets = logic
            .with_own_services(|| {
                // Startup's existing localization and INI callbacks resolve
                // this game's services during this synchronous operation.
                let mut assets = crate::assets::AssetManager::new()?;
                pollster::block_on(assets.init_cpu_content())?;
                Ok::<_, anyhow::Error>(std::sync::Arc::new(std::sync::Mutex::new(assets)))
            })
            .map_err(|error| {
                generals_sim::GameLogicError::Configuration(format!(
                    "campaign gate CPU asset/content initialization failed: {error}"
                ))
            })?;
        logic.bind_application_assets(std::sync::Arc::clone(&assets));
        Some(assets)
    } else {
        None
    };

    // Never override the map's victory condition or inject test objectives.
    let campaign_context =
        crate::save_load::CampaignMapContext::default().with_base_victory_rules(map_victory_rules);

    // --- SinglePlayer world ---
    logic
        .with_own_services_mut(|logic| definitions.admit(logic))
        .map_err(generals_sim::GameLogicError::Configuration)?;
    logic
        .start_new_game(GameMode::SinglePlayer)
        .map_err(generals_sim::GameLogicError::Configuration)?;
    let single_player = matches!(logic.game_mode(), GameMode::SinglePlayer);

    let (host_map_identity, host_map_loaded) = match &host_resolved {
        Some((id, path)) => {
            let path_str = path.to_str().unwrap_or(id.as_str());
            let loaded = logic
                .load_map_with_campaign_context_and_progress_and_native_checked(
                    path_str,
                    campaign_context.clone(),
                    |_, _, _, _| Ok(()),
                    None,
                )
                .inspect_err(|error| {
                    log::error!("Campaign map {path_str:?} failed to load: {error}")
                })
                .unwrap_or(false)
                || logic
                    .load_map_with_campaign_context_and_progress_and_native_checked(
                        id,
                        campaign_context.clone(),
                        |_, _, _, _| Ok(()),
                        None,
                    )
                    .inspect_err(|error| log::error!("Campaign map {id:?} failed to load: {error}"))
                    .unwrap_or(false);
            (id.clone(), loaded)
        }
        None => ("<none>".into(), false),
    };

    let victory_rule_applied = host_map_loaded
        && logic.victory_type()
            == victory_rules_for_map(&host_map_identity, Some(&campaign_context));
    // Decoding a map is independent of installing its lists in this world.
    let mission_scripts_installed_count = logic.installed_mission_script_count();
    let scripts_installed = logic.scenario.scripts_loaded && mission_scripts_installed_count > 0;

    let named_units_visible = !logic.host_named_unit_id_map().is_empty()
        || logic
            .host_objects()
            .registered_values()
            .any(|o| !o.identity.name.is_empty());

    #[cfg(feature = "game_client")]
    let mut headless_particles = if pristine_assets.is_some() {
        let mut particles = game_client::effects::ParticleSystemManager::new();
        logic
            .with_own_services(|| particles.admit_effective_definitions())
            .map_err(|error| {
                generals_sim::GameLogicError::Configuration(format!(
                    "campaign gate particle content initialization failed: {error}"
                ))
            })?;
        Some(particles)
    } else {
        None
    };
    let mut local_victory_observed = false;
    let mut first_caption_frame = None;
    let mut first_caption_label = None;
    let failures_before = logic.scenario.scripting.mission_script_failures;
    let script_counter_before = logic.scenario.mission_script_counter;
    let frame_before = logic.get_frame();
    for _ in 0..frames {
        if let Some(assets) = pristine_assets.as_deref() {
            logic.update_with_script_effects(crate::game_logic::ScriptPresentationEffects {
                pristine_bones: Some(assets),
                #[cfg(feature = "game_client")]
                headless_particles: headless_particles.as_mut(),
                ..Default::default()
            })?;
        } else {
            logic.update_with_script_effects(Default::default())?;
        }
        if logic.scenario.scripting.mission_script_failures != failures_before {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Campaign {host_map_identity} script execution failed at frame {}",
                logic.get_frame()
            )));
        }
        // QuickVictory has a one-frame timer. Observe the action before
        // advancing again, even when the requested run continues past it.
        local_victory_observed |= logic.script_interpreter().is_some_and(scripted_campaign_win);
        logic.headless_camera_view_offer(33)?;
        // ScriptActions.cpp:3828 and InGameUI.cpp:4039 use a distinct
        // caption channel. A briefing label or objective cannot stand in for it.
        if first_caption_frame.is_none()
            && logic.military_caption_text().is_some_and(|s| !s.trim().is_empty())
            && logic.military_caption_remaining_ms().is_some_and(|ms| ms > 0)
            && let Some(player) = logic.local_player_id()
        {
            // Presentation resolves UI content through this world's services.
            // The standalone gate does not install an application at startup.
            let hud = logic.with_own_services_mut(|world| {
                let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(
                    world, player,
                ).map_err(generals_sim::GameLogicError::Configuration)?;
                let mut hud = crate::ui::GameUIState::default();
                frame.apply_to_ui_state(&mut hud);
                Ok::<_, generals_sim::GameLogicError>(hud)
            })?;
            if hud.military_caption.as_deref() == logic.military_caption_text() {
                first_caption_frame = Some(logic.get_frame());
                first_caption_label = hud.military_caption;
            }
        }
    }
    let frame_after = logic.get_frame();
    let frames_advanced = frame_after.saturating_sub(frame_before);
    let mission_script_counter = logic.scenario.mission_script_counter;
    let scripts_tick_ok =
        scripts_installed && mission_script_counter > script_counter_before && frames_advanced > 0;

    let victory_eval_ok = logic.script_interpreter().is_some();

    let objective_count = logic.mission_objectives().len();
    let objectives_loaded = objective_count > 0;
    // Residual honesty (mesh keys / scale) — does not gate campaign_playable_claim.
    let mesh_asset_ok =
        crate::assets::mesh_asset_resolve::honesty_mesh_asset_residual_ok();
    let mesh_scale_presentation_ok =
        crate::assets::mesh_asset_resolve::honesty_mesh_scale_residual_ok();

    #[cfg(feature = "game_client")]
    let playthrough = logic.with_own_services(|| -> generals_sim::GameLogicResult<_> {
        use crate::subsystem_manager::{FileSystemSubsystem, SubsystemInterface};
        let mut filesystem = FileSystemSubsystem::new();
        filesystem.init().map_err(|error| {
            generals_sim::GameLogicError::Configuration(format!("campaign gate assets: {error}"))
        })?;
        Ok(game_client::gui::run_retail_campaign_and_challenge_playthrough())
    })?;
    #[cfg(feature = "game_client")]
    let client_campaign_playthrough_ok = playthrough.playthrough_ok();
    #[cfg(feature = "game_client")]
    let usa_mission_count = playthrough.usa_missions.len();
    #[cfg(feature = "game_client")]
    let challenge_map = playthrough
        .challenge_first
        .as_ref()
        .map(|s| s.map_name.clone())
        .unwrap_or_default();
    #[cfg(feature = "game_client")]
    let challenge_campaign_count = playthrough.challenge_campaigns.len();
    #[cfg(feature = "game_client")]
    let challenge_general_started = playthrough.challenge_general_starts.len();
    #[cfg(not(feature = "game_client"))]
    let client_campaign_playthrough_ok = false;
    #[cfg(not(feature = "game_client"))]
    let usa_mission_count = 0usize;
    #[cfg(not(feature = "game_client"))]
    let challenge_map = String::new();
    #[cfg(not(feature = "game_client"))]
    let challenge_campaign_count = 0usize;
    #[cfg(not(feature = "game_client"))]
    let challenge_general_started = 0usize;

    #[cfg(feature = "game_client")]
    let selected = {
        use game_client::gui::campaign_playthrough::campaign_map_stem;
        let stem = campaign_map_stem(&host_map_identity);
        playthrough
            .usa_missions
            .iter()
            .chain(&playthrough.gla_missions)
            .chain(&playthrough.china_missions)
            .chain(&playthrough.training_missions)
            .chain(
                playthrough
                    .challenge_campaigns
                    .iter()
                    .flat_map(|(_, steps)| steps),
            )
            .find(|step| campaign_map_stem(&step.map_name).eq_ignore_ascii_case(&stem))
            .map(|step| {
                (
                    format!("{}/{}", step.campaign, step.mission),
                    step.briefing_objective_lines,
                )
            })
    };
    #[cfg(not(feature = "game_client"))]
    let selected: Option<(String, usize)> = None;
    let retail_campaign_map_loaded = host_map_loaded
        && selected.is_some()
        && host_resolved
            .as_ref()
            .is_some_and(|(_, path)| Some(path) == campaign_map_path.as_ref());
    let (mission_id, briefing_objective_lines) = selected.unwrap_or_default();
    let objectives_from_campaign = retail_campaign_map_loaded && objectives_loaded;
    let campaign_started = single_player && retail_campaign_map_loaded;
    let campaign_playable_claim = campaign_started
        && client_campaign_playthrough_ok
        && campaign_scripts_resolved
        && campaign_script_count > 0
        && scripts_tick_ok
        && victory_eval_ok
        && victory_rule_applied;

    // Honest sit-through: SP world + map + scripts tick + host named units visible.
    let campaign_sit_through_ok = single_player
        && campaign_started
        && host_map_loaded
        && scripts_tick_ok
        && frames_advanced > 0
        && named_units_visible;

    let status = if campaign_playable_claim {
        "success"
    } else if frames_advanced > 0 {
        "partial"
    } else {
        "failed"
    };

    #[cfg(feature = "game_client")]
    let successor = if follow_link {
        Some(
            logic
                .with_own_services(|| restored_successor(&logic, &mission_id))
                .map_err(generals_sim::GameLogicError::Configuration)?,
        )
    } else {
        None
    };
    #[cfg(not(feature = "game_client"))]
    let successor = {
        let _ = follow_link;
        None
    };
    let result = GoldenCampaignResult {
        campaign_started,
        mission_id,
        briefing_objective_lines,
        campaign_map_identity,
        campaign_map_resolved: campaign_map_path,
        campaign_scripts_resolved,
        campaign_script_count,
        scripts_installed,
        mission_scripts_installed_count,
        scripts_tick_ok,
        mission_script_counter,
        host_map_identity,
        host_map_loaded,
        single_player,
        frames_requested: frames,
        frames_advanced,
        frame_before,
        frame_after,
        object_count: logic.host_objects().registered_len(),
        victory_rule_applied,
        victory_eval_ok,
        local_victory_observed,
        first_caption_frame,
        first_caption_label,
        objectives_loaded,
        objective_count,
        objectives_from_campaign,
        retail_campaign_map_loaded,
        campaign_playable_claim,
        campaign_sit_through_ok,
        named_units_visible,
        mesh_asset_ok,
        mesh_scale_presentation_ok,
        client_campaign_playthrough_ok,
        usa_mission_count,
        challenge_map,
        challenge_campaign_count,
        challenge_general_started,
        status: status.into(),
    };
    Ok((result, successor))
}

pub fn format_campaign_report(r: &GoldenCampaignResult) -> String {
    format!(
        "status={} mission={} briefing_objective_lines={} campaign_started={} single_player={} frames_advanced={} scripts_tick={} script_counter={} campaign_scripts={} script_count={} scripts_installed_count={} host_map_loaded={} host_map={} campaign_map={} victory_rule={} victory_eval={} local_victory_observed={} first_caption_frame={:?} first_caption_label={:?} objectives_loaded={} objective_count={} objectives_from_campaign={} retail_campaign_map_loaded={} campaign_startup_ok={} campaign_sit_through_ok={} named_units_visible={} mesh_asset={} mesh_scale={} client_campaign_catalog_ok={} usa_missions={} challenge_map={} challenge_campaigns={} challenge_generals={}",
        r.status,
        r.mission_id,
        r.briefing_objective_lines,
        r.campaign_started,
        r.single_player,
        r.frames_advanced,
        r.scripts_tick_ok,
        r.mission_script_counter,
        r.campaign_scripts_resolved,
        r.campaign_script_count,
        r.mission_scripts_installed_count,
        r.host_map_loaded,
        r.host_map_identity,
        r.campaign_map_identity,
        r.victory_rule_applied,
        r.victory_eval_ok,
        r.local_victory_observed,
        r.first_caption_frame,
        r.first_caption_label,
        r.objectives_loaded,
        r.objective_count,
        r.objectives_from_campaign,
        r.retail_campaign_map_loaded,
        r.campaign_playable_claim,
        r.campaign_sit_through_ok,
        r.named_units_visible,
        r.mesh_asset_ok,
        r.mesh_scale_presentation_ok,
        r.client_campaign_playthrough_ok,
        r.usa_mission_count,
        r.challenge_map,
        r.challenge_campaign_count,
        r.challenge_general_started,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campaign_path_advances_without_panic() {
        let result = run_golden_campaign_ex(None, 5, true).unwrap();
        assert!(
            result.frames_advanced > 0,
            "frames must advance: {}",
            format_campaign_report(&result)
        );
        assert!(
            result.single_player,
            "must start SinglePlayer: {}",
            format_campaign_report(&result)
        );
        assert!(
            result.campaign_started,
            "campaign must start: {}",
            format_campaign_report(&result)
        );
        assert!(
            result.scripts_tick_ok,
            "scripts must tick: {}",
            format_campaign_report(&result)
        );
        assert!(
            result.victory_eval_ok,
            "victory eval must run: {}",
            format_campaign_report(&result)
        );
        assert!(
            result.campaign_playable_claim,
            "campaign_playable_claim must hold for residual path: {}",
            format_campaign_report(&result)
        );
        assert!(
            result.client_campaign_playthrough_ok
                && result.usa_mission_count == 5
                && result.challenge_campaign_count == 9
                && result.challenge_general_started == 9,
            "GameClient Campaign.ini playthrough: {}",
            format_campaign_report(&result)
        );
        assert_eq!(result.status, "success");
        assert!(result.victory_rule_applied);
        assert_eq!(result.objectives_from_campaign, result.objective_count > 0);
        assert!(result.scripts_installed);
        assert!(!result.mission_id.is_empty());
        // Mesh residual honesty (does not gate campaign_playable_claim).
        assert!(
            result.mesh_asset_ok,
            "mesh asset residual: {}",
            format_campaign_report(&result)
        );
        assert!(
            result.mesh_scale_presentation_ok,
            "mesh scale residual: {}",
            format_campaign_report(&result)
        );
        // Sit-through is independent of shell/golden/executable playable_claim.
        // named_units_visible is required (not implied by host_map_loaded).
        if result.host_map_loaded && result.scripts_tick_ok && result.named_units_visible {
            assert!(
                result.campaign_sit_through_ok,
                "honest sit-through when SP map + scripts + named units: {}",
                format_campaign_report(&result)
            );
        }
        if result.host_map_loaded && result.scripts_tick_ok && !result.named_units_visible {
            assert!(
                !result.campaign_sit_through_ok,
                "sit-through must not pass without named units: {}",
                format_campaign_report(&result)
            );
        }

        let report = format_campaign_report(&result);
        assert!(report.contains("campaign_startup_ok=true"));
        assert!(report.contains("campaign_sit_through_ok="));
        assert!(report.contains("named_units_visible="));
        assert!(report.contains("retail_campaign_map_loaded="));
        assert!(report.contains("objectives_from_campaign="));
        assert!(report.contains("mesh_asset=true"));
        assert!(report.contains("mesh_scale=true"));
        // When retail assets exist, default path should prefer MD_*/GC_* load.
        if result.campaign_map_resolved.is_some() && prefer_retail_campaign_load() {
            assert!(
                result.retail_campaign_map_loaded,
                "default residual should load retail campaign map when present: {report}"
            );
            assert!(
                result.mission_scripts_installed_count > 0 && result.campaign_script_count > 0,
                "retail residual should install and decode campaign scripts: {report}"
            );
        }
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn opening_route_restores_next_mission_and_ticks_both_retail_maps() {
        let frames = 5;
        let [opening, next] = run_campaign_opening_route(frames).unwrap();
        for (result, stem) in [(&opening, "MD_USA01"), (&next, "MD_USA02")] {
            assert!(result.host_map_identity.to_ascii_uppercase().contains(stem));
            assert!(result.retail_campaign_map_loaded);
            assert!(
                result.campaign_playable_claim,
                "{}",
                format_campaign_report(result)
            );
            assert!(result.campaign_sit_through_ok);
            assert!(result.mission_scripts_installed_count > 0);
            assert!(result.frames_advanced >= frames);
        }
    }

    #[test]
    fn short_mission_name_loads_the_requested_archive_entry() {
        let result = run_golden_campaign_ex(Some("MD_CHI01"), 3, true).unwrap();
        assert!(result.retail_campaign_map_loaded, "{}", format_campaign_report(&result));
        assert!(result.host_map_identity.contains("MD_CHI01"));
        assert!(result.mission_scripts_installed_count > 0);
    }

    #[test]
    fn campaign_full_load_opt_in_does_not_hang() {
        // Resolve inside the receiving world's mounted archive context.
        let result = run_golden_campaign_ex(Some(CAMPAIGN_MAP_CANDIDATES[0]), 3, true).unwrap();
        let report = format_campaign_report(&result);
        assert!(
            result.campaign_playable_claim,
            "full-load residual must stay playable: {report}"
        );
        assert!(
            result.host_map_loaded,
            "full-load must load campaign map: {report}"
        );
        assert!(
            result.retail_campaign_map_loaded,
            "force_full_campaign should flip retail_campaign_map_loaded: {report}"
        );
        assert!(
            result.object_count > 100,
            "retail map should spawn many objects, got {}: {report}",
            result.object_count
        );
        assert!(
            result.mission_scripts_installed_count > 50,
            "dense campaign scripts should install, got {}: {report}",
            result.mission_scripts_installed_count
        );
    }

    #[test]
    fn campaign_host_safe_opt_out_skips_retail_map() {
        // Explicit host-safe residual path (no env race): force_full=false.
        let result = run_golden_campaign_ex(None, 3, false).unwrap();
        let report = format_campaign_report(&result);
        assert!(
            result.host_map_loaded && result.frames_advanced > 0,
            "{report}"
        );
        assert!(!result.retail_campaign_map_loaded, "{report}");
        assert!(!result.campaign_playable_claim, "{report}");
        assert!(!result.objectives_from_campaign, "{report}");
    }

    #[test]
    fn campaign_victory_override_is_nounits() {
        let profile = tempfile::tempdir().unwrap();
        let mut manager = CampaignManager::with_campaign_directory(profile.path().join("Campaign"));
        register_mission(&mut manager, "UnitTestCampaignMap");
        let context = manager.map_context_for("UnitTestCampaignMap");
        let rules = victory_rules_for_map("UnitTestCampaignMap", Some(&context));
        assert_eq!(
            rules,
            VictoryType::NO_UNITS,
            "campaign victory_rule=nounits must override default"
        );
    }

    #[test]
    fn map_name_stem_matches_retail_identity() {
        use crate::save_load::campaign::map_name_matches_mission;
        assert!(map_name_matches_mission(
            "windows_game/extracted_big_files/MapsZH/Maps/MD_USA01/MD_USA01.map",
            "MD_USA01"
        ));
        assert!(map_name_matches_mission("MD_USA01", "MD_USA01"));
        assert!(!map_name_matches_mission("MD_USA02", "MD_USA01"));
    }

    #[test]
    fn missing_assets_still_advance_single_player() {
        // Force no campaign map by using a nonsense path for scripts; host may still load.
        let result = run_golden_campaign_ex(Some("__no_such_campaign_map__"), 3, true).unwrap();
        assert!(!result.campaign_started);
        assert!(!result.campaign_playable_claim);
        assert!(!result.objectives_from_campaign);
        assert_ne!(result.status, "success");
        assert!(
            result.frames_advanced > 0,
            "{}",
            format_campaign_report(&result)
        );
        assert!(result.single_player, "{}", format_campaign_report(&result));
        assert!(
            result.victory_eval_ok,
            "{}",
            format_campaign_report(&result)
        );
    }
}
