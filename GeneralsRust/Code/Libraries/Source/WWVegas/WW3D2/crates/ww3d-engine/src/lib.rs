#![cfg_attr(not(test), deny(clippy::unwrap_used))]

//! WW3D Engine lifecycle management and subsystem integration.
//!
//! This crate provides the complete WW3D engine with all integrated subsystems:
//! - Asset loading and management (ww3d-assets)
//! - Scene graph and rendering (ww3d-scene)
//! - Animation system (ww3d-animation)
//! - 3D rendering pipeline (ww3d-renderer-3d)
//! - Effects and particles (ww3d-effects)
//! - Collision detection (ww3d-collision)
//!
//! The engine orchestrates all subsystems and provides a unified game loop
//! with proper frame timing, update phases, and rendering.

use log::info;
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;
use ww3d_core::ensure_class_registry_initialized;
use ww3d_gpu::{DeviceAuthority, GpuDevice, GpuError};

mod capture;
mod config;
mod engine;
mod frame_stats;
mod frame_submit;
#[cfg(target_os = "macos")]
#[path = "platform/macos.rs"]
mod macos;
mod render_frame_scene;
mod subsystems;
mod surface;

use capture::{MovieCaptureState, PendingPicture, ScreenshotReadback, ScreenshotRequest};
pub use capture::PictureSink;
#[cfg(test)]
use capture::{convert_row_to_rgba, screenshot_meta_path, unique_temp_path, write_screenshot_png};
use config::EngineSettings;
use subsystems::FpsCounter;
use surface::{
    HeadlessTarget, SurfaceMode, WindowSurfaceState, acquire_or_create_gpu_device, request_adapter,
};

pub use config::{EngineConfig, EngineError, EngineResult};
pub use engine::{HostGpu, enumerate_adapters, init_headless, init_headless_blocking, init_headless_on, init_with_window};
pub use frame_stats::{FrameSubmissionTiming, GpuObjectCounts, RenderFrameStats};
#[cfg(target_os = "macos")]
pub use macos::request_interactive_thread_qos;
/// Shared handle for explicit frame-submit ownership.
pub type FrameSubmitHandle = Arc<Mutex<frame_submit::FrameSubmitState>>;

pub use frame_submit::{FrameCommandPhase, FrameSubmitState, OutOfFrameReason, SUBMIT_DEBUG_ENV, frame_is_active, last_frame_submit_count, on_begin_frame, submit_out_of_frame, submit_owned_frame, submit_recorded, total_owned_submits};
pub use subsystems::{
    EngineSubsystems, FixedClock, InputEvent, InputHandler, Subsystem,
};

// Re-export core types
pub use glam;
pub use ww3d_core::FrameTiming;
pub use ww3d_gpu::wgpu;

/// Per-frame render context returned by `Begin_Render`.
#[derive(Debug)]
pub struct RenderFrame {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    encoder: wgpu::CommandEncoder,
    color_view: Arc<wgpu::TextureView>,
    depth_view: Option<Arc<wgpu::TextureView>>,
    color_texture: wgpu::Texture,

    surface_texture: Option<wgpu::SurfaceTexture>,
    /// True when this frame rendered into the window occlusion fallback target.
    rendered_offscreen: bool,
    start_time: Instant,
    stats_probe: frame_stats::FrameStatsProbe,
    frame_index: u64,
    color_format: wgpu::TextureFormat,
    /// Shared scene pass on the colour + depth/stencil targets (plan R12).
    scene_pass: ww3d_gpu::scene_pass::ScenePass,
    /// The depth target carries a stencil aspect.
    depth_has_stencil: bool,
    /// Frame timing information
    pub timing: FrameTiming,
}

impl RenderFrame {
    /// Count one render pass recorded into this frame's encoder (frame stats).
    pub fn note_render_pass(&mut self) {
        self.stats_probe.render_passes = self.stats_probe.render_passes.saturating_add(1);
    }

    /// Whether ending this frame can present a real window surface.
    pub fn has_window_surface(&self) -> bool {
        self.surface_texture.is_some()
    }

    /// Real GPU color was produced this frame (window present or occlusion fallback).
    pub fn has_gpu_color_target(&self) -> bool {
        self.surface_texture.is_some() || self.rendered_offscreen
    }

    /// Borrow the command encoder to record render passes. Ends the shared
    /// scene pass first, so the encoder is never locked by an open pass.
    pub fn encoder(&mut self) -> &mut wgpu::CommandEncoder {
        self.scene_pass.end();
        &mut self.encoder
    }

