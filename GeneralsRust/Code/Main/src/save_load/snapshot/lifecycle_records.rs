//! Typed continuations captured from one world and validated before restore.

use generals_sim::angry_mob::AngryMobRecordSnapshot;
use super::auto_deposit_persist::AutoDepositRecordSnapshot;
use super::battle_plan_persist::BattlePlanRecordSnapshot;
use super::booby_trap_persist::BoobyTrapRecordSnapshot;
use super::carpet_bomb_persist::CarpetBombRecordSnapshot;
use super::chinook_ai_persist::ChinookAiRecordSnapshot;
use super::cleanup_hazard_persist::CleanupHazardRecordSnapshot;
use super::deliver_payload_persist::DeliverPayloadRecordSnapshot;
use super::dock_queue_persist::DockQueueRecordSnapshot;
use super::dynamic_shroud_persist::DynamicShroudRegistrySnapshot;
use super::firewall_persist::FireWallRecordSnapshot;
use super::garrison_firepoint_persist::GarrisonFirepointRecordSnapshot;
use super::gps_scrambler_persist::GpsScramblerRecordSnapshot;
use super::hacker_income_persist::HackerIncomeRecordSnapshot;
use super::helix_napalm_persist::HelixNapalmRecordSnapshot;
use super::hotkey_squad_persist::HotkeySquadRecordSnapshot;
use super::inferno_fire_persist::InfernoFireRecordSnapshot;
use super::jet_ai_persist::JetAiRecordSnapshot;
use generals_sim::money_crate::MoneyCratePickupHistorySnapshot;
use super::score_keeper_persist::ScoreKeeperRecordSnapshot;
use super::ai_team_persist::AiTeamRecordSnapshot;
use super::bridge_behavior_persist::BridgeBehaviorRecordSnapshot;
use super::neutron_slow_death_persist::NeutronSlowDeathRecordSnapshot;
use super::partition_continuation_persist::PartitionContinuationRecordSnapshot;
use super::projectile_stream_persist::ProjectileStreamRecordSnapshot;
use super::supply_drop_persist::SupplyDropZoneRegistrySnapshot;
use super::warehouse_crippling_persist::WarehouseCripplingRecordSnapshot;
use crate::game_logic::ObjectId;
use crate::save_load::SaveLoadResult;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LifecycleRecordSnapshots {
    /// Partition registrations, pending dirty work, and scalar grid state.
    pub partition_continuation: PartitionContinuationRecordSnapshot,
    /// Global Object order in the saved world, from head to tail.
    pub object_order: Vec<ObjectId>,
    pub battle_plans: Option<BattlePlanRecordSnapshot>,
    pub hotkey_squads: Option<HotkeySquadRecordSnapshot>,
    pub booby_traps: Option<BoobyTrapRecordSnapshot>,
    pub carpet_bomb: Option<CarpetBombRecordSnapshot>,
    /// AI orders, waypoint identities, and pathing continuation.
    pub ai_teams: Option<AiTeamRecordSnapshot>,
    pub dock_queues: Option<DockQueueRecordSnapshot>,
    pub deliver_payloads: Option<DeliverPayloadRecordSnapshot>,
    pub auto_deposits: Option<AutoDepositRecordSnapshot>,
    pub supply_drops: Option<SupplyDropZoneRegistrySnapshot>,
    pub jet_ai: Option<JetAiRecordSnapshot>,
    pub chinook_ai: Option<ChinookAiRecordSnapshot>,
    pub hacker_income: Option<HackerIncomeRecordSnapshot>,
    pub warehouse_crippling: Option<Vec<WarehouseCripplingRecordSnapshot>>,
    pub helix_napalm: Option<HelixNapalmRecordSnapshot>,
    pub money_crate_pickup_history: Option<MoneyCratePickupHistorySnapshot>,
    pub gps_scrambler: Option<GpsScramblerRecordSnapshot>,
    pub dynamic_shroud: Option<DynamicShroudRegistrySnapshot>,
    pub angry_mob: Option<AngryMobRecordSnapshot>,
    pub cleanup_hazard: Option<Vec<CleanupHazardRecordSnapshot>>,
    pub projectile_streams: Option<Vec<ProjectileStreamRecordSnapshot>>,
    pub bridge_behavior: Option<BridgeBehaviorRecordSnapshot>,
    pub inferno_fire: Option<InfernoFireRecordSnapshot>,
    pub firewall: Option<FireWallRecordSnapshot>,
    pub neutron_slow_death: Option<NeutronSlowDeathRecordSnapshot>,
    pub score_keeper: Option<ScoreKeeperRecordSnapshot>,
    pub garrison_firepoint: Option<Vec<GarrisonFirepointRecordSnapshot>>,
}

impl LifecycleRecordSnapshots {
    /// Validate each world continuation before creating a receiving world.
    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        if let Some(rows) = &self.warehouse_crippling {
            super::warehouse_crippling_persist::validate_typed_payload(rows)?;
        }
        if let Some(rows) = &self.cleanup_hazard {
            super::cleanup_hazard_persist::validate_typed_payload(rows)?;
        }
        if let Some(record) = &self.ai_teams {
            super::ai_team_persist::validate_typed_payload(record)?;
        }
        if let Some(row) = &self.auto_deposits {
            super::auto_deposit_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.helix_napalm {
            super::helix_napalm_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.garrison_firepoint {
            super::garrison_firepoint_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.money_crate_pickup_history {
            super::money_crate_persist::validate_pickup_history(row)?;
        }
        if let Some(row) = &self.angry_mob {
            super::angry_mob_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.dynamic_shroud {
            super::dynamic_shroud_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.inferno_fire {
            super::inferno_fire_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.firewall {
            super::firewall_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.neutron_slow_death {
            super::neutron_slow_death_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.hacker_income {
            super::hacker_income_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.gps_scrambler {
            super::gps_scrambler_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.supply_drops {
            super::supply_drop_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.battle_plans {
            super::battle_plan_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.dock_queues {
            super::dock_queue_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.jet_ai {
            super::jet_ai_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.chinook_ai {
            super::chinook_ai_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.projectile_streams {
            super::projectile_stream_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.deliver_payloads {
            super::deliver_payload_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.score_keeper {
            super::score_keeper_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.booby_traps {
            super::booby_trap_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.hotkey_squads {
            super::hotkey_squad_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.carpet_bomb {
            super::carpet_bomb_persist::validate_typed_payload(row)?;
        }
        super::partition_continuation_persist::validate_typed_payload(&self.partition_continuation)?;
        if let Some(row) = &self.bridge_behavior {
            super::bridge_behavior_persist::validate_typed_payload(row)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_records_round_trip() {
        let snapshot = crate::save_load::snapshot::WorldSnapshot::default();
        let encoded = generals_save::codec::encode(&snapshot.lifecycle_records).unwrap();
        let decoded: LifecycleRecordSnapshots = generals_save::codec::decode_exact(&encoded).unwrap();
        assert_eq!(decoded, snapshot.lifecycle_records);
    }

}
