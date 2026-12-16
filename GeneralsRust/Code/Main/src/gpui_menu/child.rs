//! GPUI menu child process entry point and theme.
use super::*;

pub(crate) fn configure_menu_theme(app: &mut App) {
    KitTheme::change(ThemeMode::Dark, None, app);
    KitTheme::update(app, |theme| {
        theme.background = rgb(0x09111d).into();
        theme.border = rgb(0x3f5b85).into();
        theme.foreground = rgb(0xedf2fa).into();
        theme.popover = rgb(0x0b1628).into();
        theme.popover_foreground = theme.foreground;
        theme.primary = rgb(0x7acef5).into();
        theme.primary_foreground = rgb(0x071421).into();
        theme.secondary = rgb(0x283b56).into();
        theme.accent = rgb(0x21456e).into();
        theme.accent_foreground = theme.foreground;
        theme.muted_foreground = rgb(0xb0c2d7).into();
        theme.input = rgb(0x3f5b85).into();
        theme.ring = rgb(0x7acef5).into();
        theme.selection = rgb(0x3b659e).into();
        theme.radius = px(4.);
    });
}

/// Child entry point, before the engine creates its Winit event loop.
pub fn run_child_if_requested() -> bool {
    if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new(CHILD_ARGUMENT)) {
        return false;
    }
    let (send, frames) = mpsc::sync_channel::<MenuFrame>(1);
    std::thread::spawn(move || receive_messages(io::stdin().lock(), send));
    let Ok(initial) = frames.recv() else {
        return true;
    };
    gpui::application().with_assets(gpui_kit::assets::AllAssets).run(move |app: &mut App| {
        gpui::init(app);
        configure_menu_theme(app);
        app.bind_keys([gpui::KeyBinding::new("escape", Cancel, Some("GeneralsMenu"))]);
        let bounds = Bounds::centered(None, size(px(1120.), px(720.)), app);
        let (handle, menu) = match gpui::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(860.), px(600.))),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(SharedString::from(
                        "Command & Conquer: Generals — Zero Hour",
                    )),
                    ..Default::default()
                }),
                ..Default::default()
            },
            app,
            |window, app| {
                app.new(|cx| {
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    let mut view = MenuView {
                        shell_backdrop_ready: initial.screen.shell_backdrop_is_ready(),
                        live_3d_backdrop: false,
                        classic: classic_style(),
                        options_area: options_style::OptionsArea::Display,
                        options_search: None,
                        frame: initial,
                        last_presented: None,
                        open_picker: None,
                        gallery: Default::default(),
                        map_capacity: None,
                        dragging_slider: None,
                        focus,
                        text_fields: BTreeMap::new(),
                    };
                    view.sync_text_fields(cx);
                    view
                })
            },
        ) {
            Ok(handle) => handle,
            Err(error) => {
                eprintln!("Could not open GPUI menu: {error}");
                app.quit();
                return;
            }
        };
        app.activate(true);
        let timer = app.background_executor().clone();
        app.spawn(async move |app| {
            let mut waiting_for_backdrop = false;
            loop {
                match frames.try_recv() {
                    Ok(frame) => {
                        let backdrop_pending = frame.screen.shell_backdrop.is_some()
                            && !frame.screen.shell_backdrop_is_ready();
                        waiting_for_backdrop = backdrop_pending;
                        if handle
                            .update(app, |_, window, app| menu.update(app, |model, cx| {
                                if model.replaces_controls(&frame.screen) {
                                    if model.current_layout() != frame.screen.layout {
                                        model.options_search = None;
                                        model.options_area = options_style::OptionsArea::Display;
                                        model.gallery = Default::default();
                                    }
                                    model.gallery.reset_overlay();
                                    model.open_picker = None;
                                    model.dragging_slider = None;
                                    model.text_fields.clear();
                                    model.focus.focus(window, cx);
                                } else if let Some(open) = model.open_picker.as_deref() {
                                    // Prune stale open_picker if the combo was removed or disabled.
                                    let still_openable = frame.screen.controls.iter().any(|c| {
                                        matches!(
                                            c,
                                            MenuControl::Choices(ch)
                                                if ch.name == open
                                                    && ch.enabled
                                                    && ch.items.iter().any(|i| i.enabled)
                                        )
                                    });
                                    if !still_openable {
                                        model.open_picker = None;
                                    }
                                }
                                if model.frame.screen.shell_backdrop != frame.screen.shell_backdrop {
                                    model.shell_backdrop_ready = frame.screen.shell_backdrop_is_ready();
                                }
                                model.frame = frame;
                                model.sync_text_fields(cx);
                                window.refresh();
                                cx.notify();
                            }))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(mpsc::TryRecvError::Disconnected) => break,
                }
                if waiting_for_backdrop {
                    let _ = handle.update(app, |_, window, app| menu.update(app, |model, cx| {
                        if !model.shell_backdrop_ready && model.frame.screen.shell_backdrop_is_ready() {
                            model.shell_backdrop_ready = true;
                            waiting_for_backdrop = false;
                            window.refresh();
                            cx.notify();
                        }
                    }));
                }
                timer.timer(Duration::from_millis(8)).await;
            }
            let _ = app.update(|app| app.quit());
        })
        .detach();
        app.on_window_closed(|app, _| app.quit()).detach();
    });
    true
}
