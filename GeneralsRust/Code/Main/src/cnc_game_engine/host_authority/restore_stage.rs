use super::*;

use crate::lock_or_recover;
use crate::save_load::load_profile::LoadProfile;
use crate::save_load::snapshot::world_runtime_persist::{
    CameraPersist, TacticalViewPersist, WorldRuntimeSnapshot,
};

/// Only client data still needed after the logical restore. The script engine,
/// pending commands and physical world already belong to the candidate.
pub(super) struct StagedView {
    pub(super) camera: Option<CameraPersist>,
    pub(super) tactical_view_camera: Option<TacticalViewPersist>,
    #[cfg(feature = "game_client")]
    pub(super) drawable_xfer: Vec<crate::save_load::snapshot::world_runtime_persist::DrawableXferPersist>,
}

impl From<&WorldRuntimeSnapshot> for StagedView {
    fn from(runtime: &WorldRuntimeSnapshot) -> Self {
        Self {
            camera: runtime.camera,
            tactical_view_camera: runtime.tactical_view_camera,
            #[cfg(feature = "game_client")]
            drawable_xfer: runtime.drawable_xfer.clone(),
        }
    }
}

#[cfg(feature = "game_client")]
use crate::read_or_recover;

impl RestoreReceiver<'_> {
    fn seed_camera(&self, candidate: &mut crate::presentation_frame::camera::SessionCamera) {
        candidate.settings = self.camera.settings.reset_seed();
        candidate.clip_policy = self.camera.clip_policy.reset_seed();
        candidate.shake_policy = self.camera.shake_policy.reset_seed();
        candidate.movement_policy = self.camera.movement_policy.reset_seed();
        candidate.input_policy = self.camera.input_policy.reset_seed();
    }
}

// Authored maps and mapless archives admit these same groups in different
// orders. Keep their call sites at the corresponding startup boundaries.
impl RestoreBaseline<'_> {
    fn admit_object_catalog(&self, candidate: &mut crate::game_logic::GameLogic) {
        candidate.definitions.templates.extend(
            self.templates
                .iter()
                .map(|(name, template)| (name.clone(), template.clone())),
        );
        candidate.rules.combat_rules.weapon_definition_base = self.source.rules.combat_rules.weapon_definition_base.clone();
        candidate.rules.combat_rules.weapon_definitions = self.source.rules.combat_rules.weapon_definition_base.clone();
        candidate.rules.combat_rules.projectile_definitions = self.source.rules.combat_rules.projectile_definitions.clone();
    }

    fn admit_gameplay_rules(
        &self,
        candidate: &mut crate::game_logic::GameLogic,
    ) -> Result<(), String> {
        candidate.seed_ocl_application_definitions(Arc::clone(&self.ocl));
        candidate.set_ai_definition_base(self.source.definitions.map_definitions.ai_definitions.baseline().clone());
        candidate.admit_production_energy_base(self.source.production_energy_baseline());
        candidate.admit_power_bar_base(self.source.power_bar_baseline());
        candidate
            .admit_body_auto_particle_baseline(self.source.body_auto_particle_baseline().clone());
        candidate.admit_historic_damage_limit(self.source.weapons.combat_system.historic_damage_limit());
        candidate.admit_sell_percentage(self.session_sell_percentage);
        candidate.admit_max_beacons_per_player(self.max_beacons_per_player);
        candidate.admit_combat_bonus_baseline(self.source.combat_bonus_baseline().clone());
        candidate.admit_tunnel_capacity_baseline(self.source.rules.combat_rules.tunnel_capacity_base);
        candidate.admit_physics_rules_base(self.source.physics_rules_baseline())?;
        candidate.admit_body_damage_baseline(self.source.body_damage_baseline());
        Ok(())
    }

    fn admit_terrain_and_lighting(
        &self,
        candidate: &mut crate::game_logic::GameLogic,
    ) -> Result<(), String> {
        candidate.admit_lighting_rules_base(self.source.lighting_rules_baseline().clone());
        candidate.admit_static_lod_level(self.static_lod_level);
        candidate.admit_map_tree_setting(self.source.current_map_tree_setting());
        candidate.admit_dynamic_debris_skip_mask(self.dynamic_debris_skip_mask);
        candidate.admit_terrain_road_definitions(self.source.terrain_road_baseline().clone())?;
        candidate
            .admit_terrain_definitions(Arc::clone(self.source.effective_terrain_definitions()))?;
        if let Some(catalog) = self.armor {
            candidate.admit_armor_definitions(Arc::clone(catalog));
        }
        Ok(())
    }
}

