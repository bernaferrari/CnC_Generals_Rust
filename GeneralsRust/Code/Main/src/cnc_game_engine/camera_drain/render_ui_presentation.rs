use super::*;
use std::cell::RefCell;

pub(super) type NameCache<K> = RefCell<HashMap<K, Arc<Vec<String>>>>;

fn cached_names<Q, K>(
    cache: &NameCache<K>,
    key: &Q,
    build: impl FnOnce() -> Option<Vec<String>>,
) -> Arc<Vec<String>>
where
    Q: ?Sized + Eq + std::hash::Hash + ToOwned<Owned = K>,
    K: std::borrow::Borrow<Q> + Eq + std::hash::Hash,
{
    if let Ok(entries) = cache.try_borrow()
        && let Some(names) = entries.get(key)
    {
        return Arc::clone(names);
    }
    // Missing or temporarily unavailable content is retryable, not an empty definition.
    let Some(names) = build() else {
        return Arc::default();
    };
    let names = Arc::new(names);
    if let Ok(mut entries) = cache.try_borrow_mut() {
        entries.insert(key.to_owned(), Arc::clone(&names));
    }
    names
}

impl CnCGameEngine {
    /// Attach render-owned minimap and victory data to the HUD before retaining it.
    pub(in crate::cnc_game_engine) fn host_finalize_render_ui_state(
        &mut self,
        mut ui_state: crate::ui::GameUIState,
    ) {
        ui_state.minimap_texture_id = self.render.render_pipeline.get_minimap_texture_id();
        ui_state.minimap_coordinates = self.render.render_pipeline.get_minimap_coordinates().cloned();
        self.update_minimap_viewport(&mut ui_state);
        // apply_presentation_to_huds already delivered events. Only update their positions.
        let (min, max) = self.presentation_world_bounds();
        self.game_hud_mut()
            .update_radar_pings(&ui_state.radar_pings, min, max);

        ui_state.match_over = self.outcome.match_over;
        ui_state
            .victory_summary
            .clone_from(&self.outcome.victory_summary);
        ui_state.player_outcome = ui_state.victory_summary.as_ref().and_then(|summary| {
            summary
                .player_results
                .iter()
                .find(|result| result.player_id == self.current_player_id)
                .map(|result| result.outcome)
        });
        self.control.last_ui_state = Some(ui_state);
    }

    pub(in crate::cnc_game_engine) fn host_build_render_ui_state_from_presentation(
        &mut self,
    ) -> crate::ui::GameUIState {
        // Prefer the pipeline frame. Loading can still draw the last HUD before a frame exists.
        let mut ui = if let Some(pres) = self
            .render
            .render_pipeline
            .presentation_frame_handle()
            .or_else(|| self.last_presentation_frame.clone())
        {
            let mut ui = crate::ui::GameUIState::default();
            pres.apply_to_ui_state(&mut ui);
            self.apply_presentation_to_huds(&pres, ui.selected_unit_infos.clone());
            self.sync_eva_messages_from_presentation(&pres);
            #[cfg(feature = "game_client")]
            self.host_apply_presentation_control_bar(&pres, &ui.selected_unit_infos);
            self.last_presentation_frame = Some(pres);
            ui
        } else {
            let mut ui = self.control.last_ui_state.clone().unwrap_or_default();
            ui.current_game_time = self.match_view.total_play_time.unwrap_or_default();
            ui
        };
        ui.fps = self.clock.fps;
        ui
    }

    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_apply_presentation_control_bar(
        &mut self,
        frame: &crate::presentation_frame::PresentationFrame,
        selection: &[crate::ui::UnitDisplayInfo],
    ) {
        // Neither the shell map nor a pending deployment has an interactive
        // HUD. Binding the faction during loading would leave its shortcut
        // windows behind when a peer times out before the first playable frame.
        if self.control.game_client.host_presents_startup()
            && (frame.match_info.game_mode == GameMode::Shell
                || self.transition.current_state == crate::cnc_game_engine::GameState::Loading)
        {
            return;
        }
        self.update_owned_control_bar_animations();
        // InGameUI.cpp:1821 updates the ControlBar once, with selection,
        // observer roster, and video state all delivered to the same bar.
        if let Err(error) = self.apply_receiving_control_bar_frame(frame, selection) {
            log::warn!("Receiving ControlBar update failed: {error}");
        }
    }

