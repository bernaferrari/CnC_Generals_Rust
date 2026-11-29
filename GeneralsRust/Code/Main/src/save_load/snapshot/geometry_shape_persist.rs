//! Actual mutable Thing geometry, separate from legacy positional bounds caches.
//! GMSH is admitted only at the known CPRJ structural boundary.
use super::ObjectSnapshot;
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, HostGeometryInfo, HostGeometryType, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
const TAG: &[u8; 4] = b"GMSH";
const VERSION: u32 = 1;

/// Schema-70 typed geometry class. Legacy bincode used numeric variant
/// indices; typed storage makes invalid classes unrepresentable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeometryTypeSnapshot {
    Sphere,
    Cylinder,
    Box,
}

/// Mutable shape extents as exact IEEE bits. Bit storage preserves `-0.0` and
/// every finite authored pattern through the direct-Xfer legacy mirror.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeometryShapeSnapshot {
    pub geom_type: GeometryTypeSnapshot,
    pub is_small: bool,
    pub height_bits: u32,
    pub major_radius_bits: u32,
    pub minor_radius_bits: u32,
    pub authored: bool,
}

/// One saved mutable Object geometry row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeometryShapeRecordSnapshot {
    pub object_id: ObjectId,
    pub shape: GeometryShapeSnapshot,
}

impl GeometryShapeSnapshot {
    fn from_runtime(shape: HostGeometryInfo) -> Self {
        Self {
            geom_type: snapshot_type(shape.geom_type),
            is_small: shape.is_small,
            height_bits: shape.height.to_bits(),
            major_radius_bits: shape.major_radius.to_bits(),
            minor_radius_bits: shape.minor_radius.to_bits(),
            authored: shape.authored,
        }
    }

    fn to_runtime(self) -> HostGeometryInfo {
        HostGeometryInfo {
            geom_type: runtime_type(self.geom_type),
            is_small: self.is_small,
            height: f32::from_bits(self.height_bits),
            major_radius: f32::from_bits(self.major_radius_bits),
            minor_radius: f32::from_bits(self.minor_radius_bits),
            authored: self.authored,
        }
    }
}

fn snapshot_type(kind: HostGeometryType) -> GeometryTypeSnapshot {
    match kind {
        HostGeometryType::Sphere => GeometryTypeSnapshot::Sphere,
        HostGeometryType::Cylinder => GeometryTypeSnapshot::Cylinder,
        HostGeometryType::Box => GeometryTypeSnapshot::Box,
    }
}

fn runtime_type(kind: GeometryTypeSnapshot) -> HostGeometryType {
    match kind {
        GeometryTypeSnapshot::Sphere => HostGeometryType::Sphere,
        GeometryTypeSnapshot::Cylinder => HostGeometryType::Cylinder,
        GeometryTypeSnapshot::Box => HostGeometryType::Box,
    }
}

#[derive(Serialize, Deserialize)]
struct LegacyRecord {
    object_id: u32,
    shape: HostGeometryInfo,
}

pub(super) struct Decoded {
    pub records: Option<Vec<GeometryShapeRecordSnapshot>>,
}

pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
    let mut records: Vec<_> = world
        .host_objects()
        .registered()
        .map(|(id, object)| GeometryShapeRecordSnapshot {
            object_id: *id,
            shape: GeometryShapeSnapshot::from_runtime(*object.geometry_info()),
        })
        .collect();
    records.sort_by_key(|record| record.object_id);
    let payload = encode_typed_payload(&records)?;
    let length = u32::try_from(payload.len()).map_err(corrupted)?;
    bytes.extend_from_slice(TAG);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(())
}

