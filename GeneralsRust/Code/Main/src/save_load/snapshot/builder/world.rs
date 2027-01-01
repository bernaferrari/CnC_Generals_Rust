//! World capture and restoration commit order.
use super::*;
use crate::save_load::snapshot as records;

/// These values must be decoded and checked against the outgoing world's
/// definitions before the first destructor runs. Each phase consumes its own
/// prepared values, including any references to the immutable snapshot.
struct PreparedRestore<'a> {
    admission: PreparedAdmission,
    ghosts: generals_sim::w3d_ghost::W3DGhostObjectManager,
    a10_delivery: records::a10_flight_persist::Decoded,
    carpet_delivery: Option<CarpetBombRecordSnapshot>,
    ai_team: Option<records::ai_team_persist::PreparedAiTeam<'a>>,
    continuations: PreparedContinuations<'a>,
    camera: Option<crate::game_logic::LogicCameraContinuation>,
    partition: crate::game_logic::partition_manager::PartitionContinuation,
}

struct PreparedAdmission {
    initial_skirmish: Option<Box<crate::skirmish_config::saved_admission::SavedSkirmishAdmission>>,
    body_rules: crate::game_logic::body_damage_rules::BodyDamagePolicy,
    players: Vec<records::player_team_chunks::PlannedPlayerAdmission>,
    hotkey_groups: Option<HashMap<i32, HashMap<u8, Vec<u32>>>>,
}

struct PreparedContinuations<'a> {
    bridge_behavior: Option<records::bridge_behavior_persist::PreparedBridgeBehavior>,
    side_scripts: Option<&'a generals_sim::scripting::side_scripts::SideScriptContinuation>,
    pending: std::borrow::Cow<'a, crate::game_logic::combat::PendingCombatSnapshot>,
    projectiles: records::combat_projectile_persist::Decoded,
}

fn validate_cave_tracker(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    snapshot
        .cave_system
        .validate_registered_indices(snapshot.objects.iter().filter_map(|(id, object)| {
            object
                .modules
                .cave_contain
                .as_ref()
                .map(|payload| (*id, payload.cave_index))
        }))
        .map_err(SaveLoadError::Corrupted)
}

fn validate_flight_decks(snapshot: &WorldSnapshot, world: &GameLogic) -> SaveLoadResult<()> {
    let invalid = || SaveLoadError::Corrupted("invalid FlightDeck continuation".into());
    let mut carriers = std::collections::HashSet::new();
    let mut occupants = std::collections::HashSet::new();
    for deck in &snapshot.airfield_parking.flight_decks {
        if !carriers.insert(deck.carrier_id)
            || deck.designated_command > 6
            || !deck.designated_position.is_finite()
        {
            return Err(invalid());
        }
        let object = snapshot.objects.get(&deck.carrier_id).ok_or_else(invalid)?;
        let template = records::receiving_template::resolve(world, &object.template_name)?
            .ok_or_else(invalid)?;
        let metadata = template.docking.flight_deck.as_ref().ok_or_else(invalid)?;
        let cols = metadata.num_cols as usize;
        let capacity = metadata.capacity().ok_or_else(invalid)?;
        if deck.got_info {
            if deck.spaces.len() != capacity || deck.runways.len() != cols {
                return Err(invalid());
            }
        } else if !deck.spaces.is_empty() || !deck.runways.is_empty() {
            return Err(invalid());
        }
        for (index, space) in deck.spaces.iter().enumerate() {
            if cols == 0 || space.runway as usize != index % cols {
                return Err(invalid());
            }
            if let Some(id) = space.object_id
                && (!snapshot.objects.contains_key(&id) || !occupants.insert(id))
            {
                return Err(invalid());
            }
        }
        for runway in &deck.runways {
            for id in [runway.in_use_takeoff, runway.in_use_landing]
                .into_iter()
                .flatten()
            {
                if !snapshot.objects.contains_key(&id) {
                    return Err(invalid());
                }
            }
        }
        for (id, _) in &deck.healing {
            if !snapshot.objects.contains_key(id) {
                return Err(invalid());
            }
        }
    }
    Ok(())
}

impl CapturedObjects {
    fn into_records(
        self,
        game_logic: &GameLogic,
    ) -> SaveLoadResult<(BTreeMap<ObjectId, ObjectSnapshot>, LifecycleRecordSnapshots)> {
        let Self {
            objects,
            bonuses,
            trapped_ids,
            firepoints,
            jets,
            chinooks,
        } = self;
        let lifecycle = LifecycleRecordSnapshots {
            object_order: records::object_order_persist::capture_record(game_logic),
            supply_drops: records::supply_drop_persist::capture_record(game_logic)?,
            warehouse_crippling: records::warehouse_crippling_persist::capture_record(game_logic)?,
            battle_plans: records::battle_plan_persist::capture_record(game_logic, bonuses)?,
            booby_traps: records::booby_trap_persist::capture_record(game_logic, trapped_ids)?,
            dock_queues: records::dock_queue_persist::capture_record(game_logic)?,
            deliver_payloads: records::deliver_payload_persist::capture_record(game_logic)?,
            helix_napalm: records::helix_napalm_persist::capture_record(game_logic)?,
            money_crate_pickup_history: records::money_crate_persist::capture_pickup_history(
                game_logic, &objects,
            )?,
            gps_scrambler: records::gps_scrambler_persist::capture_record(game_logic)?,
            dynamic_shroud: records::dynamic_shroud_persist::capture_record(game_logic)?,
            angry_mob: records::angry_mob_persist::capture_record(game_logic)?,
            cleanup_hazard: records::cleanup_hazard_persist::capture_record(game_logic)?,
            bridge_behavior: records::bridge_behavior_persist::capture_record(game_logic)?,
            inferno_fire: records::inferno_fire_persist::capture_record(game_logic)?,
            firewall: records::firewall_persist::capture_record(game_logic)?,
            neutron_slow_death: records::neutron_slow_death_persist::capture_record(game_logic)?,
            score_keeper: records::score_keeper_persist::capture_record(game_logic)?,
            garrison_firepoint: records::garrison_firepoint_persist::capture_record(firepoints)?,
            projectile_streams: records::projectile_stream_persist::capture_record(game_logic)?,
            ai_teams: records::ai_team_persist::capture_record(game_logic)?,
            carpet_bomb: records::carpet_bomb_persist::capture_record(game_logic)?,
            partition_continuation: records::partition_continuation_persist::capture_record(
                game_logic,
            )?,
            jet_ai: records::jet_ai_persist::capture_record(jets)?,
            chinook_ai: records::chinook_ai_persist::capture_record(chinooks)?,
            auto_deposits: records::auto_deposit_persist::capture_record(game_logic)?,
            hacker_income: records::hacker_income_persist::capture_record(game_logic)?,
            ..Default::default()
        };
        Ok((objects, lifecycle))
    }
}

impl SnapshotBuilder {
    pub fn new() -> Self {
        Self {}
    }

    fn validate_spatial_records(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
        validate_world_path_links(snapshot)?;
        snapshot.airfield_parking.validate()?;
        snapshot
            .object_sightings
            .validate(snapshot.shroud.grid.is_some())
            .map_err(|error| SaveLoadError::Corrupted(error.into()))?;
        snapshot
            .pending_combat
            .validate()
            .map_err(SaveLoadError::Corrupted)?;
        Ok(())
    }

    fn validate_continuations(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
        records::world_codec::validate_entity_records(snapshot)?;
        snapshot.lifecycle_records.validate()?;
        records::world_codec::validate_session_records(snapshot)?;
        Ok(())
    }

