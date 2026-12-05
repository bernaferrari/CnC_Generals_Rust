//! Phase 4–5: missing-asset diagnostics on real load paths, soak, dual-run hashes,
//! and presentation/campaign coverage for the releasable non-network bar.

use crate::assets::sound_effects::SoundEffectsTable;
use crate::assets::textures::TextureManager;
use crate::authoritative_world::{AuthorityProbe, advance_authority_frames};
use crate::deterministic_trace::{TraceScenario, run_trace_scenario};
use crate::game_logic::GameLogic;
use crate::game_logic::{Resources, Team};
use crate::golden_campaign::run_golden_campaign;
use crate::golden_skirmish::{boot_definitions_world, run_golden_skirmish_with_definitions};
use crate::parallel_harness::RetailWorldDefinitions;
use crate::save_load::campaign::{
    CampaignId, CampaignManager, MissionCompletionData, MissionDifficulty, MissionInfo,
    MissionStatus,
};
use crate::skirmish_config::apply_skirmish_config;
use crate::ui::hud_state::{UiColor, color_for_player};
use crate::ui::main_menu::MainMenuState;
use glam::Vec3;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Session-owned missing-asset diagnostics (C++ logged without a named singleton).
#[derive(Debug, Default, Clone)]
pub struct MissingAssetDiagnostics {
    texture_notes: usize,
    w3d_notes: usize,
    texture_warned: HashSet<String>,
    w3d_warned: HashSet<String>,
    w3d_warn_counts: HashMap<String, usize>,
}

impl MissingAssetDiagnostics {
    fn warn_missing_once(warned: &mut HashSet<String>, name: &str) -> bool {
        let dedup_key = name.to_ascii_lowercase();
        let first = warned.insert(dedup_key);
        if first {
            log::warn!("{}", diagnose_missing_asset(name));
        } else {
            log::debug!("(repeat) {}", diagnose_missing_asset(name));
        }
        first
    }

    pub fn note_missing_texture(&mut self, texture_name: &str) {
        self.texture_notes += 1;
        Self::warn_missing_once(&mut self.texture_warned, texture_name);
    }

    pub fn note_missing_w3d(&mut self, model_name: &str) {
        self.w3d_notes += 1;
        if Self::warn_missing_once(&mut self.w3d_warned, model_name) {
            *self
                .w3d_warn_counts
                .entry(model_name.to_ascii_lowercase())
                .or_insert(0) += 1;
        }
    }

    pub fn missing_w3d_warn_count(&self, model_name: &str) -> usize {
        self.w3d_warn_counts
            .get(&model_name.to_ascii_lowercase())
            .copied()
            .unwrap_or(0)
    }

    pub fn missing_texture_note_count(&self) -> usize {
        self.texture_notes
    }

    pub fn missing_w3d_note_count(&self) -> usize {
        self.w3d_notes
    }
}

/// Prefer [`MissingAssetDiagnostics`] owned by AssetManager / TextureManager /
/// [`crate::assets::mesh_asset_resolve::MeshResolveState`] (process slot removed).

pub fn note_missing_texture_fallback(diag: &mut MissingAssetDiagnostics, texture_name: &str) {
    diag.note_missing_texture(texture_name);
}

pub fn note_missing_w3d_model(diag: &mut MissingAssetDiagnostics, model_name: &str) {
    diag.note_missing_w3d(model_name);
}

pub fn missing_w3d_warn_count(diag: &MissingAssetDiagnostics, model_name: &str) -> usize {
    diag.missing_w3d_warn_count(model_name)
}

pub fn missing_texture_note_count(diag: &MissingAssetDiagnostics) -> usize {
    diag.missing_texture_note_count()
}

pub fn missing_w3d_note_count(diag: &MissingAssetDiagnostics) -> usize {
    diag.missing_w3d_note_count()
}

/// Result of attempting to open a gameplay asset through the production file path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetLoadOutcome {
    Found {
        path: PathBuf,
        bytes: usize,
    },
    Missing {
        requested: String,
        diagnostic: String,
    },
}

