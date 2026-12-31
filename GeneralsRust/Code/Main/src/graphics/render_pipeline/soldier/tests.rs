use super::*;

fn drive(ground: &dyn Fn(f32, f32) -> Option<f32>) -> Drive<'_> {
    Drive { motion: Motion {
        generation: 1, tick: 0., root: Vec3::ZERO, yaw: 0., scale: 1., velocity: Vec3::ZERO,
        engaged: false, target: None, fired: 0, health: 1., shove: [0.; 2], dead: false, ash: 0., scatter: Default::default(),
        airborne: false, prone: false, panic: false, loaded: false, act: Act::None, }, ground,
    }
}

const RANGER: (ObjectID, u32) = (ObjectID(7), 0);

fn world(root: Vec3) -> Mat4 {
    Mat4::from_translation(Vec3::new(root.x, root.z, root.y))
}

fn step(men: &mut Soldiers, key: (ObjectID, u32), outfit: &Outfit, d: &mut Drive<'_>) -> Option<Arc<Vec<Mat4>>> {
    d.tick += 0.5;
    men.pose(key, outfit, d, world(d.root))
}

fn flat(_: f32, _: f32) -> Option<f32> {
    Some(0.)
}

#[test]
fn held_shadow_contacts_follow_the_displayed_translation_and_turn() {
    let outfit = Outfit::of("AIRNGR_SKN").unwrap();
    let mut men = Soldiers::default();
    let mut d = drive(&flat);
    d.root = Vec3::new(38., -19., 0.);
    d.yaw = 0.4;
    let solved = world(d.root) * Mat4::from_rotation_y(-d.yaw);
    let first = men.pose(RANGER, &outfit, &d, solved).unwrap();
    let held = world(d.root + Vec3::new(3., 5., 0.)) * Mat4::from_rotation_y(-1.2);
    let original = men.contacts(RANGER).unwrap();
    for shown in [solved, held, solved] {
        let contacts = men.displayed_contacts(RANGER, shown).unwrap();
        let change = shown * solved.inverse();
        for ((contact, joint), old) in contacts.into_iter().zip([11, 14, 0, 2]).zip(original) {
            let expected = change.transform_point3(old);
            assert!(contact.abs_diff_eq(expected, 1e-4), "joint {joint}: {contact} vs {expected}");
        }
    }
    assert_eq!(men.solves, 1);
    // The earlier draw still owns the first buffer when the next solve arrives.
    d.tick += 1.;
    d.root += Vec3::new(3., 5., 0.);
    d.yaw = 1.2;
    let next = men.pose(RANGER, &outfit, &d, held).unwrap();
    assert!(!Arc::ptr_eq(&first, &next));
    let shown = men.displayed_contacts(RANGER, held).unwrap();
    for (contact, solved) in shown.into_iter().zip(men.contacts(RANGER).unwrap()) {
        assert!(contact.abs_diff_eq(solved, 1e-4));
    }
}

#[test]
fn a_running_foot_stays_where_it_was_planted() {
    let outfit = Outfit::of("AIRNGR_SKN").unwrap();
    let mut men = Soldiers::default();
    let mut d = drive(&flat);
    let mut slid = 0f32;
    let mut planted = 0;
    let mut last: Option<[Vec3; 2]> = None;
    for frame in 0..240 {
        d.root.x += 20. / 60.;
        step(&mut men, RANGER, &outfit, &mut d).unwrap();
        let feet = [11, 14].map(|i| men.bodies[&RANGER].frames[i].0);
        if frame > 120 && let Some(old) = last {
            for i in 0..2 {
                if feet[i].z < ANKLE + 0.05 && old[i].z < ANKLE + 0.05 {
                    planted += 1;
                    slid = slid.max((feet[i].x - old[i].x).abs());
                }
            }
        }
        last = Some(feet);
    }
    assert!(planted > 30, "both feet spend time on the ground: {planted}");
    assert!(slid < 0.06, "a planted foot slid {slid} in one frame");
}

