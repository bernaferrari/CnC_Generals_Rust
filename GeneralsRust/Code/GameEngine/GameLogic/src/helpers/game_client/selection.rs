/// Plain result of a C++ matching-unit enumeration in one logic world.
///
/// `has_local_seed` distinguishes C++'s `-1` result (no locally controlled
/// selected object usable as a template seed) from a real zero-match pass.
/// Only IDs and booleans cross into GameClient; template identity and object
/// facts remain inside the owning world.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientMatchingUnits {
    pub has_local_seed: bool,
    pub object_ids: Vec<ObjectID>,
}

/// Frozen selection-candidate facts for one object in one admitted logic world.
///
/// C++ selection enumerates drawables and immediately reads their backing
/// objects (`SelectionXlat.cpp:104-189` and `453-516`; `InGameUI.cpp:95-140`
/// and `4671-4745`). Rust keeps the
/// object inside the logic world and crosses only the plain values those UI
/// branches consume. `locally_controlled` and `hidden_for_player` are evaluated
/// for the explicit player supplied by the receiving UI; no active player list,
/// object handle, drawable handle, or template handle is consulted or exposed.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientSelectionObjectFact {
    pub object_id: ObjectID,
    pub position: Coord3D,
    pub template_name: String,
    pub controlling_player_id: Option<Int>,
    pub locally_controlled: bool,
    pub selectable: bool,
    pub kind_selectable: bool,
    pub force_attackable: bool,
    pub always_selectable: bool,
    pub mine: bool,
    pub shrubbery: bool,
    pub infantry: bool,
    pub vehicle: bool,
    pub aircraft: bool,
    pub structure: bool,
    pub crate_object: bool,
    pub garrisonable: bool,
    pub destroyed: bool,
    pub effectively_dead: bool,
    pub unselectable: bool,
    pub masked: bool,
    pub hidden_for_player: bool,
    pub mobile: bool,
    pub contained: bool,
    pub no_select: bool,
    pub dozer: bool,
    pub mass_selectable: bool,
    pub off_map: bool,
    /// C++ `OBJECT_STATUS_IS_CARBOMB` for the `similarUnitSelection` override.
    pub car_bomb: bool,
}

/// Plain target chosen by select-next/previous cycling in one logic world.
///
/// Only the object ID and frozen position cross into GameClient. The object,
/// selection object, player, and drawable remain inside the owning world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientSelectionCycleTarget {
    pub object_id: ObjectID,
    pub position: Coord3D,
}

/// Semantic voice command input for one exact logic world.
///
/// GameClient owns `GameMessageType`; GameLogic must not depend on that client
/// type. These variants preserve the branches already present in the Rust port
/// of C++ `pickAndPlayUnitVoiceResponse` (`CommandXlat.cpp:271-731`). Only
/// strings and object IDs cross back into GameClient.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientVoiceCommand {
    Supply,
    Select,
    Unload,
    Repair,
    CombatDrop,
    Enter,
    Move,
    Salvage,
    Build,
    ForceAttackGround,
    Attack,
    Guard,
    HackInternet,
    SwitchWeapons(u32),
    SpecialPower,
    Unsupported,
}

