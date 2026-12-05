//! Native menu presentation. The game process owns the receiving menu and world.
use gpui::prelude::*;
use gpui::{
    App, Application, Bounds, Context, FocusHandle, SharedString, Window, WindowBounds,
    WindowOptions, div, px, rgb, size,
};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::time::Duration;

const CHILD_ARGUMENT: &str = "--generals-gpui-menu-process";
const MAX_MESSAGE: usize = 32_768;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum MenuAction {
    Press(String),
    SelectRow { list: String, row: usize },
}

impl MenuAction {
    fn element_id(&self) -> SharedString {
        match self {
            Self::Press(name) => SharedString::from(name.clone()),
            Self::SelectRow { list, row } => SharedString::from(format!("{list}/{row}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum MenuControl {
    Label(String),
    Action {
        action: MenuAction,
        text: String,
        enabled: bool,
        selected: Option<bool>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MenuScreen {
    pub layout: String,
    pub controls: Vec<MenuControl>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct MenuFrame {
    revision: u64,
    screen: MenuScreen,
}

#[derive(Debug, Serialize, Deserialize)]
enum MenuEvent {
    Presented(u64),
    Activate { revision: u64, action: MenuAction },
}

fn write_message(mut writer: impl Write, message: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(message)?;
    if bytes.len() >= MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "menu message too large",
        ));
    }
    writer.write_all(&bytes)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

fn receive_messages<T: serde::de::DeserializeOwned>(
    mut reader: impl BufRead,
    sender: SyncSender<T>,
) {
    use std::io::Read;
    let mut line = Vec::new();
    loop {
        line.clear();
        let result = reader
            .by_ref()
            .take(MAX_MESSAGE as u64)
            .read_until(b'\n', &mut line);
        if !matches!(result, Ok(1..)) || line.last() != Some(&b'\n') {
            return;
        }
        let Ok(message) = serde_json::from_slice(&line) else {
            return;
        };
        if sender.send(message).is_err() {
            return;
        }
    }
}

/// The engine holds one child and delivers a new view only when the menu changes.
pub(crate) struct MenuWindow {
    child: Child,
    outgoing: SyncSender<MenuFrame>,
    incoming: Receiver<MenuEvent>,
    screen: Option<MenuScreen>,
    revision: u64,
    presented: bool,
}

impl MenuWindow {
    pub fn open() -> io::Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg(CHILD_ARGUMENT)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut writer = child.stdin.take().expect("child stdin configured as piped");
        let reader = child
            .stdout
            .take()
            .expect("child stdout configured as piped");
        let (outgoing, frames) = mpsc::sync_channel(1);
        let (receipts, incoming) = mpsc::sync_channel(16);
        std::thread::spawn(move || {
            while let Ok(frame) = frames.recv() {
                if write_message(&mut writer, &frame).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || receive_messages(BufReader::new(reader), receipts));
        Ok(Self {
            child,
            outgoing,
            incoming,
            screen: None,
            revision: 0,
            presented: false,
        })
    }

    pub fn publish(&mut self, screen: &MenuScreen) -> io::Result<()> {
        if self.screen.as_ref() == Some(screen) {
            return Ok(());
        }
        let revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| io::Error::other("menu revision exhausted"))?;
        let frame = MenuFrame {
            revision,
            screen: screen.clone(),
        };
        match self.outgoing.try_send(frame) {
            Ok(()) => {
                self.revision = revision;
                self.screen = Some(screen.clone());
                Ok(())
            }
            Err(TrySendError::Full(_)) => Ok(()),
            Err(TrySendError::Disconnected(_)) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    pub fn receive(&mut self, current: &MenuScreen) -> io::Result<Option<MenuAction>> {
        if self.child.try_wait()?.is_some() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        for event in self.incoming.try_iter() {
            match event {
                MenuEvent::Presented(revision) if revision == self.revision => {
                    self.presented = true
                }
                MenuEvent::Activate { revision, action }
                    if revision == self.revision
                        && self.screen.as_ref() == Some(current)
                        && current.controls.iter().any(|control| {
                            matches!(control, MenuControl::Action { action: target, enabled: true, .. } if target == &action)
                        }) =>
                {
                    return Ok(Some(action));
                }
                _ => {}
            }
        }
        Ok(None)
    }

    pub fn is_presented(&self) -> bool {
        self.presented
    }
}

impl Drop for MenuWindow {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct MenuView {
    frame: MenuFrame,
    last_presented: Option<u64>,
    focus: FocusHandle,
}

impl Render for MenuView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let revision = self.frame.revision;
        if self.last_presented != Some(revision) {
            self.last_presented = Some(revision);
            window.on_next_frame(move |_, _| {
                let _ = write_message(io::stdout().lock(), &MenuEvent::Presented(revision));
            });
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .size_full()
            .p_6()
            .bg(rgb(0x18202b))
            .text_color(rgb(0xe8edf4))
            .id("menu-controls")
            .track_focus(&self.focus)
            .tab_group()
            .tab_index(0)
            .tab_stop(false)
            .on_key_down(|event, window, app| {
                if event.keystroke.key == "tab" {
                    if event.keystroke.modifiers.shift {
                        window.focus_prev();
                    } else {
                        window.focus_next();
                    }
                    window.prevent_default();
                    app.stop_propagation();
                }
            })
            .overflow_y_scroll()
            .children(
                self.frame
                    .screen
                    .controls
                    .iter()
                    .enumerate()
                    .map(move |(index, control)| {
                        let (event, text, enabled, selected) = match control {
                            MenuControl::Label(text) => {
                                return div()
                                    .px_4()
                                    .py_2()
                                    .child(SharedString::from(text.clone()))
                                    .into_any_element();
                            }
                            MenuControl::Action {
                                action,
                                text,
                                enabled,
                                selected,
                            } => (action, text, enabled, selected),
                        };
                        let event = event.clone();
                        let indicator = match selected {
                            Some(true) => "● ",
                            Some(false) => "○ ",
                            None => "",
                        };
                        let action = div()
                            .id(event.element_id())
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0x2a3849))
                            .child(SharedString::from(format!("{indicator}{text}")));
                        if *enabled {
                            action
                                .tab_index(index as isize)
                                .focus(|style| style.bg(rgb(0x3d5168)))
                                .hover(|style| style.bg(rgb(0x3d5168)))
                                .on_click(move |_, _, _| {
                                    let _ = write_message(
                                        io::stdout().lock(),
                                        &MenuEvent::Activate {
                                            revision,
                                            action: event.clone(),
                                        },
                                    );
                                })
                                .into_any_element()
                        } else {
                            action.text_color(rgb(0x8795a7)).into_any_element()
                        }
                    }),
            )
    }
}

/// Child entry point, before the engine or Winit touches AppKit.
pub fn run_child_if_requested() -> bool {
    if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new(CHILD_ARGUMENT)) {
        return false;
    }
    let (send, frames) = mpsc::sync_channel(1);
    std::thread::spawn(move || receive_messages(io::stdin().lock(), send));
    let Ok(initial) = frames.recv() else {
        return true;
    };
    Application::new().run(move |app: &mut App| {
        let bounds = Bounds::centered(None, size(px(380.), px(530.)), app);
        let handle = match app.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, app| {
                app.new(|cx| {
                    let focus = cx.focus_handle();
                    focus.focus(window);
                    MenuView {
                        frame: initial,
                        last_presented: None,
                        focus,
                    }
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
            loop {
                match frames.try_recv() {
                    Ok(frame) => {
                        if handle
                            .update(app, |model, window, cx| {
                                if model.frame.screen.layout != frame.screen.layout {
                                    model.focus.focus(window);
                                }
                                model.frame = frame;
                                window.refresh();
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(mpsc::TryRecvError::Disconnected) => break,
                }
                timer.timer(Duration::from_millis(16)).await;
            }
            let _ = app.update(|app| app.quit());
        })
        .detach();
        app.on_window_closed(|app| app.quit()).detach();
    });
    true
}
