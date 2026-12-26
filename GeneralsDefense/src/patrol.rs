//! Offline balance probe. Each sector comes from a real skirmish. The faster
//! rules-only replays skip engine objects, audio and rendering. A success is
//! evidence for one build, not a prediction about a human player's pace.
use crate::{
    BridgeAssets, Operation, SharedSkirmishAssets,
    field::{self, SEPARATION},
    rangers, routes,
    support::{Attempt, Tactics, build, command, preferred_mod},
};
use switchback::{Phase, campaign::Mission};

type Site = [f32; 3];

fn layout(map: &Mission, suggested: &[Site], options: &[Site], strategy: usize) -> Vec<Site> {
    if strategy == 0 {
        return suggested.to_vec();
    }
    let mut ranked = options.to_vec();
    let reach = 2. + (strategy % 4) as f32;
    ranked.sort_by_cached_key(|&[x, z, h]| {
        let mut score = h * (reach + 2.);
        for route in &map.roads {
            let nearest = route
                .iter()
                .map(|p| (x - p[0]).hypot(z - p[1]))
                .fold(f32::MAX, f32::min);
            score += (8. - nearest).max(0.);
        }
        // Vary equally promising sites deterministically across attempts.
        -((score + ((x * 3. + z * 0.7) * strategy as f32).sin() * 1.5) * 100.) as i32
    });
    let fits = |selected: &[Site], p: Site| {
        selected
            .iter()
            .all(|r| (p[0] - r[0]).hypot(p[1] - r[1]) >= SEPARATION)
    };
    let mut sites = vec![];
    for &s in suggested {
        let best = ranked
            .iter()
            .copied()
            .find(|q| (q[0] - s[0]).hypot(q[1] - s[1]) < reach)
            .unwrap_or(s);
        if fits(&sites, best) {
            sites.push(best)
        } else if let Some(&p) = ranked.iter().find(|&&q| fits(&sites, q)) {
            sites.push(p)
        }
    }
    for p in ranked {
        if sites.len() >= 24 {
            break;
        }
        if fits(&sites, p) {
            sites.push(p)
        }
    }
    sites
}

fn trial(
    map: &Mission,
    mode: usize,
    sites: &[Site],
    derrick: field::Point,
    strategy: usize,
) -> Option<u32> {
    let mut attempt = Attempt {
        game: field::battle(map.clone(), mode),
        orders: vec![],
    };
    for (i, &[x, z, b]) in sites.iter().enumerate() {
        assert!(attempt.game.set_site(i, [x, z], b));
    }
    let tactics = Tactics {
        strike_threshold: 3 + strategy % 4,
        leak_distance: 5.,
        swap_threshold: (3 + strategy % 5) as u32,
        boss_weight: 2,
        overdrive_weight: 2,
    };
    let fast = map
        .waves
        .iter()
        .any(|w| w.spawns.iter().any(|s| s.kind == 5));
    let kit = match strategy % 7 {
        0 => [0, 3, 2, 1, if fast { 5 } else { 4 }, 3, 0, 4, 1, 5],
        1 => [3; 10],
        2 => [3, 3, 3, 2, 3, 3, 3, 2, 3, 3],
        3 => [3, 0, 3, 3, 3, 3, 3, 3, 3, 3],
        4 => [3, 3, 2, 3, 3, 3, 3, 3, 3, 3],
        5 => [3, 3, 3, 2, 2, 2, 3, 3, 3, 3],
        _ => [0, 3, 2, 3, 1, 3, 1, 1, 3, 3],
    };
    let mut squads = vec![];
    let mut start = 0;
    loop {
        let seen = attempt.orders.len();
        let phase = attempt.game.state().plan.phase;
        match phase {
            Phase::Plan => {
                attempt.undo_swaps(start);
                build(&mut attempt, &kit, &[0, 3, 2, 1, 4, 5]);
                start = attempt.orders.len();
            }
            Phase::Draft => {
                let pick = preferred_mod(&attempt.game.state().plan.choices);
                attempt.issue("pick", pick, 0, [0.; 2]);
                continue;
            }
            Phase::Active => command(&mut attempt, &tactics, |score| score),
            Phase::Lost => return None,
            Phase::Won => return Some(attempt.game.state().plan.ticks),
        }
        for &(_, op, a, b, _) in &attempt.orders[seen..] {
            if op == "swap" {
                rangers::transfer(&mut squads, a, b)
            }
        }
        rangers::sync(&mut squads, &mut attempt.game, &map.roads);
        if phase == Phase::Plan {
            if !strategy.is_multiple_of(3) {
                squads[0].guard(derrick, true);
                rangers::sync(&mut squads, &mut attempt.game, &map.roads);
            }
            attempt.issue("start", 0, 0, [0.; 2]);
        } else {
            for _ in 0..15 {
                if attempt.game.state().plan.phase != Phase::Active {
                    break;
                }
                rangers::tick(&mut squads, &mut attempt.game);
                attempt.game.advance(1);
            }
            attempt.game.frame();
        }
    }
}

#[test]
#[ignore = "requires the local retail archives and runs the entire campaign"]
fn all_encounters() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let shared = SharedSkirmishAssets::load_retail().unwrap();
            let assets = BridgeAssets::mount(shared.install_root()).unwrap();
            let mut totals = [0u64; 3];
            let mut failed = vec![];
            for map in routes::operations() {
                let op = Operation::new(&shared, &assets, 1, map.id, 0, "").unwrap();
                let info = op.start_info();
                let options = serde_json::from_value::<Vec<Site>>(info["sites"].clone()).unwrap();
                let derrick = serde_json::from_value(info["landmarks"][0].clone()).unwrap();
                let suggested = op
                    .battle
                    .map()
                    .pads
                    .iter()
                    .map(|p| *options.iter().find(|s| s[..2] == *p).unwrap())
                    .collect::<Vec<_>>();
                for (mode, total) in totals.iter_mut().enumerate() {
                    let win = (0..=110).find_map(|i| {
                        let sites = layout(&map, &suggested, &options, i);
                        trial(&map, mode, &sites, derrick, i).map(|ticks| (i, ticks))
                    });
                    if let Some((strategy, ticks)) = win {
                        println!(
                            "{} mode {mode} · strategy {strategy} · {ticks} ticks",
                            map.name
                        );
                        *total += ticks as u64;
                    } else {
                        failed.push((map.name.clone(), mode));
                    }
                }
            }
            println!(
                "Combat hours at 1x {:?}",
                totals.map(|ticks| ticks as f64 / 108_000.)
            );
            assert!(failed.is_empty(), "{failed:?}");
        })
        .unwrap()
        .join()
        .unwrap();
}
