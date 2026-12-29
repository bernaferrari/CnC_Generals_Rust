use super::*;

struct Entry {
    id: ObjectId,
    token: Arc<()>,
    hits: usize,
}

impl Entry {
    fn new(id: ObjectId) -> Self {
        Self {
            id,
            token: Arc::new(()),
            hits: 0,
        }
    }
}

impl RosterEntry for Entry {
    fn roster_activity(&self) -> u64 {
        self.hits as u64
    }
    fn resting_scan(&self) -> (u32, Option<u32>) {
        (self.hits as u32, Some(7))
    }

    fn roster_identity(&self) -> ObjectIdentity<'_> {
        ObjectIdentity {
            id: self.id,
            generation: 1,
            token: &self.token,
        }
    }
}

#[test]
fn watch_dispatches_only_due_rows_and_tracks_reused_slots() {
    let mut store = ObjectRoster::new();
    for i in 1..=10_000 {
        let mut row = Entry::new(ObjectId(i));
        row.hits = 50;
        store.admit(row.id, row);
    }
    store.settle(|_| true, |_, _| true);
    let mut ids = Vec::new();
    let mut checks = 0;
    store.append_due_sentries(40, &mut ids, |_| {
        checks += 1;
        false
    });
    assert_eq!((ids.len(), checks), (0, 1));
    for i in [2, 9400, 42] {
        store.update_clock(&ObjectId(i), |row| row.hits = 40);
    }
    store.remove_owned(&ObjectId(42));
    store.admit(ObjectId(42), Entry::new(ObjectId(42)));
    store[&ObjectId(200)].hits = 45;
    ids.extend(store.awake().map(|(&id, _)| id));
    store.append_due_sentries(40, &mut ids, |_| false);
    assert_eq!(ids, [42, 9400, 200, 2].map(ObjectId));
    ids.clear();
    store.append_due_sentries(40, &mut ids, |_| true);
    assert_eq!(ids.len(), 9998);
    store.wake_all();
    ids.clear();
    store.append_due_sentries(60, &mut ids, |_| true);
    assert!(ids.is_empty());
}

#[test]
fn filtered_awake_visits_preserve_clean_activity_masks_across_pages() {
    let mut store = ObjectRoster::new();
    for id in 1..=130 {
        store.admit(ObjectId(id), Entry::new(ObjectId(id)));
    }
    assert_eq!(store.active_mask(), 0);
    let mut visited = Vec::new();
    store.for_each_awake_mut_if(
        |id, row| (id.0 % 64 == 1).then_some(row.hits + 2),
        |id, row, next| {
            visited.push(id);
            row.hits = next;
        },
    );
    assert_eq!(visited, [129, 65, 1].map(ObjectId));
    // Before recomputing, only dirty rows match an unrelated mask.
    assert!(
        store
            .candidates(1)
            .map(|(&id, _)| id)
            .eq(visited.iter().copied())
    );
    assert_eq!(store.active_mask(), 2);
    assert_eq!(store.candidates(1).count(), 0);
    assert!(store.candidates(2).map(|(&id, _)| id).eq(visited));
    assert_eq!(store.awake_count(), 130);
}

#[test]
fn sparse_wake_visits_only_live_registration_pages() {
    let mut store = ObjectRoster::new();
    for i in 1..=10_000 {
        store.admit(ObjectId(i), Entry::new(ObjectId(i)));
    }
    store.settle(|_| true, |_, _| true);
    assert_eq!(store.awake_count(), 0);
    assert_eq!(store.resting_scan(ObjectId(95)), Some((0, Some(7))));
    store.update_clock(&ObjectId(95), |row| row.hits += 1);
    assert_eq!(store.resting_scan(ObjectId(95)), Some((1, Some(7))));
    assert!(store.activity.awake.is_empty());
    store[&ObjectId(95)].hits += 1;
    assert_eq!(store.activity.awake.len(), 1);
    assert_eq!(store.resting_scan(ObjectId(95)), None);
    assert_eq!(store.awake_count(), 1);
    store.remove_owned(&ObjectId(95));
    assert!(store.activity.awake.is_empty());
    store.admit(ObjectId(95), Entry::new(ObjectId(95)));
    store[&ObjectId(9999)].hits += 1;
    let mut order = Vec::new();
    store.for_each_awake_mut(|id, _| order.push(id.0));
    assert_eq!(order, [95, 9999]);
    store.clear();
    assert_eq!(store.awake().count(), 0);
}

