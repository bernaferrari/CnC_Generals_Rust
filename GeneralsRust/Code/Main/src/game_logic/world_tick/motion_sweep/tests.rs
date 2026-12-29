use super::*;

#[test]
fn only_walking_traces_can_skip_each_other() {
    let mut cell = TraceCell::default();
    for i in 0..2000 {
        cell.add(true, i, Vec3::ZERO, Vec3::ONE);
    }
    for i in 2000..2003 {
        cell.add(false, i, Vec3::ZERO, Vec3::ONE);
    }
    let indices = |pedestrian| {
        cell.candidates(pedestrian)
            .flat_map(|group| group.overlaps(Vec3::ZERO, Vec3::ONE))
            .collect::<Vec<_>>()
    };
    assert_eq!(indices(true), [2000, 2001, 2002]);
    assert_eq!(indices(false).len(), 2003);
}

#[test]
fn crossing_behind_a_crowd_is_never_sampled_away() {
    let mut cell = TraceCell::default();
    for i in 0..2000 {
        let mid = if i == 1701 { Vec3::ZERO } else { Vec3::X * 20. };
        cell.add(false, i, mid, Vec3::ONE);
    }
    let crossing = cell.candidates(false)
        .flat_map(|group| group.overlaps(Vec3::ZERO, Vec3::ONE)).collect::<Vec<_>>();
    assert_eq!(crossing, [1701]);
}

#[test]
fn packed_traces_match_scalar_contacts_in_insertion_order() {
    let mut groups = Vec::new();
    let mut paths = Vec::new();
    for i in 0..71 {
        let mid = Vec3::new((i % 9) as f32, (i % 3) as f32, (i / 4) as f32 * 10.);
        let span = Vec3::new(1., 0.5, if i % 7 == 0 { 25. } else { 2. });
        let index = i * 3 + 11;
        SegmentGroup::append(&mut groups, index, mid, span);
        paths.push((index, mid, span));
        for z in [-4., 0., 4., 69., 80., 170., f32::NAN] {
            let center = Vec3::new(3., 0., z);
            let extent = Vec3::new(2., 0.5, 2.);
            let expected = paths.iter().filter_map(|&(id, p, e)| {
                (!(center - p).abs().cmpgt(extent + e).any()).then_some(id)
            });
            assert!(groups.iter().flat_map(|g| g.overlaps(center, extent)).eq(expected));
        }
    }
}

#[test]
fn stride_rejoins_after_braking_turns_and_uneven_footing() {
    use generals_sim::object::locomotor_motion::{LocomotorForceFacts, evaluate_locomotor_force_step};
    let mut pass = TravelPass::for_movers(2000);
    let base = LocomotorForceFacts {
        appearance: crate::game_logic::LocomotorAppearance::LegsTwo,
        signed_goal_speed: 20., forward_speed: 10., acceleration: 14.,
        braking: 5., braking_factor: 1., move_backwards: false, dt: 1. / 30.,
    };
    for (angle, facts) in [
        (0.5f32, base), (0.5, base), (0.5, LocomotorForceFacts { forward_speed: 25., ..base }),
        (1., base), (1., LocomotorForceFacts { acceleration: 8., ..base }),
        (0.5, base), (0.5, LocomotorForceFacts { forward_speed: 20., ..base }),
    ] {
        let expected = Vec3::new(angle.p_cos(), 0., -angle.p_sin()) * evaluate_locomotor_force_step(facts);
        assert_eq!(pass.walking_impulse(angle, facts), expected);
    }
}

fn actor(id: u32, kind: KindOf, pos: Vec3) -> Object {
    let mut t = ThingTemplate::new("SweepProbe");
    t.add_kind_of(kind);
    t.geometry.geometry_info.authored = true;
    t.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
    t.geometry.geometry_info.major_radius = 2.;
    t.geometry.geometry_info.minor_radius = 3.;
    t.geometry.geometry_info.height = 10.;
    let mut o = Object::new(t, ObjectId(id), Team::USA);
    o.set_position(pos);
    o
}

#[test]
fn stationary_carrier_refreshes_nested_payload_before_motion() {
    let mut world = GameLogic::new();
    let mut carrier = actor(1, KindOf::Immobile, Vec3::ZERO);
    carrier.transit.occupants.push(ObjectId(2));
    let mut vehicle = actor(2, KindOf::Vehicle, Vec3::X * 20.);
    vehicle.motion.physics.physics_mass = 12.;
    vehicle.transit.occupants.push(ObjectId(3));
    let mut passenger = actor(3, KindOf::Infantry, Vec3::X * 40.);
    passenger.motion.physics.physics_mass = 3.;
    for unit in [carrier, vehicle, passenger] {
        register_body(&mut world, unit);
    }
    world.tick_physics_collisions_all();
    assert_eq!(world.objects[&ObjectId(1)].motion.physics.contained_items_mass, 15.);
    assert_eq!(world.objects[&ObjectId(2)].motion.physics.contained_items_mass, 3.);
}

#[test]
fn long_gun_stops_at_a_building_but_clears_a_low_wall() {
    let mut w = GameLogic::new();
    w.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut a = actor(1, KindOf::Vehicle, Vec3::new(50., 0., 100.));
    a.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    a.turrets.turret_ai.turret_enabled = true;
    a.turrets.turret_runtime.gun = Some(crate::assets::models::Barrel {
        art_angles: (0., 0.),
        pitches: true,
        pivot: Vec3::Z * 7.,
        hinge: Vec3::Z * 7.,
        center: Vec3::new(22., 0., 7.),
        half: Vec3::new(18., 0.6, 0.6),
    });
    let pos = Vec3::new(100., 0., 100.);
    register_body(&mut w, actor(2, KindOf::Structure, pos));
    let sweep = |w: &GameLogic| w.sweep_travel(&a, pos, Vec3::X * 50.);
    let stop = sweep(&w);
    assert!(stop.blocked && (57.0..=58.).contains(&stop.end.x), "{:?}", stop.end);
    // Identical geometry on ALT must still block with the main turret off.
    a.turrets.alt_turret_ai = Some(Box::new(std::mem::take(&mut a.turrets.turret_ai)));
    a.turrets.alt_turret_runtime = Some(Box::new(std::mem::take(&mut a.turrets.turret_runtime)));
    let sweep = |w: &GameLogic| w.sweep_travel(&a, pos, Vec3::X * 50.);
    assert_eq!(sweep(&w).end, stop.end);
    w.objects.get_mut(&ObjectId(2)).unwrap().set_position(pos - Vec3::Y * 6.);
    let stop = sweep(&w);
    assert!(stop.blocked && (95.0..=96.).contains(&stop.end.x), "{:?}", stop.end);
}

