//! Groups of own units that one shortcut selects or steps through.

use super::{PresentationFrame, PresentationVeterancy, RenderableObject};
use crate::game_logic::{KindOf, ObjectId};
use generals_sim::object::ai::AIState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitGroup {
    Attacking,
    BusyProducers,
    Collectors,
    Combat,
    Constructing,
    DamagedStructures,
    DamagedUnits,
    DockedAircraft,
    Garrisoned,
    Gathering,
    Guarding,
    IdleCollectors,
    IdleCombat,
    Moving,
    OccupiedTransports,
    Patrolling,
    ReadyPowers,
    Repairing,
    Stealthed,
    Structures,
    Veterans,
}

impl UnitGroup {
    /// Whether an own, selectable object belongs to this group.
    pub fn contains(self, unit: &RenderableObject) -> bool {
        let state = AIState::from_ordinal(unit.orders.ai_state_ordinal);
        match self {
            Self::Attacking => {
                !unit.is_structure
                    && (unit.weapon.attacking
                        || unit.orders.attack_target.is_some()
                        || unit.weapon.is_firing_weapon
                        || unit.weapon.is_aiming_weapon)
            }
            Self::BusyProducers => unit.is_structure && !unit.production.queue.is_empty(),
            Self::Collectors => {
                !unit.is_structure && (unit.has_kind(KindOf::Harvester) || Self::Gathering.contains(unit))
            }
            Self::Combat => {
                unit.is_mobile
                    && (unit.weapon.present || unit.weapon.set.has_secondary_weapon || unit.weapon.armed)
                    && !unit.construction.under_construction
                    && !unit.disables.unmanned
                    && unit.position.is_finite()
                    && !unit.ignores_select_all()
                    && !unit.has_kind(KindOf::Projectile)
            }
            Self::Constructing => {
                !unit.is_structure
                    && (state == AIState::Constructing || unit.construction.dozer_build_target.is_some())
            }
            Self::DamagedStructures => {
                unit.is_structure && !unit.construction.under_construction && is_damaged(unit)
            }
            Self::DamagedUnits => unit.is_mobile && !unit.is_structure && is_damaged(unit),
            Self::DockedAircraft => unit.is_aircraft() && state == AIState::Docked,
            Self::Garrisoned => unit.is_structure && !unit.occupants.garrisoned_units.is_empty(),
            Self::Gathering => matches!(state, AIState::Gathering | AIState::ReturningResources),
            Self::Guarding => {
                has_guard_order(unit)
                    || matches!(
                        state,
                        AIState::GuardingArea | AIState::GuardingObject | AIState::GuardRetaliating
                    )
            }
            Self::IdleCollectors => {
                Self::Collectors.contains(unit)
                    && !unit.construction.is_dozer_task_pending
                    && is_idle(unit)
            }
            Self::IdleCombat => {
                Self::Combat.contains(unit)
                    && !unit.motion.parachuting
                    && !unit.weapon.attacking
                    && is_idle(unit)
            }
            Self::Moving => {
                !unit.is_structure
                    && (unit.motion.moving
                        || unit.orders.move_destination.is_some()
                        // A resting unit retains the last path it followed.
                        || unit.motion.velocity.length_squared() > 1e-6)
            }
            Self::OccupiedTransports => {
                !unit.is_structure && unit.occupants.occupant_count > 0 && unit.is_transport()
            }
            Self::Patrolling => state == AIState::Patrolling,
            Self::ReadyPowers => {
                unit.is_structure
                    && unit.special_power.ready
                    && !unit.disables.disabled
                    && !unit.construction.under_construction
            }
            Self::Repairing => matches!(state, AIState::Repairing | AIState::SeekingRepair),
            Self::Stealthed => unit.stealth.effectively_stealthed,
            Self::Structures => unit.is_structure,
            Self::Veterans => {
                !unit.is_structure && unit.experience.veterancy != PresentationVeterancy::Rookie
            }
        }
    }

