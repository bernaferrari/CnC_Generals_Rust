//! Control, diagnostics and frame capture for the optional runtime host.

mod backdrop;

use super::{CnCGameEngine, InteractivePlayabilityEvidence};
use crate::command_line::CommandLineArgs;
use crate::platform::MonotonicInstant as Instant;
use log::{info, warn};
use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Wall-clock phases of one windowed runtime-host update.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RuntimeUpdateTimings {
    pub(super) fixed_logic: Duration,
    pub(super) submit_wait: Duration,
    pub(super) publish_frame: Duration,
    pub(super) snapshot_build: Duration,
    pub(super) client_shell: Duration,
    pub(super) hud_and_post_update: Duration,
}

/// A construction command's exact admitted Object and controlling player.
#[derive(Debug, Clone, Copy)]
pub(super) struct RuntimeHostConstruction {
    pub(super) id: crate::game_logic::ObjectId,
    pub(super) player: u32,
    pub(super) generation: u64,
    pub(super) epoch: u64,
}

#[derive(Debug, Default)]
pub(super) struct RuntimeHostSnapshot {
    pub(super) state: String,
    pub(super) ui_screen: String,
    pub(super) skirmish_menu_ok: bool,
    pub(super) paused: bool,
    pub(super) fps: f32,
    pub(super) startup_progress: f32,
    pub(super) startup_phase: String,
    pub(super) map: String,
    pub(super) frame: u32,
    pub(super) logic_frame: u32,
    pub(super) logic_steps: u32,
    pub(super) roster: crate::presentation_frame::FriendlyRoster,
    pub(super) build_preview: String,
    pub(super) world: super::dispatch::RuntimeWorldStatus,
    pub(super) last_gameplay_cmd: String,
    pub(super) match_over: bool,
    pub(super) victory_label: String,
    pub(super) presentation_frame_ok: bool,
    pub(super) presentation_frame_shared: bool,
    pub(super) presentation_object_count: u32,
    pub(super) shell: ShellStatus,
    pub(super) waypoint_mode: bool,
    pub(super) window_visible: bool,
    pub(super) evidence: InteractivePlayabilityEvidence,
    pub(super) pending_capture: bool,
    pub(super) render: RenderStatus,
    pub(super) worker: WorkerStatus,
    pub(super) host_update_ms: f32,
    pub(super) host_update_timings: Option<RuntimeUpdateTimings>,
    pub(super) host_render_ms: f32,
    pub(super) status_build_ms: f32,
    pub(super) present_period_ms: Option<f32>,
    pub(super) camera: Option<CameraStatus>,
    pub(super) window_rect: (i32, i32, u32, u32),
    pub(super) gadget_hits: Vec<String>,
}

#[derive(Debug, Default)]
pub(super) struct ShellStatus {
    pub(super) screen_count: u32,
    pub(super) top_wnd: String,
    pub(super) active: bool,
}

#[derive(Debug, PartialEq)]
pub(super) struct CameraStatus {
    pub(super) displayed: [f32; 3],
    pub(super) position: glam::Vec3,
    pub(super) target: glam::Vec3,
    pub(super) constraints: Option<[f32; 4]>,
}

#[derive(Debug, Default)]
pub(super) struct RenderStatus {
    pub(super) live_fallback_reads: u32,
    pub(super) alive_objects: u32,
    pub(super) fow_filtered: u32,
    pub(super) item_count: u32,
    pub(super) terrain_chunks: u32,
    pub(super) models: u32,
    pub(super) ui: u32,
    pub(super) selection: u32,
    pub(super) model_missing: u32,
    pub(super) frustum_culled: u32,
    pub(super) fow_summary: String,
    pub(super) present_ms: f32,
    pub(super) present_collect_ms: f32,
    pub(super) present_terrain_ms: f32,
    pub(super) present_forward_ms: f32,
    pub(super) frame_phases_ms: (f32, f32),
    pub(super) forward_draw_calls: u32,
    pub(super) size: (u32, u32),
    pub(super) frame_stats: String,
}

#[derive(Debug, Default)]
pub(super) struct WorkerStatus {
    ticks: u64,
    tick_ms: Option<super::sim_worker::TickHistogram>,
    rendered_world_steps: u64,
    rendered_identity: Option<(u64, u32)>,
    skipped_rendered_steps: u64,
    surface_world_steps: u64,
    surface_identity: Option<(u64, u32)>,
    sample: Option<super::sim_worker::StepSample>,
    period_ns: u128,
    surface_step_ns: u128,
    skipped_surface_steps: u64,
    surface_rollbacks: u64,
    retained_motion_steps: u64,
    retained_mesh_updates: u64,
}

impl WorkerStatus {
    pub(super) fn capture(worker: &super::sim_worker::SimWorker) -> Self {
        let (sample, tick_ms) = worker.step_statistics();
        Self {
            ticks: worker.completed_ticks,
            tick_ms,
            sample: Some(sample),
            period_ns: worker.wall_period.as_nanos(),
            surface_step_ns: worker.surface_elapsed.as_nanos(),
            skipped_surface_steps: worker.skipped_surface_steps,
            surface_rollbacks: worker.surface_rollbacks,
            surface_identity: worker.last_surface_step,
            surface_world_steps: worker.surface_steps,
            rendered_world_steps: worker.rendered_steps,
            rendered_identity: worker.last_rendered_step,
            skipped_rendered_steps: worker.skipped_rendered_steps,
            retained_motion_steps: worker.retained_motion_steps,
            retained_mesh_updates: worker.retained_mesh_updates,
        }
    }
}

