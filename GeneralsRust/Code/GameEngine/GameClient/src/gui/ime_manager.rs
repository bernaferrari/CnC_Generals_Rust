//! IME manager (cross-platform state manager).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use super::game_window::WindowEventEffects;
use super::game_window::{GameWindow, WindowMessage, WindowStatus};
use super::window_manager::WindowManager;

/// Native window association capability installed on the receiving client.
pub type ImeOsAssociateHook = fn(associate: bool);

#[derive(Debug, Clone)]
pub enum ImeMessage {
    StartComposition,
    EndComposition,
    UpdateComposition {
        text: String,
        cursor_pos: usize,
    },
    ResultString(String),
    CandidateList {
        candidates: Vec<String>,
        selected_index: usize,
        page_start: usize,
        page_size: usize,
        index_base: i32,
    },
    ClearCandidateList,
}

#[derive(Debug)]
pub struct ImeManager {
    window: Option<Weak<RefCell<GameWindow>>>,
    enabled: bool,
    disabled: i32,
    composing: bool,
    composition_string: String,
    result_string: String,
    composition_cursor_pos: usize,
    index_base: i32,
    page_start: usize,
    page_size: usize,
    selected_index: usize,
    candidates: Vec<String>,
    candidate_window: Option<Weak<RefCell<GameWindow>>>,
    last_action: ImeAction,
    os_associate: Option<ImeOsAssociateHook>,
}

impl Default for ImeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ImeManager {
    pub fn new() -> Self {
        Self {
            window: None,
            enabled: true,
            disabled: 0,
            composing: false,
            composition_string: String::new(),
            result_string: String::new(),
            composition_cursor_pos: 0,
            index_base: 0,
            page_start: 0,
            page_size: 0,
            selected_index: 0,
            candidates: Vec::new(),
            candidate_window: None,
            last_action: ImeAction::None,
            os_associate: None,
        }
    }

    fn associate_os_ime(&self, associate: bool) {
        if let Some(hook) = self.os_associate {
            hook(associate);
        }
    }
    pub fn reset(&mut self, manager: &mut WindowManager) {
        self.window = None;
        self.composing = false;
        self.composition_string.clear();
        self.result_string.clear();
        self.candidates.clear();
        self.composition_cursor_pos = 0;
        self.index_base = 0;
        self.page_start = 0;
        self.page_size = 0;
        self.selected_index = 0;
        self.close_candidate_list(manager);
    }

    pub fn update(&mut self) {}

    /// C++ `IMEManager::attach`: associate the IMM context when enabled.
    pub fn attach(&mut self, window: Rc<RefCell<GameWindow>>) {
        if self.is_attached_to(&window) {
            return;
        }
        self.detach();
        if self.disabled <= 0 {
            self.associate_os_ime(true);
        }
        self.window = Some(Rc::downgrade(&window));
    }

    pub fn attach_optional(&mut self, window: Option<Rc<RefCell<GameWindow>>>) {
        match window {
            Some(window) => self.attach(window),
            None => self.detach(),
        }
    }

    pub fn detach(&mut self) {
        self.window = None;
    }

    /// C++ `IMEManager::enable`: decrement disable count and ImmAssociateContext.
    pub fn enable(&mut self) {
        self.disabled -= 1;
        if self.disabled <= 0 {
            self.disabled = 0;
            self.enabled = true;
            self.associate_os_ime(true);
        }
    }

