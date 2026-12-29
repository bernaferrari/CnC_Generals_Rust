//! Physical death phases. Commands may retire or replace the actor between phases.
use super::*;

impl GameLogic {
    /// Topple and height death take precedence over slow death. Stump
    /// creation and phase polling still run after a kill is requested.
    pub(super) fn tick_death_modules(
        &mut self,
        object_id: ObjectId,
        mut phase: DeathPhase,
        falls: &mut Vec<crate::game_logic::falling_tree::Sweep>,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<DeathStep> {
        let Some(mut obj) = self.objects.get_mut(&object_id) else {
            return Ok(DeathStep::Retired);
        };
        let mut death = DeathStep::Continue;
        if obj.display.collapse.topple_data.is_some() {
            let Some(kill) =
                self.advance_actor_topple(object_id, &phase, falls, presentation_effects)
            else {
                return Ok(DeathStep::Retired);
            };
            let Some(current) = self.objects.get_mut(&object_id) else {
                return Ok(DeathStep::Retired);
            };
            obj = current;
            if let Some(stump) = Stump::take(obj) {
                phase.pending_stump = Some(stump);
            }
            if kill {
                death = DeathStep::Kill;
            }
        }
        // C++ HeightDieUpdate (bombs/missiles).
        // Apply the receiving object's height-death result.
        if death == DeathStep::Continue
            && let Some((terrain, ini)) = phase.height_die_terrain
            && obj.height_die_due(self.timing.frame, terrain, ini)
        {
            let generation = obj.display.visual_object_generation;
            if !self.finish_actor_height_die(object_id, generation, presentation_effects)? {
                return Ok(DeathStep::Retired);
            }
            death = DeathStep::Kill;
        }
        if death == DeathStep::Continue {
            death = self.advance_slow_death(object_id, presentation_effects)?;
            if death == DeathStep::Retired {
                return Ok(death);
            }
            if death == DeathStep::Continue
                && self
                    .objects
                    .get(&object_id)
                    .is_some_and(|o| o.display.collapse.structure_collapse_data.is_some())
                && !self.advance_actor_collapse(object_id, &mut phase, presentation_effects)?
            {
                return Ok(DeathStep::Retired);
            }
        }
        if let Some(Stump {
            name,
            pos,
            orientation,
            burned,
        }) = phase.pending_stump
        {
            self.spawn_topple_stump_with_effects(
                &name,
                pos,
                orientation,
                burned,
                presentation_effects,
            );
        }
        if !self.poll_actor_death_fx(object_id, phase.viewer, presentation_effects) {
            return Ok(DeathStep::Retired);
        }
        Ok(death)
    }

    // Restored legacy HeightDie uses the same armed payload as an authored
    // module. Detonation can retire the missile and reuse its object ID.
    fn finish_actor_height_die(
        &mut self,
        object_id: ObjectId,
        generation: u64,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        if self.objects.neutron_missile_flight(object_id).is_some() {
            let epoch = self.view.visual_world_epoch;
            let done = self.detonate_strike_missile(object_id, presentation_effects);
            self.carry_on("detonate_strike_missile", done)?;
            if !self.spawn_identity_matches(object_id, generation, epoch) {
                return Ok(false);
            }
        }
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return Ok(false);
        };
        obj.finish_height_die(self.timing.frame);
        Ok(true)
    }

