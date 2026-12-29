//! Group special powers, weapon orders, and the handoff to unit abilities.
use super::*;
use crate::game_logic::special_power_strikes::HostSuperweaponKind;
use crate::game_logic::{CapturePowerKind, Role, host_hero_abilities};
use generals_sim::GameLogicResult;

/// Whether the power may land here: not under water, and for damaging powers
/// not in unexplored ground.
pub(super) fn owned_can_do_special_power_at_location(
    logic: &GameLogic,
    power_type: &SpecialPowerType,
    loc: Vec3,
    player_index: i32,
) -> bool {
    let Some(power_type) = generals_sim::command::cpp_special_power(power_type) else {
        return true;
    };
    let terrain_handle = logic.services.world_services.terrain();
    let shroud_handle = logic.services.world_services.shroud();
    let terrain = terrain_handle
        .read()
        .expect("driving location-power terrain");
    let shroud = shroud_handle.lock().expect("driving location-power shroud");
    let loc = LogicCoord3D::new(loc.x, loc.z, loc.y);
    generals_sim::special_power::allows_location(
        power_type,
        || {
            terrain
                .regions()
                .underwater_height_at(loc.x, loc.y, terrain.height_map())
                .is_some()
        },
        || {
            shroud.has_shroud_grid()
                && (player_index < 0
                    || shroud.get_shroud_state(player_index as u32, &loc)
                        == generals_sim::shroud::ShroudState::Hidden)
        },
        || {
            let extent = terrain.get_extent();
            loc.x >= extent.lo.x
                && loc.x <= extent.hi.x
                && loc.y >= extent.lo.y
                && loc.y <= extent.hi.y
        },
    )
}

/// C++ ActionManager.cpp:1558-1626 `canDoSpecialPowerAtObject` leftover replay.
/// Dual-world leftover Objects are empty on the live player path, so this
/// replays the dead / FOGGED preamble then the type match using host
/// relationship + KindOf.
pub(super) fn leftover_can_do_special_power_at_object(
    power_type: &SpecialPowerType,
    relationship: game_engine::common::game_common::Relationship,
    target_is_vehicle: bool,
    target_dead: bool,
    target_shrouded_for_action: bool,
) -> bool {
    use game_engine::common::game_common::Relationship;
    // C++ ActionManager.cpp:1569-1590 — after module/ready, before the type switch.
    if target_dead || target_shrouded_for_action {
        return false;
    }
    match power_type {
        // C++ SPECIAL_BATTLESHIP_BOMBARDMENT: relationship != ALLIES.
        SpecialPowerType::BattleshipBombardment => relationship != Relationship::Allies,
        // C++ SPECIAL_MISSILE_DEFENDER_LASER_GUIDED_MISSILES: VEHICLE && ENEMIES.
        SpecialPowerType::MissileDefenderLaserGuided | SpecialPowerType::LaserGuidedHowitzer => {
            target_is_vehicle && relationship == Relationship::Enemies
        }
        // Leftover can_do_special_power_at_object plant path (RemoteCharges).
        SpecialPowerType::DemoKellRemoteCharges | SpecialPowerType::BurtonRemoteCharges => true,
        // Leftover can_do_special_power no-target types: at_object is FALSE.
        _ if generals_sim::command::special_power_is_no_target(power_type) => false,
        _ => !generals_sim::command::special_power_is_location_target_only(power_type),
    }
}

/// C++ AIGroup::groupDoSpecialPowerAtObject calls only the member's own
/// module. Keep this separate from target checks, which can change as each
/// earlier member acts.
fn power_casters<'a>(
    world: &'a GameLogic,
    actors: &'a [ObjectId],
    power: &'a SpecialPowerType,
    forced_script_position: bool,
) -> impl Iterator<Item = ObjectId> + 'a {
    actors.iter().copied().filter(move |&id| {
        world.host_object(id).is_some_and(|o| {
            o.is_alive()
                && (!forced_script_position || !o.is_disabled())
                && (o
                    .thing()
                    .template
                    .special_power_module_for_command(power)
                    .is_some()
                    || o.abilities.special_powers.cooldowns.contains_key(power))
        })
    })
}

/// The planner and the executor classify unit orders in one place. Only
/// these powers may cancel a selected actor's existing work.
#[derive(Clone, Copy)]
enum UnitOrder {
    Capture(CapturePowerKind),
    DisableBuilding,
    Disguise,
    DisableVehicle,
    StealCash,
    Laser,
    Tnt,
    TimedCharge,
    RemoteCharge,
}

