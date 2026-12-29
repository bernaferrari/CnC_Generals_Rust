use std::{env, path::PathBuf, process::ExitCode};
use traffic_challenge::{evaluation, replay::Replay, scenarios, solver::Solver};

const USAGE: &str =
    "traffic-challenge [all|quick|field|tactics|armor|battlefield|control|dynamics|groups|logistics|scale|endurance|extreme|SCENE] [--seed N] [--json] [--replay FILE.html]
  --list [SUITE]  Show the available courses
  --trace FILE    Run a local game capture instead of a generated course
  --seed N        Vary layout, orientation and actor IDs (default 0)
  --order N       Permute actors independently of layout (default 0)
  --wasm FILE     Judge a compiled solver (requires --features judge)
  --json          Emit an array of reports, even for a single course
  --replay FILE   Save a self-contained replay of a single course";

fn suite(name: &str) -> Option<Vec<&'static str>> {
    match name {
        "all" | "standard" => Some(scenarios::all().collect()),
        "quick" => Some(vec![
            "open",
            "gate",
            "intersection",
            "dispatch",
            "collapse",
            "warehouse",
        ]),
        "extreme" => Some(vec![
            "stress-100",
            "stress-1000",
            "stress-5000",
            "stress-10000",
            "stress-25000",
            "stress-50000",
            "stress-100000",
        ]),
        "armor" => Some(scenarios::ARMOR.to_vec()),
        "tactics" => Some(scenarios::TACTICS.to_vec()),
        "battlefield" => Some(scenarios::BATTLEFIELD.to_vec()),
        "control" | "dynamics" => Some(
            scenarios::BATTLEFIELD
                .iter()
                .copied()
                .filter(|n| scenarios::DYNAMICS.contains(n) == (name == "dynamics"))
                .collect(),
        ),
        "groups" => Some(scenarios::GROUPS.to_vec()),
        "logistics" => Some(scenarios::LOGISTICS.to_vec()),
        "scale" => Some(scenarios::SCALE.to_vec()),
        "endurance" => Some(scenarios::ENDURANCE.to_vec()),
        "field" => Some(scenarios::FIELD.to_vec()),
        "extras" => Some(scenarios::EXTRA_NAMES.to_vec()),
        _ => None,
    }
}

fn execute() -> Result<(), String> {
    let mut order = 0;
    let mut trace = None;
    let mut args = env::args().skip(1);
    let (mut name, mut seed, mut json, mut replay) = (None, 0, false, None);
    #[cfg(feature = "judge")]
    let mut judge = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            #[cfg(feature = "judge")]
            "--judge-version" => {
                println!("{}", traffic_challenge::RELEASE);
                return Ok(());
            }
            "--list" => {
                let which = args.next().unwrap_or_else(|| "all".into());
                let names = suite(&which).ok_or_else(|| format!("unknown suite {which}"))?;
                for name in names {
                    println!("{name}");
                }
                return Ok(());
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            #[cfg(feature = "judge")]
            "--wasm" => {
                let path = PathBuf::from(args.next().ok_or("missing module path")?);
                judge = Some(traffic_challenge::judge::Judge::load(&path)?);
            }
            "--json" => json = true,
            "--order" => {
                order = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or("invalid --order")?
            }
            "--trace" if trace.is_none() => {
                trace = Some(PathBuf::from(args.next().ok_or("missing capture path")?));
            }
            "--seed" => {
                seed = args
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
                    .ok_or("expected an unsigned integer after --seed")?
            }
            "--replay" => {
                let path = PathBuf::from(args.next().ok_or("missing output path for --replay")?);
                if path.extension().is_none_or(|ext| ext != "html") {
                    return Err("choose an .html file for the replay".into());
                }
                replay = Some(path);
            }
            _ if !arg.starts_with('-') && name.is_none() => name = Some(arg),
            _ => return Err(format!("unexpected argument {arg}\n{USAGE}")),
        }
    }
    if trace.is_some() && (name.is_some() || order != 0 || seed != 0) {
        return Err("traces have fixed layouts and actor order".into());
    }
    let name = name
        .as_deref()
        .unwrap_or(if trace.is_some() { "game-trace" } else { "all" });
    let names = if let Some(names) = suite(name) {
        if names.is_empty() {
            return Err(format!("suite {name} is unavailable in this checkout"));
        }
        if replay.is_some() {
            return Err("choose a single course for --replay".into());
        }
        names
    } else {
        vec![name]
    };
    if !json {
        println!(
            "{:<17} {:>12} {:>8} {:>8} {:>7} {:>9} {:>8} {:>8} {:>10} {:>9} {:>9} {:>9} {:>9} {:>6} {:>6} {:>7}",
            "course",
            "settled",
            "by 20s",
            "last s",
            "jam s",
            "turn deg",
            "overlap",
            "walls",
            "plan p95",
            "p50",
            "p95",
            "p99",
            "peak",
            "late",
            "streak",
            "score"
        );
    }
    let mut reports = Vec::new();
    for name in names {
        let scene = if let Some(file) = &trace {
            traffic_challenge::trace::load(file)?
        } else {
            scenarios::build_ordered(name, seed, order)
                .ok_or_else(|| format!("unknown course {name}. Try --list"))?
        };

        let mut frames = replay.as_ref().map(|_| Replay::default());
        let native = |frames| {
            let mut solver = Solver::default();
            evaluation::run(&scene, seed, |i, g, a, c| solver.plan(i, g, a, c), frames)
        };
        #[cfg(feature = "judge")]
        let mut report = match &judge {
            Some(judge) => judge.run(&scene, seed, frames.as_mut()),
            None => native(frames.as_mut()),
        }?;
        #[cfg(not(feature = "judge"))]
        let mut report = native(frames.as_mut())?;
        report.order = order;
        if let (Some(path), Some(data)) = (&replay, frames) {
            data.save(path, &scene, &report)
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        if !json {
            let o = &report.outcome;
            println!(
                "{:<17} {:>12} {:>8} {:>8} {:>7.2} {:>9.0} {:>8} {:>8} {:>10.3} {:>9.3} {:>9.3} {:>9.3} {:>9.3} {:>6} {:>6} {:>7.2}",
                name,
                format!("{}/{}", o.settled, o.ordered),
                o.settled_20s,
                o.last_arrival_s
                    .map_or_else(|| "-".into(), |s| format!("{s:.1}")),
                o.jam_s_per_unit,
                o.turn_deg_per_unit,
                o.final_overlaps,
                o.wall_ticks,
                report.planner.p95_ms,
                report.tick.p50_ms,
                report.tick.p95_ms,
                report.tick.p99_ms,
                report.tick.peak_ms,
                report.tick.late_ticks,
                report.tick.longest_late_streak,
                o.score
            );
        }
        reports.push(report);
    }
    if json {
        println!(
            "{}",
            serde_json::to_string(&reports).map_err(|e| e.to_string())?
        );
    } else {
        let score = reports.iter().map(|r| r.outcome.score).sum::<f32>() / reports.len() as f32;
        println!(
            "Mean score {score:.2}/100    Seed {seed}    Order {order}    Times in ms per tick · late > 33⅓ ms"
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