#[test]
fn limbs_keep_their_length_and_the_rifle_finds_the_target() {
    let outfit = Outfit::of("UIRGRD_SKN").unwrap();
    for id in 0..12 {
        let key = (ObjectID(id), 0);
        let mut men = Soldiers::default();
        let mut d = drive(&flat);
        d.engaged = true;
        d.target = Some(Vec3::new(60., 25., 9.));
        for i in 0..90u64 {
            d.fired = i / 6;
            step(&mut men, key, &outfit, &mut d).unwrap();
            let f = &men.bodies[&key].frames;
            for (a, b, long) in [(3, 4, UPPER), (6, 7, UPPER), (9, 10, THIGH), (12, 13, THIGH), (10, 11, SHIN), (13, 14, SHIN)] {
                assert!((f[a].0.distance(f[b].0) - long).abs() < 0.02, "{a}-{b}");
            }
        }
        let gun = men.bodies[&key].frames[15];
        let line = (d.target.unwrap() - gun.0).normalize();
        assert!(gun.1.x_axis.dot(line) > 0.97, "muzzle {} wants {line}", gun.1.x_axis);
    }
}

#[test]
fn a_wound_shakes_the_body_and_leaves_the_rifle_up() {
    let outfit = Outfit::of("AIRNGR_SKN").unwrap();
    let mut men = Soldiers::default();
    let mut d = drive(&flat);
    d.engaged = true;
    d.target = Some(Vec3::new(80., 0., 9.));
    for _ in 0..60 {
        step(&mut men, RANGER, &outfit, &mut d);
    }
    d.health = 0.8;
    d.shove = [0.1, 0.];
    let mut most = 0f32;
    for _ in 0..12 {
        step(&mut men, RANGER, &outfit, &mut d);
        most = most.max(men.bodies[&RANGER].pitch.x.abs());
        assert!(men.bodies[&RANGER].aim > 0.95);
    }
    assert!(most > 0.05);
    for _ in 0..60 {
        step(&mut men, RANGER, &outfit, &mut d);
    }
    assert!(men.bodies[&RANGER].pitch.x.abs() < 0.01);
}

#[test]
fn frozen_redraws_hold_the_dropped_rifle_and_resume_the_same_fall() {
    let outfit = Outfit::of("AIRNGR_SKN").unwrap();
    let mut men = Soldiers::default();
    let mut uninterrupted = Soldiers::default();
    let mut d = drive(&flat);
    step(&mut men, RANGER, &outfit, &mut d).unwrap();
    uninterrupted.pose(RANGER, &outfit, &d, world(d.root)).unwrap();
    d.dead = true;
    d.health = 0.;
    // Twelve 60 Hz steps put the rifle just beyond its 0.18 s grip.
    for _ in 0..12 {
        step(&mut men, RANGER, &outfit, &mut d).unwrap();
        uninterrupted.pose(RANGER, &outfit, &d, world(d.root)).unwrap();
    }
    let held = men.bodies[&RANGER].frames;
    for _ in 0..30 {
        men.begin_draw();
        men.pose(RANGER, &outfit, &d, world(d.root)).unwrap();
        assert_eq!(men.bodies[&RANGER].frames, held);
    }
    step(&mut men, RANGER, &outfit, &mut d).unwrap();
    uninterrupted.pose(RANGER, &outfit, &d, world(d.root)).unwrap();
    assert_ne!(men.bodies[&RANGER].frames[15], held[15]);
    assert_eq!(men.bodies[&RANGER].frames, uninterrupted.bodies[&RANGER].frames);
}

#[test]
fn the_dead_fall_onto_the_slope_and_come_to_rest() {
    let hill = |x: f32, _: f32| Some(x * 0.3);
    for (id, speed) in [(1, 0.), (2, 20.), (3, 0.), (4, 0.), (5, 20.), (6, 0.)] {
        let key = (ObjectID(id), 0);
        let outfit = Outfit::of("NICNSC_SKN").unwrap();
        let mut men = Soldiers::default();
        let mut d = drive(&hill);
        for _ in 0..60 {
            d.root.x += speed / 60.;
            d.root.z = d.root.x * 0.3;
            step(&mut men, key, &outfit, &mut d);
        }
        d.dead = true;
        d.health = 0.;
        d.shove = [0.1, 0.];
        for _ in 0..420 {
            assert!(step(&mut men, key, &outfit, &mut d).unwrap().iter().all(|m| m.is_finite()));
        }
        let body = &men.bodies[&key];
        for (i, (p, _)) in body.frames.iter().enumerate().take(15) {
            let clear = p.z - p.x * 0.3;
            assert!((-0.8..4.5).contains(&clear), "{id}: joint {i} rests {clear} above the hill");
            assert!(p.distance(d.root) < 22., "{id}: joint {i} went {}", p.distance(d.root));
        }
        let rest = body.frames;
        assert!(body.fall.as_ref().unwrap().still >= 0.5, "{id} never settled");
        step(&mut men, key, &outfit, &mut d);
        assert_eq!(rest[1].0, men.bodies[&key].frames[1].0);
    }
}