impl UnitOrder {
    fn for_power(power: &SpecialPowerType) -> Option<Self> {
        use SpecialPowerType::*;
        Some(match power {
            HackerDisableBuilding | MicrowaveDisableBuilding => Self::DisableBuilding,
            DisguiseAsVehiclePower => Self::Disguise,
            BlackLotusDisableVehicle => Self::DisableVehicle,
            BlackLotusStealCash => Self::StealCash,
            MissileDefenderLaserGuided | LaserGuidedHowitzer => Self::Laser,
            TankHunterTnt => Self::Tnt,
            DemoRebelTimedCharges
            | DemoKellTimedCharges
            | DemoKellStickyCharges
            | BattleBusDemoTrapRollout
            | BurtonTimedCharges => Self::TimedCharge,
            DemoKellRemoteCharges | BurtonRemoteCharges => Self::RemoteCharge,
            _ => match CapturePowerKind::from_special_power_type(power) {
                CapturePowerKind::None => return None,
                kind => Self::Capture(kind),
            },
        })
    }

    fn single(self) -> bool {
        matches!(self, Self::Capture(_) | Self::DisableBuilding)
    }

    fn ability(self, target_id: ObjectId) -> Option<PendingSpecialAbility> {
        use PendingSpecialAbility as Ability;
        match self {
            Self::Disguise => Some(Ability::DisguiseAsVehicle { target_id }),
            Self::DisableVehicle => Some(Ability::DisableVehicleHack { target_id }),
            Self::StealCash => Some(Ability::StealCashHack { target_id }),
            _ => None,
        }
    }

    fn allowed(
        self,
        world: &GameLogic,
        id: ObjectId,
        power: &SpecialPowerType,
        target_id: ObjectId,
    ) -> bool {
        let Some((unit, target)) = world.host_object(id).zip(world.host_object(target_id)) else {
            return false;
        };
        match self {
            Self::Capture(kind) => {
                unit.thing().template.capture.power == kind
                    && world.can_unit_capture_building(id, target_id, true)
            }
            Self::DisableBuilding => world.can_unit_hacker_disable_building(id, target_id, true),
            Self::Laser => world.laser_guided_positions(id, target_id).is_some(),
            Self::Tnt => {
                unit.plays(Role::TankHunter)
                    && !unit.refuses_ai_orders()
                    && host_hero_abilities::tank_hunter_tnt_target_ok(
                        target.is_alive(),
                        target.is_kind_of(KindOf::Structure),
                        target.is_kind_of(KindOf::Vehicle),
                        target.is_kind_of(KindOf::Aircraft) || target.status.airborne_target,
                    )
            }
            Self::TimedCharge | Self::RemoteCharge => {
                unit.can_move()
                    && !unit.refuses_ai_orders()
                    && host_hero_abilities::charge_plant_target_ok(
                        target.is_alive(),
                        target.is_kind_of(KindOf::Bridge),
                        target.is_kind_of(KindOf::BridgeTower),
                        target.is_kind_of(KindOf::Structure),
                        target.is_kind_of(KindOf::Vehicle),
                    )
                    && (*power == SpecialPowerType::BattleBusDemoTrapRollout
                        || world.ability_target_is_enemy(id, target_id))
            }
            _ => self
                .ability(target_id)
                .is_some_and(|a| world.can_approach_for_ability(id, a)),
        }
    }
}

pub(super) fn special_power_orders_unit(power: &SpecialPowerType) -> bool {
    UnitOrder::for_power(power).is_some()
}

pub(super) fn unit_power_recipients(
    world: &GameLogic,
    actors: &[ObjectId],
    power: &SpecialPowerType,
    target: ObjectId,
) -> Vec<ObjectId> {
    let Some(order) = UnitOrder::for_power(power) else {
        return Vec::new();
    };
    let limit = if order.single() { 1 } else { actors.len() };
    power_casters(world, actors, power, false)
        .filter(|&id| power_order_allowed(world, id, power, Some(target), Some(order), false))
        .take(limit)
        .collect()
}

