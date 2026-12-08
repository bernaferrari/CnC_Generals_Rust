/// C++ GameLogic.cpp:3607 — `TheCommandList->containsMessageOfType(MSG_CLEAR_GAME_DATA)`.
///
/// The Rust command-list counterpart is the shared common message stream
/// (record_tap routes ClearGameData there; quit_menu_bridge/dispatch consume
/// it). Peek only — consumption stays at Main's `host_consume_clear_game_data`
/// boundary (Main step.rs:18-28 mirrors this helper for the host tick).
fn stream_contains_clear_game_data() -> bool {
    let stream = game_engine::common::message_stream::get_message_stream();
    let stream = stream.read().unwrap_or_else(|e| e.into_inner());
    stream.contains_message_of_type(
        &game_engine::common::message_stream::GameMessageType::ClearGameData,
    )
}

use crate::commands::command::CommandType;

/// Collision snapshot lifted out of the object guard so neither the
/// GameLogic map borrow nor the registry scoped borrow has to span the
/// collision-system calls.
fn collision_position_snapshot(obj: &Object) -> (ObjectID, Coord3D, CollisionGeometryInfo) {
    let pos = obj.get_position();
    (
        obj.get_id(),
        *pos,
        map_collision_geometry(&obj.get_geometry_info(), obj.get_template_geometry_type()),
    )
}

impl GameLogic {
    /// **THE MAIN GAME LOOP** - Execute one simulation frame
    ///
    /// ## C++ Reference: GameLogic::update() (GameLogic.cpp lines 3548-3803)
    ///
    /// This is the heart of the game engine. It orchestrates all game systems
    /// in the proper order to maintain deterministic simulation.
    ///
    /// ## Frame Order (CRITICAL):
    /// 1. Pre-Update Phase - Clear events, reset flags
    /// 2. AI Phase - Update AI players
    /// 3. Command Phase - Process player commands
    /// 4. Object Update Phase - **INCLUDES STEALTH UPDATES**
    ///    - Normal updates (every frame, C++ line 3672-3695)
    ///    - Sleepy updates (deferred, C++ line 3697-3738) **← STEALTH HERE**
    /// 5. Damage/Physics Resolution Phase
    /// ## Update Loop Phase Ordering (matches C++ GameLogic::update)
    ///
    /// This method implements the exact phase ordering from the C++ codebase
    /// (GameLogic.cpp lines 3548-3803) to maintain simulation correctness
    /// and multiplayer determinism.
    ///
    /// ### C++ Reference Phase Order:
    /// ```text
    /// Line 3595: setFrame / sync to GameClient
    /// Line 3600: TheScriptEngine->UPDATE()           [early scripting]
    /// Line 3603: freezeTime check
    /// Line 3622: TheTerrainLogic->UPDATE()           [terrain/bridges]
    /// Line 3627: CRC calculation (MP/replay)
    /// Line 3657: optional C++ play-stats logger (not implemented here)
    /// Line 3663: Recorder UPDATE
    /// Line 3669: processCommandList                  [command processing]
    /// Line 3672: ALLOW_NONSLEEPY_UPDATES loop        [normal modules]
    /// Line 3697: sleepy updates loop                 [sleepy modules]
    /// Line 3743: TheAI->UPDATE()                     [AI]
    /// Line 3748: TheBuildAssistant->UPDATE()         [production]
    /// Line 3753: ThePartitionManager->UPDATE()       [spatial]
    /// Line 3762: processDestroyList()                [death/cleanup]
    /// Line 3765: TheCommandList->reset()
    /// Line 3767: TheWeaponStore->UPDATE()            [weapons]
    /// Line 3768: TheLocomotorStore->UPDATE()         [locomotors]
    /// Line 3769: TheVictoryConditions->UPDATE()      [victory]
    /// Line 3783: disabled status check               [re-enable]
    /// Line 3799: m_frame++                           [increment]
    /// ```
    ///
    /// ## Stealth Integration Point:
    /// StealthUpdate modules are processed via the sleepy/normal update queues
    /// (C++ lines 3672-3738). Each stealth module checks stealth breaking
    /// conditions (attacking, moving, damage), updates detection status, and
    /// manages disguise transitions.
    ///
    /// ## Parameters
    /// - `frame`: The current frame number
    ///
    /// ## Returns
    /// - `Ok(())` if update succeeded
    /// - `Err(GameLogicError)` if a critical error occurred
    ///
    /// C++ `GameLogic::update()` always runs ScriptEngine / TerrainLogic /
    /// processDestroyList / `m_frame++` even with zero objects (shell maps).
    /// Empty dual-world registry + empty `objects` is therefore a full tick,
    /// not an early `Ok(())`.
    pub fn update(
        &mut self,
        frame: u32,
        observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
    ) -> Result<(), GameLogicError> {
        self.update_with_optional_upgrade_services(frame, None, None, None, None, None, None, observe_camera)
    }

    /// Update with a borrowed UI callback for a deferred new-game start.
    /// The callback is consumed synchronously on this driving thread.
    pub fn update_with_load_screen_hooks(
        &mut self,
        frame: u32,
        hooks: &mut dyn crate::helpers::LoadScreenHooks,
        observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
    ) -> Result<(), GameLogicError> {
        self.update_with_optional_upgrade_services(frame, None, None, Some(hooks), None, None, None, observe_camera)
    }

    pub fn update_with_upgrade_services(
        &mut self,
        frame: u32,
        services: &mut dyn UpgradeCompletionServices,
        observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
    ) -> Result<(), GameLogicError> {
        self.update_with_optional_upgrade_services(
            frame,
            Some(services),
            None,
            None,
            None,
            None,
            None,
            observe_camera,
        )
    }

    /// Lend the match-owned services module updates use mid-frame
    /// (production completion, GenerateMinefield placement/removal).
    pub fn update_with_match_services(
        &mut self,
        frame: u32,
        upgrades: Option<&mut dyn UpgradeCompletionServices>,
        minefield: Option<&mut dyn MinefieldPlacementServices>,
        observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
    ) -> Result<(), GameLogicError> {
        self.update_with_optional_upgrade_services(
            frame,
            upgrades,
            minefield,
            None,
            None,
            None,
            None,
            observe_camera,
        )
    }

    /// Paired standalone client execution lends the exact UI driver for the
    /// original early-script phase; neither interpreter nor callbacks retain it.
    pub fn update_with_script_driver(
        &mut self,
        frame: u32,
        scripts: &crate::scripting::engine::ScriptEngine,
        driver: &mut dyn crate::scripting::engine::ScriptExecutionDriver,
        observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
    ) -> Result<(), GameLogicError> {
        self.update_with_script_phase(
            frame,
            scripts,
            &mut |world| {
                scripts
                    .update_with_driver(
                        generals_sim::scripting::context::ScriptContext::at_frame(world.get_frame()),
                        driver,
                    )
                    .map_err(|error| GameLogicError::ScriptError(error.to_string()))
            },
            observe_camera,
        )
    }

    /// Lend this exact world only during C++'s early script phase. This lets
    /// UI actions pause the canonical world before synchronous window callbacks.
    pub fn update_with_script_phase(
        &mut self,
        frame: u32,
        script_engine: &crate::scripting::engine::ScriptEngine,
        scripts: &mut dyn FnMut(&mut Self) -> Result<(), GameLogicError>,
        observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
    ) -> Result<(), GameLogicError> {
        self.update_with_optional_upgrade_services(frame, None, None, None, Some(scripts), Some(script_engine), None, observe_camera)
    }

    /// Runs the normal frame phases with a receiving native callback at each
    /// original due registration. The driver receives the scheduler only for
    /// that callback and returns its sleep after releasing its owner loans.
    pub(crate) fn update_with_native_modules(
        &mut self,
        frame: u32,
        driver: &mut dyn NativeFrameDriver,
        observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
    ) -> Result<(), GameLogicError> {
        self.update_with_optional_upgrade_services(
            frame,
            None,
            None,
            None,
            None,
            None,
            Some(driver),
            observe_camera,
        )
    }

