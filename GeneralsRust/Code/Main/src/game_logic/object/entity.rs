use super::*;
use super::{dozer_tasks, runtime_attachment};

include!("entity_parts.rs");

/// A live simulation actor. Flat serde names are for JSON interchange.
/// Binary saves use explicit ObjectSnapshot records and their continuations.
#[derive(Debug, Clone)]
pub struct Object {
    /// Base Thing functionality
    // All pose mutation runs through Object operations; readers receive an immutable view.
    pub(super) thing: Thing,
    /// Authoritative flags updated by construction, script and command execution.
    pub(crate) core: generals_sim::object::ObjectCore,
    /// Unique identifier
    pub id: ObjectId,
    /// Team ownership
    pub team: Team,
    pub life: ActorLifecycle,
    /// Controlling player.  `team` is faction/template identity and is not a
    /// unique owner in same-faction skirmishes.
    pub owner_player_id: Option<u32>,
    pub identity: ActorIdentity,
    /// Object status
    pub status: ObjectStatus,
    /// C++ ModelConditionFlags residual bits (ALLOW_SURRENDER-off index layout).
    pub model_condition_bits: u128,
    pub work: ActorWork,
    pub transit: ActorTransport,
    pub motion: ActorMotion,
    /// Health, subdual and damage thresholds have a single owner.
    pub active_body_ledger: generals_sim::object::active_body::ActiveBodyLedger,
    /// Movement system
    pub movement: Movement,
    pub veterancy: ActorVeterancy,
    pub armament: ActorArmament,
    pub targeting: TargetOrders,
    /// Canonical retained AI state belongs to this admitted Object.
    pub(crate) unit_ai_runtime: generals_sim::object::ai::UnitAiState,
    pub display: ActorDisplay,
    pub abilities: ActorAbilities,
    pub aircraft: ActorAircraft,
    /// Immutable attachment identity, equivalent to original m_partitionData's
    /// owner. No ambient selection or mutable state is reachable through it.
    pub(crate) partition_namespace: runtime_attachment::RuntimeAttachment<()>,
    pub effects: ActorEffects,
    pub sensors: ActorSensors,
    pub turrets: ActorTurrets,
    pub condition: ActorCondition,
    /// C++ `RiderChangeContain` active rider binding and scuttle state.
    /// This named component keeps its 128-bit model mask out of Serde's
    /// flattened map buffer, which cannot deserialize u128 values.
    pub rider_change: Rare<generals_sim::rider_change::RiderChangeState>,
    pub orders: OrderPolicy,
    pub squad: GroupMembership,
}

impl Object {
    /// True when this ground unit is completely idle and may enter the resting
    /// set after a simulation tick. Delegates subsystem checks to each owning
    /// component while keeping template, KindOf, health, heat, and
    /// `contained_unit_ids()` gates here.
    pub(crate) fn can_settle_at_rest(&self, frame: u32) -> bool {
        if !(self.is_kind_of(KindOf::Infantry) || self.is_kind_of(KindOf::Vehicle))
            || self.is_kind_of(KindOf::Aircraft)
            || self.is_kind_of(KindOf::Drone)
            || self.is_kind_of(KindOf::Structure)
            || self.is_kind_of(KindOf::Immobile)
            || self.is_kind_of(KindOf::FSInternetCenter)
            || self.is_kind_of(KindOf::DemoTrap)
            || self.is_kind_of(KindOf::Mine)
            || self.status.prevents_sleep()
            || self.unit_ai_runtime.prevents_sleep()
            || self.targeting.prevents_sleep()
            || self.orders.prevents_sleep()
            || self.squad.prevents_sleep()
            || self.motion.prevents_sleep(
                self.get_position().y,
                self.movement.velocity.length_squared(),
            )
            || self.transit.prevents_sleep()
            || !self.contained_unit_ids().is_empty()
            || self.effects.prevents_sleep()
            || self.sensors.prevents_sleep()
            || self.has_portable_overlord_addon()
            || self.has_pending_passenger_orders()
            || self.plays(crate::game_logic::Role::SpyVision)
            || self.can_repair()
            || self.can_construct()
            || self.has_guard_quick_exit_overlay()
            || !self.is_alive()
            || self.active_body_ledger.health.current != self.active_body_ledger.health.maximum
            || self.emits_surface_heat()
            || self
                .thing()
                .template
                .vision
                .radar_upgrade_rules
                .as_ref()
                .is_some_and(|r| !r.is_empty())
            || self
                .thing()
                .template
                .destruction
                .pilot_find_vehicle
                .is_some()
            || self.condition.prevents_sleep()
            || self.abilities.prevents_sleep()
            || self.life.prevents_sleep()
            || self.turrets.prevents_sleep()
            || self.armament.prevents_sleep(frame)
            || self.display.prevents_sleep(frame)
        {
            return false;
        }
        true
    }
}

include!("entity_archive.rs");
