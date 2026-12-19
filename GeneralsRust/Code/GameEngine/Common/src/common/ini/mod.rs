#![allow(unused_imports, unused_variables, dead_code)]

use crate::common::language::Language;
use crate::common::rts::player_template::{
    PlayerTemplateStore, get_player_template_store, player_template_store,
};
use log::{info, warn};
use std::sync::{Arc, RwLock};
use std::{
    collections::{BTreeSet, HashSet},
    env, fs,
    path::PathBuf,
};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant as BootInstant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant as BootInstant;


#[cfg(test)]
pub(crate) mod global_fixture;

// INI configuration modules - Batch 1 (Converted)
pub mod ini;
pub mod ini_ai_data;
pub mod ini_animation;
pub mod ini_audio_event_info;
pub mod command_definitions;
pub mod ini_command_button;
pub mod ini_command_set;
pub mod ini_control_bar_scheme;
pub mod ini_crate;

// Batch 2 (Converted)
pub mod ini_audio_settings;
pub mod ini_damage_fx;
pub mod ini_draw_group_info;
pub mod ini_game_data;
pub mod ini_map_cache;
pub mod ini_map_data;
pub mod ini_mapped_image;
pub mod ini_misc_audio;
pub mod ini_model;

// Batch 3 (New parsers - Completed)
pub mod ini_campaign;
pub mod ini_challenge_generals;
pub mod ini_credits;
pub mod ini_eva_event;
pub mod ini_fx_list;
pub mod ini_game_lod;
pub mod ini_language;
pub mod ini_locomotor;
pub mod ini_player_template;
pub mod ini_rank;
pub mod ini_road;
pub mod ini_science;

// Batch 4 (UI/Shell parsers)
pub mod ini_mouse;
pub mod ini_online_chat_colors;
pub mod ini_window_transition;

// Batch 5 (Critical gameplay parsers - newly implemented)
pub mod ini_command_map;
pub mod ini_header_template;
pub mod ini_in_game_ui;
pub mod ini_script;

// Placeholder modules for future batches
pub mod ini_multiplayer;
pub mod ini_object;
pub mod ini_particle_sys;
pub mod ini_special_power;
pub mod ini_terrain;
pub mod ini_terrain_bridge;
pub mod ini_terrain_road;
pub mod ini_video;
pub mod ini_water;
pub mod ini_weapon;
pub mod ini_weather;
pub mod ini_webpage_url;

pub use generals_game_domain::ini::parse_decimal_integer_prefix;

// Re-export main types from the batch 1 modules
pub use ini::{
    FieldParse, INI, INIError, INIFieldParseProc, INILoadType, INIResult, LookupListRec,
    register_block_parser,
};
pub use ini_ai_data::{
    AIData, AiSideBuildList, AiSideInfo, BuildListEntry, SkillSet, get_ai_data_store,
    parse_ai_data_definition,
};
pub use ini_animation::{
    Anim2DCollection, Anim2DMode, Anim2DTemplate, get_anim2d_collection, parse_anim2d_definition,
};
pub use ini_audio_event_info::{
    AudioEventInfo, AudioPriority, AudioType, parse_audio_event_definition,
    parse_dialog_definition, parse_music_track_definition,
};
pub use ini_command_button::{CommandButton, ControlBar, parse_command_button_definition};
pub use ini_command_set::{CommandSet, parse_command_set_definition};
pub use ini_control_bar_scheme::{
    ControlBarScheme, ControlBarSchemeManager, SchemeDrawFunc, SchemeImage,
    ensure_control_bar_scheme_manager, get_control_bar_scheme_manager,
    parse_control_bar_scheme_definition, set_scheme_draw_func,
};
pub use ini_crate::{
    ParsedCrateCreationEntry, ParsedCrateSystem, ParsedCrateTemplate, ensure_crate_system,
    get_crate_system, initialize_crate_system, parse_crate_template_definition,
};