    /// Build the simulation snapshot before attaching client-owned effects.
    pub(in crate::cnc_game_engine) fn host_build_sim_presentation(
        &mut self,
        with_victory: bool,
    ) -> Result<crate::presentation_frame::PresentationFrame, String> {
        // Validate the interpreter before advancing presentation animations.
        self.game_logic.script_interpreter().ok_or(
            "Cannot freeze native camera fade: receiving interpreter is unavailable or lent",
        )?;
        self.game_logic.advance_world_animations_for_presentation();
        let timed = self.host.update_timings.is_some();
        let local_id = self.current_player_id;
        let started = timed.then(Instant::now);
        let mut frame = crate::presentation_frame::PresentationFrame::try_publish_into(
            &mut self.game_logic,
            local_id,
            None,
            with_victory,
            self.render.render_pipeline.vacant_snapshot_storage(),
            self.last_presentation_frame.as_deref(),
        )?;
        frame.apply_display_preferences(
            self.displayed_health_bar_mode(),
            self.modern_setting("ModernContrast", 0) != 0,
            self.modern_setting("ModernMotion", 0) != 0,
        );
        if let Some((timings, started)) = self.host.update_timings.as_mut().zip(started) {
            timings.snapshot_build = started.elapsed();
        }
        #[cfg(feature = "game_client")]
        {
            self.effects.collapse_dust.observe(&frame, &self.game_logic);
            self.effects.crash_breakup.observe(&frame, &self.game_logic);
            self.effects.gunfire.observe(&frame, &self.game_logic);
            // Initial observation or a rewind can reset the environment.
            let surfaces = &mut self.effects.world_environment.surfaces;
            surfaces.capture(&frame, &self.game_logic);
            crate::cnc_game_engine::slide_spray::capture(
                &frame,
                &self.game_logic,
                &mut surfaces.spray,
            );
        }
        Ok(frame)
    }

