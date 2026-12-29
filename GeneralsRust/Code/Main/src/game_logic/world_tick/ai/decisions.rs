//! Decision admission and the per-actor order of AI, retry and dozer work.
use super::*;

fn has_dozer_work(obj: &Object) -> bool {
    obj.work.dozer_tasks.primary.control.initialized
        || obj
            .work
            .dozer_tasks
            .requests
            .iter()
            .any(|request| request.target.is_some())
}

fn resume_hunt(obj: &Object) -> bool {
    obj.is_hunting()
        && obj.ai_state() == AIState::Idle
        && obj.targeting.target.is_none()
        && obj.is_alive()
}

fn reset_idle_mood(obj: &Object) -> bool {
    obj.unit_ai_runtime.current_leaf_state() == AIState::Idle
        && (obj.unit_ai_runtime.machine().idle_initialized || obj.orders.idle_mood_reset_pending)
}

/// Snapshot before the first optional update. For example, landing a
/// parachute can change the object before its pilot scan runs.
struct OptionalUpdates {
    parachute: bool,
    rappel: bool,
    pilot: bool,
    repulse: bool,
    crate_created: bool,
}

impl OptionalUpdates {
    fn for_actor(obj: &Object, pass: AiPass) -> Self {
        Self {
            parachute: obj.is_parachuting(),
            rappel: obj.status.rappel.is_some(),
            pilot: obj.get_template().destruction.pilot_find_vehicle.is_some(),
            repulse: pass.enable_repulsors && obj.is_kind_of(KindOf::CanBeRepulsed),
            crate_created: obj.orders.crate_created.is_some(),
        }
    }

    fn is_empty(&self) -> bool {
        !(self.parachute || self.rappel || self.pilot || self.repulse || self.crate_created)
    }
}

impl AiPass {
    /// All idle fast paths must defer to outstanding work. An inert prop has
    /// stricter timer and lifetime constraints than an already-updated actor.
    fn can_skip_idle_work(self, obj: &Object) -> bool {
        !self.auto_heal_scan_due
            && obj.ai_state() == AIState::Idle
            && !obj.ai_death_pending()
            && !obj.has_temporary_ai_move()
            && !obj.face_active()
            && !has_pending_creation(obj)
            && obj.condition.damage.bone_fx_damage.is_none()
            && !has_dozer_work(obj)
            && OptionalUpdates::for_actor(obj, self).is_empty()
    }

    pub(super) fn can_skip_decisions(self, obj: &Object) -> bool {
        self.can_skip_idle_work(obj) && !resume_hunt(obj) && !reset_idle_mood(obj)
    }

    /// Static props still advance decals and selection flashes. Any pending
    /// lifecycle, command or damage work needs the full actor update.
    pub(super) fn is_inert(self, obj: &Object, active_topple: bool) -> bool {
        let template = obj.get_template();
        obj.is_kind_of(KindOf::Immobile)
            && obj.armament.weapon.is_none()
            && obj.armament.secondary_weapon.is_none()
            && obj.armament.tertiary_weapon.is_none()
            && self.can_skip_idle_work(obj)
            && obj.is_alive()
            && template.modules.native_lifecycle_definitions.is_some()
            && template.classification.has_missile_launcher_behavior == Some(false)
            && !(obj.life.native_lifecycle.is_some()
                | obj.abilities.powers.missile_launcher_building.is_some()
                | active_topple
                | obj.display.collapse.structure_collapse_data.is_some()
                | obj.display.collapse.structure_topple_data.is_some()
                | obj.life.slow_death.is_some()
                | obj.life.demise.jet_slow_death.is_some()
                | obj.life.demise.helicopter_slow_death.is_some()
                | obj.life.demise.height_die.is_some()
                | obj.life.demise.lifetime_update.is_some()
                | obj.condition.damage.poisoned_behavior.is_some()
                | obj.abilities.interactions.defection_helper.is_some()
                | obj.abilities.powers.fire_weapon_power.is_some()
                | obj.life.death_effects.pending_death_fx.is_some()
                | obj.life.death_effects.pending_death_audio.is_some())
            && !(obj.armament.bonuses.frenzy
                | obj.status.faerie_fire
                | obj.status.ejection.invulnerable
                | obj.status.disabled.subdued
                | obj.status.repulsor
                | obj.unit_ai_runtime.machine().idle_initialized
                | obj.orders.idle_mood_reset_pending)
            && (obj.armament.discharge.frame_to_force_reload
                | obj.armament.discharge.continuous_fire_coast_until_frame
                | obj.status.spy_vision.disabled_until_frame
                | obj.status.disguise.frames
                | obj.motion.navigation.queue_for_path_frame)
                == 0
            && obj
                .life
                .death_effects
                .pending_transition_damage_fx
                .is_empty()
            && obj
                .abilities
                .powers
                .temporary_weapon_runtime
                .damaged
                .is_empty()
            && obj.condition.damage.status_damage_tracked.is_empty()
            && !obj.is_hunting()
            && obj
                .thing()
                .template
                .matches_name(&obj.identity.template_name)
    }
}

