//! Split-out inherent `lifecycle (construct, destroy, identity, team, death)` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.


use super::*;

/// Synchronous access to the same object during deletion. The GameLogic path
/// releases its object guard before callbacks that resolve their owner.
pub(crate) enum DeleteOwner<'a> {
    Borrowed(&'a mut Object),
    Handle(&'a Arc<RwLock<Object>>),
}

impl DeleteOwner<'_> {
    pub(crate) fn with_ref<R>(&self, operation: impl FnOnce(&Object) -> R) -> Option<R> {
        match self {
            Self::Borrowed(object) => Some(operation(object)),
            Self::Handle(handle) => handle.read().ok().map(|object| operation(&object)),
        }
    }

    pub(crate) fn with_mut<R>(&mut self, operation: impl FnOnce(&mut Object) -> R) -> Option<R> {
        match self {
            Self::Borrowed(object) => Some(operation(object)),
            Self::Handle(handle) => handle.write().ok().map(|mut object| operation(&mut object)),
        }
    }
}

fn release_destroy_container(owner: &mut DeleteOwner<'_>) {
    let Some((object_id, Some(container_id), world)) =
        owner.with_ref(|object| (object.id, object.get_container_id(), object.observation_services()))
    else {
        return;
    };
    if let Some(world) = world {
        world.object_registry().with_object(container_id, |container| {
            if let Some(contain) = container.get_contain()
                && let Ok(mut contain) = contain.lock()
                && let Err(error) = contain.release_object(object_id)
            {
                log::warn!("cannot release {object_id} from {container_id}: {error}");
            }
        });
    }
    owner.with_mut(|object| {
        let _ = object.on_removed_from(container_id);
    });
}

