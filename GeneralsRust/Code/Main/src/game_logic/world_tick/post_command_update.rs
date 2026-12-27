//! Operations on the live match used by the simulation's frame schedule.
use super::*;
use crate::platform::MonotonicInstant;
use super::super::FrameTravel;
use crate::game_logic::ScriptPresentationEffects;
use generals_sim::GameLogicResult;
use generals_sim::frame::{CommandPhase, FrameObjectRoster, FrameWorld, LogicFrame};
use generals_sim::recurring::{RecurringUpdate, RecurringUpdates};

pub(super) struct LiveFrame<'world, 'effects> {
    pub(super) logic: &'world mut GameLogic,
    pub(super) travel: FrameTravel,
    pub(super) effects: ScriptPresentationEffects<'effects>,
}

impl FrameWorld for LiveFrame<'_, '_> {
    type CommandBoundary = CommandPhaseYield;

    fn run_early_scripts(&mut self, frame: LogicFrame) -> GameLogicResult<()> {
        let world = &mut self.logic;
        world.tick_work = Default::default();
        world
            .pathfinding_system
            .note_logic_frame(u64::from(frame.number));
        world.refresh_pathfind_ally_masks();
        world
            .evaluate_and_execute_scripts_with_effects(frame.step_seconds, self.effects.reborrow());
        world.team_creation_error().map_or(Ok(()), Err)
    }

    fn time_is_frozen(&self) -> bool {
        self.logic
            .simulation_frozen_with_interpreter(None)
            .expect("the receiving ScriptEngine is restored after early scripting")
    }

    fn has_admitted_clear(&mut self) -> bool {
        self.logic.replay_pending.receiving_clear_command_pending()
    }

    fn continue_from_debug_freeze(&mut self) {
        self.logic
            .force_script_debug_continue(None)
            .expect("the receiving ScriptEngine owns debug continue");
    }

    fn update_terrain(&mut self) -> GameLogicResult<()> {
        self.logic
            .update_owned_water_with_effects(&mut self.effects)?;
        self.logic.refresh_owned_bridge_pathfinder_states();
        let _ = self.logic.refresh_surface_cells_and_water_edge_damage(0.0);
        Ok(())
    }

    fn collect_object_ids(&mut self) -> Vec<ObjectId> {
        let mut ids = std::mem::take(&mut self.logic.frame_object_ids);
        ids.extend(self.logic.objects.registered_keys().copied());
        ids
    }

    fn recycle_object_ids(&mut self, mut ids: Vec<ObjectId>) {
        ids.clear();
        self.logic.frame_object_ids = ids;
    }

    fn dispatch_commands(
        &mut self,
        mode: CommandPhase,
        frame: LogicFrame,
        roster: FrameObjectRoster,
    ) -> Result<FrameObjectRoster, CommandPhaseYield> {
        match mode {
            CommandPhase::Standalone => self.logic.process_commands_with_effects(&mut self.effects),
            CommandPhase::Native => {
                if let Some(batch) = self.logic.admit_native_command_batch() {
                    return self.logic.dispatch_native_command_batch(
                        batch,
                        &mut self.effects,
                        frame,
                        roster,
                    );
                }
                self.logic
                    .process_queued_commands_without_recorder(&mut self.effects);
            }
        }
        Ok(roster)
    }

    fn carry_on(&mut self, phase: &'static str, result: GameLogicResult<()>) -> GameLogicResult<()> {
        self.logic.carry_on(phase, result)
    }

    fn recurring_updates(&mut self) -> &mut RecurringUpdates {
        &mut self.logic.recurring_updates
    }

    fn run_recurring_update(
        &mut self,
        update: RecurringUpdate,
        object_ids: &[ObjectId],
        dt: f32,
    ) -> GameLogicResult<()> {
        self.logic
            .run_frame_recurring_update(update, object_ids, dt, &mut self.effects, &mut self.travel)
    }

    fn update_objects(&mut self, object_ids: &[ObjectId], dt: f32) -> GameLogicResult<()> {
        self.logic
            .run_frame_object_updates(object_ids, dt, &mut self.effects, &mut self.travel)
    }

    fn update_match_ai(&mut self) -> GameLogicResult<()> {
        self.logic.update_match_ai_with_effects(&mut self.effects)?;
        self.logic.team_creation_error().map_or(Ok(()), Err)
    }

    fn dispatch_internal_ai_commands(&mut self, after_reset: bool) {
        // C++ has no second user-command drain: user commands execute once in
        // the command phase (GameLogic.cpp:3669) and the list resets at frame
        // end (GameLogic.cpp:3765). Only internally generated commands can be
        // in the queue here — user input is admitted between frames, never
        // during the logic update, and the command phase emptied the queue
        // before object updates ran. The producers are the match AI itself:
        // special-power casts (ai/combat.rs) and bridge-repair dozer orders
        // (ai/postmilitary_owner.rs), whose C++ equivalents run synchronously
        // inside the AI update (AIGroup.cpp doSpecialPowerAtLocation;
        // AIPlayer.cpp:2327 aiRepair(..., CMD_FROM_AI)), so executing them
        // here matches the C++ frame position. A reset drains only the
        // retained world queue. Its new Recorder has not admitted another
        // batch while this frame is still in progress.
        if after_reset {
            self.logic
                .process_queued_commands_without_recorder(&mut self.effects);
        } else {
            self.logic.process_commands_with_effects(&mut self.effects);
        }
    }

    fn update_production(&mut self, dt: f32) -> GameLogicResult<()> {
        self.logic.run_frame_production(dt, &mut self.effects)
    }

    fn update_sale_completion(&mut self) -> GameLogicResult<()> {
        // C++ TheBuildAssistant->UPDATE() runs every frame in this position.
        self.logic.update_sell_list_with_effects(&mut self.effects);
        Ok(())
    }

    fn update_economy(&mut self, dt: f32) -> GameLogicResult<()> {
        self.logic.run_frame_economy(dt, &mut self.effects)
    }

    fn update_partition(&mut self) -> GameLogicResult<()> {
        let started = MonotonicInstant::now();
        self.logic
            .update_owned_partition_within_services_with_effects(&mut self.effects)?;
        self.logic.tick_work.partition_us = started.elapsed().as_micros() as u64;
        Ok(())
    }

    fn retire_objects(&mut self) -> GameLogicResult<()> {
        self.logic.run_frame_retirements(&mut self.effects)
    }

    fn update_weapons(&mut self) -> GameLogicResult<()> {
        self.logic
            .apply_owned_projectileless_delayed_damage_with_effects(&mut self.effects)
    }

    fn evaluate_victory(&mut self) -> GameLogicResult<()> {
        self.logic
            .evaluate_victory_condition_with_effects(&mut self.effects)
            .map(|_| ())
    }

    fn expire_disabled_statuses(&mut self) {
        self.logic
            .expire_owned_disabled_statuses_with_effects(&mut self.effects);
        self.logic.check_bridge_disabled_statuses();
    }

    fn update_visibility(&mut self) {
        let started = MonotonicInstant::now();
        self.logic.update_main_crate_vision();
        self.logic.tick_work.vision_us = started.elapsed().as_micros() as u64;
        self.logic
            .host_radar_sync_live_objects_with_effects(&mut self.effects);
    }
}