const WARMUP_FRAMES: u64 = 180;
const SURFACE_GAP_MS: [u64; 6] = [9, 12, 17, 25, 50, 100];

/// Completion retains the request time for the next periodic capture.
#[derive(Debug)]
enum CaptureRequest {
    Idle,
    Pending(Instant),
    Finished(Instant),
}

impl CaptureRequest {
    fn finish(&mut self) {
        if let Self::Pending(start) = *self {
            *self = Self::Finished(start);
        }
    }

    fn due(&self, interval: Duration) -> bool {
        !interval.is_zero()
            && match self {
                Self::Idle => true,
                Self::Pending(_) => false,
                Self::Finished(start) => start.elapsed() >= interval,
            }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct SurfaceCounts {
    presents: u64,
    occlusions: u64,
    gaps: [u64; SURFACE_GAP_MS.len()],
}

#[derive(Debug)]
pub(super) struct RuntimeHostBridge {
    pub(super) virtual_host: bool,
    control_path: PathBuf,
    status_path: PathBuf,
    frame_path: PathBuf,
    capture_path: PathBuf,
    frame_meta_path: PathBuf,
    fallback: Option<(Vec<u8>, f32)>,
    last_published_frame: u32,
    capture: CaptureRequest,
    /// Diagnostic host override; zero disables periodic PNG readback while
    /// explicit capture requests and windowed rendering continue normally.
    capture_interval_override: Option<Duration>,
    has_published_live_frame: bool,
    last_surface_present: Option<Instant>,
    surface: SurfaceCounts,
    first_draw: Option<((u64, u32), SurfaceCounts)>,
    created_at: Instant,
    last_capture_health_log_at: Option<Instant>,
    boot_stages: Vec<(u32, String, String)>,
    status_buffer: String,
    update_cpu_us_total: u64,
    update_cpu_samples: u64,
}

/// Named WND gadgets an OS clicker may aim at (menu → match). Diagnostic only.
pub(super) const STATUS_GADGET_HIT_NAMES: &[&str] = &[
    "MainMenu.wnd:ButtonSinglePlayer",
    "MainMenu.wnd:ButtonSkirmish",
    "MainMenu.wnd:ButtonUSA",
    "MainMenu.wnd:ButtonGLA",
    "MainMenu.wnd:ButtonChina",
    "MainMenu.wnd:ButtonChallenge",
    "MainMenu.wnd:ButtonSingleBack",
    "MainMenu.wnd:ButtonEasy",
    "MainMenu.wnd:ButtonMedium",
    "MainMenu.wnd:ButtonHard",
    "MainMenu.wnd:ButtonDiffBack",
    "SkirmishGameOptionsMenu.wnd:ButtonStart",
    "SkirmishMapSelectMenu.wnd:ButtonOk",
    // In-match command-grid cameos (ControlBar.wnd ButtonCommand01-14). A slot
    // publishes only when a live, enabled, non-hidden window hit-tests at its
    // own center, so empty/unbound slots stay omitted (BuildUiHunt drive aid).
    "ControlBar.wnd:ButtonCommand01",
    "ControlBar.wnd:ButtonCommand02",
    "ControlBar.wnd:ButtonCommand03",
    "ControlBar.wnd:ButtonCommand04",
    "ControlBar.wnd:ButtonCommand05",
    "ControlBar.wnd:ButtonCommand06",
    "ControlBar.wnd:ButtonCommand07",
    "ControlBar.wnd:ButtonCommand08",
    "ControlBar.wnd:ButtonCommand09",
    "ControlBar.wnd:ButtonCommand10",
    "ControlBar.wnd:ButtonCommand11",
    "ControlBar.wnd:ButtonCommand12",
    "ControlBar.wnd:ButtonCommand13",
    "ControlBar.wnd:ButtonCommand14",
    // In-match save/load chain (SaveLoadUiHunt drive aid): QuitMenu
    // ButtonSaveLoad opens PopupSaveLoad.wnd; ListboxGames publishes the
    // list center for affine row-1 math; confirm buttons publish only while
    // their HIDDEN parent is shown. Same diagnostic-only contract as above.
    "QuitMenu.wnd:ButtonSaveLoad",
    "QuitMenu.wnd:ButtonReturn",
    "PopupSaveLoad.wnd:ButtonSave",
    "PopupSaveLoad.wnd:ButtonLoad",
    "PopupSaveLoad.wnd:ButtonSaveDescConfirm",
    "PopupSaveLoad.wnd:ButtonOverwriteConfirm",
    "PopupSaveLoad.wnd:ButtonLoadConfirm",
    "PopupSaveLoad.wnd:ListboxGames",
];

/// Diagnostic clicker-aim fragment for status.txt. Never writes playable_claim
/// or five-flag evidence keys.
fn write_clicker_aim_status(
    out: &mut String,
    (x, y, width, height): (i32, i32, u32, u32),
    gadget_hits: &[String],
) -> std::fmt::Result {
    writeln!(
        out,
        "window_outer_x={x}\nwindow_outer_y={y}\nwindow_outer_w={width}\nwindow_outer_h={height}"
    )?;
    for hit in gadget_hits {
        let hit = hit.trim();
        if hit.is_empty() {
            continue;
        }
        out.push_str("gadget_hit=");
        out.push_str(hit);
        out.push('\n');
    }
    Ok(())
}

impl WorkerStatus {
    fn write_status(&self, payload: &mut String) -> std::fmt::Result {
        let (logic_ms, pose_ms) = self
            .sample
            .as_ref()
            .map_or((0., 0.), |s| (s.logic_ms, s.pose_ms));
        writeln!(payload, "worker_ticks={}", self.ticks)?;
        if let Some(buckets) = &self.tick_ms {
            writeln!(payload, "worker_tick_ms={buckets:?}")?;
        }
        writeln!(payload, "rendered_world_steps={}", self.rendered_world_steps)?;
        writeln!(payload, "skipped_rendered_steps={}", self.skipped_rendered_steps)?;
        if let Some((epoch, tick)) = self.rendered_identity {
            writeln!(payload, "rendered_epoch={epoch}\nrendered_tick={tick}")?;
        }
        writeln!(
            payload,
            "worker_period_ns={}\nsurface_step_ns={}\nskipped_surface_steps={}\nworker_logic_ms={:.3}\nworker_pose_ms={:.3}",
            self.period_ns, self.surface_step_ns, self.skipped_surface_steps, logic_ms, pose_ms,
        )?;
        writeln!(payload, "surface_rollbacks={}", self.surface_rollbacks)?;
        if let Some((epoch, tick)) = self.surface_identity {
            writeln!(payload, "surface_epoch={epoch}\nsurface_tick={tick}")?;
        }
        if let Some(sample) = &self.sample
            && let Ok(json) = serde_json::to_string(sample)
        {
            writeln!(payload, "worker_sample={json}")?;
        }
        writeln!(payload, "surface_world_steps={}", self.surface_world_steps)?;
        writeln!(
            payload,
            "retained_motion_steps={}",
            self.retained_motion_steps
        )?;
        writeln!(
            payload,
            "retained_mesh_updates={}",
            self.retained_mesh_updates
        )?;
        Ok(())
    }
}

#[cfg(feature = "game_client")]
#[test]
fn worker_status_distinguishes_offscreen_draws_from_visible_steps() {
    let mut worker = super::sim_worker::SimWorker::spawn().unwrap();
    let mut payload = String::new();
    WorkerStatus::capture(&worker).write_status(&mut payload).unwrap();
    assert!(!payload.contains("rendered_tick="));
    assert!(!payload.contains("rendered_epoch="));
    assert!(payload.lines().any(|line| line == "skipped_rendered_steps=0"));

    assert!(payload.lines().any(|line| line == "surface_rollbacks=0"));

    worker.record_rendered_step(7, 30, true);
    worker.record_rendered_step(7, 32, false);
    worker.record_rendered_step(7, 29, true);
    payload.clear();
    WorkerStatus::capture(&worker).write_status(&mut payload).unwrap();
    for field in [
        "rendered_epoch=7", "rendered_tick=32", "rendered_world_steps=2",
        "skipped_rendered_steps=1", "surface_tick=30", "skipped_surface_steps=0",
        "surface_epoch=7", "surface_world_steps=1", "surface_rollbacks=1",
    ] {
        assert!(payload.lines().any(|line| line == field), "{field} missing from {payload}");
    }
}

impl RenderStatus {
    fn write_counts(&self, payload: &mut String) -> std::fmt::Result {
        writeln!(payload, "render_alive_objects={}", self.alive_objects)?;
        writeln!(payload, "render_fow_filtered={}", self.fow_filtered)?;
        writeln!(payload, "render_item_count={}", self.item_count)?;
        writeln!(payload, "render_terrain_chunks={}", self.terrain_chunks)?;
        writeln!(payload, "render_models={}", self.models)?;
        writeln!(payload, "render_ui={}", self.ui)?;
        writeln!(payload, "render_selection={}", self.selection)?;
        writeln!(payload, "render_model_missing={}", self.model_missing)?;
        writeln!(payload, "render_frustum_culled={}", self.frustum_culled)?;
        writeln!(payload, "fow_summary={}", self.fow_summary)?;
        Ok(())
    }
}

impl RuntimeHostSnapshot {
    fn write_match(&self, payload: &mut String) -> std::fmt::Result {
        writeln!(payload, "logic_frame={}", self.logic_frame)?;
        writeln!(payload, "logic_steps={}", self.logic_steps)?;
        writeln!(
            payload,
            "under_construction={}",
            self.roster.under_construction
        )?;
        writeln!(
            payload,
            "construction_sample={}\nbuild_preview={}\nbuild_position={}",
            self.roster.construction_sample.as_deref().unwrap_or("-"),
            self.build_preview,
            self.roster.build_position.as_deref().unwrap_or("-")
        )?;
        if let Some(construction) = self.world.construction {
            writeln!(payload, "construction={}", construction.encode())?;
        }
        writeln!(payload, "match_damage_applied={:.3}", self.world.damage)?;
        writeln!(payload, "match_kills={}", self.world.kills)?;
        writeln!(payload, "selected_count={}", self.roster.selected)?;
        writeln!(payload, "local_mobile_units={}", self.roster.mobile)?;
        writeln!(payload, "last_gameplay_cmd={}", self.last_gameplay_cmd)?;
        writeln!(payload, "match_over={}", self.match_over)?;
        writeln!(payload, "victory_label={}", self.victory_label)?;
        writeln!(
            payload,
            "presentation_frame_ok={}",
            self.presentation_frame_ok
        )?;
        writeln!(
            payload,
            "presentation_object_count={}",
            self.presentation_object_count
        )?;
        writeln!(payload, "shell_screen_count={}", self.shell.screen_count)?;
        writeln!(payload, "shell_top_wnd={}", self.shell.top_wnd)?;
        writeln!(payload, "shell_active={}", self.shell.active)?;
        writeln!(
            payload,
            "presentation_live_fallback_reads={}",
            self.render.live_fallback_reads
        )?;
        writeln!(payload, "waypoint_mode={}", self.waypoint_mode)?;
        Ok(())
    }

    fn write_playability(&self, payload: &mut String, live_frame_ok: bool, virtual_host: bool) -> std::fmt::Result {
        let visible = self.window_visible && !virtual_host;
        if virtual_host {
            writeln!(payload, "virtual_host=1")?;
        }
        let navigation = self.evidence.wnd_menu_to_match_complete();
        writeln!(payload, "live_frame_ok={live_frame_ok}")?;
        writeln!(payload, "window_visible={visible}")?;
        writeln!(payload, "wnd_widget_tree_nav={navigation}")?;
        let ingame = matches!(self.state.as_str(), "InGame" | "Paused");
        let gameplay = self.evidence.gameplay_complete();
        let sit_through_missing =
            crate::executable_smoke::ExecutableSmokeResult::retail_sit_through_missing_flags(
                visible,
                navigation,
                live_frame_ok,
                ingame,
                gameplay,
            );
        writeln!(payload, "ingame={ingame}")?;
        writeln!(payload, "gameplay={gameplay}")?;
        writeln!(payload, "interactive_menu_wnd_match={}", navigation)?;
        writeln!(
            payload,
            "physical_build_and_produce={}",
            self.evidence.build_and_produce_complete()
        )?;
        writeln!(
            payload,
            "physical_gather_resources={}",
            self.evidence.gather_resources_complete()
        )?;
        writeln!(
            payload,
            "physical_save_load_continue={}",
            self.evidence.save_load_continue_complete()
        )?;
        writeln!(payload, "retail_sit_through_missing={sit_through_missing}")?;
        Ok(())
    }

    fn write_timings_and_view(&self, payload: &mut String) -> std::fmt::Result {
        writeln!(payload, "host_update_ms={:.3}", self.host_update_ms)?;
        if let Some(timings) = self.host_update_timings {
            for (key, duration) in [
                ("host_fixed_logic_ms", timings.fixed_logic),
                ("host_submit_wait_ms", timings.submit_wait),
                ("host_publish_frame_ms", timings.publish_frame),
                ("host_snapshot_build_ms", timings.snapshot_build),
                ("host_client_shell_ms", timings.client_shell),
                ("host_hud_and_post_update_ms", timings.hud_and_post_update),
            ] {
                let ms = duration.as_secs_f32() * 1000.0;
                writeln!(payload, "{key}={ms:.3}")?;
            }
        }
        writeln!(payload, "host_render_ms={:.3}", self.host_render_ms)?;
        writeln!(payload, "status_build_ms={:.3}", self.status_build_ms)?;
        if let Some(period) = self.present_period_ms {
            writeln!(payload, "present_period_ms={period:.3}")?;
        }
        for (key, ms) in [
            ("present_ms", self.render.present_ms),
            ("present_collect_ms", self.render.present_collect_ms),
            ("present_terrain_ms", self.render.present_terrain_ms),
            ("present_forward_ms", self.render.present_forward_ms),
            ("begin_frame_ms", self.render.frame_phases_ms.0),
            ("finish_frame_ms", self.render.frame_phases_ms.1),
        ] {
            writeln!(payload, "{key}={ms:.3}")?;
        }
        writeln!(
            payload,
            "forward_draw_calls={}",
            self.render.forward_draw_calls
        )?;
        let (width, height) = self.render.size;
        writeln!(payload, "render_size={width}x{height}")?;
        writeln!(payload, "render_frame_stats={}", self.render.frame_stats)?;
        if let Some(camera) = &self.camera {
            let [x, y, z] = camera.displayed;
            writeln!(payload, "displayed_camera_pos={x:.4},{y:.4},{z:.4}")?;
            for (key, p) in [
                ("camera_pos", camera.position),
                ("camera_target", camera.target),
            ] {
                writeln!(payload, "{key}={:.1},{:.1},{:.1}", p.x, p.y, p.z)?;
            }
            match camera.constraints {
                Some([x0, x1, z0, z1]) => writeln!(
                    payload,
                    "camera_constraints={x0:.1},{x1:.1},{z0:.1},{z1:.1}"
                )?,
                None => writeln!(payload, "camera_constraints=none")?,
            }
            match self.world.local_base {
                Some(p) => writeln!(
                    payload,
                    "camera_local_base={:.1},{:.1},{:.1}",
                    p.x, p.y, p.z
                )?,
                None => writeln!(payload, "camera_local_base=none")?,
            }
        } else {
            payload.push_str("displayed_camera_pos=0.0000,0.0000,0.0000\ncamera_pos=\ncamera_target=\ncamera_constraints=\ncamera_local_base=\n");
        }
        writeln!(
            payload,
            "sample_unit_pos={}",
            self.roster.sample.as_deref().unwrap_or("-")
        )?;
        write_clicker_aim_status(payload, self.window_rect, &self.gadget_hits)?;
        Ok(())
    }
}

impl CnCGameEngine {
    pub(super) fn frame_status_snapshot(
        &mut self,
        update_ms: f32,
        render_ms: f32,
        present_period: Option<Duration>,
    ) -> RuntimeHostSnapshot {
        let started = Instant::now();
        let mut snapshot = self.runtime_host_status_snapshot();
        snapshot.status_build_ms = started.elapsed().as_secs_f32() * 1000.0;
        snapshot.host_update_ms = update_ms;
        snapshot.host_render_ms = render_ms;
        snapshot.present_period_ms = present_period.map(|p| p.as_secs_f32() * 1000.0);
        snapshot
    }
}

impl RuntimeHostBridge {
    /// Acknowledge each command before applying the next one, even if the
    /// next command fails. GPUI handles its own quickload acknowledgements.
    pub(super) fn process_commands(&mut self, engine: &mut CnCGameEngine) -> Result<(), String> {
        for command in self.drain_commands() {
            engine.apply_runtime_host_command(&command)?;
            info!("runtime_host command applied: {command}");
            self.publish_status(&engine.runtime_host_status_snapshot());
        }
        self.flush_capture(engine);
        Ok(())
    }

    pub(super) fn flush_capture(&mut self, engine: &mut CnCGameEngine) {
        if engine.take_runtime_host_pending_capture() {
            self.force_capture_request(&engine.render.ww3d);
        }
    }

    pub(super) const CAPTURE_REQUEST_INTERVAL_LOADING: Duration = Duration::from_millis(120);
    // Diagnostic host only — C++ W3D never PNG-encodes the backbuffer each frame.
    // 500ms keeps smoke/GPUI frames fresh without dominating present_ms.
    pub(super) const CAPTURE_REQUEST_INTERVAL_INTERACTIVE: Duration = Duration::from_millis(500);
    pub(super) const CAPTURE_REQUEST_TIMEOUT: Duration = Duration::from_secs(3);

    fn force_capture_request(&mut self, ww3d: &ww3d_engine::SharedEngine) {
        ww3d.lock().make_screenshot(&self.capture_path);
        self.capture = CaptureRequest::Pending(Instant::now());
    }

    /// Latch live_frame_ok when the windowed renderer produces GPU color.
    pub(super) fn note_windowed_gpu_frame(
        &mut self,
        output: ww3d_renderer_3d::rendering::wgpu_main_renderer::WindowFrameOutput,
    ) {
        use ww3d_renderer_3d::rendering::wgpu_main_renderer::WindowFrameOutput;
        match output {
            WindowFrameOutput::Surface => {
                self.surface.presents += 1;
                let now = Instant::now();
                if let Some(last) = self.last_surface_present.replace(now) {
                    let gap = now.duration_since(last);
                    for (count, ms) in self.surface.gaps.iter_mut().zip(SURFACE_GAP_MS) {
                        *count += u64::from(gap > Duration::from_millis(ms));
                    }
                }
            }
            WindowFrameOutput::OcclusionFallback | WindowFrameOutput::Offscreen => {
                self.last_surface_present = None;
                self.surface.occlusions += 1;
            }
        }
        if !self.has_published_live_frame {
            info!(
                "Runtime host latched live_frame_ok from windowed GPU output {output:?} (frame={})",
                self.last_published_frame
            );
        }
        self.has_published_live_frame = true;
    }

    pub(super) fn capture_interval_for_state(state: &str) -> Duration {
        match state {
            "Menu" | "InGame" | "Paused" => Self::CAPTURE_REQUEST_INTERVAL_INTERACTIVE,
            _ => Self::CAPTURE_REQUEST_INTERVAL_LOADING,
        }
    }

    pub(super) fn is_headless_mode(args: &CommandLineArgs) -> bool {
        args.get_option_value("runtime_host")
            .map(|mode| mode.trim().eq_ignore_ascii_case("headless"))
            .unwrap_or(false)
    }

    /// Any non-empty `--runtime_host` (headless or windowed) with GPUI paths.
    pub(super) fn is_runtime_host_requested(args: &CommandLineArgs) -> bool {
        args.get_option_value("runtime_host")
            .map(|mode| !mode.trim().is_empty())
            .unwrap_or(false)
    }

    pub(super) fn from_command_line(args: &CommandLineArgs) -> Option<Self> {
        if !Self::is_runtime_host_requested(args) {
            return None;
        }
        let control_path = PathBuf::from(args.get_option_value("gpui_control")?);
        let status_path = PathBuf::from(args.get_option_value("gpui_status")?);
        let frame_path = PathBuf::from(args.get_option_value("gpui_frame")?);
        let capture_path = frame_path.with_extension("png.capture");
        let frame_meta_path = frame_path.with_extension("png.meta");

        let _ = fs::remove_file(&control_path);
        let _ = fs::remove_file(&status_path);
        let _ = fs::remove_file(&frame_path);
        let _ = fs::remove_file(&capture_path);
        let _ = fs::remove_file(&frame_meta_path);

        Some(Self {
            virtual_host: args.virtual_host(),
            control_path,
            status_path,
            frame_path,
            capture_path,
            frame_meta_path,
            fallback: None,
            last_published_frame: 0,
            capture: CaptureRequest::Idle,
            capture_interval_override: args
                .get_option_value("gpui_capture_interval_ms")
                .and_then(|value| value.parse::<u64>().ok())
                .map(Duration::from_millis),
            has_published_live_frame: false,
            last_surface_present: None,
            surface: SurfaceCounts::default(),
            first_draw: None,
            created_at: Instant::now(),
            boot_stages: Vec::new(),
            status_buffer: String::new(),
            update_cpu_us_total: 0,
            update_cpu_samples: 0,
            last_capture_health_log_at: None,
        })
    }

    pub(super) fn drain_commands(&mut self) -> Vec<String> {
        // Read via fs::read_to_string + atomic clear. OpenOptions
        // read/write without an explicit seek(0) can miss peer writes on some
        // platforms; empty drains left smoke stuck at MainMenu forever.
        let payload = match fs::read_to_string(&self.control_path) {
            Ok(text) => text,
            Err(_) => return Vec::new(),
        };
        if payload.trim().is_empty() {
            return Vec::new();
        }
        // Clear after successful read so each command is consumed once.
        if let Err(err) = fs::write(&self.control_path, b"") {
            warn!(
                "Runtime host failed clearing control file {}: {err}",
                self.control_path.display()
            );
        }
        let cmds: Vec<String> = payload
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(|line| line.to_string())
            .collect();
        if !cmds.is_empty() {
            info!(
                "Runtime host drained {} control command(s): {:?}",
                cmds.len(),
                cmds.iter().take(4).collect::<Vec<_>>()
            );
        }
        cmds
    }

    pub(super) fn publish_booting(&mut self) {
        self.publish_booting_from_winit_query(true, Some(false));
    }

    /// Boot residual uses the same winit query as the live snapshot.
    /// No window yet → pass `Some(false)`. Never forge `true`.
    pub(super) fn publish_booting_from_winit_query(
        &mut self,
        headless: bool,
        is_visible: Option<bool>,
    ) {
        let window_visible =
            crate::executable_smoke::ExecutableSmokeResult::window_visible_from_winit_query(
                headless, is_visible,
            );
        let snapshot = RuntimeHostSnapshot {
            state: "Booting".into(),
            ui_screen: "None".into(),
            startup_phase: "Booting runtime".into(),
            map: "-".into(),
            frame: self.last_published_frame,
            build_preview: "-".into(),
            window_visible,
            ..Default::default()
        };
        self.publish_status(&snapshot);
    }

    pub(super) fn publish_runtime(
        &mut self,
        ww3d: &ww3d_engine::SharedEngine,
        snapshot: &RuntimeHostSnapshot,
    ) {
        // Promote capture before status so live_frame_ok reflects this frame.
        self.publish_frame(ww3d, snapshot.frame, &snapshot.state);
        self.publish_status(snapshot);
    }

    pub(super) fn note_update_cpu(&mut self, elapsed: Duration) {
        // Steady-state accounting: the first InGame frames carry one-time warmup
        // cost (shader compilation, terrain hydration, first-use lazy init) that
        // is not representative of simulation cost. Match the audit methodology
        // by skipping them; the mean is over frames after the warmup window.
        self.update_cpu_samples = self.update_cpu_samples.saturating_add(1);
        if self.update_cpu_samples > WARMUP_FRAMES {
            self.update_cpu_us_total = self
                .update_cpu_us_total
                .saturating_add(elapsed.as_micros() as u64);
        }
    }

    pub(super) fn publish_status(&mut self, snapshot: &RuntimeHostSnapshot) {
        if self.boot_stages.last().is_none_or(|(_, state, phase)| {
            state != &snapshot.state || phase != &snapshot.startup_phase
        }) {
            self.boot_stages.push((
                self.created_at.elapsed().as_millis() as u32,
                snapshot.state.clone(),
                snapshot.startup_phase.clone(),
            ));
        }
        // Match the worker's first-draw timestamp even if the sampler
        // reads status several redraws later. Ticks can repeat across worlds.
        let identity = snapshot.worker.surface_identity;
        if self.first_draw.map(|(key, _)| key) != identity {
            self.first_draw = identity.map(|key| (key, self.surface));
        }
        let mut payload = std::mem::take(&mut self.status_buffer);
        payload.clear();
        if self.write_status(snapshot, &mut payload).is_ok() {
            let _ = fs::write(&self.status_path, &payload);
        }
        self.status_buffer = payload;
    }

    fn write_status(
        &self,
        snapshot: &RuntimeHostSnapshot,
        payload: &mut String,
    ) -> std::fmt::Result {
        writeln!(payload, "state={}", snapshot.state)?;
        writeln!(
            payload,
            "presentation_frame_shared={}",
            snapshot.presentation_frame_shared
        )?;
        writeln!(payload, "ui_screen={}", snapshot.ui_screen)?;
        writeln!(payload, "skirmish_menu_ok={}", snapshot.skirmish_menu_ok)?;
        writeln!(payload, "paused={}", snapshot.paused)?;
        writeln!(payload, "fps={:.3}", snapshot.fps.max(0.0))?;
        writeln!(
            payload,
            "startup_progress={:.4}",
            snapshot.startup_progress.clamp(0.0, 1.0)
        )?;
        writeln!(payload, "startup_phase={}", snapshot.startup_phase)?;
        for (index, (elapsed_ms, state, phase)) in self.boot_stages.iter().enumerate() {
            writeln!(payload, "bootstage.{index}={elapsed_ms}|{state}:{phase}")?;
        }
        let steady_samples = self.update_cpu_samples.saturating_sub(WARMUP_FRAMES);
        if let Some(mean_us) = self.update_cpu_us_total.checked_div(steady_samples) {
            writeln!(payload, "update_cpu_ms={:.3}", mean_us as f64 / 1000.0)?;
        }
        writeln!(payload, "map={}", snapshot.map)?;
        writeln!(payload, "frame={}", snapshot.frame)?;
        writeln!(
            payload,
            "windowed_presented_frames={}",
            self.surface.presents + self.surface.occlusions
        )?;
        writeln!(
            payload,
            "windowed_surface_presents={}\nwindowed_occlusion_frames={}",
            self.surface.presents, self.surface.occlusions,
        )?;
        for (count, ms) in self.surface.gaps.iter().zip(SURFACE_GAP_MS) {
            writeln!(payload, "surface_gap_over_{ms}ms={count}")?;
        }
        if let Some((_, first)) = self.first_draw {
            writeln!(payload, "surface_first_presents={}", first.presents)?;
            writeln!(payload, "surface_first_occlusions={}", first.occlusions)?;
            for (count, ms) in first.gaps.iter().zip(SURFACE_GAP_MS) {
                writeln!(payload, "surface_first_gap_over_{ms}ms={count}")?;
            }
        }
        snapshot.write_match(payload)?;
        snapshot.write_playability(payload, self.has_published_live_frame, self.virtual_host)?;
        snapshot.render.write_counts(payload)?;
        writeln!(payload, "radar_pixels={}", snapshot.world.radar_pixels)?;
        writeln!(
            payload,
            "radar_capture_reference={}",
            snapshot.world.radar_reference
        )?;
        snapshot.worker.write_status(payload)?;
        snapshot.write_timings_and_view(payload)?;
        writeln!(payload, "pending_capture={}", snapshot.pending_capture)?;
        writeln!(payload, "frame_path={}", self.frame_path.to_string_lossy())?;
        Ok(())
    }

    /// GPU readback and PNG encoding can finish while the game is paused.
    /// Only periodic requests and fallback frames require a new logic frame.
    fn advance_capture(&mut self, frame: u32) -> bool {
        let advanced = frame > self.last_published_frame;
        if advanced {
            self.last_published_frame = frame;
        }
        if advanced || matches!(self.capture, CaptureRequest::Pending(_)) {
            self.promote_capture_frame_if_ready();
        }
        if let CaptureRequest::Pending(start) = self.capture
            && start.elapsed() >= Self::CAPTURE_REQUEST_TIMEOUT
        {
            warn!(
                "Runtime host capture request timed out after {:?} (frame={frame})",
                Self::CAPTURE_REQUEST_TIMEOUT
            );
            self.capture.finish();
        }
        advanced
    }

    pub(super) fn publish_frame(
        &mut self,
        ww3d: &ww3d_engine::SharedEngine,
        frame: u32,
        state: &str,
    ) {
        if !self.advance_capture(frame) {
            return;
        }
        let interval = self
            .capture_interval_override
            .unwrap_or_else(|| Self::capture_interval_for_state(state));
        if self.capture.due(interval) {
            self.force_capture_request(ww3d);
            self.promote_capture_frame_if_ready();
        }
        // Never overwrite a live frame or flag a fallback as live.
        if self.has_published_live_frame || Self::png_file_looks_usable(&self.frame_path) {
            return;
        }

        let should_log_capture_health = self
            .last_capture_health_log_at
            .map(|last| last.elapsed() >= Duration::from_secs(2))
            .unwrap_or_else(|| self.created_at.elapsed() >= Duration::from_secs(2));
        if should_log_capture_health {
            warn!(
                "Runtime host awaiting first live frame: frame={} in_flight={} capture_path={}",
                frame,
                matches!(self.capture, CaptureRequest::Pending(_)),
                self.capture_path.display()
            );
            self.last_capture_health_log_at = Some(Instant::now());
        }

        // Never plant the procedural green→blue ramp during a live match: the
        // present-frame gate previously copied that placeholder and passed.
        if matches!(state, "InGame" | "Paused") {
            return;
        }

        let (bytes, luma) = self
            .fallback
            .get_or_insert_with(backdrop::load);
        if let Err(err) = fs::write(&self.frame_path, bytes.as_slice()) {
            warn!(
                "Failed writing GPUI runtime fallback frame {:?}: {err}",
                self.frame_path
            );
        } else {
            let _ = fs::write(&self.frame_meta_path, format!("luma={luma:.3}\n"));
        }
    }

    pub(super) fn promote_capture_frame_if_ready(&mut self) {
        if !Self::png_file_looks_usable(&self.capture_path) {
            return;
        }
        self.capture.finish();
        if let Err(err) = fs::rename(&self.capture_path, &self.frame_path) {
            warn!(
                "Failed to promote GPUI runtime capture {:?} -> {:?}: {err}",
                self.capture_path, self.frame_path
            );
            return;
        }
        if !self.has_published_live_frame {
            info!(
                "Runtime host promoted first live frame from capture (frame={})",
                self.last_published_frame
            );
        }
        self.has_published_live_frame = true;
        let _ = fs::write(&self.frame_meta_path, "luma=0.0\n");
    }

    pub(super) fn png_file_looks_usable(path: &Path) -> bool {
        let Ok(metadata) = fs::metadata(path) else {
            return false;
        };
        if metadata.len() < 128 {
            return false;
        }
        let mut signature = [0u8; 8];
        let Ok(mut file) = fs::File::open(path) else {
            return false;
        };
        if file.read_exact(&mut signature).is_err() {
            return false;
        }
        signature == [137, 80, 78, 71, 13, 10, 26, 10]
    }

}

#[cfg(test)]
mod clicker_aim_status_tests {
    use super::{CaptureRequest, Duration, Instant, write_clicker_aim_status};

    #[test]
    fn surface_counts_follow_the_first_draw_of_each_world_tick() {
        use ww3d_renderer_3d::rendering::wgpu_main_renderer::WindowFrameOutput::*;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("status.txt");
        let args = super::CommandLineArgs::parse_from_args(vec![
            "generals".into(),
            "-runtime_host=windowed".into(),
            format!("-gpui_control={}", dir.path().join("control.txt").display()),
            format!("-gpui_status={}", file.display()),
            format!("-gpui_frame={}", dir.path().join("frame.png").display()),
        ]).unwrap();
        let mut host = super::RuntimeHostBridge::from_command_line(&args).unwrap();
        let mut status = super::RuntimeHostSnapshot::default();
        for (epoch, tick, output, count, gaps, hidden) in [
            (1, 8, Surface, 1, 0, 0),
            (1, 8, Surface, 1, 0, 0),
            (1, 8, OcclusionFallback, 1, 0, 0),
            (1, 9, Surface, 3, 1, 1),
            (2, 9, Surface, 4, 1, 1),
        ] {
            status.worker.surface_identity = Some((epoch, tick));
            host.last_surface_present = (host.surface.presents == 1)
                .then(|| Instant::now() - Duration::from_millis(60));
            host.note_windowed_gpu_frame(output);
            host.publish_status(&status);
            let text = std::fs::read_to_string(&file).unwrap();
            assert!(text.contains(&format!("surface_first_presents={count}\n")));
            assert!(text.contains(&format!("surface_first_gap_over_50ms={gaps}\n")));
            assert!(text.contains(&format!("surface_first_occlusions={hidden}\n")));
        }
    }

    #[test]
    fn completed_capture_publishes_without_another_logic_tick() {
        let dir = tempfile::tempdir().unwrap();
        let frame = dir.path().join("frame.png");
        let args = super::CommandLineArgs::parse_from_args(vec![
            "generals".into(),
            "-runtime_host=windowed".into(),
            format!("-gpui_control={}", dir.path().join("control.txt").display()),
            format!("-gpui_status={}", dir.path().join("status.txt").display()),
            format!("-gpui_frame={}", frame.display()),
        ]).unwrap();
        let mut host = super::RuntimeHostBridge::from_command_line(&args).unwrap();
        assert!(host.advance_capture(180));
        host.capture = CaptureRequest::Pending(Instant::now());
        assert!(!host.advance_capture(180));
        assert!(!frame.exists());
        let mut bytes = vec![0; 256];
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        std::fs::write(&host.capture_path, &bytes).unwrap();
        assert!(!host.advance_capture(180));
        assert_eq!(std::fs::read(&frame).unwrap(), bytes);
        assert!(host.has_published_live_frame);
        assert!(matches!(host.capture, CaptureRequest::Finished(_)));
        assert_eq!(host.last_published_frame, 180);
        assert!(host.advance_capture(181));
    }

    #[test]
    fn pending_capture_blocks_periodic_requests_and_completion_keeps_the_interval() {
        let interval = Duration::from_secs(60);
        let mut capture = CaptureRequest::Idle;
        assert!(!capture.due(Duration::ZERO));
        assert!(capture.due(interval));
        capture = CaptureRequest::Pending(Instant::now());
        assert!(!capture.due(interval));
        capture.finish();
        assert!(!capture.due(interval));
        assert!(!capture.due(Duration::ZERO));
        assert!(matches!(capture, CaptureRequest::Finished(_)));
    }

    #[test]
    fn format_clicker_aim_status_contains_window_and_gadget_keys() {
        let hits = vec![
            "ButtonSinglePlayer@120,80".to_string(),
            "ButtonSkirmish@120,140".to_string(),
            "ButtonStart@200,400".to_string(),
            "ButtonOk@240,420".to_string(),
        ];
        let mut status = String::new();
        write_clicker_aim_status(&mut status, (64, 48, 1280, 720), &hits).unwrap();
        assert!(
            status.contains("window_outer_x=64")
                && status.contains("window_outer_y=48")
                && status.contains("window_outer_w=1280")
                && status.contains("window_outer_h=720"),
            "status must contain window_outer_* keys when provided: {status}"
        );
        assert!(
            status.contains("gadget_hit=ButtonSinglePlayer@120,80")
                && status.contains("gadget_hit=ButtonSkirmish@120,140")
                && status.contains("gadget_hit=ButtonStart@200,400")
                && status.contains("gadget_hit=ButtonOk@240,420"),
            "status must contain gadget_hit=Name@x,y when provided: {status}"
        );
        assert!(
            !status.contains("playable_claim")
                && !status.contains("window_visible=")
                && !status.contains("wnd_widget_tree_nav=")
                && !status.contains("live_frame_ok="),
            "clicker-aim fragment must not write playable_claim or five-flag evidence: {status}"
        );
    }

    #[test]
    fn format_clicker_aim_status_omits_empty_gadget_hits() {
        let mut status = String::new();
        write_clicker_aim_status(&mut status, (0, 0, 0, 0), &[]).unwrap();
        assert!(status.contains("window_outer_x=0"));
        assert!(status.contains("window_outer_y=0"));
        assert!(status.contains("window_outer_w=0"));
        assert!(status.contains("window_outer_h=0"));
        assert!(
            !status.contains("gadget_hit="),
            "empty gadget list must omit gadget_hit keys: {status}"
        );
    }
}
