//! AIGroup query/filter/formation helpers.
#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use crate::command_system::{
    CommandResult, CommandType, DropTarget, GameCommand, GuardTarget, PowerTarget,
    SpecialPowerType, WeaponSlot, WeaponTarget,
};
use crate::game_logic::game_logic::AudioEventRequest;
use crate::game_logic::{
    AIState, GameLogic, KindOf, ObjectId, ObjectType, PendingSpecialAbility, Resources, Team,
    radar_notifications::RadarKind,
};
use crate::localization;
use crate::ui::audio::translate_audio_event;
use game_engine::common::ascii_string::AsciiString;
use glam::Vec3 as LogicCoord3D;
use glam::Vec3;
use log::{debug, warn};
use std::collections::{HashMap, HashSet};

impl<'a> CommandExecutor<'a> {
    /// C++ `TheAI->getAiData()->m_minDistanceForGroup` /
    /// `m_distanceRequiresGroup` from this world, with fallbacks of 100 and 500.
    fn group_path_distance_thresholds(&self) -> (f32, f32) {
        use generals_sim::pathfinding::group::{
            DEFAULT_GROUP_PATH_REQUIRED_DISTANCE, DEFAULT_MIN_GROUP_PATH_DISTANCE,
        };
        let data = self.game_logic.definitions.map_definitions.ai_definitions.data();
        let (min_d, req) = (data.min_distance_for_group, data.distance_requires_group);
        // C++ ctor default for DistanceRequiresGroup is 0.0; retail INI is 500.
        // Treat non-positive as unset so short-span groups still use closest-to-dest.
        (
            if min_d > 0.0 {
                min_d
            } else {
                DEFAULT_MIN_GROUP_PATH_DISTANCE
            },
            if req > 0.0 {
                req
            } else {
                DEFAULT_GROUP_PATH_REQUIRED_DISTANCE
            },
        )
    }