/// Check readiness on every member, including after another member fired a
/// power with a shared timer. Capture and disable have their own gates.
fn power_order_allowed(
    world: &GameLogic,
    id: ObjectId,
    power: &SpecialPowerType,
    target_id: Option<ObjectId>,
    order: Option<UnitOrder>,
    forced_script_position: bool,
) -> bool {
    if !forced_script_position
        && !order.is_some_and(UnitOrder::single)
        && !world.is_special_power_ready_for(id, power)
    {
        return false;
    }
    let Some(target_id) = target_id else {
        return order.is_none();
    };
    let Some((unit, target)) = world.host_object(id).zip(world.host_object(target_id)) else {
        return false;
    };
    leftover_can_do_special_power_at_object(
        power,
        world.ability_actor_target_relationship(unit, target),
        target.is_kind_of(KindOf::Vehicle),
        !target.is_alive(),
        world.is_object_shrouded_for_action(unit, target),
    ) && order.is_none_or(|order| order.allowed(world, id, power, target_id))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Recharge {
    OnIssue,
    AfterValidObject,
    AtPreparation,
    None,
}

/// Normalized once per command. The impact position is frozen before any
/// member acts while object eligibility and recharge remain live per member.
struct PowerCast<'a> {
    power: &'a SpecialPowerType,
    target: PowerTarget,
    position: Vec3,
    order: Option<UnitOrder>,
    recharge: Recharge,
    strike: Option<HostSuperweaponKind>,
}

impl PowerCast<'_> {
    fn object(&self) -> Option<ObjectId> {
        match self.target {
            PowerTarget::Object(id) => Some(id),
            _ => None,
        }
    }

    fn notify_immediately(&self) -> bool {
        self.strike.is_none()
            && matches!(
                self.recharge,
                Recharge::OnIssue | Recharge::AfterValidObject
            )
    }
}

