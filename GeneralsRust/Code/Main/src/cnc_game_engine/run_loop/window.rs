//! Winit event dispatch. A window has one boot operation and one frame clock.
use super::*;
use crate::cnc_game_engine::app_icon;
use crate::subsystem_manager::ApplicationServices;
use winit::event_loop::ActiveEventLoop;

mod frames;
mod startup;

use frames::WindowFrames;
use startup::{Launch, Startup};

const POLL_INTERVAL: Duration = Duration::from_millis(5);

enum Application {
    Waiting(Box<Launch>),
    Starting(Startup),
    Running(LiveWindow),
    Stopped,
}

// Rust drops fields in declaration order. The engine must release its
// subsystems before ApplicationServices::drop shuts down compatibility services.
struct LiveWindow {
    engine: Box<CnCGameEngine>,
    _services: ApplicationServices,
    window: Arc<HostWindow>,
    frames: WindowFrames,
    minimized: bool,
}

struct WindowHost {
    bridge: Option<RuntimeHostBridge>,
    headless: bool,
    smoke_test: bool,
    next_redraw_at: Instant,
    failure: Option<String>,
}

impl WindowHost {
    fn new(args: &CommandLineArgs) -> Self {
        let mut bridge = RuntimeHostBridge::from_command_line(args);
        if let Some(bridge) = &mut bridge {
            bridge.publish_booting();
        }
        Self {
            bridge,
            headless: RuntimeHostBridge::is_headless_mode(args),
            smoke_test: args.wants_smoke_test(),
            next_redraw_at: Instant::now(),
            failure: None,
        }
    }

    fn schedule(&self, target: &ActiveEventLoop, poll: bool) {
        target.set_control_flow(if poll || self.bridge.is_some() {
            ControlFlow::Poll
        } else {
            ControlFlow::WaitUntil(self.next_redraw_at)
        });
    }

    fn publish(&mut self, engine: &mut CnCGameEngine) {
        if let Some(bridge) = &mut self.bridge {
            let status = engine.runtime_host_status_snapshot();
            bridge.publish_runtime(&engine.render.ww3d, &status);
        }
    }
}

impl Application {
    // Winit callbacks cannot return errors. Preserve the first failure for
    // GameMain and allow only teardown after it.
    fn dispatch(&mut self, event: Event<()>, target: &ActiveEventLoop, host: &mut WindowHost) {
        let exiting = matches!(event, Event::LoopExiting);
        if host.failure.is_none()
            && let Err(error) = self.handle(event, target, host)
        {
            error!("Event operation failed: {error}");
            host.failure = Some(error);
            target.exit();
        }
        if exiting {
            *self = Self::Stopped;
        }
    }

    fn handle(
        &mut self,
        event: Event<()>,
        target: &ActiveEventLoop,
        host: &mut WindowHost,
    ) -> Result<(), String> {
        target.set_control_flow(ControlFlow::WaitUntil(host.next_redraw_at));
        match self {
            Self::Waiting(launch) if matches!(event, Event::Resumed) => {
                *self = Self::Starting(launch.resume(target, host)?);
                return Ok(());
            }
            Self::Running(live) => return live.handle(event, target, host),
            Self::Starting(startup) => {
                startup.observe(&event, target);
            }
            Self::Waiting(_) => {}
            Self::Stopped => return Ok(()),
        }
        if !matches!(event, Event::AboutToWait) {
            return Ok(());
        }
        if let Some(bridge) = &mut host.bridge {
            let visible = match self {
                Self::Starting(startup) => startup.window.is_visible(),
                _ => Some(false),
            };
            bridge.publish_booting_from_winit_query(host.headless, visible);
            if bridge
                .drain_commands()
                .iter()
                .any(|cmd| cmd.trim().eq_ignore_ascii_case("exit"))
            {
                info!("Runtime host received exit command during startup");
                target.exit();
                return Ok(());
            }
        }
        if let Self::Starting(startup) = self
            && let Some(live) = startup.poll(host)?
        {
            *self = Self::Running(live);
        }
        host.next_redraw_at = Instant::now() + POLL_INTERVAL;
        host.schedule(
            target,
            matches!(self, Self::Running(live) if live.loading()),
        );
        Ok(())
    }
}

impl LiveWindow {
    fn loading(&self) -> bool {
        matches!(
            self.engine.startup.load_state,
            StartupLoadState::InProgress { .. }
        )
    }

