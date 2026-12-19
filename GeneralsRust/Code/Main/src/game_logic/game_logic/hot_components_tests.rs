//! Parity tests: hot tables must be field-by-field identical to the owning
//! `Object` values across admit/move/damage/death/removal, maintained by O(1)
//! write-through (never a full-roster scan).

use super::*;
use crate::game_logic::game_logic::host_object_store::HostObjectStore;
use crate::game_logic::object::Object;
use crate::game_logic::{ObjectId, Team, ThingTemplate};

fn object(id: u32) -> Object {
    Object::new(
        ThingTemplate::new("HotParityUnit"),
        ObjectId(id),
        Team::USA,
    )
}

fn assert_row_matches(store: &HostObjectStore, id: ObjectId) {
    let obj = store.get(&id).expect("registered object");
    let row = store.hot_identity_for(&id).expect("live hot row");
    assert_eq!(row.id, obj.id.0);
    assert_eq!(
        row.owner_player_id,
        obj.owner_player_id.map(|p| p as i16).unwrap_or(-1)
    );
    assert_eq!(row.pathfind_layer, obj.pathfind_layer);
    let slot = store
        .hot()
        .identities
        .iter()
        .position(|r| r.id == id.0)
        .expect("row present");
    let pos = obj.get_position();
    assert_eq!(store.hot().transforms[slot].pos, [pos.x, pos.y, pos.z]);
    assert_eq!(store.hot().transforms[slot].yaw, obj.get_orientation());
    let vel = obj.movement.velocity;
    assert_eq!(store.hot().transforms[slot].vel, [vel.x, vel.y, vel.z]);
    assert_eq!(
        store.hot().transforms[slot].bounding_radius,
        (*obj.geometry_info()).major_radius
    );
    assert_eq!(store.hot().combats[slot].hp, obj.active_body_ledger.health.current);
    assert_eq!(store.hot().combats[slot].max_hp, obj.active_body_ledger.health.maximum);
    assert_eq!(store.hot().combats[slot].vision_range, obj.vision_range);
    assert_eq!(store.hot().combats[slot].selection_radius, obj.selection_radius);
}

#[test]
fn hot_structs_are_exactly_32_bytes() {
    assert_eq!(std::mem::size_of::<HotTransform>(), 32);
    assert_eq!(std::mem::size_of::<HotIdentityFlags>(), 32);
    assert_eq!(std::mem::size_of::<HotCombat>(), 32);
}

#[test]
fn admit_writes_rows_live_without_any_scan() {
    let mut store = HostObjectStore::new();
    store.admit(ObjectId(7), object(7));
    store.admit(ObjectId(3), object(3));
    // Write-through on admit: rows are live immediately, no sync call needed.
    assert_eq!(store.hot().live_len(), 2);
    assert_row_matches(&store, ObjectId(7));
    assert_row_matches(&store, ObjectId(3));
}

#[test]
fn write_through_tracks_mutation_death_and_removal() {
    let mut store = HostObjectStore::new();
    store.admit(ObjectId(7), object(7));
    store.admit(ObjectId(3), object(3));

    // Mutate velocity + health through ordinary mutators, then sync the slot.
    {
        let obj = store.get_mut(&ObjectId(7)).expect("object 7");
        obj.movement.velocity = glam::Vec3::new(4.0, 0.0, -2.0);
        obj.active_body_ledger.health.damage(10.0);
    }
    store.sync_hot_slot(ObjectId(7));
    assert_row_matches(&store, ObjectId(7));
    let row7 = store
        .hot()
        .identities
        .iter()
        .position(|r| r.id == 7)
        .expect("row 7");
    assert_eq!(store.hot().transforms[row7].vel, [4.0, 0.0, -2.0]);

    // Death bits flip on slot sync.
    {
        let obj = store.get_mut(&ObjectId(3)).expect("object 3");
        obj.active_body_ledger.health.damage(f32::MAX);
    }
    store.sync_hot_slot(ObjectId(3));
    let row3 = store
        .hot()
        .identities
        .iter()
        .position(|r| r.id == 3)
        .expect("row 3");
    assert_eq!(
        store.hot().identities[row3].alive_status_bits & alive_bits::ALIVE,
        0,
        "dead object must not carry the alive bit"
    );

    // Removal invalidates the row in place; surviving rows stay put.
    let slot7 = row7;
    store.remove(&ObjectId(3));
    assert_eq!(store.hot().identities[row3].id, 0, "removed row invalidated");
    assert_eq!(store.hot().live_len(), 1);
    assert_eq!(store.hot().identities[slot7].id, 7, "survivor row unmoved");
    assert_row_matches(&store, ObjectId(7));

    // Slot reuse: a new admit may recycle the freed slot and must write
    // its own identity there.
    store.admit(ObjectId(9), object(9));
    assert_eq!(store.hot().live_len(), 2);
    assert_row_matches(&store, ObjectId(9));
    assert!(
        store.hot().identities.iter().all(|r| r.id != 3),
        "no stale rows survive slot reuse"
    );
}

#[test]
fn full_rebuild_matches_write_through_rows() {
    let mut store = HostObjectStore::new();
    store.admit(ObjectId(7), object(7));
    store.admit(ObjectId(3), object(3));
    store.admit(ObjectId(5), object(5));
    store.remove(&ObjectId(3));
    store.rebuild_hot_components_for_test();
    assert_eq!(store.hot().live_len(), 2);
    assert_row_matches(&store, ObjectId(7));
    assert_row_matches(&store, ObjectId(5));
}

#[test]
fn generation_advances_per_write() {
    let mut store = HostObjectStore::new();
    store.admit(ObjectId(1), object(1));
    let first = store.hot().generation;
    store.sync_hot_slot(ObjectId(1));
    assert!(store.hot().generation > first);
}
