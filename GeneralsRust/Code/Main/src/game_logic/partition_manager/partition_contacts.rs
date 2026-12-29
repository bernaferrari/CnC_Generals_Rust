//! Operation-local PartitionData lifetime handles for original contact gathering.
use std::sync::{Arc, Weak};
#[derive(Debug, Clone)]
pub(in crate::game_logic) struct PartitionContactObject {
    pub(in crate::game_logic) id: u32,
    actor: Weak<()>,
    module: Weak<()>,
}
/// One lifetime check per participant at admission. Repeated pairs carry
/// two small indices, never four extra atomic weak-reference increments.
/// The table is emptied after dispatch so a reused ID cannot inherit a contact.
#[derive(Debug, Default)]
pub(in crate::game_logic) struct ContactBatch {
    index: super::FxHashMap<u32, u32>,
    actors: Vec<PartitionContactObject>,
    seen: super::FxHashSet<(u32, u32)>,
    pairs: Vec<(u32, u32)>,
}

impl ContactBatch {
    fn participant(
        &mut self,
        partition: &super::PartitionManager,
        o: &crate::game_logic::Object,
    ) -> Option<u32> {
        use std::collections::hash_map::Entry;
        match self.index.entry(o.id.0) {
            Entry::Occupied(entry) => Some(*entry.get()),
            Entry::Vacant(entry) => {
                let i = self.actors.len() as u32;
                self.actors.push(partition.receiving_contact_object(o)?);
                entry.insert(i);
                Some(i)
            }
        }
    }

    pub(in crate::game_logic) fn len(&self) -> usize {
        self.pairs.len()
    }

    pub(in crate::game_logic) fn reversed(
        &self,
    ) -> impl Iterator<Item = (&PartitionContactObject, &PartitionContactObject)> {
        self.pairs
            .iter()
            .rev()
            .map(|&(a, b)| (&self.actors[a as usize], &self.actors[b as usize]))
    }

    pub(in crate::game_logic) fn clear(&mut self) {
        self.index.clear();
        self.actors.clear();
        self.seen.clear();
        self.pairs.clear();
    }
}

// Partition each crowded cell once. Each body samples a small ring within
// its patch. Cross-patch samples advance each frame, so even a stationary
// mass of opponents cannot permanently hide the same actors. Small patches
// (a lone enemy, pickup or wall) are always included in full.
use super::{CellOccupant, FxHashMap};
pub(in crate::game_logic) type TrafficClass = (u32, u8, bool);

#[derive(Default)]
pub(in crate::game_logic) struct ContactPatches {
    cells: FxHashMap<(i32, i32), Option<Vec<Patch>>>,
    phase: usize,
}

impl ContactPatches {
    pub(in crate::game_logic) fn new(frame: u32) -> Self {
        Self { phase: (frame as usize).wrapping_mul(Patch::CAPACITY), ..Self::default() }
    }

    pub(in crate::game_logic) fn visit(
        &mut self, key: (i32,i32), rows: &[CellOccupant], id: u32,
        classify: impl Fn(u32) -> Option<TrafficClass>,
        mut visit: impl FnMut(&[CellOccupant]),
    ) {
        if rows.len() > 32
            && let Some(groups) = self.cells.entry(key).or_insert_with(|| Patch::split(rows, classify))
        {
            for group in groups.iter() { group.visit(id, self.phase, &mut visit); }
        } else {
            visit(rows);
        }
    }
}

struct Patch {
    rows: Vec<CellOccupant>,
}

impl Patch {
    const CAPACITY: usize = 8;

    fn split(rows: &[CellOccupant], classify: impl Fn(u32) -> Option<TrafficClass>) -> Option<Vec<Self>> {
        let mut patches: Vec<Self> = Vec::new();
        let mut slots = FxHashMap::default();
        for &row in rows {
            let class = if row.x.is_finite() && row.z.is_finite() && row.contact_radius.is_finite() {
                classify(row.id)
            } else {
                None
            };
            let side = if class.is_some_and(|c| c.2) { 8. } else { 20. };
            let key = (class, (row.x / side).floor() as i32, (row.z / side).floor() as i32);
            let i = *slots.entry(key).or_insert_with(|| {
                // Huge footprints or out-of-map actors can all occupy an
                // edge cell. Never let that turn into one patch per actor.
                if patches.len() == 64 { return 63; }
                patches.push(Self { rows: Vec::new() });
                patches.len() - 1
            });
            patches[i].rows.push(row);
        }
        let mut crowded = false;
        for patch in &mut patches {
            if patch.rows.len() > Self::CAPACITY {
                patch.rows.sort_unstable_by_key(|r| r.id);
                crowded = true;
            }
        }
        crowded.then_some(patches)
    }