    fn validate_idle_receiver(candidate: &GameLogic) -> SaveLoadResult<()> {
        if candidate.work.object_lifecycle_callback_depth != 0
            || candidate.host_objects().registered_values().any(|object| {
                object.life.demise.kill_score_phase == crate::game_logic::kill_credit::KillScorePhase::Running
            })
        {
            return Err(SaveLoadError::Corrupted(
                "restore cannot replace an active Object lifecycle callback phase".into(),
            ));
        }
        Ok(())
    }

    /// Admit only the checked saved logical grid into a detached receiver.
    /// This supplies no authored map or water-render configuration.
    pub(crate) fn prepare_logical_terrain_for_restore(
        &self,
        snapshot: &WorldSnapshot,
        candidate: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        Self::validate_spatial_records(snapshot)?;
        snapshot.audio_policy.validate()?;
        validate_cave_tracker(snapshot)?;
        validate_flight_decks(snapshot, candidate)?;
        for object in snapshot.objects.values() {
            records::receiving_template::validate_turret_source(candidate, &object.template_name)?;
        }
        // Validate detached lifecycle state before changing receiving terrain.
        records::player_team_chunks::validate_world_capsule(snapshot)?;
        Self::validate_continuations(snapshot)?;
        records::world_codec::validate_drawable_records(snapshot)?;
        // Native input owns squads; validate its typed wire before world mutation.
        let _ =
            records::hotkey_squad_persist::read_typed_control_groups(&snapshot.lifecycle_records)?;
        Self::validate_idle_receiver(candidate)?;
        self.restore_terrain(&snapshot.terrain, candidate)
    }

    /// Create complete world snapshot from current game state
    pub fn create_world_snapshot(&self, game_logic: &GameLogic) -> SaveLoadResult<WorldSnapshot> {
        self.create_world_snapshot_impl(
            game_logic,
            records::world_runtime_persist::capture_world_runtime,
        )
    }

    #[cfg(feature = "game_client")]
    pub fn create_world_snapshot_with_client(
        &self,
        game_logic: &GameLogic,
        client: &game_client::core::game_client::GameClient,
    ) -> SaveLoadResult<WorldSnapshot> {
        self.create_world_snapshot_impl(game_logic, |world| {
            records::world_runtime_persist::capture_world_runtime_with_client(world, client)
        })
    }

    fn validate_capture(game_logic: &GameLogic) -> SaveLoadResult<()> {
        if game_logic.has_unregistered_host_objects() {
            return Err(SaveLoadError::Serialization(
                "Cannot snapshot an unfinished Object constructor".into(),
            ));
        }
        // Capture the ordered removal queue after synchronous death
        // callbacks return. A callback in progress has no resumable Rust stack,
        // and a failed native retirement is terminal for this receiving owner.
        if game_logic.host_objects().registered_values().any(|object| {
            object.life.demise.kill_score_phase == crate::game_logic::kill_credit::KillScorePhase::Running
        }) {
            return Err(SaveLoadError::Serialization(
                "Cannot snapshot in-flight scoreTheKill".into(),
            ));
        }
        if game_logic.work.object_lifecycle_callback_depth != 0 {
            return Err(SaveLoadError::Serialization(
                "Cannot snapshot an active Object lifecycle callback phase".into(),
            ));
        }
        if let Some(error) = game_logic.object_retirement_error() {
            return Err(SaveLoadError::Serialization(format!(
                "Cannot snapshot a failed Object retirement: {error}"
            )));
        }

        if game_logic.script_interpreter().is_some() {
            game_logic
                .scenario.scripting.named_script_cache
                .validate_for_save(|target| {
                    game_logic.resolve_named_script_target(target).is_some()
                })
                .map_err(|error| SaveLoadError::Serialization(error.to_string()))?;
        }
        Ok(())
    }

    fn create_world_snapshot_impl(
        &self,
        game_logic: &GameLogic,
        capture_runtime: impl FnOnce(&GameLogic) -> WorldRuntimeSnapshot,
    ) -> SaveLoadResult<WorldSnapshot> {
        Self::validate_capture(game_logic)?;
        log::info!("Creating world snapshot from game state");

        let captured = self.snapshot_all_objects(game_logic)?;
        let mut players = self.snapshot_all_players(game_logic)?;
        records::player_upgrade_persist::stamp_completed_upgrades(&mut players, game_logic);

        let pending_combat = game_logic.weapons.combat_system.pending_combat_snapshot();
        let combat_projectile =
            records::combat_projectile_persist::capture_record(game_logic, &pending_combat)?;
        let (objects, lifecycle_records) = captured.into_records(game_logic)?;
        let shroud = self.snapshot_shroud_state(game_logic)?;
        let object_sightings = if shroud.grid.is_some() {
            game_logic.snapshot_object_sightings()
        } else {
            Default::default()
        };

        let combat_particles = game_logic.combat_particles().snapshot_for_save();
        combat_particles.validate().map_err(SaveLoadError::Corrupted)?;

        let snapshot = WorldSnapshot {
            timestamp: game_engine::common::clock::wall_time(),
            frame_number: game_logic.get_current_frame(),
            // Last observed base-seed broadcast for the driving instance
            // (broadcast channel for recorder/skirmish/save reseeds).
            random_seed: game_logic.timing.logic_base_seed as u64,

            objects,
            players,
            player_team: records::player_team_chunks::stamp_from_live(game_logic)?,
            terrain: self.snapshot_terrain(game_logic)?,
            weather: game_logic.weather_state().clone(),
            ai_players: game_logic.snapshot_host_ai_players_for_save(),
            ai_player_queue: Some(records::ai_player_queue_persist::capture(game_logic)?),
            body_rules: records::body_rules_persist::capture(game_logic),
            initial_skirmish: None,
            a10_flight: Some(records::a10_flight_persist::capture(game_logic)?),
            session_clock: game_logic.snapshot_session_clock(),
            native_hulk_max_lifetime_override: game_logic.view.draw_effects.native_hulk_max_lifetime_override,
            special_power_strikes: self.snapshot_special_power_strikes(game_logic)?,
            combat_particles,
            host_upgrades: self.snapshot_host_upgrades(game_logic),
            // Direct GameLogic-owned allocator; zero is never a valid next
            // sequence and the getter preserves that invariant.
            next_weapon_discharge_sequence: game_logic
                .weapon_discharge_next_sequence_for_snapshot(),
            // SaveFileManager's logic-only entry point intentionally writes
            // this default. CnCGameEngine captures the renderer-owned DTO and
            // attaches it through the explicit companion-aware save API.
            client_drawables: ClientDrawableWorldSnapshot::default(),
            w3d_ghost_archive: Some(capture_w3d_ghost_archive(game_logic.fog_ghost_scene())?),
            player_template_bindings: self.snapshot_player_template_bindings(game_logic)?,
            shroud,
            object_sightings,
            railroad_cars: game_logic
                .economy
                .infrastructure
                .railroad
                .capture_continuations_in_order(
                    game_logic
                        .host_objects()
                        .registered_values()
                        .map(|object| object.id),
                ),
            camera_continuation: Some(records::camera_continuation::capture(game_logic)?),
            cia_intelligence: game_logic.cia_intelligence().clone(),
            sell_list: self.snapshot_sell_list(game_logic),
            is_scoring_enabled: game_logic.is_scoring_enabled(),
            limit_superweapons: game_logic.skirmish_rules().limit_superweapons,
            cave_system: game_logic.cave_networks().clone(),
            tunnel_network: game_logic.tunnel_network_registry().clone(),
            airfield_parking: self.snapshot_airfield_parking(game_logic),
            world_runtime: {
                let mut runtime = capture_runtime(game_logic);
                runtime.side_scripts = Some(records::script_lists_persist::capture(game_logic)?);
                runtime
            },
            // Driving instance's C++ ADC RNG continuation. Restoring it after
            // reconstruction preserves the source world's future draws.
            logic_rng_seed_words: game_logic.timing.logic_random.seed_words(),
            // C++ GameStateMap::xfer moves the exact counter early in load.
            next_object_id: game_logic.next_object_id_for_snapshot().0,
            pending_combat,
            combat_projectile,
            pending_countermeasure_flares: game_logic.special_ops.countermeasures.pending_flare_spawns().to_vec(),
            audio_policy: AudioPolicySnapshot {
                policy: game_logic.queued_audio_events.policy().clone(),
            },
            dynamic_debris_generations: game_logic.current_dynamic_debris_generations(),
            lifecycle_records,
            pending_object_removals: game_logic.pending_object_removal_snapshot(),
        };
        Self::finish_capture(snapshot, game_logic)
    }