    fn advance_actor_topple(
        &mut self,
        object_id: ObjectId,
        phase: &DeathPhase,
        falls: &mut Vec<crate::game_logic::falling_tree::Sweep>,
        _effects: &mut ScriptPresentationEffects<'_>,
    ) -> Option<bool> {
        let mut obj = self.objects.get_mut(&object_id)?;
        if let Some(td) = obj.display.collapse.topple_data.as_mut() {
            td.ash = generals_sim::environment::landscape::crumble(td.ash);
        }
        if self.rules.motion_rules.enhanced()
            && obj.is_kind_of(KindOf::Shrubbery)
            && let Some(fall) = crate::game_logic::falling_tree::Sweep::from_object(
                obj,
                self.battle.environment.ground_surface.as_ref(),
                self.timing.frame,
            )
        {
            fall.advance_object(self, falls);
            obj = self.objects.get_mut(&object_id)?;
        }
        // Enhanced: a toppled prop lies where it fell instead of
        // dying on landing. The choice is saved with the topple.
        if self.rules.motion_rules.enhanced()
            && let Some(td) = obj.display.collapse.topple_data.as_mut()
            && td.state == crate::game_logic::host_topple::HostToppleState::Falling
        {
            td.kill_when_toppled = false;
        }

        #[cfg(feature = "game_client")]
        {
            let Some(env) = phase.environment.as_ref() else {
                return Some(false);
            };
            self.with_ai_phase_fx(
                object_id,
                phase.viewer,
                env,
                _effects,
                |obj, dispatch, _| obj.tick_topple_with_fx(dispatch),
            )
        }
        #[cfg(not(feature = "game_client"))]
        {
            let mut dispatch = |name: &str, object: &Object, at_object: bool| {
                crate::game_logic::host_fx_list_dispatch::queue_detached_phase_fx(
                    name,
                    object,
                    at_object,
                    phase.viewer,
                    self.services.world_services.shroud(),
                    &self.services.world_services.common().ini.fx_list,
                    &mut self.queued_audio_events,
                );
            };

            Some(obj.tick_topple_with_fx(&mut dispatch))
        }
    }

