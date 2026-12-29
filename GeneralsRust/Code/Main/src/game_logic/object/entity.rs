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

include!("entity_archive.rs");
