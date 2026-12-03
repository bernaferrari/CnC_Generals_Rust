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
use crate::game_logic::{GameLogic, KindOf, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::bridge_behavior::{
    BridgeRegistrySnapshot, HostBridgeBehaviorRegistry, MapBridgeSource,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

const BRBH_MAGIC: &[u8; 4] = b"BRBH";
const BRBH_VERSION: u32 = 2;

/// Typed bridge state and the map's stable source identities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BridgeBehaviorRecordSnapshot {
    pub registry: BridgeRegistrySnapshot,
    pub map_bridges: Vec<BridgeMapBindingSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeMapBindingSnapshot {
    pub drawable: i32,
    pub landmark: Option<usize>,
    pub object_id: u32,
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
        let source = MapBridgeSource::from_map_indices(row.drawable, row.landmark)
            .ok_or_else(|| corrupted("invalid BRBH map bridge source"))?;
        if !sources.insert(source) {
            return Err(corrupted("duplicate BRBH map bridge source"));
        }
        if row.object_id != generals_game_domain::primitives::INVALID_ID
            && !actors.insert(ObjectId(row.object_id))
        {
            return Err(corrupted("duplicate BRBH map bridge actor"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("bridge-behavior continuation: {error}"))
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = capture(game_logic);
    // Even an empty table matters: all source bridges may have been deleted.
    validate_typed_payload(BRBH_VERSION, &payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::bridge_behavior(
        BRBH_VERSION,
        payload,
    )))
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
    let Some(LifecycleRecordPayload::BridgeBehavior(typed)) = record.typed_payload() else {
        return Err(corrupted("invalid typed bridge-behavior representation"));
    };
    validate_typed_payload(record.version(), typed)?;
    let registry = HostBridgeBehaviorRegistry::from_snapshot(&typed.registry);
    let mut bindings = BTreeMap::new();
    let mut actors = HashSet::with_capacity(typed.map_bridges.len());
    // Check identity uniqueness first so a conflicting row cannot be
    // misreported as a geometry mismatch.
    for row in &typed.map_bridges {
        let BridgeMapBindingSnapshot {
            drawable,
            landmark,
            object_id: raw_id,
        } = *row;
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
        if raw_id != generals_game_domain::primitives::INVALID_ID && !actors.insert(id) {
            return Err(SaveLoadError::Corrupted(format!(
                "duplicate map bridge actor {id}"
            )));
        }
    }
    for (&source, &id) in &bindings {
        let deck = decks.get(&source).ok_or_else(|| {
            SaveLoadError::Corrupted(format!("unknown map bridge source {source:?}"))
        })?;
        if id.0 == generals_game_domain::primitives::INVALID_ID {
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
        let span = registry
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
    bindings.retain(|_, id| id.0 != generals_game_domain::primitives::INVALID_ID);

    Ok(Some(PreparedBridgeBehavior { registry, bindings }))
}

fn capture(game_logic: &GameLogic) -> BridgeBehaviorRecordSnapshot {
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
                map_bridges.push(BridgeMapBindingSnapshot {
                    drawable: info.bridge_index,
                    landmark: info.source_map_object_index,
                    object_id: id.0,
                });
            } else if registry.span(id).is_some() {
                // The Object can retire before TerrainLogic drops its deck.
                registry.unregister_span(id);
            }
        });
    BridgeBehaviorRecordSnapshot {
        registry: registry.snapshot(),
        map_bridges,
    }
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
    use crate::game_logic::ObjectId;
    use generals_sim::bridge_behavior::{
        BRIDGE_SCAFFOLD_LATERAL_SPEED, BRIDGE_SCAFFOLD_VERTICAL_SPEED, HostScaffoldAnim,
        HostScaffoldMotion,
    };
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
        let records = LifecycleRecords::default();
        assert!(prepare(&records, &snapshot, &logic).unwrap().is_none());
        assert!(logic.bridge_behavior.span(ObjectId(3)).is_some());
        assert!(!logic.bridge_behavior.is_scaffold_present(ObjectId(3)));
    }
}

#[cfg(test)]
mod typed_tests {
    use super::*;
    use generals_sim::bridge_behavior::{
        BridgeScaffoldAnimSnapshot, BridgeSpanEntrySnapshot, BridgeSpanSnapshot,
        BridgeTowerLinkSnapshot, HostScaffoldMotion,
    };
    use glam::Vec3;

    fn vec3_bits(position: Vec3) -> [u32; 3] {
        position.to_array().map(f32::to_bits)
    }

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
    fn typed_payload_rejects_invalid_version_and_rows() {
        let sample = sample();
        let mut duplicate = sample.clone();
        duplicate
            .registry
            .spans
            .push(duplicate.registry.spans[0].clone());
        assert!(validate_typed_payload(BRBH_VERSION, &duplicate).is_err());
        assert!(validate_typed_payload(BRBH_VERSION + 1, &sample).is_err());

        let mut nan = sample;
        nan.registry.spans[0].span.scaffold_anims[0].vertical_speed_bits = f32::NAN.to_bits();
        assert!(validate_typed_payload(BRBH_VERSION, &nan).is_err());
    }

    #[test]
    fn live_registry_snapshot_preserves_spans_for_typed_capture() {
        let mut source = GameLogic::new();
        let span = ObjectId(20);
        source.bridge_behavior.register_span(
            span,
            Vec3::new(-16.0, 0.0, -4.0),
            Vec3::new(16.0, 0.0, -4.0),
            Vec3::new(-16.0, 0.0, 4.0),
            Vec3::new(16.0, 0.0, 4.0),
        );
        let snapshot = capture(&source);
        assert_eq!(snapshot.registry.spans.len(), 1);
        assert_eq!(snapshot.registry.spans[0].key, 20);
    }
}
