/// Narrow object/time input exposed to GameClient for one admitted logic world.
///
/// This deliberately hides `ObjectRegistry`, `Object`, and the script-engine
/// slot: callers receive only the pause/freeze bits and drawable handles needed
/// by the W3D display update. Enumeration preserves the legacy schedule
/// contract exactly: the registry's
/// object-ID-sorted object order is retained, objects whose read lock or
/// drawable link is unavailable are omitted, and region filtering/drawable
/// write locking remain the caller's responsibility.
#[derive(Clone)]
pub struct ClientObjectDrawPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientObjectDrawPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// C++ `TheGameLogic->isGamePaused()` for this exact world only.
    pub fn is_game_paused(&self) -> bool {
        self.stores
            .session_flags()
            .game_paused
            .load(Ordering::Relaxed)
    }

    /// C++ `TheScriptEngine->isTimeFrozenDebug()` for this exact world only.
    /// An empty slot reads false, matching `TheScriptEngine == NULL`.
    pub fn is_time_frozen_debug(&self) -> bool {
        self.stores
            .scripts()
            .engine()
            .read()
            .ok()
            .and_then(|engine| engine.as_ref().map(|engine| engine.is_time_frozen_debug()))
            .unwrap_or(false)
    }

    /// C++ `TheScriptEngine->isTimeFrozenScript()` for this exact world only.
    /// An empty slot reads false, matching `TheScriptEngine == NULL`.
    pub fn is_time_frozen_script(&self) -> bool {
        self.stores
            .scripts()
            .engine()
            .read()
            .ok()
            .and_then(|engine| engine.as_ref().map(|engine| engine.is_time_frozen_script()))
            .unwrap_or(false)
    }

    /// Same empty/nonempty answer as the legacy `OBJECT_REGISTRY.is_empty()` gate.
    pub fn has_objects(&self) -> bool {
        !self.stores.object_registry().is_empty()
    }

    /// Drawable candidates in the same order as `OBJECT_REGISTRY.get_all_objects()`.
    /// Missing object read guards and missing drawable links are skipped here,
    /// exactly as the legacy client draw loop skipped them.
    pub fn drawable_candidates_in_object_order(&self) -> Vec<Arc<RwLock<Drawable>>> {
        self.stores
            .object_registry()
            .get_all_objects()
            .into_iter()
            .filter_map(|object| object.read().ok().and_then(|obj| obj.get_drawable()))
            .collect()
    }
}

/// Narrow object-resolution input exposed to GameClient FX dispatch for one
/// admitted logic world.
///
/// C++ `FXList::doFXObj` receives already-resolved object pointers. Rust's
/// legacy ID-entry compatibility path must reproduce that resolution without
/// asking whichever world is active. The registry lookup below preserves the
/// same authority chain as `TheGameLogic::findObjectByID`: first the world's
/// object-registry store, then only that registry's owning GameLogic.
#[derive(Clone)]
pub struct ClientObjectFxPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientObjectFxPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// Resolve a live object in exactly this world for the object-form FX
    /// compatibility path. Callers still borrow the returned object at the
    /// original callback point; this port only pins world identity.
    pub fn find_object_by_id(&self, id: ObjectID) -> Option<Arc<RwLock<crate::object::Object>>> {
        self.stores.object_registry().get_object(id)
    }

    /// Read the frozen host-FX pose published on exactly this world.
    pub fn host_fx_object_pose(
        &self,
        id: ObjectID,
    ) -> Option<generals_presentation::fx::HostFxObjectPose> {
        self.stores
            .client_visuals()
            .host_fx_poses
            .lock()
            .get(&id)
            .copied()
    }

    /// Raw local-player index used by C++ FXList visibility gates in exactly
    /// this world. The invalid sentinel is preserved; lock failure also fails
    /// closed as `-1` rather than consulting whichever world is active.
    pub fn local_player_index(&self) -> crate::player::PlayerIndex {
        self.stores
            .players()
            .read()
            .ok()
            .map(|players| players.get_local_player_index())
            .unwrap_or(-1)
    }
}

impl generals_presentation::client_ports::ClientObjectFxPosePort for ClientObjectFxPort {
    fn host_fx_object_pose(
        &self,
        id: ObjectID,
    ) -> Option<generals_presentation::fx::HostFxObjectPose> {
        Self::host_fx_object_pose(self, id)
    }

