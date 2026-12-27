use super::*;

/// Minimum penetration along either box’s axes. Nonpositive means apart.
fn sunk(a: (Vec2, f32, Vec2), b: (Vec2, f32, Vec2)) -> f32 {
    let axes = |turn: f32| {
        let x = Vec2::new(turn.cos(), -turn.sin());
        [x, x.perp()]
    };
    let (ax, bx) = (axes(a.1), axes(b.1));
    ax.into_iter()
        .chain(bx)
        .map(|n| {
            let span = |axes: [Vec2; 2], half: Vec2| {
                half.x * axes[0].dot(n).abs() + half.y * axes[1].dot(n).abs()
            };
            span(ax, a.2) + span(bx, b.2) - (a.0 - b.0).dot(n).abs()
        })
        .fold(f32::INFINITY, f32::min)
}

// Members may trade places, but a spot in the opposing column or in a
// superseded order does not count as arriving at this squad's destination.
pub(super) struct FormationGoals {
    posts: crate::game_logic::fieldcraft::PositionIndex,
    active: FxHashMap<ObjectId, Vec2>,
}

impl FormationGoals {
    fn new(actors: &[Actor]) -> Self {
        let posts = actors
            .iter()
            .filter_map(|a| {
                let p = a.goal?;
                Some((a.squad as u32, a.id, Vec3::new(p.x, 0., p.y)))
            })
            .collect::<Vec<_>>()
            .into();
        Self {
            posts,
            active: FxHashMap::default(),
        }
    }

    pub(super) fn at_finish(friendly: &[Actor], world: &GameLogic) -> Self {
        let mut goals = Self::new(friendly);
        // The order may have traded places during the crossing. At the last
        // tick a unit that still has an active formation order must reach its
        // own post. A nearby teammate's slot cannot hide a blocked approach.
        for actor in friendly
            .iter()
            .filter(|a| a.track.last().is_some_and(|t| t.2))
        {
            if let Some(post) = world
                .host_object(actor.id)
                .and_then(|o| o.requested_destination)
                && world.is_formation_post(actor.id, post)
            {
                goals.active.insert(actor.id, post.xz());
            }
        }
        goals
    }

    pub(super) fn distance(&self, actor: &Actor) -> f32 {
        let (Some(&(at, ..)), Some(_)) = (actor.track.last(), actor.goal) else {
            return f32::INFINITY;
        };
        if let Some(post) = self.active.get(&actor.id) {
            return at.distance(*post);
        }
        self.posts
            .nearest(actor.squad as u32, at, f32::INFINITY)
            .map_or(f32::INFINITY, |b| b.2)
    }
}

/// Pair-ticks and pairs still overlapping at the finish, each ordered
/// as [vehicle–vehicle, vehicle–infantry].
fn overlaps(actors: &[Actor], ticks: usize) -> ([usize; 2], [usize; 2]) {
    const CELL_SIZE: f32 = 50.;
    const SAMPLE_TICKS: usize = HZ / 10;

    let mut clash = [0usize; 2];
    let mut rest = [0usize; 2];
    // Every counted pair contains a vehicle. Insert men first, then
    // query each hull against prior arrivals only. Use the original
    // 50-unit broad phase in both dimensions, including cell boundaries.
    let mut cells = FxHashMap::<(i32, i32), Vec<&Actor>>::default();
    let order: Vec<_> = actors
        .iter()
        .filter(|a| a.man)
        .chain(actors.iter().filter(|a| !a.man))
        .collect();
    // Sample at the end of each three-tick window. Even a partial window
    // must score the final pose, and only the ticks actually simulated.
    for start in (0..ticks).step_by(SAMPLE_TICKS) {
        let end = (start + SAMPLE_TICKS).min(ticks);
        let t = end - 1;
        for bucket in cells.values_mut() {
            bucket.clear();
        }
        for &a in &order {
            let p = a.track[t];
            let v = (p.0 / CELL_SIZE).floor();
            let (x, y) = (v.x as i32, v.y as i32);
            if !a.man {
                let nearby = (y - 1..=y + 1)
                    .flat_map(|row| (x - 1..=x + 1).map(move |col| (col, row)))
                    .filter_map(|cell| cells.get(&cell))
                    .flatten();
                for b in nearby {
                    let q = b.track[t];
                    if p.0.distance_squared(q.0) > CELL_SIZE * CELL_SIZE {
                        continue;
                    }
                    if sunk((p.0, p.1, a.half), (q.0, q.1, b.half)) > 1.5 {
                        let kind = usize::from(b.man);
                        clash[kind] += end - start;
                        if end == ticks {
                            rest[kind] += 1;
                            if std::env::var_os("LAB_TAIL").is_some() {
                                eprintln!(
                                    "unresolved overlap {:?} at {:?} with {:?} at {:?}",
                                    a.id, p, b.id, q
                                );
                            }
                        }
                    }
                }
            }
            cells.entry((x, y)).or_default().push(a);
        }
    }
    (clash, rest)
}

fn seconds(ticks: usize) -> f32 {
    ticks as f32 / HZ as f32
}