impl<'a> CommandExecutor<'a> {
    /// C++ AIGroup::groupOverrideSpecialPowerDestination.
    pub(crate) fn execute_override_special_power_destination(
        &mut self,
        units: &[ObjectId],
        location: Vec3,
    ) -> CommandResult {
        // Special-power destination override via GameLogic authority API.
        if !location.x.is_finite() || !location.z.is_finite() {
            return CommandResult::InvalidLocation;
        }
        let mut any = false;
        let mut voiced: Vec<ObjectId> = Vec::new();
        for &unit_id in units {
            if self
                .game_logic
                .unit_command_set_special_power_overridable_destination(unit_id, location)
            {
                any = true;
                voiced.push(unit_id);
            }
        }
        if any {
            // C++ SpectreGunshipUpdate::setSpecialPowerOverridableDestination
            // plays VoiceAttack for the local controlling player.
            let local = self.game_logic.is_local_player(self.current_player_id);
            if local {
                let spectre: Vec<ObjectId> = voiced
                    .into_iter()
                    .filter(|&id| {
                        self.game_logic.host_object(id).is_some_and(|o| {
                            o.abilities
                                .powers
                                .spectre_gunship_update
                                .as_ref()
                                .is_some_and(|d| d.status.overridable_destination_active())
                        })
                    })
                    .collect();
                if !spectre.is_empty() {
                    self.game_logic.queue_picked_unit_voice(
                        &spectre,
                        crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::Attack,
                    );
                }
            }
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    /// C++ AIGroup::getSpecialPowerSourceObject residual —
    /// first living member that carries the matching SpecialPowerModule.
    pub(crate) fn special_power_source_object(
        &self,
        units: &[ObjectId],
        power_type: &crate::command_system::SpecialPowerType,
    ) -> Option<ObjectId> {
        power_casters(self.game_logic, units, power_type, false).next()
    }

    /// C++ AIGroup::groupDoSpecialPowerAtLocation.
    #[cfg(test)]
    pub(crate) fn execute_special_power_at_location(
        &mut self,
        units: &[ObjectId],
        power_type: &crate::command_system::SpecialPowerType,
        location: Vec3,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_special_power(
            units,
            power_type,
            &crate::command_system::PowerTarget::Location(location),
        )
    }

    /// C++ AIGroup::groupDoSpecialPowerAtObject.
    #[cfg(test)]
    pub(crate) fn execute_special_power_at_object(
        &mut self,
        units: &[ObjectId],
        power_type: &crate::command_system::SpecialPowerType,
        target: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_special_power(
            units,
            power_type,
            &crate::command_system::PowerTarget::Object(target),
        )
    }

    // === Special Powers ===

    pub(super) fn execute_special_power(
        &mut self,
        units: &[ObjectId],
        power_type: &SpecialPowerType,
        target: &PowerTarget,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_special_power_with_position_policy(units, power_type, target, false)
    }

    pub(super) fn execute_special_power_with_position_policy(
        &mut self,
        units: &[ObjectId],
        power: &SpecialPowerType,
        target: &PowerTarget,
        forced_script_position: bool,
    ) -> GameLogicResult<CommandResult> {
        let cast = match self.resolve_power_cast(units, power, target, forced_script_position) {
            Ok(cast) => cast,
            Err(reason) => return Ok(reason),
        };
        // AIGroup.cpp:2614-2735 preserves group order. A shared recharge or
        // change of target ownership can disqualify a later member.
        let casters: Vec<_> =
            power_casters(self.game_logic, units, power, forced_script_position).collect();
        let mut accepted = false;
        for &id in &casters {
            if power_order_allowed(
                self.game_logic,
                id,
                power,
                cast.object(),
                cast.order,
                forced_script_position,
            ) && self.issue_power(id, &cast)?
            {
                accepted = true;
                if cast.order.is_some_and(UnitOrder::single) {
                    break;
                }
            }
        }
        if !accepted {
            return Ok(CommandResult::InvalidCommand);
        }
        // CommandXlat.cpp:637-651 picks one initiate sound for the group.
        if cast.recharge != Recharge::None {
            self.play_special_power_initiate_sound(&casters, power);
        }
        Ok(CommandResult::Success)
    }

    fn resolve_power_cast<'p>(
        &self,
        units: &[ObjectId],
        power: &'p SpecialPowerType,
        target: &PowerTarget,
        forced_script_position: bool,
    ) -> Result<PowerCast<'p>, CommandResult> {
        use SpecialPowerType::*;
        if matches!(
            power,
            Healing | IonCannon | SuperweaponCountermeasures | Invalid
        ) {
            return Err(CommandResult::InvalidCommand);
        }
        // CommandXlat.cpp:1055-1078 treats an object under a location
        // cursor as an impact position. It need not be a legal object target.
        let location_only = generals_sim::command::special_power_is_location_target_only(power);
        let mut target = target.clone();
        let position = match target {
            PowerTarget::Object(id) => {
                let pos = self
                    .game_logic
                    .host_object(id)
                    .ok_or(CommandResult::InvalidTarget)?
                    .get_position();
                if location_only {
                    target = PowerTarget::Location(pos);
                }
                pos
            }
            PowerTarget::Location(pos) | PowerTarget::LocationFacing { pos, .. } => pos,
            PowerTarget::None => self
                .power_destination(units, power)
                .ok_or(CommandResult::InvalidCommand)?,
        };
        if target.location_pos().is_some() {
            if !position.is_finite() {
                return Err(CommandResult::InvalidLocation);
            }
            if !forced_script_position && location_only {
                let player_index = self
                    .special_power_source_object(units, power)
                    .and_then(|id| self.game_logic.host_object(id))
                    .and_then(|o| {
                        o.owner_player_id
                            .or_else(|| self.game_logic.player_id_for_team(o.team))
                    })
                    .map_or(-1, |id| id as i32);
                if !owned_can_do_special_power_at_location(
                    self.game_logic,
                    power,
                    position,
                    player_index,
                ) {
                    return Err(CommandResult::InvalidLocation);
                }
            }
        }

        let order = UnitOrder::for_power(power);
        if matches!(target, PowerTarget::Object(_)) {
            if matches!(power, BaikonurRocket) {
                return Err(CommandResult::InvalidCommand);
            }
        } else if order.is_some_and(UnitOrder::single) {
            return Err(CommandResult::InvalidTarget);
        } else if order.is_some() || matches!(power, CashHack | Defector) {
            return Err(CommandResult::InvalidCommand);
        }
        let recharge = match power {
            CleanupArea => Recharge::None,
            CashHack | Defector => Recharge::AfterValidObject,
            HelixNapalmBomb | HelixNukeBomb => Recharge::AtPreparation,
            DisguiseAsVehiclePower => Recharge::OnIssue,
            _ if order.is_some() => Recharge::AtPreparation,
            _ => Recharge::OnIssue,
        };
        Ok(PowerCast {
            power,
            target,
            position,
            order,
            recharge,
            strike: HostSuperweaponKind::from_command_power(power),
        })
    }

