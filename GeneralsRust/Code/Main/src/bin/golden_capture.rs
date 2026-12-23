//! Golden-R harness (renderer plan R0): deterministic headless capture of one
//! frozen frame, optionally compared pixel-for-pixel with a reference PNG.
//!
//! ```text
//! golden_capture <out.png> [--scene shell|lone-eagle] [--frame N]
//!                [--compare ref.png] [--timeout SECS] [--surface 0..3]
//!                [--strikes "nuke@x,z@frame;Weapon@x,z@frame"]
//!                [--map "Name"] [--view x,z[,zoom]] [--size WxH]
//! ```
//! The child `generals` runs headless (`-runtime_host=headless`, 800x600) with
//! `GENERALS_GOLDEN_CAPTURE`; see `cnc_game_engine::golden_capture` for the
//! freeze rules. The child resolves retail assets, including map entries in BIG
//! archives. Set `GENERALS_ASSETS_DIR` or `GENERALS_RETAIL_DIR` to select an install.
//! `golden_capture --diff a.png b.png` only compares two existing captures.
//! `GENERALS_GOLDEN_KEEP_LOGS=1` keeps the child's stderr/status directory.
//! Exit codes: 0 pass, 1 capture failed, 2 image differs, 3 usage.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    /// ShellMapMD behind the main menu.
    Shell,
    /// Lone Eagle skirmish started through `start_game`.
    LoneEagle,
}

struct Args {
    out: PathBuf,
    scene: Scene,
    frame: u32,
    compare: Option<PathBuf>,
    timeout: Duration,
    /// `SurfaceDetail`: 0 Original, 1 Enhanced, 2 Ultra, 3 Wild.
    surface: u32,
    /// Installed skirmish map used by the lone-eagle scene.
    map: String,
    view: Option<String>,
    strikes: Option<String>,
    size: (u32, u32),
}

fn parse_args() -> Option<Args> {
    let mut it = std::env::args().skip(1);
    let out = PathBuf::from(it.next()?);
    let mut args = Args {
        out,
        scene: Scene::Shell,
        frame: 60,
        compare: None,
        timeout: Duration::from_secs(900),
        surface: 0,
        map: "Lone Eagle".into(),
        view: None,
        strikes: None,
        size: (800, 600),
    };
    while let Some(flag) = it.next() {
        let value = it.next()?;
        match flag.as_str() {
            "--scene" => {
                args.scene = match value.as_str() {
                    "shell" => Scene::Shell,
                    "lone-eagle" => Scene::LoneEagle,
                    _ => return None,
                }
            }
            "--frame" => args.frame = value.parse().ok()?,
            "--compare" => args.compare = Some(PathBuf::from(value)),
            "--timeout" => args.timeout = Duration::from_secs(value.parse().ok()?),
            "--surface" => args.surface = value.parse().ok().filter(|v| *v <= 3)?,
            // The name lands in a control line whose fields are split on `|`.
            "--map" => args.map = Some(value).filter(|v| !v.contains(['|', '\n', '/']))?,
            "--strikes" => args.strikes = Some(value),
            "--view" => args.view = Some(value),
            "--size" => {
                let (w, h) = value.split_once('x')?;
                args.size = (w.parse().ok()?, h.parse().ok()?);
            }
            _ => return None,
        }
    }
    Some(args)
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn generals_exe() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("GENERALS_RUNTIME_EXE") {
        return std::path::absolute(path).ok();
    }
    let root = workspace_root();
    ["target/release/generals", "target/debug/generals"]
        .into_iter()
        .map(|rel| root.join(rel))
        .find(|path| path.is_file())
}

fn status_value(status: &Path, prefix: &str) -> Option<String> {
    let text = std::fs::read_to_string(status).ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix(prefix))
        .map(|value| value.trim().to_string())
}

fn publish_capture(source: &Path, destination: &Path) -> Result<(), String> {
    image::open(source).map_err(|err| format!("missing or invalid fresh capture: {err}"))?;
    let destination_stats = destination.with_extension("stats.txt");
    match std::fs::remove_file(&destination_stats) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(format!(
                "could not retire {}: {err}",
                destination_stats.display()
            ));
        }
    }
    std::fs::copy(source, destination)
        .map_err(|err| format!("could not write {}: {err}", destination.display()))?;
    let source_stats = source.with_extension("stats.txt");
    if source_stats.is_file() {
        if let Err(err) = std::fs::copy(&source_stats, &destination_stats) {
            let _ = std::fs::remove_file(&destination_stats);
            return Err(format!(
                "could not write {}: {err}",
                destination_stats.display()
            ));
        }
    }
    Ok(())
}

