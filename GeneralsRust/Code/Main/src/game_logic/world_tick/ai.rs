//! Host tick `impl GameLogic` — `ai`.
#![allow(unused_imports, non_snake_case)]
use super::super::*;

#[cfg(feature = "game_client")]
use crate::game_logic::host_fx_list_dispatch::ObjectFxEnvironment;
use crate::game_logic::host_height_die::HeightDieIni;
use generals_sim::GameLogicResult;

/// The resolved template may differ from the requested name. In that case we
/// have to ask the legacy INI lookup. Match the template just once per tick.
struct LegacyModules {
    needs_height_die: bool,
    check_lifetime: bool,
    check_launcher: bool,
}

impl LegacyModules {
    fn may_expire(&self, obj: &Object) -> bool {
        obj.life.demise.lifetime_update.is_some()
            || (obj.thing().template.modules.native_lifecycle_definitions.is_none() && self.check_lifetime)
    }

    fn for_object(obj: &Object) -> Self {
        let template = obj.get_template();
        let traits = template.legacy_traits_for_name(&obj.identity.template_name);
        let needs_height_die = obj.life.native_lifecycle.is_none()
            && (obj.life.demise.height_die.is_some()
                || (obj.thing().template.modules.native_lifecycle_definitions.is_none()
                    && traits.map_or_else(
                        || obj.legacy_height_die_ini().is_some(),
                        |t| t.height_die.is_some(),
                    )));
        Self {
            needs_height_die,
            check_lifetime: traits.is_none_or(|t| t.lifetime_msec_range.is_some()),
            check_launcher: template.classification.has_missile_launcher_behavior != Some(false)
                || traits.is_none_or(|t| t.missile_launcher.is_some()),
        }
    }
}

/// Height death and topple must run the kill pipeline. Slow death already
/// delivered onDie and needs only final removal. A callback may retire the
/// actor itself, in which case we must stop before touching a reused ID.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DeathStep {
    Continue,
    Kill,
    Destroy,
    Retired,
}

struct Stump {
    name: String,
    pos: glam::Vec3,
    orientation: f32,
    burned: bool,
}

impl Stump {
    fn take(obj: &mut Object) -> Option<Self> {
        let topple = obj.display.collapse.topple_data.as_mut()?;
        let name = topple.take_pending_stump_name()?;
        let burned = topple.burned_at_topple;
        Some(Self {
            name,
            burned,
            pos: obj.get_position(),
            orientation: obj.get_orientation(),
        })
    }
}

struct LauncherAudio {
    play: Option<String>,
    stop: Option<String>,
    pos: glam::Vec3,
}

/// The common frame-clock path refreshes the clip directly on the object.
/// Only these three edges require releasing the object to call the world.
struct WeaponUpdate {
    reenabled: bool,
    coast_due: bool,
    armed: bool,
    needs_rates: bool,
}

impl WeaponUpdate {
    fn after_coast(obj: &mut Object, was_subdued: bool, frame: u32) -> Self {
        // ActiveBody::onSubdualChange clears the aggregate disabled
        // edge only when subdual was the last disable reason.
        let reenabled_from_subdual =
            was_subdued && !obj.status.disabled.subdued && !obj.has_disabled_type();
        obj.tick_repulsor_status(frame);
        obj.tick_force_reload_when_idle(frame);
        let firing_coast_due = obj.armament.discharge.continuous_fire_coast_until_frame != 0
            && frame > obj.armament.discharge.continuous_fire_coast_until_frame;
        let has_weapons =
            obj.armament.weapon.is_some() || obj.armament.secondary_weapon.is_some() || obj.armament.tertiary_weapon.is_some();
        // `refresh_weapon_fire_status_at_frame` only reads `rates` on the
        // legacy non-frame-clock fallback without a native weapon rule.
        let needs_legacy_weapon_rates = has_weapons
            && obj
                .armament.slot(obj.armament.firing.active_weapon_slot)
                .is_some_and(|weapon| !weapon.frame_clock_active)
            && obj
                .selected_native_weapon_rule(obj.armament.firing.active_weapon_slot)
                .is_none();

        Self {
            reenabled: reenabled_from_subdual,
            coast_due: firing_coast_due,
            armed: has_weapons,
            needs_rates: needs_legacy_weapon_rates,
        }
    }

    fn needs_world(&self) -> bool {
        self.reenabled || self.coast_due || self.needs_rates
    }

    fn resolve(&self, world: &mut GameLogic, object_id: ObjectId) -> Option<[f32; 3]> {
        if self.reenabled {
            world.admit_host_radar_disabled_edges(object_id);
            world.admit_owned_producer_energy_edge(object_id, false);
        }
        if self.coast_due {
            world.tick_owned_firing_tracker_coast(object_id);
        }
        if self.needs_rates {
            return world
                .objects
                .get(&object_id)
                .map(|o| world.receiving_weapon_rates_of_fire(o));
        }
        None
    }
}

/// Only callbacks that must wait for death FX and AI_DEAD entry.
#[derive(Default)]
struct AfterDamage {
    lifetime_kill: bool,
    poison_kill: bool,
    missile_idle_audio: Option<LauncherAudio>,
    disguise_halfpoint: Option<(glam::Vec3, bool, bool)>,
}

impl AfterDamage {
    fn is_empty(&self) -> bool {
        !self.lifetime_kill
            && !self.poison_kill
            && self.missile_idle_audio.is_none()
            && self.disguise_halfpoint.is_none()
    }
}

/// Work already due before the first damage callback. Later callbacks can
/// enqueue more work, so bone FX and creation requests are checked again.
struct DamageWork {
    helicopter: bool,
    topple: bool,
    weapon: bool,
    effects: bool,
}

impl DamageWork {
    fn for_object(obj: &Object, death: DeathStep) -> Self {
        let has_heli_slow_death = obj.life.demise.helicopter_slow_death.is_some();
        let has_active_structure_topple = death == DeathStep::Continue
            && obj.display.collapse.structure_topple_data.as_ref().is_some_and(|data| {
                !matches!(
                    data.state,
                    crate::game_logic::host_structure_topple::HostStructureToppleState::Standing
                        | crate::game_logic::host_structure_topple::HostStructureToppleState::Done
                )
            });
        let has_temp_weapon_damaged = !obj.abilities.powers.temporary_weapon_runtime.damaged.is_empty();
        let has_effects = !obj.life.death_effects.pending_transition_damage_fx.is_empty()
            || obj.life.death_effects.pending_death_fx.is_some()
            || obj.life.death_effects.pending_death_audio.is_some();

        Self {
            helicopter: has_heli_slow_death,
            topple: has_active_structure_topple,
            weapon: has_temp_weapon_damaged,
            effects: has_effects,
        }
    }

    fn is_empty(&self) -> bool {
        !self.helicopter && !self.topple && !self.weapon && !self.effects
    }
}

fn take_power_shot(obj: &mut Object) -> bool {
    let Some(req) = obj
        .abilities.powers.fire_weapon_power
        .as_ref()
        .filter(|req| req.shots_remaining > 0)
    else {
        return false;
    };
    let (x, z) = if req.has_location {
        (req.target_x, req.target_z)
    } else {
        let pos = obj.get_position();
        (pos.x, pos.z)
    };
    obj.targeting.target_location = Some(glam::Vec3::new(x, 0., z));
    if let Some(req) = obj.abilities.powers.fire_weapon_power.as_mut() {
        req.shots_remaining -= 1;
        if req.shots_remaining == 0 {
            obj.abilities.powers.fire_weapon_power = None;
        }
    }
    true
}

struct DeathPhase {
    #[cfg(feature = "game_client")]
    environment: Option<ObjectFxEnvironment>,
    viewer: Option<u32>,
    height_die_terrain: Option<(f32, Option<HeightDieIni>)>,
    pending_stump: Option<Stump>,
}

