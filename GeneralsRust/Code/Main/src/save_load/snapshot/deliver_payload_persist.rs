//! Persist live Paradrop / Leaflet / SneakAttack mid-flight registries.
//!
//! C++ `DeliverPayloadAIUpdate::xfer` v5 writes approach / drop-delay / decal
//! so a cargo plane still dumps remaining payloads after load. The leftover
//! `DeliverPayloadAIUpdate` struct carries those fields but has no instance
//! Snapshotable xfer (only its ModuleData does), so live persistence is here.
//! Live host queues the
//! same mid-flight work on `host_paradrops` / `host_leaflet_drops` /
//! `host_sneak_attacks`, which `GameLogic` construct clears and snapshot
//! never rebound — save mid-approach cancelled the drop.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload
//! so older decoders ignore the extra bytes. No WorldSnapshot version bump.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_leaflet_drop::HostLeafletDropMission;
use crate::game_logic::host_paradrop::HostParadropMission;
use crate::game_logic::host_sneak_attack::{HostSneakAttackMission, PendingSneakShockwave};
use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

const DPLS_MAGIC: &[u8; 4] = b"DPLS";
const DPLS_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct DeliverPayloadPersistPayload {
    paradrop_next_id: u32,
    paradrop_missions: Vec<HostParadropMission>,
    paradrop_transports_spawned: u32,
    paradrop_parachutes_dropped: u32,
    leaflet_next_id: u32,
    leaflet_missions: Vec<HostLeafletDropMission>,
    leaflet_activation_count: u32,
    leaflet_disable_count: u32,
    leaflet_transports_spawned: u32,
    leaflet_containers_dropped: u32,
    sneak_next_id: u32,
    sneak_missions: Vec<HostSneakAttackMission>,
    sneak_activation_count: u32,
    sneak_tunnel_spawn_count: u32,
    sneak_shockwave_hit_count: u32,
    sneak_pending_shockwaves: Vec<PendingSneakShockwave>,
    sneak_multi_pulse_applies: u32,
    sneak_tunnel_starts_spawned: u32,
}


