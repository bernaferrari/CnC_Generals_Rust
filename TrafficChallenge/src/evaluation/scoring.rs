//! Keep a gradient even in a severe jam. The scale is the half-penalty point.
use super::*;

fn severity(x: f32, scale: f32) -> f32 {
    x / (x + scale)
}

pub(super) fn summarize(
    scene: &Scene,
    tracks: &[Track],
    contacts: Contacts,
    incidents: Vec<Incident>,
    field: FieldResult,
) -> Outcome {
    let mut groups = BTreeMap::new();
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
        let Some(goal) = start.goal else {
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
        let free_time = distance / scene.grid.speed(start.kind);
        let release = scene
            .rules
            .releases
            .iter()
            .find(|(g, _)| *g == start.group)
            .map_or(0, |x| x.1);
        let available = (scene.ticks.saturating_sub(release) as f32 * DT).max(DT);
        let legs = if scene.rules.shuttle {
            t.jobs.max(1)
        } else {
            1
        };
        // A commanded switchback is necessary travel, not a detour.
        let mut previous = start.pos;
        let mut required = 0.;
        for leg in scene
            .rules
            .orders
            .iter()
            .filter(|leg| leg.group == start.group)
        {
            required += previous.distance(goal + leg.from) + leg.from.distance(leg.to);
            previous = goal + leg.to;
        }
        direct += distance.max(required + previous.distance(goal)) * legs as f32;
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
        if completed {
            // A pedestrian pushed twenty units has moved four diameters.
            // Credit each arrival separately so a convoy cannot hide a victim.
            let length = 2. * scene.grid.half(start.kind).x;
            safe += 1. / (1. + t.pushed / (4. * length));
            group.settled += 1;
            settled += 1;
            let arrived = if scene.rules.shuttle {
                t.first_arrival.unwrap()
            } else {
                scene.ticks - t.still
            };
            last = last.max(arrived);
            settled_20s += usize::from(arrived <= 20 * HZ);
            on_time += usize::from(scene.rules.deadline.is_none_or(|d| arrived + HOLD <= d));
            let delay = ((arrived.saturating_sub(release) as f32 * DT - free_time) / available)
                .clamp(0., 1.);
            delayed += delay;
            if priority {
                urgent_credit += 1. - delay;
            }
        }
    }
    let parked = tracks.len() - ordered - field.independent;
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
    let score = if contacts.wall_ticks == 0 {
        100. * completion * (1. - penalty)
    } else {
        0.
    };
    Outcome {
        field,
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