impl SaveFileManager {
    /// Select the only offline modes supported by the staged save restore.
    ///
    /// C++ `GameStateMap::xfer` v2 writes `TheGameLogic->getGameMode()` and
    /// load calls `setGameMode` before `startNewGame(TRUE)`. Prefer that saved
    /// mode so a skirmish save loaded from a campaign (or the reverse) rebuilds
    /// the matching player list. Network/replay modes remain rejected.
    pub(super) fn offline_restore_mode_for_save(
        active_mode: crate::game_logic::GameMode,
        save_info: &SaveGameInfo,
        saved_game_mode: Option<i32>,
    ) -> Result<crate::game_logic::GameMode, String> {
        use crate::game_logic::GameMode;

        if matches!(
            active_mode,
            GameMode::Multiplayer | GameMode::Internet | GameMode::Lan | GameMode::Replay
        ) {
            return Err("network and replay save restore is deferred".to_string());
        }

        if let Some(saved) = saved_game_mode.and_then(crate::save_load::decode_saved_game_mode) {
            return match saved {
                GameMode::SinglePlayer | GameMode::Skirmish => Ok(saved),
                GameMode::Multiplayer | GameMode::Internet | GameMode::Lan | GameMode::Replay => {
                    Err("network and replay save restore is deferred".to_string())
                }
                GameMode::Shell | GameMode::None => Self::offline_restore_mode_fallback(save_info),
            };
        }

        match active_mode {
            GameMode::SinglePlayer | GameMode::Skirmish => Ok(active_mode),
            GameMode::Shell | GameMode::None => Self::offline_restore_mode_fallback(save_info),
            GameMode::Multiplayer | GameMode::Internet | GameMode::Lan | GameMode::Replay => {
                Err("network and replay save restore is deferred".to_string())
            }
        }
    }

    fn offline_restore_mode_fallback(
        save_info: &SaveGameInfo,
    ) -> Result<crate::game_logic::GameMode, String> {
        use crate::game_logic::GameMode;
        if matches!(save_info.save_type, SaveFileType::Mission)
            || save_info.mission_number.is_some()
        {
            Ok(GameMode::SinglePlayer)
        } else {
            Ok(GameMode::Skirmish)
        }
    }