#[test]
fn parked_tank_cannot_swing_through_a_neighbor_but_can_reverse() {
    let mut w = GameLogic::new();
    w.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut a = actor(1, KindOf::Vehicle, Vec3::new(100., 0., 100.));
    a.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    a.turrets.turret_ai.turret_enabled = true;
    a.turrets.turret_ai.turret_angle_deg = 90.;
    a.turrets.turret_runtime.gun = Some(crate::assets::models::Barrel {
        art_angles: (0., 0.),
        pitches: true,
        pivot: Vec3::Z * 7.,
        hinge: Vec3::Z * 7.,
        center: Vec3::new(8., 0., 7.),
        half: Vec3::new(7., 0.6, 0.6),
    });
    let b = actor(2, KindOf::Vehicle, Vec3::new(109., 0., 109.));
    w.partition_manager.register_object_geometry(
        2, 109., 109., super::super::collide_dispatch::host_object_footprint(&b),
    );
    let id = a.id;
    w.objects.insert(id, a);
    w.objects.insert(b.id, b);
    assert!(!w.admit_turret_turn(id, (0., 0.)));
    let yaw = w.objects[&id].turrets.turret_ai.turret_angle_deg;
    assert!(yaw > 0. && yaw < 45.);
    w.objects.get_mut(&id).unwrap().turrets.turret_ai.turret_angle_deg = 0.;
    assert!(w.admit_turret_turn(id, (yaw, 0.)));
}

fn parked_tanks(positions: &[(u32, f32, f32)]) -> GameLogic {
    let mut w = GameLogic::new();
    w.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    for &(id, x, yaw) in positions {
        let mut tank = actor(id, KindOf::Vehicle, Vec3::new(x, 0., 100.));
        tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        tank.turrets.turret_ai.turret_enabled = true;
        tank.turrets.turret_ai.turret_angle_deg = yaw;
        tank.turrets.turret_runtime.gun = Some(crate::assets::models::Barrel {
            art_angles: (0., 0.), pitches: true,
            pivot: Vec3::Z * 7., hinge: Vec3::Z * 7.,
            center: Vec3::new(16., 0., 7.), half: Vec3::new(13., 0.7, 0.7),
        });
        register_body(&mut w, tank);
    }
    w
}

#[test]
fn wall_pinned_tank_yields_no_distance_and_free_peer_takes_the_remainder() {
    for (left, right) in [(1, 2), (2, 1)] {
        let mut w = parked_tanks(&[(left, 100., 0.), (right, 157.6, 180.)]);
        register_body(&mut w, actor(3, KindOf::Structure, Vec3::new(96., 0., 100.)));
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        assert_eq!(w.objects[&ObjectId(left)].get_position().x, 100.);
        let x = w.objects[&ObjectId(right)].get_position().x;
        assert!((x - 158.).abs() < 0.001, "free peer stopped at {x}");
    }
}

#[test]
fn enclosed_tanks_clear_their_guns_without_moving_through_walls() {
    let mut w = parked_tanks(&[(1, 100., 0.), (2, 157.6, 180.)]);
    for (id, x) in [(3, 96.), (4, 161.6)] {
        register_body(&mut w, actor(id, KindOf::Structure, Vec3::new(x, 0., 100.)));
    }
    for (id, x) in [(5, 100.), (7, 157.6)] {
        for (key, z) in [(id, 94.), (id + 1, 106.)] {
            register_body(&mut w, actor(key, KindOf::Structure, Vec3::new(x, 0., z)));
        }
    }
    for _ in 0..12 {
        let before = w.objects[&ObjectId(1)].turrets.turret_ai.turret_angle_deg;
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        let ai = &w.objects[&ObjectId(1)].turrets.turret_ai;
        assert!((ai.turret_angle_deg - before).abs() <= ai.turret_turn_rate_rad.to_degrees() + 0.001);
    }
    let a = &w.objects[&ObjectId(1)];
    let b = &w.objects[&ObjectId(2)];
    assert_eq!(a.get_position(), Vec3::new(100., 0., 100.));
    assert_eq!(b.get_position(), Vec3::new(157.6, 0., 100.));
    let shape = |o: &Object| TrafficShape::new(Hull::of(o), o);
    assert_eq!(shape(a).attachment_push(shape(b)), Vec3::ZERO);
}

#[test]
fn parked_barrel_clears_structure_without_moving_the_building() {
    let mut w = parked_tanks(&[(1, 100., 0.)]);
    let wall = Vec3::new(130.6, 0., 100.);
    register_body(&mut w, actor(2, KindOf::Structure, wall));
    w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    assert_eq!(w.objects[&ObjectId(2)].get_position(), wall);
    let x = w.objects[&ObjectId(1)].get_position().x;
    assert!((x - 99.6).abs() < 0.001, "tank stopped at {x}");
}

#[test]
fn a_heap_of_friends_makes_room_and_then_rests() {
    // Dropped almost on top of each other. The middle ones must get out too.
    let rows: Vec<_> = (0..4).map(|i| (i + 1, 190. + 4. * i as f32, 0.)).collect();
    let mut w = parked_tanks(&rows);
    for id in 1..=4 { w.objects.get_mut(&ObjectId(id)).unwrap().owner_player_id = Some(1); }
    let hull = |w: &GameLogic, id| Hull::of(&w.objects[&ObjectId(id)]);
    for _ in 0..240 { w.update_owned_partition_with_effects(&mut Default::default()).unwrap(); }
    for a in 1..=4u32 {
        for b in a + 1..=4 {
            let (p, q) = (hull(&w, a), hull(&w, b));
            assert_eq!(p.separation(q, q.center - p.center), Vec3::ZERO, "{a} and {b} still overlap");
        }
    }
    let rest: Vec<_> = (1..=4).map(|id| w.objects[&ObjectId(id)].get_position()).collect();
    for _ in 0..30 { w.update_owned_partition_with_effects(&mut Default::default()).unwrap(); }
    for (i, at) in rest.iter().enumerate() {
        assert!(w.objects[&ObjectId(i as u32 + 1)].get_position().distance(*at) < 0.6, "still drifting");
    }
}

#[test]
fn parked_barrels_recover_without_chassis_contact_and_stop_at_the_tip() {
    let mut w = parked_tanks(&[(1, 100., 0.), (2, 157.6, 180.)]);
    let gap = |w: &GameLogic| w.objects[&ObjectId(2)].get_position().x
        - w.objects[&ObjectId(1)].get_position().x;
    let resolve = |w: &mut GameLogic| {
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    };
    w.objects.get_mut(&ObjectId(2)).unwrap().turrets.turret_ai.turret_pitch_deg = 45.;
    resolve(&mut w);
    assert!((gap(&w) - 57.6).abs() < 0.001);
    w.objects.get_mut(&ObjectId(2)).unwrap().turrets.turret_ai.turret_pitch_deg = 0.;
    resolve(&mut w);
    assert!((gap(&w) - 58.).abs() < 0.001, "gap {}", gap(&w));
    resolve(&mut w);
    assert!((gap(&w) - 58.).abs() < 0.001);
    // Friendly tanks can raise their guns to pass. Opposing traffic
    // must stop at the tip, but can still reverse out of contact.
    w.objects.get_mut(&ObjectId(1)).unwrap().owner_player_id = Some(1);
    w.objects.get_mut(&ObjectId(2)).unwrap().owner_player_id = Some(1);
    let a = &w.objects[&ObjectId(1)];
    let start = a.get_position();
    assert!(!w.sweep_travel(a, start + Vec3::X, Vec3::X).blocked);
    w.objects.get_mut(&ObjectId(2)).unwrap().owner_player_id = Some(2);
    let a = &w.objects[&ObjectId(1)];
    assert!(w.sweep_travel(a, start + Vec3::X, Vec3::X).blocked);
    assert!(!w.sweep_travel(a, start - Vec3::X, -Vec3::X).blocked);
}

