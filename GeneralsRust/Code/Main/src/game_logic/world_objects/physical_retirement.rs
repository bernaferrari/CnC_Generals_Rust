//! GameLogic::processDestroyList unlinks lookup/list before Object::~Object.
//! Earlier onDie/onDelete callbacks still operate on the installed Object.
use super::super::*;
use generals_sim::team_destruction::{
    TeamDepartureFacts, TeamDepartureHost, execute_team_membership_departure,
};

/// Detached-object adapter for the Object destructor's `setTeam(NULL)` team
/// propagation. The object has already been unlinked from lookup/list, so its
/// facts come from the detached body rather than the object registry.
struct RetiringTeamDepartureHost<'w, 'o> {
    world: &'w mut GameLogic,
    object: &'o mut Object,
    controller: Option<u32>,
}

impl TeamDepartureHost for RetiringTeamDepartureHost<'_, '_> {
    fn team_departure_facts(&mut self, _object_id: u32) -> Option<TeamDepartureFacts> {
        Some(TeamDepartureFacts {
            current_team: self.object.identity.team_instance_id,
        })
    }

    fn remove_departing_roster_member(&mut self, object_id: u32, team: u32) -> bool {
        self.controller = self
            .world
            .unlink_retiring_team_host_member(ObjectId(object_id), Some(team));
        self.controller.is_some()
    }

    fn departing_team_member(&mut self, _object_id: u32) {
        if let Some(owner) = self.controller {
            self.world.admit_retiring_object_energy(self.object, owner);
        }
    }

    fn commit_team_departure(&mut self, _object_id: u32) {
        self.object.identity.team_instance_id = None;
        self.object.identity.team_instance_name.clear();
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "physical_retirement_tests.rs"]
mod tests;

impl GameLogic {
    /// A failed native destructor is terminal for this session. Keeping the
    /// owned Object outside lookup permits diagnostics without replaying any
    /// already completed destructor callbacks or pretending it is live again.
    pub(crate) fn object_retirement_error(&self) -> Option<generals_sim::GameLogicError> {
        self.objects
            .failed_retirement_reason()
            .map(|reason| generals_sim::GameLogicError::Configuration(reason.to_owned()))
    }

    fn retirement_interpreter(
        &self,
    ) -> generals_sim::GameLogicResult<&generals_sim::scripting::interpreter::ScriptInterpreter>
    {
        self.script_interpreter().ok_or_else(|| {
            generals_sim::GameLogicError::Configuration(
                "physical retirement requires the receiving interpreter after its script loan"
                    .into(),
            )
        })
    }

