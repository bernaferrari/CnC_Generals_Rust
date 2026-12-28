////////////////////////////////////////////////////////////////////////////////
//
//  (c) 2001-2003 Electronic Arts Inc.
//
////////////////////////////////////////////////////////////////////////////////

// FILE: win_main.rs
//
// Entry point for game application
//
// Author: Colin Day, April 2001 (Converted to Rust)
//
///////////////////////////////////////////////////////////////////////////////

use anyhow::{Context, Result};
use winit::{
    self,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event_loop::EventLoop,
    monitor::MonitorHandle,
    window::{Fullscreen, Window, WindowAttributes, WindowLevel},
};

// Constants from C++.
#[cfg(test)]
const DEFAULT_XRESOLUTION: i32 = 800;
#[cfg(test)]
const DEFAULT_YRESOLUTION: i32 = 600;
const STARTUP_WINDOW_TITLE: &str = "Command and Conquer Generals";

/// Build the host EventLoop. Windowed macOS must be Regular (not Accessory)
/// so `set_visible(true)` actually shows an OS window for CGEvent clicks.
/// Headless stays the default policy so the process can remain hidden.
pub fn create_host_event_loop(headless: bool) -> Result<EventLoop<()>> {
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        let mut builder = EventLoop::builder();
        if !headless {
            builder
                .with_activation_policy(ActivationPolicy::Regular)
                .with_activate_ignoring_other_apps(true);
        }
        builder.build().context("Failed to create event loop")
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = headless;
        EventLoop::new().context("Failed to create event loop")
    }
}

/// Compute a centered physical startup position for a logical window size on
/// `monitor`, converting logical dimensions using `monitor.scale_factor()`.
/// Returns `None` when no primary monitor is available (headless/Wayland) so
/// the OS keeps its default placement.
pub fn centered_startup_position(
    monitor: Option<&MonitorHandle>,
    width: u32,
    height: u32,
) -> Option<PhysicalPosition<i32>> {
    let monitor = monitor?;
    Some(centered_startup_position_from_monitor(
        monitor.position(),
        monitor.size(),
        monitor.scale_factor(),
        width,
        height,
    ))
}

pub fn startup_window_attributes(
    width: u32,
    height: u32,
    is_windowed: bool,
    is_fullscreen: bool,
    startup_position: Option<PhysicalPosition<i32>>,
) -> WindowAttributes {
    // C++ initializeAppWindows: WS_POPUP (not resizable). Decorated caption
    // only with -win. Fullscreen is HWND_TOPMOST popup.
    let mut attributes = Window::default_attributes()
        .with_title(STARTUP_WINDOW_TITLE)
        .with_inner_size(LogicalSize::new(width as f64, height as f64))
        .with_resizable(false)
        .with_maximized(false)
        .with_decorations(is_windowed)
        .with_visible(true)
        .with_window_level(if is_fullscreen {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        });

    // Match the desktop entry for Wayland launchers and X11 window groups.
    #[cfg(target_os = "linux")]
    {
        use winit::platform::wayland::WindowAttributesExtWayland;
        attributes = attributes.with_name("generals", "generals");
    }

    if let Some(position) = startup_position {
        attributes = attributes.with_position(position);
    }

    if is_fullscreen {
        attributes = attributes.with_fullscreen(Some(Fullscreen::Borderless(None)));
    }

    if is_windowed {
        attributes = attributes.with_fullscreen(None);
    }

    attributes
}

/// A headless run needs a WGPU surface at the requested pixel dimensions.
/// Keep it hidden from creation and independent of the desktop display mode.
pub fn startup_headless_window_attributes(width: u32, height: u32) -> WindowAttributes {
    startup_window_attributes(width, height, false, false, None)
        .with_inner_size(PhysicalSize::new(width.max(1), height.max(1)))
        .with_visible(false)
}

