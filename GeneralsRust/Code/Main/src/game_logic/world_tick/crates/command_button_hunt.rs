//! CommandButtonHuntUpdate arming, target scanning, ticking, template helpers, and tests.
use super::*;

impl GameLogic {
    #[cfg(test)]
    /// C++ CommandButtonHuntUpdate::setCommandButton: store the selected
    /// button, then synchronously enter the installed AI provider's aiIdle.
    pub fn start_command_button_hunt(
        &mut self,
        unit_id: ObjectId,
        mode: crate::game_logic::host_command_button_hunt::HostCommandButtonHuntMode,
    ) -> generals_sim::GameLogicResult<bool> {
        self.start_command_button_hunt_with_effects(unit_id, mode, None, &mut Default::default())
    }

    pub(crate) fn start_command_button_hunt_with_effects(
        &mut self,
        unit_id: ObjectId,
        mode: crate::game_logic::host_command_button_hunt::HostCommandButtonHuntMode,
        button: Option<&str>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let frame = self.timing.frame;
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return Ok(false);
        };
        if !unit.is_alive() {
            return Ok(false);
        }
        unit.arm_command_button_hunt(mode, frame);
        if let Some(button) = button {
            if let Some(hunt) = unit.orders.command_button_hunt.as_mut() {
                hunt.button_name = button.to_string();
                hunt.weapon_slot =
                    crate::game_logic::host_command_button_hunt::weapon_slot_from_button_name(
                        button,
                    );
            }
        }
        // C++ returns early when there is no AIUpdateInterface. Its behavior
        // component retains the selected button, but no AI command is issued.
        let _entered = self.unit_command_ai_idle_owned_with_effects(unit_id, effects)?;
        self.behavior.behavior_modules.command_button_hunt_reg.record_start();
        Ok(true)
    }

    /// Arm CommandButtonHuntUpdate from a scripted button name (or unit template).
    pub fn start_command_button_hunt_named(
        &mut self,
        unit_id: ObjectId,
        button: Option<&str>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.start_command_button_hunt_named_with_effects(unit_id, button, &mut Default::default())
    }

    pub(crate) fn start_command_button_hunt_named_with_effects(
        &mut self,
        unit_id: ObjectId,
        button: Option<&str>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_command_button_hunt::{
            hunt_mode_from_button_name, hunt_mode_from_template,
        };
        let Some(unit) = self.objects.get(&unit_id) else {
            return Ok(false);
        };
        if !unit.is_alive() {
            return Ok(false);
        }
        // C++ doTeamHuntWithCommandButton has no template-name fallback.
        // Named button: leftover hunt_mode_from_button_name only; miss is a no-op.
        let mode = match button {
            Some(name) => hunt_mode_from_button_name(name),
            None => hunt_mode_from_template(&unit.identity.template_name),
        };
        let Some(mode) = mode else {
            return Ok(false);
        };
        self.start_command_button_hunt_with_effects(unit_id, mode, button, effects)
    }

    /// C++ leftover `get_ai_update_interface().is_some()`.
    /// Factory module list when loaded; else combat/mobile heuristic so stunned
    /// infantry and turret structures still receive Guard/Hunt-with-button.
    pub(crate) fn host_unit_has_ai_update(unit: &crate::game_logic::Object) -> bool {
        match template_has_ai_update(&unit.identity.template_name) {
            Some(has) => has,
            None => {
                if unit.is_kind_of(KindOf::Mine) || unit.is_kind_of(KindOf::Projectile) {
                    return false;
                }
                if unit.is_kind_of(KindOf::Structure) || unit.is_kind_of(KindOf::Immobile) {
                    return unit.can_attack() || unit.armament.weapon.is_some();
                }
                true
            }
        }
    }

    /// C++ AIGroup/ScriptActions Guard: AI interface only. No canMove/Immobile/Structure.
    pub(crate) fn host_unit_can_guard(&self, id: ObjectId) -> bool {
        self.objects.get(&id).is_some_and(|u| {
            u.is_alive() && !u.status.destroyed && Self::host_unit_has_ai_update(u)
        })
    }

    /// C++ `doTeamHuntWithCommandButton`: AI + command-set + CommandButtonHuntUpdate.
    /// No `is_mobile` gate (stunned hijackers still arm).
    pub(crate) fn unit_can_team_hunt_with_command_button(
        &self,
        unit_id: ObjectId,
        button: Option<&str>,
    ) -> bool {
        use crate::game_logic::host_command_button_hunt::is_command_button_hunt_template;
        let Some(unit) = self.objects.get(&unit_id) else {
            return false;
        };
        if !unit.is_alive() || unit.status.destroyed {
            return false;
        }
        if !Self::host_unit_has_ai_update(unit) {
            return false;
        }
        match template_has_command_button_hunt(&unit.identity.template_name) {
            Some(false) => return false,
            Some(true) => {}
            None => {
                if !unit.plays(crate::game_logic::Role::ButtonHunter) {
                    return false;
                }
            }
        }
        let Some(btn) = button.filter(|s| !s.is_empty()) else {
            return true;
        };
        match self.unit_command_set_contains_button(unit, btn) {
            Some(false) => false,
            Some(true) | None => true,
        }
    }

    fn unit_command_set_contains_button(
        &self,
        unit: &crate::game_logic::Object,
        button: &str,
    ) -> Option<bool> {
        let manager = self.world_ini_command_sets()?;
        let set_name = unit
            .orders.command_set_override
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| template_command_set(&unit.identity.template_name));
        let Some(set_name) = set_name else {
            return leftover_template_known(&unit.identity.template_name).map(|_| false);
        };
        let Some(set) = manager.find_command_set_resolved(&set_name) else {
            return Some(false);
        };
        Some(
            set.get_all_buttons()
                .iter()
                .any(|b| b.eq_ignore_ascii_case(button)),
        )
    }

    #[cfg(test)]
    /// C++ CommandButtonHuntUpdate::update.
    pub fn tick_command_button_hunt_updates(&mut self) {
        self.tick_command_button_hunt_updates_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn tick_command_button_hunt_updates_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_command_button_hunt::{
            HUNT_CMD_FROM_AI, HostCommandButtonHuntData, HostCommandButtonHuntMode,
            hunt_last_command_is_from_ai,
        };

        let frame = self.timing.frame;

        let hunters: Vec<(
            ObjectId,
            HostCommandButtonHuntData,
            Team,
            glam::Vec3,
            AIState,
        )> = self
            .objects
            .awake()
            .filter_map(|(id, o)| {
                let h = o.orders.command_button_hunt.as_ref()?;
                if !h.due(frame) {
                    return None;
                }
                Some((
                    *id,
                    h.clone(),
                    o.team,
                    o.get_position(),
                    o.ai_state().clone(),
                ))
            })
            .collect();
        if hunters.is_empty() {
            return;
        }
        let mut busy: Option<std::collections::HashSet<ObjectId>> = None;

        for (hunter_id, hunt, hunter_team, hunter_pos, ai_state) in hunters {
            // C++ update(): last command != CMD_FROM_AI permanently ends hunt.
            let last_src = self
                .objects
                .get(&hunter_id)
                .map(|o| o.orders.last_command_source)
                .unwrap_or(HUNT_CMD_FROM_AI);
            if !hunt_last_command_is_from_ai(last_src) {
                if let Some(u) = self.objects.get_mut(&hunter_id) {
                    u.clear_command_button_hunt();
                }
                self.behavior.behavior_modules.command_button_hunt_reg.record_cancel();
                continue;
            }

            self.behavior.behavior_modules.command_button_hunt_reg.record_scan();
            if let Some(h) = self
                .objects
                .get_mut(&hunter_id)
                .and_then(|o| o.orders.command_button_hunt.as_mut())
            {
                h.schedule_next(frame);
            }

            match hunt.mode {
                HostCommandButtonHuntMode::FireWeapon => {
                    // C++ huntWeapon: if idle then aiHunt; always temp-lock slot.
                    if matches!(ai_state, AIState::Idle) {
                        let _ = self.unit_command_patrol(hunter_id);
                    }
                    if let Some(u) = self.objects.get_mut(&hunter_id) {
                        let _ = u.set_weapon_lock(
                            hunt.weapon_slot,
                            crate::game_logic::WeaponLockType::LockedTemporarily,
                        );
                        u.orders.last_command_source = HUNT_CMD_FROM_AI;
                    }
                    self.behavior.behavior_modules.command_button_hunt_reg.record_target();
                    continue;
                }
                HostCommandButtonHuntMode::SpecialPower => {
                    if !matches!(ai_state, AIState::Idle)
                        || busy
                            .get_or_insert_with(|| {
                                self.special_ops.tactical_powers.pending_special_abilities.keys().copied().collect()
                            })
                            .contains(&hunter_id)
                    {
                        continue;
                    }
                    let Some(target_id) = self.scan_command_button_hunt_special_target(
                        hunter_id,
                        hunter_team,
                        hunter_pos,
                        &hunt.button_name,
                    ) else {
                        continue;
                    };
                    if self.issue_command_button_hunt_special_with_effects(
                        hunter_id,
                        target_id,
                        &hunt.button_name,
                        presentation_effects,
                    ) {
                        if let Some(u) = self.objects.get_mut(&hunter_id) {
                            u.orders.last_command_source = HUNT_CMD_FROM_AI;
                        }
                        self.behavior.behavior_modules.command_button_hunt_reg.record_target();
                    }
                    continue;
                }
                HostCommandButtonHuntMode::HijackVehicle
                | HostCommandButtonHuntMode::ConvertToCarBomb
                | HostCommandButtonHuntMode::SabotageBuilding => {}
            }

            if !matches!(ai_state, AIState::Idle)
                || busy
                    .get_or_insert_with(|| {
                        self.special_ops.tactical_powers.pending_special_abilities.keys().copied().collect()
                    })
                    .contains(&hunter_id)
            {
                continue;
            }

            let Some(target_id) =
                self.scan_command_button_hunt_enter_target(hunter_id, hunter_pos, hunt.mode)
            else {
                continue;
            };

            let ability = match hunt.mode {
                HostCommandButtonHuntMode::HijackVehicle => {
                    PendingSpecialAbility::Hijack { target_id }
                }
                HostCommandButtonHuntMode::ConvertToCarBomb => {
                    PendingSpecialAbility::CarBomb { target_id }
                }
                HostCommandButtonHuntMode::SabotageBuilding => {
                    PendingSpecialAbility::Sabotage { target_id }
                }
                HostCommandButtonHuntMode::SpecialPower | HostCommandButtonHuntMode::FireWeapon => {
                    continue;
                }
            };
            self.queue_pending_special_ability_with_effects(
                hunter_id,
                ability,
                presentation_effects,
            );
            if let Some(tp) = self.objects.get(&target_id).map(|t| t.get_position()) {
                if let Some(u) = self.objects.get_mut(&hunter_id) {
                    u.targeting.target = Some(target_id);
                    u.set_ai_state(
                        AIState::SpecialAbility,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                    u.orders.last_command_source = HUNT_CMD_FROM_AI;
                }
                let _ = self.assign_unit_path(hunter_id, tp, &[]);
            }
            if let Some(u) = self.objects.get_mut(&hunter_id) {
                u.orders.last_command_source = HUNT_CMD_FROM_AI;
            }
            self.behavior.behavior_modules.command_button_hunt_reg.record_target();
        }
    }

    /// C++ scanClosestTarget enter branch: first ActionManager-legal near-to-far.
    fn scan_command_button_hunt_enter_target(
        &self,
        hunter_id: ObjectId,
        hunter_pos: glam::Vec3,
        mode: crate::game_logic::host_command_button_hunt::HostCommandButtonHuntMode,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_car_bomb::hijack_target_rejected;
        use crate::game_logic::host_command_button_hunt::{
            COMMAND_BUTTON_HUNT_SCAN_RANGE, hunt_enter_action_ok, hunt_same_map_status,
            hunt_stealthed_undetected,
        };
        use game_engine::common::game_common::Relationship;

        let hunter_off = self.hunt_pos_off_map(hunter_pos);
        let mut candidates: Vec<(ObjectId, f32)> = self
            .objects
            .registered()
            .filter_map(|(tid, t)| {
                if *tid == hunter_id || !t.is_alive() {
                    return None;
                }
                let d = hunt_dist_2d(hunter_pos, t.get_position());
                if d > COMMAND_BUTTON_HUNT_SCAN_RANGE {
                    return None;
                }
                Some((*tid, d))
            })
            .collect();
        candidates.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));

        for (tid, _) in candidates {
            let Some(t) = self.objects.get(&tid) else {
                continue;
            };
            if !hunt_same_map_status(hunter_off, self.hunt_pos_off_map(t.get_position())) {
                continue;
            }
            if hunt_stealthed_undetected(t.status.stealthed, t.status.detected) {
                continue;
            }
            let rel = self.hunt_relationship(hunter_id, tid);
            let ok = if mode == crate::game_logic::host_command_button_hunt::HostCommandButtonHuntMode::HijackVehicle {
                // C++ CommandButtonHuntUpdate.cpp:355 delegates the whole
                // decision to ActionManager::canHijackVehicle. That includes
                // the hunter's authored HijackedVehicleCrateCollide module,
                // not merely target-side legality.
                self.can_hijack_vehicle(hunter_id, t)
            } else {
                hunt_enter_action_ok(
                    mode,
                    rel == Relationship::Enemies,
                    rel == Relationship::Neutral,
                    t.is_kind_of(KindOf::Vehicle),
                    t.is_kind_of(KindOf::Structure),
                    t.is_kind_of(KindOf::Aircraft) || t.status.airborne_target,
                    t.is_kind_of(KindOf::Drone),
                    hijack_target_rejected(t),
                    t.status.is_carbomb || t.test_weapon_condition(7),
                )
            };
            if ok {
                return Some(tid);
            }
        }
        None
    }

    fn scan_command_button_hunt_special_target(
        &self,
        hunter_id: ObjectId,
        hunter_team: Team,
        hunter_pos: glam::Vec3,
        button: &str,
    ) -> Option<ObjectId> {
        use super::super::super::ATTACK_PRIORITY_DISTANCE_MODIFIER;
        use crate::game_logic::host_command_button_hunt::{
            COMMAND_BUTTON_HUNT_SCAN_RANGE, hunt_effective_priority,
            hunt_place_explosive_mine_view_range, hunt_same_map_status, hunt_special_capture_skips,
            hunt_special_is_place_explosive, hunt_stealthed_undetected,
        };
        use game_engine::common::game_common::Relationship;

        let step = {
            let value = self.definitions.map_definitions.ai_definitions.data().attack_priority_distance_modifier;
            if value > 0.0 {
                value
            } else {
                ATTACK_PRIORITY_DISTANCE_MODIFIER
            }
        };
        let kind = classify_command_button_hunt_special(button);
        let hunter_off = self.hunt_pos_off_map(hunter_pos);
        let hunter_owner = self.objects.get(&hunter_id).and_then(|h| h.owner_player_id);
        let is_capture = matches!(kind, CommandButtonHuntSpecial::Capture);
        let is_place_explosive = hunt_special_is_place_explosive(button)
            || matches!(
                kind,
                CommandButtonHuntSpecial::Tnt | CommandButtonHuntSpecial::DemoCharge
            );
        let mut best: Option<(ObjectId, i32, i32)> = None;
        for (tid, t) in self.objects.registered() {
            if *tid == hunter_id || !t.is_alive() {
                continue;
            }
            if !hunt_same_map_status(hunter_off, self.hunt_pos_off_map(t.get_position())) {
                continue;
            }
            if hunt_stealthed_undetected(t.status.stealthed, t.status.detected) {
                continue;
            }
            // Cheap KindOf filter BEFORE TeamFactory RwLock in hunt_relationship.
            let is_veh = t.is_kind_of(KindOf::Vehicle);
            let is_str = t.is_kind_of(KindOf::Structure);
            let is_air = t.is_kind_of(KindOf::Aircraft) || t.status.airborne_target;
            let kind_ok = match kind {
                CommandButtonHuntSpecial::Capture => is_str,
                CommandButtonHuntSpecial::Snipe => is_veh && !is_air && !t.is_unmanned(),
                CommandButtonHuntSpecial::Tnt | CommandButtonHuntSpecial::DemoCharge => {
                    is_str || (is_veh && !is_air)
                }
                CommandButtonHuntSpecial::HackVehicle => is_veh && !is_air && !t.is_disabled(),
                CommandButtonHuntSpecial::HackBuilding | CommandButtonHuntSpecial::StealCash => {
                    is_str
                }
                CommandButtonHuntSpecial::Booby => is_str,
                CommandButtonHuntSpecial::Unknown => is_str || is_veh,
            };
            if !kind_ok {
                continue;
            }
            let rel = self.hunt_relationship(hunter_id, *tid);
            if is_capture {
                let same_player = hunter_owner.is_some() && hunter_owner == t.owner_player_id;
                if hunt_special_capture_skips(same_player, rel == Relationship::Allies) {
                    continue;
                }
            } else if rel != Relationship::Enemies {
                // C++ scanClosestTarget default ALLOW_ENEMIES. Car-bomb (ALLOW_NEUTRAL)
                // is the enter scan, not this special-power path.
                continue;
            }
            if is_place_explosive
                && self.hunt_owned_mine_near(
                    hunter_id,
                    hunter_owner,
                    t.get_position(),
                    hunt_place_explosive_mine_view_range(button),
                )
            {
                continue;
            }
            let d = hunt_dist_2d(hunter_pos, t.get_position());
            if d > COMMAND_BUTTON_HUNT_SCAN_RANGE {
                continue;
            }
            let raw = if let Some(info) = self.attack_priority_info_for(hunter_id) {
                self.attack_priority_for_target(info, t)
            } else {
                (COMMAND_BUTTON_HUNT_SCAN_RANGE - d) as i32
            };
            if raw == 0 {
                continue;
            }
            let eff = hunt_effective_priority(raw, d, step);
            let better = match best {
                None => true,
                Some((_, be, br)) => eff > be || (eff == be && raw > br),
            };
            if better {
                best = Some((*tid, eff, raw));
            }
        }
        best.map(|(id, _, _)| id)
    }

    fn hunt_pos_off_map(&self, pos: glam::Vec3) -> bool {
        crate::game_logic::host_deliver_payload::is_off_map_residual(
            pos,
            self.battle.bounds.world_min.x,
            self.battle.bounds.world_min.z,
            self.battle.bounds.world_max.x,
            self.battle.bounds.world_max.z,
        )
    }

    fn hunt_relationship(
        &self,
        hunter_id: ObjectId,
        target_id: ObjectId,
    ) -> game_engine::common::game_common::Relationship {
        use game_engine::common::game_common::Relationship;
        let Some(hunter) = self.objects.get(&hunter_id) else {
            return Relationship::Neutral;
        };
        let Some(target) = self.objects.get(&target_id) else {
            return Relationship::Neutral;
        };
        match (hunter.owner_player_id, target.owner_player_id) {
            (Some(a), Some(b)) => self.player_relationship(a, b),
            _ => {
                if hunter.team == target.team && hunter.team != Team::Neutral {
                    Relationship::Allies
                } else if hunter.team == Team::Neutral || target.team == Team::Neutral {
                    Relationship::Neutral
                } else {
                    Relationship::Enemies
                }
            }
        }
    }

    fn hunt_owned_mine_near(
        &self,
        hunter_id: ObjectId,
        hunter_owner: Option<u32>,
        target_pos: glam::Vec3,
        view_range: f32,
    ) -> bool {
        self.objects.registered().any(|(mid, m)| {
            if *mid == hunter_id || !m.is_alive() || !m.is_kind_of(KindOf::Mine) {
                return false;
            }
            let same_owner = match (hunter_owner, m.owner_player_id) {
                (Some(a), Some(b)) => a == b,
                _ => self
                    .objects
                    .get(&hunter_id)
                    .is_some_and(|h| h.team == m.team && h.team != Team::Neutral),
            };
            same_owner && hunt_dist_2d(m.get_position(), target_pos) <= view_range
        })
    }

    fn issue_command_button_hunt_special_with_effects(
        &mut self,
        hunter_id: ObjectId,
        target_id: ObjectId,
        button: &str,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let kind = classify_command_button_hunt_special(button);
        let Some(tp) = self.objects.get(&target_id).map(|t| t.get_position()) else {
            return false;
        };
        match kind {
            CommandButtonHuntSpecial::Capture => {
                if !self.unit_command_begin_capture(hunter_id, target_id) {
                    return false;
                }
                if let Some(u) = self.objects.get_mut(&hunter_id) {
                    u.targeting.target = Some(target_id);
                    u.set_ai_state(
                        AIState::Capturing,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                }
                let _ = self.assign_unit_path(hunter_id, tp, &[]);
                true
            }
            other => {
                let ability = match other {
                    CommandButtonHuntSpecial::Snipe => {
                        PendingSpecialAbility::SnipeVehicle { target_id }
                    }
                    CommandButtonHuntSpecial::Tnt => {
                        PendingSpecialAbility::PlantTimedDemoCharge { target_id }
                    }
                    CommandButtonHuntSpecial::DemoCharge => {
                        PendingSpecialAbility::PlantRemoteDemoCharge { target_id }
                    }
                    CommandButtonHuntSpecial::HackVehicle => {
                        PendingSpecialAbility::DisableVehicleHack { target_id }
                    }
                    CommandButtonHuntSpecial::HackBuilding => {
                        PendingSpecialAbility::HackerDisableBuilding { target_id }
                    }
                    CommandButtonHuntSpecial::StealCash => {
                        PendingSpecialAbility::StealCashHack { target_id }
                    }
                    CommandButtonHuntSpecial::Booby => {
                        PendingSpecialAbility::PlantBoobyTrap { target_id }
                    }
                    CommandButtonHuntSpecial::Capture | CommandButtonHuntSpecial::Unknown => {
                        PendingSpecialAbility::PlantTimedDemoCharge { target_id }
                    }
                };
                self.queue_pending_special_ability_with_effects(
                    hunter_id,
                    ability,
                    presentation_effects,
                );
                if let Some(u) = self.objects.get_mut(&hunter_id) {
                    u.targeting.target = Some(target_id);
                    u.set_ai_state(
                        AIState::SpecialAbility,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                }
                let _ = self.assign_unit_path(hunter_id, tp, &[]);
                true
            }
        }
    }
}

#[derive(Clone, Copy)]
enum CommandButtonHuntSpecial {
    Capture,
    Snipe,
    Tnt,
    DemoCharge,
    HackVehicle,
    HackBuilding,
    StealCash,
    Booby,
    Unknown,
}

fn classify_command_button_hunt_special(button: &str) -> CommandButtonHuntSpecial {
    let n: String = button
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect();
    if n.contains("snipe") || n.contains("jarmenkell") {
        CommandButtonHuntSpecial::Snipe
    } else if n.contains("tnt") || n.contains("tankhunter") {
        CommandButtonHuntSpecial::Tnt
    } else if n.contains("remotecharge") || n.contains("remotedemo") {
        CommandButtonHuntSpecial::DemoCharge
    } else if n.contains("timedcharge") || n.contains("timeddemo") || n.contains("burton") {
        CommandButtonHuntSpecial::Tnt
    } else if n.contains("stealcash") {
        CommandButtonHuntSpecial::StealCash
    } else if n.contains("disablevehicle") || n.contains("hackvehicle") {
        CommandButtonHuntSpecial::HackVehicle
    } else if n.contains("hackbuilding") || n.contains("disablebuilding") {
        CommandButtonHuntSpecial::HackBuilding
    } else if n.contains("booby") {
        CommandButtonHuntSpecial::Booby
    } else if n.contains("capture") || n.contains("blacklotus") {
        CommandButtonHuntSpecial::Capture
    } else {
        CommandButtonHuntSpecial::Unknown
    }
}

fn hunt_dist_2d(a: glam::Vec3, b: glam::Vec3) -> f32 {
    let dx = a.x - b.x;
    let dz = a.z - b.z;
    (dx * dx + dz * dz).sqrt()
}

fn leftover_template_known(template_name: &str) -> Option<()> {
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    factory.find_effective_template(template_name).map(|_| ())
}

fn template_has_named_module(template_name: &str, module: &str) -> Option<bool> {
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    let tmpl = factory.find_effective_template(template_name)?;
    let want = module.to_ascii_lowercase();
    Some(tmpl.get_behavior_module_info().iter().any(|entry| {
        let name = entry.name.as_str();
        name.eq_ignore_ascii_case(module)
            || (want == "aiupdate" && module_is_ai_update(name))
    }))
}

fn module_is_ai_update(name: &str) -> bool {
    name.eq_ignore_ascii_case("AIUpdateInterface")
        || name.eq_ignore_ascii_case("AIUpdate")
        || name.to_ascii_lowercase().ends_with("aiupdate")
}

fn template_has_ai_update(template_name: &str) -> Option<bool> {
    template_has_named_module(template_name, "AIUpdate")
}

fn template_has_command_button_hunt(template_name: &str) -> Option<bool> {
    template_has_named_module(template_name, "CommandButtonHuntUpdate")
}

fn template_command_set(template_name: &str) -> Option<String> {
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    let tmpl = factory.find_effective_template(template_name)?;
    let cs = tmpl.get_command_set_string();
    let s = cs.as_str();
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

#[cfg(test)]
mod hq_tb5nn_tests {
    use super::*;
    use crate::game_logic::host_command_button_hunt::{
        HUNT_CMD_FROM_AI, HostCommandButtonHuntMode,
    };
    use crate::game_logic::{
        KindOf, Object, ObjectId, Team, ThingTemplate, Weapon, WeaponLockType,
    };

    /// C++ huntWeapon UPDATE_SLEEP_NONE re-arms LOCKED_TEMPORARILY
    /// every frame after fireCurrentWeapon releases the temp lock on clip reload.
    #[test]
    fn fire_weapon_command_button_hunt_relocks_every_frame() {
        let mut logic = GameLogic::new();
        let id = ObjectId(4401);
        let mut ranger_template = ThingTemplate::new("AmericaInfantryRanger");
        ranger_template.add_kind_of(KindOf::Infantry);
        let mut ranger = Object::new(ranger_template, id, Team::USA);
        crate::fixture_content::arm_with_slot_stats(&mut ranger, [Some(Weapon {
            range: 100.0,
            damage: 10.0,
            can_target_ground: true,
            ..Weapon::default()
        }), Some(Weapon {
            range: 80.0,
            damage: 5.0,
            can_target_ground: true,
            ..Weapon::default()
        }), None]);
        ranger.arm_command_button_hunt(HostCommandButtonHuntMode::FireWeapon, 0);
        if let Some(h) = ranger.orders.command_button_hunt.as_mut() {
            h.weapon_slot = 1;
        }
        ranger.orders.last_command_source = HUNT_CMD_FROM_AI;
        logic.objects.insert(id, ranger);

        logic.timing.frame = 5;
        logic.tick_command_button_hunt_updates();
        {
            let u = logic.objects.get(&id).expect("ranger");
            assert_eq!(u.armament.firing.weapon_lock_type, WeaponLockType::LockedTemporarily);
            assert_eq!(u.armament.firing.weapon_lock_slot, 1);
        }

        if let Some(u) = logic.objects.get_mut(&id) {
            u.release_weapon_lock(WeaponLockType::LockedTemporarily);
        }
        assert_eq!(
            logic.objects.get(&id).expect("ranger").armament.firing.weapon_lock_type,
            WeaponLockType::NotLocked
        );

        // Next frame — not +30. Clip-complete release must be re-armed immediately.
        logic.timing.frame = 6;
        logic.tick_command_button_hunt_updates();
        let u = logic.objects.get(&id).expect("ranger");
        assert_eq!(
            u.armament.firing.weapon_lock_type,
            WeaponLockType::LockedTemporarily,
            "FireWeapon hunt must re-lock every frame, not every 30"
        );
        assert_eq!(u.armament.firing.weapon_lock_slot, 1);
    }
}