    fn update_with_optional_upgrade_services(
        &mut self,
        frame: u32,
        mut services: Option<&mut dyn UpgradeCompletionServices>,
        mut minefield: Option<&mut dyn MinefieldPlacementServices>,
        mut load_screen_hooks: Option<&mut dyn crate::helpers::LoadScreenHooks>,
        scripts: Option<&mut dyn FnMut(&mut Self) -> Result<(), GameLogicError>>,
        script_engine: Option<&crate::scripting::engine::ScriptEngine>,
        mut native_modules: Option<&mut dyn NativeFrameDriver>,
        observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
    ) -> Result<(), GameLogicError> {
        self.last_update_was_empty_noop = false;

        // Prevent re-entrant calls (C++ line 3552: LatchRestore<Bool> inUpdateLatch)
        if self.is_in_update {
            warn!("GameLogic::update called re-entrantly; ignoring nested call");
            return Err(GameLogicError::InvalidState(
                "Re-entrant update call".to_string(),
            ));
        }

        // C++ `GameLogic::update()` calls setFPMode() at update entry.
        set_fp_mode();

        self.is_in_update = true;

        // C++ GameLogic.cpp:3560-3576 — startNewGame at the top of update,
        // before setFrame / ScriptEngine. MSG_NEW_GAME only arms the request;
        // the expensive start runs here once the intro movie gate is clear.
        if crate::helpers::TheGameLogic::is_start_new_game_requested()
            && !crate::helpers::TheGameLogic::is_intro_movie_playing()
        {
            if let Err(e) = self.start_new_game_now_with_load_screen_hooks(
                false,
                load_screen_hooks
                    .as_mut()
                    .map(|hook| &mut **hook as &mut dyn crate::helpers::LoadScreenHooks),
            ) {
                warn!("Deferred new-game start failed: {}", e);
            }
        }

        self.frame = frame;
        self.game_time = frame as f32 * FIXED_DELTA_TIME;
        // Scoped in-update frame: every frame read inside this update (script
        // engine Phase 1, object helpers Phase 6b, evaluators) resolves THIS
        // frame without re-locking the singleton (self-deadlock otherwise).
        let _in_update_frame =
            enter_update_frame_for(self.owning_world_services().unwrap_or_else(session_flags), frame);

        trace!("GameLogic::update(frame={}) - Begin update cycle", frame);

        // -----------------------------------------------------------------------
        // Phase 0: Frame Setup (C++ lines 3595-3596)
        // -----------------------------------------------------------------------
        // C++: UnsignedInt now = TheGameLogic->getFrame();
        // C++: TheGameClient->setFrame(now);
        if let Some(client) = TheGameClient::get() {
            client.set_frame(frame);
        }

        // -----------------------------------------------------------------------
        // Phase 1: Early Scripting (C++ line 3600)
        // -----------------------------------------------------------------------
        // C++: TheScriptEngine->UPDATE();
        //
        // The script engine runs BEFORE object updates so that scripts can react
        // to state changes from the previous frame and issue commands that will
        // be processed in the command phase below.
        let receiving_scripts = scripts.is_some();
        let script_result = if let Some(scripts) = scripts {
            scripts(self)
        } else {
            self.evaluate_scripts()
        };
        if let Err(e) = script_result {
            if receiving_scripts {
                self.is_in_update = false;
                return Err(e);
            }
            warn!("Early scripting phase failed: {}", e);
        }

        // -----------------------------------------------------------------------
        // Phase 2: Time Freeze Check (C++ lines 3603-3617)
        // -----------------------------------------------------------------------
        // C++: Bool freezeTime = TheTacticalView->isTimeFrozen() && !TheTacticalView->isCameraMovementFinished()
        // C++: if (freezeTime) { ... return; }
        if self.is_time_frozen(observe_camera(), script_engine) {
            // C++ GameLogic.cpp:3606-3613 — a pending MSG_CLEAR_GAME_DATA
            // force-unfreezes and FALLS THROUGH to the full update so the
            // clear-game dispatch can run on this frame.
            // containsMessageOfType only peeks: the message stays queued for
            // Main's host_consume_clear_game_data dispatch.
            if stream_contains_clear_game_data() {
                // C++ ScriptEngine::forceUnfreezeTime (ScriptEngine.cpp:8455-8464)
                // is a debug-DLL no-op; the repo deliberately clears the
                // script freeze instead (Main step.rs:255-259 clears the same
                // term on the host tick). The camera-view freeze ends on its
                // own when the movement finishes — C++ does not clear the
                // view freeze here either.
                if let Some(engine) = script_engine {
                    engine.do_unfreeze_time();
                } else if let Ok(mut engine_guard) = self.script_engine_slot().write() {
                    if let Some(engine) = engine_guard.as_mut() {
                        engine.do_unfreeze_time();
                    }
                }
            } else {
                trace!("GameLogic::update - Time frozen, skipping frame");
                self.is_in_update = false;
                return Ok(());
            }
        }

        // C++: if (m_gamePaused) { return; } — paused game skips simulation
        if self.game_paused {
            self.is_in_update = false;
            return Ok(());
        }

        // -----------------------------------------------------------------------
        // Phase 3: Pre-Update / Terrain (C++ lines 3619-3623)
        // -----------------------------------------------------------------------
        // C++: TheTerrainLogic->UPDATE();
        //
        // Terrain updates happen BEFORE object updates so bridge state changes
        // noted by scripts are reflected before the object update phase.
        if let Err(e) = self.update_terrain() {
            warn!("Terrain update phase failed: {}", e);
        }

        // Phase 3b: CRC Calculation (C++ lines 3625-3665)
        // -----------------------------------------------------------------------
        // C++: m_CRC = getCRC(CRC_RECALC); TheMessageStream->appendMessage(MSG_LOGIC_CRC);
        // The optional C++ play-stats logger is not implemented here; recorder follows CRC.
        let current_crc_interval =
            game_engine::common::crc_debug::replay_crc_interval() as UnsignedInt;
        // Single-series gate: when a host shell bridge (GameClient / Main
        // `record_tap`) owns the recorder command source, it also owns the
        // per-frame MSG_LOGIC_CRC post and the `updateRecord` flush cadence
        // (Main `step.rs` posts from the live host tick). Posting here too
        // would emit a second, divergent CRC stream into the same recorder;
        // C++ has exactly one poster (GameLogic.cpp:3625-3654). This
        // crate-local path stays the sole poster for headless/crate-only
        // runs, where no external bridge is installed.
        let external_crc_post = game_engine::common::recorder::with_recorder(|recorder| {
            recorder.logic_crc_posted_externally()
        })
        .unwrap_or(false);
        let mut posted_logic_crc = None;
        if !external_crc_post
            && current_crc_interval > 0
            && self.frame > 0
            && self.frame % current_crc_interval == 0
        {
            self.crc_cache = self.compute_crc();
            let playback =
                game_engine::common::recorder::with_recorder(|recorder| recorder.is_playback())
                    .unwrap_or(false);
            if let Ok(mut stream) =
                game_engine::common::message_stream::get_message_stream().write()
            {
                let crc_msg = stream.append_message(
                    game_engine::common::message_stream::game_message::GameMessageType::LogicCRC(
                        self.crc_cache,
                    ),
                );
                crc_msg.append_boolean_argument(playback);
            }
            posted_logic_crc = Some(self.crc_cache);
        }
        if !external_crc_post {
            game_engine::common::recorder::with_recorder_mut(|recorder| {
                recorder.set_current_frame(self.frame);
                recorder.update();
                if let Some(crc) = posted_logic_crc {
                    // C++ GameLogicDispatch.cpp:1940-1946 — live CRC compares after recorded enqueue.
                    recorder.notify_logic_crc(crc, 0);
                }
            });
        }

        // Clear frame events and reset temporary flags
        if let Err(e) = self.clear_frame_events() {
            warn!("Pre-update clear failed: {}", e);
        }
        if let Err(e) = self.reset_temporary_flags() {
            warn!("Reset temporary flags failed: {}", e);
        }

        // Update the command system's frame counter
        if let Err(e) = crate::commands::update_command_system(frame, &mut self.formation_manager) {
            warn!("Command system update failed: {}", e);
        }

        // -----------------------------------------------------------------------
        // Phase 4: Command Processing (C++ lines 3668-3669)
        // -----------------------------------------------------------------------
        // C++: processCommandList( TheCommandList );
        //
        // Process all queued player commands. This must happen BEFORE object
        // updates so that movement/attack orders are in effect when objects
        // run their AI/physics updates.
        if let Err(e) = self.process_command_queue() {
            warn!("Command processing phase failed: {}", e);
        }
        self.process_beacon_updates();
        self.process_radar_updates();

        // -----------------------------------------------------------------------
        // Phase 5: Object Update - Normal Modules (C++ lines 3672-3694)
        // -----------------------------------------------------------------------
        // C++: for (std::list<UpdateModulePtr>::const_iterator it = m_normalUpdates...)
        //
        // Process all non-sleepy (every-frame) update modules.
        // These include physics updates that must run at full frame rate.
        if services.is_some() || minefield.is_some() {
            self.process_normal_updates_with_upgrade_services(
                services.as_mut().map(|s| &mut **s as &mut dyn UpgradeCompletionServices),
                minefield.as_mut().map(|s| &mut **s as &mut dyn MinefieldPlacementServices),
            );
        } else {
            self.process_normal_updates();
        }

        // -----------------------------------------------------------------------
        // Phase 6: Object Update - Sleepy Modules (C++ lines 3697-3738)
        // -----------------------------------------------------------------------
        // C++: while (!m_sleepyUpdates.empty()) { ... }
        //
        // Process all sleepy (delayed) update modules whose wake frame has
        // arrived. StealthUpdate, AIUpdate, and many behavior modules live here.
        // STEALTH: Most stealth modules are sleepy, updating every frame when
        // active. The sequence when a unit attacks:
        //   a. WeaponUpdate sets OBJECT_STATUS_IS_FIRING_WEAPON
        //   b. StealthUpdate::allowedToStealth() checks flag (C++ StealthUpdate.cpp:268)
        //   c. Stealth is broken, OBJECT_STATUS_STEALTHED cleared
        //   d. Stealth delay timer starts
        //   e. After delay + weapon stop, stealth reactivates
        let sleepy_result = self.process_sleepy_updates_with_upgrade_services(
            frame,
            services.as_mut().map(|s| &mut **s as &mut dyn UpgradeCompletionServices),
            minefield.as_mut().map(|s| &mut **s as &mut dyn MinefieldPlacementServices),
            native_modules.as_mut().map(|driver| &mut **driver as &mut dyn NativeFrameDriver),
        );
        if let Err(error) = sleepy_result {
            self.is_in_update = false;
            return Err(error);
        }

        // -----------------------------------------------------------------------
        // Phase 6b: Object-level updates (damage types, projectile objects, stealth)
        // -----------------------------------------------------------------------
        if let Err(e) = self.process_object_updates(FIXED_DELTA_TIME) {
            warn!("Object update phase failed: {}", e);
        }
        if let Err(e) = self.process_stealth_controllers(FIXED_DELTA_TIME) {
            warn!("Stealth update phase failed: {}", e);
        }
        // PARITY_NOTE: C++ DoT is handled by PoisonedBehavior module updates, not a global manager.
        // The fabricated DotManager/update_dot_effects has been removed.

        // Keep special power timers/cooldowns in sync with the simulation frame.
        crate::special_power_module::update();

        // C++ GameLogic::update does not run ClientUpdateModule / drawable
        // updates. Those belong on GameClient::update (hq-um5t).

        // -----------------------------------------------------------------------
        // Phase 7: AI Update (C++ line 3743)
        // -----------------------------------------------------------------------
        // C++: TheAI->UPDATE();
        //
        // AI runs AFTER object updates so AI decisions are based on the latest
        // world state. This ordering is critical: objects move first, then
        // AI observes the new positions and issues commands for the next frame.
        if let Some(driver) = native_modules {
            if let Err(error) = driver.update_ai_phase(self) {
                self.is_in_update = false;
                return Err(GameLogicError::AIError(error));
            }
            // Script-backed AI production can reenter object services. Run
            // it only after the supplied driver has returned all its loans.
            if let Some(world) = self.owning_world_services() {
                let mut integration = world
                    .logic_managers()
                    .ai_integration
                    .write()
                    .expect("receiving AI integration poisoned");
                if let Some(manager) = integration.as_mut()
                    && let Err(error) = manager.update_ai_players_only()
                {
                    warn!("AI player update failed at frame {frame}: {error:?}");
                }
            }
        } else if let Err(e) = self.update_ai_players(frame) {
            warn!("AI update phase failed: {}", e);
            // Don't abort - continue with other systems
        }

        // -----------------------------------------------------------------------
        // Phase 8: Production / Build Assistant (C++ line 3748)
        // -----------------------------------------------------------------------
        // C++: TheBuildAssistant->UPDATE();
        //
        // Production updates run after AI so build orders issued by AI this
        // frame can be immediately reflected in production queues.
        if let Err(e) = self.update_production(frame) {
            warn!("Production update phase failed: {}", e);
        }

        // -----------------------------------------------------------------------
        // Phase 9: Damage/Physics Resolution
        // -----------------------------------------------------------------------
        // Deferred damage and collision resolution after all objects have moved.
        if let Err(e) = self.resolve_damage_and_physics() {
            warn!("Physics resolution phase failed: {}", e);
        }

        // Retire diagnostic IDs without falsely stamping a change every tick.
        self.objects_changed_trigger_areas.clear();

        // -----------------------------------------------------------------------
        // Phase 10: Partition Manager Update (C++ line 3753)
        // -----------------------------------------------------------------------
        // C++: ThePartitionManager->UPDATE();
        //
        // The preceding collision phase already drained dirty footprints.
        // Its callbacks can enqueue the next phase's work. Refresh only this
        // compatibility centre index so those registrations remain deferred.
        //
        // C++ PartitionManager::update tail (PartitionManager.cpp:2739):
        // processPendingUndoShroudRevealQueue fires queued looker removals
        // once their unlook-persist timestamp has expired.
        self.partition_manager_mut()
            .process_pending_undo_shroud_reveals(frame);
        let center_update = self.refresh_center_partition();
        if let Err(e) = center_update {
            warn!("Partition manager update failed: {}", e);
        }

        // -----------------------------------------------------------------------
        // Phase 11: Death/Cleanup (C++ line 3762)
        // -----------------------------------------------------------------------
        // C++: processDestroyList();
        //
        // Destroyed objects are removed from the world. This happens after
        // partition update so spatial queries remain valid during cleanup.
        if let Err(e) = self.cleanup_dead_objects() {
            warn!("Cleanup phase failed: {}", e);
        }

        // Periodically sweep dead weak references from the object registry so
        // that entries for objects that are never looked up again do not
        // accumulate unbounded.
        if frame % 1000 == 0 {
            OBJECT_REGISTRY.cleanup_dead_references();
        }

        // Reset the command queue (C++ line 3765: TheCommandList->reset())
        // Commands already processed; clear any remaining for next frame.
        self.command_queue.clear();

        // -----------------------------------------------------------------------
        // Phase 12: Weapon Store Update (C++ line 3767)
        // -----------------------------------------------------------------------
        // C++: TheWeaponStore->UPDATE();
        //
        // Process delayed damage (weapons with delay) that is now ready.
        if let Err(e) = self.update_weapon_store() {
            warn!("Weapon store update phase failed: {}", e);
        }

        // -----------------------------------------------------------------------
        // Phase 12b: Locomotor Store Update (C++ line 3768)
        // -----------------------------------------------------------------------
        // C++: TheLocomotorStore->UPDATE();
        if let Some(world) = self.owning_world_services() {
            world.locomotor_store().update();
        }

        // -----------------------------------------------------------------------
        // Phase 13: Victory Conditions (C++ line 3769)
        // -----------------------------------------------------------------------
        // C++: TheVictoryConditions->UPDATE();
        self.update_victory_conditions();

        // -----------------------------------------------------------------------
        // Phase 14: Disabled Status Check (C++ lines 3783-3792)
        // -----------------------------------------------------------------------
        // C++: for( Object *obj = m_objList; obj; obj = obj->getNextObject() )
        // C++:   if( obj->isDisabled() ) obj->checkDisabledStatus();
        //
        // Check timer-based disabled states and re-enable objects whose
        // disable duration has expired. This happens at end-of-frame so
        // disabled objects are inactive for the entire current frame.
        self.check_disabled_statuses();

        // -----------------------------------------------------------------------
        // Phase 15: Post-Update - Vision/Shroud and Team Events
        // -----------------------------------------------------------------------
        if let Err(e) = self.update_vision_and_shroud() {
            warn!("Vision update failed: {}", e);
        }
        // Team::updateState runs from ScriptEngine after executeScripts
        // (C++ ScriptEngine.cpp:5573). Flush leftover events only.
        if let Some(world) = self.owning_world_services() {
            flush_pending_team_script_events(&world, self.frame);
        }

        // -----------------------------------------------------------------------
        // Phase 16: Frame Increment (C++ lines 3799-3802)
        // -----------------------------------------------------------------------
        // C++: if (!m_startNewGame) { m_frame++; }
        if !crate::helpers::TheGameLogic::is_start_new_game_requested() {
            self.frame += 1;
        }

        self.is_in_update = false;

        trace!("GameLogic::update(frame={}) - End update cycle", frame);
        Ok(())
    }

