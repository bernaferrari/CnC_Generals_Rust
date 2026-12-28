//! The receiving simulation's authoritative ObjectID lookup and list order.
//!
//! C++ GameLogic::registerObject prepends to m_objList. The lookup table also
//! contains constructors before registration and is cleared before reset walks
//! the remaining list. Both paths borrow the same allocations here.

use crate::combat::laser_beam::LaserBeamLifetime;
use crate::combat::point_defense::PointDefenseState;
use crate::production::PendingSpecialPowerConstructionButton;
use super::PowerPlantRods;
use super::soa::{ObjectHotSnapshot, ObjectHotTable};
use generals_game_domain::ObjectId;
use rustc_hash::FxHashMap;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, OnceLock, Weak};

pub trait RosterEntry {
    /// Earliest target scan and common-attack team while quiescent.
    /// Zero keeps the ordinary per-object callback.
    fn resting_scan(&self) -> (u32, Option<u32>) { (0, None) }

    /// Pure per-object scheduling facts. Re-evaluated on the first query
    /// after a mutable loan. Never include the clock or another object's state.
    fn roster_activity(&self) -> u64 { 0 }

    /// XZ center and conservative body radius for area queries. Unknown
    /// bounds always reach the caller's exact geometry test.
    fn horizontal_circle(&self) -> Option<(glam::Vec2, f32)> { None }

    fn roster_identity(&self) -> ObjectIdentity<'_>;
}

/// One allocation lifetime, independent of its reusable numeric ObjectID.
pub struct ObjectIdentity<'a> {
    pub id: ObjectId,
    pub generation: u64,
    pub token: &'a Arc<()>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ConstructorLookupError {
    #[error("constructor lookup requires its live receiving world")]
    UnboundWorld,
    #[error("constructor lookup admission is occupied, invalid or terminal")]
    UnavailableId,
    #[error("constructor registration is terminal")]
    RetirementFailed,
    #[error("constructor receipt belongs to another world")]
    ForeignWorld,
    #[error("constructor lookup lifetime is absent")]
    MissingActor,
    #[error("constructor lookup lifetime changed")]
    ChangedActor,
    #[error("constructor lifetime already registered")]
    AlreadyRegistered,
}

/// Mine IDs admitted by one GenerateMinefieldBehavior, in placement order.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GeneratedMinefield {
    pub upgraded: bool,
    pub mines: Vec<ObjectId>,
}

/// The receiving cleanup missile's continuation between launch and impact.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CleanupStreamFlight {
    pub aim: glam::Vec3,
    pub travelled: f32,
    pub ignition_frame: u32,
    pub fuel_expires_frame: u32,
    pub shooter: ObjectId,
    pub player_id: u32,
}

impl CleanupStreamFlight {
    pub fn is_valid(self) -> bool {
        self.aim.is_finite()
            && self.travelled.is_finite()
            && self.travelled >= 0.0
            && self.ignition_frame <= self.fuel_expires_frame
    }
}

/// Direct array lookup limit for dense sequential `ObjectId(u32)` values.
/// Every normal match uses IDs well below 8192, turning `get`/`lookup`/`get_mut`
/// into a single array load with zero hashing; IDs >= 8192 fall back to `id_to_slot`.
const DENSE_ID_LIMIT: usize = 8192;

/// A block of object membership can be skipped as a unit. Constructor
/// lookup alone never schedules a callback. Registration is the commit point.
#[derive(Debug, Default)]
struct ActivityBlock {
    registered: u64,
    resting: u64,
    mixed: bool,
    touched: u64,
    union: u64,
    bounds_dirty: u64,
    changed_after_motion: u64,
}

impl ActivityBlock {
    #[inline]
    fn changed(&mut self, lanes: u64) {
        self.touched |= lanes;
        self.bounds_dirty |= lanes;
        self.changed_after_motion |= lanes;
    }
}

#[derive(Clone, Copy, Debug)]
struct Bounds {
    min: glam::Vec2,
    max: glam::Vec2,
}

impl Bounds {
    const EMPTY: Self = Self {
        min: glam::Vec2::splat(f32::INFINITY),
        max: glam::Vec2::splat(f32::NEG_INFINITY),
    };

    fn of(row: &impl RosterEntry) -> Self {
        if let Some((center, radius)) = row.horizontal_circle()
            && center.is_finite() && radius.is_finite() && radius >= 0.
        {
            // Round outward at world-coordinate precision: the exact test
            // subtracts centers before it compares the radii.
            let pad = (center.abs().max_element() + radius + 1.) * (4. * f32::EPSILON);
            return Self { min: center - (radius + pad), max: center + (radius + pad) };
        }
        Self { min: Self::EMPTY.max, max: Self::EMPTY.min }
    }

    fn overlaps(self, query: Self) -> bool {
        self.min.cmple(query.max).all() && self.max.cmpge(query.min).all()
    }
}

/// Derived lazily, separate from the hot scheduling masks. The same
/// mutable loan invalidates both, whichever is next queried first.
#[derive(Debug)]
struct BoundsPage {
    span: Bounds,
    rows: [Bounds; 64],
}

impl Default for BoundsPage {
    fn default() -> Self {
        Self { span: Bounds::EMPTY, rows: [Bounds::EMPTY; 64] }
    }
}

#[derive(Debug, Default)]
struct Activity {
    // Slots recycle, registration order does not. Keep only occupied pages
    // of the latter so even one wake in a huge army visits one page.
    awake: std::collections::BTreeMap<u64, AwakePage>,
    serials: Vec<u64>,
    blocks: Vec<ActivityBlock>,
    bounds: Vec<BoundsPage>,
    masks: Vec<u64>,
    scans: Vec<(u32, Option<u32>)>,
    watch: Watch,
}

/// One entry per sleeping registration. Common-target policy is resolved
/// once per team at dispatch, so a script can change it while a unit sleeps.
#[derive(Debug, Default)]
struct Watch(std::collections::BTreeMap<Option<u32>, std::collections::BTreeSet<(u32, usize)>>);

impl Watch {
    fn insert(&mut self, slot: usize, (frame, team): (u32, Option<u32>)) {
        self.0.entry(team).or_default().insert((frame, slot));
    }

    fn remove(&mut self, slot: usize, (frame, team): (u32, Option<u32>)) {
        let rows = self.0.get_mut(&team).expect("sleeping team");
        let removed = rows.remove(&(frame, slot));
        debug_assert!(removed);
        if rows.is_empty() {
            self.0.remove(&team);
        }
    }
}

#[derive(Debug)]
struct AwakePage {
    lanes: u64,
    slots: [usize; 64],
}

impl AwakePage {
    fn insert(pages: &mut std::collections::BTreeMap<u64, Self>, serial: u64, slot: usize) {
        let page = pages.entry(serial / 64).or_insert_with(|| Self { lanes: 0, slots: [0; 64] });
        let lane = serial as usize % 64;
        page.lanes |= 1 << lane;
        page.slots[lane] = slot;
    }

    fn remove(pages: &mut std::collections::BTreeMap<u64, Self>, serial: u64) {
        if let std::collections::btree_map::Entry::Occupied(mut entry) = pages.entry(serial / 64) {
            entry.get_mut().lanes &= !(1 << (serial % 64));
            if entry.get().lanes == 0 {
                entry.remove();
            }
        }
    }

    fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        let mut bits = self.lanes;
        std::iter::from_fn(move || {
            if bits == 0 { return None; }
            let lane = 63 - bits.leading_zeros() as usize;
            bits ^= 1 << lane;
            Some(self.slots[lane])
        })
    }
}

impl Activity {
    fn register(&mut self, slot: usize, serial: u64) {
        if slot >= self.serials.len() {
            self.serials.resize(slot + 1, 0);
        }
        self.serials[slot] = serial;
        AwakePage::insert(&mut self.awake, serial, slot);
        if slot >= self.masks.len() {
            self.masks.resize(slot + 1, 0);
            self.scans.resize(slot + 1, (0, None));
            self.blocks.resize_with(slot / 64 + 1, ActivityBlock::default);
        }
        let bit = 1 << (slot % 64);
        let block = &mut self.blocks[slot / 64];
        block.registered |= bit;
        block.resting &= !bit;
        block.changed(bit);
    }

    #[inline]
    fn touch(&mut self, slot: usize) {
        // Unfinished constructors can be loaned before registration.
        if let Some(block) = self.blocks.get_mut(slot / 64) {
            let bit = 1 << (slot % 64);
            if block.resting & bit != 0 {
                self.watch.remove(slot, self.scans[slot]);
                AwakePage::insert(&mut self.awake, self.serials[slot], slot);
                block.resting &= !bit;
            }
            block.changed(bit);
        }
    }

    fn wake_all(&mut self) {
        self.watch.0.clear();
        for (i, block) in self.blocks.iter_mut().enumerate() {
            while block.resting != 0 {
                let slot = i * 64 + block.resting.trailing_zeros() as usize;
                block.resting &= block.resting - 1;
                AwakePage::insert(&mut self.awake, self.serials[slot], slot);
            }
        }
    }

    fn touch_all(&mut self) {
        self.wake_all();
        for block in &mut self.blocks {
            block.changed(block.registered);
            block.resting = 0;
        }
    }

    fn retire(&mut self, slot: usize) {
        if let Some(block) = self.blocks.get_mut(slot / 64) {
            let bit = 1 << (slot % 64);
            AwakePage::remove(&mut self.awake, self.serials[slot]);
            if block.resting & bit != 0 {
                self.watch.remove(slot, self.scans[slot]);
            }
            block.registered &= !bit;
            block.resting &= !bit;
            block.changed(bit);
            if let Some(mask) = self.masks.get_mut(slot) {
                *mask = 0;
            }
        }
    }

    #[inline]
    fn possible(&self, slot: usize, wanted: u64) -> bool {
        self.masks[slot] & wanted != 0
            || self.blocks[slot / 64].touched & (1 << (slot % 64)) != 0
    }
}

/// A match usually scans the same roster dozens of times between changes.
/// Keep keys and slot indices contiguous so each pass reads just what it uses.
#[derive(Debug)]
struct RegistrationOrder {
    ids: Vec<ObjectId>,
    slots: Vec<usize>,
}

impl RegistrationOrder {
    fn collect_from(rows: &BTreeMap<Reverse<u64>, (ObjectId, usize)>) -> Self {
        let (ids, slots) = rows.values().copied().unzip();
        Self { ids, slots }
    }
}

/// Stable per-match allocations with separate ID lookup and ordered visitation.
#[derive(Debug)]
pub struct ObjectRoster<T> {
    // Dense slot storage so ordered scans (`registered`, `for_each_registered_mut`)
    // index directly into `slots` with zero hash lookups while keeping stable Box<T>
    // addresses and O(1) ID lookup via `dense_id_to_slot` / `id_to_slot`.
    slots: Vec<Option<(ObjectId, Box<T>)>>,
    hot: ObjectHotTable,
    activity: Activity,
    // Simulation iterates in C++ registration order. Presentation has a
    // different stable order, updated only on membership changes.
    by_id: BTreeMap<ObjectId, (usize, u64)>,
    registration_serial: u64,
    free_slots: Vec<usize>,
    /// `slot + 1` indexed by `id.0 as usize` for `id.0 < DENSE_ID_LIMIT`; `0` = absent.
    dense_id_to_slot: Vec<u32>,
    id_to_slot: FxHashMap<ObjectId, usize>,
    pilot_find_vehicle: FxHashMap<ObjectId, super::core::PilotFindVehicleState>,
    angry_mob_flights: FxHashMap<ObjectId, crate::angry_mob::AngryMobProjectileFlight>,
    cleanup_stream_flights: FxHashMap<ObjectId, CleanupStreamFlight>,
    neutron_missile_flights: FxHashMap<ObjectId, crate::combat::neutron_missile::NeutronMissileFlight>,
    special_power_construction_buttons: FxHashMap<ObjectId, PendingSpecialPowerConstructionButton>,
    generated_minefields: FxHashMap<ObjectId, GeneratedMinefield>,
    power_plant_rods: FxHashMap<ObjectId, PowerPlantRods>,
    airfield_pending_helipad_exits: FxHashMap<ObjectId, ObjectId>,
    // New sparse components belong below this line; keep each lifetime-owned
    // migration in its own conflict-reduced block.
    proximity_updates: FxHashMap<ObjectId, super::proximity_updates::ObjectProximityUpdates>,
    point_defense_states: FxHashMap<ObjectId, Vec<PointDefenseState>>,
    laser_beams: FxHashMap<ObjectId, LaserBeamLifetime>,
    // Newest first, even when a casualty's slot or ID is reused. A wave
    // of births or deaths updates two logarithmic indexes without shifting
    // the entire roster. The first scan rebuilds the dense traversal order.
    registrations: BTreeMap<Reverse<u64>, (ObjectId, usize)>,
    registration_order: OnceLock<RegistrationOrder>,
    /// Reused across ordered mutable scans while list membership is stable.
    registration_positions: Option<FxHashMap<ObjectId, usize>>,
    // Test instrumentation for passes that must avoid mutable Object loans.
    #[cfg(any(test, feature = "test-object-roster"))]
    mutation_count: u64,
    // Namespace is a weak loan of the EXISTING GameLogic identity. Raw standalone
    // stores remain usable for registered fixtures, but cannot admit constructors.
    constructor_world: Weak<()>,
    // A failed destructor cannot put its Object back into the live lookup.
    // Retain the exact owned value for diagnostics until this session is
    // discarded with its native owner. Clearing a live roster is not an
    // acknowledgement that failed native resource cleanup succeeded.
    failed_retirement: Option<FailedObjectRetirement<T>>,
    // C++ reset clears m_objVector before destroying the still-linked Object
    // list. Keep canonical storage/ordered visitation available to the owner,
    // while ordinary ID lookup observes the cleared vector during that phase.
    ordinary_lookup_hidden_ids: Option<HashSet<ObjectId>>,
    // Conflict-reduced sparse migration fields are appended at the end of the
    // struct so independent roster slices do not overlap the core bookkeeping above.
    construction_audio_loops: FxHashMap<ObjectId, String>,
}

#[derive(Debug)]
struct FailedObjectRetirement<T> {
    object: Box<T>,
    reason: String,
}

