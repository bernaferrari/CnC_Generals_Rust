//! Shroud, visibility, and victory-summary host projections.
use super::*;
use game_engine::common::game_common::Relationship;

#[derive(Clone, Copy)]
struct ObjectVisionObservation {
    id: ObjectId,
    position: glam::Vec3,
    owner: Option<u32>,
    look_range: f32,
    cover_range: f32,
    reveal_all_range: f32,
    reveal_to_all: bool,
    under_construction: bool,
    blocked: bool,
    stealthed_hidden: bool,
    vision_spied_mask: u32,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct VisionPlayerMasks {
    all: u32,
    allies: u32,
    non_allies: u32,
}

impl VisionPlayerMasks {
    fn include(&mut self, viewer: u32, relationship: Relationship) {
        let bit = 1u32 << viewer.min(31);
        self.all |= bit;
        match relationship {
            Relationship::Allies => self.allies |= bit,
            Relationship::Enemies | Relationship::Neutral => self.non_allies |= bit,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ObjectSightingCacheKey {
    id: ObjectId,
    pos_bits: [u32; 3],
    owner: Option<u32>,
    look_range_bits: u32,
    cover_range_bits: u32,
    reveal_all_range_bits: u32,
    flags: u8,
    vision_spied_mask: u32,
}

impl ObjectSightingCacheKey {
    #[inline]
    fn from_observation(obs: &ObjectVisionObservation) -> Self {
        let flags = u8::from(obs.reveal_to_all)
            | (u8::from(obs.under_construction) << 1)
            | (u8::from(obs.blocked) << 2)
            | (u8::from(obs.stealthed_hidden) << 3);
        Self {
            id: obs.id,
            pos_bits: [
                obs.position.x.to_bits(),
                obs.position.y.to_bits(),
                obs.position.z.to_bits(),
            ],
            owner: obs.owner,
            look_range_bits: obs.look_range.to_bits(),
            cover_range_bits: obs.cover_range.to_bits(),
            reveal_all_range_bits: obs.reveal_all_range.to_bits(),
            flags,
            vision_spied_mask: obs.vision_spied_mask,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ObjectVisionCacheKey {
    id: ObjectId,
    x_bits: u32,
    z_bits: u32,
    yaw_bits: u32,
    controller: Option<u32>,
    team_id: Option<u32>,
    contained: bool,
    immobile: bool,
    mine: bool,
    always_visible: bool,
    geom_bits: [u32; 2],
    geom_flags: u8,
}

impl ObjectVisionCacheKey {
    #[inline]
    fn from_observation(look: &ObjectVisionObservation, obj: &ObjectShroudObservation) -> Self {
        Self {
            id: look.id,
            x_bits: look.position.x.to_bits(),
            z_bits: look.position.z.to_bits(),
            yaw_bits: obj.yaw_bits,
            controller: obj.controller,
            team_id: obj.team_id,
            contained: obj.contained,
            immobile: obj.immobile,
            mine: obj.mine,
            always_visible: obj.always_visible,
            geom_bits: obj.geom_bits,
            geom_flags: obj.geom_flags,
        }
    }
}

/// Per-instance incremental cache for `GameLogic::update_main_crate_vision`.
/// When the shroud grid's cell statuses, player relationships, and live object
/// roster are unchanged since the previous pass, stationary objects retain
/// their exact per-player `ObjectShroudStatus` without re-counting footprint
/// cells or re-writing all player visibility entries.
#[derive(Default)]
pub(crate) struct HostVisionPassCache {
    valid: bool,
    shroud_stamp: (u64, u64),
    sightings_valid: bool,
    sightings_revision: (u64, u64, u64),
    sightings_all_mask: u32,
    local_player_id: Option<u32>,
    has_team_overrides: bool,
    player_ids: Vec<u32>,
    stamp_masks: Vec<VisionPlayerMasks>,
    neutral_relationships: Vec<bool>,
    sighting_keys: Vec<ObjectSightingCacheKey>,
    object_keys: Vec<ObjectVisionCacheKey>,
    // Registration order includes dead objects. Live observations have a
    // separate, stable row until a birth, retirement or death changes it.
    roster: Vec<ObjectId>,
    rows: game_engine::common::fast_hash::FxHashMap<ObjectId, usize>,
    awake_rows: Vec<usize>,
    sources_visited: usize,
    targets_visited: usize,
    // Rows without an exact partition stamp still need conservative refresh.
    unstamped: game_engine::common::fast_hash::FxHashSet<usize>,
    changed_viewers: Vec<u32>,
    affected: Vec<usize>,
    observations_scratch: Vec<(ObjectVisionObservation, ObjectShroudObservation)>,
}

impl HostVisionPassCache {
    pub(crate) fn clear(&mut self) {
        self.valid = false;
        self.sightings_valid = false;
        self.sighting_keys.clear();
        self.object_keys.clear();
        self.observations_scratch.clear();
        self.roster.clear();
        self.rows.clear();
        self.awake_rows.clear();
        self.sources_visited = 0;
        self.targets_visited = 0;
        self.unstamped.clear();
        self.changed_viewers.clear();
        self.affected.clear();
    }
}

struct ObjectShroudObservation {
    controller: Option<u32>,
    team_id: Option<u32>,
    team_instance: String,
    contained: bool,
    immobile: bool,
    mine: bool,
    always_visible: bool,
    yaw_bits: u32,
    geom_bits: [u32; 2],
    geom_flags: u8,
}

/// Whatever can stand in somebody's view. A crate has no body, which counts as
/// dead from the start, and lies there for everyone to find all the same.
fn can_be_seen(object: &Object) -> bool {
    object.is_alive() || object.is_kind_of(KindOf::Crate) && !object.status.destroyed
}

impl GameLogic {
    /// Counts from the last completed pass, with no additional world scan.
    pub(crate) fn vision_work(&self) -> (usize, usize) {
        let cache = &self.battle.vision.vision_pass_cache;
        (cache.sources_visited, self.partition_manager.cell_count())
    }

    pub(crate) fn vision_targets_visited(&self) -> usize {
        self.battle.vision.vision_pass_cache.targets_visited
    }

    /// Feed Main-crate object positions into ShroudManager.
    ///
    /// C++ Object::look/unlook: unlook previous looker then look at
    /// ShroudClearingRange on move/death. Do not add lookers every frame.
    pub(in super::super::super) fn update_main_crate_vision(&mut self) {
        let shroud = std::sync::Arc::clone(self.services.world_services.shroud());
        let mut shroud_mgr = match shroud.lock() {
            Ok(mgr) => mgr,
            Err(_) => return,
        };

        self.ensure_sight_terrain(&mut shroud_mgr);
        let persist = host_unlook_persist_frames();
        let frame = self.timing.frame;
        shroud_mgr.process_pending_undo_shroud_reveals(frame);

        let mut player_ids_stack = [0u32; 16];
        let mut player_ids_heap = Vec::new();
        let player_ids: &[u32] = if self.roster.players.len() <= player_ids_stack.len() {
            let mut n = 0usize;
            for &pid in self.roster.players.keys() {
                player_ids_stack[n] = pid;
                n += 1;
            }
            player_ids_stack[..n].sort_unstable();
            &player_ids_stack[..n]
        } else {
            player_ids_heap.extend(self.roster.players.keys().copied());
            player_ids_heap.sort_unstable();
            &player_ids_heap
        };

        // The same directed player relationships drive sighting masks and
        // the reverse viewer-to-controller relation used for object fog.
        let player_count = player_ids.len();
        let mut stamp_masks_stack = [VisionPlayerMasks::default(); 16];
        let mut stamp_masks_heap = Vec::new();
        let stamp_masks: &mut [VisionPlayerMasks] = if player_count <= stamp_masks_stack.len() {
            &mut stamp_masks_stack[..player_count]
        } else {
            stamp_masks_heap.resize(player_count, VisionPlayerMasks::default());
            &mut stamp_masks_heap
        };
        let mut neutral_stack = [false; 16 * 16];
        let mut neutral_heap = Vec::new();
        let neutral_relationships: &mut [bool] = if player_count <= 16 {
            &mut neutral_stack[..player_count * player_count]
        } else {
            neutral_heap.resize(player_count * player_count, false);
            &mut neutral_heap
        };
        let mut direct_masks = [None::<VisionPlayerMasks>; 16];
        for (source_index, &source) in player_ids.iter().enumerate() {
            for (target_index, &target) in player_ids.iter().enumerate() {
                let relationship = self.player_relationship(source, target);
                stamp_masks[source_index].include(target, relationship);
                neutral_relationships[target_index * player_count + source_index] =
                    relationship == Relationship::Neutral;
            }
            if (source as usize) < direct_masks.len() {
                direct_masks[source as usize] = Some(stamp_masks[source_index]);
            }
        }
        let all = stamp_masks.first().map_or(0, |masks| masks.all);

        let has_team_overrides = self
            .services.world_services
            .team_factory()
            .has_relationship_overrides();
        let mut observations = std::mem::take(&mut self.battle.vision.vision_pass_cache.observations_scratch);
        let mut awake = std::mem::take(&mut self.battle.vision.vision_pass_cache.awake_rows);
        awake.clear();
        let observe = |object: &Object| {
            let geom = object.geometry_info();
            let geom_flags = u8::from(geom.is_small)
                | (u8::from(matches!(
                    geom.geom_type,
                    crate::game_logic::HostGeometryType::Box
                )) << 1)
                | (u8::from(geom.authored) << 2);
            (
                self.observe_object_vision(object),
                ObjectShroudObservation {
                    controller: object.owner_player_id,
                    team_id: object.identity.team_instance_id,
                    team_instance: if has_team_overrides {
                        object.identity.team_instance_name.clone()
                    } else {
                        String::new()
                    },
                    contained: object.transit.contained_by.is_some(),
                    // C++ PartitionManager.cpp:1634-1643 tests KINDOF_IMMOBILE only.
                    immobile: object.is_kind_of(KindOf::Immobile),
                    mine: object.is_kind_of(KindOf::Mine),
                    always_visible: object.get_template().vision.always_visible,
                    yaw_bits: object.get_orientation().to_bits(),
                    geom_bits: [geom.major_radius.to_bits(), geom.minor_radius.to_bits()],
                    geom_flags,
                },
            )
        };
        // Waking is synchronous with mutable access. Skip sleeping records in
        // all three phases when membership and the relevant grid are stable.
        // Cell changes still refresh targets even when they are asleep.
        let mut sparse = !has_team_overrides && !self.battle.vision.vision_pass_cache.has_team_overrides
            && self.objects.has_resting()
            && self.battle.vision.vision_pass_cache.roster == self.objects.ordered_ids();
        if sparse {
            for (id, object) in self.objects.awake() {
                let row = self.battle.vision.vision_pass_cache.rows.get(id).copied();
                if can_be_seen(object) != row.is_some() {
                    sparse = false;
                    break;
                }
                if let Some(idx) = row {
                    observations[idx] = observe(object);
                    awake.push(idx);
                }
            }
        }
        if !sparse {
            observations.clear();
            for (_, object) in self.objects.registered() {
                if can_be_seen(object) {
                    observations.push(observe(object));
                }
            }
            let cache = &mut self.battle.vision.vision_pass_cache;
            cache.roster.clear();
            if !has_team_overrides {
                cache.roster.extend_from_slice(self.objects.ordered_ids());
            }
        }
        let awake_ids = awake.as_slice();
        let indices = |partial: bool| {
            let sparse = sparse && partial;
            (0..if sparse { awake.len() } else { observations.len() })
                .map(move |row| if sparse { awake_ids[row] } else { row })
        };
        // Also for what belongs to nobody: in C++ the neutral player owns it,
        // and what that reveals to all is revealed to everybody.
        let foreign_masks = VisionPlayerMasks {
            all,
            allies: 0,
            non_allies: all,
        };
        let sightings_rev = self.battle.vision.sightings.external_revision();
        let grid_epoch = shroud_mgr.vision_cache_stamp().0;
        let incremental_sightings_ok = self.battle.vision.vision_pass_cache.sightings_valid
            && self.battle.vision.vision_pass_cache.shroud_stamp.0 == grid_epoch
            && self.battle.vision.vision_pass_cache.sightings_revision == sightings_rev
            && self.battle.vision.vision_pass_cache.sightings_all_mask == all
            && self.battle.vision.vision_pass_cache.player_ids.as_slice() == player_ids
            && self.battle.vision.vision_pass_cache.stamp_masks.as_slice() == &*stamp_masks
            && self.battle.vision.vision_pass_cache.sighting_keys.len() == observations.len()
            && (sparse || self
                .battle.vision.vision_pass_cache
                .sighting_keys
                .iter()
                .zip(observations.iter())
                .all(|(cached, (look, _))| cached.id == look.id));

        if incremental_sightings_ok {
            for idx in indices(true) {
                let observation = observations[idx].0;
                let key = ObjectSightingCacheKey::from_observation(&observation);
                if self.battle.vision.vision_pass_cache.sighting_keys[idx] == key {
                    continue;
                }
                self.battle.vision.vision_pass_cache.sighting_keys[idx] = key;
                let masks = match observation.owner {
                    Some(owner) => {
                        if (owner as usize) < direct_masks.len() {
                            direct_masks[owner as usize].unwrap_or(foreign_masks)
                        } else {
                            player_ids
                                .binary_search(&owner)
                                .ok()
                                .map_or(foreign_masks, |index| stamp_masks[index])
                        }
                    }
                    None => foreign_masks,
                };
                self.stamp_object_looks_incremental(observation, masks, persist, &mut shroud_mgr);
                self.stamp_object_cover_incremental(observation, masks, &mut shroud_mgr);
            }
        } else {
            self.battle.vision.sightings.begin_pass();
            self.battle.vision.vision_pass_cache.sighting_keys.clear();
            self.battle.vision.vision_pass_cache
                .sighting_keys
                .reserve(observations.len());
            for &(observation, _) in &observations {
                self.battle.vision.vision_pass_cache
                    .sighting_keys
                    .push(ObjectSightingCacheKey::from_observation(&observation));
                let masks = match observation.owner {
                    Some(owner) => {
                        if (owner as usize) < direct_masks.len() {
                            direct_masks[owner as usize].unwrap_or(foreign_masks)
                        } else {
                            player_ids
                                .binary_search(&owner)
                                .ok()
                                .map_or(foreign_masks, |index| stamp_masks[index])
                        }
                    }
                    None => foreign_masks,
                };
                self.stamp_object_looks(observation, masks, &mut shroud_mgr);
                self.stamp_object_cover(observation, masks, &mut shroud_mgr);
            }

            for layer in [&mut self.battle.vision.sightings.look, &mut self.battle.vision.sightings.reveal_all] {
                layer.retire_unseen(|old| {
                    shroud_mgr
                        .queue_object_unlook(&old.center, old.range, old.mask, persist, frame);
                });
            }
            self.battle.vision.sightings.cover.retire_unseen(|old| {
                shroud_mgr.undo_shroud_cover(&old.center, old.range, old.mask);
            });
            self.battle.vision.vision_pass_cache.sightings_valid = true;
            self.battle.vision.vision_pass_cache.sightings_revision = self.battle.vision.sightings.external_revision();
            self.battle.vision.vision_pass_cache.sightings_all_mask = all;
            self.battle.vision.vision_pass_cache.stamp_masks.clear();
            self.battle.vision.vision_pass_cache
                .stamp_masks
                .extend_from_slice(stamp_masks);
        }

        // Reveal/cover counters, delayed expiry and object COI mixing all read
        // this session's grid. No competing global partition stamp/writeback.
        use crate::game_logic::partition_coi::{
            cells_touched_for_footprint_on_grid, mix_object_shroud_from_cells,
        };
        use generals_sim::object::ObjectShroudStatus;

        let origin = shroud_mgr.grid_world_origin().unwrap_or([0.0, 0.0]);
        let Some((width, height, cell_size)) = shroud_mgr.grid_dimensions() else {
            for &pid in player_ids {
                shroud_mgr.clear_host_object_visibility(pid);
            }
            observations.clear();
            self.battle.vision.vision_pass_cache.observations_scratch = observations;
            self.battle.vision.vision_pass_cache.clear();
            return;
        };
        let shroud_stamp = shroud_mgr.vision_cache_stamp();
        let local_player_id = self.local_player_id();
        let dimensions = [width, height];
        let partition = self
            .partition_manager
            .matching_shroud_grid(origin, dimensions, cell_size);
        let cache = &mut self.battle.vision.vision_pass_cache;
        cache.targets_visited = 0;
        cache.changed_viewers.resize(observations.len(), 0);
        let mut affected = std::mem::take(&mut cache.affected);
        affected.clear();
        let mut flag = |row: usize, mask: u32| {
            if cache.changed_viewers[row] == 0 {
                affected.push(row);
            }
            cache.changed_viewers[row] |= mask;
        };
        let changed = cache.shroud_stamp != shroud_stamp;
        let can_index = partition.is_some()
            && cache.valid
            && cache.rows.len() == observations.len()
            && cache.object_keys.len() == observations.len();
        let local = shroud_mgr.drain_visibility_changes(cache.shroud_stamp, |x, z, mask| {
            if can_index {
                for occupant in partition
                    .and_then(|p| p.cell_slice(x, z))
                    .unwrap_or_default()
                {
                    if let Some(&row) = cache.rows.get(&ObjectId(occupant.id)) {
                        flag(row, mask);
                    }
                }
            }
        });
        if changed && local && can_index {
            for &row in &cache.unstamped {
                flag(row, u32::MAX);
            }
        }
        let incremental_ok = self.battle.vision.vision_pass_cache.valid
            && shroud_mgr.host_vision_ready()
            && !has_team_overrides
            && !self.battle.vision.vision_pass_cache.has_team_overrides
            && (!changed || (local && can_index))
            && self.battle.vision.vision_pass_cache.local_player_id == local_player_id
            && self.battle.vision.vision_pass_cache.player_ids.as_slice() == player_ids
            && self.battle.vision.vision_pass_cache.neutral_relationships.as_slice() == &*neutral_relationships
            && self.battle.vision.vision_pass_cache.object_keys.len() == observations.len()
            && (sparse || self
                .battle.vision.vision_pass_cache
                .object_keys
                .iter()
                .zip(observations.iter())
                .all(|(cached, (look, _))| cached.id == look.id));

        if !incremental_ok {
            for &pid in player_ids {
                shroud_mgr.clear_host_object_visibility(pid);
            }
        }
        let player_mask = player_ids.iter().fold(0u32, |mask, &id| {
            mask | 1u32.checked_shl(id).unwrap_or(0)
        });
        let mut any_object_updated = !incremental_ok;
        if !incremental_ok {
            let cache = &mut self.battle.vision.vision_pass_cache;
            cache.rows.clear();
            if !has_team_overrides {
                cache.rows.extend(
                    observations
                        .iter()
                        .enumerate()
                        .map(|(i, (look, _))| (look.id, i)),
                );
            }
            cache.object_keys.clear();
            cache.object_keys.reserve(observations.len());
            cache.unstamped.clear();
            cache.changed_viewers.fill(0);
            affected.clear();
        } else if sparse {
            // Awake rows already occur in the primary traversal.
            affected.retain(|&row| self.objects.is_resting(&observations[row].0.id));
        } else {
            affected.clear();
        }
        for obs_idx in indices(incremental_ok).chain(affected.iter().copied()) {
            let (look, object) = &observations[obs_idx];
            let cache_key = ObjectVisionCacheKey::from_observation(look, object);
            let mut viewers = u32::MAX;
            if incremental_ok {
                let dirty = std::mem::take(&mut self.battle.vision.vision_pass_cache.changed_viewers[obs_idx]);
                if self.battle.vision.vision_pass_cache.object_keys[obs_idx] == cache_key {
                    if dirty == 0 {
                        continue;
                    }
                    viewers = dirty;
                }
                self.battle.vision.vision_pass_cache.object_keys[obs_idx] = cache_key;
                any_object_updated = true;
            } else {
                self.battle.vision.vision_pass_cache.object_keys.push(cache_key);
            }
            self.battle.vision.vision_pass_cache.targets_visited += 1;
            let id = look.id;
            let owner = object.controller;
            let neutral_by_viewer = owner.and_then(|id| player_ids.binary_search(&id).ok()).map(|index| {
                let start = index * player_count;
                &neutral_relationships[start..start + player_count]
            });
            let x = look.position.x;
            let z = look.position.z;
            let Some(live_obj) = self.objects.get(&id) else {
                continue;
            };
            let footprint = crate::game_logic::game_logic::host_object_footprint(live_obj);
            let computed;
            let cells = if let Some(stamped) = partition
                .and_then(|partition| partition.stamped_footprint_cells(id.0, x, z, footprint))
            {
                self.battle.vision.vision_pass_cache.unstamped.remove(&obs_idx);
                stamped
            } else {
                self.battle.vision.vision_pass_cache.unstamped.insert(obs_idx);
                computed = match cells_touched_for_footprint_on_grid(
                    origin, dimensions, cell_size, x, z, footprint,
                ) {
                    Ok(cells) => cells,
                    Err(reason) => {
                        log::error!(
                            "Rejecting host object {} partition footprint: {reason}",
                            id.0
                        );
                        continue;
                    }
                };
                computed.as_slice()
            };
            // The owner is a viewer like any other: C++ Object::getShroudedStatus
            // has no owner override, so the owner's own footprint cells must be
            // counted for them too.
            let viewer_count = player_mask.count_ones();
            // Small footprints with few viewers are cheaper to count directly.
            let batch_counts = viewer_count >= 4 || (viewer_count >= 2 && cells.len() >= 16);
            let footprint_counts = (batch_counts && !object.always_visible && !object.contained)
                .then(|| shroud_mgr.count_footprint_cells_for_players(cells, player_mask));
            let previous_seen = shroud_mgr.host_object_ever_seen_mask(id.0);
            let mut seen = previous_seen;
            for (viewer, &pid) in player_ids.iter().enumerate() {
                let bit = 1u32.checked_shl(pid).unwrap_or(0);
                if bit != 0 && viewers & bit == 0 {
                    continue;
                }
                if object.always_visible || object.contained {
                    shroud_mgr.set_host_object_vision_status(pid, id.0, ObjectShroudStatus::Clear);
                    seen |= bit;
                    continue;
                }
                // C++ PartitionData mixes live 40wu COIs within the map. Read
                // the same owned counters updated above, including queued
                // unlooks and immediate shroud-cover changes.
                let counts = footprint_counts.as_ref().map_or_else(
                    || shroud_mgr.count_footprint_cells(pid, cells),
                    |counts| counts.get(pid as usize).copied().unwrap_or_default(),
                );
                let ever = seen & bit != 0;
                // C++ PartitionManager.cpp:1634-1643: use viewer's relationship
                // to the object's team (honoring team-level overrides).
                let relationship_neutral = if has_team_overrides
                    && (object.team_id.is_some() || !object.team_instance.is_empty())
                {
                    Self::object_relationship_from_owner_to_team_identity(
                        self.services.world_services.team_factory(),
                        &self.roster.players,
                        Some(pid),
                        object.controller,
                        object.team_id,
                        &object.team_instance,
                    ) == Relationship::Neutral
                } else {
                    neutral_by_viewer.is_none_or(|relations| relations[viewer])
                };
                let (status, ever_now) = mix_object_shroud_from_cells(
                    counts.total,
                    counts.shrouded,
                    counts.fogged,
                    relationship_neutral,
                    object.immobile,
                    object.mine,
                    ever,
                );
                if ever_now {
                    seen |= bit;
                } else {
                    seen &= !bit;
                }
                shroud_mgr.set_host_object_vision_status(pid, id.0, status);
            }
            if previous_seen != seen {
                shroud_mgr.set_host_object_ever_seen_mask(id.0, seen);
            }
        }
        self.battle.vision.vision_pass_cache.affected = affected;
        self.battle.vision.vision_pass_cache.shroud_stamp = shroud_stamp;
        self.battle.vision.vision_pass_cache.sources_visited = if sparse { awake.len() } else { observations.len() };
        self.battle.vision.vision_pass_cache.awake_rows = awake;
        self.battle.vision.vision_pass_cache.observations_scratch = observations;
        if !incremental_ok {
            self.battle.vision.vision_pass_cache.valid = !has_team_overrides;
            self.battle.vision.vision_pass_cache.local_player_id = local_player_id;
            self.battle.vision.vision_pass_cache.has_team_overrides = has_team_overrides;
            self.battle.vision.vision_pass_cache.player_ids.clear();
            self.battle.vision.vision_pass_cache.player_ids.extend_from_slice(player_ids);
            self.battle.vision.vision_pass_cache.neutral_relationships.clear();
            self.battle.vision.vision_pass_cache
                .neutral_relationships
                .extend_from_slice(neutral_relationships);
        }
        shroud_mgr.mark_host_vision_ready();
        if any_object_updated {
            if let Err(error) = self.update_host_fog_ghosts_with_shroud(&shroud_mgr) {
                log::error!("Cannot update this session's fog ghosts: {error}");
            }
        }
    }

    /// What objects reveal has changed without any of them moving.
    pub(in crate::game_logic) fn look_afresh(&mut self) { self.battle.vision.vision_pass_cache.clear(); }

    fn observe_object_vision(&self, object: &Object) -> ObjectVisionObservation {
        let template = object.get_template();
        ObjectVisionObservation {
            id: object.id,
            position: object.get_position(),
            owner: object
                .owner_player_id
                .or_else(|| self.player_id_for_team(object.team)),
            look_range: object.get_shroud_clearing_range(),
            cover_range: object.sensors.vision.shroud_range,
            reveal_all_range: template.vision.shroud_reveal_to_all_range
                .max(self.logistics.field_operations.last_bases.reveals(object)).max(self.logistics.field_operations.air_drops.reveals(object.id)),
            reveal_to_all: template.vision.reveal_to_all,
            under_construction: object.status.under_construction,
            blocked: object.transit.contained_by.is_some_and(|id| {
                self.objects
                    .get(&id)
                    .is_some_and(container_blocks_passenger_look)
            }),
            stealthed_hidden: object.status.stealthed
                && !object.status.detected
                && !object.status.disguised,
            vision_spied_mask: object.sensors.concealment.vision_spies.mask(),
        }
    }

    fn stamp_object_cover(
        &mut self,
        object: ObjectVisionObservation,
        masks: VisionPlayerMasks,
        shroud: &mut generals_sim::shroud::ShroudManager,
    ) {
        let mask = masks.non_allies;
        if object.cover_range > 0.0 && !object.under_construction && mask != 0 {
            let center = glam::Vec3::new(object.position.x, object.position.z, object.position.y);
            let stamp = generals_sim::shroud::Sighting {
                center,
                range: object.cover_range,
                mask,
            };
            self.battle.vision.sightings.cover.visit(object.id, stamp, |previous| {
                if let Some(old) = previous {
                    shroud.undo_shroud_cover(&old.center, old.range, old.mask);
                }
                shroud.do_shroud_cover(&center, stamp.range, mask);
            });
        }
    }

    fn stamp_object_cover_incremental(
        &mut self,
        object: ObjectVisionObservation,
        masks: VisionPlayerMasks,
        shroud: &mut generals_sim::shroud::ShroudManager,
    ) {
        let mask = masks.non_allies;
        if object.cover_range > 0.0 && !object.under_construction && mask != 0 {
            let center = glam::Vec3::new(object.position.x, object.position.z, object.position.y);
            let stamp = generals_sim::shroud::Sighting {
                center,
                range: object.cover_range,
                mask,
            };
            self.battle.vision.sightings.cover.visit(object.id, stamp, |previous| {
                if let Some(old) = previous {
                    shroud.undo_shroud_cover(&old.center, old.range, old.mask);
                }
                shroud.do_shroud_cover(&center, stamp.range, mask);
            });
        } else {
            self.battle.vision.sightings.cover.remove_incremental(&object.id, |old| {
                shroud.undo_shroud_cover(&old.center, old.range, old.mask);
            });
        }
    }

    fn stamp_object_looks(
        &mut self,
        object: ObjectVisionObservation,
        masks: VisionPlayerMasks,
        shroud: &mut generals_sim::shroud::ShroudManager,
    ) {
        if object.blocked {
            return;
        }
        let center = glam::Vec3::new(object.position.x, object.position.z, object.position.y);
        if object.look_range > 0.0 {
            let players = if object.reveal_to_all {
                masks.all
            } else {
                masks.allies
            };
            let mask = players | object.vision_spied_mask;
            if mask != 0 {
                restamp_host_partition_look(
                    &mut self.battle.vision.sightings.look,
                    shroud,
                    object.id,
                    center,
                    object.look_range,
                    mask,
                    host_unlook_persist_frames(),
                    self.timing.frame,
                );
            }
        }
        if object.reveal_all_range > 0.0
            && !object.under_construction
            && !object.stealthed_hidden
            && masks.non_allies != 0
        {
            restamp_host_partition_look(
                &mut self.battle.vision.sightings.reveal_all,
                shroud,
                object.id,
                center,
                object.reveal_all_range,
                masks.non_allies,
                host_unlook_persist_frames(),
                self.timing.frame,
            );
        }
    }

    fn stamp_object_looks_incremental(
        &mut self,
        object: ObjectVisionObservation,
        masks: VisionPlayerMasks,
        persist: u32,
        shroud: &mut generals_sim::shroud::ShroudManager,
    ) {
        let frame = self.timing.frame;
        if object.blocked {
            for layer in [&mut self.battle.vision.sightings.look, &mut self.battle.vision.sightings.reveal_all] {
                layer.remove_incremental(&object.id, |old| {
                    shroud.queue_object_unlook(&old.center, old.range, old.mask, persist, frame);
                });
            }
            return;
        }
        let center = glam::Vec3::new(object.position.x, object.position.z, object.position.y);
        let look_players = if object.reveal_to_all {
            masks.all
        } else {
            masks.allies
        };
        let look_mask = look_players | object.vision_spied_mask;
        if object.look_range > 0.0 && look_mask != 0 {
            restamp_host_partition_look(
                &mut self.battle.vision.sightings.look,
                shroud,
                object.id,
                center,
                object.look_range,
                look_mask,
                persist,
                frame,
            );
        } else {
            self.battle.vision.sightings.look.remove_incremental(&object.id, |old| {
                shroud.queue_object_unlook(&old.center, old.range, old.mask, persist, frame);
            });
        }
        if object.reveal_all_range > 0.0
            && !object.under_construction
            && !object.stealthed_hidden
            && masks.non_allies != 0
        {
            restamp_host_partition_look(
                &mut self.battle.vision.sightings.reveal_all,
                shroud,
                object.id,
                center,
                object.reveal_all_range,
                masks.non_allies,
                persist,
                frame,
            );
        } else {
            self.battle.vision.sightings
                .reveal_all
                .remove_incremental(&object.id, |old| {
                    shroud.queue_object_unlook(&old.center, old.range, old.mask, persist, frame);
                });
        }
    }

    /// Re-establish this object's look and cover at its boundary callback.
    pub(in crate::game_logic) fn relook_boundary_object(
        &mut self,
        id: ObjectId,
    ) -> Result<(), String> {
        let Some(observation) = self
            .objects
            .get(&id)
            .filter(|object| object.is_alive())
            .map(|object| self.observe_object_vision(object))
        else {
            return Ok(());
        };
        let mut masks = VisionPlayerMasks::default();
        for &viewer in self.roster.players.keys() {
            if let Some(owner) = observation.owner {
                masks.include(viewer, self.player_relationship(owner, viewer));
            } else {
                masks.all |= 1u32 << viewer.min(31);
            }
        }
        let shroud = std::sync::Arc::clone(self.services.world_services.shroud());
        let mut shroud = shroud
            .lock()
            .map_err(|_| "receiving shroud owner is poisoned")?;
        // Object::handleShroud restores cover before its own look.
        self.stamp_object_cover(observation, masks, &mut shroud);
        self.stamp_object_looks(observation, masks, &mut shroud);
        Ok(())
    }

    pub(in super::super::super) fn shroud_visibility_snapshot_for_player(
        &self,
        player_id: u32,
    ) -> Option<ShroudVisibilitySnapshot> {
        let viewer = self.roster.players.get(&player_id)?;
        let shroud_manager = self.services.world_services.shroud();
        let shroud_mgr = shroud_manager.lock().ok()?;
        let raw_visible_objects = shroud_mgr.get_visible_objects(player_id);

        // Match existing fail-open behavior while shroud has not produced runtime visibility yet.
        let runtime_active =
            shroud_mgr.get_last_update_frame() > 0 || !raw_visible_objects.is_empty();
        if !runtime_active {
            return None;
        }

        // The shroud cache is geometric. Resolve each candidate in this
        // world's object roster before applying viewer-relative visibility.
        let mut visible_objects = HashSet::with_capacity(raw_visible_objects.len());
        for object_id in raw_visible_objects {
            let id = ObjectId(object_id);
            let visible_to_team = self
                .objects
                .get(&id)
                .is_some_and(|object| self.is_object_visible_to_player(object, viewer));
            if visible_to_team {
                visible_objects.insert(object_id);
            }
        }

        Some(ShroudVisibilitySnapshot {
            visible_objects,
            explored_objects: shroud_mgr
                .get_explored_objects(player_id)
                .into_iter()
                .collect(),
        })
    }

    /// C++ StealthUpdate::getStealthLook uses the receiving Player's actual
    /// relationship to the object's Team. The global DETECTED bit remains a
    /// target-wide Object status, matching ObjectStatus::DETECTED.
    pub(in super::super::super) fn is_object_visible_to_player(
        &self,
        object: &Object,
        viewer: &Player,
    ) -> bool {
        if !object.is_alive() {
            return false;
        }
        if !object.status.stealthed || object.status.detected || object.status.disguised {
            return true;
        }
        if viewer.is_observer || !viewer.is_alive {
            return true;
        }

        let relationship = if let (Some(object_team), Some(viewer_team)) =
            (object.identity.team_instance_id, viewer.default_team_id)
        {
            self.host_team_relationship(object_team, viewer_team)
                .unwrap_or(Relationship::Neutral)
        } else if let Some(owner) = object.owner_player_id {
            self.player_relationship(owner, viewer.id)
        } else {
            Relationship::Neutral
        };
        relationship == Relationship::Allies
    }

    pub(in super::super::super) fn is_object_visible_for_player(
        &self,
        object_id: ObjectId,
        object: &Object,
        viewer_id: u32,
        shroud_snapshot: Option<&ShroudVisibilitySnapshot>,
    ) -> bool {
        let Some(viewer) = self.roster.players.get(&viewer_id) else {
            return false;
        };
        if !self.is_object_visible_to_player(object, viewer) {
            return false;
        }
        if let Some(snapshot) = shroud_snapshot {
            let id = object_id.0;
            snapshot.visible_objects.contains(&id) || snapshot.explored_objects.contains(&id)
        } else {
            true
        }
    }

    pub(in super::super::super) fn is_object_visible_on_minimap_for_player(
        &self,
        object_id: ObjectId,
        object: &Object,
        viewer_id: u32,
        shroud_snapshot: Option<&ShroudVisibilitySnapshot>,
    ) -> bool {
        let Some(viewer) = self.roster.players.get(&viewer_id) else {
            return false;
        };
        if !self.is_object_visible_to_player(object, viewer) {
            return false;
        }
        let friendly = viewer.is_observer
            || !viewer.is_alive
            || if let (Some(object_team), Some(viewer_team)) =
                (object.identity.team_instance_id, viewer.default_team_id)
            {
                self.host_team_relationship(object_team, viewer_team)
                    .is_some_and(|relation| relation == Relationship::Allies)
            } else {
                object.owner_player_id == Some(viewer_id)
            };
        if friendly {
            return true;
        }
        if let Some(snapshot) = shroud_snapshot {
            let id = object_id.0;
            if snapshot.visible_objects.contains(&id) {
                return true;
            }
            return object.is_kind_of(KindOf::Structure) && snapshot.explored_objects.contains(&id);
        }
        true
    }

    #[cfg(test)]
    pub(in super::super::super) fn is_object_visible_for_team(
        object_id: ObjectId,
        object: &Object,
        viewing_team: Team,
        shroud_snapshot: Option<&ShroudVisibilitySnapshot>,
    ) -> bool {
        if !object.is_alive() || !object.is_visible_to_team(viewing_team) {
            return false;
        }

        if let Some(snapshot) = shroud_snapshot {
            let id = object_id.0;
            snapshot.visible_objects.contains(&id) || snapshot.explored_objects.contains(&id)
        } else {
            true
        }
    }

    #[cfg(test)]
    pub(in super::super::super) fn is_object_visible_on_minimap_for_team(
        object_id: ObjectId,
        object: &Object,
        viewing_team: Team,
        shroud_snapshot: Option<&ShroudVisibilitySnapshot>,
    ) -> bool {
        if !object.is_alive() || !object.is_visible_to_team(viewing_team) {
            return false;
        }

        if object.team == viewing_team {
            return true;
        }

        if let Some(snapshot) = shroud_snapshot {
            let id = object_id.0;
            if snapshot.visible_objects.contains(&id) {
                return true;
            }
            // Keep explored structures on minimap for strategic continuity.
            return object.is_kind_of(KindOf::Structure) && snapshot.explored_objects.contains(&id);
        }

        true
    }

    pub fn build_victory_summary(&self, winner_id: Option<u32>) -> VictorySummary {
        let mission_name = if self.scenario.map_load.map_loaded {
            Some(self.scenario.map_load.map_name.clone())
        } else {
            None
        };

        let duration = if self.get_total_play_time() > 0.0 {
            Some(Duration::from_secs_f32(self.get_total_play_time()))
        } else {
            None
        };

        let mut player_results = Vec::new();
        for player in self.roster.players.values() {
            let outcome = match winner_id {
                Some(id) if id == player.id => PlayerOutcome::Won,
                Some(_) => PlayerOutcome::Lost,
                None => PlayerOutcome::Draw,
            };

            player_results.push(PlayerResult {
                player_id: player.id,
                player_name: player.name.clone(),
                faction: player.team,
                units_built: player.statistics.units_built(),
                units_destroyed: player.statistics.units_destroyed(),
                units_lost: player.statistics.units_lost(),
                structures_built: player.statistics.structures_built(),
                structures_destroyed: player.statistics.structures_destroyed(),
                structures_lost: player.statistics.structures_lost(),
                resources_collected: player.statistics.resources_collected,
                resources_spent: player.statistics.resources_spent(),
                score: player.calculate_score().max(0) as u32,
                outcome,
            });
        }

        VictorySummary {
            mission_name,
            duration,
            player_results,
        }
    }
}

#[cfg(test)]
mod boundary_relook_tests {
    use super::*;
    use glam::Vec3 as Coord3D;
    use generals_sim::shroud::ShroudState;

    #[test]
    fn each_boundary_relook_stamps_only_its_object_and_preserves_peer() {
        let mut world = GameLogic::new();
        let mut peer = GameLogic::new();
        for session in [&mut world, &mut peer] {
            session.add_player(Player::new(1, Team::USA, "Viewer", true));
            let mut template = ThingTemplate::new("BoundaryLooker");
            template.vision.shroud_clearing_range = 20.0;
            session.definitions.templates.insert(template.name.clone(), template);
            session
                .services.world_services
                .shroud()
                .lock()
                .unwrap()
                .init_shroud_grid(512.0, 512.0);
        }
        let first = world
            .create_object_for_player("BoundaryLooker", 1, glam::Vec3::new(100.0, 0.0, 100.0))
            .unwrap();
        let second = world
            .create_object_for_player("BoundaryLooker", 1, glam::Vec3::new(300.0, 0.0, 300.0))
            .unwrap();
        assert_eq!(
            peer.create_object_for_player("BoundaryLooker", 1, glam::Vec3::new(100.0, 0.0, 100.0)),
            Some(first)
        );
        let peer_before = peer
            .services.world_services
            .shroud()
            .lock()
            .unwrap()
            .snapshot_state();
        // Boundary reset retires the previous receipts before reattaching objects.
        world.battle.vision.sightings = Default::default();
        world
            .services.world_services
            .shroud()
            .lock()
            .unwrap()
            .init_shroud_grid(512.0, 512.0);
        let a = Coord3D::new(100.0, 100.0, 0.0);
        let b = Coord3D::new(300.0, 300.0, 0.0);
        world.relook_boundary_object(first).unwrap();
        {
            let shroud = world.services.world_services.shroud().lock().unwrap();
            assert_eq!(shroud.get_shroud_state(1, &a), ShroudState::Visible);
            assert_ne!(shroud.get_shroud_state(1, &b), ShroudState::Visible);
        }
        world.relook_boundary_object(second).unwrap();
        assert_eq!(
            world
                .services.world_services
                .shroud()
                .lock()
                .unwrap()
                .get_shroud_state(1, &b),
            ShroudState::Visible
        );
        assert_eq!(
            peer.services.world_services
                .shroud()
                .lock()
                .unwrap()
                .snapshot_state(),
            peer_before
        );
    }
}