    /// Reduce Main's order payload to the authored GUI command token(s) used
    /// by C++ `GUICommandType` (`ControlBar.h:145-198`).  Most order payloads
    /// carry no button provenance, so only their exact GUI-facing equivalents
    /// are represented here.  `DoCommandButton*` is the important script path:
    /// it still carries the button name, therefore the authored `Command =`
    /// token is recovered directly instead of being inferred from the name.
    #[cfg(test)]
    fn command_button_gui_commands(
        &self,
        command: &crate::command_system::CommandType,
    ) -> Vec<String> {
        use crate::command_system::CommandType;

        let tokens: &[&str] = match command {
            CommandType::Invalid => &["NONE"],
            CommandType::Build { .. }
            | CommandType::DozerConstruct { .. }
            | CommandType::DozerConstructLine { .. }
            | CommandType::DozerConstructLineFacing { .. } => &["DOZER_CONSTRUCT"],
            CommandType::DozerCancelConstruct { .. } => &["DOZER_CONSTRUCT_CANCEL"],
            CommandType::QueueUnitCreate { .. } => &["UNIT_BUILD"],
            CommandType::CancelUnitCreate { .. } | CommandType::CancelProductionAtIndex { .. } => {
                &["CANCEL_UNIT_BUILD"]
            }
            // Main's QueueUpgrade order does not retain whether the clicked
            // button was PLAYER_UPGRADE or OBJECT_UPGRADE.  Both authored GUI
            // tokens produce this one host order, so both are accepted here.
            CommandType::QueueUpgrade { .. } => &["PLAYER_UPGRADE", "OBJECT_UPGRADE"],
            CommandType::CancelUpgrade { .. } => &["CANCEL_UPGRADE"],
            CommandType::AttackMoveTo { .. } => &["ATTACK_MOVE"],
            CommandType::Guard { mode, .. } => match mode {
                crate::game_logic::GuardMode::Normal => &["GUARD"],
                crate::game_logic::GuardMode::WithoutPursuit => &["GUARD_WITHOUT_PURSUIT"],
                crate::game_logic::GuardMode::FlyingUnitsOnly => {
                    &["GUARD_FLYING_UNITS_ONLY"]
                }
            },
            CommandType::Stop => &["STOP"],
            CommandType::AddWaypoint { .. } => &["WAYPOINTS"],
            CommandType::Exit => &["EXIT_CONTAINER"],
            CommandType::Evacuate => &["EVACUATE"],
            CommandType::ExecuteRailedTransport => &["EXECUTE_RAILED_TRANSPORT"],
            CommandType::RemoveBeacon => &["BEACON_DELETE"],
            CommandType::SetRallyPoint { .. } => &["SET_RALLY_POINT"],
            CommandType::Sell { .. } => &["SELL"],
            CommandType::DoWeapon { .. }
            | CommandType::DemoTertiarySuicide
            | CommandType::ClearMines => &["FIRE_WEAPON"],
            CommandType::DoSpecialPower { .. }
            | CommandType::CaptureBuilding { .. }
            | CommandType::SnipeVehicle { .. }
            | CommandType::PlantTimedDemoCharge { .. }
            | CommandType::PlantRemoteDemoCharge { .. }
            | CommandType::DetonateRemoteDemoCharges
            | CommandType::StealCashHack { .. }
            | CommandType::DisableVehicleHack { .. }
            | CommandType::HackerDisableBuilding { .. }
            | CommandType::DisguiseAsVehicle { .. }
            | CommandType::PlantBoobyTrap { .. } => &["SPECIAL_POWER"],
            CommandType::PurchaseScience { .. } => &["PURCHASE_SCIENCE"],
            CommandType::HackInternet => &["HACK_INTERNET"],
            CommandType::ToggleOvercharge => &["TOGGLE_OVERCHARGE"],
            CommandType::CombatDrop { .. } => &["COMBATDROP"],
            CommandType::SwitchWeapons { .. } => &["SWITCH_WEAPON"],
            CommandType::Hijack { .. } => &["HIJACK_VEHICLE"],
            CommandType::ConvertToCarbomb { .. } => &["CONVERT_TO_CARBOMB"],
            CommandType::Sabotage { .. } => &["SABOTAGE_BUILDING"],
            CommandType::PlaceBeacon { .. } => &["PLACE_BEACON"],
            _ => &[],
        };
        if !tokens.is_empty() {
            return tokens.iter().map(|token| (*token).to_string()).collect();
        }

        let button_name = match command {
            CommandType::DoCommandButton { button }
            | CommandType::DoCommandButtonAtPosition { button, .. }
            | CommandType::DoCommandButtonAtObject { button, .. }
            | CommandType::DoCommandButtonUsingWaypoints { button, .. } => {
                Some(button.as_str())
            }
            CommandType::DoSpecialPowerWithMetadata {
                command_button_name,
                ..
            } => Some(command_button_name.as_str()),
            _ => None,
        };
        let Some(button_name) = button_name else {
            return Vec::new();
        };
        self.game_logic
            .command_definitions()
            .find_command_button(button_name)
            .map(|definition| vec![definition.command])
            .unwrap_or_default()
    }

    /// C++ `AIGroup::getCommandButtonSourceObject` (`AIGroup.cpp:3189-3216`):
    /// scan members in group order and return the first whose command set has
    /// any button of the requested GUI command type.  Weapon presence,
    /// mobility, structure kind-of, special-power readiness, and even button
    /// identity are not part of this query.  C++ also does not test life here;
    /// a missing host object is the analogue of the C++ null-member guard.
    ///
    /// Host adaptation: `Object::getCommandSetString` is the override when
    /// non-empty, else the template command set (`Object.cpp:6084-6090`).  The
    /// slots are read through the owning world's override table because C++
    /// `CommandSet::getCommandButton` does the same (`ControlBar.cpp:810-817`).
    #[cfg(test)]
    pub(crate) fn command_button_source_object(
        &self,
        units: &[ObjectId],
        command: &crate::command_system::CommandType,
    ) -> Option<ObjectId> {
        let gui_commands = self.command_button_gui_commands(command);
        if gui_commands.is_empty() {
            return None;
        }
        let definitions = self.game_logic.command_definitions();
        for &id in units {
            let Some(object) = self.game_logic.host_object(id) else {
                continue;
            };
            let set_name = object
                .orders.command_set_override
                .as_deref()
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .or_else(|| self.game_logic.command_set_for_template(&object.identity.template_name));
            let Some(set_name) = set_name else {
                continue;
            };
            if set_name.is_empty() {
                continue;
            }
            let Some(slots) = self.game_logic.effective_command_slots(&set_name) else {
                continue;
            };
            let has_command_button = slots.iter().flatten().any(|button_name| {
                definitions
                    .find_command_button(button_name)
                    .is_some_and(|button| {
                        gui_commands
                            .iter()
                            .any(|wanted| button.command.eq_ignore_ascii_case(wanted))
                    })
            });
            if has_command_button {
                return Some(id);
            }
        }
        None
    }