    /// Drain and return all radar updates generated so far this frame. This
    /// mirrors the C++ pattern where the client polls radar events after the
    /// command/object phases.
    pub fn take_radar_updates(&mut self) -> Vec<RadarUpdate> {
        std::mem::take(&mut self.radar_updates)
    }

    /// Phase 1: Clear frame-based events and temporary state
    ///
    /// ## C++ Reference: Called at start of GameLogic::update()
    pub fn clear_frame_events(&mut self) -> Result<(), GameLogicError> {
        trace!("GameLogic::clear_frame_events()");

        // Clear event queues
        self.event_queue.clear();
        self.radar_updates.clear();

        // Temporary flag clearing is still a stub (C++ clears selection
        // updates / temporary status bits here). Deliberately no per-object
        // write pass: the previous loop took a write lock on every live
        // object every frame and mutated nothing.

        Ok(())
    }

    fn process_beacon_updates(&mut self) {
        for update in drain_beacon_updates() {
            match update {
                BeaconUpdate::Placed(entry) => {
                    self.event_queue.push(GameEvent::BeaconPlaced {
                        player_id: entry.player_id,
                        position: entry.position,
                        text: entry.text.clone(),
                    });
                    self.radar_updates.push(RadarUpdate {
                        player_id: entry.player_id,
                        position: (entry.position.x, entry.position.y),
                        event_type: RadarEventType::BeaconPlaced,
                    });
                }
                BeaconUpdate::Removed {
                    player_id,
                    position,
                } => {
                    self.event_queue.push(GameEvent::BeaconRemoved {
                        player_id,
                        position,
                    });
                    self.radar_updates.push(RadarUpdate {
                        player_id,
                        position: (position.x, position.y),
                        event_type: RadarEventType::BeaconRemoved,
                    });
                }
                BeaconUpdate::TextUpdated {
                    player_id,
                    position,
                    text,
                } => {
                    self.event_queue.push(GameEvent::BeaconTextUpdated {
                        player_id,
                        position,
                        text,
                    });
                }
            }
        }
    }

    /// Promote radar updates generated this frame into the event queue so
    /// client/UI layers can trigger minimap and EVA feedback.
    fn process_radar_updates(&mut self) {
        for update in self.radar_updates.drain(..) {
            // Prefer the driving EngineStores/WorldServices (hq-spb88j): never
            // require a whole-operation with_world_services publish to fan out.
            if let Some(owner) = self.pathfinding_owner.as_ref() {
                radar_notifier::push_on(owner.services(), &update);
            }
            self.event_queue.push(GameEvent::RadarUpdate {
                player_id: update.player_id,
                position: update.position,
                event_type: update.event_type,
            });
        }
    }

    /// Reset temporary flags at frame start
    pub fn reset_temporary_flags(&mut self) -> Result<(), GameLogicError> {
        trace!("GameLogic::reset_temporary_flags()");
        // Stub: reset any temporary frame-based flags
        Ok(())
    }

    /// Phase 2: Update all AI players
    ///
    /// ## C++ Reference: GameLogic::update() AI section
    ///
    /// Iterates through all players and updates AI players (skipping humans).
    /// AI updates include:
    /// - Build order processing
    /// - Unit production decisions
    /// - Base building/expansion
    /// - Tactical decisions
    pub fn update_ai_players(&mut self, frame: UnsignedInt) -> Result<(), GameLogicError> {
        trace!("GameLogic::update_ai_players(frame={})", frame);

        if let Some(owner) = self.pathfinding_owner.as_ref() {
            let pathfinder = owner.ai().read()
                .map_err(|_| GameLogicError::AIError("AI system lock poisoned".into()))?
                .pathfinder();
            if let Some(pathfinder) = pathfinder {
                self.drain_owned_pathfinder(owner, &pathfinder)?;
            }
            crate::player::PlayerList::update_core_sabotage_at(owner.services(), frame);
        } else {
            let ai = the_ai();
            ai.write()
                .map_err(|_| GameLogicError::AIError("AI system lock poisoned".into()))?
                .update(frame)
                .map_err(|error| GameLogicError::AIError(format!("AI update failed: {error}")))?;
        }

        if let Some(result) = with_ai_integration_mut(|manager| manager.update_ai_players_only()) {
            if let Err(e) = result {
                warn!("AI player update failed at frame {}: {:?}", frame, e);
            }
        }

        Ok(())
    }

    fn drain_owned_pathfinder(
        &self,
        owner: &Arc<crate::system::engine_stores::EngineStores>,
        pathfinder: &RwLock<crate::ai::Pathfinder>,
    ) -> Result<(), GameLogicError> {
        use crate::ai::pathfind_complete::PATHFIND_CELLS_PER_FRAME;
        use crate::system::engine_stores::{is_active, with_active_stores};

        let extent = owner
            .services()
            .terrain()
            .read()
            .map_err(|_| GameLogicError::AIError("pathfinding terrain lock poisoned".into()))?
            .get_extent();
        let Ok(mut pathfinder) = pathfinder.write() else {
            return Ok(());
        };
        let mut drain = || {
            pathfinder.pathfinding_system_mut().process_queue_with_owner(
                PATHFIND_CELLS_PER_FRAME,
                Some(extent),
                |id, pathfinder| {
                    // AIPathfind.cpp:5907 resolves this GameLogic's live Object.
                    // Release the Object borrow before running its AI callback.
                    let Some(ai) = self
                        .objects
                        .get(&id)
                        .and_then(|object| object.read().ok()?.get_ai_update_interface())
                    else {
                        return Ok(false);
                    };
                    if let Ok(mut ai) = ai.lock() {
                        ai.do_pathfind_with_pathfinder(pathfinder);
                    }
                    Ok(true)
                },
            )
        };
        // Remaining legacy path families can still consult Core helpers.
        // Bind them to the same receiver for this synchronous queue phase.
        let result = if is_active(owner) {
            drain()
        } else {
            with_active_stores(owner, drain)
        };
        result.map(|_| ()).map_err(GameLogicError::AIError)
    }

    /// Phase 3: Process command queue
    ///
    /// ## C++ Reference: GameLogic::processCommandList() (GameLogic.cpp)
    ///
    /// Processes all queued player commands:
    /// - Unit movement orders
    /// - Attack commands
    /// - Build orders
    /// - Special power activations
    pub fn process_command_queue(&mut self) -> Result<(), GameLogicError> {
        trace!(
            "GameLogic::process_command_queue() - {} commands pending",
            self.command_queue.len()
        );

        // Process all pending commands
        while let Some(command) = self.command_queue.pop_front() {
            if let Err(e) = self.execute_command(command) {
                warn!("Command execution failed: {}", e);
                // Continue processing other commands
            }
        }

        Ok(())
    }

    /// Execute a single game command
    fn execute_command(&mut self, command: GameCommand) -> Result<(), GameLogicError> {
        match command {
            GameCommand::MoveUnit {
                player_id,
                unit_ids,
                target_position: _target_position,
            } => {
                trace!(
                    "Executing MoveUnit command for player {} ({} units)",
                    player_id,
                    unit_ids.len()
                );
                // In full implementation: apply movement orders to units
                Ok(())
            }
            GameCommand::AttackTarget {
                player_id,
                attacker_ids,
                target_id: _target_id,
            } => {
                trace!(
                    "Executing AttackTarget command for player {} ({} attackers)",
                    player_id,
                    attacker_ids.len()
                );
                // In full implementation: apply attack orders
                Ok(())
            }
            GameCommand::BuildStructure {
                player_id,
                builder_id: _builder_id,
                structure_type,
                position: _position,
            } => {
                trace!(
                    "Executing BuildStructure command for player {} ({})",
                    player_id, structure_type
                );
                // In full implementation: start structure construction
                Ok(())
            }
            GameCommand::UseSpecialPower {
                player_id,
                power_name,
                target_position: _target_position,
            } => {
                trace!(
                    "Executing UseSpecialPower command for player {} ({})",
                    player_id, power_name
                );
                // In full implementation: activate special power
                Ok(())
            }
        }
    }