#[test]
fn tracked_gun_clearance_turns_with_turret_and_leaves_reverse_open() {
    let mut a = actor(1, KindOf::Vehicle, Vec3::ZERO);
    a.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    a.turrets.turret_ai.turret_enabled = true;
    let mut b = actor(2, KindOf::Vehicle, Vec3::X * 6.);
    let shape = |o: &Object| TrafficShape::new(Hull::of(o), o);
    let peer = shape(&b);
    let (t, _) = shape(&a).hit(peer, Vec3::X * 10.).unwrap();
    assert!((t - 0.03).abs() < 0.001);
    assert!(shape(&a).hit(peer, -Vec3::X).is_none());
    b.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    b.turrets.turret_ai.turret_enabled = true;
    b.turrets.turret_ai.turret_angle_deg = 180.;
    b.set_position(Vec3::X * 8.);
    let (t, _) = shape(&a).hit(shape(&b), Vec3::X * 10.).unwrap();
    assert!((t - 0.06).abs() < 0.001);
    a.turrets.turret_ai.turret_angle_deg = -90.;
    assert!(shape(&a).hit(peer, Vec3::X).is_none());
    let side = actor(3, KindOf::Vehicle, -Vec3::Z * 7.);
    assert!(shape(&a).hit(shape(&side), -Vec3::Z * 0.5).is_some());
    a.turrets.turret_ai.turret_pitch_deg = 75.;
    assert!(shape(&a).hit(shape(&side), -Vec3::Z * 0.5).is_none());
}

#[test]
fn tread_on_wreck_requires_motion_and_grounded_contact() {
    use super::super::contact_policy::tread_on_wreck;
    let mut driver = actor(1, KindOf::Vehicle, Vec3::ZERO);
    driver.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    let mut wreck = actor(2, KindOf::Vehicle, Vec3::X);
    driver.movement.velocity = Vec3::X;
    assert!(!tread_on_wreck(&driver, &wreck));
    wreck.active_body_ledger.health.current = 0.;
    wreck.status.destroyed = true;
    assert!(tread_on_wreck(&driver, &wreck));
    driver.movement.velocity = Vec3::ZERO;
    assert!(!tread_on_wreck(&driver, &wreck));
    driver.movement.velocity = Vec3::X;
    wreck.set_position(Vec3::X * 30.);
    assert!(!tread_on_wreck(&driver, &wreck));
    wreck.set_position(Vec3::X);
    super::super::contact_policy::flatten_wreck(&mut wreck);
    assert!(!tread_on_wreck(&driver, &wreck));
}

#[test]
fn overshoot_checks_thin_rotated_buildings_and_flight_clearance() {
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut wall = actor(1, KindOf::Structure, Vec3::new(150., 0., 100.));
    wall.set_orientation(0.71);
    world.partition_manager.register_object_geometry(
        1,
        150.,
        100.,
        super::super::collide_dispatch::host_object_footprint(&wall),
    );
    world.objects.insert(wall.id, wall);
    let mut jet = actor(2, KindOf::Aircraft, Vec3::new(20., 6., 100.));
    let d = Vec3::X * 300.;
    for height in [6., 11.] {
        jet.set_position(jet.get_position().with_y(height));
        let end = jet.get_position() + d;
        let TravelStep {
            end: p,
            velocity: v,
            ..
        } = world.sweep_travel(&jet, end, d);
        if height < 10. {
            assert!((140.0..150.0).contains(&p.x), "{p:?}");
            assert!(v.length() < d.length());
        } else {
            assert_eq!(p, end);
        }
    }
    jet.set_position(Vec3::new(150., 50., 100.));
    let TravelStep { end: p, .. } =
        world.sweep_travel(&jet, Vec3::new(150., -40., 100.), -Vec3::Y * 90.);
    assert!((10.0..10.02).contains(&p.y), "{p:?}");
    assert!((world.contact_floor(&jet, p, 0.) - 10.).abs() < 0.001);
    assert_eq!(world.contact_floor(&jet, p + Vec3::X * 20., 0.), 0.);
    assert!((world.fall_support(&jet, p, p.y).1 - 10.).abs() < 0.001);
}

fn register_body(w: &mut GameLogic, obj: Object) {
    let p = obj.get_position();
    w.partition_manager.register_object_geometry(
        obj.id.0,
        p.x,
        p.z,
        super::super::collide_dispatch::host_object_footprint(&obj),
    );
    w.objects.insert(obj.id, obj);
}

#[test]
fn infantry_slides_off_a_vehicle_roof_and_resumes_falling() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let base = Vec3::new(100., 0., 100.);
    register_body(&mut world, actor(1, KindOf::Vehicle, base));
    let mut walker = actor(2, KindOf::Infantry, base + Vec3::Y * 12.);
    walker.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    for tick in 0..20 {
        let step = world.sweep_travel(&walker, walker.get_position() - Vec3::Y * 3., -Vec3::Y * 90.);
        if tick == 0 {
            assert!(step.blocked && step.end.y >= 10.);
        }
        if step.end.y < 10. {
            assert!((step.end - base).with_y(0.).length() >= 4.);
            return;
        }
        walker.set_position(step.end);
    }
    panic!("stationary roof trapped a falling walker");
}

#[test]
fn wreck_blocks_light_traffic_and_intercepts_a_fast_crusher_once() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut wreck = actor(1, KindOf::Vehicle, Vec3::new(100., 0., 100.));
    wreck.active_body_ledger.health.current = 0.;
    wreck.set_status_no_collisions(true);
    register_body(&mut world, wreck);
    let mut car = actor(2, KindOf::Vehicle, Vec3::new(40., 0., 100.));
    car.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    let end = Vec3::new(170., 0., 100.);
    let step = |w: &GameLogic, o: &Object| w.sweep_travel(o, end, Vec3::X * 130.);
    assert!(step(&world, &car).blocked);
    car.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    let contact = step(&world, &car);
    assert!(!contact.blocked && (96.0..100.).contains(&contact.end.x));
    let shell = world.objects.get_mut(&ObjectId(1)).unwrap();
    super::super::contact_policy::flatten_wreck(shell);
    assert!(shell.display.appearance.drawable_hidden && shell.active_body_ledger.front_crushed && shell.active_body_ledger.back_crushed);
    assert_eq!(step(&world, &car).end, end);
}

