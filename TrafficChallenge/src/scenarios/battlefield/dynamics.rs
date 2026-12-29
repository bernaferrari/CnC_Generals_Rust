use super::*;

/// Move the four sections out of a marked assembly point before impact.
/// Fire then spreads across the previous approach before it burns out.
pub(super) fn artillery(layout: &mut Layout) -> Scene {
    let mut s = course("artillery", 116, 88, 43);
    let strike = vec2(410. + layout.pick(6) as f32 * 10., 425.);
    let scatter = 11 + layout.pick(3) as u32;
    for (group, direction) in [vec2(-1., -1.), vec2(-1., 1.), vec2(1., -1.), vec2(1., 1.)]
        .into_iter()
        .enumerate()
    {
        let offset = 28. * direction;
        let end = vec2(910., 425.) + offset;
        deploy(
            &mut s,
            Kind::Infantry,
            16,
            4,
            10.,
            vec2(160., 425.) + offset,
            Some(end),
        );
        post(&mut s, group as u16, 0..scatter, strike + offset - end);
        post(
            &mut s,
            group as u16,
            scatter..scatter + 8,
            strike + direction * 153. - end,
        );
    }
    let mut danger = Danger::default();
    for time in 0..7 {
        let center = strike - 5. * time as f32 * Vec2::X;
        danger.move_to(
            &mut s,
            (scatter + 3 + time) * HZ,
            center,
            105. + 8. * time as f32,
        );
    }
    danger.clear(&mut s, (scatter + 10) * HZ);
    s
}

fn spawn(s: &mut Scene, tick: u32) {
    s.rules.lifetimes.push(Lifetime {
        group: s.agents.last().unwrap().group,
        spawn: tick,
        remove: u32::MAX,
    });
}

/// New recruits arrive from opposite edges and join a formation already
/// on the march. Each gets a moving rendezvous before the final order.
pub(super) fn reinforcements(layout: &mut Layout) -> Scene {
    let mut s = course("reinforcements", 132, 96, 46);
    let end = vec2(1150., 480.);
    let march = |t: u32| vec2(160. + 27. * t as f32, 480.);
    deploy(&mut s, Kind::Tank, 12, 3, 41., march(0), Some(end));
    leg(&mut s, 0, 0..32, march(0) - end, march(32) - end);
    for (group, delay, side) in [(1, 3, -1.), (2, 12, 1.)] {
        let enter = delay + layout.pick(3) as u32;
        let meet = enter + 8;
        let offset = vec2(0., side * 180.);
        let approach = march(meet) + vec2(0., side * 375.);
        deploy(&mut s, Kind::Car, 12, 4, 34., approach, Some(end + offset));
        spawn(&mut s, enter * HZ);
        post(&mut s, group, enter..meet, march(meet) - end);
        leg(&mut s, group, meet..32, march(meet) - end, march(32) - end);
    }
    s
}

/// An independently driven scout is lost in the middle of a one-tank
/// street. The main column must turn back to the northern bypass.
pub(super) fn wreck(layout: &mut Layout) -> Scene {
    let mut s = course("wreck", 120, 80, 53);
    let north = 12 + layout.pick(6);
    divider(&mut s.grid, 42..74, |y| {
        (north..north + 8).contains(&y) || (38..41).contains(&y)
    });
    deploy(
        &mut s,
        Kind::Tank,
        1,
        1,
        40.,
        vec2(425., 395.),
        Some(vec2(1130., 395.)),
    );
    s.rules.independent = Some(0);
    s.rules.leave_wrecks = true;
    s.rules.lifetimes.push(Lifetime {
        group: 0,
        spawn: 0,
        remove: (4 + layout.pick(2) as u32) * HZ,
    });
    deploy(
        &mut s,
        Kind::Tank,
        15,
        5,
        41.,
        vec2(215., 395.),
        Some(vec2(960., 395.)),
    );
    s
}

/// Spawn new production on the same pair of pads. If the previous pair
/// is still in the way the referee delays that wave, never overlapping it.
pub(super) fn factory_rush(layout: &mut Layout) -> Scene {
    let mut s = course("factory-rush", 132, 87, 53);
    let interval = 57 + layout.pick(13) as u32;
    let mid = 40 + layout.pick(5);
    divider(&mut s.grid, 34..43, |y| (mid - 4..mid + 5).contains(&y));
    for wave in 0..10 {
        for (line, kind) in [Kind::Tank, Kind::Car].into_iter().enumerate() {
            let side = if line == 0 { -1. } else { 1. };
            let pad = vec2(120., 435. + side * 135.);
            // Clear the exit first. Earlier production parks at the far
            // end, so a late wave never needs to pass through settled hulls.
            let goal = vec2(1180. - 44. * wave as f32, 435. - side * 95.);
            deploy(&mut s, kind, 2, 1, 44., pad, Some(goal));
            spawn(&mut s, wave * interval + line as u32 * (HZ / 2));
        }
    }
    s
}

/// A temporary low-grip surface slows the direct road for wheeled units
/// much more than for tracks. A longer, firm road carries oncoming traffic.
pub(super) fn slick(layout: &mut Layout) -> Scene {
    let mut s = course("slick", 124, 80, 43);
    let high = 13 + layout.pick(6);
    divider(&mut s.grid, 41..80, |y| {
        (high..high + 9).contains(&y) || (33..50).contains(&y)
    });
    deploy(
        &mut s,
        Kind::Car,
        20,
        4,
        34.,
        vec2(145., 395.),
        Some(vec2(1060., 395.)),
    );
    deploy(
        &mut s,
        Kind::Tank,
        12,
        3,
        43.,
        vec2(1030., 610.),
        Some(vec2(200., 610.)),
    );
    let y = (high as f32 + 4.5) * s.grid.cell;
    deploy(
        &mut s,
        Kind::Car,
        9,
        3,
        29.,
        vec2(1030., y),
        Some(vec2(150., y)),
    );
    s.rules.independent = Some(2);
    let width = s.grid.width;
    let cells: Vec<_> = (33..50)
        .flat_map(|y| (41..80).map(move |x| y * width + x))
        .collect();
    for (time, ground) in [
        (2 + layout.pick(2) as u32, Ground::Mud),
        (13 + layout.pick(6) as u32, Ground::Firm),
    ] {
        s.rules.ground_changes.push(GroundChange {
            tick: time * HZ,
            cells: cells.clone(),
            ground,
        });
    }
    s
}