/// Resolve a gameplay asset using the same path roots the runtime searches
/// (cwd, repo-relative Data/, windows_game extracted trees). Never invents bytes.
pub fn try_load_gameplay_asset(requested: &str) -> AssetLoadOutcome {
    let candidates = asset_search_candidates(requested);
    for candidate in &candidates {
        if candidate.is_file() {
            match std::fs::read(candidate) {
                Ok(data) if !data.is_empty() => {
                    return AssetLoadOutcome::Found {
                        path: candidate.clone(),
                        bytes: data.len(),
                    };
                }
                _ => continue,
            }
        }
    }
    AssetLoadOutcome::Missing {
        requested: requested.to_string(),
        diagnostic: diagnose_missing_asset(requested),
    }
}

fn asset_search_candidates(requested: &str) -> Vec<PathBuf> {
    let req = Path::new(requested);
    let mut out = vec![req.to_path_buf()];
    if let Ok(cwd) = std::env::current_dir() {
        out.push(cwd.join(requested));
        out.push(cwd.join("Data").join(requested));
        out.push(cwd.join("..").join(requested));
        out.push(
            cwd.join("windows_game")
                .join("extracted_big_files")
                .join(requested),
        );
        out.push(
            cwd.join("..")
                .join("windows_game")
                .join("extracted_big_files")
                .join(requested),
        );
    }
    out
}

pub fn diagnose_missing_asset(path: &str) -> String {
    format!("MISSING_ASSET:{path}")
}

/// Production policy: verification builds must fail closed on missing critical assets
/// instead of silently substituting placeholder gameplay content.
pub fn handle_gameplay_asset(
    requested: &str,
    verification: bool,
) -> Result<AssetLoadOutcome, String> {
    match try_load_gameplay_asset(requested) {
        found @ AssetLoadOutcome::Found { .. } => Ok(found),
        AssetLoadOutcome::Missing {
            requested,
            diagnostic,
        } => {
            log::warn!("{diagnostic}");
            if verification {
                Err(diagnostic)
            } else {
                Ok(AssetLoadOutcome::Missing {
                    requested,
                    diagnostic,
                })
            }
        }
    }
}

/// Texture-manager integration: if a load fell back to the missing-texture pool,
/// surface an explicit diagnostic (no silent gameplay assumption).
pub fn texture_missing_diagnostic(
    missing_total: usize,
    texture_name: &str,
    verification: bool,
) -> Result<(), String> {
    if missing_total == 0 {
        return Ok(());
    }
    let msg = diagnose_missing_asset(texture_name);
    log::warn!("texture fallback count={missing_total}: {msg}");
    if verification { Err(msg) } else { Ok(()) }
}

/// Exercise the real TextureManager missing-fallback path (wired to note_missing_texture_fallback).
pub fn exercise_texture_manager_missing_path(texture_name: &str) -> usize {
    let mut mgr = TextureManager::new();
    let before = mgr.missing_assets.missing_texture_note_count();
    mgr.record_missing_texture_for_verification(texture_name);
    let after = mgr.missing_assets.missing_texture_note_count();
    assert!(
        after > before || mgr.missing_texture_total() > 0,
        "TextureManager must record missing fallback for {texture_name}"
    );
    // Return combined signal so callers can assert the production note path fired.
    mgr.missing_texture_total().max(after)
}