#[test]
fn slow_mixed_traffic_respects_floor_and_vehicle_priority() {
    use generals_sim::world_rules::MotionRules;
    for walking in [true, false] {
        for layer in [PathfindLayerEnum::Ground, PathfindLayerEnum::Top] {
            let mut world = GameLogic::new();
            let start = Vec3::new(100., 0., 100.);
            let make = |id, pos, walker| {
                let mut o = actor(
                    id,
                    if walker {
                        KindOf::Infantry
                    } else {
                        KindOf::Vehicle
                    },
                    pos,
                );
                o.motion.locomotor.loco_appearance = if walker {
                    LocomotorAppearance::LegsTwo
                } else {
                    LocomotorAppearance::WheelsFour
                };
                o.motion.pathfind_layer = layer as u8;
                o
            };
            let mover = make(1, start, walking);
            // Leave half a unit before impact. The tank extends two
            // units along X and this walker's shoulder radius is three.
            let parked = make(2, start + Vec3::X * 5.5, !walking);
            register_body(&mut world, parked);
            let step = |w: &GameLogic| w.sweep_travel(&mover, start + Vec3::X, Vec3::X);
            for rules in [MotionRules::Classic, MotionRules::Enhanced] {
                world.rules.motion_rules = rules;
                world.objects.get_mut(&ObjectId(2)).unwrap().motion.pathfind_layer = layer as u8;
                // Classic only sweeps fast traffic. At walking speed the
                // enhanced sweep makes the walker yield to the vehicle.
                assert_eq!(step(&world).blocked, walking && rules.enhanced(),
                    "walking={walking}, layer={layer:?}, rules={rules:?}");
                world.objects.get_mut(&ObjectId(2)).unwrap().motion.pathfind_layer =
                    PathfindLayerEnum::Bridge1 as u8;
                assert!(!step(&world).blocked);
            }
        }
    }
}

#[test]
fn airborne_sweep_catches_unsampled_tip_across_cell_boundary() {
    let mut world = GameLogic::new();
    let peer = actor(1, KindOf::Aircraft, Vec3::new(39.9, 50., 100.));
    register_body(&mut world, peer);
    let pos = Vec3::new(45., 50., 100.);
    let flyer = actor(2, KindOf::Aircraft, pos);
    // The peer extends to 41.9 but legacy COI only stamps x=37.9.
    let step = world.sweep_travel(&flyer, pos - Vec3::X * 1.2, -Vec3::X * 1.2);
    assert!(step.blocked && (43.9..43.92).contains(&step.end.x), "{step:?}");
}

#[test]
fn enhanced_traffic_preserves_nonparticipant_slots() {
    use generals_sim::world_rules::MotionRules;
    let mut world = GameLogic::new();
    for (id, kind, height) in [
        (1, KindOf::Aircraft, 60.),
        (2, KindOf::Vehicle, 0.),
        (3, KindOf::Aircraft, 0.),
        (4, KindOf::Aircraft, 90.),
    ] {
        let object = actor(id, kind, Vec3::new(100., height, 100.));
        world.objects.insert(object.id, object);
    }
    let ids = [1, 2, 3, 4].map(ObjectId);
    let order = |world: &GameLogic| {
        TravelPass::traffic_order(world, &ids, |id| *id).copied().collect::<Vec<_>>()
    };
    world.rules.motion_rules = MotionRules::Classic;
    assert_eq!(order(&world), ids);
    world.rules.motion_rules = MotionRules::Enhanced;
    assert_eq!(order(&world), [4, 2, 3, 1].map(ObjectId));
}

#[test]
fn opposing_flights_diverge_before_contact_without_losing_speed() {
    let mut w = GameLogic::new();
    w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    for (id, x, vx) in [(1, 100., 2.), (2, 140., -2.)] {
        let mut jet = actor(id, KindOf::Aircraft, Vec3::new(x, 50., 100.));
        jet.set_velocity_per_tick(Vec3::X * vx);
        register_body(&mut w, jet);
    }
    for id in [1, 2] {
        let jet = &w.objects[&ObjectId(id)];
        let v = jet.movement.velocity;
        let p = jet.get_position();
        let step = TravelPass::default().advance(&w, jet, p + jet.velocity_per_tick(), v);
        assert!(!step.blocked && step.velocity.z * v.x > 0.);
        assert_eq!(step.end.y, p.y);
        assert!(((step.end - p).length() - 2.).abs() < 0.0001);
        assert!((step.end - p - step.velocity / LOGIC_FRAMES_PER_SECOND).length() < 0.0001);
    }
}

#[test]
fn separated_or_controlled_flights_keep_course() {
    let mut w = GameLogic::new();
    w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let p = Vec3::new(100., 50., 100.);
    let v = Vec3::X * 2.;
    let mut lead = actor(1, KindOf::Aircraft, p + v * 8.);
    lead.set_velocity_per_tick(v);
    register_body(&mut w, lead);
    let mut jet = actor(2, KindOf::Aircraft, p);
    assert!(w.divert_flight(&jet, p + v, v).is_none());
    w.objects.get_mut(&ObjectId(1)).unwrap().set_velocity_per_tick(-v);
    assert!(w.divert_flight(&jet, p + v, v).is_some());
    jet.aircraft.jet_ai.landing_in_progress = true;
    assert!(w.divert_flight(&jet, p + v, v).is_none());
    jet.aircraft.jet_ai.landing_in_progress = false;
    jet.motion.blocking.ignored_obstacle_id = Some(ObjectId(1));
    assert!(w.divert_flight(&jet, p + v, v).is_none());
    jet.motion.blocking.ignored_obstacle_id = None;
    jet.set_position(p + Vec3::Y * 12.);
    assert!(w.divert_flight(&jet, jet.get_position() + v, v).is_none());
}

#[test]
fn reserve_the_whole_diversion_before_steering() {
    let mut w = GameLogic::new();
    w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let p = Vec3::new(100., 50., 100.);
    let v = Vec3::X * 2.;
    let jet = actor(2, KindOf::Aircraft, p);
    register_body(&mut w, actor(1, KindOf::Aircraft, p + v * 8.));
    // Right is clear for the first step, blocked before the encounter.
    register_body(
        &mut w,
        actor(3, KindOf::Structure, p + Vec3::new(9., 0., 9.)),
    );
    let step = w.divert_flight(&jet, p + v, v).unwrap();
    assert!(step.end.z < p.z && step.end.y == p.y);
}

