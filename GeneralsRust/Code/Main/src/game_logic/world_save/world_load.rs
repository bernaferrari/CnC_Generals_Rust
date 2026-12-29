//! Admission of a decoded map into one receiving world.
use super::script_loader::{ChunkyMap, InstalledMapSettings, MapMetadata, PlacedObject};
use super::*;
use crate::game_logic::NativeMapAdmission;
use crate::save_load::CampaignMapContext;
use game_engine::common::{audio::script_policy::ScriptAudioPolicy, random_value::RandomState};
use generals_game_domain::AIDifficulty;
use generals_sim::terrain::WaterGridState;

#[path = "world_load/placement.rs"]
mod placement;
#[path = "world_load/settings.rs"]
mod settings;

pub(super) type MapProgress<'a> =
    dyn FnMut(&mut RandomState, &ScriptAudioPolicy, f32, &str) -> Result<(), String> + 'a;

pub(super) struct MapRequest<'a> {
    map_name: &'a str,
    // Savegames load geometry from the extracted map and companion INIs
    // from the pristine source (GameLogic.cpp:2367–2419).
    definition_source: Option<&'a str>,
    difficulty: Option<AIDifficulty>,
    campaign: CampaignMapContext,
}

pub(super) fn map_effects<'a>(
    native: &'a mut Option<&mut dyn NativeMapAdmission>,
) -> ScriptPresentationEffects<'a> {
    native
        .as_mut()
        .map(|native| native.effects())
        .unwrap_or_default()
}

fn admission_succeeded(result: Result<bool, String>) -> bool {
    result.unwrap_or_else(|error| {
        log::error!("Map admission failed: {error}");
        false
    })
}

fn milestones(
    mut progress: impl FnMut(f32, &str),
) -> impl FnMut(&mut RandomState, &ScriptAudioPolicy, f32, &str) -> Result<(), String> {
    move |_, _, value, phase| {
        progress(value, phase);
        Ok(())
    }
}

impl GameLogic {
    pub(super) fn map_progress(
        &mut self,
        report: &mut MapProgress<'_>,
        value: f32,
        phase: &str,
    ) -> Result<(), String> {
        report(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            value,
            phase,
        )
    }

    fn map_difficulty(&self) -> Option<AIDifficulty> {
        self.script_interpreter()
            .map(|runtime| runtime.frame().difficulty)
    }

    /// Install the one-shot worker decode for the next requested map load.
    /// The preload is input, not a cache: the matching attempt consumes it and
    /// any mismatched attempt drops it instead of reusing stale bytes.
    pub(crate) fn install_owned_chunky_map_preload(
        &mut self,
        map_name: &str,
        preload: crate::game_logic::script_loader::OwnedChunkyMapPreload,
    ) {
        self.scenario.map_load.preloaded_owned_chunky_map = Some((map_name.to_owned(), preload));
    }

    fn take_owned_chunky_map_preload(
        &mut self,
        map_name: &str,
    ) -> Option<crate::game_logic::script_loader::OwnedChunkyMapPreload> {
        let (expected, preload) = self.scenario.map_load.preloaded_owned_chunky_map.take()?;
        (expected == map_name).then_some(preload)
    }

    /// Replay commands belong to their recorded map; never substitute another match.
    #[cfg(test)]
    pub(crate) fn load_recorded_map_with_progress<F>(
        &mut self,
        map: &str,
        progress: F,
    ) -> Option<String>
    where
        F: FnMut(f32, &str),
    {
        self.load_map_with_progress(map, progress)
            .then(|| map.to_owned())
    }

    /// Load a map without external progress reporting.
    pub fn load_map(&mut self, map_name: &str) -> bool {
        self.load_map_with_progress(map_name, |_, _| {})
    }

    pub fn load_map_with_progress<F>(&mut self, map_name: &str, progress: F) -> bool
    where
        F: FnMut(f32, &str),
    {
        self.load_map_with_progress_and_native(map_name, progress, None)
    }

