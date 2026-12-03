//! Typed C++ `DockUpdate::xfer` approach-owner lifecycle state.
//!
//! Schema 90 promotes the former opaque DCKQ payload. Typed state preserves
//! per-dock reservation vectors and active docker identities; positional
//! bincode framing, zero-id sentinels, byte order, and f32 representations are
//! representation details. Waiting bone positions retain exact IEEE bits.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_supply_gather::{
    DYNAMIC_APPROACH_VECTOR_FLAG, HostDockApproachQueue,
};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const DCKQ_MAGIC: &[u8; 4] = b"DCKQ";
const DCKQ_VERSION: u32 = 1;

/// Schema-90 typed dock queue and active-docker state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DockQueueRecordSnapshot {
    pub queues: Vec<DockQueueSnapshot>,
    pub active: Vec<DockActiveSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockQueueSnapshot {
    pub dock_id: ObjectId,
    pub number_approach_positions: i32,
    pub number_approach_position_bones: i32,
    /// Exact IEEE-754 bits for each waiting bone position.
    pub waiting_bones_bits: Vec<[u32; 3]>,
    pub owners: Vec<Option<ObjectId>>,
    pub reached: Vec<bool>,
    pub wait_started: Vec<(ObjectId, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockActiveSnapshot {
    pub dock_id: ObjectId,
    pub active_docker: Option<ObjectId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct DockQueuePersistPayload {
    queues: Vec<DockQueuePersist>,
    active: Vec<DockActivePersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DockQueuePersist {
    dock_id: u32,
    number_approach_positions: i32,
    number_approach_position_bones: i32,
    waiting_bones: Vec<[f32; 3]>,
    owners: Vec<u32>,
    reached: Vec<bool>,
    wait_started: Vec<(u32, u32)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DockActivePersist {
    dock_id: u32,
    /// C++ `m_activeDocker`; 0 = `INVALID_ID`.
    active_docker: u32,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = capture(game_logic);
    if payload.queues.is_empty() && payload.active.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::dock_queues(
        DCKQ_VERSION,
        payload,
    )))
}

#[cfg(test)]
pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let payload = capture(game_logic);
    if payload.queues.is_empty() && payload.active.is_empty() {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(DCKQ_MAGIC);
    append_u32(bytes, DCKQ_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub fn encode_typed_payload(snapshot: &DockQueueRecordSnapshot) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(snapshot)?;
    bincode_legacy::serialize(&typed_to_legacy(snapshot))
        .map_err(|error| corrupted(format!("serialize typed payload: {error}")))
}

pub fn decode_legacy_payload(bytes: &[u8]) -> SaveLoadResult<DockQueueRecordSnapshot> {
    let (legacy, consumed): (DockQueuePersistPayload, usize) =
        bincode::serde::decode_from_slice(bytes, bincode::config::legacy())
            .map_err(|error| corrupted(format!("decode legacy payload: {error}")))?;
    if consumed != bytes.len() {
        return Err(corrupted("trailing bytes"));
    }
    let snapshot = legacy_to_typed(legacy);
    validate_typed_payload(&snapshot)?;
    Ok(snapshot)
}

pub fn validate_typed_payload(snapshot: &DockQueueRecordSnapshot) -> SaveLoadResult<()> {
    let mut queue_docks = HashSet::new();
    for queue in &snapshot.queues {
        if queue.dock_id.0 == 0 {
            return Err(corrupted("zero queue dock id"));
        }
        if !queue_docks.insert(queue.dock_id) {
            return Err(corrupted("duplicate queue dock"));
        }
        // DockUpdate::xfer writes -1 for dynamic approach vectors.
        if queue.number_approach_positions < DYNAMIC_APPROACH_VECTOR_FLAG
            || queue.number_approach_position_bones < 0
        {
            return Err(corrupted("negative approach counts"));
        }
        if queue.owners.len() != queue.reached.len() {
            return Err(corrupted("owner/reached length mismatch"));
        }
        if queue
            .owners
            .iter()
            .flatten()
            .chain(queue.wait_started.iter().map(|(id, _)| id))
            .any(|id| id.0 == 0)
        {
            return Err(corrupted("zero docker id"));
        }
        for bone in &queue.waiting_bones_bits {
            if bone.iter().any(|bits| !f32::from_bits(*bits).is_finite()) {
                return Err(corrupted("non-finite waiting bone"));
            }
        }
        let mut waits = HashSet::new();
        for (docker, _) in &queue.wait_started {
            if !waits.insert(*docker) {
                return Err(corrupted("duplicate wait-started docker"));
            }
        }
    }
    let mut active_docks = HashSet::new();
    for active in &snapshot.active {
        if active.dock_id.0 == 0 || active.active_docker == Some(ObjectId(0)) {
            return Err(corrupted("zero active dock identity"));
        }
        if !active_docks.insert(active.dock_id) {
            return Err(corrupted("duplicate active dock"));
        }
    }
    Ok(())
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(DCKQ_MAGIC) else {
        clear_dock_state(game_logic);
        return Ok(());
    };
    if record.version() != DCKQ_VERSION {
        return Err(corrupted(format!("unsupported version {}", record.version())));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::DockQueues(typed)) => typed.clone(),
        Some(_) => return Err(corrupted("invalid typed dock-queue representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    let encoded = encode_typed_payload(&typed)?;
    let (payload, consumed): (DockQueuePersistPayload, usize) =
        bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
            .map_err(|error| corrupted(format!("decode live payload: {error}")))?;
    if consumed != encoded.len() {
        return Err(corrupted("trailing live payload bytes"));
    }
    clear_dock_state(game_logic);
    apply_payload(game_logic, payload);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> DockQueueRecordSnapshot {
    let (queue_snapshot, active_snapshot) = game_logic.host_dock_approach_snapshot();
    let mut queues: Vec<_> = queue_snapshot
        .into_iter()
        .map(|(dock_id, queue)| DockQueueSnapshot {
            dock_id,
            number_approach_positions: queue.number_approach_positions,
            number_approach_position_bones: queue.number_approach_position_bones,
            waiting_bones_bits: queue
                .waiting_bones
                .iter()
                .map(|bone| [bone.x.to_bits(), bone.y.to_bits(), bone.z.to_bits()])
                .collect(),
            owners: queue.owners.clone(),
            reached: queue.reached.clone(),
            wait_started: {
                let mut waits: Vec<(ObjectId, u32)> = queue
                    .wait_started
                    .iter()
                    .map(|(id, frame)| (*id, *frame))
                    .collect();
                waits.sort_by_key(|(id, _)| *id);
                waits
            },
        })
        .collect();
    queues.sort_by_key(|queue| queue.dock_id);

    let mut active: Vec<_> = active_snapshot
        .into_iter()
        .map(|(dock_id, docker)| DockActiveSnapshot {
            dock_id,
            active_docker: Some(docker),
        })
        .collect();
    active.sort_by_key(|row| row.dock_id);
    DockQueueRecordSnapshot { queues, active }
}

fn legacy_to_typed(legacy: DockQueuePersistPayload) -> DockQueueRecordSnapshot {
    DockQueueRecordSnapshot {
        queues: legacy
            .queues
            .into_iter()
            .map(|row| DockQueueSnapshot {
                dock_id: ObjectId(row.dock_id),
                number_approach_positions: row.number_approach_positions,
                number_approach_position_bones: row.number_approach_position_bones,
                waiting_bones_bits: row
                    .waiting_bones
                    .into_iter()
                    .map(|xyz| [xyz[0].to_bits(), xyz[1].to_bits(), xyz[2].to_bits()])
                    .collect(),
                owners: row
                    .owners
                    .into_iter()
                    .map(|id| (id != 0).then_some(ObjectId(id)))
                    .collect(),
                reached: row.reached,
                wait_started: row
                    .wait_started
                    .into_iter()
                    .map(|(id, frame)| (ObjectId(id), frame))
                    .collect(),
            })
            .collect(),
        active: legacy
            .active
            .into_iter()
            .map(|row| DockActiveSnapshot {
                dock_id: ObjectId(row.dock_id),
                active_docker: (row.active_docker != 0).then_some(ObjectId(row.active_docker)),
            })
            .collect(),
    }
}

fn typed_to_legacy(snapshot: &DockQueueRecordSnapshot) -> DockQueuePersistPayload {
    DockQueuePersistPayload {
        queues: snapshot
            .queues
            .iter()
            .map(|row| DockQueuePersist {
                dock_id: row.dock_id.0,
                number_approach_positions: row.number_approach_positions,
                number_approach_position_bones: row.number_approach_position_bones,
                waiting_bones: row
                    .waiting_bones_bits
                    .iter()
                    .map(|bits| {
                        [
                            f32::from_bits(bits[0]),
                            f32::from_bits(bits[1]),
                            f32::from_bits(bits[2]),
                        ]
                    })
                    .collect(),
                owners: row
                    .owners
                    .iter()
                    .map(|owner| owner.map(|id| id.0).unwrap_or(0))
                    .collect(),
                reached: row.reached.clone(),
                wait_started: row
                    .wait_started
                    .iter()
                    .map(|(id, frame)| (id.0, *frame))
                    .collect(),
            })
            .collect(),
        active: snapshot
            .active
            .iter()
            .map(|row| DockActivePersist {
                dock_id: row.dock_id.0,
                active_docker: row.active_docker.map(|id| id.0).unwrap_or(0),
            })
            .collect(),
    }
}

fn clear_dock_state(game_logic: &mut GameLogic) {
    game_logic.reset_host_dock_approach_queues();
    for object in game_logic.objects.registered_values_mut() {
        object.dock_active_docker = None;
    }
}

fn apply_payload(game_logic: &mut GameLogic, payload: DockQueuePersistPayload) {
    let mut restored = Vec::with_capacity(payload.queues.len());
    for entry in payload.queues {
        let slot_count = entry.owners.len().max(entry.reached.len());
        let mut queue = HostDockApproachQueue::new(entry.number_approach_positions);
        queue.number_approach_positions = entry.number_approach_positions;
        queue.number_approach_position_bones = entry.number_approach_position_bones;
        queue.waiting_bones = entry
            .waiting_bones
            .iter()
            .map(|xyz| Vec3::new(xyz[0], xyz[1], xyz[2]))
            .collect();
        queue.owners = entry
            .owners
            .into_iter()
            .map(|id| (id != 0).then_some(ObjectId(id)))
            .collect();
        queue.reached = entry.reached;
        if queue.owners.len() < slot_count {
            queue.owners.resize(slot_count, None);
        }
        if queue.reached.len() < slot_count {
            queue.reached.resize(slot_count, false);
        }
        queue.wait_started = entry
            .wait_started
            .into_iter()
            .filter(|(id, _)| *id != 0)
            .map(|(id, frame)| (ObjectId(id), frame))
            .collect::<HashMap<_, _>>();
        restored.push((ObjectId(entry.dock_id), queue));
    }
    game_logic.restore_host_dock_approach_queues(restored);

    for entry in payload.active {
        let dock_id = ObjectId(entry.dock_id);
        let active_docker = (entry.active_docker != 0).then_some(ObjectId(entry.active_docker));
        let Some(object) = game_logic.host_object_mut(dock_id) else {
            continue;
        };
        object.dock_active_docker = active_docker;
        if let Some(docker_id) = active_docker {
            game_logic.track_restored_active_docker(docker_id);
        }
    }
}

#[cfg(test)]
fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("dock-queue lifecycle record: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_approach_slot_survives_typed_world_capture() {
        let dock = ObjectId(1);
        let truck = ObjectId(2);
        let mut queue = HostDockApproachQueue::new(DYNAMIC_APPROACH_VECTOR_FLAG);
        assert_eq!(queue.reserve_approach_position(truck), Some(0));
        let mut source = GameLogic::new();
        source.restore_host_dock_approach_queues(vec![(dock, queue)]);

        let owner = super::super::LifecycleRecordSnapshots {
            dock_queues: capture_record(&source).unwrap(),
            ..Default::default()
        };
        let records = LifecycleRecords::from_typed(&owner).unwrap();
        let mut receiver = GameLogic::new();
        apply(&records, &mut receiver).unwrap();

        let restored = receiver.host_dock_approach_queue_snapshot();
        assert_eq!(restored[0].1.number_approach_positions, DYNAMIC_APPROACH_VECTOR_FLAG);
        assert_eq!(restored[0].1.owners[0], Some(truck));
    }

    #[test]
    fn applying_one_worlds_dock_queue_tail_does_not_clear_another_world() {
        let dock_id = ObjectId(1);
        let mut queue_a = HostDockApproachQueue::new(3);
        queue_a.owners[0] = Some(ObjectId(2));
        queue_a.owners[1] = Some(ObjectId(3));
        queue_a.reached[1] = true;
        let mut queue_b = HostDockApproachQueue::new(3);
        queue_b.owners[0] = Some(ObjectId(2));
        queue_b.reached[0] = true;

        let mut world_a = GameLogic::new();
        let mut world_b = GameLogic::new();
        world_a.restore_host_dock_approach_queues(vec![(dock_id, queue_a)]);
        world_b.restore_host_dock_approach_queues(vec![(dock_id, queue_b)]);

        let mut tail_a = Vec::new();
        append_to_lifecycle_tail(&mut tail_a, &world_a);
        apply(&LifecycleRecords::parse(&tail_a).unwrap(), &mut world_a).expect("restore A's queue");

        let restored_a = world_a.host_dock_approach_queue_snapshot();
        assert_eq!(restored_a.len(), 1);
        assert_eq!(restored_a[0].1.owners[0], Some(ObjectId(2)));
        assert_eq!(restored_a[0].1.owners[1], Some(ObjectId(3)));
        assert!(restored_a[0].1.reached[1]);

        let still_b = world_b.host_dock_approach_queue_snapshot();
        assert_eq!(still_b.len(), 1);
        assert_eq!(still_b[0].1.owners[0], Some(ObjectId(2)));
        assert!(still_b[0].1.reached[0]);
    }

    #[test]
    fn snapshot_builder_round_trips_production_dock_queue_and_isolates_same_ids() {
        use crate::fixture_content::{admit_fixture_objects, FixtureObject};
        use crate::game_logic::{AIState, DockKind, Team};

        fn admitted_world() -> GameLogic {
            let mut world = GameLogic::new();
            world.force_map_loaded_for_path_test(true);

            // Warehouse and trucks come from authored INI admitted before
            // the match, as GameEngine::init loads Object.ini before NewGame.
            admit_fixture_objects(
                &mut world,
                &[
                    FixtureObject::new("SnapshotSupplyWarehouse")
                        .kind_of("STRUCTURE SUPPLY_SOURCE")
                        .health(1_000.0)
                        .module("Behavior = SupplyWarehouseDockUpdate Dock\nEnd"),
                    FixtureObject::new("SnapshotSupplyTruck")
                        .kind_of("VEHICLE HARVESTER SELECTABLE")
                        .health(200.0)
                        .module("Behavior = SupplyTruckAIUpdate TruckAI\nEnd"),
                ],
            );
            world
        }

        fn make_world() -> (GameLogic, ObjectId, ObjectId, ObjectId) {
            let mut world = admitted_world();
            let dock = world
                .create_object("SnapshotSupplyWarehouse", Team::USA, Vec3::ZERO)
                .expect("warehouse");
            let active = world
                .create_object("SnapshotSupplyTruck", Team::USA, Vec3::ZERO)
                .expect("active docker");
            let waiting = world
                .create_object("SnapshotSupplyTruck", Team::USA, Vec3::ZERO)
                .expect("waiting docker");
            let frame = world.frame;
            for docker in [active, waiting] {
                let object = world.host_object_mut(docker).expect("docker");
                // This is a dock-session target, not a player AttackObject
                // command: `set_target` enters Attacking, so seed the same
                // target/session state used by the production gather path.
                object.target = Some(dock);
                object.set_ai_state(
                    AIState::Gathering,
                    frame,
                    &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                );
            }
            (world, dock, active, waiting)
        }

        let (mut source, dock, active, waiting) = make_world();
        let (mut other, other_dock, other_active, other_waiting) = make_world();
        assert_eq!(
            (dock, active, waiting),
            (other_dock, other_active, other_waiting)
        );

        // Populate both worlds through the live docking entry point, interleaved
        // with identical object IDs. The waiting docker is already at its
        // approach point, so the real queue records reached + clearance time.
        source.set_current_frame(41);
        other.set_current_frame(17);
        assert_eq!(source.try_claim_dock(dock, active).expect("result"), true);
        assert_eq!(other.try_claim_dock(other_dock, other_active).expect("result"), true);
        assert_eq!(source.try_claim_dock(dock, waiting).expect("result"), false);
        assert_eq!(other.try_claim_dock(other_dock, other_waiting).expect("result"), false);

        let queue_for = |world: &GameLogic| {
            world
                .host_dock_approach_queue_snapshot()
                .into_iter()
                .find(|(id, _)| *id == dock)
                .map(|(_, queue)| queue)
                .expect("production queue")
        };
        let source_queue = queue_for(&source);
        let waiting_slot = source_queue.index_of(waiting).expect("waiting reservation") as usize;
        assert!(source_queue.reached[waiting_slot]);
        assert_eq!(source_queue.wait_started.get(&waiting), Some(&41));
        assert_eq!(
            source.host_object(dock).unwrap().dock_active_docker,
            Some(active)
        );

        let other_queue_before = queue_for(&other);
        let other_owners_before = other_queue_before.owners.clone();
        let other_reached_before = other_queue_before.reached.clone();
        let other_wait_started_before = other_queue_before.wait_started.clone();
        let other_wait_slot = other_queue_before
            .index_of(other_waiting)
            .expect("other waiting reservation") as usize;
        assert!(other_queue_before.reached[other_wait_slot]);
        assert_eq!(
            other_queue_before.wait_started.get(&other_waiting),
            Some(&17)
        );
        assert_eq!(
            other.host_object(other_dock).unwrap().dock_active_docker,
            Some(other_active)
        );

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("capture");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(DCKQ_MAGIC)
                .is_some()
        );

        // Authored definitions are not serialized; the loading game admits
        // the same INI before the save is applied.
        let mut restored = admitted_world();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        assert_eq!(
            restored
                .host_object(dock)
                .unwrap()
                .thing()
                .template
                .dock_kind,
            DockKind::SupplyWarehouse,
            "restore must use the authoritative warehouse template"
        );
        assert_eq!(
            restored.host_object(dock).unwrap().dock_active_docker,
            Some(active)
        );
        let restored_queue = queue_for(&restored);
        let restored_slot = restored_queue
            .index_of(waiting)
            .expect("restored waiting reservation") as usize;
        assert!(restored_queue.reached[restored_slot]);
        assert_eq!(restored_queue.wait_started.get(&waiting), Some(&41));
        assert_eq!(restored_queue.number_approach_positions, 9);
        assert_eq!(restored_queue.number_approach_position_bones, 0);

        // Exercise the restored state through the production entry point again:
        // the current active docker still blocks the waiter, and its timeout
        // age continues from the captured frame instead of restarting.
        restored.set_current_frame(42);
        assert_eq!(restored.try_claim_dock(dock, waiting).expect("result"), false);
        let continued_queue = queue_for(&restored);
        assert_eq!(continued_queue.wait_started.get(&waiting), Some(&41));
        assert!(continued_queue.reached[restored_slot]);

        // Capturing/restoring A must not mutate the other world with identical
        // dock/docker IDs. Compare its full queue payload and active module
        // state to the pre-restore snapshot.
        let other_queue_after = queue_for(&other);
        let after_slot = other_queue_after
            .index_of(other_waiting)
            .expect("other reservation remains") as usize;
        assert_eq!(other_queue_after.owners, other_owners_before);
        assert_eq!(other_queue_after.reached, other_reached_before);
        assert_eq!(other_queue_after.wait_started, other_wait_started_before);
        assert!(other_queue_after.reached[after_slot]);
        assert_eq!(
            other_queue_after.wait_started.get(&other_waiting),
            Some(&17)
        );
        assert_eq!(
            other.host_object(other_dock).unwrap().dock_active_docker,
            Some(other_active)
        );
    }

    fn sample_payload() -> DockQueueRecordSnapshot {
        DockQueueRecordSnapshot {
            queues: vec![DockQueueSnapshot {
                dock_id: ObjectId(9),
                number_approach_positions: 3,
                number_approach_position_bones: 1,
                waiting_bones_bits: vec![[
                    1.5f32.to_bits(),
                    (-2.25f32).to_bits(),
                    4.0f32.to_bits(),
                ]],
                owners: vec![Some(ObjectId(7)), None, Some(ObjectId(8))],
                reached: vec![true, false, true],
                wait_started: vec![(ObjectId(7), 44)],
            }],
            active: vec![DockActiveSnapshot {
                dock_id: ObjectId(9),
                active_docker: Some(ObjectId(7)),
            }],
        }
    }

    #[test]
    fn typed_dckq_payload_round_trips_exact_legacy_bits() {
        let payload = sample_payload();
        let bytes = encode_typed_payload(&payload).unwrap();
        for value in [1.5f32, -2.25f32, 4.0f32] {
            assert!(bytes
                .windows(4)
                .any(|window| window == value.to_bits().to_le_bytes()));
        }
        let decoded = decode_legacy_payload(&bytes).unwrap();
        assert_eq!(decoded, payload);
        assert_eq!(encode_typed_payload(&decoded).unwrap(), bytes);
        let snapshot = crate::save_load::snapshot::LifecycleRecordSnapshot::dock_queues(
            DCKQ_VERSION,
            payload,
        );
        let mut legacy_body = DCKQ_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&bytes);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_dckq_payload_rejects_trailing_bytes() {
        let mut bytes = encode_typed_payload(&sample_payload()).unwrap();
        bytes.push(0);
        assert!(decode_legacy_payload(&bytes).is_err());
    }

    #[test]
    fn duplicate_zero_or_nonfinite_dckq_rows_are_rejected() {
        let mut payload = sample_payload();
        payload.queues.push(payload.queues[0].clone());
        assert!(validate_typed_payload(&payload).is_err());
        let mut payload = sample_payload();
        payload.queues[0].waiting_bones_bits[0][1] = f32::NAN.to_bits();
        assert!(validate_typed_payload(&payload).is_err());
        let mut payload = sample_payload();
        payload.queues[0].owners[0] = Some(ObjectId(0));
        assert!(validate_typed_payload(&payload).is_err());
    }

    #[test]
    fn malformed_typed_dckq_rejects_before_receiver_mutation() {
        let mut payload = sample_payload();
        payload.queues.push(payload.queues[0].clone());
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.dock_queues = Some(
            crate::save_load::snapshot::LifecycleRecordSnapshot::dock_queues(DCKQ_VERSION, payload),
        );
        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = super::super::SnapshotBuilder::new()
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(error.to_string().contains("duplicate queue dock"), "{error}");
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }

    #[test]
    fn dckq_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot.lifecycle_records.combat_projectile.as_mut().unwrap().payload =
            LifecycleRecordPayload::DockQueues(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("wrong-tag DCKQ payload must be rejected"),
        };
        assert!(error.to_string().contains("semantic payload on the wrong record"), "{error}");
    }


}
