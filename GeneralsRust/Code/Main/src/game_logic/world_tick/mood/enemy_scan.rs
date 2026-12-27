//! Closest-enemy scanning and partition stealth/disguise/garrison visibility filtering.
#![allow(unused_imports, non_snake_case)]
use super::super::super::*;
use super::Volley;

/// Copyable per-object scan row. Positions and ownership are only used for
/// conservative pre-rejection; every surviving candidate is re-verified
/// against the live object in the exact original check order.
#[derive(Clone, Copy)]
pub(in super::super) struct MoodScanCandidate {
    id: ObjectId,
    x: f32,
    z: f32,
    bounding_radius: f32,
    /// `u32::MAX` when the object has no owning player.
    owner_player_id: u32,
    off_map: bool,
    undetected_defector: bool,
}

// Keep the exact tie-breaking order. A squad usually occupies a run of
// adjacent registrations, so one ownership and distance test rejects it
// without visiting its members. Exceptional rows stay on the exact path.
const SCAN_GROUP: usize = 32;
struct ScanGroup {
    owners: u64,
    unrestricted: bool,
    min: glam::Vec2,
    max: glam::Vec2,
    radius: f32,
}

impl ScanGroup {
    fn new(rows: &[MoodScanCandidate]) -> Self {
        let mut group = Self {
            owners: 0,
            unrestricted: false,
            min: glam::Vec2::splat(f32::INFINITY),
            max: glam::Vec2::splat(f32::NEG_INFINITY),
            radius: 0.,
        };
        for row in rows {
            let p = glam::Vec2::new(row.x, row.z);
            if !p.is_finite() || !row.bounding_radius.is_finite() || row.bounding_radius < 0. {
                group.unrestricted = true;
            }
            group.min = group.min.min(p);
            group.max = group.max.max(p);
            group.radius = group.radius.max(row.bounding_radius);
            group.owners |= if row.owner_player_id < 64 && !row.undetected_defector {
                1 << row.owner_player_id
            } else {
                group.unrestricted = true;
                0
            };
        }
        group
    }

    fn overlaps(&self, enemies: Option<u64>, p: glam::Vec2, range: f32, radius: f32) -> bool {
        if self.unrestricted || !p.is_finite() || !(range >= 0. && radius >= 0.) {
            return true;
        }
        if enemies.is_some_and(|mask| mask & self.owners == 0) {
            return false;
        }
        let reach = range + radius + self.radius + 1e-3;
        let delta = p - p.clamp(self.min, self.max);
        delta.x * delta.x + delta.y * delta.y <= reach * reach
    }
}

// Partition before sampling. A lone opponent among a thousand friendly
// soldiers still reaches the live checks. Defectors and unowned objects
// have their own unmasked list. At most 64 owners plus that list.
#[derive(Default)]
struct ScanCell {
    groups: Vec<(u64, Vec<usize>)>,
}

impl ScanCell {
    fn add(&mut self, index: usize, row: &MoodScanCandidate) {
        let key = if row.owner_player_id < 64 && !row.undetected_defector {
            1u64 << row.owner_player_id
        } else { 0 };
        let group = self.groups.iter().position(|g| g.0 == key).unwrap_or_else(|| {
            self.groups.push((key, Vec::new()));
            self.groups.len() - 1
        });
        self.groups[group].1.push(index);
    }

    fn sample(&self, enemies: Option<u64>, seed: usize, budget: usize, out: &mut Vec<usize>) {
        for (key, rows) in &self.groups {
            if *key != 0 && enemies.is_some_and(|mask| mask & key == 0) { continue; }
            for slice in crate::game_logic::partition_manager::crowd_slices(rows, seed, budget) {
                out.extend_from_slice(slice);
            }
        }
    }
}

/// One flat scan roster, built once per mood auto-acquire tick
/// and reused by every scanning unit in `ObjectId` iteration order.
///
/// Soundness: inside `tick_mood_auto_acquire_with_effects` the only mutation
/// between scans is `attack_state_enter_with_effects` for the scanning unit
/// itself. Its sole position write is the aircraft airfield lift, which is
/// vertical-only (x/z preserved), so no candidate x/z can move mid-tick.
/// Deaths are impossible in this phase and object spawns change
/// `registered_len`, which forces a rebuild. All other candidate state
/// (dead/off_map/distance/ownership/LOS/shroud) is re-verified against the
/// live object before any skip that affects target selection.
pub(in super::super) struct MoodScanSnapshot {
    candidates: Vec<MoodScanCandidate>,
    groups: Vec<ScanGroup>,
    has_team_overrides: bool,
    pub(super) registry_len: usize,
    // Local lists are always searched first. A second roster covers
    // unusually long sight ranges without walking a map full of bins.
    distant: Option<ScanCell>,
    cells: game_engine::common::fast_hash::FxHashMap<(i32, i32), ScanCell>,
    max_radius: f32,
}