    fn visit(&self, id: u32, phase: usize, mut visit: impl FnMut(&[CellOccupant])) {
        let rows = &self.rows;
        if rows.len() <= Self::CAPACITY {
            visit(rows);
            return;
        }
        let pos = rows.partition_point(|row| row.id < id);
        let own = rows.get(pos).is_some_and(|r| r.id == id);
        // An outside arrival samples across the patch instead of choosing
        // the first actor for every arrival from another formation.
        let center = if own { pos } else { (id.wrapping_mul(0x9e37_79b9) as usize).wrapping_add(phase) % rows.len() };
        let start = (center + rows.len() - Self::CAPACITY / 2) % rows.len();
        let count = Self::CAPACITY + usize::from(own);
        let first = count.min(rows.len() - start);
        visit(&rows[start..start + first]);
        if first < count { visit(&rows[..count - first]); }
    }
}

impl super::PartitionManager {
    #[inline]
    fn contact_module(&self, object: &crate::game_logic::Object) -> Option<&super::PartitionObject> {
        let module = self.object_cells.get(&object.id.0)?;
        module.matches(&object.display.visual_draw_identity_token).then_some(module)
    }

    #[inline]
    pub(in crate::game_logic) fn receiving_contact_object(
        &self,
        object: &crate::game_logic::Object,
    ) -> Option<PartitionContactObject> {
        let module = self.contact_module(object)?;
        Some(PartitionContactObject {
            id: object.id.0,
            actor: Arc::downgrade(&object.display.visual_draw_identity_token),
            module: Arc::downgrade(&module.identity),
        })
    }
    #[inline]
    pub(in crate::game_logic) fn contact_object_is_current(
        &self,
        contact: &PartitionContactObject,
        object: &crate::game_logic::Object,
    ) -> bool {
        contact.id == object.id.0
            && std::ptr::eq(
                contact.actor.as_ptr(),
                Arc::as_ptr(&object.display.visual_draw_identity_token),
            )
            && self.object_cells.get(&contact.id).is_some_and(|module| {
                std::ptr::eq(contact.module.as_ptr(), Arc::as_ptr(&module.identity))
            })
    }
    /// Original addPossibleCollisions walks our COI allocation order, then
    /// each cell's prepend list. Duplication across cells is removed only by
    /// the contact list's first-pair admission, without sorting either side.
    #[inline]
    pub(in crate::game_logic) fn for_each_neighbor_id_in_coi_order(
        &self,
        id: u32,
        mut visit: impl FnMut(u32),
    ) {
        self.visit_neighbor_cells(id, |rows| {
            for row in rows.iter().rev() {
                if row.id != id {
                    visit(row.id);
                }
            }
        });
    }