    /// Attach client-owned dynamic lights, scene lines, and drained projectile
    /// streams onto a frozen presentation frame before rendering.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_attach_client_bridge_state(
        &mut self,
        frame: &mut crate::presentation_frame::PresentationFrame,
        include_dynamic_lights: bool,
        drain_projectile_streams: bool,
    ) {
        if include_dynamic_lights {
            frame.dynamic_lights = self.control.game_client.dynamic_lights().to_vec();
        }
        frame.effects.scene_lines.extend(
            self.control.game_client
                .render_bridge()
                .snapshot_visible_scene_lines()
                .into_iter()
                .map(crate::presentation_frame::PresentationSceneLine::from),
        );
        if drain_projectile_streams {
            let bridge_streams = self
                .control.game_client
                .render_bridge_mut()
                .drain_projectile_stream_submissions();
            for submission in bridge_streams {
                frame.effects.projectile_streams.extend(
                    crate::presentation_frame::PresentationProjectileStream::from_bridge_submission(
                        submission,
                    ),
                );
            }
        }
    }

    /// Consumer-side attachment of `game_client`, `render_pipeline.native_terrain`,
    /// and `application_assets` presentation artifacts onto a completed sim snapshot.
    pub(in crate::cnc_game_engine) fn host_attach_client_presentation_state(
        &mut self,
        frame: &mut crate::presentation_frame::PresentationFrame,
    ) {
        #[cfg(feature = "game_client")]
        {
            frame.dynamic_lights = self.control.game_client.dynamic_lights().to_vec();
            if let Some(map) = self.render.render_pipeline.native_terrain() {
                self.effects.world_environment.observe(frame, &self.game_logic, |p| {
                    self.game_logic
                        .battle.environment.ground_surface
                        .as_ref()
                        .and_then(|surface| surface.at(p.x, p.y))
                        .unwrap_or_else(|| {
                            crate::presentation_frame::material_of(
                                map.impact_surface_at(p.x, p.y),
                            )
                        })
                });
            }
            frame.effects.scene_lines.extend(
                self.control.game_client
                    .owned_tracer_geometry(frame.frame.0)
                    .into_iter()
                    .filter_map(crate::presentation_frame::PresentationSceneLine::from_cpp_desc),
            );
            self.host_attach_client_bridge_state(frame, false, true);
            // The asset cache is a native service shared with loader workers;
            // only immutable authored texture dimensions cross this boundary.
            let texture_store = self.application.application_assets.as_ref();
            let texture_aspect = |name: &str| -> Result<f32, String> {
                let mut manager = texture_store
                    .lock()
                    .map_err(|_| "laser texture service poisoned".to_string())?;
                if manager.get_raw_texture(name).is_none() {
                    manager.prime_texture_raw_blocking(name);
                }
                let texture = manager
                    .get_raw_texture(name)
                    .filter(|texture| texture.width > 0 && texture.height > 0)
                    .ok_or_else(|| format!("authored laser texture not resident: {name}"))?;
                Ok(texture.width as f32 / texture.height as f32)
            };
            let logic = &self.game_logic;
            match crate::presentation_frame::freeze_owned_laser_scene_lines(
                &mut self.control.game_client,
                &texture_aspect,
                &mut |x, y| logic.terrain_height_at(glam::Vec3::new(x, 0.0, y)),
            ) {
                Ok(lines) => frame.effects.scene_lines.extend(lines),
                Err(error) => log::warn!("receiving laser geometry unavailable: {error}"),
            }
        }
        #[cfg(not(feature = "game_client"))]
        let _ = frame;
    }

    pub(in crate::cnc_game_engine) fn host_build_presentation(
        &mut self,
        with_victory: bool,
    ) -> Result<crate::presentation_frame::PresentationFrame, String> {
        let mut frame = self.host_build_sim_presentation(with_victory)?;
        self.host_attach_client_presentation_state(&mut frame);
        Ok(frame)
    }

    pub(in crate::cnc_game_engine) fn host_seed_presentation_after_match_start(
        &mut self,
    ) -> Result<(), String> {
        self.game_logic.script_interpreter().ok_or(
            "Cannot freeze native camera fade: receiving interpreter is unavailable or lent",
        )?;
        // Match-start presentation seed.
        self.game_logic.feedback.health_events.reset_cumulative();

        let mut pres =
            crate::presentation_frame::PresentationFrame::try_publish(
                &mut self.game_logic,
                self.current_player_id,
                None,
                false,
            )?;
        #[cfg(feature = "game_client")]
        self.host_attach_client_bridge_state(&mut pres, false, false);
        // Seed the same instance HUD used by input and ordinary frame updates.
        let selection = pres.selection_rows();
        self.apply_presentation_to_huds(&pres, selection.clone());
        #[cfg(feature = "game_client")]
        self.host_apply_presentation_control_bar(&pres, &selection);
        let mut ui = GameUIState::default();
        pres.apply_to_ui_state_with_selection(&mut ui, selection);
        self.control.last_ui_state = Some(ui);
        // C++ does not evaluate victory on the load frame.
        pres.match_info.match_over = false;
        self.last_presentation_frame = Some(pres.into());
        self.match_view.over = Some(false);
        self.match_view.boot_victory_condition = Some(None);
        self.outcome.match_over = false;
        #[cfg(feature = "game_client")]
        {
            // A map/load seed can transition directly to InGame before the
            // next logic tick reaches `host_tick_game_client_presentation_shell`.
            // Establish the exact direct bindings now so the first W3D
            // candidate ledger has a current key/status/pose rather than
            // silently skipping its C++ clear-frame boundary for one render.
            let presentation_time_frozen =
                self.presentation_or_boot_time_frozen() || self.pause.game_paused;
            match self.host_sync_presentation_direct_drawables(presentation_time_frozen) {
                Ok(()) => {
                    if let Err(error) = self.host_prepare_presentation_materials() {
                        log::trace!("Initial Drawable material admission failed: {error}");
                    }
                }
                Err(error) => log::trace!("Initial Drawable association failed: {error}"),
            }
        }
        // Stamp host sim residuals after match-start seed.
        self.host_refresh_match_sim_from_logic();
        Ok(())
    }

    pub(super) fn presentation_kind_names(
        cache: &NameCache<u128>,
        kinds: &[crate::game_logic::KindOf],
    ) -> Arc<Vec<String>> {
        let mut key = 0u128;
        for kind in kinds {
            let bit = *kind as u32;
            if bit < 128 {
                key |= 1u128 << bit;
            }
        }
        cached_names(cache, &key, || {
            Some(kinds.iter().map(|kind| kind.name().to_owned()).collect())
        })
    }

    #[cfg(feature = "game_client")]
    pub(super) fn presentation_draw_module_names_from_template(
        cache: &NameCache<String>,
        template: &str,
        receiving: Option<&crate::game_logic::thing::ReceivingDrawModels>,
        application_assets: Option<&Mutex<crate::assets::manager::AssetManager>>,
    ) -> Arc<Vec<String>> {
        if let Some(receiving) = receiving {
            // An admitted empty Draw list is also authoritative. Neither an
            // application cache hit nor a same-name peer may replace it.
            return receiving.module_class_names();
        }
        cached_names(cache, template, || {
            let manager = application_assets?.lock().ok()?;
            let definition = manager.get_object_definition(template)?;
            Some(
                definition
                    .draw_modules
                    .iter()
                    .filter_map(|module| {
                        module
                            .declaration
                            .split_whitespace()
                            .next()
                            .map(str::to_owned)
                    })
                    .collect(),
            )
        })
    }

    /// Bind the frozen roster and poses on both initial load and normal ticks.
    /// This establishes clear-frame identity without advancing client time.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_sync_presentation_direct_drawables(
        &mut self,
        presentation_time_frozen: bool,
    ) -> Result<(), String> {
        let Some(pres) = self.last_presentation_frame.as_ref() else {
            return Ok(());
        };
        let epoch = self.render.host_direct_visual_world_epoch;
        let frame = match self.simulation.last_tick_meta.as_deref() {
            Some(meta) if meta.matches(pres, epoch) => {
                DirectDrawableFrame::published(pres, meta)?
            }
            // Map admission and the first load-game seed precede tick metadata.
            _ => {
                let logic = self.game_logic.try_host().ok_or("Drawable fallback requires host control")?;
                pres.check_live_owner(logic)?;
                DirectDrawableFrame::validated(
                    pres,
                    epoch,
                    super::native_view_effects::receiving_native_drawable_policy_for(logic),
                    |player| Some(logic.receiving_audio_locality_for_player(player)),
                )?
            }
        };
        let client = &mut self.control.game_client;
        let factory = self
            .game_logic
            .definitions
            .object_content
            .receiving_module_content
            .as_mut()
            .map(|content| content.module_factory_mut());
        frame.install(
            &mut self.render,
            client,
            factory,
            &self.application.application_assets,
            presentation_time_frozen,
        )
    }
}