#[test]
fn mass_retirement_and_reverse_reuse_keep_both_traversal_orders() {
    let mut store = ObjectRoster::new();
    for i in 1..=2000 {
        store.admit(ObjectId(i), Entry::new(ObjectId(i)));
    }
    assert!(store.registration_order.get().is_none());
    assert_eq!(store.ordered_ids()[0], ObjectId(2000));
    for i in (2..=2000).step_by(2) {
        store.remove_owned(&ObjectId(i)).unwrap();
    }
    for i in (1..=1000).rev() {
        store.admit(ObjectId(i * 2), Entry::new(ObjectId(i * 2)));
    }
    assert!(store.registration_order.get().is_none());
    let expected: Vec<_> = (1..=1000)
        .map(|i| ObjectId(2 * i))
        .chain((1..=1000).rev().map(|i| ObjectId(2 * i - 1)))
        .collect();
    assert!(
        store
            .registered()
            .map(|(id, _)| *id)
            .eq(expected.iter().copied())
    );
    let cached = store.scan_order().slots.as_ptr();
    assert!(
        store
            .candidates(0)
            .map(|(id, _)| *id)
            .eq(expected.iter().copied())
    );
    let mut visited = Vec::new();
    store.for_each_registered_entry_mut(|id, _| visited.push(id));
    assert_eq!(visited, expected);
    assert_eq!(store.scan_order().slots.as_ptr(), cached);
    assert_eq!(store.ordered_ids(), expected);
    assert!(
        store
            .registered_mut()
            .map(|(id, _)| *id)
            .eq(expected.iter().copied())
    );
    assert!(
        store
            .in_id_order()
            .map(|(_, o)| o.roster_identity().id)
            .eq((1..=2000).map(ObjectId))
    );
    store.clear();
    assert!(store.ordered_ids().is_empty());
}

#[test]
fn resting_rows_keep_identity_and_order_and_wake_on_any_write() {
    let mut store = ObjectRoster::new();
    for i in 1..=130 {
        store.admit(ObjectId(i), Entry::new(ObjectId(i)));
    }
    store.settle(|_| true, |_, _| true);
    assert_eq!(store.awake().count(), 0);
    assert_eq!(store.census().count(), 3);
    assert_eq!(store.census().map(|(_, n)| n).sum::<u32>(), 130);
    assert_eq!(store.registered().count(), 130);
    assert_eq!(store.in_id_order().len(), 130);
    assert!(store.lookup(&ObjectId(1)).is_some());
    assert!(store.is_resting(&ObjectId(1)));
    store.for_each_awake_mut(|_, _| panic!("resting actor updated"));
    let [Some(a), Some(b)] = store.get_disjoint_mut([&ObjectId(65), &ObjectId(1)]) else {
        panic!("two live actors");
    };
    a.hits = 1;
    b.hits = 4;
    store[&ObjectId(128)].hits = 2;
    store.remove_owned(&ObjectId(9));
    store.admit(ObjectId(9001), Entry::new(ObjectId(9001)));
    assert_eq!(
        store.awake().map(|(id, _)| id.0).collect::<Vec<_>>(),
        [9001, 128, 65, 1]
    );
    assert_eq!(store.active_mask(), 7);
    store.settle(|obj| obj.hits == 0, |_, _| true);
    assert_eq!(store.awake().count(), 3);
    store.settle(|_| true, |a, b| a.hits == b.hits);
    assert_eq!(
        store.census().map(|(o, n)| o.hits as u32 * n).sum::<u32>(),
        7
    );
    store.wake_all();
    assert_eq!(store.awake().count(), 130);
    store.settle(|_| true, |_, _| true);
    store.for_each_registered_mut(|_| {});
    assert_eq!(store.awake().count(), 130);
}