    /// Phase 4: Update all objects and their modules
    ///
    /// ## C++ Reference: GameLogicDispatch.cpp (the dispatch system)
    /// ## C++ Reference: GameLogic.cpp lines 3672-3738 (update module processing)
    ///
    /// This is the largest phase of the update loop. It iterates through
    /// all live objects and calls their update() method, which in turn
    /// triggers ALL 86+ UpdateModule types:
    ///
    /// - AIUpdate (pathfinding, group commands, state machines)
    /// - StealthUpdate (stealth state, detection, disguise) - **NOW INTEGRATED**
    /// - FireWeaponUpdate (weapon firing, cooldowns)
    /// - PhysicsUpdate (gravity, velocity, collision detection)
    /// - ProductionUpdate (unit/structure building timers)
    /// - SpecialPowerUpdate (special ability state)
    /// - DockUpdate (docking, supply transfer, repair)
    /// - ... and 80+ more module types
    ///
    /// ## Critical Note:
    /// Objects can be destroyed during updates, so we use a cloned ID list
    /// to avoid iterator invalidation.
    ///
    /// ## Stealth Integration:
    /// Stealth updates are processed through the sleepy/normal update queues
    /// based on their wake frame. This matches C++ behavior where stealth
    /// is just another UpdateModule in the queue system.
    pub fn process_object_updates(&mut self, delta_time: f32) -> Result<(), GameLogicError> {
        trace!(
            "GameLogic::process_object_updates(delta={:.4}s) - {} objects",
            delta_time,
            self.all_objects.len()
        );

        // Clone object list to avoid iterator invalidation
        // (objects may be destroyed during update)
        let object_ids = self.all_objects.clone();

        for obj_id in object_ids {
            // Check if object still exists (may have been destroyed)
            if let Some(obj_ref) = self.objects.get(&obj_id) {
                if let Ok(mut obj) = obj_ref.write() {
                    // Call object's update method
                    // In full implementation, this triggers all UpdateModules
                    // including StealthUpdate which manages:
                    // - Stealth state transitions (stealthed/unstealthed)
                    // - Detection status (detected by enemies)
                    // - Disguise system (bomb truck disguising)
                    // - Stealth breaking conditions (attacking, moving, damage)
                    if let Err(e) = obj.update(delta_time) {
                        warn!("Object {} update failed: {:?}", obj_id, e);
                        // Don't abort - continue updating other objects
                    }
                } else {
                    warn!("Object {} lock poisoned during update", obj_id);
                }
            }
        }

        Ok(())
    }

    /// Update object-linked stealth controllers once per frame.
    ///
    /// C++ parity note: `StealthUpdate` is a standard update module in the
    /// regular update queue. The current Rust port stores stealth as an object
    /// handle; this bridge keeps per-frame stealth state transitions active.
    fn process_stealth_controllers(&mut self, delta_time: f32) -> Result<(), GameLogicError> {
        let mut handles = Vec::new();
        for &object_id in &self.all_objects {
            let Some(object_ref) = self.objects.get(&object_id) else {
                continue;
            };
            let Ok(object_guard) = object_ref.read() else {
                continue;
            };
            let Some(stealth) = object_guard.get_stealth() else {
                continue;
            };
            handles.push((object_id, stealth));
        }

        for (object_id, handle) in handles {
            let Ok(mut stealth_guard) = handle.lock() else {
                warn!("Stealth controller lock poisoned for object {}", object_id);
                continue;
            };
            if let Err(err) = stealth_guard.update_stealth(delta_time) {
                warn!("Stealth update failed for object {}: {}", object_id, err);
            }
        }

        Ok(())
    }

    /// Process sleepy (delayed) update modules
    ///
    /// ## C++ Reference: GameLogic.cpp lines 3697-3738 (sleepy update queue)
    ///
    /// Sleepy updates are modules that only need to update occasionally,
    /// not every frame. They "sleep" until their wake frame arrives.
    ///
    /// ## Stealth Module Integration:
    /// StealthUpdate is a sleepy module that typically updates every frame but can sleep
    /// when disabled (disguise system, special power grant). Key behaviors:
    /// - Updates stealth state based on conditions (moving, attacking, damage)
    /// - Manages detection timer (when enemies detect the unit)
    /// - Handles disguise transitions (bomb truck)
    /// - Applies opacity changes for visual stealth effect
    /// - Returns UPDATE_SLEEP_NONE (1) when enabled, UPDATE_SLEEP_FOREVER when disabled
    ///
    /// ## C++ Behavior Match:
    /// - Lines 3697-3713: Peek at next sleepy update, check wake frame
    /// - Lines 3717-3732: Check disabled flags, call update(), get sleep time
    /// - Lines 3735-3736: Requeue with new wake frame (now + sleepLen)

    /// C++ parity: GameLogic::processCommandList() (GameLogic.cpp line 2516)
    ///
    /// Iterate a list of game messages and dispatch each one through
    /// `logic_message_dispatcher`. The C++ version also validates CRCs
    /// from network players; that logic lives in the network layer in Rust.
    pub fn process_command_list(&mut self, messages: Vec<crate::messages::GameMessage>) {
        for msg in messages {
            self.logic_message_dispatcher(&msg);
        }
    }

    /// Capture the issuing player's selection before executing a network command.
    ///
    /// C++ GameLogicDispatch.cpp:338-367 copies the selection into a temporary
    /// AIGroup, drops empty groups, and removes members not controlled by the
    /// issuing player.  The copy is intentionally pre-command: replay playback
    /// later re-applies this selection even if the command changed game state.
    fn capture_pre_command_selection(
        &self,
        msg: &crate::messages::GameMessage,
        command_type: crate::commands::command::CommandType,
    ) -> Option<Vec<ObjectID>> {
        if self.game_mode == GAME_NONE {
            return None;
        }
        let message_id = command_type as u16;
        let in_network_range = message_id >= CommandType::BeginNetworkMessages as u16
            && message_id <= CommandType::EndNetworkMessages as u16;
        if !in_network_range
            || matches!(command_type, CommandType::LogicCrc | CommandType::SetReplayCamera)
        {
            return None;
        }

        let player = {
            let players = player_list();
            let players = players.read().ok()?;
            players.get_player(msg.player_id).cloned()
        }?;
        let selected_ids = player
            .read()
            .ok()
            .map(|player| player.get_current_selection_ids())
            .unwrap_or_default();
        if selected_ids.is_empty() {
            return None;
        }

        let selected_ids: Vec<ObjectID> = selected_ids
            .into_iter()
            .filter(|object_id| {
                let Some(object) = self.objects.get(object_id) else {
                    return false;
                };
                let Ok(object) = object.read() else {
                    return false;
                };
                let can_enter_ai_group = object.get_ai_update_interface().is_some()
                    || object.is_any_kind_of(&[KindOf::Structure, KindOf::AlwaysSelectable]);
                object.is_selectable()
                    && can_enter_ai_group
                    && object
                        .get_controlling_player()
                        .is_some_and(|owner| Arc::ptr_eq(&owner, &player))
            })
            .collect();
        (!selected_ids.is_empty()).then_some(selected_ids)
    }

    /// Mirror the observed replay player's pre-command selection in the viewer's
    /// drawables (C++ GameLogicDispatch.cpp:1969-1985).  This deliberately does
    /// not alter any player's logical selection; it is presentation state only.
    fn mirror_replay_selection(&self, selected_ids: &[ObjectID]) {
        let world = self.owning_world_services();
        let world = world.as_deref();

        // C++ `TheInGameUI->deselectAllDrawables()`.  Rust has no authoritative
        // selected-drawable list in this logic-side port, so inspect this world's
        // object drawables and clear exactly those currently carrying the visual
        // selected state.
        let selected_drawables: Vec<_> = self
            .objects
            .values()
            .filter_map(|object| {
                let drawable = object.read().ok()?.get_drawable()?;
                drawable
                    .read()
                    .ok()
                    .is_some_and(|drawable| drawable.is_selected())
                    .then_some(drawable)
            })
            .collect();
        for drawable in selected_drawables {
            crate::helpers::TheInGameUI::set_drawable_visual_selected(world, &drawable, false);
        }

        // C++ iterates `currentlySelectedGroup->getAllIDs()`, finds each object,
        // and selects its drawable when both still exist.
        for object_id in selected_ids {
            let Some(object) = self.objects.get(object_id) else {
                continue;
            };
            let drawable = object.read().ok().and_then(|object| object.get_drawable());
            if let Some(drawable) = drawable {
                crate::helpers::TheInGameUI::set_drawable_visual_selected(world, &drawable, true);
            }
        }
    }

