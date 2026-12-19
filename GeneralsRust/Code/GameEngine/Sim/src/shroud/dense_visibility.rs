//! Generation-stamped flat per-object visibility table for `ObjectID < 8192`.

use super::{MAX_PLAYER_COUNT, ObjectID, PlayerMask};
use crate::object::ObjectShroudStatus;

pub(super) const DENSE_OBJECT_VISIBILITY_LIMIT: usize = 8192;

#[inline]
fn encode_shroud_status(status: ObjectShroudStatus) -> u8 {
    (status as u8) + 1
}

#[inline]
fn decode_shroud_status(encoded: u8) -> Option<ObjectShroudStatus> {
    match encoded {
        1 => Some(ObjectShroudStatus::Invalid),
        2 => Some(ObjectShroudStatus::Clear),
        3 => Some(ObjectShroudStatus::PartialClear),
        4 => Some(ObjectShroudStatus::Fogged),
        5 => Some(ObjectShroudStatus::Shrouded),
        6 => Some(ObjectShroudStatus::InvalidButPreviousValid),
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub(super) struct DenseObjectVisibilitySlot {
    shroud_status: [u8; MAX_PLAYER_COUNT],
    pub(super) vis_gen: [u32; MAX_PLAYER_COUNT],
    pub(super) visible_mask: u16,
    pub(super) explored_mask: u16,
    ever_seen_mask: u16,
}

impl Default for DenseObjectVisibilitySlot {
    fn default() -> Self {
        Self {
            shroud_status: [0; MAX_PLAYER_COUNT],
            vis_gen: [0; MAX_PLAYER_COUNT],
            visible_mask: 0,
            explored_mask: 0,
            ever_seen_mask: 0,
        }
    }
}

/// Generation-stamped flat per-object visibility table for `ObjectID < 8192`.
/// Eliminates per-frame `FxHashMap`/`FxHashSet` hashing & clearing across all
/// players while keeping full per-instance isolation (zero process globals).
#[derive(Clone)]
pub(super) struct DenseObjectVisibility {
    pub(super) slots: Vec<DenseObjectVisibilitySlot>,
    pub(super) player_vis_gen: [u32; MAX_PLAYER_COUNT],
    pub(super) visible_counts: [usize; MAX_PLAYER_COUNT],
    pub(super) explored_counts: [usize; MAX_PLAYER_COUNT],
}

impl DenseObjectVisibility {
    pub(super) fn new() -> Self {
        Self {
            slots: Vec::new(),
            player_vis_gen: [1; MAX_PLAYER_COUNT],
            visible_counts: [0; MAX_PLAYER_COUNT],
            explored_counts: [0; MAX_PLAYER_COUNT],
        }
    }

    #[inline]
    fn slot_mut(&mut self, object_id: ObjectID) -> Option<&mut DenseObjectVisibilitySlot> {
        let idx = object_id as usize;
        if idx >= DENSE_OBJECT_VISIBILITY_LIMIT {
            return None;
        }
        if idx >= self.slots.len() {
            self.slots.resize(idx + 1, DenseObjectVisibilitySlot::default());
        }
        Some(&mut self.slots[idx])
    }

    #[inline]
    pub(super) fn clear_player_visibility(&mut self, player: usize) {
        let next = self.player_vis_gen[player].wrapping_add(1);
        if next == 0 {
            for slot in &mut self.slots {
                slot.vis_gen[player] = 0;
            }
            self.player_vis_gen[player] = 1;
        } else {
            self.player_vis_gen[player] = next;
        }
        self.visible_counts[player] = 0;
    }

    pub(super) fn clear_visible_and_explored(&mut self) {
        for player in 0..MAX_PLAYER_COUNT {
            self.clear_player_visibility(player);
            self.explored_counts[player] = 0;
        }
        for slot in &mut self.slots {
            slot.explored_mask = 0;
        }
    }

    pub(super) fn clear_all(&mut self) {
        self.slots.clear();
        self.player_vis_gen = [1; MAX_PLAYER_COUNT];
        self.visible_counts = [0; MAX_PLAYER_COUNT];
        self.explored_counts = [0; MAX_PLAYER_COUNT];
    }

    #[inline]
    pub(super) fn mark_visible(&mut self, player: usize, object_id: ObjectID) -> bool {
        let stamp = self.player_vis_gen[player];
        let Some(slot) = self.slot_mut(object_id) else {
            return false;
        };
        let bit = 1u16 << player;
        if slot.vis_gen[player] != stamp {
            slot.vis_gen[player] = stamp;
            slot.shroud_status[player] = 0;
            slot.visible_mask |= bit;
            self.visible_counts[player] += 1;
        } else if slot.visible_mask & bit == 0 {
            slot.visible_mask |= bit;
            self.visible_counts[player] += 1;
        }
        true
    }

    #[inline]
    pub(super) fn mark_explored(&mut self, player: usize, object_id: ObjectID) -> bool {
        let Some(slot) = self.slot_mut(object_id) else {
            return false;
        };
        let bit = 1u16 << player;
        if slot.explored_mask & bit == 0 {
            slot.explored_mask |= bit;
            self.explored_counts[player] += 1;
        }
        true
    }

    #[inline]
    pub(super) fn set_shroud_status(
        &mut self,
        player: usize,
        object_id: ObjectID,
        status: ObjectShroudStatus,
    ) -> bool {
        let stamp = self.player_vis_gen[player];
        let Some(slot) = self.slot_mut(object_id) else {
            return false;
        };
        if slot.vis_gen[player] != stamp {
            slot.vis_gen[player] = stamp;
            slot.visible_mask &= !(1u16 << player);
        }
        slot.shroud_status[player] = encode_shroud_status(status);
        true
    }

    #[inline]
    pub(super) fn set_vision_status(
        &mut self,
        player: usize,
        object_id: ObjectID,
        status: ObjectShroudStatus,
        mark_visible: bool,
        mark_explored: bool,
    ) -> bool {
        let idx = object_id as usize;
        if idx >= DENSE_OBJECT_VISIBILITY_LIMIT {
            return false;
        }
        if idx >= self.slots.len() {
            self.slots.resize(idx + 1, DenseObjectVisibilitySlot::default());
        }
        let stamp = self.player_vis_gen[player];
        let slot = &mut self.slots[idx];
        let bit = 1u16 << player;
        if slot.vis_gen[player] != stamp {
            slot.vis_gen[player] = stamp;
            if mark_visible {
                slot.visible_mask |= bit;
                self.visible_counts[player] += 1;
            } else {
                slot.visible_mask &= !bit;
            }
        } else if mark_visible && (slot.visible_mask & bit) == 0 {
            slot.visible_mask |= bit;
            self.visible_counts[player] += 1;
        }
        slot.shroud_status[player] = encode_shroud_status(status);
        if mark_explored && (slot.explored_mask & bit) == 0 {
            slot.explored_mask |= bit;
            self.explored_counts[player] += 1;
        }
        true
    }

    #[inline]
    pub(super) fn get_shroud_status(
        &self,
        player: usize,
        object_id: ObjectID,
    ) -> Option<ObjectShroudStatus> {
        let slot = self.slots.get(object_id as usize)?;
        (slot.vis_gen[player] == self.player_vis_gen[player])
            .then(|| decode_shroud_status(slot.shroud_status[player]))
            .flatten()
    }

    #[inline]
    pub(super) fn is_visible(&self, player: usize, object_id: ObjectID) -> bool {
        self.slots.get(object_id as usize).is_some_and(|slot| {
            slot.vis_gen[player] == self.player_vis_gen[player]
                && (slot.visible_mask & (1u16 << player)) != 0
        })
    }

    #[inline]
    pub(super) fn is_explored(&self, player: usize, object_id: ObjectID) -> bool {
        self.slots
            .get(object_id as usize)
            .is_some_and(|slot| (slot.explored_mask & (1u16 << player)) != 0)
    }

    #[inline]
    pub(super) fn ever_seen_mask(&self, object_id: ObjectID) -> PlayerMask {
        self.slots
            .get(object_id as usize)
            .map_or(0, |slot| slot.ever_seen_mask as PlayerMask)
    }

    #[inline]
    pub(super) fn set_ever_seen_mask(&mut self, object_id: ObjectID, seen: PlayerMask) -> bool {
        if seen == 0 {
            if (object_id as usize) < DENSE_OBJECT_VISIBILITY_LIMIT {
                if let Some(slot) = self.slots.get_mut(object_id as usize) {
                    slot.ever_seen_mask = 0;
                }
                return true;
            }
            return false;
        }
        let Some(slot) = self.slot_mut(object_id) else {
            return false;
        };
        slot.ever_seen_mask = seen as u16;
        true
    }

    pub(super) fn forget(&mut self, object_id: ObjectID) -> bool {
        let idx = object_id as usize;
        if idx >= DENSE_OBJECT_VISIBILITY_LIMIT {
            return false;
        }
        if let Some(slot) = self.slots.get_mut(idx) {
            for player in 0..MAX_PLAYER_COUNT {
                let bit = 1u16 << player;
                if slot.vis_gen[player] == self.player_vis_gen[player]
                    && (slot.visible_mask & bit) != 0
                {
                    self.visible_counts[player] = self.visible_counts[player].saturating_sub(1);
                }
                if (slot.explored_mask & bit) != 0 {
                    self.explored_counts[player] = self.explored_counts[player].saturating_sub(1);
                }
            }
            *slot = DenseObjectVisibilitySlot::default();
        }
        true
    }
}