#[test]
fn narrow_pass_uses_free_side_before_climbing() {
    let mut w = GameLogic::new();
    w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let p = Vec3::new(100., 50., 100.);
    let v = Vec3::X * 2.;
    let jet = actor(2, KindOf::Aircraft, p);
    register_body(&mut w, actor(1, KindOf::Aircraft, p + v * 5.));
    register_body(&mut w, actor(3, KindOf::Structure, p + Vec3::Z * 6.2));
    let step = w.divert_flight(&jet, p + v, v).unwrap();
    assert!(step.end.z < p.z && step.end.y == p.y);
    register_body(&mut w, actor(4, KindOf::Structure, p - Vec3::Z * 6.2));
    let step = w.divert_flight(&jet, p + v, v).unwrap();
    assert!(step.end.y > p.y && step.end.z == p.z && step.end.x == p.x);
}

#[test]
fn boxed_flight_yields_to_occupied_or_incoming_overhead_traffic() {
    for (offset, motion, should_climb) in [
        (Vec3::Y * 15., Vec3::ZERO, false),
        (Vec3::new(10., 15., 0.), Vec3::ZERO, false),
        (Vec3::new(0., 15., 24.), -Vec3::Z * 2., false),
        (Vec3::new(0., 15., 24.), Vec3::Z * 2., true),
        (Vec3::Y * 24., Vec3::ZERO, true),
    ] {
        let mut w = GameLogic::new();
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let p = Vec3::new(100., 50., 100.);
        let v = Vec3::X * 2.;
        let jet = actor(2, KindOf::Aircraft, p);
        register_body(&mut w, actor(1, KindOf::Aircraft, p + v * 5.));
        for (id, side) in [(3, -1.), (4, 1.)] {
            register_body(
                &mut w,
                actor(id, KindOf::Structure, p + Vec3::Z * side * 6.2),
            );
        }
        let mut overhead = actor(5, KindOf::Aircraft, p + offset);
        overhead.set_velocity_per_tick(motion);
        register_body(&mut w, overhead);
        let step = TravelPass::default().advance(&w, &jet, p + v, v);
        assert_eq!(
            step.end.y > p.y,
            should_climb,
            "{offset:?} {motion:?} {step:?}"
        );
        if !should_climb {
            assert_eq!(step.end.y, p.y);
            assert!(step.end.x < p.x + v.x && step.velocity.x < v.x);
        }
    }
}

#[test]
fn aircraft_crossing_an_entire_airframe_respects_altitude_and_exclusions() {
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let hovering = actor(1, KindOf::Aircraft, Vec3::new(150., 50., 100.));
    world.partition_manager.register_object_geometry(
        1,
        150.,
        100.,
        super::super::collide_dispatch::host_object_footprint(&hovering),
    );
    world.objects.insert(hovering.id, hovering);
    let mut plane = actor(2, KindOf::Aircraft, Vec3::new(20., 50., 100.));
    let d = Vec3::X * 300.;
    let cross = |o: &Object| world.sweep_travel(o, o.get_position() + d, d);
    let TravelStep {
        end: p,
        velocity: v,
        ..
    } = cross(&plane);
    assert!((145.9..146.).contains(&p.x), "{p:?}");
    assert_eq!(v, Vec3::ZERO);
    plane.motion.blocking.ignored_obstacle_id = Some(ObjectId(1));
    assert_eq!(cross(&plane), TravelStep::free(plane.get_position() + d, d));
    plane.motion.blocking.ignored_obstacle_id = None;
    plane.set_position(plane.get_position().with_y(61.));
    assert_eq!(cross(&plane), TravelStep::free(plane.get_position() + d, d));
}

#[test]
fn grounded_gravity_preserves_landing_input_without_reserving_a_second_path() {
    use crate::game_logic::object::MotionContact;
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    for (id, height, velocity, traces) in [
        (1, 0., -Vec3::Y * 0.15, 0),
        (2, 0., Vec3::Y * 0.15, 1),
        (3, 0.1, -Vec3::Y * 0.15, 1),
        (4, 0., Vec3::new(1., -0.15, 0.), 1),
    ] {
        let at = Vec3::new(50. * id as f32, height, 100.);
        let mut unit = actor(id, KindOf::Vehicle, at);
        unit.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        unit.motion.surface.ground_height = 0.;
        unit.motion.physics_motion.allow_to_fall = false;
        unit.set_velocity_per_tick(velocity);
        let expected = unit.motion_destination(world.timing.frame);
        register_body(&mut world, unit);
        let mut pass = TravelPass::default();
        let proposal = world.swept_motion_start(ObjectId(id), 0., &mut pass);
        assert!(matches!(proposal, MotionContact::Swept(0., p) if p == expected), "{id}");
        assert_eq!(pass.segments.len(), traces, "{id}");
    }
}

#[test]
fn rear_axle_can_turn_without_swinging_the_chassis_into_a_wall() {
    for blocked in [false, true] {
        let mut world = GameLogic::new();
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let from = Vec3::new(85., 12.5, 100.01);
        let mut car = actor(1, KindOf::Vehicle, from);
        car.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
        car.motion.locomotor.turn_pivot_offset = -0.5;
        car.set_orientation(0.);
        let id = car.id;
        register_body(&mut world, car);
        if blocked {
            let grid = &mut world.pathfinding_system.grid;
            grid.set_cell_obstacle(grid.world_to_grid(from - Vec3::Z), false, false);
        }
        world.rotate_owned_pivot_with_effects(
            id, from - Vec3::Z * 50., 0.05, 1, &mut Default::default(),
        ).unwrap();
        let car = &world.objects[&id];
        let end = car.get_position();
        assert!((car.get_orientation() - 0.05).abs() < 0.001);
        assert_eq!(from.y, end.y);
        assert_eq!(end.z >= 100., blocked, "{end:?}");
        assert!(world.pathfinding_system.grid.solid_contact(from, end, false).is_none());
    }
}

#[test]
fn deflection_off_a_rotated_wall_must_stay_on_open_ground() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let from = Vec3::new(85., 0., 100.1);
    let mut car = actor(1, KindOf::Vehicle, from);
    car.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    let mut wall = actor(2, KindOf::Structure, from + Vec3::new(5.6, 0., 2.8));
    wall.set_orientation(-std::f32::consts::FRAC_PI_4);
    register_body(&mut world, wall);
    let run = |w: &GameLogic| {
        TravelPass::default().advance(w, &car, from + Vec3::X * 2., Vec3::X * 60.)
    };
    let free = run(&world);
    assert!(free.end.z < 100., "{free:?}");
    let grid = &mut world.pathfinding_system.grid;
    grid.set_cell_obstacle(grid.world_to_grid(free.end), false, false);
    let guarded = run(&world);
    assert!(guarded.blocked && guarded.end.x > from.x, "{guarded:?}");
    assert!(world.pathfinding_system.grid.solid_contact(from, guarded.end, false).is_none());
}

