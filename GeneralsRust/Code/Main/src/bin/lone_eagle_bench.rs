//! Lone Eagle performance baseline: headless N-tick sim + windowed N-frame present.
//!
//! Writes the baseline under `LONE_EAGLE_BENCH_OUTPUT_DIR` or `GeneralsRust/docs`.
//! Set `LONE_EAGLE_BENCH_MODE` to `windowed` or `headless` to run one mode.
//! LONE_EAGLE_BENCH_WINDOW=1920x1080 requests a logical window size.
//! LONE_EAGLE_BENCH_SURFACE=3840x2160 requires those rendered pixels throughout sampling.
//! Set `LONE_EAGLE_BENCH_SAMPLE=1` to include a macOS call stack capture.

use generals_main::executable_smoke::SmokeOptions;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Default, Clone)]
struct Snap {
    render_size: Option<(u32, u32)>,
    state: String,
    frame: u32,
    windowed_presented_frames: Option<u64>,
    windowed_surface_presents: Option<u64>,
    logic_frame: u32,
    present_ms: f32,
    present_collect_ms: f32,
    present_terrain_ms: f32,
    present_forward_ms: f32,
    radar_pixels: u32,
    render_terrain_chunks: u32,
    last_gameplay_cmd: String,
    startup_phase: String,
    host_update_wall_ms: f32,
    boot_stages: Vec<(u32, String)>,
}

impl Snap {
    /// GPU frames include offscreen occlusion fallbacks; keep this counter
    /// separate from the real surface-present completion gate below.
    fn rendered_frames(&self, windowed: bool) -> Option<u64> {
        if windowed {
            self.windowed_presented_frames
        } else {
            Some(u64::from(self.frame))
        }
    }

    fn completion_frames(&self, windowed: bool) -> Option<u64> {
        if windowed {
            self.windowed_surface_presents
        } else {
            Some(u64::from(self.frame))
        }
    }
}

fn dimensions(value: &str) -> Option<(u32, u32)> {
    let (w, h) = value.trim().split_once('x')?;
    let size = (w.parse().ok()?, h.parse().ok()?);
    (size.0 > 0 && size.1 > 0).then_some(size)
}

fn requested_size(key: &str) -> Option<(u32, u32)> {
    let value = std::env::var_os(key)?;
    Some(value.to_str().and_then(dimensions).unwrap_or_else(|| {
        eprintln!("{key} must be WIDTHxHEIGHT in positive pixels");
        std::process::exit(2);
    }))
}

fn parse_status(path: &Path) -> Option<Snap> {
    let text = fs::read_to_string(path).ok()?;
    if text.trim().is_empty() {
        return None;
    }
    let mut s = Snap::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if k.trim().starts_with("bootstage.") {
            if let Some((ms, stage)) = v.trim().split_once('|') {
                s.boot_stages
                    .push((ms.trim().parse().unwrap_or(0), stage.to_string()));
            }
            continue;
        }
        match k.trim() {
            "render_size" => s.render_size = dimensions(v),
            "state" => s.state = v.trim().to_string(),
            "frame" => s.frame = v.trim().parse().unwrap_or(0),
            "windowed_presented_frames" => s.windowed_presented_frames = v.trim().parse().ok(),
            "windowed_surface_presents" => s.windowed_surface_presents = v.trim().parse().ok(),
            "logic_frame" => s.logic_frame = v.trim().parse().unwrap_or(0),
            "present_ms" => s.present_ms = v.trim().parse().unwrap_or(0.0),
            "present_collect_ms" => s.present_collect_ms = v.trim().parse().unwrap_or(0.0),
            "present_terrain_ms" => s.present_terrain_ms = v.trim().parse().unwrap_or(0.0),
            "present_forward_ms" => s.present_forward_ms = v.trim().parse().unwrap_or(0.0),
            "radar_pixels" => s.radar_pixels = v.trim().parse().unwrap_or(0),
            "render_terrain_chunks" => s.render_terrain_chunks = v.trim().parse().unwrap_or(0),
            "last_gameplay_cmd" => s.last_gameplay_cmd = v.trim().to_string(),
            "startup_phase" => s.startup_phase = v.trim().to_string(),
            "update_cpu_ms" => s.host_update_wall_ms = v.trim().parse().unwrap_or(0.0),
            _ => {}
        }
    }
    Some(s)
}

