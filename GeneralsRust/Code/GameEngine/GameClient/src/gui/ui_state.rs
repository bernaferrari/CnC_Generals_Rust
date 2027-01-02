//! Screen-level UI state owned by one client: text catalogue, lobbies, screen
//! size, the script outcome banner and whether the shell is in front.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, RwLock};

use crate::game_text::GameText;
use crate::gui::display_string::DisplayStringManager;
use crate::gui::lan_setup::LanSetup;
use crate::gui::skirmish_setup::SkirmishSetup;
use generals_presentation::client_ports::ClientUiCallbackPort;

/// Plays one GUI sound in the client's own audio engine.
pub type GuiSoundHook = Box<dyn FnMut(&str) + Send + Sync>;

type DefinitionSource = dyn Fn(&str) -> Result<Option<String>, String>;

/// The win, lose or game-over picture a mission script put on screen.
struct OutcomeArt {
    artwork: &'static str,
    /// Authored left, top, right and bottom on the 800 × 600 canvas.
    endpoints: (i32, i32, i32, i32),
}

impl OutcomeArt {
    fn named(layout: &str) -> Option<Self> {
        // WindowZH.big, Window/Menus. The image is inset three authored pixels
        // on every edge of the frame.
        let name = layout.rsplit(['/', '\\']).next()?;
        let (artwork, endpoints) = match name.to_ascii_lowercase().as_str() {
            "victorious.wnd" => ("Victorious", (96, 120, 702, 345)),
            "defeat.wnd" => ("Defeated", (96, 120, 700, 340)),
            "localdefeat.wnd" => ("Defeated", (96, 117, 702, 342)),
            "observerquit.wnd" => ("GameOver", (99, 117, 705, 342)),
            _ => return None,
        };
        Some(Self { artwork, endpoints })
    }
}

pub struct OutcomeBanner<'a> {
    pub frame: (i32, i32, i32, i32),
    pub image: (i32, i32, i32, i32),
    pub artwork: &'a str,
}

pub struct UiState {
    outcome: Option<OutcomeArt>,
    /// C++ `TheGameText` of the GameClient that owns this state.
    game_text: Option<Arc<RwLock<GameText>>>,
    /// Lobbies behind C++ `TheGameInfo` lookups.
    skirmish_setup: Arc<Mutex<SkirmishSetup>>,
    lan_setup: Arc<Mutex<LanSetup>>,
    definition_source: Option<Box<DefinitionSource>>,
    screen_size: (i32, i32),
}

impl UiState {
    pub fn new() -> Self {
        Self::with_lobbies(Arc::default(), Arc::default())
    }

    fn with_lobbies(
        skirmish_setup: Arc<Mutex<SkirmishSetup>>,
        lan_setup: Arc<Mutex<LanSetup>>,
    ) -> Self {
        Self {
            outcome: None,
            game_text: None,
            skirmish_setup,
            lan_setup,
            definition_source: None,
            screen_size: (800, 600),
        }
    }

    /// C++ `TheGameInfo->getConstSlot(slot)` for observer player lists
    /// (`ControlBarObserver.cpp:211-219`): `(is_ai, team_number)` from the
    /// active LAN lobby, or else from the skirmish lobby.
    pub(crate) fn observer_slot_team(&self, slot_index: usize) -> Option<(bool, i32)> {
        if let Ok(guard) = self.lan_setup.lock() {
            let info = guard.game_info();
            if info.is_in_game()
                && let Some(slot) = info.get_slot(slot_index)
                && slot.is_occupied()
            {
                return Some((slot.is_ai(), slot.get_team_number()));
            }
        }
        let guard = self.skirmish_setup.lock().ok()?;
        let slot = guard.lobby().get_slot(slot_index)?;
        slot.is_occupied()
            .then(|| (slot.is_ai(), slot.get_team_number()))
    }

    /// Bind the owning client's text catalog (C++ `TheGameText`).
    pub fn admit_game_text(&mut self, store: Arc<RwLock<GameText>>) {
        self.game_text = Some(store);
    }

