//! World capture and restoration commit order.
use super::*;

fn validate_cave_tracker(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    for (id, object) in &snapshot.objects {
        if let Some(ModuleSnapshot::CaveContain { cave_index, .. }) =
            object.modules.get("CaveContain")
        {
            if snapshot
                .cave_system
                .index_of(*id)
                .is_some_and(|registered| registered != *cave_index)
            {
                return Err(SaveLoadError::Corrupted(
                    "CaveContain index disagrees with its registered tracker".into(),
                ));
            }
        }
    }
    Ok(())
}

fn validate_flight_decks(snapshot: &WorldSnapshot, world: &GameLogic) -> SaveLoadResult<()> {
    let invalid = || SaveLoadError::Corrupted("invalid FlightDeck continuation".into());
    let mut carriers = std::collections::HashSet::new();
    let mut occupants = std::collections::HashSet::new();
    for deck in &snapshot.airfield_parking.flight_decks {
        if !carriers.insert(deck.carrier_id)
            || deck.designated_command > 6
            || deck
                .designated_position_bits
                .iter()
                .any(|v| !f32::from_bits(*v).is_finite())
        {
            return Err(invalid());
        }
        let object = snapshot.objects.get(&deck.carrier_id).ok_or_else(invalid)?;
        let template = super::super::receiving_template::resolve(world, &object.template_name)?
            .ok_or_else(invalid)?;
        let metadata = template.flight_deck.as_ref().ok_or_else(invalid)?;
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
            if let Some(id) = space.object_id {
                if !snapshot.objects.contains_key(&id) || !occupants.insert(id) {
                    return Err(invalid());
                }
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

fn clone_world_snapshot_for_detached_migration(
    snapshot: &WorldSnapshot,
) -> SaveLoadResult<WorldSnapshot> {
    // WorldSnapshot deliberately has no Clone implementation. Detached legacy
    // migration is rare and cold, so use the canonical serde projection and
    // then restore the direct-Xfer companions skipped by that projection.
    let encoded = bincode_legacy::serialize(snapshot)
        .map_err(|error| SaveLoadError::Serialization(error.to_string()))?;
    let mut cloned: WorldSnapshot = bincode_legacy::deserialize(&encoded)
        .map_err(|error| SaveLoadError::Serialization(error.to_string()))?;
    cloned.garrison_original_team_instances = snapshot.garrison_original_team_instances.clone();
    cloned.persist_v18.script_engine_tail = snapshot.persist_v18.script_engine_tail.clone();
    cloned.w3d_ghost_archive = snapshot.w3d_ghost_archive.clone();
    cloned.particle_system_archive = snapshot.particle_system_archive.clone();
    Ok(cloned)
}

impl SnapshotBuilder {
    pub fn new() -> Self {
        Self {}
    }

    /// Admit only the checked saved logical grid into a detached receiver.
    /// This supplies no authored map or water-render configuration.
    pub(crate) fn prepare_logical_terrain_for_restore(
        &self,
        snapshot: &WorldSnapshot,
        candidate: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        validate_direct_world_snapshot_version(snapshot.version)?;
        validate_world_path_links(snapshot)?;
        snapshot
            .pending_combat
            .validate_launch_transforms()
            .map_err(SaveLoadError::Corrupted)?;
        snapshot.audio_policy.validate()?;
        validate_cave_tracker(snapshot)?;
        validate_flight_decks(snapshot, candidate)?;
        for object in snapshot.objects.values() {
            super::super::receiving_template::validate_turret_source(
                candidate,
                &object.template_name,
            )?;
        }
        // WSFL framing and contents are validated before any receiving-world
        // mutation, just like the other detached lifecycle candidates.
        super::super::player_team_chunks::validate_world_capsule(snapshot)?;
        super::super::weapon_set_persist::validate_typed_records(&snapshot.lifecycle_records)?;
        super::super::lifecycle_footers::LifecycleFooterSnapshots::validate_migration(
            &snapshot.lifecycle_tail,
            &snapshot.lifecycle_footers,
        )?;
        // Native input owns squads; validate its typed wire before world mutation.
        let _ = super::super::hotkey_squad_persist::read_typed_control_groups(
            &snapshot.lifecycle_records,
        )?;
        if candidate.object_lifecycle_callback_depth != 0
            || candidate.host_objects().registered_values().any(|object| {
                object.kill_score_phase == crate::game_logic::kill_credit::KillScorePhase::Running
            })
        {
            return Err(SaveLoadError::Corrupted(
                "restore cannot replace an active Object lifecycle callback phase".into(),
            ));
        }
        self.restore_terrain(&snapshot.terrain, candidate)
    }

    /// Create complete world snapshot from current game state
    pub fn create_world_snapshot(&self, game_logic: &GameLogic) -> SaveLoadResult<WorldSnapshot> {
        #[cfg(feature = "game_client")]
        {
            self.create_world_snapshot_impl(game_logic, None)
        }
        #[cfg(not(feature = "game_client"))]
        {
            self.create_world_snapshot_impl(game_logic)
        }
    }

    #[cfg(feature = "game_client")]
    pub fn create_world_snapshot_with_client(
        &self,
        game_logic: &GameLogic,
        client: &game_client::core::game_client::GameClient,
    ) -> SaveLoadResult<WorldSnapshot> {
        self.create_world_snapshot_impl(game_logic, Some(client))
    }

    fn create_world_snapshot_impl(
        &self,
        game_logic: &GameLogic,
        #[cfg(feature = "game_client")] client: Option<&game_client::core::game_client::GameClient>,
    ) -> SaveLoadResult<WorldSnapshot> {
        if game_logic.has_unregistered_host_objects() {
            return Err(SaveLoadError::Serialization(
                "Cannot snapshot an unfinished Object constructor".into(),
            ));
        }
        // NDIE v2 captures the ordered removal queue after synchronous death
        // callbacks return. A callback in progress has no resumable Rust stack,
        // and a failed native retirement is terminal for this receiving owner.
        if game_logic.host_objects().registered_values().any(|object| {
            object.kill_score_phase == crate::game_logic::kill_credit::KillScorePhase::Running
        }) {
            return Err(SaveLoadError::Serialization(
                "Cannot snapshot in-flight scoreTheKill".into(),
            ));
        }
        if game_logic.object_lifecycle_callback_depth != 0 {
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
                .named_script_cache
                .validate_for_save(|target| {
                    game_logic.resolve_named_script_target(target).is_some()
                })
                .map_err(|error| SaveLoadError::Serialization(error.to_string()))?;
        }

        log::info!("Creating world snapshot from game state");

        // Snapshot all objects from game state
        let objects = self.snapshot_all_objects(game_logic)?;

        // Snapshot all players
        let mut players = self.snapshot_all_players(game_logic)?;
        super::super::player_upgrade_persist::stamp_completed_upgrades(&mut players, game_logic);

        // Capture the legacy module payloads once, then lift their tagged prefix
        // records into typed serde fields. Unpromoted footer-owned bytes remain in
        // lifecycle_tail; this conversion preserves exact capsule presence,
        // ordering-independent identity, versions, and validation failures.
        let (lifecycle_records, lifecycle_tail, lifecycle_footers) = {
            let mut bytes = Vec::new();
            super::super::combat_projectile_persist::append(&mut bytes, game_logic)?;
            super::super::partition_continuation_persist::append(&mut bytes, game_logic)?;
            super::super::geometry_shape_persist::append(&mut bytes, game_logic)?;
            super::super::body_kind_persist::append(&mut bytes, game_logic)?;
            super::super::native_lifecycle_persist::append(&mut bytes, game_logic)?;
            super::super::original_disabled_persist::append(&mut bytes, game_logic)?;
            super::super::repair_dock_persist::append(&mut bytes, game_logic)?;
            super::super::object_order_persist::append(&mut bytes, game_logic)?;
            super::super::object_layer_persist::append(&mut bytes, game_logic)?;
            super::super::native_die_persist::append(&mut bytes, game_logic)?;
            super::super::special_power_cooldown_persist::append_to_lifecycle_tail(
                &mut bytes, game_logic,
            );
            super::super::special_power_cooldown_persist::append_player_general_names(
                &mut bytes, game_logic,
            );
            super::super::battle_plan_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::subdual_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::booby_trap_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::carpet_bomb_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::production_door_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::rebuild_hole_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::weapon_set_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::ability_hijack_persist::append_to_lifecycle_tail(&mut bytes, game_logic);

            super::super::ai_team_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::dock_queue_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::module_runtime_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::deliver_payload_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::auto_deposit_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::supply_drop_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::jet_ai_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::chinook_ai_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::hacker_income_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::warehouse_crippling_persist::append_to_lifecycle_tail(
                &mut bytes, game_logic,
            );
            super::super::helix_napalm_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::money_crate_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::gps_scrambler_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::dynamic_shroud_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::angry_mob_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::power_plant_rods_persist::append_to_lifecycle_tail(
                &mut bytes, game_logic,
            );
            super::super::cleanup_hazard_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::point_defense_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::projectile_stream_persist::append_to_lifecycle_tail(
                &mut bytes, game_logic,
            );
            super::super::transport_exit_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::bridge_behavior_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::object_xfer_persist::append_to_lifecycle_tail(&mut bytes, game_logic)?;
            super::super::inferno_fire_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::firewall_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::neutron_slow_death_persist::append_to_lifecycle_tail(
                &mut bytes, game_logic,
            );
            super::super::turret_aim_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::stealth_grant_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::weapon_leech_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::score_keeper_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::garrison_firepoint_persist::append_to_lifecycle_tail(
                &mut bytes, game_logic,
            );
            super::super::stealth_detector_persist::append_to_lifecycle_tail(
                &mut bytes, game_logic,
            );

            super::super::object_module_xfer_persist::append_to_lifecycle_tail(
                &mut bytes, game_logic,
            )?;
            super::super::ai_player_queue_persist::append_to_lifecycle_tail(&mut bytes, game_logic);

            // A10 registry and immutable Body rules are framed before the APRO
            // / particle / CPAD footer chain; actor payload schemas stay unchanged.
            super::super::a10_flight_persist::append_to_lifecycle_tail(&mut bytes, game_logic)?;
            super::super::body_rules_persist::append(&mut bytes, game_logic);
            super::super::garrison_team_identity_persist::append_to_lifecycle_tail(
                &mut bytes, game_logic,
            )?;
            // Academy begins the terminal footer chain; preserve the
            // exact ordering consumed by CPAT and CPAD.
            super::super::player_academy_persist::append_to_lifecycle_tail(&mut bytes, game_logic);
            super::super::combat_particle_attachment_persist::append(&mut bytes, game_logic)?;
            super::super::construction_completion_persist::append_to_lifecycle_tail(
                &mut bytes, game_logic,
            );
            super::super::script_lists_persist::append(&mut bytes, game_logic)?;
            let (records, prefix_len) =
                super::super::lifecycle_records::LifecycleRecordSnapshots::from_legacy_bytes_at_frame(
                    &bytes,
                    game_logic.get_current_frame() as u32,
                )?;
            bytes.drain(..prefix_len);
            let mut footers = crate::save_load::snapshot::LifecycleFooterSnapshots::default();
            crate::save_load::snapshot::LifecycleFooterSnapshots::migrate_typed_from_legacy_tail(
                &mut bytes,
                &mut footers,
            )?;
            (records, bytes, footers)
        };

        // Create the world snapshot with actual game state
        let mut snapshot = WorldSnapshot {
            version: WORLD_SNAPSHOT_BINCODE_VERSION,
            timestamp: std::time::SystemTime::now(),
            frame_number: game_logic.get_current_frame(),
            // Last observed base-seed broadcast for the driving instance
            // (broadcast channel for recorder/skirmish/save reseeds).
            random_seed: game_logic.logic_base_seed as u64,

            objects,
            players,
            teams: self.snapshot_all_teams(game_logic)?,
            terrain: self.snapshot_terrain(game_logic)?,
            weather: self.snapshot_weather(game_logic)?,
            resource_manager: self.snapshot_resource_manager(game_logic)?,
            combat_tracker: self.snapshot_combat_tracker(game_logic)?,
            experience_tracker: self.snapshot_experience_tracker(game_logic)?,
            pathfinding_cache: self.snapshot_pathfinding_cache(game_logic)?,
            ai_players: self.snapshot_ai_players(game_logic)?,
            global_ai_state: self.snapshot_global_ai_state(game_logic)?,
            special_power_strikes: self.snapshot_special_power_strikes(game_logic)?,
            combat_particles: self.snapshot_combat_particles(game_logic)?,
            host_upgrades: self.snapshot_host_upgrades(game_logic)?,
            // Direct GameLogic-owned allocator; zero is never a valid next
            // sequence and the getter preserves that invariant for v4 saves.
            next_weapon_discharge_sequence: game_logic
                .weapon_discharge_next_sequence_for_snapshot(),
            // SaveFileManager's logic-only entry point intentionally writes
            // this default. CnCGameEngine captures the renderer-owned DTO and
            // attaches it through the explicit companion-aware save API.
            client_drawables: ClientDrawableWorldSnapshot::default(),
            w3d_ghost_archive: Some(capture_w3d_ghost_archive(game_logic.fog_ghost_scene())?),
            // Production save attaches this after GameClient::xfer, preserving
            // C++ named-block phase order. Pure logic snapshots have none.
            particle_system_archive: None,
            player_template_bindings: self.snapshot_player_template_bindings(game_logic)?,
            shroud: self.snapshot_shroud_state(game_logic)?,
            lifecycle: super::super::lifecycle_tail::capture_lifecycle_tail(game_logic)?,
            camera_continuation: Some(super::super::camera_continuation::capture(game_logic)?),
            lifecycle_tail,
            player_ranks: self.snapshot_player_ranks(game_logic)?,
            object_instance_guards: self.snapshot_object_instance_guards(game_logic),
            overcharge_active: self.snapshot_overcharge_active(game_logic),
            cia_intelligence: game_logic.cia_intelligence().clone(),
            vision_spied: self.snapshot_vision_spied(game_logic),
            builder_tasks: self.snapshot_builder_tasks(game_logic),
            sell_list: self.snapshot_sell_list(game_logic),
            object_persist: self.snapshot_object_persist(game_logic),
            garrison_original_team_instances: self
                .snapshot_garrison_original_team_instances(game_logic),
            client_drawable_visuals: self.snapshot_client_drawable_visuals(game_logic),
            player_energy: self.snapshot_player_energy(game_logic),
            object_triggers: self.snapshot_object_triggers(game_logic),
            is_scoring_enabled: game_logic.is_scoring_enabled(),
            limit_superweapons: game_logic.skirmish_rules().limit_superweapons,
            cave_system: game_logic.cave_system_residual().clone(),
            tunnel_network: game_logic.tunnel_network_residual().clone(),
            airfield_parking: self.snapshot_airfield_parking(game_logic),
            persist_v18: {
                #[cfg(feature = "game_client")]
                {
                    if let Some(client) = client {
                        super::super::persist_v18::capture_persist_v18_with_client(
                            game_logic, client,
                        )
                    } else {
                        super::super::persist_v18::capture_persist_v18(game_logic)
                    }
                }
                #[cfg(not(feature = "game_client"))]
                {
                    super::super::persist_v18::capture_persist_v18(game_logic)
                }
            },
            object_experience_trackers: self.snapshot_object_experience_trackers(game_logic),
            object_command_sets: self.snapshot_object_command_sets(game_logic),
            object_disguises: self.snapshot_object_disguises(game_logic),
            // Driving instance's C++ ADC RNG continuation. Restoring it after
            // reconstruction preserves the source world's future draws.
            logic_rng_seed_words: game_logic.logic_random.seed_words(),
            // C++ GameStateMap::xfer moves the exact counter early in load.
            next_object_id: game_logic.next_object_id_for_snapshot().0,
            pending_combat: game_logic.combat_system.pending_combat_snapshot(),
            audio_policy: AudioPolicySnapshot {
                version: 1,
                policy: game_logic.queued_audio_events.policy().clone(),
            },
            dynamic_debris_generations: game_logic.current_dynamic_debris_generations(),
            lifecycle_records,
            lifecycle_footers,
        };
        snapshot
            .pending_combat
            .validate_launch_transforms()
            .map_err(SaveLoadError::Corrupted)?;

        let chunks = super::super::player_team_chunks::stamp_from_live(game_logic)?;
        super::super::player_team_chunks::validate_roster(&snapshot, &chunks)?;
        super::super::player_team_chunks::bind_chunks_to_world(&mut snapshot, &chunks)?;

        if let Some(initial) = &game_logic.initial_skirmish_admission {
            super::super::initial_skirmish::append_to_world(&mut snapshot, initial)?;
            // SINI requires at least29, never downgrade a newer capability.
            snapshot.version = snapshot.version.max(29);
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
    ) -> SaveLoadResult<gamelogic::system::shroud_manager::ShroudSnapshot> {
        game_logic
            .world_services
            .shroud()
            .lock()
            .map(|manager| manager.snapshot_state())
            .map_err(|_| {
                SaveLoadError::Corrupted("ShroudManager lock poisoned while saving".to_string())
            })
    }

    /// Restore game state from world snapshot
    pub fn restore_from_snapshot(
        &self,
        snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        validate_direct_world_snapshot_version(snapshot.version)?;
        // CPRJ-prefixed positional lifecycle bytes are the documented detached
        // in-memory migration shape. Apply the same one-shot decode migration
        // on a cloned candidate so malformed input cannot mutate the caller's
        // detached value before validation succeeds.
        let mut migrated_snapshot;
        let snapshot = if snapshot.lifecycle_tail.starts_with(b"CPRJ") {
            migrated_snapshot = clone_world_snapshot_for_detached_migration(snapshot)?;
            super::super::world_codec::validate_decoded_world_snapshot(&mut migrated_snapshot)?;
            &migrated_snapshot
        } else {
            snapshot
        };
        validate_world_path_links(snapshot)?;
        snapshot
            .pending_combat
            .validate_launch_transforms()
            .map_err(SaveLoadError::Corrupted)?;
        // Older snapshots contain only the frame-derived timer and no host
        // partial step. Validate before retiring the receiving world's objects.
        let timers = &snapshot.global_ai_state.global_timers;
        let session_time = timers
            .get("session_clock_seconds")
            .or_else(|| timers.get("sim_time_seconds"))
            .copied()
            .unwrap_or(snapshot.frame_number as f32 / generals_sim::time::LOGIC_FRAMES_PER_SECOND);
        let accumulated_time = timers
            .get("session_accumulated_seconds")
            .copied()
            .unwrap_or(0.0);
        if !session_time.is_finite()
            || session_time < 0.0
            || !accumulated_time.is_finite()
            || accumulated_time < 0.0
        {
            return Err(SaveLoadError::Corrupted("invalid session clock".into()));
        }
        snapshot.audio_policy.validate()?;
        validate_cave_tracker(snapshot)?;
        validate_flight_decks(snapshot, game_logic)?;
        // Reject malformed terrain before retiring or replacing the receiver.
        Self::validate_terrain_snapshot(&snapshot.terrain)?;
        for object in snapshot.objects.values() {
            super::super::receiving_template::validate_turret_source(
                game_logic,
                &object.template_name,
            )?;
        }
        let records = super::super::lifecycle_records::LifecycleRecords::from_typed(
            &snapshot.lifecycle_records,
        )?;
        super::super::lifecycle_footers::LifecycleFooterSnapshots::validate_migration(
            &snapshot.lifecycle_tail,
            &snapshot.lifecycle_footers,
        )?;
        let bridge_behavior =
            super::super::bridge_behavior_persist::prepare(&records, snapshot, game_logic)?;
        let hotkey_groups =
            super::super::hotkey_squad_persist::read_indexed_control_groups(&records)?;
        let module_continuations = super::super::object_module_xfer_persist::prepare(&records)?;
        super::super::object_module_xfer_persist::validate_completion_provenance_before_restore(
            module_continuations.as_ref(),
            snapshot.version,
            &snapshot.objects,
            &snapshot.special_power_strikes,
            game_logic,
        )?;
        // The same validated capsule supplies Team ownership and the original
        // ScriptEngine continuation, including raw WorldSnapshot callers.
        let (player_team_chunks, encoded_script_tail) =
            super::super::player_team_chunks::decode_world_capsule(snapshot)?;
        let direct_script_tail = snapshot.persist_v18.script_engine_tail.as_ref();
        super::super::persist_v18::check_named_script_continuation(
            direct_script_tail,
            encoded_script_tail.as_ref(),
        )?;
        let script_tail = direct_script_tail.or(encoded_script_tail.as_ref());
        let side_scripts =
            super::super::script_lists_persist::prepare_from_snapshot(snapshot, game_logic)?;
        let legacy_names =
            super::super::named_unit_history_persist::read_projection_from_snapshot(snapshot)?;
        match script_tail {
            Some(tail) if !tail.first_update && !legacy_names.is_empty() => {
                let names: std::collections::HashSet<_> = tail
                    .named_objects
                    .iter()
                    .map(|(name, _)| name.as_str())
                    .collect();
                if legacy_names
                    .iter()
                    .any(|name| !names.contains(name.as_str()))
                {
                    return Err(SaveLoadError::Corrupted("unsupported old Rust named history: name-only projection has no exact ordered cache row".into()));
                }
            }
            Some(_) => {} // Original first update rebuilds the actual registered roster.
            None if !legacy_names.is_empty()
                || snapshot
                    .object_instance_guards
                    .iter()
                    .any(|object| !object.instance_name.is_empty()) =>
            {
                return Err(SaveLoadError::Corrupted("unsupported old Rust named history: missing original ordered ScriptEngine cache".into()));
            }
            None => {}
        }
        if let Some(tail) = script_tail {
            if tail.named_objects.len() > u16::MAX as usize
                || tail.named_objects.iter().any(|(name, id)| {
                    name.contains('\0')
                        || (*id != 0
                            && !snapshot
                                .objects
                                .get(&ObjectId(*id))
                                .is_some_and(|object| object.id.0 == *id))
                })
            {
                return Err(SaveLoadError::Corrupted(
                    "invalid receiving named script cache history".into(),
                ));
            }
        }
        for entry in &snapshot.object_disguises {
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
        for entry in &snapshot.object_persist {
            if let Some(id) = entry.original_garrison_player_id {
                if entry.original_team.is_none()
                    || !snapshot.players.iter().any(|player| player.id == id)
                {
                    return Err(SaveLoadError::Corrupted(format!(
                        "original garrison references invalid player {id}"
                    )));
                }
            }
        }
        for object in snapshot.objects.values() {
            for module in object.modules.values() {
                if let ModuleSnapshot::OpenContainEntered(player_id) = module {
                    if !snapshot
                        .players
                        .iter()
                        .any(|player| player.id == *player_id)
                    {
                        return Err(SaveLoadError::Corrupted(format!(
                            "OpenContain entrant references absent player {player_id}"
                        )));
                    }
                }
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
        self.validate_object_restore_admission(&snapshot.objects, game_logic)?;
        if game_logic.object_lifecycle_callback_depth != 0
            || game_logic.host_objects().registered_values().any(|object| {
                object.kill_score_phase == crate::game_logic::kill_credit::KillScorePhase::Running
            })
        {
            return Err(SaveLoadError::Corrupted(
                "restore cannot replace an active Object lifecycle callback phase".into(),
            ));
        }
        game_logic
            .validate_saved_partition_geometry(
                &snapshot.shroud,
                snapshot.persist_v18.terrain_active_boundary,
            )
            .map_err(SaveLoadError::Corrupted)?;
        self.validate_receiving_object_templates(&snapshot.objects, game_logic)?;
        let initial_skirmish = super::super::initial_skirmish::read_for_restore_with_settings(
            snapshot,
            game_logic.player_template_definitions.as_ref(),
            game_logic.multiplayer_definitions.as_deref(),
        )?;
        if let Some(initial) = &initial_skirmish {
            initial
                .validate_definitions_with_settings(
                    game_logic.player_template_definitions.as_ref(),
                    game_logic.multiplayer_definitions.as_deref(),
                )
                .map_err(crate::save_load::SaveLoadError::Corrupted)?;
        }
        let camera_continuation =
            super::super::camera_continuation::decode(snapshot.camera_continuation.as_ref())?;
        if let Some(camera) = camera_continuation.as_ref() {
            game_logic
                .validate_camera_continuation_admission(&camera.logic)
                .map_err(SaveLoadError::Corrupted)?;
        }
        if !game_logic.combat_particles().can_clear() {
            return Err(SaveLoadError::Corrupted(
                "snapshot replacement requires the actual live receiving particle manager".into(),
            ));
        }
        let particle_attachments =
            super::super::combat_particle_attachment_persist::decode_and_validate(snapshot)?;
        let projectile_continuation =
            super::super::combat_projectile_persist::decode(&records, snapshot.version >= 28)?;
        projectile_continuation.validate_world_objects(&snapshot.objects)?;
        let partition_continuation =
            super::super::partition_continuation_persist::decode(&records)?;
        super::super::partition_continuation_persist::validate(
            partition_continuation.state.as_ref(),
            &snapshot.objects,
            &snapshot.shroud,
        )?;
        let geometry_shapes = super::super::geometry_shape_persist::decode(&records)?;
        super::super::geometry_shape_persist::validate(
            geometry_shapes.records.as_deref(),
            &snapshot.objects,
        )?;
        let body_definitions = super::super::body_kind_persist::decode(&records)?;
        let body_kinds = super::super::body_kind_persist::validate(
            body_definitions.records.as_deref(),
            &snapshot.objects,
            game_logic,
        )?;
        let native_lifecycle = super::super::native_lifecycle_persist::decode(&records)?;
        let native_lifecycle_runtimes = super::super::native_lifecycle_persist::validate(
            native_lifecycle.records.as_deref(),
            &snapshot.objects,
            game_logic,
            &snapshot.lifecycle,
            native_lifecycle.predates_emp,
        )?;
        let original_disabled = super::super::original_disabled_persist::decode(&records)?;
        super::super::original_disabled_persist::validate(
            original_disabled.records.as_deref(),
            &original_disabled.held_deadlines,
            &snapshot.objects,
        )?;
        super::super::original_disabled_persist::validate_inactive_underpowered_deadlines(
            &original_disabled.inactive_underpowered,
            &snapshot.objects,
        )?;
        super::super::original_disabled_persist::validate_script_disables(
            &original_disabled.script_disables,
            &snapshot.objects,
        )?;
        let repair_dock = super::super::repair_dock_persist::decode(&records)?;
        super::super::repair_dock_persist::validate(
            repair_dock.records.as_deref(),
            &snapshot.objects,
            game_logic,
        )?;
        let object_order = super::super::object_order_persist::decode(&records)?;
        super::super::object_order_persist::validate(
            object_order.saved_order.as_deref(),
            &snapshot.objects,
        )?;
        let object_layers = super::super::object_layer_persist::decode(&records)?;
        let current_layers = super::super::object_layer_persist::validate(
            object_layers.records.as_deref(),
            &snapshot.objects,
        )?;
        let native_die = super::super::native_die_persist::decode(&records)?;
        // Footer readers peel only the blob tail; the full capsule serves as
        // their input identically to the old post-record remainder.
        let lifecycle_tail = snapshot.lifecycle_tail.as_slice();
        let stealth_grants =
            super::super::stealth_grant_persist::prepare(&records, &snapshot.objects)?;
        let power_plant_rods =
            super::super::power_plant_rods_persist::prepare(&records, &snapshot.objects)?;
        let weapon_sets = super::super::weapon_set_persist::prepare(&records)?;
        let object_continuations = super::super::object_xfer_persist::prepare(&records)?;
        let death_states = super::super::object_module_xfer_persist::saved_death_states(
            module_continuations.as_ref(),
        )?;
        let native_die_runtimes = super::super::native_die_persist::validate(
            &native_die,
            snapshot,
            game_logic,
            &body_kinds,
            object_continuations.as_ref(),
            &death_states,
        )?;
        super::super::object_xfer_persist::validate_owned_object_continuations_before_restore(
            object_continuations.as_ref(),
            snapshot,
        )?;
        super::super::object_xfer_persist::validate_base_ai_projection_before_restore(
            object_continuations.as_ref(),
            snapshot,
        )?;
        let subdual = super::super::subdual_persist::prepare(&records, snapshot)?;
        let carpet_delivery = super::super::carpet_bomb_persist::prepare(
            &records,
            &snapshot.special_power_strikes.strikes,
        )?;

        let body_rules_candidate =
            super::super::body_rules_persist::prepare_from_snapshot(snapshot)?;
        let decoded_lifecycle = &snapshot.lifecycle;
        let object_status_bits = super::super::lifecycle_tail::preflight_object_status_bits(
            decoded_lifecycle,
            &snapshot.objects,
        )?;
        let mut physics_owner_count = 0;
        for envelope in &decoded_lifecycle.envelopes {
            let owner = ObjectId(envelope.entity_id);
            let has_physics = envelope
                .module_states
                .iter()
                .any(|module| module.tag == "PhysicsBehavior");
            if !snapshot.objects.contains_key(&owner) && has_physics {
                return Err(SaveLoadError::Corrupted(format!(
                    "physics lifecycle references absent object {}",
                    owner.0
                )));
            }
            if has_physics {
                physics_owner_count += 1;
            }
            crate::game_logic::object::validate_physics_owner(owner, &envelope.module_states)
                .map_err(|error| {
                    SaveLoadError::Corrupted(format!(
                        "physics lifecycle object {}: {error}",
                        owner.0
                    ))
                })?;
        }
        if physics_owner_count != snapshot.objects.len() {
            return Err(SaveLoadError::Corrupted(
                "snapshot is missing an Object physics lifecycle continuation".into(),
            ));
        }
        super::super::lifecycle_tail::preflight_spawn_behavior_rosters(
            decoded_lifecycle,
            &snapshot.objects,
            game_logic,
        )?;
        let a10_delivery_candidate = super::super::a10_flight_persist::decode_and_validate(
            snapshot,
            decoded_lifecycle,
            game_logic,
        )?;
        // The candidate already owns the incoming authored graph. TerrainSnapshot
        // does not replace Waypoints. Validate incoming IDs before retiring actors.
        let complete_object_records: std::collections::HashSet<_> =
            snapshot.objects.keys().copied().collect();
        let ai_team_candidate = {
            let terrain_owner = game_logic.world_services.terrain();
            let terrain = terrain_owner.read().map_err(|_| {
                SaveLoadError::Corrupted("TMAI receiving Terrain unavailable".into())
            })?;
            super::super::ai_team_persist::prepare(&records, &complete_object_records, &terrain)?
        };
        // Reject malformed companion bytes before this API mutates its receiver.
        // Production map loading then restores this candidate world atomically.
        let ghosts = snapshot
            .w3d_ghost_archive
            .as_ref()
            .map(decode_w3d_ghost_archive)
            .transpose()?
            .unwrap_or_default();
        let garrison_rows_from_footer =
            super::super::garrison_team_identity_persist::rows_from_snapshot(snapshot)?;
        if snapshot.version >= super::super::types::WORLD_SNAPSHOT_GARRISON_TEAM_VERSION
            && garrison_rows_from_footer.is_none()
        {
            return Err(SaveLoadError::Corrupted(
                "current snapshot is missing its framed original Garrison Team identity continuation"
                    .into(),
            ));
        }
        let garrison_rows_from_footer = garrison_rows_from_footer.unwrap_or_default();
        let garrison_original_team_instances =
            if snapshot.garrison_original_team_instances.is_empty() {
                garrison_rows_from_footer
            } else {
                if !garrison_rows_from_footer.is_empty()
                    && snapshot.garrison_original_team_instances != garrison_rows_from_footer
                {
                    return Err(SaveLoadError::Corrupted(
                        "conflicting original Garrison Team identity continuations".into(),
                    ));
                }
                snapshot.garrison_original_team_instances.clone()
            };
        if !garrison_original_team_instances.is_empty() {
            let teams = player_team_chunks.teams.as_ref().ok_or_else(|| {
                SaveLoadError::Corrupted(
                    "original Garrison Team identity lacks receiving TeamFactory rows".into(),
                )
            })?;
            super::super::garrison_team_identity_persist::validate_snapshot_rows(
                &garrison_original_team_instances,
                snapshot,
                teams,
            )?;
        }
        let player_chunk_has_squads = player_team_chunks.players.as_ref().is_some_and(|players| {
            players
                .players
                .iter()
                .all(|player| player.source_version >= 9)
        });
        super::super::player_team_chunks::validate_roster(snapshot, &player_team_chunks)?;
        let planned_player_admission = super::super::player_team_chunks::plan_saved_player_admission(
            snapshot,
            &player_team_chunks,
            game_logic,
        )?;
        super::super::player_team_chunks::validate_definitions_with_planned_admission(
            game_logic,
            &player_team_chunks,
            &planned_player_admission,
        )?;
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
        // This direct API mutates the receiver below and may subsequently fail.
        // Its transient result must not describe the previous world after a
        // partial restore. Production loading isolates this work in a candidate.
        if let Some(value) = native_lifecycle.hulk_max_lifetime_override {
            game_logic.native_hulk_max_lifetime_override = value;
        }
        game_logic.initial_skirmish_admission = initial_skirmish;
        game_logic.clear_victory_observation();
        // These are transient UI births, not snapshot state. Clear for every
        // replacement, including legacy saves lacking a camera continuation.
        // Production prepares this direct mutating restore on a detached candidate.
        game_logic.session_view.world_animations.clear();
        game_logic.health_events.clear();
        game_logic.ownership_events.clear();
        game_logic.economy_events.clear();
        game_logic.attack_events.clear();
        game_logic.production_events.clear();
        // Replacement starts a new runtime output identity. Detached production
        // candidates own this state, so rejection cannot consume live receipts.
        game_logic.movement_events.reset();
        game_logic.construction_events.reset();
        game_logic.eva_announcements.reset();
        log::info!(
            "Restoring world from snapshot: {} objects, {} players",
            snapshot.objects.len(),
            snapshot.players.len()
        );

        // Restore frame number
        game_logic.set_current_frame(snapshot.frame_number);
        game_logic.restore_session_clock(session_time, accumulated_time);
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

        if let Some(policy) = body_rules_candidate {
            game_logic.install_validated_body_damage_policy(policy);
        }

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
        super::super::player_team_chunks::admit_planned_saved_players(
            game_logic,
            &planned_player_admission,
        )?;
        self.restore_all_players(&snapshot.players, game_logic)?;
        super::super::player_team_chunks::apply_before_objects(game_logic, &player_team_chunks)?;
        if !player_chunk_has_squads {
            if let Some(groups) = hotkey_groups.as_ref() {
                super::super::hotkey_squad_persist::apply_control_groups_to_logic(
                    game_logic, groups,
                )?;
            }
        }
        self.restore_player_ranks(snapshot, game_logic)?;
        self.restore_player_energy(snapshot, game_logic)?;
        self.restore_player_template_bindings(snapshot, game_logic)?;
        self.restore_all_teams(&snapshot.teams, game_logic)?;
        self.restore_all_objects_with_geometry(
            &snapshot.objects,
            snapshot.next_object_id,
            &body_kinds,
            &native_lifecycle_runtimes,
            object_order.saved_order.as_deref(),
            &super::super::geometry_shape_persist::shapes(geometry_shapes.records.as_deref()),
            &super::super::original_disabled_persist::script_status_flags(
                original_disabled.records.as_deref(),
            ),
            &current_layers,
            &object_status_bits,
            pathfinder_ready,
            game_logic,
        )?;
        // C++ Object admission notifications stamp the restored frame as the
        // last objects-changed-trigger-areas time; the lazy guard-area scan
        // window must not expire against a pre-save stamp (hq-df6h5).
        game_logic
            .frame_objects_changed_trigger_areas
            .set(game_logic.frame);
        super::super::garrison_team_identity_persist::apply_rows(
            &garrison_original_team_instances,
            game_logic,
        )?;
        super::super::native_lifecycle_persist::apply_transport_payload_latches(
            native_lifecycle.records.as_deref(),
            game_logic,
        );
        super::super::original_disabled_persist::apply(
            original_disabled.records.as_deref(),
            game_logic,
        );
        super::super::repair_dock_persist::apply(repair_dock.records.as_deref(), game_logic);
        super::super::native_die_persist::apply(native_die_runtimes, game_logic);
        self.restore_object_instance_guards(snapshot, game_logic)?;
        self.restore_overcharge_active(snapshot, game_logic)?;
        self.restore_object_experience_trackers(snapshot, game_logic)?;
        self.restore_object_command_sets(snapshot, game_logic)?;
        self.restore_object_disguises(snapshot, game_logic)?;

        self.restore_cia_vision_builder_sell(snapshot, game_logic)?;
        self.restore_object_persist(snapshot, game_logic)?;
        self.restore_client_drawable_visuals(snapshot, game_logic);

        self.restore_terrain(&snapshot.terrain, game_logic)?;
        // PathfindingCacheSnapshot is retained on the wire, but complete
        // ObjectSnapshot movement records are authoritative and must not be
        // reconstructed from a shared position-keyed cache.
        self.restore_weather(&snapshot.weather, game_logic)?;
        self.restore_resource_manager(&snapshot.resource_manager, game_logic)?;
        self.restore_combat_tracker(&snapshot.combat_tracker, game_logic)?;
        // AI::xfer transfers its version alone. The admitted PlayerList
        // already owns build permissions, and each saved AI owns difficulty.
        self.restore_ai_players(&snapshot.ai_players, game_logic)?;
        self.restore_special_power_strikes(&snapshot.special_power_strikes, game_logic)?;
        self.restore_combat_particles(
            &snapshot.combat_particles,
            &particle_attachments,
            game_logic,
        )?;
        self.restore_host_upgrades(&snapshot.host_upgrades, game_logic)?;
        super::super::player_upgrade_persist::apply_completed_upgrades(snapshot, game_logic);
        // The v4 counter is the next unused logical accepted-discharge ID.
        // The runtime setter clamps legacy/malformed zero to one and clears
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
            &game_logic.world_services,
        ));
        restore_objectless_from_client_drawables(&visual_world, &snapshot.client_drawables);
        // The logical builder has no native presentation owner. Its caller
        // restores CHUNK_ParticleSystem into the detached native candidate after
        // reconstructing that candidate's saved Drawables, before terrain admit.
        // Direct WorldSnapshot restore has no archive companion. Full saves
        // explicitly prepare/admit their paired TerrainVisual in the caller.

        // Map loading initializes a fresh shroud grid and may reveal
        // staging-map objects. Replace that world's manager only when this save
        // actually carries the v6 shroud tail, after all object/team restore
        // callbacks have finished mutating candidate state.
        if snapshot.shroud.grid.is_some()
            || !snapshot.shroud.pending_undo_shroud_reveals.is_empty()
            || !snapshot.shroud.pending_full_reveal_players.is_empty()
            || !snapshot.shroud.pending_permanent_reveal_players.is_empty()
        {
            game_logic
                .prepare_saved_partition_boundary(snapshot.persist_v18.terrain_active_boundary)
                .map_err(SaveLoadError::Corrupted)?;
            game_logic
                .restore_receiving_partition_grid(&snapshot.shroud, snapshot.frame_number as u32)
                .map_err(SaveLoadError::Corrupted)?;
            let local_id = game_logic.local_player_id();
            if let Some(local_id) = local_id {
                let services = game_logic.world_services.clone();
                if let Ok(mut shroud) = services.shroud().lock() {
                    shroud.refresh_radar_shroud_for_player_into(
                        local_id,
                        snapshot.frame_number as u32,
                        game_logic.radar_mut(),
                    );
                }
            }
        }
        super::super::lifecycle_tail::apply_lifecycle_tail_to_host_with_object_snapshots(
            decoded_lifecycle,
            game_logic,
            &snapshot.objects,
        )?;
        let mut restored_a10_registry = a10_delivery_candidate.registry;
        for id in &a10_delivery_candidate.live_transport_bindings {
            let actor = game_logic
                .objects
                .get(id)
                .expect("A10 preflight validated every live transport object record");
            assert!(restored_a10_registry
                .restore_transport_lifetime(*id, &actor.visual_draw_identity_token,));
        }
        game_logic.a10_strike_flight_reg = restored_a10_registry;
        game_logic
            .special_power_strikes_mut()
            .reconcile_a10_delivery_ownership(&a10_delivery_candidate.live_strike_ids);
        super::super::special_power_cooldown_persist::apply(&records, game_logic)?;
        super::super::special_power_cooldown_persist::apply_player_general_names(
            &records, game_logic,
        )?;
        super::super::battle_plan_persist::apply(&records, game_logic)?;
        super::super::subdual_persist::apply(subdual, game_logic)?;
        super::super::booby_trap_persist::apply(&records, game_logic)?;
        super::super::carpet_bomb_persist::apply(carpet_delivery, game_logic)?;
        super::super::production_door_persist::apply(&records, game_logic)?;
        super::super::rebuild_hole_persist::apply(&records, game_logic)?;
        let drawable_conditions = super::super::weapon_set_persist::apply(weapon_sets, game_logic);
        super::super::ai_team_persist::apply_prepared(
            ai_team_candidate,
            game_logic,
            Some(&complete_object_records),
        );
        super::super::ability_hijack_persist::apply(&records, game_logic)?;
        super::super::dock_queue_persist::apply(&records, game_logic)?;
        super::super::module_runtime_persist::apply(&records, game_logic)?;
        super::super::deliver_payload_persist::apply(&records, game_logic)?;
        super::super::object_module_xfer_persist::apply(module_continuations, game_logic)?;
        super::super::auto_deposit_persist::apply(&records, game_logic)?;
        super::super::supply_drop_persist::apply(&records, game_logic)?;
        super::super::jet_ai_persist::apply(&records, game_logic)?;
        super::super::chinook_ai_persist::apply(&records, game_logic)?;
        super::super::hacker_income_persist::apply(&records, game_logic)?;
        super::super::warehouse_crippling_persist::apply(&records, game_logic)?;
        super::super::helix_napalm_persist::apply(&records, game_logic)?;
        super::super::money_crate_persist::apply(&records, game_logic)?;
        super::super::gps_scrambler_persist::apply(&records, game_logic)?;
        super::super::dynamic_shroud_persist::apply(&records, game_logic)?;
        super::super::angry_mob_persist::apply(&records, game_logic)?;
        super::super::power_plant_rods_persist::apply(power_plant_rods, game_logic);
        super::super::cleanup_hazard_persist::apply(&records, game_logic)?;
        super::super::point_defense_persist::apply(&records, game_logic)?;
        super::super::projectile_stream_persist::apply(&records, game_logic)?;
        super::super::transport_exit_persist::apply(&records, game_logic)?;
        let map_bridge_bindings = bridge_behavior
            .map(|saved| saved.apply(game_logic))
            .unwrap_or_default();
        // C++ has ONE TurretAI::xfer per module; here TRAI (15-field subset,
        // resets all objects first) must run BEFORE OXOB (47 fields incl. all
        // 15 turret fields, captured for every object). OXOB is the final
        // turret authority — running TRAI after it zeroed OXOB-restored
        // idle-scan/hold/substate state for objects outside TRAI's capture
        // predicate. TRAI stays ahead only for legacy tails without OXOB.
        super::super::turret_aim_persist::apply(&records, game_logic)?;
        super::super::player_academy_persist::apply_from_snapshot(snapshot, game_logic)?;
        super::super::construction_completion_persist::apply_from_snapshot(snapshot, game_logic)?;
        let transport_projection =
            super::super::object_xfer_persist::apply(object_continuations, game_logic)?;
        super::super::original_disabled_persist::apply_held_deadlines(
            &original_disabled.held_deadlines,
            game_logic,
        );
        super::super::original_disabled_persist::apply_inactive_underpowered_deadlines(
            &original_disabled.inactive_underpowered,
            game_logic,
        );
        super::super::original_disabled_persist::apply_script_disables(
            &original_disabled.script_disables,
            game_logic,
        );
        // OXOB's active Guard deadline must agree with the immutable nested
        // continuation; neither record may silently repair a conflicting save.
        super::super::named_unit_history_persist::apply_from_snapshot(snapshot)?;
        super::super::ai_player_queue_persist::apply_from_snapshot(snapshot, game_logic)?;
        super::super::inferno_fire_persist::apply(&records, game_logic)?;
        super::super::firewall_persist::apply(&records, game_logic)?;
        super::super::neutron_slow_death_persist::apply(&records, game_logic)?;
        super::super::stealth_grant_persist::apply(stealth_grants, game_logic);
        super::super::weapon_leech_persist::apply(&records, game_logic)?;
        super::super::score_keeper_persist::apply(&records, game_logic)?;

        self.sync_all_garrisoned_units_from_occupants(game_logic);
        self.restore_game_logic_persist_tail(snapshot, game_logic);
        super::super::persist_v18::restore_persist_v18_with_scale_encoding(
            &snapshot.persist_v18,
            script_tail,
            game_logic,
            snapshot.version < 30,
        )?;
        // The saved PartitionCell counters already include authored lookers.
        if snapshot.shroud.grid.is_none() {
            game_logic
                .recover_legacy_named_reveal_lookers()
                .map_err(|error| SaveLoadError::Corrupted(error.to_string()))?;
        }
        if let Some(saved) = &side_scripts {
            super::super::script_lists_persist::restore(saved, game_logic)?;
        }
        // Terrain's saved active boundary is restored after the shroud grid.
        // Preserve saved object bits while making future pose changes use it.
        game_logic.sync_receiving_map_extent();
        // Historical native saves may carry a stale global adapter in v18.
        // NLFC already owns the receiving native value and takes precedence.
        if let Some(value) = native_lifecycle.hulk_max_lifetime_override {
            game_logic.native_hulk_max_lifetime_override = value;
        }
        super::super::garrison_firepoint_persist::apply(&records, game_logic)?;
        super::super::stealth_detector_persist::apply(&records, game_logic)?;

        game_logic
            .combat_system
            .restore_pending_combat(&snapshot.pending_combat);
        game_logic
            .queued_audio_events
            .restore_policy(snapshot.audio_policy.policy.clone());
        game_logic
            .combat_system
            .restore_live_projectile_arena(projectile_continuation.arena);
        // Runtime birth tokens belong to this receiving world, not the saved world.
        game_logic.rebind_projectile_actor_births();

        game_logic.restore_owned_bridge_bindings(&map_bridge_bindings);

        for (id, saved) in &snapshot.objects {
            let object = game_logic.host_object_mut(*id).ok_or_else(|| {
                SaveLoadError::Corrupted("missing admitted BaseAI receiver".into())
            })?;
            let owner = match saved.modules.get("ReceivingBaseAI") {
                Some(ModuleSnapshot::BaseAi(owner)) => owner,
                _ => {
                    return Err(SaveLoadError::Corrupted(
                        "missing admitted BaseAI capsule".into(),
                    ));
                }
            };
            owner.apply_after_admission(object)?;
            if let Some(ModuleSnapshot::FollowPath(index)) = saved.modules.get("FollowPath") {
                object
                    .unit_ai_runtime
                    .restore_follow_path_index(*index)
                    .map_err(SaveLoadError::Corrupted)?;
            }
            for module in saved.modules.values() {
                if let ModuleSnapshot::AIUpdate(old) = module {
                    super::super::attack_state_persist::restore(old, object)?;
                    super::super::face_state_persist::restore(old, object)?;
                    super::super::guard_state_persist::restore(old, object)?;
                    super::super::hunt_state_persist::restore(old, object)?;
                }
            }
        }
        transport_projection.validate(game_logic)?;

        let restored_team_energy = super::super::player_team_chunks::apply_members(
            game_logic,
            &player_team_chunks,
            object_order.saved_order.as_deref(),
        )?;
        if !restored_team_energy {
            game_logic.restore_player_power();
        }
        // Resolve saved attack assignments and prototype inheritance after
        // the restored Team roster has attached each object's exact Team.
        game_logic.sync_attack_priority_from_script_engine();
        // Recreating objects may consume random values; install the saved
        // continuation only after every restore operation succeeds. This is
        // instance state, including for callers of the direct builder API.
        // Older payloads omit this field and use the all-zero sentinel.
        // The existing random_seed field is the selected seed, not a
        // process broadcast generation. Restore only this candidate owner.
        game_logic.set_logic_random_seed(snapshot.random_seed as u32);
        if snapshot.logic_rng_seed_words != [0; 6] {
            game_logic
                .logic_random
                .set_seed_words(snapshot.logic_rng_seed_words);
        }

        // Saved destinations and paths are canonical state, not fresh movement
        // cues. Discard only this receiver's transient restore observations.
        game_logic.movement_events.clear();
        // Rebuild the derived provider roster after all load-time radar edges.
        game_logic.rebuild_host_radar_provider_admission();
        // All saved status/HP overlays are installed. Keep the exact restored
        // Body enum and any positive-HP AI-dead flag; zero HP is always dead.
        // Pure model reconstruction must not replay damage or death callbacks.
        for object in game_logic.host_objects_mut().registered_values_mut() {
            object.restore_body_observation(Some(object.body_damage_state));
        }
        // CPP TurretAI::loadPostProcess361–365 derives the initial team
        // from the loaded target rather than saving a stale team surrogate.
        game_logic.resolve_owned_turret_targets_after_load()?;
        if let Some(camera) = camera_continuation {
            game_logic
                .admit_camera_continuation(camera.logic)
                .map_err(SaveLoadError::Corrupted)?;
        }
        // Restore exact stale COI/first-dirty history only after the receiving
        // shroud grid and every actor tail are installed. This does not flush
        // pending dirtiness or replay contact callbacks during load.
        if let Some(partition) = partition_continuation.state {
            game_logic
                .restore_partition_continuation(partition)
                .map_err(SaveLoadError::Corrupted)?;
        } else {
            game_logic.reattach_legacy_partition_after_restore();
        }
        // Ghosts link to the exact receiving PartitionData modules, including
        // the orphan COIs rebuilt on this grid. TunnelTracker runs next.
        game_logic
            .restore_host_fog_ghost_links()
            .map_err(SaveLoadError::Corrupted)?;
        // C++ Pathfinder cells are transient; AI loadPostProcess registers
        // goals again after the receiving actors and their state exist.
        game_logic.pathfinding_system.map_ready = pathfinder_ready;
        let restored_path_goals = game_logic
            .pathfinding_system
            .grid
            .restore_path_goals(game_logic.objects.read(), pathfinder_ready);
        for goal in restored_path_goals {
            let object = game_logic
                .objects
                .get_mut(&goal.object_id)
                .expect("restored AI remains registered");
            object.pathfind_goal_cell = goal.cell;
            if let Some(position_cell) = goal.position_cell {
                object.pathfind_cur_cell = position_cell;
            }
            if let Some(ground) = goal.ground_layer {
                object.pathfind_goal_layer = ground.layer;
                object.pathfind_goal_on_ground = ground.on_ground;
            }
        }
        // TunnelTracker postload removes saved passengers from the fully
        // reconstructed receiving partition, groups, drawable and pathfinder.
        game_logic
            .finish_cave_system_postload()
            .map_err(SaveLoadError::Corrupted)?;
        // Guard state loadPostProcess reconstructs its attack deadline after
        // the saved nemesis and the receiving session's frame are available.
        game_logic.restore_guard_chase_deadlines_after_load();
        // Drawable.cpp:4923–4931 installs the full saved condition state.
        // Restore-time Body, weapon, and behavior projections have finished.
        for (id, conditions) in drawable_conditions {
            if let Some(object) = game_logic.host_object_mut(id) {
                object.model_condition_bits = conditions;
            }
        }
        log::info!("World restoration complete");
        Ok(())
    }
}