    fn power_destination(&self, units: &[ObjectId], power: &SpecialPowerType) -> Option<Vec3> {
        let source = self.special_power_source_object(units, power);
        let destination = |id| {
            self.game_logic
                .host_object(id)?
                .abilities
                .special_powers
                .override_destination
        };
        source
            .and_then(destination)
            .or_else(|| units.iter().copied().find_map(destination))
            .or_else(|| {
                self.game_logic
                    .object_position(source.or_else(|| units.first().copied())?)
            })
    }

    fn issue_power(&mut self, id: ObjectId, cast: &PowerCast<'_>) -> GameLogicResult<bool> {
        if let (Some(order), Some(target)) = (cast.order, cast.object())
            && order.single()
        {
            return self.issue_unit_power(id, order, target);
        }
        use SpecialPowerType::*;
        let deployment = match cast.power {
            Paradrop | InfantryParadrop | TankParadrop | Ambush | TerrorCell | SneakAttack => {
                let Some(plan) = self.game_logic.prepare_power_deployment(cast.power, id) else {
                    return Ok(false);
                };
                Some(plan)
            }
            CrateDrop if !self.game_logic.prepare_crate_drop() => return Ok(false),
            _ => None,
        };
        match cast.recharge {
            // OCLSpecialPower.cpp:157 calls the base before delivering the
            // payload. A later spawn failure does not undo that trigger.
            Recharge::OnIssue
                if !self
                    .game_logic
                    .start_special_power_recharge_for(id, cast.power) =>
            {
                return Ok(false);
            }
            Recharge::AfterValidObject => {
                // CashHackSpecialPower.cpp:76-106 and DefectorSpecialPower.cpp:69-98
                // let the object module reject the order without spending it.
                let Some(target) = cast.object() else {
                    return Ok(false);
                };
                let applied = match cast.power {
                    SpecialPowerType::CashHack => self
                        .game_logic
                        .activate_cash_hack(self.current_player_id, Some(id), Some(target))
                        .is_some(),
                    SpecialPowerType::Defector => {
                        self.game_logic
                            .activate_defector_with_effects(id, target, &mut self.ui)?
                    }
                    _ => false,
                };
                if !applied
                    || !self
                        .game_logic
                        .consume_special_power_charge_for(id, cast.power)
                {
                    return Ok(false);
                }
            }
            _ => {}
        }
        // SpecialAbilityUpdate needs AI, command-center modules do not.
        if cast.recharge != Recharge::None
            && self
                .game_logic
                .host_object(id)
                .is_some_and(|o| o.has_ai_update_interface())
        {
            self.game_logic.unit_command_set_ai_state_with_effects(
                id,
                AIState::SpecialAbility,
                &mut self.ui,
            )?;
        }
        if let Some(plan) = deployment {
            if self
                .game_logic
                .queue_power_deployment(
                    plan,
                    cast.position,
                    cast.target.location_angle(),
                    &mut self.ui,
                )
                .is_none()
            {
                return Ok(false);
            }
        } else if cast.recharge != Recharge::AfterValidObject {
            let accepted = match (cast.order, cast.object()) {
                (Some(order), Some(target)) => self.issue_unit_power(id, order, target)?,
                _ => self.issue_area_power(id, cast)?,
            };
            if !accepted {
                return Ok(false);
            }
        }
        if cast.notify_immediately() {
            self.game_logic
                .notify_script_engine_special_power_event_with_recipient(
                    id,
                    cast.power,
                    true,
                    true,
                    self.ui.script_events,
                );
        }
        if matches!(
            cast.strike,
            Some(HostSuperweaponKind::ParticleCannon | HostSuperweaponKind::SpectreGunship)
        ) {
            self.game_logic
                .unit_command_set_special_power_overridable_destination(id, cast.position);
        }
        Ok(true)
    }

