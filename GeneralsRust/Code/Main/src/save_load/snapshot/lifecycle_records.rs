//! Typed lifecycle record fields plus the legacy tagged-record byte index.
//!
//! Schema 61 stores every prefix record as a named serde field. Schema 68
//! stores each field as an explicit module version plus typed payload-framing
//! state instead of the former uniform opaque byte body. Schema 69 begins
//! semantic payload promotion with BDKD Body-kind rows; schema 70 adds
//! OLYR Object-layer, GMSH geometry and RDCK repair-cache rows; schema 71 adds
//! TXEB transport-exit and WLCH weapon-leech rows; schema 72 adds WHCR
//! warehouse-crippling and CLHA cleanup-hazard rows; schema 73 adds PPRD
//! power-plant rod rows and RHBH rebuild-hole rows; schema 75 adds TRAI
//! turret-aim and STLG stealth-grant rows; schema 76 adds INFR inferno-fire
//! rows; schema 77 adds GPSG GPS-scrambler rows; schema 78 adds AMOB
//! angry-mob rows; schema 79 adds FWAL firewall rows; schema 80 adds FSGM
//! Helix-napalm rows; schema 81 adds CBPD
//! carpet-bomb rows; schema 82 adds NMSD neutron-slow-death rows;
//! schema 83 adds SUBD subdual rows; schema 84 adds OCLT supply-drop rows;
//! schema 85 adds PGNM player-general-name rows; schema 86 adds PDLS
//! point-defense rows; schema 87 adds MCRT money-crate registry state; schema 88
//! adds DSCR dynamic-shroud registry state; schema 89 adds BPPL
//! Strategy Center battle-plan state; schema 90 adds DCKQ dock queue
//! continuation state; schema 91 adds GFPT garrison firepoint rows; schema 92 adds PJST
//! projectile-stream rows; schema 93 adds ADPS AutoDeposit registry state; schema 94
//! adds ODIS original-disabled rows; schema 95 adds JTAI JetAI rows;
//! schema 96 adds CHNK ChinookAI rows; schema 97 adds HKIN hacker-income state.
//! Schema 98 adds CPRJ combat projectiles, schema 99 adds PCOI partition
//! continuation, and schema 100 adds NLFC native lifecycle state. Schema 101
//! adds NDIE native die receipts, schema 102 adds SPCD special-power cooldown
//! tables, and schema 103 adds HSQD hotkey-squad rows. Schema 104 adds
//! BTRY booby-trap rows, schema 105 adds WSFL weapon-set rows, and schema 106
//! adds SABL ability/hijack rows; schema 108 adds MSRT module-runtime rows; schema 109 adds SCKP score-keeper rows; schema 110 adds BRBH bridge-behavior rows; schema 111 adds TMAI AI/team/order/path runtime rows; schema 112 adds OXFR object-module xfer rows; schema 113 adds OXOB object residual xfer rows.
//! Tags, positional
//! ordering, duplicate scanning, redundant payload lengths, and the OXFR end
//! locator are representation details of the legacy byte container and are not
//! part of the typed wire value.

use super::ability_hijack_persist::AbilityHijackRecordSnapshot;
use super::angry_mob_persist::AngryMobRecordSnapshot;
use super::auto_deposit_persist::AutoDepositRecordSnapshot;
use super::battle_plan_persist::BattlePlanRecordSnapshot;
use super::booby_trap_persist::BoobyTrapRecordSnapshot;
use super::body_kind_persist::BodyKindRecordSnapshot;
use super::carpet_bomb_persist::CarpetBombRecordSnapshot;
use super::chinook_ai_persist::ChinookAiRecordSnapshot;
use super::combat_projectile_persist::CombatProjectileRecordSnapshot;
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
use super::money_crate_persist::MoneyCrateRegistrySnapshot;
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
use super::turret_aim_persist::TurretAimRecordSnapshot;
use super::warehouse_crippling_persist::WarehouseCripplingRecordSnapshot;
use super::weapon_leech_persist::WeaponLeechRecordSnapshot;
use super::weapon_set_persist::WeaponSetRecordSnapshot;
use crate::game_logic::ObjectId;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;

/// Module-owned lifecycle record payload storage. Schema 68 removes the
/// uniform opaque `version + length + payload` byte body: the capsule version
/// and framing kind are typed serde state, while the payload itself is stored
/// without its redundant positional length prefix. `LengthPrefixed` is the
/// regular legacy capsule shape; `CountedTables` is the SPCD owner's counted
/// table shape. Both remain opaque pending per-module semantic promotion, but
/// they are validated as the correct per-record representation before restore.
/// Schema-69 `BodyKinds` is the first fully decoded payload family: object IDs
/// and module classes are typed rows rather than bincode-opaque bytes.
/// Schema-70 `ObjectLayers` decodes fixed current-pathing-layer rows,
/// `GeometryShapes` decodes mutable geometry rows, and `RepairDocks` decodes
/// repair continuation cache rows. Schema-71 `TransportExits` decodes
/// transport exit-busy rows, and `WeaponLeeches` decodes weapon range-latch rows.
/// Schema-72 `WarehouseCrippling` decodes warehouse heal-clock rows, and
/// `CleanupHazards` decodes cleanup-area order rows. Schema-73
/// `PowerPlantRods` decodes power-plant rod rows, and `RebuildHoles` decodes
/// rebuild-hole rows. Schema-75 `TurretAims` decodes turret-aim rows, and
/// `StealthGrants` decodes stealth-grant rows. Schema-76 `InfernoFires`
/// decodes the Inferno fire-zone registry, with exact IEEE bits. Schema-77
/// `GpsScramblers` decodes the GPS-scrambler registry, with exact IEEE bits.
/// Schema-78 `AngryMobs` decodes the Angry Mob combat-cadence registry, with
/// exact IEEE bits. Schema-79 `FireWalls` decodes the FireWall registry,
/// with exact IEEE bits. Schema-80 `HelixNapalm` decodes Helix napalm
/// firestorm zones, with exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LifecycleRecordPayload {
    LengthPrefixed(Vec<u8>),
    CountedTables(Vec<u8>),
    BodyKinds(Vec<BodyKindRecordSnapshot>),
    /// Schema-69 typed global Object admission order, oldest-to-newest as the
    /// owner stored it. Positional framing and byte order are not state.
    ObjectOrder(Vec<ObjectId>),
    /// Schema-70 typed non-ground Object pathing layers. Positional fixed-row
    /// framing and byte order are not state.
    ObjectLayers(Vec<ObjectLayerRecordSnapshot>),
    /// Schema-70 typed mutable Object geometry. Positional bincode framing and
    /// byte order are not state; finite f32 values retain exact IEEE bits.
    GeometryShapes(Vec<GeometryShapeRecordSnapshot>),
    /// Schema-70 typed repair-dock continuation cache. Positional bincode
    /// framing is not state; f32 durations/rates retain exact IEEE bits.
    RepairDocks(Vec<RepairDockRecordSnapshot>),
    /// Schema-71 typed transport exit-busy rows. Positional bincode framing
    /// is not state.
    TransportExits(Vec<TransportExitRecordSnapshot>),
    /// Schema-71 typed weapon leech-range latch rows. Positional bincode framing
    /// is not state.
    WeaponLeeches(Vec<WeaponLeechRecordSnapshot>),
    /// Schema-72 typed warehouse-crippling heal-clock rows. Positional bincode
    /// framing is not state; last-health values retain exact IEEE bits.
    WarehouseCrippling(Vec<WarehouseCripplingRecordSnapshot>),
    /// Schema-72 typed CleanupHazard area-order rows. Positional bincode framing
    /// is not state; location/move-range values retain exact IEEE bits.
    CleanupHazards(Vec<CleanupHazardRecordSnapshot>),
    /// Schema-73 typed PowerPlant rod rows. Positional bincode framing and
    /// byte order are not state.
    PowerPlantRods(Vec<PowerPlantRodsRecordSnapshot>),
    /// Schema-73 typed RebuildHole rows. Positional bincode framing, byte
    /// order, and legacy empty/zero sentinels are not state.
    RebuildHoles(Vec<RebuildHoleRecordSnapshot>),
    /// Schema-74 typed ProductionUpdate door rows. Positional bincode framing
    /// and byte order are not state.
    ProductionDoors(Vec<ProductionDoorRecordSnapshot>),
    /// Schema-74 typed StealthDetector rows; ranges retain exact IEEE bits.
    StealthDetectors(Vec<StealthDetectorRecordSnapshot>),
    /// Schema-75 typed TurretAI rows; angles retain exact IEEE bits.
    TurretAims(Vec<TurretAimRecordSnapshot>),
    /// Schema-75 typed stealth-grant rows; pulse phase values retain exact IEEE bits.
    StealthGrants(Vec<StealthGrantRecordSnapshot>),
    /// Schema-76 typed Inferno fire-zone registry state; positions/radii/damage
    /// values retain exact IEEE bits.
    InfernoFires(InfernoFireRecordSnapshot),
    /// Schema-77 typed GPS-scrambler registry state; locations/radii retain exact
    /// IEEE bits.
    GpsScramblers(GpsScramblerRecordSnapshot),
    /// Schema-78 typed Angry Mob registry state; positions/damage totals retain
    /// exact IEEE bits.
    AngryMobs(AngryMobRecordSnapshot),
    /// Schema-79 typed FireWall registry state; positions/radii/damage retain
    /// exact IEEE bits.
    FireWalls(FireWallRecordSnapshot),
    /// Schema-80 typed Helix napalm registry state; positions/radii/damage retain
    /// exact IEEE bits.
    HelixNapalm(HelixNapalmRecordSnapshot),
    /// Schema-81 typed CarpetBomb registry state; target positions retain exact
    /// IEEE bits.
    CarpetBombDrops(CarpetBombRecordSnapshot),
    /// Schema-82 typed NeutronMissileSlowDeath continuation; positions/scorch/damage
    /// totals retain exact IEEE bits.
    NeutronSlowDeaths(NeutronSlowDeathRecordSnapshot),
    /// Schema-83 typed subdual rows; damage pools retain exact IEEE bits.
    SubdualRows(Vec<SubdualRecordSnapshot>),
    /// Schema-84 typed supply-drop registry state.
    SupplyDropZones(SupplyDropZoneRegistrySnapshot),
    /// Schema-85 typed player general display-name rows.
    PlayerGeneralNames(Vec<PlayerGeneralNameSnapshot>),
    /// Schema-86 typed point-defense module rows.
    PointDefenseRows(Vec<PointDefenseRecordSnapshot>),
    /// Schema-87 typed money/salvage crate registry state; exact IEEE bits.
    MoneyCrates(MoneyCrateRegistrySnapshot),
    /// Schema-88 typed DynamicShroud registry state; exact IEEE bits.
    DynamicShroud(DynamicShroudRegistrySnapshot),
    /// Schema-89 typed Strategy Center battle-plan registry and object bonus rows.
    BattlePlans(BattlePlanRecordSnapshot),
    /// Schema-90 typed dock approach queue and active-docker rows.
    DockQueues(DockQueueRecordSnapshot),
    /// Schema-91 typed garrison firepoint rows; exact IEEE bits.
    GarrisonFirepoints(Vec<GarrisonFirepointRecordSnapshot>),
    /// Schema-92 typed projectile-stream rows; exact IEEE bits.
    ProjectileStreams(Vec<ProjectileStreamRecordSnapshot>),
    /// Schema-93 typed AutoDeposit registry state; exact IEEE bits.
    AutoDeposits(AutoDepositRecordSnapshot),
    /// Schema-94 typed original-disabled rows.
    OriginalDisabled(OriginalDisabledSnapshot),
    /// Schema-95 typed JetAI rows; exact IEEE bits.
    JetAis(JetAiRecordSnapshot),
    /// Schema-96 typed ChinookAI rows; exact IEEE bits.
    ChinookAis(ChinookAiRecordSnapshot),
    /// Schema-97 typed hacker-income registry state; exact IEEE bits.
    HackerIncome(HackerIncomeRecordSnapshot),
    /// Schema-98 typed combat projectile arena, geometry, and missile motion; exact IEEE bits.
    CombatProjectiles(CombatProjectileRecordSnapshot),
    /// Schema-99 typed native partition continuation; scalar stamps retain exact IEEE bits.
    PartitionContinuation(PartitionContinuationRecordSnapshot),
    /// Schema-100 typed native lifecycle continuation; exact IEEE bits.
    NativeLifecycle(NativeLifecycleRecordSnapshot),
    /// Schema-101 typed native die receipts and slow-death continuations; exact IEEE bits.
    NativeDies(NativeDieRecordSnapshot),
    /// Schema-102 typed special-power cooldown counted tables; exact IEEE bits.
    SpecialPowerCooldowns(SpecialPowerCooldownRecordSnapshot),
    /// Schema-103 typed hotkey-squad rows.
    HotkeySquads(HotkeySquadRecordSnapshot),
    /// Schema-104 typed booby-trap registry/status rows; exact IEEE bits.
    BoobyTraps(BoobyTrapRecordSnapshot),
    /// Schema-105 typed weapon-set rows.
    WeaponSets(WeaponSetRecordSnapshot),
    /// Schema-106 typed ability/hijack rows; exact IEEE bits.
    AbilityHijacks(AbilityHijackRecordSnapshot),
    /// Schema-107 typed deliver-payload mission state; exact IEEE bits.
    DeliverPayloads(DeliverPayloadRecordSnapshot),
    /// Schema-108 typed module runtime state; exact IEEE bits.
    ModuleRuntimes(ModuleRuntimeRecordSnapshot),
    /// Schema-109 typed score-keeper rows.
    ScoreKeepers(ScoreKeeperRecordSnapshot),
    /// Schema-110 typed bridge-behavior state; exact IEEE bits.
    BridgeBehavior(BridgeBehaviorRecordSnapshot),
    /// Schema-111 typed TMAI AI/team/order/path runtime state; exact IEEE bits.
    AiTeams(AiTeamRecordSnapshot),
    /// Schema-112 typed OXFR object-module xfer state; exact IEEE bits.
    ObjectModuleXfer(ObjectModuleXferRecordSnapshot),
    /// Schema-113 typed OXOB object residual xfer state; exact IEEE bits.
    ObjectXfer(ObjectXferRecordSnapshot),
}