#[test]
fn off_map_endpoints_cannot_skip_walls_or_pinched_corners() {
    let mut grid = PathfindingGrid::new(400., 400., 10.);
    let from = Vec3::new(5., 0., 5.);
    for p in [from + Vec3::X * 10., from + Vec3::Z * 10.] {
        grid.set_cell_obstacle(grid.world_to_grid(p), false, false);
    }
    for to in [Vec3::new(500., 0., 5.), Vec3::new(500., 0., 500.)] {
        let hit = grid.solid_contact(from, to, false).unwrap();
        assert!((9.9..10.).contains(&hit.x), "{hit:?}");
    }
}

#[test]
fn crossing_segments_respect_time_and_altitude_in_both_orders() {
    for (kind, peer) in [
        (KindOf::Aircraft, KindOf::Aircraft),
        (KindOf::Vehicle, KindOf::Vehicle),
        (KindOf::Infantry, KindOf::Infantry),
        (KindOf::Infantry, KindOf::Vehicle),
    ] {
        for reverse in [false, true] {
            for (x, y, blocked) in [(150., 0., true), (220., 0., false), (150., 30., false)] {
                let mut w = GameLogic::new();
                w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
                let height = if kind == KindOf::Aircraft { 50. } else { 0. };
                let mut paths = [
                    (actor(1, kind, Vec3::new(50., height, 150.)), Vec3::X * 200.),
                    (
                        actor(2, peer, Vec3::new(x, height + y, 50.)),
                        Vec3::Z * 200.,
                    ),
                ];
                if kind != peer {
                    paths[0].0.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
                    paths[1].0.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
                    for (actor, _) in &mut paths {
                        actor.owner_player_id = Some(1);
                    }
                }
                if reverse {
                    paths.reverse();
                }
                let mut pass = TravelPass::default();
                for (index, (mut o, v)) in paths.into_iter().enumerate() {
                    let target = o.get_position() + v;
                    let end = pass.advance(&w, &o, target, v).end;
                    if index == 1 && blocked {
                        let along = if reverse { end.x } else { end.z };
                        // The two boxes extend 2 along X and 3 along Z.
                        // In the mixed case the walker presents a radius
                        // of 3 in both directions, regardless of its yaw.
                        let limit = match (reverse, kind != peer) {
                            (false, _) => 144.,
                            (true, true) => 145.,
                            (true, false) => 146.,
                        };
                        assert!((limit - 0.1..limit).contains(&along), "{end:?}");
                    } else {
                        assert_eq!(end, target);
                    }
                    o.set_position(end);
                    w.objects.insert(o.id, o);
                }
            }
        }
    }
}

#[test]
fn a_structure_stops_overrun_before_the_tree_behind_it() {
    let mut w = GameLogic::new();
    w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut vehicle = actor(1, KindOf::Vehicle, Vec3::new(30., 0., 100.));
    vehicle.motion.collision.crusher_level = 2;
    let mut tree = actor(2, KindOf::Immobile, Vec3::new(130., 0., 100.));
    tree.display.collapse.topple_data = Some(Default::default());
    let mut wall = actor(3, KindOf::Structure, Vec3::new(90., 0., 100.));
    wall.team = Team::GLA;
    wall.motion.collision.crushable_level = 0;
    for o in [tree, wall] {
        w.partition_manager.register_object_geometry(
            o.id.0,
            o.get_position().x,
            100.,
            super::super::collide_dispatch::host_object_footprint(&o),
        );
        w.objects.insert(o.id, o);
    }
    let TravelStep {
        end,
        velocity: speed,
        blocked,
    } = w.sweep_travel(&vehicle, Vec3::new(280., 0., 100.), Vec3::X * 250.);
    assert!((85.9..86.).contains(&end.x), "{end:?}");
    assert!(blocked);
    assert_eq!(speed, Vec3::ZERO);
}

#[test]
fn opposing_ranks_take_opposite_sides_and_a_third_neighbor_cannot_lock_the_lane() {
    let mut w = GameLogic::new();
    let tank = |id, x, z, sign: f32| {
        let mut o = actor(id, KindOf::Vehicle, Vec3::new(x, 0., z));
        o.owner_player_id = Some(1);
        o.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        o.movement.velocity = Vec3::X * (40. * sign);
        o
    };
    register_body(&mut w, tank(1, 100., 100., 1.));
    register_body(&mut w, tank(2, 104., 100., -1.));
    let stride = |world: &GameLogic, id| {
        let o = &world.objects[&ObjectId(id)];
        super::super::crowd::Crowd::survey(world)
            .rank_course(o, o.movement.velocity.normalize()).unwrap()
    };
    let a = stride(&w, 1);
    let b = stride(&w, 2);
    assert!(a.z * b.z < 0. && a.x > 0. && b.x < 0., "{a:?}, {b:?}");
    register_body(&mut w, tank(3, 102., 104., -1.));
    for (id, sign) in [(1, 1.), (2, -1.)] {
        let v = stride(&w, id);
        assert!(v.x * sign > 0. && v.length() <= 1.0001);
    }
}

#[test]
fn fast_tread_cannot_skip_over_a_friendly_pedestrian() {
    let mut w = GameLogic::new();
    w.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut tank = actor(1, KindOf::Vehicle, Vec3::new(30., 0., 100.));
    tank.owner_player_id = Some(1);
    tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    tank.motion.collision.crusher_level = 3;
    let mut man = actor(2, KindOf::Infantry, Vec3::new(130., 0., 100.));
    man.owner_player_id = Some(1);
    man.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    man.motion.collision.crushable_level = 0;
    man.motion.collision.has_squish_collide = true;
    register_body(&mut w, man);
    let step = w.sweep_travel(&tank, Vec3::new(280., 0., 100.), Vec3::X * 250.);
    assert!(step.blocked && step.end.x <= 126.);
}

#[test]
fn armor_right_of_way_is_directional_and_never_overrides_ownership() {
    for (driver, parked, same_owner, crush) in [
        (2, 2, false, false),
        (2, 3, false, false),
        (3, 2, false, true),
        (3, 2, true, false),
    ] {
        let mut w = GameLogic::new();
        w.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut a = actor(1, KindOf::Vehicle, Vec3::new(30., 0., 100.));
        a.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        a.owner_player_id = Some(1);
        a.motion.collision.crusher_level = driver;
        a.motion.collision.crushable_level = driver;
        a.movement.velocity = Vec3::X * 250.;
        let mut b = actor(2, KindOf::Vehicle, Vec3::new(130., 0., 100.));
        b.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        b.owner_player_id = Some(if same_owner { 1 } else { 2 });
        b.motion.collision.crusher_level = parked;
        b.motion.collision.crushable_level = parked;
        // Bad content should never make a tank behave like a pedestrian.
        b.motion.collision.has_squish_collide = true;
        assert_eq!(a.can_crush_or_squish(&b, false), crush);
        register_body(&mut w, b);
        let step = w.sweep_travel(&a, Vec3::new(280., 0., 100.), a.movement.velocity);
        assert_eq!(step.blocked, !crush, "{driver} vs {parked}, same owner {same_owner}");
        if crush {
            assert!((130.0..134.0).contains(&step.end.x), "{:?}", step.end);
        } else {
            assert!(step.end.x <= 126., "{:?}", step.end);
        }
    }
}