impl MoodScanSnapshot {
    pub(in super::super) fn build(logic: &GameLogic) -> Self {
        Self::collect(logic, logic.objects.registered(), true)
    }

    /// If all sentries and all shooters belong to one controller, the
    /// normal owner mask would reject every sleeping candidate. A census
    /// reads one member per uniform page. Mixed armies keep the full scan.
    pub(in super::super) fn for_shooters(logic: &GameLogic, ids: &[ObjectId]) -> Self {
        if logic.objects.has_resting()
            && let Some(owner) = ids
                .first()
                .and_then(|id| logic.objects.get(id)?.owner_player_id)
            && owner < 64
            && !logic.team_factory.has_relationship_overrides()
            && logic
                .players
                .get(&owner)
                .is_some_and(|p| p.team_relations.is_empty())
            && GameLogic::player_relationship_from_map(&logic.players, owner, owner)
                != game_engine::common::game_common::Relationship::Enemies
            && ids.iter().all(|id| {
                logic
                    .objects
                    .get(id)
                    .is_some_and(|o| o.owner_player_id == Some(owner))
            })
            && logic
                .objects
                .census()
                .all(|(o, _)| o.owner_player_id == Some(owner) || !logic.objects.is_resting(&o.id))
        {
            return Self::collect(logic, logic.objects.awake(), true);
        }
        Self::build(logic)
    }

    fn cell(x: f32, z: f32) -> (i32, i32) {
        ((x / 128.).floor() as i32, (z / 128.).floor() as i32)
    }

    fn local_indices(&self, origin: glam::Vec2, reach: f32, enemies: Option<u64>, seed: usize) -> Option<Vec<usize>> {
        let radius = reach + self.max_radius + 0.01;
        if self.cells.is_empty() || !origin.is_finite() || radius.is_nan() || reach < 0. { return None; }
        let mut out = Vec::new();
        let local = if let Some(distant) = &self.distant {
            if radius > 512. { distant.sample(enemies, seed, 128, &mut out); }
            radius.min(512.)
        } else { radius };
        let (x0, z0) = Self::cell(origin.x - local, origin.y - local);
        let (x1, z1) = Self::cell(origin.x + local, origin.y + local);
        if self.distant.is_none() {
            let area = (1 + i64::from(x1) - i64::from(x0))
                .saturating_mul(1 + i64::from(z1) - i64::from(z0));
            if area > (self.candidates.len() / 4) as i64 { return None; }
        }
        let budget = if self.distant.is_some() { 32 } else { usize::MAX };
        for z in z0..=z1 {
            for x in x0..=x1 {
                if let Some(cell) = self.cells.get(&(x, z)) {
                    cell.sample(enemies, seed, budget, &mut out);
                }
            }
        }
        out.sort_unstable();
        if radius > local { out.dedup(); }
        Some(out)
    }

