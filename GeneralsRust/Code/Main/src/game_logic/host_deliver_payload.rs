//! Host DeliverPayload cargo residual (superweapon / cargo-plane drops).
//!
//! Residual slice (playability):
//! - Models retail OCL `DeliverPayload` missions used by cargo planes
//!   (`AmericaJetCargoPlane`) and superweapon drop lists without full aircraft
//!   edge-spawn / locomotor flight / door animation GPU.
//! - After approach delay residual, spawns payload units with **DropDelay**
//!   per-item stagger (OCL DropDelay 350 ms → 11 frames) and **DropOffset**
//!   residual (Supply Drop Zone Z:-5).
//! - Primary wire: `OCL_AmericaSupplyDropZoneCrateDrop` —
//!   Transport=`AmericaJetCargoPlane`, Payload=`SupplyDropZoneCrate` × 6,
//!   PutInContainer=`AmericaCrateParachute`, DropDelay=350 ms, DeliveryDistance=410,
//!   MaxAttempts=4, DropOffset X:0 Y:0 Z:-5.
//! - Secondary honesty: America Paradrop cargo-plane DeliverPayload bookkeeping
//!   (actual infantry spawn remains in `host_paradrop`).
//!
//! Residual crate parachute fall-physics (`AmericaCrateParachute`):
//! - Spawn at B52 PreferredHeight **100** + DropOffset Y:-5 (host Y-up).
//! - Freefall until fallen `ParachuteOpenDist` **12.5**, then open chute (slower sink).
//! - `ParachuteDirectly = Yes` residual honesty (target-bunch, no lateral drift residual).
//! - PARA_COG / PARA_ATTCH bone attach residual (GeometryHeight **10** layout) +
//!   crate hang (SupplyDropZoneCrate GeometryHeight **12** height-fallback).
//!
//! Residual CreateAtEdge cargo-plane flight presentation:
//! - Edge spawn residual from residual map extent (closest edge → PreferredHeight).
//! - B52Locomotor Speed **125**/sec approach toward target; DeliveryDistance band.
//! - isCloseEnough residual (inbound + PreOpenDistance).
//! - Door residual: DoorDelay → MODELCONDITION_DOOR_1_OPENING (AVCargoPln_A2).
//! - StartAtPreferredHeight / StartAtMaxSpeed OCL honesty.
//! - calcMinTurnRadius residual (`maxSpeed / maxTurnRate`) + ConsiderNewApproach
//!   re-approach (MaxAttempts **4**, DIST_FUDGE **2.2**).
//! - isOffMap / HeadOffMap / RecoverFromOffMap residual (turn-radius hide delay).
//!
//! Residual DropVariance scatter (C++ `DeliverPayloadAIUpdate` drop pos):
//! - Supply drop OCL has **no** DropVariance → zero residual honesty (X/Y/Z **0**).
//! - ClusterMines / EMPPulse residual: X:**20** Y:**20** Z:**0**.
//! - CarpetBomb residual: X:**30** Y:**40** Z:**0**.
//! - Apply residual: when axis variance **> 0**, add `sample ∈ [-1,1] * variance`
//!   (fail-closed vs full `GameLogicRandomValueReal` stream).
//!
//! Residual VisiblePayload bomb-rack bookkeeping (A10 Thunderbolt OCL):
//! - VisibleNumBones **6**, VisibleItemsDroppedPerInterval **2**.
//! - VisibleDropBoneBaseName `WeaponA` → `WeaponA01`…`WeaponA06` residual.
//! - VisibleSubObjectBaseName `Missile` → hide `Missile01`… residual.
//! - VisiblePayloadTemplateName `A10ThunderboltMissile` /
//!   VisiblePayloadWeaponTemplate `A10ThunderboltMissileWeapon`.
//!
//! Residual SupplyDropZoneCrate geometry pack (payload object honesty):
//! - Geometry BOX Major/Minor **12**, Height **12**, IsSmall **Yes**, Mass **75**.
//! - MoneyProvided **250** residual (BuildingPickup path owned by host_money_crate).
//! - No ActiveBody MaxHealth residual (crate collide object; no body floor).
//!
//! Fail-closed honesty:
//! - Not full CreateAtEdge cargo-plane Object / full pathfinder locomotor matrix
//! - Not full AI state-machine command ignore / ultra-accurate locomotor flags
//! - Not full GameLogic RNG stream for DropVariance (host unit-sample residual closed)
//! - Not full AmericaCrateParachute container Object / W3D pristine bone extract GPU
//! - Not full VisiblePayload ThingFactory spawn / W3D showSubObject GPU bomb rack
//! - Not network DeliverPayload replication (network deferred)