impl DeathPhase {
    fn has_modules(obj: &Object) -> bool {
        obj.display.collapse.topple_data.is_some()
            || obj.life.demise.jet_slow_death.is_some()
            || obj.life.demise.helicopter_slow_death.is_some()
            || obj.life.native_die_runtime.slow_death.is_some()
            || obj.life.slow_death.is_some()
            || obj.display.collapse.structure_collapse_data.is_some()
    }
}

/// Facts sampled once at the start of the object pass. Callbacks can mutate
/// the world while later actors still need the same schedule.
#[derive(Clone, Copy)]
struct AiPass {
    dt: f32,
    dense_world: bool,
    auto_heal_scan_due: bool,
    enable_repulsors: bool,
    #[cfg(feature = "game_client")]
    fx_player: Option<u32>,
}

impl AiPass {
    fn can_skip_decisions(self, obj: &Object) -> bool {
        let has_bone_fx = obj.condition.damage.bone_fx_damage.is_some();
        let has_create_die = obj.life.native_die_runtime.pending_create.is_some()
            || !obj
                .life.death_effects
                .pending_create_object_die_spawns
                .is_empty();
        let needs_ai_dead_entry = obj.ai_death_pending() && obj.ai_state() != AIState::Dead;

        !has_bone_fx
            && !has_create_die
            && !needs_ai_dead_entry
            && !obj.is_parachuting()
            && !obj.status.rappel.is_some()
            && obj.get_template().destruction.pilot_find_vehicle.is_none()
            && !self.auto_heal_scan_due
            && (!self.enable_repulsors || !obj.is_kind_of(KindOf::CanBeRepulsed))
            && obj.orders.crate_created.is_none()
            && !(obj.is_hunting()
                && matches!(obj.ai_state(), AIState::Idle)
                && obj.targeting.target.is_none()
                && obj.is_alive())
            && !(matches!(obj.unit_ai_runtime.current_leaf_state(), AIState::Idle)
                && (obj.unit_ai_runtime.machine().idle_initialized || obj.orders.idle_mood_reset_pending))
            && matches!(obj.ai_state(), AIState::Idle)
            && !obj.has_temporary_ai_move()
            && !obj.face_active()
            && !obj.work.dozer_tasks.primary.control.initialized
            && !obj.work.dozer_tasks.requests.iter().any(|r| r.target.is_some())
    }

    /// Static props still advance decals and selection flashes. Any pending
    /// lifecycle, command or damage work needs the full actor update.
    fn is_inert(self, obj: &Object, active_topple: bool) -> bool {
        obj.is_kind_of(KindOf::Immobile)
            && obj.armament.weapon.is_none()
            && obj.armament.secondary_weapon.is_none()
            && obj.armament.tertiary_weapon.is_none()
            && matches!(obj.ai_state(), AIState::Idle)
            && obj.is_alive()
            && !self.auto_heal_scan_due
            && obj.thing().template.modules.native_lifecycle_definitions.is_some()
            && obj.thing().template.classification.has_missile_launcher_behavior == Some(false)
            && obj.thing().template.destruction.pilot_find_vehicle.is_none()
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
                | obj.orders.crate_created.is_some()
                | obj.condition.damage.bone_fx_damage.is_some()
                | obj.life.death_effects.pending_death_fx.is_some()
                | obj.life.death_effects.pending_death_audio.is_some()
                | obj.life.native_die_runtime.pending_create.is_some())
            && !(obj.armament.bonuses.frenzy
                | obj.status.faerie_fire
                | obj.status.ejection.invulnerable
                | obj.status.disabled.subdued
                | obj.status.repulsor
                | obj.status.rappel.is_some()
                | obj.work.dozer_tasks.primary.control.initialized
                | obj.unit_ai_runtime.machine().idle_initialized
                | obj.orders.idle_mood_reset_pending)
            && (obj.armament.discharge.frame_to_force_reload
                | obj.armament.discharge.continuous_fire_coast_until_frame
                | obj.status.spy_vision.disabled_until_frame
                | obj.status.disguise.frames
                | obj.motion.navigation.queue_for_path_frame)
                == 0
            && obj.life.death_effects.pending_transition_damage_fx.is_empty()
            && obj.abilities.powers.temporary_weapon_runtime.damaged.is_empty()
            && obj
                .life.death_effects
                .pending_create_object_die_spawns
                .is_empty()
            && obj.condition.damage.status_damage_tracked.is_empty()
            && !obj.is_parachuting()
            && !obj.ai_death_pending()
            && !obj.has_temporary_ai_move()
            && !obj.face_active()
            && !obj.is_hunting()
            && !obj.work.dozer_tasks.requests.iter().any(|r| r.target.is_some())
            && (!self.enable_repulsors || !obj.is_kind_of(KindOf::CanBeRepulsed))
            && obj.thing().template.matches_name(&obj.identity.template_name)
    }
}

impl GameLogic {
    /// Advance the movement state before doLocomotor observes or patches its path.
    pub(in super::super) fn tick_host_pre_locomotor_movement_states(
        &mut self,
        object_ids: &[ObjectId],
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        for &object_id in object_ids {
            let Some(object) = self.objects.get_mut(&object_id) else {
                continue;
            };
            if object.unit_ai_runtime.linked_waypoint().is_some() {
                let done = self.tick_linked_aircraft_waypoint(object_id, effects);
                self.carry_on("tick_linked_aircraft_waypoint", done)?;
            } else if object.has_active_selected_follow_path() {
                let done = self.tick_selected_ground_follow_path(object_id, effects);
                self.carry_on("tick_selected_ground_follow_path", done)?;
            } else {
                let ready = !object.has_temporary_ai_move()
                    && !object.motion.navigation.waiting_for_path
                    && !object.movement.path.is_empty();
                object.unit_ai_runtime.update_tighten_path_check(ready);
                self.update_tighten_blocked_path(object_id);
            }
        }
        Ok(())
    }