// Re-export main types from batch 2 modules
pub use ini_audio_settings::{
    AudioSettings, MAX_HW_PROVIDERS, SpeakerType, get_audio_settings, get_audio_settings_read,
    get_audio_settings_write, init_global_audio_settings, parse_audio_settings_definition,
};
pub use ini_damage_fx::{DamageFX, DamageFXStore, DamageType, parse_damage_fx_definition};
pub use ini_draw_group_info::{
    Color, DrawGroupInfo, FontInfo, PositionOffset, parse_draw_group_number_definition,
};
pub use ini_game_data::{
    Coord2D, Coord3D, GlobalData, RGBColor, TimeOfDay, Weather, get_global_data, init_global_data,
    parse_game_data_definition,
};
pub use ini_map_cache::{
    MapCache, MapMetaData, MapMetaDataReader, Region3D, WinTimeStamp, parse_map_cache_definition,
};
pub use ini_map_data::{
    MapBounds, MapCamera, MapData, MapEnvironment, MapLighting, parse_map_data_definition,
};
pub use ini_mapped_image::{
    ICoord2D, Image, ImageCollection, ImageStatus, Region2D, get_mapped_image_collection,
    parse_mapped_image_definition,
};
pub use ini_misc_audio::{AudioEventRTS, MiscAudio, parse_misc_audio};
pub use ini_model::{
    Model, ModelAnimation, ModelLOD, ModelManager, ModelMaterial, Vector3D, parse_model_definition,
};
pub use ini_player_template::parse_player_template_definition;

// Re-export main types from batch 3 modules (new parsers)
pub use ini_campaign::{
    Campaign, CampaignStore, MAX_DISPLAYED_UNITS, MAX_OBJECTIVE_LINES, Mission, get_campaign_store,
    get_campaign_store_mut, init_campaign_store, parse_campaign_definition,
};
pub use ini_challenge_generals::{
    ChallengeGenerals, ChallengeGeneralsLoadError, ChallengeGeneralsLoadStatus, GeneralPersona,
    NUM_GENERALS, challenge_generals_load_status, ensure_challenge_generals_loaded,
    get_authored_general_by_template_name, get_challenge_generals, init_challenge_generals,
    parse_challenge_generals_definition,
};
pub use ini_credits::{
    CREDIT_SPACE_OFFSET, CreditStyle, CreditsLine, CreditsManager, get_credits_manager,
    get_credits_manager_mut, init_credits_manager, parse_credits_definition,
};
pub use ini_eva_event::{
    EvaCheckInfo, EvaEventStore, EvaMessage, EvaSideSounds, parse_eva_event_definition,
};
pub use ini_fx_list::{
    DispatchedFxNugget, FXList, FXListError, FXListResult, FXListStore, FXNugget, FxListObjRuntime,
    clear_fx_list_obj_runtime, fx_obj_is_visible, get_fx_list_store, get_fx_list_store_mut,
    register_fx_list_obj_runtime,
};
#[cfg(test)]
pub use ini_fx_list::take_dispatched_fx_nuggets;
pub use ini_game_lod::{
    BenchProfile, ChipsetType, CpuType, DynamicGameLODInfo, DynamicGameLODLevel, GameLODManager,
    LODPresetInfo, MAX_BENCH_PROFILES, MAX_LOD_PRESETS_PER_LEVEL, ParticlePriorityType,
    StaticGameLODInfo, StaticGameLODLevel, get_dynamic_lod_level, get_game_lod_manager,
    get_game_lod_manager_mut, init_game_lod_manager, is_debris_skipped, is_particle_skipped,
    parse_bench_profile, parse_dynamic_game_lod_definition, parse_lod_preset, parse_really_low_mhz,
    parse_static_game_lod_definition, set_dynamic_debris_skip_mask, set_dynamic_lod_level,
};
pub use ini_language::{
    FontDesc, GlobalLanguage, LANGUAGE_FIELD_PARSE_TABLE, get_global_language,
    get_global_language_read, get_global_language_write, init_global_language,
    parse_language_definition,
};
pub use ini_locomotor::{
    LocomotorAppearance, LocomotorBehaviorZ, LocomotorError, LocomotorLoadError, LocomotorPriority,
    LocomotorResult, LocomotorStore, LocomotorSurfaceTypeMask, LocomotorTemplate,
    load_locomotors_from_str,
    parse_locomotor_template_definition,
};
pub use ini_rank::{
    RankError, RankInfo, RankInfoStore, RankResult, get_rank_info_store_mut,
    init_rank_info_store, parse_rank_definition,
};
pub use ini_road::{
    BodyDamageType, BridgeTowerType, TerrainRoadCollection, TerrainRoadError, TerrainRoadResult,
    TerrainRoadType, get_terrain_roads, get_terrain_roads_mut, parse_terrain_bridge_definition,
    parse_terrain_road_definition, try_get_terrain_roads,
};
pub use ini_science::{
    ScienceError, ScienceInfo, ScienceResult, ScienceStore, ScienceType, get_science_store,
    get_science_store_mut, parse_science_definition,
};