fn write_control(path: &Path, lines: &[&str]) -> std::io::Result<()> {
    let mut f = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)?;
    for line in lines {
        writeln!(f, "{line}")?;
    }
    f.flush()
}

fn find_generals_exe() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("GENERALS_RUNTIME_EXE") {
        let p = PathBuf::from(path);
        if p.is_file() {
            return Some(p);
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest.parent()?.parent()?;
    // Prefer release for honest ms/tick / boot numbers.
    let candidates = [
        workspace.join("target/release/generals"),
        workspace.join("target/debug/generals"),
        PathBuf::from("target/release/generals"),
        PathBuf::from("target/debug/generals"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg_attr(test, derive(Default))]
struct BenchNumbers {
    render_size: Option<(u32, u32)>,
    mode: &'static str,
    ticks: u32,
    frames: u64,
    surface_presents: Option<u64>,
    ms_per_tick: f64,
    ms_per_rendered_frame: f64,
    peak_radar_pixels: u32,
    peak_terrain_chunks: u32,
    avg_present_ms: f64,
    p95_present_ms: Option<f32>,
    avg_collect_ms: f64,
    avg_terrain_ms: f64,
    avg_forward_ms: f64,
    measure_elapsed_secs: f64,
    sample_path: Option<PathBuf>,
}

impl BenchNumbers {
    fn surface_ms_per_frame(&self) -> Option<f64> {
        let presents = self.surface_presents.filter(|&count| count > 0)?;
        Some(self.measure_elapsed_secs * 1000.0 / presents as f64)
    }
}

fn mean(xs: &[f32]) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    xs.iter().map(|v| f64::from(*v)).sum::<f64>() / xs.len() as f64
}

fn p95(samples: &[f32]) -> Option<f32> {
    let mut times: Vec<_> = samples.iter().copied().filter(|ms| ms.is_finite() && *ms > 0.).collect();
    times.sort_unstable_by(f32::total_cmp);
    times.get((times.len() * 95).div_ceil(100).checked_sub(1)?).copied()
}

// -fps and -nofpslimit are legacy simulation settings. Use the same
// independent presentation rate as the Display menu in this private profile.
fn set_presentation_rate(profile: &Path, fps: u32) -> Result<(), String> {
    let rates = generals_main::cnc_game_engine::PRESENTATION_RATES;
    if !rates.contains(&fps) {
        return Err(format!("Unsupported presentation rate {fps}. Choose from {rates:?}"));
    }
    fs::write(profile.join("RenderLimit.txt"), fps.to_string()).map_err(|e| e.to_string())
}

fn run_mode(
    launch: &str,
    width: u32,
    height: u32,
    n_ticks: u32,
    n_frames: u32,
    timeout: Duration,
    map: &str,
    docs_dir: &Path,
    options: &SmokeOptions,
) -> Result<BenchNumbers, String> {
    let exe = find_generals_exe().ok_or_else(|| "generals binary missing".to_string())?;
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let tmp = std::env::temp_dir().join(format!(
        "lone_eagle_bench_{}_{}",
        launch,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let control_path = tmp.join("control.txt");
    let status_path = tmp.join("status.txt");
    let frame_path = tmp.join("frame.png");
    let user_data = tmp.join("userdata");
    fs::create_dir_all(&user_data).map_err(|e| e.to_string())?;
    let _ = fs::File::create(&control_path);
    let _ = fs::File::create(&status_path);

    let windowed = launch == "windowed";
    let runtime_host_arg = if !windowed {
        "-runtime_host=headless"
    } else {
        "-runtime_host=windowed"
    };

    let expected = windowed.then(|| requested_size("LONE_EAGLE_BENCH_SURFACE")).flatten();
    let mut first_size = None;
    let mut resized = false;
    let mut command = Command::new(&exe);
    if windowed {
        if let Ok(value) = std::env::var("LONE_EAGLE_BENCH_FPS") {
            let fps = value
                .parse::<std::num::NonZeroU32>()
                .map_err(|_| "LONE_EAGLE_BENCH_FPS must be a positive integer".to_string())?;
            set_presentation_rate(&user_data, fps.get())?;
            command.arg("-novsync");
        } else if std::env::var_os("LONE_EAGLE_BENCH_UNCAPPED").is_some() {
            set_presentation_rate(&user_data, 0)?;
            command.arg("-novsync");
        }
        if let Ok(extra) = std::env::var("LONE_EAGLE_BENCH_EXTRA_ARGS") {
            command.args(extra.split_whitespace().map(str::to_owned));
        }
    }
    let capture_sample = windowed
        && std::env::var_os("LONE_EAGLE_BENCH_SAMPLE").is_some_and(|value| value == "1");
    if let Some(assets_dir) = &options.assets_dir {
        command.env("GENERALS_ASSETS_DIR", assets_dir);
    } else {
        command.env_remove("GENERALS_ASSETS_DIR");
    }
    let mut child: Child = command
        .current_dir(&workspace)
        .arg(runtime_host_arg)
        .arg("-runtime_host_private_profile=1")
        .arg(format!("-userdata={}", user_data.display()))
        .arg("-windowed")
        .arg(format!("-width={width}"))
        .arg(format!("-height={height}"))
        .arg(format!("-gpui_control={}", control_path.display()))
        .arg(format!("-gpui_status={}", status_path.display()))
        .arg(format!("-gpui_frame={}", frame_path.display()))
        // Keep present_ms honest: no periodic PNG readback during the bench.
        .arg("-gpui_capture_interval_ms=0")
        .arg("-nologo")
        .arg("-nointro")
        .env(
            "GENERALS_RUNTIME_HOST_WND",
            std::env::var("GENERALS_RUNTIME_HOST_WND").unwrap_or_else(|_| "1".into()),
        )
        .env(
            "RUST_LOG",
            std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(
            fs::File::create(tmp.join("child_stderr.txt")).map_err(|e| e.to_string())?,
        )
        .spawn()
        .map_err(|e| format!("spawn failed: {e}"))?;

    let started = Instant::now();
    let mut phase = 0u8;
    let mut commanded_at = Instant::now();
    let mut measure_start: Option<Instant> = None;
    let mut start_logic = 0u32;
    let mut start_frame = 0u64;
    let mut start_completion_frame = 0u64;
    let mut last_rendered_frame = 0u64;
    let mut last_completion_frame = 0u64;
    let mut present_samples: Vec<f32> = Vec::new();
    let mut collect_samples: Vec<f32> = Vec::new();
    let mut terrain_samples: Vec<f32> = Vec::new();
    let mut forward_samples: Vec<f32> = Vec::new();
    let mut peak_radar = 0u32;
    let mut peak_chunks = 0u32;
    let mut finished = None;
    let mut sample_path = None;
    let mut boot_to_ingame: Option<f32> = None;

    while started.elapsed() < timeout && finished.is_none() {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "{launch}: game exited ({status}) before completing the benchmark. See {}",
                tmp.join("child_stderr.txt").display()
            ));
        }
        if let Some(snap) = parse_status(&status_path) {
            peak_radar = peak_radar.max(snap.radar_pixels);
            peak_chunks = peak_chunks.max(snap.render_terrain_chunks);
            match phase {
                0 => {
                    // Do not drive menus while the host is still Loading catalogs;
                    // early start_game races Object module admission and rejects the map.
                    let ready = matches!(snap.state.as_str(), "MainMenu" | "Shell" | "Menu")
                        && !snap.startup_phase.to_ascii_lowercase().contains("load");
                    if ready {
                        let _ = write_control(&control_path, &["open_skirmish_menu"]);
                        phase = 1;
                        commanded_at = Instant::now();
                    }
                }
                1 => {
                    if snap.last_gameplay_cmd.starts_with("open_skirmish_menu_ok")
                        || commanded_at.elapsed() > Duration::from_secs(8)
                    {
                        // Match present_frame_gate: queue_new_game after Object
                        // catalogs finish admitting (direct start_game can race).
                        if commanded_at.elapsed() < Duration::from_secs(3)
                            && snap.last_gameplay_cmd.starts_with("open_skirmish_menu_ok")
                        {
                            // settle
                        } else {
                            let cmd = format!(
                                "queue_new_game|mode=skirmish|faction=USA|map={map}"
                            );
                            let _ = write_control(&control_path, &[&cmd]);
                            phase = 2;
                            commanded_at = Instant::now();
                        }
                    }
                }
                2 => {
                    if snap.state != "InGame"
                        && commanded_at.elapsed() > Duration::from_secs(25)
                    {
                        let cmd = format!(
                            "start_game|mode=skirmish|faction=USA|map={map}"
                        );
                        let _ = write_control(&control_path, &[&cmd]);
                        commanded_at = Instant::now();
                    }
                    if snap.state == "InGame" && snap.logic_frame > 0 {
                        if boot_to_ingame.is_none() {
                            boot_to_ingame = Some(started.elapsed().as_secs_f32());
                            eprintln!(
                                "lone_eagle_bench: boot_to_InGame={:.2}s ({launch})",
                                boot_to_ingame.unwrap()
                            );
                        }
                        // Let AI settle a few frames, then measure.
                        if measure_start.is_none() {
                            if snap.logic_frame > 30
                                && let Some(frame) = snap.rendered_frames(windowed)
                                && let Some(completion_frame) = snap.completion_frames(windowed)
                            {
                                first_size = snap.render_size;
                                measure_start = Some(Instant::now());
                                start_logic = snap.logic_frame;
                                start_frame = frame;
                                start_completion_frame = completion_frame;
                                last_rendered_frame = frame;
                                last_completion_frame = completion_frame;
                                // A sampling process can alter the timing run.
                                if capture_sample {
                                    if let Ok(sample) = which_sample() {
                                        let out = docs_dir.join(format!(
                                            "lone_eagle_bench_{launch}_sample.txt"
                                        ));
                                        let _ = Command::new(sample)
                                            .args([
                                                &format!("{}", child.id()),
                                                "3",
                                                "-file",
                                                out.to_str().unwrap_or("/tmp/sample.txt"),
                                            ])
                                            .stdout(Stdio::null())
                                            .stderr(Stdio::null())
                                            .spawn();
                                        sample_path = Some(out);
                                    }
                                }
                            }
                        } else if let Some(frame) = snap.rendered_frames(windowed)
                            && let Some(completion_frame) = snap.completion_frames(windowed)
                        {
                            resized |= first_size != snap.render_size;
                            // Status polls can skip frames. When the two deltas
                            // agree, the latest GPU timing is from a real present.
                            let rendered = frame.saturating_sub(last_rendered_frame);
                            let presented = completion_frame.saturating_sub(last_completion_frame);
                            if presented > 0 && presented == rendered && snap.present_ms > 0.0 {
                                present_samples.push(snap.present_ms);
                                collect_samples.push(snap.present_collect_ms);
                                terrain_samples.push(snap.present_terrain_ms);
                                forward_samples.push(snap.present_forward_ms);
                            }
                            last_rendered_frame = frame;
                            last_completion_frame = completion_frame;
                            let logic_delta = snap.logic_frame.saturating_sub(start_logic);
                            let completion_delta =
                                completion_frame.saturating_sub(start_completion_frame);
                            if logic_delta >= n_ticks && completion_delta >= u64::from(n_frames) {
                                finished = Some((Instant::now(), snap));
                                break;
                            }
                        }
                    } else if commanded_at.elapsed() > Duration::from_secs(20) {
                        let cmd = format!(
                            "start_game|mode=skirmish|faction=USA|map={map}"
                        );
                        let _ = write_control(&control_path, &[&cmd]);
                        commanded_at = Instant::now();
                    }
                }
                _ => {}
            }
        }
        thread::sleep(Duration::from_millis(50));
    }

    let completed = finished.is_some();
    let (measured_at, final_snap) =
        finished.unwrap_or_else(|| (Instant::now(), parse_status(&status_path).unwrap_or_default()));
    let measure_elapsed = measure_start
        .map(|start| measured_at.saturating_duration_since(start))
        .unwrap_or_default()
        .as_secs_f64();
    let logic_delta = final_snap.logic_frame.saturating_sub(start_logic);
    let frame_delta = final_snap.rendered_frames(windowed).unwrap_or(0).saturating_sub(start_frame);
    let completion_delta = final_snap
        .completion_frames(windowed)
        .unwrap_or(0)
        .saturating_sub(start_completion_frame);
    let surface_presents = if windowed {
        Some(completion_delta)
    } else {
        None
    };
    let ms_per_tick = (measure_elapsed * 1000.0) / f64::from(logic_delta);
    let ms_per_rendered_frame = (measure_elapsed * 1000.0) / frame_delta as f64;

    // Surface sync stage lines from child stderr (RUST_LOG=info).
    if let Ok(err_txt) = fs::read_to_string(tmp.join("child_stderr.txt")) {
        for line in err_txt.lines() {
            if line.contains("Fast legacy")
                || line.contains("settings parse finished")
                || line.contains("heightmap ready")
                || line.contains("legacy runtime sync finished")
                || line.contains("scripts admitted")
                || line.contains("bootstage")
                || line.contains("Receiving Object admission timing")
                || line.contains("Match start completion timing")
                || line.contains("Native terrain hydration timing")
                || line.contains("Startup catalogs prepared")
            {
                eprintln!("lone_eagle_bench: stage| {line}");
            }
        }
    }
    if !final_snap.boot_stages.is_empty() {
        let mut previous_ms = 0u32;
        for (elapsed_ms, stage) in &final_snap.boot_stages {
            eprintln!(
                "lone_eagle_bench: bootstage +{:>5}ms (total {:>5}ms) {stage}",
                elapsed_ms.saturating_sub(previous_ms),
                elapsed_ms,
            );
            previous_ms = *elapsed_ms;
        }
    }
    if final_snap.host_update_wall_ms > 0.0 {
        eprintln!(
            "lone_eagle_bench: active host update {:.3} ms/frame wall time after host warmup",
            final_snap.host_update_wall_ms,
        );
    }
    if let Some(secs) = boot_to_ingame {
        eprintln!("lone_eagle_bench: summary boot_to_InGame={secs:.2}s launch={launch}");
    } else {
        eprintln!("lone_eagle_bench: summary boot_to_InGame=NOT_REACHED launch={launch}");
    }

    // One on-demand capture for artifacts / PNG gates (not during the timed window).
    if launch == "windowed" {
        let _ = write_control(&control_path, &["request_capture"]);
        let wait_deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < wait_deadline {
            if frame_path.is_file() {
                if let Ok(meta) = fs::metadata(&frame_path) {
                    if meta.len() > 1024 {
                        break;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let _ = write_control(&control_path, &["exit"]);
    thread::sleep(Duration::from_millis(500));
    let _ = child.kill();
    let _ = child.wait();

    if !completed || logic_delta < n_ticks || completion_delta < u64::from(n_frames) {
        let required = if windowed { "surface_presents" } else { "host_frames" };
        let measured_rates = if windowed && measure_elapsed > 0.0 {
            format!(
                ", measured {measure_elapsed:.2}s, GPU frames/s={:.2}, surface presents/s={:.2}, logic ticks/s={:.2}",
                frame_delta as f64 / measure_elapsed,
                completion_delta as f64 / measure_elapsed,
                f64::from(logic_delta) / measure_elapsed,
            )
        } else {
            String::new()
        };
        return Err(format!(
            "{launch}: benchmark incomplete (state={}, ticks={logic_delta}/{n_ticks}, total_frames={frame_delta}, {required}={completion_delta}/{n_frames}{measured_rates}, cmd={})",
            final_snap.state, final_snap.last_gameplay_cmd
        ));
    }

    if windowed && resized {
        return Err("Render surface changed during sampling. Repeat at a fixed size.".into());
    }
    if let Some((w, h)) = first_size {
        eprintln!("lone_eagle_bench: {launch} render surface {w}x{h}");
    }
    if let Some((w, h)) = expected && first_size != expected {
        return Err(format!("Expected a {w}x{h} surface, measured {first_size:?}. Check window size and display scale."));
    }
    Ok(BenchNumbers {
        render_size: first_size,
        mode: if launch == "headless" {
            "headless"
        } else {
            "windowed"
        },
        ticks: logic_delta,
        frames: frame_delta,
        surface_presents,
        ms_per_tick,
        ms_per_rendered_frame,
        peak_radar_pixels: peak_radar,
        peak_terrain_chunks: peak_chunks,
        avg_present_ms: mean(&present_samples),
        p95_present_ms: p95(&present_samples),
        avg_collect_ms: mean(&collect_samples),
        avg_terrain_ms: mean(&terrain_samples),
        avg_forward_ms: mean(&forward_samples),
        measure_elapsed_secs: measure_elapsed,
        sample_path,
    })
}

#[cfg(test)]
mod tests {
    use super::{BenchNumbers, Snap};

    #[test]
    fn dimensions_come_from_the_renderer_instead_of_the_outer_window() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("status.txt");
        std::fs::write(&path, "window_outer_w=1920\nwindow_outer_h=1103\nrender_size=3840x2160\n").unwrap();
        assert_eq!(super::parse_status(&path).unwrap().render_size, Some((3840, 2160)));
        for s in ["0x0", "3840", "x1080", "1920x-1", "1920x1080x2"] {
            assert_eq!(super::dimensions(s), None);
        }
    }

    #[test]
    fn presentation_target_never_changes_logic_settings() {
        let dir = tempfile::tempdir().unwrap();
        super::set_presentation_rate(dir.path(), 120).unwrap();
        let path = dir.path().join("RenderLimit.txt");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "120");
        assert!(super::set_presentation_rate(dir.path(), 121).is_err());
        super::set_presentation_rate(dir.path(), 0).unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "0");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        assert_eq!(super::p95(&[]), None);
        assert_eq!(super::p95(&(1..=20).rev().map(|n| n as f32).collect::<Vec<_>>()), Some(19.));
    }

    #[test]
    fn windowed_gpu_and_surface_counters_have_distinct_roles() {
        let snap = Snap {
            frame: 7,
            windowed_presented_frames: Some(12),
            windowed_surface_presents: Some(4),
            ..Snap::default()
        };

        assert_eq!(snap.rendered_frames(true), Some(12));
        assert_eq!(snap.completion_frames(true), Some(4));
        assert_eq!(snap.rendered_frames(false), Some(7));
        assert_eq!(snap.completion_frames(false), Some(7));
    }

    #[test]
    fn windowed_frame_time_uses_only_surface_presents() {
        let mut numbers = BenchNumbers {
            frames: 120,
            surface_presents: Some(60),
            measure_elapsed_secs: 3.0,
            ms_per_rendered_frame: 25.0,
            ..BenchNumbers::default()
        };

        assert_eq!(numbers.surface_ms_per_frame(), Some(50.0));
        numbers.surface_presents = Some(0);
        assert_eq!(numbers.surface_ms_per_frame(), None);
        numbers.surface_presents = None;
        assert_eq!(numbers.surface_ms_per_frame(), None);
    }
}

fn which_sample() -> Result<PathBuf, ()> {
    let sample = PathBuf::from("/usr/bin/sample");
    sample.is_file().then_some(sample).ok_or(())
}

fn write_docs(path: &Path, rows: &[BenchNumbers], notes: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut f = fs::File::create(path)?;
    writeln!(f, "# Lone Eagle performance baseline")?;
    writeln!(f)?;
    writeln!(
        f,
        "Captured by `lone_eagle_bench` after InGame settles. Windowed `frames` count all rendered GPU frames (including occlusion fallback); `surface presents` count only successfully acquired window surfaces and gate windowed completion. Present-stage averages include samples from surface-present frames only. Headless frames count host updates. Tick and frame times are paced wall-clock measurements."
    )?;
    writeln!(f)?;
    writeln!(
        f,
        "| mode | ticks | frames | surface presents | ms/tick | GPU/host ms/frame | surface ms/frame | avg present_ms | collect | terrain | forward | radar_pixels | terrain_chunks |"
    )?;
    writeln!(
        f,
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    )?;
    for r in rows {
        writeln!(
            f,
            "| {} | {} | {} | {} | {:.3} | {:.3} | {} | {:.3} | {:.3} | {:.3} | {:.3} | {} | {} |",
            r.mode,
            r.ticks,
            r.frames,
            r.surface_presents.map_or_else(|| "—".to_owned(), |count| count.to_string()),
            r.ms_per_tick,
            r.ms_per_rendered_frame,
            r.surface_ms_per_frame()
                .map_or_else(|| "—".to_owned(), |ms| format!("{ms:.3}")),
            r.avg_present_ms,
            r.avg_collect_ms,
            r.avg_terrain_ms,
            r.avg_forward_ms,
            r.peak_radar_pixels,
            r.peak_terrain_chunks
        )?;
    }
    writeln!(f)?;
    writeln!(f, "## Hot spots")?;
    writeln!(f)?;
    writeln!(
        f,
        "Present breakdown comes from `RenderPipeline::execute` residuals (`present_collect_ms` / `present_terrain_ms` / `present_forward_ms`). These are wall-clock durations of CPU stages, including any waits inside them."
    )?;
    for r in rows {
        if let Some((w, h)) = r.render_size {
            writeln!(f, "- **{}** rendered at {w} × {h} pixels.", r.mode)?;
        }
        if let Some(p95) = r.p95_present_ms {
            writeln!(f, "- **{}** sampled CPU present time at the 95th percentile was {p95:.3} ms.", r.mode)?;
        }
        let mut parts = BTreeMap::new();
        parts.insert("collect", r.avg_collect_ms);
        parts.insert("terrain", r.avg_terrain_ms);
        parts.insert("forward", r.avg_forward_ms);
        let mut ordered: Vec<_> = parts.into_iter().collect();
        ordered.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        writeln!(
            f,
            "- **{}**: top present stages {:?}{}",
            r.mode,
            ordered,
            r.sample_path
                .as_ref()
                .map(|p| format!("; sample={}", p.display()))
                .unwrap_or_default()
        )?;
    }
    writeln!(f)?;
    writeln!(f, "## Notes")?;
    writeln!(f)?;
    writeln!(f, "{notes}")?;
    Ok(())
}

fn main() {
    let n_ticks: u32 = std::env::var("LONE_EAGLE_BENCH_TICKS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    let n_frames: u32 = std::env::var("LONE_EAGLE_BENCH_FRAMES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(180);
    let timeout = Duration::from_secs(
        std::env::var("LONE_EAGLE_BENCH_TIMEOUT_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(600),
    );
    let (width, height) = requested_size("LONE_EAGLE_BENCH_WINDOW").unwrap_or((1280, 720));
    let windowed = ("windowed", width, height, n_frames);
    let headless = ("headless", 640, 480, 1);
    let both = [windowed, headless];
    let modes = match std::env::var("LONE_EAGLE_BENCH_MODE").as_deref() {
        Err(std::env::VarError::NotPresent) | Ok("both") => &both[..],
        Ok("windowed") => std::slice::from_ref(&windowed),
        Ok("headless") => std::slice::from_ref(&headless),
        _ => {
            eprintln!("lone_eagle_bench: LONE_EAGLE_BENCH_MODE must be both, windowed, or headless");
            std::process::exit(2);
        }
    };
    let Some(options) = SmokeOptions::discover_retail() else {
        eprintln!("lone_eagle_bench: SKIP retail missing");
        std::process::exit(0);
    };
    let Some(map) = options.lone_eagle_map() else {
        eprintln!("lone_eagle_bench: SKIP Lone Eagle missing");
        std::process::exit(0);
    };
    eprintln!("lone_eagle_bench: map={map}");
    let docs_dir = std::env::var_os("LONE_EAGLE_BENCH_OUTPUT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs"));
    if let Err(error) = fs::create_dir_all(&docs_dir) {
        eprintln!("lone_eagle_bench: cannot create {} ({error})", docs_dir.display());
        std::process::exit(1);
    }
    let docs_path = docs_dir.join("lone_eagle_perf_baseline.md");
    let mut rows = Vec::new();
    let mut notes = String::new();

    for &(mode, width, height, frames) in modes {
        match run_mode(
            mode, width, height, n_ticks, frames, timeout, &map, &docs_dir, &options,
        ) {
            Ok(r) => {
                if mode == "windowed" {
                    let surface_ms = r.surface_ms_per_frame();
                    eprintln!(
                        "lone_eagle_bench: windowed surface_ms/frame={} gpu_ms/frame={:.3} gpu_fps={:.2} surface_fps={} logic_hz={:.2} present_ms={:.3} (collect={:.3} terrain={:.3} forward={:.3}) radar_pixels={}",
                        surface_ms.map_or_else(|| "unknown".to_owned(), |ms| format!("{ms:.3}")),
                        r.ms_per_rendered_frame,
                        1000.0 / r.ms_per_rendered_frame,
                        surface_ms.map_or_else(
                            || "unknown".to_owned(),
                            |ms| format!("{:.2}", 1000.0 / ms),
                        ),
                        1000.0 / r.ms_per_tick,
                        r.avg_present_ms,
                        r.avg_collect_ms,
                        r.avg_terrain_ms,
                        r.avg_forward_ms,
                        r.peak_radar_pixels
                    );
                } else {
                    eprintln!(
                        "lone_eagle_bench: headless ms/tick={:.3} ticks={} radar_pixels={}",
                        r.ms_per_tick,
                        r.ticks,
                        r.peak_radar_pixels
                    );
                }
                rows.push(r);
            }
            Err(error) => {
                eprintln!("lone_eagle_bench: {mode} FAIL {error}");
                notes.push_str(&format!("- {mode} failed: {error}\n"));
            }
        }
    }

    if notes.is_empty() {
        notes.push_str("- Baseline captured successfully.\n");
    }
    if let Err(e) = write_docs(&docs_path, &rows, &notes) {
        eprintln!("lone_eagle_bench: docs write failed: {e}");
        std::process::exit(1);
    }
    println!("lone_eagle_bench: wrote {}", docs_path.display());
    if rows.len() != modes.len() {
        std::process::exit(1);
    }
}