    /// AIMoveAndTightenState::computePath owns one retry when blocked and stuck.
    /// This is a path request, not a new move order or a locomotor patch.
    fn update_tighten_blocked_path(&mut self, object_id: ObjectId) {
        let decision = self.objects.get_mut(&object_id).and_then(|object| {
            if object.has_temporary_ai_move()
                || object.motion.navigation.waiting_for_path
                || !object.motion.blocking.is_blocked_and_stuck
            {
                return None;
            }
            let destination = object.motion.navigation.requested_destination?;
            object
                .unit_ai_runtime
                .take_tighten_repath()
                .map(|retry| (retry, destination))
        });
        let Some((retry, destination)) = decision else {
            return;
        };
        if !retry {
            if let Some(object) = self.objects.get_mut(&object_id) {
                object.set_ai_root_state_from_result(
                    AIState::Idle,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            return;
        }
        let queue_now = self.objects.get_mut(&object_id).is_some_and(|object| {
            object.begin_request_move_path(destination, self.timing.frame) && object.motion.navigation.waiting_for_path
        });
        self.resolve_installed_path_layers(object_id);
        if queue_now && !self.try_install_flying_quick_path(object_id, destination) {
            self.queue_initialized_path_request(object_id);
        }
    }

    /// AIUpdate checks this actor's retry after its state update, before the
    /// derived dozer update and the later match-wide pathfinder drain.
    pub(in crate::game_logic) fn update_owned_path_retry(&mut self, object_id: ObjectId) {
        let due = self
            .objects
            .get_mut(&object_id)
            .is_some_and(|object| object.consume_due_path_retry(self.timing.frame));
        if due {
            self.requeue_expired_path_request(object_id);
        }
    }

    #[cfg(test)]
    pub(crate) fn update_ai(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
    ) -> generals_sim::GameLogicResult<()> {
        self.with_own_services_mut(|this| {
            this.update_ai_with_effects(
                object_ids,
                dt,
                &mut crate::game_logic::ScriptPresentationEffects::default(),
            )
        })
    }

    pub(crate) fn update_ai_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.flush_countermeasure_flare_spawns_with_effects(presentation_effects);
        self.update_countermeasure_flare_objects_with_effects(presentation_effects);
        // Campaign maps place thousands of decorative props. Skip AI for
        // non-combat, non-structure objects so frame cost stays reasonable.
        let dense_world = self.objects.registered_len() > 400;

        // BattlePlan pack/unpack door (AnimationTime 7000ms → 210 frames).
        let done = self.tick_battle_plan_door_with_effects(presentation_effects);
        self.carry_on("tick_battle_plan_door_with_effects", done)?;

        let pass = AiPass {
            dt,
            dense_world,
            auto_heal_scan_due: crate::game_logic::host_usa_pilot::auto_find_healing_scan_frame(self.timing.frame),
            enable_repulsors: self.rules.enable_repulsors,
            #[cfg(feature = "game_client")]
            fx_player: self.local_player_id(),
        };
        let mut falls = Vec::new();
        for &object_id in object_ids {
            self.tick_ai_object(object_id, pass, &mut falls, presentation_effects)?;
        }

        // Resolve after all trees advance so a newly struck neighbour
        // cannot fall an extra tick just because of object iteration order.
        if self.rules.motion_rules.enhanced() {
            let done = self.resolve_tree_falls(falls, presentation_effects);
            self.carry_on("resolve_tree_falls", done)?;
        }

        // GuardRetaliate victim-death / return.
        let done = self.tick_guard_retaliate_states_with_effects(presentation_effects);
        self.carry_on("tick_guard_retaliate_states_with_effects", done)?;
        // HijackerUpdate ride.
        let done = self.tick_hijacker_updates_with_effects(presentation_effects);
        self.carry_on("tick_hijacker_updates_with_effects", done)?;
        // C++ UndeadBody + BattleBusSlowDeathBehavior.
        let done = self.tick_battle_bus_slow_deaths_with_effects(presentation_effects);
        self.carry_on("tick_battle_bus_slow_deaths_with_effects", done)?;
        // C++ ChinookAIUpdate idle auto-land / evac / combat-drop.
        let done = self.tick_chinook_ai_with_effects(1.0 / 30.0, presentation_effects);
        self.carry_on("tick_chinook_ai_with_effects", done)?;

        // C++ AssaultTransportAIUpdate wounded-retrieve.
        let done = self.tick_assault_transport_updates_with_effects(presentation_effects);
        self.carry_on("tick_assault_transport_updates_with_effects", done)?;
        // C++ DeployStyleAIUpdate pack/unpack.
        self.tick_deploy_style_updates();
        // C++ CommandButtonHuntUpdate.
        self.tick_command_button_hunt_updates_with_effects(presentation_effects);

        // Resolve command-driven support states (guard/repair/docking/garrison) after AI decisions.
        // C++ SlavedUpdate.cpp:91-261 follow / guard / 2x GuardMaxRange recall.
        let done = self.update_slaved_drone_follow_with_effects(object_ids, presentation_effects);
        self.carry_on("update_slaved_drone_follow_with_effects", done)?;
        // C++ DemoTrapUpdate.cpp:124-130 isEffectivelyDead + DetonateWhenKilled.
        let done = self.update_demo_trap_detonate_when_killed_with_effects(presentation_effects);
        self.carry_on("update_demo_trap_detonate_when_killed_with_effects", done)?;
        let done = self.update_support_states_with_effects(object_ids, dt, presentation_effects);
        self.carry_on("update_support_states_with_effects", done)?;

        // ParachuteContain inherits the normal-phase OpenContain update.
        // Keep it after the AI-entry pass and run it exactly once per object.
        if self.timing.frame != 0 {
            for &id in object_ids {
                if self.objects.get(&id).is_some_and(|object| {
                    object.thing().template.transport.contain_module.kind == ContainModuleKind::Parachute
                        && !object.has_disabled_type()
                }) {
                    let done = self.tick_parachute_contain_owned(id, presentation_effects);
                    self.carry_on("tick_parachute_contain_owned", done)?;
                }
            }
        }

        Ok(())
    }

    fn has_pending_topple_work(obj: &Object) -> bool {
        obj.display.collapse.topple_data.as_ref().is_some_and(|td| {
            td.state != crate::game_logic::host_topple::HostToppleState::Upright
                || (td.ash > 0. && td.ash < 1.)
                || !td.pending_stump_name.is_empty()
                || !td.pending_topple_fx.is_empty()
        })
    }

    fn tick_ai_object(
        &mut self,
        object_id: ObjectId,
        pass: AiPass,
        falls: &mut Vec<crate::game_logic::falling_tree::Sweep>,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        // Advance local update timers. DISABLED_HACKED/EMP expire in
        // the separate end-of-frame disabled-status phase.
        let Some(mut obj) = self.objects.get_mut(&object_id) else {
            return Ok(());
        };
        let active_topple = Self::has_pending_topple_work(obj);
        if pass.is_inert(obj, active_topple) {
            obj.tick_terrain_decal_fade();
            obj.tick_selection_flash();
            return Ok(());
        }

        let modules = LegacyModules::for_object(obj);
        let mut after = AfterDamage::default();
        let mut height_die_terrain = None;
        let mut defection_fx_available = false;
        let frenzy_expired = obj.armament.bonuses.frenzy
            && obj.armament.bonuses.frenzy_until_frame > 0
            && self.timing.frame >= obj.armament.bonuses.frenzy_until_frame;
        let defection_fx = obj
            .abilities.interactions.defection_helper
            .as_ref()
            .is_some_and(|h| h.undetected_defector && h.do_defector_fx);
        if modules.needs_height_die || frenzy_expired || defection_fx {
            let Some(object) = self.objects.get(&object_id) else {
                return Ok(());
            };
            if modules.needs_height_die {
                let ini = object.legacy_height_die_ini();
                let terrain =
                    self.height_die_terrain_at(object.get_position(), ini, object.motion.surface.ground_height);
                height_die_terrain = Some((terrain, ini));
            }
            defection_fx_available =
                defection_fx && self.receiving_drawable_available(object, presentation_effects);
            if frenzy_expired {
                self.set_owned_frenzy_bonus(object_id, None, 0);
            }
            let Some(current) = self.objects.get_mut(&object_id) else {
                return Ok(());
            };
            obj = current;
        }
        // CPP Drawable.cpp:1174-1204 advances opacity once per frame.
        obj.tick_terrain_decal_fade();
        let pending_stump = Stump::take(obj);
        obj.tick_selection_flash();
        obj.tick_faerie_fire(self.timing.frame);
        obj.tick_status_damage(self.timing.frame);
        obj.tick_eject_invulnerable(self.timing.frame);
        let defection_flash = if obj.abilities.interactions.defection_helper.is_some() {
            obj.tick_defection_helper(self.timing.frame, defection_fx_available)
        } else {
            None
        };

        let fire_weapon_power_shot = take_power_shot(obj);
        if defection_flash.is_some() || fire_weapon_power_shot {
            if let Some(flash) = defection_flash {
                self.present_defection_flash(object_id, flash);
            }
            if fire_weapon_power_shot {
                self.unit_command_set_ai_state_with_effects(
                    object_id,
                    crate::game_logic::AIState::Attacking,
                    presentation_effects,
                )?;
            }
            let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                return Ok(());
            };
            obj = reborrowed;
        }

        if obj.condition.damage.poisoned_behavior.is_some()
            || obj.life.native_lifecycle.is_some()
            || modules.may_expire(obj)
        {
            self.tick_actor_lifetime(object_id, &modules, &mut after, presentation_effects)?;
            let Some(current) = self.objects.get_mut(&object_id) else {
                return Ok(());
            };
            obj = current;
        }

        let launcher_due = !obj.status.under_construction
            && (obj.abilities.powers.missile_launcher_building.is_some()
                || (modules.check_launcher && obj.missile_launcher_ini().is_some()));
        #[cfg(feature = "game_client")]
        let environment = if active_topple || obj.display.collapse.structure_collapse_data.is_some() || launcher_due
        {
            let env = self.observe_object_fx_environment_for(object_id);
            after.missile_idle_audio =
                self.tick_launcher_audio(object_id, pass.fx_player, &env, presentation_effects);
            let Some(current) = self.objects.get_mut(&object_id) else {
                return Ok(());
            };
            obj = current;
            Some(env)
        } else {
            None
        };
        #[cfg(not(feature = "game_client"))]
        if launcher_due {
            let pos = obj.get_position();
            let action = obj.tick_missile_launcher_building(self.frame);
            after.missile_idle_audio = Self::launcher_audio(obj, pos, action);
        }
        let was_subdued = obj.status.disabled.subdued;
        obj.tick_continuous_fire_coast(
            self.timing.frame,
            &mut self.weapons.combat_system.fire_sound_loop_events,
            &mut self.feedback.health_events,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        let weapon = WeaponUpdate::after_coast(obj, was_subdued, self.timing.frame);
        let rates = if weapon.needs_world() {
            let rates = weapon.resolve(self, object_id);
            let Some(current) = self.objects.get_mut(&object_id) else {
                return Ok(());
            };
            obj = current;
            rates
        } else {
            None
        };

        // C++ ObjectWeaponStatusHelper every-frame getStatus:
        // refill auto-reload clips and flip READY when ClipReloadTime elapses.
        if weapon.armed {
            obj.refresh_weapon_fire_status_at_frame(self.timing.frame, rates.as_ref().unwrap_or(&[1.0; 3]));
        }
        obj.tick_spy_vision_disabled(self.timing.frame);

        if obj.tick_disguise_transition() {
            after.disguise_halfpoint = self.advance_disguise_visual(object_id);
            let Some(current) = self.objects.get_mut(&object_id) else {
                return Ok(());
            };
            obj = current;
        }
        let mut death = DeathStep::Continue;
        if DeathPhase::has_modules(obj) || height_die_terrain.is_some() || pending_stump.is_some() {
            let phase = DeathPhase {
                #[cfg(feature = "game_client")]
                environment,
                #[cfg(feature = "game_client")]
                viewer: pass.fx_player,
                #[cfg(not(feature = "game_client"))]
                viewer: self.local_player_id(),
                height_die_terrain,
                pending_stump,
            };
            death = self.tick_death_modules(object_id, phase, falls, presentation_effects)?;
            if death == DeathStep::Retired {
                return Ok(());
            }
            let Some(current) = self.objects.get_mut(&object_id) else {
                return Ok(());
            };
            obj = current;
        } else {
            obj.poll_slow_death_phase_fx(self.timing.frame);
        }
        let work = DamageWork::for_object(obj, death);
        if death == DeathStep::Continue
            && work.is_empty()
            && after.is_empty()
            && pass.can_skip_decisions(obj)
        {
            if obj.consume_due_path_retry(self.timing.frame) {
                self.requeue_expired_path_request(object_id);
            }
            return Ok(());
        }

        if !self.deliver_actor_damage(object_id, work, death, presentation_effects)? {
            return Ok(());
        }
        self.finish_actor_update(object_id, pass, after, death, presentation_effects)
    }

    /// Poison pulses can destroy the actor or install a native lifecycle.
    /// Reacquire it before deciding which lifetime provider owns this tick.
    fn tick_actor_lifetime(
        &mut self,
        object_id: ObjectId,
        modules: &LegacyModules,
        after: &mut AfterDamage,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let Some(mut obj) = self.objects.get_mut(&object_id) else {
            return Ok(());
        };
        // CPP PoisonedBehavior owns its timer on this Object. Movement
        // authority only changes pose ownership; its diagnostic shadow
        // does not schedule or apply another poison pulse.
        let poison_damage = if obj.condition.damage.poisoned_behavior.is_some() {
            obj.tick_poisoned_behavior(self.timing.frame)
        } else {
            None
        };
        if let Some((dot, death_ty)) = poison_damage {
            after.poison_kill = self.apply_settled_damage_owned_with_effects(
                object_id,
                dot,
                None,
                crate::game_logic::combat::DamageType::Unresistable,
                death_ty,
                Some(crate::game_logic::host_poisoned_behavior::poison_dot_fx_override()),
                presentation_effects,
            )?;
            let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                return Ok(());
            };
            obj = reborrowed;
        }

        // Native and legacy lifetime timers are mutually exclusive.
        if obj.life.native_lifecycle.is_some() {
            let done = self.tick_native_lifecycle_with_effects(object_id, presentation_effects);
            self.carry_on("tick_native_lifecycle_with_effects", done)?;
        } else if modules.may_expire(obj)
            && obj.tick_lifetime_update_with_hulk_override(
                self.timing.frame,
                self.view.draw_effects.native_hulk_max_lifetime_override,
            )
        {
            after.lifetime_kill = self
                .apply_owned_kill_with_effects(
                    object_id,
                    crate::game_logic::combat::DamageType::Unresistable,
                    crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                    presentation_effects,
                )?
                .is_some_and(|result| result.destroyed());
        }

        Ok(())
    }