// Re-export main types from batch 4 modules (UI/Shell parsers)
pub use ini_mouse::{
    CURSOR_INFO_FIELD_PARSE_TABLE, CursorInfo, MOUSE_SETTINGS_FIELD_PARSE_TABLE, MouseSettings,
    RGBAColorInt, RedrawMode, add_cursor_info, get_cursor_info, get_mouse_settings,
    get_mouse_settings_mut, init_global_mouse_settings, parse_mouse_cursor_definition,
    parse_mouse_definition,
};
pub use ini_online_chat_colors::{
    GSCOLOR_MAX, GSColorIndex, OnlineChatColors, get_online_chat_colors,
    get_online_chat_colors_mut, init_online_chat_colors, parse_online_chat_color_definition,
    register_online_chat_colors_parser,
};
pub use ini_window_transition::{
    TransitionGroup, TransitionStyle, TransitionWindow, WindowTransitionStore,
    get_window_transition_store, get_window_transition_store_mut, init_window_transition_store,
    parse_window_transition_block, parse_window_transition_definition,
};

pub use crate::common::system::Matrix3D;
use crate::common::system::big_file_system::BigFile;

fn push_player_template_ini_file(
    files: &mut Vec<PathBuf>,
    seen: &mut HashSet<PathBuf>,
    path: PathBuf,
) {
    if path.is_file()
        && crate::common::system::install_layout::ini_loose_override_is_authoritative(&path)
    {
        let key = fs::canonicalize(&path).unwrap_or(path.clone());
        if seen.insert(key) {
            files.push(path);
        }
    }
}