/// Narrow selection-state operations exposed to GameClient UI for one admitted
/// logic world.
///
/// The selection manager itself is already match-owned. This port pins access to
/// that exact manager instead of resolving whichever world is active at the UI
/// call site. Only object IDs and control-group values cross the boundary; no
/// object, player, roster, or selection object is lent to GameClient. Missing
/// player selections and poisoned compatibility locks fail closed, just as the
/// legacy call sites did when they could not acquire the manager.
#[derive(Clone)]
pub struct ClientSelectionPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientSelectionPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// Selected object IDs for one player in this world. The legacy container
    /// is unordered, so this intentionally does not invent an ordering.
    pub fn selected_objects(&self, player_id: Int) -> Option<Vec<ObjectID>> {
        Some(
            self.stores
                .selection()
                .read()
                .ok()?
                .get_player_selection_ref(player_id)?
                .get_selected_objects(),
        )
    }

    /// Initialize one player's selection state in this world's manager. This
    /// preserves the legacy lazy initialization point without consulting any
    /// process-active selection manager.
    pub fn initialize_player(&self, player_id: Int) -> Option<()> {
        self.stores
            .selection()
            .write()
            .ok()?
            .initialize_player(player_id);
        Some(())
    }

    /// Apply an ID-list selection mutation in this world's manager.
    pub fn select_objects(
        &self,
        player_id: Int,
        object_ids: Vec<ObjectID>,
        selection_type: crate::commands::selection::SelectionType,
    ) -> Option<bool> {
        Some(
            self.stores
                .selection()
                .write()
                .ok()?
                .get_player_selection(player_id)?
                .select_objects(object_ids, selection_type),
        )
    }

    /// Apply a C++ box-selection mutation in this world's manager. The exact
    /// world object lookup installed on that manager performs the object scan.
    pub fn select_in_region(
        &self,
        player_id: Int,
        region: crate::common::IRegion2D,
        selection_type: crate::commands::selection::SelectionType,
    ) -> Option<bool> {
        Some(
            self.stores
                .selection()
                .write()
                .ok()?
                .get_player_selection(player_id)?
                .select_in_region(region, selection_type, None),
        )
    }

    /// Clear one player's selection in this world's manager.
    pub fn clear_selection(&self, player_id: Int) -> Option<()> {
        self.stores
            .selection()
            .write()
            .ok()?
            .get_player_selection(player_id)?
            .clear_selection();
        Some(())
    }

    /// Create a numbered control group from this world's current selection.
    pub fn create_control_group(&self, player_id: Int, group: usize) -> Option<bool> {
        Some(
            self.stores
                .selection()
                .write()
                .ok()?
                .get_player_selection(player_id)?
                .create_control_group(group),
        )
    }

    /// Select a numbered control group in this world's manager.
    pub fn select_control_group(&self, player_id: Int, group: usize, add: bool) -> Option<bool> {
        Some(
            self.stores
                .selection()
                .write()
                .ok()?
                .get_player_selection(player_id)?
                .select_control_group(group, add),
        )
    }

    /// Read a numbered control group in this world's manager.
    pub fn control_group_objects(&self, player_id: Int, group: usize) -> Option<Vec<ObjectID>> {
        Some(
            self.stores
                .selection()
                .read()
                .ok()?
                .get_player_selection_ref(player_id)?
                .get_control_group_objects(group)
                .to_vec(),
        )
    }

    /// Add one object to a numbered control group in this world's manager.
    /// This preserves the legacy helper's read-modify-write ordering under one
    /// manager lock; only IDs cross the client boundary.
    pub fn add_object_to_control_group(
        &self,
        player_id: Int,
        group: usize,
        object_id: ObjectID,
    ) -> Option<()> {
        let mut manager = self.stores.selection().write().ok()?;
        let selection = manager.get_player_selection(player_id)?;
        let mut objects = selection.get_control_group_objects(group).to_vec();
        if !objects.contains(&object_id) {
            objects.push(object_id);
            selection.set_control_group_objects(group, objects);
        }
        Some(())
    }

    /// C++ `TheGameLogic->getFrame()` for the world captured by this port.
    /// Control-group double-tap timing is per match and must not read whichever
    /// logic world happens to be process-active at the UI boundary.
    pub fn logic_frame(&self) -> UnsignedInt {
        self.stores.logic_frame()
    }

    fn player_handle(
        &self,
        player_id: Int,
    ) -> Option<Arc<RwLock<crate::player::Player>>> {
        if player_id < 0 {
            return None;
        }
        self.stores
            .players()
            .read()
            .ok()?
            .get_player(player_id)
            .cloned()
    }

    /// C++ `Player::processCreateTeamGameMessage` in exactly this world
    /// (`Player.cpp:3629-3648`). Only IDs resolving in this world's registry
    /// are evicted from other squads and appended, in original message order.
    pub fn create_player_hotkey_squad(
        &self,
        player_id: Int,
        group: Int,
        object_ids: &[ObjectID],
    ) -> Option<()> {
        let player = self.player_handle(player_id)?;
        if group < 0 || group as usize >= crate::player::NUM_HOTKEY_SQUADS {
            return Some(());
        }
        let registry = self.stores.object_registry();
        let mut guard = player.write().ok()?;
        // Ensure the C++ target squad exists and is cleared before membership
        // is rebuilt. Passing no object IDs keeps this constructor helper inert
        // apart from that slot initialization/clear.
        guard.process_create_team_game_message(group, &[]);
        for object_id in object_ids.iter().copied() {
            if registry.with_object(object_id, |_| ()).is_none() {
                continue;
            }
            for hotkey in 0..crate::player::NUM_HOTKEY_SQUADS {
                if let Some(squad) = guard.get_hotkey_squad(hotkey as Int) {
                    squad.remove_first_object_id_exact(object_id);
                }
            }
            if let Some(squad) = guard.get_hotkey_squad(group) {
                squad.push_object_id_exact(object_id);
            }
        }
        Some(())
    }

    /// C++ `Player::processSelectTeamGameMessage` /
    /// `Player::processAddTeamGameMessage` in exactly this world
    /// (`Player.cpp:3654-3703`). Only the operation result presence crosses;
    /// player and squad state remain owned by the receiving logic world.
    pub fn process_player_hotkey_squad_selection(
        &self,
        player_id: Int,
        group: Int,
        add: bool,
    ) -> Option<()> {
        let player = self.player_handle(player_id)?;
        let live_ids = self.player_hotkey_squad_live_objects(player_id, group)?;
        let mut guard = player.write().ok()?;
        if !add {
            guard.set_currently_selected_ai_group(None);
        }
        for object_id in live_ids {
            guard.add_object_to_current_selection(object_id);
        }
        Some(())
    }

    /// Observable object IDs returned by C++ `Squad::getLiveObjects` for one
    /// hotkey squad in exactly this world (`Squad.cpp:83-102`). Missing objects
    /// are pruned from squad membership; present-but-unselectable objects are
    /// retained as membership but omitted from the returned live list.
    pub fn player_hotkey_squad_live_objects(
        &self,
        player_id: Int,
        group: Int,
    ) -> Option<Vec<ObjectID>> {
        let player = self.player_handle(player_id)?;
        let registry = self.stores.object_registry();
        let mut guard = player.write().ok()?;
        let object_ids = guard
            .get_hotkey_squad_const(group)?
            .get_object_ids()
            .clone();
        let mut present_ids = Vec::with_capacity(object_ids.len());
        let mut live_ids = Vec::with_capacity(object_ids.len());
        for object_id in object_ids {
            let Some(selectable) = registry.with_object(object_id, |object| object.is_selectable())
            else {
                continue;
            };
            present_ids.push(object_id);
            if selectable {
                live_ids.push(object_id);
            }
        }
        guard
            .get_hotkey_squad(group)?
            .replace_object_ids_exact(present_ids);
        Some(live_ids)
    }

    /// C++ `SelectionInfo` counts for the current selection in this world.
    pub fn selection_info(
        &self,
        player_id: Int,
    ) -> Option<crate::commands::selection::SelectionInfo> {
        Some(
            self.stores
                .selection()
                .read()
                .ok()?
                .get_player_selection_ref(player_id)?
                .get_selection_info(),
        )
    }

    /// C++ `SelectionInfo` counts for a prospective selection in this world.
    pub fn selection_info_for_new_selection(
        &self,
        player_id: Int,
        newly_selected: &[ObjectID],
    ) -> Option<crate::commands::selection::SelectionInfo> {
        Some(
            self.stores
                .selection()
                .read()
                .ok()?
                .get_player_selection_ref(player_id)?
                .get_selection_info_for_new_selection(newly_selected),
        )
    }

    /// C++ `contextCommandForNewSelection` evaluated against this world's
    /// selection facts. The client supplies only the final ID/position command
    /// availability predicate; no object, drawable, player, or selection object
    /// crosses the boundary.
    pub fn context_command_for_new_selection<E>(
        &self,
        player_id: Int,
        newly_selected: &[ObjectID],
        selection_is_point: bool,
        options: crate::commands::selection::SelectionContextOptions,
        evaluate_context_command: E,
    ) -> Option<bool>
    where
        E: Fn(ObjectID, Coord3D) -> bool,
    {
        Some(
            self.stores
                .selection()
                .read()
                .ok()?
                .get_player_selection_ref(player_id)?
                .context_command_for_new_selection(
                    newly_selected,
                    selection_is_point,
                    options,
                    evaluate_context_command,
                ),
        )
    }

    /// Remove an object from every player's selection in exactly this world.
    /// Used when its drawable is disregarded; object destruction order is not
    /// changed by this client-side visibility cleanup.
    pub fn remove_object_for_all_players(&self, object_id: ObjectID) -> Option<()> {
        let mut manager = self.stores.selection().write().ok()?;
        for player_id in 0..crate::common::MAX_PLAYER_COUNT as Int {
            if let Some(selection) = manager.get_player_selection(player_id) {
                selection.select_objects(
                    vec![object_id],
                    crate::commands::selection::SelectionType::Remove,
                );
            }
        }
        Some(())
    }

    /// C++ `InGameUI::selectNextIdleWorker` (`InGameUI.cpp:5481-5552`) cycles
    /// through the receiving client's idle-worker list order. The list itself is
    /// owned by the UI and crosses only as plain IDs; this port resolves the
    /// current selection, contained-by substitution, position, and replacement
    /// selection entirely in the world that owns this port. Missing players or
    /// stale/missing objects fail closed rather than consulting the active world.
    pub fn select_next_idle_worker(
        &self,
        player_id: Int,
        idle_worker_ids: &[ObjectID],
    ) -> Option<ClientSelectionCycleTarget> {
        let first = *idle_worker_ids.first()?;
        let current = self.selected_ids(player_id)?;
        let worker_id = if current.len() == 1 {
            let selected = current[0];
            idle_worker_ids
                .iter()
                .position(|id| *id == selected)
                .map(|index| idle_worker_ids[(index + 1) % idle_worker_ids.len()])
                .unwrap_or(first)
        } else {
            first
        };

        let registry = self.stores.object_registry();
        let (worker_position, contained_by) = registry.with_object(worker_id, |object| {
            (*object.get_position(), object.get_contained_by())
        })?;
        let target = if let Some(container_id) = contained_by {
            registry
                .with_object(container_id, |container| ClientSelectionCycleTarget {
                    object_id: container_id,
                    position: *container.get_position(),
                })
                .unwrap_or(ClientSelectionCycleTarget {
                    object_id: worker_id,
                    position: worker_position,
                })
        } else {
            ClientSelectionCycleTarget {
                object_id: worker_id,
                position: worker_position,
            }
        };

        self.select_objects(
            player_id,
            vec![target.object_id],
            crate::commands::selection::SelectionType::Replace,
        )?;
        Some(target)
    }

    /// C++ `MSG_META_SELECT_NEXT/PREV_UNIT` (`CommandXlat.cpp:2346-2570`) cycles
    /// mobile, locally controlled, uncontained objects. The existing Rust
    /// compatibility path enumerates the object registry in ObjectID order
    /// rather than the client drawable linked list; this port preserves that
    /// ordering while resolving both roster and selection manager in exactly
    /// this world. Only the chosen ID/position cross into GameClient.
    pub fn select_cycled_unit(
        &self,
        player_id: Int,
        next: bool,
    ) -> Option<ClientSelectionCycleTarget> {
        self.select_cycled_object(player_id, next, false)
    }

    /// C++ `MSG_META_SELECT_NEXT/PREV_WORKER` (`CommandXlat.cpp:2573-2798`)
    /// cycles locally controlled uncontained dozers; previous additionally
    /// requires `isMobile()`. As with unit cycling, ObjectID order is the
    /// existing Rust compatibility ordering, now pinned to exactly this world.
    pub fn select_cycled_worker(
        &self,
        player_id: Int,
        next: bool,
    ) -> Option<ClientSelectionCycleTarget> {
        self.select_cycled_object(player_id, next, true)
    }

    fn select_cycled_object(
        &self,
        player_id: Int,
        next: bool,
        worker: bool,
    ) -> Option<ClientSelectionCycleTarget> {
        let current = self.selected_ids(player_id)?;
        let registry = self.stores.object_registry();
        let mut ids = registry.get_all_object_ids();
        // Preserve OBJECT_REGISTRY::get_all_objects ordering used by the
        // ownerless compatibility implementation.
        ids.sort_unstable();
        let candidates: Vec<ClientSelectionCycleTarget> = ids
            .into_iter()
            .filter_map(|id| {
                registry
                    .with_object(id, |object| {
                        let locally_controlled =
                            object.get_controlling_player_id().map(|owner| owner as Int)
                                == Some(player_id);
                        let eligible = locally_controlled
                            && !object.is_contained()
                            && if worker {
                                object.is_kind_of(KindOf::Dozer) && (next || object.is_mobile())
                            } else {
                                object.is_mobile()
                                    && !object.is_kind_of(KindOf::NoSelect)
                                    && !object.is_effectively_dead()
                            };
                        eligible.then_some(ClientSelectionCycleTarget {
                            object_id: id,
                            position: *object.get_position(),
                        })
                    })
                    .flatten()
            })
            .collect();
        if candidates.is_empty() {
            return None;
        }

        let len = candidates.len();
        let index = current
            .first()
            .and_then(|current_id| {
                candidates
                    .iter()
                    .position(|target| target.object_id == *current_id)
            })
            .map(|index| {
                if next {
                    (index + len - 1) % len
                } else {
                    (index + 1) % len
                }
            })
            .unwrap_or(if next { len - 1 } else { 0 });
        let target = candidates[index];
        let _ = self.select_objects(
            player_id,
            vec![target.object_id],
            crate::commands::selection::SelectionType::Replace,
        )?;
        Some(target)
    }

    /// Position of one object in exactly this world.
    pub fn object_position(&self, object_id: ObjectID) -> Option<Coord3D> {
        self.stores
            .object_registry()
            .with_object(object_id, |object| *object.get_position())
    }

    /// Whether one object in exactly this world is using an airborne locomotor.
    /// Missing objects fail closed to `None`; callers preserve their legacy
    /// non-airborne default explicitly.
    pub fn object_uses_airborne_locomotor(&self, object_id: ObjectID) -> Option<bool> {
        self.stores
            .object_registry()
            .with_object(object_id, |object| object.is_using_airborne_locomotor())
    }

    /// Pending-command prisoner target kinds in exactly this world.
    pub fn object_is_prisoner_target(&self, object_id: ObjectID) -> Option<bool> {
        self.stores
            .object_registry()
            .with_object(object_id, |object| {
                object.is_kind_of(KindOf::CanSurrender)
                    || object.is_kind_of(KindOf::Prison)
                    || object.is_kind_of(KindOf::PowTruck)
            })
    }

    /// C++ pending-context target relationship (`CommandXlat.cpp:1503-1531`)
    /// resolved from the receiving local player to the target object's team in
    /// exactly this world. Team overrides keep precedence through
    /// `Player::get_relationship_with_team`; missing facts fail closed.
    pub fn player_relationship_to_object(
        &self,
        player_id: Int,
        object_id: ObjectID,
    ) -> Option<Relationship> {
        if player_id < 0 {
            return None;
        }
        let (retained, team_id) = self
            .stores
            .object_registry()
            .with_object(object_id, |object| {
                (object.retained_team(), object.get_team_id())
            })?;
        let team = retained.or_else(|| {
            team_id.and_then(|team_id| {
                into_inner_or_recover(
                    self.stores
                        .team_factory()
                        .with_read_without_flushing(|factory| factory.instances().find_by_id(team_id)),
                )
            })
        })?;
        let player = self
            .stores
            .players()
            .read()
            .ok()?
            .get_player(player_id)
            .cloned()?;
        let (Ok(player), Ok(team)) = (player.read(), team.read()) else {
            return None;
        };
        Some(player.get_relationship_with_team(&team))
    }

    /// Validate whether any locally controlled selected object can fire its
    /// weapon at a target object, without lending either object to GameClient.
    ///
    /// C++ `InGameUI::canSelectedObjectsEffectivelyUseWeapon` iterates the
    /// selected drawables and dispatches to
    /// `ActionManager::canFireWeaponAtObject` (`InGameUI.cpp:4584`,
    /// `ActionManager.cpp:1929`). This port performs the object lookup,
    /// ownership filter, and ActionManager evaluation in the owning logic
    /// world. `false` therefore means validation failed; it is not an
    /// absence-of-metadata result. With no locally controlled selected object,
    /// the inherited CommandXlat predicate remains permissive (`true`), just
    /// like the legacy ownerless fallback.
    pub fn pending_fire_weapon_can_target_object(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
        slot: crate::weapon::WeaponSlotType,
    ) -> bool {
        let registry = self.stores.object_registry();
        let Some(target_arc) = registry.get_object(target_id) else {
            return false;
        };
        let Ok(target_guard) = target_arc.read() else {
            return false;
        };

        let mut saw_owned_source = false;
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            saw_owned_source = true;
            if crate::action_manager::ActionManager::can_fire_weapon_at_object(
                &selected_guard,
                &target_guard,
                crate::ai::CommandSourceType::FromPlayer,
                slot,
            ) {
                return true;
            }
        }
        !saw_owned_source
    }

    /// Position form of [`Self::pending_fire_weapon_can_target_object`], for
    /// C++ `ActionManager::canFireWeaponAtLocation` (`InGameUI.cpp:4596`,
    /// `ActionManager.cpp:1910`). Object-in-way lookup is also confined to the
    /// owning registry; a missing object-in-way degrades to `None`, matching
    /// the legacy compatibility path.
    pub fn pending_fire_weapon_can_target_position(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        position: &Coord3D,
        object_in_way_id: Option<ObjectID>,
        slot: crate::weapon::WeaponSlotType,
    ) -> bool {
        let registry = self.stores.object_registry();
        let object_in_way_arc = object_in_way_id.and_then(|id| registry.get_object(id));
        let object_in_way_guard = object_in_way_arc
            .as_ref()
            .and_then(|object| object.read().ok());

        let mut saw_owned_source = false;
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            saw_owned_source = true;
            if crate::action_manager::ActionManager::can_fire_weapon_at_location(
                &selected_guard,
                position,
                crate::ai::CommandSourceType::FromPlayer,
                slot,
                object_in_way_guard.as_deref(),
            ) {
                return true;
            }
        }
        !saw_owned_source
    }

    /// Validate whether any locally controlled selected object can use the
    /// pending special power on a target object.
    ///
    /// C++ `InGameUI::canSelectedObjectsEffectivelyUseSpecialPower` iterates
    /// the selected drawables and dispatches to
    /// `ActionManager::canDoSpecialPowerAtObject` (`InGameUI.cpp:4465`,
    /// `ActionManager.cpp:1558`). The special-power template is read from this
    /// world's store and the object validation is evaluated in this world's
    /// registry. `None` means this world does not have the template metadata,
    /// the documented legacy no-metadata case for which GameClient keeps its
    /// permissive fallback.
    pub fn pending_special_power_can_target_object(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
        power_id: UnsignedInt,
        source_object_id: ObjectID,
        options: UnsignedInt,
    ) -> Option<bool> {
        let template = self
            .stores
            .special_power_store()
            .read()
            .ok()?
            .find_special_power_template_by_id(power_id)?
            .clone();
        let registry = self.stores.object_registry();
        let Some(target_arc) = registry.get_object(target_id) else {
            return Some(false);
        };
        let Ok(target_guard) = target_arc.read() else {
            return Some(false);
        };

        let mut saw_owned_source = false;
        for selected_id in selection {
            if source_object_id != INVALID_ID && *selected_id != source_object_id {
                continue;
            }
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            saw_owned_source = true;
            if crate::action_manager::ActionManager::can_do_special_power_at_object(
                &selected_guard,
                &target_guard,
                crate::ai::CommandSourceType::FromPlayer,
                &template,
                options,
                true,
            ) {
                return Some(true);
            }
        }
        Some(!saw_owned_source)
    }

    /// Position form of [`Self::pending_special_power_can_target_object`], for
    /// C++ `ActionManager::canDoSpecialPowerAtLocation` (`InGameUI.cpp:4477`,
    /// `ActionManager.cpp:1436`). Unlike the ambient compatibility path, the
    /// underwater, shroud, and map-extent queries are evaluated against this
    /// world's own terrain and owning partition manager.
    pub fn pending_special_power_can_target_position(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        position: &Coord3D,
        power_id: UnsignedInt,
        source_object_id: ObjectID,
        object_in_way_id: Option<ObjectID>,
        options: UnsignedInt,
    ) -> Option<bool> {
        let template = self
            .stores
            .special_power_store()
            .read()
            .ok()?
            .find_special_power_template_by_id(power_id)?
            .clone();
        let registry = self.stores.object_registry();
        let object_in_way_arc = object_in_way_id.and_then(|id| registry.get_object(id));
        let object_in_way_guard = object_in_way_arc
            .as_ref()
            .and_then(|object| object.read().ok());
        let Ok(terrain_guard) = self.stores.terrain().read() else {
            return Some(false);
        };
        let partition_arc = registry.owning_partition();
        let partition_guard = partition_arc
            .as_ref()
            .and_then(|partition| partition.read().ok());
        let partition = partition_guard.as_deref();

        let mut saw_owned_source = false;
        for selected_id in selection {
            if source_object_id != INVALID_ID && *selected_id != source_object_id {
                continue;
            }
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            saw_owned_source = true;
            if crate::action_manager::ActionManager::can_do_special_power_at_location_in_world(
                &selected_guard,
                position,
                crate::ai::CommandSourceType::FromPlayer,
                &template,
                object_in_way_guard.as_deref(),
                options,
                true,
                &terrain_guard,
                partition,
            ) {
                return Some(true);
            }
        }
        Some(!saw_owned_source)
    }

    /// Evaluate one object-target action against exactly this world's objects.
    ///
    /// This preserves the shared Rust compatibility shape used by the
    /// CommandXlat context-action translators: resolve the target once, scan
    /// the caller-supplied selection IDs, skip objects that are missing,
    /// unreadable, or not controlled by the supplied local player, and return
    /// on the first successful action predicate. Objects never leave the
    /// logic world; only the boolean result crosses into GameClient.
    fn any_local_object_can_target<F>(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
        mut can_do: F,
    ) -> bool
    where
        F: FnMut(&crate::object::Object, &crate::object::Object) -> bool,
    {
        if selection.is_empty() {
            return false;
        }
        let registry = self.stores.object_registry();
        let Some(target_arc) = registry.get_object(target_id) else {
            return false;
        };
        let Ok(target_guard) = target_arc.read() else {
            return false;
        };

        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            if can_do(&selected_guard, &target_guard) {
                return true;
            }
        }
        false
    }

    /// C++ `InGameUI::canSelectedObjectsDoAction(ACTIONTYPE_ENTER_OBJECT)`
    /// with capacity checking (`InGameUI.cpp:4339`), evaluated in this world.
    pub fn selection_can_enter_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_enter_object_in_world(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
                crate::action_manager::CanEnterType::CheckCapacity,
                &self.stores,
            )
        })
    }

    /// C++ repair validation including the sole-healing-benefactor override
    /// (`InGameUI.cpp:4323-4329`), evaluated in this world.
    pub fn selection_can_repair_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        if selection.is_empty() {
            return false;
        }
        let registry = self.stores.object_registry();
        let Some(target_arc) = registry.get_object(target_id) else {
            return false;
        };
        let Ok(target_guard) = target_arc.read() else {
            return false;
        };
        let current_repairer = target_guard.get_sole_healing_benefactor();

        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            if crate::action_manager::ActionManager::can_repair_object(
                &selected_guard,
                &target_guard,
                crate::ai::CommandSourceType::FromPlayer,
            ) && (current_repairer == INVALID_ID || current_repairer == *selected_id)
            {
                return true;
            }
        }
        false
    }

    /// C++ `ACTIONTYPE_GET_REPAIRED_AT` validation (`InGameUI.cpp:4302`).
    pub fn selection_can_get_repaired_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_get_repaired_at(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    /// C++ `ACTIONTYPE_GET_HEALED_AT` validation plus the heal-contain
    /// exclusion (`InGameUI.cpp:4308-4319`).
    pub fn selection_can_get_healed_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            if !crate::action_manager::ActionManager::can_get_healed_at(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            ) {
                return false;
            }
            if let Some(contain) = target.get_contain() {
                if let Ok(contain_guard) = contain.lock() {
                    if contain_guard.is_heal_contain() {
                        return false;
                    }
                }
            }
            true
        })
    }

    /// C++ `ACTIONTYPE_HIJACK_VEHICLE` validation (`InGameUI.cpp:4345`).
    pub fn selection_can_hijack_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_hijack_vehicle_in_world(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
                &self.stores,
            )
        })
    }

    /// C++ `ACTIONTYPE_SABOTAGE_BUILDING` validation (`InGameUI.cpp:4348`).
    pub fn selection_can_sabotage_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_sabotage_building_in_world(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
                &self.stores,
            )
        })
    }

    /// C++ `ACTIONTYPE_CAPTURE_BUILDING` validation (`InGameUI.cpp:4354`).
    pub fn selection_can_capture_building_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_capture_building(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    /// C++ `ACTIONTYPE_DISABLE_VEHICLE_VIA_HACKING` validation
    /// (`InGameUI.cpp:4357`).
    pub fn selection_can_disable_vehicle_hack_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_disable_vehicle_via_hacking(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
                true,
            )
        })
    }

    /// C++ `ACTIONTYPE_STEAL_CASH_VIA_HACKING` validation
    /// (`InGameUI.cpp:4365`).
    pub fn selection_can_steal_cash_hack_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_steal_cash_via_hacking(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    /// C++ `ACTIONTYPE_DISABLE_BUILDING_VIA_HACKING` validation
    /// (`InGameUI.cpp:4368`).
    pub fn selection_can_disable_building_hack_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_disable_building_via_hacking(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    /// Exact-world crate pickup position. The Rust compatibility rule mirrors
    /// the existing translator behavior: target must be a live non-salvage
    /// crate and at least one locally controlled selected object must be
    /// mobile. Only the frozen target position crosses into GameClient.
    pub fn selection_pickup_crate_position(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> Option<Coord3D> {
        let registry = self.stores.object_registry();
        let target_arc = registry.get_object(target_id)?;
        let target_guard = target_arc.read().ok()?;
        if !target_guard.is_kind_of(KindOf::Crate)
            || target_guard.is_salvage_crate()
            || target_guard.is_effectively_dead()
        {
            return None;
        }

        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            if selected_guard.is_mobile() {
                return Some(*target_guard.get_position());
            }
        }
        None
    }

    /// C++ `canSelectionSalvage` target/position resolution
    /// (`CommandXlat.cpp:116-143`): the target must be a salvage crate and at
    /// least one locally controlled selected object must be a salvager.
    pub fn selection_salvage_position(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> Option<Coord3D> {
        let registry = self.stores.object_registry();
        let target_arc = registry.get_object(target_id)?;
        let target_guard = target_arc.read().ok()?;
        if !target_guard.is_salvage_crate() {
            return None;
        }

        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            if selected_guard.is_kind_of(KindOf::Salvager) {
                return Some(*target_guard.get_position());
            }
        }
        None
    }

    /// C++ `ACTIONTYPE_RESUME_CONSTRUCTION` validation (`InGameUI.cpp:4332`).
    pub fn selection_can_resume_construction_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_resume_construction_of(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    /// C++ `ACTIONTYPE_DOCK_AT` validation (`InGameUI.cpp:4305`).
    pub fn selection_can_dock_at_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_dock_at(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    /// C++ `ACTIONTYPE_CONVERT_OBJECT_TO_CARBOMB` validation
    /// (`InGameUI.cpp:4351`).
    pub fn selection_can_convert_to_carbomb_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_convert_object_to_car_bomb_in_world(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
                &self.stores,
            )
        })
    }

    /// C++ `InGameUI::canSelectedObjectsOverrideSpecialPowerDestination`
    /// (`InGameUI.cpp:4496-4534`, reached from `CommandXlat.cpp:1659`) for the
    /// caller-supplied selection in exactly this world.
    ///
    /// The command path only needs the ANY-selection boolean. Object handles,
    /// behavior modules, and special-power templates remain inside this logic
    /// world; the compatibility caller passes the special-power type as a plain
    /// value, with zero preserving the legacy `SPECIAL_INVALID` wildcard.
    pub fn selection_can_override_special_power_destination(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        special_power_type: u32,
    ) -> bool {
        let registry = self.stores.object_registry();
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
                || selected_guard.is_effectively_dead()
            {
                continue;
            }

            let mut matches_power = special_power_type == 0;
            if !matches_power {
                for mut behavior_arc in selected_guard.get_behavior_modules() {
                    let Ok(behavior_lock) = behavior_arc.access() else {
                        continue;
                    };
                    let Some(sp_module) = behavior_lock.get_special_power_module_interface_const()
                    else {
                        continue;
                    };
                    let Some(template) = sp_module.get_special_power_template_full() else {
                        continue;
                    };
                    if template.get_special_power_type() as u32 == special_power_type {
                        matches_power = true;
                        break;
                    }
                }
            }
            if !matches_power {
                continue;
            }

            for mut behavior_arc in selected_guard.get_behavior_modules() {
                let Ok(mut behavior_lock) = behavior_arc.access() else {
                    continue;
                };
                let Some(update) = behavior_lock.get_special_power_update_interface() else {
                    continue;
                };
                if update.does_special_power_have_overridable_destination_active()
                    || update.does_special_power_have_overridable_destination()
                {
                    return true;
                }
            }
        }
        false
    }

    /// C++ object-target attack evaluation for the current selection
    /// (`CommandXlat.cpp:1964-1991` dispatching to
    /// `InGameUI.cpp:4166-4245`, backed by `WeaponSet` eligibility), in exactly
    /// this world.
    ///
    /// This preserves the translator aggregation order: immediate `Possible`
    /// wins, otherwise `PossibleAfterMoving`, otherwise `InvalidShot`, then
    /// `NotPossible`. Missing or unreadable objects are skipped precisely as
    /// the compatibility translator skipped them, but no active-world registry
    /// is consulted for those misses.
    pub fn selection_attack_result(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::{AbleToAttackType, CanAttackResult};

        crate::system::engine_stores::with_world_services(&self.stores, || {
        let registry = self.stores.object_registry();
        let Some(target_arc) = registry.get_object(target_id) else {
            return CanAttackResult::NotPossible;
        };
        let Ok(target_guard) = target_arc.read() else {
            return CanAttackResult::NotPossible;
        };

        let mut saw_invalid_shot = false;
        let mut saw_possible_after_moving = false;
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
                || !selected_guard.is_able_to_attack()
            {
                continue;
            }

            match selected_guard.get_able_to_attack_specific_object(
                AbleToAttackType::NewTarget,
                &target_guard,
                crate::ai::CommandSourceType::FromPlayer,
            ) {
                CanAttackResult::Possible => return CanAttackResult::Possible,
                CanAttackResult::PossibleAfterMoving => saw_possible_after_moving = true,
                CanAttackResult::InvalidShot => saw_invalid_shot = true,
                CanAttackResult::NotPossible => {}
            }
        }

        if saw_possible_after_moving {
            CanAttackResult::PossibleAfterMoving
        } else if saw_invalid_shot {
            CanAttackResult::InvalidShot
        } else {
            CanAttackResult::NotPossible
        }
        })
    }

    fn closest_spawn_slave_id_for_position(
        owner: &crate::object::Object,
        pos: &Coord3D,
    ) -> Option<ObjectID> {
        for module in owner.behavior_modules() {
            let closest = module.with_module(|module| {
                module
                    .get_spawn_control_interface()
                    .and_then(|spawn| spawn.closest_slave_id_for_position([pos.x, pos.y, pos.z]))
            });
            if closest.is_some() {
                return closest;
            }
        }
        None
    }

    fn closest_contained_rider_id_for_position(
        &self,
        owner: &crate::object::Object,
        pos: &Coord3D,
    ) -> Option<ObjectID> {
        let contain = owner.get_contain()?;
        let contain_guard = contain.lock().ok()?;
        let registry = self.stores.object_registry();
        let mut closest = None;
        let mut closest_dist_sq = f32::INFINITY;

        for rider_id in contain_guard.get_contained_objects().iter() {
            let Some(rider_arc) = registry.get_object(*rider_id) else {
                continue;
            };
            let Ok(rider_guard) = rider_arc.read() else {
                continue;
            };
            if rider_guard.is_effectively_dead() {
                continue;
            }
            let rider_pos = rider_guard.get_position();
            let dx = rider_pos.x - pos.x;
            let dy = rider_pos.y - pos.y;
            let dist_sq = dx * dx + dy * dy;
            if dist_sq < closest_dist_sq {
                closest_dist_sq = dist_sq;
                closest = Some(*rider_id);
            }
        }
        closest
    }

    /// C++ `canObjectForceAttack(..., victim, NULL)` object branch
    /// (`CommandXlat.cpp:152-190`) with spawn and closest-rider lookup confined
    /// to this exact object registry.
    fn force_attack_object_result_for_attacker(
        &self,
        attacker: &crate::object::Object,
        target: &crate::object::Object,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::{AbleToAttackType, CanAttackResult};

        let mut result = crate::action_manager::ActionManager::get_can_attack_object(
            attacker,
            target,
            crate::ai::CommandSourceType::FromPlayer,
            AbleToAttackType::NewTargetForced,
        );
        if !attacker.is_kind_of(KindOf::SpawnsAreTheWeapons) {
            return result;
        }

        let target_pos = target.get_position();
        if !matches!(
            result,
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        ) {
            if let Some(slave_id) = Self::closest_spawn_slave_id_for_position(attacker, target_pos)
            {
                if let Some(slave_arc) = self.stores.object_registry().get_object(slave_id) {
                    if let Ok(slave_guard) = slave_arc.read() {
                        result = slave_guard.get_able_to_attack_specific_object(
                            AbleToAttackType::NewTargetForced,
                            target,
                            crate::ai::CommandSourceType::FromPlayer,
                        );
                    }
                }
            }
        } else if let Some(rider_id) =
            self.closest_contained_rider_id_for_position(attacker, target_pos)
        {
            if let Some(rider_arc) = self.stores.object_registry().get_object(rider_id) {
                if let Ok(rider_guard) = rider_arc.read() {
                    let rider_result = rider_guard.get_able_to_attack_specific_object(
                        AbleToAttackType::NewTargetForced,
                        target,
                        crate::ai::CommandSourceType::FromPlayer,
                    );
                    if rider_result != CanAttackResult::NotPossible {
                        return rider_result;
                    }
                }
            }
        }
        result
    }

    /// Force-attack object evaluation for the current selection in exactly
    /// this world. This is the object-target half of C++ `canAnyForceAttack`
    /// (`CommandXlat.cpp:239-267`) using the object branch above.
    pub fn selection_force_attack_object_result(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::CanAttackResult;

        crate::system::engine_stores::with_world_services(&self.stores, || {
        let registry = self.stores.object_registry();
        let Some(target_arc) = registry.get_object(target_id) else {
            return CanAttackResult::NotPossible;
        };
        let Ok(target_guard) = target_arc.read() else {
            return CanAttackResult::NotPossible;
        };

        let mut saw_invalid_shot = false;
        let mut saw_possible_after_moving = false;
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
                || !selected_guard.is_able_to_attack()
            {
                continue;
            }

            match self.force_attack_object_result_for_attacker(&selected_guard, &target_guard) {
                CanAttackResult::Possible => return CanAttackResult::Possible,
                CanAttackResult::PossibleAfterMoving => saw_possible_after_moving = true,
                CanAttackResult::InvalidShot => saw_invalid_shot = true,
                CanAttackResult::NotPossible => {}
            }
        }

        if saw_possible_after_moving {
            CanAttackResult::PossibleAfterMoving
        } else if saw_invalid_shot {
            CanAttackResult::InvalidShot
        } else {
            CanAttackResult::NotPossible
        }
        })
    }

    /// C++ `canObjectForceAttack(..., NULL, pos)` position branch
    /// (`CommandXlat.cpp:202-240`) evaluated with the legacy weapon/contain/spawn
    /// callbacks scoped to this exact world by the caller.
    fn force_attack_position_result_for_attacker(
        &self,
        attacker: &crate::object::Object,
        pos: &Coord3D,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::{AbleToAttackType, CanAttackResult};

        let mut test_attacker = attacker.get_id();
        if attacker.is_kind_of(KindOf::Immobile) || attacker.is_kind_of(KindOf::SpawnsAreTheWeapons)
        {
            if let Some(slave_id) = Self::closest_spawn_slave_id_for_position(attacker, pos) {
                test_attacker = slave_id;
            } else {
                let result = attacker.get_able_to_use_weapon_against_position(
                    AbleToAttackType::NewTarget,
                    pos,
                    crate::ai::CommandSourceType::FromPlayer,
                );
                if result != CanAttackResult::Possible {
                    if let Some(rider_id) =
                        self.closest_contained_rider_id_for_position(attacker, pos)
                    {
                        test_attacker = rider_id;
                    }
                }
            }
        }

        if test_attacker == attacker.get_id() {
            return attacker.get_able_to_use_weapon_against_position(
                AbleToAttackType::NewTarget,
                pos,
                crate::ai::CommandSourceType::FromPlayer,
            );
        }

        self.stores
            .object_registry()
            .with_object(test_attacker, |test_object| {
                test_object.get_able_to_use_weapon_against_position(
                    AbleToAttackType::NewTarget,
                    pos,
                    crate::ai::CommandSourceType::FromPlayer,
                )
            })
            .unwrap_or(CanAttackResult::NotPossible)
    }

    /// Force-attack position evaluation for the current selection in exactly
    /// this world. The position half of C++ `canAnyForceAttack`
    /// (`CommandXlat.cpp:239-267`) still uses legacy weapon eligibility,
    /// containment, and slaver callbacks internally; this port synchronously
    /// scopes those callbacks to the owning world rather than letting them
    /// resolve whichever world is active at the UI boundary. Only the result
    /// enum crosses into GameClient.
    pub fn selection_force_attack_position_result(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        pos: &Coord3D,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::CanAttackResult;

        crate::system::engine_stores::with_world_services(&self.stores, || {
        let registry = self.stores.object_registry();
        let mut saw_invalid_shot = false;
        let mut saw_possible_after_moving = false;
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
                || !selected_guard.is_able_to_attack()
            {
                continue;
            }

            match self.force_attack_position_result_for_attacker(&selected_guard, pos) {
                CanAttackResult::Possible => return CanAttackResult::Possible,
                CanAttackResult::PossibleAfterMoving => saw_possible_after_moving = true,
                CanAttackResult::InvalidShot => saw_invalid_shot = true,
                CanAttackResult::NotPossible => {}
            }
        }

        if saw_possible_after_moving {
            CanAttackResult::PossibleAfterMoving
        } else if saw_invalid_shot {
            CanAttackResult::InvalidShot
        } else {
            CanAttackResult::NotPossible
        }
        })
    }

    /// C++ quick-path mouseover feasibility for the caller-supplied selection,
    /// evaluated against this world's objects and terrain
    /// (`CommandXlat.cpp` move-hint path; `InGameUI` rally/move feasibility).
    /// The receiving shroud snapshot remains a plain client observation; object
    /// AI, locomotor, and cliff resolution never leave this world.
    pub fn selection_has_quick_path_to(
        &self,
        selection: &HashSet<ObjectID>,
        position: &Coord3D,
        local_player: Int,
        shroud_visibility: Option<&generals_sim::shroud::ShroudVisibility>,
    ) -> bool {
        if local_player >= 0 {
            if let Some(shroud) = shroud_visibility {
                if shroud
                    .cell_state(local_player as u32, position)
                    .map(|state| state != generals_sim::shroud::ShroudState::Visible)
                    .unwrap_or(false)
                {
                    return true;
                }
            }
        }

        let registry = self.stores.object_registry();
        let Ok(terrain_guard) = self.stores.terrain().read() else {
            return false;
        };
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            let Some(ai) = selected_guard.get_ai() else {
                continue;
            };
            let Ok(ai_guard) = ai.lock() else {
                continue;
            };
            if ai_guard.is_quick_path_available(position) {
                return true;
            }
            if ai_guard.has_locomotor_for_surface(generals_sim::pathfinding::SURFACE_CLIFF)
                && terrain_guard.is_cliff_cell(position.x, position.y)
            {
                return true;
            }
        }
        false
    }

    /// C++ `ACTIONTYPE_SET_RALLY_POINT` validation (`InGameUI.cpp:4373-4380`):
    /// every selected object must be locally controlled, live, and have
    /// KINDOF_AUTO_RALLYPOINT in exactly this world.
    pub fn selection_can_set_rally_point(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
    ) -> bool {
        if selection.is_empty() {
            return false;
        }
        let registry = self.stores.object_registry();
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                return false;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                return false;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
                || selected_guard.is_effectively_dead()
            {
                return false;
            }
            if !selected_guard.is_kind_of(KindOf::AutoRallypoint) {
                return false;
            }
        }
        true
    }

    /// First supplied object controlled by `player_id` in exactly this world.
    /// The input order is the caller's compatibility order; only the chosen ID
    /// crosses the client boundary.
    pub fn first_locally_controlled_object(
        &self,
        player_id: Int,
        object_ids: &[ObjectID],
    ) -> Option<ObjectID> {
        if player_id < 0 {
            return None;
        }
        let registry = self.stores.object_registry();
        object_ids.iter().copied().find(|id| {
            registry
                .with_object(*id, |object| {
                    object.get_controlling_player_id().map(|owner| owner as Int) == Some(player_id)
                })
                .unwrap_or(false)
        })
    }

    /// Pick the voice event name for the existing Rust branches of C++
    /// `pickAndPlayUnitVoiceResponse` (`CommandXlat.cpp:271-731`) using only
    /// objects admitted to this world. `selection` preserves the caller's
    /// iteration order. Missing objects are skipped, and an empty exact roster
    /// is authoritative rather than a reason to consult the active world.
    ///
    /// The return value is the event-name string plus the object ID that owns
    /// it. Templates, objects, players, upgrades, and audio events remain
    /// inside the logic world/client owner boundary.
    pub fn voice_response_event(
        &self,
        selection: &[ObjectID],
        command: ClientVoiceCommand,
        target_id: Option<ObjectID>,
        waypoint_mode: bool,
        force_move_mode: bool,
        air: bool,
    ) -> Option<(String, ObjectID)> {
        let registry = self.stores.object_registry();
        let mut chosen: Option<(String, ObjectID)> = None;

        for object_id in selection {
            let Some((voice_name, break_after)) = registry.with_object(*object_id, |object| {
                if object.is_kind_of(KindOf::IgnoredInGui) {
                    return None;
                }

                let voice_name = match command {
                    ClientVoiceCommand::Supply => Some("VoiceSupply"),
                    ClientVoiceCommand::Select => Some("VoiceSelect"),
                    ClientVoiceCommand::Unload => Some("VoiceUnload"),
                    ClientVoiceCommand::Repair => Some("VoiceRepair"),
                    ClientVoiceCommand::CombatDrop => Some("VoiceCombatDrop"),
                    ClientVoiceCommand::Enter => Some(if let Some(target_id) = target_id {
                        registry.with_object(target_id, |target| {
                            if target.is_kind_of(KindOf::HealPad) {
                                "VoiceGetHealed"
                            } else if target.is_kind_of(KindOf::Structure) {
                                if object.relationship_to(target) == Relationship::Enemies {
                                    "VoiceEnterHostile"
                                } else {
                                    "VoiceGarrison"
                                }
                            } else if object.relationship_to(target) != Relationship::Allies {
                                "VoiceEnterHostile"
                            } else {
                                "VoiceEnter"
                            }
                        }).unwrap_or("VoiceEnter")
                    } else {
                        "VoiceEnter"
                    }),
                    ClientVoiceCommand::Move | ClientVoiceCommand::Salvage => {
                        if waypoint_mode && object.is_moving() {
                            return None;
                        }
                        if force_move_mode {
                            if let Some(target_id) = target_id {
                                let can_crush = registry
                                    .with_object(target_id, |target| {
                                        object.can_crush_or_squish(
                                            target,
                                            generals_game_domain::primitives::CrushSquishTestType::TestCrushOrSquish,
                                        )
                                    })
                                    .unwrap_or(false);
                                if can_crush {
                                    Some("VoiceCrush")
                                } else if command == ClientVoiceCommand::Salvage {
                                    Some("VoiceSalvage")
                                } else {
                                    Some("VoiceMove")
                                }
                            } else if command == ClientVoiceCommand::Salvage {
                                Some("VoiceSalvage")
                            } else {
                                Some("VoiceMove")
                            }
                        } else if object.is_kind_of(KindOf::Infantry)
                            && object.is_kind_of(KindOf::Dozer)
                            && object.is_kind_of(KindOf::Harvester)
                            && self.object_or_controller_has_worker_shoes(object)
                        {
                            Some("VoiceMoveUpgraded")
                        } else if command == ClientVoiceCommand::Salvage {
                            Some("VoiceSalvage")
                        } else {
                            Some("VoiceMove")
                        }
                    }
                    ClientVoiceCommand::Build => Some("VoiceBuildResponse"),
                    ClientVoiceCommand::ForceAttackGround => {
                        let bombard = object
                            .get_template()
                            .get_per_unit_sound("VoiceBombard")
                            .filter(|event| !event.get_event_name().is_empty());
                        if bombard.is_some() {
                            Some("VoiceBombard")
                        } else if air {
                            Some("VoiceAttackAir")
                        } else {
                            Some("VoiceAttack")
                        }
                    }
                    ClientVoiceCommand::Attack => Some(if air { "VoiceAttackAir" } else { "VoiceAttack" }),
                    ClientVoiceCommand::Guard => Some("VoiceGuard"),
                    ClientVoiceCommand::HackInternet => Some("VoiceHackInternet"),
                    ClientVoiceCommand::SwitchWeapons(0) => Some("VoicePrimaryWeaponMode"),
                    ClientVoiceCommand::SwitchWeapons(1) => Some("VoiceSecondaryWeaponMode"),
                    ClientVoiceCommand::SwitchWeapons(2) => Some("VoiceTertiaryWeaponMode"),
                    ClientVoiceCommand::SpecialPower => Some("VoiceSpecialPower"),
                    ClientVoiceCommand::SwitchWeapons(_) | ClientVoiceCommand::Unsupported => None,
                }?;

                let template = object.get_template();
                let event_name = template
                    .get_per_unit_sound(voice_name)
                    .filter(|event| !event.get_event_name().is_empty())
                    .or_else(|| match voice_name {
                        "VoiceSelect" => Some(template.get_voice_select()),
                        "VoiceMove" => Some(template.get_voice_move()),
                        "VoiceAttack" => Some(template.get_voice_attack()),
                        "VoiceAttackAir" => Some(template.get_voice_attack_air()),
                        "VoiceGuard" => Some(template.get_voice_guard()),
                        "VoiceEnter" | "VoiceEnterHostile" => Some(template.get_voice_enter()),
                        "VoiceGarrison" => Some(template.get_voice_garrison()),
                        _ => None,
                    })
                    .filter(|event| !event.get_event_name().is_empty())
                    .map(|event| event.get_event_name().to_string())
                    .unwrap_or_else(|| voice_name.to_string());

                let break_after = !matches!(
                    command,
                    ClientVoiceCommand::Move | ClientVoiceCommand::Attack
                );
                Some((event_name, break_after))
            }).flatten() else {
                continue;
            };

            chosen = Some((voice_name, *object_id));
            if break_after {
                break;
            }
        }

        chosen.filter(|(event_name, _)| !event_name.is_empty())
    }

    fn object_or_controller_has_worker_shoes(&self, object: &crate::object::Object) -> bool {
        let Some(upgrade) = crate::upgrade::center::with_upgrade_center(|center| {
            center.find_upgrade("Upgrade_GLAWorkerShoes")
        }) else {
            return false;
        };
        if object.has_upgrade(upgrade.as_ref()) {
            return true;
        }
        object.get_controlling_player().is_some_and(|player_arc| {
            player_arc
                .read()
                .ok()
                .is_some_and(|player| player.has_upgrade_complete(upgrade.as_ref()))
        })
    }

    fn selected_ids(&self, player_id: Int) -> Option<Vec<ObjectID>> {
        Some(
            self.stores
                .selection()
                .read()
                .ok()?
                .get_player_selection_ref(player_id)?
                .get_selected_objects(),
        )
    }

    /// Frozen object facts for selection picking/enumeration in exactly this
    /// world. Each object is read only long enough to copy the plain C++
    /// selection facts. `player_id` is the receiving client's local player
    /// input, not an ambient roster observation.
    pub fn selection_object_facts(&self, player_id: Int) -> Vec<ClientSelectionObjectFact> {
        let registry = self.stores.object_registry();
        let mut ids = registry.get_all_object_ids();
        // Preserve the compatibility enumeration used by OBJECT_REGISTRY::
        // get_all_objects: registry-backed snapshots are ordered by ObjectID.
        ids.sort_unstable();
        ids.into_iter()
            .filter_map(|id| {
                registry.with_object(id, |object| {
                    let status = object.get_status_bits();
                    let controlling_player_id = object
                        .get_controlling_player_id()
                        .map(|controller| controller as Int);
                    let garrisonable = object
                        .get_contain()
                        .and_then(|contain| {
                            contain.lock().ok().map(|guard| guard.is_garrisonable())
                        })
                        .unwrap_or(false);
                    ClientSelectionObjectFact {
                        object_id: id,
                        position: *object.get_position(),
                        template_name: object.get_template_name().to_string(),
                        controlling_player_id,
                        locally_controlled: controlling_player_id == Some(player_id),
                        selectable: object.is_selectable(),
                        kind_selectable: object.is_kind_of(KindOf::Selectable),
                        force_attackable: object.is_kind_of(KindOf::ForceAttackable),
                        always_selectable: object.is_kind_of(KindOf::AlwaysSelectable),
                        mine: object.is_kind_of(KindOf::Mine),
                        shrubbery: object.is_kind_of(KindOf::Shrubbery),
                        infantry: object.is_kind_of(KindOf::Infantry),
                        vehicle: object.is_kind_of(KindOf::Vehicle),
                        aircraft: object.is_kind_of(KindOf::Aircraft),
                        structure: object.is_structure(),
                        crate_object: object.is_kind_of(KindOf::Crate),
                        garrisonable,
                        destroyed: object.is_destroyed(),
                        effectively_dead: object.is_effectively_dead(),
                        unselectable: status
                            .contains(crate::common::ObjectStatusMaskType::UNSELECTABLE),
                        masked: status.contains(crate::common::ObjectStatusMaskType::MASKED),
                        hidden_for_player: matches!(
                            object.get_shrouded_status(player_id),
                            generals_sim::object::ObjectShroudStatus::Fogged
                                | generals_sim::object::ObjectShroudStatus::Shrouded
                                | generals_sim::object::ObjectShroudStatus::InvalidButPreviousValid
                        ),
                        mobile: object.is_mobile(),
                        contained: object.is_contained(),
                        no_select: object.is_kind_of(KindOf::NoSelect),
                        dozer: object.is_kind_of(KindOf::Dozer),
                        mass_selectable: object.is_mass_selectable(),
                        off_map: object.is_off_map(),
                        car_bomb: object
                            .test_status(crate::common::ObjectStatusTypes::IsCarBomb),
                    }
                })
            })
            .collect()
    }

    /// C++ `kindOfUnitSelection` enumeration for select-all, pinned to this
    /// world's object registry. `candidate_ids` is the client-supplied screen
    /// enumeration order; `None` is the C++ across-map pass over this world's
    /// object roster. Selection state is read only to skip already-selected
    /// objects, matching `!object->getDrawable()->isSelected()` without
    /// exposing drawables across the boundary.
    pub fn select_all_unit_ids(
        &self,
        player_id: Int,
        required_kindofs: crate::common::KindOfMaskType,
        disqualifying_kindofs: crate::common::KindOfMaskType,
        candidate_ids: Option<&[ObjectID]>,
    ) -> Option<Vec<ObjectID>> {
        let selected: HashSet<ObjectID> = self.selected_ids(player_id)?.into_iter().collect();
        let registry = self.stores.object_registry();
        let ids = candidate_ids
            .map(|ids| ids.to_vec())
            .unwrap_or_else(|| registry.get_all_object_ids());
        Some(
            ids.into_iter()
                .filter(|id| {
                    if selected.contains(id) {
                        return false;
                    }
                    registry
                        .with_object(*id, |object| {
                            object.get_controlling_player_id().map(|owner| owner as Int)
                                == Some(player_id)
                                && !object.is_contained()
                                && !object.is_effectively_dead()
                                && !object.is_off_map()
                                && object.is_mass_selectable()
                                && object.is_kind_of_multi(required_kindofs, disqualifying_kindofs)
                        })
                        .unwrap_or(false)
                })
                .collect(),
        )
    }

    /// C++ CommandXlat SCUDSTORM exploit guard: whether any current selection
    /// is incompatible with the requested select-all kind bucket.
    pub fn selection_has_select_all_disqualifier(
        &self,
        player_id: Int,
        aircraft_only: bool,
    ) -> Option<bool> {
        let selected = self.selected_ids(player_id)?;
        let registry = self.stores.object_registry();
        let disqualifying = KindOf::Dozer.cpp_mask()
            | KindOf::Harvester.cpp_mask()
            | KindOf::IgnoresSelectAll.cpp_mask();
        Some(selected.into_iter().any(|id| {
            registry
                .with_object(id, |object| {
                    let disqualified = object.is_kind_of_mask(disqualifying);
                    if aircraft_only {
                        disqualified || !object.is_kind_of(KindOf::Aircraft)
                    } else {
                        disqualified || object.is_kind_of(KindOf::Structure)
                    }
                })
                .unwrap_or(false)
        }))
    }

    /// C++ `selectMatchingAcrossRegion`: enumerate unselected locally
    /// controlled mass-selectable objects equivalent to the templates of the
    /// current local selection. `region` is the world-space projection of the
    /// tactical screen rectangle; `None` is the across-map pass. Template
    /// equivalence is evaluated inside this world and never crosses into the
    /// client as object/template state.
    pub fn matching_units_for_current_selection(
        &self,
        player_id: Int,
        region: Option<&crate::common::IRegion2D>,
    ) -> Option<ClientMatchingUnits> {
        let selected = self.selected_ids(player_id)?;
        let registry = self.stores.object_registry();
        let mut templates = Vec::new();
        let mut template_names = HashSet::new();
        let mut is_car_bomb = false;

        for id in &selected {
            let seed = registry.with_object(*id, |object| {
                if object.get_controlling_player_id().map(|owner| owner as Int) == Some(player_id) {
                    is_car_bomb |= object.test_status(crate::common::ObjectStatusTypes::IsCarBomb);
                    if template_names.insert(object.get_template_name().to_string()) {
                        templates.push(Arc::clone(object.get_template()));
                    }
                }
            });
            if seed.is_none() {
                continue;
            }
        }

        if templates.is_empty() {
            return Some(ClientMatchingUnits {
                has_local_seed: false,
                object_ids: Vec::new(),
            });
        }

        let selected_set: HashSet<ObjectID> = selected.iter().copied().collect();
        let object_ids = registry
            .get_all_object_ids()
            .into_iter()
            .filter(|id| {
                if selected_set.contains(id) {
                    return false;
                }
                registry
                    .with_object(*id, |object| {
                        if object.get_controlling_player_id().map(|owner| owner as Int)
                            != Some(player_id)
                            || !object.is_selectable()
                            || object.is_contained()
                            || !object.is_mass_selectable()
                            || object.is_off_map()
                        {
                            return false;
                        }
                        if let Some(region) = region {
                            let pos = object.get_position();
                            if pos.x < region.lo.x as Real
                                || pos.x > region.hi.x as Real
                                || pos.y < region.lo.y as Real
                                || pos.y > region.hi.y as Real
                            {
                                return false;
                            }
                        }
                        templates.iter().any(|template| {
                            template.is_equivalent_to(object.get_template().as_ref())
                        }) || (is_car_bomb
                            && object.test_status(crate::common::ObjectStatusTypes::IsCarBomb))
                    })
                    .unwrap_or(false)
            })
            .collect();

        Some(ClientMatchingUnits {
            has_local_seed: true,
            object_ids,
        })
    }

    /// C++ `areSelectedObjectsControllable` using this world's controller
    /// facts. The legacy Rust manager stores IDs unordered; this preserves the
    /// existing first-ID behavior rather than inventing selection ordering.
    pub fn selected_objects_controllable(&self, player_id: Int) -> Option<bool> {
        let selected = self.selected_ids(player_id)?;
        let Some(first) = selected.first() else {
            return Some(false);
        };
        Some(
            self.stores
                .object_registry()
                .with_object(*first, |object| {
                    object.get_controlling_player_id().map(|owner| owner as Int) == Some(player_id)
                })
                .unwrap_or(false),
        )
    }

    /// C++ `isAnySelectedKindOf` / `isAllSelectedKindOf` against this world's
    /// object templates. Missing objects are skipped exactly as the prior
    /// client-side lookup skipped registry misses; empty selections preserve
    /// C++'s false-for-any / true-for-all loop results.
    pub fn selected_objects_kind_of(
        &self,
        player_id: Int,
        kind_of: KindOf,
        require_all: bool,
    ) -> Option<bool> {
        let selected = self.selected_ids(player_id)?;
        let registry = self.stores.object_registry();
        let matches = selected.iter().map(|id| {
            registry
                .with_object(*id, |object| object.is_kind_of(kind_of))
                .unwrap_or(false)
        });
        Some(if require_all {
            matches.into_iter().all(|value| value)
        } else {
            matches.into_iter().any(|value| value)
        })
    }

    /// First selected dozer in this world, falling back to the first selected
    /// object as the legacy placement helper did. The outer `None` means the
    /// player selection itself is unavailable; `Some(None)` means no selection.
    pub fn selected_builder_or_first(&self, player_id: Int) -> Option<Option<ObjectID>> {
        let selected = self.selected_ids(player_id)?;
        let registry = self.stores.object_registry();
        for id in &selected {
            let is_dozer = registry
                .with_object(*id, |object| object.is_kind_of(KindOf::Dozer))
                .unwrap_or(false);
            if is_dozer {
                return Some(Some(*id));
            }
        }
        Some(selected.first().copied())
    }
}