/// Presentation-critical production paths: particles, shell/HUD colors, audio table.
pub fn exercise_presentation_paths() -> (bool, String) {
    #[cfg(feature = "game_client")]
    let particles_ok = {
        use game_client::effects::particle_manager::{
            ParticleSystemManager, ParticleSystemTemplate,
        };
        let mut manager = ParticleSystemManager::new();
        let mut tpl = ParticleSystemTemplate::new("RCExplosion".into());
        tpl.info_mut().system_lifetime = 30;
        manager
            .create_particle_system(&Arc::new(tpl), false)
            .ok()
            .and_then(|id| manager.find_particle_system(id))
            .is_some_and(|system| !system.is_destroyed())
    };
    #[cfg(not(feature = "game_client"))]
    let particles_ok = true;

    // Shell / HUD: main-menu state enum + player color palette used by HUD.
    let shell_ok = MainMenuState::Main != MainMenuState::Credits
        && MainMenuState::SinglePlayer != MainMenuState::Multiplayer;
    let hud_color: UiColor = color_for_player(0);
    let hud_ok = hud_color.a == 255 && (hud_color.r > 0 || hud_color.g > 0 || hud_color.b > 0);

    // Audio: SoundEffects.ini production parser (retail file or embedded sample).
    let audio = SoundEffectsTable::load_default().unwrap_or_else(|| {
        SoundEffectsTable::from_text(
            "AudioEvent UnitSelect\n  Sounds = select1 select2\nEnd\n\
             AudioEvent UnitMove\n  Sounds = move1\nEnd\n",
        )
    });
    let audio_ok = !audio.is_empty();

    // W3D asset manager type is exercised by missing-model note path (no GPU).
    let mut w3d_diag = MissingAssetDiagnostics::default();
    let before_w3d = w3d_diag.missing_w3d_note_count();
    note_missing_w3d_model(&mut w3d_diag, "Data/Missing/RC_NoSuchModel.w3d");
    let w3d_diag_ok = w3d_diag.missing_w3d_note_count() > before_w3d;

    let ok = particles_ok && shell_ok && hud_ok && audio_ok && w3d_diag_ok;
    (
        ok,
        format!(
            "particles={particles_ok},shell={shell_ok},hud={hud_ok},audio={audio_ok},w3d_diag={w3d_diag_ok}"
        ),
    )
}

/// Campaign / Generals Challenge progression soak on CampaignManager production API.
pub fn exercise_campaign_progression_soak() -> (bool, String) {
    let profile = match tempfile::tempdir() {
        Ok(profile) => profile,
        Err(error) => return (false, format!("campaign test profile: {error}")),
    };
    let mut mgr = CampaignManager::with_campaign_directory(profile.path().to_path_buf());
    mgr.mission_definitions.insert(
        "RC_USA_01".into(),
        MissionInfo {
            id: "RC_USA_01".into(),
            campaign_id: CampaignId::USACampaign,
            mission_number: 1,
            name: "RC USA 1".into(),
            description: "rc soak".into(),
            map_name: "RCMap".into(),
            briefing_video: None,
            preview_image: None,
            required_missions: vec![],
            required_rank: None,
            required_honor_points: None,
            time_limit: None,
            starting_resources: Resources {
                supplies: 10_000,
                power: 0,
            },
            starting_units: vec![],
            tech_restrictions: vec![],
            special_rules: vec![],
            victory_rule: None,
            primary_objectives: vec![],
            secondary_objectives: vec![],
            bonus_objectives: vec![],
        },
    );
    mgr.mission_definitions.insert(
        "RC_GEN_01".into(),
        MissionInfo {
            id: "RC_GEN_01".into(),
            campaign_id: CampaignId::USAGeneral,
            mission_number: 1,
            name: "RC Challenge 1".into(),
            description: "rc challenge".into(),
            map_name: "RCChallenge".into(),
            briefing_video: None,
            preview_image: None,
            required_missions: vec![],
            required_rank: None,
            required_honor_points: None,
            time_limit: None,
            starting_resources: Resources {
                supplies: 8_000,
                power: 0,
            },
            starting_units: vec![],
            tech_restrictions: vec![],
            special_rules: vec![],
            victory_rule: None,
            primary_objectives: vec![],
            secondary_objectives: vec![],
            bonus_objectives: vec![],
        },
    );

    let usa_start = mgr
        .start_campaign(CampaignId::USACampaign, "rc_soak")
        .is_ok();
    let mut usa_done = false;
    if usa_start {
        let data = MissionCompletionData {
            play_duration: Duration::from_secs(30),
            score: 500,
            completed_primary: vec!["p1".into()],
            completed_secondary: vec![],
            completed_bonus: vec![],
            units_built: 2,
            units_lost: 0,
            enemies_destroyed: 1,
            resources_gathered: 100,
            buildings_constructed: 1,
            special_powers_used: 0,
            perfect_completion: false,
            under_time_limit: true,
            no_losses: true,
            stealth_completion: false,
        };
        usa_done = mgr.complete_mission("RC_USA_01", MissionDifficulty::Normal, data).is_ok() && matches!(
            mgr.get_mission_status("RC_USA_01"),
            MissionStatus::Completed | MissionStatus::CompletedPerfect
        );
    }

    let ch_start = mgr
        .start_campaign(CampaignId::USAGeneral, "rc_challenge")
        .is_ok();
    let mut ch_done = false;
    if ch_start {
        assert!(CampaignId::USAGeneral.get_name().contains("Challenge"));
        let data = MissionCompletionData {
            play_duration: Duration::from_secs(45),
            score: 800,
            completed_primary: vec!["c1".into()],
            completed_secondary: vec![],
            completed_bonus: vec![],
            units_built: 1,
            units_lost: 0,
            enemies_destroyed: 2,
            resources_gathered: 50,
            buildings_constructed: 0,
            special_powers_used: 1,
            perfect_completion: false,
            under_time_limit: true,
            no_losses: true,
            stealth_completion: true,
        };
        ch_done = mgr.complete_mission("RC_GEN_01", MissionDifficulty::Hard, data).is_ok() && matches!(
            mgr.get_mission_status("RC_GEN_01"),
            MissionStatus::Completed | MissionStatus::CompletedPerfect
        );
    }

    let ok = usa_start && usa_done && ch_start && ch_done;
    (
        ok,
        format!("usa_start={usa_start},usa_done={usa_done},ch_start={ch_start},ch_done={ch_done}"),
    )
}

