//! Data-oriented contiguous hot-component tables indexed by the object
//! roster's stable dense storage slot.
//!
//! `HotSimComponents` is kept **live by O(1) write-through**: `HostObjectStore`
//! writes the row on `admit`, clears it on removal, and `sync_hot_slot(id)`
//! rewrites one row in place at documented mutation chokepoints (position,
//! health/damage, model-condition). Slots never move while their object lives
//! (the roster's dense `slots` only grow; removal frees the slot in place),
//! so write-through is always O(1) with zero full-roster scans and zero row
//! shifting.
//!
//! Row validity: a row is live iff `identities[slot].id != 0` — `ObjectId(0)`
//! is never a valid object. Consumers needing exact per-object values must
//! treat fields mutated outside the wired chokepoints as admission-time or
//! last-chokepoint state; fields whose only inputs are immutable template
//! statics (e.g. the particle-bone bits) are exact at all times.
//!
//! Layout contract: each hot struct is exactly 32 bytes (two per 64-byte
//! cache line), `#[repr(C)]`, plain data — no padding drift, no pointers.

use crate::game_logic::object::Object;
use crate::game_logic::KindOf;
use crate::game_logic::ObjectId;

/// Position/orientation/velocity/bounding-radius columns. 32 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HotTransform {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub vel: [f32; 3],
    pub bounding_radius: f32,
}

const _: [(); 32] = [(); std::mem::size_of::<HotTransform>()];

/// Identity/team/status/kind columns plus the active-frame module mask.
/// 32 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HotIdentityFlags {
    pub id: u32,
    pub team_idx: u16,
    /// `-1` when the object has no controlling player.
    pub owner_player_id: i16,
    pub alive_status_bits: u32,
    pub kind_bits: u32,
    /// 46-bit `scan_active_frame_object_mask` contribution of this object.
    pub active_frame_mask: u64,
    pub ai_state_tag: u8,
    pub pathfind_layer: u8,
    pub _pad: [u8; 6],
}

const _: [(); 32] = [(); std::mem::size_of::<HotIdentityFlags>()];

/// Health/vision/attack/targeting columns. 32 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HotCombat {
    pub hp: f32,
    pub max_hp: f32,
    pub vision_range: f32,
    pub attack_range: f32,
    pub target_id: u32,
    pub weapon_ready_frame: u32,
    pub selection_radius: f32,
    pub flags: u32,
}

const _: [(); 32] = [(); std::mem::size_of::<HotCombat>()];

pub mod alive_bits {
    pub const ALIVE: u32 = 1 << 0;
    pub const MOVING: u32 = 1 << 1;
    pub const ATTACKING: u32 = 1 << 2;
    pub const DISABLED: u32 = 1 << 3;
    pub const HELD: u32 = 1 << 4;
    pub const AIRBORNE: u32 = 1 << 5;
    pub const STEALTHED: u32 = 1 << 6;
    pub const IMMOBILE: u32 = 1 << 7;
    pub const CAN_ATTACK: u32 = 1 << 8;
    pub const IS_MOBILE: u32 = 1 << 9;
    pub const DESTROYED: u32 = 1 << 10;
    /// Template-static (exact at all times, immune to write-through timing):
    /// the template authors particle-system bones on the default model state.
    pub const PARTICLE_BONES_ALWAYS: u32 = 1 << 11;
    /// Template-static: the template authors particle-system bones only on
    /// non-default model-condition states. Both particle bits clear means the
    /// template can never produce bones (exact mirror of the negated
    /// `has_particle_sys_bones` template flag).
    pub const PARTICLE_BONES_CONDITIONAL: u32 = 1 << 12;
}

pub mod kind_bits {
    pub const INFANTRY: u32 = 1 << 0;
    pub const VEHICLE: u32 = 1 << 1;
    pub const AIRCRAFT: u32 = 1 << 2;
    pub const STRUCTURE: u32 = 1 << 3;
    pub const PROJECTILE: u32 = 1 << 4;
    pub const SHRUBBERY: u32 = 1 << 5;
    pub const SELECTABLE: u32 = 1 << 6;
    pub const CRATE: u32 = 1 << 7;
    pub const MINE: u32 = 1 << 8;
}

/// Contiguous hot columns indexed by the roster's stable dense storage slot.
/// Rows for free slots carry `identities[slot].id == 0`. Membership and
/// single-row mutations are written through in O(1); the tables never scan
/// the roster per tick.
#[derive(Debug, Default)]
pub struct HotSimComponents {
    pub transforms: Vec<HotTransform>,
    pub identities: Vec<HotIdentityFlags>,
    pub combats: Vec<HotCombat>,
    /// Monotonic write counter; consumers can detect re-syncs cheaply.
    pub generation: u64,
}

impl HotSimComponents {
    /// Number of live rows (rows with a nonzero object id).
    pub fn live_len(&self) -> usize {
        self.identities.iter().filter(|row| row.id != 0).count()
    }

    /// Slot-indexed row access for consumers scanning contiguous columns.
    #[inline]
    pub fn row_identity(&self, slot: usize) -> Option<&HotIdentityFlags> {
        let row = self.identities.get(slot)?;
        (row.id != 0).then_some(row)
    }

    #[inline]
    fn ensure_len(&mut self, slot: usize) {
        if slot >= self.identities.len() {
            self.transforms.resize(slot + 1, HotTransform::default());
            self.identities.resize(slot + 1, HotIdentityFlags::default());
            self.combats.resize(slot + 1, HotCombat::default());
        }
    }