use super::ObjectId;
use super::Team;
use glam::Vec3;

#[path = "host_deliver_payload/cargo_delivery.rs"]
mod cargo_delivery;
#[path = "host_deliver_payload/cargo_plane_flight.rs"]
mod cargo_plane_flight;
#[path = "host_deliver_payload/crate_parachute.rs"]
mod crate_parachute;
#[path = "host_deliver_payload/registry.rs"]
mod registry;
#[cfg(test)]
#[path = "host_deliver_payload/tests.rs"]
mod tests;

pub use generals_sim::delivery_flight::{
    HEAD_OFF_MAP_EXTENT_FUDGE, RESIDUAL_MAP_EXTENT_MAX_X, RESIDUAL_MAP_EXTENT_MAX_Z,
    RESIDUAL_MAP_EXTENT_MIN_X, RESIDUAL_MAP_EXTENT_MIN_Z, head_off_map_exit_point_residual,
    is_close_enough_to_target_squared_residual, is_off_map_residual,
};
pub(crate) use cargo_delivery::{CargoDelivery, CargoPayload};
pub use cargo_delivery::{
    HostVisiblePayloadDropEvent, HostVisiblePayloadRack, apply_drop_variance_residual,
    visible_payload_indexed_name,
};
pub use cargo_plane_flight::{
    HostCargoPlaneFlight, HostCargoPlaneFlightPhase, b52_max_speed_per_frame,
    b52_max_turn_rate_rad_per_frame, b52_min_reapproach_dist_residual,
    b52_min_turn_radius_residual, b52_recover_off_map_frames_residual,
    calc_min_turn_radius_residual, create_at_edge_spawn_residual,
    find_closest_edge_point_residual, horizontal_distance_xz, is_close_enough_to_target_residual,
    is_off_map_default_residual, reapproach_point_residual, tick_cargo_plane_approach,
    tick_cargo_plane_heading,
};
pub use crate_parachute::{
    HostCrateParachuteAttach, HostCrateParachuteBoneOffsets, cargo_crate_drop_height,
    crate_is_above_terrain, crate_parachute_attach_presentation,
    crate_parachute_crate_logic_position, crate_parachute_host_bone_offsets,
    crate_parachute_offsets_from_bones, crate_parachute_presentation_position,
    fudge_crate_parachute_start_height, should_open_crate_parachute, tick_crate_parachute_height,
};
pub use registry::{
    HostDeliverPayloadDropPlan, HostDeliverPayloadItemPlan, HostDeliverPayloadKind,
    HostDeliverPayloadMission, HostDeliverPayloadPhase, HostDeliverPayloadRegistry,
    drop_delay_frames_from_ms, residual_allowed_delivery_distance,
};

/// Logic frames per second (host fixed step).
pub const DELIVER_PAYLOAD_LOGIC_FPS: f32 = 30.0;

/// Residual cargo-plane approach delay before delivery state
/// (fail-closed vs full CreateAtEdge transit + DeliveryDistance approach).
/// ~3s @ 30 FPS — matches host paradrop / DaisyCutter family residual.
pub const CARGO_PLANE_APPROACH_DELAY_FRAMES: u32 = 90;
/// OCL superweapon bomb approach residual (Daisy/MOAB/A10 DeliverPayload).
/// Shorter than supply cargo; FuelAirBombPower impact delay is separate host path.
pub const SUPERWEAPON_OCL_BOMB_APPROACH_DELAY_FRAMES: u32 = 85; // +door 5 → 90 Daisy residual
pub const SUPERWEAPON_OCL_BOMB_DOOR_DELAY_FRAMES: u32 = 5;