    fn finish_capture(
        mut snapshot: WorldSnapshot,
        game_logic: &GameLogic,
    ) -> SaveLoadResult<WorldSnapshot> {
        records::native_die_persist::validate_removals(&snapshot)?;
        snapshot
            .world_runtime
            .pending_commands
            .validate(&snapshot)?;
        snapshot
            .pending_combat
            .validate()
            .map_err(SaveLoadError::Corrupted)?;

        snapshot.validate_pending_countermeasure_flares()?;
        records::player_team_chunks::validate_world_capsule(&snapshot)?;
        records::player_team_chunks::validate_roster(&snapshot, &snapshot.player_team)?;

        if let Some(initial) = &game_logic
            .definitions
            .player_setup
            .initial_skirmish_admission
        {
            if let Some(origin) = game_logic
                .definitions
                .player_setup
                .replay_fork_origin
                .as_deref()
            {
                records::initial_skirmish::append_fork(&mut snapshot, origin, initial)?;
            } else {
                records::initial_skirmish::append_to_world(&mut snapshot, initial)?;
            }
        }

        log::info!(
            "World snapshot complete: {} objects, {} players",
            snapshot.objects.len(),
            snapshot.players.len()
        );

        Ok(snapshot)
    }

    /// Capture the driving world's PartitionManager equivalent;
    /// snapshotting the derived per-player presentation bytes here would lose
    /// the raw C++ looker/shrouder counters and pending undo queue.
    fn snapshot_shroud_state(
        &self,
        game_logic: &GameLogic,
    ) -> SaveLoadResult<generals_sim::shroud::ShroudSnapshot> {
        let mut snapshot = game_logic
            .services.world_services
            .shroud()
            .lock()
            .map(|manager| manager.snapshot_state())
            .map_err(|_| {
                SaveLoadError::Corrupted("ShroudManager lock poisoned while saving".to_string())
            })?;
        // C++ PartitionManager::xfer version 2 serializes the
        // SightingInfo queue once; the Rust port duplicates object unlooks
        // into the compatibility partition mirror, so the mirror's own queue
        // rides in the same snapshot (PartitionManager.cpp:4624-4658).
        snapshot.partition_grid_pending_undo_reveals = game_logic
            .services.world_services
            .snapshot_partition_pending_undo_reveals()
            .iter()
            .map(|entry| generals_sim::shroud::ShroudPendingUndoRevealSnapshot {
                object_look: false,
                where_pos: [entry.x, entry.y, 0.0],
                how_far: entry.radius,
                for_whom: entry.player_mask,
                expiration_frame: entry.apply_frame,
            })
            .collect();
        Ok(snapshot)
    }

    /// Preflight borrows the receiver immutably. After retirement this direct
    /// API can fail partway through replacement, so production loads use a
    /// detached candidate until every post-load callback succeeds.
    pub fn restore_from_snapshot(
        &self,
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        let mut profile = crate::save_load::load_profile::LoadProfile::start();
        let prepared = self.prepare_world_restore(snapshot, game_logic)?;
        profile.mark("snapshot_preflight");
        Self::retire_outgoing_objects(game_logic)?;

        let pathfinder_ready = self.admit_saved_roster(
            snapshot,
            game_logic,
            prepared.admission,
            &prepared.a10_delivery,
        )?;
        profile.mark("snapshot_roster");
        self.restore_world_systems(snapshot, game_logic, prepared.ghosts)?;
        Self::restore_partition_and_reveals(snapshot, game_logic)?;
        Self::restore_power_deliveries(
            snapshot,
            game_logic,
            prepared.a10_delivery,
            prepared.carpet_delivery,
        )?;
        Self::restore_production_and_weapons(snapshot, game_logic);
        records::ai_team_persist::apply_prepared(prepared.ai_team, game_logic)?;
        Self::restore_object_abilities(snapshot, game_logic)?;
        Self::restore_behavior_updates(snapshot, game_logic)?;
        self.restore_runtime_and_projectiles(snapshot, game_logic, prepared.continuations)?;
        Self::restore_ai_orders_and_teams(snapshot, game_logic)?;
        Self::finish_actor_admission(snapshot, game_logic)?;
        profile.mark("snapshot_objects");
        Self::restore_camera_and_spatial_links(game_logic, prepared.camera, prepared.partition)?;
        Self::restore_path_claims(snapshot, game_logic, pathfinder_ready)?;
        Self::finish_world_postload(snapshot, game_logic)?;
        profile.mark("snapshot_postload");

        log::info!("World restoration complete");
        Ok(())
    }