    fn local_player_index(&self) -> crate::player::PlayerIndex {
        Self::local_player_index(self)
    }
}

/// Narrow build-placement resolution exposed to GameClient for one admitted
/// logic world.
///
/// C++ PlaceEventTranslator resolves its builder through the GameLogic of the
/// game receiving the click and resolves construction templates through that
/// same game's ThingFactory namespace. Object/template handles are used only
/// at the translator operation boundary; no process-active world is consulted
/// by this port. Ownerless harnesses retain the legacy fallbacks in GameClient.
#[derive(Clone)]
pub struct ClientPlacementPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientPlacementPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// Resolve the pending builder in exactly this world.
    pub fn find_object_by_id(&self, id: ObjectID) -> Option<Arc<RwLock<crate::object::Object>>> {
        self.stores.object_registry().get_object(id)
    }

    /// Resolve a construction template in exactly this world's template namespace.
    pub fn find_template(
        &self,
        template_name: &str,
    ) -> Option<Arc<dyn crate::common::ThingTemplate>> {
        crate::helpers::TheThingFactory::find_template_in(self.stores.common(), template_name)
    }

    /// Validate a proposed foundation in exactly this world.
    ///
    /// This is the GameClient-facing form of C++ `TheBuildAssistant`'s legality
    /// query: the validator observes the receiving world's terrain, templates,
    /// shroud, partition, objects, and players. Main-owned service worlds have
    /// no Core AI pathfinder slot, so the clear-path probe is absent there by
    /// ownership rather than substituted from another instance.
    pub fn validate_placement(
        &self,
        position: &crate::common::Coord3D,
        template_name: &str,
        angle: f32,
        player_id: ObjectID,
        builder_id: Option<ObjectID>,
    ) -> Result<(), String> {
        crate::object::production::construction::FoundationValidator::new_strict()
            .validate_placement_in_world(
                &self.stores,
                position,
                template_name,
                angle,
                player_id,
                builder_id,
            )
    }
}

/// Narrow command ingress exposed to GameClient message routing for one
/// admitted logic world.
///
/// C++ `CommandXlat` appends translated messages to the command list of the
/// game that received them. Rust keeps queue ownership inside this exact
/// world: GameClient passes plain command values, while the player queue and
/// its locking/ordering remain GameLogic state. Ownerless harnesses retain the
/// legacy active-world fallback at the caller; this port never performs one.
#[derive(Clone)]
pub struct ClientCommandIngressPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientCommandIngressPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// Initialize this world's player queue. Initialization errors are the
    /// owning queue's errors; no foreign queue is consulted as a substitute.
    pub fn initialize_player(&self, player_id: Int) -> Result<(), AsciiString> {
        self.stores
            .logic_managers()
            .command_queue
            .lock()
            .map_err(|_| AsciiString::from("Command queue lock poisoned"))?
            .initialize_player(player_id)
    }

    /// Queue already translated commands in exactly this world. The batch is
    /// applied under one queue lock, preserving the legacy router's contiguous
    /// ordering and stop-at-first-error behavior.
    pub fn queue_player_commands(
        &self,
        commands: Vec<(Int, crate::commands::command_queue::QueuedCommand)>,
    ) -> Result<(), AsciiString> {
        let mut manager = self
            .stores
            .logic_managers()
            .command_queue
            .lock()
            .map_err(|_| AsciiString::from("Command queue lock poisoned"))?;
        for (player_id, command) in commands {
            manager.queue_player_command(player_id, command)?;
        }
        Ok(())
    }

    /// Plain queue counters used by exact-world regression tests. This copies
    /// the owning queue's stats rather than exposing the queue itself.
    #[cfg(feature = "internal")]
    pub fn player_command_stats(
        &self,
        player_id: Int,
    ) -> Option<crate::commands::command_queue::PlayerCommandQueueStats> {
        self.stores
            .logic_managers()
            .command_queue
            .lock()
            .ok()?
            .get_player_stats(player_id)
    }
}

