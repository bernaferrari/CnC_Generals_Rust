//! Operation-local PartitionData lifetime handles for original contact gathering.
use std::sync::{Arc, Weak};
#[derive(Debug, Clone)]
pub(in crate::game_logic) struct PartitionContactObject {
    pub(in crate::game_logic) id: u32,
    actor: Weak<()>,
    module: Weak<()>,
}
#[derive(Debug)]
pub(in crate::game_logic) struct PartitionContact {
    pub(in crate::game_logic) first: PartitionContactObject,
    pub(in crate::game_logic) second: PartitionContactObject,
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
        self.for_each_neighbor_occupant_in_coi_order(id, |other, _| visit(other));
    }

    /// Same COI visitation with each neighbor's registration-stamped occupant
    /// inline, so broadphase consumers can pre-reject disjoint contact circles
    /// without chasing the object store.
    #[inline]
    pub(in crate::game_logic) fn for_each_neighbor_occupant_in_coi_order(
        &self,
        id: u32,
        mut visit: impl FnMut(u32, super::CellOccupant),
    ) {
        let Some(module) = self.object_cells.get(&id) else {
            return;
        };
        for cell in &module.cells {
            if let Some(occupants) = self.cell_slice(cell.0, cell.1) {
                if occupants.len() < 2 {
                    continue;
                }
                for occupant in occupants.iter().rev().copied() {
                    if occupant.id != id {
                        visit(occupant.id, occupant);
                    }
                }
            }
        }
    }
    pub(in crate::game_logic) fn neighbor_ids_in_coi_order(&self, id: u32) -> Vec<u32> {
        let mut ids = Vec::new();
        self.for_each_neighbor_id_in_coi_order(id, |other| ids.push(other));
        ids
    }
}