impl GameLogic {
    /// Settle after each completed simulation tick. Rendering a batch as
    /// one scene must never change which bodies participate in contacts.
    /// Registration, targeting and spatial membership stay live at rest.
    pub(crate) fn settle_ground_units(&mut self) {
        let frame = self.frame;
        self.objects.settle(|o| {
            // Autonomous modules have their own deadlines and callbacks.
            if !(o.is_kind_of(KindOf::Infantry) || o.is_kind_of(KindOf::Vehicle))
                || o.is_kind_of(KindOf::Aircraft)
                || o.is_kind_of(KindOf::Drone)
                || o.has_portable_overlord_addon()
                || o.is_kind_of(KindOf::Structure)
                || o.is_kind_of(KindOf::Immobile)
                || o.is_kind_of(KindOf::FSInternetCenter)
                || o.plays(crate::game_logic::Role::SpyVision)
                || o.is_kind_of(KindOf::DemoTrap)
                || o.is_kind_of(KindOf::Mine)
                || o.mine_data.is_some()
                || o.camo_stealth_look != 0
                || o.can_repair()
                || o.transport_movement().pending_evacuate
                || o.is_battle_bus_transport
                || o.assault_transport.is_some()
                || o.payload.countermeasure_flare
                || o.payload.countermeasure_flare_expires_frame.is_some()
                || o.deploy_style.is_some()
                || o.command_button_hunt.is_some()
                || o.disguise.shown_template.is_some()
                || o.disguise.pending_template.is_some()
                || o.status.masked
                || !o.contained_unit_ids().is_empty()
                || o.thing()
                    .template
                    .radar_upgrade_rules
                    .as_ref()
                    .is_some_and(|r| !r.is_empty())
                || !o.applied_modules.pending_radar_disabled_edges.is_empty()
                || o.status.effectively_dead
                || o.status.sold
                || o.loose.is_some()
                // The surface pass reads only awake bodies. Even an otherwise
                // idle hull can radiate heat or leave a cooling skid.
                || o.crash_skid.is_some()
                || o.structure_collapse_data.is_some()
                || o.emits_surface_heat()
                || o.debris_draw.is_some()
                || o.topple_data.is_some()
                || o.structure_topple_data.is_some()
                || o.attack_priority_set.is_some()
            {
                return false;
            }
            // Commands, transient statuses and attachment state.
            if !o.is_alive()
                || o.has_disabled_type()
                || o.status.destroyed
                || o.contained_by.is_some()
                || o.is_physics_held()
                || o.status.airborne_target
                || o.status.moving
                || o.status.under_construction
                || o.status.selected
                || o.status.stealthed
                || o.status.disguised
                || o.status.detected
                || o.status.using_ability
                || o.status.attacking
                || o.status.is_aiming_weapon
                || o.status.is_firing_weapon
            {
                return false;
            }
            if o.ai_state() != AIState::Idle
                || o.target.is_some()
                || o.target_location.is_some()
                || o.is_hunting()
                || o.is_attack_path
                || o.has_temporary_ai_move()
                || o.face_active()
                || o.has_guard_quick_exit_overlay()
                || o.idle_mood_reset_pending
                || o.unit_ai_runtime.machine().idle_initialized
                || o.waiting_for_path
                || o.pending_quick_path_goal
                || o.queue_for_path_frame != 0
                // An idle hull keeps the route it last drove. Only `moving`,
                // checked above, says that it still follows one.
                || o.movement_goal_object().is_some()
                || o.unit_ai_runtime.panic().is_some()
                || o.unit_ai_runtime.wander().is_some()
                || o.unit_ai_runtime.linked_waypoint().is_some()
            {
                return false;
            }
            // A resting contact must have no residual impulse or landing.
            if o.movement.velocity.length_squared() > 1e-6
                || o.physics_accel != glam::Vec3::ZERO
                || (o.get_position().y - o.ground_height).abs() > 0.01
                || o.shock.stun_frames != 0
                || o.landing_bounce.audio_pending != 0
                || o.physics_motion.allow_to_fall
                || o.physics_motion.pending_ground_collide
                || o.movement_yield.move_away_frames != 0
                || o.is_blocked_and_stuck
                || o.is_parachuting()
                || o.status.rappelling
                || o.min_speed > 0.
                || o.is_above_terrain()
                || o.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
            {
                return false;
            }
            if o.health.current != o.health.maximum
                || o.last_damage_source.is_some()
                || o.poisoned_behavior.is_some()
                || o.defection_helper.is_some()
                || o.lifetime_update.is_some()
                || o.slow_death.is_some()
                || o.fire_weapon_power.is_some()
                || o.death_effects.pending_death_fx.is_some()
                || !o.death_effects.pending_transition_damage_fx.is_empty()
                || o.native_lifecycle
                    .as_ref()
                    .is_some_and(|l| !l.states.is_empty())
                || o.bone_fx_damage.is_some()
                || o.ai_death_pending()
                || o.thing().template.pilot_find_vehicle.is_some()
                || o.can_construct()
                || o.detector.enabled
                || o.stealth_update_runs()
                || !o.turret_at_rest()
                || o.alt_turret_runtime.is_some()
                || o.weapon.is_none()
            {
                return false;
            }
            // Paused powers only resume through a write. Active reloads,
            // delayed fire and readiness transitions must keep ticking.
            if o.pending_weapon_fire_commit.is_some()
                || o.fire_sound_loop_until_frame > frame
                || o.sole_healing_benefactor.is_some()
                || (0..3).any(|slot| {
                    o.weapon_slot(slot).is_some_and(|weapon| {
                        weapon.reloading_clip || weapon.next_fire_frame > frame
                    })
                })
                || o.prone_timer > 0.
                || o.cheer_timer > 0.
                || o.emoticon.frames_left > 0
                || o.selection_flash.is_flashing()
                || (o.special_power_cooldown_remaining > 0.
                    && o.special_powers.authored_special_power_timers.is_empty())
                || o.special_powers.authored_special_power_timers
                    .values()
                    .any(|&(time, pauses)| time > 0. && pauses == 0)
                || !o.special_powers.cooldowns.is_empty()
                || o.status.faerie_fire
                || o.status.eject_invulnerable
                || o.weapon_bonus_frenzy
                || o.frame_to_force_reload != 0
                || o.continuous_fire_coast_until_frame != 0
                || (o.last_fire_frame != 0 && frame.wrapping_sub(o.last_fire_frame) < 120)
                || o.status.disguise_transition_frames > 0
                || !o.status_damage_tracked.is_empty()
                || o.hacker_disable_channel.is_some()
                || o.containment_door.remaining() != 0
                || o.player_who_entered.is_some()
            {
                return false;
            }
            #[cfg(feature = "game_client")]
            if let Some(changes) = self.worker_pose_changes.as_mut() {
                changes.settled.insert(o.id);
            }
            true
        });
    }

    /// A previously sleeping row can be shared. A row that just stopped
    /// may have new orders, facing or health even at an identical position.
    pub(crate) fn can_reuse_resting_draw(&self, id: &ObjectId) -> bool {
        #[cfg(feature = "game_client")]
        if self.worker_pose_changes.as_ref().is_some_and(|c| c.settled.contains(id)) {
            return false;
        }
        self.objects.is_resting(id)
    }

    fn run_frame_recurring_update(
        &mut self,
        update: RecurringUpdate,
        object_ids: &[ObjectId],
        dt: f32,
        ui: &mut ScriptPresentationEffects<'_>,
        travel: &mut FrameTravel,
    ) -> GameLogicResult<()> {
        match update {
            RecurringUpdate::Construction => {
                let _ = self.update_construction_with_effects(object_ids, dt, ui);
            }
            RecurringUpdate::DozerBoredRepair => {
                let _ = self.update_dozer_bored_repair();
            }
            RecurringUpdate::RebuildHoles => {
                let _ = self.update_rebuild_holes_with_effects(ui);
            }
            RecurringUpdate::Movement => {
                let started = MonotonicInstant::now();
                // C++ AIUpdate updates the active state before
                // AIUpdate::doLocomotor. Panic continuation must therefore
                // inspect the path completed by the preceding locomotor
                // pass, then install the next waypoint before this pass.
                // Wander state entry happens in the script action itself;
                // its periodic work belongs to the simulation, after the
                // freeze gate, not to each unrelated script action.
                //
                // Coalesce the movement sub-pass membership checks into one
                // read scan so inert static props/trees/buildings are touched
                // once instead of 10+ times across every movement sub-phase.
                let mut mobile_ids = std::mem::take(&mut self.movement_mobile_ids_scratch);
                mobile_ids.clear();
                let in_flight = !self.combat_system.get_projectiles().is_empty();
                let mut waypoint_clear_ids: Vec<ObjectId> = Vec::new();
                let mut panic_ids: Vec<ObjectId> = Vec::new();
                let mut guard_ids: Vec<ObjectId> = Vec::new();
                let mut pre_loco_ids: Vec<ObjectId> = Vec::new();
                let mut has_wander = false;
                for (id, obj) in self.objects.active_frame(object_ids) {
                    if obj.unit_ai_runtime.wander().is_some() {
                        has_wander = true;
                    }
                    if obj.completed_waypoint_id.is_some()
                        || !obj.completed_waypoint_labels.is_empty()
                    {
                        waypoint_clear_ids.push(id);
                    }
                    if obj.unit_ai_runtime.panic().is_some() {
                        panic_ids.push(id);
                    }
                    if obj.is_alive()
                        && (matches!(
                            obj.ai_state(),
                            AIState::GuardingArea | AIState::GuardingObject
                        ) || obj.has_guard_quick_exit_overlay())
                    {
                        guard_ids.push(id);
                    }
                    if obj.unit_ai_runtime.linked_waypoint().is_some()
                        || obj.has_active_selected_follow_path()
                        || !obj.movement.path.is_empty()
                        || obj.is_blocked_and_stuck
                    {
                        pre_loco_ids.push(id);
                    }
                    // The strike flies its own missiles. A second hand on the
                    // same missile throws it off the map.
                    if obj.payload.a10_strike_missile {
                    } else if !obj.is_kind_of(KindOf::Immobile)
                        || obj.transport_movement().state.is_some()
                        || obj.pending_quick_path_goal
                        || obj.movement_goal_object().is_some()
                        || obj.is_kind_of(KindOf::Projectile)
                        || obj.requested_destination.is_some()
                    {
                        if in_flight {
                            travel.observe(obj);
                        }
                        mobile_ids.push(id);
                    }
                }
                if has_wander {
                    self.tick_host_wander_in_place();
                }
                if !waypoint_clear_ids.is_empty() {
                    self.begin_host_waypoint_ai_observations(&waypoint_clear_ids);
                }
                let result = (|| -> GameLogicResult<()> {
                    if !panic_ids.is_empty() {
                        let done = self.tick_host_panic_states_with_effects(&panic_ids, ui);
                        self.carry_on("tick_host_panic_states_with_effects", done)?;
                    }
                    if !guard_ids.is_empty() {
                        let done = self.tick_host_guard_states_with_effects(&guard_ids, ui);
                        self.carry_on("tick_host_guard_states_with_effects", done)?;
                    }
                    if !pre_loco_ids.is_empty() {
                        let done = self.tick_host_pre_locomotor_movement_states(&pre_loco_ids, ui);
                        self.carry_on("tick_host_pre_locomotor_movement_states", done)?;
                    }
                    self.update_movement_with_effects(&mobile_ids, dt, ui)
                })();
                mobile_ids.clear();
                self.movement_mobile_ids_scratch = mobile_ids;
                self.tick_work.movement_us = started.elapsed().as_micros() as u64;
                result?;
            }
            RecurringUpdate::FrameBoundary => {}
        }
        Ok(())
    }

    pub(in crate::game_logic) const GUN_CONTACT: u64 = 1 << 49;
    pub(in crate::game_logic) const FIRE_CLOCK: u64 = 1 << 50;
    pub(in crate::game_logic) const STUN_OR_LANDING: u64 = 1 << 51;
    pub(in crate::game_logic) const DEBRIS: u64 = 1 << 52;
    pub(in crate::game_logic) const AIR_OBSTACLE: u64 = 1 << 47;
    pub(in crate::game_logic) const AIRCRAFT_WAKE: u64 = 1 << 48;
    pub(in crate::game_logic) const STATE_PARTICLES: u64 = 1 << 46;
    pub(in crate::game_logic) const RADIATION_FIELD: u64 = 1;
    pub(in crate::game_logic) const TOXIN_FIELD: u64 = 1 << 1;
    pub(in crate::game_logic) const FIRE_FIELD: u64 = 1 << 2;

