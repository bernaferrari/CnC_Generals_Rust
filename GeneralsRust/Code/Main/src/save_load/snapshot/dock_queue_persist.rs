//! Typed C++ `DockUpdate::xfer` approach-owner lifecycle state.
//!
//! Schema 90 promotes the former opaque DCKQ payload. Typed state preserves
//! per-dock reservation vectors and active docker identities; positional
//! bincode framing, zero-id sentinels, byte order, and f32 representations are
//! representation details. Waiting bone positions retain exact IEEE bits.

use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::docking::{DYNAMIC_APPROACH_VECTOR_FLAG, DockApproachQueue};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;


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

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<DockQueueRecordSnapshot>> {
    let payload = capture(game_logic);
    if payload.queues.is_empty() && payload.active.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(payload))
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
    saved: Option<&DockQueueRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(typed) = saved else {
        clear_dock_state(game_logic);
        return Ok(());
    };
    validate_typed_payload(typed)?;
    clear_dock_state(game_logic);
    apply_payload(game_logic, typed);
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

fn clear_dock_state(game_logic: &mut GameLogic) {
    game_logic.reset_host_dock_approach_queues();
    for object in game_logic.objects.registered_values_mut() {
        object.dock_active_docker = None;
    }
}

fn apply_payload(game_logic: &mut GameLogic, payload: &DockQueueRecordSnapshot) {
    let mut restored = Vec::with_capacity(payload.queues.len());
    for entry in &payload.queues {
        let mut queue = DockApproachQueue::new(entry.number_approach_positions);
        queue.number_approach_positions = entry.number_approach_positions;
        queue.number_approach_position_bones = entry.number_approach_position_bones;
        queue.waiting_bones = entry
            .waiting_bones_bits
            .iter()
            .map(|bits| Vec3::from_array(bits.map(f32::from_bits)))
            .collect();
        queue.owners.clone_from(&entry.owners);
        queue.reached.clone_from(&entry.reached);
        queue.wait_started = entry.wait_started.iter().copied().collect();
        restored.push((entry.dock_id, queue));
    }
    game_logic.restore_host_dock_approach_queues(restored);

    for entry in &payload.active {
        let Some(object) = game_logic.host_object_mut(entry.dock_id) else {
            continue;
        };
        object.dock_active_docker = entry.active_docker;
        if let Some(docker_id) = entry.active_docker {
            game_logic.track_restored_active_docker(docker_id);
        }
    }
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
        let mut queue = DockApproachQueue::new(DYNAMIC_APPROACH_VECTOR_FLAG);
        assert_eq!(queue.reserve_approach_position(truck), Some(0));
        let mut source = GameLogic::new();
        source.restore_host_dock_approach_queues(vec![(dock, queue)]);

        let owner = super::super::LifecycleRecordSnapshots {
            dock_queues: capture_record(&source).unwrap(),
            ..Default::default()
        };
        let mut receiver = GameLogic::new();
        apply(owner.dock_queues.as_ref(), &mut receiver).unwrap();

        let restored = receiver.host_dock_approach_queue_snapshot();
        assert_eq!(
            restored[0].1.number_approach_positions,
            DYNAMIC_APPROACH_VECTOR_FLAG
        );
        assert_eq!(restored[0].1.owners[0], Some(truck));
    }

    #[test]
    fn applying_one_worlds_typed_dock_queue_does_not_clear_another_world() {
        let dock_id = ObjectId(1);
        let mut queue_a = DockApproachQueue::new(3);
        queue_a.owners[0] = Some(ObjectId(2));
        queue_a.owners[1] = Some(ObjectId(3));
        queue_a.reached[1] = true;
        let mut queue_b = DockApproachQueue::new(3);
        queue_b.owners[0] = Some(ObjectId(2));
        queue_b.reached[0] = true;

        let mut world_a = GameLogic::new();
        let mut world_b = GameLogic::new();
        world_a.restore_host_dock_approach_queues(vec![(dock_id, queue_a)]);
        world_b.restore_host_dock_approach_queues(vec![(dock_id, queue_b)]);

        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.dock_queues = capture_record(&world_a).unwrap();
        apply(snapshot.lifecycle_records.dock_queues.as_ref(), &mut world_a).expect("restore A's queue");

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
    fn snapshot_builder_round_trips_receiving_dock_bones_and_isolates_same_ids() {
        use crate::assets::pristine_bones::{PristineBoneAssets, PristineBoneSource};
        use crate::fixture_content::{FixtureObject, admit_fixture_objects};
        use crate::game_logic::{AIState, DockKind, Team};

        struct WaitingBone(Option<Vec3>);

        impl PristineBoneAssets for WaitingBone {
            fn pristine_bones_for_draws(
                &self,
                source: &PristineBoneSource<'_>,
                prefix: &str,
                start: i32,
                limit: usize,
            ) -> Result<Vec<glam::Mat4>, String> {
                let draws = source.drawings.native_render_draws(source.condition_bits)
                    .expect("receiving warehouse Draw");
                assert!(draws[0].model_key.eq_ignore_ascii_case("WarehouseArt"));
                assert_eq!((prefix, start, limit), ("DockWaiting", 1, 9));
                Ok(self.0.into_iter()
                    .map(|point| glam::Mat4::from_translation(Vec3::new(point.x, point.z, point.y)))
                    .collect())
            }
        }

        fn admitted_world(kinds: &str) -> GameLogic {
            let mut world = GameLogic::new();
            world.force_map_loaded_for_path_test(true);

            // Warehouse and trucks come from authored INI admitted before
            // the match, as GameEngine::init loads Object.ini before NewGame.
            admit_fixture_objects(
                &mut world,
                &[
                    FixtureObject::new("SnapshotSupplyWarehouse")
                        .kind_of(kinds)
                        .health(1_000.0)
                        .module("Behavior = SupplyWarehouseDockUpdate Dock\nEnd")
                        .module("Draw = W3DModelDraw Draw\n DefaultConditionState\n Model = WarehouseArt\n End\nEnd"),
                    FixtureObject::new("SnapshotSupplyTruck")
                        .kind_of("VEHICLE HARVESTER SELECTABLE")
                        .health(200.0)
                        .module("Behavior = SupplyTruckAIUpdate TruckAI\nEnd"),
                ],
            );
            world
        }

        fn make_world(kinds: &str, waiting_point: Vec3) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
            let mut world = admitted_world(kinds);
            let dock = world
                .create_object("SnapshotSupplyWarehouse", Team::USA, Vec3::ZERO)
                .expect("warehouse");
            let active = world
                .create_object("SnapshotSupplyTruck", Team::USA, waiting_point)
                .expect("active docker");
            let waiting = world
                .create_object("SnapshotSupplyTruck", Team::USA, waiting_point)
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

        let source_point = Vec3::new(23.0, 0.0, 8.0);
        let other_point = Vec3::new(35.0, 0.0, 51.0);
        let source_bones = WaitingBone(Some(source_point));
        let other_bones = WaitingBone(Some(other_point));
        let warehouse_kinds = "STRUCTURE SUPPLY_SOURCE";
        let (mut source, dock, active, waiting) = make_world(warehouse_kinds, source_point);
        let (mut other, other_dock, other_active, other_waiting) = make_world(warehouse_kinds, other_point);
        assert_eq!(
            (dock, active, waiting),
            (other_dock, other_active, other_waiting)
        );

        // Populate both worlds through the live docking entry point, interleaved
        // with identical object IDs. The waiting docker is already at its
        // approach point, so the real queue records reached + clearance time.
        source.set_current_frame(41);
        other.set_current_frame(17);
        assert_eq!(source.try_claim_dock(dock, active, Some(&source_bones)).expect("result"), true);
        assert_eq!(
            other
                .try_claim_dock(other_dock, other_active, Some(&other_bones))
                .expect("result"),
            true
        );
        assert_eq!(source.try_claim_dock(dock, waiting, Some(&source_bones)).expect("result"), false);
        assert_eq!(
            other
                .try_claim_dock(other_dock, other_waiting, Some(&other_bones))
                .expect("result"),
            false
        );

        let queue_for = |world: &GameLogic| {
            world
                .host_dock_approach_queue_snapshot()
                .into_iter()
                .find(|(id, _)| *id == dock)
                .map(|(_, queue)| queue)
                .expect("production queue")
        };
        let source_queue = queue_for(&source);
        assert_eq!(source_queue.waiting_bones, [source_point]);
        let waiting_slot = source_queue.index_of(waiting).expect("waiting reservation") as usize;
        assert!(source_queue.reached[waiting_slot]);
        assert_eq!(source_queue.wait_started.get(&waiting), Some(&41));
        assert_eq!(
            source.host_object(dock).unwrap().dock_active_docker,
            Some(active)
        );

        let other_queue_before = queue_for(&other);
        assert_eq!(other_queue_before.waiting_bones, [other_point]);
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
        assert!(snapshot.lifecycle_records.dock_queues.is_some());
        let bytes = generals_save::encode(&snapshot).expect("encode typed archive");
        let snapshot = generals_save::decode(&bytes).expect("decode typed archive");

        // Authored definitions are not serialized; the loading game admits
        // the same INI before the save is applied.
        let mut restored = admitted_world(warehouse_kinds);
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
        assert_eq!(restored_queue.number_approach_position_bones, 1);
        assert_eq!(restored_queue.waiting_bones, [source_point]);

        // Exercise the restored state through the production entry point again:
        // the current active docker still blocks the waiter, and its timeout
        // age continues from the captured frame instead of restarting.
        restored.set_current_frame(42);
        assert_eq!(
            restored.try_claim_dock(dock, waiting, None).expect("result"),
            false
        );
        let continued_queue = queue_for(&restored);
        assert_eq!(continued_queue.wait_started.get(&waiting), Some(&41));
        assert!(continued_queue.reached[restored_slot]);

        // A real Draw answer with no bones restores the boneless approach.
        // An unavailable provider above preserves the save's cached point.
        assert!(!restored.try_claim_dock(dock, waiting, Some(&WaitingBone(None))).unwrap());
        assert!(queue_for(&restored).waiting_bones.is_empty());

        // Capturing/restoring A must not mutate the other world with identical
        // dock/docker IDs. Compare its full queue payload and active module
        // state to the pre-restore snapshot.
        let other_queue_after = queue_for(&other);
        let after_slot = other_queue_after
            .index_of(other_waiting)
            .expect("other reservation remains") as usize;
        assert_eq!(other_queue_after.waiting_bones, [other_point]);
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

        let (mut ignored, ignored_dock, ignored_truck, _) =
            make_world("STRUCTURE SUPPLY_SOURCE IGNORE_DOCKING_BONES", Vec3::ZERO);
        assert!(ignored
            .try_claim_dock(ignored_dock, ignored_truck, Some(&source_bones))
            .unwrap());
        assert!(queue_for(&ignored).waiting_bones.is_empty());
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
            payload,
        );
        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = super::super::SnapshotBuilder::new()
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("duplicate queue dock"),
            "{error}"
        );
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }
}