    /// C++ `IMEManager::disable`: increment disable count and drop the IMM context.
    pub fn disable(&mut self) {
        self.disabled += 1;
        self.enabled = false;
        self.composing = false;
        self.associate_os_ime(false);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_attached_to(&self, window: &Rc<RefCell<GameWindow>>) -> bool {
        self.window
            .as_ref()
            .and_then(|weak| weak.upgrade())
            .map(|w| Rc::ptr_eq(&w, window))
            .unwrap_or(false)
    }

    pub fn is_attached_to_id(&self, window_id: i32) -> bool {
        self.window
            .as_ref()
            .and_then(|weak| weak.upgrade())
            .map(|w| w.borrow().get_id() == window_id)
            .unwrap_or(false)
    }

    pub fn is_composing(&self) -> bool {
        self.composing
    }

    pub fn composition_string(&self) -> &str {
        &self.composition_string
    }

    pub fn index_base(&self) -> i32 {
        self.index_base
    }

    pub fn candidate_count(&self) -> usize {
        self.candidates.len()
    }

    pub fn candidate(&self, index: usize) -> Option<&str> {
        self.candidates.get(index).map(|s| s.as_str())
    }

    pub fn selected_candidate_index(&self) -> usize {
        self.selected_index
    }

    pub fn candidate_page_size(&self) -> usize {
        self.page_size
    }

    pub fn candidate_page_start(&self) -> usize {
        self.page_start
    }

    pub fn result_string(&self) -> &str {
        &self.result_string
    }

    /// C++ `IMEManager::closeCandidateList`.
    pub fn close_candidate_list(&mut self, manager: &mut WindowManager) {
        if let Some(window) = self
            .candidate_window
            .as_ref()
            .and_then(|weak| weak.upgrade())
        {
            let _ = manager.hide_window(&window, true);
            let _ = manager.unset_modal(&window);
        }
        self.candidates.clear();
        self.candidate_count_reset();
    }

    fn candidate_count_reset(&mut self) {
        self.page_start = 0;
        self.page_size = 0;
        self.selected_index = 0;
    }

}

/// Owned continuation: no IME borrow remains while callbacks deliver committed text.
pub struct ImeMessageDelivery {
    target: Option<Weak<RefCell<GameWindow>>>,
    text: String,
    handled: bool,
    open_candidate_window: bool,
}
impl ImeMessageDelivery {
    pub fn deliver(
        self,
        manager: &mut WindowManager,
        effects: &mut WindowEventEffects<'_>,
    ) -> bool {
        if self.open_candidate_window {
            open_candidate_list_receiving(manager, effects);
        }
        if let Some(window) = self.target.and_then(|target| target.upgrade()) {
            for ch in self
                .text
                .chars()
                .filter(|ch| (*ch as u32) > 32 || *ch == '\r' || *ch == '\n')
            {
                effects.selected_window = Some(Rc::downgrade(&window));
                effects.with_receiving_manager(manager, |effects| {
                    window.borrow_mut().send_input_message_with_message_sink(
                        WindowMessage::ImeChar,
                        ch as u32 as crate::gui::WindowMsgData,
                        0,
                        false,
                        effects,
                        None,
                    );
                });
            }
        }
        self.handled
    }
}

/// Initialize the receiving IME without holding its state borrow across
/// authored candidate-window Create/ScriptCreate callbacks.
pub fn initialize_receiving_ime(manager: &mut WindowManager, effects: &mut WindowEventEffects<'_>) {
    effects.ime_mut().reset(manager);
    ensure_candidate_window_receiving(manager, effects);
}
fn ensure_candidate_window_receiving(
    manager: &mut WindowManager,
    effects: &mut WindowEventEffects<'_>,
) -> Option<Rc<RefCell<GameWindow>>> {
    if let Some(window) = effects
        .ime()
        .candidate_window
        .as_ref()
        .and_then(Weak::upgrade)
    {
        return Some(window);
    }
    let info = manager
        .create_windows_from_script("IMECandidateWindow.wnd", effects)
        .ok()?;
    let window = info.windows.first()?.clone();
    let _ = window.borrow_mut().set_status(WindowStatus::ABOVE);
    let _ = manager.hide_window(&window, true);
    effects.ime_mut().candidate_window = Some(Rc::downgrade(&window));
    Some(window)
}
/// Finish at the original synchronous point after releasing the IME state loan.
fn open_candidate_list_receiving(
    manager: &mut WindowManager,
    effects: &mut WindowEventEffects<'_>,
) {
    let Some(window) = ensure_candidate_window_receiving(manager, effects) else {
        return;
    };
    let _ = manager.hide_window(&window, false);
    let _ = window.borrow_mut().set_status(WindowStatus::ABOVE);
    let _ = manager.set_modal(window.clone());
    let (width, _) = manager.screen_size();
    let (candidate_width, _) = window.borrow().get_size();
    let _ = window
        .borrow_mut()
        .set_position((width - candidate_width).max(0), 0);
}

pub fn attach_or_detach_for_focus(
    ime: &mut ImeManager,
    window: Rc<RefCell<GameWindow>>,
    focused: bool,
) {
    if focused {
        ime.attach(window);
    } else if ime.is_attached_to(&window) {
        ime.attach_optional(None);
    }
}
pub fn ime_should_swallow_input_for_window(ime: &ImeManager, window_id: i32) -> bool {
    ime.is_composing() && ime.is_attached_to_id(window_id)
}

/// Last IME action recorded on this manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ImeAction {
    None = 0,
    Enable = 1,
    Disable = 2,
    StartComposition = 3,
    UpdateComposition = 4,
    ResultString = 5,
    CandidateList = 6,
    ClearCandidates = 7,
    EndComposition = 8,
    Reset = 9,
}

/// C++ `IMEManager::openCandidateList` gadgets from `IMECandidateWindow.wnd`.
const IME_CANDIDATE_GADGETS: &[&str] = &[
    "IMECandidateWindow.wnd:TextArea",
    "IMECandidateWindow.wnd:UpArrow",
    "IMECandidateWindow.wnd:DownArrow",
];

#[cfg(test)]
mod os_wnd_tests {
    use super::*;
    fn install_named_button(
        client: &mut crate::core::game_client::GameClient,
        name: &str,
        x: i32,
        y: i32,
    ) {
        client.window_manager_owner().with_manager(|manager| {
            let button = manager.test_create_window(None, x, y, 80, 24).expect(name);
            button.borrow_mut().set_name(name);
            let _ = button.borrow_mut().hide_without_manager_side_effects(false);
        });
    }
}