    // Both aircraft providers publish the falling position before orientation,
    // then deliver their own phase effects using the receiving world.
    fn apply_crash_pose(
        &mut self,
        object_id: ObjectId,
        position: Vec3,
        orientation: f32,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> Option<&mut Object> {
        if !self.set_owned_object_position_with_effects(
            object_id,
            position,
            self.timing.frame,
            effects,
        ) {
            return None;
        }
        let obj = self.objects.get_mut(&object_id)?;
        obj.set_orientation_with_effects(
            orientation,
            &mut effects.reborrow_for_world(
                &mut self.partition_manager,
                &self.host_trigger_world,
                &self.team_factory,
            ),
        );
        Some(obj)
    }

    fn advance_jet_death(
        &mut self,
        id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<DeathStep> {
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(DeathStep::Retired);
        };
        if obj.life.native_die_runtime.slow_death.is_some() {
            let generation = obj.display.visual_object_generation;
            let epoch = self.view.visual_world_epoch;
            let done = self.tick_authored_jet_slow_death(id, effects)?;
            if done || !self.spawn_identity_matches(id, generation, epoch) {
                return Ok(DeathStep::Retired);
            }
            return Ok(DeathStep::Continue);
        }
        let mut position = obj.get_position();
        let orientation = obj.get_orientation();
        let Some(jet) = obj.life.demise.jet_slow_death.as_mut() else {
            return Ok(DeathStep::Continue);
        };
        let (dy, roll, done) = jet.tick(self.timing.frame, position.y.max(0.0));
        let event = jet.take_pending_effects();
        position.y = (position.y + dy).max(0.0);
        let Some(obj) = self.apply_crash_pose(id, position, orientation + roll, effects) else {
            return Ok(DeathStep::Retired);
        };
        obj.apply_jet_death_phase(event);
        Ok(if done {
            DeathStep::Destroy
        } else {
            DeathStep::Continue
        })
    }

    fn advance_helicopter_death(
        &mut self,
        id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> DeathStep {
        let Some(obj) = self.objects.get_mut(&id) else {
            return DeathStep::Retired;
        };
        let pos = obj.get_position();
        let orientation = obj.get_orientation();
        let generation = obj.display.visual_object_generation;
        let epoch = self.view.visual_world_epoch;
        let Some(heli) = obj.life.demise.helicopter_slow_death.as_mut() else {
            return DeathStep::Continue;
        };
        let (dx, dy, dz, turn, done, _) = heli.tick(self.timing.frame, pos.y.max(0.0));
        let mut event = heli.take_pending_effects();
        let next = Vec3::new(pos.x + dx, (pos.y + dy).max(0.0), pos.z + dz);
        let Some(obj) = self.apply_crash_pose(id, next, orientation + turn, effects) else {
            return DeathStep::Retired;
        };
        let obj = if std::mem::take(&mut event.held) {
            self.set_owned_passenger_held(id, true, effects);
            if !self.spawn_identity_matches(id, generation, epoch) {
                return DeathStep::Retired;
            }
            let Some(obj) = self.objects.get_mut(&id) else {
                return DeathStep::Retired;
            };
            obj
        } else {
            obj
        };
        obj.apply_heli_death_phase(event);
        if done {
            DeathStep::Destroy
        } else {
            DeathStep::Continue
        }
    }

    fn advance_slow_death(
        &mut self,
        object_id: ObjectId,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<DeathStep> {
        let Some(mut obj) = self.objects.get_mut(&object_id) else {
            return Ok(DeathStep::Retired);
        };
        // JetSlowDeathBehavior::update extends the base update in the same slot.
        if obj
            .life
            .demise
            .jet_slow_death
            .as_ref()
            .is_some_and(|jet| jet.is_active())
        {
            let step = self.advance_jet_death(object_id, presentation_effects)?;
            if step != DeathStep::Continue {
                return Ok(step);
            }
            let Some(current) = self.objects.get_mut(&object_id) else {
                return Ok(DeathStep::Retired);
            };
            obj = current;
        }
        if obj
            .life
            .native_die_runtime
            .slow_death
            .is_some_and(|state| state.helicopter.is_some())
        {
            let birth = (
                obj.display.visual_object_generation,
                self.view.visual_world_epoch,
            );

            let done = self.tick_authored_helicopter_slow_death(object_id, presentation_effects)?;
            if done || !self.spawn_identity_matches(object_id, birth.0, birth.1) {
                return Ok(DeathStep::Retired);
            }
            let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                return Ok(DeathStep::Retired);
            };
            obj = reborrowed;
        }

        if obj
            .life
            .demise
            .helicopter_slow_death
            .as_ref()
            .is_some_and(|h| h.is_active())
        {
            let step = self.advance_helicopter_death(object_id, presentation_effects);
            if step != DeathStep::Continue {
                return Ok(step);
            }
            let Some(current) = self.objects.get_mut(&object_id) else {
                return Ok(DeathStep::Retired);
            };
            obj = current;
        }
        if !ordinary_death_active(obj) {
            return Ok(DeathStep::Continue);
        }
        if obj.life.native_die_runtime.slow_death.is_some() {
            let birth = (
                obj.display.visual_object_generation,
                self.view.visual_world_epoch,
            );

            let done = self.tick_authored_slow_death_base(object_id, presentation_effects)?;
            if done || !self.spawn_identity_matches(object_id, birth.0, birth.1) {
                return Ok(DeathStep::Retired);
            }
        } else if obj.tick_slow_death(self.timing.frame) {
            return Ok(DeathStep::Destroy);
        }
        Ok(DeathStep::Continue)
    }

    fn advance_actor_collapse(
        &mut self,
        object_id: ObjectId,
        _phase: &mut DeathPhase,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let frame = self.timing.frame;
        // Damage callbacks may start a collapse after the initial FX sample.
        #[cfg(feature = "game_client")]
        let environment = _phase
            .environment
            .get_or_insert_with(|| self.observe_object_fx_environment_for(object_id));
        #[cfg(feature = "game_client")]
        let Some(completed) = self.with_ai_phase_fx(
            object_id,
            _phase.viewer,
            environment,
            presentation_effects,
            |obj, dispatch, rng| obj.tick_structure_collapse_with_fx(frame, dispatch, rng),
        ) else {
            return Ok(false);
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return Ok(false);
        };
        #[cfg(not(feature = "game_client"))]
        let completed = obj.tick_structure_collapse(frame, &self.timing.logic_random);
        let collapse_birth = (
            obj.display.visual_object_generation,
            self.view.visual_world_epoch,
        );
        let collapse_phase_ocls = obj
            .display
            .collapse
            .structure_collapse_data
            .as_mut()
            .map(|data| data.take_pending_phase_ocl())
            .unwrap_or_default();
        // Enhanced: open the footprint to everybody once the
        // building starts to come down, not when it is removed.
        use crate::game_logic::host_structure_collapse::HostStructureCollapseState;
        if self.rules.motion_rules.enhanced()
            && let Some(data) = obj.display.collapse.structure_collapse_data.as_mut()
            && data.state == HostStructureCollapseState::Collapsing
            && !data.nav_released
        {
            data.nav_released = true;

            let fall_dir = self.collapse_fall_direction(object_id);
            if let Some(data) = self
                .objects
                .get_mut(&object_id)
                .and_then(|o| o.display.collapse.structure_collapse_data.as_mut())
            {
                data.fall_dir = fall_dir;
            }
            self.release_collapsing_footprint(object_id);
            let done = self.drop_structure(
                object_id,
                fall_dir.unwrap_or_default().into(),
                presentation_effects,
            );
            self.carry_on("drop_structure", done)?;
            if !self.spawn_identity_matches(object_id, collapse_birth.0, collapse_birth.1) {
                return Ok(false);
            }
        }
        if !collapse_phase_ocls.is_empty() {
            self.execute_structure_collapse_phase_ocls_with_effects(
                object_id,
                collapse_phase_ocls,
                presentation_effects,
            );
            if !self.spawn_identity_matches(object_id, collapse_birth.0, collapse_birth.1) {
                return Ok(false);
            }
        }
        if completed {
            self.finish_owned_structure_collapse(object_id, presentation_effects);
        }
        Ok(true)
    }

    fn poll_actor_death_fx(
        &mut self,
        object_id: ObjectId,
        _viewer: Option<u32>,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if obj.display.collapse.structure_collapse_data.is_none() {
            obj.poll_slow_death_phase_fx(self.timing.frame);
            return true;
        }
        let frame = self.timing.frame;
        let birth = (
            obj.display.visual_object_generation,
            self.view.visual_world_epoch,
        );
        #[cfg(feature = "game_client")]
        {
            let env = self.observe_object_fx_environment_for(object_id);
            let Some(()) = self.with_ai_phase_fx(
                object_id,
                _viewer,
                &env,
                presentation_effects,
                |obj, dispatch, rng| {
                    obj.poll_slow_death_phase_fx(frame);
                    obj.poll_structure_collapse_phase_with_fx(frame, dispatch, rng);
                },
            ) else {
                return false;
            };
        }
        #[cfg(not(feature = "game_client"))]
        {
            obj.poll_slow_death_phase_fx(frame);
            obj.poll_structure_collapse_phase_fx(frame, &self.timing.logic_random);
        }
        let Some(data) = self
            .objects
            .get_mut(&object_id)
            .and_then(|o| o.display.collapse.structure_collapse_data.as_mut())
        else {
            return true;
        };
        let requests = data.take_pending_phase_ocl();
        if requests.is_empty() {
            return true;
        }
        self.execute_structure_collapse_phase_ocls_with_effects(
            object_id,
            requests,
            presentation_effects,
        );
        self.spawn_identity_matches(object_id, birth.0, birth.1)
    }
}

fn ordinary_death_active(obj: &Object) -> bool {
    obj.life
        .native_die_runtime
        .slow_death
        .is_none_or(|state| obj.life.demise.jet_slow_death.is_none() && state.helicopter.is_none())
        && obj
            .life
            .slow_death
            .as_ref()
            .is_some_and(|timer| timer.is_active())
}