#[cfg(feature = "game_client")]
use {
    crate::graphics::render_pipeline::NativeDrawSource,
    crate::presentation_frame::{PresentationDirectHostDrawable, PresentationFrame},
    game_client::core::game_client::{
        FrozenDirectShroudStatus, GameClient, PresentationDrawableMutation,
        PresentationDrawableSync, ReceivingDrawablePolicy,
    },
    game_engine::common::{audio::AudioSubmissionLocality, fast_hash::FxHashMap},
};

#[cfg(feature = "game_client")]
type NativeSources<'a> = FxHashMap<u32, NativeDrawSource<'a>>;

/// All client mutations for one publication share the same epoch, viewer and audio policy.
#[cfg(feature = "game_client")]
struct DirectDrawableFrame<'a> {
    pres: &'a Arc<PresentationFrame>,
    host_epoch: u64,
    draw_policy: ReceivingDrawablePolicy,
    audio_locality: FxHashMap<i32, AudioSubmissionLocality>,
}

#[cfg(feature = "game_client")]
impl<'a> DirectDrawableFrame<'a> {
    fn audio_player(direct: &PresentationDirectHostDrawable) -> i32 {
        direct
            .object
            .owner_player_id
            .map_or(-1, |owner| owner as i32)
    }

    fn published(
        pres: &'a Arc<PresentationFrame>,
        meta: &super::tick_meta::PublishedTickMeta,
    ) -> Result<Self, String> {
        if !meta.matches(pres, meta.epoch) {
            return Err("Drawable metadata belongs to a different publication".into());
        }
        Self::validated(pres, meta.epoch, meta.drawable_policy, |player| {
            meta.audio_locality(player)
        })
    }