impl<T> Default for ObjectRoster<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            hot: ObjectHotTable::default(),
            activity: Activity::default(),
            by_id: BTreeMap::new(),
            registration_serial: 0,
            free_slots: Vec::new(),
            dense_id_to_slot: Vec::new(),
            id_to_slot: FxHashMap::default(),
            pilot_find_vehicle: FxHashMap::default(),
            angry_mob_flights: FxHashMap::default(),
            cleanup_stream_flights: FxHashMap::default(),
            neutron_missile_flights: FxHashMap::default(),
            special_power_construction_buttons: FxHashMap::default(),
            generated_minefields: FxHashMap::default(),
            power_plant_rods: FxHashMap::default(),
            airfield_pending_helipad_exits: FxHashMap::default(),
            proximity_updates: FxHashMap::default(),
            point_defense_states: FxHashMap::default(),
            laser_beams: FxHashMap::default(),
            registrations: BTreeMap::new(),
            registration_order: OnceLock::new(),
            registration_positions: None,
            #[cfg(any(test, feature = "test-object-roster"))]
            mutation_count: 0,
            constructor_world: Weak::new(),
            failed_retirement: None,
            ordinary_lookup_hidden_ids: None,
            construction_audio_loops: FxHashMap::default(),
        }
    }
}

/// Immutable proof of one lookup-visible, not-yet-registered lifetime.
/// Both tokens already exist on GameLogic/Object. No additional shared owner,
/// mutable publication slot or synchronization is introduced.
#[derive(Debug)]
pub struct ConstructorLookupReceipt {
    id: ObjectId,
    generation: u64,
    world: Weak<()>,
    actor: Weak<()>,
}

impl<T: RosterEntry> ObjectRoster<T> {
    #[inline]
    fn mark_objects_mutably_accessed(&mut self) {
        #[cfg(any(test, feature = "test-object-roster"))]
        {
            self.mutation_count = self.mutation_count.wrapping_add(1);
        }
    }

    pub fn new() -> Self {
        Self::default()
    }

    pub fn new_for_world(world: &Arc<()>) -> Self {
        Self {
            constructor_world: Arc::downgrade(world),
            ..Self::default()
        }
    }

    #[inline]
    fn slot_for_id(&self, id: &ObjectId) -> Option<usize> {
        let raw = id.0 as usize;
        if raw < self.dense_id_to_slot.len() {
            let entry = self.dense_id_to_slot[raw];
            if entry != 0 {
                return Some((entry - 1) as usize);
            }
            return None;
        }
        if raw < DENSE_ID_LIMIT {
            return None;
        }
        self.id_to_slot.get(id).copied()
    }

    #[inline]
    fn record_id_slot(&mut self, id: ObjectId, slot: usize) {
        self.id_to_slot.insert(id, slot);
        let raw = id.0 as usize;
        if raw < DENSE_ID_LIMIT {
            if raw >= self.dense_id_to_slot.len() {
                self.dense_id_to_slot.resize(raw + 1, 0);
            }
            self.dense_id_to_slot[raw] = (slot + 1) as u32;
        }
    }

    #[inline]
    fn clear_id_slot(&mut self, id: &ObjectId) -> Option<usize> {
        let slot = self.id_to_slot.remove(id)?;
        let raw = id.0 as usize;
        if raw < self.dense_id_to_slot.len() {
            self.dense_id_to_slot[raw] = 0;
        }
        Some(slot)
    }

    fn alloc_slot(&mut self, id: ObjectId, object: Box<T>) -> usize {
        let slot = if let Some(slot) = self.free_slots.pop() {
            self.slots[slot] = Some((id, object));
            slot
        } else {
            let slot = self.slots.len();
            self.slots.push(Some((id, object)));
            slot
        };
        self.hot.sync_slot(slot, id, ObjectHotSnapshot::default());
        slot
    }

    /// Read-only access to the contiguous SoA hot component table indexed by roster slot.
    #[inline]
    pub fn hot(&self) -> &ObjectHotTable {
        &self.hot
    }

    /// Publish a hot component snapshot for a live object ID.
    ///
    /// Returns `false` if `id` is not currently present in the roster.
    #[inline]
    pub fn sync_hot_state(&mut self, id: ObjectId, snap: ObjectHotSnapshot) -> bool {
        let Some(slot) = self.slot_for_id(&id) else {
            return false;
        };
        self.hot.sync_slot(slot, id, snap);
        true
    }

    /// Stable owner storage access. Unlike `lookup`, this intentionally
    /// ignores reset's ordinary-ID-lookup mask so internal Object lifecycle
    /// callbacks can keep operating on the linked teardown roster.
    #[inline]
    pub fn get(&self, id: &ObjectId) -> Option<&T> {
        let slot = self.slot_for_id(id)?;
        self.slots[slot].as_ref().map(|(_, object)| object.as_ref())
    }

    /// Random access to the linked Object list, including during lookup reset.
    #[inline]
    pub fn get_registered(&self, id: &ObjectId) -> Option<&T> {
        let object = self.get(id)?;
        if self.has_unregistered_lookup() && !self.by_id.contains_key(id) {
            return None;
        }
        Some(object)
    }

    #[inline]
    pub fn lookup(&self, id: &ObjectId) -> Option<&T> {
        if let Some(hidden) = self.ordinary_lookup_hidden_ids.as_ref()
            && hidden.contains(id)
        {
            return None;
        }
        self.get(id)
    }

    #[inline]
    pub fn contains_key(&self, id: &ObjectId) -> bool {
        self.slot_for_id(id).is_some()
    }

    pub fn suspend_ordinary_lookup_for_reset(&mut self) {
        self.mark_objects_mutably_accessed();
        self.ordinary_lookup_hidden_ids = Some(self.registered_keys().copied().collect());
    }

    #[inline]
    pub fn registered(
        &self,
    ) -> impl DoubleEndedIterator<Item = (&ObjectId, &T)> + ExactSizeIterator {
        self.scan_order().slots.iter().map(|&slot| {
            let Some((id, object)) = self.slots[slot].as_ref() else {
                panic!("registered Object missing from lookup");
            };
            (id, object.as_ref())
        })
    }

    #[inline]
    pub fn registered_values(&self) -> impl DoubleEndedIterator<Item = &T> + ExactSizeIterator {
        self.registered().map(|(_, object)| object)
    }

    pub fn registered_keys(
        &self,
    ) -> impl DoubleEndedIterator<Item = &ObjectId> + ExactSizeIterator {
        self.ordered_ids().iter()
    }

    pub fn registered_len(&self) -> usize {
        self.registrations.len()
    }
    pub fn registered_is_empty(&self) -> bool {
        self.registrations.is_empty()
    }