/// Schema-107 typed DPLS continuation. Mission row order is the owner's
/// canonical sorted order; all finite f32 values retain exact IEEE bits,
/// including -0.0 and subnormals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DeliverPayloadRecordSnapshot {
    pub paradrop_next_id: u32,
    pub paradrop_missions: Vec<ParadropMissionSnapshot>,
    pub paradrop_transports_spawned: u32,
    pub paradrop_parachutes_dropped: u32,
    pub leaflet_next_id: u32,
    pub leaflet_missions: Vec<LeafletMissionSnapshot>,
    pub leaflet_activation_count: u32,
    pub leaflet_disable_count: u32,
    pub leaflet_transports_spawned: u32,
    pub leaflet_containers_dropped: u32,
    pub sneak_next_id: u32,
    pub sneak_missions: Vec<SneakMissionSnapshot>,
    pub sneak_activation_count: u32,
    pub sneak_tunnel_spawn_count: u32,
    pub sneak_shockwave_hit_count: u32,
    pub sneak_pending_shockwaves: Vec<PendingSneakShockwaveSnapshot>,
    pub sneak_multi_pulse_applies: u32,
    pub sneak_tunnel_starts_spawned: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParadropMissionSnapshot {
    pub id: u32,
    pub kind: crate::game_logic::host_paradrop::HostParadropKind,
    pub source_object: crate::game_logic::ObjectId,
    pub source_team: crate::game_logic::Team,
    pub source_owner_player_id: Option<u32>,
    pub target_position_bits: [u32; 3],
    pub activate_frame: u32,
    pub drop_frame: u32,
    pub phase: crate::game_logic::host_paradrop::HostParadropPhase,
    pub unit_template: String,
    pub unit_count: u32,
    pub spawned_unit_ids: Vec<crate::game_logic::ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeafletMissionSnapshot {
    pub id: u32,
    pub kind: crate::game_logic::host_leaflet_drop::HostLeafletDropKind,
    pub source_object: crate::game_logic::ObjectId,
    pub source_team: crate::game_logic::Team,
    pub target_position_bits: [u32; 3],
    pub activate_frame: u32,
    pub impact_frame: u32,
    pub phase: crate::game_logic::host_leaflet_drop::HostLeafletDropPhase,
    pub disables: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SneakMissionSnapshot {
    pub id: u32,
    pub kind: crate::game_logic::host_sneak_attack::HostSneakAttackKind,
    pub source_object: crate::game_logic::ObjectId,
    pub source_team: crate::game_logic::Team,
    pub source_owner_player_id: Option<u32>,
    pub target_position_bits: [u32; 3],
    pub placement_angle_bits: u32,
    pub activate_frame: u32,
    pub spawn_frame: u32,
    pub phase: crate::game_logic::host_sneak_attack::HostSneakAttackPhase,
    pub tunnel_template: String,
    pub tunnel_start_object: Option<crate::game_logic::ObjectId>,
    pub spawned_tunnel_id: Option<crate::game_logic::ObjectId>,
    pub shockwave_hits: u32,
    pub shockwave_damage_total_bits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingSneakShockwaveSnapshot {
    pub mission_id: u32,
    pub source_object: crate::game_logic::ObjectId,
    pub source_team: crate::game_logic::Team,
    pub source_owner_player_id: Option<u32>,
    pub target_position_bits: [u32; 3],
    pub apply_frame: u32,
    pub damage_bits: u32,
    pub radius_bits: u32,
    pub weapon_name: String,
    pub pulse_index: u8,
}

fn vec3_bits(v: glam::Vec3) -> [u32; 3] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}

fn vec3_from_bits(bits: [u32; 3]) -> glam::Vec3 {
    glam::Vec3::new(f32::from_bits(bits[0]), f32::from_bits(bits[1]), f32::from_bits(bits[2]))
}

fn finite_vec3(bits: [u32; 3]) -> bool {
    bits.iter().all(|bits| f32::from_bits(*bits).is_finite())
}

fn paradrop_to_typed(m: &HostParadropMission) -> ParadropMissionSnapshot {
    ParadropMissionSnapshot {
        id: m.id,
        kind: m.kind,
        source_object: m.source_object,
        source_team: m.source_team,
        source_owner_player_id: m.source_owner_player_id,
        target_position_bits: vec3_bits(m.target_position),
        activate_frame: m.activate_frame,
        drop_frame: m.drop_frame,
        phase: m.phase,
        unit_template: m.unit_template.clone(),
        unit_count: m.unit_count,
        spawned_unit_ids: m.spawned_unit_ids.clone(),
    }
}

fn paradrop_to_legacy(m: &ParadropMissionSnapshot) -> HostParadropMission {
    HostParadropMission {
        id: m.id,
        kind: m.kind,
        source_object: m.source_object,
        source_team: m.source_team,
        source_owner_player_id: m.source_owner_player_id,
        target_position: vec3_from_bits(m.target_position_bits),
        activate_frame: m.activate_frame,
        drop_frame: m.drop_frame,
        phase: m.phase,
        unit_template: m.unit_template.clone(),
        unit_count: m.unit_count,
        spawned_unit_ids: m.spawned_unit_ids.clone(),
    }
}

fn leaflet_to_typed(m: &HostLeafletDropMission) -> LeafletMissionSnapshot {
    LeafletMissionSnapshot {
        id: m.id,
        kind: m.kind,
        source_object: m.source_object,
        source_team: m.source_team,
        target_position_bits: vec3_bits(m.target_position),
        activate_frame: m.activate_frame,
        impact_frame: m.impact_frame,
        phase: m.phase,
        disables: m.disables,
    }
}

fn leaflet_to_legacy(m: &LeafletMissionSnapshot) -> HostLeafletDropMission {
    HostLeafletDropMission {
        id: m.id,
        kind: m.kind,
        source_object: m.source_object,
        source_team: m.source_team,
        target_position: vec3_from_bits(m.target_position_bits),
        activate_frame: m.activate_frame,
        impact_frame: m.impact_frame,
        phase: m.phase,
        disables: m.disables,
    }
}

fn sneak_to_typed(m: &HostSneakAttackMission) -> SneakMissionSnapshot {
    SneakMissionSnapshot {
        id: m.id,
        kind: m.kind,
        source_object: m.source_object,
        source_team: m.source_team,
        source_owner_player_id: m.source_owner_player_id,
        target_position_bits: vec3_bits(m.target_position),
        placement_angle_bits: m.placement_angle.to_bits(),
        activate_frame: m.activate_frame,
        spawn_frame: m.spawn_frame,
        phase: m.phase,
        tunnel_template: m.tunnel_template.clone(),
        tunnel_start_object: m.tunnel_start_object,
        spawned_tunnel_id: m.spawned_tunnel_id,
        shockwave_hits: m.shockwave_hits,
        shockwave_damage_total_bits: m.shockwave_damage_total.to_bits(),
    }
}

fn sneak_to_legacy(m: &SneakMissionSnapshot) -> HostSneakAttackMission {
    HostSneakAttackMission {
        id: m.id,
        kind: m.kind,
        source_object: m.source_object,
        source_team: m.source_team,
        source_owner_player_id: m.source_owner_player_id,
        target_position: vec3_from_bits(m.target_position_bits),
        placement_angle: f32::from_bits(m.placement_angle_bits),
        activate_frame: m.activate_frame,
        spawn_frame: m.spawn_frame,
        phase: m.phase,
        tunnel_template: m.tunnel_template.clone(),
        tunnel_start_object: m.tunnel_start_object,
        spawned_tunnel_id: m.spawned_tunnel_id,
        shockwave_hits: m.shockwave_hits,
        shockwave_damage_total: f32::from_bits(m.shockwave_damage_total_bits),
    }
}

fn shockwave_to_typed(m: &PendingSneakShockwave) -> PendingSneakShockwaveSnapshot {
    PendingSneakShockwaveSnapshot {
        mission_id: m.mission_id,
        source_object: m.source_object,
        source_team: m.source_team,
        source_owner_player_id: m.source_owner_player_id,
        target_position_bits: vec3_bits(m.target_position),
        apply_frame: m.apply_frame,
        damage_bits: m.damage.to_bits(),
        radius_bits: m.radius.to_bits(),
        weapon_name: m.weapon_name.clone(),
        pulse_index: m.pulse_index,
    }
}

fn shockwave_to_legacy(m: &PendingSneakShockwaveSnapshot) -> PendingSneakShockwave {
    PendingSneakShockwave {
        mission_id: m.mission_id,
        source_object: m.source_object,
        source_team: m.source_team,
        source_owner_player_id: m.source_owner_player_id,
        target_position: vec3_from_bits(m.target_position_bits),
        apply_frame: m.apply_frame,
        damage: f32::from_bits(m.damage_bits),
        radius: f32::from_bits(m.radius_bits),
        weapon_name: m.weapon_name.clone(),
        pulse_index: m.pulse_index,
    }
}

fn typed_to_legacy(payload: &DeliverPayloadRecordSnapshot) -> DeliverPayloadPersistPayload {
    DeliverPayloadPersistPayload {
        paradrop_next_id: payload.paradrop_next_id,
        paradrop_missions: payload.paradrop_missions.iter().map(paradrop_to_legacy).collect(),
        paradrop_transports_spawned: payload.paradrop_transports_spawned,
        paradrop_parachutes_dropped: payload.paradrop_parachutes_dropped,
        leaflet_next_id: payload.leaflet_next_id,
        leaflet_missions: payload.leaflet_missions.iter().map(leaflet_to_legacy).collect(),
        leaflet_activation_count: payload.leaflet_activation_count,
        leaflet_disable_count: payload.leaflet_disable_count,
        leaflet_transports_spawned: payload.leaflet_transports_spawned,
        leaflet_containers_dropped: payload.leaflet_containers_dropped,
        sneak_next_id: payload.sneak_next_id,
        sneak_missions: payload.sneak_missions.iter().map(sneak_to_legacy).collect(),
        sneak_activation_count: payload.sneak_activation_count,
        sneak_tunnel_spawn_count: payload.sneak_tunnel_spawn_count,
        sneak_shockwave_hit_count: payload.sneak_shockwave_hit_count,
        sneak_pending_shockwaves: payload.sneak_pending_shockwaves.iter().map(shockwave_to_legacy).collect(),
        sneak_multi_pulse_applies: payload.sneak_multi_pulse_applies,
        sneak_tunnel_starts_spawned: payload.sneak_tunnel_starts_spawned,
    }
}

fn legacy_to_typed(payload: DeliverPayloadPersistPayload) -> DeliverPayloadRecordSnapshot {
    DeliverPayloadRecordSnapshot {
        paradrop_next_id: payload.paradrop_next_id,
        paradrop_missions: payload.paradrop_missions.iter().map(paradrop_to_typed).collect(),
        paradrop_transports_spawned: payload.paradrop_transports_spawned,
        paradrop_parachutes_dropped: payload.paradrop_parachutes_dropped,
        leaflet_next_id: payload.leaflet_next_id,
        leaflet_missions: payload.leaflet_missions.iter().map(leaflet_to_typed).collect(),
        leaflet_activation_count: payload.leaflet_activation_count,
        leaflet_disable_count: payload.leaflet_disable_count,
        leaflet_transports_spawned: payload.leaflet_transports_spawned,
        leaflet_containers_dropped: payload.leaflet_containers_dropped,
        sneak_next_id: payload.sneak_next_id,
        sneak_missions: payload.sneak_missions.iter().map(sneak_to_typed).collect(),
        sneak_activation_count: payload.sneak_activation_count,
        sneak_tunnel_spawn_count: payload.sneak_tunnel_spawn_count,
        sneak_shockwave_hit_count: payload.sneak_shockwave_hit_count,
        sneak_pending_shockwaves: payload.sneak_pending_shockwaves.iter().map(shockwave_to_typed).collect(),
        sneak_multi_pulse_applies: payload.sneak_multi_pulse_applies,
        sneak_tunnel_starts_spawned: payload.sneak_tunnel_starts_spawned,
    }
}

/// Re-encode the exact legacy DPLS bincode payload.
pub(crate) fn encode_typed_payload(
    payload: &DeliverPayloadRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_rows(payload)?;
    bincode_legacy::serialize(&typed_to_legacy(payload)).map_err(corrupted)
}

/// Decode exact legacy DPLS bytes; trailing bytes cannot belong to this record.
pub(crate) fn decode_legacy_payload(bytes: &[u8]) -> SaveLoadResult<DeliverPayloadRecordSnapshot> {
    let (legacy, used): (DeliverPayloadPersistPayload, usize) =
        bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).map_err(corrupted)?;
    if used != bytes.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    let typed = legacy_to_typed(legacy);
    validate_rows(&typed)?;
    Ok(typed)
}

pub(crate) fn validate_typed_payload(
    version: u32,
    payload: &DeliverPayloadRecordSnapshot,
) -> SaveLoadResult<()> {
    if version != DPLS_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown DPLS suffix version {version}"
        )));
    }
    validate_rows(payload)
}

