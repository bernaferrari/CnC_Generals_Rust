//! Keep a gradient even in a severe jam. The scale is the half-penalty point.
use super::*;

pub(super) fn severity(x: f32, scale: f32) -> f32 {
    x / (x + scale)
}

/// Nominal self-propelled distance plus unavoidable service time. The
/// static reference cannot be inflated by taking a longer route.
fn trip_budget(scene: &Scene, start: &Agent, goal: Vec2, release: u32) -> (f32, f32) {
    use crate::Service;
    if let Some(link) = scene.rules.facility {
        let approach = start.pos.distance(link.entry);
        let crossing = link.entry.distance(link.exit);
        let depart = link.exit.distance(goal);
        let dwell = link.dwell as f32 * DT;
        match link.kind {
            Service::Supply => return (approach + 3. * crossing + depart, 4. * dwell),
            Service::Repair => return (approach + link.entry.distance(goal), dwell),
            Service::Transport if start.group == 0 => {
                let loads = (scene.agents.len() - 1).div_ceil(link.capacity.max(1) as usize) as f32;
                return (
                    approach + (2. * loads - 1.).max(0.) * crossing,
                    2. * loads * dwell,
                );
            }
            Service::Transport => {
                let ride = crossing / scene.grid.speed(crate::Kind::Car);
                return (approach + depart, 2. * dwell + ride);
            }
            Service::Tunnel | Service::Overpass => {}
        }
    }
    let speed = scene.grid.speed(start.kind);
    let mut wait = 0.;
    let mut previous = start.pos;
    let mut required = 0.;
    for leg in
        scene.rules.orders.iter().filter(|leg| {
            leg.group == start.group && leg.end > leg.start && leg.sampled(leg.end - 1)
        })
    {
        required += previous.distance(goal + leg.from) + leg.from.distance(leg.to);
        // A prompt arrival must still hold until the next order. Sweeping
        // clicks that never receive a scoring sample buy no delay allowance.
        let end = leg.end.saturating_sub(release) as f32 * DT;
        wait = f32::max(wait, end - required / speed);
        previous = goal + leg.to;
    }
    (
        (required + previous.distance(goal)).max(start.tolerance()),
        wait,
    )
}