// --- OCL_AmericaSupplyDropZoneCrateDrop residual constants ---

/// Retail DeliverPayload Transport.
pub const SUPPLY_DROP_CARGO_TRANSPORT: &str = "AmericaJetCargoPlane";

/// Retail DeliverPayload Payload template.
pub const SUPPLY_DROP_PAYLOAD_TEMPLATE: &str = "SupplyDropZoneCrate";

/// Residual crate template when retail SupplyDropZoneCrate is unavailable.
pub const SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE: &str = "TestSupplyDropZoneCrate";

/// Retail DeliverPayload PutInContainer (parachute container residual honesty).
pub const SUPPLY_DROP_PUT_IN_CONTAINER: &str = "AmericaCrateParachute";

/// Retail Payload count (`Payload = SupplyDropZoneCrate 6`).
pub const SUPPLY_DROP_PAYLOAD_COUNT: u32 = 6;

/// Retail DropDelay = 350 ms between items (parseDurationUnsignedInt).
pub const SUPPLY_DROP_DROP_DELAY_MS: u32 = 350;

/// DropDelay → frames at 30 FPS (350 / (1000/30) ≈ 10.5 → 11).
pub const SUPPLY_DROP_DROP_DELAY_FRAMES: u32 = 11;

/// Retail AmericaJetCargoPlane DeliverPayloadAIUpdate DoorDelay = 500 ms.
/// First wait after entering DeliveringState before first item exit.
pub const CARGO_PLANE_DOOR_DELAY_MS: u32 = 500;

/// DoorDelay → frames at 30 FPS (500 / (1000/30) = 15).
pub const CARGO_PLANE_DOOR_DELAY_FRAMES: u32 = 15;

/// Retail DeliveryDistance residual (approach geometry deferred; constant honesty).
pub const SUPPLY_DROP_DELIVERY_DISTANCE: f32 = 410.0;

/// Retail MaxAttempts residual honesty (OCL = 4).
pub const SUPPLY_DROP_MAX_ATTEMPTS: u32 = 4;

/// Retail PreOpenDistance residual honesty.
/// OCL_AmericaSupplyDropZoneCrateDrop does not set PreOpenDistance (defaults 0).
pub const SUPPLY_DROP_PRE_OPEN_DISTANCE: f32 = 0.0;

/// Retail DropOffset residual (OCL X:0 Y:0 Z:-5). Host Y-up: offset applies to Y.
pub const SUPPLY_DROP_DROP_OFFSET_X: f32 = 0.0;
pub const SUPPLY_DROP_DROP_OFFSET_Y: f32 = -5.0;
pub const SUPPLY_DROP_DROP_OFFSET_Z: f32 = 0.0;

/// Residual horizontal spacing between spawned crates (line formation).
pub const SUPPLY_DROP_CRATE_SPACING: f32 = 20.0;

/// Retail AmericaJetCargoPlane / B52Locomotor PreferredHeight (StartAtPreferredHeight).
pub const CARGO_PLANE_PREFERRED_HEIGHT: f32 = 100.0;

/// Retail AmericaCrateParachute `ParachuteOpenDist` — freefall distance before open.
pub const CRATE_PARACHUTE_OPEN_DIST: f32 = 12.5;

/// Retail CrateParachuteLocomotor SpeedLimitZ (dist/sec) honesty.
pub const CRATE_PARACHUTE_SPEED_LIMIT_Z: f32 = 15.0;

/// Host residual freefall sink (units/frame) before AmericaCrateParachute opens.
/// Fail-closed vs full CrateFreeFallLocomotor gravity/PhysicsUpdate.
pub const CRATE_PARACHUTE_FREEFALL_PER_FRAME: f32 = 10.0;

/// Host residual open-chute sink (units/frame) after OpenDist.
/// Retail SpeedLimitZ 15/sec → 0.5/frame is too slow for residual tests;
/// host residual uses **5**/frame (slower than freefall) with SpeedLimitZ honesty.
pub const CRATE_PARACHUTE_SINK_PER_FRAME: f32 = 5.0;

