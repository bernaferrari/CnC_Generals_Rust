//! Original artwork shared by the native hosts. Application identity stays
//! independent of the match, language and player profile.
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub(super) fn icon(dark: bool) -> Option<winit::window::Icon> {
    let bytes: &[u8] = if dark {
        include_bytes!("../../assets/icons/generals-dark.png")
    } else {
        include_bytes!("../../assets/icons/generals.png")
    };
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = image.dimensions();
    winit::window::Icon::from_rgba(image.into_raw(), w, h).ok()
}

#[cfg(target_os = "macos")]
pub(super) fn dock(dark: bool) {
    use objc::{class, msg_send, runtime::Object, sel, sel_impl};
    // AppKit owns the layered Icon Composer artwork and its appearance.
    // An explicit NSImage would flatten it and defeat system tinting.
    if std::env::current_exe().ok().is_some_and(|exe| {
        exe.ancestors().nth(2).is_some_and(|contents| {
            contents.ends_with("Contents") && contents.join("Resources/Assets.car").is_file()
        })
    }) {
        return;
    }
    let bytes: &[u8] = if dark {
        include_bytes!("../../assets/icons/generals-dark.icns")
    } else {
        include_bytes!("../../assets/icons/generals.icns")
    };
    // SAFETY: called only on the AppKit event thread after NSApplication
    // startup. NSData copies a static byte slice, and AppKit retains the
    // application icon before we release our initialized NSImage.
    unsafe {
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        let data: *mut Object =
            msg_send![class!(NSData), dataWithBytes:bytes.as_ptr() length:bytes.len()];
        let image: *mut Object = msg_send![class!(NSImage), alloc];
        let image: *mut Object = msg_send![image, initWithData:data];
        if !image.is_null() {
            let _: () = msg_send![app, setApplicationIconImage:image];
            let _: () = msg_send![image, release];
        }
    }
}

pub(super) fn apply(window: &winit::window::Window, theme: Option<winit::window::Theme>) {
    let dark = theme == Some(winit::window::Theme::Dark);
    #[cfg(target_os = "macos")]
    {
        let _ = window;
        dock(dark);
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    if let Some(image) = icon(dark) {
        #[cfg(target_os = "windows")]
        {
            use winit::platform::windows::WindowExtWindows;
            window.set_taskbar_icon(Some(image.clone()));
        }
        window.set_window_icon(Some(image));
    }
}

#[cfg(test)]
#[test]
fn desktop_icons_have_transparent_corners_and_opaque_centres() {
    for bytes in [
        include_bytes!("../../assets/icons/generals-dark.png").as_slice(),
        include_bytes!("../../assets/icons/generals.png").as_slice(),
    ] {
        let pixels = image::load_from_memory(bytes).unwrap().into_rgba8();
        assert_eq!(pixels.dimensions(), (256, 256));
        assert_eq!(pixels[(0, 0)][3], 0);
        assert_eq!(pixels[(128, 128)][3], 255);
    }
}