pub(super) fn summarize(
    scene: &Scene,
    tracks: &[Track],
    contacts: Contacts,
    incidents: Vec<Incident>,
    field: FieldResult,
) -> Outcome {
    let mut groups = BTreeMap::new();
    let mut control = quality::Summary::default();
    let mut parked = 0;
    let mut safe = 0.;
    let mut unproductive = 0.;
    let (mut ordered, mut settled, mut settled_20s, mut last) = (0, 0, 0, 0);
    let (mut jam, mut turn, mut direct, mut travel, mut drift) = (0., 0., 0., 0., 0.);
    let (mut parked_away, mut progress, mut delayed) = (0, 0., 0.);
    let (mut longest, mut jerk, mut jobs_completed, mut capacity) = (0., 0., 0, 0.);
    let (mut urgent, mut urgent_credit, mut on_time) = (0, 0., 0);
    let duration = scene.ticks as f32 * DT;
    for (start, t) in scene.agents.iter().zip(tracks) {
        if Some(start.group) == scene.rules.independent {
            continue;
        }
        let life = scene
            .rules
            .lifetimes
            .iter()
            .find(|life| life.group == start.group);
        if life.is_some_and(|life| life.remove < scene.ticks) {
            continue;
        }
        let Some(goal) = start.goal else {
            parked += 1;
            drift += t.max_drift;
            parked_away += usize::from(t.last.distance(start.pos) > start.tolerance());
            continue;
        };
        let group = groups.entry(start.group).or_insert(Formation {
            group: start.group,
            ordered: 0,
            settled: 0,
        });
        group.ordered += 1;
        ordered += 1;
        unproductive += t.unproductive_ticks as f32 * DT;
        jam += t.stalled_ticks as f32 * DT;
        longest += t.longest_stall as f32 * DT;
        turn += t.turn.to_degrees();
        jerk += t.jerk / scene.ticks as f32;
        let distance = start.pos.distance(goal).max(start.tolerance());
        let release = scene
            .rules
            .releases
            .iter()
            .find(|(g, _)| *g == start.group)
            .map_or(0, |x| x.1)
            .max(life.map_or(0, |life| life.spawn));
        let available = (scene.ticks.saturating_sub(release) as f32 * DT).max(DT);
        let legs = if scene.rules.shuttle {
            t.jobs.max(1)
        } else {
            1
        };
        let (leg_distance, required_wait) = trip_budget(scene, start, goal, release);
        let free_time = leg_distance / scene.grid.speed(start.kind) + required_wait;
        direct += leg_distance * legs as f32;
        travel += t.travel;
        let completed = if scene.rules.shuttle {
            t.jobs > 0
        } else {
            t.still >= HOLD
        };
        progress += if completed {
            1.
        } else {
            (1. - t.last.distance(goal) / distance).clamp(0., 1.)
        };
        if scene.rules.shuttle {
            jobs_completed += t.jobs;
            capacity += (available / (free_time + HOLD as f32 * DT)).max(1.);
        }
        let priority = scene.rules.priority == Some(start.group);
        urgent += usize::from(priority);
        let arrived = if !completed {
            scene.ticks
        } else if scene.rules.shuttle {
            t.first_arrival.unwrap()
        } else {
            scene.ticks - t.still
        };
        let elapsed = arrived.saturating_sub(release) as f32 * DT;
        let excess = (elapsed - free_time).max(0.);
        if let Some(life) = life {
            control.spawn(t.appeared, life.spawn, scene.ticks);
        }
        control.add(start.group, t, excess);
        if completed {
            // A pedestrian pushed twenty units has moved four diameters.
            // Credit each arrival separately so a convoy cannot hide a victim.
            let length = 2. * scene.grid.half(start.kind).x;
            safe += 1. / (1. + t.pushed / (4. * length));
            group.settled += 1;
            settled += 1;
            last = last.max(arrived);
            settled_20s += usize::from(arrived <= 20 * HZ);
            on_time += usize::from(scene.rules.deadline.is_none_or(|d| arrived + HOLD <= d));
            let delay = ((elapsed - free_time) / available).clamp(0., 1.);
            delayed += delay;
            if priority {
                urgent_credit += 1. - delay;
            }
        }
    }
    let n = ordered.max(1) as f32;
    let jam_s_per_unit = jam / n;
    let unproductive_s_per_unit = unproductive / n;
    let recovery_s = longest / n;
    let jerk_per_unit = jerk / n;
    let turn_deg_per_unit = turn / n;
    let detour = travel / direct.max(1.);
    let overlap_pair_s = contacts.accumulated as f32 * DT;
    let parked_peak_mean = drift / parked.max(1) as f32;
    let formations: Vec<_> = groups.into_values().collect();
    let rates = formations
        .iter()
        .map(|g| g.settled as f32 / g.ordered as f32);
    let worst_formation = rates.clone().reduce(f32::min).unwrap_or(0.);
    let mean_formation = rates.sum::<f32>() / formations.len().max(1) as f32;
    let safe_arrivals = safe / n;
    let mut completion = 0.10 * settled as f32 / n
        + 0.40 * safe_arrivals
        + 0.20 * mean_formation
        + 0.20 * worst_formation
        + 0.10 * progress / n;
    if scene.rules.shuttle {
        let throughput = (jobs_completed as f32 / capacity.max(1.)).min(1.);
        completion = 0.30 * completion + 0.70 * throughput;
    }
    let priority_fraction = if urgent == 0 {
        1.
    } else {
        urgent_credit / urgent as f32
    };
    let escort_fraction = if contacts.escort_samples == 0 {
        1.
    } else {
        contacts.near_escort as f32 / contacts.escort_samples as f32
    };
    let on_time_fraction = if scene.rules.deadline.is_some() {
        on_time as f32 / n
    } else {
        1.
    };
    // Smoothly reduce credit when a whole formation is sacrificed.
    completion *= 0.72 + 0.28 * (worst_formation / 0.25).min(1.);
    completion *= field.credit()
        * (0.65 + 0.35 * priority_fraction)
        * (0.70 + 0.30 * escort_fraction)
        * (0.5 + 0.5 * on_time_fraction);
    let correction_per_unit = contacts.correction_distance as f32 / n;
    let penalty = 0.12 * delayed / n
        + 0.08 * severity(unproductive_s_per_unit, 4.)
        + 0.04 * severity((recovery_s - 2.).max(0.), 3.)
        + 0.05 * severity((detour - 1.).max(0.), 0.5)
        + 0.06 * severity(turn_deg_per_unit, 540.)
        + 0.04 * severity(jerk_per_unit, 900.)
        + 0.06 * severity(correction_per_unit, 32.)
        + 0.10 * severity(overlap_pair_s / n, 6.)
        + 0.10 * severity(contacts.residual as f32 / n, 0.15)
        + 0.05 * severity(parked_peak_mean, 16.)
        + 0.05 * parked_away as f32 / parked.max(1) as f32;
    let control = control.finish(
        ordered == settled
            && contacts.wall_ticks == 0
            && contacts.residual == 0
            && parked_away == 0
            && field.independent_settled == field.independent
            && field.service_fraction.is_none_or(|fraction| fraction >= 1.),
    );
    let score = if contacts.wall_ticks == 0 {
        control.score * completion * (1. - penalty)
    } else {
        0.
    };
    Outcome {
        field,
        control,
        safe_arrivals,
        formations,
        worst_formation,
        ordered,
        parked,
        settled,
        missed: ordered - settled,
        settled_20s,
        last_arrival_s: (ordered == settled).then_some(last as f32 * DT),
        jam_s_per_unit,
        unproductive_s_per_unit,
        recovery_s,
        jerk_per_unit,
        turn_deg_per_unit,
        detour,
        overlap_pair_s,
        correction_per_unit,
        final_overlaps: contacts.residual,
        parked_peak_mean,
        parked_away,
        wall_ticks: contacts.wall_ticks,
        jobs_completed,
        jobs_per_minute: jobs_completed as f32 * 60. / duration,
        escort_fraction,
        priority_fraction,
        on_time_fraction,
        incidents,
        score,
    }
}