    /// C++ `TheGameText->fetch(key)` of the owning client. Without a catalog
    /// this returns the missing-label text of GameText.cpp.
    pub fn fetch_game_text(&self, key: &str) -> String {
        match self.game_text.as_deref() {
            Some(store) => store
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .fetch_owned(key),
            None => format!("MISSING: '{}'", key.trim()),
        }
    }

    /// Bind the client's virtual file reader for authored UI definitions.
    pub fn bind_definition_source(
        &mut self,
        source: impl Fn(&str) -> Result<Option<String>, String> + 'static,
    ) {
        self.definition_source = Some(Box::new(source));
    }

    /// Read an authored UI definition from this client's mounts.
    pub(crate) fn read_ui_definition(&self, path: &str) -> Result<Option<String>, String> {
        self.definition_source
            .as_ref()
            .map_or(Ok(None), |read| read(path))
    }

    pub fn set_screen_size(&mut self, width: i32, height: i32) {
        if width > 0 && height > 0 {
            self.screen_size = (width, height);
        }
    }

    pub fn screen_size(&self) -> (i32, i32) {
        self.screen_size
    }

    /// C++ `ScriptActions` win and lose windows. An unknown name clears the
    /// previous picture, as `winDestroy(m_messageWindow)` does.
    pub fn show_outcome_banner(&mut self, layout: &str) {
        self.outcome = OutcomeArt::named(layout);
        if self.outcome.is_none() {
            log::warn!("No outcome banner for script window {layout:?}");
        }
    }

    pub fn clear_outcome_banner(&mut self) {
        self.outcome = None;
    }

    pub fn outcome_banner(&self) -> Option<OutcomeBanner<'_>> {
        let OutcomeArt {
            artwork,
            endpoints: (left, top, right, bottom),
        } = self.outcome.as_ref()?;
        // Scale absolute endpoints, then subtract. Scaling widths or the inset
        // separately loses pixels.
        let x = |value: i32| (value as f32 * (self.screen_size.0 as f32 / 800.0)) as i32;
        let y = |value: i32| (value as f32 * (self.screen_size.1 as f32 / 600.0)) as i32;
        let bounds = |inset: i32| {
            let (l, t) = (x(left + inset), y(top + inset));
            (l, t, x(right - inset) - l, y(bottom - inset) - t)
        };
        Some(OutcomeBanner {
            frame: bounds(0),
            image: bounds(3),
            artwork,
        })
    }
}

impl Default for UiState {
    fn default() -> Self {
        Self::new()
    }
}

struct UiOwnerState {
    manager: RefCell<UiState>,
    /// C++ `TheShell->isShellActive()`.
    shell_active: Cell<bool>,
    /// C++ `TheSkirmishGameInfo`: the lobby the skirmish page edits and
    /// `startSkirmishGame` launches. Shared with the save hook.
    skirmish_setup: Arc<Mutex<SkirmishSetup>>,
    /// C++ `TheLANGameInfo`.
    lan_setup: Arc<Mutex<LanSetup>>,
    /// Client-owned network state (offline stub queues, or the real services).
    network_compat: crate::NetworkState,
    session_port: RefCell<Option<Arc<dyn ClientUiCallbackPort>>>,
    gui_sounds: RefCell<Option<GuiSoundHook>>,
    display_strings: RefCell<DisplayStringManager>,
}

/// Shared handle to one client's UI state.
#[derive(Clone)]
pub struct UiOwner {
    state: Rc<UiOwnerState>,
}

/// Weak identity of one client's UI state, kept by a deferred replay step.
#[derive(Clone, Debug)]
pub struct UiReceipt {
    state: Weak<UiOwnerState>,
}

impl std::fmt::Debug for UiOwnerState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UiOwnerState")
    }
}

impl UiOwner {
    pub fn new() -> Self {
        let skirmish_setup = Arc::<Mutex<SkirmishSetup>>::default();
        let lan_setup = Arc::<Mutex<LanSetup>>::default();
        Self {
            state: Rc::new(UiOwnerState {
                manager: RefCell::new(UiState::with_lobbies(
                    Arc::clone(&skirmish_setup),
                    Arc::clone(&lan_setup),
                )),
                shell_active: Cell::new(true),
                skirmish_setup,
                lan_setup,
                network_compat: crate::NetworkState::new(),
                session_port: RefCell::new(None),
                gui_sounds: RefCell::new(None),
                display_strings: RefCell::new(DisplayStringManager::new()),
            }),
        }
    }