/// Narrow script-action facts and effects exposed to GameClient for one
/// admitted logic world.
///
/// ScriptActions.cpp resolves these inputs through `ThePlayerList`,
/// `TheGameLogic`, and `TheTerrainLogic`. The port keeps only plain IDs,
/// positions, and effect commands across the client boundary; every lookup is
/// pinned to the world captured when this port was created. A missing player,
/// object, waypoint, or manager fails closed rather than asking whichever
/// world is active.
#[derive(Clone)]
pub struct ClientScriptActionPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientScriptActionPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// C++ `ThePlayerList->getLocalPlayer()->getPlayerIndex()` input used by
    /// script-triggered logical audio recipients, resolved in this world only.
    /// The raw roster index is returned, including the legacy invalid sentinel.
    pub fn local_player_index(&self) -> Option<crate::player::PlayerIndex> {
        self.stores
            .players()
            .read()
            .ok()
            .map(|players| players.get_local_player_index())
    }

    /// Queue C++ `ScriptActions::doCameoFlash` for the ControlBar bound to this
    /// exact world. The count is already the even toggle count computed by the
    /// script action.
    pub fn queue_cameo_flash(&self, command_button_name: &str, flash_count: i32) {
        self.stores
            .client_visuals()
            .cameo_flash_requests
            .lock()
            .push((command_button_name.to_string(), flash_count.max(0)));
    }

    /// Centroid input for C++ `MOVE_CAMERA_TO_SELECTION` (dispatched to
    /// `doModCameraMoveToSelection`). C++ iterates selected drawables and
    /// averages their live positions; this port performs the same scan through
    /// the drawables attached to objects in exactly this world's registry.
    pub fn selected_drawable_centroid(&self) -> Option<Coord3D> {
        let mut count = 0usize;
        let mut sum_x = 0.0;
        let mut sum_y = 0.0;
        let mut sum_z = 0.0;
        for object in self.stores.object_registry().get_all_objects() {
            let Ok(object_guard) = object.read() else {
                continue;
            };
            let Some(drawable) = object_guard.get_drawable() else {
                continue;
            };
            let Ok(drawable_guard) = drawable.read() else {
                continue;
            };
            if !drawable_guard.is_selected() {
                continue;
            }
            let pos = drawable_guard.get_position();
            count += 1;
            sum_x += pos.x;
            sum_y += pos.y;
            sum_z += pos.z;
        }
        if count == 0 {
            return None;
        }
        let divisor = count as Real;
        Some(Coord3D::new(
            sum_x / divisor,
            sum_y / divisor,
            sum_z / divisor,
        ))
    }

    /// Clear this world's player selection for the cinematic-input-disable
    /// branch. C++ disables input through `TheInGameUI->deselectAllDrawables`;
    /// this port pins Rust's existing selection-manager realization of that
    /// branch instead of asking the active selection manager.
    pub fn clear_player_selection(&self, player_id: Int) -> bool {
        self.stores
            .selection()
            .write()
            .ok()
            .and_then(|mut manager| {
                manager.get_player_selection(player_id).map(|selection| {
                    selection.clear_selection();
                    true
                })
            })
            .unwrap_or(false)
    }

    /// C++ object resolution plus `Drawable::enableAmbientSound` for
    /// `ScriptActions::doEnableObjectSound`, with the object resolved only in
    /// this world's registry.
    pub fn set_object_script_sound_enabled(&self, id: ObjectID, enabled: Bool) -> bool {
        let Some(object) = self.stores.object_registry().get_object(id) else {
            return false;
        };
        let Ok(object_guard) = object.read() else {
            return false;
        };
        let Some(drawable) = object_guard.get_drawable() else {
            return false;
        };
        let Ok(mut drawable_guard) = drawable.write() else {
            return false;
        };
        drawable_guard.enable_ambient_sound_from_script(enabled);
        true
    }

    /// Waypoint-chain input for the script camera path.
    pub fn waypoint_chain_by_name(&self, start_name: &str, max_points: usize) -> Vec<Coord3D> {
        if start_name.trim().is_empty() {
            return Vec::new();
        }
        let Ok(terrain) = self.stores.terrain().read() else {
            return Vec::new();
        };
        terrain.waypoints().walk_unvisited_links(start_name, max_points)
    }

    /// C++ `TheTerrainLogic->getClosestWaypointOnPath`, resolved in this
    /// world's terrain and returned as a plain position.
    pub fn closest_waypoint_on_path(&self, pos: &Coord3D, label: &str) -> Option<Coord3D> {
        self.stores
            .terrain()
            .read()
            .ok()?
            .waypoints()
            .closest_on_path(pos, label)
            .map(|waypoint| *waypoint.get_location())
    }

    /// C++ `FXList::doFXPos` dispatch for the script spawn-effect
    /// compatibility path, using only the FX manager installed on this world.
    pub fn do_fx_at_position(&self, fx_template: &str, pos: &Coord3D) -> bool {
        let manager = self.stores.fx_list_manager().lock().clone();
        let Some(manager) = manager else {
            return false;
        };
        let fx_id = NameKeyGenerator::name_to_key(fx_template) as FXListId;
        manager.do_fx_pos(fx_id, pos, None);
        true
    }
}

