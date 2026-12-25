//! Repeatable single-attempt balance check with the public player controls.
//! cargo run --release --example patrol -- [all|0|1|2] [--passive]
//! Time counts combat ticks only. No menu, draft, planning or retry time.
mod support;
use support::{Attempt, Tactics, build, command, preferred_mod};
use switchback::{
    Phase,
    campaign::{self, Mission},
};

fn play(map: &Mission, mode: usize, passive: bool) -> Attempt {
    let mut attempt = Attempt::new(map, mode);
    let mut deployment = 0;
    let tactics = Tactics {
        strike_threshold: 4,
        leak_distance: 5.,
        swap_threshold: 5,
        boss_weight: 2,
        overdrive_weight: 2,
    };
    // Pair a fast sweeper with an armor-piercing gun. Then add crowd control
    // before heavy splash, choosing anti-air on maps with drone formations.
    let air = attempt
        .game
        .map()
        .waves
        .iter()
        .any(|w| w.spawns.iter().any(|u| u.kind == 5));
    let kit = [0, 3, 2, 1, if air { 5 } else { 4 }, 3, 0, 4, 1, 5];
    loop {
        match attempt.game.state().plan.phase {
            Phase::Plan => {
                attempt.undo_swaps(deployment);
                build(&mut attempt, &kit, &[0, 3, 2, 1, 4, 5]);
                deployment = attempt.orders.len();
                attempt.issue("start", 0, 0, [0.; 2]);
            }
            Phase::Draft => {
                let pick = preferred_mod(&attempt.game.state().plan.choices);
                attempt.issue("pick", pick, 0, [0.; 2]);
            }
            Phase::Active => {
                if !passive {
                    command(&mut attempt, &tactics, |score| score);
                }
                attempt.game.advance(15);
            }
            Phase::Lost | Phase::Won => return attempt,
        }
    }
}

fn main() {
    let mut modes = vec![0, 1, 2];
    let mut passive = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "all" => (),
            "0" | "1" | "2" => modes = vec![arg.parse().unwrap()],
            "--passive" => passive = true,
            _ => panic!("usage: patrol [all|0|1|2] [--passive]"),
        }
    }
    let mut total_ticks = 0;
    for mode in modes {
        let maps = campaign::campaign();
        let (mut wins, mut perfect, mut ticks) = (0, 0, 0);
        for map in &maps {
            let game = play(map, mode, passive).game;
            let p = &game.state().plan;
            wins += usize::from(game.stars() > 0);
            perfect += usize::from(game.stars() == 3);
            ticks += p.ticks;
            println!(
                "{mode} {:02} {:20} {:?} {:2}/{:2}  {:2} HP  {:3} kills {:3} swaps {:2} strikes {:4}s",
                map.id + 1,
                map.name,
                p.phase,
                p.wave + usize::from(p.phase == Phase::Lost),
                map.waves.len(),
                p.life,
                p.kills,
                p.swaps,
                p.strikes,
                p.ticks / 30
            );
        }
        total_ticks += ticks;
        println!(
            "Mode {mode}: {wins}/{} wins, {perfect} perfect, {:.2} combat hours",
            maps.len(),
            ticks as f64 / 108_000.
        );
    }
    println!(
        "Total: {:.2} hours at normal speed",
        total_ticks as f64 / 108_000.
    );
}