#[test]
fn fast_vehicle_delivers_a_real_contact_before_it_passes_a_tree_or_infantry() {
    for tree in [false, true] {
        let mut w = GameLogic::new();
        // The original crush modules. Enhanced has run_over.rs instead.
        w.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut vehicle = actor(1, KindOf::Vehicle, Vec3::new(30., 0., 100.));
        vehicle.motion.collision.crusher_level = 2;
        vehicle.movement.velocity = Vec3::X * 250.;
        let mut target = actor(
            2,
            if tree {
                KindOf::Immobile
            } else {
                KindOf::Infantry
            },
            Vec3::new(130., 0., 100.),
        );
        target.team = Team::GLA;
        if tree {
            target.display.collapse.topple_data = Some(Default::default());
        } else {
            target.motion.collision.crushable_level = 0;
            target.motion.collision.has_squish_collide = true;
        }
        w.partition_manager.register_object_geometry(
            2,
            130.,
            100.,
            super::super::collide_dispatch::host_object_footprint(&target),
        );
        w.objects.insert(target.id, target);
        let id = vehicle.id;
        w.objects.insert(id, vehicle);
        let end = w.sweep_locomotor_step(
            id,
            Vec3::new(280., 0., 100.),
            false,
            &mut TravelPass::default(),
        );
        assert!((126.0..130.).contains(&end.x), "{end:?}");
        let mover = w.objects.get_mut(&id).unwrap();
        assert_eq!(mover.movement.velocity.x, 250.);
        assert!(!mover.motion.blocking.is_blocked);
        mover.set_position(end);
        assert!(
            super::super::collide_dispatch::host_geom_collides(
                &w.objects[&id],
                &w.objects[&ObjectId(2)]
            )
            .is_some()
        );
        w.try_physics_collide(id, ObjectId(2), 2.).unwrap();
        if tree {
            let fall = w.objects[&ObjectId(2)].display.collapse.topple_data.as_ref().unwrap();
            assert!(!fall.is_able_to_be_toppled() && fall.dir_x > 0.);
        } else {
            w.try_physics_collide(ObjectId(2), id, 2.).unwrap();
            assert!(!w.objects[&ObjectId(2)].is_alive());
        }
    }
}

#[test]
fn head_on_ground_traffic_cannot_swap_places() {
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut pass = TravelPass::default();
    for (id, x) in [(1, 40.), (2, 240.)] {
        let o = actor(id, KindOf::Vehicle, Vec3::new(x, 0., 100.));
        world.partition_manager.register_object_geometry(
            id,
            x,
            100.,
            super::super::collide_dispatch::host_object_footprint(&o),
        );
        world.objects.insert(o.id, o);
    }
    for (id, dx) in [(1, 250.), (2, -250.)] {
        let id = ObjectId(id);
        let goal = world.objects[&id].get_position() + Vec3::X * dx;
        let end = world.sweep_locomotor_step(id, goal, false, &mut pass);
        world.objects.get_mut(&id).unwrap().set_position(end);
    }
    let a = world.objects[&ObjectId(1)].get_position();
    let b = world.objects[&ObjectId(2)].get_position();
    assert!(a.x + 4. <= b.x, "{a:?} {b:?}");
}

#[test]
fn flight_legs_only_exempt_their_own_pad() {
    let mut w = GameLogic::new();
    w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    for (id, x) in [(1, 80.), (2, 160.)] {
        let wall = actor(id, KindOf::Structure, Vec3::new(x, 0., 100.));
        w.partition_manager.register_object_geometry(
            id,
            x,
            100.,
            super::super::collide_dispatch::host_object_footprint(&wall),
        );
        w.objects.insert(wall.id, wall);
    }
    let start = Vec3::new(30., 5., 100.);
    let to = start + Vec3::X * 240.;
    for landing in [false, true] {
        for helicopter in [false, true] {
            let mut jet = actor(3, KindOf::Aircraft, start);
            jet.motion.navigation.allow_invalid_position = true;
            if helicopter {
                w.logistics.airfields.helipad_motion.set_motion(
                    jet.id,
                    generals_sim::helipad_motion::HelipadMotion::new(
                        ObjectId(1),
                        start,
                        to,
                        landing,
                    ),
                );
            } else {
                w.logistics.airfields.helipad_motion.remove(jet.id);
                jet.work.producer_id = Some(ObjectId(1));
                jet.aircraft.jet_ai.takeoff_in_progress = !landing;
                jet.aircraft.jet_ai.landing_in_progress = landing;
            }
            let TravelStep {
                end, velocity: v, ..
            } = w.sweep_travel(&jet, to, to - start);
            assert!((155.9..156.).contains(&end.x), "{end:?}");
            assert_eq!(v, Vec3::ZERO);
        }
    }
}

#[test]
fn ridge_between_clear_endpoints_survives_long_steps_in_both_directions() {
    let a = Vec3::new(3., 5., 2.);
    let b = Vec3::new(1603., 5., 2.);
    for (start, end, x) in [(a, b, 795.), (b, a, 805.)] {
        let t = ridge_hit(start, end, |p| (10. - (p.x - 800.).abs()).max(0.)).unwrap();
        assert!((start.lerp(end, t).x - x).abs() < 0.001);
    }
}

#[test]
fn wall_slide_uses_the_rigid_solver_before_velocity_is_published() {
    let mut grid = PathfindingGrid::new(400., 400., 10.);
    let from = Vec3::new(95., 0., 105.);
    let wall = grid.world_to_grid(Vec3::new(105., 0., 105.));
    grid.set_cell_obstacle(wall, false, false);
    let mut car = actor(3, KindOf::Vehicle, from);
    car.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    car.set_physical_velocity(-Vec3::Z * 12.);
    car.set_loose(Vec3::ONE).velocity = Vec3::new(240., 0., 30.);
    let (stop, along) = grid.ground_contact(&car, from, from + car.velocity_per_tick()).unwrap();
    assert!(stop.x < 100.);
    assert_eq!(along, Vec3::Z * 30.);
}

#[test]
fn inertial_step_stops_at_a_grid_wall() {
    let mut w = GameLogic::new();
    w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let grid = &mut w.pathfinding_system.grid;
    grid.set_cell_obstacle(grid.world_to_grid(Vec3::new(105., 0., 105.)), false, false);
    let mut car = actor(3, KindOf::Vehicle, Vec3::new(20., 0., 105.));
    car.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    car.set_velocity_per_tick(Vec3::X * 250.);
    let id = car.id;
    w.objects.insert(id, car);
    let motion = w.swept_motion_start(id, 0., &mut TravelPass::default());
    w.drive_owned_contact_with_effects(
        id,
        motion,
        Object::step_motion_contact_with_effects,
        &mut Default::default(),
    )
    .unwrap();
    let p = w.objects[&id].get_position();
    assert!((97.9..98.).contains(&p.x), "{p:?}");
    assert_eq!(w.objects[&id].movement.velocity.x, 0.);
}