#[test]
fn severe_jams_keep_a_measurable_gradient() {
    for scale in [4., 6., 540.] {
        let mut prev = 0.;
        for x in [1., 3., 10., 50., 500., 5000.] {
            let v = severity(x * scale, scale);
            assert!(v > prev && v < 1.);
            prev = v;
        }
    }
}

#[test]
fn demand_time_excludes_clicks_and_includes_compulsory_holds_after_release() {
    use crate::scenarios::{OrderLeg, build};
    let mut s = build("open", 0).unwrap();
    let a = s.agents[0];
    let goal = a.goal.unwrap();
    let delta = goal - a.pos;
    let release = 3 * HZ;
    let destination = OrderLeg {
        group: a.group,
        start: release,
        end: release + 20 * HZ,
        from: -delta * 0.5,
        to: -delta * 0.5,
    };
    // Multiple short, impossible mouse positions must not inflate distance.
    s.rules.orders.push(OrderLeg {
        end: release + HZ - 1,
        from: Vec2::Y * 900.,
        to: Vec2::Y * 900.,
        ..destination
    });
    assert_eq!(trip_budget(&s, &a, goal, release), (delta.length(), 0.));
    s.rules.orders.push(OrderLeg {
        start: release + HZ,
        ..destination
    });
    let (length, wait) = trip_budget(&s, &a, goal, release);
    assert_eq!(length, delta.length());
    assert!((wait - 15.).abs() < 0.001);
    // A moving post travels the same distance and cannot be finished early.
    s.rules.orders[1].from = -delta;
    assert_eq!(trip_budget(&s, &a, goal, release), (length, wait));
}

#[test]
fn passenger_cannot_be_charged_for_walking_the_ferry_crossing() {
    use crate::{Facility, Kind, Service};
    let mut s = crate::scenarios::build("open", 0).unwrap();
    let a = s.agents[0];
    let goal = a.goal.unwrap();
    s.rules.facility = Some(Facility {
        kind: Service::Transport,
        entry: a.pos + 60. * Vec2::X,
        exit: goal - 60. * Vec2::X,
        radius: 32.,
        dwell: HZ,
        capacity: 10,
    });
    let passenger = Agent {
        group: 1,
        kind: Kind::Infantry,
        ..a
    };
    let (walk, wait) = trip_budget(&s, &passenger, goal, 0);
    assert_eq!(walk, 120.);
    assert_eq!(wait, 7.);
    let (drive, dwell) = trip_budget(&s, &a, goal, 0);
    assert_eq!(drive, 1140.);
    assert_eq!(dwell, 4.);
}
