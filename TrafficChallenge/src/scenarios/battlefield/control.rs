use super::*;

/// Two temporary firing lines interrupt the armor's original advance. The
/// infantry are still on their first order, even while moving through armor.
pub(super) fn attack_move(layout: &mut Layout) -> Scene {
    let mut s = course("attack-move", 116, 78, 43);
    let end = vec2(1010., 345.);
    deploy(&mut s, Kind::Tank, 8, 2, 42., vec2(155., 345.), Some(end));
    deploy(
        &mut s,
        Kind::Infantry,
        24,
        6,
        10.,
        vec2(125., 535.),
        Some(vec2(980., 535.)),
    );
    let contact = 4 + layout.pick(3) as u32;
    let north = vec2(375., 175. + 10. * layout.pick(6) as f32);
    let south = vec2(690., 455. + 10. * layout.pick(7) as f32);
    post(&mut s, 0, contact..contact + 10, north - end);
    post(&mut s, 0, 19..31, south - end);
    // Keep the street open to foot traffic but break the direct tank sight line.
    for x in 50..55 {
        for y in 25..38 {
            s.grid.block(x, y);
        }
    }
    s
}

/// A drag of the mouse produces short-lived orders. The last click in
/// each burst is held long enough to reach. The second squad never changes.
pub(super) fn command_spam(layout: &mut Layout) -> Scene {
    let mut s = course("command-spam", 118, 79, 38);
    let end = vec2(1050., 340.);
    deploy(&mut s, Kind::Car, 15, 3, 36., vec2(150., 340.), Some(end));
    deploy(
        &mut s,
        Kind::Tank,
        8,
        2,
        42.,
        vec2(130., 560.),
        Some(vec2(990., 560.)),
    );
    for (second, hold_until, rally) in [(3, 14, vec2(445., 185.)), (15, 28, vec2(745., 495.))] {
        let mut start = second * HZ;
        for i in 0..8 {
            let x = rally.x + 30. * layout.pick(7) as f32 - 90.;
            let y = if i % 2 == 0 { 160. } else { 610. };
            let offset = vec2(x, y) - end;
            let until = start + 6 + layout.pick(10) as u32;
            s.rules.orders.push(OrderLeg {
                group: 0,
                start,
                end: until,
                from: offset,
                to: offset,
            });
            start = until;
        }
        let offset = rally - end;
        s.rules.orders.push(OrderLeg {
            group: 0,
            start,
            end: hold_until * HZ,
            from: offset,
            to: offset,
        });
    }
    s
}

/// Three tanks are parked across a single-file lane. Only each lateral bay
/// provides room to yield. These idle actors have no scripted commands.
pub(super) fn make_room(layout: &mut Layout) -> Scene {
    let mut s = course("make-room", 110, 69, 41);
    let bays = [
        41 + layout.pick(3),
        54 + layout.pick(3),
        67 + layout.pick(3),
    ];
    for (i, &mid) in bays.iter().enumerate() {
        let y = if i == 1 { 360. } else { 330. };
        deploy(
            &mut s,
            Kind::Tank,
            1,
            1,
            40.,
            vec2(10. * mid as f32 + 5., y),
            None,
        );
        s.agents.last_mut().unwrap().heading = (y - 345.).signum() * std::f32::consts::FRAC_PI_2;
    }
    for x in 32usize..78 {
        for y in 0..s.grid.height {
            let in_bay = bays.iter().enumerate().any(|(i, &mid)| {
                x.abs_diff(mid) <= 2
                    && if i == 1 {
                        (36..44).contains(&y)
                    } else {
                        (25..33).contains(&y)
                    }
            });
            if !in_bay && !(33..36).contains(&y) {
                s.grid.block(x, y);
            }
        }
    }
    deploy(
        &mut s,
        Kind::Tank,
        7,
        7,
        40.,
        vec2(165., 345.),
        Some(vec2(935., 345.)),
    );
    s
}

/// Orbit a drifting threat at a standoff distance. Rotating the formation
/// through each turn early can cut through the live exposure circle.
pub(super) fn kite(layout: &mut Layout) -> Scene {
    let mut s = course("kite", 114, 88, 49);
    let radius = 261. + 5. * layout.pick(5) as f32;
    let center = |t: f32| vec2(450. + t * 5., 440. + (t * 0.15).sin() * 35.);
    let point = |i: u32| {
        let angle = i as f32 * std::f32::consts::FRAC_PI_4;
        center(i as f32 * 5.) + Vec2::from_angle(angle) * radius
    };
    let end = point(8);
    deploy(&mut s, Kind::Car, 8, 4, 33., point(0), Some(end));
    for a in &mut s.agents {
        a.heading = (point(1) - point(0)).to_angle();
    }
    for i in 0..8 {
        leg(
            &mut s,
            0,
            i * 5..(i + 1) * 5,
            point(i) - end,
            point(i + 1) - end,
        );
    }
    let mut danger = Danger::default();
    for half in 0..80 {
        danger.move_to(
            &mut s,
            half * (HZ / 2),
            center(half as f32 * 0.5),
            radius - 71.,
        );
    }
    danger.clear(&mut s, 40 * HZ);
    s
}

/// A wide line must fold into a column before the long neck, spread to
/// the far-side rally line, then advance again at full frontage.
pub(super) fn squeeze(layout: &mut Layout) -> Scene {
    let mut s = course("squeeze", 128, 84, 56);
    let end = vec2(1140., 420.);
    deploy(&mut s, Kind::Tank, 16, 2, 47., vec2(170., 420.), Some(end));
    let row = 34 + layout.pick(14);
    divider(&mut s.grid, 45..68, |y| (row..row + 3).contains(&y));
    post(&mut s, 0, 0..39, vec2(875., 420.) - end);
    s
}

/// The first order lies in a disconnected region. Measure approach for
/// a fixed interval, then give the platoon reachable posts on its own bank.
pub(super) fn unreachable(layout: &mut Layout) -> Scene {
    let mut s = course("unreachable", 107, 78, 27);
    let wall = 56 + layout.pick(5);
    divider(&mut s.grid, wall..wall + 3, |_| false);
    let bank = vec2(10. * wall as f32 - 70., 465.);
    let start = vec2(145., 325.);
    let denied = vec2(850., 325.);
    deploy(&mut s, Kind::Tank, 12, 2, 42., start, Some(bank));
    for a in &mut s.agents {
        a.heading = (denied - start).to_angle();
    }
    s.redirect = Some(Redirect {
        tick: (7 + layout.pick(2) as u32) * HZ,
        initial_offset: denied - bank,
    });
    s
}