    fn issue_unit_power(
        &mut self,
        id: ObjectId,
        order: UnitOrder,
        target_id: ObjectId,
    ) -> GameLogicResult<bool> {
        use UnitOrder::*;
        Ok(match order {
            Capture(kind) => matches!(
                self.execute_capture_building_for_power(&[id], target_id, Some(kind))?,
                CommandResult::Success
            ),
            DisableBuilding => matches!(
                self.execute_hacker_disable_building(&[id], target_id),
                CommandResult::Success
            ),
            Laser => self
                .game_logic
                .activate_missile_defender_laser_guided_with_effects(id, target_id, &mut self.ui),
            Tnt | TimedCharge | RemoteCharge => self.queue_special_charge(id, target_id, order)?,
            _ => {
                let Some(ability) = order.ability(target_id) else {
                    return Ok(false);
                };
                matches!(
                    self.execute_approach(&[id], ability)?,
                    CommandResult::Success
                )
            }
        })
    }

    fn issue_area_power(&mut self, id: ObjectId, cast: &PowerCast<'_>) -> GameLogicResult<bool> {
        use crate::game_logic::host_strategy_center::HostBattlePlan;
        use SpecialPowerType::*;
        let pos = cast.position;
        let player = self.current_player_id;
        let world = &mut *self.game_logic;
        let ui = &mut self.ui;
        let Some(team) = world.host_object(id).map(|o| o.team) else {
            return Ok(false);
        };
        Ok(match cast.power {
            CiaIntelligence | CommunicationsDownload => {
                world.activate_cia_intelligence(player, team, Some(id))
            }
            BaikonurRocket => {
                if let Some(location) = cast.target.location_pos() {
                    world.activate_baikonur_detonation_with_effects(id, location, ui)
                } else {
                    world.activate_baikonur_launch_door(id)
                }
            }
            ClusterMines | NukeDrop => self.deploy_cluster_mines(id, team, pos),
            RadarScan => world.activate_radar_scan_with_effects(player, team, pos, Some(id), ui),
            SpySatellite => {
                world.activate_spy_satellite_with_effects(player, team, pos, Some(id), ui)
            }
            SpyDrone => world.activate_spy_drone_with_effects(player, team, pos, Some(id), ui),
            EmpPulse => world.activate_emp_pulse_with_effects(player, pos, Some(id), ui),
            Frenzy | EarlyFrenzy => {
                let sciences = world.player_unlocked_sciences(player);
                let level = crate::game_logic::host_frenzy::highest_frenzy_level_from_sciences(
                    sciences.iter().map(|s| s.as_str()),
                );
                world.activate_frenzy_with_effects(player, pos, Some(id), level, ui)
            }
            EmergencyRepair | EarlyEmergencyRepair => {
                let sciences = world.player_unlocked_sciences(player);
                let level=crate::game_logic::host_emergency_repair::highest_emergency_repair_level_from_sciences(sciences.iter().map(|s|s.as_str()));
                world.activate_emergency_repair_with_effects(player, pos, Some(id), level, ui)?
            }
            GpsScrambler | StealthGpsScrambler => {
                world.activate_gps_scrambler_with_effects(player, pos, Some(id), ui)
            }
            BattlePlanBombardment => {
                world.activate_battle_plan(player, HostBattlePlan::Bombardment, Some(id))
            }
            BattlePlanHoldTheLine => {
                world.activate_battle_plan(player, HostBattlePlan::HoldTheLine, Some(id))
            }
            BattlePlanSearchAndDestroy => {
                world.activate_battle_plan(player, HostBattlePlan::SearchAndDestroy, Some(id))
            }
            HelixNapalmBomb | HelixNukeBomb => self.queue_helix_napalm_bomb(id, pos)?,
            CrateDrop => world.activate_crate_drop_with_effects(player, pos, Some(id), ui) > 0,
            CleanupArea => world.activate_cleanup_area(player, pos, Some(id)),
            BattleshipBombardment => match cast.object() {
                Some(target) => world.activate_fire_weapon_power_at_object(id, target),
                None => world.activate_fire_weapon_power(id, pos),
            },
            _ => self.queue_power_delivery(id, cast),
        })
    }

    fn queue_power_delivery(&mut self, id: ObjectId, cast: &PowerCast<'_>) -> bool {
        use SpecialPowerType::*;
        let pos = cast.position;
        let world = &mut *self.game_logic;
        let ui = &mut self.ui;
        match cast.power {
            LeafletDrop | EarlyLeafletDrop => {
                world.queue_leaflet_drop_with_effects(cast.power, id, pos, ui)
            }
            FireWall => world.activate_firewall_with_effects(id, pos, ui),
            _ if cast.strike.is_some() => {
                world.queue_special_power_strike_with_effects(cast.power, id, pos, ui)
            }
            _ => None,
        }
        .is_some()
    }