#[test]
fn scheduling_tracks_disjoint_loans_reuse_and_registration_across_blocks() {
    let mut store = ObjectRoster::new();
    for i in (1..=140).rev() {
        store.admit(ObjectId(i), Entry::new(ObjectId(i)));
    }
    assert_eq!(store.active_mask(), 0);
    assert_eq!(store.candidates(1).count(), 0);
    let [Some(left), Some(right)] = store.get_disjoint_mut([&ObjectId(1), &ObjectId(139)]) else {
        panic!()
    };
    left.hits = 4;
    right.hits = 1;
    assert_eq!(store.candidates(1).count(), 2);
    assert_eq!(store.active_mask(), 5);
    assert_eq!(store.candidates(1).count(), 1);
    store.remove_owned(&ObjectId(139));
    store.admit(ObjectId(9000), Entry::new(ObjectId(9000)));
    assert_eq!(store.active_mask(), 4);
    store[&ObjectId(1)].hits = 0;
    assert_eq!(store.active_mask(), 0);
    store.registered_values_mut().next().unwrap().hits = 8;
    assert_eq!(store.active_mask(), 8);
    store.for_each_registered_mut(|obj| obj.hits = 0);
    assert_eq!(store.active_mask(), 0);
    assert!(store.in_id_order().map(|(_, v)| v.id.0).is_sorted());
    assert_eq!(store.registered_values().next().unwrap().id, ObjectId(9000));
    store.clear();
    assert_eq!(store.active_mask(), 0);
    assert_eq!(store.in_id_order().len(), 0);
}

#[test]
fn pilot_find_vehicle_component_follows_object_lifetimes() {
    let id = ObjectId(7);
    let mut world = ObjectRoster::default();
    let mut peer = ObjectRoster::default();
    world.admit(id, Entry::new(id));
    peer.admit(id, Entry::new(id));
    world.initialize_pilot_find_vehicle(id, 11);
    peer.initialize_pilot_find_vehicle(id, 51);
    world.pilot_find_vehicle_mut(id).unwrap().did_move_to_base = true;

    world.remove_owned(&id).unwrap();
    world.admit(id, Entry::new(id));
    assert!(world.pilot_find_vehicle(id).is_none());
    world.initialize_pilot_find_vehicle(id, 21);
    let replacement = world.pilot_find_vehicle(id).unwrap();
    assert_eq!(replacement.next_wake_frame, Some(22));
    assert!(!replacement.did_move_to_base);

    world.clear();
    assert!(world.pilot_find_vehicle(id).is_none());
    assert_eq!(
        peer.pilot_find_vehicle(id).unwrap().next_wake_frame,
        Some(52)
    );
}

#[test]
fn special_power_construction_button_component_follows_object_lifetimes() {
    let id = ObjectId(7);
    let mut world = ObjectRoster::default();
    let mut peer = ObjectRoster::default();
    let button = |special_power_name: &str| PendingSpecialPowerConstructionButton {
        command_button_name: "ConstructWithPower".to_string(),
        template_name: "ConstructTarget".to_string(),
        special_power_name: special_power_name.to_string(),
        options_bits: 0,
    };
    world.admit(id, Entry::new(id));
    peer.admit(id, Entry::new(id));
    world.replace_special_power_construction_button(id, Some(button("SpecialPowerNeutron")));
    peer.replace_special_power_construction_button(id, Some(button("SpecialPowerParticle")));
    assert_eq!(
        world
            .special_power_construction_button(id)
            .map(|button| button.special_power_name.as_str()),
        Some("SpecialPowerNeutron")
    );
    assert_eq!(
        peer.special_power_construction_button(id)
            .map(|button| button.special_power_name.as_str()),
        Some("SpecialPowerParticle")
    );

    world.remove_owned(&id).unwrap();
    world.admit(id, Entry::new(id));
    assert!(world.special_power_construction_button(id).is_none());

    world.replace_special_power_construction_button(id, Some(button("SpecialPowerNeutron")));
    assert!(world.insert(id, Entry::new(id)).is_some());
    assert!(world.special_power_construction_button(id).is_none());

    world.replace_special_power_construction_button(id, Some(button("SpecialPowerNeutron")));
    world.clear();
    assert!(world.special_power_construction_button(id).is_none());
    assert_eq!(
        peer.special_power_construction_button(id)
            .map(|button| button.special_power_name.as_str()),
        Some("SpecialPowerParticle")
    );
}