fn notify_deleted_module(
    module: &mut dyn engine_module::Module,
    owner: &mut DeleteOwner<'_>,
    _services: Option<&mut (dyn super::ObjectDeletionServices + '_)>,
) {
    if let Some(upgrade) = radar_upgrade_mut(module) {
        owner.with_mut(|object| upgrade.on_delete(object));
    } else if let Some(upgrade) = power_plant_upgrade_mut(module) {
        owner.with_mut(|object| {
            crate::modules::UpgradeModuleInterface::on_delete(upgrade, object)
        });
    } else if let Some(upgrade) = cost_modifier_upgrade_mut(module) {
        owner.with_mut(|object| {
            crate::modules::UpgradeModuleInterface::on_delete(upgrade, object)
        });
    }
    module.on_delete();
}

impl TeamMembership {
    fn new(team: Option<Arc<RwLock<Team>>>) -> Self {
        let mut membership = Self::default();
        membership.bind(team);
        membership
    }

    fn bind(&mut self, team: Option<Arc<RwLock<Team>>>) {
        self.id = team
            .as_ref()
            .and_then(|team| team.read().ok().map(|team| team.get_id()));
        self.pin = team;
    }
}

impl Object {

    /// Creates a raw Object instance (internal use)
    pub(crate) fn new_raw(
        thing_template: Arc<dyn ThingTemplate>,
        object_id: ObjectID,
        object_status_mask: ObjectStatusMaskType,
        team: Option<Arc<RwLock<Team>>>,
    ) -> Self {
        // Detached construction retains the explicit identity without admitting
        // membership, publishing an object, or running team transfer callbacks.
        let membership = TeamMembership::new(team);
        let pose = ObjectPose::new(thing_template.get_template_geometry_info());
        let thing_template = thing_template.constructor_final_override().unwrap_or(thing_template);
        Self {
            id: object_id,
            cached_main_turret_yaw: 0.0,
            cached_main_turret_pitch: 0.0,
            cached_main_turret_valid: false,
            attack_fire: Default::default(),
            name: AsciiString::new(),
            pose,
            membership,
            owner_world: None,
            admission: Weak::new(),
            installed: Default::default(),
            partition_data: Some(Box::new(PartitionData::new())),
            radar_data: None,
            vision: ObjectVision::new(thing_template.as_ref()),
            passenger: None,
            construction: Default::default(),
            group_id: None,
            experience_tracker: None,

            weapon_set: WeaponSet::new(),
            weapon_bonus_condition: WeaponBonusConditionFlags::empty(),
            special_power_bits: SpecialPowerMask::default(),

            disables: Default::default(),

            trigger_areas: Default::default(),
            formation_id: FormationID::NONE,

            command_set_string_override: AsciiString::new(),
            drawable: None,

            flags: ObjectFlags {
                status: object_status_mask,
                private: 0,
                script: 0,
                selectable: thing_template.is_kind_of(KindOf::Selectable),
            },
            thing_template,
            single_use_command_used: false,
            is_receiving_difficulty_bonus: false,
            lifecycle: ObjectLifecycle::Alive,
            ambient_lifecycle_admitted: false,

            #[cfg(any(debug_assertions, feature = "internal"))]
            has_died_already: false,
        }
    }

    /// C++ Object::onDestroy: notify modules immediately, retaining their
    /// state and the client association until processDestroyList deletes us.
    pub(crate) fn on_destroy(&mut self) {
        Self::on_destroy_with_owner(&mut DeleteOwner::Borrowed(self), None, None);
    }

    /// Preserve C++ synchronous onDelete order on the still-admitted parent.
    pub(crate) fn on_destroy_with_owner(
        owner: &mut DeleteOwner<'_>,
        radar: Option<(
            &crate::player::PlayerList,
            &mut dyn crate::player::RadarEdgeServices,
        )>,
        deletion: Option<&mut (dyn super::ObjectDeletionServices + '_)>,
    ) {
        let marked_destroyed = owner.with_mut(|object| {
            if object.lifecycle != ObjectLifecycle::Alive {
                return false;
            }
            object.lifecycle = ObjectLifecycle::DestroyNotified;
            object.flags.status.set_status(ObjectStatusTypes::Destroyed);
            true
        });
        if marked_destroyed == Some(true) {
            Self::run_on_delete_callbacks(owner, radar, deletion);
        }
    }

    fn run_on_delete_callbacks(
        owner: &mut DeleteOwner<'_>,
        mut radar: Option<(
            &crate::player::PlayerList,
            &mut dyn crate::player::RadarEdgeServices,
        )>,
        mut deletion: Option<&mut (dyn super::ObjectDeletionServices + '_)>,
    ) {
        release_destroy_container(owner);
        let Some(modules) = owner.with_mut(|object| object.installed.entries.clone()) else {
            return;
        };
        for entry in modules {
            if let Some((players, radar)) = radar.as_mut() {
                let disabled = owner
                    .with_mut(|object| object.is_disabled())
                    .unwrap_or(true);
                let prepared = entry.with_module(|module| {
                    radar_upgrade_mut(module)
                        .map(|upgrade| upgrade.enabled_applied_radar_proof(disabled))
                });
                if let Some(proof) = prepared {
                    if let Some(proof) = proof {
                        let controller = owner
                            .with_mut(|object| object.get_controlling_player_id())
                            .flatten();
                        if let Some(player) =
                            controller.and_then(|id| players.get_player(id as PlayerIndex))
                        {
                            match player.write() {
                                Ok(mut player) => player.remove_radar_owned(proof, &mut **radar),
                                Err(_) => {
                                    log::error!("Deleted radar owner poisoned during removal")
                                }
                            }
                        }
                        // CPP commits executed=false even when there is no player.
                        entry.with_module(|module| {
                            if let Some(upgrade) = radar_upgrade_mut(module) {
                                upgrade.set_applied_owned(false);
                            }
                        });
                    }
                    // RadarUpgrade has no extra Module::onDelete body.
                    continue;
                }
            }
            entry.with_module(|module| {
                notify_deleted_module(module, owner, deletion.as_deref_mut())
            });
        }
        // Object.cpp:741 removes the object's look after onDelete callbacks.
        owner.with_mut(|object| {
            if let Some(deletion) = deletion {
                deletion.refresh_destroyed_partition(object);
            } else {
                object.handle_partition_cell_maintenance();
            }
        });
    }

    /// Standalone deletion adapter; a GameLogic owner uses the bound world
    /// services below rather than discovering another world during cleanup.
    pub(crate) fn run_destructor_tail(&mut self) {
        self.finish_destroy_with_game_logic_services(|object_id, action| match action {
            ObjectDestroyServiceAction::UnregisterUpdateModule(update_module) => {
                let _ = crate::helpers::TheGameLogic::unregister_update_module(
                    object_id,
                    update_module,
                );
            }
            ObjectDestroyServiceAction::MarkTriggerAreasChanged => {
                crate::helpers::TheGameLogic::mark_objects_changed_trigger_areas();
            }
            ObjectDestroyServiceAction::NotifyObjectCountChanged => {
                crate::helpers::TheScriptEngine::notify_of_object_creation_or_destruction();
            }
            ObjectDestroyServiceAction::SendObjectDestroyed => {
                if let Some(client) = crate::helpers::TheGameClient::get() {
                    client.clear_object_model_draws(object_id);
                }
            }
            ObjectDestroyServiceAction::DestroyObject(child) => {
                let _ = crate::helpers::TheGameLogic::destroy_object_by_id(child);
            }
        });
    }

    pub(crate) fn record_admission(&mut self, actor: &Arc<RwLock<Object>>) {
        self.admission = Arc::downgrade(actor);
    }

    /// Finish logical deletion even if a query Arc keeps Rust storage alive.
    pub(crate) fn finish_destroy_with_game_logic_services(
        &mut self,
        mut service: impl FnMut(ObjectID, ObjectDestroyServiceAction),
    ) {
        if self.lifecycle == ObjectLifecycle::Finalized {
            return;
        }
        self.on_destroy();
        self.lifecycle = ObjectLifecycle::Finalized;
        for module in self.installed.updates.drain(..) {
            service(
                self.id,
                ObjectDestroyServiceAction::UnregisterUpdateModule(module.module),
            );
        }
        self.run_destructor_tail_with_game_logic_service(&mut service);
    }

    /// C++ Object::~Object: pathfinder, frame stamps, radar, client, team,
    /// group, module release, then named-script cleanup.
    fn run_destructor_tail_with_game_logic_service(
        &mut self,
        service: &mut impl FnMut(ObjectID, ObjectDestroyServiceAction),
    ) {
        self.remove_destructor_footprint();

        if !self.is_kind_of(KindOf::Projectile) && !self.is_kind_of(KindOf::Inert) {
            service(self.id, ObjectDestroyServiceAction::MarkTriggerAreasChanged);
            service(
                self.id,
                ObjectDestroyServiceAction::NotifyObjectCountChanged,
            );
        }

        if self.radar_data.is_some() {
            if let Some(world) = self.observation_services() {
                let radar = game_engine::common::system::radar::radar_system_for(world.common());
                if let Ok(mut radar_guard) = radar.write() {
                    radar_guard.remove_object(self.id);
                }
            }
            self.radar_data = None;
        }

        service(self.id, ObjectDestroyServiceAction::SendObjectDestroyed);
        if let Some(drawable) = self.drawable.as_ref() {
            let world = self
                .owning_world_services()
                .or_else(crate::system::engine_stores::try_active_services);
            super::drawable::retire_object_drawable(drawable, world);
        }
        self.drawable = None;

        let _ = self.set_team(None);

        if let Some(group) = self.get_group()
            && let Ok(mut group_guard) = group.write() {
                let _ = group_guard.remove(self.id);
            }
        self.group_id = None;

        // C++ deletes modules only after team/group cleanup. Release interface
        // proxies too: each refers to the same module, not an independent state.
        self.installed.release_after_callbacks();

        let object_id = self.id;
        self.id = INVALID_ID;
        if let Some(world) = self.owning_world_services() {
            let scripts = world.scripts();
            if let Ok(mut engine) = scripts.engine().write()
                && let Some(engine) = engine.as_mut() {
                    engine.notify_of_object_destruction_in(object_id, scripts.named_objects());
                }
        } else if let Ok(mut engine) = crate::scripting::engine::get_script_engine().write()
            && let Some(engine) = engine.as_mut() {
                engine.notify_of_object_destruction(object_id);
            }

        crate::control_bar::mark_ui_dirty_for(self);
    }

    fn remove_destructor_footprint(&self) {
        // A detached or expired object must never remove a same-ID peer.
        let Some(ai) = self.owning_world_services().and_then(|world| world.core_ai()) else {
            return;
        };
        let grid = ai.read().ok().and_then(|ai| ai.pathfinder());
        if let Some(grid) = grid
            && let Ok(mut grid) = grid.write()
        {
            grid.remove_footprint(self.id);
        }
    }

    // Core identification methods
    pub(crate) fn get_id(&self) -> ObjectID {
        self.id
    }

    pub(crate) fn get_object_id(&self) -> ObjectID {
        self.id
    }

    pub(crate) fn get_name(&self) -> &AsciiString {
        &self.name
    }

    // Producer/Builder relationships
    pub(crate) fn get_producer_id(&self) -> ObjectID {
        self.construction.producer
    }

    // Team management

    pub(crate) fn get_team(&self) -> Option<Arc<RwLock<Team>>> {
        // An admitted team is an identity, not a request to find another
        // session's team with the same serialized id.
        if let Some(team) = self.retained_team() {
            return Some(team);
        }
        let id = self.membership.id?;
        if let Some(owner) = &self.owner_world {
            return owner
                .upgrade()?
                .team_factory()
                .lock()
                .ok()?
                .instances()
                .find_by_id(id);
        }
        crate::team::get_team_factory()
            .lock()
            .ok()?
            .instances()
            .find_by_id(id)
    }

    pub(crate) fn get_team_id(&self) -> Option<TeamID> {
        self.membership
            .id
            .or_else(|| Some(self.membership.pin.as_ref()?.read().ok()?.get_id()))
    }

    pub(crate) fn set_team(
        &mut self,
        team: Option<Arc<RwLock<Team>>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // C++ parity (Object::setTeam): if team owner is inactive, force neutral default team.
        let resolved_team = if let Some(team_ref) = team {
            let owner_inactive = team_ref
                .read()
                .ok()
                .and_then(|team_guard| team_guard.get_controlling_player_id())
                .and_then(|player_id| {
                    crate::player::with_player(player_id as Int, |player| {
                        !player.is_player_active()
                    })
                })
                .unwrap_or(false);

            if owner_inactive {
                player_list()
                    .read()
                    .ok()
                    .and_then(|list| list.get_neutral_player())
                    .and_then(|neutral| neutral.read().ok().and_then(|p| p.get_default_team()))
            } else {
                Some(team_ref)
            }
        } else {
            None
        };

        self.set_or_restore_team(resolved_team, false)
    }

    // Status management
    pub(crate) fn is_destroyed(&self) -> bool {
        self.test_status(ObjectStatusTypes::Destroyed)
    }

    pub(super) fn set_or_restore_team(
        &mut self,
        team: Option<Arc<RwLock<Team>>>,
        restoring: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if restoring
            && let Some(world) = self.owning_world_services() {
                let players = world
                    .players()
                    .read()
                    .map_err(|_| "restoring Object's roster is poisoned")?;
                return self.set_or_restore_team_with_radar_services(
                    team,
                    true,
                    Some(&players),
                    None,
                    None,
                );
            }
        self.set_or_restore_team_with_radar_services(team, restoring, None, None, None)
    }

    fn set_or_restore_team_with_radar_services(
        &mut self,
        team: Option<Arc<RwLock<Team>>>,
        restoring: bool,
        players: Option<&crate::player::PlayerList>,
        radar: Option<&mut dyn crate::player::RadarEdgeServices>,
        mut power: Option<&mut dyn crate::player::PowerBrownoutServices>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let old_team = self.get_team();
        let old_team_id = self.get_team_id();
        // CPP Object.cpp:830 compares pointer identity, not serialized IDs.
        let same_team = match (&old_team, &team) {
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        if same_team {
            return Ok(());
        }

        let old_player_id = old_team
            .as_ref()
            .and_then(|team_ref| team_ref.read().ok())
            .and_then(|team_guard| team_guard.get_controlling_player_id());
        let incoming_player_id = team
            .as_ref()
            .and_then(|team_ref| team_ref.read().ok())
            .and_then(|team_guard| team_guard.get_controlling_player_id());
        let mut old_membership_changed = true;
        if let Some(power) = power.as_deref() {
            for controller in [old_player_id, incoming_player_id].into_iter().flatten() {
                power.validate_borrowed_membership(controller as PlayerIndex, self)?;
            }
            // CPP Object.cpp837 removes the member before the old-player callback.
            if let Some(old) = &old_team {
                let mut old = old.write().map_err(|_| "power departure team poisoned")?;
                old_membership_changed = old.get_members().contains(&self.id);
                if old_membership_changed {
                    old.remove_member(self.id);
                }
            }
        }
        // CPP Object.cpp:827-854 removes the old player's membership before
        // binding the new team. Player's borrowed-object callback is the one
        // energy admission path and already excludes UnderConstruction.
        if power
            .as_ref()
            .map_or(old_player_id != incoming_player_id, |_| {
                old_membership_changed
            })
        {
            let old_player = if let Some(players) = players {
                old_player_id.and_then(|id| players.get_player(id as PlayerIndex).cloned())
            } else {
                player_list().read().ok().and_then(|players| {
                    old_player_id.and_then(|id| players.get_player(id as PlayerIndex).cloned())
                })
            };
            if let Some(player) = old_player {
                let mut player = player.write().map_err(|_| "capture old player poisoned")?;
                if self.installed.ready && player.get_num_battle_plans_active() > 0 {
                    player.remove_battle_plan_bonuses_for_object(self);
                }
                if let Some(services) = power.as_deref_mut() {
                    let index = player.get_player_index();
                    let brownout = player.change_owned_membership_power(self, false, services.frame());
                    drop(player);
                    if let Some(brownout) = brownout {
                        services.apply_brownout(index, brownout, self)?;
                    }
                    services.membership_idle_worker(index, self, false)?;
                } else {
                    player.remove_owned_object_for_object(self);
                }
            }
        }

        // Keep the exact admitted team. ID-only restored objects may resolve
        // through their restore boundary until they are explicitly rebound.
        self.membership.bind(team);

        let new_team = self.get_team();
        let new_team_id = self.get_team_id();
        let mut new_membership_changed = true;
        if power.is_some()
            && let Some(new) = &new_team {
                // CPP Object.cpp852 prepends before the arrival energy callback.
                let mut new = new.write().map_err(|_| "power arrival team poisoned")?;
                new_membership_changed = !new.get_members().contains(&self.id);
                if new_membership_changed {
                    new.add_member(self.id);
                }
            }

        let new_player_id = new_team
            .as_ref()
            .and_then(|team_ref| team_ref.read().ok())
            .and_then(|team_guard| team_guard.get_controlling_player_id());

        if power
            .as_ref()
            .map_or(old_player_id != new_player_id, |_| new_membership_changed)
        {
            let new_player = if let Some(players) = players {
                new_player_id.and_then(|id| players.get_player(id as PlayerIndex).cloned())
            } else {
                let roster = player_list();
                let players = roster.read().map_err(|_| "capture roster poisoned")?;
                new_player_id.and_then(|id| players.get_player(id as PlayerIndex).cloned())
            };
            if let Some(player_handle) = new_player {
                let mut player = player_handle
                    .write()
                    .map_err(|_| "capture new player poisoned")?;
                if let Some(services) = power.as_deref_mut() {
                    let index = player.get_player_index();
                    let brownout = player.change_owned_membership_power(self, true, services.frame());
                    drop(player);
                    if let Some(brownout) = brownout {
                        services.apply_brownout(index, brownout, self)?;
                    }
                    services.membership_idle_worker(index, self, true)?;
                    player = player_handle
                        .write()
                        .map_err(|_| "power arrival player poisoned")?;
                } else {
                    player.add_owned_object_for_object(self);
                }
                if self.installed.ready && player.get_num_battle_plans_active() > 0 {
                    player.apply_battle_plan_bonuses_for_object(self);
                }
            }
            self.notify_team_switch_side_effects(
                old_player_id.map(|id| id as i32),
                new_player_id.map(|id| id as i32),
            );
        }

        // Keep per-team member lists in sync with object team ownership.
        // Use non-blocking team locks to avoid lock inversion with callers that already
        // hold team write locks while changing object ownership.
        if power.is_none() {
            if let Some(old_team_ref) = old_team
                && let Ok(mut old_team_guard) = old_team_ref.try_write() {
                    old_team_guard.remove_member(self.id);
                }
            if let Some(new_team_ref) = new_team
                && let Ok(mut new_team_guard) = new_team_ref.try_write() {
                    new_team_guard.add_member(self.id);
                }
        }

        self.finish_team_switch_with_services(
            old_team_id,
            new_team_id,
            old_player_id,
            new_player_id,
            restoring,
            players,
            radar,
            power,
        )
    }

    pub(super) fn finish_team_switch_with_services(
        &mut self,
        old_team_id: Option<crate::team::TeamID>,
        new_team_id: Option<crate::team::TeamID>,
        old_player_id: Option<u32>,
        new_player_id: Option<u32>,
        restoring: bool,
        players: Option<&crate::player::PlayerList>,
        radar: Option<&mut dyn crate::player::RadarEdgeServices>,
        power: Option<&mut dyn crate::player::PowerBrownoutServices>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // One player-list read covers both the capture hand-off and the
        // initial-capture-bonus lookup; owners are cloned out so no guard is
        // held while the callbacks run. `award_initial_capture_bonus_if_needed`
        // treats `None` as "no new owner", matching the previous skip.
        let lookup = |players: &crate::player::PlayerList, id: Option<UnsignedInt>| {
            id.and_then(|id| players.get_player(id as PlayerIndex).cloned())
        };
        let (old_owner, new_owner) = if let Some(players) = players {
            (
                lookup(players, old_player_id),
                lookup(players, new_player_id),
            )
        } else {
            match player_list().read() {
                Ok(players) => (
                    lookup(&players, old_player_id),
                    lookup(&players, new_player_id),
                ),
                Err(_) => (None, None),
            }
        };
        let _capture_bonus_player = if restoring { None } else { new_owner.clone() };
        if old_team_id.is_some() && new_team_id.is_some() && !restoring {
            if let Some(radar) = radar {
                self.on_capture_with_radar_services(old_owner, new_owner, Some(radar));
            } else if let Some(power) = power {
                self.on_capture_with_radar_services(
                    old_owner,
                    new_owner,
                    Some(power.radar_services()),
                );
            } else {
                self.on_capture_with_radar_services(old_owner, new_owner, None);
            }
        }

        if !restoring {
        }

        self.refresh_radar_object_from_state();

        // C++ parity: team switches update AI attitude from the new team prototype.
        self.apply_team_ai_profile();

        self.update_drawable_team_visuals();
        Ok(())
    }

    pub(super) fn apply_team_ai_profile(&self) {
        let team_name = {
            let team = self.get_team();
            team.and_then(|team_ref| team_ref.read().ok().map(|g| g.get_name().to_string()))
        };

        let attitude = team_name
            .as_deref()
            .and_then(|name| {
                crate::team::get_team_factory()
                    .lock()
                    .ok()
                    .and_then(|factory| factory.find_team_prototype(name))
            })
            .map(|prototype| match prototype.get_initial_team_attitude() {
                crate::team::AttitudeType::Sleep => AIAttitudeType::Sleep,
                crate::team::AttitudeType::Passive => AIAttitudeType::Passive,
                crate::team::AttitudeType::Alert => AIAttitudeType::Defensive,
                crate::team::AttitudeType::Aggressive => AIAttitudeType::Aggressive,
                crate::team::AttitudeType::Normal | crate::team::AttitudeType::Invalid => {
                    AIAttitudeType::Normal
                }
            });

        let Some(attitude) = attitude else {
            return;
        };

        if let Some(ai) = self.get_ai_update_interface()
            && let Ok(mut ai_guard) = ai.lock() {
                let _ = ai_guard.set_attitude(attitude);
            }
    }

    //=========================================================================
    // OBJECT DEATH AND CAPTURE HANDLING
    // C++ Reference: Object.cpp lines 4548-4647 (onDie), 4509-4544 (onCapture)
    //=========================================================================

    /// Virtual flight already owns movement and scheduling. Only install the
    /// authored body and owner identity needed for ordinary targeting/damage.
    pub(crate) fn projectile_body(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        template: Arc<dyn ThingTemplate>,
        team: Option<Arc<RwLock<Team>>>,
        data: crate::object::body::active_body::ActiveBodyModuleData,
        position: Coord3D,
    ) -> Result<Self, String> {
        let mut body = crate::object::body::active_body::ActiveBody::new_with_owner(data, id);
        body.bind_compatibility_object_template(Arc::clone(&template), Some(Arc::clone(world)))
            .map_err(|e| e.to_string())?;
        let mut actor = Self::new_raw(template, id, ObjectStatusMaskType::none(), team);
        actor.owner_world = Some(Arc::downgrade(world));
        actor.set_body_module(Some(Arc::new(Mutex::new(body))));
        actor.set_prepared_position(&position);
        Ok(actor)
    }

    /// Create a test object for unit tests
    #[cfg(any(test, feature = "internal"))]
    pub(crate) fn new_test(id: ObjectID, max_health: f32) -> Self {
        let template = Arc::new(DefaultThingTemplate::new("TestObject".to_string()));
        Self::new_test_from_template(id, max_health, template)
    }

    #[cfg(any(test, feature = "internal"))]
    pub(crate) fn new_test_from_template(
        id: ObjectID,
        max_health: f32,
        template: Arc<dyn ThingTemplate>,
    ) -> Self {
        Self::with_initial_body(id, max_health, template)
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        if !self.installed.ready {
            return;
        }
        // The destructor tail reads the bound WorldServices; with none bound
        // there is no owner to retire into, so fail closed instead of panicking
        // inside Drop (a double panic aborts the whole process).
        if crate::system::engine_stores::try_active_services().is_none() {
            return;
        }
        if std::thread::panicking() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.run_destructor_tail();
            }));
        } else {
            self.run_destructor_tail();
        }
    }
}