    /// C++ AIGroup::getAllIDs residual — living members in selection order.
    #[cfg(test)]
    pub(crate) fn group_all_ids(&self, units: &[ObjectId]) -> Vec<ObjectId> {
        let mut out = Vec::with_capacity(units.len());
        for &id in units {
            if self
                .game_logic
                .host_object(id)
                .map(|o| o.is_alive())
                .unwrap_or(false)
            {
                out.push(id);
            }
        }
        out
    }

    /// C++ AIGroup::getAttitude residual — retail always returns AI_PASSIVE.
    #[cfg(test)]
    pub(crate) fn group_attitude(
        &self,
        _units: &[ObjectId],
    ) -> crate::game_logic::host_strategy_center::HostAiAttitude {
        crate::game_logic::host_strategy_center::HostAiAttitude::Passive
    }

    /// C++ AIGroup::getCount.
    #[cfg(test)]
    pub(crate) fn group_count(&self, units: &[ObjectId]) -> usize {
        units
            .iter()
            .filter(|&&id| {
                self.game_logic
                    .host_object(id)
                    .map(|o| o.is_alive())
                    .unwrap_or(false)
            })
            .count()
    }

    /// Host adapter for the sim-owned `AIGroup::getSpeed` / `recompute`
    /// slowest-valid-member decision (AIGroup.cpp:121-127, :391-428).
    /// Object fact normalization stays here; filtering and scalar selection
    /// are in `generals_sim::object::group_movement`.
    pub(crate) fn group_speed(&self, units: &[ObjectId]) -> f32 {
        let facts = self.group_movement_facts(units);
        generals_sim::object::group_movement::evaluate_group_speed(&facts)
    }

    /// C++ `AIMoveToState::onEnter` / team-column follow: `setDesiredSpeed(group->getSpeed())`
    /// when formation or move-as-group; else `FAST_AS_POSSIBLE` (`group_speed_factor = 1`).
    pub(crate) fn apply_group_desired_speed(&mut self, units: &[ObjectId], use_group: bool) {
        if !use_group {
            for &id in units {
                if let Some(o) = self
                    .game_logic
                    .host_object_mut(id)
                    .filter(|o| !o.refuses_ai_orders())
                {
                    o.motion.locomotor.group_speed_factor =
                        generals_sim::object::group_movement::evaluate_group_speed_factor(
                            false, 0.0, 0.0,
                        );
                }
            }
            return;
        }
        let gs = self.group_speed(units);
        for &id in units {
            if let Some(o) = self
                .game_logic
                .host_object_mut(id)
                .filter(|o| !o.refuses_ai_orders())
            {
                o.motion.locomotor.group_speed_factor =
                    generals_sim::object::group_movement::evaluate_group_speed_factor(
                        true,
                        gs,
                        o.effective_max_speed(),
                    );
            }
        }
    }

    /// C++ AIGroup::recompute leadership residual —
    /// closest non-immobile, non-held member to group center.
    #[cfg(test)]
    pub(crate) fn group_leader_id(&self, units: &[ObjectId]) -> Option<ObjectId> {
        let (_, _, center) = self.group_min_max_and_center(units)?;
        let mut best_id = None;
        let mut best_d2 = f32::INFINITY;
        for &id in units {
            let Some(o) = self.game_logic.host_object(id) else {
                continue;
            };
            if !o.is_alive() || !o.can_move() {
                continue;
            }
            if o.is_kind_of(crate::game_logic::KindOf::Immobile)
                || o.is_kind_of(crate::game_logic::KindOf::Structure)
            {
                continue;
            }
            if o.transit.contained_by.is_some() {
                continue;
            }
            let p = o.get_position();
            let d2 = (p.x - center.x).powi(2) + (p.z - center.z).powi(2);
            if d2 < best_d2 {
                best_d2 = d2;
                best_id = Some(id);
            }
        }
        best_id
    }

    /// C++ `AIUpdateInterface` stand-in: structures without AI never contribute
    /// to `getMinMaxAndCenter` (`AIGroup.cpp:339-362`).
    fn member_has_ai_update(o: &crate::game_logic::object::Object) -> bool {
        o.is_mobile() || o.can_attack()
    }

