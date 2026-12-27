//! One classification for the native order planner and the command executor.
//! Every new command must decide whether it takes over the selected units.
use super::{
    CommandType, GameLogic, ObjectId, PendingSpecialAbility, PowerTarget, SpecialPowerType,
};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum TaskEffect<'order> {
    /// Selection, producer queues, settings and effects independent of unit work.
    Preserve,
    /// The command handler validates its own recipients before interrupting work.
    OnAdmission,
    /// The planner and the executor use the same per-actor eligibility test.
    Approach(PendingSpecialAbility),
    AttackObject(ObjectId),
    HackInternet,
    HackerDisable(ObjectId),
    Capture(ObjectId),
    UnitPower(&'order SpecialPowerType, ObjectId),
    /// A new dozer assignment owns changing the current site.
    Reassign,
    /// Stop construction, but leave the supply machine to handle its own orders.
    CancelWork,
    /// Movement and combat also take a worker off its supply route.
    LeaveSupply,
}

impl<'order> TaskEffect<'order> {
    /// Limit replacement to valid recipients of a targeted command. A
    /// companion in the same selection can keep its own queued work.
    pub(crate) fn recipients<'a>(
        self,
        world: &GameLogic,
        actors: &'a [ObjectId],
    ) -> std::borrow::Cow<'a, [ObjectId]> {
        use std::borrow::Cow;
        if let Self::UnitPower(power, target) = self {
            return Cow::Owned(super::special_power::unit_power_recipients(
                world, actors, power, target,
            ));
        }
        if !matches!(
            self,
            Self::AttackObject(_)
                | Self::Approach(_)
                | Self::HackInternet
                | Self::HackerDisable(_)
                | Self::Capture(_)
        ) {
            return Cow::Borrowed(actors);
        }
        Cow::Owned(
            actors
                .iter()
                .copied()
                .filter(|&id| match self {
                    Self::AttackObject(target) => {
                        world
                            .host_object(id)
                            .is_some_and(super::attack::direct_attack_member)
                            && world.accepts_object_attack(id, target, true)
                    }
                    Self::Approach(ability) => world.can_approach_for_ability(id, ability),
                    Self::HackInternet => world.available_internet_hack(id).is_some(),
                    Self::HackerDisable(target) => {
                        world.can_unit_hacker_disable_building(id, target, true)
                    }
                    Self::Capture(target) => world.can_unit_capture_building(id, target, true),
                    _ => true,
                })
                .collect(),
        )
    }

    pub(crate) fn of(order: &'order CommandType) -> Self {
        use CommandType::*;
        match order {
            Move { .. }
            | MoveTo { .. }
            | DoSalvage { .. }
            | AttackMoveTo { .. }
            | ForceMoveTo { .. }
            | AddWaypoint { .. }
            | ForceAttackObject { .. }
            | ForceAttackGround { .. }
            | AttackPosition { .. }
            | Guard { .. }
            | Patrol
            | Scatter
            | TightenToPosition { .. }
            | AttackTeam { .. }
            | FollowWaypointPath { .. }
            | AttackFollowWaypointPath { .. }
            | Enter { .. }
            | Exit
            | Evacuate
            | MoveToAndEvacuate { .. }
            | ClearMines
            | CombatDrop { .. }
            | ReturnToBase
            | GetRepaired { .. }
            | GetHealed { .. }
            | AttackArea { .. }
            | Deploy
            | GoProne
            | Surrender { .. } => Self::LeaveSupply,

            Stop
            | Gather { .. }
            | DoWeapon { .. }
            | ReturnSupplies
            | Dock { .. }
            | DemoTertiarySuicide
            | ExecuteRailedTransport => Self::CancelWork,

            HackInternet => Self::HackInternet,
            HackerDisableBuilding { target_id } => Self::HackerDisable(*target_id),
            CaptureBuilding { target_id } => Self::Capture(*target_id),
            Hijack { target_id } => Self::Approach(PendingSpecialAbility::Hijack {
                target_id: *target_id,
            }),
            Sabotage { target_id } => Self::Approach(PendingSpecialAbility::Sabotage {
                target_id: *target_id,
            }),
            ConvertToCarbomb { target_id } => Self::Approach(PendingSpecialAbility::CarBomb {
                target_id: *target_id,
            }),
            SnipeVehicle { target_id } => Self::Approach(PendingSpecialAbility::SnipeVehicle {
                target_id: *target_id,
            }),
            PlantTimedDemoCharge { target_id } => {
                Self::Approach(PendingSpecialAbility::PlantTimedDemoCharge {
                    target_id: *target_id,
                })
            }
            PlantRemoteDemoCharge { target_id } => {
                Self::Approach(PendingSpecialAbility::PlantRemoteDemoCharge {
                    target_id: *target_id,
                })
            }
            StealCashHack { target_id } => Self::Approach(PendingSpecialAbility::StealCashHack {
                target_id: *target_id,
            }),
            DisableVehicleHack { target_id } => {
                Self::Approach(PendingSpecialAbility::DisableVehicleHack {
                    target_id: *target_id,
                })
            }
            DisguiseAsVehicle { target_id } => {
                Self::Approach(PendingSpecialAbility::DisguiseAsVehicle {
                    target_id: *target_id,
                })
            }
            PlantBoobyTrap { target_id } => Self::Approach(PendingSpecialAbility::PlantBoobyTrap {
                target_id: *target_id,
            }),

            Repair { .. } | ResumeConstruction { .. } => Self::Reassign,

            Attack { target_id } | AttackObject { target_id } => Self::AttackObject(*target_id),
            Build { .. }
            | DozerConstruct { .. }
            | DozerConstructLine { .. }
            | DozerConstructLineFacing { .. }
            | DozerCancelConstruct { .. } => Self::OnAdmission,

            DoSpecialPower { power_type, target }
            | DoSpecialPowerWithMetadata {
                power_type, target, ..
            } => {
                if let PowerTarget::Object(id) = target
                    && special_power_orders_unit(power_type)
                {
                    Self::UnitPower(power_type, *id)
                } else {
                    Self::Preserve
                }
            }

            CreateSelectedGroup { .. }
            | CreateSelectedGroupNoSound { .. }
            | DestroySelectedGroup { .. }
            | RemoveFromSelectedGroup { .. }
            | CreateTeamSlot { .. }
            | SelectTeamSlot { .. }
            | AddTeamSlot { .. }
            | AttitudeSleep
            | AttitudePassive
            | AttitudeNormal
            | AttitudeAggressive
            | SetWeaponSetFlag { .. }
            | SetMineClearingDetail { .. }
            | SetWeaponLock { .. }
            | ReleaseWeaponLock { .. }
            | SetEmoticon { .. }
            | SetRallyPoint { .. }
            | PurchaseScience { .. }
            | QueueUpgrade { .. }
            | CancelUpgrade { .. }
            | Sell { .. }
            | QueueUnitCreate { .. }
            | CancelUnitCreate { .. }
            | PromoteQueuedUnit { .. }
            | CancelProductionAtIndex { .. }
            | SetProductionPaused { .. }
            | DetonateRemoteDemoCharges
            | SwitchWeapons { .. }
            | ToggleOvercharge
            | CreateFormation
            | Cheer
            | PlaceBeacon { .. }
            | RemoveBeacon
            | SetBeaconText { .. }
            | EnableRetaliationMode { .. }
            | SelfDestruct { .. }
            | ViewLastRadarEvent
            | ViewRadarAt { .. }
            | ViewCommandCenter
            | OverrideSpecialPowerDestination { .. }
            | DoCommandButton { .. }
            | DoCommandButtonAtPosition { .. }
            | DoCommandButtonAtObject { .. }
            | DoCommandButtonUsingWaypoints { .. }
            | Invalid => Self::Preserve,
        }
    }
}

/// A global strike or a power redirected from the sidebar can be used while
/// unrelated actors are selected. Only a unit action replaces their orders.
pub(super) fn special_power_orders_unit(power: &SpecialPowerType) -> bool {
    use crate::game_logic::CapturePowerKind;
    use SpecialPowerType::*;
    CapturePowerKind::from_special_power_type(power) != CapturePowerKind::None
        || matches!(
            power,
            DisguiseAsVehiclePower
                | BlackLotusStealCash
                | BlackLotusDisableVehicle
                | HackerDisableBuilding
                | MicrowaveDisableBuilding
                | TankHunterTnt
                | DemoRebelTimedCharges
                | DemoKellTimedCharges
                | DemoKellStickyCharges
                | DemoKellRemoteCharges
                | BattleBusDemoTrapRollout
                | BurtonTimedCharges
                | BurtonRemoteCharges
                | MissileDefenderLaserGuided
                | LaserGuidedHowitzer
        )
}
