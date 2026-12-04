//! Typed continuations captured from one world and validated before restore.

use super::ability_hijack_persist::AbilityHijackRecordSnapshot;
use generals_sim::angry_mob::AngryMobRecordSnapshot;
use super::auto_deposit_persist::AutoDepositRecordSnapshot;
use super::battle_plan_persist::BattlePlanRecordSnapshot;
use super::booby_trap_persist::BoobyTrapRecordSnapshot;
use super::body_kind_persist::BodyKindRecordSnapshot;
use super::carpet_bomb_persist::CarpetBombRecordSnapshot;
use super::chinook_ai_persist::ChinookAiRecordSnapshot;
use super::combat_projectile_persist::CombatContinuationSnapshot;
use super::cleanup_hazard_persist::CleanupHazardRecordSnapshot;
use super::deliver_payload_persist::DeliverPayloadRecordSnapshot;
use super::dock_queue_persist::DockQueueRecordSnapshot;
use super::dynamic_shroud_persist::DynamicShroudRegistrySnapshot;
use super::firewall_persist::FireWallRecordSnapshot;
use super::garrison_firepoint_persist::GarrisonFirepointRecordSnapshot;
use super::geometry_shape_persist::GeometryShapeRecordSnapshot;
use super::gps_scrambler_persist::GpsScramblerRecordSnapshot;
use super::hacker_income_persist::HackerIncomeRecordSnapshot;
use super::helix_napalm_persist::HelixNapalmRecordSnapshot;
use super::hotkey_squad_persist::HotkeySquadRecordSnapshot;
use super::inferno_fire_persist::InfernoFireRecordSnapshot;
use super::jet_ai_persist::JetAiRecordSnapshot;
use generals_sim::money_crate::MoneyCrateRegistrySnapshot;
use super::module_runtime_persist::ModuleRuntimeRecordSnapshot;
use super::score_keeper_persist::ScoreKeeperRecordSnapshot;
use super::object_module_xfer_persist::ObjectModuleXferRecordSnapshot;
use super::object_xfer_persist::ObjectXferRecordSnapshot;
use super::ai_team_persist::AiTeamRecordSnapshot;
use super::bridge_behavior_persist::BridgeBehaviorRecordSnapshot;
use super::native_lifecycle_persist::NativeLifecycleRecordSnapshot;
use super::native_die_persist::NativeDieRecordSnapshot;
use super::neutron_slow_death_persist::NeutronSlowDeathRecordSnapshot;
use super::object_layer_persist::ObjectLayerRecordSnapshot;
use super::original_disabled_persist::OriginalDisabledSnapshot;
use super::partition_continuation_persist::PartitionContinuationRecordSnapshot;
use super::point_defense_persist::PointDefenseRecordSnapshot;
use super::power_plant_rods_persist::PowerPlantRodsRecordSnapshot;
use super::production_door_persist::ProductionDoorRecordSnapshot;
use super::projectile_stream_persist::ProjectileStreamRecordSnapshot;
use super::rebuild_hole_persist::RebuildHoleRecordSnapshot;
use super::repair_dock_persist::RepairDockRecordSnapshot;
use super::special_power_cooldown_persist::{PlayerGeneralNameSnapshot, SpecialPowerCooldownRecordSnapshot};
use super::stealth_detector_persist::StealthDetectorRecordSnapshot;
use super::stealth_grant_persist::StealthGrantRecordSnapshot;
use super::subdual_persist::SubdualRecordSnapshot;
use super::supply_drop_persist::SupplyDropZoneRegistrySnapshot;
use super::transport_exit_persist::TransportExitRecordSnapshot;
use super::warehouse_crippling_persist::WarehouseCripplingRecordSnapshot;
use super::weapon_leech_persist::WeaponLeechRecordSnapshot;
use super::weapon_set_persist::WeaponSetRecordSnapshot;
use crate::game_logic::ObjectId;
use crate::save_load::SaveLoadResult;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleRecordSnapshots {
    /// Live projectile flights and pending combat effects.
    #[serde(default)]
    pub combat_projectile: Option<CombatContinuationSnapshot>,
    #[serde(default)]
    pub partition_continuation: Option<PartitionContinuationRecordSnapshot>,
    /// Mutable shape and exact extents for each saved Object.
    #[serde(default)]
    pub geometry_shapes: Option<Vec<GeometryShapeRecordSnapshot>>,
    /// Body module class for each saved Object.
    #[serde(default)]
    pub body_kinds: Option<Vec<BodyKindRecordSnapshot>>,
    /// Native lifecycle continuation and transport payload latches.
    #[serde(default)]
    pub native_lifecycle: Option<NativeLifecycleRecordSnapshot>,
    #[serde(default)]
    pub original_disabled: Option<OriginalDisabledSnapshot>,
    /// Runtime RepairDock cache and authored duration.
    #[serde(default)]
    pub repair_dock: Option<Vec<RepairDockRecordSnapshot>>,
    /// Explicit global Object admission order.
    #[serde(default)]
    pub object_order: Option<Vec<ObjectId>>,
    /// Current pathing layers for non-ground Objects.
    #[serde(default)]
    pub object_layers: Option<Vec<ObjectLayerRecordSnapshot>>,
    /// Native Die receipts, SlowDeath flight, and pending physical removals.
    #[serde(default)]
    pub native_die: NativeDieRecordSnapshot,
    #[serde(default)]
    pub special_power_cooldowns: Option<SpecialPowerCooldownRecordSnapshot>,
    #[serde(default)]
    pub player_general_names: Option<Vec<PlayerGeneralNameSnapshot>>,
    #[serde(default)]
    pub battle_plans: Option<BattlePlanRecordSnapshot>,
    #[serde(default)]
    pub subdual: Option<Vec<SubdualRecordSnapshot>>,
    #[serde(default)]
    pub hotkey_squads: Option<HotkeySquadRecordSnapshot>,
    #[serde(default)]
    pub booby_traps: Option<BoobyTrapRecordSnapshot>,
    #[serde(default)]
    pub carpet_bomb: Option<CarpetBombRecordSnapshot>,
    #[serde(default)]
    pub production_doors: Option<Vec<ProductionDoorRecordSnapshot>>,
    #[serde(default)]
    pub rebuild_holes: Option<Vec<RebuildHoleRecordSnapshot>>,
    #[serde(default)]
    pub weapon_sets: Option<WeaponSetRecordSnapshot>,
    #[serde(default)]
    pub ability_hijack: Option<AbilityHijackRecordSnapshot>,
    /// AI orders, waypoint identities, and pathing continuation.
    #[serde(default)]
    pub ai_teams: Option<AiTeamRecordSnapshot>,
    #[serde(default)]
    pub dock_queues: Option<DockQueueRecordSnapshot>,
    #[serde(default)]
    pub module_runtimes: Option<ModuleRuntimeRecordSnapshot>,
    #[serde(default)]
    pub deliver_payloads: Option<DeliverPayloadRecordSnapshot>,
    /// `OXFR` record body (tag and positional ordering removed).
    #[serde(default)]
    pub object_module_xfer: ObjectModuleXferRecordSnapshot,
    #[serde(default)]
    pub auto_deposits: Option<AutoDepositRecordSnapshot>,
    #[serde(default)]
    pub supply_drops: Option<SupplyDropZoneRegistrySnapshot>,
    #[serde(default)]
    pub jet_ai: Option<JetAiRecordSnapshot>,
    #[serde(default)]
    pub chinook_ai: Option<ChinookAiRecordSnapshot>,
    #[serde(default)]
    pub hacker_income: Option<HackerIncomeRecordSnapshot>,
    #[serde(default)]
    pub warehouse_crippling: Option<Vec<WarehouseCripplingRecordSnapshot>>,
    #[serde(default)]
    pub helix_napalm: Option<HelixNapalmRecordSnapshot>,
    #[serde(default)]
    pub money_crates: Option<MoneyCrateRegistrySnapshot>,
    #[serde(default)]
    pub gps_scrambler: Option<GpsScramblerRecordSnapshot>,
    #[serde(default)]
    pub dynamic_shroud: Option<DynamicShroudRegistrySnapshot>,
    #[serde(default)]
    pub angry_mob: Option<AngryMobRecordSnapshot>,
    #[serde(default)]
    pub mob_members: Vec<super::mob_member_persist::MobMemberRecord>,
    #[serde(default)]
    pub power_plant_rods: Option<Vec<PowerPlantRodsRecordSnapshot>>,
    #[serde(default)]
    pub cleanup_hazard: Option<Vec<CleanupHazardRecordSnapshot>>,
    #[serde(default)]
    pub point_defense: Option<Vec<PointDefenseRecordSnapshot>>,
    #[serde(default)]
    pub projectile_streams: Option<Vec<ProjectileStreamRecordSnapshot>>,
    #[serde(default)]
    pub transport_exit: Option<Vec<TransportExitRecordSnapshot>>,
    #[serde(default)]
    pub bridge_behavior: Option<BridgeBehaviorRecordSnapshot>,
    /// `OXOB` record body (tag and positional ordering removed).
    #[serde(default)]
    pub object_xfer: Option<ObjectXferRecordSnapshot>,
    #[serde(default)]
    pub inferno_fire: Option<InfernoFireRecordSnapshot>,
    #[serde(default)]
    pub firewall: Option<FireWallRecordSnapshot>,
    #[serde(default)]
    pub neutron_slow_death: Option<NeutronSlowDeathRecordSnapshot>,
    #[serde(default)]
    pub stealth_grant: Option<Vec<StealthGrantRecordSnapshot>>,
    #[serde(default)]
    pub weapon_leech: Option<Vec<WeaponLeechRecordSnapshot>>,
    #[serde(default)]
    pub score_keeper: Option<ScoreKeeperRecordSnapshot>,
    #[serde(default)]
    pub garrison_firepoint: Option<Vec<GarrisonFirepointRecordSnapshot>>,
    #[serde(default)]
    pub stealth_detector: Option<Vec<StealthDetectorRecordSnapshot>>,
}