fn discover_player_template_ini_files() -> Vec<PathBuf> {
    let mut roots = BTreeSet::new();
    if let Ok(cwd) = env::current_dir() {
        for ancestor in cwd.ancestors() {
            roots.insert(ancestor.to_path_buf());
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(parent) = exe.parent() {
            for ancestor in parent.ancestors() {
                roots.insert(ancestor.to_path_buf());
            }
        }
    }

    let mod_dir = {
        let guard = crate::common::global_data::read();
        guard.writable.mod_dir.clone()
    };
    if !mod_dir.trim().is_empty() {
        let mod_root = PathBuf::from(mod_dir.trim());
        roots.insert(mod_root.clone());
        if let Ok(canonical) = fs::canonicalize(&mod_root) {
            roots.insert(canonical);
        }
    }

    let mut seen = HashSet::new();
    let mut files = Vec::new();
    // The extracted-root scan is invariant within this discovery pass, but it
    // is a bounded recursive filesystem scan over every discovery root.
    // Compute it once instead of rescanning per ancestor root: the admission
    // order below is unchanged, and the dedup `seen` set already dropped
    // every repeat admission after the first root iteration, so the repeated
    // scans never had any observable effect.
    let extracted_roots = crate::common::system::install_layout::extracted_asset_roots();
    for root in roots {
        push_player_template_ini_file(
            &mut files,
            &mut seen,
            root.join("Data/INI/Default/PlayerTemplate.ini"),
        );
        push_player_template_ini_file(
            &mut files,
            &mut seen,
            root.join("Data/INI/PlayerTemplate.ini"),
        );
        for extracted in &extracted_roots {
            push_player_template_ini_file(
                &mut files,
                &mut seen,
                extracted.join("Data/INI/Default/PlayerTemplate.ini"),
            );
            push_player_template_ini_file(
                &mut files,
                &mut seen,
                extracted.join("Data/INI/PlayerTemplate.ini"),
            );
        }
    }
    files
}

/// Scan-once archive lookup shared across the PlayerTemplate load phases.
///
/// `zh_install_roots` performs a bounded recursive scan of the host
/// filesystem, and `BigFile::open` parses the archive index. Both results are
/// invariant within one load attempt, so the two virtual-path lookups (and
/// the empty-candidate retry) share one scan instead of repeating it per
/// lookup. Extraction behavior is unchanged: each virtual path still iterates
/// the same roots in the same order and wins at the first archive holding it;
/// a root whose archive cannot be opened is still skipped for every lookup.
struct PlayerTemplateArchiveLookup {
    roots: Vec<PathBuf>,
    opened: std::collections::HashMap<PathBuf, Option<BigFile>>,
}

impl PlayerTemplateArchiveLookup {
    fn new() -> Self {
        Self {
            roots: crate::common::system::install_layout::zh_install_roots(),
            opened: std::collections::HashMap::new(),
        }
    }

    fn extract(&mut self, virtual_path: &str) -> Option<String> {
        // C++ loads INIs through the virtual file system, which falls back to the
        // .big archives (INIZH.big holds the retail PlayerTemplate.ini). When no
        // loose Data/INI tree exists on this machine, read it straight out of a
        // discovered .big archive.
        for index in 0..self.roots.len() {
            let root = self.roots[index].clone();
            let big_path = ["INIZH.big", "inizh.big"].iter().find_map(|name| {
                crate::common::system::install_layout::find_file_case_insensitive(&root, name)
            });
            let Some(big_path) = big_path else {
                continue;
            };

            let opened = self
                .opened
                .entry(big_path.clone())
                .or_insert_with(|| {
                    let mut big = BigFile::new();
                    if big.open(&big_path).is_ok() {
                        Some(big)
                    } else {
                        None
                    }
                });
            let Some(big) = opened.as_mut() else {
                continue;
            };
            let entry = big
                .entries()
                .iter()
                .find(|entry| {
                    entry
                        .filename
                        .replace('\\', "/")
                        .eq_ignore_ascii_case(virtual_path)
                })
                .cloned();
            let Some(entry) = entry else { continue };
            match big.extract_file_data(&entry) {
                Ok(bytes) => match String::from_utf8(bytes) {
                    Ok(text) => return Some(text),
                    Err(err) => {
                        warn!(
                            "PlayerTemplate.ini in {} not valid UTF-8: {}",
                            big_path.display(),
                            err
                        );
                    }
                },
                Err(err) => {
                    warn!(
                        "Failed extracting PlayerTemplate.ini from {}: {}",
                        big_path.display(),
                        err
                    );
                }
            }
        }
        None
    }
}

#[derive(Clone, Copy)]
enum PlayerTemplateAdmission {
    IfEmpty,
    Replace,
}

/// Admit one completed load attempt under the existing catalog's boundary.
/// Two cold loaders must not invalidate identities from the first admitted one.
fn admit_player_templates(
    catalog: &parking_lot::RwLock<PlayerTemplateStore>,
    candidate: PlayerTemplateStore,
    admission: PlayerTemplateAdmission,
) -> bool {
    let mut store = catalog.write();
    if matches!(admission, PlayerTemplateAdmission::IfEmpty) && !store.is_empty() {
        return false;
    }
    *store = candidate;
    true
}

fn load_player_templates(admission: PlayerTemplateAdmission) {
    let load_start = BootInstant::now();
    let sources = discover_player_template_ini_files();
    let discovery_elapsed = load_start.elapsed();
    let mut archive_elapsed = std::time::Duration::default();
    let mut inline_sources: Vec<String> = Vec::new();
    // The install-layout scan behind the archive fallback is invariant within
    // this load; both virtual-path extraction phases share one lazy lookup
    // instead of rescanning per lookup. The lookup is only built when a phase
    // actually consults archives.
    let mut archive_lookup: Option<PlayerTemplateArchiveLookup> = None;
    if sources.is_empty() {
        // Loose-file precedence kept: archives are only consulted when no
        // loose PlayerTemplate.ini was discovered anywhere.
        let extract_start = BootInstant::now();
        let lookup = archive_lookup.get_or_insert_with(PlayerTemplateArchiveLookup::new);
        for virtual_path in [
            "data/ini/default/playertemplate.ini",
            "data/ini/playertemplate.ini",
        ] {
            if let Some(content) = lookup.extract(virtual_path) {
                inline_sources.push(content);
            }
        }
        archive_elapsed += extract_start.elapsed();
    }
    if sources.is_empty() && inline_sources.is_empty() {
        warn!("No PlayerTemplate.ini sources discovered");
        return;
    }

    // Parsing owns its catalog. Readers continue to see the prior admitted
    // definitions until this attempt is admitted; no parser callback holds this
    // process catalog's write guard.
    let mut candidate = PlayerTemplateStore::new();

    // Default/PlayerTemplate.ini first (Overwrite), then the override.
    for (idx, content) in inline_sources.iter().enumerate() {
        let mut ini = INI::new();
        let result = ini.with_inline_source(content, |ini| {
            ini.parse_current_file_into_player_templates(&mut candidate)
        });
        if let Err(err) = result {
            warn!(
                "Failed parsing archived PlayerTemplate.ini source #{}: {}",
                idx, err
            );
        }
    }

    let mut ini = INI::new();
    for (idx, source) in sources.iter().enumerate() {
        let load_type = if idx == 0 {
            INILoadType::Overwrite
        } else {
            INILoadType::MultiFile
        };
        if let Err(err) = ini.with_file_source(source, load_type, |ini| {
            ini.parse_current_file_into_player_templates(&mut candidate)
        }) {
            warn!(
                "Failed to load PlayerTemplate source '{}': {}",
                source.display(),
                err
            );
        }
    }

    // Retain this Rust bootstrap's archive retry when discovered sources
    // produced no PlayerTemplate records. Source errors still warn and
    // continue; any parsed prefix is retained. Test this attempt's catalog,
    // independently of definitions already published by another loader.
    if candidate.is_empty() {
        let extract_start = BootInstant::now();
        let lookup = archive_lookup.get_or_insert_with(PlayerTemplateArchiveLookup::new);
        for virtual_path in [
            "data/ini/default/playertemplate.ini",
            "data/ini/playertemplate.ini",
        ] {
            let Some(content) = lookup.extract(virtual_path) else {
                continue;
            };
            let mut ini = INI::new();
            let result = ini.with_inline_source(&content, |ini| {
                ini.parse_current_file_into_player_templates(&mut candidate)
            });
            if let Err(err) = result {
                warn!(
                    "Failed parsing archived PlayerTemplate.ini source '{}': {}",
                    virtual_path, err
                );
            }
        }
        archive_elapsed += extract_start.elapsed();
    }
    let candidate_count = candidate.len();
    if !admit_player_templates(&*player_template_store(), candidate, admission) {
        return;
    }
    // Boot profiling: discovery and archive extraction are filesystem-scan
    // phases; the remainder is INI parse/admission. Kept small and targeted
    // so the bootstage decomposition can confirm which phase dominates.
    info!(
        "PlayerTemplate store loaded {} templates from {} loose files and {} archived sources (discovery {}ms, archive {}ms, total {}ms)",
        candidate_count,
        sources.len(),
        inline_sources.len(),
        discovery_elapsed.as_millis(),
        archive_elapsed.as_millis(),
        load_start.elapsed().as_millis()
    );
}

pub fn ensure_player_templates_loaded() {
    let needs_load = {
        let store = get_player_template_store();
        store.is_empty()
    };
    if needs_load {
        load_player_templates(PlayerTemplateAdmission::IfEmpty);
    }
}

/// Initialize all INI subsystems
pub fn initialize_ini_systems() {
    // Batch 1 initialization
    ini_animation::initialize_anim2d_collection();
    ini_command_button::initialize_control_bar();
    ini_command_set::initialize_command_set_manager();
    ini_control_bar_scheme::initialize_control_bar_scheme_manager();
    ini_crate::initialize_crate_system();

    // Batch 2 initialization
    ini_audio_settings::init_global_audio_settings();
    ini_damage_fx::init_global_damage_fx_store();
    ini_draw_group_info::init_global_draw_group_info();
    ini_game_data::init_global_data();
    ini_map_cache::init_global_map_cache();
    ini_map_data::init_global_map_data();
    ini_mapped_image::init_global_mapped_image_collection();
    ini_misc_audio::init_global_misc_audio();
    ini_model::init_global_model_manager();
    load_player_templates(PlayerTemplateAdmission::Replace);

    // Batch 3 initialization (new parsers)
    ini_campaign::init_campaign_store();
    ini_challenge_generals::init_challenge_generals();
    ini_game_lod::init_game_lod_manager();
    // Drop each read guard immediately so later initialization (e.g.
    // `register_online_chat_colors_parser` taking `world_defs.write()`)
    // cannot self-deadlock on grouped `IniStores` locks.
    drop(ini_science::get_science_store());
    drop(ini_road::get_terrain_roads());
    drop(ini_fx_list::get_fx_list_store());

    // Batch 4 initialization (UI/Shell parsers)
    ini_mouse::init_global_mouse_settings();
    ini_online_chat_colors::init_online_chat_colors();
    ini_online_chat_colors::register_online_chat_colors_parser();
    ini_window_transition::init_window_transition_store();

    let _ = crate::game_network::game_info::set_map_players_provider(Arc::new(|map_name: &str| {
        ini_map_cache::get_map_cache()
            .and_then(|cache| cache.get(map_name).map(|meta| meta.num_players))
    }));
    let _ = crate::game_network::game_info::set_multiplayer_settings_provider(Arc::new(|| {
        ini_multiplayer::with_multiplayer_settings(|settings| {
            crate::game_network::game_info::MultiplayerSettingsView {
                show_random_player_template: settings.show_random_player_template,
                show_random_start_pos: settings.show_random_start_pos,
                show_random_color: settings.show_random_color,
                observer_color: settings
                    .get_color_value_by_name("Observer")
                    .map(|value| value as i32),
                random_color: settings
                    .get_color_value_by_name("Random")
                    .map(|value| value as i32),
                color_values: settings
                    .color_definitions
                    .iter()
                    .map(|def| def.get_color() as i32)
                    .collect(),
            }
        })
    }));
    let _ = crate::game_network::game_info::set_game_text_provider(Arc::new(|tag: &str| {
        Language::get_localized_string(tag)
    }));
    let _ = crate::game_network::game_info::set_player_template_display_name_provider(Arc::new(
        |index: i32| {
            if index < 0 {
                return None;
            }
            let store = get_player_template_store();
            store
                .get_nth_player_template(index as usize)
                .map(|template| template.get_display_name().to_string())
        },
    ));
    let _ = ini_map_cache::set_game_text_provider(Arc::new(|tag: &str| {
        Some(Language::get_localized_string(tag))
    }));
}

#[cfg(test)]
mod player_template_loading_tests {
    use super::*;
    use parking_lot::RwLock;

    fn parse_candidate(source: &str) -> PlayerTemplateStore {
        let mut candidate = PlayerTemplateStore::new();
        parse_player_templates_into(&mut candidate, source);
        candidate
    }

    fn parse_player_templates_into(store: &mut PlayerTemplateStore, source: &str) {
        INI::new()
            .with_inline_source(source, |ini| {
                ini.parse_current_file_into_player_templates(store)
            })
            .expect("candidate parses through the production PlayerTemplate dispatch");
    }

    #[test]
    fn player_template_owned_catalog_preserves_exact_names_and_override_order() {
        let mut store = PlayerTemplateStore::new();
        parse_player_templates_into(
            &mut store,
            "pLaYeRtEmPlAtE FactionAmerica\nSide = America\nStartMoney = 1000\n\
             StartingBuilding = AmericaCommandCenter\nEnd\n\
             PlayerTemplate factionAmerica\nSide = Separate\nEnd\n",
        );
        parse_player_templates_into(
            &mut store,
            "PlayerTemplate FactionAmerica\nStartMoney = 5000\nEnd\n\
             PlayerTemplate FactionGLA\nSide = GLA\nEnd\n",
        );
        assert_eq!(store.len(), 3);
        assert_eq!(store.find_template_index("FactionAmerica"), Some(0));
        assert_eq!(store.find_template_index("factionAmerica"), Some(1));
        assert_eq!(store.find_template_index("FactionGLA"), Some(2));
        let america = store.find_template("FactionAmerica").unwrap();
        assert_eq!(america.starting_money.count_money(), 5000);
        assert_eq!(america.starting_building, "AmericaCommandCenter");
        assert_eq!(america.side, "America");
        assert_eq!(
            store.find_template("factionAmerica").unwrap().side,
            "Separate"
        );
    }

    #[test]
    fn player_template_owned_catalog_retains_parsed_prefix_after_source_error() {
        let mut store = PlayerTemplateStore::new();
        let mut ini = INI::new();
        let result = ini.with_inline_source(
            "PlayerTemplate FactionAmerica\nSide = America\nEnd\n\
             PlayerTemplate FactionChina\nSide = China\nStartMoney = invalid\nEnd\n\
             PlayerTemplate FactionUnreached\nSide = Unreached\nEnd\n",
            |ini| ini.parse_current_file_into_player_templates(&mut store),
        );
        assert!(result.is_err());
        // C++ PlayerTemplate.cpp:370-376: a brand-new record only push_backs
        // after initFromINI succeeds; the malformed China def leaves no
        // partial entry. The parsed prefix (America) is retained.
        assert_eq!(store.len(), 1);
        assert_eq!(
            store.find_template("FactionAmerica").unwrap().side,
            "America"
        );
        assert!(store.find_template("FactionChina").is_none());
        assert!(store.find_template("FactionUnreached").is_none());
        // The loader continues to the next source without discarding records
        // already parsed by the existing field dispatch.
        parse_player_templates_into(
            &mut store,
            "PlayerTemplate FactionChina\nStartMoney = 5000\nEnd\n\
             PlayerTemplate FactionGLA\nSide = GLA\nEnd\n",
        );
        assert_eq!(store.len(), 3);
        assert_eq!(store.find_template_index("FactionChina"), Some(1));
        assert_eq!(
            store
                .find_template("FactionChina")
                .unwrap()
                .starting_money
                .count_money(),
            5000
        );
    }

    #[test]
    fn owned_player_template_parse_leaves_published_catalog_unchanged() {
        // Keep a normal read borrow of the existing catalog while parsing.
        // The owned dispatch needs no write access to this publication.
        let published = get_player_template_store();
        let count = published.len();
        let candidate = parse_candidate("PlayerTemplate FactionLocal\nSide = Local\nEnd\n");
        assert_eq!(candidate.len(), 1);
        assert_eq!(
            candidate.find_template("FactionLocal").unwrap().side,
            "Local"
        );
        assert_eq!(published.len(), count);
    }

    #[test]
    fn cold_player_template_admission_keeps_first_complete_catalog() {
        let catalog = RwLock::new(PlayerTemplateStore::new());
        let first = parse_candidate(
            "PlayerTemplate FactionAmerica\nSide = America\nEnd\n\
             PlayerTemplate FactionGLA\nSide = GLA\nEnd\n",
        );
        let second = parse_candidate("PlayerTemplate FactionChina\nSide = China\nEnd\n");
        assert!(
            catalog.read().is_empty(),
            "parsing is not admission"
        );
        assert!(admit_player_templates(
            &catalog,
            first,
            PlayerTemplateAdmission::IfEmpty
        ));
        assert!(!admit_player_templates(
            &catalog,
            second,
            PlayerTemplateAdmission::IfEmpty
        ));
        let retained = catalog.read();
        assert_eq!(retained.len(), 2);
        assert_eq!(retained.find_template_index("FactionAmerica"), Some(0));
        assert_eq!(retained.find_template_index("FactionGLA"), Some(1));
        assert!(retained.find_template("FactionChina").is_none());
    }

    #[test]
    fn explicit_player_template_reload_replaces_once_after_parse() {
        let catalog = RwLock::new(parse_candidate(
            "PlayerTemplate FactionOld\nSide = Old\nEnd\n",
        ));
        let replacement = parse_candidate(
            "PlayerTemplate FactionAmerica\nSide = America\nEnd\n\
             PlayerTemplate FactionGLA\nSide = GLA\nEnd\n",
        );
        assert!(
            catalog
                .read()
                .find_template("FactionOld")
                .is_some()
        );
        assert!(admit_player_templates(
            &catalog,
            replacement,
            PlayerTemplateAdmission::Replace
        ));
        let published = catalog.read();
        assert_eq!(published.len(), 2);
        assert!(published.find_template("FactionOld").is_none());
        assert_eq!(published.find_template_index("FactionAmerica"), Some(0));
        assert_eq!(published.find_template_index("FactionGLA"), Some(1));
        drop(published);

        // Existing reload policy clears the catalog if available sources parse
        // no records; only discovery of no sources leaves it unchanged.
        assert!(admit_player_templates(
            &catalog,
            PlayerTemplateStore::new(),
            PlayerTemplateAdmission::Replace,
        ));
        assert!(catalog.read().is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn concurrent_cold_player_template_loaders_admit_one_complete_catalog() {
        let catalog = RwLock::new(PlayerTemplateStore::new());
        let parsed = std::sync::Barrier::new(3);
        let admit = std::sync::Barrier::new(3);
        std::thread::scope(|scope| {
            let workers: Vec<_> = ["America", "GLA"]
                .into_iter()
                .map(|side| {
                    let catalog = &catalog;
                    let parsed = &parsed;
                    let admit = &admit;
                    scope.spawn(move || {
                        let candidate = parse_candidate(&format!(
                            "PlayerTemplate Faction{side}\nSide = {side}\nEnd\n\
                             PlayerTemplate Faction{side}Observer\nSide = Observer\nEnd\n"
                        ));
                        parsed.wait();
                        admit.wait();
                        (
                            side,
                            admit_player_templates(
                                catalog,
                                candidate,
                                PlayerTemplateAdmission::IfEmpty,
                            ),
                        )
                    })
                })
                .collect();
            parsed.wait();
            assert!(catalog.read().is_empty());
            admit.wait();
            let results: Vec<_> = workers
                .into_iter()
                .map(|worker| worker.join().unwrap())
                .collect();
            assert_eq!(results.iter().filter(|(_, admitted)| *admitted).count(), 1);
            let winner = results.iter().find(|(_, admitted)| *admitted).unwrap().0;
            let loser = results.iter().find(|(_, admitted)| !*admitted).unwrap().0;
            let published = catalog.read();
            assert_eq!(published.len(), 2);
            assert_eq!(
                published.find_template_index(&format!("Faction{winner}")),
                Some(0)
            );
            assert_eq!(
                published.find_template_index(&format!("Faction{winner}Observer")),
                Some(1)
            );
            assert!(
                published
                    .find_template(&format!("Faction{loser}"))
                    .is_none()
            );
        });
    }
}