/// Re-encode typed rows in the exact legacy `Vec<Record>` bincode body used
/// by the positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(
    records: &[GeometryShapeRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    let legacy: Vec<_> = records
        .iter()
        .map(|record| LegacyRecord {
            object_id: record.object_id.0,
            shape: record.shape.to_runtime(),
        })
        .collect();
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode the exact legacy bincode row body. Trailing bytes are corruption
/// because they cannot be part of the one counted row vector.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<Vec<GeometryShapeRecordSnapshot>> {
    let (records, used): (Vec<LegacyRecord>, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(records
        .into_iter()
        .map(|record| GeometryShapeRecordSnapshot {
            object_id: ObjectId(record.object_id),
            shape: GeometryShapeSnapshot::from_runtime(record.shape),
        })
        .collect())
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Object-roster coverage remains world-scoped validation below.
pub(super) fn validate_typed_payload(
    records: &[GeometryShapeRecordSnapshot],
) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(records.len());
    for record in records {
        if record.object_id.0 == 0 || !seen.insert(record.object_id) {
            return Err(corrupted("invalid or duplicate Object"));
        }
        let shape = &record.shape;
        if [
            shape.height_bits,
            shape.major_radius_bits,
            shape.minor_radius_bits,
        ]
        .into_iter()
        .map(f32::from_bits)
        .any(|value| !value.is_finite() || value < 0.)
        {
            return Err(corrupted("invalid shape extent"));
        }
    }
    Ok(())
}

pub(super) fn decode(records: &LifecycleRecords) -> SaveLoadResult<Decoded> {
    let Some(record) = records.get(TAG) else {
        return Ok(Decoded { records: None });
    };
    if record.version() != VERSION {
        return Err(corrupted("unknown version"));
    }
    let records = match record.typed_payload() {
        Some(LifecycleRecordPayload::GeometryShapes(records)) => records.clone(),
        Some(_) => return Err(corrupted("invalid typed geometry representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    Ok(Decoded {
        records: Some(records),
    })
}

pub(super) fn validate(
    records: Option<&[GeometryShapeRecordSnapshot]>,
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<()> {
    let Some(records) = records else {
        return Ok(());
    };
    validate_typed_payload(records)?;
    let mut ids = HashSet::new();
    for record in records {
        if !objects.contains_key(&record.object_id) || !ids.insert(record.object_id) {
            return Err(corrupted("unknown or duplicate Object"));
        }
    }
    if ids.len() != objects.len() {
        return Err(corrupted("incomplete Object roster"));
    }
    Ok(())
}

pub(super) fn shapes(
    records: Option<&[GeometryShapeRecordSnapshot]>,
) -> HashMap<ObjectId, HostGeometryInfo> {
    records
        .into_iter()
        .flatten()
        .map(|record| (record.object_id, record.shape.to_runtime()))
        .collect()
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("mutable geometry continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_bytes(bytes: &[u8]) -> SaveLoadResult<Decoded> {
        let records = LifecycleRecords::parse(bytes)?;
        decode(&records)
    }
    use crate::game_logic::{HostGeometryType, Team, ThingTemplate};
    use crate::save_load::SnapshotBuilder;
    #[test]
    fn actual_bincode_world_keeps_copied_mutable_shape_and_same_id_peer_reset_is_inert() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "actual_bincode_world_keeps_copied_mutable_shape_and_same_id_peer_reset_is_inert",
            || {
                let mut owner = GameLogic::new();
                let mut peer = GameLogic::new();
                for world in [&mut owner, &mut peer] {
                    world
                        .templates
                        .insert("MutableShape".into(), ThingTemplate::new("MutableShape"));
                }
                let id = owner
                    .create_object("MutableShape", Team::USA, glam::Vec3::new(10., 2., 15.))
                    .unwrap();
                let other = peer
                    .create_object("MutableShape", Team::USA, glam::Vec3::ZERO)
                    .unwrap();
                assert_eq!(id, other);
                let shape = HostGeometryInfo {
                    geom_type: HostGeometryType::Box,
                    is_small: false,
                    height: 17.,
                    major_radius: 30.,
                    minor_radius: 9.,
                    authored: true,
                };
                owner.set_fixture_object_geometry(id, shape.to_host_geometry());
                let copied = owner.host_object(id).unwrap().thing().geometry.clone();
                // Actual rebuild-hole producer uses this exact whole-geometry copy.
                peer.set_fixture_object_geometry(other, copied);
                assert_eq!(*peer.host_object(other).unwrap().geometry_info(), shape);
                let builder = SnapshotBuilder::new();
                let snapshot = builder.create_world_snapshot(&owner).unwrap();
                let bytes = bincode_legacy::serialize(&snapshot).unwrap();
                let decoded =
                    crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
                let mut restored = GameLogic::new();
                restored
                    .templates
                    .insert("MutableShape".into(), ThingTemplate::new("MutableShape"));
                builder
                    .restore_from_snapshot(&decoded, &mut restored)
                    .unwrap();
                assert_eq!(*restored.host_object(id).unwrap().geometry_info(), shape);
                assert_eq!(
                    restored.host_object(id).unwrap().get_position(),
                    glam::Vec3::new(10., 2., 15.)
                );
                peer.reset();
                drop(peer);
                assert_eq!(*owner.host_object(id).unwrap().geometry_info(), shape);
                assert_eq!(*restored.host_object(id).unwrap().geometry_info(), shape);
            },
        );
    }
    #[test]
    fn geometry_capsule_rejects_truncation_duplicate_unknown_version_and_cross_roster() {
        let mut world = GameLogic::new();
        world.templates.insert(
            "GeometryRecord".into(),
            ThingTemplate::new("GeometryRecord"),
        );
        let id = world
            .create_object("GeometryRecord", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let snapshot = SnapshotBuilder::new()
            .create_world_snapshot(&world)
            .unwrap();
        let mut prefix = Vec::new();
        let boundary = prefix.len();
        append(&mut prefix, &world).unwrap();
        for length in boundary + 4..prefix.len() {
            assert!(
                decode_bytes(&prefix[..length]).is_err(),
                "truncation {length}"
            );
        }
        let mut wrong = prefix.clone();
        wrong[boundary + 4..boundary + 8].copy_from_slice(&2_u32.to_le_bytes());
        assert!(decode_bytes(&wrong).is_err());
        let mut duplicate = prefix.clone();
        duplicate.extend_from_slice(&prefix[boundary..]);
        assert!(decode_bytes(&duplicate).is_err());
        let mut records = decode_bytes(&prefix).unwrap().records.unwrap();
        validate(Some(&records), &snapshot.objects).unwrap();
        records[0].object_id = ObjectId(id.0 + 1);
        assert!(validate(Some(&records), &snapshot.objects).is_err());
        records[0].object_id = id;
        records[0].shape.minor_radius_bits = f32::NAN.to_bits();
        assert!(validate(Some(&records), &snapshot.objects).is_err());
    }

    #[test]
    fn typed_geometry_payload_round_trips_exact_legacy_bits() {
        let rows = vec![GeometryShapeRecordSnapshot {
            object_id: ObjectId(0x1020_3040),
            shape: GeometryShapeSnapshot {
                geom_type: GeometryTypeSnapshot::Box,
                is_small: true,
                height_bits: (-0.0f32).to_bits(),
                major_radius_bits: 30.5f32.to_bits(),
                minor_radius_bits: 9.25f32.to_bits(),
                authored: true,
            },
        }];
        let mut expected = 1u64.to_le_bytes().to_vec();
        expected.extend_from_slice(&0x1020_3040u32.to_le_bytes());
        expected.extend_from_slice(&2u32.to_le_bytes());
        expected.push(1);
        expected.extend_from_slice(&(-0.0f32).to_le_bytes());
        expected.extend_from_slice(&30.5f32.to_le_bytes());
        expected.extend_from_slice(&9.25f32.to_le_bytes());
        expected.push(1);

        assert_eq!(encode_typed_payload(&rows).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), rows);
        let mut trailing = expected.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());

        let snapshot =
            crate::save_load::snapshot::LifecycleRecordSnapshot::geometry_shapes(VERSION, rows);
        let mut legacy_body = VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn malformed_typed_geometry_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "GeometryRecord".into(),
            ThingTemplate::new("GeometryRecord"),
        );
        source
            .create_object("GeometryRecord", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let builder = SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let record = snapshot
            .lifecycle_records
            .geometry_shapes
            .as_mut()
            .expect("typed GMSH record");
        let LifecycleRecordPayload::GeometryShapes(rows) = &mut record.payload else {
            panic!("schema-70 GMSH payload must be typed rows");
        };
        rows[0].shape.minor_radius_bits = f32::NAN.to_bits();

        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid shape extent"),
            "{error}"
        );
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }
}