impl GameLogic {
    pub(super) fn dispatch_surviving_ai(
        &mut self,
        actor: &ActorHandle,
        pass: AiPass,
        ai_dead_entered_this_tick: bool,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let object_id = actor.id();
        let Some(obj) = self.objects.resolve(actor) else {
            return Ok(());
        };
        let pending = OptionalUpdates::for_actor(obj, pass);
        self.run_optional_updates(actor, pending, pass, presentation_effects)?;

        // Hunt and mood observe any changes from the preceding updates.
        let (resume, reset) = self.objects.resolve(actor).map_or((false, false), |obj| {
            (resume_hunt(obj), reset_idle_mood(obj))
        });
        if resume {
            self.unit_command_set_ai_state_with_effects(
                object_id,
                AIState::Patrolling,
                presentation_effects,
            )?;
        }
        if reset || resume {
            self.apply_pending_idle_mood_reset_with_effects(object_id, presentation_effects);
        }

        // AIUpdateInterface::update processes path retries before the
        // inherited DozerAIUpdate. Idle dozers propagate errors directly.
        let work = self.objects.resolve(actor).map(|obj| pass.behavior(obj));
        match work {
            Some(Behavior::Idle { dozer }) => {
                self.update_owned_path_retry(object_id);
                if dozer {
                    self.dozer_update_primary_owned_with_effects(object_id, presentation_effects)?;
                }
                return Ok(());
            }
            Some(Behavior::Run {
                state,
                target,
                position,
                team,
                can_attack,
            }) => {
                if let Some(command) = self.process_ai_behavior_with_effects(
                    object_id,
                    state,
                    target,
                    position,
                    team,
                    can_attack,
                    self.timing.frame,
                    pass.dt,
                    presentation_effects,
                ) {
                    let done = self.apply_ai_command_with_effects(command, presentation_effects);
                    self.carry_on("apply_ai_command_with_effects", done)?;
                }
                if self.objects.resolve(actor).is_none() {
                    return Ok(());
                }
                if state == AIState::Dead && !ai_dead_entered_this_tick {
                    self.update_base_ai_dead_owned(object_id);
                }
            }
            Some(Behavior::Skip) => {}
            None => return Ok(()),
        }
        self.update_owned_path_retry(object_id);
        let done = self.dozer_update_primary_owned_with_effects(object_id, presentation_effects);
        self.carry_on("dozer_update_primary_owned_with_effects", done)?;
        Ok(())
    }

    fn run_optional_updates(
        &mut self,
        actor: &ActorHandle,
        pending: OptionalUpdates,
        pass: AiPass,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let object_id = actor.id();
        // OCL_EjectPilotViaParachute residual sink (elevated pilot → ground).
        if pending.parachute && !self.uses_authored_parachute_path(object_id) {
            let done =
                self.tick_eject_parachute_residual_with_effects(object_id, presentation_effects);
            self.carry_on("tick_eject_parachute_residual_with_effects", done)?;
            if self.objects.resolve(actor).is_none() {
                return Ok(());
            }
            // Separately tracked synthetic cargo residual; genuine authored
            // ParachuteContain advances only through its selected locomotor/Physics.
            self.tick_crate_parachute_with_effects(object_id, presentation_effects);
        }
        // C++ AIRappelState: combat-drop rappel dest Z / kill-2 / addToContain.
        if pending.rappel {
            let done = self.tick_rappel_into_with_effects(object_id, presentation_effects);
            self.carry_on("tick_rappel_into_with_effects", done)?;
        }
        if (pending.parachute || pending.rappel) && self.objects.resolve(actor).is_none() {
            return Ok(());
        }
        // PilotFindVehicleUpdate checks the actor's authored scan and controller.
        if pending.pilot {
            self.try_pilot_find_vehicle(object_id);
        }
        // AutoFindHealingUpdate / AutoFindRepair (30-frame cadence).
        if pass.auto_heal_scan_due {
            self.try_auto_find_healing(object_id);
            self.try_auto_find_repair(object_id);
        }
        // C++ AIIdleState: CAN_BE_REPULSED idle units flee closest repulsor.
        if pending.repulse {
            let _ = self.try_idle_repulse(object_id);
        }
        // C++ AIIdleState: checkForCrateToPickup → aiMoveToObject.
        if pending.crate_created {
            let _ = self.try_idle_crate_pickup(object_id);
        }

        Ok(())
    }
}

enum Behavior {
    Idle {
        dozer: bool,
    },
    Skip,
    Run {
        state: AIState,
        target: Option<ObjectId>,
        position: Vec3,
        team: Team,
        can_attack: bool,
    },
}

impl AiPass {
    fn behavior(self, obj: &Object) -> Behavior {
        let state = obj.ai_state();
        if obj.has_temporary_ai_move() && state != AIState::Dead {
            return Behavior::Skip;
        }
        if state == AIState::Idle && !obj.face_active() {
            return Behavior::Idle {
                dozer: has_dozer_work(obj),
            };
        }
        let can_attack = obj.can_attack();
        if self.dense_world
            && state == AIState::Idle
            && !can_attack
            && obj.targeting.target.is_none()
            && !obj.is_kind_of(KindOf::Structure)
            && !obj.is_kind_of(KindOf::Worker)
            && !obj.is_kind_of(KindOf::Infantry)
            && !obj.is_kind_of(KindOf::Vehicle)
            && !obj.is_kind_of(KindOf::Aircraft)
        {
            return Behavior::Skip;
        }
        Behavior::Run {
            state,
            target: obj.targeting.target,
            position: obj.get_position(),
            team: obj.team,
            can_attack,
        }
    }
}