    /// Keep the source borrowed until an exact pair needs to survive the
    /// gather phase. Most walkers never produce a contact in a given tick.
    pub(in crate::game_logic) fn collect_reachable_contacts<'a>(
        &self,
        object: &crate::game_logic::Object,
        (center, radius): (glam::Vec3, f32),
        contacts: &mut ContactBatch,
        mut patches: Option<&mut ContactPatches>,
        classify: impl Fn(u32) -> Option<TrafficClass>,
        mut admit: impl FnMut(u32) -> Option<&'a crate::game_logic::Object>,
    ) {
        let id = object.id.0;
        let Some(module) = self.contact_module(object) else { return };
        // A peer can cover multiple cells. Cache only full IDs. A slot
        // collision just retries the existing ordered pair filter.
        let mut visited = [None; 16];
        let mut source = None;
        for &(x, z) in &module.cells {
            let Some(rows) = self.cell_slice(x, z).filter(|rows| rows.len() > 1) else {
                continue;
            };
            let mut accept = |row: &CellOccupant| {
                if row.id == id || visited[row.id as usize & 15].replace(row.id) == Some(row.id) {
                    return;
                }
                let Some(peer) = admit(row.id) else { return };
                if !contacts.seen.insert((id.min(row.id), id.max(row.id))) {
                    return;
                }
                let Some(second) = contacts.participant(self, peer) else {
                    return;
                };
                let Some(first) = source.or_else(|| contacts.participant(self, object)) else {
                    return;
                };
                source = Some(first);
                contacts.pairs.push((first, second));
            };
            if let Some(index) = patches.as_deref_mut() {
                index.visit((x, z), rows, id, &classify, |slice| {
                    self.visit_reachable::<true>(slice, center, radius, &mut accept)
                });
            } else {
                self.visit_reachable::<true>(rows, center, radius, &mut accept);
            }
        }
    }

    #[inline]
    fn visit_neighbor_cells(&self, id: u32, mut visit: impl FnMut(&[super::CellOccupant])) {
        let Some(module) = self.object_cells.get(&id) else {
            return;
        };
        for cell in &module.cells {
            if let Some(rows) = self
                .cell_slice(cell.0, cell.1)
                .filter(|rows| rows.len() > 1)
            {
                visit(rows);
            }
        }
    }

    pub(in crate::game_logic) fn neighbor_ids_in_coi_order(&self, id: u32) -> Vec<u32> {
        let mut ids = Vec::new();
        self.for_each_neighbor_id_in_coi_order(id, |other| ids.push(other));
        ids
    }
}

#[test]
fn dense_contacts_share_birth_handles_preserve_dispatch_order_and_expire_on_detach() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    let mut grid = super::PartitionManager::new();
    let actors = [1, 2, 3].map(|id| {
        let actor = Object::new(ThingTemplate::new("Tank"), ObjectId(id), Team::USA);
        grid.attach_receiving_identity_for_test(id, &actor.display.visual_draw_identity_token);
        grid.register_object_footprint(id, 40., 40., 7.);
        actor
    });
    let mut batch = ContactBatch::default();
    // A different birth with a recycled ID must not reserve pairs or
    // participants that would shadow the real source later in this batch.
    let foreign = Object::new(ThingTemplate::new("Tank"), ObjectId(1), Team::USA);
    grid.collect_reachable_contacts(
        &foreign,
        (glam::Vec3::new(40., 0., 40.), 7.),
        &mut batch,
        None,
        |_| None,
        |id| actors.iter().find(|a| a.id.0 == id),
    );
    assert!(batch.seen.is_empty() && batch.actors.is_empty());
    for actor in &actors {
        grid.collect_reachable_contacts(
            actor,
            (glam::Vec3::new(40., 0., 40.), 7.),
            &mut batch,
            None,
            |_| None,
            |id| actors.iter().find(|a| a.id.0 == id),
        );
    }
    assert_eq!(batch.actors.len(), 3);
    assert_eq!(
        batch
            .reversed()
            .map(|(a, b)| (a.id, b.id))
            .collect::<Vec<_>>(),
        [(2, 3), (1, 2), (1, 3)]
    );
    let old = &batch.actors[batch.index[&1] as usize];
    assert!(grid.contact_object_is_current(old, &actors[0]));
    grid.unregister_object(1);
    grid.attach_receiving_identity_for_test(1, &actors[0].display.visual_draw_identity_token);
    assert!(!grid.contact_object_is_current(old, &actors[0]));
    batch.clear();
    assert_eq!(batch.len(), 0);
    assert!(batch.actors.is_empty() && batch.seen.is_empty() && batch.index.is_empty());
}