    /// C++ parity: GameLogic::logicMessageDispatcher() (GameLogicDispatch.cpp line 328)
    ///
    /// Central command router that switches on the message type and dispatches
    /// to the appropriate handler. Matches the C++ switch statement exactly.
    pub fn logic_message_dispatcher(&mut self, msg: &crate::messages::GameMessage) {

        let command_type = match CommandType::try_from(msg.id as u16) {
            Ok(ct) => ct,
            Err(_) => {
                trace!("logic_message_dispatcher: unknown command type {}", msg.id);
                return;
            }
        };
        // C++ GameLogicDispatch.cpp:338-367 — copy the issuer's current
        // selection before the command runs. Replay playback re-applies this
        // pre-command selection after the dispatch below.
        let pre_command_selection = self.capture_pre_command_selection(msg, command_type);


        match command_type {
            CommandType::NewGame => {
                trace!("logic_message_dispatcher: MSG_NEW_GAME");
            }
            CommandType::ClearGameData => {
                trace!("logic_message_dispatcher: MSG_CLEAR_GAME_DATA");
            }
            CommandType::SetRallyPoint => {
                let obj_id = msg.arguments.first().and_then(|a| match a {
                    crate::messages::MessageArgument::ObjectId(id) => Some(*id),
                    _ => None,
                });
                let dest = msg.arguments.get(1).and_then(|a| match a {
                    crate::messages::MessageArgument::Location(c) => Some(*c),
                    _ => None,
                });
                if let (Some(id), Some(dest)) = (obj_id, dest) {
                    // Scoped map borrow — no Arc handle clone.
                    if let Some(obj_entry) = self.objects.get(&id) {
                        if let Ok(mut obj) = obj_entry.write() {
                            let _ = obj.set_rally_point(&dest);
                        }
                    }
                }
            }
            CommandType::DoWeapon => {
                trace!("logic_message_dispatcher: MSG_DO_WEAPON");
            }
            CommandType::CombatDropAtObject => {
                trace!("logic_message_dispatcher: MSG_COMBATDROP_AT_OBJECT");
            }
            CommandType::CombatDropAtLocation => {
                trace!("logic_message_dispatcher: MSG_COMBATDROP_AT_LOCATION");
            }
            CommandType::DoWeaponAtObject => {
                trace!("logic_message_dispatcher: MSG_DO_WEAPON_AT_OBJECT");
            }
            CommandType::SwitchWeapons => {
                trace!("logic_message_dispatcher: MSG_SWITCH_WEAPONS");
            }
            CommandType::SetMineClearingDetail => {
                trace!("logic_message_dispatcher: MSG_SET_MINE_CLEARING_DETAIL");
            }
            CommandType::EnableRetaliationMode => {
                trace!("logic_message_dispatcher: MSG_ENABLE_RETALIATION_MODE");
            }
            CommandType::DoWeaponAtLocation => {
                trace!("logic_message_dispatcher: MSG_DO_WEAPON_AT_LOCATION");
            }
            CommandType::DoSpecialPower => {
                trace!("logic_message_dispatcher: MSG_DO_SPECIAL_POWER");
            }
            CommandType::DoSpecialPowerAtLocation => {
                trace!("logic_message_dispatcher: MSG_DO_SPECIAL_POWER_AT_LOCATION");
            }
            CommandType::DoSpecialPowerAtObject => {
                trace!("logic_message_dispatcher: MSG_DO_SPECIAL_POWER_AT_OBJECT");
            }
            CommandType::DoAttackMoveTo => {
                trace!("logic_message_dispatcher: MSG_DO_ATTACKMOVETO");
            }
            CommandType::DoForceMoveTo => {
                trace!("logic_message_dispatcher: MSG_DO_FORCEMOVETO");
            }
            CommandType::DoSalvage | CommandType::DoMoveTo => {
                trace!("logic_message_dispatcher: MSG_DO_MOVETO/MSG_DO_SALVAGE");
            }
            CommandType::AddWaypoint => {
                trace!("logic_message_dispatcher: MSG_ADD_WAYPOINT");
            }
            CommandType::DoGuardPosition => {
                trace!("logic_message_dispatcher: MSG_DO_GUARD_POSITION");
            }
            CommandType::DoGuardObject => {
                trace!("logic_message_dispatcher: MSG_DO_GUARD_OBJECT");
            }
            CommandType::DoStop => {
                trace!("logic_message_dispatcher: MSG_DO_STOP");
            }
            CommandType::DoScatter => {
                trace!("logic_message_dispatcher: MSG_DO_SCATTER");
            }
            CommandType::CreateFormation => {
                trace!("logic_message_dispatcher: MSG_CREATE_FORMATION");
            }
            CommandType::ClearInGamePopupMessage => {
                trace!("logic_message_dispatcher: MSG_CLEAR_INGAME_POPUP_MESSAGE");
            }
            CommandType::DoCheer => {
                trace!("logic_message_dispatcher: MSG_DO_CHEER");
            }
            CommandType::Enter => {
                trace!("logic_message_dispatcher: MSG_ENTER");
            }
            CommandType::Exit => {
                trace!("logic_message_dispatcher: MSG_EXIT");
            }
            CommandType::Evacuate => {
                trace!("logic_message_dispatcher: MSG_EVACUATE");
            }
            CommandType::ExecuteRailedTransport => {
                trace!("logic_message_dispatcher: MSG_EXECUTE_RAILED_TRANSPORT");
            }
            CommandType::InternetHack => {
                trace!("logic_message_dispatcher: MSG_INTERNET_HACK");
            }
            CommandType::GetRepaired => {
                trace!("logic_message_dispatcher: MSG_GET_REPAIRED");
            }
            CommandType::Dock => {
                trace!("logic_message_dispatcher: MSG_DOCK");
            }
            CommandType::GetHealed => {
                trace!("logic_message_dispatcher: MSG_GET_HEALED");
            }
            CommandType::DoRepair => {
                trace!("logic_message_dispatcher: MSG_DO_REPAIR");
            }
            CommandType::ResumeConstruction => {
                trace!("logic_message_dispatcher: MSG_RESUME_CONSTRUCTION");
            }
            CommandType::DoSpecialPowerOverrideDestination => {
                trace!("logic_message_dispatcher: MSG_DO_SPECIAL_POWER_OVERRIDE_DESTINATION");
            }
            CommandType::DoAttackObject => {
                trace!("logic_message_dispatcher: MSG_DO_ATTACK_OBJECT");
            }
            CommandType::DoForceAttackObject => {
                trace!("logic_message_dispatcher: MSG_DO_FORCE_ATTACK_OBJECT");
            }
            CommandType::DoForceAttackGround => {
                trace!("logic_message_dispatcher: MSG_DO_FORCE_ATTACK_GROUND");
            }
            CommandType::QueueUpgrade => {
                trace!("logic_message_dispatcher: MSG_QUEUE_UPGRADE");
            }
            CommandType::CancelUpgrade => {
                trace!("logic_message_dispatcher: MSG_CANCEL_UPGRADE");
            }
            CommandType::QueueUnitCreate => {
                trace!("logic_message_dispatcher: MSG_QUEUE_UNIT_CREATE");
            }
            CommandType::CancelUnitCreate => {
                trace!("logic_message_dispatcher: MSG_CANCEL_UNIT_CREATE");
            }
            CommandType::DozerConstruct | CommandType::DozerConstructLine => {
                trace!("logic_message_dispatcher: MSG_DOZER_CONSTRUCT");
            }
            CommandType::DozerCancelConstruct => {
                trace!("logic_message_dispatcher: MSG_DOZER_CANCEL_CONSTRUCT");
            }
            CommandType::Sell => {
                trace!("logic_message_dispatcher: MSG_SELL");
            }
            CommandType::ToggleOvercharge => {
                trace!("logic_message_dispatcher: MSG_TOGGLE_OVERCHARGE");
            }
            CommandType::CreateSelectedGroup | CommandType::CreateSelectedGroupNoSound => {
                trace!("logic_message_dispatcher: MSG_CREATE_SELECTED_GROUP");
            }
            CommandType::RemoveFromSelectedGroup => {
                trace!("logic_message_dispatcher: MSG_REMOVE_FROM_SELECTED_GROUP");
            }
            CommandType::DestroySelectedGroup => {
                trace!("logic_message_dispatcher: MSG_DESTROY_SELECTED_GROUP");
            }
            CommandType::SelectedGroupCommand => {}
            CommandType::PlaceBeacon => {
                trace!("logic_message_dispatcher: MSG_PLACE_BEACON");
            }
            CommandType::RemoveBeacon => {
                trace!("logic_message_dispatcher: MSG_REMOVE_BEACON");
            }
            CommandType::SetBeaconText => {
                trace!("logic_message_dispatcher: MSG_SET_BEACON_TEXT");
            }
            CommandType::SelfDestruct => {
                trace!("logic_message_dispatcher: MSG_SELF_DESTRUCT");
            }
            CommandType::SetReplayCamera => {
                // C++ GameLogicDispatch.cpp:1801-1825 — the playback camera pose
                // applies from the logic-side command dispatch: replay commands
                // are appended straight to the command list and never pass
                // through the client message-stream translators. The C++
                // monolith sets `TheTacticalView`/`TheMouse` synchronously; in
                // Rust the view is receiving-client state, so the validated
                // pose is published into the owning world and the client
                // applies it — including the camera-movement-finished and
                // mouse-moved-recently gates, which read live view/mouse state.
                use crate::messages::MessageArgument;
                let playback = game_engine::common::recorder::with_recorder(|recorder| {
                    recorder.is_playback()
                })
                .unwrap_or(false);
                let use_camera = game_engine::common::global_data::read().use_camera_in_replay;
                if playback && use_camera {
                    let observer_look_at = self.owning_world_services().and_then(|services| {
                        services
                            .client_visuals()
                            .observer_look_at
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .clone()
                    });
                    // C++ `TheControlBar->getObserverLookAtPlayer() == thisPlayer`.
                    if observer_look_at == Some(msg.player_id) {
                        let position = msg.arguments.first().and_then(|a| match a {
                            MessageArgument::Location(c) => Some(*c),
                            _ => None,
                        });
                        let real_arg = |index: usize| {
                            msg.arguments.get(index).and_then(|a| match a {
                                MessageArgument::Real(value) => Some(*value),
                                _ => None,
                            })
                        };
                        let cursor = msg.arguments.get(4).and_then(|a| match a {
                            MessageArgument::Integer(value) => Some(*value),
                            _ => None,
                        });
                        let pixel = msg.arguments.get(5).and_then(|a| match a {
                            MessageArgument::Pixel(p) => Some((p.x, p.y)),
                            _ => None,
                        });
                        if let (
                            Some(position),
                            Some(angle),
                            Some(pitch),
                            Some(zoom),
                            Some(cursor),
                            Some(pixel),
                        ) = (
                            position,
                            real_arg(1),
                            real_arg(2),
                            real_arg(3),
                            cursor,
                            pixel,
                        ) {
                            if let Some(services) = self.owning_world_services() {
                                services.publish_replay_camera(
                                    crate::system::engine_stores::PendingReplayCamera {
                                        position: [position.x, position.y, position.z],
                                        angle,
                                        pitch,
                                        zoom,
                                        cursor,
                                        pixel,
                                        player_index: msg.player_id,
                                    },
                                );
                            }
                        }
                    }
                }
            }
            CommandType::LogicCrc => {
                let local_crc = self.crc_cache;
                trace!(
                    "logic_message_dispatcher: MSG_LOGIC_CRC (local=0x{:08X})",
                    local_crc
                );
            }
            CommandType::PurchaseScience => {
                trace!("logic_message_dispatcher: MSG_PURCHASE_SCIENCE");
            }
            CommandType::MetaBeginPathBuild => {
                trace!("logic_message_dispatcher: MSG_META_BEGIN_PATH_BUILD");
            }
            CommandType::MetaEndPathBuild => {
                trace!("logic_message_dispatcher: MSG_META_END_PATH_BUILD");
            }
            CommandType::DebugKillSelection
            | CommandType::DebugHurtObject
            | CommandType::DebugKillObject => {
                trace!("logic_message_dispatcher: debug command {:?}", command_type);
            }
            _ => {
                trace!(
                    "logic_message_dispatcher: unhandled command type {:?}",
                    command_type
                );
            }
        }

        // C++ GameLogicDispatch.cpp:1969-1985 — while observing a replay with
        // replay-camera mode enabled, the viewer sees the observed player's
        // selection as it was immediately before each command.
        if let Some(selected_ids) = pre_command_selection {
            let playback = game_engine::common::recorder::with_recorder(|recorder| {
                recorder.is_playback()
            })
            .unwrap_or(false);
            let use_camera = game_engine::common::global_data::read().use_camera_in_replay;
            let observer_look_at = self.owning_world_services().and_then(|services| {
                services
                    .client_visuals()
                    .observer_look_at
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clone()
            });
            if playback && use_camera && observer_look_at == Some(msg.player_id) {
                self.mirror_replay_selection(&selected_ids);
            }
        }
    }