impl Actor {
    pub(super) fn turn_radians(&self) -> f32 {
        use std::f32::consts::TAU;

        self.track
            .windows(2)
            .map(|pair| {
                let delta = (pair[1].1 - pair[0].1).abs() % TAU;
                delta.min(TAU - delta)
            })
            .sum()
    }

    pub(super) fn path_length(&self, from: usize, to: usize) -> f32 {
        self.track[from..to]
            .windows(2)
            .map(|pair| pair[0].0.distance(pair[1].0))
            .sum()
    }

    fn jam_ticks(&self, first: usize) -> usize {
        // Allow one second to get going, then measure progress over half a second.
        const WINDOW: usize = HZ / 2;
        (first + HZ + WINDOW..self.track.len())
            .filter(|&tick| {
                let (at, _, moving) = self.track[tick];
                moving && at.distance(self.track[tick - WINDOW].0) < 1.
            })
            .count()
    }
}

#[derive(Default)]
struct MotionTotals {
    jam_ticks: usize,
    traveled: f32,
    direct: f32,
    shoved: f32,
}

impl MotionTotals {
    fn record(&mut self, actor: &Actor, scene: &Scene, first: usize) {
        let mut orders = scene
            .orders
            .iter()
            .filter(|order| order.1.contains(&actor.squad))
            .map(|order| order.0 as usize)
            .peekable();
        if orders.peek().is_none() {
            self.shoved += actor.path_length(first, actor.track.len());
            return;
        }

        // A changed order starts a new leg. Compare each leg with its own
        // straight-line distance so reversing direction incurs no penalty.
        while let Some(from) = orders.next() {
            let to = orders.peek().copied().unwrap_or(actor.track.len());
            self.traveled += actor.path_length(from, to);
            self.direct += actor.track[from].0.distance(actor.track[to - 1].0);
        }
        self.jam_ticks += actor.jam_ticks(first);
    }
}

// All scenes share the jam and detour limits. Only ordinary formations
// have a limit on accumulated overlap pair-seconds per unit.
fn within_route_budget(jam_seconds: f32, detour_ratio: f32) -> bool {
    jam_seconds <= 3. && detour_ratio <= 2.
}

fn within_motion_budget(jam_seconds: f32, detour_ratio: f32, overlap_seconds: f32) -> bool {
    within_route_budget(jam_seconds, detour_ratio) && overlap_seconds <= 2.
}

// Large crossings allow a short tail of late arrivals. Missing actors and
// unresolved overlaps still fail the entire crossing.
fn crossing_arrivals(total: usize, missed: usize, moving: usize, settled_p95: f32) -> bool {
    total > 0
        && missed <= total / 50
        && moving <= total / 100
        && settled_p95 < seconds(DEADLINE_TICKS)
}

pub(super) fn score(
    scene: &Scene,
    actors: &[Actor],
    goals: &FormationGoals,
    cost: f64,
    worst: f64,
) -> (String, bool) {
    // Reject incomplete histories before indexing any actor by scene tick.
    let ticks = scene.ticks as usize;
    if actors.is_empty() || actors.iter().any(|actor| actor.track.len() != ticks) {
        return (
            format!(
                "{}: missing friendly units or incomplete history",
                scene.name
            ),
            false,
        );
    }
    let first = scene.orders[0].0 as usize;
    let mut settled = Vec::with_capacity(actors.len());
    let mut motion = MotionTotals::default();
    for actor in actors {
        let Some(&(rest, ..)) = actor.track.last() else {
            continue;
        };
        let settled_tick = actor
            .track
            .iter()
            .rposition(|sample| sample.0.distance(rest) > 2.)
            .map_or(0, |i| i + 1);
        settled.push(seconds(settled_tick.saturating_sub(first)));
        motion.record(actor, scene, first);
    }
    settled.sort_by(f32::total_cmp);
    let missed = actors
        .iter()
        .filter(|actor| {
            scene
                .orders
                .iter()
                .any(|order| order.1.contains(&actor.squad))
                && goals.distance(actor) >= 2. * actor.half.length() + 6.
        })
        .count();
    let percentile = |part: f32| settled[((settled.len() - 1) as f32 * part) as usize];
    let (clash, rest) = overlaps(actors, ticks);
    let mut turned = 0f32;
    for actor in actors {
        turned += actor.turn_radians();
    }

    let n = actors.len() as f32;
    let deadline = first + DEADLINE_TICKS;
    let jam_seconds = seconds(motion.jam_ticks) / n;
    let detour_ratio = motion.traveled / motion.direct.max(1.);
    let overlap_seconds = seconds(clash[0] + clash[1]) / n;
    // Use unrounded times. A stationary unit may still have a pending move.
    let passed = if rest != [0, 0] || ticks <= deadline {
        false
    } else if actors.len() >= 1000 {
        let moving = actors.iter().filter(|a| a.track[ticks - 1].2).count();
        crossing_arrivals(actors.len(), missed, moving, percentile(0.95))
            && within_route_budget(jam_seconds, detour_ratio)
    } else {
        missed == 0
            && percentile(1.) < seconds(DEADLINE_TICKS)
            && within_motion_budget(jam_seconds, detour_ratio, overlap_seconds)
            && actors
                .iter()
                .all(|a| a.track[deadline - 1..].iter().all(|t| !t.2))
    };
    let report = format!(
        "{:8} units {:3} missed {:2} | stand after 50% {:5.1}s 95% {:5.1}s all {:5.1}s | jammed {:5.2}s each | way x{:.2} | shoved {:4.1} | turned {:3.0}° | overlap tank-tank {:5.1}s tank-man {:5.1}s, left {}+{} | tick {:.2} ms, worst {:.1}",
        scene.name,
        actors.len(),
        missed,
        percentile(0.5),
        percentile(0.95),
        percentile(1.),
        jam_seconds,
        detour_ratio,
        motion.shoved / n,
        turned.to_degrees() / n,
        seconds(clash[0]),
        seconds(clash[1]),
        rest[0],
        rest[1],
        cost,
        worst
    );
    (report, passed)
}