pub(crate) fn centered_startup_position_from_monitor(
    monitor_position: PhysicalPosition<i32>,
    monitor_size: PhysicalSize<u32>,
    scale_factor: f64,
    width: u32,
    height: u32,
) -> PhysicalPosition<i32> {
    let scale_factor = if winit::dpi::validate_scale_factor(scale_factor) {
        scale_factor
    } else {
        1.0
    };
    let window_size =
        LogicalSize::new(width as f64, height as f64).to_physical::<u32>(scale_factor);
    PhysicalPosition::new(
        monitor_position.x + ((monitor_size.width as i32 - window_size.width as i32) / 2),
        monitor_position.y + ((monitor_size.height as i32 - window_size.height as i32) / 2),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_XRESOLUTION, DEFAULT_YRESOLUTION, STARTUP_WINDOW_TITLE,
        centered_startup_position, centered_startup_position_from_monitor,
        startup_window_attributes,
    };
    use crate::command_line;
    use winit::{
        dpi::{PhysicalPosition, PhysicalSize},
        window::{Fullscreen, WindowLevel},
    };

    #[test]
    fn startup_args_are_capped_for_winmain_parity() {
        let mut args = vec!["generals".to_string()];
        for index in 1..25 {
            args.push(format!("arg{index}"));
        }

        let capped = command_line::CommandLineArgs::limit_startup_args(args);
        assert_eq!(capped.len(), command_line::MAX_STARTUP_ARGS);
        assert_eq!(capped.last().map(String::as_str), Some("arg19"));
    }

    #[test]
    fn centered_startup_position_matches_cpp_centering_math() {
        let centered = PhysicalPosition::new(570, 260);
        let helper_centered = centered_startup_position_from_monitor(
            PhysicalPosition::new(10, 20),
            PhysicalSize::new(1920, 1080),
            1.0,
            DEFAULT_XRESOLUTION as u32,
            DEFAULT_YRESOLUTION as u32,
        );
        assert_eq!(helper_centered, centered);
    }

    #[test]
    fn centered_startup_position_scales_logical_size_for_hidpi() {
        // 3024x1964 physical (1512x982 logical @ 2x) with 800x600 logical (1600x1200 physical)
        assert_eq!(
            centered_startup_position_from_monitor(
                PhysicalPosition::new(20, 40),
                PhysicalSize::new(3024, 1964),
                2.0,
                DEFAULT_XRESOLUTION as u32,
                DEFAULT_YRESOLUTION as u32,
            ),
            PhysicalPosition::new(732, 422),
        );
        assert_eq!(
            centered_startup_position(None, DEFAULT_XRESOLUTION as u32, DEFAULT_YRESOLUTION as u32),
            None,
        );
        assert_eq!(
            centered_startup_position_from_monitor(
                PhysicalPosition::new(10, 20),
                PhysicalSize::new(1920, 1080),
                0.0,
                DEFAULT_XRESOLUTION as u32,
                DEFAULT_YRESOLUTION as u32,
            ),
            PhysicalPosition::new(570, 260),
        );
        assert_eq!(
            centered_startup_position_from_monitor(
                PhysicalPosition::new(10, 20),
                PhysicalSize::new(1920, 1080),
                f64::NAN,
                DEFAULT_XRESOLUTION as u32,
                DEFAULT_YRESOLUTION as u32,
            ),
            PhysicalPosition::new(570, 260),
        );
    }

    #[test]
    fn startup_window_attributes_match_cpp_semantics() {
        let attributes = startup_window_attributes(
            DEFAULT_XRESOLUTION as u32,
            DEFAULT_YRESOLUTION as u32,
            true,
            false,
            Some(PhysicalPosition::new(570, 260)),
        );

        assert_eq!(attributes.title, STARTUP_WINDOW_TITLE);
        assert_eq!(attributes.window_level, WindowLevel::Normal);
        assert_eq!(
            attributes.position,
            Some(PhysicalPosition::new(570, 260).into())
        );
        assert!(attributes.fullscreen.is_none());
        assert!(attributes.visible);
        assert!(attributes.decorations);
        assert!(!attributes.resizable);
        assert!(!attributes.maximized);

        let fullscreen_attributes = startup_window_attributes(
            DEFAULT_XRESOLUTION as u32,
            DEFAULT_YRESOLUTION as u32,
            false,
            true,
            Some(PhysicalPosition::new(570, 260)),
        );

        assert_eq!(fullscreen_attributes.title, STARTUP_WINDOW_TITLE);
        assert_eq!(fullscreen_attributes.window_level, WindowLevel::AlwaysOnTop);
        assert!(matches!(
            fullscreen_attributes.fullscreen,
            Some(Fullscreen::Borderless(None))
        ));
    }

    #[test]
    fn headless_startup_uses_hidden_physical_pixel_surface() {
        let attributes = super::startup_headless_window_attributes(640, 360);
        assert_eq!(attributes.inner_size, Some(PhysicalSize::new(640, 360).into()));
        assert!(!attributes.visible);
        assert!(attributes.fullscreen.is_none());
        assert_eq!(attributes.window_level, WindowLevel::Normal);
    }
}