    fn collect<'a>(
        logic: &GameLogic,
        rows: impl Iterator<Item = (&'a ObjectId, &'a Object)>,
        shared: bool,
    ) -> Self {
        let candidates: Vec<_> = rows
            .filter(|(_, obj)| !obj.status.effectively_dead)
            .map(|(&oid, obj)| {
                let pos = obj.get_position();
                MoodScanCandidate {
                    id: oid,
                    x: pos.x,
                    z: pos.z,
                    bounding_radius: (*obj.geometry_info()).bounding_circle_radius(),
                    owner_player_id: obj.owner_player_id.unwrap_or(u32::MAX),
                    off_map: obj.status.off_map,
                    undetected_defector: obj.is_undetected_defector(),
                }
            })
            .collect();
        let mut cells = game_engine::common::fast_hash::FxHashMap::<_, ScanCell>::default();
        let mut max_radius = 0_f32;
        let mut distant = (shared && logic.motion_rules.enhanced() && candidates.len() >= 512)
            .then(ScanCell::default);
        if shared && candidates.len() >= 128 {
            for (index, row) in candidates.iter().enumerate() {
                if !row.x.is_finite() || !row.z.is_finite() || !row.bounding_radius.is_finite()
                    || row.bounding_radius < 0. {
                    if let Some(roster) = &mut distant {
                        roster.add(index, row);
                        continue;
                    }
                    cells.clear();
                    break;
                }
                max_radius = max_radius.max(row.bounding_radius);
                let cell = cells.entry(Self::cell(row.x, row.z)).or_default();
                cell.add(index, row);
                if let Some(roster) = &mut distant { roster.add(index, row); }
            }
        }
        MoodScanSnapshot {
            cells, max_radius, distant,
            groups: candidates.chunks(SCAN_GROUP).map(ScanGroup::new).collect(),
            candidates,
            has_team_overrides: logic.team_factory.has_relationship_overrides(),
            registry_len: logic.objects.registered_len(),
        }
    }
}

impl GameLogic {
    pub fn find_closest_enemy(
        &self,
        unit_id: ObjectId,
        range: f32,
        qualifiers: u32,
    ) -> Option<ObjectId> {
        self.scan_enemy(unit_id, range, qualifiers, None, None)
    }

