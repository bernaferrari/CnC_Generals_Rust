//! Offline reachability test using only public Battle controls. For each mission,
//! try alternative build orders, draft picks and wave deployments. Every win
//! must reproduce from tick zero without using snapshots or retries.
//!
//! cargo run --release --example reachability -- [encounter ...]
//! Omit arguments to play all 108 encounters. ID = 100 * mode + mission (1–36).
//! For Pressure Test in all modes, append `-- 29 129 229` to the Cargo command.
//! A failed search means the bounded strategy set did not find a win.

mod support;
use support::{Attempt, Tactics, build, command, preferred_mod};
use switchback::{
    Battle, Phase,
    campaign::{self, Mission},
};

// Deterministic xorshift for search choices. The game never sees this stream.
struct Choice(u64);
impl Choice {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn replay(result: &Attempt, map: &Mission, mode: usize) {
    let mut game = Battle::new(map.clone(), mode);
    for &(t, op, a, b, p) in &result.orders {
        game.advance(t - game.state().plan.ticks);
        assert_eq!(game.state().plan.ticks, t);
        assert!(game.act(op, a, b, p));
    }
    let end = &result.game.state().plan;
    game.advance(end.ticks - game.state().plan.ticks);
    assert_eq!(game.state().plan.phase, Phase::Won);
    assert_eq!(
        serde_json::to_value(&game.state().plan).unwrap(),
        serde_json::to_value(end).unwrap()
    );
}

// Only the command log of the selected wave is retained. No save edits.
fn wave(map: &Mission, mode: usize, checkpoint: &str, rng: &mut Choice, i: usize) -> Attempt {
    let mut attempt = Attempt::new(map, mode);
    assert!(attempt.game.restore(checkpoint));
    for _ in 0..rng.next(1 + i % 10) {
        let sites: Vec<_> = attempt
            .game
            .state()
            .plan
            .towers
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.as_ref().map(|_| i))
            .collect();
        let a = sites[rng.next(sites.len())];
        let b = rng.next(map.pads.len());
        if a != b {
            attempt.issue("swap", a, b, [0.; 2]);
        }
    }
    attempt.issue("start", 0, 0, [0.; 2]);
    let tactics = Tactics {
        strike_threshold: 3 + rng.next(4),
        leak_distance: (2 + rng.next(7)) as f32,
        swap_threshold: 3 + rng.next(10) as u32,
        boss_weight: rng.next(6),
        overdrive_weight: 1 + rng.next(3) as u32,
    };
    let step = [10, 12, 15, 20, 24, 30][rng.next(6)];
    while attempt.game.state().plan.phase == Phase::Active {
        command(&mut attempt, &tactics, |value| {
            value * (8 + rng.next(5) as u32) / 10
        });
        attempt.game.advance(step);
    }
    attempt
}

fn run(map: &Mission, mode: usize, kit: &[usize], rng: &mut Choice, priority: bool) -> Attempt {
    let mut run = Attempt::new(map, mode);
    let mut deployment = 0;
    loop {
        let state = &run.game.state().plan;
        match state.phase {
            Phase::Won | Phase::Lost => return run,
            Phase::Draft => {
                let pick = if priority {
                    preferred_mod(&state.choices)
                } else {
                    state.choices[rng.next(state.choices.len())]
                };
                run.issue("pick", pick, 0, [0.; 2]);
            }
            Phase::Plan => {
                run.undo_swaps(deployment);
                build(&mut run, kit, kit);
                deployment = run.orders.len();
                // Try alternatives until one preserves the relay's integrity.
                let save = run.game.checkpoint();
                let mut best = wave(map, mode, &save, rng, 0);
                for i in 1..64 {
                    if best.game.state().plan.life == run.game.state().plan.life {
                        break;
                    }
                    let attempt = wave(map, mode, &save, rng, i);
                    if attempt.game.state().plan.life > best.game.state().plan.life {
                        best = attempt;
                    }
                }
                run.game = best.game;
                run.orders.extend(best.orders);
            }
            Phase::Active => unreachable!(),
        }
    }
}

fn main() {
    let maps = campaign::campaign();
    let mut ids: Vec<usize> = std::env::args()
        .skip(1)
        .map(|s| s.parse().expect("encounter ID must be a number"))
        .collect();
    if ids.is_empty() {
        for mode in 0..3 {
            ids.extend((1..=maps.len()).map(|n| n + 100 * mode));
        }
    }
    // Try long-range armor piercing first. Mix in cryo support or a cheap early gun.
    let kits: &[&[usize]] = &[
        &[3],
        &[3, 3, 3, 2, 3, 3, 3],
        &[3, 3, 3, 3, 2, 2],
        &[3, 3, 3, 2, 2, 2, 3, 3],
        &[3, 0, 3, 3, 3, 3],
    ];
    let mut failures = vec![];
    let mut durations = [0u64; 3];
    'mission: for &id in &ids {
        let mode = id / 100;
        assert!(
            mode < 3 && (1..=maps.len()).contains(&(id % 100)),
            "unknown encounter {id}"
        );
        let map = &maps[id % 100 - 1];
        let mut rng = Choice(43_902_371 + id as u64);
        for n in 0..50 {
            let kit = kits[n % kits.len()];
            let result = run(map, mode, kit, &mut rng, n < 2);
            let state = &result.game.state().plan;
            if state.phase == Phase::Won {
                replay(&result, map, mode);
                durations[mode] += state.ticks as u64;
                println!(
                    "{id:03} {:20} verified on try {:2} HP {:2} orders {:3} kit {:?} mods {:?}",
                    map.name,
                    n + 1,
                    state.life,
                    result.orders.len(),
                    kit,
                    state.mods
                );
                continue 'mission;
            }
        }
        println!("{id:03} {} no win found", map.name);
        failures.push(id);
    }
    for (ticks, name) in durations
        .into_iter()
        .zip(["Campaign", "Rush hour", "Siege"])
    {
        if ticks > 0 {
            println!(
                "{name} {ticks} ticks, {:.2} hours at 1×",
                ticks as f64 / 108_000.
            );
        }
    }
    let total = durations.iter().sum::<u64>();
    println!(
        "Verified {}/{} victories. {total} ticks, {:.2} combat hours over winning replays.",
        ids.len() - failures.len(),
        ids.len(),
        total as f64 / 108_000.
    );
    if !failures.is_empty() {
        eprintln!("No win found on {failures:?}.");
        std::process::exit(1);
    }
}