    pub fn downgrade(&self) -> UiReceipt {
        UiReceipt {
            state: Rc::downgrade(&self.state),
        }
    }

    pub fn shell_is_active(&self) -> bool {
        self.state.shell_active.get()
    }

    pub fn set_shell_active(&self, active: bool) {
        self.state.shell_active.set(active);
    }

    pub(crate) fn register_gui_sound_hook(&self, hook: GuiSoundHook) {
        *self.state.gui_sounds.borrow_mut() = Some(hook);
    }

    /// C++ `TheAudio->addAudioEvent` of a GUI sound, in this client's engine.
    pub(crate) fn play_gui_sound(&self, name: &str) {
        if let Some(hook) = self.state.gui_sounds.borrow_mut().as_mut() {
            hook(name);
        }
    }

    pub(crate) fn with_display_string_manager_mut<R>(
        &self,
        f: impl FnOnce(&mut DisplayStringManager) -> R,
    ) -> R {
        f(&mut self.state.display_strings.borrow_mut())
    }

    /// This client's `TheSkirmishGameInfo` lobby.
    pub fn skirmish_setup(&self) -> Arc<Mutex<SkirmishSetup>> {
        Arc::clone(&self.state.skirmish_setup)
    }

    /// This client's `TheLANGameInfo` lobby.
    pub fn lan_setup(&self) -> Arc<Mutex<LanSetup>> {
        Arc::clone(&self.state.lan_setup)
    }

    pub fn network_compat(&self) -> &crate::NetworkState {
        &self.state.network_compat
    }

    /// Bind or clear this client's inverted UI callback port.
    pub fn set_session_port(&self, port: Option<Arc<dyn ClientUiCallbackPort>>) {
        *self.state.session_port.borrow_mut() = port;
    }

    pub fn session_port(&self) -> Option<Arc<dyn ClientUiCallbackPort>> {
        self.state.session_port.borrow().clone()
    }

    /// Read this client's UI state. Reads may nest.
    pub fn with_manager<R>(&self, f: impl FnOnce(&UiState) -> R) -> R {
        f(&self.state.manager.borrow())
    }

    /// Change this client's UI state. Not allowed inside `with_manager`.
    pub fn update<R>(&self, f: impl FnOnce(&mut UiState) -> R) -> R {
        f(&mut self.state.manager.borrow_mut())
    }
}

impl Default for UiOwner {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcome_banners_rescale_after_resize_and_unknown_names_clear_them() {
        crate::test_support::ensure_ambient_host();
        let mut manager = UiState::new();
        for (file, art, frame, image) in [
            ("Menus/Victorious.wnd", "Victorious", (96, 120, 606, 225), (99, 123, 600, 219)),
            ("Menus/Defeat.wnd", "Defeated", (96, 120, 604, 220), (99, 123, 598, 214)),
            ("Menus/LocalDefeat.wnd", "Defeated", (96, 117, 606, 225), (99, 120, 600, 219)),
            (r"Menus\ObserverQuit.wnd", "GameOver", (99, 117, 606, 225), (102, 120, 600, 219)),
        ] {
            manager.show_outcome_banner(file);
            let banner = manager.outcome_banner().unwrap();
            assert_eq!((banner.artwork, banner.frame, banner.image), (art, frame, image));
        }
        manager.set_screen_size(1280, 720);
        let banner = manager.outcome_banner().unwrap();
        assert_eq!(banner.frame, (158, 140, 970, 270));
        assert_eq!(banner.image, (163, 144, 960, 262));
        manager.show_outcome_banner("Menus/Unknown.wnd");
        assert!(manager.outcome_banner().is_none());
    }

    #[test]
    fn two_clients_keep_separate_shell_and_screen_state() {
        crate::test_support::ensure_ambient_host();
        let (first, second) = (UiOwner::new(), UiOwner::new());
        first.set_shell_active(false);
        first.update(|manager| {
            manager.set_screen_size(1024, 768);
            second.with_manager(|peer| assert_eq!(peer.screen_size(), (800, 600)));
        });
        assert!(second.shell_is_active() && !first.shell_is_active());
    }
}