    pub fn resolve_damage_and_physics(&mut self) -> Result<(), GameLogicError> {
        trace!("GameLogic::resolve_damage_and_physics()");

        // Process all pending damage and collisions
        let mut physics_world = std::mem::take(&mut self.physics_world);
        physics_world.resolve_all(self)?;
        self.physics_world = physics_world;

        let world = self
            .owning_world_services()
            .unwrap_or_else(crate::system::engine_stores::active_services);
        let registry = world.object_registry();
        let managers = world.logic_managers();
        // C++ iterates GameLogic.objects (m_objList), not a second factory registry.
        let registry_ids;
        let collision_ids = if !self.all_objects.is_empty() {
            self.all_objects.as_slice()
        } else if !registry.is_empty() {
            registry_ids = registry.get_all_object_ids();
            registry_ids.as_slice()
        } else {
            &[]
        };
        let cell_changed = if let Ok(mut system) = managers.collision.write() {
            if !collision_ids.is_empty() {
                for &obj_id in collision_ids {
                    // GameLogic-owned lookup first: a registry store miss
                    // while the GameLogic lock is held would warn and drop
                    // the object (C++ GameLogic.h:386-397 is a plain array
                    // index, never a miss). Registry scoped borrow covers
                    // factory-only registrations. Neither path retains an
                    // Arc handle.
                    let snapshot = self
                        .objects
                        .get(&obj_id)
                        .and_then(|entry| entry.read().ok())
                        .map(|obj| collision_position_snapshot(&obj))
                        .or_else(|| registry.with_object(obj_id, collision_position_snapshot));
                    let Some((id, pos, geom)) = snapshot else {
                        continue;
                    };
                    if system
                        .update_object_position(
                            id,
                            crate::object::collide::Coord3D::new(pos.x, pos.y, pos.z),
                        )
                        .is_err()
                    {
                        let _ = system.register_object(
                            id,
                            crate::object::collide::Coord3D::new(pos.x, pos.y, pos.z),
                            geom,
                            None,
                        );
                    }
                }
                let frame = self.frame;
                let mut awaken = |id, proxy: &UpdateModulePtr| {
                    awaken_collision_physics(
                        &mut self.sleepy_updates,
                        &mut self.normal_updates,
                        &mut self.module_lookup,
                        id,
                        proxy,
                        frame,
                    );
                };
                let mut physics = crate::object::collide::AuthoredContactPhysics {
                    frame,
                    world: &world,
                    awaken: &mut awaken,
                    handled_ground_contact: false,
                };
                let _ = system.process_collisions_with(
                    Some(&managers.collision_manager),
                    Some(&mut physics),
                    |id| {
                        self.objects
                            .get(&id)
                            .cloned()
                            .or_else(|| registry.get_object(id))
                    },
                );
            }
            system.partition_manager_mut().take_cell_changed_events()
        } else {
            Vec::new()
        };
        // C++ `PartitionData::friend_updateCellsTouched` fires
        // `obj->onPartitionCellChange()` inline when the center cell changed
        // (PartitionManager.cpp:2052-2062) — the movement-driven shroud
        // look/unlook driver. Deferred here so no object read guard is held
        // while `handle_partition_cell_maintenance` mutates the object.
        // Explicit borrowed owners: this world's partition manager, shroud,
        // object index and player list, locked (blocking, never try-locked)
        // per object. One route, so timing never depends on lock contention.
        let ctx = crate::system::world_ctx::ModuleCtx {
            partition: &self.partition,
            shroud: world.shroud(),
            objects: world.objects(),
            players: world.players(),
            frame: self.frame,
            unlook_persist_frames: world
                .common()
                .system
                .runtime_global_data
                .read()
                .unlook_persist_duration,
        };
        let maintain = |object: &mut Object| ctx.maintain_partition_cell(object);
        for obj_id in cell_changed {
            // C++ walks the live object list by pointer — no registry, no
            // lock (GameLogic.h:386-397). Mirror the collision loop above:
            // GameLogic-owned lookup first, registry fallback, so a registry
            // store miss while the GameLogic lock is held does not silently
            // skip shroud look/unlook maintenance. Both paths are scoped —
            // no Arc handle crosses this boundary.
            let cell_maintained = self
                .objects
                .get(&obj_id)
                .and_then(|entry| entry.write().ok())
                .map(|mut object_guard| maintain(&mut object_guard))
                .or_else(|| {
                    registry.with_object_mut(obj_id, |object_guard| maintain(object_guard))
                });
            let _ = cell_maintained;
        }

        // Update physics engine (terrain-aware simulation)
        if let Ok(mut physics) = world.physics().write() {
            if let Err(err) = physics.update() {
                return Err(GameLogicError::PhysicsError(format!("{err}")));
            }
        }

        Ok(())
    }

    /// Phase 6: Cleanup dead objects
    ///
    /// ## C++ Reference: GameLogic::processDestroyList() (GameLogic.cpp)
    ///
    /// Removes destroyed objects from the game world:
    /// - Release contained objects (passengers, etc.)
    /// - Remove from team/group
    /// - Remove from partition manager
    /// - Fire destruction events

    pub fn update_partition_manager(&mut self) -> Result<(), GameLogicError> {
        trace!("GameLogic::update_partition_manager()");
        // Explicit initial/map and restore updates also prepare the receiving
        // COIs. The ordinary frame does this before dispatching contacts.
        let mut partition = self
            .partition
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // C++ PartitionManager::update tail: fire queued undo-shroud-reveals
        // whose unlook-persist timestamp has expired.
        partition.process_pending_undo_shroud_reveals(self.frame);
        if self.owning_world_services().is_some() {
            partition.update_dirty_geometry();
        }
        self.refresh_center_positions(&mut partition)
    }

    fn refresh_center_partition(&self) -> Result<(), GameLogicError> {
        let mut partition = self
            .partition
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.refresh_center_positions(&mut partition)
    }

    fn refresh_center_positions(
        &self,
        partition: &mut PartitionManager,
    ) -> Result<(), GameLogicError> {
        if self.pathfinding_owner.is_some() {
            partition.refresh_host_positions(self.live_object_positions());
            Ok(())
        } else {
            partition.update_host_index()
        }
    }

    /// C++ `ThePartitionManager`: this world's single partition manager
    /// (shared with `WorldLogicManagers::partition` when the logic has an owner).
    pub fn partition_manager(&self) -> std::sync::RwLockReadGuard<'_, PartitionManager> {
        self.partition.read().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn partition_manager_mut(&mut self) -> std::sync::RwLockWriteGuard<'_, PartitionManager> {
        self.partition.write().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Phase 7: Update vision and shroud (fog of war)
    ///
    /// ## C++ Reference: Shroud system updates
    ///
    /// Updates visibility for all players:
    /// - Update visible objects for each player
    /// - Clear shroud in visible areas
    /// - Update stealth detection
    /// - Fire vision update events
    pub fn update_vision_and_shroud(&mut self) -> Result<(), GameLogicError> {
        trace!("GameLogic::update_vision_and_shroud()");

        // Update ShroudManager with current visibility information
        use crate::system::shroud_manager::{ShroudHostQueries, get_shroud_manager};

        let shroud = get_shroud_manager();
        if let Ok(mut shroud_mgr) = shroud.lock() {
            // Update visibility cache (may skip frames based on update interval)
            // Uses self.frame instead of self.frame_counter (which doesn't exist)
            if let Err(e) = shroud_mgr.update(self.frame, &ShroudHostQueries::new()) {
                warn!("ShroudManager update failed: {}", e);
            }
        }

        // For each player, update their visible objects
        let __player_list_arc = player_list();
        if let Ok(player_list_guard) = __player_list_arc.read() {
            for player_arc in player_list_guard.iter() {
                if let Ok(player) = player_arc.read() {
                    let player_id = player.get_player_index();

                    // In full implementation:
                    // - Query ShroudManager for visible objects
                    // - Update rendering visibility flags
                    // - Handle stealth detection
                    // - Update radar display

                    trace!("Updated vision for player {}", player_id);
                }
            }
        }

        // C++ PartitionData observes resolved per-object status after the
        // shroud update. Retail W3D captures only the current local player.
        let __w3d_ghosts_r = crate::object::the_w3d_ghost_object_manager();
        let local_player = __w3d_ghosts_r
            .read()
            .ok()
            .map(|manager| manager.local_player_index())
            .unwrap_or(0);
        let ghost_object_ids = self.partition_manager().ghost_link_object_ids();
        let mut transitions = Vec::with_capacity(ghost_object_ids.len());
        for object_id in ghost_object_ids {
            let status = self.ghost_shroud_status_for_link(object_id, local_player);
            let capture = self
                .partition_manager()
                .object_ghost_needs_capture(object_id, local_player, status)
                .then(|| crate::object::w3d_ghost_object::capture_w3d_ghost_snapshot(object_id))
                .flatten();
            transitions.push((object_id, status, capture));
        }
        let __w3d_ghosts = crate::object::the_w3d_ghost_object_manager();
            if let Ok(mut manager) = __w3d_ghosts.write() {
            for (object_id, status, capture) in &transitions {
                self.partition_manager_mut().apply_object_ghost_shroud_status(
                    *object_id,
                    local_player,
                    *status,
                    capture.as_ref(),
                    &mut manager,
                );
            }
        }

        Ok(())
    }

    /// C++ `GameClient::update` → `TheGhostObjectManager->updateOrphanedObjects`.
    /// Re-evaluates parentless ghosts against current cell shroud and drops
    /// modules that no longer hold any snapshot.
    pub fn update_orphaned_w3d_ghosts(&mut self) {
        let __w3d_ghosts_r = crate::object::the_w3d_ghost_object_manager();
        let local_player = __w3d_ghosts_r
            .read()
            .ok()
            .map(|manager| manager.local_player_index())
            .unwrap_or(0);
        let __w3d_ghosts = crate::object::the_w3d_ghost_object_manager();
        let Ok(mut manager) = __w3d_ghosts.write() else {
            return;
        };
        let statuses: Vec<(
            crate::object::w3d_ghost_object::W3DGhostSceneId,
            crate::common::ObjectShroudStatus,
        )> = self
            .partition_manager()
            .orphan_ghost_scene_ids()
            .into_iter()
            .map(|scene_id| {
                (
                    scene_id,
                    Self::ghost_shroud_status_at(
                        self.partition_manager().orphan_ghost_frozen_position(scene_id),
                        local_player,
                    ),
                )
            })
            .collect();
        self.partition_manager_mut().update_orphaned_ghosts(
            local_player,
            |scene_id| {
                statuses
                    .iter()
                    .find(|(id, _)| *id == scene_id)
                    .map(|(_, status)| *status)
                    .unwrap_or(crate::common::ObjectShroudStatus::Fogged)
            },
            &mut manager,
        );
    }

    fn ghost_shroud_status_for_link(
        &self,
        object_id: ObjectID,
        player_index: usize,
    ) -> crate::common::ObjectShroudStatus {
        if let Some(object) = self.objects.get(&object_id) {
            if let Ok(object) = object.read() {
                return object.get_shrouded_status_with_partition(
                    player_index as i32,
                    &*self.partition_manager(),
                );
            }
        }
        Self::ghost_shroud_status_at(
            self.partition_manager().ghost_frozen_position(object_id),
            player_index,
        )
    }

    /// Cell shroud at a ghost's frozen pose (W3DGhostObject::getShroudStatus).
    fn ghost_shroud_status_at(
        position: Option<Coord3D>,
        player_index: usize,
    ) -> crate::common::ObjectShroudStatus {
        let Some(position) = position else {
            return crate::common::ObjectShroudStatus::Fogged;
        };
        use crate::system::shroud_manager::{ShroudState, get_shroud_manager};
        let shroud_manager = get_shroud_manager();
        let Ok(shroud) = shroud_manager.lock() else {
            return crate::common::ObjectShroudStatus::Fogged;
        };
        match shroud.get_shroud_state(player_index as u32, &position) {
            ShroudState::Visible => crate::common::ObjectShroudStatus::Clear,
            ShroudState::Explored => crate::common::ObjectShroudStatus::Fogged,
            ShroudState::Hidden => crate::common::ObjectShroudStatus::Shrouded,
        }
    }

