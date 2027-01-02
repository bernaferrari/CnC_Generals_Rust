

/// Narrow build-placement resolution exposed to GameClient for one admitted
/// logic world.
///
/// C++ PlaceEventTranslator resolves its builder through the GameLogic of the
/// game receiving the click and resolves construction templates through that
/// same game's ThingFactory namespace. Object/template handles are used only
/// at the translator operation boundary; no process-active world is consulted
/// by this port. Ownerless harnesses retain the legacy fallbacks in GameClient.
#[derive(Clone)]
pub(crate) struct ClientPlacementPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientPlacementPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// Validate a proposed foundation in exactly this world.
    ///
    /// This is the GameClient-facing form of C++ `TheBuildAssistant`'s legality
    /// query: the validator observes the receiving world's terrain, templates,
    /// shroud, partition, objects, and players. Main-owned service worlds have
    /// no Core AI pathfinder slot, so the clear-path probe is absent there by
    /// ownership rather than substituted from another instance.
    pub(crate) fn validate_placement(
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

    /// Plain queue counters used by exact-world regression tests. This copies
    /// the owning queue's stats rather than exposing the queue itself.
    #[cfg(feature = "internal")]
    pub(crate) fn player_command_stats(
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
}

/// Frozen owner inputs consumed by GameClient radius decals (hoisted to
/// `generals_presentation::client_dto`).
pub(crate) use generals_presentation::client_dto::PlayerOwnershipFacts;

/// Narrow radius-cursor lookup input exposed to GameClient UI for one admitted
/// logic world.
///
/// Every object/template lookup enters through this world's services. The port
/// returns only IDs, radii, and frozen owner facts; no mutable object or player
/// crosses the client boundary. A missing or expired fact fails closed rather
/// than consulting whichever world is active.
#[derive(Clone)]
pub(crate) struct ClientRadiusCursorPort {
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
    pub(crate) fn first_selected_object(&self, player_id: Int) -> Option<ObjectID> {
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
    pub(crate) fn most_ready_shortcut_object(&self, power_id: UnsignedInt) -> Option<ObjectID> {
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
            let lease = match handle.access() {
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
    pub(crate) fn owner_facts(&self, id: ObjectID) -> Option<PlayerOwnershipFacts> {
        let object = self.stores.object_registry().get_object(id)?;
        let guard = object.read().ok()?;
        guard.with_controlling_player(|player| PlayerOwnershipFacts {
            player_index: player.get_player_index(),
            player_color: player.get_player_color(),
        })
    }

    /// Primary-weapon damage radius for exactly this world's object.
    pub(crate) fn primary_damage_radius(&self, id: ObjectID) -> Option<Real> {
        self.with_object(id, |object| {
            object
                .get_weapon_in_weapon_slot(generals_sim::weapon::WeaponSlotType::Primary)
                .map(|weapon| weapon.get_primary_damage_radius(id))
        })
        .flatten()
    }

    /// Primary-weapon scatter radius plus target scalar for exactly this world's object.
    pub(crate) fn scatter_radius(&self, id: ObjectID) -> Option<Real> {
        self.with_object(id, |object| {
            object
                .get_weapon_in_weapon_slot(generals_sim::weapon::WeaponSlotType::Primary)
                .map(|weapon| weapon.get_scatter_radius() + weapon.get_scatter_target_scalar())
        })
        .flatten()
    }

    /// Primary-weapon continue-attack range for exactly this world's object.
    pub(crate) fn continue_attack_range(&self, id: ObjectID) -> Option<Real> {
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
    pub(crate) fn guard_radius(&self, id: ObjectID) -> Option<Real> {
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
    pub(crate) fn special_power_radius(&self, power_id: UnsignedInt) -> Option<Real> {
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