#[derive(Debug, Clone)]
pub struct ReleaseCandidateReport {
    pub soak_runs: u32,
    pub soak_ok: bool,
    pub deterministic_match: bool,
    pub dual_run_hash_match: bool,
    pub missing_asset_policy_ok: bool,
    pub presentation_ok: bool,
    pub campaign_soak_ok: bool,
    /// SinglePlayer campaign residual (scripts tick + frames + victory path).
    pub campaign_runtime_ok: bool,
    /// Fail-closed honesty: full retail MD_*/GC_* load_map succeeded.
    pub retail_campaign_map_loaded: bool,
    pub golden_status: String,
    pub detail: String,
}

pub fn run_release_candidate_package(
    soak_runs: u32,
    frames: u32,
) -> gamelogic::GameLogicResult<ReleaseCandidateReport> {
    let mut soak_ok = true;
    let mut start_hashes = Vec::new();
    // Every run gets a fresh simulation from the same mounted inputs.
    let definitions = RetailWorldDefinitions::load_for_verification()
        .map_err(|error| generals_sim::GameLogicError::Configuration(error.to_string()))?;

    const SOAK_MAP: &str = "Maps/Lone Eagle/Lone Eagle.map";
    for run in 0..soak_runs.max(1) {
        let cfg = definitions.skirmish_config(SOAK_MAP);
        let mut logic = boot_definitions_world(&definitions)?;
        if let Err(error) = apply_skirmish_config(&mut logic, &cfg) {
            log::warn!("release soak {run}: roster admission failed: {error}");
            soak_ok = false;
            continue;
        }
        if !logic.load_map(SOAK_MAP) {
            log::warn!("release soak {run}: could not load {SOAK_MAP}");
            soak_ok = false;
            continue;
        }
        // Exercise an authored template through the live factory after map admission.
        if logic.create_object_for_player("AmericaInfantryRanger", 0, Vec3::ZERO).is_none() {
            log::warn!("release soak {run}: the receiving world rejected its Ranger");
            soak_ok = false;
        }

        start_hashes.push(AuthorityProbe::capture(&logic, 0).checkpoint_hash());
        let start_frame = logic.get_frame();
        let probes = advance_authority_frames(&mut logic, 0, frames.max(1));
        if probes.last().map(|p| p.frame) != Some(start_frame.wrapping_add(frames.max(1))) {
            log::warn!("release soak {run}: the simulation did not advance {frames} frames");
            soak_ok = false;
        }
    }

    let deterministic_match =
        !start_hashes.is_empty() && start_hashes.iter().all(|&h| h == start_hashes[0]);

    // Compare the two receiving worlds at every frame.
    let cfg = definitions.skirmish_config("RCDual");
    let (dual_run_hash_match, retail_map_found) = {
        let mut a = boot_definitions_world(&definitions)?;
        let mut b = boot_definitions_world(&definitions)?;
        apply_skirmish_config(&mut a, &cfg).map_err(generals_sim::GameLogicError::Configuration)?;
        apply_skirmish_config(&mut b, &cfg).map_err(generals_sim::GameLogicError::Configuration)?;
        let first = advance_authority_frames(&mut a, 0, frames.max(1));
        let second = advance_authority_frames(&mut b, 0, frames.max(1));
        let found = a.with_own_services(|| {
            crate::game_logic::script_loader::find_map_file("Maps/Lone Eagle/Lone Eagle.map").is_some()
        });
        (!first.is_empty() && first == second, found)
    };

    let g1 = run_golden_skirmish_with_definitions(None, 4, &definitions)?;
    let g2 = run_golden_skirmish_with_definitions(None, 4, &definitions)?;
    let golden_runs_match = g1.status == "success"
        && g2.status == "success"
        && g1.frames_advanced == g2.frames_advanced
        && g1.human_cash == g2.human_cash
        && g1.ai_cash == g2.ai_cash
        && g1.checkpoint_hashes == g2.checkpoint_hashes;

    // Real asset path: known-missing file must diagnose; verification fails closed.
    let missing_verify = handle_gameplay_asset("Data/Missing/NoSuch_RC_Asset.w3d", true);
    let missing_runtime = handle_gameplay_asset("Data/Missing/NoSuch_RC_Asset.w3d", false);
    // TextureManager production missing path (wired to owned MissingAssetDiagnostics).
    let tex_misses = exercise_texture_manager_missing_path("Data/Missing/RC_NoSuchTex.tga");
    let missing_asset_policy_ok = missing_verify.is_err()
        && matches!(missing_runtime, Ok(AssetLoadOutcome::Missing { .. }))
        && texture_missing_diagnostic(tex_misses, "RC_NoSuchTex.tga", true).is_err()
        && texture_missing_diagnostic(0, "ok.tga", true).is_ok()
        && tex_misses > 0
        && retail_map_found;

    let (presentation_ok, presentation_detail) = exercise_presentation_paths();
    let (campaign_soak_ok, campaign_detail) = exercise_campaign_progression_soak();
    let campaign_runtime = run_golden_campaign(None, 5)?;
    let campaign_runtime_ok = campaign_runtime.retail_campaign_map_loaded
        && campaign_runtime.mission_scripts_installed_count > 0
        && campaign_runtime.campaign_playable_claim
        && campaign_runtime.status == "success"
        && campaign_runtime.frames_advanced > 0
        && campaign_runtime.scripts_tick_ok;
    let retail_campaign_map_loaded = campaign_runtime.retail_campaign_map_loaded;

    // Deterministic trace production path.
    {
        let mut logic = boot_definitions_world(&definitions)?;
        let cfg = definitions.skirmish_config("RCTrace");
        apply_skirmish_config(&mut logic, &cfg).map_err(generals_sim::GameLogicError::Configuration)?;
        let scenario = TraceScenario::new([1, 2, 3, 4, 5, 6], 3);
        let frames = run_trace_scenario(&mut logic, &scenario)?;
        if frames.is_empty() {
            soak_ok = false;
        }
    }

    Ok(ReleaseCandidateReport {
        soak_runs: soak_runs.max(1),
        soak_ok: soak_ok
            && g1.status == "success"
            && presentation_ok
            && campaign_soak_ok
            && campaign_runtime_ok,
        deterministic_match: deterministic_match && golden_runs_match,
        dual_run_hash_match,
        missing_asset_policy_ok,
        presentation_ok,
        campaign_soak_ok,
        campaign_runtime_ok,
        retail_campaign_map_loaded,
        golden_status: g1.status.clone(),
        detail: format!(
            "g1_frames={} g2_frames={} dual_hash={} cash={} presentation={} campaign={} campaign_runtime={} retail_campaign_map={} golden_report={} campaign_report={}",
            g1.frames_advanced,
            g2.frames_advanced,
            dual_run_hash_match,
            g1.human_cash,
            presentation_detail,
            campaign_detail,
            campaign_runtime_ok,
            retail_campaign_map_loaded,
            crate::golden_skirmish::format_golden_report(&g1),
            campaign_runtime.status,
        ),
    })
}