/// Frozen owner inputs consumed by GameClient radius decals (hoisted to
/// `generals_presentation::client_dto`).
pub use generals_presentation::client_dto::PlayerOwnershipFacts;

/// Narrow radius-cursor lookup input exposed to GameClient UI for one admitted
/// logic world.
///
/// Every object/template lookup enters through this world's services. The port
/// returns only IDs, radii, and frozen owner facts; no mutable object or player
/// crosses the client boundary. A missing or expired fact fails closed rather
/// than consulting whichever world is active.
#[derive(Clone)]
pub struct ClientRadiusCursorPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientRadiusCursorPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    fn with_object<R>(
        &self,
        id: ObjectID,
        f: impl FnOnce(&crate::object::Object) -> R,
    ) -> Option<R> {
        self.stores.object_registry().with_object(id, f)
    }

    /// First object ID in this world's selection for the supplied player.
    /// The ordering intentionally mirrors the legacy `get_selection()` reader:
    /// the selection container itself is unordered, so this does not invent a
    /// new ordering while the broader selection migration remains outstanding.
    pub fn first_selected_object(&self, player_id: Int) -> Option<ObjectID> {
        self.stores
            .selection()
            .read()
            .ok()?
            .get_player_selection_ref(player_id)?
            .get_selected_objects()
            .into_iter()
            .next()
    }

    /// C++ `Player::findMostReadyShortcutSpecialPowerOfType` object identity,
    /// resolved entirely inside this world. The existing Rust scan order is
    /// preserved (ascending object ID); the ownership predicate is now the
    /// exact world roster's local-player index rather than the active roster
    /// consulted by `Object::is_locally_controlled`.
    /// Resolve the radius-cursor source object using C++ shortcut-power scan
    /// semantics in exactly this logic world.
    ///
    /// `power_id` remains the template ID stored by the client pending command.
    /// The scan itself, however, follows C++
    /// `Player::findMostReadyShortcutSpecialPowerOfType`: roster prototypes in
    /// Player order, prototype instances in admission order, team members in
    /// linked-list order, and `doFindSpecialPowerSourceObject` filtering. The
    /// first currently-ready (`readyFrame == 0`) object wins immediately;
    /// otherwise the lowest future ready frame wins. Only the returned object
    /// identity crosses into GameClient.
    pub fn most_ready_shortcut_object(&self, power_id: UnsignedInt) -> Option<ObjectID> {
        let power_type = {
            let sp_lock = self.stores.special_power_store();
            let store = sp_lock.read();
            store
                .find_special_power_template_by_id(power_id)
                .map(|template| template.get_special_power_type())
        }?;
        let local_index = self
            .stores
            .players()
            .read()
            .ok()
            .map(|players| players.get_local_player_index())?;
        if local_index < 0 {
            return None;
        }

        let roster = self.stores.player_roster();
        let mut best: Option<(ObjectID, UnsignedInt)> = None;
        let mut found_ready_now = false;
        roster.iterate_player_objects_in_cpp_order(local_index, |id, object| {
            if found_ready_now {
                return;
            }
            if object.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
                || object.test_status(crate::common::ObjectStatusTypes::Sold)
                || object.is_effectively_dead()
            {
                return;
            }
            if !object.has_special_power(power_type) {
                return;
            }
            let mut handle = match object.find_special_power_module_interface(power_type) {
                Some(handle) => handle,
                None => return,
            };
            let mut lease = match handle.access() {
                Ok(lease) => lease,
                Err(_) => return,
            };
            let Some(power) = lease.get_special_power_module_interface_const() else {
                return;
            };
            if power.is_script_only() {
                return;
            }

            // C++ deliberately uses a finite far-future frame for disabled
            // objects instead of querying a cooldown whose owner may be paused.
            let ready_frame = if object.is_disabled() {
                UnsignedInt::MAX - 10
            } else {
                power.get_ready_frame()
            };
            if ready_frame == 0 {
                best = Some((id, ready_frame));
                found_ready_now = true;
            } else if best
                .as_ref()
                .is_none_or(|(_, best_frame)| ready_frame < *best_frame)
            {
                best = Some((id, ready_frame));
            }
        })?;
        best.map(|(id, _)| id)
    }

    /// Frozen owner index/color of exactly this world's object controller.
    pub fn owner_facts(&self, id: ObjectID) -> Option<PlayerOwnershipFacts> {
        let object = self.stores.object_registry().get_object(id)?;
        let guard = object.read().ok()?;
        guard.with_controlling_player(|player| PlayerOwnershipFacts {
            player_index: player.get_player_index(),
            player_color: player.get_player_color(),
        })
    }

    /// Primary-weapon damage radius for exactly this world's object.
    pub fn primary_damage_radius(&self, id: ObjectID) -> Option<Real> {
        self.with_object(id, |object| {
            object
                .get_weapon_in_weapon_slot(generals_sim::weapon::WeaponSlotType::Primary)
                .map(|weapon| weapon.get_primary_damage_radius(id))
        })
        .flatten()
    }

    /// Primary-weapon scatter radius plus target scalar for exactly this world's object.
    pub fn scatter_radius(&self, id: ObjectID) -> Option<Real> {
        self.with_object(id, |object| {
            object
                .get_weapon_in_weapon_slot(generals_sim::weapon::WeaponSlotType::Primary)
                .map(|weapon| weapon.get_scatter_radius() + weapon.get_scatter_target_scalar())
        })
        .flatten()
    }

    /// Primary-weapon continue-attack range for exactly this world's object.
    pub fn continue_attack_range(&self, id: ObjectID) -> Option<Real> {
        self.with_object(id, |object| {
            object
                .get_weapon_in_weapon_slot(generals_sim::weapon::WeaponSlotType::Primary)
                .map(|weapon| weapon.get_continue_attack_range())
        })
        .flatten()
    }

    /// Guard radius for exactly this world's object.
    ///
    /// C++ `AIGuardMachine::getStdGuardRange` computes the value when the UI
    /// asks for it, from the live object and the GameEngine AI that owns that
    /// object. Freezing it at bind time would miss attitude, containment,
    /// weapon-range, and controller changes. Rust therefore keeps this as an
    /// on-demand logic-side query: the exact object supplies its owning world,
    /// whose Core AI performs the existing borrowed-source
    /// vision calculation. No object, AI, or runtime crosses into GameClient.
    ///
    /// Main's native host worlds have no Core `EngineStores` AI. In that case
    /// the port fails closed (`None`) so the host-supplied requested radius —
    /// already computed by the driving host world — remains the fallback.
    /// Ownerless harnesses stay on the legacy ambient wrapper in GameClient.
    pub fn guard_radius(&self, id: ObjectID) -> Option<Real> {
        self.with_object(id, |object| {
            let ai = object.owning_world_services()?.core_ai()?;
            let attitude = object
                .get_ai_update_interface()
                .and_then(|ai| ai.lock().ok().map(|ai| ai.get_attitude()));
            let ai = ai.read().ok()?;
            Some(ai.get_adjusted_vision_range_for_source(
                object,
                crate::ai::vision_factors::OWNER_TYPE
                    | crate::ai::vision_factors::MOOD
                    | crate::ai::vision_factors::GUARD_INNER,
                attitude,
            ))
        })
        .flatten()
    }

    /// Radius-cursor radius from this world's special-power template store.
    pub fn special_power_radius(&self, power_id: UnsignedInt) -> Option<Real> {
        self.stores
            .special_power_store()
            .read()
            .find_special_power_template_by_id(power_id)
            .map(|template| template.get_radius_cursor_radius())
    }
}