    pub(in crate::game_logic) fn object_activity(obj: &crate::game_logic::Object) -> u64 {
        use crate::game_logic::host_deliver_payload::CargoPayload;
        let mut mask = 0u64;
        let tmpl = obj.get_template();
        if obj.is_kind_of(crate::game_logic::KindOf::Structure) {
            mask |= Self::AIR_OBSTACLE;
        }
        if obj.is_kind_of(crate::game_logic::KindOf::Aircraft) {
            mask |= Self::AIRCRAFT_WAKE;
        }
        if obj.shock.stun_frames > 0 || obj.landing_bounce.audio_pending > 0 {
            mask |= Self::STUN_OR_LANDING;
        }
        if obj.debris_draw.is_some() {
            mask |= Self::DEBRIS;
        }
        if super::super::contact_geometry::TrafficShape::has_gun(obj) {
            mask |= Self::GUN_CONTACT;
        }
        if tmpl.receiving_object_definition.is_none()
            || (tmpl.has_particle_sys_bones
                && (tmpl.has_default_particle_sys_bones
                    || obj.model_condition_bits & tmpl.particle_sys_bone_condition_mask != 0))
        {
            mask |= Self::STATE_PARTICLES;
        }
        // Fast branchless precheck for rare dynamic bool flags (all false
        // on 99%+ of objects in ordinary skirmishes).
        let rare_bool = u8::from(obj.area_effect.nuke_radiation_field)
            | u8::from(obj.area_effect.anthrax_toxin_field)
            | u8::from(obj.area_effect.inferno_fire_field)
            | u8::from(obj.overcharge_enabled)
            | u8::from(obj.payload.carpet_bomb_payload)
            | u8::from(obj.payload.anthrax_bomb_payload)
            | u8::from(obj.angry_mob_member)
            | u8::from(obj.payload.helix_napalm_bomb_projectile)
            | u8::from(obj.payload.aurora_bomb_projectile)
            | u8::from(obj.area_effect.firewall_segment)
            | u8::from(obj.payload.spectre_howitzer_shell)
            | u8::from(obj.area_effect.particle_orbital_laser)
            | u8::from(obj.area_effect.particle_connector_laser)
            | u8::from(obj.area_effect.particle_trail_remnant)
            | u8::from(obj.payload.booby_trap_special)
            | u8::from(obj.area_effect.radar_van_ping)
            | u8::from(obj.area_effect.spy_satellite_ping)
            | u8::from(obj.payload.leaflet_container)
            | u8::from(obj.payload.daisy_cutter_bomb)
            | u8::from(obj.payload.cluster_mines_bomb)
            | u8::from(obj.payload.paradrop_parachute);
        if rare_bool != 0 {
            if obj.area_effect.nuke_radiation_field {
                mask |= Self::RADIATION_FIELD;
            }
            if obj.area_effect.anthrax_toxin_field {
                mask |= Self::TOXIN_FIELD;
            }
            if obj.area_effect.inferno_fire_field {
                mask |= Self::FIRE_FIELD;
            }
            if obj.overcharge_enabled {
                mask |= 1 << 6;
            }
            if obj.payload.carpet_bomb_payload {
                mask |= 1 << 18;
            }
            if obj.payload.anthrax_bomb_payload {
                mask |= 1 << 19;
            }
            if obj.angry_mob_member {
                mask |= 1 << 27;
            }
            if obj.payload.helix_napalm_bomb_projectile {
                mask |= 1 << 28;
            }
            if obj.payload.aurora_bomb_projectile {
                mask |= 1 << 29;
            }
            if obj.area_effect.firewall_segment {
                mask |= 1 << 30;
            }
            if obj.payload.spectre_howitzer_shell
                || obj.area_effect.particle_orbital_laser
                || obj.area_effect.particle_connector_laser
                || obj.area_effect.particle_trail_remnant
            {
                mask |= 1 << 33;
            }
            if obj.payload.booby_trap_special {
                mask |= 1 << 34;
            }
            if obj.area_effect.radar_van_ping {
                mask |= 1 << 36;
            }
            if obj.area_effect.spy_satellite_ping {
                mask |= 1 << 37;
            }
            if obj.payload.leaflet_container {
                mask |= 1 << 41;
            }
            if obj.payload.daisy_cutter_bomb {
                mask |= 1 << 42;
            }
            if obj.payload.cluster_mines_bomb {
                mask |= 1 << 43;
            }
            if obj.payload.paradrop_parachute {
                mask |= 1 << 44;
            }
        }
        // Fast branchless precheck for rare dynamic Option modules.
        let rare_opt = u8::from(obj.fire_spread.is_some())
            | u8::from(obj.base_regenerate.is_some())
            | u8::from(obj.animation_steering.is_some())
            | u8::from(obj.float_update.is_some())
            | u8::from(obj.prone_update.is_some())
            | u8::from(obj.radius_decal_update.is_some())
            | u8::from(obj.smart_bomb_target_homing.is_some())
            | u8::from(obj.spectre_gunship_update.is_some())
            | u8::from(obj.fuel_air_gas_slow_death.is_some())
            | u8::from(obj.default_auto_heal.is_some())
            | u8::from(obj.mine_data.is_some())
            | u8::from(obj.scud_storm_missile_flight.is_some())
            | u8::from(obj.artillery_barrage_transport.is_some())
            | u8::from(obj.a10_strike_transport.is_some())
            | u8::from(obj.payload.leaflet_transport_target.is_some())
            | u8::from(obj.payload.paradrop_transport_target.is_some());
        if rare_opt != 0 {
            if let Some(fire) = obj.fire_spread.as_ref().filter(|_| !obj.status.destroyed) {
                // Keep the broad gate: an initially cold tree can be ignited
                // after the mask snapshot but before this tick's fire pass.
                mask |= 1 << 9;
                if fire.is_aflame() || (fire.spread_enabled && fire.next_spread_frame != u32::MAX) {
                    mask |= Self::FIRE_CLOCK;
                }
            }
            if obj.base_regenerate.is_some() {
                mask |= 1 << 10;
            }
            if obj.animation_steering.is_some() {
                mask |= 1 << 11;
            }
            if obj.float_update.is_some() {
                mask |= 1 << 12;
            }
            if obj.prone_update.is_some() {
                mask |= 1 << 13;
            }
            if obj.radius_decal_update.is_some() {
                mask |= 1 << 14;
            }
            if obj.smart_bomb_target_homing.is_some() {
                mask |= 1 << 15;
            }
            if obj.spectre_gunship_update.is_some() {
                mask |= 1 << 16;
            }
            if obj.fuel_air_gas_slow_death.is_some() {
                mask |= 1 << 17;
            }
            if !obj.status.effectively_dead && obj.default_auto_heal.is_some() {
                mask |= 1 << 26;
            }
            if obj.mine_data.is_some() {
                mask |= 1 << 34;
            }
            if obj.scud_storm_missile_flight.is_some() {
                mask |= 1 << 38;
            }
            if obj.artillery_barrage_transport.is_some() {
                mask |= 1 << 39;
            }
            if obj.a10_strike_transport.is_some() {
                mask |= 1 << 40;
            }
            if obj.payload.leaflet_transport_target.is_some() {
                mask |= 1 << 41;
            }
            if obj.payload.paradrop_transport_target.is_some() {
                mask |= 1 << 44;
            }
        }
        if !obj.initial_transport_payload_created
            && (obj.is_listening_outpost_transport
                || obj.is_troop_crawler_transport
                || tmpl.contain_module.kind == crate::game_logic::ContainModuleKind::RiderChange)
        {
            mask |= 1 << 4;
        }
        if !obj.occupants.is_empty() {
            mask |= 1 << 5;
        }
        if obj.has_tensile_formation() {
            mask |= 1 << 8;
        }
        if obj.cargo_delivery.is_some() {
            match obj.cargo_payload() {
                Some(CargoPayload::CarpetBombs) => mask |= 1 << 18,
                Some(CargoPayload::Anthrax(_)) => mask |= 1 << 19,
                Some(CargoPayload::DaisyCutter(_)) => mask |= 1 << 42,
                Some(CargoPayload::ClusterMines) => mask |= 1 << 43,
                _ => {}
            }
        }
        if !obj.spawn_behavior.child_births().is_empty() {
            mask |= 1 << 27;
        }
        if obj.remote_charge_planter().is_some() {
            mask |= 1 << 34;
        }

        // Static template bits: precomputed at admission for retail INI
        // definitions, collapsing 10 template checks into bitwise ORs.
        if let Some(uncond) = tmpl.static_frame_mask {
            if tmpl.matches_name(&obj.template_name) {
                mask |= uncond;
                let live = tmpl.static_live_frame_mask;
                if live != 0 {
                    if !obj.status.effectively_dead {
                        mask |= live & ((1 << 3) | (1 << 24));
                    }
                    if obj.is_alive() {
                        mask |= live & (1 << 23);
                    }
                    if !obj.status.destroyed {
                        mask |= live & (1 << 25);
                    }
                }
                return mask;
            }
        }
        if !obj.status.effectively_dead
            && tmpl
                .receiving_client_template
                .as_ref()
                .is_some_and(|t| t.has_whole_player_auto_heal())
        {
            mask |= 1 << 3;
        }
        if tmpl.horde_update.is_some() {
            mask |= 1 << 7;
        }
        if !tmpl.railed_path_prefix_name.is_empty()
            && tmpl.dock_kind == crate::game_logic::DockKind::RailedTransport
        {
            mask |= 1 << 20;
        }
        if tmpl
            .receiving_client_template
            .as_ref()
            .is_some_and(|t| t.railed_dock.is_some())
        {
            mask |= 1 << 21;
        }
        if tmpl.production_exit_metadata.is_some_and(|m| m.is_queue()) {
            mask |= 1 << 22;
        }
        let need_ambulance = obj.is_alive();

        let wave_guide_kind = obj.is_kind_of(crate::game_logic::KindOf::WaveGuide);
        if wave_guide_kind {
            mask |= 1 << 32;
        }
        let need_wave_guide_traits = !wave_guide_kind;
        if need_ambulance || need_wave_guide_traits {
            if need_ambulance
                && obj.plays(crate::game_logic::Role::Ambulance)
            {
                mask |= 1 << 23;
            }
            if need_wave_guide_traits
                && obj.plays(crate::game_logic::Role::WaveGuide)
            {
                mask |= 1 << 32;
            }
        }
        if !obj.status.effectively_dead
            && tmpl.receiving_object_definition.is_some()
            && tmpl.has_point_defense_laser != Some(false)
        {
            mask |= 1 << 24;
        }
        if !obj.status.destroyed
            && tmpl
                .receiving_client_template
                .as_ref()
                .is_some_and(|t| t.spawn_behavior().is_some())
        {
            mask |= 1 << 25;
        }
        let is_propaganda = match tmpl.has_propaganda_tower_behavior {
            Some(has) => has,
            None => {
                obj.authors_behavior_module("PropagandaTowerBehavior")
                    || (tmpl.receiving_object_definition.is_none()
                        && obj.plays(crate::game_logic::Role::PropagandaTower))
            }
        };
        if is_propaganda {
            mask |= 1 << 31;
        }
        if obj.plays(crate::game_logic::Role::MicrowaveTank) {
            mask |= 1 << 35;
        }
        if (tmpl
            .receiving_client_template
            .as_ref()
            .is_some_and(|t| t.railroad.is_some())
            || (tmpl.receiving_client_template.is_none()
                && crate::game_logic::host_railroad::is_railroad_template(&obj.template_name)))
        {
            mask |= 1 << 45;
        }
        mask
    }

