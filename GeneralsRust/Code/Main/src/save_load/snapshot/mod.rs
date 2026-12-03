//! World snapshot / Xfer residual for host save/load.
//!
//! # Wave 79 Drawable residual fields
//!
//! `ObjectStatusSnapshot.camo_stealth_look` freezes C++ `Drawable::m_stealthLook`
//! ordinal residual (`Object::camo_stealth_look`) so mid-flight CamoNetting /
//! Camouflage looks survive save/load.
//!
//! # Secondary weapon residual (2026-07-12)
//!
//! Host `Object` gained `secondary_weapon` + `active_weapon_slot` for combat /
//! FlashBang / TOW residual paths. Snapshot capture previously only stored
//! primary in `weapons[0]` and restore never rebound secondary — load desynced
//! dual-slot combat and lost upgrade-equipped secondaries.
//!
//! Closed residual layout (not full C++ WeaponSet Xfer table):
//! - `weapons[0]` = primary, `weapons[1]` = secondary when present
//! - secondary-only uses a zero-damage primary pad so secondary stays at index 1
//! - `ObjectStatusSnapshot.active_weapon_slot` survives player weapon-toggle
//!
//! # Special-power strike residual (2026-07-12)
//!
//! Host `HostSpecialPowerStrikeRegistry` queues DaisyCutter / A10 / ScudStorm /
//! ParticleCannon / NuclearMissile / AnthraxBomb / SpectreGunship / CarpetBomb /
//! ArtilleryBarrage / CruiseMissile impacts with a multi-frame delay (nuke also
//! spawns residual radiation; anthrax also spawns residual toxin; carpet bomb
//! multi-point line damage; artillery multi-shell scatter damage; cruise missile
//! loft then MOAB area damage).
//! Without snapshot persistence, save mid-flight dropped the pending strike
//! and impact never fired after load.
//!
//! Closed residual layout:
//! - `WorldSnapshot.special_power_strikes` stores `next_id` + all strike records
//!   (queued / completed / cancelled), including absolute `impact_frame`
//! - restore rebinds registry so remaining delay continues and area damage still applies
//! - `WorldSnapshot.combat_particles` optionally stores active host particle systems
//!   (template name + pose + spawn frame; not full W3D GPU particle state)
//!
//! # Host upgrade research residual (2026-07-12)
//!
//! Host `HostUpgradeRegistry` records QueueUpgrade → research complete honesty for
//! CaptureBuilding / FlashBang / TOW / SupplyLines. Player `queued_upgrades` already
//! survived via `PlayerSnapshot.research_queue`, but the host registry (pending ids,
//! source object, honesty flags) was live-only — mid-flight save dropped residual
//! queue honesty and could desync complete bookkeeping after load.
//!
//! Closed residual layout:
//! - `WorldSnapshot.host_upgrades` stores `next_id` + all research records
//!   (queued / completed / cancelled) including `queue_frame` / `complete_frame`
//! - restore rebinds registry + `pending_index` so mid-research entries complete
//!   on the next `update_player_upgrades` with unlocks still applied
//!
//! Still residual (fail-closed, not claimed):
//! - Full retail OCL / aircraft / beam / multiplayer superweapon Xfer tables
//! - Full retail Upgrade.ini BuildTime / ProductionUpdate research timers
//! - Full C++ per-module WeaponSet / SpecialPowerModule / Upgrade Xfer tables

// Wave 956: host_object/host_objects authority dual-read seal.
//! Wave 957: host_object/host_objects authority dual-read seal.

mod a10_flight_persist;
mod ai;
mod battle_plan_persist;
pub(crate) use battle_plan_persist::{
    BattlePlanDoorStateSnapshot, BattlePlanRegistrySnapshot, BattlePlanSelectionSnapshot,
};
mod body_rules_persist;
mod builder;
mod camera_continuation;
pub use camera_continuation::CameraContinuationSnapshot;
pub(crate) use camera_continuation::{
    read_native_camera_continuation, read_owned_session_camera, write_native_camera_continuation,
};

