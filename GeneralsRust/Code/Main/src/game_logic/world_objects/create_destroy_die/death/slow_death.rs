//! Dispatch authored SlowDeath base phases while their Object is installed.
use generals_game_domain::math::PortableMath as _;
use super::*;
use crate::game_logic::host_slow_death::{
    HostSlowDeathIni, HostSlowDeathPhase, SlowDeathDeadlines,
};
use crate::game_logic::native_die_definition::{
    NativeDieDeclaration, NativeDieKind, NativeSlowDeath, NativeSlowDeathBase, NativeSlowFamily,
    SlowDeathEffectPhase, SlowDeathFlight, SlowDeathFling,
};
use crate::game_logic::host_usa_pilot::HostDeathType;
use crate::game_logic::object::OnDieInput;

impl GameLogic {
    /// SlowDeathBehavior::onDie rolls over eligible declarations in source order.
    pub(super) fn choose_authored_slow_death<'a>(
        &self,
        id: ObjectId,
        input: OnDieInput,
        declarations: &'a [NativeDieDeclaration],
    ) -> Option<(u32, &'a NativeSlowFamily, &'a HostSlowDeathIni)> {
        let object = self.objects.get(&id)?;
        let overkill = input.overkill_fraction(object.active_body_ledger.health.maximum);
        // Gas and fire kill the man himself. The original swapped him for a
        // glowing stand-in, which has neither his clothes nor his weight.
        let name = input.death_type.as_name();
        let death_type = if self.rules.motion_rules.enhanced() && object.is_kind_of(KindOf::Infantry)
            && (name.contains("POISONED") || name.contains("BURNED")) { HostDeathType::Normal } else { input.death_type };
        let applicable = declarations.iter().filter_map(|declaration| {
            let NativeDieKind::Slow { family, config } = &declaration.kind else {
                return None;
            };
            declaration.allows(object, death_type).then(|| {
                (
                    (declaration.source_index, family, config),
                    config.probability_modifier_for(overkill),
                )
            })
        });
        generals_sim::object_death::select_weighted_slow_death(applicable, |lo, hi| {
            self.timing.logic_random.next_int(lo, hi)
        })
    }

    /// Live per-receiving-world copy of `TheGameLODManager->getSlowDeathScale()`.
    fn slow_death_lod_scale(&self, id: ObjectId) -> f32 {
        // Scaling absolute deadlines mid-flight can move retirement into
        // the past. Give enhanced infantry a continuous landing/fade clock.
        if self.rules.motion_rules.enhanced() && self.objects.get(&id).is_some_and(|o| o.is_kind_of(KindOf::Infantry)) {
            return 1.0;
        }
        self.services.world_services
            .common()
            .ini
            .game_lod
            .read()
            .get_slow_death_scale()
    }

    /// C++ `hasNonLodEffects`: loaded OCLs and weapons protect a death from
    /// LOD skipping; FX alone does not.
    fn authored_slow_death_has_non_lod_effects(&self, base: &NativeSlowDeathBase) -> bool {
        base.phases.iter().any(|phase| {
            phase
                .ocls
                .iter()
                .any(|name| self.has_object_creation_list(name))
                || self.rules.combat_rules.weapon_definitions.as_ref().is_some_and(|definitions| {
                    phase
                        .weapons
                        .iter()
                        .any(|name| definitions.contains_key(&name.to_ascii_lowercase()))
                })
        })
    }

    /// Start the authored base before any derived beginSlowDeath callback.
    pub(super) fn begin_authored_slow_death_base(
        &mut self,
        id: ObjectId,
        source_index: u32,
        config: &HostSlowDeathIni,
        base: &NativeSlowDeathBase,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let time_scale = self.slow_death_lod_scale(id);
        let (birth, deletion_queued, scripted_hulk) = {
            let Some(object) = self.objects.get(&id) else {
                return Ok(false);
            };
            if object.life.slow_death.is_some() || object.ai_death_pending() {
                return Ok(false);
            }
            (
                (object.display.visual_object_generation, self.view.visual_world_epoch),
                self.objects_to_destroy.iter().any(|event| event.id == id),
                self.view.draw_effects.native_hulk_max_lifetime_override != -1 && object.is_kind_of(KindOf::Hulk),
            )
        };
        if time_scale == 0.0 && !self.authored_slow_death_has_non_lod_effects(base) {
            // C++ beginSlowDeath returns before drawing clocks or running the
            // INITIAL phase when a scale-zero LOD can skip this death.
            let credit = self.objects[&id].life.demise.deferred_destruction_credit;
            self.request_object_destruction_with_effects(id, credit, effects)?;
            return Ok(self.spawn_identity_matches(id, birth.0, birth.1));
        }
        let deadlines = if scripted_hulk {
            SlowDeathDeadlines::scripted_hulk(self.timing.frame)
        } else {
            SlowDeathDeadlines::draw(self.timing.frame, config, time_scale, |lo, hi| {
                self.timing.logic_random.next_int(lo, hi)
            })
        };
        let Some(object) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        if !object.begin_slow_death_with_deadlines(
            self.timing.frame,
            config,
            deletion_queued,
            Some(&deadlines),
        ) {
            return Ok(false);
        }
        // Only stretch the cosmetic tail. Leave scripted removals and deaths
        // with delayed payloads on their authored clocks.
        if self.rules.motion_rules.enhanced()
            && object.is_kind_of(KindOf::Infantry)
            && !deletion_queued
            && !scripted_hulk
            && base.phases[1..].iter().all(|p| p.ocls.is_empty() && p.weapons.is_empty() && p.fx.is_empty())
            && let Some(timer) = object.life.slow_death.as_mut()
            && timer.sink_rate_per_frame > 0.0
        {
            // Flight already advances both deadlines until ground contact.
            // Stagger a volley without touching the simulation RNG.
            // He does not sink. The body stays on the field as scenery long
            // after the rules have let go of him.
            let rest = 240 + id.0.wrapping_mul(2654435761) % 91;
            timer.destroy_at_frame = timer.destroy_at_frame.max(self.timing.frame.saturating_add(rest));
            timer.sink_rate_per_frame = 0.;
        }
        let hulk = object.is_kind_of(KindOf::Hulk);
        // A machine that dies on the move rolls to a stop and burns.
        if self.rules.motion_rules.enhanced() && !hulk && object.is_kind_of(KindOf::Vehicle)
            && !object.is_kind_of(KindOf::Aircraft) && !object.is_kind_of(KindOf::Boat)
            && !object.status.airborne_target && object.transit.contained_by.is_none()
        {
            let half = object.hull_box();
            object.set_loose(half).fuel = 1.;
        }
        // Wrecks and pieces stay on the field as cover and as things to throw
        // about. Later they stay as scenery that forces can still move.
        // Small scrap is handed over first.
        if self.rules.motion_rules.enhanced() && object.motion.loose.is_some() && !scripted_hulk && !deletion_queued
            && (hulk || object.display.appearance.debris_draw.is_some())
            && let Some(timer) = object.life.slow_death.as_mut()
        {
            let spread = id.0.wrapping_mul(2654435761) % 300;
            let rest = match object.motion.physics.physics_mass {
                _ if hulk => 5400 + 2 * spread,
                m if m >= 15. => 900 + spread,
                _ => 150 + spread,
            };
            timer.sink_at_frame = self.timing.frame.saturating_add(rest);
            timer.destroy_at_frame = timer.sink_at_frame;
            timer.sink_rate_per_frame = 0.;
        }
        object.life.native_die_runtime.slow_death = Some(NativeSlowDeath {
            source_index,
            midpoint_frame: deadlines.midpoint,
            flight: SlowDeathFlight::NotFlung,
            helicopter: None,
        });

        if let Some(fling) = base.fling
            && !self.begin_authored_slow_death_flight(id, fling, effects)
        {
            return Ok(false);
        }
        self.run_authored_slow_death_phase(
            id,
            SlowDeathEffectPhase::Initial,
            interpreter,
            effects,
        )?;
        Ok(self.spawn_identity_matches(id, birth.0, birth.1))
    }

    pub(super) fn run_authored_slow_death_phase(
        &mut self,
        id: ObjectId,
        phase: SlowDeathEffectPhase,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(object) = self.objects.get(&id) else {
            return Ok(());
        };
        let Some(runtime) = object.life.native_die_runtime.slow_death else {
            return Ok(());
        };
        let birth = (object.display.visual_object_generation, self.view.visual_world_epoch);
        let data = object
            .thing()
            .template
            .modules.native_die_declarations
            .as_deref()
            .and_then(|slots| runtime.family_in(slots))
            .map(NativeSlowFamily::base)
            .cloned();
        let Some(data) = data else {
            return Err(generals_sim::GameLogicError::Configuration(
                "authored SlowDeath slot is missing".into(),
            ));
        };
        let phases = &data.phases;
        let phase = &phases[phase as usize];
        if phase.fx.is_empty() && phase.ocls.is_empty() && phase.weapons.is_empty() {
            return Ok(());
        }
        // C++ doPhaseStuff skips all draws unless some phase has a loaded
        // effect. Each selected category still rolls over its null entries.
        // Keep headless (no-game_client) RNG draws identical to C++ by still
        // counting authored non-empty FX entries when game_client is absent.
        let has_effect = phases.iter().any(|phase| {
            #[cfg(feature = "game_client")]
            if phase.fx.iter().any(|name| self.has_receiving_fx_list(name)) {
                return true;
            }
            #[cfg(not(feature = "game_client"))]
            if phase
                .fx
                .iter()
                .any(|name| !name.trim().is_empty() && !name.eq_ignore_ascii_case("none"))
            {
                return true;
            }
            phase
                .ocls
                .iter()
                .any(|name| self.has_object_creation_list(name))
                || self.rules.combat_rules.weapon_definitions.as_ref().is_some_and(|definitions| {
                    phase
                        .weapons
                        .iter()
                        .any(|name| definitions.contains_key(&name.to_ascii_lowercase()))
                })
        });
        if !has_effect {
            return Ok(());
        }

        let index = |world: &Self, len: usize| {
            (len != 0).then(|| world.timing.logic_random.next_int(0, len as i32 - 1) as usize)
        };
        if let Some(i) = index(self, phase.fx.len()) {
            self.dispatch_fx_list_at_host_object_with_effects(&phase.fx[i], id, None, effects);
        }
        if !self.spawn_identity_matches(id, birth.0, birth.1) {
            return Ok(());
        }
        if let Some(i) = index(self, phase.ocls.len()) {
            let outcome = self.execute_receiving_object_ocl_with_births(
                &phase.ocls[i],
                id,
                interpreter,
                effects,
            );
            if let Some(error) = outcome.error {
                return Err(error);
            }
        }
        if !self.spawn_identity_matches(id, birth.0, birth.1) {
            return Ok(());
        }
        if let Some(i) = index(self, phase.weapons.len()) {
            let position = self.objects[&id].get_position();
            self.fire_owned_temporary_weapon_at(id, &phase.weapons[i], position, effects)?;
        }
        Ok(())
    }

    /// SlowDeathBehavior::beginSlowDeath releases a held slave, lifts the
    /// owner slightly off terrain, then draws and applies the authored force.
    pub(super) fn begin_authored_slow_death_flight(
        &mut self,
        id: ObjectId,
        fling: SlowDeathFling,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(object) = self.objects.get(&id) else {
            return false;
        };
        let birth = (object.display.visual_object_generation, self.view.visual_world_epoch);
        if object.status.disabled.held {
            self.stop_owned_slaved_effects(id, effects);
        }
        if !self.spawn_identity_matches(id, birth.0, birth.1) {
            return false;
        }
        let object = &self.objects[&id];
        if !object.authors_behavior_module("PhysicsBehavior") {
            return true;
        }
        let position = object.get_position();
        const MIN_ALTITUDE: f32 = 1.0;
        if position.y - self.raw_terrain_ground_height_at(position) < MIN_ALTITUDE
            && (!self.set_owned_object_position_with_effects(
                id,
                position + Vec3::Y * MIN_ALTITUDE,
                self.timing.frame,
                effects,
            ) || !self.spawn_identity_matches(id, birth.0, birth.1))
        {
            return false;
        }

        use std::f32::consts::PI;
        let azimuth = self.timing.logic_random.next_real(-PI, PI);
        let pitch = self
            .timing.logic_random
            .next_real(fling.min_pitch, fling.max_pitch);
        let magnitude = self
            .timing.logic_random
            .next_real(fling.min_force, fling.max_force);
        let force =
            generals_sim::object_creation_list::calc_random_force_xyz(azimuth, pitch, magnitude);
        let Some(object) = self.objects.get_mut(&id) else {
            return false;
        };
        object.motion.physics_motion.allow_to_fall = true;
        object.apply_tick_force(Vec3::new(force.x, force.z, force.y), self.timing.frame);
        object.set_extra_bounciness(-1.0);
        object.set_extra_friction(
            -3.0 * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL,
        );
        object.set_allow_bouncing(true);
        // SlowDeathBehavior.cpp:284 faces the horizontal force. C++ +Y
        // becomes host +Z, but a positive glam Y rotation turns +X toward -Z.
        let transform = glam::Mat4::from_translation(object.get_position())
            * glam::Mat4::from_rotation_y((-force.y).p_atan2(force.x));
        if !self.set_owned_object_transform_with_effects(id, transform, self.timing.frame, effects)
            || !self.spawn_identity_matches(id, birth.0, birth.1)
        {
            return false;
        }
        self.set_authored_slow_death_flight(id, SlowDeathFlight::Flailing);
        true
    }

    fn set_authored_slow_death_flight(&mut self, id: ObjectId, flight: SlowDeathFlight) {
        let Some(object) = self.objects.get_mut(&id) else {
            return;
        };
        if let Some(receipt) = object.life.native_die_runtime.slow_death.as_mut() {
            receipt.flight = flight;
            flight.apply_model(object);
        }
    }

    /// Keep all three deadlines suspended through the first ground contact.
    /// The shrub check still runs on that contact frame.
    fn advance_authored_slow_death_flight(
        &mut self,
        id: ObjectId,
        birth: (u64, u64),
        flight: SlowDeathFlight,
        sink_rate: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(object) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        let (Some(timer), Some(receipt)) = (
            object.life.slow_death.as_mut(),
            object.life.native_die_runtime.slow_death.as_mut(),
        ) else {
            return Ok(false);
        };
        timer.sink_at_frame = timer.sink_at_frame.wrapping_add(1);
        timer.destroy_at_frame = timer.destroy_at_frame.wrapping_add(1);
        receipt.midpoint_frame = receipt.midpoint_frame.wrapping_add(1);
        let position = object.get_position();
        let collidee = object.motion.collision.collision_interaction.last_collidee;
        // Use the receiving layer and the same contact tolerance as Physics.
        // A bridge or a small sampling difference must not freeze the airborne
        // animation and suspend all death deadlines indefinitely.
        let (_, support) = self.fall_support(&self.objects[&id], position, position.y);
        let landed = position.y <= support + 0.05;
        if landed {
            self.set_authored_slow_death_flight(
                id,
                if flight == SlowDeathFlight::Snagged {
                    SlowDeathFlight::BouncingWithParachute
                } else {
                    SlowDeathFlight::Bouncing
                },
            );
        }
        let hit_tree = collidee
            .and_then(|other| self.objects.get(&other))
            .is_some_and(|other| other.is_kind_of(KindOf::Shrubbery));
        // Enhanced casualties keep following gravity. A stale foliage contact
        // must never freeze a body or retire it on impact.
        if !hit_tree || (self.rules.motion_rules.enhanced() && self.objects[&id].is_kind_of(KindOf::Infantry)) {
            return Ok(false);
        }

        self.set_owned_passenger_held(id, true, effects);
        if !self.spawn_identity_matches(id, birth.0, birth.1) {
            return Ok(false);
        }
        self.set_authored_slow_death_flight(
            id,
            if landed {
                SlowDeathFlight::LandedInTree
            } else {
                SlowDeathFlight::Snagged
            },
        );
        let position = self.objects[&id].get_position() - Vec3::Y * (sink_rate * 50.0);
        if !self.set_owned_object_position_with_effects(id, position, self.timing.frame, effects)
            || !self.spawn_identity_matches(id, birth.0, birth.1)
        {
            return Ok(false);
        }
        let object = &self.objects[&id];
        let position = object.get_position();
        if position.y > self.raw_terrain_ground_height_at(position) {
            return Ok(false);
        }
        let credit = object.life.demise.deferred_destruction_credit;
        self.request_object_destruction_with_effects(id, credit, effects)?;
        Ok(true)
    }

    pub(in crate::game_logic) fn tick_authored_slow_death_base(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        // C++ reads the LOD scale on every update. A death that began at
        // normal speed is accelerated at most once; deaths carrying OCL or
        // weapon effects are exempt from this update-time acceleration.
        let time_scale = self.slow_death_lod_scale(id);
        let scale_state = self.objects.get(&id).and_then(|object| {
            let receipt = object.life.native_die_runtime.slow_death?;
            let timer = object.life.slow_death.as_ref()?;
            let base = object
                .thing()
                .template
                .modules.native_die_declarations
                .as_deref()
                .and_then(|slots| receipt.family_in(slots))
                .map(|family| family.base().clone());
            Some((timer.accelerated_time_scale, base))
        });
        if let Some((accelerated_time_scale, base)) = scale_state {
            let has_non_lod_effects = base
                .as_ref()
                .is_some_and(|base| self.authored_slow_death_has_non_lod_effects(base));
            if time_scale != 1.0 && accelerated_time_scale == 1.0 && !has_non_lod_effects {
                if time_scale == 0.0 {
                    let credit = self.objects[&id].life.demise.deferred_destruction_credit;
                    self.request_object_destruction_with_effects(id, credit, effects)?;
                    return Ok(true);
                }
                let scale_frame = |frame: u32| (frame as f32 * time_scale) as u32;
                if let Some(object) = self.objects.get_mut(&id) {
                    if let Some(timer) = object.life.slow_death.as_mut() {
                        timer.sink_at_frame = scale_frame(timer.sink_at_frame);
                        timer.destroy_at_frame = scale_frame(timer.destroy_at_frame);
                        timer.accelerated_time_scale = time_scale;
                    }
                    if let Some(receipt) = object.life.native_die_runtime.slow_death.as_mut() {
                        receipt.midpoint_frame = scale_frame(receipt.midpoint_frame);
                    }
                }
            }
        }

        let Some(object) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        let (Some(receipt), Some(timer)) = (
            object.life.native_die_runtime.slow_death,
            object.life.slow_death.as_ref(),
        ) else {
            return Ok(false);
        };
        let birth = (object.display.visual_object_generation, self.view.visual_world_epoch);
        let in_flight = receipt.flight.is_airborne();
        let initial_sink_rate = timer.sink_rate_per_frame;
        let sink_due = self.timing.frame >= timer.sink_at_frame && initial_sink_rate > 0.0;
        let (object, expedited_retirement) = if in_flight || sink_due {
            let expedited_retirement = if in_flight {
                self.advance_authored_slow_death_flight(
                    id,
                    birth,
                    receipt.flight,
                    initial_sink_rate,
                    effects,
                )?
            } else {
                false
            };
            if !self.spawn_identity_matches(id, birth.0, birth.1) {
                return Ok(false);
            }
            // The flight update may have postponed the sink deadline.
            let Some(timer) = self
                .objects
                .get(&id)
                .and_then(|object| object.life.slow_death.as_ref())
            else {
                return Ok(false);
            };
            // C++ divides the authored sink rate by m_acceleratedTimeScale.
            let sink_rate = timer.sink_rate_per_frame / timer.accelerated_time_scale;
            let sinking = self.timing.frame >= timer.sink_at_frame && timer.sink_rate_per_frame > 0.0;
            if sinking && !self.sink_authored_slow_death(id, birth, sink_rate, effects) {
                return Ok(false);
            }
            let Some(object) = self.objects.get_mut(&id) else {
                return Ok(false);
            };
            if sinking
                && let Some(timer) = object.life.slow_death.as_mut()
            {
                timer.phase = HostSlowDeathPhase::Sinking;
            }
            (object, expedited_retirement)
        } else {
            (object, false)
        };
        let (Some(receipt), Some(timer)) = (
            object.life.native_die_runtime.slow_death,
            object.life.slow_death.as_mut(),
        ) else {
            return Ok(expedited_retirement);
        };
        let done = self.timing.frame >= timer.destroy_at_frame;
        if done {
            timer.phase = HostSlowDeathPhase::Done;
        }
        if !timer.midpoint_played && self.timing.frame >= receipt.midpoint_frame {
            timer.midpoint_played = true;
            self.run_authored_slow_death_phase(id, SlowDeathEffectPhase::Midpoint, None, effects)?;
        }
        if done && self.spawn_identity_matches(id, birth.0, birth.1) {
            let timer = self
                .objects
                .get_mut(&id)
                .and_then(|object| object.life.slow_death.as_mut());
            if let Some(timer) = timer.filter(|timer| !timer.final_played) {
                timer.final_played = true;
                self.run_authored_slow_death_phase(id, SlowDeathEffectPhase::Final, None, effects)?;
            }
            if self.spawn_identity_matches(id, birth.0, birth.1) {
                let credit = self.objects[&id].life.demise.deferred_destruction_credit;
                self.request_object_destruction_with_effects(id, credit, effects)?;
            }
        }
        Ok(done || expedited_retirement)
    }

    fn sink_authored_slow_death(
        &mut self,
        id: ObjectId,
        birth: (u64, u64),
        sink_rate: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.set_owned_passenger_held(id, true, effects);
        if !self.spawn_identity_matches(id, birth.0, birth.1) {
            return false;
        }
        // The fade owns retirement. Moving the skeleton underground first
        // clips the torso and leaves isolated boots above the terrain.
        if self.rules.motion_rules.enhanced() && self.objects[&id].is_kind_of(KindOf::Infantry) {
            return true;
        }
        let position = self.objects[&id].get_position() - Vec3::Y * sink_rate;
        self.set_owned_object_position_with_effects(id, position, self.timing.frame, effects)
            && self.spawn_identity_matches(id, birth.0, birth.1)
    }

    /// Both authored effect calls run on the installed object and its current
    /// pose. FX and OCL can synchronously invoke other lifecycle callbacks.
    pub(super) fn run_authored_death_fx_and_ocl(
        &mut self,
        id: ObjectId,
        fx: Option<&str>,
        ocl: Option<&str>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.run_authored_death_fx_and_ocl_births(id, fx, ocl, interpreter, effects, &mut Vec::new())
    }

    /// As [`Self::run_authored_death_fx_and_ocl`], also collecting the
    /// objects the OCL created (the Enhanced crash breakup flings them).
    pub(super) fn run_authored_death_fx_and_ocl_births(
        &mut self,
        id: ObjectId,
        fx: Option<&str>,
        ocl: Option<&str>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        births: &mut Vec<ObjectId>,
    ) -> generals_sim::GameLogicResult<bool> {
        let birth = (
            self.objects[&id].display.visual_object_generation,
            self.view.visual_world_epoch,
        );
        if let Some(fx) = fx {
            self.dispatch_fx_list_at_host_object_with_effects(fx, id, None, effects);
        }
        if !self.spawn_identity_matches(id, birth.0, birth.1) {
            return Ok(false);
        }
        if let Some(ocl) = ocl {
            let outcome =
                self.execute_receiving_object_ocl_with_births(ocl, id, interpreter, effects);
            births.extend(outcome.created.iter().map(|(created, _)| *created));
            if let Some(error) = outcome.error {
                return Err(error);
            }
        }
        Ok(self.spawn_identity_matches(id, birth.0, birth.1))
    }
}