/// C++ low-altitude open fudge multiplier (start − ground ≥ **2×** OpenDist).
pub const CRATE_PARACHUTE_LOW_ALTITUDE_OPEN_MULT: f32 = 2.0;

/// Retail OCL_AmericaSupplyDropZoneCrateDrop ParachuteDirectly residual honesty.
pub const SUPPLY_DROP_PARACHUTE_DIRECTLY: bool = true;

/// Residual audio when AmericaCrateParachute residual chute opens.
pub const CRATE_PARACHUTE_OPEN_AUDIO: &str = "ParachuteOpen";

/// Residual audio when cargo crate residual lands.
pub const CRATE_PARACHUTE_LAND_AUDIO: &str = "CrateLand";

/// Activate audio residual when cargo flight queues (plane inbound).
pub const SUPPLY_DROP_CARGO_APPROACH_AUDIO: &str = "CargoPlaneApproach";

/// Drop audio residual when payload units spawn.
pub const SUPPLY_DROP_CARGO_DROP_AUDIO: &str = "SupplyDropZoneDrop";

// --- AmericaJetCargoPlane CreateAtEdge flight residual ---

/// Retail AmericaJetCargoPlane model residual honesty (`AVCargoPln`).
pub const CARGO_PLANE_MODEL_NAME: &str = "AVCargoPln";

/// Retail cargo door sub-object residual honesty (`AVCargoPln_A2`).
pub const CARGO_PLANE_DOOR_MODEL_NAME: &str = "AVCargoPln_A2";

/// Retail Door_1_OPENING model condition residual label.
pub const CARGO_PLANE_DOOR_OPENING_CONDITION: &str = "DOOR_1_OPENING";

/// Retail Door_1_CLOSING model condition residual label.
pub const CARGO_PLANE_DOOR_CLOSING_CONDITION: &str = "DOOR_1_CLOSING";

/// Retail B52Locomotor Speed (dist/sec).
pub const B52_LOCOMOTOR_SPEED: f32 = 125.0;

/// B52 residual speed per logic frame (125 / 30 ≈ 4.1667).
pub const B52_SPEED_PER_FRAME: f32 = B52_LOCOMOTOR_SPEED / DELIVER_PAYLOAD_LOGIC_FPS;

/// Retail B52Locomotor MinSpeed residual honesty.
pub const B52_LOCOMOTOR_MIN_SPEED: f32 = 60.0;

/// Retail B52Locomotor TurnRate residual honesty (deg/sec).
/// C++ stores rad/frame via `parseAngularVelocityReal`.
pub const B52_LOCOMOTOR_TURN_RATE: f32 = 25.0;

/// C++ ConsiderNewApproachState DIST_FUDGE (minReApproachDist = radius × fudge).
pub const CONSIDER_NEW_APPROACH_DIST_FUDGE: f32 = 2.2;

/// Retail OCL StartAtPreferredHeight residual honesty.
pub const SUPPLY_DROP_START_AT_PREFERRED_HEIGHT: bool = true;

/// Retail OCL StartAtMaxSpeed residual honesty.
pub const SUPPLY_DROP_START_AT_MAX_SPEED: bool = true;

/// Retail AmericaJetCargoPlane TransportContain ExitBone residual honesty.
pub const CARGO_PLANE_EXIT_BONE: &str = "WeaponA01";

/// Retail AmericaJetCargoPlane ExitPitchRate residual honesty (deg/sec).
pub const CARGO_PLANE_EXIT_PITCH_RATE: f32 = 30.0;

// --- AmericaCrateParachute bone attach residual ---

/// Retail AmericaCrateParachute pristine bone names (same as AmericaParachute).
pub const CRATE_PARA_BONE_COG: &str = "PARA_COG";
pub const CRATE_PARA_BONE_ATTCH: &str = "PARA_ATTCH";

/// Retail AmericaCrateParachute GeometryHeight residual.
pub const CRATE_PARA_GEOMETRY_HEIGHT: f32 = 10.0;