    pub(crate) fn load_map_with_progress_and_native<F>(
        &mut self,
        map_name: &str,
        progress: F,
        native: Option<&mut dyn NativeMapAdmission>,
    ) -> bool
    where
        F: FnMut(f32, &str),
    {
        admission_succeeded(self.load_map_with_progress_and_native_checked(
            map_name,
            milestones(progress),
            native,
        ))
    }

    pub fn load_map_with_campaign_context(
        &mut self,
        map_name: &str,
        campaign: CampaignMapContext,
    ) -> bool {
        admission_succeeded(
            self.load_map_with_campaign_context_and_progress_and_native_checked(
                map_name,
                campaign,
                |_, _, _, _| Ok(()),
                None,
            ),
        )
    }

    pub(crate) fn load_map_with_progress_and_native_checked<F>(
        &mut self,
        map_name: &str,
        progress: F,
        native: Option<&mut dyn NativeMapAdmission>,
    ) -> Result<bool, String>
    where
        F: FnMut(&mut RandomState, &ScriptAudioPolicy, f32, &str) -> Result<(), String>,
    {
        self.load_map_with_campaign_context_and_progress_and_native_checked(
            map_name,
            CampaignMapContext::default(),
            progress,
            native,
        )
    }

    pub(crate) fn load_map_with_campaign_context_and_progress_and_native_checked<F>(
        &mut self,
        map_name: &str,
        campaign: CampaignMapContext,
        mut progress: F,
        native: Option<&mut dyn NativeMapAdmission>,
    ) -> Result<bool, String>
    where
        F: FnMut(&mut RandomState, &ScriptAudioPolicy, f32, &str) -> Result<(), String>,
    {
        let request = MapRequest {
            map_name,
            definition_source: None,
            campaign,
            difficulty: self.map_difficulty(),
        };
        self.load_map_attempt(request, None, native, &mut progress)
    }

    #[cfg(test)]
    pub(crate) fn load_map_with_definition_source(&mut self, map_name: &str, source: &str) -> bool {
        admission_succeeded(
            self.load_map_with_definition_source_and_water_delivery_and_native_checked(
                map_name, source, None, None,
            ),
        )
    }

    #[cfg(test)]
    pub(crate) fn load_map_with_definition_source_and_water_delivery_and_native_checked(
        &mut self,
        map_name: &str,
        source: &str,
        water_delivery: Option<&mut dyn FnMut(&WaterGridState)>,
        native: Option<&mut dyn NativeMapAdmission>,
    ) -> Result<bool, String> {
        self.load_map_with_campaign_context_and_definition_source_and_water_delivery_and_native_checked(
            map_name, source, CampaignMapContext::default(), water_delivery, native,
        )
    }

    pub(crate) fn load_map_with_campaign_context_and_definition_source_and_water_delivery_and_native_checked(
        &mut self,
        map_name: &str,
        source: &str,
        campaign: CampaignMapContext,
        water_delivery: Option<&mut dyn FnMut(&WaterGridState)>,
        native: Option<&mut dyn NativeMapAdmission>,
    ) -> Result<bool, String> {
        let request = MapRequest {
            map_name,
            definition_source: Some(source),
            campaign,
            difficulty: self.map_difficulty(),
        };
        self.load_map_attempt(request, water_delivery, native, &mut |_, _, _, _| Ok(()))
    }

    /// Load a requested map, then an explicit fallback, returning the identity
    /// that actually loaded. `None` means neither attempt produced a playable
    /// map; it is deliberately not an alias for the fallback name.
    #[inline]
    pub fn load_map_or_fallback(&mut self, map_name: &str, fallback: &str) -> Option<String> {
        self.load_map_or_fallback_with_progress(map_name, fallback, |_progress, _phase| {})
    }

    /// Load a requested map, then an explicit fallback, while exposing the
    /// real map-load milestones from each attempt. The fallback order and
    /// successful-tail requirement intentionally match `load_map_or_fallback`.
    #[inline]
    pub fn load_map_or_fallback_with_progress<F>(
        &mut self,
        map_name: &str,
        fallback: &str,
        report_progress: F,
    ) -> Option<String>
    where
        F: FnMut(f32, &str),
    {
        self.load_map_or_fallback_with_progress_and_native(
            map_name,
            fallback,
            report_progress,
            None,
        )
    }