    pub fn registered_values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.registered_mut().map(|(_, object)| object)
    }

    /// Visit registered Objects in linked-list order with one mutable loan at a time.
    #[inline]
    pub fn for_each_registered_mut(&mut self, mut visit: impl FnMut(&mut T)) {
        self.for_each_registered_entry_mut(|_, object| visit(object));
    }

    #[inline]
    pub fn for_each_registered_entry_mut(&mut self, mut visit: impl FnMut(ObjectId, &mut T)) {
        self.mark_objects_mutably_accessed();
        self.activity.touch_all();
        let order = self.registration_order.get_or_init(|| RegistrationOrder::collect_from(&self.registrations));
        for &slot in &order.slots {
            let Some((id, object)) = self.slots[slot].as_mut() else {
                panic!("registered Object exists");
            };
            visit(*id, object.as_mut());
        }
    }

    /// At a completed step, only reconsider active rows. A mutable loan,
    /// removal or replacement always invalidates the previous rest decision.
    pub fn settle(&mut self, mut can_rest: impl FnMut(&T) -> bool, same: impl Fn(&T, &T) -> bool) {
        if self.activity.awake.is_empty() {
            return;
        }
        for (i, block) in self.activity.blocks.iter_mut().enumerate() {
            let mut active = block.registered & !block.resting;
            while active != 0 {
                let lane = active.trailing_zeros() as usize;
                active &= active - 1;
                let (_, object) = self.slots[i * 64 + lane].as_ref().expect("registered row");
                if can_rest(object) {
                    // Remove/wake only takes subsets, so a uniform block
                    // stays uniform until another lane joins it.
                    if block.resting == 0 {
                        block.mixed = false;
                    } else if !block.mixed {
                        let first = i * 64 + block.resting.trailing_zeros() as usize;
                        block.mixed = !self.slots[first].as_ref().is_some_and(|(_, other)| same(other.as_ref(), object));
                    }
                    let slot = i * 64 + lane;
                    let scan = object.resting_scan();
                    self.activity.scans[slot] = scan;
                    self.activity.watch.insert(slot, scan);
                    block.resting |= 1 << lane;
                    AwakePage::remove(&mut self.activity.awake, self.activity.serials[i * 64 + lane]);
                }
            }
        }
    }

    #[inline]
    pub fn is_resting(&self, id: &ObjectId) -> bool {
        self.slot_for_id(id).is_some_and(|slot| {
            self.activity
                .blocks
                .get(slot / 64)
                .is_some_and(|b| b.resting & (1 << (slot % 64)) != 0)
        })
    }

    /// Schedule-only changes (e.g. the next target scan deadline) cannot
    /// change a body's rest state or its presentation. Keep the mutable
    /// access bounded so it cannot overlap a gameplay callback.
    pub fn update_clock(&mut self, id: &ObjectId, update: impl FnOnce(&mut T)) {
        self.mark_objects_mutably_accessed();
        if let Some(slot) = self.slot_for_id(id) {
            if let Some(block) = self.activity.blocks.get_mut(slot / 64) {
                block.changed(1 << (slot % 64));
            }
            if let Some((_, obj)) = self.slots[slot].as_mut() {
                update(obj);
                let scan = obj.resting_scan();
                let old = self.activity.scans[slot];
                if scan != old && self.activity.blocks[slot / 64].resting & (1 << (slot % 64)) != 0 {
                    self.activity.watch.remove(slot, old);
                    self.activity.watch.insert(slot, scan);
                }
                self.activity.scans[slot] = scan;
            }
        }
    }

    pub fn wake_all(&mut self) {
        self.activity.wake_all();
    }

    /// Order-independent queries over the equivalence relation supplied to
    /// settle. Each live row contributes once. Active rows are always distinct.
    pub fn census(&self) -> impl Iterator<Item = (&T, u32)> {
        self.activity
            .blocks
            .iter()
            .enumerate()
            .flat_map(move |(i, block)| {
                let mut group = if block.mixed { 0 } else { block.resting };
                let mut singles = block.registered & !group;
                std::iter::from_fn(move || {
                    let (lane, count) = if group != 0 {
                        let bits = std::mem::take(&mut group);
                        (bits.trailing_zeros(), bits.count_ones())
                    } else if singles != 0 {
                        let lane = singles.trailing_zeros();
                        singles &= singles - 1;
                        (lane, 1)
                    } else {
                        return None;
                    };
                    let (_, row) = self.slots[64 * i + lane as usize]
                        .as_ref()
                        .expect("registered row");
                    Some((row.as_ref(), count))
                })
            })
    }

    /// Only valid while the corresponding rest bit is set. Every ordinary
    /// mutable loan clears the bit before exposing the object.
    #[inline]
    pub fn resting_scan(&self, id: ObjectId) -> Option<(u32, Option<u32>)> {
        let slot = self.slot_for_id(&id)?;
        let block = self.activity.blocks.get(slot / 64)?;
        (block.resting & (1 << (slot % 64)) != 0).then(|| self.activity.scans[slot])
    }

    /// Append only due or common-target sentries to an active subset,
    /// restoring the same newest-first order as registered_keys.
    pub fn append_due_sentries(
        &self,
        frame: u32,
        ids: &mut Vec<ObjectId>,
        mut common: impl FnMut(ObjectId) -> bool,
    ) {
        let before = ids.len();
        let id = |slot: usize| self.slots[slot].as_ref().expect("sleeping registration").0;
        for (team, rows) in &self.activity.watch.0 {
            let shared = team.is_some() && rows.last().is_some_and(|&(due, slot)| {
                due > frame && common(id(slot))
            });
            let until = if shared { u32::MAX } else { frame };
            ids.extend(rows.range(..=(until, usize::MAX)).map(|&(_, slot)| id(slot)));
        }
        if ids.len() != before {
            ids.sort_unstable_by_key(|id| std::cmp::Reverse(self.registration_rank(id)));
        }
    }

    pub fn registration_rank(&self, id: &ObjectId) -> u64 {
        self.slot_for_id(id).map_or(0, |slot| self.activity.serials[slot])
    }

    /// Number of active registrations, without touching any object payload.
    pub fn awake_count(&self) -> usize {
        self.activity.blocks.iter().map(|block| {
            (block.registered & !block.resting).count_ones() as usize
        }).sum()
    }

    pub fn has_resting(&self) -> bool {
        self.activity.blocks.iter().any(|block| block.resting != 0)
    }

    pub fn awake(&self) -> impl Iterator<Item = (&ObjectId, &T)> {
        self.activity.awake.values().rev().flat_map(AwakePage::slots).map(|slot| {
            let (id, obj) = self.slots[slot].as_ref().expect("registered row");
            (id, obj.as_ref())
        })
    }

    pub fn for_each_awake_mut(&mut self, mut visit: impl FnMut(ObjectId, &mut T)) {
        self.for_each_awake_mut_if(|_, _| Some(()), |id, obj, ()| visit(id, obj));
    }

    /// Prepare work from a shared borrow in registration order. Only rows
    /// selected for a mutable visit need their activity mask recomputed.
    pub fn for_each_awake_mut_if<D>(
        &mut self,
        mut prepare: impl FnMut(ObjectId, &T) -> Option<D>,
        mut visit: impl FnMut(ObjectId, &mut T, D),
    ) {
        self.mark_objects_mutably_accessed();
        for slot in self.activity.awake.values().rev().flat_map(AwakePage::slots) {
            let (id, obj) = self.slots[slot].as_mut().expect("registered row");
            let Some(work) = prepare(*id, obj.as_ref()) else {
                continue;
            };
            self.activity.blocks[slot / 64].changed(1 << (slot % 64));
            visit(*id, obj.as_mut(), work);
        }
    }

    /// Only read object data for slots written since the previous query.
    /// Reducing the small mask array also handles bits losing their last owner.
    pub fn active_mask(&mut self) -> u64 {
        let mut union = 0;
        for (i, block) in self.activity.blocks.iter_mut().enumerate() {
            if block.touched != 0 {
                let start = i * 64;
                let mut todo = block.touched & block.registered;
                while todo != 0 {
                    let slot = start + todo.trailing_zeros() as usize;
                    todo &= todo - 1;
                    let (_, obj) = self.slots[slot].as_ref().expect("registered activity row");
                    self.activity.masks[slot] = obj.roster_activity();
                }
                block.union = self.activity.masks[start..].iter().take(64).fold(0, |a, b| a | b);
                block.touched = 0;
            }
            union |= block.union;
        }
        union
    }

    /// Establish the endpoint used to measure this frame's maximum travel.
    /// Later callbacks can move a body again, outside that measured reach.
    pub fn checkpoint_motion(&mut self) {
        for block in &mut self.activity.blocks {
            block.changed_after_motion = 0;
        }
    }

    /// Conservative horizontal intersections in registration order, including
    /// objects between a position change and partition maintenance. The query
    /// never wakes a resting row or changes the frame's activity census.
    /// With a swept query, also admit rows changed after the caller measured
    /// its travel bound. Dirty scheduling or geometry refreshes must not
    /// erase this independent history.
    pub fn horizontal_candidates(
        &mut self, center: glam::Vec2, radius: f32, travel: Option<f32>,
    ) -> Vec<ObjectId> {
        let radius = radius + travel.unwrap_or_default();
        if !center.is_finite() || !radius.is_finite() || radius < 0. {
            return self.ordered_ids().to_vec();
        }
        let query = Bounds { min: center - radius, max: center + radius };
        let activity = &mut self.activity;
        activity.bounds.resize_with(activity.blocks.len(), BoundsPage::default);
        let mut matches = Vec::new();
        for (index, block) in activity.blocks.iter_mut().enumerate() {
            if block.registered == 0 {
                continue;
            }
            let start = index * 64;
            let page = &mut activity.bounds[index];
            if block.bounds_dirty != 0 {
                let mut changed = block.bounds_dirty;
                while changed != 0 {
                    let lane = changed.trailing_zeros() as usize;
                    changed &= changed - 1;
                    page.rows[lane] = if block.registered & (1 << lane) == 0 {
                        Bounds::EMPTY
                    } else {
                        let (_, row) = self.slots[start + lane].as_ref().expect("registered body");
                        Bounds::of(row.as_ref())
                    };
                }
                page.span = page.rows.iter().fold(Bounds::EMPTY, |span, row| Bounds {
                    min: span.min.min(row.min),
                    max: span.max.max(row.max),
                });
                block.bounds_dirty = 0;
            }
            let changed = if travel.is_some() { block.changed_after_motion } else { 0 };
            let mut lanes = if page.span.overlaps(query) {
                block.registered
            } else {
                block.registered & changed
            };
            while lanes != 0 {
                let lane = lanes.trailing_zeros() as usize;
                lanes &= lanes - 1;
                if changed & (1 << lane) != 0 || page.rows[lane].overlaps(query) {
                    let slot = start + lane;
                    let (id, _) = self.slots[slot].as_ref().expect("registered body");
                    matches.push((Reverse(activity.serials[slot]), *id));
                }
            }
        }
        matches.sort_unstable_by_key(|&(rank, _)| rank);
        matches.into_iter().map(|(_, id)| id).collect()
    }

    /// Unknown rows are always visited, including changes within this tick.
    pub fn candidates(&self, wanted: u64) -> impl Iterator<Item = (&ObjectId, &T)> {
        self.scan_order().slots.iter().filter_map(move |&slot| {
            if wanted != 0 && !self.activity.possible(slot, wanted) {
                return None;
            }
            let (id, obj) = self.slots[slot].as_ref()?;
            Some((id, obj.as_ref()))
        })
    }

    /// The serial lets small overlays recover newest-first registration
    /// order without sorting or indexing the entire draw roster every tick.
    pub fn in_id_order(&self) -> impl ExactSizeIterator<Item = (u64, &T)> {
        self.by_id.values().map(|&(slot, serial)| {
            (serial, self.slots[slot].as_ref().expect("registered presentation row").1.as_ref())
        })
    }

    #[inline]
    fn scan_order(&self) -> &RegistrationOrder {
        self.registration_order.get_or_init(|| RegistrationOrder::collect_from(&self.registrations))
    }

    /// IDs in C++ `getFirstObject` / `getNextObject` order.
    pub fn ordered_ids(&self) -> &[ObjectId] {
        &self.scan_order().ids
    }

    /// Internal storage operation; callers must validate the new lifetime first.
    pub fn admit(&mut self, id: ObjectId, object: T) {
        assert!(
            !self.id_to_slot.contains_key(&id),
            "new Object admission cannot replace a live lifetime"
        );
        self.mark_objects_mutably_accessed();
        if let Some(hidden) = self.ordinary_lookup_hidden_ids.as_mut() {
            hidden.remove(&id);
        }
        let slot = self.alloc_slot(id, Box::new(object));
        self.record_id_slot(id, slot);
        self.prepend_registered(id, slot);
    }

    /// Fixture-only permissive insertion; production births use checked admission.
    /// Restoration commits only validated, already registered lifetimes in place.
    #[cfg(any(test, feature = "test-object-roster"))]
    pub fn insert(&mut self, id: ObjectId, object: T) -> Option<T> {
        self.mark_objects_mutably_accessed();
        self.pilot_find_vehicle.remove(&id);
        self.angry_mob_flights.remove(&id);
        self.cleanup_stream_flights.remove(&id);
        self.neutron_missile_flights.remove(&id);
        self.special_power_construction_buttons.remove(&id);
        self.generated_minefields.remove(&id);
        self.power_plant_rods.remove(&id);
        self.airfield_pending_helipad_exits.remove(&id);
        self.construction_audio_loops.remove(&id);
        self.proximity_updates.remove(&id);
        self.point_defense_states.remove(&id);
        self.laser_beams.remove(&id);
        if let Some(slot) = self.slot_for_id(&id) {
            self.activity.touch(slot);
            let previous = self.slots[slot].replace((id, Box::new(object)));
            self.hot.remove_slot(slot);
            self.hot.sync_slot(slot, id, ObjectHotSnapshot::default());
            previous.map(|(_, obj)| *obj)
        } else {
            let slot = self.alloc_slot(id, Box::new(object));
            self.record_id_slot(id, slot);
            self.prepend_registered(id, slot);
            None
        }
    }

    fn prepend_registered(&mut self, id: ObjectId, slot: usize) {
        self.activity.register(slot, self.registration_serial + 1);
        self.registration_serial += 1;
        self.by_id.insert(id, (slot, self.registration_serial));
        self.registrations.insert(Reverse(self.registration_serial), (id, slot));
        self.registration_order.take();
        self.registration_positions = None;
    }

    #[cfg(any(test, feature = "test-object-roster"))]
    pub fn remove(&mut self, id: &ObjectId) -> Option<T> {
        self.remove_owned(id).map(|object| *object)
    }

    pub fn remove_owned(&mut self, id: &ObjectId) -> Option<Box<T>> {
        let slot = self.clear_id_slot(id)?;
        let (_, object) = self.slots[slot].take()?;
        self.free_slots.push(slot);
        self.hot.remove_slot(slot);
        self.pilot_find_vehicle.remove(id);
        self.angry_mob_flights.remove(id);
        self.cleanup_stream_flights.remove(id);
        self.neutron_missile_flights.remove(id);
        self.special_power_construction_buttons.remove(id);
        self.generated_minefields.remove(id);
        self.power_plant_rods.remove(id);
        self.airfield_pending_helipad_exits.remove(id);
        self.construction_audio_loops.remove(id);
        self.proximity_updates.remove(id);
        self.point_defense_states.remove(id);
        self.laser_beams.remove(id);
        self.mark_objects_mutably_accessed();
        if let Some((_, serial)) = self.by_id.remove(id) {
            self.activity.retire(slot);
            self.registrations.remove(&Reverse(serial));
            self.registration_order.take();
            self.registration_positions = None;
        }
        Some(object)
    }

    pub fn clear(&mut self) {
        self.mark_objects_mutably_accessed();
        self.slots.clear();
        self.activity = Activity::default();
        self.by_id.clear();
        self.registration_serial = 0;
        self.hot.clear();
        self.free_slots.clear();
        self.dense_id_to_slot.clear();
        self.id_to_slot.clear();
        self.pilot_find_vehicle.clear();
        self.angry_mob_flights.clear();
        self.cleanup_stream_flights.clear();
        self.neutron_missile_flights.clear();
        self.special_power_construction_buttons.clear();
        self.generated_minefields.clear();
        self.power_plant_rods.clear();
        self.airfield_pending_helipad_exits.clear();
        self.construction_audio_loops.clear();
        self.proximity_updates.clear();
        self.point_defense_states.clear();
        self.laser_beams.clear();
        self.registration_order.take();
        self.registrations.clear();
        self.registration_positions = None;
        self.ordinary_lookup_hidden_ids = None;
    }

    /// C++ PilotFindVehicleUpdate starts with UPDATE_SLEEP_NONE at birth.
    pub fn initialize_pilot_find_vehicle(&mut self, id: ObjectId, frame: u32) {
        assert!(
            self.id_to_slot.contains_key(&id),
            "pilot module requires an admitted object"
        );
        let previous = self.pilot_find_vehicle.insert(
            id,
            super::core::PilotFindVehicleState {
                next_wake_frame: Some(frame.saturating_add(1)),
                did_move_to_base: false,
            },
        );
        assert!(previous.is_none(), "pilot module initialized twice");
    }

    pub fn pilot_find_vehicle(&self, id: ObjectId) -> Option<super::core::PilotFindVehicleState> {
        self.pilot_find_vehicle.get(&id).copied()
    }

    pub fn pilot_find_vehicle_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<&mut super::core::PilotFindVehicleState> {
        self.pilot_find_vehicle.get_mut(&id)
    }

    pub fn angry_mob_flight(&self, id: ObjectId) -> Option<crate::angry_mob::AngryMobProjectileFlight> {
        self.angry_mob_flights.get(&id).copied()
    }

    pub fn has_angry_mob_flights(&self) -> bool {
        !self.angry_mob_flights.is_empty()
    }

    pub fn replace_angry_mob_flight(
        &mut self,
        id: ObjectId,
        flight: Option<crate::angry_mob::AngryMobProjectileFlight>,
    ) {
        if let Some(flight) = flight {
            assert!(self.id_to_slot.contains_key(&id), "projectile flight requires an admitted object");
            self.angry_mob_flights.insert(id, flight);
        } else {
            self.angry_mob_flights.remove(&id);
        }
    }

    pub fn cleanup_stream_flight(&self, id: ObjectId) -> Option<CleanupStreamFlight> {
        self.cleanup_stream_flights.get(&id).copied()
    }

    pub fn has_cleanup_stream_flights(&self) -> bool {
        !self.cleanup_stream_flights.is_empty()
    }

    pub fn cleanup_stream_flight_mut(&mut self, id: ObjectId) -> Option<&mut CleanupStreamFlight> {
        self.cleanup_stream_flights.get_mut(&id)
    }

    pub fn replace_cleanup_stream_flight(&mut self, id: ObjectId, flight: Option<CleanupStreamFlight>) {
        if let Some(flight) = flight {
            assert!(self.id_to_slot.contains_key(&id), "cleanup flight requires an admitted projectile");
            self.cleanup_stream_flights.insert(id, flight);
        } else {
            self.cleanup_stream_flights.remove(&id);
        }
    }

    pub fn has_neutron_missile_flights(&self) -> bool {
        !self.neutron_missile_flights.is_empty()
    }

    pub fn neutron_missile_flight(
        &self,
        id: ObjectId,
    ) -> Option<&crate::combat::neutron_missile::NeutronMissileFlight> {
        self.neutron_missile_flights.get(&id)
    }

    pub fn object_and_neutron_missile_flight_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(&mut T, &mut crate::combat::neutron_missile::NeutronMissileFlight)> {
        self.mark_objects_mutably_accessed();
        let &slot = self.id_to_slot.get(&id)?;
        let flight = self.neutron_missile_flights.get_mut(&id)?;
        self.activity.touch(slot);
        Some((
            self.slots[slot].as_mut()?.1.as_mut(),
            flight,
        ))
    }

    pub fn replace_neutron_missile_flight(
        &mut self,
        id: ObjectId,
        flight: Option<crate::combat::neutron_missile::NeutronMissileFlight>,
    ) {
        if let Some(flight) = flight {
            assert!(self.id_to_slot.contains_key(&id), "neutron flight requires an admitted projectile");
            self.neutron_missile_flights.insert(id, flight);
        } else {
            self.neutron_missile_flights.remove(&id);
        }
    }

    pub fn special_power_construction_button(
        &self,
        id: ObjectId,
    ) -> Option<&PendingSpecialPowerConstructionButton> {
        self.special_power_construction_buttons.get(&id)
    }

    pub fn replace_special_power_construction_button(
        &mut self,
        id: ObjectId,
        button: Option<PendingSpecialPowerConstructionButton>,
    ) {
        if let Some(button) = button {
            assert!(
                self.id_to_slot.contains_key(&id),
                "special-power construction button requires an admitted object"
            );
            self.special_power_construction_buttons.insert(id, button);
        } else {
            self.special_power_construction_buttons.remove(&id);
        }
    }

    pub fn has_proximity_updates(&self) -> bool {
        !self.proximity_updates.is_empty()
    }

    pub fn proximity_updates(&self, id: ObjectId) -> Option<&super::proximity_updates::ObjectProximityUpdates> {
        self.proximity_updates.get(&id)
    }

    pub fn proximity_updates_mut(&mut self, id: ObjectId) -> Option<&mut super::proximity_updates::ObjectProximityUpdates> {
        self.proximity_updates.get_mut(&id)
    }

    pub fn replace_proximity_updates(&mut self, id: ObjectId, state: super::proximity_updates::ObjectProximityUpdates) {
        if state.is_empty() {
            self.proximity_updates.remove(&id);
        } else if self.id_to_slot.contains_key(&id) {
            self.proximity_updates.insert(id, state);
        }
    }

    pub fn laser_beam(&self, id: ObjectId) -> Option<LaserBeamLifetime> {
        self.laser_beams.get(&id).copied()
    }

    pub fn replace_laser_beam(&mut self, id: ObjectId, lifetime: Option<LaserBeamLifetime>) {
        if let Some(lifetime) = lifetime {
            assert!(self.id_to_slot.contains_key(&id), "laser beam requires an admitted object");
            self.laser_beams.insert(id, lifetime);
        } else {
            self.laser_beams.remove(&id);
        }
    }

    /// Visit live beams in original Object registration order.
    pub fn laser_beams(&self) -> impl Iterator<Item = (ObjectId, &T, LaserBeamLifetime)> + '_ {
        let slots: &[usize] = if self.laser_beams.is_empty() {
            &[]
        } else {
            &self.scan_order().slots
        };
        slots.iter().filter_map(|&slot| {
            let (id, object) = self.slots[slot].as_ref()?;
            let lifetime = self.laser_beam(*id)?;
            Some((*id, object.as_ref(), lifetime))
        })
    }

    pub fn point_defense_states(&self, id: ObjectId) -> &[PointDefenseState] {
        self.point_defense_states.get(&id).map_or(&[], Vec::as_slice)
    }

    /// Grow the carrier's authored slots without resetting its existing timers.
    pub fn ensure_point_defense_states(&mut self, id: ObjectId, module_count: usize) -> &mut [PointDefenseState] {
        assert!(self.id_to_slot.contains_key(&id), "point defense requires an admitted carrier");
        let states = self.point_defense_states.entry(id).or_default();
        if states.len() < module_count {
            states.resize(module_count, PointDefenseState::default());
        }
        states
    }

    pub fn point_defense_state_mut(&mut self, id: ObjectId, slot: usize) -> Option<&mut PointDefenseState> {
        self.point_defense_states.get_mut(&id)?.get_mut(slot)
    }

    pub fn replace_point_defense_states(&mut self, id: ObjectId, states: Vec<PointDefenseState>) {
        if states.is_empty() {
            self.point_defense_states.remove(&id);
        } else {
            assert!(self.id_to_slot.contains_key(&id), "point defense requires an admitted carrier");
            self.point_defense_states.insert(id, states);
        }
    }

    pub fn generated_minefield(&self, id: ObjectId) -> Option<&GeneratedMinefield> {
        self.generated_minefields.get(&id)
    }

    pub fn has_generated_minefields(&self) -> bool {
        !self.generated_minefields.is_empty()
    }

    pub fn replace_generated_minefield(&mut self, id: ObjectId, field: Option<GeneratedMinefield>) {
        if let Some(field) = field {
            assert!(self.id_to_slot.contains_key(&id), "minefield requires an admitted generator");
            self.generated_minefields.insert(id, field);
        } else {
            self.generated_minefields.remove(&id);
        }
    }

    pub fn upgrade_generated_minefield(&mut self, generator: ObjectId) -> Option<Vec<ObjectId>> {
        let field = self.generated_minefields.get_mut(&generator)?;
        if field.upgraded {
            return None;
        }
        field.upgraded = true;
        Some(std::mem::take(&mut field.mines))
    }

    pub fn record_generated_mine(&mut self, generator: ObjectId, mine: ObjectId) {
        if let Some(field) = self.generated_minefields.get_mut(&generator) {
            field.mines.push(mine);
        }
    }

    /// C++ PowerPlantUpdate continuation for one object. Absence is the
    /// canonical idle state (`m_extended` false, no pending completion frame).
    pub fn has_power_plant_rods(&self) -> bool {
        !self.power_plant_rods.is_empty()
    }

    pub fn power_plant_rods(&self, id: ObjectId) -> Option<PowerPlantRods> {
        self.power_plant_rods.get(&id).copied()
    }

    /// Write one plant's rod continuation. Idle writes remove the slot so
    /// snapshot capture never emits rows the legacy flat Object fields would
    /// have skipped, and every retained slot is a live continuation.
    pub fn replace_power_plant_rods(&mut self, id: ObjectId, rods: Option<PowerPlantRods>) {
        match rods {
            Some(rods) if !rods.is_idle() => {
                assert!(
                    self.id_to_slot.contains_key(&id),
                    "power plant rods require an admitted object"
                );
                self.power_plant_rods.insert(id, rods);
            }
            _ => {
                self.power_plant_rods.remove(&id);
            }
        }
    }

    /// Restore reset clears every live rod continuation without touching
    /// roster membership, matching the legacy flat-field reset loop.
    pub fn clear_power_plant_rods(&mut self) {
        self.power_plant_rods.clear();
    }

    /// Write or clear one jet's pending helipad exit handoff. A present value
    /// requires the jet to be admitted; the producer value is deliberately not
    /// lifetime-owned by this component because the next tick revalidates it.
    pub fn replace_airfield_pending_helipad_exit(
        &mut self,
        id: ObjectId,
        airfield: Option<ObjectId>,
    ) {
        if let Some(airfield) = airfield {
            assert!(
                self.id_to_slot.contains_key(&id),
                "pending helipad exit requires an admitted aircraft"
            );
            self.airfield_pending_helipad_exits.insert(id, airfield);
        } else {
            self.airfield_pending_helipad_exits.remove(&id);
        }
    }

    /// Take every pending handoff for the owning world's next airfield tick.
    pub fn take_airfield_pending_helipad_exits(
        &mut self,
    ) -> Vec<(ObjectId, ObjectId)> {
        self.airfield_pending_helipad_exits.drain().collect()
    }

    // Warehouse-crippling sparse component. Independent lifetime-owned migration
    // blocks are appended after it to reduce roster merge overlap.

    pub fn failed_retirement_reason(&self) -> Option<&str> {
        self.failed_retirement
            .as_ref()
            .map(|failure| failure.reason.as_str())
    }

    pub fn failed_retirement_object(&self) -> Option<&T> {
        self.failed_retirement
            .as_ref()
            .map(|failure| failure.object.as_ref())
    }

    pub fn retain_failed_retirement(&mut self, object: Box<T>, reason: String) {
        assert!(
            self.failed_retirement.is_none(),
            "a failed retirement is terminal"
        );
        assert!(
            !self.id_to_slot.contains_key(&object.roster_identity().id),
            "a retiring Object is not live"
        );
        self.failed_retirement = Some(FailedObjectRetirement { object, reason });
    }

    pub fn failed_retirement_object_mut(&mut self) -> Option<&mut T> {
        self.failed_retirement
            .as_mut()
            .map(|failure| failure.object.as_mut())
    }

    #[cfg(any(test, feature = "test-object-roster"))]
    pub fn mutation_count(&self) -> u64 {
        self.mutation_count
    }

    /// Mutable stable owner storage access; ordinary ID resolution must use
    /// `lookup_mut` so reset callback visibility follows C++ `m_objVector`.
    #[inline]
    pub fn get_mut(&mut self, id: &ObjectId) -> Option<&mut T> {
        self.mark_objects_mutably_accessed();
        let slot = self.slot_for_id(id)?;
        self.activity.touch(slot);
        self.slots[slot].as_mut().map(|(_, object)| object.as_mut())
    }

    #[inline]
    pub fn lookup_mut(&mut self, id: &ObjectId) -> Option<&mut T> {
        if let Some(hidden) = self.ordinary_lookup_hidden_ids.as_ref()
            && hidden.contains(id)
        {
            return None;
        }
        self.get_mut(id)
    }

    /// Borrow distinct object values without exposing membership mutation.
    /// Like `HashMap::get_disjoint_mut`, duplicate keys are rejected by panic.
    #[inline]
    pub fn get_disjoint_mut<const N: usize>(
        &mut self,
        keys: [&ObjectId; N],
    ) -> [Option<&mut T>; N] {
        self.mark_objects_mutably_accessed();
        for i in 0..N {
            for j in (i + 1)..N {
                assert_ne!(keys[i], keys[j], "duplicate keys in get_disjoint_mut");
            }
        }
        let mut present = [(0usize, 0usize); N];
        let mut len = 0usize;
        for (out_idx, key) in keys.iter().enumerate() {
            if let Some(slot) = self.slot_for_id(key) {
                self.activity.touch(slot);
                present[len] = (slot, out_idx);
                len += 1;
            }
        }
        present[..len].sort_unstable_by_key(|&(slot, _)| slot);
        let mut out: [Option<&mut T>; N] = std::array::from_fn(|_| None);
        let mut slice = self.slots.as_mut_slice();
        let mut base = 0usize;
        for &(slot, out_idx) in &present[..len] {
            let rel = slot - base;
            let (_, rest) = slice.split_at_mut(rel);
            let Some((head, tail)) = rest.split_first_mut() else {
                panic!("valid slot index");
            };
            out[out_idx] = head.as_mut().map(|(_, obj)| obj.as_mut());
            slice = tail;
            base = slot + 1;
        }
        out
    }

    /// Install a constructor's allocation for ID lookup. It joins traversal
    /// when its receipt is registered.
    pub fn admit_constructor_lookup(
        &mut self,
        object: T,
    ) -> Result<ConstructorLookupReceipt, (T, ConstructorLookupError)> {
        if self.constructor_world.upgrade().is_none() {
            return Err((object, ConstructorLookupError::UnboundWorld));
        }
        let identity = object.roster_identity();
        if self.failed_retirement.is_some()
            || identity.id.0 == 0
            || self.id_to_slot.contains_key(&identity.id)
        {
            return Err((object, ConstructorLookupError::UnavailableId));
        }
        let receipt = ConstructorLookupReceipt {
            id: identity.id,
            generation: identity.generation,
            world: self.constructor_world.clone(),
            actor: Arc::downgrade(identity.token),
        };
        self.mark_objects_mutably_accessed();
        if let Some(hidden) = self.ordinary_lookup_hidden_ids.as_mut() {
            hidden.remove(&receipt.id);
        }
        let slot = self.alloc_slot(receipt.id, Box::new(object));
        self.record_id_slot(receipt.id, slot);
        Ok(receipt)
    }

    /// C++ registerObject: the existing lookup lifetime joins the Object list.
    /// Validate all proof fields before touching list order; never rebind identity.
    pub fn register_constructor_lookup(
        &mut self,
        receipt: &ConstructorLookupReceipt,
    ) -> Result<(), ConstructorLookupError> {
        if self.failed_retirement.is_some() {
            return Err(ConstructorLookupError::RetirementFailed);
        }
        self.publish_constructor_lookup(receipt)
    }

    /// Settle an existing failed birth for the caller's ordinary retirement path.
    /// A terminal error in a nested callback can stop new admissions while the
    /// enclosing constructor still owns its allocation.
    pub fn retain_failed_constructor_lookup(
        &mut self,
        receipt: &ConstructorLookupReceipt,
    ) -> Result<(), ConstructorLookupError> {
        self.publish_constructor_lookup(receipt)
    }

    fn publish_constructor_lookup(
        &mut self,
        receipt: &ConstructorLookupReceipt,
    ) -> Result<(), ConstructorLookupError> {
        if self.constructor_world.upgrade().is_none()
            || !receipt.world.ptr_eq(&self.constructor_world)
        {
            return Err(ConstructorLookupError::ForeignWorld);
        }
        let &slot = self
            .id_to_slot
            .get(&receipt.id)
            .ok_or(ConstructorLookupError::MissingActor)?;
        let actor = self.slots[slot]
            .as_ref()
            .map(|(_, obj)| obj.as_ref())
            .ok_or(ConstructorLookupError::MissingActor)?;
        let identity = actor.roster_identity();
        if identity.id != receipt.id
            || identity.generation != receipt.generation
            || !receipt.actor.ptr_eq(&Arc::downgrade(identity.token))
        {
            return Err(ConstructorLookupError::ChangedActor);
        }
        if self.by_id.contains_key(&receipt.id) {
            return Err(ConstructorLookupError::AlreadyRegistered);
        }
        self.mark_objects_mutably_accessed();
        self.prepend_registered(receipt.id, slot);
        Ok(())
    }

    /// Save/reset admission can reject a live unfinished constructor, rather
    /// than silently serializing only one of its lookup/list representations.
    pub fn has_unregistered_lookup(&self) -> bool {
        self.id_to_slot.len() != self.registrations.len()
    }

    /// Bounded mutable registered traversal without unsafe or cloning Objects.
    /// This allocation holds references only, never competing gameplay state.
    pub fn registered_mut(&mut self) -> impl Iterator<Item = (&ObjectId, &mut T)> {
        self.mark_objects_mutably_accessed();
        let order = self.registration_positions.get_or_insert_with(|| {
            self.registrations.values()
                .enumerate()
                .map(|(index, &(id, _))| (id, index))
                .collect()
        });

        let mut rows: Vec<_> = std::iter::repeat_with(|| None)
            .take(self.registrations.len())
            .collect();
        self.activity.touch_all();
        for entry in self.slots.iter_mut().flatten() {
            let (id, object) = entry;
            if let Some(&index) = order.get(id) {
                rows[index] = Some((&*id, object.as_mut()));
            }
        }
        rows.into_iter().flatten()
    }

    // Construction-audio sparse component: appended at the end of this impl so
    // independent roster migrations do not overlap the core lookup methods above.

    /// Active construction loop keyed by the site ObjectID carried by its audio
    /// event. C++ `DozerAIUpdate::xfer` / `WorkerAIUpdate::xfer` do not serialize
    /// `m_buildingSound`; this playback continuation is transient.
    pub fn construction_audio_loop(&self, id: ObjectId) -> Option<&str> {
        self.construction_audio_loops.get(&id).map(String::as_str)
    }

    /// IDs with a live construction loop. Iteration order is unspecified;
    /// callers that emit ordered stop events must sort explicitly.
    pub fn construction_audio_loop_ids(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.construction_audio_loops.keys().copied()
    }

    /// Detach one loop without emitting its presentation stop event. The caller
    /// owns any stop notification implied by the removal.
    pub fn take_construction_audio_loop(&mut self, id: ObjectId) -> Option<String> {
        self.construction_audio_loops.remove(&id)
    }

    /// Write or clear one site's construction loop. A present value is valid
    /// only while its receiving Object allocation is admitted.
    pub fn replace_construction_audio_loop(
        &mut self,
        id: ObjectId,
        event: Option<String>,
    ) {
        if let Some(event) = event {
            assert!(
                self.id_to_slot.contains_key(&id),
                "construction audio loop requires an admitted object"
            );
            self.construction_audio_loops.insert(id, event);
        } else {
            self.construction_audio_loops.remove(&id);
        }
    }
}

impl<T: RosterEntry> std::ops::Index<&ObjectId> for ObjectRoster<T> {
    type Output = T;
    #[inline]
    fn index(&self, id: &ObjectId) -> &Self::Output {
        match self.get(id) {
            Some(object) => object,
            None => panic!("Object ID is not registered"),
        }
    }
}

impl<T: RosterEntry> std::ops::IndexMut<&ObjectId> for ObjectRoster<T> {
    #[inline]
    fn index_mut(&mut self, id: &ObjectId) -> &mut T {
        match self.get_mut(id) {
            Some(object) => object,
            None => panic!("Object ID is not registered"),
        }
    }
}

#[cfg(test)]
mod tests;