    fn handle(
        &mut self,
        event: Event<()>,
        target: &ActiveEventLoop,
        host: &mut WindowHost,
    ) -> Result<(), String> {
        let engine = &mut self.engine;
        if engine.is_quitting() {
            host.publish(engine);
            target.exit();
            return Ok(());
        }
        if engine
            .process_platform_event(&event)
            .map_err(|err| format!("Platform message handling failed: {err}"))?
        {
            return Ok(());
        }
        if engine.is_quit_requested() {
            if !engine.is_quitting() && !engine.is_state_change_pending(GameState::Exiting) {
                info!("Platform requested quit");
                engine.request_state_change(GameState::Exiting);
            }
            return Ok(());
        }

        // DeviceEvent can describe the same gesture as WindowEvent. Only
        // dispatch the window-targeted input, so each order is issued once.
        match event {
            Event::WindowEvent { event, window_id } if window_id == self.window.id() => {
                self.window_event(&event, target, host)?;
            }
            Event::AboutToWait => self.about_to_wait(target, host)?,
            _ => {}
        }
        Ok(())
    }

    fn refresh_iconic_state(&mut self) {
        update_iconic_state_and_wake_audio(
            &self.window,
            &mut self.minimized,
            #[cfg(feature = "game_client")]
            &mut self.engine.application.subsystem_manager,
        );
    }

    fn window_event(
        &mut self,
        event: &WindowEvent,
        target: &ActiveEventLoop,
        host: &mut WindowHost,
    ) -> Result<(), String> {
        if let WindowEvent::ThemeChanged(theme) = event
            && let Some(window) = self.window.as_winit()
        {
            app_icon::apply(window, Some(*theme));
        }
        let engine = &mut self.engine;
        if engine.input(event)? {
            return Ok(());
        }
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                engine.request_state_change(GameState::Exiting);
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        state: ElementState::Pressed,
                        logical_key: Key::Named(NamedKey::Escape),
                        ..
                    },
                ..
            } => match engine.get_state() {
                GameState::InGame => {
                    // C++ MSG_META_OPTIONS always ToggleQuitMenu.
                    info!("Escape pressed in InGame state - pausing");
                    engine.request_state_change(GameState::Paused);
                }
                GameState::Paused => {
                    info!("Escape pressed in Paused state - resuming");
                    engine.request_state_change(GameState::InGame);
                }
                GameState::Menu | GameState::Loading => {
                    // C++ shell Escape is WindowXlat / menu callbacks, never app-quit.
                }
                GameState::Victory | GameState::Defeat => {
                    info!("Escape pressed in endgame - returning to menu");
                    engine.request_state_change(GameState::Menu);
                }
                GameState::Exiting | GameState::Initializing => {}
            },

            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let WindowEvent::Resized(size) = event {
                    self.minimized |= size.width == 0 || size.height == 0;
                }
                self.refresh_iconic_state();
                if !self.minimized {
                    let size = match event {
                        WindowEvent::Resized(size) => *size,
                        _ => self.window.inner_size(),
                    };
                    self.engine.resize(size);
                }
            }
            WindowEvent::RedrawRequested => self.redraw(target, host)?,
            _ => {}
        }
        Ok(())
    }
}

pub async fn run_cnc_game_with_archive_images(
    event_loop: EventLoop<()>,
    window_attributes: WindowAttributes,
    cmd_args: Arc<CommandLineArgs>,
    startup_archive_images: Vec<crate::assets::archive::ArchiveImage>,
) -> Result<()> {
    let _main_services_scope = crate::main_services::MainServicesScope::new();
    let run_loop_entered_at = Instant::now();
    info!("🎮 Starting Command & Conquer Generals Zero Hour - Real Game");

    register_real_game_client_bootstrap();

    let mut host = WindowHost::new(&cmd_args);
    let mut application = Application::Waiting(Box::new(Launch {
        attributes: window_attributes,
        args: cmd_args,
        images: startup_archive_images,
        entered_at: run_loop_entered_at,
    }));

    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::EventLoopExtWebSys;
        let services = _main_services_scope.services().clone();
        #[allow(deprecated)]
        event_loop.spawn(move |event, target| {
            crate::main_services::with_main_services(&services, || {
                application.dispatch(event, target, &mut host)
            });
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        #[allow(deprecated)]
        event_loop.run(|event, target| application.dispatch(event, target, &mut host))?;
        if let Some(error) = host.failure {
            return Err(anyhow::Error::msg(error));
        }
        info!("C&C Game ended successfully");
    }
    Ok(())
}