    /// Disjoint borrow of the copy-src color target and the frame encoder
    /// (ends the shared scene pass like [`Self::encoder`]).
    pub fn color_texture_and_encoder(&mut self) -> (&wgpu::Texture, &mut wgpu::CommandEncoder) {
        self.scene_pass.end();
        (&self.color_texture, &mut self.encoder)
    }

    /// Attachment size in pixels (color target extent).
    pub fn size(&self) -> (u32, u32) {
        let extent = self.color_texture.size();
        (extent.width, extent.height)
    }

    /// Fetch the render target view for this frame.
    pub fn color_view(&self) -> &wgpu::TextureView {
        self.color_view.as_ref()
    }

    /// Clone the render target view handle for situations that need owned access.
    pub fn color_view_arc(&self) -> Arc<wgpu::TextureView> {
        Arc::clone(&self.color_view)
    }

    /// Fetch the depth view when depth is enabled.
    pub fn depth_view(&self) -> Option<&wgpu::TextureView> {
        self.depth_view.as_deref()
    }

    /// Clone the depth target view when available.
    pub fn depth_view_arc(&self) -> Option<Arc<wgpu::TextureView>> {
        self.depth_view.as_ref().map(Arc::clone)
    }

    /// Provide read-only access to the device.
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// Provide read-only access to the queue.
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn device_arc(&self) -> Arc<wgpu::Device> {
        Arc::clone(&self.device)
    }

    pub fn queue_arc(&self) -> Arc<wgpu::Queue> {
        Arc::clone(&self.queue)
    }

    /// Frame sequence number, matching the DX8 stats counter.
    pub fn frame_index(&self) -> u64 {
        self.frame_index
    }

    /// Back buffer color format.
    pub fn color_format(&self) -> wgpu::TextureFormat {
        self.color_format
    }

    /// Color target that can be copied (`COPY_SRC`) for heat-haze / smudge.
    /// Windowed frames use the swapchain texture; headless uses the offscreen target.
    pub fn color_texture(&self) -> &wgpu::Texture {
        &self.color_texture
    }
}

/// In-memory state of the running engine.
/// Matches C++ WW3D class from ww3d.h and ww3d.cpp
#[derive(Debug)]
pub struct Engine {
    // Join before dropping the surface, queue or device.
    #[cfg(target_os = "macos")]
    window_submit: Option<frame_submit::WindowSubmit>,
    #[cfg(target_os = "macos")]
    overlap_next: bool,
    // GPU objects must remain on their creating browser thread even if a
    // dependency enables more permissive wgpu auto traits.
    #[cfg(target_arch = "wasm32")]
    _thread_local: std::marker::PhantomData<std::rc::Rc<()>>,
    _instance: Arc<wgpu::Instance>,
    _adapter: wgpu::Adapter,
    adapter_info: wgpu::AdapterInfo,
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    gpu_device: Arc<GpuDevice>,
    _device_authority: DeviceAuthority,
    surface: SurfaceMode,
    settings: EngineSettings,
    /// Owned frame-submit bookkeeping (C++ one in-flight WW3D device frame).
    pub(crate) frame_submit: Arc<Mutex<frame_submit::FrameSubmitState>>,
    pending_timings: ww3d_gpu::scene_pass::PendingTimings,
    frame_active: bool,
    frame_index: u64,
    last_frame_start: Option<Instant>,
    /// Timing snapshot from the last update()/begin_render() call.
    /// Main drive_frame reads timing() after update(); without this cache the
    /// subsequent timing() would measure near-zero delta from the just-updated clock.
    last_emitted_timing: Option<FrameTiming>,
    /// True while the current frame cycle has been opened by update() (the
    /// single `last_frame_start` writer). begin_render() uses it to READ the
    /// clock without re-stamping; only a begin_render-only cycle (no update()
    /// ran — examples, tests, demo loops) stamps and takes the fps sample
    /// itself.
    frame_clock_open: bool,
    color_format: wgpu::TextureFormat,
    _depth_format: Option<wgpu::TextureFormat>,
    /// All integrated subsystems
    pub subsystems: EngineSubsystems,
    /// Engine start time for total elapsed time tracking
    start_time: Instant,
    /// FPS calculation state
    fps_counter: FpsCounter,
    /// Current sync time in milliseconds (matches WW3D::SyncTime)
    /// Reference: ww3d.cpp:87, ww3d.h:291
    sync_time: u32,
    /// Previous sync time in milliseconds (matches WW3D::PreviousSyncTime)
    /// Reference: ww3d.cpp:88, ww3d.h:297
    previous_sync_time: u32,
    pending_screenshot_readbacks: Vec<ScreenshotReadback>,
    pending_picture: PendingPicture,
    /// Counters of the last submitted frame (renderer plan R0).
    last_frame_stats: RenderFrameStats,
    /// The host can wait for a previous submission and reserve its drawable
    /// before the next frame has an encoder.
    pending_frame_waits: frame_stats::FrameWaits,
    /// Deterministic clock override (golden capture); `None` = wall clock.
    fixed_clock: Option<FixedClock>,
}