    /// C++ `Pathfinder::isLinePassable` host analog for
    /// `AIGroup::friend_computeGroundPath` (`AIGroup.cpp:590-611`).
    fn infantry_line_passable_to_center(&self, from: Vec3, center: Vec3, surfaces: u32) -> bool {
        self.game_logic
            .pathfinding_system
            .line_passable_for_surfaces(from, center, surfaces)
    }

    /// Host adapter for sim-owned `AIGroup::getMinMaxAndCenter`
    /// (AIGroup.cpp:335-362, XZ plane; skip held/no-AI members).
    pub(crate) fn group_min_max_and_center(
        &self,
        units: &[ObjectId],
    ) -> Option<(glam::Vec2, glam::Vec2, Vec3)> {
        let facts = self.group_movement_facts(units);
        generals_sim::object::group_movement::evaluate_group_bounds_center(&facts)
            .map(|bounds| (bounds.min, bounds.max, bounds.center))
    }

    /// C++ AIGroup::friend_computeGroundPath (simplified).
    /// True when the group should path as a formation/group toward `dest`.
    pub(crate) fn compute_ground_path_should_group(&self, units: &[ObjectId], dest: Vec3) -> bool {
        let Some((min, max, center)) = self.group_min_max_and_center(units) else {
            return false;
        };
        let mut num_infantry = 0u32;
        let mut num_vehicles = 0u32;
        for &id in units {
            let Some(o) = self.game_logic.host_object(id) else {
                continue;
            };
            if !o.is_alive()
                || o.transit.contained_by.is_some()
                || o.status.disabled.held
                || !Self::member_has_ai_update(o)
            {
                continue;
            }
            if o.is_kind_of(KindOf::Infantry) || o.identity.object_type == ObjectType::Infantry {
                num_infantry += 1;
            } else if o.is_kind_of(KindOf::Vehicle) && !o.is_kind_of(KindOf::Aircraft) {
                num_vehicles += 1;
            }
        }
        if num_infantry + num_vehicles == 0 {
            return false;
        }

        // C++ friend_computeGroundPath (AIGroup.cpp:534-549): only members with
        // AI that are KINDOF_INFANTRY or KINDOF_VEHICLE. Aircraft continue;
        // no-AI objects are skipped. "ANY type" means any remaining ground type.
        let mut closest_sqr = f32::INFINITY;
        for &id in units {
            let Some(o) = self.game_logic.host_object(id) else {
                continue;
            };
            if !o.is_alive() || o.transit.contained_by.is_some() || o.status.disabled.held {
                continue;
            }
            if !Self::member_has_ai_update(o) {
                continue;
            }
            let is_infantry =
                o.is_kind_of(KindOf::Infantry) || o.identity.object_type == ObjectType::Infantry;
            let is_vehicle = o.is_kind_of(KindOf::Vehicle) && !o.is_kind_of(KindOf::Aircraft);
            if !is_infantry && !is_vehicle {
                continue;
            }
            let p = o.get_position();
            let d2 = (p.x - dest.x).powi(2) + (p.z - dest.z).powi(2);
            closest_sqr = closest_sqr.min(d2);
        }
        let bbox_dx = max.x - min.x;
        let bbox_dz = max.y - min.y;
        let mut span_sqr = bbox_dx * bbox_dx + bbox_dz * bbox_dz;
        let (min_d, req) = self.group_path_distance_thresholds();
        if span_sqr > req * req {
            // Use group span as the distance metric (C++).
            closest_sqr = span_sqr;
        }
        if closest_sqr < min_d * min_d {
            return false;
        }
        let mut close_enough = closest_sqr > req * req;
        if num_infantry > 6 {
            close_enough = true;
        }
        if num_vehicles > 4 {
            close_enough = true;
        }
        // Formation already stamped → always group-path.
        let fid0 = units
            .first()
            .and_then(|id| self.game_logic.host_object(*id))
            .map(|o| o.motion.navigation.formation_id)
            .unwrap_or(0);
        if fid0 != 0
            && units.iter().all(|&id| {
                self.game_logic
                    .host_object(id)
                    .map(|o| o.motion.navigation.formation_id == fid0)
                    .unwrap_or(false)
            })
        {
            close_enough = true;
        }
        // C++ AIGroup.cpp:590-611: not closeEnough → every infantry needs
        // isLinePassable to the center vehicle (empty set stays passable).
        if !close_enough {
            let mut center_vehicle = center;
            let mut best_d2 = f32::INFINITY;
            for &id in units {
                let Some(o) = self.game_logic.host_object(id) else {
                    continue;
                };
                if !o.is_alive()
                    || o.transit.contained_by.is_some()
                    || o.status.disabled.held
                    || !Self::member_has_ai_update(o)
                    || o.is_kind_of(KindOf::Aircraft)
                {
                    continue;
                }
                let p = o.get_position();
                let d2 = (p.x - center.x).powi(2) + (p.z - center.z).powi(2);
                if d2 < best_d2 {
                    best_d2 = d2;
                    center_vehicle = p;
                }
            }
            let mut is_passable = true;
            for &id in units {
                let Some(o) = self.game_logic.host_object(id) else {
                    continue;
                };
                if !o.is_kind_of(KindOf::Infantry) && o.identity.object_type != ObjectType::Infantry {
                    continue;
                }
                if !o.is_alive() || o.transit.contained_by.is_some() || !Self::member_has_ai_update(o) {
                    continue;
                }
                let surfaces = if o.motion.locomotor.locomotor_surfaces != 0 {
                    o.motion.locomotor.locomotor_surfaces
                } else {
                    crate::game_logic::object::Object::default_locomotor_surfaces_for_template(
                        &o.thing().template,
                    )
                };
                let from = o.get_position();
                if !self.infantry_line_passable_to_center(from, center_vehicle, surfaces) {
                    is_passable = false;
                    break;
                }
            }
            if is_passable {
                close_enough = true;
            }
        }
        close_enough
    }

