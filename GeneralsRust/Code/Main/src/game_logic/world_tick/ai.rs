//! Ordered per-actor timers, damage callbacks and AI decisions.
#![allow(unused_imports, non_snake_case)]
use super::super::*;

#[cfg(feature = "game_client")]
use crate::game_logic::host_fx_list_dispatch::ObjectFxEnvironment;
use crate::game_logic::host_height_die::HeightDieIni;
use generals_sim::GameLogicResult;

mod damage;
mod death;
mod decisions;

fn has_pending_creation(object: &Object) -> bool {
    object.life.native_die_runtime.pending_create.is_some()
        || !object
            .life
            .death_effects
            .pending_create_object_die_spawns
            .is_empty()
}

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
            || (obj
                .thing()
                .template
                .modules
                .native_lifecycle_definitions
                .is_none()
                && self.check_lifetime)
    }

    fn needs_launcher(&self, obj: &Object) -> bool {
        let launcher = !obj.status.under_construction
            && (obj.abilities.powers.missile_launcher_building.is_some()
                || (self.check_launcher && obj.missile_launcher_ini().is_some()));
        launcher
            || (cfg!(feature = "game_client")
                && obj.display.collapse.structure_collapse_data.is_some())
    }

    fn needs_lifetime(&self, obj: &Object) -> bool {
        obj.condition.damage.poisoned_behavior.is_some()
            || obj.life.native_lifecycle.is_some()
            || self.may_expire(obj)
    }

    fn for_object(obj: &Object) -> Self {
        let template = obj.get_template();
        let traits = template.legacy_traits_for_name(&obj.identity.template_name);
        let needs_height_die = obj.life.native_lifecycle.is_none()
            && (obj.life.demise.height_die.is_some()
                || (obj
                    .thing()
                    .template
                    .modules
                    .native_lifecycle_definitions
                    .is_none()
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
        let has_weapons = obj.armament.weapon.is_some()
            || obj.armament.secondary_weapon.is_some()
            || obj.armament.tertiary_weapon.is_some();
        // `refresh_weapon_fire_status_at_frame` only reads `rates` on the
        // legacy non-frame-clock fallback without a native weapon rule.
        let needs_legacy_weapon_rates = has_weapons
            && obj
                .armament
                .slot(obj.armament.firing.active_weapon_slot)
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

    fn refresh(self, obj: &mut Object, frame: u32, rates: Option<[f32; 3]>) {
        // C++ ObjectWeaponStatusHelper every-frame getStatus:
        // refill auto-reload clips and flip READY when ClipReloadTime elapses.
        if self.armed {
            obj.refresh_weapon_fire_status_at_frame(frame, rates.as_ref().unwrap_or(&[1.0; 3]));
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
            && obj
                .display
                .collapse
                .structure_topple_data
                .as_ref()
                .is_some_and(|data| {
                    !matches!(
                    data.state,
                    crate::game_logic::host_structure_topple::HostStructureToppleState::Standing
                        | crate::game_logic::host_structure_topple::HostStructureToppleState::Done
                )
                });
        let has_temp_weapon_damaged = !obj
            .abilities
            .powers
            .temporary_weapon_runtime
            .damaged
            .is_empty();
        let has_effects = !obj
            .life
            .death_effects
            .pending_transition_damage_fx
            .is_empty()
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
    let power = &mut obj.abilities.powers.fire_weapon_power;
    let Some(shot) = power.as_mut().filter(|req| req.shots_remaining > 0) else {
        return false;
    };
    let target = shot.has_location.then_some((shot.target_x, shot.target_z));
    shot.shots_remaining -= 1;
    if shot.shots_remaining == 0 {
        *power = None;
    }
    let (x, z) = target.unwrap_or_else(|| {
        let pos = obj.get_position();
        (pos.x, pos.z)
    });
    obj.targeting.target_location = Some(glam::Vec3::new(x, 0., z));
    true
}

/// For the common timer-only path, decide what remains while the actor is
/// still borrowed. A death callback must first release and recheck the actor.
struct ActorDamage {
    after: AfterDamage,
    work: DamageWork,
    death: DeathStep,
}

struct ActorStatus {
    modules: LegacyModules,
    lifetime_due: bool,
    launcher_due: bool,
    #[cfg(feature = "game_client")]
    active_topple: bool,
    height_die_terrain: Option<(f32, Option<HeightDieIni>)>,
    pending_stump: Option<Stump>,
}

impl ActorStatus {
    // Lifetime callbacks can change the launcher, so defer that lookup
    // whenever this tick has a lifetime provider to run.
    fn sample(
        current: &Object,
        modules: LegacyModules,
        _active_topple: bool,
        height_die_terrain: Option<(f32, Option<HeightDieIni>)>,
        pending_stump: Option<Stump>,
    ) -> Self {
        let lifetime_due = modules.needs_lifetime(current);
        Self {
            lifetime_due,
            launcher_due: !lifetime_due && modules.needs_launcher(current),
            modules,
            #[cfg(feature = "game_client")]
            active_topple: _active_topple,
            height_die_terrain,
            pending_stump,
        }
    }
}

struct DeathPhase {
    #[cfg(feature = "game_client")]
    environment: Option<ObjectFxEnvironment>,
    viewer: Option<u32>,
    height_die_terrain: Option<(f32, Option<HeightDieIni>)>,
    pending_stump: Option<Stump>,
}

impl DeathPhase {
    fn needs_update(&self, obj: &Object) -> bool {
        self.height_die_terrain.is_some() || self.pending_stump.is_some() || Self::has_modules(obj)
    }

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

impl GameLogic {
    /// Advance the movement state before doLocomotor observes or patches its path.
    pub(in super::super) fn tick_host_pre_locomotor_movement_states(
        &mut self,
        object_ids: &[ObjectId],
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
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
                let can_request =
                    !object.has_temporary_ai_move() && !object.motion.navigation.waiting_for_path;
                object
                    .unit_ai_runtime
                    .update_tighten_path_check(can_request && !object.movement.path.is_empty());

                // AIMoveAndTightenState::computePath owns one retry when blocked and stuck.
                if !can_request || !object.motion.blocking.is_blocked_and_stuck {
                    continue;
                }
                let Some(destination) = object.motion.navigation.requested_destination else {
                    continue;
                };
                let Some(retry) = object.unit_ai_runtime.take_tighten_repath() else {
                    continue;
                };
                if !retry {
                    object.set_ai_root_state_from_result(
                        AIState::Idle,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );

                    continue;
                }
                let queue_now = object.begin_request_move_path(destination, self.timing.frame)
                    && object.motion.navigation.waiting_for_path;
                self.resolve_installed_path_layers(object_id);
                if queue_now && !self.try_install_flying_quick_path(object_id, destination) {
                    self.queue_initialized_path_request(object_id);
                }
            }
        }
        Ok(())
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
    pub(crate) fn update_ai(&mut self, object_ids: &[ObjectId], dt: f32) -> GameLogicResult<()> {
        self.with_own_services_mut(|this| {
            this.update_ai_with_effects(object_ids, dt, &mut ScriptPresentationEffects::default())
        })
    }

    pub(crate) fn update_ai_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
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
            auto_heal_scan_due: crate::game_logic::host_usa_pilot::auto_find_healing_scan_frame(
                self.timing.frame,
            ),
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

        self.tick_ai_parachutes(object_ids, presentation_effects)
    }

    // ParachuteContain inherits the normal-phase OpenContain update.
    // Keep it after the AI-entry pass and run it exactly once per object.
    fn tick_ai_parachutes(
        &mut self,
        object_ids: &[ObjectId],
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        if self.timing.frame == 0 {
            return Ok(());
        }
        for &id in object_ids {
            if self.objects.get(&id).is_some_and(|object| {
                object.thing().template.transport.contain_module.kind
                    == ContainModuleKind::Parachute
                    && !object.has_disabled_type()
            }) {
                let done = self.tick_parachute_contain_owned(id, effects);
                self.carry_on("tick_parachute_contain_owned", done)?;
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
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return Ok(());
        };
        let active_topple = Self::has_pending_topple_work(obj);
        if pass.is_inert(obj, active_topple) {
            obj.tick_terrain_decal_fade();
            obj.tick_selection_flash();
            return Ok(());
        }

        // Only actors that can enter callbacks need a retained identity.
        let Some(actor) = self.objects.handle(object_id) else {
            return Ok(());
        };
        let Some(status) = self.tick_actor_status(&actor, active_topple, presentation_effects)?
        else {
            return Ok(());
        };
        let Some(ActorDamage { after, work, death }) =
            self.tick_actor_timers(&actor, status, pass, falls, presentation_effects)?
        else {
            return Ok(());
        };
        if !self.deliver_actor_damage(&actor, work, death, presentation_effects)? {
            return Ok(());
        }
        self.finish_actor_update(&actor, pass, after, death, presentation_effects)
    }

    fn tick_actor_timers(
        &mut self,
        actor: &ActorHandle,
        status: ActorStatus,
        pass: AiPass,
        falls: &mut Vec<crate::game_logic::falling_tree::Sweep>,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<Option<ActorDamage>> {
        let object_id = actor.id();
        let mut after = AfterDamage::default();
        let Some(phase) =
            self.tick_lifetime_and_launcher(actor, status, pass, &mut after, presentation_effects)?
        else {
            return Ok(None);
        };
        let Some(mut obj) = self.objects.resolve_mut(actor) else {
            return Ok(None);
        };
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
            let Some(current) = self.objects.resolve_mut(actor) else {
                return Ok(None);
            };
            obj = current;
            rates
        } else {
            None
        };

        weapon.refresh(obj, self.timing.frame, rates);
        obj.tick_spy_vision_disabled(self.timing.frame);

        if obj.tick_disguise_transition() {
            after.disguise_halfpoint = self.advance_disguise_visual(object_id);
            let Some(current) = self.objects.resolve_mut(actor) else {
                return Ok(None);
            };
            obj = current;
        }

        let mut death = DeathStep::Continue;
        if phase.needs_update(obj) {
            #[cfg(not(feature = "game_client"))]
            let phase = DeathPhase {
                viewer: self.local_player_id(),
                ..phase
            };
            death = self.tick_death_modules(actor, phase, falls, presentation_effects)?;
            if death == DeathStep::Retired {
                return Ok(None);
            }
            let Some(current) = self.objects.resolve_mut(actor) else {
                return Ok(None);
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
            return Ok(None);
        }
        Ok(Some(ActorDamage { after, work, death }))
    }

    fn tick_actor_status(
        &mut self,
        actor: &ActorHandle,
        active_topple: bool,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<Option<ActorStatus>> {
        let object_id = actor.id();
        // Advance local update timers. DISABLED_HACKED/EMP expire in
        // the separate end-of-frame disabled-status phase.
        let Some(mut obj) = self.objects.resolve_mut(actor) else {
            return Ok(None);
        };
        let modules = LegacyModules::for_object(obj);

        let mut height_die_terrain = None;
        let mut defection_fx_available = false;
        let frenzy_expired = obj.armament.bonuses.frenzy
            && obj.armament.bonuses.frenzy_until_frame > 0
            && self.timing.frame >= obj.armament.bonuses.frenzy_until_frame;
        let defection_fx = obj
            .abilities
            .interactions
            .defection_helper
            .as_ref()
            .is_some_and(|h| h.undetected_defector && h.do_defector_fx);
        if modules.needs_height_die || frenzy_expired || defection_fx {
            let Some(object) = self.objects.resolve(actor) else {
                return Ok(None);
            };
            if modules.needs_height_die {
                let ini = object.legacy_height_die_ini();
                let terrain = self.height_die_terrain_at(
                    object.get_position(),
                    ini,
                    object.motion.surface.ground_height,
                );
                height_die_terrain = Some((terrain, ini));
            }
            defection_fx_available =
                defection_fx && self.receiving_drawable_available(object, presentation_effects);
            if frenzy_expired {
                self.set_owned_frenzy_bonus(object_id, None, 0);
            }
            let Some(current) = self.objects.resolve_mut(actor) else {
                return Ok(None);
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
        let defection_flash = obj.tick_defection_helper(self.timing.frame, defection_fx_available);
        let fire_weapon_power_shot = take_power_shot(obj);
        let current = if defection_flash.is_some() || fire_weapon_power_shot {
            if let Some(flash) = defection_flash {
                self.present_defection_flash(object_id, flash);
            }
            if fire_weapon_power_shot {
                self.unit_command_set_ai_state_with_effects(
                    object_id,
                    AIState::Attacking,
                    presentation_effects,
                )?;
            }
            let Some(current) = self.objects.resolve(actor) else {
                return Ok(None);
            };
            current
        } else {
            &*obj
        };
        Ok(Some(ActorStatus::sample(
            current,
            modules,
            active_topple,
            height_die_terrain,
            pending_stump,
        )))
    }

    fn tick_lifetime_and_launcher(
        &mut self,
        actor: &ActorHandle,
        status: ActorStatus,
        pass: AiPass,
        after: &mut AfterDamage,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<Option<DeathPhase>> {
        let object_id = actor.id();
        let ActorStatus {
            modules,
            lifetime_due,
            mut launcher_due,
            #[cfg(feature = "game_client")]
            active_topple,
            height_die_terrain,
            pending_stump,
        } = status;
        if lifetime_due {
            self.tick_actor_lifetime(actor, &modules, after, presentation_effects)?;
            let Some(obj) = self.objects.resolve(actor) else {
                return Ok(None);
            };
            launcher_due = modules.needs_launcher(obj);
        }
        #[cfg(feature = "game_client")]
        let environment = if active_topple || launcher_due {
            let env = self.observe_object_fx_environment_for(object_id);
            after.missile_idle_audio =
                self.tick_launcher_audio(object_id, pass.fx_player, &env, presentation_effects);
            Some(env)
        } else {
            None
        };
        #[cfg(not(feature = "game_client"))]
        if launcher_due {
            let Some(obj) = self.objects.resolve_mut(actor) else {
                return Ok(None);
            };
            let pos = obj.get_position();
            let action = obj.tick_missile_launcher_building(self.timing.frame);
            after.missile_idle_audio = Self::launcher_audio(obj, pos, action);
        }
        Ok(Some(DeathPhase {
            #[cfg(feature = "game_client")]
            environment,
            #[cfg(feature = "game_client")]
            viewer: pass.fx_player,
            #[cfg(not(feature = "game_client"))]
            viewer: None,
            height_die_terrain,
            pending_stump,
        }))
    }

    /// Poison pulses can destroy the actor or install a native lifecycle.
    /// Reacquire it before deciding which lifetime provider owns this tick.
    fn tick_actor_lifetime(
        &mut self,
        actor: &ActorHandle,
        modules: &LegacyModules,
        after: &mut AfterDamage,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let object_id = actor.id();
        let Some(mut obj) = self.objects.resolve_mut(actor) else {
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
            let Some(reborrowed) = self.objects.resolve_mut(actor) else {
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
            obj.abilities
                .powers
                .missile_launcher_building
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
            obj.sensors
                .disguise
                .shown_template
                .as_deref()
                .and_then(|name| self.definitions.templates.get(name))
        } else {
            None
        }
        .unwrap_or_else(|| obj.get_template());
        obj.display.appearance.drawable_instance_scale =
            crate::assets::mesh_asset_resolve::mesh_scale_from_template(visual_template);

        self.special_ops
            .unit_abilities
            .bomb_truck_disguise
            .record_transition_halfpoint();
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

    pub(in super::super) fn update_slaved_drone_follow_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        for &object in object_ids {
            let done = self.update_owned_slaved_object_with_effects(object, presentation_effects);
            self.carry_on("update_owned_slaved_object_with_effects", done)?;
        }
        Ok(())
    }

    pub(in super::super) fn update_demo_trap_detonate_when_killed_with_effects(
        &mut self,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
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
}

#[test]
fn ai_deferred_death_cannot_destroy_a_readmitted_actor() {
    let mut world = GameLogic::new();
    let id = ObjectId(91);
    let unit = Object::new(
        crate::game_logic::ThingTemplate::new("Replacement"),
        id,
        Team::USA,
    );
    world.objects.insert(id, unit);
    let original = world.objects.handle(id).unwrap();
    // Retain even the drawable token. Only the roster lifetime changes.
    let unit = world.objects.remove(&id).unwrap();
    world.objects.insert(id, unit);
    let pass = AiPass {
        dt: 1.0 / 30.0,
        dense_world: false,
        auto_heal_scan_due: false,
        enable_repulsors: false,
        #[cfg(feature = "game_client")]
        fx_player: None,
    };
    world
        .finish_actor_update(
            &original,
            pass,
            AfterDamage::default(),
            DeathStep::Destroy,
            &mut ScriptPresentationEffects::default(),
        )
        .unwrap();
    assert!(world.objects[&id].is_alive());
}
