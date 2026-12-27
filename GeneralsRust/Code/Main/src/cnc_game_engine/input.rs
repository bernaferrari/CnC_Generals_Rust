#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use crate::ui::options_menu::TerrainLodEffect;

#[cfg(feature = "game_client")]
type HostWindowEventEffects<'borrow, 'receiver> =
    Option<&'borrow mut game_client::gui::game_window::WindowEventEffects<'receiver>>;
#[cfg(not(feature = "game_client"))]
type HostWindowEventEffects<'borrow, 'receiver> = Option<()>;

fn owned_focus_change(event: &Event<()>, owned_window: winit::window::WindowId) -> Option<bool> {
    match event {
        Event::WindowEvent {
            window_id,
            event: WindowEvent::Focused(active),
        } if *window_id == owned_window => Some(*active),
        _ => None,
    }
}

/// A focus switch can send every key-up to a different window.
fn release_held_keys(keys: &mut HashSet<Key>, held: [&mut bool; 6]) {
    keys.clear();
    for key in held {
        *key = false;
    }
}

/// Keep key-up ownership from the original physical press. The current
/// layout, modifiers and focused window can all change before release.
pub(super) type PhysicalPresses = std::collections::HashMap<winit::keyboard::PhysicalKey, KeyPress>;

#[derive(Debug)]
pub(super) struct KeyPress {
    logical: Option<Key>,
    release: KeyRelease,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum KeyRelease {
    None,
    Hud,
    Command(String),
    Hold(super::hotkeys::HeldAction),
}

fn finish_key_press(
    presses: &mut PhysicalPresses,
    keys: &mut HashSet<Key>,
    physical: &winit::keyboard::PhysicalKey,
) -> Option<KeyPress> {
    let mut press = presses.remove(physical)?;
    if let Some(logical) = &press.logical
        && !presses
            .values()
            .any(|other| other.logical.as_ref() == Some(logical))
    {
        keys.remove(logical);
    }
    if let KeyRelease::Hold(_) = press.release
        && presses.values().any(|other| other.release == press.release)
    {
        press.release = KeyRelease::None;
    }
    Some(press)
}

fn allow_gameplay_key(input_enabled: bool, chat_open: bool, repeat: bool) -> bool {
    input_enabled && !chat_open && !repeat
}

/// Origin of a mouse-button event that reaches [`CnCGameEngine::handle_mouse_button_input`].
///
/// `Physical` is a real OS `WindowEvent::MouseInput`. `Injected` is a host
/// control-file / `inject_winit_equivalent_*` re-entry. Both share WM dispatch
/// and world orders; only `Physical` may latch playable_claim evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MouseInputOrigin {
    Physical,
    Injected,
}

/// C++ world-click role after Window/ControlBar input has declined the event.
///
/// `m_useAlternateMouse` is not a raw button swap: `PlaceEventTranslator` and
/// `GUICommandTranslator` retain LMB ownership for armed placement/targeting
/// in both layouts.  Outside those modes, the classic layout uses LMB for a
/// context command and RMB for cancel/deselect; alternate uses LMB selection
/// and RMB context command.  RMB drag scrolling is independent of this role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorldMouseAction {
    Selection,
    ContextCommand,
    CancelOrDeselect,
    Targeting,
}

#[inline]
fn world_mouse_action(
    button: MouseButton,
    use_alternate_mouse: bool,
    targeting_active: bool,
) -> Option<WorldMouseAction> {
    match button {
        // C++ PlaceEventTranslator / GUICommandTranslator run before both
        // SelectionXlat and CommandXlat, so map/build targeting remains LMB.
        MouseButton::Left if targeting_active => Some(WorldMouseAction::Targeting),
        MouseButton::Left if use_alternate_mouse => Some(WorldMouseAction::Selection),
        MouseButton::Left => Some(WorldMouseAction::ContextCommand),
        MouseButton::Right if use_alternate_mouse => Some(WorldMouseAction::ContextCommand),
        MouseButton::Right => Some(WorldMouseAction::CancelOrDeselect),
        _ => None,
    }
}

/// Legacy soft-HUD events that correspond to commands/camera input rather
/// than window-system operation. CommandXlat destroys these while InGameUI
/// input is disabled; pause/menu/save/load/options/audio events remain system UI.
fn ui_event_requires_gameplay_input(event: &UIEvent) -> bool {
    matches!(
        event,
        UIEvent::FocusCamera(_)
            | UIEvent::QueueUnitProduction { .. }
            | UIEvent::CancelUnitProduction { .. }
            | UIEvent::CancelUpgradeProduction { .. }
            | UIEvent::IssueCommand { .. }
            | UIEvent::BeginStructurePlacement { .. }
            | UIEvent::PlaceStructureAt { .. }
            | UIEvent::CancelStructurePlacement
    )
}

/// Route host UI keys before C++-style mapped commands.
#[cfg(test)]
fn route_host_ui_key(
    ui: &mut UIManager,
    key: crate::ui::KeyCode,
    chat_open: bool,
    input_enabled: bool,
) -> bool {
    route_host_ui_key_with_terrain_lod(ui, key, chat_open, input_enabled, None, None)
}

fn route_host_ui_key_with_terrain_lod(
    ui: &mut UIManager,
    key: crate::ui::KeyCode,
    chat_open: bool,
    input_enabled: bool,
    terrain_lod: Option<&mut dyn FnMut(TerrainLodEffect)>,
    effects: HostWindowEventEffects<'_, '_>,
) -> bool {
    // Chat owns every key, including the UI manager's global debug toggle.
    // In a match F1 and Ctrl+F1 belong to view slot one.
    if chat_open || (key == crate::ui::KeyCode::F1
        && matches!(ui.current_screen(), Some(Screen::GameHUD | Screen::PauseMenu))) {
        return false;
    }
    if key == crate::ui::KeyCode::Escape
        && (ui.current_screen() == Some(Screen::PauseMenu)
            || (ui.current_screen() == Some(Screen::GameHUD)
                && ui
                    .game_hud()
                    .construction_panel
                    .pending_structure_placement()
                    .is_none()))
    {
        // CommandXlat.cpp:3091-3094 delegates OPTIONS to ToggleQuitMenu;
        // QuitMenu.cpp owns offline simulation pause/resume. Decline here
        // so the actual mapped-key route can use that owner, including the
        // disabled-input OPTIONS exception. A UI-only screen transition
        // would consume Escape without pausing or resuming the simulation.
        return false;
    }
    #[cfg(feature = "game_client")]
    {
        ui.handle_key_press_with_hud_input_and_terrain_lod_and_effects(
            key,
            !chat_open && input_enabled,
            terrain_lod,
            effects,
        )
    }
    #[cfg(not(feature = "game_client"))]
    {
        let _ = effects;
        ui.handle_key_press_with_hud_input_and_terrain_lod(
            key,
            !chat_open && input_enabled,
            terrain_lod,
        )
    }
}

include!("input/events.rs");
include!("input/update_loop.rs");
include!("input/render.rs");
include!("input/ui_events.rs");

include!("input/tests.rs");

impl CnCGameEngine {
    pub(super) fn battlefield_text_scale(&self) -> f32 {
        match self.modern_setting("ModernText", 0) {
            1 => 1.15,
            2 => 1.3,
            _ => 1.,
        }
    }
}
