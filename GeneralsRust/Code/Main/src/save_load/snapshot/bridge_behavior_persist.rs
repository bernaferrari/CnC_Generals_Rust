//! Persist live BridgeBehavior scaffold / tower / death-frame state.
//!
//! C++ `BridgeBehavior::xfer` v1 (`BridgeBehavior.cpp:1360-1448`) writes
//! UpdateModule base, `m_towerID[BRIDGE_MAX_TOWERS]`, `m_scaffoldPresent`,
//! the scaffold object-id list, and `m_deathFrame`. On load it rebinds
//! `TheTerrainLogic` bridge/tower IDs.
//! `BridgeScaffoldBehavior::xfer` writes `m_targetMotion`, create/rise/build
//! positions, and lateral/vertical speeds.
//! `BridgeTowerBehavior::xfer` writes `m_bridgeID` and `m_type`.
//! Leftover `bridge_behavior.rs` already matches that table. Live stores
//! the same residual on `GameLogic.bridge_behavior` (`HostBridgeSpan`:
//! tower_ids, scaffold_present, scaffold_ids, death_frame, scaffold_anims).
//! Those records were live-only — a mid-repair save dropped the rise and
//! re-fired `createScaffolding`.
//!
//! The tagged lifecycle suffix is versioned separately from WorldSnapshot.
//! Version 2 also records the original drawable or placed-map-object identity;
//! reconstructed object IDs and pathfinder layers are not source identities.
//! Restore replaces the live registry and never calls `create_scaffolding`.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_bridge_behavior::bridge_deck_corners;
use generals_sim::bridge_behavior::{
    HostBridgeBehaviorRegistry, HostBridgeSpan, HostScaffoldAnim, HostScaffoldMotion,
    MapBridgeSource,
};
use crate::game_logic::{GameLogic, KindOf, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

const BRBH_MAGIC: &[u8; 4] = b"BRBH";
const BRBH_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct BridgeBehaviorPersistPayload {
    registry: HostBridgeBehaviorRegistry,
    /// Drawable bridge index or placed landmark index, and saved ObjectID.
    map_bridges: Vec<(i32, Option<usize>, u32)>,
}


/// Bincode-compatible view of the registry. Serde maps and sequences share the
/// same length-prefixed binary shape here; the vectors preserve the original
/// row order instead of rehashing it.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct HostBridgeBehaviorRegistryWire {
    scaffolds_created: u32,
    rubble_restamps: u32,
    splat_kills: u32,
    #[serde(default)]
    mirrors: u32,
    #[serde(default)]
    death_links: u32,
    #[serde(default)]
    die_fx: u32,
    #[serde(default)]
    die_ocl: u32,
    #[serde(default)]
    damaged_syncs: u32,
    spans: Vec<(u32, HostBridgeSpan)>,
    #[serde(default)]
    tower_to_span: Vec<(u32, ObjectId)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct BridgeBehaviorPersistPayloadWire {
    registry: HostBridgeBehaviorRegistryWire,
    map_bridges: Vec<(i32, Option<usize>, u32)>,
}

/// Schema-110 typed BRBH continuation. All finite positions and speeds retain
/// exact IEEE bits, including -0.0 and subnormals; span and tower rows retain
/// legacy row order for exact migration re-encoding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BridgeBehaviorRecordSnapshot {
    pub registry: BridgeRegistrySnapshot,
    pub map_bridges: Vec<BridgeMapBindingSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BridgeRegistrySnapshot {
    pub scaffolds_created: u32,
    pub rubble_restamps: u32,
    pub splat_kills: u32,
    pub mirrors: u32,
    pub death_links: u32,
    pub die_fx: u32,
    pub die_ocl: u32,
    pub damaged_syncs: u32,
    pub spans: Vec<BridgeSpanEntrySnapshot>,
    pub tower_to_span: Vec<BridgeTowerLinkSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeSpanEntrySnapshot {
    pub key: u32,
    pub span: BridgeSpanSnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeTowerLinkSnapshot {
    pub tower_id: u32,
    pub span: ObjectId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeSpanSnapshot {
    pub object_id: ObjectId,
    pub from_left_bits: [u32; 3],
    pub from_right_bits: [u32; 3],
    pub to_left_bits: [u32; 3],
    pub to_right_bits: [u32; 3],
    pub was_rubble: bool,
    pub scaffold_present: bool,
    pub scaffold_motion_frames: u32,
    pub scaffold_ids: Vec<ObjectId>,
    pub tower_ids: [ObjectId; 4],
    pub death_frame: u32,
    pub last_body_state: u8,
    pub die_fx_fired_mask: u8,
    pub die_ocl_fired_mask: u8,
    pub scaffold_anims: Vec<BridgeScaffoldAnimSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeScaffoldAnimSnapshot {
    pub id: ObjectId,
    pub create_pos_bits: [u32; 3],
    pub rise_to_bits: [u32; 3],
    pub build_pos_bits: [u32; 3],
    pub motion: HostScaffoldMotion,
    pub lateral_speed_bits: u32,
    pub vertical_speed_bits: u32,
    pub last_pos_bits: [u32; 3],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeMapBindingSnapshot {
    pub drawable: i32,
    pub landmark: Option<usize>,
    pub object_id: u32,
}

fn vec3_bits(value: Vec3) -> [u32; 3] {
    [value.x.to_bits(), value.y.to_bits(), value.z.to_bits()]
}

fn vec3_from_bits(bits: [u32; 3]) -> Vec3 {
    Vec3::new(
        f32::from_bits(bits[0]),
        f32::from_bits(bits[1]),
        f32::from_bits(bits[2]),
    )
}

fn scaffold_to_typed(row: &HostScaffoldAnim) -> BridgeScaffoldAnimSnapshot {
    BridgeScaffoldAnimSnapshot {
        id: row.id,
        create_pos_bits: vec3_bits(row.create_pos),
        rise_to_bits: vec3_bits(row.rise_to),
        build_pos_bits: vec3_bits(row.build_pos),
        motion: row.motion,
        lateral_speed_bits: row.lateral_speed.to_bits(),
        vertical_speed_bits: row.vertical_speed.to_bits(),
        last_pos_bits: vec3_bits(row.last_pos),
    }
}

fn scaffold_to_legacy(row: &BridgeScaffoldAnimSnapshot) -> HostScaffoldAnim {
    HostScaffoldAnim {
        id: row.id,
        create_pos: vec3_from_bits(row.create_pos_bits),
        rise_to: vec3_from_bits(row.rise_to_bits),
        build_pos: vec3_from_bits(row.build_pos_bits),
        motion: row.motion,
        lateral_speed: f32::from_bits(row.lateral_speed_bits),
        vertical_speed: f32::from_bits(row.vertical_speed_bits),
        last_pos: vec3_from_bits(row.last_pos_bits),
    }
}

fn span_to_typed(row: &HostBridgeSpan) -> BridgeSpanSnapshot {
    BridgeSpanSnapshot {
        object_id: row.object_id,
        from_left_bits: vec3_bits(row.from_left),
        from_right_bits: vec3_bits(row.from_right),
        to_left_bits: vec3_bits(row.to_left),
        to_right_bits: vec3_bits(row.to_right),
        was_rubble: row.was_rubble,
        scaffold_present: row.scaffold_present,
        scaffold_motion_frames: row.scaffold_motion_frames,
        scaffold_ids: row.scaffold_ids.clone(),
        tower_ids: row.tower_ids,
        death_frame: row.death_frame,
        last_body_state: row.last_body_state,
        die_fx_fired_mask: row.die_fx_fired_mask,
        die_ocl_fired_mask: row.die_ocl_fired_mask,
        scaffold_anims: row.scaffold_anims.iter().map(scaffold_to_typed).collect(),
    }
}

fn span_to_legacy(row: &BridgeSpanSnapshot) -> HostBridgeSpan {
    HostBridgeSpan {
        object_id: row.object_id,
        from_left: vec3_from_bits(row.from_left_bits),
        from_right: vec3_from_bits(row.from_right_bits),
        to_left: vec3_from_bits(row.to_left_bits),
        to_right: vec3_from_bits(row.to_right_bits),
        was_rubble: row.was_rubble,
        scaffold_present: row.scaffold_present,
        scaffold_motion_frames: row.scaffold_motion_frames,
        scaffold_ids: row.scaffold_ids.clone(),
        tower_ids: row.tower_ids,
        death_frame: row.death_frame,
        last_body_state: row.last_body_state,
        die_fx_fired_mask: row.die_fx_fired_mask,
        die_ocl_fired_mask: row.die_ocl_fired_mask,
        scaffold_anims: row.scaffold_anims.iter().map(scaffold_to_legacy).collect(),
    }
}

fn registry_to_typed(row: &HostBridgeBehaviorRegistryWire) -> BridgeRegistrySnapshot {
    BridgeRegistrySnapshot {
        scaffolds_created: row.scaffolds_created,
        rubble_restamps: row.rubble_restamps,
        splat_kills: row.splat_kills,
        mirrors: row.mirrors,
        death_links: row.death_links,
        die_fx: row.die_fx,
        die_ocl: row.die_ocl,
        damaged_syncs: row.damaged_syncs,
        spans: row
            .spans
            .iter()
            .map(|(key, span)| BridgeSpanEntrySnapshot {
                key: *key,
                span: span_to_typed(span),
            })
            .collect(),
        tower_to_span: row
            .tower_to_span
            .iter()
            .map(|(tower_id, span)| BridgeTowerLinkSnapshot {
                tower_id: *tower_id,
                span: *span,
            })
            .collect(),
    }
}

fn registry_to_wire(row: &BridgeRegistrySnapshot) -> HostBridgeBehaviorRegistryWire {
    HostBridgeBehaviorRegistryWire {
        scaffolds_created: row.scaffolds_created,
        rubble_restamps: row.rubble_restamps,
        splat_kills: row.splat_kills,
        mirrors: row.mirrors,
        death_links: row.death_links,
        die_fx: row.die_fx,
        die_ocl: row.die_ocl,
        damaged_syncs: row.damaged_syncs,
        spans: row
            .spans
            .iter()
            .map(|entry| (entry.key, span_to_legacy(&entry.span)))
            .collect(),
        tower_to_span: row
            .tower_to_span
            .iter()
            .map(|entry| (entry.tower_id, entry.span))
            .collect(),
    }
}

fn legacy_wire_to_typed(payload: BridgeBehaviorPersistPayloadWire) -> BridgeBehaviorRecordSnapshot {
    BridgeBehaviorRecordSnapshot {
        registry: registry_to_typed(&payload.registry),
        map_bridges: payload
            .map_bridges
            .iter()
            .map(|(drawable, landmark, object_id)| BridgeMapBindingSnapshot {
                drawable: *drawable,
                landmark: *landmark,
                object_id: *object_id,
            })
            .collect(),
    }
}

fn typed_to_legacy_wire(payload: &BridgeBehaviorRecordSnapshot) -> BridgeBehaviorPersistPayloadWire {
    BridgeBehaviorPersistPayloadWire {
        registry: registry_to_wire(&payload.registry),
        map_bridges: payload
            .map_bridges
            .iter()
            .map(|row| (row.drawable, row.landmark, row.object_id))
            .collect(),
    }
}

fn wire_registry_to_live(
    registry: &HostBridgeBehaviorRegistryWire,
) -> SaveLoadResult<HostBridgeBehaviorRegistry> {
    let bytes = bincode_legacy::serialize(registry).map_err(corrupted)?;
    bincode_legacy::deserialize(&bytes).map_err(corrupted)
}

fn live_registry_to_wire(
    registry: &HostBridgeBehaviorRegistry,
) -> SaveLoadResult<HostBridgeBehaviorRegistryWire> {
    let bytes = bincode_legacy::serialize(registry).map_err(corrupted)?;
    bincode_legacy::deserialize(&bytes).map_err(corrupted)
}

fn typed_to_legacy_payload(
    payload: &BridgeBehaviorRecordSnapshot,
) -> SaveLoadResult<BridgeBehaviorPersistPayload> {
    let wire = typed_to_legacy_wire(payload);
    Ok(BridgeBehaviorPersistPayload {
        registry: wire_registry_to_live(&wire.registry)?,
        map_bridges: wire.map_bridges,
    })
}

/// Re-encode the exact legacy BRBH bincode payload.
pub(crate) fn encode_typed_payload(
    payload: &BridgeBehaviorRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_rows(payload)?;
    bincode_legacy::serialize(&typed_to_legacy_wire(payload)).map_err(corrupted)
}

/// Decode exact legacy BRBH bytes; trailing bytes cannot belong to this record.
pub(crate) fn decode_legacy_payload(bytes: &[u8]) -> SaveLoadResult<BridgeBehaviorRecordSnapshot> {
    let (legacy, used): (BridgeBehaviorPersistPayloadWire, usize) =
        bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).map_err(corrupted)?;
    if used != bytes.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    let typed = legacy_wire_to_typed(legacy);
    validate_rows(&typed)?;
    Ok(typed)
}

pub(crate) fn validate_typed_payload(
    version: u32,
    payload: &BridgeBehaviorRecordSnapshot,
) -> SaveLoadResult<()> {
    if version != BRBH_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown BRBH suffix version {version}"
        )));
    }
    validate_rows(payload)
}

fn finite_vec3(bits: [u32; 3]) -> bool {
    bits.iter().all(|bits| f32::from_bits(*bits).is_finite())
}

fn validate_rows(payload: &BridgeBehaviorRecordSnapshot) -> SaveLoadResult<()> {
    let mut keys = HashSet::new();
    let mut span_ids = HashSet::new();
    for entry in &payload.registry.spans {
        let span = &entry.span;
        if !keys.insert(entry.key)
            || entry.key != span.object_id.0
            || !span_ids.insert(span.object_id)
            || !finite_vec3(span.from_left_bits)
            || !finite_vec3(span.from_right_bits)
            || !finite_vec3(span.to_left_bits)
            || !finite_vec3(span.to_right_bits)
        {
            return Err(corrupted("invalid or duplicate BRBH bridge span"));
        }
        let mut scaffolds = HashSet::new();
        for anim in &span.scaffold_anims {
            if !scaffolds.insert(anim.id)
                || !finite_vec3(anim.create_pos_bits)
                || !finite_vec3(anim.rise_to_bits)
                || !finite_vec3(anim.build_pos_bits)
                || !finite_vec3(anim.last_pos_bits)
                || !f32::from_bits(anim.lateral_speed_bits).is_finite()
                || !f32::from_bits(anim.vertical_speed_bits).is_finite()
            {
                return Err(corrupted("invalid or duplicate BRBH scaffold animation"));
            }
        }
    }
    let mut towers = HashSet::new();
    for link in &payload.registry.tower_to_span {
        if !towers.insert(link.tower_id) || !span_ids.contains(&link.span) {
            return Err(corrupted("invalid or duplicate BRBH tower link"));
        }
    }
    let mut sources = HashSet::new();
    let mut actors = HashSet::new();
    for row in &payload.map_bridges {
        let source = MapBridgeSource::from_map_indices(row.drawable, row.landmark).ok_or_else(|| {
            corrupted("invalid BRBH map bridge source")
        })?;
        if !sources.insert(source) {
            return Err(corrupted("duplicate BRBH map bridge source"));
        }
        if row.object_id != gamelogic::common::INVALID_ID && !actors.insert(ObjectId(row.object_id))
        {
            return Err(corrupted("duplicate BRBH map bridge actor"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("bridge-behavior continuation: {error}"))
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let Some(payload) = capture(game_logic) else {
        return;
    };
    // Even an empty table matters: all source bridges may have been deleted.
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(BRBH_MAGIC);
    append_u32(bytes, BRBH_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) struct PreparedBridgeBehavior {
    registry: HostBridgeBehaviorRegistry,
    bindings: BTreeMap<MapBridgeSource, ObjectId>,
}

impl PreparedBridgeBehavior {
    pub(super) fn apply(self, game_logic: &mut GameLogic) -> BTreeMap<MapBridgeSource, ObjectId> {
        game_logic.bridge_behavior.restore(self.registry);
        self.bindings
    }
}

/// Validate the saved associations against the receiving map and snapshot
/// before the live objects, bridge registry or pathfinder can be changed.
pub(super) fn prepare(
    records: &LifecycleRecords<'_>,
    snapshot: &super::WorldSnapshot,
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<PreparedBridgeBehavior>> {
    let mut decks = HashMap::new();
    let mut duplicate_deck = None;
    game_logic
        .world_services
        .terrain()
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .for_each_bridge(|bridge| {
            let info = bridge.get_bridge_info();
            if let Some(source) = MapBridgeSource::of(info) {
                if decks.insert(source, bridge_deck_corners(info)).is_some() {
                    duplicate_deck = Some(source);
                }
            }
        });
    if let Some(source) = duplicate_deck {
        return Err(SaveLoadError::Corrupted(format!(
            "duplicate map bridge source {source:?} in receiving terrain"
        )));
    }
    let Some(record) = records.get(BRBH_MAGIC) else {
        return if decks.is_empty() {
            Ok(None)
        } else {
            Err(SaveLoadError::Corrupted(
                "saved map bridge source identities are missing".into(),
            ))
        };
    };

    if record.version() != BRBH_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown BRBH suffix version {}",
            record.version()
        )));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::BridgeBehavior(payload)) => payload.clone(),
        Some(_) => return Err(corrupted("invalid typed bridge-behavior representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(record.version(), &typed)?;
    let payload = typed_to_legacy_payload(&typed)?;
    let mut bindings = BTreeMap::new();
    let mut actors = HashSet::with_capacity(payload.map_bridges.len());
    // Check identity uniqueness first so a conflicting row cannot be
    // misreported as a geometry mismatch.
    for (drawable, landmark, raw_id) in payload.map_bridges {
        let source = MapBridgeSource::from_map_indices(drawable, landmark).ok_or_else(|| {
            SaveLoadError::Corrupted(format!(
                "invalid map bridge source ({drawable}, {landmark:?})"
            ))
        })?;
        let id = ObjectId(raw_id);
        if bindings.insert(source, id).is_some() {
            return Err(SaveLoadError::Corrupted(format!(
                "duplicate map bridge source {source:?}"
            )));
        }
        if raw_id != gamelogic::common::INVALID_ID && !actors.insert(id) {
            return Err(SaveLoadError::Corrupted(format!(
                "duplicate map bridge actor {id}"
            )));
        }
    }
    for (&source, &id) in &bindings {
        let deck = decks.get(&source).ok_or_else(|| {
            SaveLoadError::Corrupted(format!("unknown map bridge source {source:?}"))
        })?;
        if id.0 == gamelogic::common::INVALID_ID {
            continue;
        }
        let actor = snapshot
            .objects
            .get(&id)
            .filter(|object| object.id == id)
            .ok_or_else(|| {
                SaveLoadError::Corrupted(format!("missing map bridge actor {id} for {source:?}"))
            })?;
        if !super::receiving_template::resolve(game_logic, &actor.template_name)?
            .is_some_and(|template| template.is_kind_of(KindOf::Bridge))
        {
            return Err(SaveLoadError::Corrupted(format!(
                "map bridge actor {id} for {source:?} does not have a bridge template"
            )));
        }
        let span = payload
            .registry
            .span(id)
            .filter(|span| span.object_id == id)
            .ok_or_else(|| {
                SaveLoadError::Corrupted(format!("missing map bridge behavior {id} for {source:?}"))
            })?;
        if *deck != [span.from_left, span.from_right, span.to_left, span.to_right] {
            return Err(SaveLoadError::Corrupted(format!(
                "map bridge geometry differs for {source:?} and actor {id}"
            )));
        }
    }
    // TerrainLogic::loadPostProcess prunes missing actors, including decks
    // admitted without GenericBridge when the map was first loaded.
    bindings.retain(|_, id| id.0 != gamelogic::common::INVALID_ID);

    Ok(Some(PreparedBridgeBehavior {
        registry: payload.registry,
        bindings,
    }))
}

fn capture(game_logic: &GameLogic) -> Option<BridgeBehaviorRecordSnapshot> {
    let mut registry = game_logic.bridge_behavior.clone();
    let mut map_bridges = Vec::new();
    game_logic
        .world_services
        .terrain()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .for_each_bridge(|bridge| {
            let info = bridge.get_bridge_info();
            if MapBridgeSource::of(info).is_none() {
                return;
            }
            let id = ObjectId(info.bridge_object_id);
            if game_logic.host_object(id).is_some() {
                map_bridges.push((info.bridge_index, info.source_map_object_index, id.0));
            } else if registry.span(id).is_some() {
                // The Object can retire before TerrainLogic drops its deck.
                registry.unregister_span(id);
            }
        });
    let Ok(registry) = live_registry_to_wire(&registry) else {
        return None;
    };
    let mut registry = registry_to_typed(&registry);
    registry.spans.sort_by_key(|entry| entry.key);
    registry.tower_to_span.sort_by_key(|entry| entry.tower_id);
    Some(BridgeBehaviorRecordSnapshot {
        registry,
        map_bridges: map_bridges
            .iter()
            .map(|(drawable, landmark, object_id)| BridgeMapBindingSnapshot {
                drawable: *drawable,
                landmark: *landmark,
                object_id: *object_id,
            })
            .collect(),
    })
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
pub(crate) fn mutate_saved_bridge_bindings_for_test(
    snapshot: &mut super::WorldSnapshot,
    mutate: impl FnOnce(&mut Vec<(i32, Option<usize>, u32)>),
) {
    let typed = snapshot
        .lifecycle_records
        .bridge_behavior
        .as_mut()
        .expect("typed BRBH record");
    let LifecycleRecordPayload::BridgeBehavior(payload) = &mut typed.payload else {
        panic!("BRBH test mutation requires typed state")
    };
    let mut rows: Vec<(i32, Option<usize>, u32)> = payload
        .map_bridges
        .iter()
        .map(|row| (row.drawable, row.landmark, row.object_id))
        .collect();
    mutate(&mut rows);
    payload.map_bridges = rows
        .into_iter()
        .map(|(drawable, landmark, object_id)| BridgeMapBindingSnapshot {
            drawable,
            landmark,
            object_id,
        })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::bridge_behavior::{
        HostScaffoldAnim, HostScaffoldMotion, BRIDGE_SCAFFOLD_LATERAL_SPEED,
        BRIDGE_SCAFFOLD_VERTICAL_SPEED,
    };
    use crate::game_logic::ObjectId;
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_bridge_scaffold() {
        let mut source = GameLogic::new();
        let span = ObjectId(20);
        source.bridge_behavior.register_span(
            span,
            Vec3::new(-16.0, 0.0, -4.0),
            Vec3::new(16.0, 0.0, -4.0),
            Vec3::new(-16.0, 0.0, 4.0),
            Vec3::new(16.0, 0.0, 4.0),
        );
        source.bridge_behavior.bind_towers(
            span,
            [ObjectId(21), ObjectId(22), ObjectId(23), ObjectId(24)],
        );
        assert!(source.bridge_behavior.create_scaffolding(span));
        if let Some(live) = source.bridge_behavior.span_mut(span) {
            live.death_frame = 90;
            live.scaffold_ids = vec![ObjectId(30), ObjectId(31)];
            live.scaffold_motion_frames = 12;
            live.scaffold_anims = vec![HostScaffoldAnim {
                id: ObjectId(30),
                create_pos: Vec3::new(0.0, -24.0, 0.0),
                rise_to: Vec3::new(0.0, 0.0, 0.0),
                build_pos: Vec3::new(8.0, 0.0, 0.0),
                motion: HostScaffoldMotion::Rise,
                lateral_speed: BRIDGE_SCAFFOLD_LATERAL_SPEED,
                vertical_speed: BRIDGE_SCAFFOLD_VERTICAL_SPEED,
                last_pos: Vec3::new(0.0, -8.0, 0.0),
            }];
        }
        let created = source.bridge_behavior.scaffolds_created;

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(BRBH_MAGIC)
                .is_some(),
            "BRBH suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.bridge_behavior.register_span(
            ObjectId(99),
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ZERO,
        );
        restored.bridge_behavior.create_scaffolding(ObjectId(99));
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        assert_eq!(restored.bridge_behavior.scaffolds_created, created);
        assert!(restored.bridge_behavior.is_scaffold_present(span));
        assert!(restored.bridge_behavior.span(ObjectId(99)).is_none());
        let loaded = restored.bridge_behavior.span(span).expect("restored span");
        assert_eq!(
            loaded.tower_ids,
            [ObjectId(21), ObjectId(22), ObjectId(23), ObjectId(24)]
        );
        assert_eq!(loaded.death_frame, 90);
        assert_eq!(loaded.scaffold_ids, vec![ObjectId(30), ObjectId(31)]);
        assert_eq!(loaded.scaffold_motion_frames, 12);
        assert_eq!(loaded.scaffold_anims.len(), 1);
        assert_eq!(loaded.scaffold_anims[0].motion, HostScaffoldMotion::Rise);
        assert!((loaded.scaffold_anims[0].last_pos.y + 8.0).abs() < 0.01);
        assert_eq!(
            restored.bridge_behavior.span_id_for(ObjectId(21)),
            Some(span)
        );
    }

    #[test]
    fn absent_suffix_leaves_restore_registered_spans() {
        let mut logic = GameLogic::new();
        logic.bridge_behavior.register_span(
            ObjectId(3),
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ZERO,
        );
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&logic).expect("snapshot");
        let records = LifecycleRecords::parse(&[]).unwrap();
        assert!(prepare(&records, &snapshot, &logic).unwrap().is_none());
        assert!(logic.bridge_behavior.span(ObjectId(3)).is_some());
        assert!(!logic.bridge_behavior.is_scaffold_present(ObjectId(3)));
    }
}

#[cfg(test)]
mod typed_wire_tests {
    use super::*;

    pub(crate) fn sample() -> BridgeBehaviorRecordSnapshot {
        BridgeBehaviorRecordSnapshot {
            registry: BridgeRegistrySnapshot {
                scaffolds_created: 3,
                spans: vec![BridgeSpanEntrySnapshot {
                    key: 20,
                    span: BridgeSpanSnapshot {
                        object_id: ObjectId(20),
                        from_left_bits: [
                            (-0.0f32).to_bits(),
                            f32::MIN_POSITIVE.to_bits(),
                            1.0e-42f32.to_bits(),
                        ],
                        from_right_bits: vec3_bits(Vec3::new(16.0, 0.0, -4.0)),
                        to_left_bits: vec3_bits(Vec3::new(-16.0, 0.0, 4.0)),
                        to_right_bits: vec3_bits(Vec3::new(16.0, 0.0, 4.0)),
                        was_rubble: false,
                        scaffold_present: true,
                        scaffold_motion_frames: 12,
                        scaffold_ids: vec![ObjectId(30)],
                        tower_ids: [ObjectId(21), ObjectId(22), ObjectId(23), ObjectId(24)],
                        death_frame: 90,
                        last_body_state: 1,
                        die_fx_fired_mask: 3,
                        die_ocl_fired_mask: 1,
                        scaffold_anims: vec![BridgeScaffoldAnimSnapshot {
                            id: ObjectId(30),
                            create_pos_bits: vec3_bits(Vec3::new(0.0, -24.0, 0.0)),
                            rise_to_bits: [
                                1.0e-42f32.to_bits(),
                                (-0.0f32).to_bits(),
                                f32::MIN_POSITIVE.to_bits(),
                            ],
                            build_pos_bits: vec3_bits(Vec3::new(8.0, 0.0, 0.0)),
                            motion: HostScaffoldMotion::Rise,
                            lateral_speed_bits: 1.0e-42f32.to_bits(),
                            vertical_speed_bits: (-0.0f32).to_bits(),
                            last_pos_bits: vec3_bits(Vec3::new(0.0, -8.0, 0.0)),
                        }],
                    },
                }],
                tower_to_span: vec![BridgeTowerLinkSnapshot {
                    tower_id: 21,
                    span: ObjectId(20),
                }],
                ..Default::default()
            },
            map_bridges: vec![BridgeMapBindingSnapshot {
                drawable: 0,
                landmark: None,
                object_id: 20,
            }],
        }
    }

    #[test]
    fn typed_payload_reencodes_exactly_and_rejects_bad_shapes() {
        let sample = sample();
        let encoded = encode_typed_payload(&sample).unwrap();
        assert_eq!(decode_legacy_payload(&encoded).unwrap(), sample);
        assert_eq!(
            encode_typed_payload(&decode_legacy_payload(&encoded).unwrap()).unwrap(),
            encoded
        );

        let mut trailing = encoded.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());

        let mut duplicate = sample.clone();
        duplicate.registry.spans.push(duplicate.registry.spans[0].clone());
        assert!(validate_typed_payload(BRBH_VERSION, &duplicate).is_err());
        assert!(validate_typed_payload(BRBH_VERSION + 1, &sample).is_err());

        let mut nan = sample;
        nan.registry.spans[0].span.scaffold_anims[0].vertical_speed_bits = f32::NAN.to_bits();
        assert!(validate_typed_payload(BRBH_VERSION, &nan).is_err());
    }

    #[test]
    fn live_registry_wire_view_preserves_spans_for_typed_capture() {
        let mut source = GameLogic::new();
        let span = ObjectId(20);
        source.bridge_behavior.register_span(
            span,
            Vec3::new(-16.0, 0.0, -4.0),
            Vec3::new(16.0, 0.0, -4.0),
            Vec3::new(-16.0, 0.0, 4.0),
            Vec3::new(16.0, 0.0, 4.0),
        );
        let wire = live_registry_to_wire(&source.bridge_behavior).expect("wire view");
        assert_eq!(wire.spans.len(), 1);
        assert_eq!(wire.spans[0].0, 20);
    }
}