mod ability_hijack_persist;
mod booby_trap_persist;
pub(crate) use booby_trap_persist::{
    BoobyTrapPlantSnapshot, BoobyTrapPlanterFrameSnapshot, BoobyTrapRecordSnapshot,
};
mod carpet_bomb_persist;
mod client_drawable;
mod game_client_save;
mod game_state;
mod hotkey_squad_persist;
pub mod lifecycle_envelope;
mod lifecycle_footers;
mod lifecycle_records;
mod lifecycle_tail;
mod load_post_process;
mod object;
pub(crate) mod persist_v18;
mod player;
mod player_upgrade_persist;
mod production_door_persist;
mod rebuild_hole_persist;
mod receiving_template;
mod restore;
mod special_power_cooldown_persist;
mod special_powers;
mod subdual_persist;
mod weapon_set_persist;
mod world_codec;

pub(crate) mod ai_player_queue_persist;
mod ai_team_persist;
mod angry_mob_persist;
mod attack_state_persist;
mod auto_deposit_persist;
pub(crate) use auto_deposit_persist::{BlackMarketRegistrySnapshot, OilDerrickRegistrySnapshot};
mod bridge_behavior_persist;
#[cfg(test)]
pub(crate) use bridge_behavior_persist::mutate_saved_bridge_bindings_for_test;
mod chinook_ai_persist;
mod cleanup_hazard_persist;
mod combat_particle_attachment_persist;
mod construction_completion_persist;
mod deliver_payload_persist;
mod dock_queue_persist;
mod dynamic_shroud_persist;
mod face_state_persist;
mod firewall_persist;
mod garrison_firepoint_persist;
mod garrison_team_identity_persist;
mod gps_scrambler_persist;
mod guard_state_persist;
mod hacker_income_persist;
pub(crate) use hacker_income_persist::{HackerIncomeRegistrySnapshot};
mod helix_napalm_persist;
mod inferno_fire_persist;
mod jet_ai_persist;
mod module_runtime_persist;
mod money_crate_persist;
mod neutron_slow_death_persist;
mod object_module_xfer_persist;
mod object_xfer_persist;
mod point_defense_persist;
mod power_plant_rods_persist;
pub(crate) mod projectile_stream_persist;
mod score_keeper_persist;
mod script_lists_persist;
mod stealth_detector_persist;
mod stealth_grant_persist;
mod supply_drop_persist;
mod transport_exit_persist;
mod turret_aim_persist;
mod warehouse_crippling_persist;
mod weapon_leech_persist;

pub(crate) mod initial_skirmish;
mod particle_system_save;
mod player_team_chunks;
mod player_team_persist;
mod terrain_visual_save;

mod terrain;
mod types;
mod w3d_ghost_save;
mod xfer_helpers;