    /// Restore into a detached world using the saved map's terrain and scripts.
    /// Only read the live world's baselines. The caller installs the candidate
    /// after the logical and native owners both pass preflight.
    pub(super) fn stage_saved_world_for_restore(
        save_file_manager: &mut SaveFileManager,
        slot: &str,
        active_mode: crate::game_logic::GameMode,
        campaign_context: crate::save_load::CampaignMapContext,
        baseline: RestoreBaseline<'_>,
        native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<StagedRestoreWorld, RestoreStagingFailure> {
        let crate::save_load::DecodedGameSave {
            campaign_state,
            snapshot,
            save_info,
            game_client_archive,
            terrain_visual_archive,
            particle_system_archive,
            saved_game_mode,
            map_admission_intent: _,
        } = save_file_manager
            .load_game_snapshot(slot)
            .map_err(|err| format!("{err}"))?;

        let mut staged = Self::stage_decoded_saved_world_for_restore(
            RestoreArchive {
                snapshot: &snapshot,
                save_info,
                saved_game_mode,
                campaign_state: campaign_state.as_ref(),
                game_client_archive,
                terrain_visual_archive,
                particle_system_archive: particle_system_archive.as_ref(),
            },
            slot,
            active_mode,
            campaign_context,
            baseline,
            native,
            |snapshot, staged| {
                save_file_manager
                    .restore_game_snapshot(snapshot, staged)
                    .map_err(|err| format!("{err}"))
            },
        )?;
        staged.campaign_state = campaign_state;
        Ok(staged)
    }

    /// Direct logical save admission uses the same exact-map candidate kernel
    /// as the native Engine, but has no native renderer/client receiver.
    pub(crate) fn restore_decoded_logical_save(
        &mut self,
        slot: &str,
        decoded: crate::save_load::DecodedGameSave,
        live: &mut crate::game_logic::GameLogic,
    ) -> Result<
        (
            SaveGameInfo,
            Option<crate::save_load::snapshot::PreparedTerrainVisual>,
        ),
        String,
    > {
        self.validate_logical_restore_admission()?;
        if let Some(error) = live.object_retirement_error() {
            return Err(error.to_string());
        }
        if live.requires_native_drawable_owner() && !live.host_objects().registered_is_empty() {
            return Err("logical-only restore cannot retire a live native Object owner".into());
        }
        if decoded.map_admission_intent == crate::save_load::save_file::MapAdmissionIntent::Mapless {
            return self.restore_mapless_logical_save(decoded, live);
        }
        let crate::save_load::DecodedGameSave {
            campaign_state,
            snapshot,
            save_info,
            saved_game_mode,
            game_client_archive,
            terrain_visual_archive,
            particle_system_archive,
            map_admission_intent: _,
        } = decoded;
        let staged = Self::stage_decoded_saved_world_for_restore(
            RestoreArchive {
                snapshot: &snapshot,
                save_info,
                saved_game_mode,
                campaign_state: campaign_state.as_ref(),
                game_client_archive,
                terrain_visual_archive,
                particle_system_archive: particle_system_archive.as_ref(),
            },
            slot,
            live.game_mode(),
            crate::save_load::CampaignMapContext::default(),
            RestoreBaseline::from_world(live),
            None,
            |snapshot, candidate| {
                self.restore_game_snapshot(snapshot, candidate)
                    .map_err(|error| error.to_string())
            },
        )
        .map_err(|failure| {
            if let Some(world) = failure.retained_logic {
                self.retain_rejected_logical_world(world);
            }
            failure.reason
        })?;
        let StagedRestoreWorld {
            mut logic,
            info,
            runtime_world,
            terrain_visual,
            owns_session_camera,
            ..
        } = staged;
        if let Err(reason) = logic.finish_saved_snapshot_admission() {
            return Err(self.reject_logical_restore_candidate(logic, reason));
        }
        let checked = match runtime_world.preflight_native(&logic.services.world_services) {
            Ok(checked) => checked,
            Err(reason) => {
                return Err(self.reject_logical_restore_candidate(logic, reason));
            }
        };
        // Nothing can fail beyond this boundary. No native effects are applied
        // by this logical-only API; caller owns the returned optional payload.
        if let Err(error) =
            live.destroy_all_objects_immediate_with_effects_checked(&mut Default::default())
        {
            return Err(self.reject_logical_restore_candidate(
                logic,
                format!("outgoing logical Object retirement: {error}"),
            ));
        }
        checked.publish_services();
        admit_staged_session_view(
            &mut live.view.session_view,
            &mut logic.view.session_view,
            owns_session_camera,
        );
        let previous = std::mem::replace(live, logic);
        drop(previous);
        live.admit_campaign_session(
            campaign_state
                .as_ref()
                .is_some_and(crate::save_load::campaign_state_requires_owner),
            campaign_state
                .as_ref()
                .is_some_and(|state| state.is_challenge),
        );
        Ok((info, terrain_visual))
    }

    /// Restores start with the receiving installation's Rank.ini, just like
    /// a fresh skirmish. Map overrides belong to the world being replaced.
    fn new_restore_world(
        live_services: &gamelogic::system::engine_stores::WorldServices,
    ) -> crate::game_logic::GameLogic {
        let mut ranks = live_services.common().ini.gameplay_defs.read().rank.clone();
        ranks.reset();
        let candidate = crate::game_logic::GameLogic::in_application(
            &live_services.common().application,
        );
        candidate.services.world_services.common().ini.gameplay_defs.write().rank = ranks;
        candidate
    }

    /// Existing logical-only archives may have no authored map. Their checked
    /// saved grid is legitimate logical data, not a guessed native water map.
    fn restore_mapless_logical_save(
        &mut self,
        decoded: crate::save_load::DecodedGameSave,
        live: &mut crate::game_logic::GameLogic,
    ) -> Result<
        (
            SaveGameInfo,
            Option<crate::save_load::snapshot::PreparedTerrainVisual>,
        ),
        String,
    > {
        let chunks = crate::save_load::snapshot::player_team_chunks_from_world(&decoded.snapshot)
            .map_err(|error| error.to_string())?;
        let definition_names = chunks
            .teams
            .as_ref()
            .map(|teams| {
                teams
                    .prototypes
                    .iter()
                    .map(|prototype| prototype.team_name.clone())
                    .collect::<Vec<_>>()
            });
        let definitions = live
            .team_factory
            .detached_definition_catalog(definition_names.as_deref())?;
        let mut candidate = Self::new_restore_world(&live.services.world_services);
        let stage = HostRuntimeWorldStage::begin(
            &candidate.services.world_services,
        );
        let preparation = (|| -> Result<_, String> {
            candidate.definitions.object_content.receiving_module_content = live.definitions.object_content.receiving_module_content.clone();
            candidate.definitions.object_content.receiving_object_definitions = live.definitions.object_content.receiving_object_definitions.clone();
            candidate.definitions.object_content.receiving_template_baseline = live.definitions.receiving_template_baseline_snapshot();
            candidate.start_new_game_for_restore_in_campaign_session(
                live.game_mode(),
                decoded
                    .campaign_state
                    .as_ref()
                    .is_some_and(crate::save_load::campaign_state_requires_owner),
                decoded
                    .campaign_state
                    .as_ref()
                    .is_some_and(|state| state.is_challenge),
            )?;
            candidate.begin_saved_snapshot_admission()?;
            // The receiving loaded catalog owns name/mask allocation order; the
            // snapshot carries purchased/pending state, not UpgradeTemplate INI.
            // Clone the value-owned catalog before admitting that runtime state.
            candidate.definitions.map_definitions.upgrade_definitions = live.definitions.map_definitions.upgrade_definitions.clone();
            candidate.definitions.map_definitions.upgrade_definition_base = live.definitions.map_definitions.upgrade_definition_base.clone();
            if let Some(definitions) = &live.definitions.player_setup.player_template_definitions {
                candidate.admit_player_template_definitions(definitions.clone())?;
            }
            candidate.definitions.player_setup.multiplayer_definitions = live.definitions.player_setup.multiplayer_definitions.clone();
            candidate.rules.combat_rules.locomotor_definition_base = live.rules.combat_rules.locomotor_definition_base.clone();
            candidate.rules.combat_rules.locomotor_definitions = live.rules.combat_rules.locomotor_definitions.clone();
            let baseline = RestoreBaseline::from_world(live);
            baseline.admit_object_catalog(&mut candidate);
            baseline.admit_gameplay_rules(&mut candidate)?;
            baseline.admit_terrain_and_lighting(&mut candidate)?;
            baseline
                .receiver
                .seed_camera(&mut candidate.view.session_view.camera);
            // Definitions only: IDs/order/controllers retained, mutable script
            // caches and Team instances never shared with the running factory.
            drop(
                candidate
                    .team_factory
                    .replace_for_world_boundary(definitions),
            );
            let builder = crate::save_load::SnapshotBuilder::new();
            builder
                .prepare_logical_terrain_for_restore(&decoded.snapshot, &mut candidate)
                .map_err(|error| error.to_string())?;
            let terrain = crate::save_load::snapshot::prepare_receiving_terrain_visual(
                &candidate,
                decoded.terrain_visual_archive.as_ref(),
            )
            .map_err(|error| error.to_string())?;
            // Validate the complete paired payload before object/script restore.
            self.restore_game_snapshot(&decoded.snapshot, &mut candidate)
                .map_err(|error| error.to_string())?;
            candidate.select_admitted_replay_observer_local()?;
            if let Some(terrain) = &terrain {
                crate::save_load::snapshot::admit_receiving_terrain_visual(&mut candidate, terrain)
                    .map_err(|error| error.to_string())?;
            }
            let owns_camera = crate::save_load::snapshot::read_owned_session_camera(
                &decoded.snapshot,
            )
            .map_err(|error| error.to_string())?;
            candidate.finish_saved_snapshot_admission()?;
            Ok((terrain, owns_camera))
        })();
        let (terrain, owns_camera) = match preparation {
            Ok(prepared) => prepared,
            Err(reason) => {
                return Err(self.reject_logical_restore_candidate(candidate, reason));
            }
        };
        let staged = stage.finish();
        let checked = match staged.preflight_native(&candidate.services.world_services) {
            Ok(checked) => checked,
            Err(reason) => {
                return Err(self.reject_logical_restore_candidate(candidate, reason));
            }
        };
        if let Err(error) =
            live.destroy_all_objects_immediate_with_effects_checked(&mut Default::default())
        {
            return Err(self.reject_logical_restore_candidate(
                candidate,
                format!("outgoing logical Object retirement: {error}"),
            ));
        }
        checked.publish_services();
        admit_staged_session_view(
            &mut live.view.session_view,
            &mut candidate.view.session_view,
            owns_camera,
        );
        let previous = std::mem::replace(live, candidate);
        drop(previous);
        live.admit_campaign_session(
            decoded
                .campaign_state
                .as_ref()
                .is_some_and(crate::save_load::campaign_state_requires_owner),
            decoded
                .campaign_state
                .as_ref()
                .is_some_and(|state| state.is_challenge),
        );
        Ok((decoded.save_info, terrain))
    }

    fn validate_staged_client(
        snapshot: &crate::save_load::WorldSnapshot,
        game_client_archive: Option<&crate::save_load::snapshot::GameClientArchive>,
    ) -> Result<Option<NativeCameraContinuation>, String> {
        // Decode all camera owner state before map staging can touch shared services.
        let camera_continuation =
            crate::save_load::snapshot::read_native_camera_continuation(snapshot)
                .map_err(|err| format!("{err}"))?;
        // Validate detached view data before map staging can touch shared services.
        if let Some(camera) = snapshot.world_runtime.camera() {
            camera.validate().map_err(|err| format!("{err}"))?;
        }
        if let Some(camera) = snapshot.world_runtime.tactical_view_camera {
            camera.validate().map_err(|err| format!("{err}"))?;
        }
        if let Some(archive) = game_client_archive {
            crate::save_load::snapshot::validate_game_client_archive(archive)
                .map_err(|err| format!("{err}"))?;
        }
        // Validate schema-61 HSQD before staging. The generic Player restore
        // imports it once only when CHUNK_Players predates v9.
        let _ = crate::save_load::snapshot::read_typed_control_groups(
            &snapshot.lifecycle_records,
        )
        .map_err(|err| format!("{err}"))?;
        Ok(camera_continuation)
    }

    pub(super) fn stage_decoded_saved_world_for_restore<F>(
        archive: RestoreArchive<'_>,
        slot: &str,
        active_mode: crate::game_logic::GameMode,
        campaign_context: crate::save_load::CampaignMapContext,
        baseline: RestoreBaseline<'_>,
        mut native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
        restore_snapshot: F,
    ) -> Result<StagedRestoreWorld, RestoreStagingFailure>
    where
        F: FnOnce(
            &crate::save_load::WorldSnapshot,
            &mut crate::game_logic::GameLogic,
        ) -> Result<(), String>,
    {
        let mut profile = LoadProfile::start();
        let RestoreArchive {
            snapshot,
            save_info,
            saved_game_mode,
            campaign_state,
            game_client_archive,
            terrain_visual_archive,
            particle_system_archive,
        } = archive;
        let source = baseline.source;
        let live_services = baseline.receiver.services;
        let mode = Self::offline_restore_mode_for_save(active_mode, &save_info, saved_game_mode)?;
        if mode != crate::game_logic::GameMode::Skirmish
            && (crate::save_load::snapshot::initial_skirmish::read(snapshot)
                .map_err(|error| error.to_string())?
                .is_some()
                || crate::save_load::snapshot::initial_skirmish::source(snapshot)
                    .map_err(|error| error.to_string())?
                    .is_some())
        {
            return Err("initial Skirmish admission supplied for another game mode".into());
        }
        let initial_skirmish =
            crate::save_load::snapshot::initial_skirmish::read_for_restore_with_settings(
                snapshot,
                source.definitions.player_setup.player_template_definitions.as_ref(),
                source.definitions.player_setup.multiplayer_definitions.as_deref(),
            )
            .map_err(|error| error.to_string())?;
        if mode == crate::game_logic::GameMode::Skirmish {
            let initial = initial_skirmish.as_ref().ok_or("Missing saved initial SkirmishGameInfo and native resolved admission; cannot reconstruct participant definitions")?;
            initial.validate_definitions_with_settings(
                source.definitions.player_setup.player_template_definitions.as_ref(),
                source.definitions.player_setup.multiplayer_definitions.as_deref(),
            )?;
        } else if initial_skirmish.is_some() {
            return Err("initial Skirmish admission supplied for another game mode".into());
        }
        let camera_continuation = Self::validate_staged_client(snapshot, game_client_archive.as_ref())?;
        // Validation above checks both halves, even for a camera with no native input.
        let owns_session_camera = snapshot.camera_continuation.is_some();
        let saved_map = save_info.map_name.trim();
        if saved_map.is_empty() || saved_map == "-" || saved_map.eq_ignore_ascii_case("unknown") {
            return Err(format!(
                "save '{slot}' has no usable saved map identity ({:?})",
                save_info.map_name
            )
            .into());
        }

        // Resolve before touching a staging GameLogic.  `load_map` permits a
        // couple of development-only maps, but a player save must name an
        // on-disk retail map; accepting a fallback here would make the restored
        // snapshot look playable while its map-specific terrain/scripts differ.
        let application_assets = source.application_assets();
        let resolved_map = if let Some(assets) = application_assets.as_ref() {
            let mut assets = lock_or_recover(assets);
            crate::game_logic::script_loader::find_owned_map_file(
                assets.archive_file_system_mut(),
                saved_map,
            )
        } else {
            // Logical worlds mount MapsZH.big on their own application.
            // Resolve before staging without borrowing a different world's mounts.
            source.with_own_services(|| {
                crate::game_logic::script_loader::find_map_file(saved_map)
            })
        }
        .ok_or_else(|| format!("saved map '{saved_map}' is unavailable"))?;
        let resolved_map = resolved_map.canonicalize().unwrap_or(resolved_map);
        let resolved_map_name = resolved_map
            .to_str()
            .ok_or_else(|| format!("saved map '{saved_map}' has a non-UTF-8 path"))?
            .to_string();

        profile.mark("saved_map_resolution");
        // The candidate owns map and snapshot state. Hold legacy Core team
        // callbacks on that candidate for the native commit preflight.
        let mut staged = Self::new_restore_world(live_services);
        if let Some(assets) = application_assets {
            staged.lend_application_assets_for_restore(assets);
        }
        let runtime_stage =
            HostRuntimeWorldStage::begin(&staged.services.world_services);
        // TerrainLogic::enableWaterGrid reads the receiving application's
        // authored GameData. Keep the candidate's copy detached until commit.
        let receiving_game_data = lock_or_recover(&live_services.common().system.global_data)
            .as_ref()
            .map(|data| Arc::new(parking_lot::RwLock::new(data.read().clone())));
        *lock_or_recover(&staged.services.world_services.common().system.global_data) = receiving_game_data;
        // C++ client/audio random streams outlive a map reload. The detached
        // candidate starts at the receiving world's current position; only a
        // successful candidate commits the draws made while rebuilding it.
        let source_view = &source.view.session_view;
        staged.view.session_view.client_random = source_view.client_random.clone();
        staged.view.session_view.audio_random = source_view.audio_random.clone();
        // Match the receiving application's pristine Upgrade.ini catalog before
        // GameLogic startup/reset and saved-map INI parsing. Current is reset to
        // this base, then map-owned definitions are reapplied in original order.
        staged.definitions.map_definitions.upgrade_definition_base = baseline.upgrade_definition_base.clone();
        staged.definitions.map_definitions.upgrade_definitions = staged.definitions.map_definitions.upgrade_definition_base.clone();
        if let Some(definitions) = &source.rules.combat_rules.locomotor_definition_base {
            staged.admit_locomotor_definitions(definitions.clone())?;
        }
        if let Some(definitions) = &source.definitions.player_setup.player_template_definitions {
            staged.admit_player_template_definitions(definitions.clone())?;
        }
        staged.definitions.player_setup.multiplayer_definitions = source.definitions.player_setup.multiplayer_definitions.clone();
        baseline.admit_gameplay_rules(&mut staged)?;
        staged.rules.combat_rules.damage_fx_base = source.rules.combat_rules.damage_fx_base.clone();
        staged.rules.combat_rules.damage_fx_definitions = staged.rules.combat_rules.damage_fx_base.clone();
        #[cfg(feature = "game_client")]
        if let Some(catalog) = source.fx_baseline() {
            staged.admit_fx_baseline(catalog.clone());
        }
        baseline.admit_terrain_and_lighting(&mut staged)?;
        staged.definitions.object_content.receiving_module_content = source.definitions.object_content.receiving_module_content.clone();
        staged.definitions.object_content.receiving_object_definitions = source.definitions.object_content.receiving_object_definitions.clone();
        staged.definitions.object_content.receiving_template_baseline = source.definitions.receiving_template_baseline_map().map(|baseline| {
            crate::game_logic::game_logic::ReceivingTemplateBaseline::Snapshot(
                std::sync::Arc::new(baseline.clone()),
            )
        });
        staged.start_new_game_for_restore_in_campaign_session(
            mode,
            campaign_state.is_some_and(crate::save_load::campaign_state_requires_owner),
            campaign_state.is_some_and(|state| state.is_challenge),
        )?;
        staged.begin_saved_snapshot_admission()?;
        #[cfg(feature = "game_client")]
        if native.is_some() {
            staged.require_native_drawable_owner();
        }
        if let Some(initial) = &initial_skirmish {
            // The map's script tables are laid out for the recorded lineup.
            // Restore the branch's controllers only after that foundation exists.
            crate::save_load::snapshot::initial_skirmish::fork_origin(snapshot)
                .unwrap_or(initial)
                .admit(&mut staged)?;
        }
        // Detached receiving seed; no live settings change on failed load.
        baseline
            .receiver
            .seed_camera(&mut staged.view.session_view.camera);
        // Map object restoration needs the live INI/template catalog.  Keep
        // custom/mod templates from the source match while retaining the fresh
        // world's standard startup catalog.
        baseline.admit_object_catalog(&mut staged);

        profile.mark("candidate_definitions");
        // Preserve the saved logical identity in `GameLogic::map_name`; the
        // prior resolution above only proves that this exact identity maps to
        // a real on-disk retail file rather than to a development fallback.
        let definition_source = save_info.pristine_map_name.as_deref().unwrap_or(saved_map);
        let preparation = (|| -> Result<_, String> {
            let mut map_water_configuration = None;
            let mut capture_map_water = |state: &generals_sim::terrain::WaterGridState| {
                map_water_configuration = Some(state.clone());
            };
            if !staged.load_map_with_campaign_context_and_definition_source_and_water_delivery_and_native_checked(
                saved_map,
                definition_source,
                campaign_context.clone(),
                Some(&mut capture_map_water),
                native
                    .as_mut()
                    .map(|native| &mut **native as &mut dyn crate::game_logic::NativeMapAdmission),
            )? {
                return Err(format!(
                    "failed to load saved map '{saved_map}' from '{resolved_map_name}'"
                ));
            }
            if !staged.isInGame() || staged.get_current_map_name() != saved_map {
                return Err(format!(
                    "saved map '{saved_map}' did not become the active staged map"
                ));
            }

            profile.mark("saved_map_foundation");
            // Validate the companion against actual map water layout before the
            // logical snapshot can replace it. No native state is touched here.
            let terrain_visual = crate::save_load::snapshot::prepare_receiving_terrain_visual(
                &staged,
                terrain_visual_archive.as_ref(),
            )
            .map_err(|error| error.to_string())?;
            // The saved-map foundation already owns native constructor outputs.
            // Retire those exact Objects through the candidate loan before the
            // detached snapshot can replace frame/players/teams and saved IDs.
            if let Some(native) = native.as_mut() {
                staged
                    .destroy_all_objects_immediate_with_effects_checked(&mut native.effects())
                    .map_err(|error| format!("saved-map foundation retirement: {error}"))?;
            } else {
                staged
                    .destroy_all_objects_immediate_with_effects_checked(&mut Default::default())
                    .map_err(|error| format!("saved-map foundation retirement: {error}"))?;
            }
            profile.mark("foundation_retirement");
            restore_snapshot(snapshot, &mut staged)?;
            profile.mark("snapshot_restore");
            log::debug!(target: "quickload",
                "saved_frame={} restored_frame={} saved_objects={} restored_objects={}",
                snapshot.frame_number, staged.get_frame(), snapshot.objects.len(),
                staged.host_objects().registered_len());
            if let Some(native) = native.as_mut() {
                native.admit_restored_object_drawables(&mut staged, game_client_archive.as_ref())?;
                #[cfg(feature = "game_client")]
                if game_client_archive.is_none() {
                    staged.post_process_restored_supply_warehouses(&mut native.effects())?;
                }
            }
            #[cfg(feature = "game_client")]
            if let Some(archive) = particle_system_archive {
                let native = native
                    .as_mut()
                    .ok_or("particle companion requires a detached native presentation owner")?;
                let mut effects = native.effects();
                let view = effects
                    .view
                    .as_deref_mut()
                    .ok_or("particle companion requires receiving native view")?;
                let manager = view
                    .particle_systems_mut()
                    .ok_or("particle companion requires receiving particle namespace")?;
                manager
                    .admit_effective_definitions()
                    .map_err(|error| error.to_string())?;
                let receipt = manager.restore_archive(archive)?;
                staged
                    .combat_particles_mut()
                    .adopt_loaded_client_systems(manager, &receipt)?;
                staged.adopt_loaded_bone_particle_systems(manager, &receipt)?;
                staged.adopt_loaded_firestorm_particle_systems(manager, &receipt)?;
            }
            if let Some(prepared) = &terrain_visual {
                crate::save_load::snapshot::admit_receiving_terrain_visual(&mut staged, prepared)
                    .map_err(|error| error.to_string())?;
            }

            // Publish the restored world's height grid to this same detached
            // native owner. Water, trees, and scorches follow at native commit.
            if let Some(native) = native.as_mut() {
                native.admit_restored_heights(&staged)?;
            }

            profile.mark("restored_native_objects");
            // Snapshot restoration must not turn a successful map load into a
            // false in-game claim.  It currently restores terrain/objects but not
            // GameMode/map identity, so these checks also guard future changes.
            if !staged.isInGame() || staged.get_current_map_name() != saved_map {
                return Err(format!(
                    "saved map '{saved_map}' was lost while restoring the snapshot"
                ));
            }

            Ok((terrain_visual, map_water_configuration))
        })();
        let (terrain_visual, map_water_configuration) = match preparation {
            Ok(prepared) => prepared,
            Err(error) => {
                let cleanup = if let Some(native) = native.as_mut() {
                    staged
                        .destroy_all_objects_immediate_with_effects_checked(&mut native.effects())
                        .map_err(|failure| failure.to_string())
                        .and_then(|()| native.discard_attempt())
                } else {
                    staged
                        .destroy_all_objects_immediate_with_effects_checked(&mut Default::default())
                        .map_err(|failure| failure.to_string())
                };
                let reason = format!("{error}; staged Object cleanup={cleanup:?}");
                return Err(RestoreStagingFailure {
                    reason,
                    retained_logic: cleanup.is_err().then(|| Box::new(staged)),
                });
            }
        };

        // Collect the candidate's callback receipts for preflight.
        let runtime_world = runtime_stage.finish();
        Ok(StagedRestoreWorld {
            campaign_state: None,
            #[cfg(feature = "game_client")]
            native_map: Default::default(),
            logic: staged,
            info: save_info,
            runtime_world,
            #[cfg(test)]
            shroud: snapshot.shroud.clone(),
            client_drawables: snapshot.client_drawables.clone(),
            game_client_archive,
            terrain_visual,
            map_water_configuration,
            client_persist: StagedView::from(&snapshot.world_runtime),
            camera_continuation,
            owns_session_camera,
            logic_rng_seed_words: snapshot.logic_rng_seed_words,
        })
    }
}