    fn deploy_cluster_mines(&mut self, id: ObjectId, team: Team, pos: Vec3) -> bool {
        use crate::game_logic::host_mines::{
            CLUSTER_MINES_VIEW_OBJECT_DURATION_FRAMES, CLUSTER_MINES_VIEW_OBJECT_RANGE,
        };
        let world = &mut *self.game_logic;
        if world
            .spawn_cluster_mines_flight_with_effects(id, pos, &mut self.ui)
            .is_some()
        {
            return true;
        }
        // Without a cargo plane the fallback places mines and view immediately.
        let _ = world.create_special_power_view_object_at_with_effects(
            id,
            pos,
            CLUSTER_MINES_VIEW_OBJECT_RANGE,
            CLUSTER_MINES_VIEW_OBJECT_DURATION_FRAMES,
            &mut self.ui,
        );
        !world
            .place_cluster_mines_with_effects(team, pos, Some(id), &mut self.ui)
            .is_empty()
    }

    /// C++ `pickAndPlayUnitVoiceResponse` MSG_DO_SPECIAL_POWER* (skip=TRUE).
    fn play_special_power_initiate_sound(
        &mut self,
        casters: &[ObjectId],
        power_type: &SpecialPowerType,
    ) {
        let power_key = format!("{power_type:?}");
        for &id in casters {
            let Some(obj) = self.game_logic.host_object(id) else {
                continue;
            };
            let Some(module) = obj
                .thing()
                .template
                .special_power_module_for_command(power_type)
            else {
                continue;
            };
            // CPP SpecialPowerModule::getInitiateSound returns the selected
            // Object module's field, not the SpecialPowerTemplate's field.
            let authored_sound = obj
                .get_template()
                .modules
                .receiving_object_definition
                .as_ref()
                .and_then(|definition| {
                    definition
                        .behavior_modules
                        .get(module.source_index as usize)
                })
                .and_then(|definition| definition.attribute("InitiateSound"));
            let pos = obj.get_position();
            if let Some(event) =
                crate::game_logic::audio_dispatch_impl::resolve_special_power_initiate_sound(
                    &power_key,
                    authored_sound,
                )
            {
                self.game_logic.queue_audio_event(
                    AudioEventRequest::new(&event)
                        .with_object(id)
                        .with_position(pos)
                        .with_priority(100),
                );
            }
            // CommandXlat stops on the first matching module even if its
            // authored response is silent.
            return;
        }
    }

    /// C++ GameLogicDispatch.cpp:557-582,614-633: resolve the target first,
    /// lock the requested slot on EVERY selected member, then dispatch the
    /// shared unforced group attack for the entire selection. Members that
    /// cannot take the slot still receive the group order with their own
    /// weapon once any member accepts.
    pub(super) fn execute_weapon(
        &mut self,
        units: &[ObjectId],
        weapon_slot: &WeaponSlot,
        max_shots_to_fire: i32,
        target: &WeaponTarget,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let Some(slot) = weapon_slot.concrete() else {
            warn!(
                "Rejecting unindexed weapon command {:?}: it has no host weapon-set slot",
                weapon_slot
            );
            return Ok(CommandResult::InvalidCommand);
        };

        // The dispatch resolves the present object before any member lock,
        // and the location helper rejects a non-finite point: no lock is
        // attempted for either.
        match target {
            WeaponTarget::Object(id) if self.game_logic.host_object(*id).is_none() => {
                return Ok(CommandResult::InvalidTarget);
            }
            WeaponTarget::Location(pos) if !pos.x.is_finite() || !pos.z.is_finite() => {
                return Ok(CommandResult::InvalidLocation);
            }
            _ => {}
        }

        let (target_id, at_location) = match target {
            WeaponTarget::Object(id) => (Some(*id), false),
            WeaponTarget::Location(_) => (None, true),
            WeaponTarget::None => (None, false),
        };
        let voice =
            self.game_logic
                .attack_voice_slot(units, target_id, true, at_location, Some(slot));

        // C++ GUI_COMMAND_FIRE_WEAPON locks the requested weapon slot
        // temporarily on ALL members before it issues the attack — no
        // short-circuit: a member that cannot take the slot still gets the
        // shared order below with its own weapon.
        let mut accepted = false;
        for &id in units {
            accepted |= self.game_logic.unit_command_select_weapon_slot(id, slot);
        }
        if !accepted {
            return Ok(CommandResult::InvalidCommand);
        }

        // The shared group orders run the worker mine-attack supply drop at
        // each accepted member site (specialty=true), never for a HELD member
        // the group pass skipped.
        let ordered = match target {
            WeaponTarget::Object(id) => {
                self.order_group_attack_object(units, *id, false, max_shots_to_fire, true)?
            }
            WeaponTarget::Location(pos) => {
                self.order_group_attack_position(units, Some(*pos), max_shots_to_fire, true)?
            }
            WeaponTarget::None => {
                self.order_group_attack_position(units, None, max_shots_to_fire, true)?
            }
        };
        if ordered {
            // C++ MSG_DO_WEAPON_AT_OBJECT / MSG_DO_WEAPON_AT_LOCATION
            // (`CommandXlat.cpp:511-627`) — VoiceAttack then specialty upgrade.
            self.game_logic.queue_picked_unit_voice(units, voice);
            Ok(CommandResult::Success)
        } else {
            Ok(CommandResult::InvalidCommand)
        }
    }

