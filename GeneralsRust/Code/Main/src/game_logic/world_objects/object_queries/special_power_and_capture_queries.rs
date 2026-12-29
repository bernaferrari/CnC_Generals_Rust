use super::*;

impl GameLogic {
    /// Combined object + SharedSyncedTimer + RequiredScience residual ready gate.
    ///
    /// C++ order: object alive → science (`canUseSpecialPower`) →
    /// sharedNSync / per-object cooldown.
    pub fn is_special_power_ready_for(
        &self,
        object_id: ObjectId,
        power: &crate::command_system::SpecialPowerType,
    ) -> bool {
        let Some(obj) = self.host_object(object_id) else {
            return false;
        };
        if !obj.is_alive() {
            return false;
        }
        // C++ Player.cpp:1240-1304 `doFindSpecialPowerSourceObject` /
        // `doCountSpecialPowersReady` refuse UNDER_CONSTRUCTION and SOLD.
        // `is_disabled()` already covers UC, but sell clears UC and keeps
        // the object alive — sold must be an explicit fire skip.
        if obj.status.under_construction || obj.status.sold {
            return false;
        }
        // C++ SpecialPowerModule::doSpecialPower / isReady: disabled objects cannot fire.
        // Covers underpowered POWERED SWs (PUC/Nuke), EMP, hacked, unmanned, etc.
        if obj.is_disabled() {
            return false;
        }
        // C++ SpecialPower.cpp:308 — no any-unit fallback when the object
        // does not carry this SpecialPowerModule (Frenzy/CashHack included).
        if !object_has_special_power_module(obj, power) {
            return false;
        }
        let parsed_module = obj.thing().template.special_power_module_for_command(power);
        // A parsed module's loaded SpecialPowerTemplate owns science and
        // SharedSyncedTimer policy.  Fall back only for command families not
        // yet represented by a source module record.
        let required_science = parsed_module
            .and_then(|module| module.required_science.as_deref())
            .or_else(|| {
                (parsed_module.is_none()).then(|| {
                    crate::game_logic::host_special_power_enum::special_power_required_science(
                        power,
                    )
                })
                .flatten()
            });
        if let Some(required) = required_science {
            // C++ SpecialPowerModule.cpp:278/323 getControllingPlayer, not first
            // same-faction slot. Mirror 1v1 USA/USA must not share science.
            match self.controlling_player_for_special_power(obj) {
                Some(player) if player.has_unlocked_science(required) => {}
                Some(_) => return false,
                // Fail-closed: science-gated powers need a controlling player residual.
                None => return false,
            }
        }
        let shared_n_sync = parsed_module
            .map(|module| module.shared_n_sync)
            .unwrap_or_else(|| {
                crate::game_logic::host_special_power_enum::special_power_uses_shared_synced_timer(
                    power,
                )
            });
        if shared_n_sync {
            // C++ doSpecialPower refuses a paused module independently of
            // SharedNSync; isReady only compares the player timer.
            if obj.is_special_power_countdown_paused(power) {
                return false;
            }
            // C++ getReadyFrame via Player::getOrStartSpecialPowerReadyFrame.
            if let Some(player) = self.controlling_player_for_special_power(obj) {
                if let Some(module) = parsed_module {
                    if player.authored_special_power_timers.get(&module.special_power_template.to_ascii_lowercase()).copied().unwrap_or(0.0) > 0.0 {
                        return false;
                    }
                } else if !player.is_shared_special_power_ready(power) {
                    return false;
                }
            }
            return true;
        }
        obj.is_special_power_ready(power)
    }

    /// Exact C++ `SpecialPowerModule::isReady` / `getPercentReady` state for
    /// one parsed behavior module.  Unlike the legacy object aggregate this is
    /// keyed by the module's own timer and pause refcount. SharedNSync follows
    /// the C++ branch order: readiness compares the controlling player's shared
    /// frame directly, while the paused percentage path remains observable for
    /// inverse-clock presentation.
    pub fn exact_special_power_module_readiness(
        &self,
        object_id: ObjectId,
        module: &crate::game_logic::thing::SpecialPowerModuleMetadata,
    ) -> Option<(bool, f32)> {
        let object = self.host_object(object_id)?;
        let name = module.shared_n_sync.then(|| module.special_power_template.to_ascii_lowercase());
        Some(self.power_readiness(object, module, name.as_deref().unwrap_or_default()))
    }

    fn power_readiness(
        &self,
        object: &Object,
        module: &crate::game_logic::thing::SpecialPowerModuleMetadata,
        template_lower: &str,
    ) -> (bool, f32) {
        let local = object
            .abilities.special_powers.authored_special_power_timers
            .get(&module.source_index)
            .copied()
            .unwrap_or_default();
        let mut remaining = local.0;
        if module.shared_n_sync {
            if let Some(player) = self.controlling_player_for_special_power(object) {
                remaining = player
                    .authored_special_power_timers
                    .get(template_lower)
                    .copied()
                    .unwrap_or(0.0);
            }
        }

        // Object::setDisabled pauseAllSpecialPowers is represented in this port
        // by freezing countdowns while a non-HELD disabled type is active.
        let effective_paused = local.1 > 0 || object.has_disabled_type_except_held();
        let ready = if module.shared_n_sync {
            remaining <= 0.0
        } else {
            !effective_paused && remaining <= 0.0
        };
        let reload_seconds = module.reload_time_frames as f32 / 30.0;
        let progress = if reload_seconds > 0.0 {
            1.0 - remaining / reload_seconds
        } else if remaining <= 0.0 {
            1.0
        } else {
            0.0
        };
        let percent_ready = if effective_paused && progress >= 1.0 {
            // SpecialPowerModule.cpp:299-303: a fully ready paused module still
            // draws a nearly complete inverse clock rather than 100%.
            0.99999
        } else if ready {
            1.0
        } else {
            progress
        };
        (ready, percent_ready)
    }