    pub fn load_map_or_fallback_with_progress_and_native<F>(
        &mut self,
        map_name: &str,
        fallback: &str,
        report_progress: F,
        native: Option<&mut dyn NativeMapAdmission>,
    ) -> Option<String>
    where
        F: FnMut(f32, &str),
    {
        self.load_map_or_fallback_with_progress_and_native_checked(
            map_name,
            fallback,
            milestones(report_progress),
            native,
        )
        .unwrap_or_else(|error| {
            log::error!("Map fallback admission failed: {error}");
            None
        })
    }

    pub(crate) fn load_map_or_fallback_with_progress_and_native_checked<F>(
        &mut self,
        map_name: &str,
        fallback: &str,
        progress: F,
        native: Option<&mut dyn NativeMapAdmission>,
    ) -> Result<Option<String>, String>
    where
        F: FnMut(&mut RandomState, &ScriptAudioPolicy, f32, &str) -> Result<(), String>,
    {
        self.load_map_or_fallback_with_campaign_contexts_and_progress_and_native_checked(
            map_name,
            fallback,
            CampaignMapContext::default(),
            CampaignMapContext::default(),
            progress,
            native,
        )
    }

    pub(crate) fn load_map_or_fallback_with_campaign_contexts_and_progress_and_native_checked<F>(
        &mut self,
        map_name: &str,
        fallback: &str,
        requested_campaign: CampaignMapContext,
        fallback_campaign: CampaignMapContext,
        mut progress: F,
        mut native: Option<&mut dyn NativeMapAdmission>,
    ) -> Result<Option<String>, String>
    where
        F: FnMut(&mut RandomState, &ScriptAudioPolicy, f32, &str) -> Result<(), String>,
    {
        // A rejected attempt resets the interpreter. Both choices must
        // inherit the receiving difficulty captured before either reset.
        let difficulty = self.map_difficulty();
        let requested = (map_name, requested_campaign);
        let alternative = (map_name != fallback).then_some((fallback, fallback_campaign));
        for (map_name, campaign) in std::iter::once(requested).chain(alternative) {
            let request = MapRequest {
                map_name,
                definition_source: None,
                difficulty,
                campaign,
            };
            let receiver = native
                .as_mut()
                .map(|host| &mut **host as &mut dyn NativeMapAdmission);
            if self.load_map_attempt(request, None, receiver, &mut progress)?
                && self.scenario.map_load.map_loaded
            {
                return Ok(Some(self.scenario.map_load.map_name.clone()));
            }
        }
        self.scenario.map_load.map_name.clear();
        self.scenario.map_load.map_loaded = false;
        Ok(None)
    }