#[cfg(test)]
#[test]
fn a_waiting_walker_cannot_claim_a_teammates_post() {
    let walker = |id, goal| Actor {
        id: ObjectId(id),
        man: true,
        half: Vec2::splat(2.5),
        squad: 0,
        goal: Some(goal),
        track: vec![(Vec2::ZERO, 0., id == 1)],
    };
    let assigned = Vec2::new(28., 0.);
    let actors = [walker(1, assigned), walker(2, Vec2::ZERO)];
    let mut goals = FormationGoals::new(&actors);
    goals.active.insert(actors[0].id, assigned);
    assert_eq!(goals.distance(&actors[0]), 28.);
    assert_eq!(goals.distance(&actors[1]), 0.);
}

#[test]
fn spatial_scoring_matches_exhaustive_measurements() {
    // Include a long vertical queue, negative cells, missing orders, and
    // posts belonging to different squads.
    let actors: Vec<_> = (0..160)
        .map(|i| {
            let at = Vec2::new(
                if i < 75 {
                    -50.
                } else {
                    (i * 41 % 137) as f32 - 95.
                },
                (i * 21 % 301) as f32 - 150.,
            );
            let man = i % 3 == 0;
            Actor {
                id: ObjectId(i),
                man,
                squad: (i % 4) as usize,
                goal: (i % 11 != 0).then_some(at + Vec2::new(26., 17.)),
                half: if man {
                    Vec2::splat(2.5)
                } else {
                    Vec2::new(17., 7.)
                },
                track: (0..7)
                    .map(|t| (at + Vec2::X * (t * (i % 7)) as f32, i as f32, true))
                    .collect(),
            }
        })
        .collect();
    let goals = FormationGoals::new(&actors);
    let (mut clash, mut rest) = ([0; 2], [0; 2]);
    for (i, a) in actors.iter().enumerate() {
        let expected = actors
            .iter()
            .filter(|b| a.goal.is_some() && b.squad == a.squad)
            .filter_map(|b| b.goal)
            .map(|p| p.distance(a.track[6].0))
            .fold(f32::INFINITY, f32::min);
        assert_eq!(goals.distance(a), expected);
        for b in &actors[..i] {
            if a.man && b.man {
                continue;
            }
            for t in [2, 5, 6] {
                let (p, q) = (a.track[t], b.track[t]);
                if p.0.distance_squared(q.0) <= 2500.
                    && sunk((p.0, p.1, a.half), (q.0, q.1, b.half)) > 1.5
                {
                    clash[usize::from(a.man || b.man)] += if t == 6 { 1 } else { 3 };
                    if t == 6 {
                        rest[usize::from(a.man || b.man)] += 1;
                    }
                }
            }
        }
    }
    assert_eq!(overlaps(&actors, 7), (clash, rest));
}

#[test]
fn a_fast_tick_alone_cannot_pass_a_stranded_crossing() {
    assert!(crossing_arrivals(1000, 0, 0, 15.));
    assert!(!crossing_arrivals(1000, 21, 0, 15.));
    assert!(!crossing_arrivals(1000, 0, 11, 15.));
    assert!(!crossing_arrivals(1000, 0, 0, 20.));
}

#[cfg(test)]
#[test]
fn traffic_checks_reject_jams_detours_and_prolonged_interpenetration() {
    assert!(within_motion_budget(0.2, 1.3, 0.1));
    assert!(!within_motion_budget(4., 1.3, 0.1));
    assert!(!within_motion_budget(0.2, 2.5, 0.1));
    assert!(!within_motion_budget(0.2, 1.3, 3.));
    let actor = Actor {
        id: ObjectId(1),
        man: false,
        half: Vec2::ONE,
        squad: 0,
        goal: Some(Vec2::ZERO),
        track: vec![(Vec2::ZERO, 0., false); 3],
    };
    let actors = [actor];
    let goals = FormationGoals::new(&actors);
    assert!(!score(&SCENES[0], &actors, &goals, 0., 0.).1);
}