    pub(in super::super) fn take_object_for_physical_retirement(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<Box<Object>>> {
        if let Some(error) = self.object_retirement_error() {
            return Err(error);
        }
        self.retirement_interpreter()?;
        // Old pending-deletion records can still contain an active bonus.
        self.remove_plant_power_bonuses_on_delete(id);
        // RadarUpgrade::onDelete belongs to the still-installed phase. This
        // defensive admission is idempotent when onDelete already consumed it.
        self.remove_host_radar_provider(id);
        let Some(mut object) = self.objects.remove_owned(&id) else {
            return Ok(None);
        };
        #[cfg(feature = "game_client")]
        if let Some(changes) = &mut self.work.snapshot_cache.worker_pose_changes {
            changes.settled.remove(&id);
            changes.retired.push(id);
        }
        // MissileAIUpdate dies with its Object. InstantDeathBehavior can
        // remove the actor before KILL_SELF reaches its flight deadline.
        let birth = Some((object.display.visual_object_generation, self.view.visual_world_epoch));
        self.weapons.combat_system.retire_projectile_incarnation(id, birth);
        self.special_ops.countermeasures.retire_aircraft(id);
        // Object::~Object first removes its pathfinder entries after unlinking.
        if !object.is_kind_of(KindOf::Immobile) {
            if self.pathfinding_system.map_ready && object.has_ai_update_interface() {
                self.pathfinding_system.grid.clear_path_position_square(
                    id.0,
                    object.geometry_info().bounding_circle_radius(),
                    object.motion.navigation.pathfind_cur_cell,
                    object.motion.pathfind_layer,
                );
                object.motion.navigation.pathfind_cur_cell = (-1, -1);
            }
            self.pathfinding_system.grid.clear_path_goal_square(
                id.0,
                object.geometry_info().bounding_circle_radius(),
                object.motion.navigation.pathfind_goal_cell,
                object.motion.navigation.pathfind_goal_layer,
            );
        }
        self.pathfinding_system.retire_detached_wall_piece(&object);
        // Object.cpp:588–592 notifies after unlinking and path removal, before
        // radar and the Drawable's destruction callback see the retired Object.
        if object.affects_script_object_count() {
            self.notify_script_object_count_changed(None)?;
        }
        // GameLogic.cpp2501–2506 removes BOTH lookup and original list before
        // friend_deleteInstance. The owned value keeps its original team until
        // Object.cpp604 sendObjectDestroyed completes, then setTeam(NULL)607.
        self.host_radar_remove_object(id);
        if let Err(reason) = self.retire_owned_object_drawable(&object, effects)
            && !self.work.faults.absorb("retire_owned_object_drawable", &reason)
        {
            self.objects
                .retain_failed_retirement(object, reason.clone());
            return Err(generals_sim::GameLogicError::Configuration(reason));
        }
        // Object.cpp604 sendObjectDestroyed completes before setTeam(NULL)607.
        // Sim-owned departure order unlinks the retained exact team instance,
        // then invokes becomingTeamMember while the detached Object still
        // carries its original template and status.
        let mut departure = RetiringTeamDepartureHost {
            world: self,
            object: &mut object,
            controller: None,
        };
        execute_team_membership_departure(&mut departure, id.0)?;
        // Original SightingInfo destruction does not undo remaining values.
        // Live direct-deletion residual stays in this owner grid until reset.
        object.forget_retired_partition_scalar_receipt();
        self.cancel_retiring_dock_reservation(&object);
        // Object::~Object623 follows Drawable/sendDestroyed/team teardown and
        // precedes module destruction. Pending dirty identity retires with it.
        self.view.draw_effects.host_ghost_draws.remove(&id);
        if !self.partition_manager.unregister_object(id.0) {
            // Contained actors can still have visibility-query cache entries.
            self.partition_manager
                .retire_object_shroud_history(id.0, false);
        }
        // Object::~Object removes group membership after partition teardown,
        // before module destruction.
        self.leave_ai_group_with_birth(
            id,
            &std::sync::Arc::downgrade(&object.display.visual_draw_identity_token),
        );
        object.partition_namespace = Default::default();
        // Object.cpp635-640 module destruction, after actor Drawable/team/
        // partition teardown and before script destruction notification.
        if let Err(reason) = self.retire_jet_lockon_for_object(&mut object, effects)
            && !self.work.faults.absorb("retire_jet_lockon_for_object", &reason)
        {
            self.objects
                .retain_failed_retirement(object, reason.clone());
            return Err(generals_sim::GameLogicError::Configuration(reason));
        }

        // BoneFXUpdate::~BoneFXUpdate releases its emitters at physical removal.
        if let Some(bone_fx) = object.condition.damage.bone_fx_damage.as_mut() {
            bone_fx.kill_running_particle_systems_with_owner(effects);
        }

        // FlammableUpdate.cpp:70–73 and 227–234 stop this module's handle.
        let position = object.get_position();
        if let Some(fire) = object.condition.damage.fire_spread.as_mut()
            && std::mem::take(&mut fire.burning_sound_active)
        {
            self.stop_fire_spread_burning_sound(id, position, &fire.burning_sound_name);
        }

        self.retire_railroad_car(&object);

        // AutoDepositUpdate state belongs to this birth, including the
        // one-time award. Object IDs can be reused before the next tick.
        self.economy.income.black_markets.forget(id);
        self.economy.income.oil_derricks.forget(id);

        // Retire the host CrateCollide entry with its Object.
        self.economy.income.host_money_crates.forget(id);

        // Object.cpp665 follows current destructor obligations. Ordinary
        // death and direct deletion converge here on the same Object birth.
        if !object.identity.name.is_empty() {
            self.scenario.scripting.named_script_cache
                .remove(id, &object.display.visual_draw_identity_token);
        }
        match self.retirement_interpreter() {
            Ok(interpreter) => interpreter.clear_destroyed_object(id.0),
            Err(error) => {
                self.objects
                    .retain_failed_retirement(object, error.to_string());
                return Err(error);
            }
        }
        Ok(Some(object))
    }

    fn retire_owned_object_drawable(
        &self,
        object: &Object,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<(), String> {
        #[cfg(feature = "game_client")]
        {
            let Some(view) = effects.view.as_deref_mut() else {
                return if self.requires_native_drawable_owner() {
                    Err(format!(
                        "physical Object {} removal requires its native Drawable owner",
                        object.id
                    ))
                } else {
                    Ok(())
                };
            };
            view.retire_physical_object_drawable_with_terrain(
                &crate::game_logic::NativeObjectRetirement {
                    identity: self.live_draw_playback_identity(object),
                    object,
                    live_objects: &self.objects,
                },
                effects
                    .terrain
                    .as_deref_mut()
                    .and_then(|terrain| terrain.track_terrain()),
            )
        }
        #[cfg(not(feature = "game_client"))]
        if self.requires_native_drawable_owner() {
            Err(format!(
                "physical Object {} removal requires the native GameClient feature",
                object.id
            ))
        } else {
            Ok(())
        }
    }
}

impl GameLogic {
    /// Check the owners needed for bulk retirement before reset changes any
    /// state that callbacks or ordinary Object lookup can observe.
    pub(crate) fn validate_bulk_object_retirement_owners(
        &self,
        effects: &crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(error) = self.object_retirement_error() {
            return Err(error);
        }
        if self.work.object_lifecycle_callback_depth != 0 {
            return Err(generals_sim::GameLogicError::Configuration(
                "bulk Object retirement cannot replace an active lifecycle callback".into(),
            ));
        }
        if self.requires_native_drawable_owner() && !self.objects.registered_is_empty() {
            #[cfg(feature = "game_client")]
            let has_owner = effects.view.is_some();
            #[cfg(not(feature = "game_client"))]
            let has_owner = false;
            if !has_owner {
                return Err(generals_sim::GameLogicError::Configuration(
                    "bulk Object retirement requires its native Drawable owner".into(),
                ));
            }
        }
        Ok(())
    }

    /// C++ destroyAllObjectsImmediate: ordinary installed onDelete callbacks,
    /// then the existing ordered physical-destruction phase. Native resources
    /// are retired by this operation's explicit receiving presentation loan.
    pub(crate) fn destroy_all_objects_immediate_with_effects_checked(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.validate_bulk_object_retirement_owners(effects)?;
        // Snapshot original linked-list order. Containment may append child
        // destruction, but never sort/requeue the existing pending events.
        let ids = self.objects.ordered_ids().to_vec();
        for id in ids {
            self.destroy_object_with_effects(id, effects)?;
        }
        self.process_destroy_list_with_effects_checked(effects)?;
        if !self.objects.registered_is_empty() || self.has_pending_object_removals() {
            let remaining: Vec<_> = self
                .objects
                .ordered_ids()
                .iter()
                .filter_map(|id| self.objects.get(id))
                .take(8)
                .map(|object| {
                    (
                        object.id,
                        object.identity.template_name.as_str(),
                        object.status.destroyed,
                        object.status.death.started,
                    )
                })
                .collect();
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "bulk Object retirement left live or pending objects: live={}, pending={}, registered={}, sample={remaining:?}",
                self.objects.registered_len(),
                self.objects_to_destroy.len(),
                self.objects.ordered_ids().len(),
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../object/runtime_attachment_owner_tests.rs"]
mod runtime_attachment_owner_tests;