    /// O(1) write-through of one object's row at its stable roster slot.
    pub fn write_row(&mut self, slot: usize, obj: &Object) {
        self.ensure_len(slot);
        self.transforms[slot] = hot_transform(obj);
        self.identities[slot] = hot_identity(obj);
        self.combats[slot] = hot_combat(obj);
        self.generation = self.generation.wrapping_add(1);
    }

    /// O(1) invalidation of a removed object's row.
    pub fn clear_row(&mut self, slot: usize) {
        if let Some(row) = self.identities.get_mut(slot) {
            *row = HotIdentityFlags::default();
        }
        if let Some(row) = self.transforms.get_mut(slot) {
            *row = HotTransform::default();
        }
        if let Some(row) = self.combats.get_mut(slot) {
            *row = HotCombat::default();
        }
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn clear(&mut self) {
        self.transforms.clear();
        self.identities.clear();
        self.combats.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    /// Full rebuild helper for tests and roster resets: writes every object at
    /// its own stable slot. `objects` yields `(slot, &Object)` pairs.
    pub fn rebuild_from_slots<'a>(&mut self, objects: impl Iterator<Item = (usize, &'a Object)>) {
        self.transforms.clear();
        self.identities.clear();
        self.combats.clear();
        for (slot, obj) in objects {
            self.ensure_len(slot);
            self.transforms[slot] = hot_transform(obj);
            self.identities[slot] = hot_identity(obj);
            self.combats[slot] = hot_combat(obj);
        }
        self.generation = self.generation.wrapping_add(1);
    }
}

fn hot_transform(obj: &Object) -> HotTransform {
    let pos = obj.get_position();
    let vel = obj.movement.velocity;
    HotTransform {
        pos: [pos.x, pos.y, pos.z],
        yaw: obj.get_orientation(),
        vel: [vel.x, vel.y, vel.z],
        bounding_radius: (*obj.geometry_info()).major_radius,
    }
}

fn hot_identity(obj: &Object) -> HotIdentityFlags {
    use crate::game_logic::object::AIState;
    let template = &obj.thing().template;
    let mut alive_status = 0u32;
    if obj.is_alive() {
        alive_status |= alive_bits::ALIVE;
    }
    if obj.status.destroyed {
        alive_status |= alive_bits::DESTROYED;
    }
    if obj.movement.velocity.length_squared() > 1e-6 || !obj.movement.path.is_empty() {
        alive_status |= alive_bits::MOVING;
    }
    if matches!(obj.ai_state(), AIState::Attacking) {
        alive_status |= alive_bits::ATTACKING;
    }
    if obj.is_disabled() {
        alive_status |= alive_bits::DISABLED;
    }
    if obj.is_kind_of(KindOf::Immobile) {
        alive_status |= alive_bits::IMMOBILE;
    } else {
        alive_status |= alive_bits::IS_MOBILE;
    }
    if obj.weapon.is_some() || obj.secondary_weapon.is_some() || obj.tertiary_weapon.is_some() {
        alive_status |= alive_bits::CAN_ATTACK;
    }
    // Bone lookup at runtime enumerates the template's authored DrawModules
    // independent of `receiving_object_definition`, so these bits mirror
    // exactly `has_particle_sys_bones` / `has_default_particle_sys_bones`:
    // both bits clear means the template can never produce bones.
    if template.has_particle_sys_bones {
        if template.has_default_particle_sys_bones {
            alive_status |= alive_bits::PARTICLE_BONES_ALWAYS;
        } else {
            alive_status |= alive_bits::PARTICLE_BONES_CONDITIONAL;
        }
    }
    let mut kind = 0u32;
    if obj.is_kind_of(KindOf::Infantry) {
        kind |= kind_bits::INFANTRY;
    }
    if obj.is_kind_of(KindOf::Vehicle) {
        kind |= kind_bits::VEHICLE;
    }
    if obj.is_kind_of(KindOf::Aircraft) || obj.object_type == crate::game_logic::ObjectType::Aircraft {
        kind |= kind_bits::AIRCRAFT;
    }
    if obj.is_kind_of(KindOf::Structure) {
        kind |= kind_bits::STRUCTURE;
    }
    if obj.is_kind_of(KindOf::Projectile) {
        kind |= kind_bits::PROJECTILE;
    }
    HotIdentityFlags {
        id: obj.id.0,
        team_idx: 0,
        owner_player_id: obj.owner_player_id.map(|p| p as i16).unwrap_or(-1),
        alive_status_bits: alive_status,
        kind_bits: kind,
        active_frame_mask: 0,
        ai_state_tag: obj.ai_state() as u8,
        pathfind_layer: obj.pathfind_layer,
        _pad: [0; 6],
    }
}

fn hot_combat(obj: &Object) -> HotCombat {
    HotCombat {
        hp: obj.active_body_ledger.health.current,
        max_hp: obj.active_body_ledger.health.maximum,
        vision_range: obj.vision_range,
        attack_range: obj
            .weapon
            .as_ref()
            .map(|w| w.range)
            .unwrap_or(0.0),
        target_id: obj.target.map(|t| t.0).unwrap_or(u32::MAX),
        weapon_ready_frame: 0,
        selection_radius: obj.selection_radius,
        flags: 0,
    }
}

#[cfg(test)]
#[path = "hot_components_tests.rs"]
mod tests;