#[cfg(test)]
mod lifecycle_save_file;
#[cfg(test)]
mod tests;
pub use ai::*;
pub use ai_team_persist::AiTeamRecordSnapshot;
pub use object_module_xfer_persist::ObjectModuleXferRecordSnapshot;
pub use object_xfer_persist::ObjectXferRecordSnapshot;
pub use generals_sim::angry_mob::{AngryMobRecordSnapshot, AngryMobSnapshot};
pub use firewall_persist::{FireWallRecordSnapshot, FireWallSegmentSnapshot, FireWallSnapshot};
pub use helix_napalm_persist::{HelixFirestormSnapshot, HelixNapalmRecordSnapshot};
pub use body_kind_persist::{BodyKindRecordSnapshot, BodyKindSnapshot};
pub use carpet_bomb_persist::{CarpetBombDropSnapshot, CarpetBombRecordSnapshot};
pub use cleanup_hazard_persist::CleanupHazardRecordSnapshot;
pub use builder::*;
pub use client_drawable::*;
#[cfg(feature = "game_client")]
pub(crate) use game_client_save::capture_game_client_archive_excluding_owned;
pub use game_client_save::{
    CHUNK_GAME_CLIENT, GameClientArchive, capture_game_client_archive,
    restore_game_client_from_archive, restore_objectless_from_client_drawables,
    validate_game_client_archive,
};
pub use game_state::*;
pub use generals_sim::shroud::{
    ShroudCellSnapshot, ShroudGridSnapshot, ShroudPendingUndoRevealSnapshot, ShroudSnapshot,
};
pub use geometry_shape_persist::{
    GeometryShapeRecordSnapshot, GeometryShapeSnapshot, GeometryTypeSnapshot,
};
pub(crate) use hotkey_squad_persist::apply_control_groups_to_logic;
pub use gps_scrambler_persist::{GpsScramblerRecordSnapshot, GpsScramblerSnapshot};
pub use inferno_fire_persist::{InfernoFireRecordSnapshot, InfernoFireZoneSnapshot};
pub use hotkey_squad_persist::{
    ClientSaveState, ControlGroupSave, read_typed_control_groups, typed_control_groups_record,
};
pub use neutron_slow_death_persist::{
    NeutronSlowDeathFieldSnapshot, NeutronSlowDeathMetaSnapshot, NeutronSlowDeathRecordSnapshot,
};
pub use subdual_persist::SubdualRecordSnapshot;
pub use supply_drop_persist::{
    SupplyDropZoneNextDropSnapshot, SupplyDropZoneRegistrySnapshot,
};
pub use special_power_cooldown_persist::PlayerGeneralNameSnapshot;
pub use combat_particle_attachment_persist::CombatParticleAttachmentRow;
pub use construction_completion_persist::ConstructionCompletionRow;
pub use lifecycle_footers::{
    A10FlightFooterSnapshot, AiPlayerQueueFooterSnapshot, BodyRulesFooterSnapshot,
    BodyRulesPayloadSnapshot, CombatParticleAttachmentsFooterSnapshot,
    ConstructionCompletionFooterSnapshot, GarrisonTeamIdentityFooterSnapshot,
    LifecycleFooterSnapshots,
    PlayerAcademyFooterSnapshot,
};
pub use lifecycle_records::{
    LifecycleRecordPayload, LifecycleRecordSnapshot, LifecycleRecordSnapshots,
};
pub use lifecycle_tail::{
    ContainLink, LifecycleTail, ProducerLink, apply_lifecycle_tail_to_host, capture_lifecycle_tail,
};
pub use object::*;
pub use object_layer_persist::ObjectLayerRecordSnapshot;
pub use particle_system_save::{
    CHUNK_PARTICLE_SYSTEM, ParticleSystemManagerArchive, capture_particle_system_archive,
    restore_particle_system_from_archive,
};
pub use persist_v18::{CameraPersist, TacticalViewPersist, WorldPersistV18};
pub use player::*;
pub use player_team_chunks::{
    PlayerTeamChunks, apply_pending as apply_pending_player_team_chunks,
    stamp_from_live as stamp_player_team_chunks,
};
pub(crate) use player_team_chunks::{
    bind_chunks_to_world as bind_player_team_chunks,
    chunks_from_world as player_team_chunks_from_world, validate_host_alliances,
};
pub use player_team_persist::{PlayersChunkPersist, TeamFactoryChunkPersist};
pub use repair_dock_persist::RepairDockRecordSnapshot;
pub use special_powers::*;
pub use terrain::*;
pub use terrain_visual_save::{
    CHUNK_TERRAIN_VISUAL, PreparedTerrainVisual, TerrainVisualArchive,
    admit_receiving_terrain_visual, capture_receiving_terrain_visual_archive,
    prepare_receiving_terrain_visual,
};
pub use transport_exit_persist::TransportExitRecordSnapshot;
pub use types::*;
pub use w3d_ghost_save::{
    CHUNK_GHOST_OBJECT, W3DGhostObjectArchive, W3DGhostObjectManagerArchive,
    W3DRenderObjectSnapshotArchive, capture_w3d_ghost_archive, decode_w3d_ghost_archive,
};
pub use warehouse_crippling_persist::WarehouseCripplingRecordSnapshot;
pub use weapon_leech_persist::WeaponLeechRecordSnapshot;
pub(crate) use world_codec::{decode_bincode_world_snapshot, validate_decoded_world_snapshot};

mod hunt_state_persist;

mod player_academy_persist;

#[cfg(test)]
mod team_prototype_order_tests;

mod body_kind_persist;
mod combat_projectile_persist;
mod containment_admission;
mod geometry_shape_persist;
mod native_die_persist;
mod native_lifecycle_persist;
mod object_layer_persist;
mod object_order_persist;
mod original_disabled_persist;
mod partition_continuation_persist;
pub(crate) use partition_continuation_persist::{
    PartitionAffectStampSnapshot, PartitionContinuationRecordSnapshot, PartitionScalarGridSnapshot,
};
mod repair_dock_persist;

#[cfg(test)]
mod promotion_owner_tests;

pub(crate) mod base_ai_machine_persist;

mod dozer_task_module;
use dozer_task_module::DozerTaskObjectSnapshot;