    pub(super) fn scan_enemy(
        &self,
        unit_id: ObjectId,
        range: f32,
        qualifiers: u32,
        volley: Option<&Volley>,
        snapshot: Option<&MoodScanSnapshot>,
    ) -> Option<ObjectId> {
        use find_enemy_flags::*;
        let Some(me) = self.objects.get(&unit_id) else {
            return None;
        };
        if !me.is_alive() {
            return None;
        }
        if (qualifiers & CAN_ATTACK) != 0 && !me.can_attack() {
            return None;
        }
        let me_team = me.team;
        let attack_buildings = (qualifiers & ATTACK_BUILDINGS) != 0;
        let within_ar = (qualifiers & WITHIN_ATTACK_RANGE) != 0;
        let need_los = (qualifiers & CAN_SEE) != 0;
        let unfogged = (qualifiers & UNFOGGED) != 0;
        let ignore_insig = (qualifiers & IGNORE_INSIGNIFICANT_BUILDINGS) != 0;
        // AI.cpp PartitionFilterLiveMapEnemies compares the stored OFF_MAP
        // status, including boundary callbacks and sub-threshold movement.
        let me_off = me.status.off_map;
        // C++ AIAttackSquadState::chooseVictim: script flag forces DIFFICULTY_NORMAL
        // (closest), so Easy/Hard AI pick the same target.
        let force_normal = self.receiving_choose_victim_uses_normal();
        let prio = if force_normal {
            None
        } else {
            self.attack_priority_info_for(unit_id)
        };

        // Authored priorities and forced closest-target scripts always win.
        let volley = volley.filter(|_| !force_normal && prio.is_none());
        let mut best_dist: Option<(ObjectId, f32)> = None;
        let mut best_prio: Option<(ObjectId, i32, i32)> = None; // id, eff, actual
        // Lock the shroud manager at most ONCE per enemy scan instead of on every candidate.
        let shroud_guard = if unfogged {
            me.owner_player_id.and_then(|pid| {
                self.world_services
                    .shroud()
                    .lock()
                    .ok()
                    .map(|mgr| (pid, mgr))
            })
        } else {
            None
        };

        // Flat scan roster: reuse the tick-shared snapshot while the registry
        // length is unchanged (no mid-tick spawn/removal); otherwise rebuild
        // so standalone callers always scan the exact live roster.
        let fallback;
        let snapshot = match snapshot {
            Some(snap) if snap.registry_len == self.objects.registered_len() => snap,
            _ if self.motion_rules.enhanced() && self.objects.registered_len() >= 512 => {
                // A spawn between shooters invalidates the shared snapshot.
                // Do not rebuild the full army for each remaining shooter.
                let reach = range + me.geometry_info().bounding_circle_radius() + 64.;
                let local = self.nearby_combatants(me.get_position(), reach, unit_id);
                fallback = MoodScanSnapshot::collect(self, local.iter().filter_map(|id| {
                    self.objects.get(id).map(|object| (id, object))
                }), false);
                &fallback
            }
            _ => {
                fallback = MoodScanSnapshot::collect(self, self.objects.registered(), false);
                &fallback
            }
        };
        let me_pos = me.get_position();
        let me_radius = (*me.geometry_info()).bounding_circle_radius();
        // Zero-lock enemy pre-reject: exact only when no team-factory or
        // player team overrides exist anywhere, so `object_relationship`
        // reduces to `player_relationship_from_map` for owned objects
        // (defector cases bypass the mask and fall through to the full check).
        let enemy_owner_mask: Option<u64> = if !snapshot.has_team_overrides
            && !me.is_undetected_defector()
        {
            match me.owner_player_id {
                Some(pid) if pid < 64 => {
                    let clean = self
                        .players
                        .get(&pid)
                        .is_some_and(|player| player.team_relations.is_empty());
                    if clean {
                        use game_engine::common::game_common::Relationship;
                        let mut mask = 0u64;
                        for (&target_pid, _) in &self.players {
                            if target_pid < 64
                                && Self::player_relationship_from_map(&self.players, pid, target_pid)
                                    == Relationship::Enemies
                            {
                                mask |= 1u64 << target_pid;
                            }
                        }
                        Some(mask)
                    } else {
                        None
                    }
                }
                _ => None,
            }
        } else {
            None
        };
        // Hoist the terrain read guard once per scan instead of re-acquiring
        // it (plus re-looking-up attacker/victim) for every LOS candidate.
        let los_ground_loan = need_los.then(|| crate::read_or_recover(self.world_services.terrain()));
        let los_ground_source = los_ground_loan.as_ref().map(|loan| {
            crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                loan.geometry(),
                self.map_loaded,
                self.terrain.as_ref(),
                &self.pathfinding_system.grid,
            )
        });
        let origin = glam::Vec2::new(me_pos.x, me_pos.z);
        let seed = unit_id.0.wrapping_mul(0x9e37_79b9).wrapping_add(self.frame) as usize;
        let local = snapshot.local_indices(origin, range + me_radius, enemy_owner_mask, seed);
        let groups = if local.is_some() { &snapshot.groups[..0] } else { &snapshot.groups[..] };
        let nearby = groups.iter()
            .zip(snapshot.candidates.chunks(SCAN_GROUP))
            .filter(|(group, _)| group.overlaps(enemy_owner_mask, origin, range, me_radius))
            .flat_map(|(_, rows)| rows)
            .chain(local.into_iter().flatten().map(|i| &snapshot.candidates[i]));
        for cand in nearby {
            let oid = cand.id;
            if oid == unit_id {
                continue;
            }
            if cand.off_map != me_off {
                continue;
            }
            if let Some(mask) = enemy_owner_mask
                && !cand.undetected_defector
                && cand.owner_player_id < 64
                && (mask & (1u64 << cand.owner_player_id)) == 0
            {
                continue;
            }
            // Conservative squared-distance pre-reject on the flat row:
            // `distance_to_object` is the 2D center distance minus both
            // bounding radii (clamped at zero), so a center distance beyond
            // limit + radii guarantees the exact distance exceeds the limit.
            // The 1e-3 pad keeps borderline FP candidates on the exact path.
            let limit = if prio.is_none() {
                best_dist.map_or(range, |(_, best)| best.min(range))
            } else {
                range
            };
            let bound = limit + me_radius + cand.bounding_radius + 1e-3;
            let dx = cand.x - me_pos.x;
            let dz = cand.z - me_pos.z;
            if dx * dx + dz * dz > bound * bound {
                continue;
            }
            let Some(obj) = self.objects.get(&oid) else {
                continue;
            };
            // C++ AI.cpp:492 PartitionFilterLiveMapEnemies: status bit only.
            if obj.status.effectively_dead || me_off != obj.status.off_map {
                continue;
            }
            // Cheap 2D bounding distance reject BEFORE acquiring TeamFactory RwLock
            // inside object_relationship — eliminates the dominant cost in large battles.
            let dist = me.distance_to_object(obj);
            // Nearest-only scans keep the first tie. Once a legal target is
            // known, farther candidates need no ownership, fog or weapon checks.
            // Script priorities can still promote a farther target.
            if dist > range || best_dist.is_some_and(|(_, best)| dist >= best) {
                continue;
            }
            if !self.candidate_is_enemy(me, me_team, obj) {
                continue;
            }
            let is_bldg = obj.is_kind_of(crate::game_logic::KindOf::Structure)
                || obj.object_type == crate::game_logic::ObjectType::Building;
            if !attack_buildings && !self.host_reject_buildings_allows(unit_id, obj) {
                continue;
            }
            // C++ PartitionFilterInsignificantBuildings: drop non-FS structures
            // that are not MP_COUNT_FOR_VICTORY (civilian huts).
            if ignore_insig
                && is_bldg
                && obj.is_non_faction_structure()
                && !obj.is_kind_of(crate::game_logic::KindOf::MpCountForVictory)
            {
                continue;
            }
            let opos = obj.get_position();
            if within_ar
                && !me.is_within_attack_range_with_solo_set(obj, &self.solo_weapon_bonus_set)
            {
                continue;
            }
            if need_los {
                let blocked = match &los_ground_source {
                    Some(ground_source) => self.pathfinding_system.is_attack_view_blocked_for(
                        me_pos,
                        opos,
                        Some(me),
                        Some(obj),
                        ground_source,
                    ),
                    None => self.attack_view_blocked(unit_id, Some(oid), opos),
                };
                if blocked {
                    continue;
                }
            }
            if unfogged {
                // C++ PartitionFilterFreeOfFog: human idle AI only acquires
                // OBJECTSHROUD_CLEAR targets (AIUpdate.cpp:4608-4619).
                let clear = shroud_guard
                    .as_ref()
                    .and_then(|(pid, mgr)| mgr.get_host_object_shroud_status(*pid, oid.0))
                    .is_some_and(|status| {
                        matches!(status, generals_sim::object::ObjectShroudStatus::Clear)
                    });
                if !clear {
                    continue;
                }
            }
            if (qualifiers & CAN_ATTACK) != 0 {
                let r = self.get_able_to_attack_specific_object(
                    unit_id,
                    oid,
                    AbleToAttackType::NewTarget,
                    false,
                );
                if !matches!(
                    r,
                    CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                ) {
                    continue;
                }
            }
            if self.partition_target_is_hidden(me, obj) {
                continue;
            }

            if let Some(info) = prio {
                let cur = self.attack_priority_for_target(info, obj);
                if cur == 0 {
                    continue; // C++ skip zero priority
                }
                let step = self.effective_attack_priority_distance_modifier();
                let modifier = (dist / step) as i32;
                let mod_pri = (cur - modifier).max(1);
                match best_prio {
                    Some((_, eff, act)) if mod_pri > eff || (mod_pri == eff && cur > act) => {
                        best_prio = Some((oid, mod_pri, cur));
                    }
                    None => best_prio = Some((oid, mod_pri, cur)),
                    _ => {}
                }
            } else {
                // The rank can only increase, so the cheap distance rejection
                // above remains valid and the real weapon range never changes.
                let dist = volley.map_or(dist, |v| v.rank(me, obj, dist));
                match best_dist {
                    Some((_, bd)) if dist < bd => best_dist = Some((oid, dist)),
                    None => best_dist = Some((oid, dist)),
                    _ => {}
                }
            }
        }
        if prio.is_some() {
            best_prio.map(|(id, _, _)| id)
        } else {
            best_dist.map(|(id, _)| id)
        }
    }

    pub(super) fn candidate_is_enemy(&self, me: &Object, me_team: Team, obj: &Object) -> bool {
        if me.is_undetected_defector() || obj.is_undetected_defector() {
            // C++ Object::getRelationship: self undetected → Neutral,
            // that undetected → Allies. Neither is ENEMIES.
            false
        } else if self.has_object_ownership_provenance(me, obj) {
            self.object_relationship(me, obj)
                == game_engine::common::game_common::Relationship::Enemies
        } else {
            obj.is_targetable_by_enemy_of(me_team)
        }
    }

    fn effective_attack_priority_distance_modifier(&self) -> f32 {
        let value = self.ai_definitions.data().attack_priority_distance_modifier;
        if value > 0.0 {
            value
        } else {
            ATTACK_PRIORITY_DISTANCE_MODIFIER
        }
    }

    fn partition_target_is_hidden(&self, source: &Object, target: &Object) -> bool {
        use std::convert::Infallible;

        let hidden = generals_sim::object::stealth_update::partition_stealth_hides(
            target.status.stealthed,
            target.status.detected,
            target.is_kind_of(KindOf::Disguiser),
            || Ok::<_, Infallible>(self.partition_disguise_is_enemy(source, target)),
            || Ok(self.partition_container_hides_enemy_occupants(source, target)),
        );
        hidden.unwrap_or_else(|never| match never {})
    }

    fn partition_disguise_is_enemy(&self, source: &Object, target: &Object) -> Option<bool> {
        if !target.status.disguised || target.disguise.shown_template.is_none() {
            return None;
        }
        let observer = source.owner_player_id?;
        let apparent = target.disguise.shown_player_id?;
        self.players.get(&observer)?;
        let apparent_team = self.players.get(&apparent)?.default_team_id;
        let relationship = Self::object_relationship_from_owner_to_team_identity(
            &self.team_factory,
            &self.players,
            Some(observer),
            Some(apparent),
            apparent_team,
            "",
        );
        Some(relationship == game_engine::common::game_common::Relationship::Enemies)
    }

    fn partition_container_hides_enemy_occupants(&self, source: &Object, target: &Object) -> bool {
        use game_engine::common::game_common::Relationship;
        if !target.is_garrison_contain() {
            return false;
        }
        let occupants = target.contained_units();
        let Some(first) = occupants.first().and_then(|id| self.objects.get(id)) else {
            return false;
        };
        if first.status.detected
            || !occupants.iter().all(|id| {
                self.objects
                    .get(id)
                    .is_some_and(|member| member.status.stealthed)
            })
        {
            return false;
        }
        let (Some(observer), Some(controller)) = (source.owner_player_id, target.owner_player_id)
        else {
            return false;
        };
        let Some(observer_player) = self.players.get(&observer) else {
            return false;
        };
        let Some(controller_player) = self.players.get(&controller) else {
            return false;
        };
        let Some(apparent) = self.apparent_garrison_controller(
            observer,
            controller,
            observer_player.default_team_id,
            target,
        ) else {
            return false;
        };
        let apparent_player = if apparent == controller {
            controller_player
        } else if let Some(player) = self.players.get(&apparent) {
            player
        } else {
            return false;
        };
        Self::object_relationship_from_identities(
            &self.team_factory,
            &self.players,
            Some(observer),
            source.team_instance_id,
            "",
            Some(apparent),
            apparent_player.default_team_id,
            "",
        ) == Relationship::Enemies
    }

    fn apparent_garrison_controller(
        &self,
        observer: u32,
        controller: u32,
        observer_default_team_id: Option<u32>,
        target: &Object,
    ) -> Option<u32> {
        let Some(garrison) = &target.building_data else {
            return Some(controller);
        };
        let returns_original = generals_sim::garrison::hide_returns_original_controller(
            garrison.hide_garrisoned_state,
            garrison.original_team_instance_id.is_some() || garrison.original_team.is_some(),
            true,
            true,
            Self::object_relationship_from_owner_to_team_identity(
                &self.team_factory,
                &self.players,
                Some(controller),
                Some(observer),
                observer_default_team_id,
                "",
            ),
        );
        if !returns_original {
            return Some(controller);
        }
        if let Some(team_id) = garrison.original_team_instance_id {
            self.team_factory
                .with_read_without_flushing(|factory| factory.instances().find_by_id(team_id))
                .ok()
                .flatten()
                .and_then(|team| team.read().ok()?.get_controlling_player_id())
        } else {
            garrison.original_garrison_player_id
        }
    }
}

#[test]
fn acquisition_samples_each_enemy_owner_without_losing_a_single_scout() {
    let mut bin = ScanCell::default();
    for i in 0..4002 {
        let row = MoodScanCandidate {
            id: ObjectId(i), x: 0., z: 0., bounding_radius: 2., off_map: false,
            owner_player_id: if i < 2000 { 1 } else if i < 4000 { 2 } else { 3 },
            undetected_defector: i == 4001,
        };
        bin.add(i as usize, &row);
    }
    let mut found = Vec::new();
    bin.sample(Some((1 << 2) | (1 << 3)), 1999, 32, &mut found);
    assert_eq!(found.len(), 34);
    assert_eq!(&found[..2], &[3999, 2000]);
    assert_eq!(&found[32..], &[4000, 4001]);
}
