use crate::command_line;
use anyhow::Result;
use std::sync::Arc;
use winit;
use winit::event::{Event, WindowEvent};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use std::time::Instant as MonotonicInstant;
#[cfg(target_arch = "wasm32")]
pub(crate) use web_time::Instant as MonotonicInstant;

/// Preserve the timestamp type used by saved commands on every platform.
pub(crate) fn wall_time_now() -> std::time::SystemTime {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let elapsed = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH);
        match elapsed {
            Ok(duration) => std::time::UNIX_EPOCH + duration,
            Err(_) => std::time::UNIX_EPOCH,
        }
    }
}

/// Application focus state for coordinating subsystems
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ApplicationFocusState {
    Active,
    Inactive,
    Minimized,
    Maximized,
}

/// Power management events for laptop/mobile support
#[derive(Debug, Clone, Copy)]
pub enum PowerEvent {
    QuerySuspend,
    ResumeSuspend,
    PowerStatusChange,
    BatteryLow,
}

/// System command events
#[derive(Debug, Clone, Copy)]
pub enum SystemCommand {
    Move,
    Size,
    Maximize,
    Minimize,
    KeyMenu,
    MonitorPower,
    Close,
}

/// Window message handler trait - cross-platform equivalent of WndProc
pub trait WindowMessageHandler {
    /// Provide access to the native window so the handler can toggle cursor state, etc.
    fn attach_window(&mut self, _window: Arc<winit::window::Window>) {}

    /// Keep handler policy in sync with the owned window's display mode.
    fn set_fullscreen_mode(&mut self, _fullscreen: bool) {}

    /// Handle application focus changes (WM_ACTIVATEAPP, WM_ACTIVATE equivalent)
    fn handle_focus_change(&mut self, state: ApplicationFocusState, active: bool) -> Result<()>;

    /// Handle power management events (WM_POWERBROADCAST equivalent)  
    fn handle_power_event(&mut self, event: PowerEvent) -> Result<bool>;

    /// Handle system commands (WM_SYSCOMMAND equivalent)
    fn handle_system_command(
        &mut self,
        command: SystemCommand,
        in_fullscreen: bool,
    ) -> Result<bool>;

    /// Handle close requests (WM_CLOSE, WM_QUERYENDSESSION equivalent)
    fn handle_close_request(&mut self, is_session_ending: bool) -> Result<bool>;

    /// Handle window resize (WM_SIZE equivalent)
    fn handle_resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) -> Result<()>;

    /// Handle cursor management (WM_SETCURSOR equivalent)
    fn handle_cursor_request(&mut self) -> Result<bool>;

    /// Handle window paint requests (WM_PAINT equivalent)
    fn handle_paint_request(&mut self) -> Result<()>;

    /// Handle keyboard/mouse focus (WM_SETFOCUS, WM_KILLFOCUS equivalent)
    fn handle_input_focus(&mut self, _gained: bool) -> Result<()> {
        Ok(())
    }

    /// Handle session ending (WM_QUERYENDSESSION equivalent)
    fn handle_session_ending(&mut self) -> Result<()> {
        Ok(())
    }

    /// Handle window destroyed (WM_DESTROY equivalent)
    fn handle_destroyed(&mut self) -> Result<()> {
        Ok(())
    }

    /// Query whether the platform layer has requested application shutdown.
    fn is_quit_requested(&self) -> bool {
        false
    }
}

/// Window message event - abstraction over platform-specific events
#[derive(Debug)]
pub enum WindowMessage {
    FocusChanged {
        state: ApplicationFocusState,
        active: bool,
    },
    PowerEvent(PowerEvent),
    SystemCommand(SystemCommand),
    CloseRequest {
        session_ending: bool,
    },
    Resize(winit::dpi::PhysicalSize<u32>),
    CursorRequest,
    PaintRequest,
    InputFocus {
        gained: bool,
    },
    SessionEnding,
    Destroyed,
}

