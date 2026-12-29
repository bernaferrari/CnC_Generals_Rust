use super::*;
use crate::command_system::SpecialPowerType;
use crate::game_logic::{
    ActorHandle, CaptureChannelPhase as Phase, CaptureChannelState, CapturePowerKind,
    ScriptPresentationEffects, thing::vary_pack_unpack_duration_ms,
};
use generals_sim::GameLogicResult;

/// A capture can detonate a trap both when preparation starts and when it
/// finishes. Neither the trap nor a defection callback may retarget this use
/// of the ability to a newly admitted object with the same ID.
struct Capture {
    source: ActorHandle,
    target: ActorHandle,
    power: CapturePowerKind,
}

enum CaptureTransition {
    StartPreparation(u32),
    Trigger,
}

impl Capture {
    fn apply(
        self,
        world: &mut GameLogic,
        order: SupportOrder,
        transition: CaptureTransition,
        pack_ms: u32,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        if let CaptureTransition::StartPreparation(duration) = transition {
            self.check_trap(world, effects)?;
            if world.objects.resolve(&self.source).is_none() {
                return Ok(());
            }
            if !self.still_legal(world)
                || !world.start_capture_preparation_with_effects(
                    self.source.id(),
                    self.target.id(),
                    self.power,
                    duration,
                    effects,
                )?
            {
                return world.end_capture_channel(self.source.id());
            }
            // An explicitly instant preparation triggers in the same update.
            if duration != 0 {
                return Ok(());
            }
        }
        let defected = self.trigger(world, effects)?;
        self.start_packing(world, pack_ms)?;
        if defected {
            self.record_defection(world, order);
        }
        Ok(())
    }

    fn check_trap(
        &self,
        world: &mut GameLogic,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        if let Some(target) = world.objects.resolve(&self.target)
            && target.status.booby_trapped
            && world.objects.resolve(&self.source).is_some()
        {
            world.detonate_booby_trap_at_with_effects(
                self.target.id(),
                target.get_position(),
                Some(self.source.id()),
                true,
                false,
                effects,
            )?;
        }
        Ok(())
    }

    fn still_legal(&self, world: &GameLogic) -> bool {
        world.objects.resolve(&self.source).is_some()
            && world.objects.resolve(&self.target).is_some()
            && world.can_unit_capture_building(self.source.id(), self.target.id(), false)
    }

    fn trigger(
        &self,
        world: &mut GameLogic,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        self.check_trap(world, effects)?;
        if world.objects.resolve(&self.source).is_none() {
            return Ok(false);
        }
        // SpecialAbilityUpdate.cpp:1248-1269 awards XP and plays the
        // trigger sound even when the only outcome is an evacuation.
        let source = self.source.id();
        let target = self.target.id();
        world.award_ability_trigger_experience(
            source,
            GameLogic::award_xp_for_capture_trigger(self.power),
        );
        world.queue_capture_trigger_sound(source, self.power);

        if !self.still_legal(world) {
            return Ok(false);
        }
        if world.objects.resolve(&self.target).is_some_and(|building| {
            building
                .thing()
                .template
                .transport
                .garrison_contain_max
                .is_some()
        }) {
            world.evacuate_garrison_for_capture_with_effects(target, effects)?;
            return Ok(false);
        }

        // Warn the former local controller before changing teams. Defection
        // owns refunds, parking propagation, and the capture callbacks.
        world.try_eva_building_stolen(target);
        let Some(team) = world
            .objects
            .resolve(&self.source)
            .and_then(|unit| unit.identity.team_instance_id)
        else {
            return Ok(false);
        };
        world.defect_host_object_with_effects(target, team, 1, effects)
    }

    fn start_packing(&self, world: &mut GameLogic, duration_ms: u32) -> GameLogicResult<()> {
        let Some(unit) = world.objects.resolve_mut(&self.source) else {
            return Ok(());
        };
        if unit.is_alive() {
            let mut audio = crate::game_logic::ObjectAudio::queue(&mut world.queued_audio_events);
            unit.stop_moving(&mut audio);
            unit.set_status_using_ability(false);
            clear_raising_flag_model(unit);
            let duration = vary_pack_unpack_duration_ms(
                duration_ms,
                unit.thing().template.capture.pack_unpack_variation_factor,
                &world.timing.logic_random,
            );
            unit.abilities.interactions.capture_channel =
                Some(CaptureChannelState::new(Phase::Packing, duration));
            unit.set_ai_state(AIState::Capturing, world.timing.frame, &mut audio);
            world.begin_capture_packing_pose(self.source.id(), self.power, true);
        }
        if duration_ms == 0 {
            world.end_capture_channel(self.source.id())?;
        }
        Ok(())
    }