    fn validated(
        pres: &'a Arc<PresentationFrame>,
        host_epoch: u64,
        draw_policy: ReceivingDrawablePolicy,
        locality: impl Fn(i32) -> Option<AudioSubmissionLocality>,
    ) -> Result<Self, String> {
        let mut audio_locality = FxHashMap::default();
        // Validate every authored association before mutating GameClient.
        for direct in &pres.poses.direct_host_drawables {
            if direct.resident
                && direct.authored_client_template_required
                && direct.receiving_client_template.is_none()
            {
                return Err(format!(
                    "Authored visual template '{}' has no admitted receiving module data",
                    direct.visual_template_name
                ));
            }
            let player = Self::audio_player(direct);
            if let std::collections::hash_map::Entry::Vacant(entry) = audio_locality.entry(player) {
                entry.insert(locality(player).ok_or_else(|| {
                    format!("Missing published Drawable audio locality for player {player}")
                })?);
            }
        }
        Ok(Self {
            pres,
            host_epoch,
            draw_policy,
            audio_locality,
        })
    }

    /// All host observation ends before the first client mutation. The module
    /// factory belongs to the receiving session and is never cloned for replay.
    fn install(
        self,
        render: &mut RenderHost,
        client: &mut GameClient,
        factory: Option<&mut game_engine::common::thing::module_factory::ModuleFactory>,
        assets: &Mutex<crate::assets::manager::AssetManager>,
        frozen: bool,
    ) -> Result<(), String> {
        if self.host_epoch != render.host_direct_visual_world_epoch {
            return Err("Drawable publication belongs to a different world epoch".into());
        }
        let sources = self.sync(render, client, factory, assets)?;
        self.admit(render, client, sources, frozen)
    }