    /// Borrow registered objects directly while freezing one world. Only
    /// remote charges need the planter index, shared across all owners.
    /// Sample mutable timers every tick. Keep the previous ordered payload
    /// until the first changed module, even while the owner moves or fires.
    pub(crate) fn presentation_power_reader<'a>(
        &'a self,
    ) -> impl FnMut(
        &Object,
        &'a [crate::game_logic::thing::SpecialPowerModuleMetadata],
        Option<&std::sync::Arc<[generals_presentation::SpecialPowerModulePresentationState]>>,
    ) -> std::sync::Arc<[generals_presentation::SpecialPowerModulePresentationState]> + 'a {
        use game_engine::common::fast_hash::{FxHashMap, FxHashSet};
        use generals_presentation::SpecialPowerModulePresentationState as State;
        use std::sync::Arc;
        let mut names = FxHashMap::default();
        let planters = std::cell::OnceCell::new();
        let empty = Arc::<[State]>::default();
        move |object, modules, prior| {
            let old = prior.unwrap_or(&empty);
            if modules.is_empty() {
                return if old.is_empty() { old.clone() } else { empty.clone() };
            }
            let mut changed = None;
            for (index, module) in modules.iter().enumerate() {
                let name = names.entry(module.special_power_template.as_str())
                    .or_insert_with(|| module.special_power_template.to_ascii_lowercase());
                let (ready, percent_ready) = self.power_readiness(object, module, name);
                let (in_use, detonate_without_charges) = self.power_usage(object, module, name, || {
                    planters.get_or_init(|| {
                        self.host_objects().registered_values()
                            .filter(|other| other.is_alive())
                            .filter_map(|other| other.remote_charge_planter())
                            .collect::<FxHashSet<_>>()
                    }).contains(&object.id)
                });
                if changed.is_none() && old.get(index).is_some_and(|state| {
                    state.template_name == module.special_power_template
                        && state.ready == ready
                        && state.percent_ready.to_bits() == percent_ready.to_bits()
                        && state.in_use == in_use
                        && state.detonate_without_charges == detonate_without_charges
                }) {
                    continue;
                }
                changed.get_or_insert_with(|| {
                    let mut states = Vec::with_capacity(modules.len());
                    states.extend_from_slice(&old[..index]);
                    states
                }).push(State {
                    template_name: module.special_power_template.clone(),
                    ready,
                    percent_ready,
                    in_use,
                    detonate_without_charges,
                });
            }
            match changed {
                Some(states) => states.into(),
                None if old.len() == modules.len() => old.clone(),
                None => Arc::from(&old[..modules.len()]),
            }
        }
    }

    /// Exact C++ `SpecialAbilityUpdate::isPowerCurrentlyInUse(command)` state
    /// for one parsed SpecialPower behavior module (`ControlBarCommand.cpp:1406-1410`,
    /// `SpecialAbilityUpdate.cpp:546-576`).
    ///
    /// Returns `(in_use, detonate_without_charges)` scoped strictly to `module`
    /// so an active ability on one module never restricts unrelated special
    /// power buttons on the same object.
    pub fn exact_special_power_module_in_use(
        &self,
        object_id: ObjectId,
        module: &crate::game_logic::thing::SpecialPowerModuleMetadata,
    ) -> (bool, bool) {
        let Some(object) = self.host_object(object_id) else {
            return (false, false);
        };
        self.power_usage(object, module, &module.special_power_template.to_ascii_lowercase(), || {
            self.host_objects().registered_values()
                .any(|o| o.is_alive() && o.remote_charge_planter() == Some(object_id))
        })
    }

    fn power_usage(
        &self,
        object: &Object,
        module: &crate::game_logic::thing::SpecialPowerModuleMetadata,
        template_lower: &str,
        has_charge: impl FnOnce() -> bool,
    ) -> (bool, bool) {
        use crate::command_system::SpecialPowerType as CmdPower;
        use crate::game_logic::host_hero_abilities::{SpecialAbilityKind, SpecialAbilityPhase};
        use crate::game_logic::{
            CaptureChannelPhase, CapturePowerKind, HackerDisableChannelPhase,
            PendingSpecialAbility,
        };

        let object_id = object.id;
        let reload_time_frames = module.reload_time_frames;

        let is_remote_charge = matches!(
            module.command_power,
            Some(CmdPower::BurtonRemoteCharges | CmdPower::DemoKellRemoteCharges)
        ) || template_lower.contains("remotecharge");
        let detonate_without_charges = is_remote_charge && !has_charge();

        // 1. Capture channel (SpecialAbilityRangerCaptureBuilding / RedGuard / BlackLotus / Rebel)
        if let Some(capture) = object.abilities.interactions.capture_channel {
            let capture_kind =
                CapturePowerKind::from_special_power_template(&module.special_power_template);
            if capture_kind != CapturePowerKind::None {
                let in_use = match capture.phase {
                    CaptureChannelPhase::Unpacking | CaptureChannelPhase::Preparing => true,
                    CaptureChannelPhase::Packing => reload_time_frames > 0,
                };
                return (in_use, detonate_without_charges);
            }
        }

        // 2. Hacker Disable Building channel
        if let Some(hdb) = object.abilities.interactions.hacker_disable_channel {
            let matches_hdb = matches!(
                module.command_power,
                Some(CmdPower::HackerDisableBuilding | CmdPower::MicrowaveDisableBuilding)
            ) || template_lower == "specialabilityhackerdisablebuilding";
            if matches_hdb {
                let in_use = match hdb.phase {
                    HackerDisableChannelPhase::Approaching => false,
                    HackerDisableChannelPhase::Unpacking
                    | HackerDisableChannelPhase::Preparing => true,
                    HackerDisableChannelPhase::Packing => reload_time_frames > 0,
                };
                return (in_use, detonate_without_charges);
            }
        }

        // 3. Leftover SpecialAbilityUpdate channel (Black Lotus steal/disable,
        //    Burton timed/remote charges, Missile Defender laser-guided)
        if let Some(channel) = self.special_ops.unit_abilities.hero_abilities.ability_channel(object_id) {
            let matches_channel = match channel.kind {
                SpecialAbilityKind::StealCash => {
                    module.command_power == Some(CmdPower::BlackLotusStealCash)
                        || template_lower.contains("stealcash")
                }
                SpecialAbilityKind::DisableVehicle => {
                    module.command_power == Some(CmdPower::BlackLotusDisableVehicle)
                        || template_lower.contains("disablevehicle")
                }
                SpecialAbilityKind::PlantTimed => {
                    matches!(
                        module.command_power,
                        Some(
                            CmdPower::BurtonTimedCharges
                                | CmdPower::DemoKellTimedCharges
                                | CmdPower::DemoRebelTimedCharges
                        )
                    ) || template_lower.contains("timedcharge")
                }
                SpecialAbilityKind::PlantRemote => is_remote_charge,
                SpecialAbilityKind::LaserGuided => {
                    matches!(
                        module.command_power,
                        Some(CmdPower::MissileDefenderLaserGuided | CmdPower::LaserGuidedHowitzer)
                    ) || template_lower.contains("laserguided")
                }
            };
            if matches_channel {
                let in_use = match channel.phase {
                    SpecialAbilityPhase::Facing => false,
                    SpecialAbilityPhase::Unpacking | SpecialAbilityPhase::Preparing => true,
                    SpecialAbilityPhase::Packing => reload_time_frames > 0,
                };
                return (in_use, detonate_without_charges);
            }
        }

        // 4. Pending special abilities currently within start range (using_ability)
        if object.status.using_ability
            && let Some(pending) = self.special_ops.tactical_powers.pending_special_abilities.get(&object_id)
        {
            let matches_pending = match pending {
                PendingSpecialAbility::Hijack { .. } => template_lower.contains("hijack"),
                PendingSpecialAbility::Sabotage { .. } => template_lower.contains("sabotage"),
                PendingSpecialAbility::CarBomb { .. } => template_lower.contains("carbomb"),
                PendingSpecialAbility::SnipeVehicle { .. } => {
                    template_lower.contains("snipevehicle")
                }
                PendingSpecialAbility::PlantTimedDemoCharge { .. } => {
                    matches!(
                        module.command_power,
                        Some(
                            CmdPower::BurtonTimedCharges
                                | CmdPower::DemoKellTimedCharges
                                | CmdPower::DemoRebelTimedCharges
                        )
                    ) || template_lower.contains("timedcharge")
                }
                PendingSpecialAbility::PlantRemoteDemoCharge { .. } => is_remote_charge,
                PendingSpecialAbility::StealCashHack { .. } => {
                    module.command_power == Some(CmdPower::BlackLotusStealCash)
                        || template_lower.contains("stealcash")
                }
                PendingSpecialAbility::DisableVehicleHack { .. } => {
                    module.command_power == Some(CmdPower::BlackLotusDisableVehicle)
                        || template_lower.contains("disablevehicle")
                }
                PendingSpecialAbility::HackerDisableBuilding { .. } => {
                    matches!(
                        module.command_power,
                        Some(CmdPower::HackerDisableBuilding | CmdPower::MicrowaveDisableBuilding)
                    ) || template_lower == "specialabilityhackerdisablebuilding"
                }
                PendingSpecialAbility::DisguiseAsVehicle { .. } => {
                    module.command_power == Some(CmdPower::DisguiseAsVehiclePower)
                        || template_lower.contains("disguise")
                }
                PendingSpecialAbility::PlantBoobyTrap { .. } => {
                    template_lower.contains("boobytrap")
                }
                PendingSpecialAbility::HelixNapalmBomb { .. } => {
                    matches!(
                        module.command_power,
                        Some(CmdPower::HelixNapalmBomb | CmdPower::HelixNukeBomb)
                    ) || template_lower.contains("napalmbomb")
                        || template_lower.contains("nukebomb")
                }
            };
            if matches_pending {
                return (true, detonate_without_charges);
            }
        }

        (false, detonate_without_charges)
    }

    /// Consume charge with SharedSyncedTimer residual when applicable.
    pub fn consume_special_power_charge_for(
        &mut self,
        object_id: ObjectId,
        power: &crate::command_system::SpecialPowerType,
    ) -> bool {
        if !self.is_special_power_ready_for(object_id, power) {
            return false;
        }
        self.start_special_power_recharge_for(object_id, power)
    }

    pub(crate) fn start_special_power_recharge_for(
        &mut self,
        object_id: ObjectId,
        power: &crate::command_system::SpecialPowerType,
    ) -> bool {
        let (owner_id, team, parsed_module) = match self.host_object(object_id) {
            Some(o) => (
                self.player_owner_for_host_object(o),
                o.team,
                o.thing()
                    .template
                    .special_power_module_for_command(power)
                    .cloned(),
            ),
            None => return false,
        };
        // Cooldown-tracked objects without a parsed module record consume via
        // the residual reload table below (C++ SpecialPowerModule::isReady /
        // startPowerRecharge read the live timer, not a parsed INI record).
        // Only objects with no module evidence at all fail closed — and that
        // case already returned false inside is_special_power_ready_for.
        let reload = parsed_module
            .as_ref()
            .map(|module| module.reload_time_frames as f32 / 30.0)
            .unwrap_or_else(|| {
                crate::game_logic::host_special_power_enum::special_power_reload_seconds(
                    power,
                )
                .unwrap_or_else(|| {
                    self.host_object(object_id)
                        .map(|o| o.abilities.powers.special_power_cooldown)
                        .unwrap_or(10.0)
                })
            });

        let shared_n_sync = parsed_module
            .as_ref()
            .map(|module| module.shared_n_sync)
            .unwrap_or_else(|| {
                crate::game_logic::host_special_power_enum::special_power_uses_shared_synced_timer(
                    power,
                )
            });
        let frame = self.timing.frame;
        if shared_n_sync {
            if let Some(module) = parsed_module.as_ref() {
                if let Some(player) = owner_id.and_then(|id| self.get_player_mut(id)) {
                    let key = module.special_power_template.to_ascii_lowercase();
                    player.authored_special_power_timers.insert(key, reload);
                }
                return true;
            }
            if let Some(pid) = owner_id {
                if let Some(player) = self.get_player_mut(pid) {
                    player.reset_shared_special_power_timer(power, reload);
                }
            }
            // Mirror onto living objects owned by the same controlling player.
            // C++ SharedNSync is per-Player, not per-faction.
            for obj in self.objects.registered_values_mut() {
                let same_controller = match owner_id {
                    Some(want) => {
                        obj.owner_player_id == Some(want)
                            || (obj.owner_player_id.is_none() && obj.team == team)
                    }
                    None => obj.team == team && obj.owner_player_id.is_none(),
                };
                if !same_controller || !obj.is_alive() {
                    continue;
                }
                if reload > 0.0 {
                    obj.abilities.special_powers.cooldowns.insert(power.clone(), reload);
                } else {
                    obj.abilities.special_powers.cooldowns.remove(power);
                }
                obj.refresh_special_power_aggregate_cooldown();
            }
        } else if let Some((obj, audio_events)) = self.host_object_and_audio_events_mut(object_id) {
            if let Some(module) = parsed_module.as_ref() {
                obj.start_power_recharge_with_frames(power, module.reload_time_frames);
                obj.set_ai_state(
                    AIState::Idle,
                    frame,
                    &mut crate::game_logic::ObjectAudio::queue(audio_events),
                );
            } else {
                obj.consume_special_power_charge(
                    power,
                    frame,
                    &mut crate::game_logic::ObjectAudio::queue(audio_events),
                );
            }
        }
        true
    }

    /// C++ `Object::getControllingPlayer` residual for science / SharedNSync.
    pub(super) fn controlling_player_for_special_power(&self, obj: &Object) -> Option<&Player> {
        let owner_id = self.player_owner_for_host_object(obj)?;
        self.roster.players.get(&owner_id)
    }

    /// C++ `ScriptActions::doNamedStopSpecialPowerCountdown`.
    pub fn script_pause_special_power_countdown(
        &mut self,
        object_id: ObjectId,
        power: &crate::command_system::SpecialPowerType,
        pause: bool,
    ) -> bool {
        let Some(obj) = self.host_object_mut(object_id) else {
            return false;
        };
        obj.pause_special_power_countdown(power, pause);
        true
    }

    /// C++ `ScriptActions::doNamedSetSpecialPowerCountdown`.
    pub fn script_set_special_power_countdown(
        &mut self,
        object_id: ObjectId,
        power: &crate::command_system::SpecialPowerType,
        seconds: i32,
    ) -> bool {
        let Some(obj) = self.host_object_mut(object_id) else {
            return false;
        };
        obj.set_special_power_ready_seconds(power, seconds.max(0) as f32);
        true
    }

    /// C++ `ScriptActions::doNamedAddSpecialPowerCountdown`.
    pub fn script_add_special_power_countdown(
        &mut self,
        object_id: ObjectId,
        power: &crate::command_system::SpecialPowerType,
        seconds: i32,
    ) -> bool {
        let Some(obj) = self.host_object(object_id) else {
            return false;
        };
        let remaining = obj.thing().template.special_power_module_for_command(power)
            .filter(|module| module.shared_n_sync)
            .and_then(|module| self.controlling_player_for_special_power(obj).map(|player|
                player.authored_special_power_timers.get(&module.special_power_template.to_ascii_lowercase()).copied().unwrap_or(0.0)))
            .unwrap_or_else(|| obj.special_power_countdown_seconds(power));
        let next = remaining + seconds as f32;
        let Some(obj) = self.host_object_mut(object_id) else { return false };
        obj.set_special_power_ready_seconds(power, next.max(0.0));
        true
    }

    /// CPP ScriptEngine.cpp5975-5991: resolve the literal name in this
    /// session's live objects. THIS_OBJECT belongs to the supplied script context.
    pub fn host_object_id_by_script_name(&self, unit_name: &str) -> Option<ObjectId> {
        let target = self.scenario.scripting.named_script_cache.lookup(unit_name)?;
        self.resolve_named_script_target(target).map(|object| object.id)
    }

    /// Apply NAMED_STOP/START/SET/ADD_SPECIAL_POWER_COUNTDOWN to a named host object.
    pub fn script_named_special_power_countdown(
        &mut self,
        unit_name: &str,
        power_name: &str,
        op: crate::game_logic::NamedSpecialPowerCountdownOp,
        seconds: i32,
    ) -> bool {
        use crate::game_logic::NamedSpecialPowerCountdownOp;
        use generals_sim::scripting::special_power_actions::CountdownChange;
        let Some(object_id) = self.host_object_id_by_script_name(unit_name) else {
            return false;
        };
        let change = match op {
            NamedSpecialPowerCountdownOp::Stop => CountdownChange::Pause(true),
            NamedSpecialPowerCountdownOp::Start => CountdownChange::Pause(false),
            NamedSpecialPowerCountdownOp::Set => CountdownChange::Set(seconds),
            NamedSpecialPowerCountdownOp::Add => CountdownChange::Add(seconds),
        };
        self.apply_script_special_power_countdown(object_id, power_name, change)
    }

    pub(crate) fn apply_script_special_power_countdown(
        &mut self,
        object_id: ObjectId,
        power_name: &str,
        change: generals_sim::scripting::special_power_actions::CountdownChange,
    ) -> bool {
        use crate::command_system::special_power_type_from_template_name;
        use generals_sim::scripting::special_power_actions::CountdownChange;
        let Some(object) = self.host_object(object_id) else {
            return false;
        };
        let authored = object.thing().template.powers.special_power_modules.iter()
            .find(|module| module.special_power_template.eq_ignore_ascii_case(power_name))
            .map(|module| {
                let shared_remaining = if module.shared_n_sync {
                    self.controlling_player_for_special_power(object).map(|player| {
                        player.authored_special_power_timers
                            .get(&module.special_power_template.to_ascii_lowercase())
                            .copied()
                            .unwrap_or(0.0)
                    })
                } else {
                    None
                };
                (module.source_index, shared_remaining)
            });
        if let Some((index, shared_remaining)) = authored {
            let Some(object) = self.host_object_mut(object_id) else { return false };
            let state = object.abilities.special_powers.authored_special_power_timers.entry(index).or_default();
            match change {
                CountdownChange::Pause(true) => state.1 = state.1.saturating_add(1),
                CountdownChange::Pause(false) => state.1 = state.1.saturating_sub(1),
                CountdownChange::Set(seconds) => state.0 = seconds.max(0) as f32,
                CountdownChange::Add(seconds) => {
                    state.0 = (shared_remaining.unwrap_or(state.0) + seconds as f32).max(0.0);
                }
            }
            object.refresh_special_power_aggregate_cooldown();
            return true;
        }
        let Some(power) = special_power_type_from_template_name(power_name) else {
            return false;
        };
        // An enum adapter must not redirect an authored template name to a
        // different module that happens to share its command family.
        if object.thing().template.special_power_module_for_command(&power).is_some() {
            return false;
        }
        match change {
            CountdownChange::Pause(pause) => {
                self.script_pause_special_power_countdown(object_id, &power, pause)
            }
            CountdownChange::Set(seconds) => {
                self.script_set_special_power_countdown(object_id, &power, seconds)
            }
            CountdownChange::Add(seconds) => {
                self.script_add_special_power_countdown(object_id, &power, seconds)
            }
        }
    }

    /// Tick all players' SharedSyncedTimer residual cooldowns.
    ///
    /// Fires EVA SuperweaponReady residual when a PublicTimer power finishes
    /// recharging (own/ally/enemy classification via try_eva_superweapon_ready).
    pub fn tick_shared_special_power_timers(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let mut authored_ready = Vec::new();
        let mut ready_events: Vec<(u32, String)> = Vec::new();
        for player in self.roster.players.values_mut() {
            let player_id = player.id;
            for (template, remaining) in player.authored_special_power_timers.iter_mut() {
                let was = *remaining;
                *remaining = (*remaining - dt).max(0.0);
                if was > 0.0 && *remaining <= 0.0 {
                    authored_ready.push((player_id, template.clone()));
                }
            }
            for power in player.tick_shared_special_power_timers(dt) {
                use crate::game_logic::host_special_power_enum::special_power_has_public_timer;
                if !special_power_has_public_timer(&power) {
                    continue;
                }
                // Map power → structure template name residual for EVA classifier.
                let template = match power {
                    crate::command_system::SpecialPowerType::ParticleCannon
                    | crate::command_system::SpecialPowerType::SuperweaponParticleCannon
                    | crate::command_system::SpecialPowerType::LaserCannon => {
                        "AmericaParticleCannonUplink"
                    }
                    crate::command_system::SpecialPowerType::NuclearMissile
                    | crate::command_system::SpecialPowerType::NukeNeutronMissile
                    | crate::command_system::SpecialPowerType::SuperweaponNeutronMissile => {
                        "ChinaNuclearMissileLauncher"
                    }
                    crate::command_system::SpecialPowerType::ScudStorm => "GLAScudStorm",
                    _ => continue, // EVA only for PUC/Nuke/Scud residual family
                };
                ready_events.push((player_id, template.to_string()));
            }
        }
        for (player_id, template) in authored_ready {
            let source = self.objects.registered_values().find_map(|obj| {
                if self.player_owner_for_host_object(obj) != Some(player_id) {
                    return None;
                }
                obj.thing()
                    .template
                    .powers.special_power_modules
                    .iter()
                    .find(|module| {
                        module.shared_n_sync
                            && module.public_timer
                            && module
                                .special_power_template
                                .eq_ignore_ascii_case(&template)
                    })
                    .map(|module| (obj.id, module.source_index))
            });
            if let Some((source_id, module_index)) = source {
                self.try_eva_superweapon_ready_for_source_module(source_id, module_index);
            }
        }
        for (player_id, name) in ready_events {
            self.try_eva_superweapon_ready_for_player(player_id, &name);
        }
    }

    /// Wake every matching behavior on objects controlled by the receiving player.
    pub fn on_special_power_science_creation(&mut self, player_id: u32, science_name: &str) {
        use generals_sim::science::normalize_science_name;
        if !self.roster.players.contains_key(&player_id) {
            return;
        }
        let science = normalize_science_name(science_name);
        if science.is_empty() {
            return;
        }
        let matches: Vec<_> = self.objects.registered_values()
            .filter(|object| self.player_owner_for_host_object(object) == Some(player_id))
            .flat_map(|object| object.thing().template.powers.special_power_modules.iter()
                .filter(|module| module.required_science.as_deref().is_some_and(|required|
                    normalize_science_name(required).eq_ignore_ascii_case(&science)))
                .map(move |module| (object.id, module.source_index, module.special_power_template.to_ascii_lowercase(),
                    module.shared_n_sync, module.starts_paused, module.public_timer,
                    object.is_kind_of(KindOf::Structure))))
            .collect();
        for (object_id, index, template, shared, starts_paused, public, structure) in matches {
            if shared {
                if let Some(player) = self.roster.players.get_mut(&player_id) {
                    player.authored_special_power_timers.insert(template, 0.0);
                }
            }
            if let Some(object) = self.objects.get_mut(&object_id) {
                let state = object.abilities.special_powers.authored_special_power_timers.entry(index).or_default();
                state.0 = 0.0;
                if starts_paused {
                    state.1 = state.1.saturating_add(1);
                }
                if public && structure {
                    object.abilities.special_powers.authored_public_timer_hidden_by_science.remove(&index);
                    object.abilities.special_powers.authored_public_timer_registered.insert(index);
                }
                object.refresh_special_power_aggregate_cooldown();
            }
        }
        self.apply_cash_bounty_for_added_science(player_id, science_name);
    }

    #[cfg(test)]
    pub fn team_has_completed_capture_upgrade(&self, team: Team) -> bool {
        let Some(player) = self.roster.players.values().find(|player| player.team == team) else {
            return true;
        };
        capture_upgrade_names_for_team(team)
            .iter()
            .any(|upgrade| player.has_unlocked_upgrade(upgrade))
    }

    /// C++ `ActionManager::canCaptureBuilding` authority slice.
    ///
    /// This is intentionally shared by physical RMB classification, command
    /// execution, and the in-progress capture state.  It retains the exact
    /// Object INI semantic inputs (SpecialPower, CAPTURABLE,
    /// IMMUNE_TO_CAPTURE, GarrisonContain) rather than deriving permission
    /// from Infantry/Hero/template spelling.
    pub fn can_unit_capture_building(
        &self,
        source_id: ObjectId,
        target_id: ObjectId,
        require_power_ready: bool,
    ) -> bool {
        use game_engine::common::game_common::Relationship;

        if source_id == target_id {
            return false;
        }
        let Some(source) = self.objects.get(&source_id) else {
            return false;
        };
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };

        let Some(power) = source.thing().template.capture.power.special_power_type() else {
            return false;
        };
        if !source.is_alive()
            || !source.can_move()
            || !target.is_alive()
            || !target.is_kind_of(KindOf::Structure)
            || target.status.under_construction
            || target.status.sold
            || target.thing().template.capture.immune_to_capture
            // C++ ActionManager rejects a pure-stealth target before the
            // relationship/capturable tests.  A disguise is intentionally
            // not pure stealth for this purpose.
            || (target.status.stealthed && !target.status.detected && !target.status.disguised)
        {
            return false;
        }
        if require_power_ready && !self.is_special_power_ready_for(source_id, &power) {
            return false;
        }

        if require_power_ready {
            if let Some(owner_id) = self.player_owner_for_host_object(source) {
                if self
                    .roster.players
                    .get(&owner_id)
                    .is_some_and(|_| self.is_local_player(owner_id))
                {
                    let shroud_manager = self.services.world_services.shroud();
                    let visible = shroud_manager
                        .lock()
                        .map(|shroud| shroud.can_see_object(owner_id, target_id.0))
                        .unwrap_or(false);
                    if !visible {
                        return false;
                    }
                }
            }
        }

        // Player ownership is authoritative whenever both objects have it.
        // Map/unowned objects keep the old faction/Neutral fallback rather
        // than being fabricated into a player relation.
        let relation = if self.has_object_ownership_provenance(source, target) {
            self.object_relationship(source, target)
        } else if source.team == target.team {
            Relationship::Allies
        } else if source.team == Team::Neutral || target.team == Team::Neutral {
            Relationship::Neutral
        } else {
            Relationship::Enemies
        };
        if !(relation == Relationship::Enemies
            || (target.thing().template.capture.capturable && relation != Relationship::Allies))
        {
            return false;
        }

        // C++ rejects a garrisonable target containing any non-stealthed
        // occupant, and *separately* rejects an apparent friendly occupant.
        // The latter is not conditional on a GarrisonContain module, so do
        // not accidentally authorize a structure whose runtime occupant list
        // still contains a friendly child. Missing objects are conservatively
        // rejected so stale links cannot make a defended building capturable.
        let target_is_garrisonable = target.thing().template.transport.garrison_contain_max.is_some();
        for &contained_id in target.contained_unit_ids() {
            let Some(contained) = self.objects.get(&contained_id) else {
                return false;
            };
            if target_is_garrisonable && !contained.status.stealthed {
                return false;
            }
            let contained_relation = if self.has_object_ownership_provenance(source, contained) {
                self.object_relationship(source, contained)
            } else if source.team == contained.team {
                Relationship::Allies
            } else if source.team == Team::Neutral || contained.team == Team::Neutral {
                Relationship::Neutral
            } else {
                Relationship::Enemies
            };
            if contained_relation == Relationship::Allies {
                return false;
            }
        }
        true
    }

    /// Exact readiness gate for a parsed Hacker Disable Building
    /// `SpecialAbility` module.  This deliberately bypasses the old global
    /// command-enum residual table: C++ owns HDB reload/science/shared state
    /// in the loaded SpecialPowerTemplate paired with this object.
    pub fn is_hacker_disable_building_ready(&self, source_id: ObjectId) -> bool {
        let Some(source) = self.objects.get(&source_id) else {
            return false;
        };
        let Some(metadata) = source.thing().template.powers.hacker_disable_building.as_ref() else {
            return false;
        };
        let power = metadata.command_power();
        if !metadata.update_module_starts_attack
            || metadata.scripted_special_power_only
            || !source.is_alive()
            || source.is_disabled()
            || source.is_special_power_countdown_paused(&power)
        {
            return false;
        }

        let owner_id = self.player_owner_for_host_object(source);
        if let Some(required_science) = metadata.required_science.as_deref() {
            let Some(owner_id) = owner_id else {
                return false;
            };
            if !self
                .roster.players
                .get(&owner_id)
                .is_some_and(|player| player.has_unlocked_science(required_science))
            {
                return false;
            }
        }
        if metadata.shared_n_sync {
            let Some(owner_id) = owner_id else {
                return false;
            };
            return self.roster.players.get(&owner_id).is_some_and(|player|
                player.authored_special_power_timers.get(&metadata.special_power_template.to_ascii_lowercase()).copied().unwrap_or(0.0) <= 0.0);
        }
        source.is_special_power_ready(&power)
    }

    /// Start the exact parsed HDB reload at C++
    /// `SpecialAbilityUpdate::startPreparation`, not at click time.
    pub fn consume_hacker_disable_building_charge(&mut self, source_id: ObjectId) -> bool {
        if !self.is_hacker_disable_building_ready(source_id) {
            return false;
        }
        let Some((metadata, owner_id)) = self.objects.get(&source_id).and_then(|source| {
            source
                .thing()
                .template
                .powers.hacker_disable_building
                .clone()
                .map(|metadata| (metadata, self.player_owner_for_host_object(source)))
        }) else {
            return false;
        };
        let power = metadata.command_power();
        if metadata.shared_n_sync {
            let Some(owner_id) = owner_id else {
                return false;
            };
            let Some(player) = self.roster.players.get_mut(&owner_id) else {
                return false;
            };
            let key = metadata.special_power_template.to_ascii_lowercase();
            // The readiness query above is C++ getOrStart: it creates a ready
            // entry before startPowerRecharge resets it.
            player.authored_special_power_timers.insert(key, metadata.reload_time_frames as f32 / 30.0);
        } else if let Some(source) = self.objects.get_mut(&source_id) {
            source.start_power_recharge_with_frames(&power, metadata.reload_time_frames);
        } else {
            return false;
        }
        true
    }

    /// C++ `ActionManager::canDisableBuildingViaHacking` authority slice.
    ///
    /// Both executor and the in-progress HDB channel call this typed path.
    /// `require_power_ready=false` preserves a channel that has already begun
    /// its authored recharge; it still revalidates all live source/target
    /// semantics without treating an expired cooldown as a cancellation.
    pub fn can_unit_hacker_disable_building(
        &self,
        source_id: ObjectId,
        target_id: ObjectId,
        require_power_ready: bool,
    ) -> bool {
        use game_engine::common::game_common::Relationship;

        if source_id == target_id {
            return false;
        }
        let Some(source) = self.objects.get(&source_id) else {
            return false;
        };
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        let Some(metadata) = source.thing().template.powers.hacker_disable_building.as_ref() else {
            return false;
        };
        if !metadata.update_module_starts_attack
            || metadata.scripted_special_power_only
            || !source.is_alive()
            || source.is_disabled()
            || !target.is_alive()
            || !target.is_kind_of(KindOf::Structure)
            || target.life.rebuild_hole.present
            || target.status.under_construction
            || target.is_effectively_stealthed()
        {
            return false;
        }
        if require_power_ready && !self.is_hacker_disable_building_ready(source_id) {
            return false;
        }

        // `isObjectShroudedForAction` applies to human click authority, not
        // an already running update.  Main's local player is the exact host
        // representation of C++ PLAYER_HUMAN; stale/poisoned visibility fails
        // closed rather than turning an unseen enemy into a valid target.
        if require_power_ready {
            if let Some(owner_id) = self.player_owner_for_host_object(source) {
                if self
                    .roster.players
                    .get(&owner_id)
                    .is_some_and(|_| self.is_local_player(owner_id))
                {
                    let shroud_manager = self.services.world_services.shroud();
                    let visible = shroud_manager
                        .lock()
                        .map(|shroud| shroud.can_see_object(owner_id, target_id.0))
                        .unwrap_or(false);
                    if !visible {
                        return false;
                    }
                }
            }
        }

        // C++ ActionManager SPECIAL_HACKER_DISABLE_BUILDING reads
        // `obj->getRelationship(target)` (Object.cpp:1548-1568), which falls
        // through to the controlling players' team relationship: two living
        // players on different non-neutral teams are ENEMIES even when the
        // lobby carries no explicit playerEnemies row. A strict player-map
        // NEUTRAL must not hard-reject that default hostility.
        let mut relation = match (source.owner_player_id, target.owner_player_id) {
            (Some(source_owner), Some(target_owner))
                if self.player_owner_for_host_object(source) == Some(source_owner)
                    && self.player_owner_for_host_object(target) == Some(target_owner) =>
            {
                self.player_relationship(source_owner, target_owner)
            }
            (None, None) if self.uses_legacy_team_ownership_fallback() => {
                if source.team == target.team {
                    Relationship::Allies
                } else if source.team == Team::Neutral || target.team == Team::Neutral {
                    Relationship::Neutral
                } else {
                    Relationship::Enemies
                }
            }
            _ => Relationship::Neutral,
        };
        if relation == Relationship::Neutral
            && source.team != Team::Neutral
            && target.team != Team::Neutral
            && source.team != target.team
        {
            relation = Relationship::Enemies;
        }
        if relation != Relationship::Enemies {
            return false;
        }

        // C++ permits either a normal capturable building or its FSTechnology
        // exception.  The exception has to remain separate: a technology
        // structure is legal even if it lacks CAPTURABLE, but not if immune.
        let capturable = target.thing().template.capture.capturable && !target.life.rebuild_hole.present;
        let technology_exception =
            target.is_kind_of(KindOf::FSTechnology) && !target.thing().template.capture.immune_to_capture;
        if !(capturable || technology_exception) {
            return false;
        }

        // `appearsToContainFriendlies` is independent of GarrisonContain.
        // A stale contained id is unknown to C++; fail closed rather than
        // making malformed containment look empty and hackable.
        for &contained_id in target.contained_unit_ids() {
            let Some(contained) = self.objects.get(&contained_id) else {
                return false;
            };
            let contained_relation = match (source.owner_player_id, contained.owner_player_id) {
                (Some(source_owner), Some(contained_owner))
                    if self.player_owner_for_host_object(source) == Some(source_owner)
                        && self.player_owner_for_host_object(contained)
                            == Some(contained_owner) =>
                {
                    self.player_relationship(source_owner, contained_owner)
                }
                (None, None) if self.uses_legacy_team_ownership_fallback() => {
                    if source.team == contained.team {
                        Relationship::Allies
                    } else if source.team == Team::Neutral || contained.team == Team::Neutral {
                        Relationship::Neutral
                    } else {
                        Relationship::Enemies
                    }
                }
                _ => Relationship::Neutral,
            };
            if contained_relation == Relationship::Allies {
                return false;
            }
        }
        true
    }

    pub fn local_player_id(&self) -> Option<u32> {
        self.roster.local_player_id
            .filter(|id| self.roster.players.contains_key(id))
    }

    pub fn is_local_player(&self, player_id: u32) -> bool {
        self.local_player_id() == Some(player_id)
    }

    /// Override a player's display name (used by CLI / networking parity).
    pub fn set_player_name(&mut self, player_id: u32, name: &str) -> bool {
        if let Some(player) = self.roster.players.get_mut(&player_id) {
            player.name = name.to_string();
            true
        } else {
            false
        }
    }

    /// Override a player's team/faction at runtime (used by menu selection).
    pub fn set_player_team(&mut self, player_id: u32, team: Team) -> bool {
        if let Some(player) = self.roster.players.get_mut(&player_id) {
            player.team = team;
            true
        } else {
            false
        }
    }

    #[inline]
    pub fn start_new_game_with_faction(
        &mut self,
        mode: GameMode,
        player_id: u32,
        faction_team: Team,
        setup_skirmish_ai: bool,
    ) -> Result<(), String> {
        self.start_new_game(mode)?;
        let _ = self.set_player_team(player_id, faction_team);
        if setup_skirmish_ai {
            self.setup_skirmish_ai(player_id);
        }
        Ok(())
    }

    /// C++ GameInfo/SidesList start path for a selected Campaign or Challenge
    /// PlayerTemplate.  The exact identity is resolved before any base-team
    /// behavior is chosen; an invalid late resolution removes the local player
    /// instead of starting the wrong General.
    #[inline]
    pub fn start_new_game_with_player_template(
        &mut self,
        mode: GameMode,
        player_id: u32,
        player_template: PlayerTemplateIdentity,
    ) -> Result<bool, String> {
        self.start_new_game(mode)?;
        if !self.bind_player_template_identity(player_id, player_template) {
            log::error!(
                "Rejecting selected PlayerTemplate after session reset; removing local player {} rather than falling back to a base Team",
                player_id
            );
            self.roster.players.remove(&player_id);
            if self.roster.local_player_id == Some(player_id) {
                self.select_local_player(None);
            }
            self.definitions.player_setup.player_template_bindings.remove(&player_id);
            return Ok(false);
        }
        Ok(true)
    }

    /// Bind an already validated offline GameInfo slot selection to an
    /// existing bootstrap player. Campaign/Challenge and offline Skirmish
    /// share this exact C++ `Player::init(PlayerTemplate)` seam; callers
    /// remain responsible for restoring any GameInfo dict overrides (such as
    /// the per-slot color) after this template-owned state is applied.
    pub(crate) fn bind_player_template_identity(
        &mut self,
        player_id: u32,
        player_template: PlayerTemplateIdentity,
    ) -> bool {
        self.with_own_services_mut(|this| {
            this.bind_player_template_identity_with_services(player_id, player_template)
        })
    }

    pub(super) fn bind_player_template_identity_with_services(
        &mut self,
        player_id: u32,
        player_template: PlayerTemplateIdentity,
    ) -> bool {
        let Some(template) = self.resolve_player_template_identity(&player_template) else {
            return false;
        };
        let Some(team) = PlayerTemplateIdentity::team_for_template(&template) else {
            return false;
        };
        let Some(player) = self.roster.players.get_mut(&player_id) else {
            return false;
        };

        // C++ Player::init(pt): the exact template owns base side, preferred
        // color, starting money fallback, and rank-one sciences.  The generic
        // player seeded by start_new_game is only a bootstrap shell.
        player.team = team;
        player.resources.supplies = self.rules.match_rules.skirmish_rules.starting_cash;
        player.apply_player_template_start_state(&template);
        self.definitions.player_setup.player_template_bindings
            .insert(player_id, player_template);
        true
    }
}