impl generals_presentation::client_ports::ClientRadiusCursorQueryPort for ClientRadiusCursorPort {
    fn first_selected_object(&self, player_id: Int) -> Option<ObjectID> {
        Self::first_selected_object(self, player_id)
    }

    fn most_ready_shortcut_object(&self, power_id: UnsignedInt) -> Option<ObjectID> {
        Self::most_ready_shortcut_object(self, power_id)
    }

    fn owner_facts(&self, id: ObjectID) -> Option<PlayerOwnershipFacts> {
        Self::owner_facts(self, id)
    }

    fn primary_damage_radius(&self, id: ObjectID) -> Option<Real> {
        Self::primary_damage_radius(self, id)
    }

    fn scatter_radius(&self, id: ObjectID) -> Option<Real> {
        Self::scatter_radius(self, id)
    }

    fn continue_attack_range(&self, id: ObjectID) -> Option<Real> {
        Self::continue_attack_range(self, id)
    }

    fn guard_radius(&self, id: ObjectID) -> Option<Real> {
        Self::guard_radius(self, id)
    }

    fn special_power_radius(&self, power_id: UnsignedInt) -> Option<Real> {
        Self::special_power_radius(self, power_id)
    }
}

pub(crate) fn script_is_game_ending_in(
    stores: &crate::system::engine_stores::WorldServices,
) -> bool {
    stores
        .scripts()
        .engine()
        .read()
        .ok()
        .and_then(|slot| slot.as_ref().map(|engine| engine.is_game_ending()))
        .unwrap_or(false)
}