fn validate_rows(payload: &DeliverPayloadRecordSnapshot) -> SaveLoadResult<()> {
    let mut ids = std::collections::HashSet::new();
    for row in &payload.paradrop_missions {
        if !ids.insert(row.id) || row.unit_template.is_empty() || !finite_vec3(row.target_position_bits) {
            return Err(corrupted("invalid or duplicate DPLS paradrop mission"));
        }
    }
    let mut ids = std::collections::HashSet::new();
    for row in &payload.leaflet_missions {
        if !ids.insert(row.id) || !finite_vec3(row.target_position_bits) {
            return Err(corrupted("invalid or duplicate DPLS leaflet mission"));
        }
    }
    let mut ids = std::collections::HashSet::new();
    for row in &payload.sneak_missions {
        let angle = f32::from_bits(row.placement_angle_bits);
        let damage = f32::from_bits(row.shockwave_damage_total_bits);
        if !ids.insert(row.id)
            || row.tunnel_template.is_empty()
            || !finite_vec3(row.target_position_bits)
            || !angle.is_finite()
            || !damage.is_finite()
            || damage < 0.0
        {
            return Err(corrupted("invalid or duplicate DPLS sneak mission"));
        }
    }
    let mut pulses = std::collections::HashSet::new();
    for row in &payload.sneak_pending_shockwaves {
        let damage = f32::from_bits(row.damage_bits);
        let radius = f32::from_bits(row.radius_bits);
        if !pulses.insert((row.mission_id, row.pulse_index))
            || row.weapon_name.is_empty()
            || !finite_vec3(row.target_position_bits)
            || !damage.is_finite()
            || damage < 0.0
            || !radius.is_finite()
            || radius < 0.0
        {
            return Err(corrupted("invalid or duplicate DPLS pending shockwave"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("deliver-payload continuation: {error}"))
}

impl DeliverPayloadRecordSnapshot {
    fn is_empty(&self) -> bool {
        self.paradrop_missions.is_empty()
            && self.paradrop_transports_spawned == 0
            && self.paradrop_parachutes_dropped == 0
            && self.leaflet_missions.is_empty()
            && self.leaflet_activation_count == 0
            && self.leaflet_disable_count == 0
            && self.leaflet_transports_spawned == 0
            && self.leaflet_containers_dropped == 0
            && self.sneak_missions.is_empty()
            && self.sneak_activation_count == 0
            && self.sneak_tunnel_spawn_count == 0
            && self.sneak_shockwave_hit_count == 0
            && self.sneak_pending_shockwaves.is_empty()
            && self.sneak_multi_pulse_applies == 0
            && self.sneak_tunnel_starts_spawned == 0
    }
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let payload = capture(game_logic);
    if payload.is_empty() {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(DPLS_MAGIC);
    append_u32(bytes, DPLS_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Fail-closed: a reused GameLogic must not keep pre-load mid-flight drops.
    let Some(record) = records.get(DPLS_MAGIC) else {
        game_logic.host_paradrops.clear();
        game_logic.host_leaflet_drops.clear();
        game_logic.host_sneak_attacks.clear();
        return Ok(());
    };
    if record.version() != DPLS_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown DPLS suffix version {}",
            record.version()
        )));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::DeliverPayloads(payload)) => payload.clone(),
        Some(_) => return Err(corrupted("invalid typed deliver-payload representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(record.version(), &typed)?;
    game_logic.host_paradrops.clear();
    game_logic.host_leaflet_drops.clear();
    game_logic.host_sneak_attacks.clear();
    apply_payload(game_logic, typed_to_legacy(&typed));
    Ok(())
}

fn capture(game_logic: &GameLogic) -> DeliverPayloadRecordSnapshot {
    let paradrop = &game_logic.host_paradrops;
    let leaflet = &game_logic.host_leaflet_drops;
    let sneak = &game_logic.host_sneak_attacks;
    DeliverPayloadRecordSnapshot {
        paradrop_next_id: paradrop.next_id(),
        paradrop_missions: paradrop.missions_snapshot().iter().map(paradrop_to_typed).collect(),
        paradrop_transports_spawned: paradrop.transports_spawned,
        paradrop_parachutes_dropped: paradrop.parachutes_dropped,
        leaflet_next_id: leaflet.next_id(),
        leaflet_missions: leaflet.missions_snapshot().iter().map(leaflet_to_typed).collect(),
        leaflet_activation_count: leaflet.activation_count,
        leaflet_disable_count: leaflet.disable_count,
        leaflet_transports_spawned: leaflet.transports_spawned,
        leaflet_containers_dropped: leaflet.containers_dropped,
        sneak_next_id: sneak.next_id(),
        sneak_missions: sneak.missions_snapshot().iter().map(sneak_to_typed).collect(),
        sneak_activation_count: sneak.activation_count,
        sneak_tunnel_spawn_count: sneak.tunnel_spawn_count,
        sneak_shockwave_hit_count: sneak.shockwave_hit_count,
        sneak_pending_shockwaves: sneak.pending_shockwaves.iter().map(shockwave_to_typed).collect(),
        sneak_multi_pulse_applies: sneak.multi_pulse_applies,
        sneak_tunnel_starts_spawned: sneak.tunnel_starts_spawned,
    }
}

fn apply_payload(game_logic: &mut GameLogic, payload: DeliverPayloadPersistPayload) {
    game_logic
        .host_paradrops
        .restore_from_snapshot(payload.paradrop_next_id, payload.paradrop_missions);
    game_logic.host_paradrops.transports_spawned = payload.paradrop_transports_spawned;
    game_logic.host_paradrops.parachutes_dropped = payload.paradrop_parachutes_dropped;

    game_logic
        .host_leaflet_drops
        .restore_from_snapshot(payload.leaflet_next_id, payload.leaflet_missions);
    game_logic.host_leaflet_drops.activation_count = payload.leaflet_activation_count;
    game_logic.host_leaflet_drops.disable_count = payload.leaflet_disable_count;
    game_logic.host_leaflet_drops.transports_spawned = payload.leaflet_transports_spawned;
    game_logic.host_leaflet_drops.containers_dropped = payload.leaflet_containers_dropped;

    game_logic
        .host_sneak_attacks
        .restore_from_snapshot(payload.sneak_next_id, payload.sneak_missions);
    game_logic.host_sneak_attacks.activation_count = payload.sneak_activation_count;
    game_logic.host_sneak_attacks.tunnel_spawn_count = payload.sneak_tunnel_spawn_count;
    game_logic.host_sneak_attacks.shockwave_hit_count = payload.sneak_shockwave_hit_count;
    game_logic.host_sneak_attacks.pending_shockwaves = payload.sneak_pending_shockwaves;
    game_logic.host_sneak_attacks.multi_pulse_applies = payload.sneak_multi_pulse_applies;
    game_logic.host_sneak_attacks.tunnel_starts_spawned = payload.sneak_tunnel_starts_spawned;
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_leaflet_drop::HostLeafletDropKind;
    use crate::game_logic::host_paradrop::{
        HostParadropKind, HostParadropPhase, PARADROP_RESIDUAL_TEMPLATE,
    };
    use crate::game_logic::host_sneak_attack::{
        HostSneakAttackKind, HostSneakAttackPhase, GLA_SNEAK_TUNNEL_TEMPLATE,
    };
    use crate::game_logic::{GameLogic, ObjectId, Team};
    use glam::Vec3;

    #[test]
    fn absent_suffix_clears_pre_load_missions() {
        let mut logic = GameLogic::new();
        logic.host_paradrops.queue(
            HostParadropKind::AmericaParadrop,
            ObjectId(1),
            Team::USA,
            Vec3::ZERO,
            0,
            PARADROP_RESIDUAL_TEMPLATE,
        );
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        assert_eq!(logic.host_paradrops.pending_count(), 0);
        assert_eq!(logic.host_leaflet_drops.pending_count(), 0);
        assert_eq!(logic.host_sneak_attacks.pending_count(), 0);
    }

    #[test]
    fn snapshot_round_trips_mid_flight_paradrop_leaflet_sneak() {
        let mut source = GameLogic::new();
        let drop_id = source.host_paradrops.queue(
            HostParadropKind::AmericaParadrop,
            ObjectId(9),
            Team::USA,
            Vec3::new(10.0, 0.0, 20.0),
            10,
            PARADROP_RESIDUAL_TEMPLATE,
        );
        source.host_paradrops.transports_spawned = 1;
        let leaflet_id = source.host_leaflet_drops.queue(
            HostLeafletDropKind::UsaLeafletDrop,
            ObjectId(8),
            Team::USA,
            Vec3::new(30.0, 0.0, 40.0),
            20,
        );
        source.host_leaflet_drops.transports_spawned = 1;
        let sneak_id = source.host_sneak_attacks.queue(
            HostSneakAttackKind::GLASneakAttack,
            ObjectId(7),
            Team::GLA,
            Vec3::new(50.0, 0.0, 60.0),
            30,
            GLA_SNEAK_TUNNEL_TEMPLATE,
        );
        source
            .host_sneak_attacks
            .pending_shockwaves
            .push(PendingSneakShockwave {
                mission_id: sneak_id,
                source_object: ObjectId(7),
                source_team: Team::GLA,
                source_owner_player_id: None,
                target_position: Vec3::new(50.0, 0.0, 60.0),
                apply_frame: 31,
                damage: 10.0,
                radius: 35.0,
                weapon_name: "SneakAttackShockwaveWeaponSmall".to_string(),
                pulse_index: 0,
            });

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(DPLS_MAGIC)
                .is_some(),
            "DPLS suffix must be appended to lifecycle tail"
        );

        let mut loaded = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut loaded)
            .expect("restore");

        assert_eq!(loaded.host_paradrops.pending_count(), 1);
        let drop = loaded.host_paradrops.get(drop_id).expect("paradrop");
        assert_eq!(drop.phase, HostParadropPhase::Queued);
        assert_eq!(
            drop.drop_frame,
            source.host_paradrops.get(drop_id).unwrap().drop_frame
        );
        assert_eq!(loaded.host_paradrops.transports_spawned, 1);

        assert_eq!(loaded.host_leaflet_drops.pending_count(), 1);
        let leaflet = loaded.host_leaflet_drops.get(leaflet_id).expect("leaflet");
        assert_eq!(
            leaflet.impact_frame,
            source
                .host_leaflet_drops
                .get(leaflet_id)
                .unwrap()
                .impact_frame
        );

        assert_eq!(loaded.host_sneak_attacks.pending_count(), 1);
        let sneak = loaded.host_sneak_attacks.get(sneak_id).expect("sneak");
        assert_eq!(sneak.phase, HostSneakAttackPhase::Queued);
        assert_eq!(
            sneak.spawn_frame,
            source.host_sneak_attacks.get(sneak_id).unwrap().spawn_frame
        );
        assert_eq!(loaded.host_sneak_attacks.pending_shockwaves.len(), 1);
    }
}

#[cfg(test)]
mod typed_wire_tests {
    use super::*;
    use crate::game_logic::host_leaflet_drop::{HostLeafletDropKind, HostLeafletDropPhase};
    use crate::game_logic::host_paradrop::{HostParadropKind, HostParadropPhase};
    use crate::game_logic::host_sneak_attack::{HostSneakAttackKind, HostSneakAttackPhase};
    use crate::game_logic::{ObjectId, Team};

    fn sample_payload() -> DeliverPayloadRecordSnapshot {
        DeliverPayloadRecordSnapshot {
            paradrop_next_id: 1,
            paradrop_missions: vec![ParadropMissionSnapshot {
                id: 0,
                kind: HostParadropKind::AmericaParadrop,
                source_object: ObjectId(7),
                source_team: Team::USA,
                source_owner_player_id: Some(0),
                target_position_bits: [
                    (-0.0f32).to_bits(),
                    f32::MIN_POSITIVE.to_bits(),
                    1.0e-42f32.to_bits(),
                ],
                activate_frame: 10,
                drop_frame: 20,
                phase: HostParadropPhase::Queued,
                unit_template: "TestInfantry".into(),
                unit_count: 5,
                spawned_unit_ids: vec![ObjectId(8)],
            }],
            paradrop_transports_spawned: 1,
            paradrop_parachutes_dropped: 2,
            leaflet_next_id: 1,
            leaflet_missions: vec![LeafletMissionSnapshot {
                id: 0,
                kind: HostLeafletDropKind::UsaLeafletDrop,
                source_object: ObjectId(9),
                source_team: Team::USA,
                target_position_bits: [
                    1.0e-42f32.to_bits(),
                    (-0.0f32).to_bits(),
                    f32::MIN_POSITIVE.to_bits(),
                ],
                activate_frame: 30,
                impact_frame: 40,
                phase: HostLeafletDropPhase::Queued,
                disables: 3,
            }],
            leaflet_activation_count: 1,
            leaflet_disable_count: 2,
            leaflet_transports_spawned: 3,
            leaflet_containers_dropped: 4,
            sneak_next_id: 1,
            sneak_missions: vec![SneakMissionSnapshot {
                id: 0,
                kind: HostSneakAttackKind::GLASneakAttack,
                source_object: ObjectId(10),
                source_team: Team::GLA,
                source_owner_player_id: Some(1),
                target_position_bits: [
                    f32::MIN_POSITIVE.to_bits(),
                    1.0e-42f32.to_bits(),
                    (-0.0f32).to_bits(),
                ],
                placement_angle_bits: (-0.0f32).to_bits(),
                activate_frame: 50,
                spawn_frame: 60,
                phase: HostSneakAttackPhase::Queued,
                tunnel_template: "GLASneakAttackTunnelNetwork".into(),
                tunnel_start_object: Some(ObjectId(11)),
                spawned_tunnel_id: Some(ObjectId(12)),
                shockwave_hits: 5,
                shockwave_damage_total_bits: f32::MIN_POSITIVE.to_bits(),
            }],
            sneak_activation_count: 1,
            sneak_tunnel_spawn_count: 2,
            sneak_shockwave_hit_count: 3,
            sneak_pending_shockwaves: vec![PendingSneakShockwaveSnapshot {
                mission_id: 0,
                source_object: ObjectId(10),
                source_team: Team::GLA,
                source_owner_player_id: Some(1),
                target_position_bits: [
                    (-0.0f32).to_bits(),
                    1.0e-42f32.to_bits(),
                    f32::MIN_POSITIVE.to_bits(),
                ],
                apply_frame: 61,
                damage_bits: f32::MIN_POSITIVE.to_bits(),
                radius_bits: 1.0e-42f32.to_bits(),
                weapon_name: "SneakAttackShockwaveWeaponSmall".into(),
                pulse_index: 0,
            }],
            sneak_multi_pulse_applies: 4,
            sneak_tunnel_starts_spawned: 5,
        }
    }

    fn framed(payload: &[u8], version: u32) -> Vec<u8> {
        let mut bytes = DPLS_MAGIC.to_vec();
        append_u32(&mut bytes, version);
        append_u32(&mut bytes, payload.len() as u32);
        bytes.extend_from_slice(payload);
        bytes
    }

    #[test]
    fn typed_dpls_round_trips_exact_legacy_bytes_and_rejects_trailing() {
        let payload = sample_payload();
        let bytes = encode_typed_payload(&payload).unwrap();
        assert_eq!(decode_legacy_payload(&bytes).unwrap(), payload);
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn duplicate_or_nonfinite_dpls_rows_are_rejected() {
        let mut duplicate = sample_payload();
        duplicate
            .paradrop_missions
            .push(duplicate.paradrop_missions[0].clone());
        assert!(validate_typed_payload(DPLS_VERSION, &duplicate).is_err());
        let mut duplicate_pulse = sample_payload();
        duplicate_pulse
            .sneak_pending_shockwaves
            .push(duplicate_pulse.sneak_pending_shockwaves[0].clone());
        assert!(validate_typed_payload(DPLS_VERSION, &duplicate_pulse).is_err());
        let mut nan = sample_payload();
        nan.sneak_missions[0].placement_angle_bits = f32::NAN.to_bits();
        assert!(validate_typed_payload(DPLS_VERSION, &nan).is_err());
        let mut negative = sample_payload();
        negative.sneak_pending_shockwaves[0].radius_bits = (-1.0f32).to_bits();
        assert!(validate_typed_payload(DPLS_VERSION, &negative).is_err());
    }

    #[test]
    fn malformed_or_wrong_version_dpls_rejects_before_receiver_mutation() {
        let mut target = GameLogic::new();
        target.host_paradrops.queue(
            HostParadropKind::AmericaParadrop,
            ObjectId(1),
            Team::USA,
            glam::Vec3::ZERO,
            0,
            "TestInfantry",
        );
        assert_eq!(target.host_paradrops.pending_count(), 1);

        let mut legacy = typed_to_legacy(&sample_payload());
        legacy.paradrop_missions[0].target_position.x = f32::NAN;
        let encoded = bincode_legacy::serialize(&legacy).unwrap();
        let bytes = framed(&encoded, DPLS_VERSION);
        let records = LifecycleRecords::parse(&bytes).unwrap();
        assert!(apply(&records, &mut target).is_err());
        assert_eq!(target.host_paradrops.pending_count(), 1);

        let valid = encode_typed_payload(&sample_payload()).unwrap();
        let wrong_version = framed(&valid, DPLS_VERSION + 1);
        let records = LifecycleRecords::parse(&wrong_version).unwrap();
        assert!(apply(&records, &mut target).is_err());
        assert_eq!(target.host_paradrops.pending_count(), 1);

        let mut duplicate_frame = framed(&valid, DPLS_VERSION);
        duplicate_frame.extend_from_slice(&framed(&valid, DPLS_VERSION));
        assert!(LifecycleRecords::parse(&duplicate_frame).is_err());
        assert_eq!(target.host_paradrops.pending_count(), 1);
    }

    #[test]
    fn dpls_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::DeliverPayloads(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("wrong-tag DPLS payload must be rejected"),
        };
        assert!(
            error
                .to_string()
                .contains("semantic payload on the wrong record"),
            "{error}"
        );
    }
}