    /// What the player reads when the group is empty.
    pub fn none_found(self) -> &'static str {
        match self {
            Self::Attacking => "No units attacking.",
            Self::BusyProducers => "No buildings with queued production.",
            Self::Collectors => "No supply collectors.",
            Self::Combat => "No combat units.",
            Self::Constructing => "No builders constructing.",
            Self::DamagedStructures => "No damaged structures.",
            Self::DamagedUnits => "No damaged units.",
            Self::DockedAircraft => "No docked aircraft.",
            Self::Garrisoned => "No garrisoned structures.",
            Self::Gathering => "No units gathering supplies.",
            Self::Guarding => "No units guarding.",
            Self::IdleCollectors => "No idle supply collectors.",
            Self::IdleCombat => "No idle combat units.",
            Self::Moving => "No units moving.",
            Self::OccupiedTransports => "No occupied transports.",
            Self::Patrolling => "No units patrolling.",
            Self::ReadyPowers => "No structures with a ready special power.",
            Self::Repairing => "No units repairing or seeking repairs.",
            Self::Stealthed => "No stealthed units.",
            Self::Structures => "No selectable structures.",
            Self::Veterans => "No veteran units.",
        }
    }
}

fn is_damaged(unit: &RenderableObject) -> bool {
    unit.health_max > 0.0 && unit.health_current + 1e-3 < unit.health_max
}

fn has_guard_order(unit: &RenderableObject) -> bool {
    unit.orders.guard_target.is_some() || unit.orders.guard_position.is_some()
}

/// An assigned guard or a unit waiting for its path can be standing still. Neither is idle.
fn is_idle(unit: &RenderableObject) -> bool {
    unit.orders.ai_state_ordinal == AIState::Idle.to_ordinal()
        && !unit.disables.disabled
        && !unit.motion.moving
        && unit.orders.move_destination.is_none()
        && unit.orders.attack_target.is_none()
        && !has_guard_order(unit)
}

impl RenderableObject {
    /// Whether "select all" passes over this object (C++ CommandXlat SELECT_ALL).
    pub fn ignores_select_all(&self) -> bool {
        self.is_structure
            || [KindOf::Dozer, KindOf::Harvester, KindOf::IgnoresSelectAll, KindOf::Structure]
                .into_iter()
                .any(|kind| self.has_kind(kind))
    }

    fn is_aircraft(&self) -> bool {
        self.commands.object_type == super::PresentationObjectType::Aircraft || self.orders.airborne_target
    }

    fn is_transport(&self) -> bool {
        let transport = &self.transport;
        transport.max_transport > 0
            || transport.is_humvee_transport
            || transport.is_troop_crawler_transport
            || transport.is_combat_chinook_transport
            || transport.is_helix_transport
            || transport.is_battle_bus_transport
            || transport.is_technical_transport
            || transport.is_combat_cycle_transport
    }
}

impl PresentationFrame {
    fn own_selectable_objects(&self) -> impl Iterator<Item = &RenderableObject> {
        self.objects.iter().filter(|unit| {
            self.is_owned_by_local(unit) && !unit.destroyed && unit.is_selectable()
        })
    }

    /// The local player's selectable objects in ID order. Ownership decides, not the faction: two
    /// players can share one. An imported frame may hold several rows for one object.
    pub fn own_selectable_ids(&self, mut accept: impl FnMut(&RenderableObject) -> bool) -> Vec<ObjectId> {
        let mut ids: Vec<_> =
            self.own_selectable_objects().filter(|unit| accept(unit)).map(|unit| unit.id).collect();
        ids.sort_unstable_by_key(|id| id.0);
        ids.dedup();
        ids
    }

    pub fn group_ids(&self, group: UnitGroup) -> Vec<ObjectId> {
        self.own_selectable_ids(|unit| group.contains(unit))
    }

    pub(crate) fn first_selectable_local_mobile(&self) -> Option<ObjectId> {
        self.own_selectable_objects().filter(|unit| unit.is_mobile).map(|unit| unit.id).min_by_key(|id| id.0)
    }
}