/// One module-owned lifecycle record. The tag and positional ordering remain
/// named serde identity; the version and payload framing are explicit state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleRecordSnapshot {
    pub version: u32,
    pub payload: LifecycleRecordPayload,
}

impl LifecycleRecordSnapshot {
    pub fn combat_projectiles(
        version: u32,
        payload: CombatProjectileRecordSnapshot,
    ) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::CombatProjectiles(payload),
        }
    }

    pub fn partition_continuation(
        version: u32,
        payload: PartitionContinuationRecordSnapshot,
    ) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::PartitionContinuation(payload),
        }
    }

    pub fn native_lifecycle(version: u32, payload: NativeLifecycleRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::NativeLifecycle(payload),
        }
    }

    pub fn native_dies(version: u32, payload: NativeDieRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::NativeDies(payload),
        }
    }

    pub fn special_power_cooldowns(
        version: u32,
        payload: SpecialPowerCooldownRecordSnapshot,
    ) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::SpecialPowerCooldowns(payload),
        }
    }

    pub fn hotkey_squads(version: u32, payload: HotkeySquadRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::HotkeySquads(payload),
        }
    }

    pub fn booby_traps(version: u32, payload: BoobyTrapRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::BoobyTraps(payload),
        }
    }

    pub fn weapon_sets(version: u32, payload: WeaponSetRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::WeaponSets(payload),
        }
    }

    pub fn ability_hijacks(version: u32, payload: AbilityHijackRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::AbilityHijacks(payload),
        }
    }

    pub fn deliver_payloads(version: u32, payload: DeliverPayloadRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::DeliverPayloads(payload),
        }
    }

    pub fn module_runtimes(version: u32, payload: ModuleRuntimeRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::ModuleRuntimes(payload),
        }
    }

    pub fn score_keepers(version: u32, payload: ScoreKeeperRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::ScoreKeepers(payload),
        }
    }

    pub fn bridge_behavior(version: u32, payload: BridgeBehaviorRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::BridgeBehavior(payload),
        }
    }

    pub fn ai_teams(version: u32, payload: AiTeamRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::AiTeams(payload),
        }
    }

    pub fn object_module_xfer(
        version: u32,
        payload: ObjectModuleXferRecordSnapshot,
    ) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::ObjectModuleXfer(payload),
        }
    }

    pub fn object_xfer(version: u32, payload: ObjectXferRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::ObjectXfer(payload),
        }
    }

    pub fn length_prefixed(version: u32, payload: Vec<u8>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::LengthPrefixed(payload),
        }
    }

    pub fn counted_tables(version: u32, payload: Vec<u8>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::CountedTables(payload),
        }
    }

    pub fn body_kinds(version: u32, payload: Vec<BodyKindRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::BodyKinds(payload),
        }
    }

    pub fn object_order(version: u32, payload: Vec<ObjectId>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::ObjectOrder(payload),
        }
    }

    pub fn object_layers(version: u32, payload: Vec<ObjectLayerRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::ObjectLayers(payload),
        }
    }

    pub fn geometry_shapes(version: u32, payload: Vec<GeometryShapeRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::GeometryShapes(payload),
        }
    }

    pub fn repair_docks(version: u32, payload: Vec<RepairDockRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::RepairDocks(payload),
        }
    }

    pub fn transport_exits(version: u32, payload: Vec<TransportExitRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::TransportExits(payload),
        }
    }

    pub fn weapon_leeches(version: u32, payload: Vec<WeaponLeechRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::WeaponLeeches(payload),
        }
    }

    pub fn warehouse_crippling(
        version: u32,
        payload: Vec<WarehouseCripplingRecordSnapshot>,
    ) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::WarehouseCrippling(payload),
        }
    }

    pub fn cleanup_hazards(version: u32, payload: Vec<CleanupHazardRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::CleanupHazards(payload),
        }
    }

    pub fn power_plant_rods(version: u32, payload: Vec<PowerPlantRodsRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::PowerPlantRods(payload),
        }
    }

    pub fn rebuild_holes(version: u32, payload: Vec<RebuildHoleRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::RebuildHoles(payload),
        }
    }

    pub fn production_doors(version: u32, payload: Vec<ProductionDoorRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::ProductionDoors(payload),
        }
    }

    pub fn stealth_detectors(version: u32, payload: Vec<StealthDetectorRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::StealthDetectors(payload),
        }
    }

    pub fn turret_aims(version: u32, payload: Vec<TurretAimRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::TurretAims(payload),
        }
    }

    pub fn stealth_grants(version: u32, payload: Vec<StealthGrantRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::StealthGrants(payload),
        }
    }

    pub fn inferno_fires(version: u32, payload: InfernoFireRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::InfernoFires(payload),
        }
    }

    pub fn gps_scramblers(version: u32, payload: GpsScramblerRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::GpsScramblers(payload),
        }
    }

    pub fn angry_mobs(version: u32, payload: AngryMobRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::AngryMobs(payload),
        }
    }

    pub fn fire_walls(version: u32, payload: FireWallRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::FireWalls(payload),
        }
    }

    pub fn helix_napalm(version: u32, payload: HelixNapalmRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::HelixNapalm(payload),
        }
    }

    pub fn carpet_bomb_drops(version: u32, payload: CarpetBombRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::CarpetBombDrops(payload),
        }
    }

    pub fn neutron_slow_deaths(version: u32, payload: NeutronSlowDeathRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::NeutronSlowDeaths(payload),
        }
    }

    pub fn subdual_rows(version: u32, payload: Vec<SubdualRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::SubdualRows(payload),
        }
    }

    pub fn supply_drop_zones(version: u32, payload: SupplyDropZoneRegistrySnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::SupplyDropZones(payload),
        }
    }

    pub fn player_general_names(version: u32, payload: Vec<PlayerGeneralNameSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::PlayerGeneralNames(payload),
        }
    }

    pub fn point_defense_rows(version: u32, payload: Vec<PointDefenseRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::PointDefenseRows(payload),
        }
    }

    pub fn money_crates(version: u32, payload: MoneyCrateRegistrySnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::MoneyCrates(payload),
        }
    }

    pub fn dynamic_shroud(version: u32, payload: DynamicShroudRegistrySnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::DynamicShroud(payload),
        }
    }

    pub fn battle_plans(version: u32, payload: BattlePlanRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::BattlePlans(payload),
        }
    }

    pub fn dock_queues(version: u32, payload: DockQueueRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::DockQueues(payload),
        }
    }

    pub fn garrison_firepoints(
        version: u32,
        payload: Vec<GarrisonFirepointRecordSnapshot>,
    ) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::GarrisonFirepoints(payload),
        }
    }

    pub fn projectile_streams(version: u32, payload: Vec<ProjectileStreamRecordSnapshot>) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::ProjectileStreams(payload),
        }
    }

    pub fn auto_deposits(version: u32, payload: AutoDepositRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::AutoDeposits(payload),
        }
    }

    pub fn original_disabled(version: u32, payload: OriginalDisabledSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::OriginalDisabled(payload),
        }
    }

    pub fn jet_ais(version: u32, payload: JetAiRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::JetAis(payload),
        }
    }

    pub fn chinook_ais(version: u32, payload: ChinookAiRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::ChinookAis(payload),
        }
    }

    pub fn hacker_income(version: u32, payload: HackerIncomeRecordSnapshot) -> Self {
        Self {
            version,
            payload: LifecycleRecordPayload::HackerIncome(payload),
        }
    }

    /// Borrow the byte payload of a still-opaque representation. Promoted
    /// semantic variants intentionally have no byte view in typed state.
    pub(super) fn opaque_payload_bytes(&self) -> Option<&[u8]> {
        match &self.payload {
            LifecycleRecordPayload::LengthPrefixed(payload)
            | LifecycleRecordPayload::CountedTables(payload) => Some(payload),
            LifecycleRecordPayload::BodyKinds(_)
            | LifecycleRecordPayload::ObjectOrder(_)
            | LifecycleRecordPayload::ObjectLayers(_)
            | LifecycleRecordPayload::GeometryShapes(_)
            | LifecycleRecordPayload::RepairDocks(_)
            | LifecycleRecordPayload::TransportExits(_)
            | LifecycleRecordPayload::WeaponLeeches(_)
            | LifecycleRecordPayload::WarehouseCrippling(_)
            | LifecycleRecordPayload::CleanupHazards(_)
            | LifecycleRecordPayload::PowerPlantRods(_)
            | LifecycleRecordPayload::RebuildHoles(_)
            | LifecycleRecordPayload::ProductionDoors(_)
            | LifecycleRecordPayload::StealthDetectors(_)
            | LifecycleRecordPayload::TurretAims(_)
            | LifecycleRecordPayload::StealthGrants(_)
            | LifecycleRecordPayload::InfernoFires(_)
            | LifecycleRecordPayload::GpsScramblers(_)
            | LifecycleRecordPayload::AngryMobs(_)
            | LifecycleRecordPayload::FireWalls(_)
            | LifecycleRecordPayload::HelixNapalm(_)
            | LifecycleRecordPayload::CarpetBombDrops(_)
            | LifecycleRecordPayload::NeutronSlowDeaths(_)
            | LifecycleRecordPayload::SubdualRows(_)
            | LifecycleRecordPayload::SupplyDropZones(_)
            | LifecycleRecordPayload::PlayerGeneralNames(_)
            | LifecycleRecordPayload::PointDefenseRows(_)
            | LifecycleRecordPayload::MoneyCrates(_)
            | LifecycleRecordPayload::DynamicShroud(_)
            | LifecycleRecordPayload::BattlePlans(_)
            | LifecycleRecordPayload::DockQueues(_)
            | LifecycleRecordPayload::GarrisonFirepoints(_)
            | LifecycleRecordPayload::ProjectileStreams(_)
            | LifecycleRecordPayload::AutoDeposits(_)
            | LifecycleRecordPayload::OriginalDisabled(_)
            | LifecycleRecordPayload::JetAis(_)
            | LifecycleRecordPayload::ChinookAis(_)
            | LifecycleRecordPayload::HackerIncome(_)
            | LifecycleRecordPayload::CombatProjectiles(_)
            | LifecycleRecordPayload::PartitionContinuation(_)
            | LifecycleRecordPayload::NativeLifecycle(_)
            | LifecycleRecordPayload::NativeDies(_)
            | LifecycleRecordPayload::SpecialPowerCooldowns(_)
            | LifecycleRecordPayload::HotkeySquads(_)
            | LifecycleRecordPayload::BoobyTraps(_)
            | LifecycleRecordPayload::WeaponSets(_)
            | LifecycleRecordPayload::AbilityHijacks(_)
            | LifecycleRecordPayload::DeliverPayloads(_)
            | LifecycleRecordPayload::AiTeams(_)
            | LifecycleRecordPayload::ObjectModuleXfer(_)
            | LifecycleRecordPayload::ObjectXfer(_)
            | LifecycleRecordPayload::ModuleRuntimes(_)
            | LifecycleRecordPayload::ScoreKeepers(_)
            | LifecycleRecordPayload::BridgeBehavior(_) => None,
        }
    }

    pub(super) fn opaque_payload_bytes_mut(&mut self) -> Option<&mut Vec<u8>> {
        match &mut self.payload {
            LifecycleRecordPayload::LengthPrefixed(payload)
            | LifecycleRecordPayload::CountedTables(payload) => Some(payload),
            LifecycleRecordPayload::BodyKinds(_)
            | LifecycleRecordPayload::ObjectOrder(_)
            | LifecycleRecordPayload::ObjectLayers(_)
            | LifecycleRecordPayload::GeometryShapes(_)
            | LifecycleRecordPayload::RepairDocks(_)
            | LifecycleRecordPayload::TransportExits(_)
            | LifecycleRecordPayload::WeaponLeeches(_)
            | LifecycleRecordPayload::WarehouseCrippling(_)
            | LifecycleRecordPayload::CleanupHazards(_)
            | LifecycleRecordPayload::PowerPlantRods(_)
            | LifecycleRecordPayload::RebuildHoles(_)
            | LifecycleRecordPayload::ProductionDoors(_)
            | LifecycleRecordPayload::StealthDetectors(_)
            | LifecycleRecordPayload::TurretAims(_)
            | LifecycleRecordPayload::StealthGrants(_)
            | LifecycleRecordPayload::InfernoFires(_)
            | LifecycleRecordPayload::GpsScramblers(_)
            | LifecycleRecordPayload::AngryMobs(_)
            | LifecycleRecordPayload::FireWalls(_)
            | LifecycleRecordPayload::HelixNapalm(_)
            | LifecycleRecordPayload::CarpetBombDrops(_)
            | LifecycleRecordPayload::NeutronSlowDeaths(_)
            | LifecycleRecordPayload::SubdualRows(_)
            | LifecycleRecordPayload::SupplyDropZones(_)
            | LifecycleRecordPayload::PlayerGeneralNames(_)
            | LifecycleRecordPayload::PointDefenseRows(_)
            | LifecycleRecordPayload::MoneyCrates(_)
            | LifecycleRecordPayload::DynamicShroud(_)
            | LifecycleRecordPayload::BattlePlans(_)
            | LifecycleRecordPayload::DockQueues(_)
            | LifecycleRecordPayload::GarrisonFirepoints(_)
            | LifecycleRecordPayload::ProjectileStreams(_)
            | LifecycleRecordPayload::AutoDeposits(_)
            | LifecycleRecordPayload::OriginalDisabled(_)
            | LifecycleRecordPayload::JetAis(_)
            | LifecycleRecordPayload::ChinookAis(_)
            | LifecycleRecordPayload::HackerIncome(_)
            | LifecycleRecordPayload::CombatProjectiles(_)
            | LifecycleRecordPayload::PartitionContinuation(_)
            | LifecycleRecordPayload::NativeLifecycle(_)
            | LifecycleRecordPayload::NativeDies(_)
            | LifecycleRecordPayload::SpecialPowerCooldowns(_)
            | LifecycleRecordPayload::HotkeySquads(_)
            | LifecycleRecordPayload::BoobyTraps(_)
            | LifecycleRecordPayload::WeaponSets(_)
            | LifecycleRecordPayload::AbilityHijacks(_)
            | LifecycleRecordPayload::DeliverPayloads(_)
            | LifecycleRecordPayload::AiTeams(_)
            | LifecycleRecordPayload::ObjectModuleXfer(_)
            | LifecycleRecordPayload::ObjectXfer(_)
            | LifecycleRecordPayload::ModuleRuntimes(_)
            | LifecycleRecordPayload::ScoreKeepers(_)
            | LifecycleRecordPayload::BridgeBehavior(_) => None,
        }
    }

    pub(super) fn is_counted_tables(&self) -> bool {
        matches!(self.payload, LifecycleRecordPayload::CountedTables(_))
    }

    /// Reconstruct the legacy body (`version + length + payload`, or SPCD's
    /// counted tables) for explicit positional compatibility boundaries.
    pub(super) fn legacy_body(&self) -> SaveLoadResult<Vec<u8>> {
        let mut body = Vec::new();
        body.extend_from_slice(&self.version.to_le_bytes());
        match &self.payload {
            LifecycleRecordPayload::LengthPrefixed(payload) => {
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(payload);
            }
            LifecycleRecordPayload::CountedTables(payload) => {
                body.extend_from_slice(payload);
            }
            LifecycleRecordPayload::BodyKinds(records) => {
                let payload = super::body_kind_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::ObjectOrder(order) => {
                let payload = super::object_order_persist::encode_typed_payload(order)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::ObjectLayers(records) => {
                let payload = super::object_layer_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::GeometryShapes(records) => {
                let payload = super::geometry_shape_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::RepairDocks(records) => {
                let payload = super::repair_dock_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::TransportExits(records) => {
                let payload = super::transport_exit_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::WeaponLeeches(records) => {
                let payload = super::weapon_leech_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::WarehouseCrippling(records) => {
                let payload = super::warehouse_crippling_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::CleanupHazards(records) => {
                let payload = super::cleanup_hazard_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::PowerPlantRods(records) => {
                let payload = super::power_plant_rods_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::RebuildHoles(records) => {
                let payload = super::rebuild_hole_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::ProductionDoors(records) => {
                let payload =
                    super::production_door_persist::encode_typed_payload(self.version, records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::StealthDetectors(records) => {
                let payload = super::stealth_detector_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::TurretAims(records) => {
                let payload = super::turret_aim_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::StealthGrants(records) => {
                let payload = super::stealth_grant_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::InfernoFires(record) => {
                let payload = super::inferno_fire_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::GpsScramblers(record) => {
                let payload = super::gps_scrambler_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::AngryMobs(record) => {
                let payload = super::angry_mob_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::FireWalls(record) => {
                let payload = super::firewall_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::HelixNapalm(record) => {
                let payload = super::helix_napalm_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::CarpetBombDrops(record) => {
                let payload = super::carpet_bomb_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::NeutronSlowDeaths(record) => {
                let payload = super::neutron_slow_death_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::SubdualRows(records) => {
                let payload = super::subdual_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::SupplyDropZones(record) => {
                let payload = super::supply_drop_persist::encode_typed_payload(record);
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::PlayerGeneralNames(records) => {
                let payload =
                    super::special_power_cooldown_persist::encode_player_general_names(records);
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::PointDefenseRows(records) => {
                let payload = super::point_defense_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::MoneyCrates(record) => {
                let payload = super::money_crate_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::DynamicShroud(record) => {
                let payload = super::dynamic_shroud_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::BattlePlans(record) => {
                let payload = super::battle_plan_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::DockQueues(record) => {
                let payload = super::dock_queue_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::GarrisonFirepoints(records) => {
                let payload = super::garrison_firepoint_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::ProjectileStreams(records) => {
                let payload = super::projectile_stream_persist::encode_typed_payload(records)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::AutoDeposits(record) => {
                let payload = super::auto_deposit_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::OriginalDisabled(record) => {
                let payload =
                    super::original_disabled_persist::encode_typed_payload(self.version, record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::JetAis(record) => {
                let payload = super::jet_ai_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::ChinookAis(record) => {
                let payload = super::chinook_ai_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::HackerIncome(record) => {
                let payload = super::hacker_income_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::CombatProjectiles(record) => {
                let payload = super::combat_projectile_persist::encode_typed_payload(
                    self.version, record,
                )?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::PartitionContinuation(record) => {
                let payload = super::partition_continuation_persist::encode_typed_payload(
                    self.version, record,
                )?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::NativeLifecycle(record) => {
                let payload = super::native_lifecycle_persist::encode_typed_payload(
                    self.version, record,
                )?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::NativeDies(record) => {
                let payload = super::native_die_persist::encode_typed_payload(
                    self.version, record,
                )?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::SpecialPowerCooldowns(record) => {
                let payload = super::special_power_cooldown_persist::encode_typed_payload(
                    self.version, record,
                )?;
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::HotkeySquads(record) => {
                let payload = super::hotkey_squad_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::BoobyTraps(record) => {
                let payload = super::booby_trap_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::WeaponSets(record) => {
                let payload = super::weapon_set_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::AbilityHijacks(record) => {
                let payload = super::ability_hijack_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::DeliverPayloads(record) => {
                let payload = super::deliver_payload_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::AiTeams(record) => {
                let payload = super::ai_team_persist::encode_typed_payload(self.version, record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::ObjectModuleXfer(record) => {
                let payload = super::object_module_xfer_persist::encode_typed_payload(
                    self.version, record,
                )?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::ObjectXfer(record) => {
                let payload = super::object_xfer_persist::encode_typed_payload(
                    self.version, record,
                )?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::ModuleRuntimes(record) => {
                let payload = super::module_runtime_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::ScoreKeepers(record) => {
                let payload = super::score_keeper_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
            LifecycleRecordPayload::BridgeBehavior(record) => {
                let payload = super::bridge_behavior_persist::encode_typed_payload(record)?;
                let len = u32::try_from(payload.len()).map_err(|_| {
                    SaveLoadError::Corrupted(
                        "lifecycle record payload exceeds legacy u32 framing".into(),
                    )
                })?;
                body.extend_from_slice(&len.to_le_bytes());
                body.extend_from_slice(&payload);
            }
        }
        Ok(body)
    }
}

impl Default for LifecycleRecordSnapshot {
    fn default() -> Self {
        Self::length_prefixed(0, Vec::new())
    }
}

/// Typed lifecycle prefix records in canonical legacy write order. Every
/// field is optional because presence is observable for several modules: an
/// absent record is not always equivalent to a present empty one. Serde
/// struct order is fixed, so the archive encoding remains deterministic.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleRecordSnapshots {
    /// `CPRJ` record body (tag and positional ordering removed).
    #[serde(default)]
    pub combat_projectile: Option<LifecycleRecordSnapshot>,
    /// `PCOI` record body (tag and positional ordering removed).
    #[serde(default)]
    pub partition_continuation: Option<LifecycleRecordSnapshot>,
    /// `GMSH` record body (tag and positional ordering removed).
    #[serde(default)]
    pub geometry_shapes: Option<LifecycleRecordSnapshot>,
    /// `BDKD` record body (tag and positional ordering removed).
    #[serde(default)]
    pub body_kinds: Option<LifecycleRecordSnapshot>,
    /// `NLFC` record body (tag and positional ordering removed).
    #[serde(default)]
    pub native_lifecycle: Option<LifecycleRecordSnapshot>,
    /// `ODIS` record body (tag and positional ordering removed).
    #[serde(default)]
    pub original_disabled: Option<LifecycleRecordSnapshot>,
    /// `RDCK` record body (tag and positional ordering removed).
    #[serde(default)]
    pub repair_dock: Option<LifecycleRecordSnapshot>,
    /// `OLST` record body (tag and positional ordering removed).
    #[serde(default)]
    pub object_order: Option<LifecycleRecordSnapshot>,
    /// `OLYR` record body (tag and positional ordering removed).
    #[serde(default)]
    pub object_layers: Option<LifecycleRecordSnapshot>,
    /// `NDIE` record body (tag and positional ordering removed).
    #[serde(default)]
    pub native_die: Option<LifecycleRecordSnapshot>,
    /// `SPCD` record body (tag and positional ordering removed).
    #[serde(default)]
    pub special_power_cooldowns: Option<LifecycleRecordSnapshot>,
    /// `PGNM` record body (tag and positional ordering removed).
    #[serde(default)]
    pub player_general_names: Option<LifecycleRecordSnapshot>,
    /// `BPPL` record body (tag and positional ordering removed).
    #[serde(default)]
    pub battle_plans: Option<LifecycleRecordSnapshot>,
    /// `SUBD` record body (tag and positional ordering removed).
    #[serde(default)]
    pub subdual: Option<LifecycleRecordSnapshot>,
    /// `HSQD` record body (tag and positional ordering removed).
    #[serde(default)]
    pub hotkey_squads: Option<LifecycleRecordSnapshot>,
    /// `BTRY` record body (tag and positional ordering removed).
    #[serde(default)]
    pub booby_traps: Option<LifecycleRecordSnapshot>,
    /// `CBPD` record body (tag and positional ordering removed).
    #[serde(default)]
    pub carpet_bomb: Option<LifecycleRecordSnapshot>,
    /// `PDRP` record body (tag and positional ordering removed).
    #[serde(default)]
    pub production_doors: Option<LifecycleRecordSnapshot>,
    /// `RHBH` record body (tag and positional ordering removed).
    #[serde(default)]
    pub rebuild_holes: Option<LifecycleRecordSnapshot>,
    /// `WSFL` record body (tag and positional ordering removed).
    #[serde(default)]
    pub weapon_sets: Option<LifecycleRecordSnapshot>,
    /// `SABL` record body (tag and positional ordering removed).
    #[serde(default)]
    pub ability_hijack: Option<LifecycleRecordSnapshot>,
    /// `TMAI` record body (tag and positional ordering removed).
    #[serde(default)]
    pub ai_teams: Option<LifecycleRecordSnapshot>,
    /// `DCKQ` record body (tag and positional ordering removed).
    #[serde(default)]
    pub dock_queues: Option<LifecycleRecordSnapshot>,
    /// `MSRT` record body (tag and positional ordering removed).
    #[serde(default)]
    pub module_runtimes: Option<LifecycleRecordSnapshot>,
    /// `DPLS` record body (tag and positional ordering removed).
    #[serde(default)]
    pub deliver_payloads: Option<LifecycleRecordSnapshot>,
    /// `OXFR` record body (tag and positional ordering removed).
    #[serde(default)]
    pub object_module_xfer: Option<LifecycleRecordSnapshot>,
    /// `ADPS` record body (tag and positional ordering removed).
    #[serde(default)]
    pub auto_deposits: Option<LifecycleRecordSnapshot>,
    /// `OCLT` record body (tag and positional ordering removed).
    #[serde(default)]
    pub supply_drops: Option<LifecycleRecordSnapshot>,
    /// `JTAI` record body (tag and positional ordering removed).
    #[serde(default)]
    pub jet_ai: Option<LifecycleRecordSnapshot>,
    /// `CHNK` record body (tag and positional ordering removed).
    #[serde(default)]
    pub chinook_ai: Option<LifecycleRecordSnapshot>,
    /// `HKIN` record body (tag and positional ordering removed).
    #[serde(default)]
    pub hacker_income: Option<LifecycleRecordSnapshot>,
    /// `WHCR` record body (tag and positional ordering removed).
    #[serde(default)]
    pub warehouse_crippling: Option<LifecycleRecordSnapshot>,
    /// `FSGM` record body (tag and positional ordering removed).
    #[serde(default)]
    pub helix_napalm: Option<LifecycleRecordSnapshot>,
    /// `MCRT` record body (tag and positional ordering removed).
    #[serde(default)]
    pub money_crates: Option<LifecycleRecordSnapshot>,
    /// `GPSG` record body (tag and positional ordering removed).
    #[serde(default)]
    pub gps_scrambler: Option<LifecycleRecordSnapshot>,
    /// `DSCR` record body (tag and positional ordering removed).
    #[serde(default)]
    pub dynamic_shroud: Option<LifecycleRecordSnapshot>,
    /// `AMOB` record body (tag and positional ordering removed).
    #[serde(default)]
    pub angry_mob: Option<LifecycleRecordSnapshot>,
    /// `PPRD` record body (tag and positional ordering removed).
    #[serde(default)]
    pub power_plant_rods: Option<LifecycleRecordSnapshot>,
    /// `CLHA` record body (tag and positional ordering removed).
    #[serde(default)]
    pub cleanup_hazard: Option<LifecycleRecordSnapshot>,
    /// `PDLS` record body (tag and positional ordering removed).
    #[serde(default)]
    pub point_defense: Option<LifecycleRecordSnapshot>,
    /// `PJST` record body (tag and positional ordering removed).
    #[serde(default)]
    pub projectile_streams: Option<LifecycleRecordSnapshot>,
    /// `TXEB` record body (tag and positional ordering removed).
    #[serde(default)]
    pub transport_exit: Option<LifecycleRecordSnapshot>,
    /// `BRBH` record body (tag and positional ordering removed).
    #[serde(default)]
    pub bridge_behavior: Option<LifecycleRecordSnapshot>,
    /// `OXOB` record body (tag and positional ordering removed).
    #[serde(default)]
    pub object_xfer: Option<LifecycleRecordSnapshot>,
    /// `INFR` record body (tag and positional ordering removed).
    #[serde(default)]
    pub inferno_fire: Option<LifecycleRecordSnapshot>,
    /// `FWAL` record body (tag and positional ordering removed).
    #[serde(default)]
    pub firewall: Option<LifecycleRecordSnapshot>,
    /// `NMSD` record body (tag and positional ordering removed).
    #[serde(default)]
    pub neutron_slow_death: Option<LifecycleRecordSnapshot>,
    /// `TRAI` record body (tag and positional ordering removed).
    #[serde(default)]
    pub turret_aim: Option<LifecycleRecordSnapshot>,
    /// `STLG` record body (tag and positional ordering removed).
    #[serde(default)]
    pub stealth_grant: Option<LifecycleRecordSnapshot>,
    /// `WLCH` record body (tag and positional ordering removed).
    #[serde(default)]
    pub weapon_leech: Option<LifecycleRecordSnapshot>,
    /// `SCKP` record body (tag and positional ordering removed).
    #[serde(default)]
    pub score_keeper: Option<LifecycleRecordSnapshot>,
    /// `GFPT` record body (tag and positional ordering removed).
    #[serde(default)]
    pub garrison_firepoint: Option<LifecycleRecordSnapshot>,
    /// `SDEN` record body (tag and positional ordering removed).
    #[serde(default)]
    pub stealth_detector: Option<LifecycleRecordSnapshot>,
}

impl LifecycleRecordSnapshots {
    fn get_typed(&self, tag: &[u8; 4]) -> Option<&LifecycleRecordSnapshot> {
        match tag {
            b"CPRJ" => self.combat_projectile.as_ref(),
            b"PCOI" => self.partition_continuation.as_ref(),
            b"GMSH" => self.geometry_shapes.as_ref(),
            b"BDKD" => self.body_kinds.as_ref(),
            b"NLFC" => self.native_lifecycle.as_ref(),
            b"ODIS" => self.original_disabled.as_ref(),
            b"RDCK" => self.repair_dock.as_ref(),
            b"OLST" => self.object_order.as_ref(),
            b"OLYR" => self.object_layers.as_ref(),
            b"NDIE" => self.native_die.as_ref(),
            b"SPCD" => self.special_power_cooldowns.as_ref(),
            b"PGNM" => self.player_general_names.as_ref(),
            b"BPPL" => self.battle_plans.as_ref(),
            b"SUBD" => self.subdual.as_ref(),
            b"HSQD" => self.hotkey_squads.as_ref(),
            b"BTRY" => self.booby_traps.as_ref(),
            b"CBPD" => self.carpet_bomb.as_ref(),
            b"PDRP" => self.production_doors.as_ref(),
            b"RHBH" => self.rebuild_holes.as_ref(),
            b"WSFL" => self.weapon_sets.as_ref(),
            b"SABL" => self.ability_hijack.as_ref(),
            b"TMAI" => self.ai_teams.as_ref(),
            b"DCKQ" => self.dock_queues.as_ref(),
            b"MSRT" => self.module_runtimes.as_ref(),
            b"DPLS" => self.deliver_payloads.as_ref(),
            b"OXFR" => self.object_module_xfer.as_ref(),
            b"ADPS" => self.auto_deposits.as_ref(),
            b"OCLT" => self.supply_drops.as_ref(),
            b"JTAI" => self.jet_ai.as_ref(),
            b"CHNK" => self.chinook_ai.as_ref(),
            b"HKIN" => self.hacker_income.as_ref(),
            b"WHCR" => self.warehouse_crippling.as_ref(),
            b"FSGM" => self.helix_napalm.as_ref(),
            b"MCRT" => self.money_crates.as_ref(),
            b"GPSG" => self.gps_scrambler.as_ref(),
            b"DSCR" => self.dynamic_shroud.as_ref(),
            b"AMOB" => self.angry_mob.as_ref(),
            b"PPRD" => self.power_plant_rods.as_ref(),
            b"CLHA" => self.cleanup_hazard.as_ref(),
            b"PDLS" => self.point_defense.as_ref(),
            b"PJST" => self.projectile_streams.as_ref(),
            b"TXEB" => self.transport_exit.as_ref(),
            b"BRBH" => self.bridge_behavior.as_ref(),
            b"OXOB" => self.object_xfer.as_ref(),
            b"INFR" => self.inferno_fire.as_ref(),
            b"FWAL" => self.firewall.as_ref(),
            b"NMSD" => self.neutron_slow_death.as_ref(),
            b"TRAI" => self.turret_aim.as_ref(),
            b"STLG" => self.stealth_grant.as_ref(),
            b"WLCH" => self.weapon_leech.as_ref(),
            b"SCKP" => self.score_keeper.as_ref(),
            b"GFPT" => self.garrison_firepoint.as_ref(),
            b"SDEN" => self.stealth_detector.as_ref(),
            _ => None,
        }
    }

    fn field_mut(&mut self, tag: &[u8; 4]) -> Option<&mut Option<LifecycleRecordSnapshot>> {
        Some(match tag {
            b"CPRJ" => &mut self.combat_projectile,
            b"PCOI" => &mut self.partition_continuation,
            b"GMSH" => &mut self.geometry_shapes,
            b"BDKD" => &mut self.body_kinds,
            b"NLFC" => &mut self.native_lifecycle,
            b"ODIS" => &mut self.original_disabled,
            b"RDCK" => &mut self.repair_dock,
            b"OLST" => &mut self.object_order,
            b"OLYR" => &mut self.object_layers,
            b"NDIE" => &mut self.native_die,
            b"SPCD" => &mut self.special_power_cooldowns,
            b"PGNM" => &mut self.player_general_names,
            b"BPPL" => &mut self.battle_plans,
            b"SUBD" => &mut self.subdual,
            b"HSQD" => &mut self.hotkey_squads,
            b"BTRY" => &mut self.booby_traps,
            b"CBPD" => &mut self.carpet_bomb,
            b"PDRP" => &mut self.production_doors,
            b"RHBH" => &mut self.rebuild_holes,
            b"WSFL" => &mut self.weapon_sets,
            b"SABL" => &mut self.ability_hijack,
            b"TMAI" => &mut self.ai_teams,
            b"DCKQ" => &mut self.dock_queues,
            b"MSRT" => &mut self.module_runtimes,
            b"DPLS" => &mut self.deliver_payloads,
            b"OXFR" => &mut self.object_module_xfer,
            b"ADPS" => &mut self.auto_deposits,
            b"OCLT" => &mut self.supply_drops,
            b"JTAI" => &mut self.jet_ai,
            b"CHNK" => &mut self.chinook_ai,
            b"HKIN" => &mut self.hacker_income,
            b"WHCR" => &mut self.warehouse_crippling,
            b"FSGM" => &mut self.helix_napalm,
            b"MCRT" => &mut self.money_crates,
            b"GPSG" => &mut self.gps_scrambler,
            b"DSCR" => &mut self.dynamic_shroud,
            b"AMOB" => &mut self.angry_mob,
            b"PPRD" => &mut self.power_plant_rods,
            b"CLHA" => &mut self.cleanup_hazard,
            b"PDLS" => &mut self.point_defense,
            b"PJST" => &mut self.projectile_streams,
            b"TXEB" => &mut self.transport_exit,
            b"BRBH" => &mut self.bridge_behavior,
            b"OXOB" => &mut self.object_xfer,
            b"INFR" => &mut self.inferno_fire,
            b"FWAL" => &mut self.firewall,
            b"NMSD" => &mut self.neutron_slow_death,
            b"TRAI" => &mut self.turret_aim,
            b"STLG" => &mut self.stealth_grant,
            b"WLCH" => &mut self.weapon_leech,
            b"SCKP" => &mut self.score_keeper,
            b"GFPT" => &mut self.garrison_firepoint,
            b"SDEN" => &mut self.stealth_detector,
            _ => return None,
        })
    }

    fn typed_entries(&self) -> Vec<([u8; 4], Option<&LifecycleRecordSnapshot>)> {
        vec![
            (*b"CPRJ", self.combat_projectile.as_ref()),
            (*b"PCOI", self.partition_continuation.as_ref()),
            (*b"GMSH", self.geometry_shapes.as_ref()),
            (*b"BDKD", self.body_kinds.as_ref()),
            (*b"NLFC", self.native_lifecycle.as_ref()),
            (*b"ODIS", self.original_disabled.as_ref()),
            (*b"RDCK", self.repair_dock.as_ref()),
            (*b"OLST", self.object_order.as_ref()),
            (*b"OLYR", self.object_layers.as_ref()),
            (*b"NDIE", self.native_die.as_ref()),
            (*b"SPCD", self.special_power_cooldowns.as_ref()),
            (*b"PGNM", self.player_general_names.as_ref()),
            (*b"BPPL", self.battle_plans.as_ref()),
            (*b"SUBD", self.subdual.as_ref()),
            (*b"HSQD", self.hotkey_squads.as_ref()),
            (*b"BTRY", self.booby_traps.as_ref()),
            (*b"CBPD", self.carpet_bomb.as_ref()),
            (*b"PDRP", self.production_doors.as_ref()),
            (*b"RHBH", self.rebuild_holes.as_ref()),
            (*b"WSFL", self.weapon_sets.as_ref()),
            (*b"SABL", self.ability_hijack.as_ref()),
            (*b"TMAI", self.ai_teams.as_ref()),
            (*b"DCKQ", self.dock_queues.as_ref()),
            (*b"MSRT", self.module_runtimes.as_ref()),
            (*b"DPLS", self.deliver_payloads.as_ref()),
            (*b"OXFR", self.object_module_xfer.as_ref()),
            (*b"ADPS", self.auto_deposits.as_ref()),
            (*b"OCLT", self.supply_drops.as_ref()),
            (*b"JTAI", self.jet_ai.as_ref()),
            (*b"CHNK", self.chinook_ai.as_ref()),
            (*b"HKIN", self.hacker_income.as_ref()),
            (*b"WHCR", self.warehouse_crippling.as_ref()),
            (*b"FSGM", self.helix_napalm.as_ref()),
            (*b"MCRT", self.money_crates.as_ref()),
            (*b"GPSG", self.gps_scrambler.as_ref()),
            (*b"DSCR", self.dynamic_shroud.as_ref()),
            (*b"AMOB", self.angry_mob.as_ref()),
            (*b"PPRD", self.power_plant_rods.as_ref()),
            (*b"CLHA", self.cleanup_hazard.as_ref()),
            (*b"PDLS", self.point_defense.as_ref()),
            (*b"PJST", self.projectile_streams.as_ref()),
            (*b"TXEB", self.transport_exit.as_ref()),
            (*b"BRBH", self.bridge_behavior.as_ref()),
            (*b"OXOB", self.object_xfer.as_ref()),
            (*b"INFR", self.inferno_fire.as_ref()),
            (*b"FWAL", self.firewall.as_ref()),
            (*b"NMSD", self.neutron_slow_death.as_ref()),
            (*b"TRAI", self.turret_aim.as_ref()),
            (*b"STLG", self.stealth_grant.as_ref()),
            (*b"WLCH", self.weapon_leech.as_ref()),
            (*b"SCKP", self.score_keeper.as_ref()),
            (*b"GFPT", self.garrison_firepoint.as_ref()),
            (*b"SDEN", self.stealth_detector.as_ref()),
        ]
    }

    /// Convert the contiguous legacy prefix into typed fields. The returned
    /// length is the byte prefix to remove from the legacy blob; footer-owned
    /// bytes (including the AIQF-embedded AITQ record) are untouched.
    pub(super) fn from_legacy_bytes(bytes: &[u8]) -> SaveLoadResult<(Self, usize)> {
        Self::from_legacy_bytes_at_frame(bytes, 0)
    }

    /// Convert legacy bytes with the receiving frame needed only by Rust-native
    /// PDLS v1/v2 absolute-frame migration. All other families ignore it.
    pub(super) fn from_legacy_bytes_at_frame(
        bytes: &[u8],
        point_defense_receiving_frame: u32,
    ) -> SaveLoadResult<(Self, usize)> {
        let records = LifecycleRecords::parse(bytes)?;
        let mut typed = Self::default();
        for tag in TYPED_RECORD_TAGS {
            if let Some(record) = records.get(tag) {
                let snapshot = if **tag == *b"SPCD" {
                    LifecycleRecordSnapshot::special_power_cooldowns(
                        record.version(),
                        super::special_power_cooldown_persist::decode_legacy_payload(
                            record.version(),
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"NDIE" {
                    LifecycleRecordSnapshot::native_dies(
                        record.version(),
                        super::native_die_persist::decode_legacy_payload(
                            record.version(),
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"HSQD" {
                    LifecycleRecordSnapshot::hotkey_squads(
                        record.version(),
                        super::hotkey_squad_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"BTRY" {
                    LifecycleRecordSnapshot::booby_traps(
                        record.version(),
                        super::booby_trap_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"WSFL" {
                    LifecycleRecordSnapshot::weapon_sets(
                        record.version(),
                        super::weapon_set_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"SABL" {
                    LifecycleRecordSnapshot::ability_hijacks(
                        record.version(),
                        super::ability_hijack_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"BDKD" {
                    LifecycleRecordSnapshot::body_kinds(
                        record.version(),
                        super::body_kind_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"OLST" {
                    LifecycleRecordSnapshot::object_order(
                        record.version(),
                        super::object_order_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"OLYR" {
                    LifecycleRecordSnapshot::object_layers(
                        record.version(),
                        super::object_layer_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"GMSH" {
                    LifecycleRecordSnapshot::geometry_shapes(
                        record.version(),
                        super::geometry_shape_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"RDCK" {
                    LifecycleRecordSnapshot::repair_docks(
                        record.version(),
                        super::repair_dock_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"TXEB" {
                    LifecycleRecordSnapshot::transport_exits(
                        record.version(),
                        super::transport_exit_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"WLCH" {
                    LifecycleRecordSnapshot::weapon_leeches(
                        record.version(),
                        super::weapon_leech_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"WHCR" {
                    LifecycleRecordSnapshot::warehouse_crippling(
                        record.version(),
                        super::warehouse_crippling_persist::decode_legacy_payload(
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"CLHA" {
                    LifecycleRecordSnapshot::cleanup_hazards(
                        record.version(),
                        super::cleanup_hazard_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"PDRP" {
                    LifecycleRecordSnapshot::production_doors(
                        record.version(),
                        super::production_door_persist::decode_legacy_payload(
                            record.version(),
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"SDEN" {
                    LifecycleRecordSnapshot::stealth_detectors(
                        record.version(),
                        super::stealth_detector_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"TRAI" {
                    LifecycleRecordSnapshot::turret_aims(
                        record.version(),
                        super::turret_aim_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"STLG" {
                    LifecycleRecordSnapshot::stealth_grants(
                        record.version(),
                        super::stealth_grant_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"INFR" {
                    LifecycleRecordSnapshot::inferno_fires(
                        record.version(),
                        super::inferno_fire_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"GPSG" {
                    LifecycleRecordSnapshot::gps_scramblers(
                        record.version(),
                        super::gps_scrambler_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"AMOB" {
                    LifecycleRecordSnapshot::angry_mobs(
                        record.version(),
                        super::angry_mob_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"FWAL" {
                    LifecycleRecordSnapshot::fire_walls(
                        record.version(),
                        super::firewall_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"FSGM" {
                    LifecycleRecordSnapshot::helix_napalm(
                        record.version(),
                        super::helix_napalm_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"CBPD" {
                    LifecycleRecordSnapshot::carpet_bomb_drops(
                        record.version(),
                        super::carpet_bomb_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"NMSD" {
                    LifecycleRecordSnapshot::neutron_slow_deaths(
                        record.version(),
                        super::neutron_slow_death_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"SUBD" {
                    LifecycleRecordSnapshot::subdual_rows(
                        record.version(),
                        super::subdual_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"OCLT" {
                    LifecycleRecordSnapshot::supply_drop_zones(
                        record.version(),
                        super::supply_drop_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"PGNM" {
                    LifecycleRecordSnapshot::player_general_names(
                        record.version(),
                        super::special_power_cooldown_persist::decode_player_general_names(
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"PDLS" {
                    LifecycleRecordSnapshot::point_defense_rows(
                        super::point_defense_persist::PDLS_VERSION,
                        super::point_defense_persist::decode_legacy_payload(
                            record.version(),
                            record.payload(),
                            point_defense_receiving_frame,
                        )?,
                    )
                } else if **tag == *b"MCRT" {
                    LifecycleRecordSnapshot::money_crates(
                        record.version(),
                        super::money_crate_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"DSCR" {
                    LifecycleRecordSnapshot::dynamic_shroud(
                        record.version(),
                        super::dynamic_shroud_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"BPPL" {
                    LifecycleRecordSnapshot::battle_plans(
                        record.version(),
                        super::battle_plan_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"DCKQ" {
                    LifecycleRecordSnapshot::dock_queues(
                        record.version(),
                        super::dock_queue_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"GFPT" {
                    LifecycleRecordSnapshot::garrison_firepoints(
                        record.version(),
                        super::garrison_firepoint_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"ODIS" {
                    LifecycleRecordSnapshot::original_disabled(
                        record.version(),
                        super::original_disabled_persist::decode_legacy_payload(
                            record.version(),
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"ADPS" {
                    LifecycleRecordSnapshot::auto_deposits(
                        record.version(),
                        super::auto_deposit_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"PJST" {
                    LifecycleRecordSnapshot::projectile_streams(
                        super::projectile_stream_persist::PJST_VERSION,
                        super::projectile_stream_persist::decode_legacy_payload(
                            record.version(),
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"JTAI" {
                    LifecycleRecordSnapshot::jet_ais(
                        record.version(),
                        super::jet_ai_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"CHNK" {
                    LifecycleRecordSnapshot::chinook_ais(
                        record.version(),
                        super::chinook_ai_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"HKIN" {
                    LifecycleRecordSnapshot::hacker_income(
                        record.version(),
                        super::hacker_income_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"CPRJ" {
                    LifecycleRecordSnapshot::combat_projectiles(
                        record.version(),
                        super::combat_projectile_persist::decode_legacy_payload(
                            record.version(),
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"PCOI" {
                    LifecycleRecordSnapshot::partition_continuation(
                        record.version(),
                        super::partition_continuation_persist::decode_legacy_payload(
                            record.version(),
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"NLFC" {
                    LifecycleRecordSnapshot::native_lifecycle(
                        record.version(),
                        super::native_lifecycle_persist::decode_legacy_payload(
                            record.version(),
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"PPRD" {
                    LifecycleRecordSnapshot::power_plant_rods(
                        record.version(),
                        super::power_plant_rods_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"RHBH" {
                    LifecycleRecordSnapshot::rebuild_holes(
                        record.version(),
                        super::rebuild_hole_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"DPLS" {
                    LifecycleRecordSnapshot::deliver_payloads(
                        record.version(),
                        super::deliver_payload_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"TMAI" {
                    LifecycleRecordSnapshot::ai_teams(
                        record.version(),
                        super::ai_team_persist::decode_legacy_payload(
                            record.version(),
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"OXFR" {
                    LifecycleRecordSnapshot::object_module_xfer(
                        record.version(),
                        super::object_module_xfer_persist::decode_legacy_payload(
                            record.version(),
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"OXOB" {
                    LifecycleRecordSnapshot::object_xfer(
                        record.version(),
                        super::object_xfer_persist::decode_legacy_payload(
                            record.version(),
                            record.payload(),
                        )?,
                    )
                } else if **tag == *b"MSRT" {
                    LifecycleRecordSnapshot::module_runtimes(
                        record.version(),
                        super::module_runtime_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"SCKP" {
                    LifecycleRecordSnapshot::score_keepers(
                        record.version(),
                        super::score_keeper_persist::decode_legacy_payload(record.payload())?,
                    )
                } else if **tag == *b"BRBH" {
                    LifecycleRecordSnapshot::bridge_behavior(
                        record.version(),
                        super::bridge_behavior_persist::decode_legacy_payload(record.payload())?,
                    )
                } else {
                    LifecycleRecordSnapshot::length_prefixed(
                        record.version(),
                        record.payload().to_vec(),
                    )
                };
                *typed.field_mut(tag).expect("every typed tag has a field") = Some(snapshot);
            }
        }
        Ok((typed, records.records_end()))
    }

    /// Locate a record in canonical detached legacy bytes, including OXFR's
    /// positional locator in the returned range. This is the fixture/read-only
    /// counterpart to [`Self::to_legacy_bytes`]; production restore reads typed
    /// fields directly.
    #[doc(hidden)]
    pub fn legacy_record_range(bytes: &[u8], tag: &[u8; 4]) -> Option<Range<usize>> {
        LifecycleRecords::parse(bytes).ok()?.get(tag).map(|record| record.range())
    }

    /// Reconstruct canonical legacy bytes for focused migration/framing tests
    /// and the direct-Xfer compatibility mirror. Production restore reads the
    /// typed fields directly; this is not part of the schema-68 wire representation.
    #[doc(hidden)]
    pub fn to_legacy_bytes(&self) -> SaveLoadResult<Vec<u8>> {
        let mut bytes = Vec::new();
        for (tag, field) in [
            (b"CPRJ", &self.combat_projectile),
            (b"PCOI", &self.partition_continuation),
            (b"GMSH", &self.geometry_shapes),
            (b"BDKD", &self.body_kinds),
            (b"NLFC", &self.native_lifecycle),
            (b"ODIS", &self.original_disabled),
            (b"RDCK", &self.repair_dock),
            (b"OLST", &self.object_order),
            (b"OLYR", &self.object_layers),
            (b"NDIE", &self.native_die),
            (b"SPCD", &self.special_power_cooldowns),
            (b"PGNM", &self.player_general_names),
            (b"BPPL", &self.battle_plans),
            (b"SUBD", &self.subdual),
            (b"HSQD", &self.hotkey_squads),
            (b"BTRY", &self.booby_traps),
            (b"CBPD", &self.carpet_bomb),
            (b"PDRP", &self.production_doors),
            (b"RHBH", &self.rebuild_holes),
            (b"WSFL", &self.weapon_sets),
            (b"SABL", &self.ability_hijack),
            (b"TMAI", &self.ai_teams),
            (b"DCKQ", &self.dock_queues),
            (b"MSRT", &self.module_runtimes),
            (b"DPLS", &self.deliver_payloads),
            (b"OXFR", &self.object_module_xfer),
            (b"ADPS", &self.auto_deposits),
            (b"OCLT", &self.supply_drops),
            (b"JTAI", &self.jet_ai),
            (b"CHNK", &self.chinook_ai),
            (b"HKIN", &self.hacker_income),
            (b"WHCR", &self.warehouse_crippling),
            (b"FSGM", &self.helix_napalm),
            (b"MCRT", &self.money_crates),
            (b"GPSG", &self.gps_scrambler),
            (b"DSCR", &self.dynamic_shroud),
            (b"AMOB", &self.angry_mob),
            (b"PPRD", &self.power_plant_rods),
            (b"CLHA", &self.cleanup_hazard),
            (b"PDLS", &self.point_defense),
            (b"PJST", &self.projectile_streams),
            (b"TXEB", &self.transport_exit),
            (b"BRBH", &self.bridge_behavior),
            (b"OXOB", &self.object_xfer),
            (b"INFR", &self.inferno_fire),
            (b"FWAL", &self.firewall),
            (b"NMSD", &self.neutron_slow_death),
            (b"TRAI", &self.turret_aim),
            (b"STLG", &self.stealth_grant),
            (b"WLCH", &self.weapon_leech),
            (b"SCKP", &self.score_keeper),
            (b"GFPT", &self.garrison_firepoint),
            (b"SDEN", &self.stealth_detector),
        ] {
            if let Some(record) = field {
                validate_typed_snapshot(*tag, record)?;
                let body = record.legacy_body()?;
                bytes.extend_from_slice(tag);
                bytes.extend_from_slice(&body);
                if tag == b"OXFR" && record.version >= 9 {
                    // legacy_body is version + payload length + payload. The
                    // positional v9+ invariant repeats that payload length and
                    // terminates it with OXFE independently of representation.
                    let payload_len = body.len().checked_sub(8).ok_or_else(|| {
                        corrupted(*tag, "truncated OXFR legacy body")
                    })?;
                    let len = u32::try_from(payload_len)
                        .map_err(|_| corrupted(*tag, "payload exceeds legacy u32 framing"))?;
                    bytes.extend_from_slice(&len.to_le_bytes());
                    bytes.extend_from_slice(b"OXFE");
                }
            }
        }
        Ok(bytes)
    }
}

/// Canonical typed-record tags in legacy write order. AITQ is deliberately
/// absent: on the real wire it is the payload of the AIQF footer, not an
/// independent prefix record. DZRP is absent because no writer ever emitted it.
const TYPED_RECORD_TAGS: &[&[u8; 4]] = &[
    b"CPRJ", b"PCOI", b"GMSH", b"BDKD", b"NLFC", b"ODIS", b"RDCK", b"OLST", b"OLYR", b"NDIE",
    b"SPCD", b"PGNM", b"BPPL", b"SUBD", b"HSQD", b"BTRY", b"CBPD", b"PDRP", b"RHBH", b"WSFL",
    b"SABL", b"TMAI", b"DCKQ", b"MSRT", b"DPLS", b"OXFR", b"ADPS", b"OCLT", b"JTAI", b"CHNK",
    b"HKIN", b"WHCR", b"FSGM", b"MCRT", b"GPSG", b"DSCR", b"AMOB", b"PPRD", b"CLHA", b"PDLS",
    b"PJST", b"TXEB", b"BRBH", b"OXOB", b"INFR", b"FWAL", b"NMSD", b"TRAI", b"STLG", b"WLCH",
    b"SCKP", b"GFPT", b"SDEN",
];

#[derive(Clone, Copy)]
pub(super) struct LifecycleRecord<'a> {
    tag: [u8; 4],
    version: u32,
    payload: &'a [u8],
    typed_payload: Option<&'a LifecycleRecordPayload>,
    positional_start: usize,
    positional_end: usize,
    has_position: bool,
}

impl<'a> LifecycleRecord<'a> {
    fn legacy(tag: [u8; 4], offset: usize, bytes: &'a [u8], footer_len: usize) -> Self {
        // `bytes` includes the four-byte tag. record_lengths has already
        // validated the corresponding header before this constructor is used.
        let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        let payload_offset = if &tag == b"SPCD" { 8 } else { 12 };
        Self {
            tag,
            version,
            payload: &bytes[payload_offset..],
            typed_payload: None,
            positional_start: offset,
            positional_end: offset + bytes.len() + footer_len,
            has_position: true,
        }
    }

    fn typed(tag: [u8; 4], snapshot: &'a LifecycleRecordSnapshot) -> Self {
        Self {
            tag,
            version: snapshot.version,
            payload: snapshot.opaque_payload_bytes().unwrap_or(&[]),
            typed_payload: Some(&snapshot.payload),
            positional_start: 0,
            positional_end: 0,
            has_position: false,
        }
    }

    pub(super) fn range(self) -> Range<usize> {
        assert!(
            self.has_position,
            "typed lifecycle fields do not have legacy byte positions"
        );
        self.positional_start..self.positional_end
    }

    pub(super) fn version(self) -> u32 {
        self.version
    }

    /// Module-owned payload bytes after the typed framing. For regular
    /// records this is the length-prefixed payload with its redundant legacy
    /// length removed; for SPCD it is the counted-table byte stream.
    pub(super) fn payload(self) -> &'a [u8] {
        self.payload
    }

    /// Typed serde representation when this record came from schema-61+
    /// fields. Legacy positional input has no typed representation.
    pub(super) fn typed_payload(self) -> Option<&'a LifecycleRecordPayload> {
        self.typed_payload
    }

    pub(super) fn decode<T: DeserializeOwned>(self, version: u32) -> SaveLoadResult<T> {
        if self.version() != version {
            return Err(SaveLoadError::Corrupted(format!(
                "unknown {} suffix version {}",
                String::from_utf8_lossy(&self.tag),
                self.version(),
            )));
        }
        self.decode_payload()
    }

    pub(super) fn decode_payload<T: DeserializeOwned>(self) -> SaveLoadResult<T> {
        use bincode_legacy::Options;
        bincode_legacy::DefaultOptions::new()
            .deserialize(self.payload())
            .map_err(|error| corrupted(self.tag, error))
    }
}

pub(super) enum LifecycleRecords<'a> {
    Legacy {
        by_tag: HashMap<[u8; 4], LifecycleRecord<'a>>,
        records_end: usize,
    },
    Typed {
        records: &'a LifecycleRecordSnapshots,
    },
}

impl Default for LifecycleRecords<'_> {
    fn default() -> Self {
        Self::Legacy {
            by_tag: HashMap::new(),
            records_end: 0,
        }
    }
}

impl<'a> LifecycleRecords<'a> {
    /// Index a legacy positional byte blob. This constructor remains for v60
    /// migration tests and byte-level editing helpers; schema-61 production
    /// restore uses [`LifecycleRecords::from_typed`].
    pub(super) fn parse(bytes: &'a [u8]) -> SaveLoadResult<Self> {
        // v59/v60 removed the untyped structural prefix, so real tails and
        // detached records both start with a tag. The end-anchored footer peel
        // is the only reliable way to keep the AIQF-embedded AITQ from looking
        // like an independent prefix record; when no footer exists this is
        // simply bytes.len(), preserving detached-record behavior.
        let (mut start, end) = (
            super::combat_projectile_persist::prefix_len(bytes)?,
            footer_region_start(bytes)?,
        );
        let through_records = bytes.get(start..end).ok_or_else(|| {
            SaveLoadError::Corrupted("lifecycle record boundaries overlap".into())
        })?;
        let mut rest = through_records;
        let mut by_tag = HashMap::new();
        while let Some(tag) = rest.get(..4).filter(|tag| is_tagged_record(tag)) {
            let tag: [u8; 4] = tag.try_into().unwrap();
            let (len, footer_len) = record_lengths(tag, rest)?;
            let (record, next) = rest.split_at(len + footer_len);
            let entry = LifecycleRecord::legacy(tag, start, &record[..len], footer_len);
            if by_tag.insert(tag, entry).is_some() {
                return Err(corrupted(tag, "duplicate lifecycle record"));
            }
            start += record.len();
            rest = next;
        }
        Ok(Self::Legacy {
            by_tag,
            records_end: start,
        })
    }

    /// Index the typed schema-61 fields without materializing positional
    /// bytes. The capsule bodies are validated here so restore cannot panic
    /// on a handcrafted truncated field.
    pub(super) fn from_typed(records: &'a LifecycleRecordSnapshots) -> SaveLoadResult<Self> {
        for (tag, field) in records.typed_entries() {
            if let Some(record) = field {
                validate_typed_snapshot(tag, record)?;
            }
        }
        Ok(Self::Typed { records })
    }

    pub(super) fn get(&self, tag: &[u8; 4]) -> Option<LifecycleRecord<'a>> {
        match self {
            Self::Legacy { by_tag, .. } => by_tag.get(tag).copied(),
            Self::Typed { records } => records
                .get_typed(tag)
                .map(|record| LifecycleRecord::typed(*tag, record)),
        }
    }

    fn records_end(&self) -> usize {
        match self {
            Self::Legacy { records_end, .. } => *records_end,
            Self::Typed { .. } => 0,
        }
    }
}

fn validate_promoted<T: ?Sized>(
    tag: [u8; 4],
    record: &LifecycleRecordSnapshot,
    family: &str,
    select: impl FnOnce(&LifecycleRecordPayload) -> Option<&T>,
    validate: impl FnOnce(&T) -> SaveLoadResult<()>,
) -> SaveLoadResult<()> {
    let Some(payload) = select(&record.payload) else {
        if is_semantic_payload(&record.payload) {
            return Err(corrupted(tag, "semantic payload on the wrong record"));
        }
        return Err(corrupted(
            tag,
            format!("invalid payload representation on the promoted {family} record"),
        ));
    };
    validate(payload)
}

fn is_semantic_payload(payload: &LifecycleRecordPayload) -> bool {
    matches!(
        payload,
        LifecycleRecordPayload::BodyKinds(_)
            | LifecycleRecordPayload::ObjectOrder(_)
            | LifecycleRecordPayload::ObjectLayers(_)
            | LifecycleRecordPayload::GeometryShapes(_)
            | LifecycleRecordPayload::RepairDocks(_)
            | LifecycleRecordPayload::TransportExits(_)
            | LifecycleRecordPayload::WeaponLeeches(_)
            | LifecycleRecordPayload::WarehouseCrippling(_)
            | LifecycleRecordPayload::CleanupHazards(_)
            | LifecycleRecordPayload::PowerPlantRods(_)
            | LifecycleRecordPayload::RebuildHoles(_)
            | LifecycleRecordPayload::ProductionDoors(_)
            | LifecycleRecordPayload::StealthDetectors(_)
            | LifecycleRecordPayload::TurretAims(_)
            | LifecycleRecordPayload::StealthGrants(_)
            | LifecycleRecordPayload::InfernoFires(_)
            | LifecycleRecordPayload::GpsScramblers(_)
            | LifecycleRecordPayload::AngryMobs(_)
            | LifecycleRecordPayload::FireWalls(_)
            | LifecycleRecordPayload::HelixNapalm(_)
            | LifecycleRecordPayload::CarpetBombDrops(_)
            | LifecycleRecordPayload::NeutronSlowDeaths(_)
            | LifecycleRecordPayload::SubdualRows(_)
            | LifecycleRecordPayload::SupplyDropZones(_)
            | LifecycleRecordPayload::PlayerGeneralNames(_)
            | LifecycleRecordPayload::PointDefenseRows(_)
            | LifecycleRecordPayload::MoneyCrates(_)
            | LifecycleRecordPayload::DynamicShroud(_)
            | LifecycleRecordPayload::BattlePlans(_)
            | LifecycleRecordPayload::DockQueues(_)
            | LifecycleRecordPayload::GarrisonFirepoints(_)
            | LifecycleRecordPayload::ProjectileStreams(_)
            | LifecycleRecordPayload::AutoDeposits(_)
            | LifecycleRecordPayload::OriginalDisabled(_)
            | LifecycleRecordPayload::JetAis(_)
            | LifecycleRecordPayload::ChinookAis(_)
            | LifecycleRecordPayload::HackerIncome(_)
            | LifecycleRecordPayload::CombatProjectiles(_)
            | LifecycleRecordPayload::PartitionContinuation(_)
            | LifecycleRecordPayload::NativeLifecycle(_)
            | LifecycleRecordPayload::NativeDies(_)
            | LifecycleRecordPayload::SpecialPowerCooldowns(_)
            | LifecycleRecordPayload::HotkeySquads(_)
            | LifecycleRecordPayload::BoobyTraps(_)
            | LifecycleRecordPayload::WeaponSets(_)
            | LifecycleRecordPayload::AbilityHijacks(_)
            | LifecycleRecordPayload::DeliverPayloads(_)
            | LifecycleRecordPayload::AiTeams(_)
            | LifecycleRecordPayload::ObjectModuleXfer(_)
            | LifecycleRecordPayload::ObjectXfer(_)
            | LifecycleRecordPayload::ModuleRuntimes(_)
            | LifecycleRecordPayload::ScoreKeepers(_)
            | LifecycleRecordPayload::BridgeBehavior(_)
    )
}

fn validate_typed_snapshot(tag: [u8; 4], record: &LifecycleRecordSnapshot) -> SaveLoadResult<()> {
    if &tag == b"NDIE" {
        return validate_promoted(
            tag,
            record,
            "native-die",
            |payload| match payload {
                LifecycleRecordPayload::NativeDies(record) => Some(record),
                _ => None,
            },
            |row| super::native_die_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"SPCD" {
        return validate_promoted(
            tag,
            record,
            "special-power-cooldown",
            |payload| match payload {
                LifecycleRecordPayload::SpecialPowerCooldowns(record) => Some(record),
                _ => None,
            },
            |row| super::special_power_cooldown_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"HSQD" {
        return validate_promoted(
            tag,
            record,
            "hotkey-squad",
            |payload| match payload {
                LifecycleRecordPayload::HotkeySquads(record) => Some(record),
                _ => None,
            },
            |row| super::hotkey_squad_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"BTRY" {
        return validate_promoted(
            tag,
            record,
            "booby-trap",
            |payload| match payload {
                LifecycleRecordPayload::BoobyTraps(record) => Some(record),
                _ => None,
            },
            |row| super::booby_trap_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"WSFL" {
        return validate_promoted(
            tag,
            record,
            "weapon-set",
            |payload| match payload {
                LifecycleRecordPayload::WeaponSets(record) => Some(record),
                _ => None,
            },
            |row| super::weapon_set_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"SABL" {
        return validate_promoted(
            tag,
            record,
            "ability-hijack",
            |payload| match payload {
                LifecycleRecordPayload::AbilityHijacks(record) => Some(record),
                _ => None,
            },
            |row| super::ability_hijack_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"DPLS" {
        return validate_promoted(
            tag,
            record,
            "deliver-payload",
            |payload| match payload {
                LifecycleRecordPayload::DeliverPayloads(record) => Some(record),
                _ => None,
            },
            |row| super::deliver_payload_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"TMAI" {
        return validate_promoted(
            tag,
            record,
            "AI-team",
            |payload| match payload {
                LifecycleRecordPayload::AiTeams(record) => Some(record),
                _ => None,
            },
            |row| super::ai_team_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"OXFR" {
        return validate_promoted(
            tag,
            record,
            "object-module-xfer",
            |payload| match payload {
                LifecycleRecordPayload::ObjectModuleXfer(record) => Some(record),
                _ => None,
            },
            |row| super::object_module_xfer_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"OXOB" {
        return validate_promoted(
            tag,
            record,
            "object-xfer",
            |payload| match payload {
                LifecycleRecordPayload::ObjectXfer(record) => Some(record),
                _ => None,
            },
            |row| super::object_xfer_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"MSRT" {
        return validate_promoted(
            tag,
            record,
            "module-runtime",
            |payload| match payload {
                LifecycleRecordPayload::ModuleRuntimes(record) => Some(record),
                _ => None,
            },
            |row| super::module_runtime_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"SCKP" {
        return validate_promoted(
            tag,
            record,
            "score-keeper",
            |payload| match payload {
                LifecycleRecordPayload::ScoreKeepers(record) => Some(record),
                _ => None,
            },
            |row| super::score_keeper_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"BRBH" {
        return validate_promoted(
            tag,
            record,
            "bridge-behavior",
            |payload| match payload {
                LifecycleRecordPayload::BridgeBehavior(record) => Some(record),
                _ => None,
            },
            |row| super::bridge_behavior_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"CPRJ" {
        return validate_promoted(
            tag,
            record,
            "combat-projectile",
            |payload| match payload {
                LifecycleRecordPayload::CombatProjectiles(record) => Some(record),
                _ => None,
            },
            |row| super::combat_projectile_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"PCOI" {
        return validate_promoted(
            tag,
            record,
            "partition-continuation",
            |payload| match payload {
                LifecycleRecordPayload::PartitionContinuation(record) => Some(record),
                _ => None,
            },
            |row| super::partition_continuation_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"NLFC" {
        return validate_promoted(
            tag,
            record,
            "native-lifecycle",
            |payload| match payload {
                LifecycleRecordPayload::NativeLifecycle(record) => Some(record),
                _ => None,
            },
            |row| super::native_lifecycle_persist::validate_typed_payload(record.version, row),
        );
    }
    if &tag == b"BDKD" {
        return validate_promoted(
            tag,
            record,
            "Body-kind",
            |payload| match payload {
                LifecycleRecordPayload::BodyKinds(records) => Some(records),
                _ => None,
            },
            super::body_kind_persist::validate_typed_payload,
        );
    }
    if &tag == b"OLST" {
        return validate_promoted(
            tag,
            record,
            "Object-order",
            |payload| match payload {
                LifecycleRecordPayload::ObjectOrder(order) => Some(order),
                _ => None,
            },
            super::object_order_persist::validate_typed_payload,
        );
    }
    if &tag == b"OLYR" {
        return validate_promoted(
            tag,
            record,
            "Object-layer",
            |payload| match payload {
                LifecycleRecordPayload::ObjectLayers(records) => Some(records),
                _ => None,
            },
            super::object_layer_persist::validate_typed_payload,
        );
    }
    if &tag == b"GMSH" {
        return validate_promoted(
            tag,
            record,
            "geometry",
            |payload| match payload {
                LifecycleRecordPayload::GeometryShapes(records) => Some(records),
                _ => None,
            },
            super::geometry_shape_persist::validate_typed_payload,
        );
    }
    if &tag == b"RDCK" {
        return validate_promoted(
            tag,
            record,
            "repair-dock",
            |payload| match payload {
                LifecycleRecordPayload::RepairDocks(records) => Some(records),
                _ => None,
            },
            super::repair_dock_persist::validate_typed_payload,
        );
    }
    if &tag == b"TXEB" {
        return validate_promoted(
            tag,
            record,
            "transport-exit",
            |payload| match payload {
                LifecycleRecordPayload::TransportExits(records) => Some(records),
                _ => None,
            },
            super::transport_exit_persist::validate_typed_payload,
        );
    }
    if &tag == b"WLCH" {
        return validate_promoted(
            tag,
            record,
            "weapon-leech",
            |payload| match payload {
                LifecycleRecordPayload::WeaponLeeches(records) => Some(records),
                _ => None,
            },
            super::weapon_leech_persist::validate_typed_payload,
        );
    }
    if &tag == b"WHCR" {
        return validate_promoted(
            tag,
            record,
            "warehouse-crippling",
            |payload| match payload {
                LifecycleRecordPayload::WarehouseCrippling(records) => Some(records),
                _ => None,
            },
            super::warehouse_crippling_persist::validate_typed_payload,
        );
    }
    if &tag == b"CLHA" {
        return validate_promoted(
            tag,
            record,
            "cleanup-hazard",
            |payload| match payload {
                LifecycleRecordPayload::CleanupHazards(records) => Some(records),
                _ => None,
            },
            super::cleanup_hazard_persist::validate_typed_payload,
        );
    }
    if &tag == b"PDRP" {
        return validate_promoted(
            tag,
            record,
            "production-door",
            |payload| match payload {
                LifecycleRecordPayload::ProductionDoors(records) => Some(records),
                _ => None,
            },
            super::production_door_persist::validate_typed_payload,
        );
    }
    if &tag == b"SDEN" {
        return validate_promoted(
            tag,
            record,
            "stealth-detector",
            |payload| match payload {
                LifecycleRecordPayload::StealthDetectors(records) => Some(records),
                _ => None,
            },
            super::stealth_detector_persist::validate_typed_payload,
        );
    }
    if &tag == b"INFR" {
        return validate_promoted(
            tag,
            record,
            "inferno-fire",
            |payload| match payload {
                LifecycleRecordPayload::InfernoFires(record) => Some(record),
                _ => None,
            },
            super::inferno_fire_persist::validate_typed_payload,
        );
    }
    if &tag == b"GPSG" {
        return validate_promoted(
            tag,
            record,
            "GPS-scrambler",
            |payload| match payload {
                LifecycleRecordPayload::GpsScramblers(record) => Some(record),
                _ => None,
            },
            super::gps_scrambler_persist::validate_typed_payload,
        );
    }
    if &tag == b"AMOB" {
        return validate_promoted(
            tag,
            record,
            "angry-mob",
            |payload| match payload {
                LifecycleRecordPayload::AngryMobs(record) => Some(record),
                _ => None,
            },
            super::angry_mob_persist::validate_typed_payload,
        );
    }
    if &tag == b"FWAL" {
        return validate_promoted(
            tag,
            record,
            "firewall",
            |payload| match payload {
                LifecycleRecordPayload::FireWalls(record) => Some(record),
                _ => None,
            },
            super::firewall_persist::validate_typed_payload,
        );
    }
    if &tag == b"FSGM" {
        return validate_promoted(
            tag,
            record,
            "helix-napalm",
            |payload| match payload {
                LifecycleRecordPayload::HelixNapalm(record) => Some(record),
                _ => None,
            },
            super::helix_napalm_persist::validate_typed_payload,
        );
    }
    if &tag == b"CBPD" {
        return validate_promoted(
            tag,
            record,
            "carpet-bomb",
            |payload| match payload {
                LifecycleRecordPayload::CarpetBombDrops(record) => Some(record),
                _ => None,
            },
            super::carpet_bomb_persist::validate_typed_payload,
        );
    }
    if &tag == b"NMSD" {
        return validate_promoted(
            tag,
            record,
            "neutron-slow-death",
            |payload| match payload {
                LifecycleRecordPayload::NeutronSlowDeaths(record) => Some(record),
                _ => None,
            },
            super::neutron_slow_death_persist::validate_typed_payload,
        );
    }
    if &tag == b"SUBD" {
        return validate_promoted(
            tag,
            record,
            "subdual",
            |payload| match payload {
                LifecycleRecordPayload::SubdualRows(records) => Some(records),
                _ => None,
            },
            super::subdual_persist::validate_typed_payload,
        );
    }
    if &tag == b"OCLT" {
        return validate_promoted(
            tag,
            record,
            "supply-drop",
            |payload| match payload {
                LifecycleRecordPayload::SupplyDropZones(record) => Some(record),
                _ => None,
            },
            super::supply_drop_persist::validate_typed_payload,
        );
    }
    if &tag == b"PGNM" {
        return validate_promoted(
            tag,
            record,
            "player-general-name",
            |payload| match payload {
                LifecycleRecordPayload::PlayerGeneralNames(records) => Some(records),
                _ => None,
            },
            super::special_power_cooldown_persist::validate_player_general_names,
        );
    }
    if &tag == b"PDLS" {
        return validate_promoted(
            tag,
            record,
            "point-defense",
            |payload| match payload {
                LifecycleRecordPayload::PointDefenseRows(records) => Some(records),
                _ => None,
            },
            super::point_defense_persist::validate_typed_payload,
        );
    }
    if &tag == b"MCRT" {
        return validate_promoted(
            tag,
            record,
            "money-crate",
            |payload| match payload {
                LifecycleRecordPayload::MoneyCrates(record) => Some(record),
                _ => None,
            },
            super::money_crate_persist::validate_typed_payload,
        );
    }
    if &tag == b"DSCR" {
        return validate_promoted(
            tag,
            record,
            "dynamic-shroud",
            |payload| match payload {
                LifecycleRecordPayload::DynamicShroud(record) => Some(record),
                _ => None,
            },
            super::dynamic_shroud_persist::validate_typed_payload,
        );
    }
    if &tag == b"BPPL" {
        return validate_promoted(
            tag,
            record,
            "battle-plan",
            |payload| match payload {
                LifecycleRecordPayload::BattlePlans(record) => Some(record),
                _ => None,
            },
            super::battle_plan_persist::validate_typed_payload,
        );
    }
    if &tag == b"DCKQ" {
        return validate_promoted(
            tag,
            record,
            "dock-queue",
            |payload| match payload {
                LifecycleRecordPayload::DockQueues(record) => Some(record),
                _ => None,
            },
            super::dock_queue_persist::validate_typed_payload,
        );
    }
    if &tag == b"GFPT" {
        return validate_promoted(
            tag,
            record,
            "garrison-firepoint",
            |payload| match payload {
                LifecycleRecordPayload::GarrisonFirepoints(records) => Some(records),
                _ => None,
            },
            super::garrison_firepoint_persist::validate_typed_payload,
        );
    }
    if &tag == b"ODIS" {
        return validate_promoted(
            tag,
            record,
            "original-disabled",
            |payload| match payload {
                LifecycleRecordPayload::OriginalDisabled(record) => Some(record),
                _ => None,
            },
            |typed| super::original_disabled_persist::validate_typed_payload(record.version, typed),
        );
    }
    if &tag == b"ADPS" {
        return validate_promoted(
            tag,
            record,
            "auto-deposit",
            |payload| match payload {
                LifecycleRecordPayload::AutoDeposits(record) => Some(record),
                _ => None,
            },
            super::auto_deposit_persist::validate_typed_payload,
        );
    }
    if &tag == b"PJST" {
        return validate_promoted(
            tag,
            record,
            "projectile-stream",
            |payload| match payload {
                LifecycleRecordPayload::ProjectileStreams(records) => Some(records),
                _ => None,
            },
            super::projectile_stream_persist::validate_typed_payload,
        );
    }
    if &tag == b"JTAI" {
        return validate_promoted(
            tag,
            record,
            "JetAI",
            |payload| match payload {
                LifecycleRecordPayload::JetAis(record) => Some(record),
                _ => None,
            },
            super::jet_ai_persist::validate_typed_payload,
        );
    }
    if &tag == b"CHNK" {
        return validate_promoted(
            tag,
            record,
            "ChinookAI",
            |payload| match payload {
                LifecycleRecordPayload::ChinookAis(record) => Some(record),
                _ => None,
            },
            super::chinook_ai_persist::validate_typed_payload,
        );
    }
    if &tag == b"HKIN" {
        return validate_promoted(
            tag,
            record,
            "hacker-income",
            |payload| match payload {
                LifecycleRecordPayload::HackerIncome(record) => Some(record),
                _ => None,
            },
            super::hacker_income_persist::validate_typed_payload,
        );
    }
    if &tag == b"STLG" {
        return validate_promoted(
            tag,
            record,
            "stealth-grant",
            |payload| match payload {
                LifecycleRecordPayload::StealthGrants(records) => Some(records),
                _ => None,
            },
            super::stealth_grant_persist::validate_typed_payload,
        );
    }
    if &tag == b"TRAI" {
        return validate_promoted(
            tag,
            record,
            "turret-aim",
            |payload| match payload {
                LifecycleRecordPayload::TurretAims(records) => Some(records),
                _ => None,
            },
            super::turret_aim_persist::validate_typed_payload,
        );
    }
    if &tag == b"PPRD" {
        return validate_promoted(
            tag,
            record,
            "power-plant-rods",
            |payload| match payload {
                LifecycleRecordPayload::PowerPlantRods(records) => Some(records),
                _ => None,
            },
            super::power_plant_rods_persist::validate_typed_payload,
        );
    }
    if &tag == b"RHBH" {
        return validate_promoted(
            tag,
            record,
            "rebuild-hole",
            |payload| match payload {
                LifecycleRecordPayload::RebuildHoles(records) => Some(records),
                _ => None,
            },
            super::rebuild_hole_persist::validate_typed_payload,
        );
    }
    if is_semantic_payload(&record.payload) {
        return Err(corrupted(tag, "semantic payload on the wrong record"));
    }
    match (&record.payload, &tag == b"SPCD") {
        (LifecycleRecordPayload::CountedTables(payload), true) => {
            let mut framed = Vec::with_capacity(payload.len() + 8);
            framed.extend_from_slice(&tag);
            framed.extend_from_slice(&record.version.to_le_bytes());
            framed.extend_from_slice(payload);
            let len = super::special_power_cooldown_persist::record_len(&framed)?;
            if len != framed.len() {
                return Err(corrupted(tag, "trailing counted-table bytes"));
            }
            Ok(())
        }
        (LifecycleRecordPayload::CountedTables(_), false) => Err(corrupted(
            tag,
            "counted-table payload on a length-prefixed record",
        )),
        (LifecycleRecordPayload::LengthPrefixed(payload), false) => {
            if u32::try_from(payload.len()).is_err() {
                return Err(corrupted(tag, "payload exceeds legacy u32 framing"));
            }
            Ok(())
        }
        (LifecycleRecordPayload::LengthPrefixed(_), true) => Err(corrupted(
            tag,
            "length-prefixed payload on the counted-table record",
        )),
        (
            LifecycleRecordPayload::BodyKinds(_)
            | LifecycleRecordPayload::ObjectOrder(_)
            | LifecycleRecordPayload::ObjectLayers(_)
            | LifecycleRecordPayload::GeometryShapes(_)
            | LifecycleRecordPayload::RepairDocks(_)
            | LifecycleRecordPayload::TransportExits(_)
            | LifecycleRecordPayload::WeaponLeeches(_)
            | LifecycleRecordPayload::WarehouseCrippling(_)
            | LifecycleRecordPayload::CleanupHazards(_)
            | LifecycleRecordPayload::PowerPlantRods(_)
            | LifecycleRecordPayload::RebuildHoles(_)
            | LifecycleRecordPayload::ProductionDoors(_)
            | LifecycleRecordPayload::StealthDetectors(_)
            | LifecycleRecordPayload::TurretAims(_)
            | LifecycleRecordPayload::StealthGrants(_)
            | LifecycleRecordPayload::InfernoFires(_)
            | LifecycleRecordPayload::GpsScramblers(_)
            | LifecycleRecordPayload::AngryMobs(_)
            | LifecycleRecordPayload::FireWalls(_)
            | LifecycleRecordPayload::HelixNapalm(_)
            | LifecycleRecordPayload::CarpetBombDrops(_)
            | LifecycleRecordPayload::NeutronSlowDeaths(_)
            | LifecycleRecordPayload::SubdualRows(_)
            | LifecycleRecordPayload::SupplyDropZones(_)
            | LifecycleRecordPayload::PlayerGeneralNames(_)
            | LifecycleRecordPayload::PointDefenseRows(_)
            | LifecycleRecordPayload::MoneyCrates(_)
            | LifecycleRecordPayload::DynamicShroud(_)
            | LifecycleRecordPayload::BattlePlans(_)
            | LifecycleRecordPayload::DockQueues(_)
            | LifecycleRecordPayload::GarrisonFirepoints(_)
            | LifecycleRecordPayload::ProjectileStreams(_)
            | LifecycleRecordPayload::AutoDeposits(_)
            | LifecycleRecordPayload::OriginalDisabled(_)
            | LifecycleRecordPayload::JetAis(_)
            | LifecycleRecordPayload::ChinookAis(_)
            | LifecycleRecordPayload::HackerIncome(_)
            | LifecycleRecordPayload::CombatProjectiles(_)
            | LifecycleRecordPayload::PartitionContinuation(_)
            | LifecycleRecordPayload::NativeLifecycle(_)
            | LifecycleRecordPayload::NativeDies(_)
            | LifecycleRecordPayload::SpecialPowerCooldowns(_)
            | LifecycleRecordPayload::HotkeySquads(_)
            | LifecycleRecordPayload::BoobyTraps(_)
            | LifecycleRecordPayload::WeaponSets(_)
            | LifecycleRecordPayload::AbilityHijacks(_)
            | LifecycleRecordPayload::DeliverPayloads(_)
            | LifecycleRecordPayload::AiTeams(_)
            | LifecycleRecordPayload::ObjectModuleXfer(_)
            | LifecycleRecordPayload::ObjectXfer(_)
            | LifecycleRecordPayload::ModuleRuntimes(_)
            | LifecycleRecordPayload::ScoreKeepers(_)
            | LifecycleRecordPayload::BridgeBehavior(_),
            _,
        ) => {
            unreachable!("handled above")
        }
    }
}

fn record_lengths(tag: [u8; 4], rest: &[u8]) -> SaveLoadResult<(usize, usize)> {
    // SPCD has counted tables instead of the regular payload length.
    if &tag == b"SPCD" {
        let len = super::special_power_cooldown_persist::record_len(rest)?;
        return Ok((len, 0));
    }

    let header = rest
        .get(4..12)
        .ok_or_else(|| corrupted(tag, "truncated header"))?;
    let version = u32::from_le_bytes(header[..4].try_into().unwrap());
    let payload_len = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
    let len = 12usize
        .checked_add(payload_len)
        .filter(|len| *len <= rest.len())
        .ok_or_else(|| {
            SaveLoadError::Corrupted(format!(
                "lifecycle record payload truncated ({})",
                String::from_utf8_lossy(&tag),
            ))
        })?;
    if &tag != b"OXFR" || version < 9 {
        return Ok((len, 0));
    }

    // The OXFR locator belongs to the positional record and is not preserved
    // in typed fields: named serde identity makes it unnecessary.
    let footer = rest[len..]
        .get(..8)
        .ok_or_else(|| corrupted(tag, "truncated locator"))?;
    if footer[..4] != header[4..] || &footer[4..] != b"OXFE" {
        return Err(corrupted(tag, "invalid length or footer locator"));
    }
    Ok((len, footer.len()))
}

fn is_tagged_record(tag: &[u8]) -> bool {
    matches!(
        tag,
        b"CPRJ"
            | b"PCOI"
            | b"GMSH"
            | b"BDKD"
            | b"NLFC"
            | b"ODIS"
            | b"RDCK"
            | b"OLST"
            | b"OLYR"
            | b"NDIE"
            | b"SPCD"
            | b"PGNM"
            | b"BPPL"
            | b"SUBD"
            | b"HSQD"
            | b"BTRY"
            | b"CBPD"
            | b"PDRP"
            | b"DZRP"
            | b"RHBH"
            | b"WSFL"
            | b"SABL"
            | b"TMAI"
            | b"DCKQ"
            | b"MSRT"
            | b"DPLS"
            | b"OXFR"
            | b"ADPS"
            | b"OCLT"
            | b"JTAI"
            | b"CHNK"
            | b"HKIN"
            | b"WHCR"
            | b"FSGM"
            | b"MCRT"
            | b"GPSG"
            | b"DSCR"
            | b"AMOB"
            | b"PPRD"
            | b"CLHA"
            | b"PDLS"
            | b"PJST"
            | b"TXEB"
            | b"BRBH"
            | b"OXOB"
            | b"INFR"
            | b"FWAL"
            | b"NMSD"
            | b"TRAI"
            | b"STLG"
            | b"WLCH"
            | b"SCKP"
            | b"GFPT"
            | b"SDEN"
            | b"AITQ"
    )
}

fn corrupted(tag: [u8; 4], message: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!(
        "{} lifecycle record: {message}",
        String::from_utf8_lossy(&tag)
    ))
}

/// One end-anchored footer frame located by [`LifecycleFooters`].
#[derive(Clone, Copy)]
pub(super) struct LifecycleFooter<'a> {
    /// Start of the complete frame span `payload + trailer` in the source blob.
    pub(super) start: usize,
    /// End of the complete frame span in the source blob.
    pub(super) end: usize,
    /// `u32` version for 12-byte trailers; `0` for the versionless SINI/PTSC
    /// 8-byte trailers.
    pub(super) version: u32,
    pub(super) payload: &'a [u8],
}

/// Index the end-anchored footer frames so each owner reads its tag directly
/// instead of peeling every later footer positionally.
#[derive(Default)]
pub(super) struct LifecycleFooters<'a> {
    bytes: &'a [u8],
    by_tag: HashMap<[u8; 4], LifecycleFooter<'a>>,
}

impl<'a> LifecycleFooters<'a> {
    /// Peels the canonical footer sequence back-to-front for the boundary,
    /// then labels every frame by tag so readers skip the onion entirely.
    pub(super) fn parse(bytes: &'a [u8]) -> SaveLoadResult<Self> {
        let end = footer_region_start(bytes)?;
        let mut footers = Self {
            bytes,
            by_tag: HashMap::new(),
        };
        let mut pos = bytes.len();
        while pos > end {
            let tag: [u8; 4] = bytes
                .get(pos - 4..pos)
                .filter(|_| pos - 4 >= end)
                .map(|tag| tag.try_into().unwrap())
                .ok_or_else(|| SaveLoadError::Corrupted("lifecycle footer truncated tag".into()))?;
            if !is_footer_tag(&tag) {
                return Err(footer_corrupted(tag, "unknown lifecycle footer"));
            }
            // SINI/PTSC trailers are `u32 len + tag`; the rest carry a version.
            let trailer = if matches!(&tag, b"SINI" | b"PTSC") {
                8
            } else {
                12
            };
            let trailer_start = pos
                .checked_sub(trailer)
                .filter(|start| *start >= end)
                .ok_or_else(|| footer_corrupted(tag, "truncated footer trailer"))?;
            let version = if trailer == 12 {
                u32::from_le_bytes(bytes[trailer_start..trailer_start + 4].try_into().unwrap())
            } else {
                0
            };
            let length = u32::from_le_bytes(bytes[pos - 8..pos - 4].try_into().unwrap()) as usize;
            let payload_start = trailer_start
                .checked_sub(length)
                .filter(|start| *start >= end)
                .ok_or_else(|| footer_corrupted(tag, "truncated footer payload"))?;
            let footer = LifecycleFooter {
                start: payload_start,
                end: pos,
                version,
                payload: &bytes[payload_start..trailer_start],
            };
            if footers.by_tag.insert(tag, footer).is_some() {
                return Err(footer_corrupted(tag, "duplicate lifecycle footer"));
            }
            pos = payload_start;
        }
        Ok(footers)
    }

    pub(super) fn get(&self, tag: &[u8; 4]) -> Option<LifecycleFooter<'a>> {
        self.by_tag.get(tag).copied()
    }

    /// Everything before `footer`'s frame — the slice an earlier peel layer
    /// would have forwarded.
    pub(super) fn prefix_before(&self, footer: LifecycleFooter<'a>) -> &'a [u8] {
        &self.bytes[..footer.start]
    }

    /// Start of the footer region — the first present frame's start, or the
    /// blob end when no footer is present.
    pub(super) fn region_start(&self) -> usize {
        self.by_tag
            .values()
            .map(|footer| footer.start)
            .min()
            .unwrap_or(self.bytes.len())
    }

    /// Start of the first present frame at or after `tag` in canonical wire
    /// order — the boundary the retired `<successor>::suffix_start` returned.
    pub(super) fn start_at_or_after(&self, tag: &[u8; 4]) -> usize {
        let order = FOOTER_ORDER
            .iter()
            .position(|known| *known == tag)
            .expect("start_at_or_after requires a footer tag");
        FOOTER_ORDER[order..]
            .iter()
            .filter_map(|known| self.by_tag.get(*known))
            .map(|footer| footer.start)
            .min()
            .unwrap_or(self.bytes.len())
    }
}

fn is_footer_tag(tag: &[u8; 4]) -> bool {
    matches!(
        tag,
        b"NMLF"
            | b"AIQF"
            | b"A10F"
            | b"BDRF"
            | b"GOTS"
            | b"APRO"
            | b"CPAD"
            | b"CPAT"
            | b"SLSR"
            | b"PTSC"
            | b"SINI"
    )
}

fn footer_corrupted(tag: [u8; 4], message: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!(
        "{} lifecycle footer: {message}",
        String::from_utf8_lossy(&tag)
    ))
}

/// Canonical footer order on the wire, innermost (records-adjacent) first.
/// Every layer is optional; the peel walks back-to-front so each tag is
/// checked exactly where the retired `suffix_start` chain checked it.
const FOOTER_ORDER: &[&[u8; 4]] = &[
    b"NMLF", b"AIQF", b"A10F", b"BDRF", b"GOTS", b"APRO", b"CPAT", b"CPAD", b"SLSR", b"PTSC",
    b"SINI",
];

/// Locate the footer region start by peeling each canonical tag in reverse
/// wire order, applying the same trailer rules the per-module chain applied.
fn footer_region_start(bytes: &[u8]) -> SaveLoadResult<usize> {
    let mut pos = bytes.len();
    for &tag in FOOTER_ORDER.iter().rev() {
        pos = peel_footer(tag, bytes, pos)?;
    }
    Ok(pos)
}

/// If `bytes[..pos]` ends with `tag`'s trailer, validate it per the owning
/// module's rules and return the frame start; otherwise leave `pos` untouched.
fn peel_footer(tag: &[u8; 4], bytes: &[u8], pos: usize) -> SaveLoadResult<usize> {
    let prefix = &bytes[..pos];
    if !prefix.ends_with(tag) {
        return Ok(pos);
    }
    let corrupted = |message: &str| SaveLoadError::Corrupted(message.to_owned());
    match tag {
        // 8-byte versionless trailer: `u32 size + tag`.
        b"SINI" => {
            let footer = pos
                .checked_sub(8)
                .ok_or_else(|| corrupted("truncated initial Skirmish admission footer"))?;
            let size = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap()) as usize;
            if size > 1024 * 1024 * 2 || size % 2 != 0 {
                return Err(corrupted("invalid initial Skirmish admission length"));
            }
            let start = footer
                .checked_sub(size)
                .ok_or_else(|| corrupted("truncated initial Skirmish admission"))?;
            let _ = super::initial_skirmish::decode_admission(&prefix[start..footer])?;
            Ok(start)
        }
        b"PTSC" => {
            if pos < 8 {
                return Err(corrupted("Players/teams footer truncated"));
            }
            let size = u32::from_le_bytes(prefix[pos - 8..pos - 4].try_into().unwrap()) as usize;
            pos.checked_sub(
                size.checked_add(8)
                    .ok_or_else(|| corrupted("Players/teams footer length overflow"))?,
            )
            .ok_or_else(|| corrupted("Players/teams payload truncated"))
        }
        // 12-byte trailer: `u32 version + u32 len + tag`.
        b"SLSR" => {
            let footer = pos
                .checked_sub(12)
                .ok_or_else(|| corrupted("side script continuation: truncated footer"))?;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            if version != 1 || length == 0 || length > 4 * 1024 * 1024 * 2 || length % 2 != 0 {
                return Err(corrupted(
                    "side script continuation: invalid version or payload length",
                ));
            }
            footer
                .checked_sub(length)
                .ok_or_else(|| corrupted("side script continuation: truncated payload"))
        }
        b"CPAD" => {
            if pos < 16 {
                return Err(corrupted("invalid CPAD footer"));
            }
            let footer = pos - 12;
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            footer
                .checked_sub(length)
                .ok_or_else(|| corrupted("invalid CPAD length"))
        }
        b"CPAT" => {
            let invalid = || corrupted("invalid CPAT particle attachments");
            let footer = pos.checked_sub(12).ok_or_else(invalid)?;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            let start = footer.checked_sub(length).ok_or_else(invalid)?;
            if version != 1 || length < 4 || prefix[..start].ends_with(tag) {
                return Err(invalid());
            }
            Ok(start)
        }
        b"APRO" => {
            let invalid = || corrupted("invalid APRO Academy framing");
            let footer = pos.checked_sub(12).ok_or_else(invalid)?;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            let start = footer.checked_sub(length).ok_or_else(invalid)?;
            if version != 1 || length < 4 || prefix[..start].ends_with(tag) {
                return Err(invalid());
            }
            Ok(start)
        }
        b"GOTS" => {
            let invalid = || corrupted("invalid garrison team identity capsule");
            if pos < 12 {
                return Err(invalid());
            }
            let footer = pos - 12;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            let start = footer.checked_sub(length).ok_or_else(invalid)?;
            if version != 1 || length == 0 || prefix[..start].ends_with(tag) {
                return Err(invalid());
            }
            Ok(start)
        }
        b"BDRF" => {
            let footer = pos
                .checked_sub(12)
                .ok_or_else(|| corrupted("Body rules footer truncated"))?;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let len =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            if version != 1 || len != 9 {
                return Err(corrupted("invalid Body rules version/length"));
            }
            let start = footer
                .checked_sub(len)
                .ok_or_else(|| corrupted("Body rules payload truncated"))?;
            if prefix[..start].ends_with(tag) {
                return Err(corrupted("duplicate Body rules frame"));
            }
            let _ = super::body_rules_persist::decode_policy(&prefix[start..footer])?;
            Ok(start)
        }
        b"A10F" => {
            let corrupted_a10 = |m: &str| SaveLoadError::Corrupted(m.to_owned());
            if pos < 12 {
                return Err(corrupted_a10("A10 capsule footer truncated"));
            }
            let footer = pos - 12;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            if version != 2 {
                return Err(corrupted_a10(&format!(
                    "unsupported A10 capsule version {version}"
                )));
            }
            let len =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            if len > 16 * 1024 * 1024 {
                return Err(corrupted_a10("A10 capsule exceeds size limit"));
            }
            let start = footer
                .checked_sub(len)
                .ok_or_else(|| corrupted_a10("A10 capsule length underflow"))?;
            if prefix[..start].ends_with(tag) {
                return Err(corrupted_a10("duplicate A10 registry capsule"));
            }
            super::a10_flight_persist::validate_capsule_payload(&prefix[start..footer])?;
            Ok(start)
        }
        b"AIQF" => {
            let invalid = || corrupted("invalid AIQF footer");
            if pos < 12 {
                return Err(invalid());
            }
            let footer = pos - 12;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            let start = footer.checked_sub(length).ok_or_else(invalid)?;
            if version != 1 {
                return Err(invalid());
            }
            Ok(start)
        }
        b"NMLF" => {
            let invalid = || corrupted("invalid named unit history framing");
            let footer = pos.checked_sub(12).ok_or_else(invalid)?;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            let start = footer.checked_sub(length).ok_or_else(invalid)?;
            if version != 1 || length < 4 || prefix[..start].ends_with(tag) {
                return Err(invalid());
            }
            Ok(start)
        }
        _ => unreachable!("peel order covers every footer tag"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn append(bytes: &mut Vec<u8>, tag: &[u8; 4], version: u32, payload: &[u8]) {
        bytes.extend_from_slice(tag);
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(payload);
    }

    #[test]
    fn object_module_locator_preserves_the_following_record_boundary() {
        let mut bytes = Vec::new();
        append(&mut bytes, b"OXFR", 9, b"STLG");
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(b"OXFE");
        let score_offset = bytes.len();
        append(&mut bytes, b"SCKP", 1, b"PPRD");
        let records = LifecycleRecords::parse(&bytes).unwrap();
        let module = records.get(b"OXFR").unwrap();
        assert_eq!(module.payload(), b"STLG");
        assert_eq!(module.range(), 0..score_offset);
        assert_eq!(records.get(b"SCKP").unwrap().payload(), b"PPRD");
        assert!(records.get(b"STLG").is_none());
        assert!(records.get(b"PPRD").is_none());

        bytes[score_offset - 1] = b'!';
        assert!(LifecycleRecords::parse(&bytes).is_err());
    }
    #[test]
    fn typed_records_round_trip_and_tail_has_no_independent_prefix_record() {
        let snapshot = crate::save_load::snapshot::WorldSnapshot::default();
        assert!(snapshot.lifecycle_records.combat_projectile.is_some());
        assert!(snapshot.lifecycle_records.object_module_xfer.is_some());
        assert!(
            !TYPED_RECORD_TAGS
                .iter()
                .any(|tag| snapshot.lifecycle_tail.starts_with(*tag)),
            "schema-61 tail must start with footer-owned bytes"
        );
        let legacy_tail = LifecycleRecords::parse(&snapshot.lifecycle_tail).unwrap();
        assert!(
            TYPED_RECORD_TAGS
                .iter()
                .all(|tag| legacy_tail.get(tag).is_none()),
            "embedded footer payload bytes are not independent typed records"
        );

        let encoded = bincode_legacy::serialize(&snapshot.lifecycle_records).unwrap();
        let decoded: LifecycleRecordSnapshots = bincode_legacy::deserialize(&encoded).unwrap();
        assert_eq!(decoded, snapshot.lifecycle_records);
    }

    #[test]
    fn schema68_legacy_lift_removes_redundant_lengths_and_reconstructs_exactly() {
        let mut bytes = super::super::combat_projectile_persist::empty_lifecycle_tail();
        append(&mut bytes, b"BDKD", 1, &0u64.to_le_bytes());
        let (typed, drained) = LifecycleRecordSnapshots::from_legacy_bytes(&bytes).unwrap();
        assert_eq!(drained, bytes.len());
        let cprj = typed.combat_projectile.as_ref().unwrap();
        assert_eq!(cprj.version, 10);
        assert!(matches!(
            cprj.payload,
            LifecycleRecordPayload::CombatProjectiles(_)
        ));
        assert!(cprj.opaque_payload_bytes().is_none());
        assert!(matches!(
            typed.body_kinds.as_ref().unwrap().payload,
            LifecycleRecordPayload::BodyKinds(ref rows) if rows.is_empty()
        ));
        assert_eq!(typed.to_legacy_bytes().unwrap(), bytes);
    }

    #[test]
    fn malformed_typed_body_rejects_before_restore_mutates_receiver() {
        let mut snapshot = crate::save_load::snapshot::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .expect("default typed combat projectile")
            .payload = LifecycleRecordPayload::CountedTables(Vec::new());
        let mut receiving = crate::game_logic::GameLogic::new();
        receiving.frame = 913;
        let error = crate::save_load::snapshot::SnapshotBuilder::new()
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(error.to_string().contains("CPRJ"), "{error}");
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }
}
