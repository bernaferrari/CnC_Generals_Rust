//! v9 world-tail codec for the Entity lifecycle envelope + contain/producer links.

use crate::game_logic::{GameLogic, HostRailroadCar, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use super::lifecycle_envelope::EntityLifecycleEnvelope;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LifecycleTail {
    pub envelopes: Vec<EntityLifecycleEnvelope>,
    pub contain_links: Vec<ContainLink>,
    pub producer_links: Vec<ProducerLink>,
    /// Ordered SpawnBehavior child IDs, corresponding to C++ m_spawnIDs.
    /// None means a legacy tail that predates the ordered roster contract.
    /// Some(empty) is a new-format save that authoritatively has no spawners.
    pub spawn_behavior_rosters: Option<Vec<SpawnBehaviorRoster>>,
    /// Session-owned conductor continuations, in object registration order.
    pub railroad_cars: Vec<HostRailroadCar>,
}

/// Object::xfer status belongs to each Object before its team/admission
/// callbacks. Decode the lifecycle records before retiring the receiving world.
pub(super) fn preflight_object_status_bits(
    tail: &LifecycleTail,
    objects: &std::collections::BTreeMap<ObjectId, super::object::ObjectSnapshot>,
) -> SaveLoadResult<std::collections::HashMap<ObjectId, u64>> {
    let mut result = std::collections::HashMap::new();
    for envelope in &tail.envelopes {
        let id = ObjectId(envelope.entity_id);
        if !objects.contains_key(&id) {
            return Err(SaveLoadError::Corrupted(format!("invalid Object status owner {}", id.0)));
        }
        if result.insert(id, envelope.object_status_bits).is_some() {
            return Err(SaveLoadError::Corrupted(format!("duplicate lifecycle owner {}", id.0)));
        }
    }
    Ok(result)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainLink {
    pub container_id: u32,
    pub occupant_id: u32,
    pub container_generation: u32,
    pub occupant_generation: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProducerLink {
    pub entity_id: u32,
    pub producer_id: u32,
    pub entity_generation: u32,
    pub producer_generation: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnBehaviorRoster {
    pub producer_id: u32,
    /// Ordered C++ SpawnBehavior replacement deadlines.
    pub replacement_times: Vec<u32>,
    /// Reserved in schema 119. Current snapshots always carry the deadline list.
    pub legacy_without_deadlines: bool,
    /// Spawn-point exit occupiers. Cadence belongs to the scalar Xfer runtime
    /// because SpawnBehavior.cpp:1099 transfers it between one-shot count and
    /// first-batch count.
    pub door_state: Option<Vec<Option<u32>>>,
    /// SpawnBehavior's scalar Xfer continuation. The template iterator and
    /// initial-burst countdown deliberately are not here: C++ never transfers
    /// them, so loading restores their constructor values.
    pub runtime: Option<SpawnBehaviorXferRuntime>,
    pub children: Vec<SpawnBehaviorRosterChild>,
}

/// Scalar SpawnBehavior Xfer state in the C++ transfer order
/// (SpawnBehavior.cpp:1071-1125). The list-valued replacement times and spawn
/// IDs remain ordered siblings on the roster, and `frames_to_wait` remains
/// paired with the exit-door continuation that consumes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnBehaviorXferRuntime {
    pub initial_times_inited: bool,
    pub spawn_template_name: String,
    pub oneshot_countdown: i32,
    pub frames_to_wait: i32,
    pub first_batch_count: i32,
    pub active: bool,
    pub aggregate_health: bool,
    pub spawn_count: i32,
    pub self_tasking_spawn_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnBehaviorRosterChild {
    pub child_id: u32,
    /// A stale C++ m_spawnIDs entry must not bind to a later reused ID.
    pub tombstone: bool,
    /// Exact authored spawn-point slot for Stinger children; None for
    /// ordinary SpawnBehavior children and legacy roster entries.
    pub slot: Option<u8>,
}

pub fn capture_lifecycle_tail(game_logic: &GameLogic) -> SaveLoadResult<LifecycleTail> {
    let mut tail = LifecycleTail::default();
    tail.spawn_behavior_rosters = Some(Vec::new());
    // CPP GameLogic.cpp3816-3821 never reuses ObjectIDs. These links belong
    // to this Main session; another observer's arena generation cannot author
    // the saved references. Independent GameWorld saves own their generations.
    let generation_for = |_host: ObjectId| 1;
    for object in game_logic.host_objects().registered_values() {
        if let Some(car) = game_logic.railroad.get(object.id) {
            tail.railroad_cars.push(car.capture_continuation());
        }
        tail.envelopes.push(
            object
                .entity_lifecycle_envelope()
                .map_err(|error| {
                    SaveLoadError::Corrupted(format!(
                        "lifecycle capture object {}: {error}",
                        object.id.0
                    ))
                })?,
        );
        let entity_generation = generation_for(object.id);
        for occupant in &object.occupants {
            tail.contain_links.push(ContainLink {
                container_id: object.id.0,
                occupant_id: occupant.0,
                container_generation: entity_generation,
                occupant_generation: generation_for(*occupant),
            });
        }
        if let Some(producer) = object.producer_id {
            tail.producer_links.push(ProducerLink {
                entity_id: object.id.0,
                producer_id: producer.0,
                entity_generation,
                producer_generation: generation_for(producer),
            });
        }
        let child_entries = object.spawn_behavior_children_with_slots();
        if !child_entries.is_empty() || GameLogic::supports_spawn_behavior_child_roster(object) {
            // C++ can retain an ID in m_spawnIDs after a removal path that
            // does not call onSpawnDeath. Preserve the ordered entry as an
            // explicit tombstone rather than binding an ID-reused birth.
            let children = child_entries
                .iter()
                .map(|(child_id, birth, slot)| {
                    let live_birth = game_logic.host_object(*child_id).is_some_and(|child| {
                        object.spawn_behavior_child_birth_matches(*child_id, birth, child)
                    });
                    SpawnBehaviorRosterChild {
                        child_id: child_id.0,
                        tombstone: !live_birth,
                        slot: *slot,
                    }
                })
                .collect();
            tail.spawn_behavior_rosters
                .as_mut()
                .expect("capture enables the roster section")
                .push(SpawnBehaviorRoster {
                    producer_id: object.id.0,
                    replacement_times: object.spawn_behavior.replacement_times().to_vec(),
                    legacy_without_deadlines: false,
                    runtime: Some(SpawnBehaviorXferRuntime {
                        initial_times_inited: object.spawn_behavior.initial_times_inited,
                        spawn_template_name: object.spawn_behavior.template_name.clone(),
                        oneshot_countdown: object.spawn_behavior.oneshot_remaining,
                        frames_to_wait: object.spawn_behavior.frames_to_wait,
                        first_batch_count: object.spawn_behavior.first_batch_count,
                        active: object.spawn_behavior.active,
                        aggregate_health: object.spawn_behavior.aggregate_health,
                        spawn_count: object.spawn_behavior.spawn_count,
                        self_tasking_spawn_count: object.spawn_behavior.self_tasking_spawn_count,
                    }),
                    door_state: Some(object.spawn_point_occupants.iter().map(|entry| {
                        entry.as_ref().and_then(|(id, generation)|
                            game_logic.host_object(*id)
                                .filter(|child| *generation != 0
                                    && child.visual_object_generation == *generation)
                                .map(|_| id.0))
                    }).collect()),
                    children,
                });
        }
    }
    Ok(tail)
}

/// Validate the ordered child identities against detached snapshot records
/// before SnapshotBuilder replaces any live Object in the receiving world.
pub(super) fn preflight_spawn_behavior_rosters(
    tail: &LifecycleTail,
    snapshots: &std::collections::BTreeMap<ObjectId, super::object::ObjectSnapshot>,
    receiving: &GameLogic,
) -> SaveLoadResult<()> {
    let mut supported_parents = std::collections::HashSet::new();
    for (id, snapshot) in snapshots {
        if receiving
            .supported_spawn_behavior_child_template(&snapshot.template_name)
            .map_err(|()| {
                SaveLoadError::Corrupted(format!(
                    "SpawnBehavior template name {} is ambiguous in the receiving catalog",
                    snapshot.template_name
                ))
            })?
            .is_some()
        {
            supported_parents.insert(*id);
        }
    }
    let Some(rosters) = tail.spawn_behavior_rosters.as_ref() else {
        if !supported_parents.is_empty() {
            return Err(SaveLoadError::Corrupted(
                "legacy save has no ordered SpawnBehavior roster; child order is ambiguous".into(),
            ));
        }
        return Ok(());
    };

    let mut roster_parents = std::collections::HashSet::new();
    let mut roster_children =
        std::collections::HashMap::<ObjectId, std::collections::HashSet<ObjectId>>::new();
    for roster in rosters {
        let parent_id = ObjectId(roster.producer_id);
        let parent = snapshots.get(&parent_id).ok_or_else(|| {
            SaveLoadError::Corrupted(format!(
                "SpawnBehavior roster has missing producer {}",
                parent_id.0
            ))
        })?;
        if !supported_parents.contains(&parent_id) || !roster_parents.insert(parent_id) {
            return Err(SaveLoadError::Corrupted(format!(
                "duplicate or unsupported SpawnBehavior roster producer {}",
                parent_id.0
            )));
        }
        let is_stinger = receiving.spawn_behavior_parent_uses_spawn_points(&parent.template_name);
        if let Some(runtime) = roster.runtime.as_ref()
            && !runtime.spawn_template_name.is_empty()
            && !receiving.templates.contains_key(&runtime.spawn_template_name)
        {
            return Err(SaveLoadError::Corrupted(format!(
                "SpawnBehavior roster template '{}' is missing",
                runtime.spawn_template_name
            )));
        }
        let occupants = roster.door_state.as_ref().ok_or_else(||
            SaveLoadError::Corrupted("legacy SpawnBehavior save lacks door state and cadence".into())
        )?;
        if roster.runtime.as_ref().is_some_and(|runtime| runtime.frames_to_wait > 15)
            || occupants.len() > 10
        {
            return Err(SaveLoadError::Corrupted("invalid SpawnPoint door state".into()));
        }
        let mut occupied_ids = std::collections::HashSet::new();
        for id in occupants.iter().flatten() {
            let id = ObjectId(*id);
            if id == parent_id || !occupied_ids.insert(id) || !snapshots.contains_key(&id) {
                return Err(SaveLoadError::Corrupted(format!(
                    "invalid SpawnPoint occupant {}", id.0
                )));
            }
        }
        let mut live_stinger_slots = std::collections::HashSet::new();
        if roster.legacy_without_deadlines {
            return Err(SaveLoadError::Corrupted(format!(
                "legacy SpawnBehavior roster {} lacks saved replacement deadlines",
                parent_id.0
            )));
        }
        for child_entry in &roster.children {
            let child_id = ObjectId(child_entry.child_id);
            if child_entry.tombstone {
                continue;
            }
            if is_stinger {
                let Some(slot) = child_entry.slot else {
                    return Err(SaveLoadError::Corrupted(format!(
                        "Stinger roster {} child {} has no spawn-point slot identity",
                        parent_id.0, child_id.0
                    )));
                };
                if slot >= 10 || !live_stinger_slots.insert(slot)
                    || occupants.get(slot as usize).copied().flatten() != Some(child_id.0)
                {
                    return Err(SaveLoadError::Corrupted(format!(
                        "Stinger roster {} has an invalid or duplicate live spawn-point slot {}",
                        parent_id.0, slot
                    )));
                }
            }
            if child_id == parent_id
                || !roster_children
                    .entry(parent_id)
                    .or_default()
                    .insert(child_id)
            {
                return Err(SaveLoadError::Corrupted(format!(
                    "duplicate or self-referential SpawnBehavior child {}",
                    child_id.0
                )));
            }
            let child = snapshots.get(&child_id).ok_or_else(|| {
                SaveLoadError::Corrupted(format!(
                    "live SpawnBehavior roster child {} is missing",
                    child_id.0
                ))
            })?;
            let supported_child = receiving
                .is_supported_spawn_behavior_child_template_pair(
                    &parent.template_name,
                    &child.template_name,
                )
                .map_err(|()| {
                    SaveLoadError::Corrupted(format!(
                        "SpawnBehavior template name {} is ambiguous in the receiving catalog",
                        parent.template_name
                    ))
                })?;
            if !supported_child {
                return Err(SaveLoadError::Corrupted(format!(
                    "SpawnBehavior roster child {} has invalid producer/template identity",
                    child_id.0
                )));
            }
        }
    }
    if let Some(missing) = supported_parents.difference(&roster_parents).next() {
        return Err(SaveLoadError::Corrupted(format!(
            "SpawnBehavior roster section omits supported producer {}",
            missing.0
        )));
    }
    Ok(())
}

/// Reject a missing or duplicate car before committing any receiving state.
pub(super) fn preflight_railroad_owners(
    tail: &LifecycleTail,
    mut contains_object: impl FnMut(ObjectId) -> bool,
) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::new();
    for car in &tail.railroad_cars {
        let id = car.object_id;
        if id.0 == 0 || !contains_object(id) || !seen.insert(id) {
            return Err(SaveLoadError::Corrupted(format!(
                "invalid railroad continuation owner {}", id.0
            )));
        }
    }
    Ok(())
}

pub fn apply_lifecycle_tail_to_host(
    tail: &LifecycleTail,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    apply_lifecycle_tail_to_host_inner(tail, game_logic, None)
}

/// A world snapshot already owns visibility in its Object records. Preserve
/// those values while decoding older lifecycle status masks, before any
/// candidate is installed or observed by later load continuations.
pub(super) fn apply_lifecycle_tail_to_host_with_object_snapshots(
    tail: &LifecycleTail,
    game_logic: &mut GameLogic,
    objects: &std::collections::BTreeMap<ObjectId, super::object::ObjectSnapshot>,
) -> SaveLoadResult<()> {
    apply_lifecycle_tail_to_host_inner(tail, game_logic, Some(objects))
}

fn apply_lifecycle_tail_to_host_inner(
    tail: &LifecycleTail,
    game_logic: &mut GameLogic,
    objects: Option<&std::collections::BTreeMap<ObjectId, super::object::ObjectSnapshot>>,
) -> SaveLoadResult<()> {
    // Decode the affected component candidates before replacing either owner.
    // A malformed train continuation cannot clear the running world's cars.
    preflight_railroad_owners(tail, |id| game_logic.host_objects().lookup(&id).is_some())?;
    let mut candidates = Vec::new();
    let mut railroad = crate::game_logic::host_railroad::HostRailroadRegistry::default();
    for car in &tail.railroad_cars {
        railroad.restore_car(car.clone());
    }
    for envelope in &tail.envelopes {
        let id = ObjectId(envelope.entity_id);
        if let Some(object) = game_logic.host_objects().lookup(&id) {
            let mut candidate = object.clone();
            candidate.entity_apply_lifecycle_envelope(envelope).map_err(|err| {
                SaveLoadError::Corrupted(format!("apply envelope {}: {err}", envelope.entity_id))
            })?;
            if let Some(saved) = objects.and_then(|objects| objects.get(&id)) {
                candidate.set_status_stealthed(saved.status.stealthed);
                candidate.set_status_detected(saved.status.detected);
            }
            candidates.push((id, candidate));
        }
    }
    validate_spawn_behavior_rosters(tail, game_logic, &mut candidates)?;
    validate_overlord_containment_candidates(tail, game_logic, &candidates)?;
    commit_lifecycle_candidates(game_logic, candidates)?;
    game_logic.railroad = railroad;
    apply_host_contain_producer_fixup(tail, game_logic);
    // Resolve saved rail rider IDs to births in this receiving world only
    // after all candidate objects and containment links have been installed.
    for envelope in &tail.envelopes {
        game_logic.railed_dock_rebind_after_load(ObjectId(envelope.entity_id));
    }
    Ok(())
}

fn validate_spawn_behavior_rosters(
    tail: &LifecycleTail,
    game_logic: &GameLogic,
    candidates: &mut [(ObjectId, crate::game_logic::Object)],
) -> SaveLoadResult<()> {
    let owner = |id: ObjectId| {
        candidates
            .iter()
            .rev()
            .find(|(candidate_id, _)| *candidate_id == id)
            .map(|(_, candidate)| candidate)
            .or_else(|| game_logic.host_object(id))
    };
    let Some(rosters) = tail.spawn_behavior_rosters.as_ref() else {
        let has_supported_parent = game_logic
            .host_objects()
            .registered_values()
            .any(GameLogic::supports_spawn_behavior_child_roster)
            || candidates
                .iter()
                .any(|(_, candidate)| GameLogic::supports_spawn_behavior_child_roster(candidate));
        return if has_supported_parent {
            Err(SaveLoadError::Corrupted(
                "legacy save has no ordered SpawnBehavior roster; child order is ambiguous".into(),
            ))
        } else {
            Ok(())
        };
    };

    let mut roster_ids = std::collections::HashSet::new();
    let mut resolved = Vec::with_capacity(rosters.len());
    for roster in rosters {
        let producer_id = ObjectId(roster.producer_id);
        if !roster_ids.insert(producer_id) {
            return Err(SaveLoadError::Corrupted(format!(
                "duplicate SpawnBehavior roster for producer {}",
                producer_id.0
            )));
        }
        let producer = owner(producer_id).ok_or_else(|| {
            SaveLoadError::Corrupted(format!(
                "SpawnBehavior roster has missing producer {}",
                producer_id.0
            ))
        })?;
        if !GameLogic::supports_spawn_behavior_child_roster(producer) {
            return Err(SaveLoadError::Corrupted(format!(
                "SpawnBehavior roster owner {} has no supported spawn behavior",
                producer_id.0
            )));
        }
        let saved_occupants = roster.door_state.as_ref().ok_or_else(||
            SaveLoadError::Corrupted("legacy SpawnBehavior save lacks door state and cadence".into())
        )?;
        let runtime = roster.runtime.as_ref().ok_or_else(||
            SaveLoadError::Corrupted("legacy SpawnBehavior save lacks initialization and one-shot continuation".into())
        )?;
        // C++ resolves the transferred template through ThingFactory and
        // throws SC_INVALID_DATA when the receiving session lacks that exact
        // case-sensitive name (SpawnBehavior.cpp:1075-1096).
        if !runtime.spawn_template_name.is_empty()
            && !game_logic.templates.contains_key(&runtime.spawn_template_name)
        {
            return Err(SaveLoadError::Corrupted(format!(
                "SpawnBehavior roster template '{}' is missing",
                runtime.spawn_template_name
            )));
        }
        let mut occupant_ids = std::collections::HashSet::new();
        let mut occupants = Vec::with_capacity(saved_occupants.len());
        for saved in saved_occupants {
            let Some(raw_id) = saved else {
                occupants.push(None);
                continue;
            };
            let id = ObjectId(*raw_id);
            if id == producer_id || !occupant_ids.insert(id) {
                return Err(SaveLoadError::Corrupted("duplicate or self SpawnPoint occupant".into()));
            }
            let child = owner(id).ok_or_else(||
                SaveLoadError::Corrupted(format!("SpawnPoint occupant {} is missing", id.0))
            )?;
            if child.visual_object_generation == 0 {
                return Err(SaveLoadError::Corrupted(format!(
                    "SpawnPoint occupant {} has no receiving admission generation", id.0
                )));
            }
            occupants.push(Some((id, child.visual_object_generation)));
        }
        let mut children = Vec::with_capacity(roster.children.len());
        let mut local_live_ids = std::collections::HashSet::new();
        for child_entry in &roster.children {
            let child_id = ObjectId(child_entry.child_id);
            if child_entry.tombstone {
                children.push((child_id, None, child_entry.slot));
                continue;
            }
            if child_id == producer_id || !local_live_ids.insert(child_id) {
                return Err(SaveLoadError::Corrupted(format!(
                    "duplicate or self-referential SpawnBehavior child {}",
                    child_id.0
                )));
            }
            let Some(child) = owner(child_id) else {
                return Err(SaveLoadError::Corrupted(format!(
                    "live SpawnBehavior roster child {} is missing",
                    child_id.0
                )));
            };
            if !GameLogic::is_supported_spawn_behavior_child(producer, child) {
                return Err(SaveLoadError::Corrupted(format!(
                    "SpawnBehavior roster child {} has an unsupported template",
                    child_id.0
                )));
            }
            if child.visual_object_generation == 0 {
                return Err(SaveLoadError::Corrupted(format!(
                    "SpawnBehavior roster child {} has no receiving admission generation",
                    child_id.0
                )));
            }
            children.push((child_id, Some(child.visual_object_generation), child_entry.slot));
        }
        if !candidates
            .iter()
            .any(|(candidate_id, _)| *candidate_id == producer_id)
        {
            return Err(SaveLoadError::Corrupted(format!(
                "SpawnBehavior roster producer {} has no restored envelope",
                producer_id.0
            )));
        }
        resolved.push((
            producer_id,
            children,
            roster.replacement_times.clone(),
            occupants,
            (*runtime).clone(),
        ));
    }

    for (producer_id, candidate) in candidates.iter() {
        if GameLogic::supports_spawn_behavior_child_roster(candidate)
            && !roster_ids.contains(producer_id)
        {
            return Err(SaveLoadError::Corrupted(format!(
                "SpawnBehavior roster section omits supported producer {}",
                producer_id.0
            )));
        }
    }
    for (producer_id, children, replacement_times, occupants, runtime) in resolved {
        let candidate = candidates
            .iter_mut()
            .rev()
            .find(|(candidate_id, _)| *candidate_id == producer_id)
            .map(|(_, candidate)| candidate)
            .expect("candidate producer was validated");
        // Apply in the observable C++ Xfer order: initial flag, template,
        // one-shot/cadence/first-batch scalars, replacement list, spawn ID
        // list, then active/aggregate/count scalars.
        candidate.spawn_behavior.initial_times_inited = runtime.initial_times_inited;
        candidate.spawn_behavior.template_name = runtime.spawn_template_name;
        candidate.spawn_behavior.oneshot_remaining = runtime.oneshot_countdown;
        candidate.spawn_behavior.frames_to_wait = runtime.frames_to_wait;
        candidate.spawn_behavior.first_batch_count = runtime.first_batch_count;
        candidate.spawn_behavior.restore_replacement_times(replacement_times);
        candidate.restore_spawn_behavior_children(children);
        candidate.spawn_behavior.active = runtime.active;
        candidate.spawn_behavior.aggregate_health = runtime.aggregate_health;
        candidate.spawn_behavior.spawn_count = runtime.spawn_count;
        candidate.spawn_behavior.self_tasking_spawn_count = runtime.self_tasking_spawn_count;
        // m_templateNameIterator and m_initialBurstCountdown are constructor
        // state omitted by SpawnBehavior::xfer. Loading therefore restarts
        // template rotation at the authored beginning and re-arms the authored
        // burst countdown even when the source had partially consumed it.
        let authored = GameLogic::resolve_host_spawn_behavior_spec(candidate)
            .expect("supported producer was validated");
        candidate.spawn_behavior.template_index = 0;
        candidate.spawn_behavior.initial_burst_remaining = authored.initial_burst as u32;
        candidate.spawn_point_occupants = occupants;
        candidate.spawn_point_world_poses = None;
    }
    Ok(())
}

/// Restore continuation values without admitting a new Object lifetime or
/// changing C++ registration order. This restore-only clone path runs before
/// paired native resource adoption; it is not a live callback replacement API.
fn commit_lifecycle_candidates(
    game_logic: &mut GameLogic,
    candidates: Vec<(ObjectId, crate::game_logic::Object)>,
) -> SaveLoadResult<()> {
    // Validate the complete batch before any write. Duplicate saved envelopes
    // retain their existing ordered last-value-wins policy.
    for (id, candidate) in &candidates {
        let existing = game_logic.objects.get(id).ok_or_else(|| {
            SaveLoadError::Corrupted(format!("lifecycle continuation missing object {}", id.0))
        })?;
        if candidate.id != *id
            || existing.id != *id
            || candidate.visual_object_generation != existing.visual_object_generation
            || !std::sync::Arc::ptr_eq(
                &candidate.visual_draw_identity_token,
                &existing.visual_draw_identity_token,
            )
        {
            return Err(SaveLoadError::Corrupted(format!(
                "lifecycle continuation changed object lifetime {}",
                id.0
            )));
        }
    }
    for (id, mut candidate) in candidates {
        let existing = game_logic
            .objects
            .get_mut(&id)
            .expect("validated continuation slot");
        candidate
            .take_restored_runtime_attachments_from(existing)
            .map_err(|error| SaveLoadError::Corrupted(error.to_owned()))?;
        let expiry = candidate.emp_pulse_spheroid
            .then_some(candidate.emp_pulse_spheroid_expires_frame)
            .flatten();
        *existing = candidate;
        game_logic.note_emp_spheroid_expiry(expiry);
    }
    Ok(())
}

/// Validate secondary payload identity against this candidate session before
/// any object or conductor is replaced. Saved links are admitted at the same
/// commit boundary, so they can restore an otherwise detached live roster.
fn validate_overlord_containment_candidates(
    tail: &LifecycleTail,
    game_logic: &GameLogic,
    candidates: &[(ObjectId, crate::game_logic::Object)],
) -> SaveLoadResult<()> {
    let object = |id: ObjectId| {
        candidates
            .iter()
            .rev()
            .find(|(candidate_id, _)| *candidate_id == id)
            .map(|(_, candidate)| candidate)
            .or_else(|| game_logic.host_object(id))
    };
    let mut helix_portables = std::collections::HashSet::new();
    for id in game_logic.host_objects().registered_keys().copied() {
        let owner = object(id).expect("existing candidate owner");
        if owner.is_helix_transport {
            if let Some(child_id) = owner.overlord_portable_occupant {
                let valid = child_id != id && helix_portables.insert(child_id)
                    && object(child_id).is_some_and(|child| {
                        child.is_kind_of(crate::game_logic::KindOf::PortableStructure)
                    })
                    && !tail.contain_links.iter().any(|link| link.occupant_id == child_id.0);
                if !valid {
                    return Err(SaveLoadError::Corrupted(format!(
                        "Helix {} has invalid portable structure ID", id.0
                    )));
                }
            }
            continue;
        }
        if !owner.overlord_redirection_active {
            // Inactive-but-installed payload is an original onDie phase.
            continue;
        }
        let valid = owner
            .overlord_portable_occupant
            .filter(|child_id| *child_id != id)
            .and_then(|child_id| object(child_id).map(|child| (child_id, child)))
            .is_some_and(|(child_id, child)| {
                let saved_owner = tail
                    .contain_links
                    .iter()
                    .rev()
                    .find(|link| link.occupant_id == child_id.0)
                    .map(|link| ObjectId(link.container_id));
                let effective_owner = saved_owner.or(child.contained_by);
                let literal_member = owner.contained_units().contains(&child_id)
                    || tail
                        .contain_links
                        .iter()
                        .any(|link| link.container_id == id.0 && link.occupant_id == child_id.0);
                effective_owner == Some(id) && literal_member
            });
        if !valid {
            return Err(SaveLoadError::Corrupted(format!(
                "active Overlord {} has invalid portable containment owner",
                id.0
            )));
        }
    }
    Ok(())
}

fn apply_host_contain_producer_fixup(tail: &LifecycleTail, game_logic: &mut GameLogic) {
    for link in &tail.contain_links {
        let container = ObjectId(link.container_id);
        let occupant = ObjectId(link.occupant_id);
        let container_live = game_logic.host_object(container).is_some();
        let occupant_live = game_logic.host_object(occupant).is_some();
        if !container_live || !occupant_live {
            log::warn!(
                "contain fixup orphan container={} occupant={}",
                link.container_id,
                link.occupant_id
            );
            continue;
        }
        if let Some(obj) = game_logic.host_object_mut(occupant) {
            obj.contained_by = Some(container);
        }
        if let Some(obj) = game_logic.host_object_mut(container) {
            if !obj.occupants.contains(&occupant) {
                obj.occupants.push(occupant);
            }
            if let Some(building) = obj.building_data.as_mut() {
                if !building.garrisoned_units.contains(&occupant) {
                    building.garrisoned_units.push(occupant);
                }
            }
        }
    }
    // HelixContain::xfer stores its portable ID separately from the
    // TransportContain list. Restore only friend_setContainedBy; this is not
    // an OpenContain insertion and must not affect the passenger roster.
    let portable_links: Vec<_> = game_logic.host_objects().registered_values()
        .filter(|host| host.is_helix_transport)
        .filter_map(|host| host.overlord_portable_occupant.map(|child| (host.id, child)))
        .collect();
    for (host, child) in portable_links {
        if let Some(object) = game_logic.host_object_mut(child) {
            object.contained_by = Some(host);
        }
    }
    for link in &tail.producer_links {
        let entity = ObjectId(link.entity_id);
        let producer = ObjectId(link.producer_id);
        if game_logic.host_object(entity).is_none() {
            log::warn!("producer fixup orphan entity={}", link.entity_id);
            continue;
        }
        if link.producer_id != 0 && game_logic.host_object(producer).is_none() {
            log::warn!(
                "producer fixup orphan producer={} for entity={}",
                link.producer_id,
                link.entity_id
            );
            if let Some(obj) = game_logic.host_object_mut(entity) {
                obj.producer_id = None;
            }
            continue;
        }
        if let Some(obj) = game_logic.host_object_mut(entity) {
            obj.producer_id = (link.producer_id != 0).then_some(producer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spawn_point_invalid_occupant_and_v43_fail_before_world_replacement() {
        use crate::game_logic::Team;
        use crate::save_load::snapshot::SnapshotBuilder;
        // Retail GLAStingerSite authors SpawnBehavior (its Stinger soldiers)
        // and a production exit, all admitted before NewGame.
        fn world() -> GameLogic {
            use crate::fixture_content::{admit_fixture_objects, FixtureObject};
            let mut world = GameLogic::new();
            admit_fixture_objects(
                &mut world,
                &[
                    FixtureObject::new("GLAStingerSite")
                        .kind_of("STRUCTURE SPAWNS_ARE_THE_WEAPONS")
                        .health(1000.0)
                        .module("Behavior = SpawnBehavior SpawnTag\n SpawnNumber = 1\n SpawnReplaceDelay = 1000\n SpawnTemplateName = GLAInfantryStingerSoldier\n SpawnTemplateName = GLAInfantryStingerSoldier\n InitialBurst = 1\nEnd")
                        .module("Behavior = DefaultProductionExitUpdate Exit\nEnd"),
                    FixtureObject::new("GLAInfantryStingerSoldier")
                        .kind_of("INFANTRY")
                        .health(100.0),
                    FixtureObject::new("Sentinel").health(100.0),
                ],
            );
            world
        }
        let mut source = world();
        let parent = source.create_object("GLAStingerSite", Team::GLA, glam::Vec3::ZERO).unwrap();
        // SpawnBehavior creates its first child on update (SpawnBehavior.cpp:186-247).
        source.frame = 1;
        source
            .update_spawn_behavior_with_effects(&mut Default::default())
            .unwrap();
        {
            let object = source.host_object_mut(parent).unwrap();
            assert_eq!(object.spawn_behavior.spawn_count, 1);
            assert_eq!(object.spawn_behavior.template_index, 1);
            object.spawn_behavior.initial_burst_remaining = 0;
            object.spawn_behavior.first_batch_count = -7;
            object.spawn_behavior.self_tasking_spawn_count = 3;
            object.spawn_behavior.aggregate_health = true;
            object.spawn_behavior.active = false;
        }
        let builder = SnapshotBuilder::new();
        let valid_snapshot = builder.create_world_snapshot(&source).unwrap();
        let runtime = valid_snapshot.lifecycle.spawn_behavior_rosters.as_ref().unwrap()[0]
            .runtime.as_ref().unwrap();
        assert_eq!(runtime.initial_times_inited, true);
        assert_eq!(runtime.spawn_template_name, "GLAInfantryStingerSoldier");
        assert_eq!(runtime.oneshot_countdown, -1);
        assert_eq!(runtime.frames_to_wait, 15);
        assert_eq!(runtime.first_batch_count, -7);
        assert_eq!(runtime.active, false);
        assert_eq!(runtime.aggregate_health, true);
        assert_eq!(runtime.spawn_count, 1);
        assert_eq!(runtime.self_tasking_spawn_count, 3);
        let mut valid_receiver = world();
        builder.restore_from_snapshot(&valid_snapshot, &mut valid_receiver).unwrap();
        let restored = valid_receiver.host_object(parent).unwrap();
        assert_eq!(restored.spawn_behavior.template_name, "GLAInfantryStingerSoldier");
        assert_eq!(restored.spawn_behavior.oneshot_remaining, -1);
        assert_eq!(restored.spawn_behavior.first_batch_count, -7);
        assert!(!restored.spawn_behavior.active);
        assert!(restored.spawn_behavior.aggregate_health);
        assert_eq!(restored.spawn_behavior.spawn_count, 1);
        assert_eq!(restored.spawn_behavior.self_tasking_spawn_count, 3);
        // SpawnBehavior.cpp:1071-1125 never transfers the template iterator
        // or m_initialBurstCountdown. Both return to constructor state even
        // though the source had advanced/consumed them.
        assert_eq!(restored.spawn_behavior.template_index, 0);
        assert_eq!(restored.spawn_behavior.initial_burst_remaining, 1);
        assert_eq!(restored.spawn_behavior_children().len(), 1);

        let mut missing_snapshot = builder.create_world_snapshot(&source).unwrap();
        missing_snapshot.lifecycle.spawn_behavior_rosters.as_mut().unwrap()[0]
            .runtime.as_mut().unwrap().spawn_template_name = "MissingSpawnTemplate".into();
        let mut missing_receiver = world();
        let missing_sentinel = missing_receiver.create_object("Sentinel", Team::USA, glam::Vec3::X).unwrap();
        let missing_before = missing_receiver.host_object(missing_sentinel).unwrap().get_position();
        assert!(builder.restore_from_snapshot(&missing_snapshot, &mut missing_receiver).is_err());
        assert_eq!(missing_receiver.host_object(missing_sentinel).unwrap().get_position(), missing_before);

        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        snapshot.lifecycle.spawn_behavior_rosters.as_mut().unwrap()[0].door_state =
            Some(vec![Some(u32::MAX)]);
        let mut receiver = world();
        let sentinel = receiver.create_object("Sentinel", Team::USA, glam::Vec3::X).unwrap();
        let before = receiver.host_object(sentinel).unwrap().get_position();
        assert!(builder.restore_from_snapshot(&snapshot, &mut receiver).is_err());
        assert_eq!(receiver.host_object(sentinel).unwrap().get_position(), before);
        snapshot.version = 43;
        assert!(matches!(
            builder.restore_from_snapshot(&snapshot, &mut receiver),
            Err(SaveLoadError::VersionMismatch { actual: 43, .. })
        ));
        assert_eq!(receiver.host_object(sentinel).unwrap().get_position(), before);
    }


    #[test]
    fn corrupt_link_counts_reject_before_allocation_and_preserve_receiver() {
        use crate::game_logic::{HostRailroadCar, Object, Team, ThingTemplate};
        let mut owner = GameLogic::new();
        let mut object = Object::new(
            ThingTemplate::new("OwnedCountSentinel"),
            ObjectId(7),
            Team::USA,
        );
        object.producer_id = Some(ObjectId(8));
        object.occupants.push(ObjectId(9));
        owner.objects.insert(ObjectId(7), object);
        let mut car = HostRailroadCar::new_carriage(ObjectId(7));
        car.speed = 7.0;
        owner.restore_railroad_car(car);
        let contain = [0u32, u32::MAX]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let producer = [0u32, 0, u32::MAX]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let envelope = u32::MAX.to_le_bytes();
        for bytes in [&contain[..], &producer[..], &envelope[..]] {
            // Malformed counts are rejected by the serde wire decode before
            // any candidate is installed, exactly like the old positional
            // prefix decoder did.
            let result = bincode_legacy::deserialize::<LifecycleTail>(bytes)
                .map_err(|error| SaveLoadError::Corrupted(error.to_string()))
                .and_then(|tail| apply_lifecycle_tail_to_host(&tail, &mut owner));
            assert!(matches!(result, Err(SaveLoadError::Corrupted(_))));
            let object = owner.host_object(ObjectId(7)).unwrap();
            assert_eq!(object.producer_id, Some(ObjectId(8)));
            assert_eq!(object.occupants, vec![ObjectId(9)]);
            assert_eq!(owner.railroad_car(ObjectId(7)).unwrap().speed, 7.0);
        }
        let bytes = bincode_legacy::serialize(&LifecycleTail::default()).unwrap();
        let decoded: LifecycleTail = bincode_legacy::deserialize(&bytes).unwrap();
        assert!(decoded.envelopes.is_empty());
        assert!(decoded.contain_links.is_empty());
        assert!(decoded.producer_links.is_empty());
        assert!(decoded.railroad_cars.is_empty());
        assert!(decoded.spawn_behavior_rosters.is_none());
    }

    #[test]
    fn absent_lifecycle_field_defaults_to_empty_tail() {
        let tail = LifecycleTail::default();
        assert!(tail.envelopes.is_empty());
        assert!(tail.contain_links.is_empty());
        assert!(tail.producer_links.is_empty());
    }

    #[test]
    fn encode_decode_preserves_contain_and_producer_links() {
        let tail = LifecycleTail {
            envelopes: Vec::new(),
            contain_links: vec![ContainLink {
                container_id: 4,
                occupant_id: 5,
                container_generation: 1,
                occupant_generation: 1,
            }],
            producer_links: vec![ProducerLink {
                entity_id: 6,
                producer_id: 4,
                entity_generation: 1,
                producer_generation: 1,
            }],
            railroad_cars: Vec::new(),
            spawn_behavior_rosters: Some(vec![SpawnBehaviorRoster {
                producer_id: 4,
                replacement_times: vec![5, 8, 21],
                legacy_without_deadlines: false,
                door_state: Some(vec![Some(12), None, Some(33)]),
                runtime: Some(SpawnBehaviorXferRuntime {
                    initial_times_inited: true,
                    spawn_template_name: String::new(),
                    oneshot_countdown: 2,
                    frames_to_wait: 9,
                    first_batch_count: 0,
                    active: true,
                    aggregate_health: false,
                    spawn_count: -1,
                    self_tasking_spawn_count: 0,
                }),
                children: vec![
                    SpawnBehaviorRosterChild {
                        child_id: 12,
                        tombstone: false,
                        slot: Some(0),
                    },
                    SpawnBehaviorRosterChild {
                        child_id: 8,
                        tombstone: true,
                        slot: Some(1),
                    },
                    SpawnBehaviorRosterChild {
                        child_id: 33,
                        tombstone: false,
                        slot: None,
                    },
                ],
            }]),
        };
        let bytes = bincode_legacy::serialize(&tail).unwrap();
        let decoded: LifecycleTail = bincode_legacy::deserialize(&bytes).expect("roundtrip");
        assert_eq!(decoded.contain_links, tail.contain_links);
        assert_eq!(decoded.producer_links, tail.producer_links);
        assert_eq!(decoded.spawn_behavior_rosters, tail.spawn_behavior_rosters);
        assert!(decoded.envelopes.is_empty());
        assert!(decoded.railroad_cars.is_empty());
    }

    #[test]
    fn legacy_tail_without_roster_section_round_trips_as_none() {
        let tail = LifecycleTail {
            spawn_behavior_rosters: None,
            ..Default::default()
        };
        let bytes = bincode_legacy::serialize(&tail).unwrap();
        let decoded: LifecycleTail = bincode_legacy::deserialize(&bytes).expect("roundtrip");
        assert_eq!(decoded.spawn_behavior_rosters, None);
    }

    #[test]
    fn restored_fallback_emp_spheroid_expires_at_its_saved_frame() {
        use crate::game_logic::{Team, ThingTemplate};
        let make_world = || {
            let mut world = GameLogic::new();
            world.templates.insert("FallbackSpheroid".into(), ThingTemplate::new("FallbackSpheroid"));
            let id = world.create_object("FallbackSpheroid", Team::Neutral, glam::Vec3::ZERO).unwrap();
            (world, id)
        };
        let (mut original, id) = make_world();
        let object = original.host_object_mut(id).unwrap();
        object.emp_pulse_spheroid = true;
        object.emp_pulse_spheroid_expires_frame = Some(42);
        let tail = capture_lifecycle_tail(&original).unwrap();

        let (mut restored, restored_id) = make_world();
        assert_eq!(id, restored_id);
        apply_lifecycle_tail_to_host(&tail, &mut restored).unwrap();
        restored.frame = 41;
        restored.update_emp_pulse_spheroids().unwrap();
        assert!(restored.host_object(id).unwrap().emp_pulse_spheroid);
        restored.frame = 42;
        restored.update_emp_pulse_spheroids().unwrap();
        assert!(restored.host_object(id).is_none_or(|object| !object.emp_pulse_spheroid));
    }

    #[test]
    fn apply_tail_resets_only_driving_railroad_and_restores_saved_conductor() {
        use crate::game_logic::{HostConductorState, HostRailroadCar};
        let mut owner = GameLogic::new();
        let mut peer = GameLogic::new();
        let mut stale = HostRailroadCar::new_carriage(ObjectId(99));
        stale.speed = 9.0;
        owner.restore_railroad_car(stale.clone());
        peer.restore_railroad_car(stale);
        apply_lifecycle_tail_to_host(&LifecycleTail::default(), &mut owner).unwrap();
        assert!(owner.railroad_car(ObjectId(99)).is_none());
        assert_eq!(peer.railroad_car(ObjectId(99)).unwrap().speed, 9.0);
        let mut car = HostRailroadCar::new_locomotive(ObjectId(7));
        car.conductor_state = HostConductorState::WaitAtStation;
        car.track_distance = 55.0;
        car.wait_at_station_timer = 12;
        car.held = true;
        let object = crate::game_logic::Object::new(
            crate::game_logic::ThingTemplate::new("CivilianTrainEngine"),
            ObjectId(7),
            crate::game_logic::Team::USA,
        );
        owner.objects.insert(ObjectId(7), object);
        owner.restore_railroad_car(car);
        let tail = capture_lifecycle_tail(&owner).expect("valid lifecycle capture");
        apply_lifecycle_tail_to_host(&tail, &mut owner).unwrap();
        let restored = owner.railroad_car(ObjectId(7)).unwrap();
        assert_eq!(restored.conductor_state, HostConductorState::WaitAtStation);
        assert_eq!(restored.track_distance, 55.0);
        assert_eq!(restored.wait_at_station_timer, 12);
        assert!(restored.held);
        assert_eq!(peer.railroad_car(ObjectId(99)).unwrap().speed, 9.0);
    }

    #[test]
    fn world_restore_preflights_typed_railroad_owners_before_replacing_the_receiver() {
        use crate::game_logic::{Team, ThingTemplate};
        use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot};

        let make_world = || {
            let mut world = GameLogic::new();
            world.templates.insert(
                "CivilianTrainEngine".into(),
                ThingTemplate::new("CivilianTrainEngine"),
            );
            let id = world.create_object("CivilianTrainEngine", Team::USA, glam::Vec3::ZERO).unwrap();
            (world, id)
        };
        let (mut source, id) = make_world();
        let (mut receiver, receiver_id) = make_world();
        assert_eq!(id, receiver_id);
        source.set_railroad_held(id, true);
        receiver.set_railroad_held(receiver_id, false);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        assert_eq!(snapshot.lifecycle.railroad_cars.len(), 1);
        let encoded = bincode_legacy::serialize(&snapshot).unwrap();
        let mut restored: WorldSnapshot = bincode_legacy::deserialize(&encoded).unwrap();

        let car = restored.lifecycle.railroad_cars[0].clone();
        let mut missing = car.clone();
        missing.object_id = ObjectId(999_999);
        for invalid in [car, missing] {
            restored.lifecycle.railroad_cars.push(invalid);
            let error = builder.restore_from_snapshot(&restored, &mut receiver).unwrap_err();
            assert!(error.to_string().contains("invalid railroad continuation owner"));
            assert!(receiver.host_object(receiver_id).is_some());
            assert!(!receiver.railroad_car(receiver_id).unwrap().held);
            restored.lifecycle.railroad_cars.pop();
        }
        builder.restore_from_snapshot(&restored, &mut receiver).unwrap();
        assert!(receiver.railroad_car(receiver_id).unwrap().held);
    }

    #[test]
    fn capture_keeps_own_links_across_same_id_peer_rebirth() {
        use crate::game_logic::{Object, Team, ThingTemplate};

        let id = ObjectId(9);
        let mut logic = GameLogic::new();
        let mut object = Object::new(ThingTemplate::new("CivilianTrainEngine"), id, Team::USA);
        object.producer_id = Some(ObjectId(4));
        object.occupants.push(ObjectId(5));
        assert_eq!(logic.try_add_object(object).unwrap(), id);

        let tail = capture_lifecycle_tail(&logic).expect("valid lifecycle capture");
        let bytes = bincode_legacy::serialize(&tail).unwrap();
        let restored: LifecycleTail = bincode_legacy::deserialize(&bytes).unwrap();
        assert_eq!(restored.contain_links, tail.contain_links);
        assert_eq!(restored.producer_links, tail.producer_links);
        assert_eq!(restored.envelopes[0].entity_id, id.0);
        let mut peer = GameLogic::new();
        let spawn_peer = |peer: &mut GameLogic, producer| {
            let mut actor = Object::new(ThingTemplate::new("Peer"), id, Team::China);
            actor.producer_id = Some(ObjectId(producer));
            assert_eq!(peer.try_add_object(actor).unwrap(), id);
        };
        spawn_peer(&mut peer, 88);
        let birth = peer.host_object(id).unwrap().visual_object_generation;
        peer.clear_all_objects();
        assert!(peer.host_object(id).is_none());
        spawn_peer(&mut peer, 77);
        assert_ne!(
            peer.host_object(id).unwrap().visual_object_generation,
            birth
        );

        let recaptured = capture_lifecycle_tail(&logic).expect("valid lifecycle capture");
        assert_eq!(bincode_legacy::serialize(&recaptured).unwrap(), bytes);
        assert_eq!(
            capture_lifecycle_tail(&peer)
                .expect("valid lifecycle capture")
                .producer_links[0]
                .producer_id,
            77
        );
        peer.reset();
        drop(peer);
        let recaptured = capture_lifecycle_tail(&logic).expect("valid lifecycle capture");
        assert_eq!(bincode_legacy::serialize(&recaptured).unwrap(), bytes);

        assert_eq!(tail.contain_links.len(), 1);
        assert_eq!(tail.contain_links[0].container_generation, 1);
        // Every saved reference belongs to the same monotonic Main identity space.
        assert_eq!(tail.contain_links[0].occupant_generation, 1);
        assert_eq!(tail.producer_links.len(), 1);
        assert_eq!(tail.producer_links[0].entity_generation, 1);
        assert_eq!(tail.producer_links[0].producer_generation, 1);
    }
    fn continuation_owner() -> GameLogic {
        use crate::game_logic::{Object, Team, ThingTemplate};
        let mut owner = GameLogic::new();
        for id in [7, 8] {
            owner.add_object(Object::new(
                ThingTemplate::new("Continuation"),
                ObjectId(id),
                Team::USA,
            ));
        }
        owner
    }

    #[test]
    fn continuation_commit_preserves_lifetime_registration_and_peer() {
        let mut owner = continuation_owner();
        let peer = continuation_owner();
        let order = owner.objects.ordered_ids().to_vec();
        {
            let installed = owner.objects.get_mut(&ObjectId(7)).unwrap();
            installed.kill_experience_awarded = true;
            installed.kill_score_phase = crate::game_logic::kill_credit::KillScorePhase::Complete;
            installed.experience.current = 173.25;
            installed.experience_sink = Some(ObjectId(8));
            installed.experience_scalar = 1.75;
            installed.native_die_runtime.completed.extend([2, 9]);
            installed.native_die_runtime.ai_dead = true;
            installed.native_die_runtime.pending_create = Some(13);
            installed
                .unit_ai_runtime
                .enter_guard_return(glam::Vec3::new(1.0, 2.0, 3.0), 87);
            installed.unit_ai_runtime.set_guard_updated_frame(Some(44));
            installed
                .unit_ai_runtime
                .set_guard_anchor(Some(glam::Vec3::splat(5.0)));
            installed.unit_ai_runtime.set_hunt_scan_deadline(Some(91));
            installed.unit_ai_runtime.set_quick_exit_deadline(Some(93));
        }
        let original = owner.objects[&ObjectId(7)].clone();
        let mut first = original.clone();
        first.producer_id = Some(ObjectId(81));
        let mut last = original.clone();
        last.producer_id = Some(ObjectId(82));
        commit_lifecycle_candidates(&mut owner, vec![(ObjectId(7), first), (ObjectId(7), last)])
            .unwrap();
        let restored = &owner.objects[&ObjectId(7)];
        assert_eq!(restored.producer_id, Some(ObjectId(82)));
        assert!(restored.kill_experience_awarded);
        assert_eq!(
            restored.kill_score_phase,
            crate::game_logic::kill_credit::KillScorePhase::Complete
        );
        assert_eq!(restored.experience.current, 173.25);
        assert_eq!(restored.experience_sink, Some(ObjectId(8)));
        assert_eq!(restored.experience_scalar, 1.75);
        assert_eq!(
            restored
                .native_die_runtime
                .completed
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            vec![2, 9]
        );
        assert!(restored.native_die_runtime.ai_dead);
        assert_eq!(restored.native_die_runtime.pending_create, Some(13));
        assert_eq!(
            restored.unit_ai_runtime.guard_phase(),
            Some(
                generals_sim::object::ai::GuardPhase::Return {
                    goal: glam::Vec3::new(1.0, 2.0, 3.0)
                }
            )
        );
        assert_eq!(restored.unit_ai_runtime.guard_scan_deadline(), Some(87));
        assert_eq!(restored.unit_ai_runtime.guard_updated_frame(), Some(44));
        assert_eq!(
            restored.unit_ai_runtime.guard_anchor(),
            Some(glam::Vec3::splat(5.0))
        );
        assert_eq!(restored.unit_ai_runtime.hunt_scan_deadline(), Some(91));
        assert_eq!(restored.unit_ai_runtime.quick_exit_deadline(), Some(93));
        assert_eq!(
            restored.visual_object_generation,
            original.visual_object_generation
        );
        assert!(std::sync::Arc::ptr_eq(
            &restored.visual_draw_identity_token,
            &original.visual_draw_identity_token
        ));
        assert_eq!(owner.objects.ordered_ids(), order);
        assert_eq!(peer.objects[&ObjectId(7)].producer_id, None);
        assert!(!std::sync::Arc::ptr_eq(
            &restored.visual_draw_identity_token,
            &peer.objects[&ObjectId(7)].visual_draw_identity_token
        ));
    }

    #[test]
    fn malformed_continuation_batch_never_partially_commits() {
        for defect in 0..4 {
            let mut owner = continuation_owner();
            let peer = continuation_owner();
            let order = owner.objects.ordered_ids().to_vec();
            let mut first = owner.objects[&ObjectId(7)].clone();
            first.producer_id = Some(ObjectId(81));
            let mut invalid = owner.objects[&ObjectId(8)].clone();
            let key = if defect == 0 {
                ObjectId(99)
            } else {
                ObjectId(8)
            };
            match defect {
                1 => invalid.id = ObjectId(99),
                2 => {
                    invalid.visual_object_generation =
                        invalid.visual_object_generation.wrapping_add(1)
                }
                3 => {
                    invalid.visual_draw_identity_token = peer.objects[&ObjectId(8)]
                        .visual_draw_identity_token
                        .clone()
                }
                _ => {}
            }
            assert!(matches!(
                commit_lifecycle_candidates(&mut owner, vec![(ObjectId(7), first), (key, invalid)]),
                Err(SaveLoadError::Corrupted(_))
            ));
            assert_eq!(owner.objects[&ObjectId(7)].producer_id, None);
            assert_eq!(owner.objects[&ObjectId(8)].producer_id, None);
            assert_eq!(owner.objects.ordered_ids(), order);
            assert!(!owner.objects.contains_key(&ObjectId(99)));
            assert_eq!(peer.objects[&ObjectId(8)].producer_id, None);
        }
    }
}