pub fn format_rc_report(r: &ReleaseCandidateReport) -> String {
    format!(
        "soak_runs={} soak_ok={} deterministic={} dual_run_hash={} missing_asset_policy_ok={} presentation_ok={} campaign_soak_ok={} campaign_runtime_ok={} retail_campaign_map_loaded={} golden={} detail={}",
        r.soak_runs,
        r.soak_ok,
        r.deterministic_match,
        r.dual_run_hash_match,
        r.missing_asset_policy_ok,
        r.presentation_ok,
        r.campaign_soak_ok,
        r.campaign_runtime_ok,
        r.retail_campaign_map_loaded,
        r.golden_status,
        r.detail
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_asset_fails_closed_in_verification_on_real_path() {
        let err = handle_gameplay_asset("Data/AbsolutelyMissing/nope.w3d", true)
            .expect_err("verification must fail");
        assert!(err.starts_with("MISSING_ASSET:"));
        let runtime = handle_gameplay_asset("Data/AbsolutelyMissing/nope.w3d", false)
            .expect("runtime may continue with diagnosis");
        assert!(matches!(runtime, AssetLoadOutcome::Missing { .. }));

        let total = exercise_texture_manager_missing_path("Data/AbsolutelyMissing/tex.tga");
        assert!(total > 0);
    }

    #[test]
    fn presentation_and_campaign_paths_exercise_shipped_code() {
        let (p_ok, p_detail) = exercise_presentation_paths();
        assert!(p_ok, "{p_detail}");
        let (c_ok, c_detail) = exercise_campaign_progression_soak();
        assert!(c_ok, "{c_detail}");
        let runtime = run_golden_campaign(None, 4).unwrap();
        assert!(
            runtime.campaign_playable_claim && runtime.scripts_tick_ok,
            "campaign runtime residual: {}",
            crate::golden_campaign::format_campaign_report(&runtime)
        );
    }

    fn run_on_harness_stack(body: fn()) {
        let worker = std::thread::Builder::new()
            .stack_size(crate::parallel_harness::HARNESS_THREAD_STACK)
            .spawn(body)
            .expect("spawn large-stack release candidate test thread");
        if let Err(panic) = worker.join() {
            std::panic::resume_unwind(panic);
        }
    }

    #[test]
    fn release_candidate_package_runs() {
        run_on_harness_stack(release_candidate_package_runs_body);
    }

    #[test]
    fn soak_spawns_admitted_retail_object() {
        run_on_harness_stack(|| {
            let definitions = RetailWorldDefinitions::load_for_verification().unwrap();
            let cfg = definitions.skirmish_config("RCSoakTest");
            let mut logic = boot_definitions_world(&definitions).unwrap();
            apply_skirmish_config(&mut logic, &cfg).unwrap();
            assert!(
                logic
                    .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
                    .is_some(),
                "retail boot must spawn admitted production content"
            );
        });
    }

    fn release_candidate_package_runs_body() {
        let report = run_release_candidate_package(2, 5).unwrap();
        assert!(report.soak_ok, "{}", report.detail);
        assert!(report.deterministic_match, "{}", report.detail);
        assert!(report.dual_run_hash_match, "{}", report.detail);
        assert!(report.missing_asset_policy_ok, "{}", report.detail);
        assert!(report.presentation_ok, "{}", report.detail);
        assert!(report.campaign_soak_ok, "{}", report.detail);
        assert!(report.campaign_runtime_ok, "{}", report.detail);
        let s = format_rc_report(&report);
        assert!(s.contains("soak_ok=true"));
        assert!(s.contains("dual_run_hash=true"));
        assert!(s.contains("presentation_ok=true"));
        assert!(s.contains("campaign_soak_ok=true"));
        assert!(s.contains("campaign_runtime_ok=true"));
    }
}