    pub(super) fn load_map_contents(
        &mut self,
        request: MapRequest<'_>,
        water_delivery: Option<&mut dyn FnMut(&WaterGridState)>,
        mut native: Option<&mut dyn NativeMapAdmission>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<bool, String> {
        let map_name = request.map_name;
        let preloaded_chunky = self.take_owned_chunky_map_preload(map_name);
        if !self.begin_map_admission() {
            return Ok(false);
        }
        let mut profile = crate::save_load::load_profile::LoadProfile::start();
        self.map_progress(report_progress, 0.26, "Preparing map data")?;
        log::info!("Loading map: {}", map_name);
        let load_started = Instant::now();
        if let Err(error) = self.reset_map_contents(&request) {
            log::error!("{error}");
            return Ok(false);
        }

        profile.mark("map_reset");
        self.map_progress(report_progress, 0.30, "Resolving map resources")?;
        let application_assets = self.application_assets();
        let chunky_result =
            Self::decode_map_input(map_name, preloaded_chunky, application_assets.as_deref());
        let chunky = match chunky_result {
            Ok(chunky) => chunky,
            Err(error) => {
                log::error!("Cannot decode map '{map_name}': {error}");
                return Ok(false);
            }
        };
        profile.mark("map_decode");
        if let Some(chunky) = chunky.as_ref() {
            let Some(settings) = self.read_and_admit_map_settings(
                &request,
                chunky,
                application_assets.as_deref(),
                report_progress,
            )?
            else {
                return Ok(false);
            };
            profile.mark("map_settings");
            if !self.build_authored_map(
                &request,
                chunky,
                &settings,
                water_delivery,
                &mut native,
                report_progress,
            )? {
                return Ok(false);
            }
        } else if application_assets.is_none() && matches!(map_name, "TestMap" | "demo_map") {
            log::warn!("Map '{map_name}' not found on disk; using built-in test layout");
            self.create_test_map();
        } else {
            log::warn!("Map '{}' not found on disk", map_name);
            return Ok(false);
        }

        profile.mark("map_construction");
        if !self.activate_loaded_map(&request, chunky.as_ref(), &mut native, report_progress)? {
            return Ok(false);
        }
        profile.mark("map_activation");
        let seconds = load_started.elapsed().as_secs_f32();
        log::info!("Map loaded successfully in {seconds:.2}s");
        Ok(true)
    }

    fn decode_map_input(
        map_name: &str,
        preloaded_chunky: Option<crate::game_logic::script_loader::OwnedChunkyMapPreload>,
        application_assets: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
    ) -> crate::game_logic::script_loader::OwnedChunkyMapPreload {
        if let Some(preloaded) = preloaded_chunky {
            preloaded
        } else if let Some(assets) = application_assets {
            let mut assets = crate::lock_or_recover(assets);
            super::script_loader::load_owned_chunky_map(assets.archive_file_system_mut(), map_name)
        } else {
            super::script_loader::load_chunky_map(map_name)
        }
    }

    /// The one-shot preload has been consumed, even for a rejected attempt.
    /// Do not reset the interpreter while the old world still owns callbacks.
    fn begin_map_admission(&mut self) -> bool {
        if !self.objects.registered_is_empty() || self.has_pending_object_removals() {
            log::error!("Map contents require completed outgoing Object retirement");
            return false;
        }
        if self
            .definitions
            .object_content
            .receiving_module_content
            .is_some()
            && self
                .definitions
                .object_content
                .receiving_template_baseline
                .is_none()
        {
            log::error!("Receiving map admission has no accepted host template baseline");
            return false;
        }
        // The interpreter belongs to the session even when map decoding fails.
        // A loan must be returned before destructive map admission can begin.
        let Some(interpreter) = self.script_interpreter_mut() else {
            log::error!("Map admission requires the receiving script interpreter to be returned");
            return false;
        };
        // ScriptEngine.cpp:5252–5405 resets map state and retains debug controls.
        interpreter.reset_for_map();
        true
    }

    fn build_authored_map(
        &mut self,
        request: &MapRequest<'_>,
        chunky: &ChunkyMap,
        settings: &Arc<InstalledMapSettings>,
        water_delivery: Option<&mut dyn FnMut(&WaterGridState)>,
        native: &mut Option<&mut dyn NativeMapAdmission>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<bool, String> {
        self.admit_map_starting_cash(settings.metadata.default_starting_cash);
        self.map_progress(
            report_progress,
            0.40,
            if self.rules.match_rules.game_mode == GameMode::Shell {
                "Syncing shell runtime"
            } else {
                "Syncing runtime objects"
            },
        )?;
        let sync_started = Instant::now();
        let Some(authored_terrain) = self
            .sync_legacy_runtime_from_fast_chunky_with_water_delivery(
                &chunky.source,
                chunky,
                request.difficulty,
                water_delivery,
                native
                    .as_mut()
                    .map(|native| &mut **native as &mut dyn NativeMapAdmission),
                Some(&settings.metadata),
                &mut *report_progress,
            )?
        else {
            return Ok(false);
        };
        log::info!(
            "Map '{}' legacy runtime sync finished in {:.2}s (fast path)",
            request.map_name,
            sync_started.elapsed().as_secs_f32()
        );

        self.map_progress(report_progress, 0.46, "Preparing terrain heightmap")?;
        if !self.prepare_authored_map_grid(&settings.metadata, authored_terrain) {
            return Ok(false);
        }
        if !self.spawn_authored_placements(request.map_name, settings, native, report_progress)? {
            return Ok(false);
        }
        self.finish_authored_map_bounds(request.map_name, native, report_progress)
    }

    /// Both authored and development maps start scripts before initial vision.
    fn activate_loaded_map(
        &mut self,
        request: &MapRequest<'_>,
        decoded_map: Option<&ChunkyMap>,
        native: &mut Option<&mut dyn NativeMapAdmission>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<bool, String> {
        #[cfg(feature = "game_client")]
        if self.battle.terrain.is_none()
            && let Err(error) = self.load_external_heightmap(native)
        {
            log::error!("Map native child construction rejected: {error}");
            return Ok(false);
        }

        self.start_map_scripts(
            request.map_name,
            decoded_map,
            request.difficulty,
            report_progress,
        )?;
        if !self.start_map_players_and_vision(native)? {
            return Ok(false);
        }
        self.map_progress(report_progress, 0.96, "Map load complete")?;
        Ok(true)
    }

    fn start_map_scripts(
        &mut self,
        map_name: &str,
        decoded_map: Option<&ChunkyMap>,
        map_script_difficulty: Option<AIDifficulty>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<(), String> {
        // C++ Pathfinder::newMap marks the classified grid ready before
        // mission scripts and starting-object creation can move actors.
        self.pathfinding_system.map_ready = true;
        let scripts_started = Instant::now();
        self.map_progress(report_progress, 0.92, "Initializing mission scripts")?;
        self.initialize_scripts_with_map_data_and_difficulty(
            map_name,
            decoded_map,
            map_script_difficulty,
        );
        // C++ GameLogic.cpp:1436-1459 startNewGame always adds the ReplayObserver
        // side (the GAME_REPLAY exclusion is commented out), and :1703-1705
        // permanently reveals the map for it regardless of mode.
        self.install_replay_observer_side();
        self.reveal_replay_observer_map();
        // C++ GameLogic.cpp:1714-1729 occupied observer-template slots get a
        // permanent reveal; other slot players reveal when shroud is off in MP.
        self.reveal_lobby_slot_players_after_map_load();
        if matches!(
            self.rules.match_rules.game_mode,
            GameMode::Skirmish
                | GameMode::Multiplayer
                | GameMode::Lan
                | GameMode::Internet
                | GameMode::Replay
        ) {
            // C++ GameLogic.cpp:1479-1532 startNewGame installs MultiplayerScripts.scb
            // for multiplayer sessions, skirmish, and skirmish/multiplayer replays (numTeams > 1).
            self.install_multiplayer_scripts_if_needed();
        }
        if matches!(self.rules.match_rules.game_mode, GameMode::Replay) {
            self.apply_replay_observer_as_local_player();
        }
        log::info!(
            "Map '{}' script init finished in {:.2}s",
            map_name,
            scripts_started.elapsed().as_secs_f32()
        );
        Ok(())
    }

    fn start_map_players_and_vision(
        &mut self,
        native: &mut Option<&mut dyn NativeMapAdmission>,
    ) -> Result<bool, String> {
        // GameLogic.cpp:1911–1982 places GameInfo slot starters for fresh
        // lobby games. Campaign objects belong to the authored map.
        if self.uses_lobby_side_foundation() && !self.is_loading_saved_snapshot() {
            self.rebind_host_ai_after_map_load();
            // C++ GameLogic.cpp placeObjectAtPosition loop for PlayerTemplate StartingUnitN.
            // Without this, Lone Eagle-style maps keep buildings but no dozers/workers.
            if let Err(error) =
                self.spawn_skirmish_starting_units_with_effects_checked(&mut map_effects(native))
            {
                log::error!("Map starting object rejected: {error}");
                return Ok(false);
            }
        }

        // C++ TerrainLogic.cpp:2589 TheRadar->newMap after bounds, then
        // re-add live objects. Stay off sides_list / polygon.
        self.host_radar_on_map_loaded_with_effects(&mut map_effects(native));

        // GameLogic.cpp2060: initial PartitionManager::update before the
        // first script frame. Constructors only attached dirty modules.
        self.update_owned_partition_with_effects(&mut map_effects(native))
            .map_err(|error| error.to_string())?;

        // GameLogic.cpp:2069-2071 final step: PlayerList::newMap, unless
        // loading a saved game.
        if !self.is_loading_saved_snapshot() {
            self.new_map_owned_ai_with_effects(&mut map_effects(native))
                .map_err(|error| error.to_string())?;
        }

        self.scenario.map_load.map_loaded = true;
        if let Some(draw_sky_box) = self
            .last_parsed_map_settings_ref()
            .and_then(|settings| settings.draw_sky_box)
        {
            self.mission.script_hud.script_skybox_enabled = draw_sky_box;
        }
        // C++ start-of-match: reveal FOW around loaded units/structures
        // immediately so build placement / presentation FOW are not stuck LBC_SHROUD
        // until the first logic tick. Same XZ→shroud mapping as update path.
        self.update_main_crate_vision();
        Ok(true)
    }
}
/// Presentation identity for C++ `W3DBridge::load` (`W3DBridgeBuffer.cpp:182-191`).
/// Unit-separated so map template names stay unambiguous.
pub(crate) fn encode_authored_bridge_visual(
    template_name: &str,
    model_name: &str,
    scale: f32,
    towers: [&str; 4],
) -> String {
    format!(
        "AUTHBR\u{1f}{template_name}\u{1f}{model_name}\u{1f}{scale}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
        towers[0], towers[1], towers[2], towers[3]
    )
}

/// C++ PlayerList.cpp:167-199.
pub(in super::super) fn apply_logic_player_list_relationships(
    logic_list: &mut LogicPlayerList,
    side_dicts: &[Dict],
) {
    let mut name_to_index: HashMap<String, i32> = HashMap::new();
    for dict in side_dicts {
        let name = dict.get_ascii_string(key_player_name());
        if name.is_empty() {
            continue;
        }
        if let Some(player) = logic_list.find_player_by_name(&name) {
            if let Ok(guard) = player.read() {
                name_to_index.insert(name, guard.get_player_index());
            }
        }
    }
    for dict in side_dicts {
        let name = dict.get_ascii_string(key_player_name());
        let Some(&index) = name_to_index.get(&name) else {
            continue;
        };
        let Some(player_arc) = logic_list.get_player(index) else {
            continue;
        };
        let Ok(mut player) = player_arc.write() else {
            continue;
        };
        for token in dict
            .get_ascii_string(key_player_enemies())
            .split_whitespace()
        {
            if let Some(&enemy) = name_to_index.get(token) {
                player.set_player_relationship_by_index(
                    enemy,
                    game_engine::common::game_common::Relationship::Enemies,
                );
            }
        }
        for token in dict
            .get_ascii_string(key_player_allies())
            .split_whitespace()
        {
            if let Some(&ally) = name_to_index.get(token) {
                player.set_player_relationship_by_index(
                    ally,
                    game_engine::common::game_common::Relationship::Allies,
                );
            }
        }
        // C++ PlayerList.cpp:196-199: self & neutral are applied last, after
        // the authored enemy/ally lists, so they always win.
        player.set_player_relationship_by_index(
            index,
            game_engine::common::game_common::Relationship::Allies,
        );
        if index != 0 {
            player.set_player_relationship_by_index(
                0,
                game_engine::common::game_common::Relationship::Neutral,
            );
        }
    }
}

pub(in super::super) fn load_multiplayer_scripts_scb(world: &GameLogic) -> Option<ScriptList> {
    use game_engine::common::system::DataChunkInput;
    use game_engine::common::system::file::FileAccess;
    use generals_sim::scripting::chunk_codec::{
        ScriptListReadInfo, parse_player_scripts_list_chunk,
    };

    const VIRTUAL: &str = "Data\\Scripts\\MultiplayerScripts.scb";
    let common = world.services.world_services.common();
    let data = common
        .application
        .file_system
        .lock()
        .ok()?
        .open_mounted_file(VIRTUAL, FileAccess::READ.combine(FileAccess::BINARY))?
        .read_entire_and_close()
        .ok()?;
    // Both the script opcode table and the decoded names belong to the
    // interpreter receiving the scenario.
    let templates = world.script_interpreter()?.template_lookup();
    let mut names = crate::lock_or_recover(&common.name_key_namespace);
    let mut input = DataChunkInput::with_namespace(data, &mut names);
    let services = world.services.world_services.clone();
    let mut read_info =
        ScriptListReadInfo::with_templates(templates, move || services.allocate_script_group());
    input.register_parser("PlayerScriptsList", "", parse_player_scripts_list_chunk);
    if !input.parse(&mut read_info) {
        return None;
    }
    read_info.lists.into_iter().next().map(|boxed| *boxed)
}

pub(in super::super) fn clear_live_campaign_victorious_for_new_game(world: &GameLogic) {
    if let Some(interpreter) = world.script_interpreter() {
        interpreter.presentation().set_campaign_victorious(false);
    }
}

#[cfg(feature = "game_client")]
pub(in super::super) fn apply_cpp_heightmap_xy_and_border(
    heightmap: &mut game_client::terrain::height_map::HeightMap,
    map_border: i32,
) {
    use generals_sim::terrain::MAP_XY_FACTOR;
    // WorldHeightMap.cpp866-873 preserves the authored border; pre-v3 is zero.
    heightmap.scale = MAP_XY_FACTOR;
    heightmap.border_size = map_border;
}

#[cfg(test)]
mod owned_chunky_preload_tests {
    use super::*;

    #[test]
    fn cancelled_settings_read_stops_before_terrain_and_returns_the_progress_error() {
        let mut out = game_engine::common::system::DataChunkOutput::new();
        out.open_data_chunk("HeightMapData", 3);
        for value in [21, 21, 1, 441] {
            out.write_int(value);
        }
        for _ in 0..441 {
            out.write_byte(3);
        }
        out.close_data_chunk();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("Cancel.map");
        std::fs::write(&path, out.into_ckmp_bytes()).unwrap();
        let mut world = GameLogic::new();
        let mut phases = Vec::new();
        let error = world
            .load_map_with_progress_and_native_checked(
                path.to_str().unwrap(),
                |_, _, progress, phase| {
                    phases.push(progress);
                    if phase == "Reading map settings" {
                        return Err("cancelled by caller".to_owned());
                    }
                    Ok(())
                },
                None,
            )
            .unwrap_err();
        assert_eq!(error, "cancelled by caller");
        assert_eq!(phases, [0.26, 0.30, 0.34, 0.36]);
        assert!(!world.scenario.map_load.map_loaded);
        assert!(world.scenario.map_load.last_map_settings.is_none());
        assert!(world.script_interpreter().is_some());
    }

    #[test]
    fn fallback_deduplicates_equal_names_and_never_retries_a_cancelled_attempt() {
        let missing = "__missing_repeated_map__";
        let mut world = GameLogic::new();
        let mut starts = 0;
        let loaded = world.load_map_or_fallback_with_progress(missing, missing, |_, phase| {
            if phase == "Preparing map data" {
                starts += 1;
            }
        });
        assert_eq!(loaded, None);
        assert_eq!(starts, 1);
        assert!(world.get_current_map_name().is_empty());
        let error = world.load_map_or_fallback_with_progress_and_native_checked(
            missing,
            "TestMap",
            |_, _, _, _| Err("cancelled".to_owned()),
            None,
        );
        assert_eq!(error, Err("cancelled".to_owned()));
        assert!(!world.is_loading_map());
        assert!(!world.scenario.map_load.map_loaded);
    }

    #[test]
    fn owned_chunky_preload_is_keyed_and_consumed_once() {
        let mut world = GameLogic::new();

        world.install_owned_chunky_map_preload("wanted.map", Ok(None));
        assert!(world.take_owned_chunky_map_preload("other.map").is_none());
        // A mismatched lookup drops the one-shot preload instead of leaving
        // bytes alive for a later same-name attempt.
        assert!(world.take_owned_chunky_map_preload("wanted.map").is_none());

        world.install_owned_chunky_map_preload("wanted.map", Ok(None));
        assert!(world.take_owned_chunky_map_preload("wanted.map").is_some());
        assert!(world.take_owned_chunky_map_preload("wanted.map").is_none());
    }
}

#[cfg(test)]
#[path = "map_interpreter_lifetime_tests.rs"]
mod map_interpreter_lifetime_tests;