/// Pixel comparison of two captures.
struct Diff {
    differing: u64,
    max_delta: u8,
    /// Bounding box of differing pixels: (min_x, min_y, max_x, max_y).
    bounds: Option<(u32, u32, u32, u32)>,
}

fn compare_png(a: &Path, b: &Path) -> Result<Diff, String> {
    let a = image::open(a).map_err(|e| format!("{}: {e}", a.display()))?.to_rgba8();
    let b = image::open(b).map_err(|e| format!("{}: {e}", b.display()))?.to_rgba8();
    if a.dimensions() != b.dimensions() {
        return Err(format!("size {:?} vs {:?}", a.dimensions(), b.dimensions()));
    }
    let mut diff = Diff {
        differing: 0,
        max_delta: 0,
        bounds: None,
    };
    for ((x, y, pa), pb) in a.enumerate_pixels().zip(b.pixels()) {
        let delta = pa.0.iter().zip(pb.0.iter()).map(|(p, q)| p.abs_diff(*q)).max();
        if let Some(delta) = delta.filter(|delta| *delta > 0) {
            diff.differing += 1;
            diff.max_delta = diff.max_delta.max(delta);
            diff.bounds = Some(match diff.bounds {
                None => (x, y, x, y),
                Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
            });
        }
    }
    Ok(diff)
}

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    if argv.len() == 4 && argv[1] == "--diff" {
        report_compare(Path::new(&argv[2]), Path::new(&argv[3]));
        return;
    }
    let Some(args) = parse_args() else {
        eprintln!(
            "usage: golden_capture <out.png> [--scene shell|lone-eagle] [--frame N] [--compare ref.png] [--timeout SECS]"
        );
        std::process::exit(3);
    };
    let Some(exe) = generals_exe() else {
        eprintln!("golden_capture: FAIL generals binary missing");
        std::process::exit(1);
    };
    let work = tempfile::Builder::new()
        .prefix("golden_capture_")
        .tempdir()
        .unwrap_or_else(|error| {
            eprintln!("golden_capture: cannot create working directory: {error}");
            std::process::exit(1);
        })
        .keep();
    let profile = work.join("profile");
    if let Err(err) = std::fs::create_dir_all(&profile) {
        eprintln!("golden_capture: cannot create {}: {err}", profile.display());
        std::process::exit(1);
    }
    let control = work.join("control.txt");
    let status = work.join("status.txt");
    let capture = work.join("capture.png");
    let _ = std::fs::write(&control, b"");
    let _ = std::fs::write(&status, b"");
    let stderr = std::fs::File::create(work.join("stderr.txt")).ok();

    let mut command = Command::new(&exe);
    if let Some(root) =
        std::env::var_os("GENERALS_ASSETS_DIR").or_else(|| std::env::var_os("GENERALS_RETAIL_DIR"))
    {
        let root = std::path::absolute(root).unwrap_or_else(|error| {
            eprintln!("golden_capture: invalid retail path: {error}");
            std::process::exit(1);
        });
        command.env("GENERALS_ASSETS_DIR", root);
    }
    if let Some(view) = &args.view {
        command.env("GENERALS_GOLDEN_VIEW", view);
    }
    if let Some(strikes) = &args.strikes {
        command.env("GENERALS_GOLDEN_STRIKES", strikes);
    }
    let mut child = match command
        .current_dir(workspace_root())
        .args([
            "-runtime_host=headless",
            "-runtime_host_private_profile=1",
            "-windowed",
            "-nologo",
            "-nointro",
        ])
        .arg(format!("-width={}", args.size.0))
        .arg(format!("-height={}", args.size.1))
        .arg(format!("-userdata={}", profile.display()))
        .arg(format!("-gpui_control={}", control.display()))
        .arg(format!("-gpui_status={}", status.display()))
        .arg(format!("-gpui_frame={}", work.join("frame.png").display()))
        .env("GENERALS_RUNTIME_HOST_WND", "1")
        .env("GENERALS_GOLDEN_CAPTURE", &capture)
        .env(
            "GENERALS_GOLDEN_STATE",
            if args.scene == Scene::LoneEagle {
                "ingame"
            } else {
                "menu"
            },
        )
        .env("GENERALS_GOLDEN_LOGIC_FRAME", args.frame.to_string())
        .env("GENERALS_GOLDEN_SURFACE", args.surface.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr.map_or_else(Stdio::null, Stdio::from))
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            eprintln!("golden_capture: spawn {} failed: {err}", exe.display());
            std::process::exit(1);
        }
    };

    let started = Instant::now();
    let mut start_sent = false;
    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("could not wait for game: {error}"));
            }
        }
        if started.elapsed() > args.timeout {
            let _ = child.kill();
            let _ = child.wait();
            break Err("timed out waiting for the offscreen capture".into());
        }
        if args.scene == Scene::LoneEagle
            && !start_sent
            && status_value(&status, "state=").as_deref() == Some("Menu")
        {
            start_sent = std::fs::write(
                &control,
                format!("start_game|mode=skirmish|map=Maps/{0}/{0}.map\n", args.map),
            )
            .is_ok();
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    let result = exit_status
        .and_then(|status| {
            status
                .success()
                .then_some(())
                .ok_or_else(|| format!("game exited with {status}"))
        })
        .and_then(|()| {
            if args.scene == Scene::Shell {
                let rendered_frame = status_value(&status, "logic_frame=")
                    .and_then(|value| value.parse::<u32>().ok());
                if rendered_frame != Some(args.frame) {
                    return Err(format!(
                        "shell capture published presentation frame {rendered_frame:?}, expected {}",
                        args.frame
                    ));
                }
            }
            publish_capture(&capture, &args.out)
        });
    if let Err(error) = result {
        eprintln!(
            "golden_capture: FAIL after {:?}: {error}; logs in {}",
            started.elapsed(),
            work.display()
        );
        std::process::exit(1);
    }
    let stats = capture.with_extension("stats.txt");
    println!(
        "golden_capture: wrote offscreen frame {} in {:?}; {}",
        args.out.display(),
        started.elapsed(),
        std::fs::read_to_string(&stats).unwrap_or_default().trim()
    );
    if std::env::var_os("GENERALS_GOLDEN_KEEP_LOGS").is_some() {
        println!("golden_capture: child logs kept in {}", work.display());
    } else {
        let _ = std::fs::remove_dir_all(&work);
    }

    if let Some(reference) = args.compare {
        report_compare(&reference, &args.out);
    }
}