    fn queue_special_charge(
        &mut self,
        unit_id: ObjectId,
        target_id: ObjectId,
        order: UnitOrder,
    ) -> GameLogicResult<bool> {
        use crate::game_logic::host_tank_hunter::TNT_START_ABILITY_RANGE;
        let Some(target_pos) = self.game_logic.object_position(target_id) else {
            return Ok(false);
        };
        if !self
            .game_logic
            .unit_command_stop_moving_order_target(unit_id, Some(target_id))?
        {
            return Ok(false);
        }
        // Plant on reach. TNT also permits a failed path when already nearby.
        if !self.path_to_goal_with_state(unit_id, target_pos, AIState::SpecialAbility)?
            && matches!(order, UnitOrder::Tnt)
            && self.game_logic.object_position(unit_id).is_none_or(|pos| {
                (pos.x - target_pos.x).hypot(pos.z - target_pos.z) > TNT_START_ABILITY_RANGE * 2.0
            })
        {
            return Ok(false);
        }
        let ability = match order {
            UnitOrder::RemoteCharge => PendingSpecialAbility::PlantRemoteDemoCharge { target_id },
            _ => PendingSpecialAbility::PlantTimedDemoCharge { target_id },
        };
        self.game_logic
            .queue_pending_special_ability_with_effects(unit_id, ability, &mut self.ui);
        Ok(true)
    }

    /// C++ SpecialAbilityUpdate: initiateIntent then approach until
    /// StartAbilityRange 3; markSpecialPowerTriggered at startPreparation.
    pub(super) fn queue_helix_napalm_bomb(
        &mut self,
        unit_id: ObjectId,
        pos: Vec3,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_helix_napalm::{
            UPGRADE_HELIX_NAPALM_BOMB, UPGRADE_HELIX_NUKE_BOMB, helix_napalm_unlocked,
            is_helix_napalm_caster,
        };
        use crate::game_logic::{AIState, PendingSpecialAbility};

        let Some(unit) = self.game_logic.host_object(unit_id) else {
            return Ok(false);
        };
        if !unit.is_alive() || !is_helix_napalm_caster(&unit.identity.template_name) {
            return Ok(false);
        }
        let has_upgrade = unit.has_upgrade_tag(UPGRADE_HELIX_NAPALM_BOMB)
            || unit.has_upgrade_tag("Upgrade_HelixNapalmBomb")
            || unit.has_upgrade_tag(UPGRADE_HELIX_NUKE_BOMB)
            || unit.has_upgrade_tag("Nuke_Upgrade_HelixNukeBomb")
            || unit.has_upgrade_tag("Upgrade_HelixNukeBomb");
        if !helix_napalm_unlocked(&unit.identity.template_name, has_upgrade) {
            return Ok(false);
        }
        self.game_logic
            .unit_command_stop_moving_order_target(unit_id, None)?;
        let _ = self.path_to_goal_with_state(unit_id, pos, AIState::SpecialAbility)?;
        self.game_logic.queue_pending_special_ability_with_effects(
            unit_id,
            PendingSpecialAbility::helix_napalm_at(pos),
            &mut self.ui,
        );
        Ok(true)
    }
}
