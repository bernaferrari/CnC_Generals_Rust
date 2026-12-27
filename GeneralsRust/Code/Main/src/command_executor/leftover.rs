//! Shared path helper plus remaining utility commands.
#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use crate::command_system::{
    CommandResult, CommandType, DropTarget, GameCommand, GuardTarget, PowerTarget,
    SpecialPowerType, WeaponSlot, WeaponTarget,
};
use crate::game_logic::game_logic::AudioEventRequest;
use crate::game_logic::combat_particles::CombatParticleRegistryMainExt;
use crate::game_logic::{
    AIState, GameLogic, KindOf, ObjectId, ObjectType, PendingSpecialAbility, Resources, Team,
    radar_notifications::RadarKind,
};
use crate::ui::audio::translate_audio_event;
use glam::Vec3;
use log::{debug, warn};
use std::collections::{HashMap, HashSet};

mod dozer_tasks;
mod service_orders;

impl<'a> CommandExecutor<'a> {
    /// C++ AIGroup::groupSurrender.
    pub(crate) fn execute_surrender(
        &mut self,
        units: &[ObjectId],
        surrendered: bool,
    ) -> CommandResult {
        let mut any = false;
        for &unit_id in units {
            // Surrender via GameLogic authority API.
            if self
                .game_logic
                .unit_command_set_surrendered(unit_id, surrendered)
            {
                any = true;
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    /// Pathfind to `goal` then set AI state. Returns false if path assign fails.
    /// Used by Guard/Scatter/Gather/Enter/Construct so units navigate obstacles.
    pub(super) fn path_to_goal_with_state(
        &mut self,
        unit_id: ObjectId,
        goal: Vec3,
        state: AIState,
    ) -> generals_sim::GameLogicResult<bool> {
        self.path_to_goal_with_state_ignoring(unit_id, goal, state, None)
    }

    /// C++ `ignoreObstacle(goalObject)` then `aiMoveToPosition`.
    pub(super) fn path_to_goal_with_state_ignoring(
        &mut self,
        unit_id: ObjectId,
        goal: Vec3,
        state: AIState,
        ignore_obstacle: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<bool> {
        // Path+state last-writes via GameLogic
        // unit_command_path_with_state_ignoring.
        self.game_logic
            .unit_command_path_with_state_ignoring(unit_id, goal, state, ignore_obstacle)
    }

    /// Deploy selected units at their current position.
    /// C&C Generals: garrisonable infantry deploy into structures,
    /// dozers unpack into construction yards, etc.
    pub(super) fn execute_deploy(
        &mut self,
        units: &[ObjectId],
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let mut any = false;
        for &unit_id in units {
            let Some((alive, name, is_infantry, has_deploy_style_metadata)) =
                self.game_logic.host_object(unit_id).map(|unit| {
                    (
                        unit.is_alive(),
                        unit.template_name.to_ascii_lowercase(),
                        unit.is_kind_of(KindOf::Infantry),
                        unit.get_template().deploy_style_metadata.is_some(),
                    )
                })
            else {
                continue;
            };
            if !alive {
                continue;
            }

            // C++ DeployStyleAIUpdate is a concrete Object INI behavior, not
            // a list of vehicle basenames.  Recheck it in GameLogic before
            // transitioning so a stale/injected UI command cannot bypass the
            // template's authored module data.
            if has_deploy_style_metadata && !is_infantry {
                if self.game_logic.unit_command_toggle_deploy_style(unit_id)? {
                    any = true;
                }
                continue;
            }

            // Troop crawler / transport assault deploy: unload occupants.
            if name.contains("transport")
                || name.contains("crawler")
                || name.contains("chinook")
                || name.contains("combatdrop")
            {
                let exit = self.execute_exit(&[unit_id])?;
                if matches!(exit, CommandResult::Success) {
                    any = true;
                    continue;
                }
            }

            // Infantry residual: enter nearest garrison structure.
            if is_infantry {
                if let Some(building_id) = self.find_nearest_garrison_target(unit_id) {
                    let bpos = self
                        .game_logic
                        .host_object(building_id)
                        .map(|b| b.get_position());
                    // Deploy-to-garrison via GameLogic authority API.
                    if self
                        .game_logic
                        .unit_command_order_enter(unit_id, building_id)
                    {
                        any = true;
                    }
                    if let Some(bpos) = bpos {
                        let _ = self.path_to_goal_with_state_ignoring(
                            unit_id,
                            bpos,
                            AIState::Entering,
                            Some(building_id),
                        )?;
                    }
                }
            }
        }
        if any {
            Ok(CommandResult::Success)
        } else {
            Ok(CommandResult::InvalidCommand)
        }
    }

    /// Send C++ `KINDOF_HARVESTER` units to gather from a resource target.
    pub(super) fn execute_gather(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let (target_pos, target_alive, target_is_resource) =
            match self.game_logic.host_object(target_id) {
                Some(target) => (
                    target.get_position(),
                    target.is_alive(),
                    // C++ ActionManager::canDockAt: a collector docks at an
                    // object running a SupplyWarehouseDockUpdate (retail
                    // SupplyDock authors SUPPLY_SOURCE, not RESOURCE).
                    target.thing().template.dock_kind
                        == crate::game_logic::DockKind::SupplyWarehouse
                        || target.is_kind_of(KindOf::Harvestable)
                        || target.is_kind_of(KindOf::Resource)
                        || target.object_type == crate::game_logic::ObjectType::Supply,
                ),
                None => return Ok(CommandResult::InvalidTarget),
            };

        if !target_alive || !target_is_resource {
            return Ok(CommandResult::InvalidTarget);
        }

        let mut any = false;
        for &unit_id in units {
            let can_gather = self
                .game_logic
                .host_object(unit_id)
                .map(|unit| {
                    unit.is_alive()
                        && unit.is_resource_collector()
                        && unit.can_move()
                        && unit.owner_player_id == Some(self.current_player_id)
                })
                .unwrap_or(false);
            if !can_gather {
                continue;
            }

            self.game_logic
                .unit_command_stop_moving_order_target(unit_id, Some(target_id))?;
            let slots = self.game_logic.host_object(target_id).and_then(|dock| {
                if dock.thing().template.dock_kind == crate::game_logic::DockKind::RailedTransport {
                    self.game_logic.railed_dock_definition(target_id).map(|definition| definition.approach_positions)
                } else {
                    Some(crate::game_logic::host_supply_gather::number_approach_positions_for_dock(
                        &dock.template_name,
                        dock.thing().template.dock_kind,
                        dock.is_kind_of(KindOf::RepairPad),
                        dock.thing().template.dock_delete_when_empty,
                    ))
                }
            });
            if slots.is_some_and(|n| n != 0) {
                let _ = self.game_logic.try_claim_dock(target_id, unit_id, self.ui.pristine_bones);
                let pathed = self.game_logic.host_object(unit_id).is_some_and(|unit| {
                    !unit.movement.path.is_empty() || unit.movement.target_position.is_some()
                });
                if pathed {
                    // C++ AIUpdateInterface::aiDock: the collector runs its dock
                    // approach in the dock state, not the idle state it left.
                    self.game_logic.set_ai_state_decision_aware_with_effects(
                        unit_id,
                        AIState::Gathering,
                        &mut self.ui,
                    )?;
                    any = true;
                    self.accepted_gather_carrier_ids.push(unit_id);
                    continue;
                }
            }
            if self.path_to_goal_with_state(unit_id, target_pos, AIState::Gathering)? {
                any = true;
                self.accepted_gather_carrier_ids.push(unit_id);
            }
        }
        if any {
            Ok(CommandResult::Success)
        } else {
            Ok(CommandResult::InvalidCommand)
        }
    }

    pub(super) fn execute_return_to_base(&mut self, units: &[ObjectId]) -> CommandResult {
        let mut any = false;
        for &unit_id in units {
            // Freeze the command player at the physical UI boundary.  The
            // GameLogic authority rechecks that exact owner and performs the
            // C++ producer-first ParkingPlace reservation before it mutates
            // landing state; no team/name airfield search or generic Dock is
            // allowed on this route.
            if self.game_logic.request_return_to_base_with_effects(
                unit_id,
                self.current_player_id,
                &mut self.ui,
            ) {
                any = true;
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    pub(super) fn execute_return_supplies(
        &mut self,
        units: &[ObjectId],
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let mut any = false;
        for &unit_id in units {
            let Some(unit) = self.game_logic.host_object(unit_id) else {
                continue;
            };
            if !unit.is_alive() || !unit.can_move() {
                continue;
            }
            let team = unit.team;
            let pos = unit.get_position();
            let n = unit.template_name.to_ascii_lowercase();
            let is_collector = n.contains("supply")
                || n.contains("harvester")
                || n.contains("chinook")
                || (n.contains("worker") && !n.contains("dozer"))
                || matches!(
                    unit.ai_state(),
                    AIState::Gathering | AIState::ReturningResources
                );
            if !is_collector {
                continue;
            }
            // Pure residual acquire: nearest friendly supply center (3D).
            let sc_cands: Vec<_> = self
                .game_logic
                .host_objects()
                .registered()
                .filter_map(|(&id, obj)| {
                    if obj.team != team || !obj.is_alive() || obj.status.under_construction {
                        return None;
                    }
                    let on = obj.template_name.to_ascii_lowercase();
                    let is_sc = obj.is_kind_of(crate::game_logic::KindOf::SupplyCenter)
                        || obj.is_kind_of(crate::game_logic::KindOf::FSSupplyCenter)
                        || on.contains("supplycenter")
                        || on.contains("supply_center")
                        || on.contains("dropzone");
                    if !is_sc {
                        return None;
                    }
                    Some(
                        generals_sim::target_acquisition::AcquisitionCandidate {
                            id,
                            team: obj.team,
                            position: obj.get_position(),
                            is_alive: true,
                            is_neutral: false,
                            under_construction: false,
                            combat_kind: true,
                            effectively_stealthed: false,
                            is_air: false,
                            eject_invulnerable: false,
                        },
                    )
                })
                .collect();
            let Some((sc_id, _, _)) =
                generals_sim::target_acquisition::pick_nearest_target(
                    unit_id,
                    team,
                    pos,
                    sc_cands,
                    |_| f32::MAX,
                    |_| true,
                )
            else {
                continue;
            };
            let sc_pos = self
                .game_logic
                .host_object(sc_id)
                .map(|o| o.get_position())
                .unwrap_or(pos);
            // Return-supplies via GameLogic authority API.
            let _ = self.game_logic.unit_command_return_supplies_with_bones(unit_id, sc_id, self.ui.pristine_bones);
            if self.path_to_goal_with_state(unit_id, sc_pos, AIState::ReturningResources)? {
                any = true;
            }
        }
        if any {
            Ok(CommandResult::Success)
        } else {
            Ok(CommandResult::InvalidCommand)
        }
    }

    /// C++ AIGroup::setMineClearingDetail.
    pub(crate) fn execute_set_mine_clearing_detail(
        &mut self,
        units: &[ObjectId],
        enabled: bool,
    ) -> CommandResult {
        let mut any = false;
        for &unit_id in units {
            // Mine-clearing detail via GameLogic authority API.
            if self
                .game_logic
                .host_object(unit_id)
                .is_some_and(|u| u.is_alive())
                && self
                    .game_logic
                    .unit_command_set_mine_clearing_detail(unit_id, enabled)
            {
                any = true;
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    /// C++ AIGroup::groupSetEmoticon.
    pub(crate) fn execute_set_emoticon(
        &mut self,
        units: &[ObjectId],
        name: &str,
        duration_frames: i32,
    ) -> CommandResult {
        // Emoticon via GameLogic unit_command_set_emoticon.
        let mut any = false;
        for &unit_id in units {
            if self
                .game_logic
                .unit_command_set_emoticon(unit_id, name, duration_frames)
            {
                any = true;
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    /// C++ AIGroup::groupGoProne.
    pub(crate) fn execute_go_prone(&mut self, units: &[ObjectId]) -> CommandResult {
        // Go-prone via GameLogic unit_command_go_prone.
        // Retail infantry prone window (~2s).
        const PRONE_SECS: f32 = 2.0;
        let mut any = false;
        for &unit_id in units {
            if self.game_logic.unit_command_go_prone(unit_id, PRONE_SECS) {
                any = true;
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    pub(super) fn execute_clear_mines(
        &mut self,
        units: &[ObjectId],
    ) -> generals_sim::GameLogicResult<CommandResult> {
        use crate::game_logic::host_mines::{DOZER_MINE_CLEAR_SCAN_RANGE, is_mine_clearer};
        let mut any = false;
        for &unit_id in units {
            let Some(unit) = self.game_logic.host_object(unit_id) else {
                continue;
            };
            if !unit.is_alive() || !unit.can_move() {
                continue;
            }
            if !is_mine_clearer(
                unit.is_kind_of(crate::game_logic::KindOf::Worker),
                &unit.template_name,
            ) && !unit.is_dozer
                && !unit.template_name.to_ascii_lowercase().contains("dozer")
                && !unit.template_name.to_ascii_lowercase().contains("worker")
            {
                continue;
            }
            let team = unit.team;
            let pos = unit.get_position();
            // C++ DozerAIUpdate: setWeaponSetFlag(MINE_CLEARING_DETAIL) while clearing.
            let scan = DOZER_MINE_CLEAR_SCAN_RANGE.max(80.0);
            // Mine-clear detail via GameLogic authority API.
            let _ = self
                .game_logic
                .unit_command_set_mine_clearing_detail(unit_id, true);

            // Pure residual acquire: nearest enemy mine in clear scan range (XZ).
            let mine_cands: Vec<_> = self
                .game_logic
                .host_objects()
                .registered()
                .filter_map(|(&id, obj)| {
                    if !obj.is_alive() || obj.mine_data.is_none() || obj.team == team {
                        return None;
                    }
                    Some(
                        generals_sim::target_acquisition::AcquisitionCandidate {
                            id,
                            team: obj.team,
                            position: obj.get_position(),
                            is_alive: true,
                            is_neutral: obj.team == crate::game_logic::Team::Neutral,
                            under_construction: false,
                            combat_kind: true,
                            effectively_stealthed: false,
                            is_air: false,
                            eject_invulnerable: false,
                        },
                    )
                })
                .collect();
            let Some((mine_id, _, _)) =
                generals_sim::target_acquisition::pick_nearest_target_xz(
                    Some(unit_id),
                    (pos.x, pos.z),
                    mine_cands,
                    scan,
                    |_| true,
                )
            else {
                continue;
            };
            let mpos = self
                .game_logic
                .host_object(mine_id)
                .map(|o| o.get_position())
                .unwrap_or(pos);
            // Mine order-target via GameLogic authority API.
            let _ = self
                .game_logic
                .unit_command_set_order_target(unit_id, Some(mine_id));
            // C++ drops boxes only while already isClearingMines (aiDoCommand tail).
            // Initial order is not attacking yet — apply_dozer_ai_do_command handles the tail.
            if self.path_to_goal_with_state(unit_id, mpos, AIState::Moving)? {
                any = true;
            }
        }
        if any {
            Ok(CommandResult::Success)
        } else {
            Ok(CommandResult::InvalidCommand)
        }
    }

    pub(super) fn execute_set_rally_point(
        &mut self,
        units: &[ObjectId],
        location: Vec3,
    ) -> CommandResult {
        let mut applied = false;
        for &unit_id in units {
            // Rally point via GameLogic authority API.
            if self.game_logic.unit_command_set_rally_point_with_effects(
                unit_id,
                location,
                &mut self.ui,
            ) {
                applied = true;
            }
        }
        if applied {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    pub(crate) fn execute_cheer(&mut self, units: &[ObjectId]) -> CommandResult {
        // Cheer last-writes via GameLogic unit_command_cheer.
        // C++ AIGroup::groupCheer:
        // setSpecialModelConditionState(SPECIAL_CHEERING, LOGICFRAMES_PER_SECOND * 3)
        use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
        let cheer_secs = 3.0; // 30 logic frames @ 30Hz
        let cheer_bit = model_condition_bit_name_index("SPECIAL_CHEERING");
        let mut any = false;
        for &unit_id in units {
            if self
                .game_logic
                .unit_command_cheer(unit_id, cheer_secs, cheer_bit)
            {
                any = true;
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    // === Beacon / retaliation / self-destruct (GameLogicDispatch.cpp) ===

    pub(super) fn execute_place_beacon(
        &mut self,
        player_id: u32,
        location: Vec3,
        text: &str,
    ) -> CommandResult {
        // C++ GameLogicDispatch.cpp:1582-1671 MSG_PLACE_BEACON.
        let Some(player) = self.game_logic.get_player(player_id) else {
            return CommandResult::InvalidCommand;
        };
        if !player.is_alive {
            self.notify_beacon_placement_failed(location);
            return CommandResult::InvalidCommand;
        }
        let team = player.team;
        let local_id = self.game_logic.local_player_id();
        let template_name = host_beacon_template_name(self.game_logic, player_id, team);
        let max_beacons = self.game_logic.max_beacons_per_player;
        let existing = host_count_player_beacons(self.game_logic, player_id, template_name);
        if template_name.is_empty() || existing >= max_beacons {
            if local_id == Some(player_id) {
                self.game_logic
                    .queue_radar_message_at("GUI:TooManyBeacons", location, RadarKind::Generic);
                self.game_logic
                    .queue_audio_event(AudioEventRequest::new(translate_audio_event(
                        "BeaconPlacementFailed",
                    )));
            }
            return CommandResult::InvalidCommand;
        }

        let template_name = template_name.to_owned();
        let pos = clamp_beacon_to_world(self.game_logic, location);
        if self.game_logic.templates.get(&template_name).is_none() {
            let mut tpl = crate::game_logic::ThingTemplate::new(&template_name);
            tpl.set_health(1.0);
            self.game_logic.templates.insert(template_name.clone(), tpl);
        }
        let Some(beacon_id) = self.game_logic.create_object_for_player_with_effects(
            &template_name,
            player_id,
            pos,
            None,
            &mut self.ui,
        ) else {
            self.notify_beacon_placement_failed(pos);
            return CommandResult::InvalidCommand;
        };

        if !text.is_empty() {
            live_beacon_set_caption(self.game_logic, beacon_id, text);
        }
        self.game_logic
            .beacon_client
            .created(beacon_id, self.game_logic.frame);

        let allied_or_observer = match local_id {
            Some(local) => {
                self.game_logic.player_relationship(player_id, local)
                    == game_engine::common::game_common::Relationship::Allies
                    || self
                        .game_logic
                        .get_player(local)
                        .map(|p| {
                            p.name.eq_ignore_ascii_case("observer")
                                || p.team == crate::game_logic::Team::Neutral
                        })
                        .unwrap_or(false)
            }
            None => true,
        };

        if allied_or_observer {
            let placer_name = self
                .game_logic
                .get_player(player_id)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            // C++ format(TheGameText->fetch("GUI:BeaconPlaced"), displayName).
            self.game_logic.queue_radar_label_at(
                "GUI:BeaconPlaced",
                vec![generals_presentation::events::TextArg::Literal(placer_name)],
                pos,
                RadarKind::Generic,
            );
            self.game_logic
                .queue_audio_event(AudioEventRequest::new(translate_audio_event(
                    "BeaconPlaced",
                )));
            self.game_logic.host_create_radar_event(
                pos,
                game_engine::common::system::radar::RadarEventType::Information,
            );
            self.game_logic.try_eva_beacon_detected(player_id);
            self.game_logic.note_beacon_placed(pos);
        } else {
            live_beacon_hide(self.game_logic, beacon_id, &mut self.ui);
        }
        CommandResult::Success
    }

    pub(super) fn execute_remove_beacon(
        &mut self,
        player_id: u32,
        selected: &[ObjectId],
    ) -> CommandResult {
        // C++ GameLogicDispatch.cpp:1675-1727 MSG_REMOVE_BEACON:
        // owner destroys selected beacon objects; local non-owner hides them.
        // Retail is strictly selection-driven: empty / non-beacon selection is a no-op.
        let local_id = self.game_logic.local_player_id();
        let mut any = false;
        for &id in selected {
            if !host_object_is_beacon(self.game_logic, id) {
                continue;
            }
            let owner = self
                .game_logic
                .host_object(id)
                .and_then(|o| o.owner_player_id);
            let pos = self.game_logic.host_object(id).map(|o| o.get_position());
            if owner == Some(player_id) {
                if let Some(pos) = pos {
                    self.game_logic.remove_replay_beacon_at(pos);
                }
                let _ = self.game_logic
                    .destroy_object_with_effects(id, &mut self.ui);
                self.game_logic.beacon_client.remove(id);
                any = true;
            } else if local_id == Some(player_id) {
                live_beacon_hide(self.game_logic, id, &mut self.ui);
                any = true;
            }
        }

        if !any {
            return CommandResult::InvalidCommand;
        }
        // C++ MSG_REMOVE_BEACON is silent: no audio, no InGameUI/radar message.
        CommandResult::Success
    }

    pub(super) fn execute_set_beacon_text(
        &mut self,
        player_id: u32,
        selected: &[ObjectId],
        text: &str,
    ) -> CommandResult {
        // C++ GameLogicDispatch.cpp:1731-1758 MSG_SET_BEACON_TEXT.
        let mut any = false;
        for &id in selected {
            if !host_object_is_beacon(self.game_logic, id) {
                continue;
            }
            let owner = self
                .game_logic
                .host_object(id)
                .and_then(|o| o.owner_player_id);
            if owner.is_some() && owner != Some(player_id) && !text.is_empty() {
                // Owner sets captions; empty still clears locally-selected beacons.
            }
            if text.is_empty() {
                live_beacon_clear_caption(self.game_logic, id);
            } else {
                live_beacon_set_caption(self.game_logic, id, text);
            }
            any = true;
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    pub(super) fn execute_enable_retaliation(
        &mut self,
        player_index: u32,
        enabled: bool,
    ) -> CommandResult {
        // C++ GameLogicDispatch.cpp:603-614 MSG_ENABLE_RETALIATION_MODE.
        if self.game_logic.get_player(player_index).is_none() {
            return CommandResult::InvalidCommand;
        }
        self.game_logic
            .set_logical_retaliation_mode(player_index, enabled);
        CommandResult::Success
    }

    pub(super) fn execute_self_destruct(
        &mut self,
        player_id: u32,
        transfer_to_ally: bool,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // C++ GameLogicDispatch.cpp:1762-1797 MSG_SELF_DESTRUCT.
        if self.game_logic.get_player(player_id).is_none() {
            return Ok(CommandResult::InvalidCommand);
        }
        if transfer_to_ally {
            if let Some(ally_id) = self.game_logic.living_mutual_ally_in_slot_order(player_id) {
                host_transfer_assets_from(self.game_logic, ally_id, player_id)?;
            }
        }
        host_kill_player(self.game_logic, player_id, &mut self.ui)?;
        Ok(CommandResult::Success)
    }

    fn notify_beacon_placement_failed(&mut self, location: Vec3) {
        self.game_logic.queue_radar_message_at(
            "GUI:BeaconPlacementFailed",
            location,
            RadarKind::Generic,
        );
        self.game_logic
            .queue_audio_event(AudioEventRequest::new(translate_audio_event(
                "BeaconPlacementFailed",
            )));
    }
}
fn clamp_beacon_to_world(logic: &GameLogic, location: Vec3) -> Vec3 {
    let (min, max) = logic.world_bounds();
    Vec3::new(
        location.x.clamp(min.x, max.x),
        location.y,
        location.z.clamp(min.z, max.z),
    )
}

fn host_beacon_template_name(logic: &GameLogic, player_id: u32, team: Team) -> &str {
    if let Some(identity) = logic.player_template_identity(player_id) {
        return logic
            .player_template_definitions
            .as_ref()
            .and_then(|definitions| identity.resolve_in(definitions))
            .map(|template| template.get_beacon_template())
            .unwrap_or_default();
    }
    match team {
        Team::USA => "AmericaBeacon",
        Team::China => "ChinaBeacon",
        Team::GLA => "GLABeacon",
        _ => "PlyrCivilianBeacon",
    }
}

pub(super) fn host_max_beacons_per_player(logic: &GameLogic) -> i32 {
    logic.max_beacons_per_player
}

pub fn host_object_is_beacon(logic: &GameLogic, id: ObjectId) -> bool {
    let Some(obj) = logic.host_object(id) else {
        return false;
    };
    let Some(owner) = obj.owner_player_id else {
        return false;
    };
    host_beacon_template(logic, owner)
        .is_some_and(|template| obj.get_template().is_equivalent_to(template))
}

/// Match an Object against one particular Player's admitted beacon template.
/// Player::transferAssetsFromThat uses the source Player even if a callback
/// has changed some other cached ownership field.
pub(crate) fn host_object_is_beacon_for_player(
    logic: &GameLogic,
    id: ObjectId,
    player_id: u32,
) -> bool {
    let Some(obj) = logic.host_object(id) else {
        return false;
    };
    host_beacon_template(logic, player_id)
        .is_some_and(|template| obj.get_template().is_equivalent_to(template))
}

pub(crate) fn host_beacon_template(
    logic: &GameLogic,
    player_id: u32,
) -> Option<&crate::game_logic::ThingTemplate> {
    let player = logic.get_player(player_id)?;
    let expected = host_beacon_template_name(logic, player_id, player.team);
    if expected.is_empty() {
        return None;
    }
    logic.templates.get(expected)
}

fn host_count_player_beacons(logic: &GameLogic, player_id: u32, template_name: &str) -> i32 {
    let Some(beacon_template) = logic.templates.get(template_name) else {
        return 0;
    };
    logic
        .host_objects()
        .registered_values()
        .filter(|obj| {
            obj.owner_player_id == Some(player_id)
                // C++ Player::countObjectsByThingTemplate(..., false, ...)
                // includes effectively-dead and pending-removal members, but
                // retains its default ignore-under-construction behavior.
                && !obj.status.under_construction
                && obj.get_template().is_equivalent_to(beacon_template)
        })
        .count() as i32
}

fn host_transfer_assets_from(
    logic: &mut GameLogic,
    dest_player: u32,
    source_player: u32,
) -> generals_sim::GameLogicResult<()> {
    // C++ Player::transferAssetsFromThat — skip beacon templates, then cash.
    let ids: Vec<ObjectId> = logic
        .host_objects()
        .registered()
        .filter_map(|(id, obj)| {
            (obj.owner_player_id == Some(source_player) && !host_object_is_beacon(logic, *id))
                .then_some(*id)
        })
        .collect();
    for id in ids {
        logic.transfer_object_to_player(id, dest_player)?;
    }
    let amount = logic
        .get_player(source_player)
        .map(|p| p.effective_supplies())
        .unwrap_or(0);
    if amount > 0 {
        if let Some((src, economy_events)) = logic.player_and_economy_events_mut(source_player) {
            economy_events.record_money_audio(
                source_player,
                crate::game_logic::host_economy_log::HostMoneyAudio::Withdraw,
            );
            src.apply_supply_spend_unchecked(amount, economy_events);
        }
        if let Some((dst, economy_events)) = logic.player_and_economy_events_mut(dest_player) {
            economy_events.record_money_audio(
                dest_player,
                crate::game_logic::host_economy_log::HostMoneyAudio::Deposit,
            );
            dst.apply_supply_gain(amount, economy_events);
        }
    }
    Ok(())
}

fn host_kill_player(
    logic: &mut GameLogic,
    player_id: u32,
    effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
) -> generals_sim::GameLogicResult<()> {
    // C++ Player::killPlayer — same army/beacon/tech/SP-AI path as victory.
    let ids: Vec<ObjectId> = logic
        .host_objects()
        .registered()
        .filter_map(|(id, obj)| (obj.owner_player_id == Some(player_id)).then_some(*id))
        .collect();
    logic.kill_player_for_victory_with_effects(player_id, effects)?;
    for id in ids {
        logic.beacon_client.remove(id);
    }
    Ok(())
}

fn live_beacon_hide(
    logic: &mut GameLogic,
    id: ObjectId,
    effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
) {
    let pos = logic.host_object(id).map(|o| o.get_position());
    if let Some(obj) = logic.host_object_mut(id) {
        // C++ BeaconClientUpdate::hideBeacon: setDrawableHidden + no shadows.
        obj.set_drawable_hidden(true);
    }
    logic.deselect_drawable(id);
    if let Some(pos) = pos {
        logic.remove_replay_beacon_at(pos);
    }
    let smoke_id = logic.beacon_client.hide(id);
    if let Some(smoke_id) = smoke_id {
        logic.combat_particles_mut().deactivate(smoke_id, effects);
    }
}

fn live_beacon_set_caption(logic: &mut GameLogic, id: ObjectId, text: &str) {
    logic.beacon_client.set_caption(id, Some(text.to_owned()));
    if let Some(obj) = logic.host_object_mut(id) {
        obj.name = text.to_string();
    }
}

fn live_beacon_clear_caption(logic: &mut GameLogic, id: ObjectId) {
    logic.beacon_client.set_caption(id, None);
    if let Some(obj) = logic.host_object_mut(id) {
        obj.name = obj.template_name.clone();
    }
}

/// C++ `BeaconClientUpdate::hideBeacon` state for this receiving match.
pub fn host_beacon_is_hidden(logic: &GameLogic, id: ObjectId) -> bool {
    logic.beacon_client.is_hidden(id)
}

/// C++ hidden drawable has no world or minimap presence.
/// Position-only replay events match the hidden drawable by pose.
pub fn host_beacon_position_is_hidden(logic: &GameLogic, pos: Vec3) -> bool {
    logic.host_objects().registered_values().any(|obj| {
        host_object_is_beacon(logic, obj.id)
            && (host_beacon_is_hidden(logic, obj.id) || obj.drawable_hidden)
            && beacon_positions_match(obj.get_position(), pos)
    })
}

fn beacon_positions_match(first: Vec3, second: Vec3) -> bool {
    const MATCH: f32 = 3.0; // beacon_manager BEACON_MATCH_THRESHOLD
    (first - second).length() <= MATCH
}

/// Project active and newly placed minimap beacons with one registered Object
/// walk. A living hidden beacon still suppresses the position-only fallback.
pub(crate) fn freeze_host_beacon_positions(logic: &GameLogic) -> (Vec<Vec3>, Vec<Vec3>) {
    let retained = logic.replay_beacons();
    let recent = logic.recent_beacons();
    let needs_hidden_positions = !recent.is_empty() || !retained.is_empty();
    let mut templates = game_engine::common::fast_hash::FxHashMap::default();
    let mut has_living_beacons = false;
    let mut visible = Vec::new();
    let mut hidden = Vec::new();
    for object in logic.host_objects().registered_values() {
        let alive = object.is_alive();
        if !alive && !needs_hidden_positions {
            continue;
        }
        // Preserve the ordinary ID lookup mask during linked object teardown.
        let Some(canonical) = logic.host_object(object.id) else {
            continue;
        };
        let Some(owner) = canonical.owner_player_id else {
            continue;
        };
        let template = templates
            .entry(owner)
            .or_insert_with(|| host_beacon_template(logic, owner));
        if !template.is_some_and(|expected| canonical.get_template().is_equivalent_to(expected)) {
            continue;
        }
        has_living_beacons |= alive;
        if host_beacon_is_hidden(logic, object.id) || object.drawable_hidden {
            if needs_hidden_positions {
                hidden.push(object.get_position());
            }
        } else if alive && visible.len() < 64 {
            visible.push(object.get_position());
        }
    }
    let is_visible = |pos: &Vec3| {
        !hidden.iter().any(|&beacon| beacon_positions_match(beacon, *pos))
    };
    if !has_living_beacons {
        visible.extend(retained.iter().copied().filter(is_visible).take(64));
    }
    let new = recent.iter().copied().filter(is_visible).take(32).collect();
    (visible, new)
}

/// C++ Drawable::getCaptionText residual for live beacons.
pub fn host_beacon_caption(logic: &GameLogic, id: ObjectId) -> Option<String> {
    logic.beacon_client.caption(id).map(str::to_owned)
}

/// C++ ControlBar.cpp update — count < MaxBeaconsPerPlayer.
pub fn host_local_player_can_place_beacon(logic: &GameLogic, player_id: u32) -> bool {
    let Some(player) = logic.get_player(player_id) else {
        return false;
    };
    if !player.is_alive {
        return false;
    }
    let template_name = host_beacon_template_name(logic, player_id, player.team);
    !template_name.is_empty()
        && host_count_player_beacons(logic, player_id, template_name)
            < host_max_beacons_per_player(logic)
}

/// C++ BeaconClientUpdate::clientUpdate — house-color smoke + yellow pulse.
pub fn tick_live_beacon_client_updates(logic: &mut GameLogic) {
    tick_live_beacon_client_updates_with_effects(
        logic,
        &mut crate::game_logic::ScriptPresentationEffects::default(),
    );
}

/// Production beacon update with the exact receiving presentation owner.
pub fn tick_live_beacon_client_updates_with_effects(
    logic: &mut GameLogic,
    effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
) {
    use game_engine::common::thing::beacon_client_update::{
        BeaconClientUpdateModuleData, resolve_beacon_smoke_template_with_lookup,
    };

    let frame = logic.frame;
    let pulse_data = BeaconClientUpdateModuleData::default();
    let pulse_seconds = pulse_data.radar_pulse_duration as f32 / 30.0;
    let mut beacon_templates_stack: [Option<Option<&crate::game_logic::ThingTemplate>>; 16] =
        [None; 16];
    let mut beacon_templates_overflow: game_engine::common::fast_hash::FxHashMap<
        u32,
        Option<&crate::game_logic::ThingTemplate>,
    > = Default::default();
    let beacons: Vec<(ObjectId, glam::Vec3, bool, u32)> = logic
        .host_objects()
        .registered()
        .filter_map(|(id, obj)| {
            if !obj.is_alive() {
                return None;
            }
            let owner = obj.owner_player_id?;
            let expected = if (owner as usize) < beacon_templates_stack.len() {
                *beacon_templates_stack[owner as usize]
                    .get_or_insert_with(|| host_beacon_template(logic, owner))
            } else {
                *beacon_templates_overflow
                    .entry(owner)
                    .or_insert_with(|| host_beacon_template(logic, owner))
            };
            let tpl = expected?;
            let obj_tpl = obj.get_template();
            if !std::ptr::eq(obj_tpl, tpl)
                && !obj_tpl.is_equivalent_to(tpl)
            {
                return None;
            }
            let hidden = obj.drawable_hidden || host_beacon_is_hidden(logic, *id);
            Some((*id, obj.get_position(), hidden, owner))
        })
        .collect();
    for (id, pos, hidden, owner) in beacons {
        let smoke_missing = logic.beacon_client.smoke(id).is_none();
        if smoke_missing {
            let rgb = logic
                .get_player(owner)
                .map(|p| p.color_rgb)
                .unwrap_or((255, 255, 255));
            let color = generals_game_domain::primitives::Color::rgb(rgb.0, rgb.1, rgb.2);
            #[cfg(feature = "game_client")]
            let smoke_template = {
                let manager = crate::game_logic::combat_particles::ParticleBindingAccess::particle_systems_mut(effects);
                resolve_beacon_smoke_template_with_lookup(color, |name| {
                    manager.as_deref().is_some_and(|manager| manager.find_template(name).is_some())
                })
            };
            #[cfg(not(feature = "game_client"))]
            let smoke_template = resolve_beacon_smoke_template_with_lookup(color, |_| false);
            let (template, tint) = smoke_template.unwrap_or_else(|| {
                (
                    format!("BeaconSmoke{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2),
                    Some(color),
                )
            });
            let is_shrouded = logic.host_fx_object_is_shrouded(id.0);
            if let Some(smoke_id) = logic
                .combat_particles_mut()
                .attach_named_to_object_with_visibility(
                    id,
                    pos,
                    frame,
                    &template,
                    is_shrouded,
                    effects,
                )
            {
                #[cfg(feature = "game_client")]
                if let Some(tint) = tint {
                    if let Some(client_id) = logic
                        .combat_particles()
                        .get(smoke_id)
                        .and_then(|e| e.client_system_id)
                    {
                        if let Some(manager) = crate::game_logic::combat_particles::ParticleBindingAccess::particle_systems_mut(effects) {
                            if let Some(system) = manager.find_particle_system_mut(client_id) {
                                system.tint_all_colors([tint.r as f32 / 255.0, tint.g as f32 / 255.0, tint.b as f32 / 255.0]);
                            }
                        }
                    }
                }
                logic.beacon_client.set_smoke(id, smoke_id);
                if hidden {
                    logic.combat_particles_mut().deactivate(smoke_id, effects);
                }
            }
        }
        if hidden {
            continue;
        }
        let should_pulse =
            logic
                .beacon_client
                .pulse_due(id, frame, pulse_data.frames_between_radar_pulses);
        if should_pulse {
            logic.host_create_radar_event_for(
                pos,
                game_engine::common::system::radar::RadarEventType::BeaconPulse,
                pulse_seconds,
            );
        }
    }
}

impl GameLogic {
    pub(super) fn client_retaliation_mode_enabled(&self) -> bool {
        self.world_services
            .common()
            .system
            .runtime_global_data
            .read()
            .client_retaliation_mode_enabled
    }

    /// C++ `Player::update` (`Player.cpp:708-724`): once per second, if the
    /// local client Auto-Retaliate flag differs from the logical flag, post
    /// `MSG_ENABLE_RETALIATION_MODE` so `CommandExecutor` applies it.
    pub fn dispatch_tick(&mut self) {
        if self.frame == 0 || self.frame % 30 != 0 {
            return;
        }
        let client_enabled = self.client_retaliation_mode_enabled();
        let pending: Vec<(u32, bool)> = self
            .local_player_id()
            .filter(|id| {
                self.get_player(*id)
                    .is_some_and(|player| player.logical_retaliation_mode_enabled != client_enabled)
            })
            .map(|id| (id, client_enabled))
            .into_iter()
            .collect();
        for (player_id, enabled) in pending {
            self.queue_command(crate::command_system::GameCommand {
                command_type: CommandType::EnableRetaliationMode {
                    player_index: player_id,
                    enabled,
                },
                player_id,
                command_id: 0,
                timestamp: crate::platform::wall_time_now(),
                selected_units: Vec::new(),
                modifier_keys: crate::command_system::ModifierKeys::default(),
            });
        }
    }
}

/// C++ `getRappellerCount` — CombatDrop Restricted at 0.
pub fn host_rappeller_count(logic: &GameLogic, transport_id: ObjectId) -> usize {
    let Some(obj) = logic.host_object(transport_id) else {
        return 0;
    };
    obj.occupants
        .iter()
        .copied()
        .filter(|&pid| {
            logic
                .host_object(pid)
                .is_some_and(|pax| pax.is_alive() && pax.is_kind_of(KindOf::Infantry))
        })
        .count()
}

/// Convert crate `GameMessageType` leftovers into live host commands.
/// C++ `GameLogicDispatch` is the only consumer of these MSG_* types.
pub fn command_from_common_message(
    message: &game_engine::common::message_stream::GameMessage,
    selected: &[ObjectId],
) -> Option<crate::command_system::GameCommand> {
    use game_engine::common::message_stream::{GameMessageArgumentType, GameMessageType};

    let command_type = match message.get_type() {
        GameMessageType::SwitchWeapons(slot) => CommandType::SwitchWeapons { slot: *slot as u8 },
        GameMessageType::PlaceBeacon(coord) => CommandType::PlaceBeacon {
            location: Vec3::new(coord.x, coord.y, coord.z),
            text: String::new(),
        },
        GameMessageType::RemoveBeacon(_) => CommandType::RemoveBeacon,
        GameMessageType::SetBeaconText(_, text) => {
            CommandType::SetBeaconText { text: text.clone() }
        }
        GameMessageType::SelfDestruct(player_id) => {
            let _ = player_id;
            let transfer_to_ally = match message.get_argument(0) {
                Some(GameMessageArgumentType::Boolean(flag)) => *flag,
                _ => true,
            };
            CommandType::SelfDestruct { transfer_to_ally }
        }
        GameMessageType::EnableRetaliationMode(player_index, enabled) => {
            CommandType::EnableRetaliationMode {
                player_index: *player_index,
                enabled: *enabled,
            }
        }
        _ => return None,
    };
    let player_id = match message.get_type() {
        GameMessageType::SelfDestruct(player_id) => *player_id,
        GameMessageType::EnableRetaliationMode(player_index, _) => *player_index,
        _ => message.get_player_index().max(0) as u32,
    };
    Some(crate::command_system::GameCommand {
        command_type,
        player_id,
        command_id: 0,
        timestamp: crate::platform::wall_time_now(),
        selected_units: selected.to_vec(),
        modifier_keys: crate::command_system::ModifierKeys::default(),
    })
}

/// Drain leftover dispatch messages from TheMessageStream into host commands.
pub fn take_dispatch_commands_from_common_stream(
    stream: &mut game_engine::common::message_stream::MessageStream,
    selected: &[ObjectId],
) -> Vec<crate::command_system::GameCommand> {
    let messages: Vec<_> = stream.get_messages().iter().cloned().collect();
    let mut kept = Vec::new();
    let mut commands = Vec::new();
    for message in messages {
        if let Some(command) = command_from_common_message(&message, selected) {
            commands.push(command);
        } else {
            kept.push(message);
        }
    }
    stream.clear_messages();
    for message in &kept {
        let forwarded = stream.append_message(message.get_type().clone());
        for arg in message.get_arguments() {
            match &arg.data {
                game_engine::common::message_stream::GameMessageArgumentType::Integer(v) => {
                    forwarded.append_integer_argument(*v)
                }
                game_engine::common::message_stream::GameMessageArgumentType::Real(v) => {
                    forwarded.append_real_argument(*v)
                }
                game_engine::common::message_stream::GameMessageArgumentType::Boolean(v) => {
                    forwarded.append_boolean_argument(*v)
                }
                game_engine::common::message_stream::GameMessageArgumentType::ObjectID(v) => {
                    forwarded.append_object_id_argument(*v)
                }
                game_engine::common::message_stream::GameMessageArgumentType::DrawableID(v) => {
                    forwarded.append_drawable_id_argument(*v)
                }
                game_engine::common::message_stream::GameMessageArgumentType::TeamID(v) => {
                    forwarded.append_team_id_argument(*v)
                }
                game_engine::common::message_stream::GameMessageArgumentType::SquadID(v) => {
                    forwarded.append_team_id_argument(*v)
                }
                game_engine::common::message_stream::GameMessageArgumentType::Location(v) => {
                    forwarded.append_location_argument(v.clone())
                }
                game_engine::common::message_stream::GameMessageArgumentType::Pixel(v) => {
                    forwarded.append_pixel_argument(v.clone())
                }
                game_engine::common::message_stream::GameMessageArgumentType::PixelRegion(v) => {
                    forwarded.append_pixel_region_argument(v.clone())
                }
                game_engine::common::message_stream::GameMessageArgumentType::Timestamp(v) => {
                    forwarded.append_timestamp_argument(*v)
                }
                game_engine::common::message_stream::GameMessageArgumentType::WideChar(v) => {
                    forwarded.append_wide_char_argument(*v)
                }
                game_engine::common::message_stream::GameMessageArgumentType::String(v) => {
                    forwarded.append_string_argument(v.clone())
                }
            }
        }
    }
    commands
}
