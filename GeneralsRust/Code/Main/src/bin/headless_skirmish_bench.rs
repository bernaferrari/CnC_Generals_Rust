//! Unpaced retail Lone Eagle throughput. Startup, warmup, and CRC are untimed.

use generals_main::match_host::{HeadlessSkirmish, SharedSkirmishAssets};
use std::sync::{RwLock, mpsc};
use std::time::{Duration, Instant};

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1).peekable();
    let commands = args.next_if(|value| value == "--commands").is_some();
    let mut number = |default: u32| -> Result<u32, String> {
        args.next()
            .map_or(Ok(default), |value| value.parse().map_err(|_| usage()))
    };
    let ticks = number(2_400)?;
    let warmup = number(180)?;
    let worlds = number(1)?;
    if ticks == 0 || worlds == 0 || args.next().is_some() {
        return Err(usage());
    }

    let assets = SharedSkirmishAssets::load_retail().map_err(|error| error.to_string())?;
    println!("Map: {}", assets.map_path().display());
    if commands {
        println!("Including one command preview and one published frame per tick");
    }
    let start = RwLock::new(None::<Instant>);
    let mut start_gate = start.write().expect("new timing gate");
    let (ready_tx, ready_rx) = mpsc::channel();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..worlds)
            .map(|index| {
                let assets = &assets;
                let start = &start;
                let ready = ready_tx.clone();
                std::thread::Builder::new()
                    .name(format!("headless-{index}"))
                    .stack_size(64 * 1024 * 1024)
                    .spawn_scoped(scope, move || {
                        let mut skirmish =
                            HeadlessSkirmish::start(assets, 1234u32.wrapping_add(index))?;
                        skirmish.issue_human_orders()?;
                        for _ in 0..warmup {
                            advance(&mut skirmish, commands)?;
                        }
                        let before = skirmish.frame();
                        let objects_before = skirmish.object_count();
                        ready.send(()).map_err(|e| e.to_string())?;
                        drop(ready);

                        let started = start.read().expect("timing gate").expect("start time");
                        let cpu_started = thread_cpu_time();
                        for _ in 0..ticks {
                            advance(&mut skirmish, commands)?;
                        }
                        let elapsed = started.elapsed();
                        let cpu_elapsed = cpu_started
                            .zip(thread_cpu_time())
                            .map(|(start, end)| end.saturating_sub(start));
                        let after = skirmish.frame();
                        if after.wrapping_sub(before) != ticks {
                            return Err(format!(
                                "expected {ticks} ticks, advanced {before}..{after}"
                            ));
                        }
                        let crc = skirmish.logic().with_own_services(|| skirmish.logic_crc());
                        let objects_after = skirmish.object_count();
                        Ok((
                            before,
                            after,
                            objects_before,
                            objects_after,
                            elapsed,
                            cpu_elapsed,
                            crc,
                        ))
                    })
            })
            .collect();
        // Failed workers also drop their sender, so the coordinator always
        // releases the gate and joins the workers that reached it.
        drop(ready_tx);
        ready_rx.iter().for_each(drop);
        *start_gate = Some(Instant::now());
        drop(start_gate);

        // Join every spawned worker before propagating an error. A second
        // panic must not be rethrown by the scope's implicit join.
        let samples: Vec<_> = handles
            .into_iter()
            .enumerate()
            .map(|(index, handle)| {
                handle
                    .map_err(|error| format!("world {index}: {error}"))?
                    .join()
                    .map_err(|_| format!("world {index} panicked"))?
                    .map_err(|error| format!("world {index}: {error}"))
            })
            .collect();
        let mut max_elapsed = Duration::ZERO;
        for (index, sample) in samples.into_iter().enumerate() {
            let (before, after, objects_before, objects_after, elapsed, cpu_elapsed, crc) = sample?;
            max_elapsed = max_elapsed.max(elapsed);
            let secs = elapsed.as_secs_f64();
            let count = f64::from(ticks);
            println!(
                "World {index} ticks {before}..{after}, objects {objects_before}..{objects_after}, partial CRC {crc:08x}: {:.3} ms/tick, {:.1} ticks/s",
                1000.0 * secs / count,
                count / secs,
            );
            if let Some(cpu) = cpu_elapsed.filter(|cpu| !cpu.is_zero()) {
                println!(
                    "  World {index} worker CPU: {:.3} ms/tick, {:.1} ticks per CPU second",
                    1000.0 * cpu.as_secs_f64() / count,
                    count / cpu.as_secs_f64(),
                );
            }
        }
        println!(
            "Aggregate: {:.1} ticks/s across {worlds} world(s)",
            f64::from(ticks) * f64::from(worlds) / max_elapsed.as_secs_f64()
        );
        Ok(())
    })
}

/// Excludes time lost to other running tasks, along with untimed setup and CRC.
#[cfg(target_os = "macos")]
fn thread_cpu_time() -> Option<Duration> {
    use rustix::time::{ClockId, DynamicClockId, clock_gettime_dynamic};

    let time = clock_gettime_dynamic(DynamicClockId::Known(ClockId::ThreadCPUTime)).ok()?;
    Some(Duration::new(
        time.tv_sec.try_into().ok()?,
        time.tv_nsec.try_into().ok()?,
    ))
}

#[cfg(not(target_os = "macos"))]
fn thread_cpu_time() -> Option<Duration> {
    None
}

fn advance(game: &mut HeadlessSkirmish, commands: bool) -> Result<(), String> {
    game.advance();
    if commands {
        std::hint::black_box(game.preview_commands(0, vec![])?);
        std::hint::black_box(game.build_command_frame(0, vec![])?);
    }
    Ok(())
}

fn usage() -> String {
    "Usage: headless_skirmish_bench [--commands] [ticks > 0] [warmup_ticks] [worlds > 0]".into()
}