/// Host-owned WW3D engine handle (no process singleton).
///
/// Browser GPU handles stay on the owning thread; native hosts can share the
/// engine across threads through the mutex.
#[cfg(not(target_arch = "wasm32"))]
pub type SharedEngine = Arc<Mutex<Engine>>;
#[cfg(target_arch = "wasm32")]
pub type SharedEngine = std::rc::Rc<Mutex<Engine>>;

#[cfg(not(target_arch = "wasm32"))]
const _: fn() = || {
    fn assert_send<T: Send>() {}
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send::<Engine>();
    assert_send_sync::<SharedEngine>();
};

#[cfg(target_arch = "wasm32")]
const _: fn() = || {
    trait AmbiguousIfSend<A> {
        fn check() {}
    }
    impl<T: ?Sized> AmbiguousIfSend<()> for T {}
    impl<T: ?Sized + Send> AmbiguousIfSend<u8> for T {}
    trait AmbiguousIfSync<A> {
        fn check() {}
    }
    impl<T: ?Sized> AmbiguousIfSync<()> for T {}
    impl<T: ?Sized + Sync> AmbiguousIfSync<u8> for T {}
    let _ = <Engine as AmbiguousIfSend<_>>::check;
    let _ = <Engine as AmbiguousIfSync<_>>::check;
    let _ = <SharedEngine as AmbiguousIfSend<_>>::check;
    let _ = <SharedEngine as AmbiguousIfSync<_>>::check;
};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn engine_negotiates_bc_from_the_actual_adapter() {
        let _guard = engine_test_lock();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(request_adapter(
            &instance,
            None,
            wgpu::PowerPreference::LowPower,
        ))
        .expect("BC negotiation test requires an adapter");
        let expected = adapter.features() & wgpu::Features::TEXTURE_COMPRESSION_BC;
        let authority = DeviceAuthority::new();
        let device = pollster::block_on(acquire_or_create_gpu_device(
            &adapter,
            wgpu::Features::empty(),
            wgpu::Limits::downlevel_defaults(),
            &authority,
        ))
        .expect("BC negotiation test device");
        assert_eq!(
            device.wgpu_device().features() & wgpu::Features::TEXTURE_COMPRESSION_BC,
            expected
        );
    }

    #[test]
    fn config_defaults_are_sensible() {
        let cfg = EngineConfig::default();
        assert_eq!(cfg.width, 1280);
        assert_eq!(cfg.height, 720);
        assert!(
            cfg.surface_usage
                .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        );
        assert_eq!(cfg.sample_count, 1);
    }

    /// Serialize the GPU-backed engine tests in this binary.
    fn engine_test_lock() -> std::sync::MutexGuard<'static, ()> {
        struct LockRuntime(std::sync::LazyLock<std::sync::Mutex<()>>);
        static LOCK: LockRuntime =
            LockRuntime(std::sync::LazyLock::new(|| std::sync::Mutex::new(())));
        LOCK.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn headless_engine() -> Engine {
        pollster::block_on(Engine::new_headless(EngineConfig::default()))
            .expect("headless engine for frame-clock tests")
    }

    #[test]
    fn screenshot_preserves_displayed_rgb_for_every_backbuffer_format() {
        use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb, Rgba8Unorm, Rgba8UnormSrgb};

        let rgba = [17, 22, 35, 0, 194, 83, 54, 47, 16, 42, 63, 255];
        let bgra = [35, 22, 17, 0, 54, 83, 194, 47, 63, 42, 16, 255];
        for (format, row) in [
            (Rgba8Unorm, rgba),
            (Rgba8UnormSrgb, rgba),
            (Bgra8Unorm, bgra),
            (Bgra8UnormSrgb, bgra),
        ] {
            let mut dest = [0; 12];
            convert_row_to_rgba(format, &row, &mut dest).unwrap();
            assert_eq!(
                dest,
                [17, 22, 35, 255, 194, 83, 54, 255, 16, 42, 63, 255],
                "{format:?}"
            );
        }
    }

    #[test]
    fn concurrent_screenshots_have_distinct_temporary_paths() {
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(16));
        let workers: Vec<_> = (0..16)
            .map(|_| {
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    (0..2_000)
                        .map(|_| unique_temp_path(Path::new("frame.png")))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut paths = std::collections::HashSet::new();
        for worker in workers {
            for path in worker.join().expect("screenshot naming worker") {
                assert!(
                    paths.insert(path.clone()),
                    "concurrent captures shared temporary path: {path:?}"
                );
            }
        }
    }

    #[test]
    fn screenshot_replacement_keeps_published_file_available() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let path = unique_temp_path(&std::env::temp_dir().join("screenshot-publication.png"));
        let pixels = [0_u8; 16];
        write_screenshot_png(&path, 2, 2, &pixels).expect("initial screenshot");
        let running = Arc::new(AtomicBool::new(true));
        let reader_path = path.clone();
        let reader_running = running.clone();
        let reader = std::thread::spawn(move || {
            let mut missing = 0;
            while reader_running.load(Ordering::Relaxed) {
                match fs::read(&reader_path) {
                    Ok(_) => {}
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => missing += 1,
                    Err(err) => panic!("read published screenshot: {err}"),
                }
            }
            missing
        });
        for _ in 0..500 {
            write_screenshot_png(&path, 2, 2, &pixels).expect("replace screenshot");
        }
        running.store(false, Ordering::Relaxed);
        let missing = reader.join().expect("screenshot reader");
        fs::remove_file(&path).expect("remove screenshot");
        fs::remove_file(screenshot_meta_path(&path)).expect("remove metadata");
        assert_eq!(
            missing, 0,
            "replacement temporarily removed the published screenshot"
        );
    }

    #[test]
    fn one_frame_copy_captures_post_for_picture_screenshot_and_movie() {
        let _lock = engine_test_lock();
        let mut engine = pollster::block_on(Engine::new_headless(EngineConfig {
            width: 3,
            height: 2,
            ..Default::default()
        })).unwrap();
        let dir = capture::unique_temp_path(&std::env::temp_dir().join("ww3d-frame"));
        let shot = dir.join("shot.png");
        engine.make_screenshot(&shot);
        engine.set_movie_capture_output(dir.clone(), "movie".into());
        engine.settings.movie_capture.single_frame_pending = true;
        let (tx, rx) = mpsc::channel();
        engine.hand_picture(Box::new(move |w, h, pixels| tx.send((w, h, pixels)).unwrap()));

        let mut frame = engine.begin_render().unwrap();
        frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear {
            color: wgpu::Color::BLUE,
            depth: 1.0,
        });
        let mut post = engine.device.create_command_encoder(&Default::default());
        post.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: frame.color_view(),
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::RED),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        engine.frame_submit.lock().submit_recorded(
            &engine.queue,
            frame_submit::FrameCommandPhase::Post,
            post.finish(),
            frame_submit::OutOfFrameReason::StandaloneW3dRenderer,
        );
        engine.end_render(frame).unwrap();
        assert_eq!(engine.pending_screenshot_readbacks.len(), 1);
        assert_eq!(engine.frame_submit.lock().total_owned_submits(), 1);
        assert_eq!(engine.frame_submit.lock().last_out_of_frame_count(), 0);
        engine.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let frame = engine.begin_render().unwrap();
        engine.end_render(frame).unwrap();
        assert!(engine.pending_screenshot_readbacks.is_empty());
        assert_eq!(engine.settings.movie_capture.frame_counter, 1);
        let expected = [255u8, 0, 0, 255].repeat(6);
        let (w, h, pixels) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((w, h), (3, 2));
        assert_eq!(pixels, expected);
        for path in [shot, dir.join("movie_0.png")] {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !screenshot_meta_path(&path).exists() {
                assert!(Instant::now() < deadline, "missing {}", path.display());
                std::thread::sleep(Duration::from_millis(5));
            }
            let input = std::io::BufReader::new(File::open(path).unwrap());
            let mut reader = png::Decoder::new(input).read_info().unwrap();
            let mut decoded = vec![0; expected.len()];
            reader.next_frame(&mut decoded).unwrap();
            assert_eq!(decoded, expected);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn screenshot_destroyed_after_map_completion_returns_error() {
        let _lock = engine_test_lock();
        let engine = headless_engine();
        let buffer = engine.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screenshot completion race"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let (sender, completion) = mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                sender.send(result).expect("map completion receiver");
            });
        engine
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("map poll");
        completion
            .recv()
            .expect("map callback")
            .expect("successful map");
        // Device loss can invalidate a buffer after a successful map callback.
        buffer.destroy();
        let pending = ScreenshotReadback {
            paths: vec![std::env::temp_dir().join("destroyed-screenshot-must-not-write.png")],
            buffer,
            width: 1,
            height: 1,
            format: wgpu::TextureFormat::Rgba8Unorm,
            row_size: 4,
            padded_row_size: 256,
            completion,
            sink: None,
        };
        assert!(matches!(
            Engine::finish_screenshot_readback_async(pending),
            Err(EngineError::Screenshot(_))
        ));
    }

    /// Regression: begin_render() must never advance the frame clock. After
    /// update() opens a frame, begin_render() may only read last_frame_start;
    /// the next update()'s dt must span the FULL elapsed (WW3D update + logic
    /// batch + render), matching the single C++ clock (GameEngine.cpp:774-884).
    /// Before the fix, begin_render() re-stamped the clock and cut the next
    /// dt roughly in half (~16-17 fps logic equilibrium instead of 30).
    #[test]
    fn begin_render_does_not_advance_frame_clock() {
        let _lock = engine_test_lock();
        let mut engine = headless_engine();

        engine.update().expect("first update opens the frame");
        let opened_at = engine.last_frame_start.expect("update() stamps the clock");

        std::thread::sleep(Duration::from_millis(40));
        let frame = engine.begin_render().expect("begin_render");
        // The clock still reads update()'s stamp: begin_render is a reader.
        assert_eq!(
            engine.last_frame_start,
            Some(opened_at),
            "begin_render() re-stamped last_frame_start"
        );
        engine.end_render(frame).expect("end_render");

        std::thread::sleep(Duration::from_millis(40));
        engine.update().expect("second update");
        let timing = engine.timing();
        // ~80 ms of full frame elapsed, not the ~40 ms since begin_render and
        // not the 1/60 s fallback (~17 ms).
        assert!(
            timing.delta_time >= Duration::from_millis(70),
            "next update dt must span the full frame, got {:?}",
            timing.delta_time
        );
    }

    /// Regression: fps_counter must sample exactly once per frame cycle —
    /// update() in the game loop, never again from begin_render().
    #[test]
    fn fps_counter_records_once_per_frame() {
        let _lock = engine_test_lock();
        let mut engine = headless_engine();

        engine.update().expect("update opens the frame");
        assert_eq!(engine.fps_counter.frame_times.len(), 1);

        let frame = engine.begin_render().expect("begin_render");
        engine.end_render(frame).expect("end_render");
        assert_eq!(
            engine.fps_counter.frame_times.len(),
            1,
            "begin_render() double-counted the frame in fps_counter"
        );

        engine.update().expect("next frame");
        assert_eq!(engine.fps_counter.frame_times.len(), 2);
    }

    /// begin_render-only cycles (examples, tests, demo loops without update())
    /// must still open the frame: stamp the clock and take the fps sample, or
    /// their dt would grow without bound and fps would freeze at 0.
    #[test]
    fn begin_render_opens_frame_when_update_absent() {
        let _lock = engine_test_lock();
        let mut engine = headless_engine();

        let frame = engine.begin_render().expect("begin_render");
        assert!(
            engine.last_frame_start.is_some(),
            "begin_render-only cycle must own the clock"
        );
        assert_eq!(engine.fps_counter.frame_times.len(), 1);
        engine.end_render(frame).expect("end_render");

        std::thread::sleep(Duration::from_millis(30));
        let frame = engine.begin_render().expect("second begin_render");
        engine.end_render(frame).expect("second end_render");
        let timing = engine.timing();
        assert!(
            timing.delta_time >= Duration::from_millis(25),
            "consecutive begin_render-only frames must measure real elapsed, got {:?}",
            timing.delta_time
        );
        assert_eq!(engine.fps_counter.frame_times.len(), 2);
    }
}