    /// C++ AIGroup::isMember.
    #[cfg(test)]
    pub(crate) fn is_member(&self, units: &[ObjectId], obj: ObjectId) -> bool {
        units.iter().any(|&id| id == obj)
    }

    /// C++ AIGroup::getCenter (skip held/immobile without move).
    #[cfg(test)]
    pub(crate) fn group_center(&self, units: &[ObjectId]) -> Option<Vec3> {
        let mut cx = 0.0f32;
        let mut cy = 0.0f32;
        let mut cz = 0.0f32;
        let mut count = 0u32;
        for &id in units {
            let Some(o) = self.game_logic.host_object(id) else {
                continue;
            };
            if !o.is_alive() {
                continue;
            }
            // C++ sums AI members first. Held riders are skipped here and below.
            if o.transit.contained_by.is_some() || o.status.disabled.held || !Self::member_has_ai_update(o)
            {
                continue;
            }
            if o.is_kind_of(crate::game_logic::KindOf::Immobile)
                && !o.is_kind_of(crate::game_logic::KindOf::Structure)
            {
                // Still count structures with AI-like commands; skip pure immobile props.
            }
            let p = o.get_position();
            cx += p.x;
            cy += p.y;
            cz += p.z;
            count += 1;
        }
        if count == 0 {
            let mut fx = 0.0f32;
            let mut fy = 0.0f32;
            let mut fz = 0.0f32;
            let mut fallback = 0u32;
            for &id in units {
                let Some(o) = self.game_logic.host_object(id) else {
                    continue;
                };
                if !o.is_alive() || o.status.disabled.held || o.transit.contained_by.is_some() {
                    continue;
                }
                let p = o.get_position();
                fx += p.x;
                fy += p.y;
                fz += p.z;
                fallback += 1;
            }
            if fallback == 0 {
                return None;
            }
            let n = fallback as f32;
            return Some(Vec3::new(fx / n, fy / n, fz / n));
        }
        let n = count as f32;
        Some(Vec3::new(cx / n, cy / n, cz / n))
    }

    /// C++ AIGroup::containsAnyObjectsNotOwnedByPlayer.
    #[cfg(test)]
    pub(crate) fn contains_any_objects_not_owned_by_player(
        &self,
        units: &[ObjectId],
        player_id: u32,
    ) -> bool {
        for &id in units {
            let Some(o) = self.game_logic.host_object(id) else {
                continue;
            };
            if o.owner_player_id != Some(player_id) {
                return true;
            }
        }
        false
    }

    /// C++ AIGroup::removeAnyObjectsNotOwnedByPlayer.
    /// Returns (kept_units, group_now_empty).
    #[cfg(test)]
    pub(crate) fn remove_any_objects_not_owned_by_player(
        &self,
        units: &[ObjectId],
        player_id: u32,
    ) -> (Vec<ObjectId>, bool) {
        let kept: Vec<ObjectId> = units
            .iter()
            .copied()
            .filter(|&id| {
                self.game_logic
                    .host_object(id)
                    .map(|o| o.owner_player_id == Some(player_id))
                    .unwrap_or(false)
            })
            .collect();
        let empty = kept.is_empty();
        (kept, empty)
    }