#[test]
fn power_plant_rods_component_follows_object_lifetimes() {
    let id = ObjectId(7);
    let mut world = ObjectRoster::default();
    let mut peer = ObjectRoster::default();
    let rods = |done_frame: u32| PowerPlantRods {
        extended: true,
        done_frame,
    };
    world.admit(id, Entry::new(id));
    peer.admit(id, Entry::new(id));
    world.replace_power_plant_rods(id, Some(rods(120)));
    peer.replace_power_plant_rods(id, Some(rods(240)));
    assert_eq!(world.power_plant_rods(id), Some(rods(120)));
    assert_eq!(peer.power_plant_rods(id), Some(rods(240)));

    // The idle pair never occupies a sparse slot, including on write.
    world.replace_power_plant_rods(id, Some(PowerPlantRods::default()));
    assert!(world.power_plant_rods(id).is_none());
    world.replace_power_plant_rods(id, Some(rods(120)));

    world.remove_owned(&id).unwrap();
    world.admit(id, Entry::new(id));
    assert!(world.power_plant_rods(id).is_none());

    world.replace_power_plant_rods(id, Some(rods(120)));
    assert!(world.insert(id, Entry::new(id)).is_some());
    assert!(world.power_plant_rods(id).is_none());

    world.replace_power_plant_rods(id, Some(rods(120)));
    world.clear();
    assert!(world.power_plant_rods(id).is_none());
    assert_eq!(peer.power_plant_rods(id), Some(rods(240)));
}

#[test]
fn power_plant_rods_restore_reset_preserves_membership_and_peers() {
    let id = ObjectId(7);
    let other = ObjectId(9);
    let mut world = ObjectRoster::default();
    let mut peer = ObjectRoster::default();
    for admission in [id, other] {
        world.admit(admission, Entry::new(admission));
        peer.admit(admission, Entry::new(admission));
    }
    world.replace_power_plant_rods(
        id,
        Some(PowerPlantRods {
            extended: true,
            done_frame: 0,
        }),
    );
    world.replace_power_plant_rods(
        other,
        Some(PowerPlantRods {
            extended: false,
            done_frame: 90,
        }),
    );

    world.clear_power_plant_rods();
    assert!(world.power_plant_rods(id).is_none());
    assert!(world.power_plant_rods(other).is_none());
    assert_eq!(world.registered_len(), 2);
    assert_eq!(
        peer.power_plant_rods(id),
        None,
        "peer never received the cleared continuation"
    );
    peer.replace_power_plant_rods(
        id,
        Some(PowerPlantRods {
            extended: true,
            done_frame: 30,
        }),
    );
    world.clear_power_plant_rods();
    assert_eq!(
        peer.power_plant_rods(id),
        Some(PowerPlantRods {
            extended: true,
            done_frame: 30,
        }),
        "resetting one world cannot touch its peer"
    );
}

#[test]
fn construction_audio_loop_component_follows_object_lifetimes() {
    let id = ObjectId(7);
    let mut world = ObjectRoster::default();
    let mut peer = ObjectRoster::default();
    world.admit(id, Entry::new(id));
    peer.admit(id, Entry::new(id));
    world.replace_construction_audio_loop(id, Some("WorldConstructionLoop".to_string()));
    peer.replace_construction_audio_loop(id, Some("PeerConstructionLoop".to_string()));
    assert_eq!(
        world.construction_audio_loop(id),
        Some("WorldConstructionLoop")
    );
    assert_eq!(
        world.construction_audio_loop_ids().collect::<Vec<_>>(),
        vec![id]
    );

    assert_eq!(
        world.take_construction_audio_loop(id).as_deref(),
        Some("WorldConstructionLoop")
    );
    assert!(world.construction_audio_loop(id).is_none());
    world.replace_construction_audio_loop(id, Some("WorldConstructionLoop".to_string()));
    world.replace_construction_audio_loop(id, None);
    assert!(world.construction_audio_loop(id).is_none());

    world.replace_construction_audio_loop(id, Some("WorldConstructionLoop".to_string()));
    world.remove_owned(&id).unwrap();
    world.admit(id, Entry::new(id));
    assert!(world.construction_audio_loop(id).is_none());

    world.replace_construction_audio_loop(id, Some("WorldConstructionLoop".to_string()));
    assert!(world.insert(id, Entry::new(id)).is_some());
    assert!(world.construction_audio_loop(id).is_none());

    world.replace_construction_audio_loop(id, Some("WorldConstructionLoop".to_string()));
    world.clear();
    assert!(world.construction_audio_loop(id).is_none());
    assert_eq!(
        peer.construction_audio_loop(id),
        Some("PeerConstructionLoop"),
        "one world's lifecycle cannot clear its same-ID peer"
    );
}