    fn launcher_audio(
        obj: &Object,
        pos: glam::Vec3,
        (play, stop): (Option<String>, bool),
    ) -> Option<LauncherAudio> {
        if play.is_none() && !stop {
            return None;
        }
        let stop = if stop {
            obj.abilities.powers.missile_launcher_building
                .as_ref()
                .and_then(|d| d.ini.open_idle_audio.clone())
        } else {
            None
        };
        Some(LauncherAudio { pos, play, stop })
    }

    #[cfg(feature = "game_client")]
    fn tick_launcher_audio(
        &mut self,
        object_id: ObjectId,
        player: Option<u32>,
        env: &ObjectFxEnvironment,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> Option<LauncherAudio> {
        let frame = self.timing.frame;
        self.with_ai_phase_fx(object_id, player, env, effects, |obj, dispatch, _| {
            let pos = obj.get_position();
            let action = obj.tick_missile_launcher_building_with_fx(frame, dispatch);
            Self::launcher_audio(obj, pos, action)
        })?
    }

    /// All module FX for the borrowed actor use the same receiver, shroud
    /// and deterministic RNG. Collapse re-samples the environment after spawns.
    #[cfg(feature = "game_client")]
    fn with_ai_phase_fx<R>(
        &mut self,
        object_id: ObjectId,
        fx_player: Option<u32>,
        env: &ObjectFxEnvironment,
        effects: &mut ScriptPresentationEffects<'_>,
        run: impl FnOnce(
            &mut Object,
            &mut dyn FnMut(&str, &Object, bool),
            &game_engine::common::random_value::SessionRandom,
        ) -> R,
    ) -> Option<R> {
        let obj = self.objects.get_mut(&object_id)?;
        let shroud = self.services.world_services.shroud();
        Some(Self::with_object_fx_services(
            &mut self.view.session_view,
            &mut self.queued_audio_events,
            fx_player,
            shroud,
            effects,
            env,
            self.services.world_services.terrain(),
            &self.pathfinding_system.grid,
            &self.timing.logic_random,
            |view| {
                let rng = view.logic_random;
                let mut dispatch = |name: &str, object: &Object, at_object: bool| {
                    Self::dispatch_object_phase_fx_with_view(
                        name, object, at_object, fx_player, shroud, view,
                    );
                };
                run(obj, &mut dispatch, rng)
            },
        ))
    }

    fn advance_disguise_visual(&mut self, object_id: ObjectId) -> Option<(glam::Vec3, bool, bool)> {
        let obj = self.objects.get_mut(&object_id)?;
        // changeVisualDisguise constructs a replacement Drawable.
        let visual_template = if obj.status.disguised {
            obj.sensors.disguise
                .shown_template
                .as_deref()
                .and_then(|name| self.definitions.templates.get(name))
        } else {
            None
        }
        .unwrap_or_else(|| obj.get_template());
        obj.display.appearance.drawable_instance_scale =
            crate::assets::mesh_asset_resolve::mesh_scale_from_template(visual_template);

        self.special_ops.unit_abilities.bomb_truck_disguise.record_transition_halfpoint();
        let halfpoint = (
            obj.get_position(),
            obj.status.disguise.gaining,
            obj.targeting.target.is_some(),
        );
        if !halfpoint.1 {
            self.refresh_sub_objects_after_disguise(object_id);
        }
        Some(halfpoint)
    }

    /// Topple and height death take precedence over slow death. Stump
    /// creation and phase polling still run after a kill is requested.
    fn tick_death_modules(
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
            // Restored legacy HeightDie uses the same armed payload
            // as an authored module or a direct collision.
            let birth = (obj.display.visual_object_generation, self.view.visual_world_epoch);
            if self.objects.neutron_missile_flight(object_id).is_some() {
                let done = self.detonate_strike_missile(object_id, presentation_effects);
                self.carry_on("detonate_strike_missile", done)?;
                if !self.spawn_identity_matches(object_id, birth.0, birth.1) {
                    return Ok(DeathStep::Retired);
                }
            }
            let Some(current) = self.objects.get_mut(&object_id) else {
                return Ok(DeathStep::Retired);
            };
            obj = current;
            obj.finish_height_die(self.timing.frame);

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
                && !self.advance_actor_collapse(object_id, &phase, presentation_effects)?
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
        if self.rules.motion_rules.enhanced() && obj.is_kind_of(KindOf::Shrubbery) {
            if let Some(fall) = crate::game_logic::falling_tree::Sweep::from_object(
                obj,
                self.battle.environment.ground_surface.as_ref(),
                self.timing.frame,
            ) {
                fall.advance_object(self, falls);
                obj = self.objects.get_mut(&object_id)?;
            }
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
                    self.world_services.shroud(),
                    &self.world_services.common().ini.fx_list,
                    &mut self.queued_audio_events,
                );
            };

            Some(obj.tick_topple_with_fx(&mut dispatch))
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
            .life.demise.jet_slow_death
            .as_ref()
            .is_some_and(|jet| jet.is_active())
        {
            if obj.life.native_die_runtime.slow_death.is_some() {
                let birth = (obj.display.visual_object_generation, self.view.visual_world_epoch);

                let done = self.tick_authored_jet_slow_death(object_id, presentation_effects)?;
                if done || !self.spawn_identity_matches(object_id, birth.0, birth.1) {
                    return Ok(DeathStep::Retired);
                }
                let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                    return Ok(DeathStep::Retired);
                };
                obj = reborrowed;
            } else {
                let pos = obj.get_position();
                let ori = obj.get_orientation();
                let tick = obj.life.demise.jet_slow_death.as_mut().map(|jet| {
                    let (dy, d_roll, done) = jet.tick(self.timing.frame, pos.y.max(0.0));
                    let event = jet.take_pending_effects();
                    (dy, d_roll, done, event)
                });
                if let Some((dy, d_roll, done, event)) = tick {
                    let mut position = pos;
                    position.y = (position.y + dy).max(0.0);

                    if !self.set_owned_object_position_with_effects(
                        object_id,
                        position,
                        self.timing.frame,
                        presentation_effects,
                    ) {
                        return Ok(DeathStep::Retired);
                    }
                    let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                        return Ok(DeathStep::Retired);
                    };
                    reborrowed.set_orientation_with_effects(
                        ori + d_roll,
                        &mut presentation_effects.reborrow_for_world(
                            &mut self.partition_manager,
                            &self.host_trigger_world,
                            &self.team_factory,
                        ),
                    );
                    reborrowed.apply_jet_death_phase(event);

                    if done {
                        return Ok(DeathStep::Destroy);
                    }
                    obj = reborrowed;
                }
            }
        }
        if obj
            .life.native_die_runtime
            .slow_death
            .is_some_and(|state| state.helicopter.is_some())
        {
            let birth = (obj.display.visual_object_generation, self.view.visual_world_epoch);

            let done = self.tick_authored_helicopter_slow_death(object_id, presentation_effects)?;
            if done || !self.spawn_identity_matches(object_id, birth.0, birth.1) {
                return Ok(DeathStep::Retired);
            }
            let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                return Ok(DeathStep::Retired);
            };
            obj = reborrowed;
        }
        {
            // C++ HelicopterSlowDeathBehavior.
            if obj
                .life.demise.helicopter_slow_death
                .as_ref()
                .map(|h| h.is_active())
                .unwrap_or(false)
            {
                let pos = obj.get_position();
                let ori = obj.get_orientation();
                let birth = obj.display.visual_object_generation;
                let tick = obj.life.demise.helicopter_slow_death.as_mut().map(|helicopter| {
                    let (dx, dy, dz, dori, done, _) = helicopter.tick(self.timing.frame, pos.y.max(0.0));
                    let event = helicopter.take_pending_effects();
                    (dx, dy, dz, dori, done, event)
                });
                if let Some((dx, dy, dz, dori, done, mut event)) = tick {
                    let epoch = self.view.visual_world_epoch;
                    let position = glam::Vec3::new(pos.x + dx, (pos.y + dy).max(0.0), pos.z + dz);

                    if !self.set_owned_object_position_with_effects(
                        object_id,
                        position,
                        self.timing.frame,
                        presentation_effects,
                    ) {
                        return Ok(DeathStep::Retired);
                    }
                    let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                        return Ok(DeathStep::Retired);
                    };
                    reborrowed.set_orientation_with_effects(
                        ori + dori,
                        &mut presentation_effects.reborrow_for_world(
                            &mut self.partition_manager,
                            &self.host_trigger_world,
                            &self.team_factory,
                        ),
                    );
                    let reborrowed = if std::mem::take(&mut event.held) {
                        self.set_owned_passenger_held(object_id, true, presentation_effects);
                        if !self.spawn_identity_matches(object_id, birth, epoch) {
                            return Ok(DeathStep::Retired);
                        }
                        let Some(r) = self.objects.get_mut(&object_id) else {
                            return Ok(DeathStep::Retired);
                        };
                        r
                    } else {
                        reborrowed
                    };
                    reborrowed.apply_heli_death_phase(event);

                    if done {
                        return Ok(DeathStep::Destroy);
                    }
                    obj = reborrowed;
                }
            }
        }
        let ordinary_death_active = obj
            .life.native_die_runtime
            .slow_death
            .is_none_or(|state| obj.life.demise.jet_slow_death.is_none() && state.helicopter.is_none())
            && obj
                .life.slow_death
                .as_ref()
                .is_some_and(|timer| timer.is_active());
        if ordinary_death_active && obj.life.native_die_runtime.slow_death.is_some() {
            let birth = (obj.display.visual_object_generation, self.view.visual_world_epoch);

            let done = self.tick_authored_slow_death_base(object_id, presentation_effects)?;
            if done || !self.spawn_identity_matches(object_id, birth.0, birth.1) {
                return Ok(DeathStep::Retired);
            }
        } else if ordinary_death_active && obj.tick_slow_death(self.timing.frame) {
            return Ok(DeathStep::Destroy);
        }
        Ok(DeathStep::Continue)
    }

    fn advance_actor_collapse(
        &mut self,
        object_id: ObjectId,
        _phase: &DeathPhase,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let frame = self.timing.frame;
        #[cfg(feature = "game_client")]
        let Some(completed) = self.with_ai_phase_fx(
            object_id,
            _phase.viewer,
            _phase
                .environment
                .as_ref()
                .expect("collapse requires an FX environment"),
            presentation_effects,
            |obj, dispatch, rng| obj.tick_structure_collapse_with_fx(frame, dispatch, rng),
        ) else {
            return Ok(false);
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return Ok(false);
        };
        #[cfg(not(feature = "game_client"))]
        let completed = obj.tick_structure_collapse(frame, &self.logic_random);
        let collapse_birth = (obj.display.visual_object_generation, self.view.visual_world_epoch);
        let collapse_phase_ocls = obj
            .display.collapse.structure_collapse_data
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
        let birth = (obj.display.visual_object_generation, self.view.visual_world_epoch);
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
            obj.poll_structure_collapse_phase_fx(frame, &self.logic_random);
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

    fn deliver_actor_damage(
        &mut self,
        object_id: ObjectId,
        work: DamageWork,
        death: DeathStep,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let effects_due = !work.is_empty() || death == DeathStep::Destroy;
        if death == DeathStep::Destroy
            && !self.finish_death_weapon(object_id, presentation_effects)?
        {
            return Ok(false);
        }
        if work.helicopter {
            self.sync_helicopter_attach_particle(object_id);
        }
        if work.topple {
            self.update_owned_structure_topple_with_effects(object_id, presentation_effects)
                .map_err(generals_sim::GameLogicError::Configuration)?;
        }
        // Reactions ran in the Body callback. Only continuous weapons tick here.
        if work.weapon
            || self
                .objects
                .get(&object_id)
                .is_some_and(|object| !object.abilities.powers.temporary_weapon_runtime.damaged.is_empty())
        {
            let done = self
                .execute_temporary_weapon_continuous_with_effects(object_id, presentation_effects);
            self.carry_on("execute_temporary_weapon_continuous_with_effects", done)?;
        }
        if effects_due && !self.apply_damage_transitions(object_id, presentation_effects)? {
            return Ok(false);
        }

        Ok(true)
    }

    fn finish_actor_update(
        &mut self,
        object_id: ObjectId,
        pass: AiPass,
        after: AfterDamage,
        death: DeathStep,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let AfterDamage {
            lifetime_kill,
            poison_kill,
            missile_idle_audio,
            disguise_halfpoint,
        } = after;
        let mut ai_dead_entered_this_tick = false;
        // C++ BoneFXUpdate::update: bounded borrow -> effect -> timer -> next slot.
        if self
            .objects
            .get(&object_id)
            .is_some_and(|object| object.condition.damage.bone_fx_damage.is_some())
        {
            let done = self.update_owned_bone_fx_with_effects(object_id, presentation_effects);
            self.carry_on("update_owned_bone_fx_with_effects", done)?;
        }
        // C++ CreateObjectDie (spawn after death FX).
        if self.objects.get(&object_id).is_some_and(|object| {
            object.life.native_die_runtime.pending_create.is_some()
                || !object
                    .life.death_effects
                    .pending_create_object_die_spawns
                    .is_empty()
        }) {
            let done =
                self.apply_pending_create_object_die_with_effects(object_id, presentation_effects);
            self.carry_on("apply_pending_create_object_die_with_effects", done)?;
        }
        // C++ AIUpdateInterface::update transitions a marked AI to AI_DEAD
        // only after the die callbacks and provider update have run. The
        // transition locks AI commands but does not skip locomotor/physics.
        if self
            .objects
            .get(&object_id)
            .is_some_and(|object| object.ai_death_pending() && object.ai_state() != AIState::Dead)
        {
            ai_dead_entered_this_tick =
                match self.enter_base_ai_dead_owned(object_id, presentation_effects) {
                    Ok(entered) => entered,
                    Err(error) if self.work.faults.absorb("enter_base_ai_dead", &error) => true,
                    Err(error) => return Err(error),
                };
        }
        if lifetime_kill {
            // The receiving kill driver already delivered onDie/retention.
            // Never turn a retained corpse into a second forced destroy.
            return Ok(());
        }
        if let Some(LauncherAudio { play, stop, pos }) = missile_idle_audio {
            let request = |name: &str| {
                AudioEventRequest::new(name)
                    .with_object(object_id)
                    .with_position(pos)
                    .with_priority(160)
            };
            if let Some(name) = play.filter(|name| !name.is_empty()) {
                self.queue_audio_event(request(&name).looping());
            }
            if let Some(name) = stop.filter(|name| !name.is_empty()) {
                self.queue_audio_event(request(&name).stopping());
            }
        }
        if let Some((pos, gaining, has_victim)) = disguise_halfpoint {
            self.present_disguise_transition(
                object_id,
                pos,
                gaining,
                has_victim,
                presentation_effects,
            );
        }

        if poison_kill || death == DeathStep::Kill {
            self.mark_object_for_destruction_with_effects(object_id, None, presentation_effects)?;
            return Ok(());
        }
        if death == DeathStep::Destroy {
            // CPP SlowDeath/JetSlowDeath/HelicopterSlowDeath finish with
            // destroyObject; they must not re-enter the onDie latch.
            // Preserve the team admitted at lethal for DestructionEvent.killer
            // (scoreTheKill already ran; destroy_list fallback still needs credit).
            let credit = self
                .objects
                .get(&object_id)
                .and_then(|object| object.life.demise.deferred_destruction_credit);
            self.request_object_destruction_with_effects(object_id, credit, presentation_effects)?;
            return Ok(());
        }
        self.dispatch_surviving_ai(
            object_id,
            pass,
            ai_dead_entered_this_tick,
            presentation_effects,
        )
    }

    fn present_disguise_transition(
        &mut self,
        object_id: ObjectId,
        pos: glam::Vec3,
        gaining: bool,
        has_victim: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_bomb_truck_disguise::{
            BOMB_TRUCK_DISGUISE_REVEALED_FAILURE_AUDIO,
            BOMB_TRUCK_DISGUISE_REVEALED_SUCCESS_AUDIO, BOMB_TRUCK_DISGUISE_STARTED_AUDIO,
        };
        let sound = if gaining {
            BOMB_TRUCK_DISGUISE_STARTED_AUDIO
        } else if has_victim {
            BOMB_TRUCK_DISGUISE_REVEALED_SUCCESS_AUDIO
        } else {
            BOMB_TRUCK_DISGUISE_REVEALED_FAILURE_AUDIO
        };
        self.queue_audio_event(
            crate::game_logic::AudioEventRequest::new(sound)
                .with_object(object_id)
                .with_position(pos)
                .with_priority(160),
        );
        let fx = self.objects.get(&object_id).and_then(|object| {
            let template = &object.thing().template;
            if gaining {
                template.stealth.stealth_disguise_fx.as_ref()
            } else {
                template.stealth.stealth_disguise_reveal_fx.as_ref()
            }
        }).cloned();
        if let Some(fx) = fx {
            self.dispatch_fx_list_at_host_position_with_effects(
                &fx, pos, presentation_effects,
            );
        }
    }

    /// Return false when a callback retired or replaced this actor.
    fn finish_death_weapon(
        &mut self,
        object_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        // C++ doPhaseStuff(FINAL) runs the FX before the weapon. Drain the
        // FX at this callback boundary, rather than after weapon damage.
        let birth = self.objects.get(&object_id)
            .map(|object| object.display.visual_draw_identity_token.clone());
        let epoch = self.view.visual_world_epoch;
        let has_weapon = self.objects.get(&object_id)
            .and_then(|object| object.life.slow_death.as_ref())
            .is_some_and(|slow| slow.weapon_final.is_some());
        if has_weapon {
            let fx = self.objects.get_mut(&object_id)
                .and_then(|object| object.life.death_effects.pending_death_fx.take());
            if let Some(fx) = fx {
                let position = self.objects.get(&object_id)
                    .map(|object| object.get_position())
                    .unwrap_or(Vec3::ZERO);
                if !self.dispatch_fx_list_at_host_object_with_effects(
                    &fx, object_id, None, presentation_effects,
                ) {
                    #[cfg(feature = "game_client")]
                    let mut sounds = self.fx_list_sound_names(&fx);
                    #[cfg(not(feature = "game_client"))]
                    let mut sounds = crate::game_logic::sound_names_for_fx_list(&fx);
                    if sounds.is_empty() {
                        sounds = heli_fx_fallback_sounds(&fx);
                    }
                    for sound in sounds {
                        self.queue_audio_event(
                            AudioEventRequest::new(&sound)
                                .with_object(object_id)
                                .with_position(position)
                                .with_priority(190),
                        );
                    }
                }
            }
            if self.view.visual_world_epoch != epoch || !self.objects.get(&object_id)
                .is_some_and(|object| birth.as_ref().is_some_and(|birth|
                    std::sync::Arc::ptr_eq(birth, &object.display.visual_draw_identity_token)))
            {
                return Ok(false);
            }
            // Take before firing: weapon effects can synchronously re-enter.
            let weapon = self.objects.get_mut(&object_id)
                .and_then(|object| object.life.slow_death.as_mut())
                .and_then(|slow| slow.weapon_final.take());
            if let Some(weapon) = weapon {
                let spec = crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadEphemeralWeaponSpec {
                    module_source_index: 0,
                    weapon_template_name: weapon.clone(),
                    weapon_slot: crate::game_logic::host_temporary_weapon_behavior::TemporaryWeaponSlot::Primary,
                };
                if !self.rules.combat_rules.weapon_definitions.as_ref().is_some_and(|weapons| weapons.contains_key(&weapon.to_ascii_lowercase()))
                    || self.create_and_fire_temp_weapon_with_effects(object_id, &spec, presentation_effects)?.is_none()
                {
                    log::error!("SlowDeath FINAL weapon '{weapon}' is not available in the receiving world");
                }
                if self.view.visual_world_epoch != epoch || !self.objects.get(&object_id)
                    .is_some_and(|object| birth.as_ref().is_some_and(|birth|
                        std::sync::Arc::ptr_eq(birth, &object.display.visual_draw_identity_token)))
                {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Effects can synchronously replace the object under the same numeric ID.
    fn apply_damage_transitions(
        &mut self,
        object_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        // C++ TransitionDamageFX + FXListDie → FXList::doFXObj / doFXPos.
        let Some(object) = self.objects.get_mut(&object_id) else {
            return Ok(false);
        };
        let transition_evs = object.take_pending_transition_damage_fx();
        let (death_fx, death_audio) = object.take_pending_death_fx_audio();
        let death_audio_stop = object.take_pending_death_audio_stop();
        let death_killer = object.condition.damage.last_damage_source;
        if transition_evs.is_empty() && death_fx.is_none() && death_audio.is_none() {
            return Ok(true);
        }
        // Draining the fields above changes neither pose nor Draw state.
        // Capture both before the first synchronous effect can change
        // the Object or replace its allocation under the same ID.
        let (pos, transition_owner_identity) = self
            .objects
            .get(&object_id)
            .map(|object| {
                (
                    object.get_position(),
                    Some(self.live_draw_playback_identity(object)),
                )
            })
            .unwrap_or((glam::Vec3::ZERO, None));
        for ev in transition_evs {
            if let Some(a) = ev.audio_name {
                self.queue_audio_event(
                    AudioEventRequest::new(&a)
                        .with_object(object_id)
                        .with_position(pos)
                        .with_priority(140),
                );
            }
            if let Some(fx) = ev.fx_name {
                if !self.dispatch_fx_list_at_host_object_with_effects(
                    &fx,
                    object_id,
                    None,
                    presentation_effects,
                ) {
                    #[cfg(feature = "game_client")]
                    let sounds = self.fx_list_sound_names(&fx);
                    #[cfg(not(feature = "game_client"))]
                    let sounds = crate::game_logic::sound_names_for_fx_list(&fx);
                    for sound in sounds {
                        self.queue_audio_event(
                            AudioEventRequest::new(&sound)
                                .with_object(object_id)
                                .with_position(pos)
                                .with_priority(130),
                        );
                    }
                }
            }
            for fx in ev.extra_fx_names {
                let _ = self.dispatch_fx_list_at_host_object_with_effects(
                    &fx,
                    object_id,
                    None,
                    presentation_effects,
                );
            }
            if !ev.ocl_names.is_empty()
                && let Some(identity) = transition_owner_identity.as_ref()
            {
                let ocl = crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxEvent {
                    ocl_names: ev.ocl_names,
                    ocl_locs: ev.ocl_locs,
                    ..Default::default()
                };
                self.execute_receiving_transition_damage_fx(
                    object_id,
                    identity,
                    ocl,
                    None,
                    self.timing.frame,
                    self.local_player_id(),
                    presentation_effects,
                )?;
            }
            // A queued OCL can retire and replace its source before
            // particle retirement or later effects on that actor.
            if !transition_owner_identity
                .as_ref()
                .is_some_and(|expected_identity| {
                    self.objects.get(&object_id).is_some_and(|object| {
                        self.live_draw_playback_identity(object) == *expected_identity
                    })
                })
            {
                break;
            }
            if let Some(old) = ev.clear_old_state {
                if let Some(cfg) = self
                    .objects
                    .get_mut(&object_id)
                    .and_then(|o| o.condition.damage.transition_damage_fx.as_mut())
                {
                    for id in cfg.take_attached_ids(old) {
                        self.weapons.combat_particles.deactivate(id, presentation_effects);
                    }
                }
            }
            if !ev.particles.is_empty() {
                let ids = self.spawn_queued_transition_particles(
                    object_id,
                    &ev.particles,
                    presentation_effects,
                );
                if let Some(cfg) = self
                    .objects
                    .get_mut(&object_id)
                    .and_then(|o| o.condition.damage.transition_damage_fx.as_mut())
                {
                    cfg.store_attached_ids(ev.new_state, ids);
                }
            }
        }
        // The death callbacks below were drained from the same
        // incarnation as the transition events. A reentrant OCL may
        // have retired it and admitted a new object with the same ID.
        if transition_owner_identity.as_ref().is_some_and(|expected| {
            !self
                .objects
                .get(&object_id)
                .is_some_and(|object| self.live_draw_playback_identity(object) == *expected)
        }) {
            return Ok(false);
        }
        if let Some(a) = death_audio {
            let mut req = AudioEventRequest::new(&a)
                .with_object(object_id)
                .with_position(pos)
                .with_priority(200);
            if death_audio_stop {
                req = req.stopping();
            } else if a.contains("DamagedLoop") || a.contains("DeathLoop") {
                req = req.looping();
            }
            self.queue_audio_event(req);
        }
        if let Some(fx) = death_fx {
            if !self.dispatch_fx_list_at_host_object_with_effects(
                &fx,
                object_id,
                death_killer,
                presentation_effects,
            ) {
                #[cfg(feature = "game_client")]
                let mut sounds = self.fx_list_sound_names(&fx);
                #[cfg(not(feature = "game_client"))]
                let mut sounds = crate::game_logic::sound_names_for_fx_list(&fx);
                if sounds.is_empty() {
                    sounds = heli_fx_fallback_sounds(&fx);
                }
                for sound in sounds {
                    self.queue_audio_event(
                        AudioEventRequest::new(&sound)
                            .with_object(object_id)
                            .with_position(pos)
                            .with_priority(190),
                    );
                }
            }
        }
        Ok(true)
    }

    fn dispatch_surviving_ai(
        &mut self,
        object_id: ObjectId,
        pass: AiPass,
        ai_dead_entered_this_tick: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let AiPass { dt, auto_heal_scan_due, enable_repulsors, dense_world, .. } = pass;
        // Read the remaining AI-phase guard bits once before dispatching
        // optional residuals (parachute, rappel, pilot/heal/repair, repulse, crate).
        let Some((
            is_parachuting,
            is_rappelling,
            has_pilot_find_vehicle,
            can_be_repulsed,
            has_crate_created,
        )) = self.objects.get(&object_id).map(|obj| {
            (
                obj.is_parachuting(),
                obj.status.rappel.is_some(),
                obj.get_template().destruction.pilot_find_vehicle.is_some(),
                enable_repulsors && obj.is_kind_of(KindOf::CanBeRepulsed),
                obj.orders.crate_created.is_some(),
            )
        }) else {
            return Ok(());
        };
        // OCL_EjectPilotViaParachute residual sink (elevated pilot → ground).
        if is_parachuting && !self.uses_authored_parachute_path(object_id) {
            let done = self.tick_eject_parachute_residual_with_effects(object_id, presentation_effects);
            self.carry_on("tick_eject_parachute_residual_with_effects", done)?;
            // Separately tracked synthetic cargo residual; genuine authored
            // ParachuteContain advances only through its selected locomotor/Physics.
            self.tick_crate_parachute_with_effects(object_id, presentation_effects);
        }
        // C++ AIRappelState: combat-drop rappel dest Z / kill-2 / addToContain.
        if is_rappelling {
            let done = self.tick_rappel_into_with_effects(object_id, presentation_effects);
            self.carry_on("tick_rappel_into_with_effects", done)?;
        }
        // PilotFindVehicleUpdate checks the actor's authored scan and controller.
        if has_pilot_find_vehicle {
            self.try_pilot_find_vehicle(object_id);
        }
        // AutoFindHealingUpdate / AutoFindRepair (30-frame cadence).
        if auto_heal_scan_due {
            self.try_auto_find_healing(object_id);
            self.try_auto_find_repair(object_id);
        }
        // C++ AIIdleState: CAN_BE_REPULSED idle units flee closest repulsor.
        if can_be_repulsed {
            let _ = self.try_idle_repulse(object_id);
        }
        // C++ AIIdleState: checkForCrateToPickup → aiMoveToObject.
        if has_crate_created {
            let _ = self.try_idle_crate_pickup(object_id);
        }
        // C++ AIHuntState parent machine: after AttackThenIdle kill, stay in hunt.
        let (resume_hunt, needs_mood_reset) =
            self.objects.get(&object_id).map_or((false, false), |obj| {
                let resume = obj.is_hunting()
                    && matches!(obj.ai_state(), AIState::Idle)
                    && obj.targeting.target.is_none()
                    && obj.is_alive();
                let mood = matches!(obj.unit_ai_runtime.current_leaf_state(), AIState::Idle)
                    && (obj.unit_ai_runtime.machine().idle_initialized
                        || obj.orders.idle_mood_reset_pending);
                (resume, mood)
            });
        if resume_hunt {
            self.unit_command_set_ai_state_with_effects(
                object_id,
                AIState::Patrolling,
                presentation_effects,
            )?;
        }
        // C++ AIIdleState::onEnter → resetNextMoodCheckTime, before the scan.
        if needs_mood_reset || resume_hunt {
            self.apply_pending_idle_mood_reset_with_effects(object_id, presentation_effects);
        }
        // C++ AIIdleState::update: mood scan / attack only — never AI_HUNT wander.
        if let Some(obj) = self.objects.get(&object_id) {
            if obj.has_temporary_ai_move() && obj.ai_state() != AIState::Dead {
                self.update_owned_path_retry(object_id);
                let done = self.dozer_update_primary_owned_with_effects(object_id, presentation_effects);
                self.carry_on("dozer_update_primary_owned_with_effects", done)?;
                return Ok(());
            }
            let ai_state = obj.ai_state().clone();
            let face_active = obj.face_active();
            if matches!(ai_state, AIState::Idle) && !face_active {
                let has_dozer = obj.work.dozer_tasks.primary.control.initialized
                    || obj.work.dozer_tasks.requests.iter().any(|r| r.target.is_some());
                self.update_owned_path_retry(object_id);
                if has_dozer {
                    self.dozer_update_primary_owned_with_effects(
                        object_id,
                        presentation_effects,
                    )?;
                }
                return Ok(());
            }
            let can_attack = obj.can_attack();
            if dense_world
                && !can_attack
                && !obj.is_kind_of(KindOf::Structure)
                && !obj.is_kind_of(KindOf::Worker)
                && !obj.is_kind_of(KindOf::Infantry)
                && !obj.is_kind_of(KindOf::Vehicle)
                && !obj.is_kind_of(KindOf::Aircraft)
                && obj.targeting.target.is_none()
                && matches!(ai_state, AIState::Idle)
            {
                self.update_owned_path_retry(object_id);
                let done = self.dozer_update_primary_owned_with_effects(object_id, presentation_effects);
                self.carry_on("dozer_update_primary_owned_with_effects", done)?;
                return Ok(());
            }
            let position = obj.get_position();
            let team = obj.team;
            let current_target = obj.targeting.target;
            if let Some(command) = self.process_ai_behavior_with_effects(
                object_id,
                ai_state.clone(),
                current_target,
                position,
                team,
                can_attack,
                self.timing.frame,
                dt,
                presentation_effects,
            ) {
                let done = self.apply_ai_command_with_effects(command, presentation_effects);
                self.carry_on("apply_ai_command_with_effects", done)?;
            }
            if ai_state == AIState::Dead && !ai_dead_entered_this_tick {
                self.update_base_ai_dead_owned(object_id);
            }
        }
        self.update_owned_path_retry(object_id);
        // C++ DozerAIUpdate::update invokes the retained derived machine
        // immediately after this actor's inherited AI update and command.
        let done = self.dozer_update_primary_owned_with_effects(object_id, presentation_effects);
        self.carry_on("dozer_update_primary_owned_with_effects", done)?;
        Ok(())
    }

    pub(in super::super) fn update_slaved_drone_follow_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        for &object in object_ids {
            let done = self.update_owned_slaved_object_with_effects(object, presentation_effects);
            self.carry_on("update_owned_slaved_object_with_effects", done)?;
        }
        Ok(())
    }

    pub(in super::super) fn update_demo_trap_detonate_when_killed_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_mines::{
            HostMineDetonateReason, demo_trap_detonates_when_killed, should_detonate_when_killed,
        };
        let due: Vec<ObjectId> = self
            .objects
            .awake()
            .filter_map(|(id, obj)| {
                let data = obj.effects.mine_data.as_ref()?;
                if should_detonate_when_killed(
                    data.kind,
                    demo_trap_detonates_when_killed(obj),
                    !obj.is_alive(),
                    data.detonated,
                    obj.status.under_construction || obj.status.sold,
                ) {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        for id in due {
            self.detonate_mine_internal_with_effects(
                id,
                HostMineDetonateReason::Killed,
                None,
                presentation_effects,
            )?;
        }
        Ok(())
    }

    /// C++ HelicopterSlowDeath beginSlowDeath attachParticle + follow object.
    fn sync_helicopter_attach_particle(&mut self, id: ObjectId) {
        let pos = self.objects.get(&id).map(|o| o.get_position());
        let Some(pos) = pos else {
            return;
        };
        let Some(mut h) = self
            .objects
            .get_mut(&id)
            .and_then(|o| o.life.demise.helicopter_slow_death.take())
        else {
            return;
        };
        if h.pending_attach {
            h.spawn_attach_particle(&mut self.weapons.combat_particles, pos, self.timing.frame, id);
        } else if h.is_active() || h.attach_system_id.is_some() {
            h.sync_attach_particle_position(&mut self.weapons.combat_particles, pos);
        }
        if let Some(obj) = self.objects.get_mut(&id) {
            obj.life.demise.helicopter_slow_death = Some(h);
        }
    }
}

/// Retail FXList.ini Sound nuggets when the FX store is not loaded.
fn heli_fx_fallback_sounds(fx: &str) -> Vec<String> {
    match fx {
        "FX_HelicopterHitGround" => vec!["ComancheCrash".into()],
        "FX_GroundedHelicopterBlowUp" | "FX_HelixHelicopterBlowUpBig" => {
            vec!["CarDie".into()]
        }
        "FX_HelicopterBladeExplosion" => vec!["ComancheSpinExplosion".into()],
        _ => Vec::new(),
    }
}