/// Retail SupplyDropZoneCrate GeometryHeight residual (rider height-fallback).
pub const CRATE_RIDER_GEOMETRY_HEIGHT: f32 = 12.0;

// --- DropVariance residual (DeliverPayloadData::m_dropVariance) ---

/// Retail OCL_AmericaSupplyDropZoneCrateDrop has no DropVariance → zero residual.
pub const SUPPLY_DROP_DROP_VARIANCE: (f32, f32, f32) = (0.0, 0.0, 0.0);

/// Retail SUPERWEAPON_ClusterMines / SUPERWEAPON_EMPPulse DropVariance.
pub const CLUSTER_MINES_DROP_VARIANCE: (f32, f32, f32) = (20.0, 20.0, 0.0);

/// Retail SUPERWEAPON_CarpetBomb / ChinaCarpetBomb DropVariance.
pub const CARPET_BOMB_DROP_VARIANCE: (f32, f32, f32) = (30.0, 40.0, 0.0);

// --- VisiblePayload A10 Thunderbolt residual (SUPERWEAPON_A10ThunderboltMissileStrike*) ---

/// Retail VisibleItemsDroppedPerInterval residual.
pub const A10_VISIBLE_ITEMS_DROPPED_PER_INTERVAL: u32 = 2;

/// Retail VisibleDropBoneBaseName residual (`WeaponA` → WeaponA01…).
pub const A10_VISIBLE_DROP_BONE_BASE: &str = "WeaponA";

/// Retail VisibleSubObjectBaseName residual (`Missile` → Missile01…).
pub const A10_VISIBLE_SUBOBJECT_BASE: &str = "Missile";

/// Retail VisibleNumBones residual (rack capacity).
pub const A10_VISIBLE_NUM_BONES: u32 = 6;

/// Retail VisiblePayloadTemplateName residual.
pub const A10_VISIBLE_PAYLOAD_TEMPLATE: &str = "A10ThunderboltMissile";

/// Retail VisiblePayloadWeaponTemplate residual.
pub const A10_VISIBLE_PAYLOAD_WEAPON: &str = "A10ThunderboltMissileWeapon";

// --- SupplyDropZoneCrate geometry / physics residual pack ---

/// Retail SupplyDropZoneCrate GeometryMajorRadius residual.
pub const CRATE_RIDER_GEOMETRY_MAJOR_RADIUS: f32 = 12.0;

/// Retail SupplyDropZoneCrate GeometryMinorRadius residual.
pub const CRATE_RIDER_GEOMETRY_MINOR_RADIUS: f32 = 12.0;

/// Retail SupplyDropZoneCrate GeometryIsSmall residual.
pub const CRATE_RIDER_GEOMETRY_IS_SMALL: bool = true;

/// Retail SupplyDropZoneCrate PhysicsBehavior Mass residual.
pub const CRATE_RIDER_MASS: f32 = 75.0;

/// Retail SupplyDropZoneCrate MoneyCrateCollide MoneyProvided residual.
pub const CRATE_RIDER_MONEY_PROVIDED: u32 = 250;

/// Retail SupplyDropZoneCrate TransportSlotCount residual.
pub const CRATE_RIDER_TRANSPORT_SLOT_COUNT: u32 = 1;

/// SupplyDropZoneCrate has no ActiveBody MaxHealth residual (collide crate).
pub const CRATE_RIDER_HAS_ACTIVE_BODY_MAX_HEALTH: bool = false;

// --- SUPERWEAPON_Paradrop1 cargo residual honesty constants ---

/// Retail Paradrop DeliverPayload Transport.
pub const PARADROP_CARGO_TRANSPORT: &str = "AmericaJetCargoPlane";

/// Retail Paradrop PutInContainer.
pub const PARADROP_PUT_IN_CONTAINER: &str = "AmericaParachute";

/// Retail Paradrop PreOpenDistance honesty (SUPERWEAPON_Paradrop* = 300).
pub const PARADROP_PRE_OPEN_DISTANCE: f32 = 300.0;

/// Retail Paradrop MaxAttempts honesty.
pub const PARADROP_MAX_ATTEMPTS: u32 = 4;