    /// Phase 8: Evaluate mission scripts
    ///
    /// ## C++ Reference: ScriptEngine::update()
    ///
    /// Runs mission scripting system:
    /// - Evaluate script conditions
    /// - Execute actions if conditions met
    /// - Check victory/defeat conditions
    /// - Track script completion
    pub fn evaluate_scripts(&mut self) -> Result<(), GameLogicError> {
        trace!("GameLogic::evaluate_scripts()");

        if let Ok(engine_guard) = self.script_engine_slot().read()
            && let Some(engine) = engine_guard.as_ref()
        {
            let context = generals_sim::scripting::context::ScriptContext::at_frame(self.frame);
            if let Err(error) = engine.update_with_driver(context, &mut CoreBoundaryScriptDriver(self)) {
                warn!("ScriptEngine::update failed: {error}");
            }
        }

        Ok(())
    }

    /// Check whether simulation time is frozen (script freeze or tactical freeze).
    ///
    /// ## C++ Reference: GameLogic.cpp lines 3603-3617
    ///
    /// C++ checks `TheTacticalView->isTimeFrozen()`,
    /// `TheScriptEngine->isTimeFrozenDebug()`, and
    /// `TheScriptEngine->isTimeFrozenScript()`. When any of these are true,
    /// `update()` returns early — unless the shared message stream holds a
    /// pending MSG_CLEAR_GAME_DATA (C++ GameLogic.cpp:3606-3613), in which
    /// case `update()` clears the script freeze term and falls through to
    /// the full update. This predicate only reports the freeze state.
    fn is_time_frozen(
        &self,
        camera: Option<crate::helpers::CameraTimeObservation>,
        script_engine: Option<&crate::scripting::engine::ScriptEngine>,
    ) -> bool {
        if camera.is_some_and(crate::helpers::CameraTimeObservation::freezes_time) {
            return true;
        }
        if let Some(engine) = script_engine {
            return engine.is_time_frozen();
        }
        self.script_engine_slot()
            .read()
            .ok()
            .and_then(|guard| guard.as_ref().map(|engine| engine.is_time_frozen()))
            .unwrap_or(false)
    }

    /// Update the terrain logic system.
    ///
    /// ## C++ Reference: GameLogic.cpp lines 3619-3623
    ///
    /// C++: `TheTerrainLogic->UPDATE();`
    ///
    /// Terrain updates include bridge damage state transitions and dynamic
    /// water table changes. This runs after the early scripting phase so that
    /// script-triggered bridge damage is reflected before object updates.
    fn update_terrain(&self) -> Result<(), GameLogicError> {
        trace!("GameLogic::update_terrain()");

        if let Some(owner) = self.pathfinding_owner.as_ref() {
            self.update_owned_terrain(owner);
        } else if let Ok(mut terrain) = crate::terrain::get_terrain_logic().write() {
            terrain.update();
        }

        Ok(())
    }

    fn update_owned_terrain(&self, owner: &crate::system::engine_stores::EngineStores) {
        use crate::terrain_bridge::BridgeDamage;

        let terrain = owner.services().terrain();
        let pathfinder = owner.ai().read().ok().and_then(|ai| ai.pathfinder());
        let mut visited = 0;
        let mut next = |terrain: &mut crate::terrain::TerrainLogic| {
            terrain.next_owned_bridge_damage(&mut visited, |id| self.objects.get(&id))
        };
        let mut effect = terrain.write().ok().and_then(|mut terrain| {
            terrain.update_owned_water(pathfinder.as_ref(), owner.services(), self.frame);
            next(&mut terrain)
        });
        while let Some((damage, bridge)) = effect {
            let repaired = matches!(damage, BridgeDamage::Reopened);
            if let Ok(terrain) = terrain.read()
                && let Some(mut pathfinder) = pathfinder.as_ref().and_then(|owner| owner.write().ok())
            {
                pathfinder.change_terrain_bridge_state(&bridge, &terrain, repaired);
            }
            if matches!(damage, BridgeDamage::Collapsed) {
                for actor in self.all_objects.iter().filter_map(|id| self.objects.get(id)) {
                    crate::terrain_bridge::splat_unit(&bridge, actor);
                }
            }
            effect = terrain.write().ok().and_then(|mut terrain| next(&mut terrain));
        }
    }

    /// Update the production/build system.
    ///
    /// ## C++ Reference: GameLogic.cpp lines 3747-3750
    ///
    /// C++: `TheBuildAssistant->UPDATE();`
    ///
    /// Production updates run after AI so build orders issued by AI this frame
    /// are immediately reflected in production queues. The BuildAssistant
    /// manages structure placement validation and dozer assignment.
    fn update_production(&self, frame: UnsignedInt) -> Result<(), GameLogicError> {
        trace!("GameLogic::update_production(frame={})", frame);

        // The BuildAssistant singleton lives in the game_engine common crate.
        // get_build_assistant() returns Option<MutexGuard<BuildAssistant>>.
        if let Some(mut build_assistant) =
            game_engine::common::system::build_assistant::get_build_assistant()
        {
            build_assistant.update(frame);
        }

        Ok(())
    }

    /// Update the weapon store (process delayed damage).
    ///
    /// ## C++ Reference: GameLogic.cpp line 3767
    ///
    /// C++: `TheWeaponStore->UPDATE();`
    ///
    /// The weapon store processes delayed damage entries whose trigger frame
    /// has arrived. This runs after death cleanup so we don't apply damage to
    /// objects that are already being destroyed.
    fn update_weapon_store(&self) -> Result<(), GameLogicError> {
        trace!("GameLogic::update_weapon_store()");

        if let Err(e) = (|| {
            let due =
                crate::weapon::with_weapon_store_mut(|store| store.take_due_delayed_damage())?;
            for info in due {
                crate::weapon::WeaponStore::apply_delayed_damage(info)?;
            }
            Ok::<(), crate::GameLogicError>(())
        })() {
            // "System not initialized" means the weapon store hasn't been loaded
            // yet (e.g. before map load). Silently skip in that case.
            let err_str = e.to_string();
            if err_str.contains("not initialized") {
                trace!("Weapon store not initialized; skipping update");
            } else {
                warn!("Weapon store update failed: {}", err_str);
            }
        }

        Ok(())
    }

    /// C++ `GameLogic::getCRC`. `Recalc` rebuilds; otherwise return cached `m_CRC`.
    pub fn get_crc(&self, mode: CrcMode) -> UnsignedInt {
        if mode != CrcMode::Recalc {
            return self.crc_cache;
        }
        self.compute_crc()
    }

    /// Compute CRC of game state for lockstep synchronization.
    /// Matches C++ GameLogic::getCRC(CRC_RECALC) at GameLogic.cpp:3988.
    fn compute_crc(&self) -> UnsignedInt {
        use crate::common::Snapshot;
        use crate::helpers::get_game_logic_random_seed_crc;

        let mut xfer = XferCRC::new();
        let _ = xfer.open("lightCRC");

        let mut marker = "MARKER:Objects".to_string();
        let _ = xfer.xfer_ascii_string(&mut marker);
        // C++ walks `m_objList` (insertion / next-object link), not a sorted map.
        for obj_id in &self.all_objects {
            if let Some(obj_arc) = self.objects.get(obj_id) {
                if let Ok(obj) = obj_arc.read() {
                    Snapshot::crc(&*obj, &mut xfer);
                }
            }
        }

        let mut seed = get_game_logic_random_seed_crc();
        let _ = xfer.xfer_unsigned_int(&mut seed);

        let mut marker = "MARKER:ThePartitionManager".to_string();
        let _ = xfer.xfer_ascii_string(&mut marker);
        self.partition_manager().host_crc_into(&mut xfer);

        let mut marker = "MARKER:ThePlayerList".to_string();
        let _ = xfer.xfer_ascii_string(&mut marker);
        let __player_list_arc = player_list();
        if let Ok(list) = __player_list_arc.read() {
            let mut count = list.get_player_count() as i32;
            let _ = xfer.xfer_int(&mut count);
            for player_arc in list.iter() {
                if let Ok(player) = player_arc.read() {
                    let _ = player.write_crc(&mut xfer);
                }
            }
        }

        let mut marker = "MARKER:TheAI".to_string();
        let _ = xfer.xfer_ascii_string(&mut marker);
        let ai_store = crate::ai::the_ai();
        if let Ok(ai) = ai_store.read() {
            if let Some(pathfinder) = ai.pathfinder() {
                if let Ok(pathfinder) = pathfinder.read() {
                    pathfinder.crc_pathfinder(&mut xfer);
                }
            }
            let mut ai_marker = "MARKER:TAiData".to_string();
            let _ = xfer.xfer_ascii_string(&mut ai_marker);
            crate::common::Snapshot::crc(ai.get_ai_data(), &mut xfer);
        }

        let _ = xfer.close();
        xfer.get_crc()
    }

    /// Update victory conditions.
    ///
    /// ## C++ Reference: GameLogic.cpp line 3769, VictoryConditions.cpp update()
    ///
    /// C++: `TheVictoryConditions->UPDATE();`
    ///
    /// Each frame, checks all players for elimination conditions (no units, no
    /// buildings, or both) based on the multiplayer victory flags. Newly-defeated
    /// players are marked and their map is revealed. Also detects when only a
    /// single alliance remains (victory condition).
    ///
    /// Network-specific behavior (TheRecorder->isMultiplayer(), GameSlot,
    /// PopulateInGameDiplomacyPopup) is intentionally deferred per AGENTS.md.
    fn update_victory_conditions(&mut self) {
        trace!("GameLogic::update_victory_conditions()");

        // C++ skips evaluation before frame 2 (TheGameLogic->getFrame() > 1)
        if self.frame <= 1 {
            return;
        }

        let __player_list_arc = player_list();
        let player_list = match __player_list_arc.read() {
            Ok(pl) => pl,
            Err(_) => return,
        };

        // Use the same elimination flags as C++ default:
        //   VICTORY_NOBUILDINGS | VICTORY_NOUNITS
        let flags = crate::system::victory_conditions::VictoryType::default();
        let no_units = flags.requires_units();
        let no_buildings = flags.requires_buildings();

        let mut newly_defeated_indices: Vec<(
            PlayerIndex,
            std::sync::Arc<std::sync::RwLock<Player>>,
        )> = Vec::new();

        // Phase 1: Scan for newly-defeated players (C++ lines 163-199)
        for player_arc in player_list.iter() {
            let Ok(player) = player_arc.read() else {
                continue;
            };
            let player_index = player.get_player_index();
            if player_index < 0 {
                continue;
            }

            // Skip civilian and observer players (C++ cachePlayerPtrs filter)
            if player.is_player_observer() {
                continue;
            }

            let is_defeated = match (no_units, no_buildings) {
                (true, true) => !player.has_any_objects(),
                (true, false) => !player.has_any_units(),
                (false, true) => !player.has_any_buildings_counts_for_victory(),
                (false, false) => false,
            };

            if is_defeated && !player.is_defeated() {
                newly_defeated_indices.push((player_index, std::sync::Arc::clone(player_arc)));
            }
        }

        // Release the read lock before acquiring write locks
        drop(player_list);

        // Phase 2: Handle newly-defeated players (C++ VictoryConditions.cpp 166-198)
        for (player_index, player_arc) in &newly_defeated_indices {
            let display_name = player_arc
                .read()
                .ok()
                .map(|player| player.get_player_display_name().clone())
                .unwrap_or_default();

            if let Ok(mut player) = player_arc.write() {
                player.set_defeated(true);
                info!(
                    "VictoryConditions: Player {} has been eliminated",
                    player_index
                );
            }

            if self.frame > 1 {
                if let Ok(mut shroud) = crate::system::shroud_manager::get_shroud_manager().lock() {
                    let _ = shroud.reveal_map_for_player_permanently(*player_index as u32);
                }

                crate::helpers::TheInGameUI::display_message_from(self.owning_world_services().as_ref(), &format!(
                    "GUI:PlayerHasBeenDefeated {}",
                    display_name
                ));

                if let Some(audio) =
                    self.owning_world_services().map(|world| crate::helpers::TheAudio::of(&world))
                {
                    let event = crate::common::audio::AudioEventRts::new("GUIMessageReceived");
                    audio.add_audio_event(&event);
                }
            }

            let leftovers: Vec<ObjectID> = self
                .all_objects
                .iter()
                .copied()
                .filter(|id| {
                    self.objects
                        .get(id)
                        .and_then(|obj| obj.read().ok())
                        .and_then(|guard| {
                            guard.with_controlling_player(|p| p.get_player_index() == *player_index)
                        })
                        .unwrap_or(false)
                })
                .collect();
            for leftover_id in leftovers {
                self.destroy_object(leftover_id);
            }
        }
    }