#[cfg(test)]
mod footprint_tests {
    use super::*;
    use crate::system::engine_stores::{new_for_world, with_active_stores};
    use generals_sim::pathfinding::GridCoord;

    #[test]
    fn destruction_only_clears_the_bound_world_even_with_a_published_peer() {
        let owner = new_for_world();
        let peer = new_for_world();
        let mut template = DefaultThingTemplate::new("Tower".into());
        template.add_kind_of(KindOf::Structure);
        let mut object = Object::new_raw(Arc::new(template), 41, ObjectStatusMaskType::none(), None);
        let cell = GridCoord::new(3, 3);
        object.set_prepared_position(&cell.to_world(0.0));
        object.bind_owner_world_for_test(owner.services());
        let owner_grid = owner.ai().read().unwrap().pathfinder().unwrap();
        let peer_grid = peer.ai().read().unwrap().pathfinder().unwrap();
        for grid in [&owner_grid, &peer_grid] {
            let mut grid = grid.write().unwrap();
            *grid = crate::ai::Pathfinder::new(8, 8);
            grid.classify_object_footprint(&object).unwrap();
            assert_eq!(grid.get_cell_obstacle_id(cell), Some(41));
        }
        with_active_stores(&peer, || object.remove_destructor_footprint());
        assert_eq!(owner_grid.read().unwrap().get_cell_obstacle_id(cell), None);
        drop(owner);
        with_active_stores(&peer, || object.remove_destructor_footprint());
        assert_eq!(peer_grid.read().unwrap().get_cell_obstacle_id(cell), Some(41));
    }
}
