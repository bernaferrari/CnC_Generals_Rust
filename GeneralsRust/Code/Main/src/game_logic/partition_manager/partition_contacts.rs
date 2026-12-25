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

impl super::PartitionManager {
    #[inline]
    pub(in crate::game_logic) fn receiving_contact_object(
        &self,
        object: &crate::game_logic::Object,
    ) -> Option<PartitionContactObject> {
        let module = self.object_cells.get(&object.id.0)?;
        let token_ptr = Arc::as_ptr(&object.visual_draw_identity_token);
        if !module
            .birth
            .as_ref()
            .is_some_and(|birth| std::ptr::eq(birth.as_ptr(), token_ptr))
        {
            return None;
        }
        Some(PartitionContactObject {
            id: object.id.0,
            actor: Arc::downgrade(&object.visual_draw_identity_token),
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
                Arc::as_ptr(&object.visual_draw_identity_token),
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
        center: glam::Vec3,
        radius: f32,
        contacts: &mut ContactBatch,
        mut admit: impl FnMut(u32) -> Option<&'a crate::game_logic::Object>,
    ) {
        let id = object.id.0;
        let Some(module) = self.object_cells.get(&id) else {
            return;
        };
        let Some(birth) = &module.birth else { return };
        if !std::ptr::eq(
            birth.as_ptr(),
            Arc::as_ptr(&object.visual_draw_identity_token),
        ) {
            return;
        }
        // A peer can cover multiple cells. Cache only full IDs. A slot
        // collision just retries the existing ordered pair filter.
        let mut visited = [None; 16];
        let mut source = None;
        for &(x, z) in &module.cells {
            let Some(rows) = self.cell_slice(x, z).filter(|rows| rows.len() > 1) else {
                continue;
            };
            self.visit_reachable::<true>(rows, center, radius, &mut |row| {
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
                let first = *source.get_or_insert_with(|| {
                    contacts
                        .participant(self, object)
                        .expect("source birth checked above")
                });
                contacts.pairs.push((first, second));
            });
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
        grid.attach_receiving_identity_for_test(id, &actor.visual_draw_identity_token);
        grid.register_object_footprint(id, 40., 40., 7.);
        actor
    });
    let mut batch = ContactBatch::default();
    for actor in &actors {
        grid.collect_reachable_contacts(
            actor,
            glam::Vec3::new(40., 0., 40.),
            7.,
            &mut batch,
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
    grid.attach_receiving_identity_for_test(1, &actors[0].visual_draw_identity_token);
    assert!(!grid.contact_object_is_current(old, &actors[0]));
    batch.clear();
    assert_eq!(batch.len(), 0);
    assert!(batch.actors.is_empty() && batch.seen.is_empty() && batch.index.is_empty());
}