    fn run_frame_object_updates(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
        ui: &mut ScriptPresentationEffects<'_>,
        travel: &mut FrameTravel,
    ) -> GameLogicResult<()> {
        const BIT_WHOLE_PLAYER_HEAL: u64 = 1 << 3;
        const BIT_INITIAL_TRANSPORT_PAYLOAD: u64 = 1 << 4;
        const BIT_OCCUPANTS: u64 = 1 << 5;
        const BIT_OVERCHARGE: u64 = 1 << 6;
        const BIT_HORDE: u64 = 1 << 7;
        const BIT_TENSILE: u64 = 1 << 8;
        const BIT_FIRE_SPREAD: u64 = 1 << 9;
        const BIT_BASE_REGEN: u64 = 1 << 10;
        const BIT_ANIM_STEER: u64 = 1 << 11;
        const BIT_FLOAT: u64 = 1 << 12;
        const BIT_PRONE: u64 = 1 << 13;
        const BIT_RADIUS_DECAL: u64 = 1 << 14;
        const BIT_SMART_BOMB: u64 = 1 << 15;
        const BIT_SPECTRE: u64 = 1 << 16;
        const BIT_FUEL_AIR: u64 = 1 << 17;
        const BIT_CARPET_BOMB: u64 = 1 << 18;
        const BIT_ANTHRAX_BOMB: u64 = 1 << 19;
        const BIT_RAILED_TRANSPORT: u64 = 1 << 20;
        const BIT_RAILED_DOCK: u64 = 1 << 21;
        const BIT_QUEUE_EXIT: u64 = 1 << 22;
        const BIT_AMBULANCE: u64 = 1 << 23;
        const BIT_POINT_DEFENSE: u64 = 1 << 24;
        const BIT_SPAWN_BEHAVIOR: u64 = 1 << 25;
        const BIT_DEFAULT_AUTO_HEAL: u64 = 1 << 26;
        const BIT_ANGRY_MOB: u64 = 1 << 27;
        const BIT_HELIX_NAPALM_PROJ: u64 = 1 << 28;
        const BIT_AURORA_BOMB_PROJ: u64 = 1 << 29;
        const BIT_FIREWALL_SEG: u64 = 1 << 30;
        const BIT_PROPAGANDA_TOWER: u64 = 1 << 31;
        const BIT_WAVE_GUIDE: u64 = 1 << 32;
        const BIT_SUPERWEAPON_FX_OBJ: u64 = 1 << 33;
        const BIT_MINES_AND_TRAPS: u64 = 1 << 34;
        const BIT_MICROWAVE: u64 = 1 << 35;
        const BIT_RADAR_VAN_PING: u64 = 1 << 36;
        const BIT_SPY_SAT_PING: u64 = 1 << 37;
        const BIT_SCUD_FLIGHT: u64 = 1 << 38;
        const BIT_ARTILLERY_FLIGHT: u64 = 1 << 39;
        const BIT_A10_FLIGHT: u64 = 1 << 40;
        const BIT_LEAFLET_FLIGHT: u64 = 1 << 41;
        const BIT_DAISY_CUTTER_FLIGHT: u64 = 1 << 42;
        const BIT_CLUSTER_MINES_FLIGHT: u64 = 1 << 43;
        const BIT_PARADROP_FLIGHT: u64 = 1 << 44;
        const BIT_RAILROAD: u64 = 1 << 45;

        let mut active_mask = self.objects.active_mask();
        let mut mask_next_id = self.object_ids.next();
        macro_rules! has_active {
            ($bit:expr) => {{
                let cur_next_id = self.object_ids.next();
                if cur_next_id != mask_next_id {
                    active_mask = self.objects.active_mask();
                    mask_next_id = cur_next_id;
                }
                (active_mask & $bit) != 0
            }};
        }

        // Host superweapon: complete queued DaisyCutter / A10 / Scud /
        // ParticleCannon / NuclearMissile / AnthraxBomb / SpectreGunship /
        // CarpetBomb / ArtilleryBarrage / CruiseMissile strikes (area / line /
        // multi-shell / loft-MOAB damage + nuke radiation / anthrax toxin /
        // spectre orbit). Fail-closed vs full OCL aircraft / NeutronMissileUpdate
        // / PoisonField stack / B52 DeliverPayload / door loft path.
        {
            self.update_special_power_strikes_with_mask(
                ui,
                active_mask & BIT_WAVE_GUIDE != 0,
                active_mask & BIT_SUPERWEAPON_FX_OBJ != 0,
            )?;
        }
        // Resolve new field objects only when a strike spawned radiation.
        if !self
            .special_power_strikes
            .radiation_spawned_this_frame()
            .is_empty()
        {
            self.spawn_nuke_radiation_field_objects_for_new_fields_with_effects(ui);
        }
        if has_active!(Self::RADIATION_FIELD) {
            let done = self.update_nuke_radiation_field_objects_with_effects(ui);
            self.carry_on("update_nuke_radiation_field_objects_with_effects", done)?;
        }
        // Gate: mirror of the radiation gate above, for toxin fields.
        if !self
            .special_power_strikes
            .toxin_spawned_this_frame()
            .is_empty()
        {
            self.spawn_anthrax_toxin_field_objects_for_new_fields_with_effects(ui);
        }
        if has_active!(Self::TOXIN_FIELD) {
            let done = self.update_anthrax_toxin_field_objects_with_effects(ui);
            self.carry_on("update_anthrax_toxin_field_objects_with_effects", done)?;
        }

        // Host America Paradrop: spawn infantry after approach delay.
        // Fail-closed vs full OCL cargo plane / parachute payload path.
        if has_active!(BIT_PARADROP_FLIGHT) || self.host_paradrops.mission_count() > 0 {
            self.update_paradrop_cargo_planes_with_effects(ui);
        }
        // Gate: zero paradrop missions -> clear_frame_events/plan_due_drops
        // are provable no-ops (events are pushed only alongside a mission
        // insert; the missions map is insert-only). Skip the pass.
        if self.host_paradrops.mission_count() > 0 {
            self.update_paradrops_with_effects(ui);
        }

        // Host DeliverPayload cargo: DropDelay-staggered spawn of payload
        // units at location (Supply Drop Zone crates). Fail-closed vs full aircraft.
        // Gate: zero deliver-payload missions -> frame-event clears, the
        // cargo-flight tick, and the spawn plan are provable no-ops (all
        // side queues are populated only alongside a mission insert).
        if self.host_deliver_payloads.mission_count() > 0 {
            self.update_deliver_payloads_with_effects(ui);
        }

        // Host MoneyCrateCollide: unit + BuildingPickup cash collect.
        {
            self.update_money_crate_collides_with_effects(ui);
        }

        // Host GLA Rebel Ambush residual: leftover OCLSpecialPower CreateObject
        // (science UpgradeOCL) plus FadeIn/DiesOnBadLand after the fire-frame spawn.
        // Gate: zero ambush missions -> fade-clear drain and spawn plan are
        // provable no-ops (pending_fade_clears is pushed only after a live
        // ambush spawn, which requires a mission).
        if self.host_ambushes.mission_count() > 0 {
            self.update_ambushes_with_effects(ui);
        }

        // Host USA Leaflet Drop: the B52 payload falls, HeightDie
        // kills the LeafletContainer, and LeafletDropBehavior::onDie applies
        // one enemy infantry/vehicle disable pulse at that death position.
        if has_active!(BIT_LEAFLET_FLIGHT) {
            self.update_leaflet_b52_flights_with_effects(ui);
        }
        // Zero leaflet missions means there is no registry frame-event state to
        // clear. Area disabling itself is object-death-driven, not time-driven.
        if self.host_leaflet_drops.mission_count() > 0 {
            self.update_leaflet_drops();
        }

        // Host GLA Sneak Attack: spawn tunnel + shockwave after Lifetime delay.
        // Fail-closed vs full OCL Start animation / TunnelContain path.
        // Gate: zero sneak-attack missions -> shockwave drain and spawn plan
        // are provable no-ops (pending_shockwaves is pushed only alongside a
        // mission insert).
        if self.host_sneak_attacks.mission_count() > 0 {
            let done = self.update_sneak_attacks_with_effects(ui);
            self.carry_on("update_sneak_attacks_with_effects", done)?;
        }

        // Host mine / demo-trap: proximity trigger + timed detonation.
        // Fail-closed vs full MinefieldBehavior / DemoTrapUpdate modules.
        if has_active!(BIT_MINES_AND_TRAPS) || self.booby_trap.plants().next().is_some() {
            let done = self.update_mines_and_demo_traps_with_effects(ui);
            self.carry_on("update_mines_and_demo_traps_with_effects", done)?;
        }

        // Host USA Ambulance AutoHeal: heal ally infantry in radius.
        // Fail-closed vs full AutoHealBehavior particle / world-anim pulse FX.
        if has_active!(BIT_AMBULANCE) {
            let done = self.update_ambulance_auto_heal_with_effects(dt, ui);
            self.carry_on("update_ambulance_auto_heal_with_effects", done)?;
        }
        if has_active!(BIT_DEFAULT_AUTO_HEAL) {
            let done = self.update_default_auto_heal_with_effects(ui);
            self.carry_on("update_default_auto_heal_with_effects", done)?;
        }
        // C++ AutoHealBehavior AffectsWholePlayer=Yes (TechHospital/TechRepairBay):
        // scan same-controlling-player objects and pulse matching damaged kinds.
        if has_active!(BIT_WHOLE_PLAYER_HEAL) {
            let done = self.update_whole_player_auto_heal_with_effects(dt, ui);
            self.carry_on("update_whole_player_auto_heal_with_effects", done)?;
        }
        // First TransportContain update creates InitialPayload before rider
        // regeneration. This Result must reach the native tick's caller.
        if has_active!(BIT_INITIAL_TRANSPORT_PAYLOAD) {
            let done = self.update_initial_transport_payloads_with_effects(ui);
            self.carry_on("update_initial_transport_payloads_with_effects", done)?;
        }
        // C++ TransportContain::update HealthRegen%PerSec on embarked riders.
        if has_active!(BIT_OCCUPANTS) {
            let done = self.update_transport_health_regen_with_effects(dt, ui);
            self.carry_on("update_transport_health_regen_with_effects", done)?;
        }

        // Host China Propaganda / Speaker Tower: heal + ENTHUSIASTIC buff.
        // Fail-closed vs full PropagandaTowerBehavior sole-benefactor / PulseFX matrix.
        if has_active!(BIT_PROPAGANDA_TOWER) {
            let done = self.update_propaganda_tower_pulse_with_effects(dt, ui);
            self.carry_on("update_propaganda_tower_pulse_with_effects", done)?;
        }
        if has_active!(BIT_OVERCHARGE) {
            let done = self.update_overcharge_drain_with_effects(dt, ui);
            self.carry_on("update_overcharge_drain_with_effects", done)?;
        }
        if self.objects.has_power_plant_rods() {
            self.update_power_plant_rods();
        }

        // C++ HordeUpdate::update for every authored HordeUpdate module.
        // Vehicles run every frame for the decal (UPDATE_SLEEP_NONE) with
        // membership gated on UpdateRate; infantry UPDATE_SLEEP(UpdateRate).
        if has_active!(BIT_HORDE) {
            self.update_horde_modules();
        }

        // Host America Microwave Tank: DISABLE_SUBDUED on cooked structures.
        // Fail-closed vs full subdual accumulate/heal / laser stream / emitter field.
        if has_active!(BIT_MICROWAVE) {
            let done = self.update_microwave_disable_with_effects(ui);
            self.carry_on("update_microwave_disable_with_effects", done)?;
            let done = self.update_microwave_emitter_field_with_effects(ui);
            self.carry_on("update_microwave_emitter_field_with_effects", done)?;
        }

        // Host PointDefenseLaser: Paladin / Avenger / King Raptor intercept missiles.
        // Fail-closed vs full PointDefenseLaserUpdate velocity prediction / laser FX.
        if has_active!(BIT_POINT_DEFENSE) {
            let done = self.update_point_defense_intercept_with_effects(ui);
            self.carry_on("update_point_defense_intercept_with_effects", done)?;
        }
        let has_laser_beams = self.objects.laser_beams().next().is_some();
        if has_laser_beams {
            self.update_weapon_laser_beam_objects_with_effects(ui);
        }
        // Gate: no queued cleanup order -> take_orders/restore_orders are
        // provable no-ops and the per-order hazard scan never runs.
        if !self.cleanup_areas.orders().is_empty() {
            let done = self.update_cleanup_area_orders_with_effects(ui);
            self.carry_on("update_cleanup_area_orders_with_effects", done)?;
        }
        // Gate (latched counter): see the technical_rpg gate above.
        if self.cleanup_stream_missiles_spawned > 0 {
            let done = self.update_cleanup_stream_projectiles_with_effects(ui);
            self.carry_on("update_cleanup_stream_projectiles_with_effects", done)?;
        }
        if has_laser_beams {
            self.update_missile_defender_laser_beam_objects_with_effects(ui);
        }

        // Host China EMP Pulse: DISABLED_EMP timers tick on objects in AI pass.
        // Activation is event-driven via DoSpecialPower (no continuous field).

        // Host China Frenzy ("Rage"): FRENZY weapon-bonus timers tick in AI pass.
        // Activation is event-driven via DoSpecialPower (no continuous generator field).

        // Host RadarScan: expire temporary FOW reveals (undo lookers).
        // RadarVanPing DeletionUpdate residual + FOW undo.
        if has_active!(BIT_RADAR_VAN_PING) {
            let done = self.update_radar_van_pings_with_effects(ui);
            self.carry_on("update_radar_van_pings_with_effects", done)?;
        }
        self.update_radar_scans_with_effects(ui);

        // Host SpySatellite: expire temporary FOW reveals (undo lookers).
        // Fail-closed vs full OCL SpySatellitePing / DynamicShroudClearingRangeUpdate.
        if has_active!(BIT_SPY_SAT_PING) {
            let done = self.update_spy_satellite_pings_with_effects(ui);
            self.carry_on("update_spy_satellite_pings_with_effects", done)?;
        }
        self.update_spy_satellites_with_effects(ui);
        crate::command_executor::tick_live_beacon_client_updates_with_effects(self, ui);

        // Host CIA Intelligence: expire vision-spied marks + FOW undos.
        // Fail-closed vs full SpyVisionUpdate setUnitsVisionSpied module path.
        self.update_satellite_hack_spy_vision();
        self.update_cia_intelligence();

        // Host China FireWall: tick fire damage along wall segments.
        // FireWallSegment object DeletionUpdate residual + zone damage ticks.
        if has_active!(BIT_FIREWALL_SEG) || !self.fire_walls.active_walls().is_empty() {
            let done = self.update_firewall_segment_objects_with_effects(ui);
            self.carry_on("update_firewall_segment_objects_with_effects", done)?;
        }
        {
            let done = self.update_firewalls_with_effects(ui);
            self.carry_on("update_firewalls_with_effects", done)?;
        }

        // Host China Inferno Cannon: tick FireFieldSmall DoT at impact zones.
        // Fail-closed vs full InfernoTankShell projectile / OCL_FireFieldSmall spawn.
        {
            let done = self.update_inferno_fire_zones_with_effects(ui);
            self.carry_on("update_inferno_fire_zones_with_effects", done)?;
        }
        if has_active!(Self::FIRE_FIELD) {
            let done = self.update_inferno_fire_field_objects_with_effects(ui);
            self.carry_on("update_inferno_fire_field_objects_with_effects", done)?;
        }

        // Host China Helix NapalmBomb: tick FirestormSmall DoT at drop zones.
        // Fail-closed vs full SpecialObject NapalmBomb fall / expand animation.
        // Gate: no active firestorm zone -> advance_geometry, the whole-world
        // position snapshot, and plan_due_ticks are provable no-ops.
        if !self.helix_napalm.active_zones().is_empty() {
            let done = self.update_helix_napalm_firestorms_with_effects(ui);
            self.carry_on("update_helix_napalm_firestorms_with_effects", done)?;
        }
        if has_active!(BIT_HELIX_NAPALM_PROJ) {
            self.update_helix_napalm_bomb_projectiles_with_effects(ui);
        }

        // Nuclear Tanks SmallRadiationField residual ticks.
        {
            let done = self.update_nuclear_tanks_radiation_zones_with_effects(ui);
            self.carry_on("update_nuclear_tanks_radiation_zones_with_effects", done)?;
        }

        // Only fixture tests populate this registry. Live impacts create authored field objects.
        #[cfg(test)]
        {
            let done = self.update_scud_poison_zones_with_effects(ui);
            self.carry_on("update_scud_poison_zones_with_effects", done)?;
        }
        if has_active!(BIT_TENSILE) {
            self.update_tensile_formations_with_effects(ui);
        }
        let done = self.release_stored_energy(ui);
        self.carry_on("release_stored_energy", done)?;
        self.turn_whirls();
        let done = self.exchange_with_bodies(ui);
        self.carry_on("exchange_with_bodies", done)?;
        if has_active!(BIT_FIRE_SPREAD) {
            let done = self.update_fire_spread_with_effects(ui);
            self.carry_on("update_fire_spread_with_effects", done)?;
        }
        if has_active!(BIT_BASE_REGEN) {
            let done = self.update_base_regenerate_with_effects(ui);
            self.carry_on("update_base_regenerate_with_effects", done)?;
        }
        let done = self.update_supply_warehouse_crippling_with_effects(ui);
        self.carry_on("update_supply_warehouse_crippling_with_effects", done)?;

        if self.objects.has_proximity_updates() {
            self.update_enemy_near();
        }
        if has_active!(BIT_ANIM_STEER) {
            self.update_animation_steering();
        }
        if has_active!(BIT_FLOAT) {
            let done = self.update_float_update_with_effects(ui);
            self.carry_on("update_float_update_with_effects", done)?;
        }
        if has_active!(BIT_PRONE) {
            self.update_prone_update();
        }
        if has_active!(BIT_RADIUS_DECAL) {
            self.update_radius_decal_update();
        }
        if self.objects.has_proximity_updates() {
            self.update_checkpoint_update();
        }
        if has_active!(BIT_SMART_BOMB) {
            self.update_smart_bomb_target_homing_with_effects(ui);
        }
        if has_active!(BIT_SPECTRE) {
            self.update_spectre_gunship_flights_with_effects(ui);
        }
        if has_active!(BIT_FUEL_AIR) {
            let done = self.update_fuel_air_gas_slow_death_with_effects(ui);
            self.carry_on("update_fuel_air_gas_slow_death_with_effects", done)?;
        }
        let done = self.update_neutron_missile_flights_with_effects(ui);
        self.carry_on("update_neutron_missile_flights_with_effects", done)?;
        if has_active!(BIT_SCUD_FLIGHT) || !self.scud_storm_missile_flight_reg.pending.is_empty() {
            let done = self.update_scud_storm_missile_flights_with_effects(ui);
            self.carry_on("update_scud_storm_missile_flights_with_effects", done)?;
        }
        if has_active!(BIT_CARPET_BOMB) || !self.carpet_bomb_flight_reg.deliveries.is_empty() {
            let done = self.update_carpet_bomb_flights_with_effects(ui);
            self.carry_on("update_carpet_bomb_flights_with_effects", done)?;
        }
        // The artillery carrier releases its payload into the shared projectile system.
        if has_active!(BIT_ARTILLERY_FLIGHT) {
            let done = self.update_artillery_barrage_flights_with_effects(ui);
            self.carry_on("update_artillery_barrage_flights_with_effects", done)?;
        }
        if has_active!(BIT_A10_FLIGHT) {
            let done = self.update_a10_strike_flights_with_effects(ui);
            self.carry_on("update_a10_strike_flights_with_effects", done)?;
        }
        if has_active!(BIT_DAISY_CUTTER_FLIGHT) {
            let done = self.update_daisy_cutter_flights_with_effects(ui);
            self.carry_on("update_daisy_cutter_flights_with_effects", done)?;
        }
        if has_active!(BIT_ANTHRAX_BOMB) {
            let done = self.update_anthrax_bomb_flights_with_effects(ui);
            self.carry_on("update_anthrax_bomb_flights_with_effects", done)?;
        }
        // Live payloads land after the registry's field pass. Drain them
        // before the next strike update clears its per-frame events.
        if !self.special_power_strikes.toxin_spawned_this_frame().is_empty() {
            self.spawn_anthrax_toxin_field_objects_for_new_fields_with_effects(ui);
        }
        if has_active!(BIT_CLUSTER_MINES_FLIGHT) {
            let done = self.update_cluster_mines_flights_with_effects(ui);
            self.carry_on("update_cluster_mines_flights_with_effects", done)?;
        }
        {
            let done = self.update_emp_pulse_spheroids_with_effects(ui);
            self.carry_on("update_emp_pulse_spheroids_with_effects", done)?;
            let done = self.update_emp_pulse_flights_with_effects(ui);
            self.carry_on("update_emp_pulse_flights_with_effects", done)?;
        }
        // Gate: no frenzy marker spawns or due deletes -> the take-drain is a
        // state-identical no-op (both-empty mem::takes leave both empty).
        if !(self.frenzies.pending_marker_deletes.is_empty()
            && self.frenzies.markers_this_frame.is_empty())
        {
            let done = self.update_frenzy_invisible_markers_with_effects(ui);
            self.carry_on("update_frenzy_invisible_markers_with_effects", done)?;
        }
        let done = self.update_gps_scrambler_grow_with_effects(ui);
        self.carry_on("update_gps_scrambler_grow_with_effects", done)?;
        // Gate: no growing spy-drone activation -> the fn early-returns
        // before any world work; skip the activation scan entirely.
        if self.spy_drones.activations_mut().iter().any(|a| a.growing) {
            self.update_spy_drone_grow();
        }
        // Gate: zero active nuke-cannon radiation zones -> the unconditional
        // whole-world object-position snapshot, plan_due_ticks, and
        // prune_expired are provable no-ops on the empty registry.
        if self.nuke_cannon_registry.active_count() > 0 {
            let done = self.update_nuke_cannon_radiation_zones_with_effects(ui);
            self.carry_on("update_nuke_cannon_radiation_zones_with_effects", done)?;
        }
        {
            let done = self.update_toxin_tractor_poison_zones_with_effects(ui);
            self.carry_on("update_toxin_tractor_poison_zones_with_effects", done)?;
        }

        // Host America Aurora dive bomb: delayed area damage at target.
        // AuroraBombLocomotor flight residual + FuelAir gas OCL path.
        {
            let done = self.update_aurora_bombs_with_effects(ui);
            self.carry_on("update_aurora_bombs_with_effects", done)?;
        }
        if has_active!(BIT_AURORA_BOMB_PROJ) {
            self.update_aurora_bomb_projectiles_with_effects(ui);
        }

        // Host GLA Angry Mob: aggregate fire on nearby enemies + expand.
        // Fail-closed vs full SpawnBehavior member objects / MobMemberSlavedUpdate.
        if has_active!(BIT_ANGRY_MOB) || self.angry_mobs.active_count() > 0 {
            let done = self.update_angry_mobs_with_effects(ui);
            self.carry_on("update_angry_mobs_with_effects", done)?;
        }
        {
            let done = self.update_angry_mob_projectiles_with_effects(ui);
            self.carry_on("update_angry_mob_projectiles_with_effects", done)?;
        }

        // C++ RailroadBehavior::update (RailroadGuideAIUpdate.cpp:652–832).
        if has_active!(BIT_RAILROAD) || self.railroad.has_cars() {
            let done = self.update_railroads_with_effects(ui);
            self.carry_on("update_railroads_with_effects", done)?;
        }
        // C++ RailedTransportAIUpdate::update parks at the nearest End and
        // opens the dock on arrival.
        if has_active!(BIT_RAILED_TRANSPORT) {
            self.update_railed_transports();
        }
        if has_active!(BIT_RAILED_DOCK) {
            for &id in object_ids {
                if let Some(config) = self.railed_dock_config(id) {
                    self.railed_dock_update(id, config, ui)
                        .map_err(generals_sim::GameLogicError::Configuration)?;
                }
            }
        }

        // Host stealth: detector scans + DETECTED expiry.
        // Fail-closed vs full StealthUpdate/StealthDetectorUpdate modules
        // (no IR FX, kindof filters, or disguise).
        let done = self.update_stealth_and_detection_with_effects(ui);
        self.carry_on("update_stealth_and_detection_with_effects", done)?;

        // QueueProductionExitUpdate and SpawnBehavior are independent ordered
        // object modules. Capture births once so a replacement object with the
        // same ID, or a child created during spawning, is not ticked twice.
        let queue_epoch = self.visual_world_epoch;
        let check_queue_exit = has_active!(BIT_QUEUE_EXIT);
        let check_spawn_behavior = has_active!(BIT_SPAWN_BEHAVIOR);
        let mut queue_exit_updates: Vec<_> = Vec::new();
        let mut spawn_actors: Vec<(ObjectId, u64)> = Vec::new();
        if check_queue_exit || check_spawn_behavior {
            for (&id, object) in self.objects.candidates(BIT_QUEUE_EXIT | BIT_SPAWN_BEHAVIOR) {
                let tmpl = object.get_template();
                if check_queue_exit {
                    if let Some(metadata) = tmpl.production_exit_metadata {
                        if metadata.is_queue() {
                            queue_exit_updates.push((
                                id,
                                object.visual_object_generation,
                                metadata,
                                tmpl.queue_exit_precedes_spawn_behavior(),
                            ));
                        }
                    }
                }
                if check_spawn_behavior
                    && !object.status.destroyed
                    && !object.has_disabled_type()
                    && tmpl
                        .receiving_client_template
                        .as_ref()
                        .is_some_and(|template| template.spawn_behavior().is_some())
                {
                    spawn_actors.push((id, object.visual_object_generation));
                }
            }
        }
        let spawn_next_id = self.object_ids.next();
        for (id, birth, metadata, before_spawn) in &queue_exit_updates {
            if *before_spawn
                && self.visual_world_epoch == queue_epoch
                && let Some(object) = self.objects.get_mut(id)
                && object.visual_object_generation == *birth
            {
                object.tick_queue_exit(metadata);
            }
        }
        if check_spawn_behavior {
            if self.object_ids.next() == spawn_next_id {
                if !spawn_actors.is_empty() {
                    let done = self.update_spawn_behavior_for_actors_with_effects(&spawn_actors, ui);
                    self.carry_on("update_spawn_behavior_for_actors_with_effects", done)?;
                }
            } else {
                let done = self.update_spawn_behavior_with_effects(ui);
                self.carry_on("update_spawn_behavior_with_effects", done)?;
            }
        }
        for (id, birth, metadata, before_spawn) in &queue_exit_updates {
            if !*before_spawn
                && self.visual_world_epoch == queue_epoch
                && let Some(object) = self.objects.get_mut(id)
                && object.visual_object_generation == *birth
            {
                object.tick_queue_exit(metadata);
            }
        }

        // -----------------------------------------------------------------------
        // Phase 7: Combat Resolution (within object updates)
        // -----------------------------------------------------------------------
        // Coalesce Phase 7 combat/turret/attack/aircraft/garrison subsets in
        // one read scan so weaponless static props/trees/buildings (~115+ objs)
        // are not re-walked across 7 separate combat sub-passes every frame.
        let mut armed_ids = std::mem::take(&mut self.combat_armed_ids_scratch);
        armed_ids.clear();
        let mut turret_ids: Vec<ObjectId> = Vec::new();
        let mut attack_persist_ids: Vec<ObjectId> = Vec::new();
        let mut garrison_ids: Vec<ObjectId> = Vec::new();
        let mut has_overlord_addon = false;
        let mut has_aircraft = false;
        let mut has_airfield = false;
        let combat_start = MonotonicInstant::now();
        let sentries = self.objects.has_resting();
        for (id, obj) in self.objects.active_frame(object_ids) {
            let has_weapon = obj.weapon.is_some()
                || obj.secondary_weapon.is_some()
                || obj.tertiary_weapon.is_some();
            if has_weapon || obj.unit_ai_runtime.current_leaf_state() == AIState::Attacking {
                armed_ids.push(id);
            }
            if obj.turret_ai.turret_enabled
                || obj.turret_ai.turret_substate
                    == crate::game_logic::object::TurretSubState::Recenter
                || (obj.alt_turret_runtime.is_some()
                    && obj.alt_turret_ai.as_ref().is_some_and(|alt| {
                        alt.turret_enabled
                            || alt.turret_substate
                                == crate::game_logic::object::TurretSubState::Recenter
                    }))
            {
                turret_ids.push(id);
            }
            if obj.attack_priority_set.is_some() {
                attack_persist_ids.push(id);
            }
            if !has_overlord_addon && obj.has_portable_overlord_addon() {
                has_overlord_addon = true;
            }
            if !has_aircraft
                && (obj.is_kind_of(KindOf::Aircraft)
                    || obj.object_type == crate::game_logic::ObjectType::Aircraft)
            {
                has_aircraft = true;
            }
            if !has_airfield && Self::has_usable_airfield_parking_behavior(obj) {
                has_airfield = true;
            }
            if obj.is_alive()
                && obj.is_constructed()
                && obj.is_garrison_contain()
                && !obj.contained_unit_ids().is_empty()
            {
                garrison_ids.push(id);
            }
        }
        // Weapon fire and damage application as part of the object update pass.
        let combat_res = (|| -> GameLogicResult<()> {
            if !armed_ids.is_empty() {
                let done = self.update_combat_with_effects(&armed_ids, dt, ui);
                self.carry_on("update_combat_with_effects", done)?;
            }
            if has_overlord_addon {
                self.mirror_overlord_addon_damage_after_combat_with_effects(ui);
            }
            let done = self.flush_pending_garrison_really_damaged_ejects_with_effects(ui);
            self.carry_on("flush_pending_garrison_really_damaged_ejects_with_effects", done)?;
            let done = self.flush_subdual_passenger_orders_with_effects(ui);
            self.carry_on("flush_subdual_passenger_orders_with_effects", done)?;
            // Nested AttackStateMachine (privateAttackObject enter path).
            let frame = self.frame;
            let t = frame as f32 * LOGIC_FRAME_TIMESTEP;
            if !armed_ids.is_empty() {
                let done = self.tick_nested_attack_machines_with_effects(&armed_ids, t, frame, ui);
                self.carry_on("tick_nested_attack_machines_with_effects", done)?;
            }
            if sentries && self.objects.ordered_ids() == object_ids {
                // A resting turret looks for enemies on the same schedule.
                // Its look wakes the hull, which settles again if all is quiet.
                let mut due = Vec::new();
                self.objects.append_due_sentries(frame, &mut due, |id| self.team_wants_common_attack(id));
                due.retain(|id| {
                    self.objects.get(id).is_some_and(|o| o.turret_ai.turret_enabled)
                });
                if !due.is_empty() {
                    turret_ids.extend(due);
                    turret_ids.sort_unstable_by_key(|id| std::cmp::Reverse(self.objects.registration_rank(id)));
                }
            }
            if !turret_ids.is_empty() {
                let done = self.tick_all_turret_state_machines_with_effects(&turret_ids, t, frame, ui);
                self.carry_on("tick_all_turret_state_machines_with_effects", done)?;
            }
            self.sync_attack_priority_from_script_engine();
            if sentries {
                // Resting soldiers keep the same scan cadence and tie order.
                // Attack entry writes through the roster and wakes the shooter.
                armed_ids.clear();
                let armed = |obj: &crate::game_logic::Object| {
                    obj.weapon.is_some()
                        || obj.secondary_weapon.is_some()
                        || obj.tertiary_weapon.is_some()
                        || obj.unit_ai_runtime.current_leaf_state() == AIState::Attacking
                };
                if self.objects.ordered_ids() == object_ids {
                    armed_ids.extend(
                        self.objects
                            .awake()
                            .filter_map(|(&id, o)| armed(o).then_some(id)),
                    );
                    self.objects
                        .append_due_sentries(frame, &mut armed_ids, |id| {
                            self.team_wants_common_attack(id)
                        });
                } else {
                    armed_ids.extend(object_ids.iter().copied().filter(|id| {
                        self.objects.is_resting(id) || self.objects.get(id).is_some_and(armed)
                    }));
                }
                let done = self.tick_mood_auto_acquire_with_effects(&armed_ids, ui);
                self.carry_on("tick_mood_auto_acquire_with_effects", done)?;
            } else if !armed_ids.is_empty() {
                let done = self.tick_mood_auto_acquire_with_effects(&armed_ids, ui);
                self.carry_on("tick_mood_auto_acquire_with_effects", done)?;
            }
            self.update_last_bases();
            let done = self.update_air_drops(ui);
            self.carry_on("update_air_drops", done)?;
            let done = self.tick_fieldcraft(ui);
            self.carry_on("tick_fieldcraft", done)?;
            let done = self.tick_shelters();
            self.carry_on("tick_shelters", done)?;
            self.tick_hazard_hum();
            let done = self.tick_crews(ui);
            self.carry_on("tick_crews", done)?;
            if !attack_persist_ids.is_empty() {
                self.tick_attack_team_persist(&attack_persist_ids);
                self.tick_attack_area_persist(&attack_persist_ids);
            }
            if has_aircraft {
                let done = self.tick_out_of_ammo_jet_damage_with_effects(ui);
                self.carry_on("tick_out_of_ammo_jet_damage_with_effects", done)?;
            }
            let done = self.tick_airfield_parking_heal_with_hints(has_aircraft, has_airfield, ui);
            self.carry_on("tick_airfield_parking_heal_with_hints", done)?;
            self.tick_airfield_runway_clear();
            Ok(())
        })();
        armed_ids.clear();
        self.combat_armed_ids_scratch = armed_ids;
        combat_res?;
        self.tick_work.combat_us = combat_start.elapsed().as_micros() as u64;
        let impact_start = MonotonicInstant::now();
        // C++ PartitionManager collide (broadphase fail-closed O(n²)).
        // Physics motion runs first: its sole Euler step handles the ground
        // slam and admits the C++ bounce force; the shock pass then applies
        // stun bookkeeping on the post-contact state.
        let any_stun_or_bounce = self.integrate_owned_physics_motion_with_stun_hint(ui)?;
        if any_stun_or_bounce {
            let done = self.tick_shock_stun_all_with_effects(ui);
            self.carry_on("tick_shock_stun_all_with_effects", done)?;
        }

        // Admit accepted shots from this session's CombatSystem before flight.
        // The same owner applies ordered impact damage and body callbacks.

        let done = self.materialize_owned_queued_projectiles_with_effects(ui);
        self.carry_on("materialize_owned_queued_projectiles_with_effects", done)?;
        self.update_projectile_weapon_bonus_upgrades(None);
        let done = self.apply_owned_projectileless_delayed_damage_with_effects(ui);
        self.carry_on("apply_owned_projectileless_delayed_damage_with_effects", done)?;

        // C++ Weapon::fireWeaponTemplate runs FireOCL at shot acceptance,
        // independently of whether the projectile later finds a target.
        let done = self.execute_pending_weapon_fire_ocls_with_effects(ui);
        self.carry_on("execute_pending_weapon_fire_ocls_with_effects", done)?;
        // Apply countermeasure diversion within the receiving projectile
        // operation, before committing damage; never repair health afterward.
        travel.finish(&self.objects);
        let projectile_hits = self.update_travel_contacts(dt, ui, travel)?;
        for victim in self.combat_system.take_pending_under_attack() {
            let _ = self.try_under_attack_from_damage(victim);
        }
        for victim in self.combat_system.take_pending_on_die() {
            let killer = self.objects.get(&victim).and_then(|o| {
                o.last_damage_source
                    .and_then(|src| self.objects.get(&src).map(|s| s.team))
            });
            let done = self.mark_object_for_destruction_with_effects(victim, killer, ui);
            self.carry_on("mark_object_for_destruction_with_effects", done)?;
        }
        self.flush_countermeasure_flare_spawns_with_effects(ui);
        {
            self.update_countermeasure_flare_objects_with_effects(ui);
        }
        self.drain_historic_bonus_firestorms();

        if !projectile_hits.is_empty() {
            // Presentation/audio residual: WeaponFire already queued on shot;
            // hit SFX is fail-closed via presentation audio events when present.
            let _ = projectile_hits;
        }
        // Apply Weapon.ini ProjectileDetonationFX and OCLs at impact.
        let done = self.flush_projectile_impact_fx_with_effects(ui);
        self.carry_on("flush_projectile_impact_fx_with_effects", done)?;
        self.tick_work.impacts_us = impact_start.elapsed().as_micros() as u64;
        // MissileAI exhaust attaches at IGNITION to this native manager;
        // its receiving lifecycle resolves actual Object/projectile poses.
        {
            let frame = self.frame;
            let projectiles = self.combat_system.get_projectiles();
            let mut exhausts: Vec<_> = if projectiles.is_empty() {
                Vec::new()
            } else {
                projectiles
                    .values()
                    .filter_map(|p| {
                        let position = if p.missile_motion.is_some() {
                            let birth = p.projectile_actor_birth?;
                            if !self.spawn_identity_matches(p.id, birth.0, birth.1) {
                                return None;
                            }
                            self.objects.get(&p.id)?.get_position()
                        } else {
                            p.position
                        };
                        Some((
                            p.id,
                            p.shooter_id,
                            position,
                            p.live_exhaust_name().to_string(),
                        ))
                    })
                    .collect()
            };
            // HashMap-backed projectile storage has no stable iteration order;
            // stable creation order keeps host particle identities deterministic.
            if exhausts.len() > 1 {
                exhausts.sort_by_key(|(projectile_id, _, _, _)| *projectile_id);
            }
            self.combat_particles
                .sync_projectile_exhausts(frame, &exhausts, ui);
            self.sync_live_state_particles(ui);
            // C++ ProjectileStreamUpdate: track projectile positions for stream draw.
            // Re-adding every live shot each frame must not flip-flop targets (that
            // would punch a hole every particle). Lock the stream to the newest
            // projectile's victim so a retarget inserts one INVALID hole.
            // C++ Weapon::m_projectileStreamID is per Weapon instance. Group by
            // (shooter, slot) so concurrent PRIMARY/SECONDARY ribbons stay distinct.
            let projectiles = self.combat_system.get_projectiles();
            let mut stream_feeds: Vec<(
                crate::game_logic::ObjectId,
                u8,
                crate::game_logic::ObjectId,
                &str,
                glam::Vec3,
                Option<crate::game_logic::ObjectId>,
                glam::Vec3,
            )> = if projectiles.is_empty() {
                Vec::new()
            } else {
                projectiles
                    .values()
                    .filter_map(|p| {
                        // The accepted shot retains the original slot and authored
                        // stream through later weapon selection or source removal.
                        let binding = p.stream_binding.as_ref()?;
                        if binding.name.is_empty() {
                            return None;
                        }
                        let position = if p.missile_motion.is_some() {
                            let birth = p.projectile_actor_birth?;
                            if !self.spawn_identity_matches(p.id, birth.0, birth.1) {
                                return None;
                            }
                            self.objects.get(&p.id)?.get_position()
                        } else {
                            p.position
                        };
                        Some((
                            p.shooter_id,
                            binding.slot,
                            p.id,
                            binding.name.as_str(),
                            position,
                            p.target_id,
                            p.target_position,
                        ))
                    })
                    .collect()
            };
            stream_feeds.sort_by_key(|(shooter, slot, pid, _, _, _, _)| (*shooter, *slot, *pid));
            let mut idx = 0;
            while idx < stream_feeds.len() {
                let shooter_id = stream_feeds[idx].0;
                let slot = stream_feeds[idx].1;
                let end = stream_feeds[idx..]
                    .iter()
                    .position(|(sid, sl, _, _, _, _, _)| *sid != shooter_id || *sl != slot)
                    .map(|rel| idx + rel)
                    .unwrap_or(stream_feeds.len());
                let newest_target = stream_feeds[end - 1].5;
                let newest_pos = stream_feeds[end - 1].6;
                let sname = stream_feeds[idx].3;
                for feed in &stream_feeds[idx..end] {
                    self.projectile_streams.add_projectile(
                        shooter_id,
                        slot,
                        sname,
                        feed.4,
                        newest_target,
                        Some(newest_pos),
                        frame,
                    );
                }
                if let Some(owner) = self.objects.get(&shooter_id) {
                    if owner.is_kind_of(crate::game_logic::KindOf::Vehicle) {
                        let geom = &(*owner.geometry_info());
                        self.projectile_streams.apply_vehicle_roof_skim(
                            shooter_id,
                            slot,
                            owner.get_position(),
                            geom.major_radius,
                            geom.max_height_above_position(),
                        );
                    }
                }
                idx = end;
            }
            self.projectile_streams.cull_idle(frame, 45);
        }

        // -----------------------------------------------------------------------
        // Phase 7b: Building Body Damage State Checks (C++ BodyModule update)
        // -----------------------------------------------------------------------
        // C++ parity (GarrisonContain::onBodyDamageStateChange): when a garrisoned
        // building drops to ReallyDamaged health (<= 30%), all occupants are
        // force-ejected. This runs after combat so the health state is current.
        if !garrison_ids.is_empty() {
            let done = self.check_building_damage_states_with_effects(&garrison_ids, ui);
            self.carry_on("check_building_damage_states_with_effects", done)?;
        }

        // Object AI is part of the object/module pass, before the system AI
        // queue drain (C++ GameLogic.cpp:3699-3743). The existing owned host
        // executes these module families directly.
        if sentries {
            let mut active = std::mem::take(&mut self.combat_armed_ids_scratch);
            if self.objects.ordered_ids() == object_ids {
                active.extend(self.objects.awake().map(|(&id, _)| id));
            } else {
                active.extend(
                    object_ids
                        .iter()
                        .copied()
                        .filter(|id| !self.objects.is_resting(id)),
                );
            }
            let result = self.update_ai_with_effects(&active, dt, ui);
            active.clear();
            self.combat_armed_ids_scratch = active;
            result?;
        } else {
            let done = self.update_ai_with_effects(object_ids, dt, ui);
            self.carry_on("update_ai_with_effects", done)?;
        }
        Ok(())
    }