impl LifecycleRecordSnapshots {
    /// Validate each world continuation before creating a receiving world.
    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        if let Some(rows) = &self.body_kinds {
            super::body_kind_persist::validate_typed_payload(rows)?;
        }
        if let Some(rows) = &self.object_order {
            super::object_order_persist::validate_typed_payload(rows)?;
        }
        if let Some(rows) = &self.object_layers {
            super::object_layer_persist::validate_typed_payload(rows)?;
        }
        if let Some(rows) = &self.geometry_shapes {
            super::geometry_shape_persist::validate_typed_payload(rows)?;
        }
        if let Some(rows) = &self.repair_dock {
            super::repair_dock_persist::validate_typed_payload(rows)?;
        }
        if let Some(rows) = &self.transport_exit {
            super::transport_exit_persist::validate_typed_payload(rows)?;
        }
        if let Some(rows) = &self.rebuild_holes {
            super::rebuild_hole_persist::validate_typed_payload(rows)?;
        }
        if let Some(rows) = &self.power_plant_rods {
            super::power_plant_rods_persist::validate_typed_payload(rows)?;
        }
        if let Some(rows) = &self.warehouse_crippling {
            super::warehouse_crippling_persist::validate_typed_payload(rows)?;
        }
        if let Some(rows) = &self.cleanup_hazard {
            super::cleanup_hazard_persist::validate_typed_payload(rows)?;
        }
        if let Some(rows) = &self.subdual {
            super::subdual_persist::validate_typed_payload(rows)?;
        }
        super::object_module_xfer_persist::validate_typed_payload(&self.object_module_xfer)?;
        if let Some(record) = &self.object_xfer {
            super::object_xfer_persist::validate_typed_payload(record)?;
        }
        super::native_die_persist::validate_typed_payload(&self.native_die)?;
        if let Some(record) = &self.ai_teams {
            super::ai_team_persist::validate_typed_payload(record)?;
        }
        if let Some(row) = &self.auto_deposits {
            super::auto_deposit_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.stealth_detector {
            super::stealth_detector_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.helix_napalm {
            super::helix_napalm_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.garrison_firepoint {
            super::garrison_firepoint_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.money_crates {
            super::money_crate_persist::validate_typed_payload(row)?;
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
        if let Some(row) = &self.production_doors {
            super::production_door_persist::validate_typed_payload(row)?;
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
        if let Some(row) = &self.point_defense {
            super::point_defense_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.projectile_streams {
            super::projectile_stream_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.ability_hijack {
            super::ability_hijack_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.deliver_payloads {
            super::deliver_payload_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.module_runtimes {
            super::module_runtime_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.score_keeper {
            super::score_keeper_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.booby_traps {
            super::booby_trap_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.weapon_sets {
            super::weapon_set_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.stealth_grant {
            super::stealth_grant_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.weapon_leech {
            super::weapon_leech_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.hotkey_squads {
            super::hotkey_squad_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.carpet_bomb {
            super::carpet_bomb_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.partition_continuation {
            super::partition_continuation_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.original_disabled {
            super::original_disabled_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.bridge_behavior {
            super::bridge_behavior_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.special_power_cooldowns {
            super::special_power_cooldown_persist::validate_typed_payload(row)?;
        }
        if let Some(row) = &self.player_general_names {
            super::special_power_cooldown_persist::validate_player_general_names(row)?;
        }
        if let Some(row) = &self.combat_projectile {
            super::combat_projectile_persist::validate_typed_payload(row)?;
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
        assert!(snapshot.lifecycle_records.combat_projectile.is_some());
        assert_eq!(snapshot.lifecycle_records.object_module_xfer, ObjectModuleXferRecordSnapshot::default());
        let encoded = bincode_legacy::serialize(&snapshot.lifecycle_records).unwrap();
        let decoded: LifecycleRecordSnapshots = bincode_legacy::deserialize(&encoded).unwrap();
        assert_eq!(decoded, snapshot.lifecycle_records);
    }

}