    fn record_defection(&self, world: &mut GameLogic, order: SupportOrder) {
        let player = match order.owner_player_id {
            Some(id) => world.get_player_mut(id),
            None => world.get_player_mut_by_team(order.team),
        };
        if let Some(player) = player {
            player.record_building_capture();
        }
        if self.power == CapturePowerKind::BlackLotus {
            world
                .special_ops
                .unit_abilities
                .hero_abilities
                .record_building_capture();
            if let Some(unit) = world.objects.resolve_mut(&self.source) {
                unit.start_power_recharge(&SpecialPowerType::BlackLotusCaptureBuilding);
            }
        }
        let message = localization::localize("hud.capture.complete", "Building captured");
        world.queue_radar_message_for_team(order.team, message);
    }
}

impl GameLogic {
    pub(super) fn tick_capturing_support_state(
        &mut self,
        order: SupportOrder,
        dt: f32,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let id = order.object_id;
        let (Some(target), Some(unit)) = (order.target_id, self.objects.get(&id)) else {
            return self.end_capture_channel(id);
        };
        let ability = &unit.thing().template.capture;
        let power = ability.power;
        let Some(power_type) = power.special_power_type() else {
            return self.end_capture_channel(id);
        };
        let channel = unit.abilities.interactions.capture_channel;

        // Packing runs after defection, independently of the target's
        // continued existence, controller, and eligibility.
        let waiting = channel.and_then(|step| step.after_elapsed(dt));
        if channel.is_some_and(|step| step.phase == Phase::Packing) {
            if let Some(packing) = waiting {
                self.continue_capture(id, target, packing, &power_type, effects);
                return Ok(());
            }
            return self.end_capture_channel(id);
        }

        // Missing authored durations cannot grant an instant capture.
        let (Some(range), Some(unpack), Some(prepare), Some(pack)) = (
            ability.start_ability_range,
            ability.unpack_time_ms,
            ability.preparation_time_ms,
            ability.pack_time_ms,
        ) else {
            return self.end_capture_channel(id);
        };
        if (channel.is_some() && unit.host_ai_is_moving())
            || !self.can_unit_capture_building(id, target, false)
        {
            return self.end_capture_channel(id);
        }

        if channel.is_none() {
            if order.can_move && !self.special_ability_within_start_range(id, target, range) {
                if let Some(building) = self.objects.get(&target) {
                    self.path_approach_with_state_ignoring(
                        id,
                        building.get_position(),
                        AIState::Capturing,
                        Some(target),
                    );
                }
                return Ok(());
            }
            if unpack > 0 {
                let duration = vary_pack_unpack_duration_ms(
                    unpack,
                    ability.pack_unpack_variation_factor,
                    &self.timing.logic_random,
                );
                if let Some(unit) = self.objects.get_mut(&id) {
                    unit.abilities.interactions.capture_channel =
                        Some(CaptureChannelState::new(Phase::Unpacking, duration));
                }
                self.begin_capture_unpacking_pose(id, power);
                return Ok(());
            }
        }

        if let Some(step) = waiting {
            self.continue_capture(id, target, step, &power_type, effects);
            return Ok(());
        }

        // Only phase transitions cross callbacks. Waiting ticks require
        // neither a retained handle nor a copy of the template.
        let (Some(source), Some(target)) = (self.objects.handle(id), self.objects.handle(target))
        else {
            return self.end_capture_channel(id);
        };
        let capture = Capture {
            source,
            target,
            power,
        };
        let transition = if channel.is_some_and(|step| step.phase == Phase::Preparing) {
            CaptureTransition::Trigger
        } else {
            CaptureTransition::StartPreparation(prepare)
        };
        capture.apply(self, order, transition, pack, effects)
    }

    fn continue_capture(
        &mut self,
        id: ObjectId,
        target: ObjectId,
        step: CaptureChannelState,
        power_type: &SpecialPowerType,
        effects: &ScriptPresentationEffects<'_>,
    ) {
        let Some(unit) = self.objects.get_mut(&id) else {
            return;
        };
        unit.abilities.interactions.capture_channel = Some(step);
        if step.phase != Phase::Preparing {
            return;
        }
        // Infantry restart their reload every preparation frame. Lotus
        // recharges only after a successful defection.
        if unit.thing().template.capture.power != CapturePowerKind::BlackLotus {
            unit.start_power_recharge(power_type);
        }
        let ability = &unit.thing().template.capture;
        if ability.do_fx
            && let Some(duration) = ability.preparation_time_ms
        {
            let frames = step.remaining_seconds
                * game_engine::common::game_common::LOGICFRAMES_PER_SECONDS_REAL;
            self.apply_capture_preparation_flash(
                id,
                target,
                frames.round() as u32,
                CaptureChannelState::preparation_frames(duration),
                effects,
            );
        }
    }
}

impl CaptureChannelState {
    /// A tick consumes at most one active phase. Excess time cannot shorten
    /// the next phase or consume a newly started preparation timer.
    fn after_elapsed(mut self, dt: f32) -> Option<Self> {
        self.remaining_seconds = (self.remaining_seconds - dt.max(0.0)).max(0.0);
        (self.remaining_seconds > CAPTURE_CHANNEL_COMPLETE_EPSILON).then_some(self)
    }
}