    fn run_frame_production(
        &mut self,
        dt: f32,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        // Drain prior-frame upgrade presentation events before research advances.
        self.host_upgrades.clear_frame_events();
        let done = self.update_production_with_effects(dt, ui);
        self.carry_on("update_production_with_effects", done)?;
        {
            self.update_player_upgrades_with_effects(ui);
        }
        self.update_generated_minefields_with_effects(ui);
        Ok(())
    }

    fn run_frame_economy(
        &mut self,
        dt: f32,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        self.update_player_resources(dt);
        // Single pass to find any Black Market, Oil Derrick, Supply Drop Zone,
        // Hacker/Internet Center, radar-provider work, and powered-member state
        // so economy, radar, and power-brownout phases share one roster scan.
        let mut has_black_market = !self.black_markets.next_deposit_keys().is_empty();
        let has_tracked_oil_derrick = !self.oil_derricks.next_deposit_keys().is_empty();
        let mut has_supply_drop_zone = !self.supply_drop_zones.next_drop_keys().is_empty();
        let mut has_hacker_or_ic = self.hacker_income.has_any_tracked();
        let has_radar_providers = !self.host_radar.providers.is_empty();
        let mut oil_derrick_ids: Vec<ObjectId> = Vec::new();
        let mut radar_work_ids: Vec<ObjectId> = Vec::new();
        let mut brownout_mask = 0u32;
        for (&pid, player) in &self.players {
            if pid < 32
                && player.power_sabotaged_till_frame == 0
                && !player.has_sufficient_energy_at(self.frame)
            {
                brownout_mask |= 1u32 << pid;
            }
        }
        let mut needs_power_member_mask = 0u32;
        let mut any_high_powered_owner = false;
        let econ_next_id = self.object_ids.next();
        for (&id, obj) in self.objects.awake() {
            if !has_black_market && obj.is_kind_of(KindOf::FSBlackMarket) {
                has_black_market = true;
            }
            if !has_hacker_or_ic
                && (obj.thing().template.hack_internet_ai_update.is_some()
                    || obj.thing().template.contain_module.kind
                        == crate::game_logic::ContainModuleKind::InternetHack)
            {
                has_hacker_or_ic = true;
            }
            let has_radar_work = !obj.applied_modules.pending_radar_disabled_edges.is_empty()
                || obj
                    .thing()
                    .template
                    .radar_upgrade_rules
                    .as_ref()
                    .is_some_and(|rules| {
                        !rules.is_empty()
                            || !obj.applied_modules.radar_upgrade_executed.is_empty()
                            || !obj.applied_modules.radar_upgrade_contributors.is_empty()
                    })
                || (has_radar_providers && self.host_radar.providers.contains_key(&id));
            if has_radar_work {
                radar_work_ids.push(id);
            }
            if obj.is_kind_of(KindOf::Powered) {
                if let Some(owner) = obj.owner_player_id {
                    if owner >= 32 {
                        any_high_powered_owner = true;
                    } else {
                        let bit = 1u32 << owner;
                        if (brownout_mask & bit) != 0
                            || obj.status.disabled_underpowered
                            || obj.underpowered_disable_deadline() != 0
                        {
                            needs_power_member_mask |= bit;
                        }
                    }
                }
            }
            if !has_black_market {
                has_black_market =
                    obj.plays(crate::game_logic::Role::BlackMarket) || obj.plays(crate::game_logic::Role::FakeBlackMarket);
            }
            if obj.plays(crate::game_logic::Role::OilDerrick)
            {
                oil_derrick_ids.push(id);
            }
            if !has_supply_drop_zone {
                has_supply_drop_zone =
                    obj.plays(crate::game_logic::Role::SupplyDropZone);
            }
        }
        // GLA Black Market residual cash (AutoDepositUpdate discrete deposits + floating text).
        // Fail-closed: not full InGameUI GPU / InitialCaptureBonus (retail 0).
        if has_black_market {
            self.update_black_market_deposits();
        }
        // Tech Oil Derrick residual cash (AutoDeposit + SupplyLines boost + floating text).
        // Fail-closed: not full InGameUI GPU / STEALTHED local display gate.
        if has_tracked_oil_derrick || !oil_derrick_ids.is_empty() {
            self.update_oil_derrick_deposits_for(&oil_derrick_ids);
        }
        // China Hacker / Internet Center residual cash (HackInternetAIUpdate).
        // Fail-closed: not full unpack/pack state machine / variation factor.
        if has_hacker_or_ic {
            let done = self.update_hacker_income_with_effects(ui);
            self.carry_on("update_hacker_income_with_effects", done)?;
        } else {
            let done = self.flush_subdual_passenger_orders_with_effects(ui);
            self.carry_on("flush_subdual_passenger_orders_with_effects", done)?;
        }
        // America Supply Drop Zone: OCL schedules cargo DeliverPayload
        // residual; cash credits after approach delay + crate spawn.
        if has_supply_drop_zone {
            self.update_supply_drop_zone_drops_with_effects(ui);
        }
        // USA Battle Drone residual master repair: 12-unit weld SM, not instant 48-range.
        // Fail-closed: not full arm pack/unpack weld FX / RepairMinAltitude matrix.
        // CommandCenter / RadarVan radar-online (Player::hasRadar).
        // Fail-closed: not full RadarUpgrade grant / power-brownout disable-proof path.
        // Recompute radar for each controlling Player after economy updates.
        let roster_stable = self.object_ids.next() == econ_next_id && !has_hacker_or_ic;
        if roster_stable {
            self.update_player_radar_for_ids_with_effects(&radar_work_ids, ui);
        } else {
            self.update_player_radar_with_effects(ui);
        }
        self.drain_masked_object_selection();
        if roster_stable {
            self.update_power_disabled_state_with_powered_hint(Some((
                needs_power_member_mask,
                any_high_powered_owner,
            )));
        } else {
            self.update_power_disabled_state();
        }
        Ok(())
    }