    fn sync(
        &self,
        render: &mut RenderHost,
        client: &mut GameClient,
        factory: Option<&mut game_engine::common::thing::module_factory::ModuleFactory>,
        assets: &Mutex<crate::assets::manager::AssetManager>,
    ) -> Result<NativeSources<'a>, String> {
        let cache = &mut render.settled_drawables;
        let can_retain = factory.is_some()
            && cache.viewer == self.pres.local.player_id
            && cache.time == self.draw_policy.time_of_day
            && cache.sciences == self.pres.local.receiving_science_player
            && cache.audio == self.audio_locality;
        let mut retained = Vec::new();
        let mut dirty = Vec::new();
        let mut sources = NativeSources::default();
        for (index, direct) in self.pres.poses.direct_host_drawables.iter().enumerate() {
            if can_retain
                && direct.resident
                && let Some(Some((key, old))) = cache.rows.get(index)
                && old.shares_payload_with(&direct.object)
                && client
                    .presentation_direct_drawable_state(self.host_epoch, direct.object.id.0)
                    .is_some_and(|state| state.binding_key == *key)
            {
                retained.push(*key);
            } else {
                dirty.push(direct);
                if direct.resident {
                    sources.insert(
                        direct.object.id.0,
                        NativeDrawSource::display_resident(direct),
                    );
                }
            }
        }
        // Failed admissions must force a full refresh next time.
        cache.rows.clear();
        let entries = dirty.into_iter().map(|direct| {
            self.entry(
                direct,
                &render.kind_name_cache,
                &render.draw_module_name_cache,
                assets,
            )
        });
        let pipeline = &mut render.render_pipeline;
        let sync_ms = pipeline.current_animation_sync_ms();
        pipeline.bind_native_prop_epoch(self.host_epoch);
        let observe = |mutation: PresentationDrawableMutation<'_>| {
            let source = sources.get(&mutation.object_id()).copied();
            pipeline.receive_native_display_mutation(mutation, source, &mut render.graphics_system);
        };
        let (created, updated, pruned) = match factory {
            Some(factory) => client.sync_presentation_delta(
                entries,
                &retained,
                sync_ms,
                factory,
                self.draw_policy,
                observe,
            ),
            None => client.sync_presentation_drawables_observed(entries, sync_ms, observe),
        }
        .map_err(|error| error.to_string())?;
        if created + updated + pruned > 0 {
            log::trace!(
                "presentation drawable sync created={created} updated={updated} pruned={pruned}"
            );
        }
        Ok(sources)
    }

    fn entry(
        &self,
        direct: &PresentationDirectHostDrawable,
        kinds: &NameCache<u128>,
        modules: &NameCache<String>,
        assets: &Mutex<crate::assets::manager::AssetManager>,
    ) -> PresentationDrawableSync {
        let pres = self.pres;
        let o = &direct.object;
        // Hidden construction sites retain their model conditions but hide HUD progress.
        let show_progress = o.construction.under_construction
            && (pres.is_owned_by_local(o)
                || (!pres.box_pick_hides_non_local(o)
                    && pres
                        .fow_grid()
                        .state_at_world_xy(o.position.x, o.position.z)
                        == crate::fow_rendering::PresentationFowGrid::CELL_VISIBLE));

        PresentationDrawableSync {
            receiving_science_player: pres.local.receiving_science_player.clone(),
            object_id: o.id.0,
            ambient_audio_locality: Some(self.audio_locality[&Self::audio_player(direct)]),
            host_epoch: self.host_epoch,
            // A Drawable survives death and rubble until its host entry is removed.
            resident: direct.resident,
            visual_template_name: direct.visual_template_name.clone(),
            template_name: o.template_name.clone(),
            position: o.position.to_array(),
            orientation: o.orientation,
            float_yaw: o.motion.buoyancy.yaw,
            float_pitch: o.motion.buoyancy.pitch,
            destroyed: o.destroyed,
            model_condition_bits: o.visual.model_condition_bits,
            body_damage_state: o.damage.body_damage_state,
            kind_names: CnCGameEngine::presentation_kind_names(kinds, &o.kind_of),
            team_color: o.visual.team_color,
            effectively_stealthed: o.stealth.effectively_stealthed,
            // Stealth visibility depends on the viewer and whether the unit is alive.
            scene_hidden_by_stealth: pres.local_viewer_hides_stealthed(o),
            health_current: o.health_current,
            health_max: o.health_max,
            selected: o.selected,
            veterancy_level: o.experience.veterancy as u8,
            under_construction: show_progress,
            construction_percent: if o.construction.under_construction && !show_progress {
                0.0
            } else {
                o.construction.construction_percent.clamp(0.0, 1.0)
            },
            sold: o.construction.sold,
            ammo_pip_total: o.weapon.ammo_pip_total.min(255) as u8,
            ammo_pip_full: o.weapon.ammo_pip_full.min(255) as u8,
            occupant_count: (o.occupants.occupant_count as u32).min(255) as u8,
            max_garrison: (o.occupants.max_garrison as u32).min(255) as u8,
            // Drawable.cpp:3614-3629 checks only these five icon disable types.
            disabled: o.disables.hacked
                || o.disables.paralyzed
                || o.disables.emp
                || o.disables.subdued
                || o.disables.underpowered,
            // C++ ICON_CARBOMB only when WEAPONSET_CARBOMB && local owner.
            is_carbomb: o.weapon.set.carbomb && o.owner_player_id == Some(pres.local.player_id),
            bomb_type: o.explosives.bomb_type,
            bomb_timer_seconds: o.explosives.bomb_timer_seconds,
            weapon_bonus_enthusiastic: o.weapon.bonuses.enthusiastic,
            show_healing: o.indicators.show_healing,
            healing_icon_type: o.indicators.healing_icon_type,
            garrisoned_ids: o.occupants.garrisoned_units.iter().map(|id| id.0).collect(),
            emoticon_name: o.indicators.emoticon_name.clone(),
            emoticon_frames_left: o.indicators.emoticon_frames_left,
            formation_id: o.motion.formation_id,
            // Only explicit beacon text becomes a caption.
            caption: o.indicators.beacon_caption.clone().unwrap_or_default(),
            module_admission: direct
                .receiving_client_template
                .as_deref()
                .map(crate::game_logic::thing::ReceivingClientTemplate::client_admission)
                .unwrap_or(
                    game_client::core::game_client::PresentationModuleAdmission::Compatibility,
                ),
            draw_logic_frame: pres.frame.0,
            draw_indicator_color: direct.draw_indicator_color,
            draw_physics: direct.draw_physics,
            draw_velocity_magnitude_squared: direct.draw_velocity_magnitude_squared,
            draw_module_names: CnCGameEngine::presentation_draw_module_names_from_template(
                modules,
                if direct.visual_template_name.trim().is_empty() {
                    o.template_name.as_str()
                } else {
                    direct.visual_template_name.as_str()
                },
                direct.receiving_visual_draw_models.as_deref(),
                Some(assets),
            ),
            health_box_width: o.bounds.health_box_width,
            health_box_z_offset: o.bounds.health_box_z_offset,
        }
    }

    /// Bind the exact client lifetime allocated during sync. Cache entries stay
    /// aligned with the published roster, even for missing or nonresident rows.
    fn admit(
        self,
        render: &mut RenderHost,
        client: &mut GameClient,
        mut sources: NativeSources<'a>,
        frozen: bool,
    ) -> Result<(), String> {
        let cache = &mut render.settled_drawables;
        let pipeline = &mut render.render_pipeline;
        let mut bindings = Vec::new();
        let mut shroud = Vec::new();
        for direct in &self.pres.poses.direct_host_drawables {
            let object = &direct.object;
            let id = object.id.0;
            let key = direct
                .resident
                .then(|| client.presentation_direct_drawable_state(self.host_epoch, id))
                .flatten()
                .map(|state| state.binding_key);
            cache.rows.push(
                key.filter(|_| {
                    direct.resting && !object.selected && !object.destroyed
                })
                .map(|key| (key, object.clone())),
            );
            let Some(binding_key) = key else { continue };
            client.admit_drawable_icon_geometry(
                binding_key,
                direct.health_box_position,
                direct.construction_center_height,
            );
            if let Some(identity) = sources.remove(&id).and_then(|source| source.identity) {
                bindings.push((identity, binding_key));
            }
            // GameClient.cpp:621-635 retains the previous shroud while time is frozen.
            if !frozen
                && let Some((raw_status, effectively_dead)) =
                    object.vision.drawable_shroud.direct_game_client_status()
            {
                shroud.push(FrozenDirectShroudStatus {
                    binding_key,
                    raw_status,
                    effectively_dead,
                });
            }
        }
        if let Err(error) = pipeline.admit_native_drawable_bindings(bindings) {
            cache.rows.clear();
            return Err(error.to_owned());
        }
        cache.viewer = self.pres.local.player_id;
        cache.time = self.draw_policy.time_of_day;
        cache
            .sciences
            .clone_from(&self.pres.local.receiving_science_player);
        cache.audio = self.audio_locality;
        if !frozen {
            client.apply_frozen_direct_shroud_statuses(self.pres.frame.0, shroud);
        }
        pipeline.capture_specialized_draw_inputs(self.pres, client, self.host_epoch);
        Ok(())
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "detached_replay_tests.rs"]
mod detached_replay_tests;