#[test]
fn ordered_reference_cache_tracks_retirement_and_constructor_registration() {
    let world = Arc::new(());
    let mut roster = ObjectRoster::new_for_world(&world);
    for n in 1..=130 {
        let id = ObjectId(n * 100);
        roster.admit(id, Entry::new(id));
    }
    assert_eq!(roster.registered_mut().count(), 130);
    let surviving_id = ObjectId(10_000);
    let surviving_address = std::ptr::from_ref(roster.get(&surviving_id).unwrap());
    let constructor_id = ObjectId(99_999);
    let receipt = roster
        .admit_constructor_lookup(Entry::new(constructor_id))
        .ok()
        .unwrap();
    let address = std::ptr::from_ref(roster.lookup(&constructor_id).unwrap());
    for n in 1..=80 {
        roster.remove_owned(&ObjectId(n * 100)).unwrap();
    }
    assert_eq!(roster.registered_mut().count(), 50);
    assert_eq!(
        std::ptr::from_ref(roster.get(&surviving_id).unwrap()),
        surviving_address
    );
    assert_eq!(
        roster.registered_keys().copied().collect::<Vec<_>>(),
        (81..=130)
            .rev()
            .map(|n| ObjectId(n * 100))
            .collect::<Vec<_>>()
    );
    assert!(roster.get_registered(&constructor_id).is_none());

    let [Some(birth), None, Some(survivor)] =
        roster.get_disjoint_mut([&constructor_id, &ObjectId(1), &surviving_id])
    else {
        panic!("constructor and linked slot must be independently mutable");
    };
    birth.hits += 20;
    survivor.hits += 10;
    roster.register_constructor_lookup(&receipt).unwrap();
    assert_eq!(roster.ordered_ids()[0], constructor_id);
    assert_eq!(
        std::ptr::from_ref(roster.get_registered(&constructor_id).unwrap()),
        address
    );

    let order = roster.ordered_ids().to_vec();
    for ((id, entry), expected) in roster.registered_mut().zip(order) {
        assert_eq!(*id, expected);
        entry.hits += 1;
    }
    assert_eq!(roster.get(&surviving_id).unwrap().hits, 11);
    assert_eq!(roster.get(&constructor_id).unwrap().hits, 21);
}

#[test]
fn laser_lifetimes_follow_registration_order_and_clear_when_an_id_is_reused() {
    use crate::combat::laser_beam::LaserBeamKind;

    let first = ObjectId(6);
    let second = ObjectId(3);
    let mut roster = ObjectRoster::default();
    let mut peer = ObjectRoster::default();
    for world in [&mut roster, &mut peer] {
        world.admit(first, Entry::new(first));
        world.admit(second, Entry::new(second));
    }
    let lifetime = LaserBeamLifetime {
        kind: LaserBeamKind::Weapon,
        expires_at: 18,
    };
    roster.replace_laser_beam(first, Some(lifetime));
    roster.replace_laser_beam(second, Some(lifetime));
    assert_eq!(
        roster
            .laser_beams()
            .map(|(id, _, _)| id)
            .collect::<Vec<_>>(),
        vec![second, first],
    );
    assert!(peer.laser_beams().next().is_none());

    roster.remove_owned(&first).unwrap();
    roster.admit(first, Entry::new(first));
    assert!(roster.laser_beam(first).is_none());
    assert_eq!(roster.laser_beam(second), Some(lifetime));
    roster.clear();
    assert!(roster.laser_beams().next().is_none());
}

#[test]
fn point_defense_state_follows_the_carrier_lifetime() {
    let id = ObjectId(7);
    let mut roster = ObjectRoster::default();
    let mut peer = ObjectRoster::default();
    roster.admit(id, Entry::new(id));
    peer.admit(id, Entry::new(id));

    roster.ensure_point_defense_states(id, 1)[0].next_shot = 17;
    let slots = roster.ensure_point_defense_states(id, 2);
    assert_eq!(slots[0].next_shot, 17);
    assert_eq!(slots[1], PointDefenseState::default());
    assert!(peer.point_defense_states(id).is_empty());

    roster.remove_owned(&id).unwrap();
    roster.admit(id, Entry::new(id));
    assert!(roster.point_defense_states(id).is_empty());
    assert!(roster.point_defense_state_mut(id, 0).is_none());

    roster.ensure_point_defense_states(id, 1)[0].next_scan = 11;
    roster.clear();
    assert!(roster.point_defense_states(id).is_empty());
}