#[test]
fn coincident_crowds_have_bounded_degree_and_keep_every_foreign_contact() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    for n in [1000u32, 1200, 2000] {
        let mut grid = super::PartitionManager::new();
        let actors: Vec<_> = (1..=n+2).map(|id| {
            let actor = Object::new(ThingTemplate::new("Walker"), ObjectId(id), Team::USA);
            grid.attach_receiving_identity_for_test(id, &actor.display.visual_draw_identity_token);
            grid.register_object_footprint(id, 60., 60., 3.);
            actor
        }).collect();
        let mut batch = ContactBatch::default();
        let mut patches = ContactPatches::default();
        let mut probes = 0;
        for actor in &actors[..n as usize] {
            grid.collect_reachable_contacts(
                actor, (glam::Vec3::new(60., 0., 60.), 3.), &mut batch, Some(&mut patches),
                |id| match id {
                    id if id <= n => Some((1, 0, true)),
                    id if id == n+1 => Some((2, 0, false)),
                    _ => None,
                },
                |id| {
                    probes += 1;
                    actors.get((id-1) as usize)
                },
            );
        }
        assert_eq!(probes, n * 10);
        assert_eq!(batch.len(), n as usize * 6);
        let mut degree = vec![0; actors.len()];
        for (a, b) in batch.reversed() {
            degree[a.id as usize - 1] += 1;
            degree[b.id as usize - 1] += 1;
        }
        assert!(degree[..n as usize].iter().all(|&d| d == 10));
        assert_eq!(degree[n as usize..], [n, n]);
    }
}

#[test]
fn compacting_a_moving_bucket_matches_individual_restamps_in_dirty_order() {
    let mut batched = super::PartitionManager::new();
    let mut single = super::PartitionManager::new();
    let births: Vec<_> = (0..96).map(|_| Arc::new(())).collect();
    let pose = |id: u32| {
        let mut shape = super::HostPartitionFootprint::small_circle(3.);
        if id % 4 == 0 {
            shape.major_radius = 42.;
            shape.minor_radius = 42.;
            shape.is_small = false;
        }
        (if id % 3 == 0 { -82. } else { 60. }, 63., shape)
    };
    let mut shroud = generals_sim::shroud::ShroudManager::new();
    shroud.init_shroud_grid_at_origin_with_cell_size([0., 0.], 160., 160., 40.).unwrap();
    for grid in [&mut batched, &mut single] {
        grid.configure_grid_from_shroud(&shroud);
        for (i, birth) in births.iter().enumerate() {
            let id = i as u32 + 1;
            grid.attach_receiving_identity_for_test(id, birth);
            if id < 85 { grid.register_object_footprint(id, 60., 60., 3.); }
            if id % 7 != 0 { grid.mark_receiving_object_dirty(id, birth, id % 5 != 0); }
        }
    }
    batched.refresh_moving_cells(pose);
    while let Some(work) = single.take_next_receiving_dirty() {
        let other = batched.take_next_receiving_dirty().unwrap();
        assert_eq!(work.object_id, other.object_id);
        if work.update_cells {
            let (x, z, shape) = pose(work.object_id);
            single.register_object_geometry(work.object_id, x, z, shape);
        }
    }
    assert!(!batched.has_receiving_dirty());
    assert_eq!(batched.captured_cell_id_rows(), single.captured_cell_id_rows());
    assert_eq!(batched.bounds_by_id, single.bounds_by_id);
    assert_eq!(batched.occupied_dense_cells, single.occupied_dense_cells);
}

#[test]
fn opposing_armies_and_trigger_piles_have_bounded_rotating_contacts() {
    let mut grid = super::PartitionManager::new();
    for id in 1..=3000 {
        grid.register_object_footprint(id, 60., 60., 3.);
    }
    let [x, z, ..] = grid.cell_box_for_xz(glam::Vec3::splat(60.), glam::Vec3::splat(60.));
    let rows = grid.cell_slice(x, z).unwrap();
    assert_eq!(rows.len(), 3000);
    let mut sampled = super::FxHashSet::default();
    for frame in 0..125 {
        let mut index = ContactPatches::new(frame);
        for id in 1..=if frame == 0 { 3000 } else { 1 } {
            let mut counts = [0; 3];
            index.visit((1, 1), rows, id,
                |n| (n <= 2000).then_some(((n - 1) / 1000, 0, true)),
                |slice| for row in slice {
                    if row.id != id {
                        counts[((row.id - 1) / 1000) as usize] += 1;
                        if id == 1 && (1001..=2000).contains(&row.id) {
                            sampled.insert(row.id);
                        }
                    }
                });
            assert_eq!(counts, [8; 3]);
        }
    }
    assert_eq!(sampled.len(), 1000);
}