#[test]
fn forgotten_men_leave_no_state() {
    let outfit = Outfit::of("AIRNGR_SKN").unwrap();
    let mut men = Soldiers::default();
    men.pose(RANGER, &outfit, &drive(&flat), Mat4::IDENTITY);
    men.begin_draw();
    assert_eq!(men.bodies.len(), 1);
    men.begin_draw();
    assert!(men.bodies.is_empty());
}

#[test]
#[ignore = "prints resting heights for tuning"]
fn resting_heights() {
    for id in 0..14 {
        let key = (ObjectID(id), 0);
        let outfit = Outfit::of("NICNSC_SKN").unwrap();
        let mut men = Soldiers::default();
        let mut d = drive(&flat);
        d.engaged = true;
        for _ in 0..200 { step(&mut men, key, &outfit, &mut d); }
        let b = &men.bodies[&key];
        eprintln!("{id} frames head aim {:.2} crouch {:.2} speed {:.2} hips {:.2}", b.aim, b.crouch, b.speed, b.frames[0].0.z);
        d.dead = true;
        d.health = 0.;
        d.shove = [0.1, 0.];
        let mut t = 0;
        while t < 500 && men.bodies[&key].fall.as_ref().is_none_or(|f| f.still < 0.5) { step(&mut men, key, &outfit, &mut d); t += 1; }
        let z: Vec<_> = [2, 1, 0, 4, 5, 7, 8, 10, 11, 13, 14].iter().map(|&i| (men.bodies[&key].frames[i].0.z * 10.).round() / 10.).collect();
        eprintln!("{id}: {t} frames head/chest/hip/elbL/hL/elbR/hR/kL/fL/kR/fR {z:?}");
    }
}

#[test]
fn the_rules_know_where_the_drawn_muzzle_is() {
    let mut wrong = String::new();
    for (skin, heavy, prone, barrel) in [
        ("UIRGRD_SKN", false, false, 7.4), ("AIRNGR_SKN", false, true, 7.2), ("NICNSCI_SKN", true, false, 7.),
    ] {
        let outfit = Outfit::of(skin).unwrap();
        for id in 0..8 {
            let key = (ObjectID(id), 0);
            let mut men = Soldiers::default();
            let mut d = drive(&flat);
            d.engaged = true;
            d.prone = prone;
            d.target = Some(Vec3::new(90., 0., 9.));
            for _ in 0..200 { step(&mut men, key, &outfit, &mut d); }
            let (at, turn) = men.bodies[&key].frames[JOINTS - 1];
            let tip = at + turn * Vec3::X * barrel;
            let [out, up, right] = crate::game_logic::gunnery::stance(id, heavy, prone);
            if tip.distance(Vec3::new(out, -right, up)) > 0.8 {
                wrong += &format!("{skin} {id} prone {prone}: drawn {tip:.2}, rule {out} {up} {right}\n");
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

#[test]
fn retained_pose_buffers_recycle_only_after_the_last_reader_finishes() {
    let outfit = Outfit::of("AIRNGR_SKN").unwrap();
    let mut men = Soldiers::default();
    let mut d = drive(&flat);
    let first = step(&mut men, RANGER, &outfit, &mut d).unwrap();
    let original = first.as_ref().clone();
    d.root.x += 1.;
    let second = step(&mut men, RANGER, &outfit, &mut d).unwrap();
    assert!(!Arc::ptr_eq(&first, &second));
    let reusable = second.as_ptr();
    drop(second);
    d.root.x += 1.;
    let third = step(&mut men, RANGER, &outfit, &mut d).unwrap();
    assert_eq!(reusable, third.as_ptr());
    assert_eq!(men.allocations, 2);
    d.root.x += 1.;
    let fourth = step(&mut men, RANGER, &outfit, &mut d).unwrap();
    assert!(!Arc::ptr_eq(&third, &fourth));
    assert_eq!(*first, original);
    assert_eq!(men.allocations, 3);
}