    fn run_frame_retirements(
        &mut self,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        // Same-frame cascades: iterator re-evaluates end() so objects queued
        // during deletion are processed this logic frame (GameLogic.cpp:2449-2510).
        // When no objects are queued for destruction, coalesce the pending-death
        // temporary-weapon probe and bridge-span probe into one roster scan.
        if self.objects_to_destroy.is_empty() && self.object_retirement_error().is_none() {
            let mut has_pending_temp_weapon_death = false;
            let mut bridge_span_ids: Vec<ObjectId> = Vec::new();
            for (_, o) in self.objects.awake() {
                if !has_pending_temp_weapon_death
                    && (o.status.destroyed || o.health.current <= 0.0)
                    && o.thing().template.native_die_declarations.is_none()
                {
                    has_pending_temp_weapon_death = true;
                }
                let is_span = o.is_kind_of(crate::game_logic::KindOf::Bridge) || {
                    let tmpl = o.get_template();
                    match tmpl.is_bridge_span_name {
                        Some(is_bridge) if tmpl.matches_name(&o.template_name) => is_bridge,
                        _ => tmpl.legacy_traits_for_name(&o.template_name).map_or_else(
                            || {
                                generals_sim::bridge_behavior::is_bridge_span_template(
                                    &o.template_name,
                                )
                            },
                            |traits| traits.bridge_span,
                        ),
                    }
                };
                if is_span {
                    bridge_span_ids.push(o.id);
                }
            }
            if has_pending_temp_weapon_death {
                let done = self.fire_temporary_weapons_for_pending_deaths_with_effects(ui);
                self.carry_on("fire_temporary_weapons_for_pending_deaths_with_effects", done)?;
            }
            if !self.objects_to_destroy.is_empty() || self.object_retirement_error().is_some() {
                let done = self.process_destroy_list_with_effects_checked(ui);
                self.carry_on("process_destroy_list_with_effects_checked", done)?;
                let done = self.sync_host_bridge_rubble_and_scaffolds_with_effects(ui);
                self.carry_on("sync_host_bridge_rubble_and_scaffolds_with_effects", done)?;
            } else if !bridge_span_ids.is_empty() || !self.bridge_behavior.is_empty() {
                self.sync_host_bridge_rubble_and_scaffolds_for_spans_with_effects(
                    &bridge_span_ids,
                    ui,
                )?;
            }
            return Ok(());
        }
        let done = self.fire_temporary_weapons_for_pending_deaths_with_effects(ui);
        self.carry_on("fire_temporary_weapons_for_pending_deaths_with_effects", done)?;
        let done = self.process_destroy_list_with_effects_checked(ui);
        self.carry_on("process_destroy_list_with_effects_checked", done)?;
        // C++ BridgeBehavior/Tower onDamage/onHealing/onDie + scaffold rise tick.
        // Residual drain is same-frame after object combat/AI/repair and destroy.
        let done = self.sync_host_bridge_rubble_and_scaffolds_with_effects(ui);
        self.carry_on("sync_host_bridge_rubble_and_scaffolds_with_effects", done)?;
        Ok(())
    }
}