    /// Check and update disabled statuses on all objects.
    ///
    /// ## C++ Reference: GameLogic.cpp lines 3783-3792
    ///
    /// C++:
    /// ```text
    /// for( Object *obj = m_objList; obj; obj = obj->getNextObject() )
    /// {
    ///     if( obj->isDisabled() )
    ///     {
    ///         obj->checkDisabledStatus();
    ///     }
    /// }
    /// ```
    ///
    /// Timer-based disabled states (e.g., Hacked, EMP, WeaponsetToggle) have
    /// expiration frames. This method checks all disabled objects and
    /// re-enables those whose disable duration has expired. The check runs at
    /// end-of-frame so disabled objects remain inactive for the entire frame.
    fn check_disabled_statuses(&self) {
        trace!("GameLogic::check_disabled_statuses()");

        for obj_id in &self.all_objects {
            if let Some(obj_ref) = self.objects.get(obj_id) {
                if let Ok(mut obj) = obj_ref.write() {
                    if obj.is_disabled() {
                        obj.check_disabled_status();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod empty_world_tick_tests {
    use super::*;
    use crate::object::registry::OBJECT_REGISTRY;

    #[test]
    fn empty_world_update_runs_scripts_terrain_destroy_and_frame_increment() {
        // C++ GameLogic.cpp:3600 / 3622 / 3762 / 3799 — empty m_objList is still
        // a full update: ScriptEngine, TerrainLogic, processDestroyList, m_frame++.
        OBJECT_REGISTRY.clear();
        let mut logic = GameLogic::new();
        assert!(logic.objects.is_empty());
        assert!(OBJECT_REGISTRY.store_is_empty());
        logic
            .update(0, || None)
            .expect("empty world still returns Ok so the host frame loop continues");
        assert!(
            !logic.last_update_was_empty_noop(),
            "must not return Ok before C++ phases"
        );
        assert_eq!(logic.empty_world_tick_count(), 0);
        assert_eq!(
            logic.get_frame(),
            1,
            "empty-world GameLogic::update must still do m_frame++"
        );
    }
}

#[cfg(test)]
mod clear_game_data_freeze_escape_tests {
    use super::*;
    use crate::object::registry::OBJECT_REGISTRY;
    use crate::scripting::engine::{get_script_engine, initialize_script_engine};
    use game_engine::common::message_stream::{GameMessageType, get_message_stream};
    use std::sync::Mutex;

    /// The clear-game check reads the process-global message stream and the
    /// process-global script engine, so these tests serialize against each
    /// other (other suites already mutate both mid-run).
    static STREAM_LOCK: Mutex<()> = Mutex::new(());

    fn drop_pending_clear_game_data() {
        let stream = get_message_stream();
        let mut stream = stream.write().unwrap_or_else(|e| e.into_inner());
        stream.clear_messages();
    }

    fn post_clear_game_data() {
        let stream = get_message_stream();
        let mut stream = stream.write().unwrap_or_else(|e| e.into_inner());
        stream.append_message(GameMessageType::ClearGameData);
    }

    /// Freeze the retained standalone script engine. Camera observations are
    /// supplied explicitly by each synchronous update operation.
    fn freeze_global_script_time() {
        let _ = initialize_script_engine();
        let engine = get_script_engine();
        let mut guard = engine.write().unwrap_or_else(|e| e.into_inner());
        if let Some(engine) = guard.as_mut() {
            engine.do_freeze_time();
        }
    }

    fn global_script_time_frozen() -> bool {
        let engine = get_script_engine();
        let guard = engine.read().unwrap_or_else(|e| e.into_inner());
        guard
            .as_ref()
            .map(|engine| engine.is_time_frozen())
            .unwrap_or(false)
    }

    fn unfreeze_global_script_time() {
        let engine = get_script_engine();
        let mut guard = engine.write().unwrap_or_else(|e| e.into_inner());
        if let Some(engine) = guard.as_mut() {
            engine.do_unfreeze_time();
        }
    }

    /// C++ GameLogic.cpp:3614-3616 — frozen with no pending ClearGameData:
    /// phase-1 scripts ran, but terrain/commands/modules and `m_frame++`
    /// never do.
    #[test]
    fn frozen_without_clear_game_data_returns_early() {
        let _guard = STREAM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        drop_pending_clear_game_data();
        freeze_global_script_time();

        OBJECT_REGISTRY.clear();
        let mut logic = GameLogic::new();
        assert!(
            logic.is_time_frozen(None, None),
            "script freeze must be observable"
        );
        logic
            .update(0, || None)
            .expect("frozen frame still returns Ok");
        assert_eq!(
            logic.get_frame(),
            0,
            "frozen frame must not advance m_frame (C++ GameLogic.cpp:3614-3616)"
        );
        // Restore the shared engine and stream for other suites.
        unfreeze_global_script_time();
        drop_pending_clear_game_data();
    }

    /// C++ GameLogic.cpp:3606-3613 — while frozen, a pending
    /// MSG_CLEAR_GAME_DATA force-unfreezes and falls through to the full
    /// update (the frame advances via the normal guarded increment).
    /// containsMessageOfType only peeks: the message stays queued for Main's
    /// host_consume_clear_game_data dispatch.
    #[test]
    fn frozen_with_pending_clear_game_data_falls_through() {
        let _guard = STREAM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        drop_pending_clear_game_data();
        post_clear_game_data();
        freeze_global_script_time();

        OBJECT_REGISTRY.clear();
        let mut logic = GameLogic::new();
        logic
            .update(0, || None)
            .expect("clear-game escape still returns Ok");

        assert_eq!(
            logic.get_frame(),
            1,
            "clear-game escape must fall through to the full update (m_frame++)"
        );
        assert!(
            !global_script_time_frozen(),
            "force-unfreeze must persist (C++ ScriptEngine::forceUnfreezeTime; Main step.rs:255-259)"
        );
        let stream = get_message_stream();
        let stream = stream.read().unwrap_or_else(|e| e.into_inner());
        assert!(
            stream.contains_message_of_type(&GameMessageType::ClearGameData),
            "containsMessageOfType peeks; Main's dispatch consumes the message"
        );
        drop(stream);
        // Leave the shared stream clean for other suites.
        drop_pending_clear_game_data();
    }
    #[test]
    fn script_phase_error_does_not_block_a_later_tick() {
        let _guard = STREAM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        drop_pending_clear_game_data();
        let scripts = crate::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
        let mut logic = GameLogic::new();
        let error = logic.update_with_script_phase(
            0,
            &scripts,
            &mut |_| Err(GameLogicError::InvalidState("script failed".into())),
            || None,
        );
        assert!(error.is_err());
        logic
            .update_with_script_phase(0, &scripts, &mut |_| Ok(()), || None)
            .expect("a rejected script phase must not leave the world in update");
        assert_eq!(logic.get_frame(), 1);
    }

    #[test]
    fn borrowed_script_phase_uses_receiving_engine_freeze() {
        let _guard = STREAM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        drop_pending_clear_game_data();
        unfreeze_global_script_time();
        let frozen = crate::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
        let peer = crate::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
        frozen.do_freeze_time();
        struct Driver;
        impl crate::scripting::engine::ScriptExecutionDriver for Driver {
            fn after_action(&mut self) -> crate::GameLogicResult<()> { Ok(()) }
        }
        let mut first = GameLogic::new();
        let mut second = GameLogic::new();
        first.update_with_script_driver(0, &frozen, &mut Driver, || None).unwrap();
        assert_eq!(first.get_frame(), 0, "receiving script freeze must stop its world");
        second.update_with_script_driver(0, &peer, &mut Driver, || None).unwrap();
        assert_eq!(second.get_frame(), 1, "a peer engine must not freeze this world");
        assert!(!peer.is_time_frozen());
        freeze_global_script_time();
        second.update_with_script_driver(1, &peer, &mut Driver, || None).unwrap();
        assert_eq!(second.get_frame(), 2, "foreign ambient freeze must not stop the receiving world");
        post_clear_game_data();
        first.update_with_script_driver(0, &frozen, &mut Driver, || None).unwrap();
        assert_eq!(first.get_frame(), 1, "clear-game must resume the receiving world");
        assert!(!frozen.is_time_frozen());
        assert!(global_script_time_frozen(), "clear-game must not unfreeze a foreign engine");
        unfreeze_global_script_time();
        drop_pending_clear_game_data();
    }

    #[test]
    fn receiving_camera_update_observations_are_sampled_once_and_keep_clear_game_escape() {
        use crate::helpers::CameraTimeObservation;
        let _serial = STREAM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        drop_pending_clear_game_data();
        unfreeze_global_script_time();
        let frozen = CameraTimeObservation {
            time_frozen: true,
            movement_finished: false,
        };
        let finished = CameraTimeObservation {
            time_frozen: true,
            movement_finished: true,
        };
        let mut first = GameLogic::new();
        let mut peer = GameLogic::new();
        let mut first_samples = 0;
        let mut peer_samples = 0;
        first
            .update(0, || {
                first_samples += 1;
                Some(frozen)
            })
            .unwrap();
        assert_eq!(first.get_frame(), 0);
        peer.update(0, || {
            peer_samples += 1;
            Some(finished)
        })
        .unwrap();
        assert_eq!(peer.get_frame(), 1);
        assert_eq!(first.get_frame(), 0);
        assert_eq!((first_samples, peer_samples), (1, 1));
        post_clear_game_data();
        first.update(0, || Some(frozen)).unwrap();
        assert_eq!(
            first.get_frame(),
            1,
            "clear-game message bypasses camera freeze, preserving source escape"
        );
        assert!(
            frozen.freezes_time(),
            "clear-game does not overwrite the receiving camera"
        );
        drop_pending_clear_game_data();
    }
}