fn report_compare(reference: &Path, capture: &Path) {
    match compare_png(reference, capture) {
        Ok(diff) if diff.differing == 0 => {
            println!("golden_capture: IDENTICAL to {}", reference.display());
        }
        Ok(diff) => {
            println!(
                "golden_capture: DIFFERS from {}: {} pixels, max channel delta {}, bounds {:?}",
                reference.display(),
                diff.differing,
                diff.max_delta,
                diff.bounds
            );
            std::process::exit(2);
        }
        Err(err) => {
            eprintln!("golden_capture: compare failed: {err}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishing_a_second_capture_retires_stats_from_the_first_run() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("fresh.png");
        let output = directory.path().join("result.png");
        let stats = output.with_extension("stats.txt");
        image::RgbaImage::new(1, 1).save(&source).unwrap();
        std::fs::write(source.with_extension("stats.txt"), "frame=1").unwrap();
        publish_capture(&source, &output).unwrap();
        assert_eq!(std::fs::read_to_string(&stats).unwrap(), "frame=1");

        std::fs::remove_file(source.with_extension("stats.txt")).unwrap();
        image::RgbaImage::from_pixel(1, 1, image::Rgba([120, 0, 0, 255]))
            .save(&source)
            .unwrap();
        publish_capture(&source, &output).unwrap();
        assert!(!stats.exists());
        assert_eq!(
            image::open(output).unwrap().to_rgba8().get_pixel(0, 0).0,
            [120, 0, 0, 255]
        );
    }
}