#[test]
fn crowded_sweep_keeps_the_wall_and_notices_a_new_arrival() {
    let mut w = GameLogic::new();
    let mut shroud = generals_sim::shroud::ShroudManager::new();
    shroud.init_shroud_grid_at_origin_with_cell_size([0., 0.], 160., 160., 40.).unwrap();
    w.partition_manager.configure_grid_from_shroud(&shroud);
    let at = Vec3::new(60., 0., 60.);
    for id in 1..=96 {
        let mut man = actor(id, KindOf::Infantry, at);
        man.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
        register_body(&mut w, man);
    }
    register_body(&mut w, actor(97, KindOf::Structure, at));
    let mut cells = WalkerCells::default();
    let mut obstacles = |world: &GameLogic| {
        let rows = world.partition_manager.cell_slice(1, 1).unwrap();
        cells.blockers(world, (1,1), rows, Exclusion::Walkers)
            .iter().map(|r| r.id).collect::<Vec<_>>()
    };
    assert_eq!(obstacles(&w), [97]);
    w.partition_manager.unregister_object(97);
    register_body(&mut w, actor(98, KindOf::Vehicle, at));
    assert_eq!(obstacles(&w), [98]);
}

#[test]
fn a_single_wall_stops_every_driver_regardless_of_its_place_in_a_dense_cell() {
    let mut w = GameLogic::new();
    w.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let mut shroud = generals_sim::shroud::ShroudManager::new();
    shroud.init_shroud_grid_at_origin_with_cell_size([0., 0.], 160., 160., 40.).unwrap();
    w.partition_manager.configure_grid_from_shroud(&shroud);
    let start = Vec3::new(50., 0., 60.);
    for id in 1..=130 {
        register_body(&mut w, actor(id, KindOf::Vehicle, start + Vec3::X * 20.));
    }
    register_body(&mut w, actor(131, KindOf::Structure, start + Vec3::X * 4.5));
    let mut pass = TravelPass::default();
    for id in 200..210 {
        let mut driver = actor(id, KindOf::Vehicle, start);
        driver.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
        let step = pass.advance(&w, &driver, start + Vec3::X, Vec3::X * 30.);
        assert!(step.blocked && (50.4..=50.5).contains(&step.end.x), "driver {id}: {:?}", step.end);
    }
}

#[test]
fn crowded_cell_bounds_keep_every_exact_contact() {
    let actors: Vec<_> = (0..256)
        .map(|i| {
            actor(
                i + 1,
                KindOf::Infantry,
                Vec3::new((i % 16) as f32 * 4., 0., (i / 16) as f32 * 4.),
            )
        })
        .collect();
    let mut pairs = 0;
    let mut admitted = 0;
    for (i, a) in actors.iter().enumerate() {
        let bounds = ContactBounds::of(a);
        for b in &actors[..i] {
            pairs += 1;
            if bounds.may_touch(b) {
                admitted += 1;
            } else {
                assert!(super::super::collide_dispatch::host_geom_collides(a, b).is_none());
            }
        }
    }
    let run = |filtered: bool| {
        let now = std::time::Instant::now();
        let mut count = 0;
        for (i, a) in actors.iter().enumerate() {
            let bounds = ContactBounds::of(a);
            for b in &actors[..i] {
                if (!filtered || bounds.may_touch(b))
                    && super::super::collide_dispatch::host_geom_collides(a, b).is_some()
                {
                    count += 1;
                }
            }
        }
        (count, now.elapsed())
    };
    let (reference, full) = run(false);
    let (actual, filtered) = run(true);
    assert_eq!(reference, actual);
    eprintln!(
        "Crowd bounds admitted {admitted}/{pairs}, {actual} contacts, full {full:?}, filtered {filtered:?}"
    );
    assert!(admitted > 0 && admitted < pairs / 8);
}

#[test]
fn an_infantry_sweep_fits_between_parked_tanks_but_still_hits_their_sides() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut walker = actor(1, KindOf::Infantry, Vec3::new(80., 0., 100.));
    walker.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    walker.owner_player_id = Some(1);
    let mut shape = *walker.geometry_info();
    shape.geom_type = crate::game_logic::HostGeometryType::Cylinder;
    shape.major_radius = 7.;
    shape.minor_radius = 7.;
    walker.set_geometry_shape(shape);
    let sweep = SweepBody::new(&world, &walker);
    assert_eq!(sweep.hull.half.x, super::super::contact_policy::walker_radius(&walker));
    assert_eq!(Hull::of(&walker).half.x, 7., "the targeting volume is unchanged");
    for (id, z) in [(2, 93.), (3, 107.)] {
        let mut tank = actor(id, KindOf::Vehicle, Vec3::new(100., 0., z));
        tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        tank.owner_player_id = Some(1);
        register_body(&mut world, tank);
    }
    let advance = |z| {
        let to = Vec3::new(120., 0., z);
        world.sweep_travel(&walker, to, to - walker.get_position())
    };
    assert!(!advance(100.).blocked);
    assert!(advance(110.).blocked);
    assert!(advance(90.).blocked);
}

#[test]
fn formation_orders_do_not_make_friendly_hulls_permeable() {
    use generals_sim::object::group_movement::MASS_ORDER;
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let start = Vec3::new(100., 0., 100.);
    let end = start + Vec3::X * 100.;
    let mut mover = actor(1, KindOf::Vehicle, start);
    mover.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    mover.owner_player_id = Some(1);
    mover.set_ai_state(AIState::Moving, 0, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    mover.motion.navigation.requested_destination = Some(end);
    let mut parked = actor(2, KindOf::Vehicle, start + Vec3::X * 4.5);
    parked.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    parked.owner_player_id = mover.owner_player_id;
    register_body(&mut world, parked);
    let sweep = |w: &GameLogic| w.sweep_travel(&mover, start + Vec3::X, Vec3::X * 30.);
    let normal = sweep(&world);
    assert!(normal.blocked && normal.end.x <= 100.5);
    world.logistics.field_operations.fieldcraft.room.assign((1..1 + MASS_ORDER as u32).map(|id| {
        (ObjectId(id), glam::Vec2::new(if id == 2 {104.5} else {end.x}, start.z))
    }));
    assert_eq!(sweep(&world), normal);

    // A previous pivot has put half a unit of the hull into its neighbor.
    let touching = start + Vec3::X;
    mover.set_position(touching);
    let push = world.sweep_travel(&mover, touching + Vec3::X, Vec3::X * 30.);
    assert!(push.blocked);
    assert_eq!(push.end, touching);
    let reverse = world.sweep_travel(&mover, start, -Vec3::X * 30.);
    assert!(!reverse.blocked);
    assert_eq!(reverse.end, start);
}