pub(crate) fn script_is_time_frozen_debug_in(
    stores: &crate::system::engine_stores::WorldServices,
) -> bool {
    stores
        .scripts()
        .engine()
        .read()
        .ok()
        .and_then(|slot| slot.as_ref().map(|engine| engine.is_time_frozen_debug()))
        .unwrap_or(false)
}

pub(crate) fn script_is_time_frozen_script_in(
    stores: &crate::system::engine_stores::WorldServices,
) -> bool {
    stores
        .scripts()
        .engine()
        .read()
        .ok()
        .and_then(|slot| slot.as_ref().map(|engine| engine.is_time_frozen_script()))
        .unwrap_or(false)
}

pub(crate) fn script_is_time_frozen_in(
    stores: &crate::system::engine_stores::WorldServices,
) -> bool {
    stores
        .scripts()
        .engine()
        .read()
        .ok()
        .and_then(|slot| slot.as_ref().map(|engine| engine.is_time_frozen()))
        .unwrap_or(false)
}

pub(crate) fn script_global_difficulty_in(
    stores: &crate::system::engine_stores::WorldServices,
) -> Int {
    stores
        .scripts()
        .engine()
        .read()
        .ok()
        .and_then(|slot| slot.as_ref().map(|engine| engine.get_global_difficulty() as Int))
        .unwrap_or_else(|| {
            stores
                .session_flags()
                .global_difficulty
                .load(Ordering::Relaxed)
        })
}

impl generals_presentation::client_ports::ClientPlacementQueryPort for ClientPlacementPort {
    fn validate_placement(
        &self,
        position: &Coord3D,
        template_name: &str,
        angle: f32,
        player_id: ObjectID,
        builder_id: Option<ObjectID>,
    ) -> Result<(), String> {
        Self::validate_placement(self, position, template_name, angle, player_id, builder_id)
    }
}

impl generals_presentation::client_ports::ClientScriptStatePort for ClientObjectDrawPort {
    fn is_game_ending(&self) -> bool {
        script_is_game_ending_in(&self.stores)
    }

    fn is_time_frozen_debug(&self) -> bool {
        Self::is_time_frozen_debug(self)
    }

    fn is_time_frozen_script(&self) -> bool {
        Self::is_time_frozen_script(self)
    }

    fn is_time_frozen(&self) -> bool {
        script_is_time_frozen_in(&self.stores)
    }

    fn get_global_difficulty(&self) -> Int {
        script_global_difficulty_in(&self.stores)
    }
}

impl generals_presentation::client_ports::ClientScriptStatePort for ClientScriptActionPort {
    fn is_game_ending(&self) -> bool {
        script_is_game_ending_in(&self.stores)
    }

    fn is_time_frozen_debug(&self) -> bool {
        script_is_time_frozen_debug_in(&self.stores)
    }

    fn is_time_frozen_script(&self) -> bool {
        script_is_time_frozen_script_in(&self.stores)
    }

    fn is_time_frozen(&self) -> bool {
        script_is_time_frozen_in(&self.stores)
    }

    fn get_global_difficulty(&self) -> Int {
        script_global_difficulty_in(&self.stores)
    }
}