/// Cross-platform window message processor
pub struct WindowMessageProcessor {
    handler: Box<dyn WindowMessageHandler + Send + Sync>,
    is_fullscreen: bool,
    is_active: bool,
    focus_state: ApplicationFocusState,
    pending_session_ending: bool,
    owned_window_id: Option<winit::window::WindowId>,
}

impl WindowMessageProcessor {
    pub fn new(handler: Box<dyn WindowMessageHandler + Send + Sync>) -> Self {
        Self {
            handler,
            is_fullscreen: false,
            is_active: false,
            focus_state: ApplicationFocusState::Inactive,
            pending_session_ending: false,
            owned_window_id: None,
        }
    }

    /// Process winit events and translate to our message system.
    ///
    /// Maps winit events to their C++ WndProc equivalents:
    /// - `WindowEvent::Focused(true)`  -> WM_SETFOCUS + WM_ACTIVATEAPP + WM_ACTIVATE (active)
    /// - `WindowEvent::Focused(false)` -> WM_KILLFOCUS + WM_ACTIVATEAPP + WM_ACTIVATE (inactive)
    /// - `Event::Suspended`           -> WM_POWERBROADCAST (PBT_APMQUERYSUSPEND)
    /// - `Event::Resumed`             -> WM_POWERBROADCAST (PBT_APMRESUMESUSPEND)
    /// - `WindowEvent::CloseRequested` -> WM_CLOSE
    /// - `WindowEvent::Destroyed`      -> WM_DESTROY
    pub fn process_event(&mut self, event: &Event<()>) -> Result<bool> {
        match event {
            Event::WindowEvent { window_id, event } => {
                // WndProc is invoked only for its owning HWND. Keep that
                // invariant at the processor boundary so every caller gets
                // the same focus/audio/cursor isolation as the run loop.
                if !self.accepts_window(*window_id) {
                    return Ok(false);
                }
                self.process_window_event(event)
            }
            Event::Suspended => {
                self.handler.handle_power_event(PowerEvent::QuerySuspend)?;
                Ok(false)
            }
            Event::Resumed => {
                self.handler.handle_power_event(PowerEvent::ResumeSuspend)?;
                Ok(false)
            }
            Event::AboutToWait => {
                // Periodically check for session-ending signals (equivalent to
                // WM_QUERYENDSESSION which has no direct winit counterpart on all platforms).
                if self.pending_session_ending {
                    self.pending_session_ending = false;
                    self.handler.handle_session_ending()?;
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    fn accepts_window(&self, window_id: winit::window::WindowId) -> bool {
        self.owned_window_id.is_none_or(|owned| owned == window_id)
    }

    /// Request that the next AboutToWait tick delivers a session-ending message.
    /// This bridges the gap between platform-specific shutdown signals (e.g. macOS
    /// `NSApplicationShouldTerminate`, Windows `WM_QUERYENDSESSION`) and the winit
    /// event loop.
    pub fn request_session_ending(&mut self) {
        self.pending_session_ending = true;
    }

    fn process_window_event(&mut self, event: &WindowEvent) -> Result<bool> {
        match event {
            WindowEvent::Focused(focused) => {
                let new_state = if *focused {
                    ApplicationFocusState::Active
                } else {
                    ApplicationFocusState::Inactive
                };

                // WM_SETFOCUS / WM_KILLFOCUS: reset keyboard keys and mouse focus.
                // C++ resets TheKeyboard->resetKeys() on both SETFOCUS and KILLFOCUS.
                self.handler.handle_input_focus(*focused)?;

                // WM_ACTIVATEAPP: set engine isActive flag.
                // C++ only acts when the state actually changes.
                if new_state != self.focus_state {
                    self.focus_state = new_state;
                    self.is_active = *focused;
                    self.handler.handle_focus_change(new_state, *focused)?;
                }

                Ok(false)
            }
            WindowEvent::CloseRequested => {
                // WM_CLOSE: queue instant quit (equivalent to MSG_META_DEMO_INSTANT_QUIT).
                // The C++ WM_CLOSE handler checks TheGameEngine->getQuitting() and sends
                // MSG_META_DEMO_INSTANT_QUIT if not already quitting.
                Ok(self.handler.handle_close_request(false)?)
            }
            WindowEvent::Destroyed => {
                // WM_DESTROY: perform cleanup.
                self.handler.handle_destroyed()?;
                Ok(false)
            }
            WindowEvent::Resized(size) => {
                self.handler.handle_resize(*size)?;
                Ok(false)
            }
            WindowEvent::RedrawRequested => {
                self.handler.handle_paint_request()?;
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    pub fn set_fullscreen(&mut self, fullscreen: bool) {
        self.is_fullscreen = fullscreen;
        self.handler.set_fullscreen_mode(fullscreen);
    }

    pub fn is_fullscreen(&self) -> bool {
        self.is_fullscreen
    }

    pub fn is_active(&self) -> bool {
        self.is_active
    }

    pub fn get_focus_state(&self) -> ApplicationFocusState {
        self.focus_state
    }

    pub fn attach_window(&mut self, window: Arc<winit::window::Window>) {
        self.owned_window_id = Some(window.id());
        self.handler.attach_window(window);
    }

    pub fn handle_system_command(&mut self, command: SystemCommand) -> Result<bool> {
        self.handler
            .handle_system_command(command, self.is_fullscreen)
    }

    /// C++ `WM_NCHITTEST` parity: fullscreen windows should consume the hit-test so the
    /// client area cannot be dragged or used for the system menu.
    pub fn should_block_non_client_hit_test(&self) -> bool {
        self.is_fullscreen
    }

    pub fn is_quit_requested(&self) -> bool {
        self.handler.is_quit_requested()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ApplicationFocusState, PowerEvent, SystemCommand, WindowMessageHandler, WindowMessageProcessor,
        create_platform_message_handler, startup_windowed_mode,
    };
    use crate::command_line;
    use anyhow::Result;
    use winit::event::Event;

    #[test]
    fn window_message_processor_starts_inactive_until_focus_is_received() {
        let processor = WindowMessageProcessor::new(create_platform_message_handler());
        assert!(!processor.is_active());
        assert_eq!(processor.get_focus_state(), ApplicationFocusState::Inactive);
    }

    #[test]
    fn fullscreen_system_commands_match_cpp_guard_behavior() {
        let mut processor = WindowMessageProcessor::new(create_platform_message_handler());

        for command in [
            SystemCommand::Move,
            SystemCommand::Size,
            SystemCommand::Maximize,
            SystemCommand::KeyMenu,
            SystemCommand::MonitorPower,
        ] {
            processor.set_fullscreen(true);
            assert!(processor.should_block_non_client_hit_test());
            assert!(processor.handle_system_command(command).unwrap());

            processor.set_fullscreen(false);
            assert!(!processor.should_block_non_client_hit_test());
            assert!(!processor.handle_system_command(command).unwrap());
        }
    }

    #[test]
    fn startup_window_mode_defaults_to_cpp_fullscreen_and_honors_win_flag() {
        let fullscreen_default =
            command_line::CommandLineArgs::parse_from_args(vec!["generals".to_string()]).unwrap();
        assert!(!startup_windowed_mode(&fullscreen_default));

        let windowed = command_line::CommandLineArgs::parse_from_args(vec![
            "generals".to_string(),
            "-win".to_string(),
        ])
        .unwrap();
        assert!(startup_windowed_mode(&windowed));
    }

    #[test]
    fn processor_rejects_foreign_window_events_after_owner_attachment() {
        use anyhow::Result;
        use std::sync::{Arc, Mutex};
        use winit::dpi::PhysicalSize;
        use winit::event::WindowEvent;
        let owner = winit::window::WindowId::from(11);
        let foreign = winit::window::WindowId::from(22);

        #[derive(Clone, Default)]
        struct Record(Arc<Mutex<Vec<String>>>);
        impl WindowMessageHandler for Record {
            fn handle_focus_change(&mut self, _: ApplicationFocusState, active: bool) -> Result<()> {
                self.0.lock().unwrap().push(format!("focus:{active}"));
                Ok(())
            }
            fn handle_power_event(&mut self, _: PowerEvent) -> Result<bool> { Ok(false) }
            fn handle_system_command(&mut self, _: SystemCommand, _: bool) -> Result<bool> {
                Ok(false)
            }
            fn handle_close_request(&mut self, _: bool) -> Result<bool> {
                self.0.lock().unwrap().push("close".into());
                Ok(false)
            }
            fn handle_resize(&mut self, _: PhysicalSize<u32>) -> Result<()> { Ok(()) }
            fn handle_cursor_request(&mut self) -> Result<bool> { Ok(false) }
            fn handle_paint_request(&mut self) -> Result<()> { Ok(()) }
            fn handle_destroyed(&mut self) -> Result<()> {
                self.0.lock().unwrap().push("destroyed".into());
                Ok(())
            }
            fn set_fullscreen_mode(&mut self, fullscreen: bool) {
                self.0
                    .lock()
                    .unwrap()
                    .push(format!("fullscreen:{fullscreen}"));
            }
        }

        let record = Arc::new(Mutex::new(Vec::new()));
        let mut processor = WindowMessageProcessor::new(Box::new(Record(record.clone())));
        processor.owned_window_id = Some(owner);
        assert!(processor.accepts_window(owner));
        assert!(!processor.accepts_window(foreign));
        processor.set_fullscreen(true);
        processor.set_fullscreen(false);
        let owner_focus = Event::WindowEvent {
            window_id: owner,
            event: WindowEvent::Focused(true),
        };
        processor.process_event(&owner_focus).unwrap();
        assert!(processor.is_active(), "owner focus must activate owner");
        let foreign_focus = winit::event::Event::WindowEvent {
            window_id: foreign,
            event: WindowEvent::Focused(false),
        };
        processor.process_event(&foreign_focus).unwrap();
        for event in [
            Event::WindowEvent {
                window_id: foreign,
                event: WindowEvent::CloseRequested,
            },
            Event::WindowEvent {
                window_id: foreign,
                event: WindowEvent::Destroyed,
            },
        ] {
            processor.process_event(&event).unwrap();
        }
        assert!(
            processor.is_active(),
            "foreign events must not deactivate owner"
        );
        assert_eq!(
            *record.lock().unwrap(),
            vec!["fullscreen:true", "fullscreen:false", "focus:true"]
        );
    }
}

mod unified;
pub use unified::*;

// Platform-specific implementations
#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "linux")]
pub mod linux;

/// Create a platform-specific message handler
pub fn create_platform_message_handler() -> Box<dyn WindowMessageHandler + Send + Sync> {
    let windowed = command_line::CommandLineArgs::parse()
        .ok()
        .map(|cmd_args| startup_windowed_mode(&cmd_args))
        .unwrap_or(false);
    create_platform_message_handler_for_mode(windowed)
}

pub fn create_platform_message_handler_for_mode(
    windowed: bool,
) -> Box<dyn WindowMessageHandler + Send + Sync> {
    let mut handler = GameMessageHandler::new();
    handler.set_windowed_mode(windowed);
    Box::new(handler)
}

fn startup_windowed_mode(cmd_args: &command_line::CommandLineArgs) -> bool {
    cmd_args.last_window_mode_override().unwrap_or(false)
}

/// Initialize platform-specific subsystems
pub fn initialize_platform() -> Result<()> {
    #[cfg(target_os = "windows")]
    windows::initialize()?;

    #[cfg(target_os = "macos")]
    macos::initialize()?;

    #[cfg(target_os = "linux")]
    linux::initialize()?;

    Ok(())
}

/// Shutdown platform-specific subsystems
pub fn shutdown_platform() {
    #[cfg(target_os = "windows")]
    windows::shutdown();

    #[cfg(target_os = "macos")]
    macos::shutdown();

    #[cfg(target_os = "linux")]
    linux::shutdown();
}