    /// C++ AIGroup::isIdle residual — every member idle or effectively dead.
    #[cfg(test)]
    pub(crate) fn group_is_idle(&self, units: &[ObjectId]) -> bool {
        let mut saw = false;
        for &id in units {
            let Some(o) = self.game_logic.host_object(id) else {
                continue;
            };
            saw = true;
            if o.is_alive() && !matches!(o.ai_state(), AIState::Idle) {
                return false;
            }
        }
        saw
    }

    /// C++ AIGroup::isBusy residual — every living member is non-idle/busy.
    #[cfg(test)]
    pub(crate) fn group_is_busy(&self, units: &[ObjectId]) -> bool {
        let mut saw = false;
        for &id in units {
            let Some(o) = self.game_logic.host_object(id) else {
                continue;
            };
            if !o.is_alive() {
                continue;
            }
            saw = true;
            // Host residual: busy = not idle (C++ AIUpdateInterface::isBusy is narrower).
            if matches!(o.ai_state(), AIState::Idle) {
                return false;
            }
        }
        saw
    }

    /// C++ AIGroup::isGroupAiDead residual — every member effectively dead.
    #[cfg(test)]
    pub(crate) fn group_is_ai_dead(&self, units: &[ObjectId]) -> bool {
        if units.is_empty() {
            return true;
        }
        for &id in units {
            let Some(o) = self.game_logic.host_object(id) else {
                continue;
            };
            if o.is_alive() {
                return false;
            }
        }
        true
    }

    // === Formation Commands ===

    pub(crate) fn execute_create_formation(&mut self, units: &[ObjectId]) -> CommandResult {
        // Formation stamp via GameLogic unit_command_set_formation.
        // C++ AIGroup::groupCreateFormation — stamp formation id + offset from
        // centroid. Does NOT path units or enter GuardingArea.
        if units.is_empty() {
            return CommandResult::InvalidCommand;
        }

        // C++ AIGroup::groupCreateFormation (`AIGroup.cpp:2569-2605`):
        // every member with an AIUpdateInterface is stamped — no can_move /
        // immobile / structure filtering. The centroid and the formation-id
        // test come from getMinMaxAndCenter (`AIGroup.cpp:320-370`): averaged
        // over all non-held AI members (immobile ones included), and
        // isFormation is decided by the FIRST counted member's formation id
        // with count >= 2 — members never need to share the id.
        let mut total_count: u32 = 0;
        let mut last_formation_id: u32 = 0;
        let mut center = Vec3::ZERO;
        let mut counted: u32 = 0;
        let mut first_counted_formation_id: u32 = 0;
        let mut ai_members: Vec<(ObjectId, Vec3)> = Vec::new();
        for &unit_id in units {
            let Some(unit) = self.game_logic.host_object(unit_id) else {
                continue;
            };
            total_count += 1;
            last_formation_id = unit.motion.navigation.formation_id;
            if !unit.has_ai_update_interface() {
                continue;
            }
            let pos = unit.get_position();
            ai_members.push((unit_id, pos));
            if unit.status.disabled.held {
                continue; // riders don't count toward the center or the id test
            }
            if counted == 0 {
                first_counted_formation_id = unit.motion.navigation.formation_id;
            }
            center += pos;
            counted += 1;
        }
        if ai_members.is_empty() || counted == 0 {
            return CommandResult::InvalidCommand;
        }
        center /= counted as f32;

        // C++: already a formation when the first counted member carries a
        // nonzero id (count >= 2), or when the whole group is a single member
        // that carries one — either way the order dissolves the formation.
        let mut is_formation = counted >= 2 && first_counted_formation_id != 0;
        if total_count == 1 && last_formation_id != 0 {
            is_formation = true;
        }

        let new_id = if is_formation {
            0 // NO_FORMATION_ID — dissolve
        } else {
            self.game_logic.alloc_formation_id()
        };

        for (unit_id, pos) in ai_members {
            let _ = self.game_logic.unit_command_set_formation(
                unit_id,
                new_id,
                glam::Vec2::new(pos.x - center.x, pos.z - center.z),
            );
        }

        CommandResult::Success
    }
}