#[test]
fn dense_battle_queries_only_refresh_changed_bodies_and_preserve_sleep() {
    struct Body {
        entry: Entry,
        reads: std::cell::Cell<usize>,
    }
    impl RosterEntry for Body {
        fn horizontal_circle(&self) -> Option<(glam::Vec2, f32)> {
            self.reads.set(self.reads.get() + 1);
            Some((glam::Vec2::splat(self.entry.hits as f32), 2.))
        }

        fn roster_identity(&self) -> ObjectIdentity<'_> {
            self.entry.roster_identity()
        }
    }

    let mut store = ObjectRoster::new();
    for i in 1..=2048 {
        let mut entry = Entry::new(ObjectId(i));
        entry.hits = i as usize * 100;
        store.admit(entry.id, Body { entry, reads: Default::default() });
    }
    store.settle(|_| true, |_, _| true);
    let query = |store: &mut ObjectRoster<Body>| {
        store.horizontal_candidates(glam::Vec2::splat(100.), 10., None)
    };
    for _ in 0..100 {
        assert_eq!(query(&mut store), [ObjectId(1)]);
    }
    assert_eq!(store.awake_count(), 0);
    assert!(store.registered_values().all(|row| row.reads.get() == 1));

    store.get_mut(&ObjectId(2000)).unwrap().entry.hits = 105;
    store.active_mask(); // Refreshing scheduling facts must not clear dirty bounds.
    assert_eq!(query(&mut store), [ObjectId(2000), ObjectId(1)]);
    assert_eq!(store.registered_values().map(|row| row.reads.get()).sum::<usize>(), 2049);
    store.for_each_awake_mut_if(|_, _| Some(()), |_, row, _| row.entry.hits = 900);
    assert_eq!(query(&mut store), [ObjectId(1)]);
    store.for_each_registered_mut(|row| row.entry.hits = 99);
    assert_eq!(query(&mut store), store.ordered_ids());
    store.clear();
    assert!(query(&mut store).is_empty());
}

#[test]
fn actor_handles_survive_updates_but_not_reuse_reset_or_foreign_rosters() {
    for id in [ObjectId(7), ObjectId(20_000)] {
        let mut store = ObjectRoster::new();
        let mut peer = ObjectRoster::new();
        store.admit(id, Entry::new(id));
        peer.admit(id, Entry::new(id));
        let handle = store.handle(id).unwrap();
        assert_eq!(handle.id(), id);
        assert!(peer.resolve(&handle).is_none());
        store.resolve_mut(&handle).unwrap().hits += 1;
        store.settle(|_| true, |_, _| true);
        assert_eq!(store.resolve(&handle).unwrap().hits, 1);
        let removed = store.remove_owned(&id).unwrap();
        assert!(store.resolve(&handle).is_none());
        // Re-admit the same allocation identity, with the same ID and generation
        // in the fixture. Gameplay identity comes from the roster slot.
        store.admit(id, *removed);
        let before = store.mutation_count();
        assert!(store.resolve_mut(&handle).is_none());
        assert_eq!(store.mutation_count(), before);
        store.clear();
        store.admit(id, Entry::new(id));
        assert!(store.resolve(&handle).is_none());
        let current = store.handle(id).unwrap();
        store.insert(id, Entry::new(id));
        assert!(store.resolve(&current).is_none());
    }
}

#[test]
fn actor_handle_keeps_constructor_identity_and_teardown_visibility_distinct() {
    let world = Arc::new(());
    let mut store = ObjectRoster::new_for_world(&world);
    let id = ObjectId(42);
    let receipt = store.admit_constructor_lookup(Entry::new(id)).ok().unwrap();
    let handle = store.handle(id).unwrap();
    store.register_constructor_lookup(&receipt).unwrap();
    store.suspend_ordinary_lookup_for_reset();
    assert!(store.lookup(&id).is_none());
    assert!(store.resolve(&handle).is_some());
    store.remove_owned(&id);
    assert!(store.resolve(&handle).is_none());
}