    fn prepare_world_restore<'a>(
        &self,
        snapshot: &'a WorldSnapshot,
        game_logic: &GameLogic,
    ) -> SaveLoadResult<PreparedRestore<'a>> {
        Self::validate_world_records(snapshot, game_logic)?;
        let bridge_behavior = records::bridge_behavior_persist::prepare(
            snapshot.lifecycle_records.bridge_behavior.as_ref(),
            snapshot,
            game_logic,
        )?;
        let hotkey_groups =
            records::hotkey_squad_persist::read_typed_control_groups(&snapshot.lifecycle_records)?;
        for object in snapshot.objects.values() {
            object.lifecycle.upgrades.validate(&object.template_name, game_logic)?;
        }
        records::player_team_chunks::validate_world_capsule(snapshot)?;
        let player_team_chunks = &snapshot.player_team;
        let side_scripts =
            records::script_lists_persist::prepare_from_snapshot(snapshot, game_logic)?;
        Self::validate_object_references(snapshot)?;
        // Report missing gameplay references before any dependent visual record.
        records::world_codec::validate_drawable_records(snapshot)?;
        self.validate_restore_receiver(snapshot, game_logic)?;
        let initial_skirmish = Self::prepare_skirmish(snapshot, game_logic)?;
        let camera =
            records::camera_continuation::decode_logic(snapshot.camera_continuation.as_ref())?;
        if !game_logic.combat_particles().can_clear() {
            return Err(SaveLoadError::Corrupted(
                "snapshot replacement requires the actual live receiving particle manager".into(),
            ));
        }
        let projectiles = snapshot.combat_projectile.decode(Some(&snapshot.objects))?;
        let mut pending = std::borrow::Cow::Borrowed(&snapshot.pending_combat);
        if let Some(statuses) = &projectiles.queued_statuses {
            pending
                .to_mut()
                .restore_damage_statuses(statuses)
                .map_err(|error| SaveLoadError::Corrupted(error.into()))?;
        }
        let partition = records::partition_continuation_persist::decode(
            &snapshot.lifecycle_records.partition_continuation,
        )?;
        records::partition_continuation_persist::validate(
            &partition,
            &snapshot.objects,
            &snapshot.shroud,
        )?;
        records::object_lifecycle::validate_repair_docks(&snapshot.objects, game_logic)?;
        records::native_die_persist::validate(snapshot, game_logic)?;
        records::transport_movement_persist::validate(snapshot)?;
        let carpet_delivery = records::carpet_bomb_persist::prepare(
            snapshot.lifecycle_records.carpet_bomb.as_ref(),
            &snapshot.special_power_strikes.strikes,
        )?;

        let body_rules = records::body_rules_persist::decode_policy(&snapshot.body_rules)?;
        Self::validate_physics_and_spawns(snapshot, game_logic)?;
        let a10_delivery = records::a10_flight_persist::decode_and_validate(snapshot, game_logic)?;
        let ai_team = Self::prepare_ai_team(snapshot, game_logic)?;
        // Reject malformed companion bytes before this API mutates its receiver.
        // Production map loading then restores this candidate world atomically.
        let ghosts = snapshot
            .w3d_ghost_archive
            .as_ref()
            .map(decode_w3d_ghost_archive)
            .transpose()?
            .unwrap_or_default();
        records::player_team_chunks::validate_roster(snapshot, player_team_chunks)?;
        let players = records::player_team_chunks::plan_saved_player_admission(
            snapshot,
            player_team_chunks,
            game_logic,
        )?;
        records::player_team_chunks::validate_definitions_with_planned_admission(
            game_logic,
            player_team_chunks,
            &players,
        )?;
        Ok(PreparedRestore {
            admission: PreparedAdmission {
                initial_skirmish,
                body_rules,
                players,
                hotkey_groups,
            },
            ghosts,
            a10_delivery,
            carpet_delivery,
            ai_team,
            continuations: PreparedContinuations {
                bridge_behavior,
                side_scripts,
                pending,
                projectiles,
            },
            camera,
            partition,
        })
    }

    fn prepare_skirmish(
        snapshot: &WorldSnapshot,
        game_logic: &GameLogic,
    ) -> SaveLoadResult<Option<Box<crate::skirmish_config::saved_admission::SavedSkirmishAdmission>>>
    {
        let setup = &game_logic.definitions.player_setup;
        let templates = setup.player_template_definitions.as_ref();
        let multiplayer = setup.multiplayer_definitions.as_deref();
        let initial_skirmish = records::initial_skirmish::read_for_restore_with_settings(
            snapshot,
            templates,
            multiplayer,
        )?;
        if game_logic.game_mode() == GameMode::Skirmish && initial_skirmish.is_none() {
            return Err(SaveLoadError::Corrupted(
                "missing saved initial SkirmishGameInfo admission".into(),
            ));
        }
        if let Some(initial) = &initial_skirmish {
            initial
                .validate_definitions_with_settings(templates, multiplayer)
                .map_err(crate::save_load::SaveLoadError::Corrupted)?;
        }
        Ok(initial_skirmish)
    }

    fn prepare_ai_team<'a>(
        snapshot: &'a WorldSnapshot,
        game_logic: &GameLogic,
    ) -> SaveLoadResult<Option<records::ai_team_persist::PreparedAiTeam<'a>>> {
        // The candidate already owns the incoming authored graph. TerrainSnapshot
        // does not replace Waypoints. Validate incoming IDs before retiring actors.
        let terrain_owner = game_logic.services.world_services.terrain();
        let terrain = terrain_owner
            .read()
            .map_err(|_| SaveLoadError::Corrupted("TMAI receiving Terrain unavailable".into()))?;
        records::ai_team_persist::prepare(
            snapshot.lifecycle_records.ai_teams.as_ref(),
            |id| snapshot.objects.contains_key(&id),
            terrain.waypoints(),
        )
    }

    fn validate_world_records(snapshot: &WorldSnapshot, game_logic: &GameLogic) -> SaveLoadResult<()> {
        snapshot.validate_pending_countermeasure_flares()?;
        Self::validate_spatial_records(snapshot)?;
        snapshot
            .session_clock
            .validate()
            .map_err(|error| SaveLoadError::Corrupted(error.into()))?;
        snapshot.audio_policy.validate()?;
        validate_cave_tracker(snapshot)?;
        validate_flight_decks(snapshot, game_logic)?;
        // Reject malformed terrain before retiring or replacing the receiver.
        snapshot.terrain.validate()?;
        for object in snapshot.objects.values() {
            records::receiving_template::validate_turret_source(game_logic, &object.template_name)?;
        }
        Self::validate_continuations(snapshot)?;
        Ok(())
    }

    fn validate_object_references(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
        let script_tail = snapshot.world_runtime.script_engine_tail.as_ref();
        if script_tail.is_none()
            && snapshot
                .objects
                .values()
                .any(|object| !object.instance_name.is_empty())
        {
            return Err(SaveLoadError::Corrupted(
                "named objects require the saved ScriptEngine cache".into(),
            ));
        }
        if let Some(tail) = script_tail
            && (tail.named_objects.len() > u16::MAX as usize
                || tail.named_objects.iter().any(|(name, id)| {
                    name.contains('\0')
                        || (*id != 0
                            && !snapshot
                                .objects
                                .get(&ObjectId(*id))
                                .is_some_and(|object| object.id.0 == *id))
                }))
        {
            return Err(SaveLoadError::Corrupted(
                "invalid receiving named script cache history".into(),
            ));
        }
        for object in snapshot.objects.values() {
            if let Some(entry) = &object.disguise {
                if (!entry.disguise_as_template.is_empty() && entry.disguise_as_player_id.is_none())
                    || (!entry.disguise_pending_template.is_empty()
                        && entry.disguise_pending_player_id.is_none())
                    || (entry.disguise_as_player_id.is_some() && entry.disguise_as_template.is_empty())
                    || (entry.disguise_pending_player_id.is_some()
                        && entry.disguise_pending_template.is_empty())
                    || (!entry.disguise_as_template.is_empty() && entry.disguise_as_team > 3)
                    || (!entry.disguise_pending_template.is_empty() && entry.disguise_pending_team > 3)
                {
                    return Err(SaveLoadError::Corrupted(
                        "inconsistent disguise identity/template continuation".into(),
                    ));
                }

                for id in [
                    entry.disguise_as_player_id,
                    entry.disguise_pending_player_id,
                ]
                .into_iter()
                .flatten()
                {
                    if !snapshot.players.iter().any(|player| player.id == id) {
                        return Err(SaveLoadError::Corrupted(format!(
                            "disguise references absent player {id}"
                        )));
                    }
                }
            }
            if let Some(entry) = &object.persist_tail
                && let Some(id) = entry.original_garrison_player_id
                && (entry.original_team.is_none()
                    || !snapshot.players.iter().any(|player| player.id == id))
            {
                return Err(SaveLoadError::Corrupted(format!(
                    "original garrison references invalid player {id}"
                )));
            }
            if let Some(player_id) = object.modules.open_contain_entered
                && !snapshot.players.iter().any(|player| player.id == player_id)
            {
                return Err(SaveLoadError::Corrupted(format!(
                    "OpenContain entrant references absent player {player_id}"
                )));
            }
        }
        for (_, network) in snapshot.cave_system.networks() {
            for id in &network.contained {
                if !snapshot.objects.contains_key(id) {
                    return Err(SaveLoadError::Corrupted(format!(
                        "cave tracker postload object {} missing",
                        id.0
                    )));
                }
            }
        }
        snapshot
            .tunnel_network
            .validate_postload_objects(|id| snapshot.objects.contains_key(&id))
            .map_err(SaveLoadError::Corrupted)?;
        Ok(())
    }

    fn validate_restore_receiver(
        &self,
        snapshot: &WorldSnapshot,
        game_logic: &GameLogic,
    ) -> SaveLoadResult<()> {
        self.validate_object_restore_admission(&snapshot.objects, game_logic)?;
        Self::validate_idle_receiver(game_logic)?;
        game_logic
            .validate_saved_partition_geometry(
                &snapshot.shroud,
                snapshot.world_runtime.terrain_active_boundary,
            )
            .map_err(SaveLoadError::Corrupted)?;
        self.validate_receiving_object_templates(&snapshot.objects, game_logic)?;
        for object in snapshot.objects.values() {
            object.validate_receiving_body(game_logic)?;
        }
        Ok(())
    }

    fn validate_physics_and_spawns(
        snapshot: &WorldSnapshot,
        game_logic: &GameLogic,
    ) -> SaveLoadResult<()> {
        generals_sim::railroad::HostRailroadRegistry::validate_continuations(
            &snapshot.railroad_cars,
            |id| snapshot.objects.contains_key(&id),
        )
        .map_err(SaveLoadError::Corrupted)?;
        for (owner, object) in &snapshot.objects {
            let Some(physics) = &object.lifecycle.components.physics else {
                return Err(SaveLoadError::Corrupted(
                    "snapshot is missing an Object physics lifecycle continuation".into(),
                ));
            };
            if !physics.valid_for_owner(*owner) {
                return Err(SaveLoadError::Corrupted(format!(
                    "invalid physics lifecycle for object {}", owner.0
                )));
            }
        }
        super::super::spawn_behavior_persist::preflight(
            &snapshot.objects,
            game_logic,
        )?;
        Ok(())
    }

    fn retire_outgoing_objects(game_logic: &mut GameLogic) -> SaveLoadResult<()> {
        // Retire outgoing callbacks while their original frame/players/teams
        // still exist. Later object restoration may only reset an empty roster;
        // it must not run old destructors against newly restored owners.
        // Pending old-world starts are not incoming snapshot output. Isolate
        // them BEFORE destruction: retirement itself emits required stops and
        // other immediate callback output against the outgoing identities/poses.
        let pending_audio_before_retirement = game_logic.queued_audio_events.drain_requests();
        if let Err(error) =
            game_logic.destroy_all_objects_immediate_with_effects_checked(&mut Default::default())
        {
            // A failed retirement retains its exact owner. Preserve both the
            // previous pending output and the partial retirement output, without
            // replaying callbacks or pretending the receiver was replaced.
            let retirement_audio = game_logic.queued_audio_events.drain_requests();
            game_logic
                .queued_audio_events
                .restore_requests(pending_audio_before_retirement);
            game_logic
                .queued_audio_events
                .extend_admitted(retirement_audio);
            return Err(SaveLoadError::Corrupted(format!(
                "outgoing Object retirement: {error}"
            )));
        }
        // Successful retirement keeps its newly emitted output. Only the
        // superseded pending old-world output is discarded here.
        drop(pending_audio_before_retirement);
        Ok(())
    }

    /// Preserve the old map-ready flag until every actor and path is restored.
    fn admit_saved_roster(
        &self,
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
        admission: PreparedAdmission,
        a10_delivery_candidate: &records::a10_flight_persist::Decoded,
    ) -> SaveLoadResult<bool> {
        let PreparedAdmission {
            initial_skirmish,
            body_rules: body_rules_candidate,
            players: planned_player_admission,
            hotkey_groups,
        } = admission;
        let player_team_chunks = &snapshot.player_team;
        let player_chunk_has_squads = player_team_chunks.players.is_some();
        let object_order = &snapshot.lifecycle_records.object_order;
        // Apply the saved rules before constructing any actors or paths.
        game_logic.apply_motion_rules(snapshot.world_runtime.motion_rules);
        game_logic.view.draw_effects.native_hulk_max_lifetime_override =
            snapshot.native_hulk_max_lifetime_override;
        game_logic.definitions.player_setup.replay_fork_origin =
            records::initial_skirmish::fork_origin(snapshot)
                .cloned()
                .map(Box::new);
        if game_logic
            .definitions
            .player_setup
            .replay_fork_origin
            .is_some()
        {
            game_logic.select_local_player(initial_skirmish.as_ref().and_then(|s| s.local_slot));
        }
        game_logic.definitions.player_setup.initial_skirmish_admission = initial_skirmish;
        game_logic.reset_victory_runtime_for_load();
        game_logic.clear_victory_observation();
        // These are transient UI births, not snapshot state. Clear for every
        // replacement, including detached snapshots without a camera continuation.
        // Production prepares this direct mutating restore on a detached candidate.
        game_logic.view.session_view.world_animations.clear();
        game_logic.feedback.health_events.clear();
        game_logic.events.ownership_events.clear();
        game_logic.events.economy_events.clear();
        game_logic.events.attack_events.clear();
        game_logic.events.production_events.clear();
        // Replacement starts a new runtime output identity. Detached production
        // candidates own this state, so rejection cannot consume live receipts.
        game_logic.feedback.movement_events.reset();
        game_logic.feedback.construction_events.reset();
        game_logic.feedback.eva_announcements.reset();
        log::info!(
            "Restoring world from snapshot: {} objects, {} players",
            snapshot.objects.len(),
            snapshot.players.len()
        );

        // Restore frame number
        game_logic.set_current_frame(snapshot.frame_number);
        game_logic.restore_session_clock(
            snapshot.session_clock.elapsed_seconds,
            snapshot.session_clock.carried_seconds,
        );
        // These host-wide residual passes recur every frame. Their heap belongs
        // to the receiving timeline, so old wake frames cannot survive a rewind.
        game_logic.reset_recurring_updates();
        // The outgoing timeline's path requests must not coexist with the
        // newly admitted objects and saved AI requests. C++ world reset calls
        // AI::reset -> Pathfinder::reset before loading the replacement.
        let pathfinder_ready = game_logic.pathfinding_system.map_ready;
        game_logic.pathfinding_system.reset_for_new_timeline();
        // Restore before Objects are reconstructed and invoke creation callbacks.
        let debris_mask = game_logic.current_dynamic_debris_skip_mask();
        game_logic
            .admit_dynamic_debris_runtime_state(debris_mask, snapshot.dynamic_debris_generations);

        game_logic.install_validated_body_damage_policy(body_rules_candidate);

        // Lighting was validated with every other capsule before retirement.
        // Commit the prepared rules before Players and Objects are rebuilt.
        if let Some(rules) = a10_delivery_candidate.lighting.clone() {
            game_logic.install_validated_lighting_rules(rules);
        }

        // C++ Object.cpp:4218-4246 writes trigger slots after pose. Restore
        // HOST_TRIGGER_WORLD (including m_iPos) before recreate/set_position
        // so units already inside do not emit a fresh ENTERED_AREA edge.
        self.restore_object_triggers(snapshot, game_logic);

        // C++ parity order: players/teams before objects, then world systems.
        // Rust's manual non-map admission is reconstructed only after outgoing
        // object destructors have run against their original owners.
        records::player_team_chunks::admit_planned_saved_players(
            game_logic,
            &planned_player_admission,
        )?;
        self.restore_all_players(&snapshot.players, game_logic)?;
        records::player_team_chunks::apply_before_objects(game_logic, player_team_chunks)?;
        if !player_chunk_has_squads && let Some(groups) = hotkey_groups.as_ref() {
            records::hotkey_squad_persist::apply_control_groups_to_logic(game_logic, groups)?;
        }
        self.restore_player_template_bindings(snapshot, game_logic)?;
        self.restore_object_roster(
            &snapshot.objects,
            snapshot.next_object_id,
            object_order,
            pathfinder_ready,
            game_logic,
        )?;
        // C++ Object admission notifications stamp the restored frame as the
        // last objects-changed-trigger-areas time; the lazy guard-area scan
        // window must not expire against a pre-save stamp.
        game_logic
            .battle.area_queries.frame_objects_changed_trigger_areas
            .set(game_logic.timing.frame);
        for (&id, object) in &snapshot.objects {
            if let Some(repair_dock) = object.lifecycle.repair_dock {
                repair_dock.apply(id, game_logic);
            }
        }
        records::native_die_persist::apply(snapshot, game_logic);
        self.restore_object_continuations(snapshot, game_logic);
        self.restore_cia_and_sell(snapshot, game_logic);
        Ok(pathfinder_ready)
    }

    fn restore_world_systems(
        &self,
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
        ghosts: generals_sim::w3d_ghost::W3DGhostObjectManager,
    ) -> SaveLoadResult<()> {
        self.restore_terrain(&snapshot.terrain, game_logic)?;
        self.restore_weather(&snapshot.weather, game_logic)?;
        // AI::xfer transfers its version alone. The admitted PlayerList
        // already owns build permissions, and each saved AI owns difficulty.
        self.restore_ai_players(&snapshot.ai_players, game_logic)?;
        if game_logic.definitions.player_setup.replay_fork_origin.is_some() {
            crate::skirmish_config::saved_admission::sync_fork_controllers(game_logic);
        }
        self.restore_special_power_strikes(&snapshot.special_power_strikes, game_logic)?;
        self.restore_combat_particles(&snapshot.combat_particles, game_logic)?;
        self.restore_host_upgrades(&snapshot.host_upgrades, game_logic)?;
        records::player_upgrade_persist::apply_completed_upgrades(snapshot, game_logic);
        // The counter is the next unused logical accepted-discharge ID.
        // The runtime setter clamps a malformed zero to one and clears
        // transient presentation events so a load cannot replay pre-save FX.
        game_logic.restore_weapon_discharge_next_sequence(snapshot.next_weapon_discharge_sequence);

        // C++ `GameState.cpp:661,683` saveLock around load. Manager xfer
        // unlocks internally to recreate saved modules.
        // The already decoded manager is private to this load candidate.
        // Commit at the original GhostObject phase; no shared pending slot.
        game_logic.install_saved_fog_ghost_scene(ghosts);
        // CHUNK_GameClient belongs to the presentation client. The host keeps
        // its bytes staged until the candidate GameLogic commits; applying
        // them here would mutate the still-playable client's drawables.
        let visual_world = gamelogic::helpers::ClientVisualHandle::new(std::sync::Arc::clone(
            &game_logic.services.world_services,
        ));
        restore_objectless_from_client_drawables(&visual_world, &snapshot.client_drawables);
        // The logical builder has no native presentation owner. Its caller
        // restores CHUNK_ParticleSystem into the detached native candidate after
        // reconstructing that candidate's saved Drawables, before terrain admit.
        // Direct WorldSnapshot restore has no archive companion. Full saves
        // explicitly prepare/admit their paired TerrainVisual in the caller.
        Ok(())
    }

    fn restore_partition_and_reveals(
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        // Restore saved partition counters after object and team callbacks.
        // The counters already include authored reveal actions.
        if snapshot.shroud.grid.is_some()
            || !snapshot.shroud.pending_undo_shroud_reveals.is_empty()
            || !snapshot.shroud.partition_grid_pending_undo_reveals.is_empty()
            || !snapshot.shroud.pending_full_reveal_players.is_empty()
            || !snapshot.shroud.pending_permanent_reveal_players.is_empty()
        {
            game_logic
                .prepare_saved_partition_boundary(snapshot.world_runtime.terrain_active_boundary)
                .map_err(SaveLoadError::Corrupted)?;
            game_logic
                .restore_receiving_partition_grid(
                    &snapshot.shroud,
                    &snapshot.object_sightings,
                    snapshot.frame_number as u32,
                )
                .map_err(SaveLoadError::Corrupted)?;
            let local_id = game_logic.local_player_id();
            if let Some(local_id) = local_id {
                let services = game_logic.services.world_services.clone();
                if let Ok(mut shroud) = services.shroud().lock() {
                    shroud.refresh_radar_shroud_for_player_into(
                        local_id,
                        snapshot.frame_number as u32,
                        game_logic.radar_mut(),
                    );
                }
            }
        }
        super::super::world_lifecycle::apply_world_lifecycle(snapshot, game_logic)?;
        Ok(())
    }

    fn restore_power_deliveries(
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
        a10_delivery_candidate: records::a10_flight_persist::Decoded,
        carpet_delivery: Option<CarpetBombRecordSnapshot>,
    ) -> SaveLoadResult<()> {
        let mut restored_a10_registry = a10_delivery_candidate.registry;
        for id in &a10_delivery_candidate.live_transport_bindings {
            let actor = game_logic
                .objects
                .get(id)
                .ok_or_else(|| SaveLoadError::Corrupted(format!("missing A10 transport {}", id.0)))?;
            if !restored_a10_registry.restore_transport_lifetime(*id, &actor.display.visual_draw_identity_token) {
                return Err(SaveLoadError::Corrupted(format!("unbound A10 transport {}", id.0)));
            }
        }
        game_logic.special_ops.deliveries.a10_strike = restored_a10_registry;
        game_logic
            .special_power_strikes_mut()
            .reconcile_a10_delivery_ownership(&a10_delivery_candidate.live_strike_ids);
        // Object admission can start shared powers. Install the saved Player
        // countdowns after those callbacks have completed.
        for saved in &snapshot.players {
            if let Some(player) = game_logic.get_player_mut(saved.id) {
                player.general_name.clone_from(&saved.general_name);
                player.shared_special_power_cooldowns = saved
                    .shared_special_power_cooldowns
                    .iter()
                    .filter(|(_, remaining)| **remaining > 0.0)
                    .map(|(power, &remaining)| (power.clone(), remaining))
                    .collect();
                player.authored_special_power_timers = saved
                    .authored_special_power_timers
                    .iter()
                    .map(|(name, &remaining)| (name.clone(), remaining))
                    .collect();
            }
        }
        super::super::battle_plan_persist::apply(
            snapshot.lifecycle_records.battle_plans.as_ref(),
            game_logic,
        )?;
        super::super::booby_trap_persist::apply(
            snapshot.lifecycle_records.booby_traps.as_ref(),
            game_logic,
        )?;
        records::carpet_bomb_persist::apply(carpet_delivery, game_logic)?;
        Ok(())
    }

    fn restore_production_and_weapons(snapshot: &WorldSnapshot, game_logic: &mut GameLogic) {
        for (&id, saved) in &snapshot.objects {
            if let Some(door) = saved.production_door
                && let Some(object) = game_logic.host_object_mut(id)
            {
                object.work.production.production_doors = door.doors;
                object.work.construction.complete_clear_frame = door.construction_complete_clear_frame;
                let phase = door.doors.phases[usize::from(door.doors.active_index)];
                object.apply_production_door_phase(phase);
                if door.construction_complete_clear_frame > 0 {
                    let bit = crate::game_logic::host_enum_table_residual::construction_complete_model_bit();
                    object.model_condition_bits |= 1u128 << bit;
                }
            }
        }
        for (&id, saved) in &snapshot.objects {
            if let Some(object) = game_logic.host_object_mut(id) {
                saved.lifecycle.weapon_set.apply(object);
            }
        }
        Self::restore_all_weapon_barrel_cursors(&snapshot.objects, game_logic);
    }

    fn restore_object_abilities(
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        // Restore plant requests and hidden riders after all targets exist.
        for (&id, saved) in &snapshot.objects {
            if let Some(ability) = saved.lifecycle.special_ability {
                ability.apply(id, game_logic);
            }
        }
        for (&id, saved) in &snapshot.objects {
            if let Some(hijacker) = saved.lifecycle.hijacker {
                super::super::object_ability::restore_hijacker(id, hijacker, game_logic);
            }
        }
        super::super::dock_queue_persist::apply(
            snapshot.lifecycle_records.dock_queues.as_ref(),
            game_logic,
        )?;
        game_logic.special_ops.countermeasures.clear();
        for saved in snapshot.objects.values() {
            if let Some(state) = &saved.aircraft_countermeasures {
                game_logic.special_ops.countermeasures.restore_state(saved.id, state.clone());
            }
            saved.lifecycle.apply_proximity_updates(saved.id, game_logic);
        }
        game_logic.special_ops.countermeasures.restore_pending_flare_spawns(
            snapshot.pending_countermeasure_flares.clone(),
        );
        super::super::deliver_payload_persist::apply(
            snapshot.lifecycle_records.deliver_payloads.as_ref(),
            game_logic,
        )?;
        for (&id, saved) in &snapshot.objects {
            if let Some(object) = game_logic.host_objects_mut().get_mut(&id) {
                saved.lifecycle.apply_armor_and_upgrades(object);
                saved.lifecycle.apply_death_and_private_status(object);
            }
        }
        Ok(())
    }

    fn restore_behavior_updates(
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        super::super::auto_deposit_persist::apply(
            snapshot.lifecycle_records.auto_deposits.as_ref(),
            game_logic,
        )?;
        super::super::supply_drop_persist::apply(
            snapshot.lifecycle_records.supply_drops.as_ref(),
            game_logic,
        )?;
        super::super::jet_ai_persist::apply(
            snapshot.lifecycle_records.jet_ai.as_ref(),
            game_logic,
        )?;
        super::super::chinook_ai_persist::apply(
            snapshot.lifecycle_records.chinook_ai.as_ref(),
            game_logic,
        )?;
        super::super::hacker_income_persist::apply(
            snapshot.lifecycle_records.hacker_income.as_ref(),
            game_logic,
        )?;
        super::super::warehouse_crippling_persist::apply(
            snapshot.lifecycle_records.warehouse_crippling.as_deref(),
            game_logic,
        );
        super::super::helix_napalm_persist::apply(
            snapshot.lifecycle_records.helix_napalm.as_ref(),
            game_logic,
        )?;
        super::super::money_crate_persist::apply(snapshot, game_logic);
        super::super::gps_scrambler_persist::apply(
            snapshot.lifecycle_records.gps_scrambler.as_ref(),
            game_logic,
        )?;
        super::super::dynamic_shroud_persist::apply(
            snapshot.lifecycle_records.dynamic_shroud.as_ref(),
            game_logic,
        )?;
        super::super::angry_mob_persist::apply(
            snapshot.lifecycle_records.angry_mob.as_ref(),
            game_logic,
        )?;
        super::super::cleanup_hazard_persist::apply(
            snapshot.lifecycle_records.cleanup_hazard.as_deref(),
            game_logic,
        );
        for object in snapshot.objects.values() {
            game_logic
                .objects
                .replace_point_defense_states(object.id, object.point_defense.clone());
            game_logic.objects.replace_laser_beam(object.id, object.laser_beam);
        }
        super::super::projectile_stream_persist::apply(
            snapshot.lifecycle_records.projectile_streams.as_deref(),
            game_logic,
        )?;
        // Keep the exit deadline overlay at its existing point in world restore.
        for object in game_logic.objects.registered_values_mut() {
            object.transit.passengers.frame_exit_not_busy = snapshot
                .objects
                .get(&object.id)
                .map_or(0, |saved| saved.lifecycle.frame_exit_not_busy);
        }
        Ok(())
    }

    fn restore_runtime_and_projectiles(
        &self,
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
        continuations: PreparedContinuations<'_>,
    ) -> SaveLoadResult<()> {
        let PreparedContinuations { bridge_behavior, side_scripts, pending, projectiles: projectile_continuation } = continuations;
        let script_tail = snapshot.world_runtime.script_engine_tail.as_ref();
        let map_bridge_bindings = bridge_behavior
            .map(|saved| saved.apply(game_logic))
            .unwrap_or_default();
        super::super::object_runtime::apply(snapshot, game_logic)?;
        super::super::ai_player_queue_persist::apply_from_snapshot(snapshot, game_logic)?;
        super::super::inferno_fire_persist::apply(
            snapshot.lifecycle_records.inferno_fire.as_ref(),
            game_logic,
        )?;
        super::super::firewall_persist::apply(
            snapshot.lifecycle_records.firewall.as_ref(),
            game_logic,
        )?;
        super::super::neutron_slow_death_persist::apply(
            snapshot.lifecycle_records.neutron_slow_death.as_ref(),
            game_logic,
        )?;
        for (&id, saved) in &snapshot.objects {
            if let Some(object) = game_logic.host_object_mut(id) {
                saved.stealth.apply(object);
            }
        }
        super::super::score_keeper_persist::apply(
            snapshot.lifecycle_records.score_keeper.as_ref(),
            game_logic,
        )?;

        self.sync_all_garrisoned_units_from_occupants(game_logic);
        self.restore_game_logic_persist_tail(snapshot, game_logic);
        super::super::world_runtime_persist::apply_world_runtime(
            &snapshot.world_runtime,
            script_tail,
            game_logic,
        )?;
        if let Some(saved) = side_scripts {
            records::script_lists_persist::restore(saved, game_logic)?;
        }
        // Terrain's saved active boundary is restored after the shroud grid.
        // Preserve saved object bits while making future pose changes use it.
        game_logic.sync_receiving_map_extent();
        super::super::garrison_firepoint_persist::apply(
            snapshot.lifecycle_records.garrison_firepoint.as_deref(),
            game_logic,
        )?;
        for (&id, saved) in &snapshot.objects {
            if let Some(detector) = saved.stealth_detector
                && let Some(object) = game_logic.host_object_mut(id)
            {
                object.set_detector_state(detector.enabled, detector.range, detector.rate_frames);
                object.sensors.detector.next_scan_frame = detector.next_scan_frame;
            }
        }

        game_logic
            .weapons.combat_system
            .restore_pending_combat(&pending);
        game_logic.weapons.combat_system.restore_historic_damage(projectile_continuation.history);
        game_logic
            .queued_audio_events
            .restore_policy(snapshot.audio_policy.policy.clone());
        game_logic
            .weapons.combat_system
            .restore_live_projectile_arena(projectile_continuation.arena);
        // Runtime birth tokens belong to this receiving world, not the saved world.
        game_logic
            .rebind_projectile_actor_births()
            .map_err(SaveLoadError::Corrupted)?;

        gamelogic::weapon::WeaponContinuation::restore(
            &game_logic.services.world_services,
            snapshot.combat_projectile.legacy.as_ref(),
        )
        .map_err(SaveLoadError::Corrupted)?;

        game_logic.restore_owned_bridge_bindings(&map_bridge_bindings);
        Ok(())
    }

    fn restore_ai_orders_and_teams(
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        for (id, saved) in &snapshot.objects {
            let object = game_logic.host_object_mut(*id).ok_or_else(|| {
                SaveLoadError::Corrupted("missing admitted BaseAI receiver".into())
            })?;
            let owner = saved.modules.base_ai.as_ref().ok_or_else(|| {
                SaveLoadError::Corrupted("missing admitted BaseAI capsule".into())
            })?;
            owner.apply_after_admission(object)?;
            object.set_transport_movement(saved.transport_movement.unwrap_or_default());
            if let Some(index) = saved.modules.follow_path {
                object
                    .unit_ai_runtime
                    .restore_follow_path_index(index)
                    .map_err(SaveLoadError::Corrupted)?;
            }
        }

        let restored_team_energy = records::player_team_chunks::apply_members(
            game_logic,
            &snapshot.player_team,
            Some(&snapshot.lifecycle_records.object_order),
        )?;
        if !restored_team_energy {
            game_logic.restore_player_power();
        }
        // Resolve saved attack assignments and prototype inheritance after
        // the restored Team roster has attached each object's exact Team.
        game_logic.sync_attack_priority_from_script_engine();
        Ok(())
    }

    fn finish_actor_admission(
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        // Recreating objects may consume random values; install the saved
        // continuation only after every restore operation succeeds. This is
        // instance state, including for callers of the direct builder API.
        game_logic.timing.logic_base_seed = snapshot.random_seed as u32;
        game_logic.timing.logic_random.set_seed_words(snapshot.logic_rng_seed_words);

        // Saved destinations and paths are canonical state, not fresh movement
        // cues. Discard only this receiver's transient restore observations.
        game_logic.feedback.movement_events.clear();
        // Rebuild the derived provider roster after all load-time radar edges.
        game_logic.rebuild_host_radar_provider_admission();
        // All saved status/HP overlays are installed. Keep the exact restored
        // Body enum and any positive-HP AI-dead flag; zero HP is always dead.
        // Pure model reconstruction must not replay damage or death callbacks.
        for object in game_logic.host_objects_mut().registered_values_mut() {
            let body_damage_state = object.active_body_ledger.body_damage_state;
            object.restore_body_observation(Some(body_damage_state));
        }
        // CPP TurretAI::loadPostProcess361–365 derives the initial team
        // from the loaded target rather than saving a stale team surrogate.
        game_logic.resolve_owned_turret_targets_after_load()?;
        Ok(())
    }

    fn restore_camera_and_spatial_links(
        game_logic: &mut GameLogic,
        camera_continuation: Option<crate::game_logic::LogicCameraContinuation>,
        partition_continuation: crate::game_logic::partition_manager::PartitionContinuation,
    ) -> SaveLoadResult<()> {
        if let Some(camera) = camera_continuation {
            game_logic
                .admit_camera_continuation(camera)
                .map_err(SaveLoadError::Corrupted)?;
        }
        // Restore exact stale COI/first-dirty history only after the receiving
        // shroud grid and every actor tail are installed. This does not flush
        // pending dirtiness or replay contact callbacks during load.
        game_logic
            .restore_partition_continuation(partition_continuation)
            .map_err(SaveLoadError::Corrupted)?;
        // Ghosts link to the exact receiving PartitionData modules, including
        // the orphan COIs rebuilt on this grid. TunnelTracker runs next.
        game_logic
            .restore_host_fog_ghost_links()
            .map_err(SaveLoadError::Corrupted)?;
        Ok(())
    }

    fn restore_path_claims(
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
        pathfinder_ready: bool,
    ) -> SaveLoadResult<()> {
        // C++ Pathfinder cells are transient; AI loadPostProcess registers
        // goals again after the receiving actors and their state exist.
        game_logic.pathfinding_system.map_ready = pathfinder_ready;
        game_logic.pathfinding_system.grid.courtesy = game_logic.rules.motion_rules.enhanced();
        let restored_path_goals = game_logic
            .pathfinding_system
            .grid
            .restore_path_goals(game_logic.objects.read(), pathfinder_ready);
        if let Some(record) = snapshot.lifecycle_records.ai_teams.as_ref() {
            game_logic.logistics.parked_hulls = record.parked_hulls.clone();
            game_logic.mark_parked_hulls();
        }
        let cell_claims = snapshot.lifecycle_records.ai_teams.as_ref()
            .filter(|_| pathfinder_ready)
            .map(|record| &record.cell_claims);
        for goal in restored_path_goals {
            let object = game_logic
                .objects
                .get_mut(&goal.object_id)
                .ok_or_else(|| SaveLoadError::Corrupted(format!("missing AI path claimant {}", goal.object_id.0)))?;
            // Preserve the saved standing claim in both modes. Only Enhanced
            // reinstates saved goals over the AI post-load calculations.
            let ground = cell_claims.is_some() && object.motion.pathfind_layer == 1 && object.motion.navigation.pathfind_goal_layer == 1;
            if ground && game_logic.rules.motion_rules.enhanced() {
                continue;
            }
            object.motion.navigation.pathfind_goal_cell = goal.cell;
            if !ground && let Some(position_cell) = goal.position_cell {
                object.motion.navigation.pathfind_cur_cell = position_cell;
            }
            if let Some(ground) = goal.ground_layer {
                object.motion.navigation.pathfind_goal_layer = ground.layer;
                object.motion.navigation.pathfind_goal_on_ground = ground.on_ground;
            }
        }
        if let Some(claims) = cell_claims {
            claims.apply(game_logic);
            // Whoever stands on a bridge holds the deck, not the ground below.
            for id in game_logic.objects.ordered_ids().to_vec() {
                let Some(object) = game_logic.objects.get(&id) else { continue };
                if object.motion.pathfind_layer == 1 || object.motion.navigation.pathfind_cur_cell.0 < 0 {
                    continue;
                }
                let grid = &mut game_logic.pathfinding_system.grid;
                let footprint = grid.path_position_footprint(object);
                grid.update_path_position_cell(&footprint, (-1, -1), object.get_position());
            }
        }
        Ok(())
    }

    fn finish_world_postload(snapshot: &WorldSnapshot, game_logic: &mut GameLogic) -> SaveLoadResult<()> {
        // Player and CaveSystem TunnelTracker postload remove saved passengers
        // from the fully reconstructed receiving partition, groups, drawable
        // and pathfinder. C++ queues the player trackers before the cave ones.
        game_logic
            .finish_tunnel_network_postload()
            .map_err(SaveLoadError::Corrupted)?;
        game_logic
            .finish_cave_system_postload()
            .map_err(SaveLoadError::Corrupted)?;
        // Guard state loadPostProcess reconstructs its attack deadline after
        // the saved nemesis and the receiving session's frame are available.
        game_logic.restore_guard_chase_deadlines_after_load();
        // Drawable.cpp:4923–4931 installs the full saved condition state.
        // Restore-time Body, weapon, and behavior projections have finished.
        for (&id, saved) in &snapshot.objects {
            if let Some(object) = game_logic.host_object_mut(id) {
                object.model_condition_bits = saved.lifecycle.weapon_set.drawable_model_conditions;
            }
        }
        // GameLogic.cpp:5001-5011 runs in loadPostProcess after object load:
        // discard the xferred high-water counter and recompute it from the
        // linked live Object list so post-load creation follows continuous-session IDs.
        game_logic.rewind_object_id_counter_after_load();
        // The rubble an Enhanced collapse stamped lives only in the transient
        // grid; the restored footprints classify as standing buildings.
        game_logic.reopen_collapses_after_load();
        game_logic
            .pathfinding_system
            .grid
            .observe_landscape(&game_logic.battle.environment.landscape.ground);
        Ok(())
    }
}
