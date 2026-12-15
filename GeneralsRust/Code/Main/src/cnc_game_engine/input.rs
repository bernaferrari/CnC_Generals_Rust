#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use crate::ui::options_menu::TerrainLodEffect;

#[cfg(feature = "game_client")]
type HostWindowEventEffects<'borrow, 'receiver> =
    Option<&'borrow mut game_client::gui::game_window::WindowEventEffects<'receiver>>;
#[cfg(not(feature = "game_client"))]
type HostWindowEventEffects<'borrow, 'receiver> = Option<()>;

fn reset_pressed_keys_for_focus_event(
    keys: &mut HashSet<Key>,
    event: &Event<()>,
    owned_window: winit::window::WindowId,
) -> bool {
    // WinMain.cpp WM_SETFOCUS / WM_KILLFOCUS both reset Keyboard keys.
    // Main's command and camera paths read this instance-owned set, separate
    // from the input subsystem notified by WindowMessageProcessor.
    if matches!(event, Event::WindowEvent {
        window_id,
        event: WindowEvent::Focused(_),
    } if *window_id == owned_window)
    {
        keys.clear();
        true
    } else {
        false
    }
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
    // The host ChatPanel is not a focused WND. Let the existing mapped-key
    // handler close it before UIManager's global Escape opens the pause menu.
    // Keep disabled-input OPTIONS/Escape behavior when chat is closed.
    if chat_open && key == crate::ui::KeyCode::Escape {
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

impl CnCGameEngine {
    /// Both HUDs must follow the same player and the same simulation frame.
    #[cfg(feature = "game_client")]
    pub(super) fn receiving_power_observation(
        &self,
    ) -> Option<game_client::gui::window_draw_context::ReceivingPowerObservation> {
        let id = self.receiving_observer_look_at_player()
            .and_then(|index| u32::try_from(index).ok())
            .or_else(|| self.game_logic.local_player_id())?;
        let player = self.game_logic.get_player(id)?;
        Some(game_client::gui::window_draw_context::ReceivingPowerObservation {
            production: player.energy_production_at(self.game_logic.frame),
            consumption: player.power_consumed,
            rules: self.game_logic.power_bar_rules(),
        })
    }

    /// The UI manager owns the host's only mutable gameplay HUD.
    pub(super) fn game_hud(&self) -> &GameHUD {
        self.ui_manager.game_hud()
    }

    /// Deliver to this application's two presentation recipients synchronously.
    pub(super) fn host_push_info_message(&mut self, text: &str) {
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
            ui.push_hud_message_at(text.to_owned(), self.game_logic.get_frame());
        }
        self.game_hud_mut().push_info_message(text);
    }

    pub(super) fn host_push_localized_info_message(&mut self, key: &str) {
        let (text, _) = self.receiving_game_text(key);
        self.host_push_info_message(&text);
    }

    /// C++ `TheGameText->fetch(key, &exists)` against this engine's receiving
    /// GameClient catalog (CSF plus the admitted map.str), never the ambient one.
    pub(super) fn receiving_game_text(&mut self, key: &str) -> (String, bool) {
        #[cfg(feature = "game_client")]
        {
            self.game_client
                .game_text_store()
                .write()
                .unwrap_or_else(|error| error.into_inner())
                .fetch_with_exists_owned(key)
        }
        #[cfg(not(feature = "game_client"))]
        {
            (format!("MISSING: '{}'", key.trim()), false)
        }
    }

    pub(super) fn game_hud_mut(&mut self) -> &mut GameHUD {
        self.ui_manager.game_hud_mut()
    }

    pub fn resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) {
        if new_size.width > 0 && new_size.height > 0 {
            let (logical_w, logical_h) = super::types::logical_surface_extent_for_mode(
                new_size,
                self.window.scale_factor(),
                self.runtime_host_headless,
            );
            {
                let mut renderer = self.ww3d.lock();
                if self.runtime_host_headless {
                    renderer.resize(logical_w, logical_h);
                } else {
                    renderer.resize(new_size.width, new_size.height);
                }
            }

            if let Err(error) = self
                .game_logic
                .session_view
                .camera
                .resize_display(logical_w, logical_h)
            {
                warn!("Tactical view resize rejected: {error}");
            }
            #[cfg(gpui_menu_native)]
            if self.control_bar.native_hud()
                && matches!(self.current_state, GameState::InGame | GameState::Paused)
            {
                self.control_bar.sync_native_viewport(&mut self.game_logic.session_view.camera);
            }
            self.render_pipeline
                .set_tactical_3d_viewport(self.game_logic.session_view.camera.viewport);
            self.ui_manager.resize(logical_w, logical_h);
            #[cfg(feature = "game_client")]
            if let Some(mouse) = self.game_client.input_mouse_mut() {
                mouse.set_mouse_limits(logical_w, logical_h);
            }
        }
    }

    /// Process platform-specific window events through message handler
    pub fn process_platform_event(&mut self, event: &Event<()>) -> Result<bool> {
        if let Event::WindowEvent { window_id, .. } = event {
            if *window_id != self.window.id() {
                return Ok(false);
            }
        }
        let reset_keys =
            reset_pressed_keys_for_focus_event(&mut self.keys_pressed, event, self.window.id());
        #[cfg(feature = "game_client")]
        if reset_keys {
            self.game_client.reset_keyboard_keys();
        }
        let result = self.message_processor.process_event(event);
        if let Event::WindowEvent {
            window_id,
            event: WindowEvent::Focused(active),
        } = event
        {
            if *window_id == self.window.id() {
                self.notify_window_focus(*active);
            }
        }
        result
    }

    pub(super) fn notify_window_focus(&mut self, active: bool) {
        self.keys_pressed.clear();
        #[cfg(feature = "game_client")]
        self.game_client.reset_keyboard_keys();
        if active != self.subsystem_app_active {
            self.subsystem_app_active = active;
            let _ = self.subsystem_manager.notify_focus_change(active);
        }
        if active != self.subsystem_audio_has_focus {
            self.subsystem_audio_has_focus = active;
            let audio = gamelogic::helpers::TheAudio::of(&self.game_logic.world_services);
            let _ = self.subsystem_manager.notify_audio_focus_change(active, &audio);
        }
        // The original input-focus callback resets keys on both gain and loss.
        let _ = self.subsystem_manager.reset_input_system();
    }

    /// Check if quit has been requested through platform message handling
    pub fn is_quit_requested(&self) -> bool {
        self.message_processor.is_quit_requested()
    }

    /// Set fullscreen mode and notify platform handler
    pub fn set_fullscreen(&mut self, fullscreen: bool) -> Result<()> {
        info!("🖥️ Setting fullscreen mode: {}", fullscreen);

        // Update the message processor's fullscreen state
        self.message_processor.set_fullscreen(fullscreen);

        if fullscreen {
            info!("Switching to fullscreen mode");
            self.window
                .set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
        } else {
            info!("Switching to windowed mode");
            self.window.set_fullscreen(None);
        }

        self.is_windowed = !fullscreen;

        Ok(())
    }

    /// Get current application focus state
    pub fn is_application_active(&self) -> bool {
        self.message_processor.is_active()
    }

    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    fn enable_browser_audio_from_input(&mut self, event: &WindowEvent) {
        use game_engine::common::audio::game_audio::BrowserAudioContent;
        use game_engine::common::language::{LanguageId, get_current_language};

        if !matches!(
            event,
            WindowEvent::MouseInput { state: ElementState::Pressed, .. }
                | WindowEvent::KeyboardInput {
                    event: KeyEvent { state: ElementState::Pressed, repeat: false, .. },
                    ..
                }
                | WindowEvent::Touch(winit::event::Touch {
                    phase: winit::event::TouchPhase::Ended,
                    ..
                })
        ) {
            return;
        }
        // Winit also delivers modifier and synthetic key events. Opening a
        // CPAL stream on those paths can retain a suspended AudioContext.
        if !web_sys::window().is_some_and(|window| window.navigator().user_activation().is_active()) {
            return;
        }
        let Some(audio) = self.subsystem_manager
            .get::<crate::subsystem_manager::AudioManagerSubsystem>()
            .and_then(|audio| audio.receiving_audio_device())
        else {
            return;
        };
        let Ok(mut audio) = audio.lock() else {
            return;
        };
        match audio.enable_browser_output(|| {
            let language = match get_current_language() {
                LanguageId::Us | LanguageId::Uk | LanguageId::Unknown => "English",
                other => other.to_name(),
            };
            let mounts = &self.game_logic.world_services.common().application.file_system;
            BrowserAudioContent::from_mounted_files(language.to_string(), std::sync::Arc::clone(mounts))
        }) {
            Ok(true) => log::info!("Browser audio output opened after user input"),
            Ok(false) => {}
            Err(error) => log::warn!("{error}"),
        }
    }

    pub fn input(&mut self, event: &WindowEvent) -> Result<bool, String> {
        #[cfg(gpui_menu_native)]
        if self.gpui_menu.as_ref().is_some_and(|menu| menu.owns_input())
            && matches!(
                event,
                WindowEvent::KeyboardInput { .. }
                    | WindowEvent::ModifiersChanged(_)
                    | WindowEvent::CursorMoved { .. }
                    | WindowEvent::CursorEntered { .. }
                    | WindowEvent::CursorLeft { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::Ime(_)
                    | WindowEvent::Touch(_)
            )
        {
            return Ok(true);
        }
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        self.enable_browser_audio_from_input(event);

        Ok(match event {
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: key,
                        physical_key,
                        state,
                        repeat,
                        ..
                    },
                ..
            } => {
                self.handle_keyboard_input(
                    key,
                    physical_key,
                    matches!(state, ElementState::Pressed),
                    *repeat,
                )?;
                true
            }
            WindowEvent::MouseInput { state, button, .. } => {
                // OS window event — the only origin that may latch physical
                // playability evidence. Injected control-file clicks use
                // MouseInputOrigin::Injected and must not set those flags.
                let pressed = matches!(state, ElementState::Pressed);
                log::info!(
                    "Physical MouseInput button={button:?} pressed={pressed} cursor=({}, {})",
                    self.mouse_position.0 as i32,
                    self.mouse_position.1 as i32
                );
                self.handle_mouse_button_input(*button, pressed, MouseInputOrigin::Physical)?;
                true
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.apply_cursor_position(position.x as f32, position.y as f32)?;
                true
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.handle_mouse_wheel_input(delta)?;
                true
            }
            _ => false,
        })
    }

    pub(super) fn handle_mouse_wheel_input(
        &mut self,
        delta: &winit::event::MouseScrollDelta,
    ) -> Result<(), String> {
        let x = self.mouse_position.0 as i32;
        let y = self.mouse_position.1 as i32;
        let wnd_used = self.dispatch_os_mouse_wheel(delta, x, y)?;
        // C++ WindowXlat.cpp:254-274: windows first, then DISABLE_INPUT eats zoom.
        if matches!(self.current_state, GameState::InGame | GameState::Paused)
            && !wnd_used
            && self.lookat_input_enabled()
        {
            self.handle_mouse_wheel(delta);
        }
        Ok(())
    }

    pub(super) fn handle_keyboard_input(
        &mut self,
        key: &Key,
        physical_key: &winit::keyboard::PhysicalKey,
        pressed: bool,
        os_repeat: bool,
    ) -> Result<(), String> {
        if pressed && matches!(key, Key::Named(NamedKey::Escape))
            && self.look_at_modes.formation_drag.is_some()
        {
            self.stop_rmb_lookat_scroll();
            self.rmb_scroll_started_physically = false;
            return Ok(());
        }
        let state = if pressed {
            ElementState::Pressed
        } else {
            ElementState::Released
        };
        #[cfg(feature = "game_client")]
        {
            self.inject_game_client_key(physical_key, pressed);
        }
        #[cfg(feature = "game_client")]
        if pressed && self.current_state == GameState::Menu && !self.runtime_host_headless {
            // C++ MainMenuInput GWM_CHAR first-run reveal on first real key.
            let _ = self.with_receiving_menu_effects(|effects| {
                game_client::gui::reveal_main_menu_first_input_like_cpp(effects)
            });
        }
        let wnd_used = self.dispatch_os_key_to_window_manager(physical_key, pressed)?;
                #[cfg(feature = "game_client")]
                let escape_toggles_live_quit_menu = pressed
                    && matches!(
                        physical_key,
                        winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape)
                    )
                    && self.game_client.quit_menu_visible();
                #[cfg(not(feature = "game_client"))]
                let escape_toggles_live_quit_menu = false;
                let route_keyboard_to_legacy_ui = !wnd_used
                    && matches!(
                        self.current_state,
                        GameState::InGame | GameState::Paused | GameState::Menu
                    );
                let chat_open = self.chat_panel.is_open();
                let input_enabled = self.lookat_input_enabled();
                match state {
                    ElementState::Pressed => {
                        self.keys_pressed.insert(key.clone());
                        self.look_at_modes.lookat_note_raw_key_activity();
                        let mut construction_consumed = false;
                        if route_keyboard_to_legacy_ui {
                            if let Some(ui_key) = Self::to_ui_key_code(key) {
                                if !os_repeat {
                                    // The UI manager owns the sole gameplay HUD. Keep the
                                    // legacy global/screen key route, but let WindowXlat's
                                    // chat editor or disabled input suppress HUD hotkeys.
                                    #[cfg(feature = "game_client")]
                                    {
                                        construction_consumed = self
                                            .with_receiving_menu_effects_and_ui(
                                                |ui_manager, terrain_lod, effects| {
                                                    route_host_ui_key_with_terrain_lod(
                                                        ui_manager,
                                                        ui_key,
                                                        chat_open,
                                                        input_enabled,
                                                        Some(terrain_lod),
                                                        Some(effects),
                                                    )
                                                },
                                            )?;
                                    }
                                    #[cfg(not(feature = "game_client"))]
                                    {
                                        let mut terrain_lod = |_reduction| {};
                                        construction_consumed = route_host_ui_key_with_terrain_lod(
                                            &mut self.ui_manager,
                                            ui_key,
                                            chat_open,
                                            input_enabled,
                                            Some(&mut terrain_lod),
                                            None,
                                        );
                                    }
                                }
                            }
                        }
                        match physical_key {
                            // QuitMenu.wnd deliberately uses GameWinBlockInput
                            // to wall off world input.  C++ CommandMap's global
                            // OPTIONS binding still owns Escape, including when
                            // a QuitMenu child has keyboard focus, so let only
                            // that key continue to the hotkey router.
                            _ if wnd_used && !escape_toggles_live_quit_menu => {
                                // C++ WindowXlat consumed the key (shell or focused gadget).
                            }
                            _ if construction_consumed => {
                                // Construction cameo / Escape placement cancel residual.
                            }
                            _ => {
                                // Retail numpad camera residual (physical hold keys).
                                // After wnd_used: C++ RAW keys die in WindowTranslator
                                // (chat/quit-menu focus). DISABLE_INPUT also eats them
                                // (CommandXlat.cpp:2322-2326).
                                // Numpad5 CAMERA_RESET is CommandMap KEY_KP5 (0x65) via
                                // handle_mapped_key_press so remaps onto KP5 dispatch.
                                if input_enabled {
                                    match physical_key {
                                        winit::keyboard::PhysicalKey::Code(
                                            winit::keyboard::KeyCode::Numpad4,
                                        ) => {
                                            self.camera_rotate_left_held = true;
                                        }
                                        winit::keyboard::PhysicalKey::Code(
                                            winit::keyboard::KeyCode::Numpad6,
                                        ) => {
                                            self.camera_rotate_right_held = true;
                                        }
                                        winit::keyboard::PhysicalKey::Code(
                                            winit::keyboard::KeyCode::Numpad8,
                                        ) => {
                                            self.camera_zoom_in_held = true;
                                        }
                                        winit::keyboard::PhysicalKey::Code(
                                            winit::keyboard::KeyCode::Numpad2,
                                        ) => {
                                            self.camera_zoom_out_held = true;
                                        }
                                        _ => {}
                                    }
                                }
                                // CommandMap binds CREATE/SELECT/ADD/VIEW_TEAM to
                                // the physical number row (`KEY_0`..`KEY_9`).  A
                                // shifted number row key has a punctuation logical
                                // character (for example Shift+1 is `!`), so routing
                                // it through `Key::Character` loses ADD_TEAM.
                                // Keep keypad keys separate: those are camera keys,
                                // not control-group aliases in the retail map.
                                if os_repeat {
                                    self.handle_mapped_key_press(key, Some(*physical_key), true)?;
                                } else if let Some(group) =
                                    Self::control_group_from_physical_number_row(physical_key)
                                        .filter(|_| !chat_open)
                                {
                                    // C++ CommandXlat.cpp:2322-2326 DESTROY_MESSAGE
                                    // for CREATE/SELECT/ADD/VIEW_TEAM while
                                    // DISABLE_INPUT. Do not fall through.
                                    if input_enabled {
                                        self.handle_control_group_hotkey(group);
                                    }
                                } else {
                                    // F1-F8 SAVE_VIEW / VIEW_VIEW go through
                                    // CommandMap remaps in handle_mapped_key_press
                                    // (LookAtXlat.cpp:550-587). Do not steal
                                    // Ctrl+F1..F4 for debug overlays.
                                    self.handle_mapped_key_press(key, Some(*physical_key), false)?;
                                }
                            }
                        }
                    }
                    ElementState::Released => {
                        self.keys_pressed.remove(key);
                        match physical_key {
                            winit::keyboard::PhysicalKey::Code(
                                winit::keyboard::KeyCode::Numpad4,
                            ) => {
                                self.camera_rotate_left_held = false;
                            }
                            winit::keyboard::PhysicalKey::Code(
                                winit::keyboard::KeyCode::Numpad6,
                            ) => {
                                self.camera_rotate_right_held = false;
                            }
                            winit::keyboard::PhysicalKey::Code(
                                winit::keyboard::KeyCode::Numpad8,
                            ) => {
                                self.camera_zoom_in_held = false;
                            }
                            winit::keyboard::PhysicalKey::Code(
                                winit::keyboard::KeyCode::Numpad2,
                            ) => {
                                self.camera_zoom_out_held = false;
                            }
                            _ => {}
                        }
                        // C++ MetaEvent still walks KEY_UP. CommandXlat destroys
                        // END_* gameplay metas while input is disabled, but an
                        // UP-transition OPTIONS/CLEAR_GAME_DATA remap remains
                        // session-control input.
                        let shell = matches!(self.current_state, GameState::Menu);
                        let disabled_system_remap = !input_enabled
                            && self
                                .lookup_command_map_remap(key, Some(physical_key), shell, false)
                                .is_some_and(|name| {
                                    super::hotkeys::disabled_input_command_map_is_system(&name)
                                });
                        if !os_repeat
                            && (input_enabled || disabled_system_remap)
                            && matches!(
                                self.current_state,
                                GameState::InGame | GameState::Paused | GameState::Menu
                            )
                        {
                            let _ = self.try_dispatch_command_map_remap(
                                key,
                                Some(physical_key),
                                shell,
                                false,
                            )?;
                        }
                        // C++ HotKeyTranslator: RAW_KEY_UP, no Ctrl/Shift/Alt.
                        let mods_down = self.keys_pressed.contains(&Key::Named(NamedKey::Control))
                            || self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
                            || self.keys_pressed.contains(&Key::Named(NamedKey::Alt));
                        if !os_repeat
                            && !mods_down
                            && !chat_open
                            && input_enabled
                            && route_keyboard_to_legacy_ui
                            && matches!(self.current_state, GameState::InGame | GameState::Paused)
                        {
                            if let Some(ui_key) = Self::to_ui_key_code(key) {
                                self.ui_manager.handle_hud_letter_hotkey(ui_key);
                                for sound in self.ui_manager.drain_hud_gui_sounds() {
                                    self.play_receiving_ui_cue(sound, None);
                                }
                            }
                        }
                    }
                }
        Ok(())
    }

    /// Return a retail control-group slot only for the physical number row.
    ///
    /// C++ `CommandMap.ini` uses `KEY_0` through `KEY_9` for the team commands;
    /// it deliberately does not bind numpad digits to those commands.
    pub(super) fn control_group_from_physical_number_row(
        physical_key: &winit::keyboard::PhysicalKey,
    ) -> Option<u8> {
        use winit::keyboard::{KeyCode, PhysicalKey};

        match physical_key {
            PhysicalKey::Code(KeyCode::Digit0) => Some(0),
            PhysicalKey::Code(KeyCode::Digit1) => Some(1),
            PhysicalKey::Code(KeyCode::Digit2) => Some(2),
            PhysicalKey::Code(KeyCode::Digit3) => Some(3),
            PhysicalKey::Code(KeyCode::Digit4) => Some(4),
            PhysicalKey::Code(KeyCode::Digit5) => Some(5),
            PhysicalKey::Code(KeyCode::Digit6) => Some(6),
            PhysicalKey::Code(KeyCode::Digit7) => Some(7),
            PhysicalKey::Code(KeyCode::Digit8) => Some(8),
            PhysicalKey::Code(KeyCode::Digit9) => Some(9),
            _ => None,
        }
    }

    pub(super) fn apply_cursor_position(&mut self, x: f32, y: f32) -> Result<(), String> {
        let scale = self.window.scale_factor().max(0.0001) as f32;
        let logical_x = x / scale;
        let logical_y = y / scale;
        self.mouse_position = (logical_x, logical_y);
        self.mouse_cursor_seen = true;
        self.admit_delivered_camera_cursor();

        #[cfg(feature = "game_client")]
        self.inject_game_client_mouse_move(logical_x, logical_y);
        let mx = logical_x as i32;
        let my = logical_y as i32;
        let _ = self.dispatch_os_mouse_move(mx, my)?;
        self.ui_manager.handle_mouse_move(mx, my);
        if matches!(self.current_state, GameState::InGame | GameState::Paused) {
            // LookAt uses the screen pixel while panning. Picking against the
            // old view on each motion is redundant with the camera update and
            // the fresh pick at the button boundary. Keep live targeting and
            // placement previews responsive if a mode is armed during a pan.
            if !self.is_rmb_scrolling
                || self.is_mmb_rotating
                || self.is_dragging
                || self.pending_map_command.is_some()
                || self.pending_structure_placement.is_some()
            {
                self.update_mouse_world_position();
            }
            self.update_anchored_placement_from_cursor();
            self.update_area_selection_from_cursor();
            self.sync_context_mouse_cursor();
        }
        Ok(())
    }

    /// Shared mouse-button path for physical winit `MouseInput` and host inject.
    ///
    /// Both origins run real WM dispatch + under-cursor hit + (InGame) world
    /// orders. Playability evidence (`note_menu_wnd_click` /
    /// `note_skirmish_path_gadget` / `note_gameplay_order`) latches only when
    /// `origin == Physical` and the runtime is not headless. Injected
    /// `winit_menu_nav` / `winit_gameplay_order` drive the same handler so
    /// automation can click, but they do **not** prove a human mouse
    /// playthrough.
    pub(super) fn handle_mouse_button_input(
        &mut self,
        button: MouseButton,
        pressed: bool,
        origin: MouseInputOrigin,
    ) -> Result<(), String> {
        let x = self.mouse_position.0 as i32;
        let y = self.mouse_position.1 as i32;
        #[cfg(feature = "game_client")]
        {
            self.inject_game_client_mouse_button(button, pressed);
        }
        #[cfg(feature = "game_client")]
        if pressed && self.current_state == GameState::Menu && !self.runtime_host_headless {
            // C++ first-run reveal on first real mouse (CHAR path).
            let _ = self.with_receiving_menu_effects(|effects| {
                game_client::gui::reveal_main_menu_first_input_like_cpp(effects)
            });
        }
        // C++ WindowXlat.cpp:147-172 (Kris Aug-15-2003): while mouse-locked,
        // KEEP the stream message except LMB down/up when InGameUI is scrolling
        // so ControlBar still receives clicks during keyboard/RMB scroll.
        let lookat_locked = self.look_at_modes.look_at_host_mouse_locked();
        let scrolling_lmb =
            self.look_at_modes.look_at_host_is_scrolling() && matches!(button, MouseButton::Left);
        #[cfg(gpui_menu_native)]
        if button == MouseButton::Left && (!pressed || !lookat_locked)
            && self.squad_hud_press(x, y, pressed)
        {
            return Ok(());
        }
        let wnd_used_raw = if lookat_locked && !scrolling_lmb {
            false
        } else {
            self.dispatch_os_mouse_to_window_manager(button, pressed, x, y, origin)?
        };
        #[cfg(feature = "game_client")]
        let receiving_window_manager = self.game_client.window_manager_owner();
        #[cfg(feature = "game_client")]
        let live_hit_observation = game_client::gui::note_os_wnd_widget_tree_hit_for_owner(
            &receiving_window_manager,
            x,
            y,
        );
        #[cfg(not(feature = "game_client"))]
        let live_hit_observation: Option<bool> = None;
        let live_hit_available = live_hit_observation.is_some();
        let live_hit = live_hit_observation == Some(true);
        let hit_wnd_widget = live_hit;
        let in_world = matches!(self.current_state, GameState::InGame | GameState::Paused);
        // A click may arrive after the camera moved without a new CursorMoved
        // event (keyboard/edge scroll, rotation, script camera).  Refresh the
        // W3D camera ray at the command boundary so this click is interpreted
        // against the frame the player currently sees.
        if in_world {
            self.update_mouse_world_position();
        }
        // InGame: leftover shell layouts (Skirmish/MainMenu) must not steal
        // world select/order. C++ hideShell removes them; we ignore those hits.
        #[cfg(feature = "game_client")]
        let leftover_shell_hit = game_client::gui::os_wnd_widget_under_cursor_name_for_owner(
            &receiving_window_manager,
            x,
            y,
        )
        .map(|name| {
            name.is_some_and(|n| {
                n.contains("MainMenu.wnd")
                    || n.contains("SkirmishGameOptionsMenu")
                    || n.contains("CreditsMenu")
                    || n.contains("MultiplayerLoadScreen")
            })
        })
        .unwrap_or(true);
        #[cfg(not(feature = "game_client"))]
        let leftover_shell_hit = false;
        let wnd_used = if in_world {
            wnd_used_raw && (!live_hit_available || live_hit) && !leftover_shell_hit
        } else {
            wnd_used_raw
        };
        if matches!(button, MouseButton::Right) && in_world {
            log::info!(
                "RMB input pressed={pressed} wnd_used_raw={wnd_used_raw} live_hit={live_hit} wnd_used={wnd_used} pos=({x},{y})"
            );
        }

        // Shell marks every click as Used while active, so require an enabled
        // gadget hit as well before counting menu navigation.
        if pressed && matches!(button, MouseButton::Left) && self.current_state == GameState::Menu {
            // Physical OS mouse only. Injected control-file clicks must not
            // latch wnd_widget_tree_nav / playable_claim.
            let physical =
                matches!(origin, MouseInputOrigin::Physical) && !self.runtime_host_headless;
            self.interactive_playability
                .note_menu_wnd_click(physical, wnd_used, hit_wnd_widget);
            #[cfg(feature = "game_client")]
            {
                if physical && wnd_used && hit_wnd_widget {
                    if let Some(Some(name)) =
                        game_client::gui::os_wnd_widget_under_cursor_name_for_owner(
                            &receiving_window_manager,
                            x,
                            y,
                        )
                    {
                        self.interactive_playability
                            .note_skirmish_path_gadget(true, &name);
                    }
                }
            }
        }
        // One input path:
        // - Shell/modal WND: WindowManager only (do not also soft UI).
        // - InGame world: handle_left/right_click + presentation picks.
        //   GameHUD cameo fallback only when WND did not consume.
        #[cfg(feature = "game_client")]
        let shell_active = self
            .game_client
            .window_manager_owner()
            .with_shell_ref(|shell| shell.is_shell_active())
            .unwrap_or(false);
        #[cfg(not(feature = "game_client"))]
        let shell_active = self.shell_menu_active;
        let mut hud_cameo_consumed = false;
        #[cfg(not(feature = "game_client"))]
        let mut terrain_lod = |_reduction| {};
        let world_input_enabled = self.lookat_input_enabled();
        // WindowXlat still lets pause/menu windows receive clicks while input
        // is disabled, but gameplay HUD/control-bar clicks must not become
        // direct Rust UI events (C++ destroys their downstream commands in
        // CommandXlat). Keep non-HUD pause/system screens clickable.
        let legacy_ui_click_allowed = world_input_enabled
            || self.ui_manager.current_screen() != Some(Screen::GameHUD);
        if let Some(ui_button) = Self::to_ui_mouse_button(button) {
            if shell_active {
                // Exclusive WND while shell is up.
            } else if in_world && !wnd_used {
                if pressed && legacy_ui_click_allowed {
                    #[cfg(feature = "game_client")]
                    {
                        hud_cameo_consumed = self.with_receiving_menu_effects_and_ui(
                            |ui_manager, terrain_lod, effects| {
                                ui_manager.handle_mouse_click_with_terrain_lod_and_effects(
                                    x,
                                    y,
                                    ui_button,
                                    Some(terrain_lod),
                                    Some(effects),
                                )
                            },
                        )?;
                    }
                    #[cfg(not(feature = "game_client"))]
                    {
                        hud_cameo_consumed = self.ui_manager.handle_mouse_click_with_terrain_lod(
                            x,
                            y,
                            ui_button,
                            Some(&mut terrain_lod),
                        );
                    }
                }
                self.ui_manager.handle_mouse_move(x, y);
            } else if !in_world && !wnd_used {
                if pressed {
                    #[cfg(feature = "game_client")]
                    {
                        let _ = self.with_receiving_menu_effects_and_ui(
                            |ui_manager, terrain_lod, effects| {
                                ui_manager.handle_mouse_click_with_terrain_lod_and_effects(
                                    x,
                                    y,
                                    ui_button,
                                    Some(terrain_lod),
                                    Some(effects),
                                )
                            },
                        );
                    }
                    #[cfg(not(feature = "game_client"))]
                    {
                        let _ = self.ui_manager.handle_mouse_click_with_terrain_lod(
                            x,
                            y,
                            ui_button,
                            Some(&mut terrain_lod),
                        );
                    }
                }
                self.ui_manager.handle_mouse_move(x, y);
            }
        }
        // C++ GameWinBlockInput GWM_LEFT_UP: drag released on the control bar
        // is a clean cancel. Do this even when WND/cameo consume the release
        // so `is_dragging` / the yellow marquee cannot stay latched.
        // C++ WindowXlat.cpp:186-192: if placement is already anchored, force
        // KEEP the raw LMB-up so PlaceEventTranslator can still confirm.
        if in_world
            && matches!(button, MouseButton::Left)
            && !pressed
            && (wnd_used || hud_cameo_consumed)
        {
            let placement_anchored = self.pending_structure_placement.as_ref()
                .is_some_and(|pending| pending.anchor.is_some());
            if placement_anchored && self.lookat_input_enabled() {
                let physical_lmb_gesture = matches!(origin, MouseInputOrigin::Physical)
                    && self.lmb_context_started_physically;
                self.handle_left_release(origin, physical_lmb_gesture);
                self.lmb_context_started_physically = false;
            } else {
                self.cancel_area_select_from_control_bar();
            }
        }

        // Re-read after WND/HUD callbacks: a pause-owning callback may have
        // changed input enablement during this very button event.
        let world_input_enabled = self.lookat_input_enabled();
        // WindowXlat marks raw mouse input used while input is disabled, so
        // SelectionXlat/LookAtXlat never observe the release. Terminate the
        // client gesture locally without executing selection/order/camera gameplay.
        // A world pan can end over a HUD button. Unlock the camera even
        // when that button consumed the release, without issuing an order.
        let pan_ended_on_hud = button == MouseButton::Right
            && (wnd_used || hud_cameo_consumed)
            && (self.is_rmb_scrolling || self.rmb_scroll_anchor.is_some());
        if in_world && !pressed && (!world_input_enabled || pan_ended_on_hud) {
            match button {
                MouseButton::Left => {
                    if self.is_dragging
                        || self.selection_start.is_some()
                        || self.selection_start_screen.is_some()
                    {
                        self.cancel_area_select_from_control_bar();
                    }
                    self.lmb_context_started_physically = false;
                }
                MouseButton::Right => {
                    self.stop_rmb_lookat_scroll();
                    self.rmb_scroll_started_physically = false;
                }
                MouseButton::Middle => {
                    self.is_mmb_rotating = false;
                    self.mmb_anchor = None;
                }
                _ => {}
            }
        }

        if in_world && !wnd_used && !hud_cameo_consumed && world_input_enabled {
            let targeting_active =
                self.pending_map_command.is_some() || self.pending_structure_placement.is_some();
            let world_action =
                world_mouse_action(button, self.use_alternate_mouse, targeting_active);
            if matches!(button, MouseButton::Left)
                && !super::selection_hud::world_lmb_selection_allowed(
                    self.host_quit_menu_blocks_world_selection(),
                )
            {
                if !pressed {
                    self.cancel_area_select_from_control_bar();
                }
            } else {
                match (button, pressed) {
                    (MouseButton::Left, true) => {
                        self.lmb_context_started_physically =
                            matches!(origin, MouseInputOrigin::Physical);
                        self.handle_left_click();
                    }
                    (MouseButton::Left, false) => {
                        let physical_lmb_gesture = matches!(origin, MouseInputOrigin::Physical)
                            && self.lmb_context_started_physically;
                        self.handle_left_release(origin, physical_lmb_gesture);
                        self.lmb_context_started_physically = false;
                    }
                    (MouseButton::Right, true) => {
                        // C++ LookAtXlat.cpp:197-207 setScrolling(SCROLL_RMB):
                        // save cursor, InGameUI scrolling, tactical mouse lock.
                        self.note_rmb_deselect_anchor();
                        self.start_rmb_lookat_scroll();
                        self.rmb_scroll_started_physically =
                            matches!(origin, MouseInputOrigin::Physical);
                    }
                    (MouseButton::Right, false) => {
                        let physical_rmb_gesture = matches!(origin, MouseInputOrigin::Physical)
                            && self.rmb_scroll_started_physically;
                        if self.is_rmb_scrolling || self.rmb_scroll_anchor.is_some() {
                            if self.rmb_release_is_deselect_click() {
                                let had_selection =
                                    !self.ui_selected_ids(self.current_player_id).is_empty();
                                // SelectionXlat cancels an armed GUI/build
                                // mode before CommandXlat sees a right click.
                                // Keep that precedence in both mouse layouts.
                                if self.cancel_world_mouse_targeting() {
                                    log::info!("RMB cancelled an armed world target mode");
                                } else {
                                    match world_action {
                                        Some(WorldMouseAction::ContextCommand) => {
                                            // Physical + inject share this order residual.
                                            log::info!(
                                                "RMB context command: had_sel={had_selection} match={} headless={}",
                                                self.interactive_playability
                                                    .match_started_from_menu_wnd,
                                                self.runtime_host_headless
                                            );
                                            let issued = self
                                                .handle_right_click(origin, physical_rmb_gesture);
                                            self.interactive_playability.note_gameplay_order(
                                                matches!(origin, MouseInputOrigin::Physical)
                                                    && !self.runtime_host_headless,
                                                had_selection && issued,
                                            );
                                            log::info!(
                                                "RMB context command issued={issued} gameplay_order={}",
                                                self.interactive_playability.gameplay_order
                                            );
                                        }
                                        Some(WorldMouseAction::CancelOrDeselect) => {
                                            self.deselect_world_selection_from_right_click();
                                        }
                                        // LMB-only roles cannot occur for this branch.
                                        Some(WorldMouseAction::Selection)
                                        | Some(WorldMouseAction::Targeting)
                                        | None => {}
                                    }
                                }
                            } else if self.finish_formation_drag() {
                                self.interactive_playability.note_gameplay_order(
                                    physical_rmb_gesture && !self.runtime_host_headless,
                                    true,
                                );
                            }
                        }
                        self.stop_rmb_lookat_scroll();
                        self.rmb_scroll_started_physically = false;
                    }
                    (MouseButton::Middle, true) => {
                        self.begin_mmb_lookat_rotate();
                    }
                    (MouseButton::Middle, false) => {
                        self.end_mmb_lookat_rotate();
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Move the logical cursor as if a physical winit `CursorMoved` arrived.
    /// Used by windowed sit-through inject only — not by `drive_os_wnd_*`.
    ///
    /// Sets engine cursor residual + GameClient soft mouse. Does **not** send
    /// `MousePos` through `process_mouse_event` (op-drain hang class on shell).
    /// Delivered cursor camera setters still run synchronously, including equal X.
    /// Button inject still hits WM at these coordinates with full LeftDown/Up
    /// dispatch + under-cursor residual.
    pub(super) fn inject_winit_equivalent_cursor_at(&mut self, x: f32, y: f32) {
        self.mouse_position = (x, y);
        self.mouse_cursor_seen = true;
        self.admit_delivered_camera_cursor();

        #[cfg(feature = "game_client")]
        self.inject_game_client_mouse_move(x, y);
        self.ui_manager.handle_mouse_move(x as i32, y as i32);
        if matches!(self.current_state, GameState::InGame | GameState::Paused) {
            self.update_area_selection_from_cursor();
        }
    }

    /// Press/release a mouse button through the shared WM path as **injected**
    /// (control-file) input. Same dispatch as physical; does **not** latch
    /// playable_claim evidence.
    pub(super) fn inject_winit_equivalent_mouse_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
    ) {
        let _ = self.handle_mouse_button_input(button, pressed, MouseInputOrigin::Injected);
    }

    /// Resolve screen center of a live named WND gadget that is **under-cursor
    /// hit-tested** at that center (enabled, not hidden, positive size).
    ///
    /// Returns `None` when the gadget is missing, hidden, disabled, zero-sized,
    /// or `get_window_under_cursor` does not hit the named window (or a
    /// descendant). Geometry-only residual is **not** enough.

    #[cfg(feature = "game_client")]
    pub(super) fn named_gadget_center_if_hittable(&self, name: &str) -> Option<(i32, i32)> {
        use std::rc::Rc;

        self.game_client
            .window_manager_owner()
            .with_manager_ref(|manager| {
                let window = manager.find_window_by_name(name)?;
                let (hidden, enabled, sx, sy, w, h) = {
                    let guard = window.try_borrow().ok()?;
                    let (sx, sy) = guard.get_screen_position();
                    let (w, h) = guard.get_size();
                    (guard.is_hidden(), guard.is_enabled(), sx, sy, w, h)
                };
                let sized = w > 0 && h > 0;
                let x = sx + w / 2;
                let y = sy + h / 2;
                let geometric_gate = !hidden && enabled && sized;
                if !geometric_gate {
                    return None;
                }
                let hit = manager.get_window_under_cursor(x, y, false);
                // Named gadget or a descendant under its own center (C++ hit residual).
                let is_named_or_desc = hit.as_ref().is_some_and(|hit| {
                    if Rc::ptr_eq(&window, hit) {
                        true
                    } else {
                        let mut current = hit.try_borrow().ok().and_then(|g| g.get_parent());
                        let mut found = false;
                        while let Some(parent) = current {
                            if Rc::ptr_eq(&parent, &window) {
                                found = true;
                                break;
                            }
                            current = parent.try_borrow().ok().and_then(|g| g.get_parent());
                        }
                        found
                    }
                });
                if !geometric_gate || !is_named_or_desc {
                    return None;
                }
                Some((x, y))
            })
    }

    #[cfg(not(feature = "game_client"))]
    pub(super) fn named_gadget_center_if_hittable(&self, _name: &str) -> Option<(i32, i32)> {
        None
    }

    /// Left-click a live named WND gadget center through the winit-equivalent path.
    ///
    /// Returns true only when:
    /// 1. the named window is found, enabled, and under-cursor hit-tested at center, and
    /// 2. the click went through [`Self::handle_mouse_button_input`] as
    ///    [`MouseInputOrigin::Injected`] (real WM dispatch).
    ///
    /// Does **not** use `drive_os_wnd_*`, does **not** call `note_*` directly,
    /// and does **not** latch `menu_wnd_click` / playable_claim (inject ≠ physical).
    pub(super) fn inject_winit_equivalent_named_gadget_click(&mut self, name: &str) -> bool {
        let Some((x, y)) = self.named_gadget_center_if_hittable(name) else {
            return false;
        };
        self.inject_winit_equivalent_cursor_at(x as f32, y as f32);
        self.inject_winit_equivalent_mouse_button(MouseButton::Left, true);
        self.inject_winit_equivalent_mouse_button(MouseButton::Left, false);
        log::info!(
            "inject_named_gadget_click({name}): state={:?} dispatched=true (inject, not physical)",
            self.current_state
        );
        true
    }

    /// Right-click (press+release, no drag) through the **same** path as physical
    /// RMB: world branch requires `!wnd_used`, calls `handle_right_click()`, then
    /// may latch `note_gameplay_order` when selection is present and menu→match
    /// already completed.
    pub(super) fn inject_winit_equivalent_gameplay_order_click(&mut self) {
        // Ensure shell layouts are marked hidden before RMB (match start already
        // called hide, but ticks can leave residual MainMenu hit-testable).
        #[cfg(feature = "game_client")]
        {
            if let Err(error) = self.with_receiving_menu_shell(|shell, effects| {
                shell.hide_with_effects(true, effects);
                shell.set_shell_active(false);
            }) {
                log::warn!("receiving Shell hide failed: {error}");
            }
            self.shell_menu_active = false;
        }
        // Aim at a world point the shell/HUD does not own. Fullscreen residual
        // often reports Used + live hit at center; probe several view points and
        // pick the first without a live under-cursor gadget so RMB reaches
        // handle_right_click + note_gameplay_order (fifth claim flag).
        let (display_w, display_h) = super::types::logical_window_extent_for_mode(&self.window, self.runtime_host_headless);
        let w = display_w.max(2) as f32;
        let h = display_h.max(2) as f32;
        // Prefer mid-world / lower thirds (away from top menu chrome and bottom HUD).
        let candidates: [(f32, f32); 8] = [
            (0.50, 0.42),
            (0.55, 0.35),
            (0.45, 0.38),
            (0.60, 0.45),
            (0.40, 0.48),
            (0.50, 0.55),
            (0.70, 0.40),
            (0.30, 0.40),
        ];
        let mut cx = w * candidates[0].0;
        let mut cy = h * candidates[0].1;
        #[cfg(feature = "game_client")]
        let receiving_window_manager = self.game_client.window_manager_owner();
        #[cfg(feature = "game_client")]
        {
            let mut found_clear = false;
            for (fx, fy) in candidates {
                let x = w * fx;
                let y = h * fy;
                if game_client::gui::note_os_wnd_widget_tree_hit_for_owner(
                    &receiving_window_manager,
                    x as i32,
                    y as i32,
                ) == Some(false)
                {
                    cx = x;
                    cy = y;
                    found_clear = true;
                    break;
                }
            }
            if !found_clear {
                // Last resort: deep into lower-right world residual.
                cx = w * 0.72;
                cy = h * 0.58;
                log::info!(
                    "inject_gameplay_order_click: no clear gadget-free point; last-resort ({cx:.0},{cy:.0})"
                );
            } else {
                log::info!("inject_gameplay_order_click: clear world cursor=({cx:.0},{cy:.0})");
            }
        }
        #[cfg(not(feature = "game_client"))]
        {
            log::info!("inject_gameplay_order_click: cursor=({cx:.0},{cy:.0})");
        }
        self.inject_winit_equivalent_cursor_at(cx, cy);
        // If still gadget-owned after probe, force a second nudge (honest live residual).
        #[cfg(feature = "game_client")]
        {
            if game_client::gui::note_os_wnd_widget_tree_hit_for_owner(
                &receiving_window_manager,
                cx as i32,
                cy as i32,
            ) != Some(false)
            {
                cx = w * 0.78;
                cy = h * 0.62;
                log::info!("inject_gameplay_order_click: still hit, force nudge ({cx:.0},{cy:.0})");
                self.inject_winit_equivalent_cursor_at(cx, cy);
            }
        }
        self.inject_winit_equivalent_mouse_button(MouseButton::Right, true);
        self.inject_winit_equivalent_mouse_button(MouseButton::Right, false);
    }

    pub(super) fn to_ui_mouse_button(button: MouseButton) -> Option<crate::ui::MouseButton> {
        match button {
            MouseButton::Left => Some(crate::ui::MouseButton::Left),
            MouseButton::Right => Some(crate::ui::MouseButton::Right),
            MouseButton::Middle => Some(crate::ui::MouseButton::Middle),
            MouseButton::Back => Some(crate::ui::MouseButton::Other(4)),
            MouseButton::Forward => Some(crate::ui::MouseButton::Other(5)),
            MouseButton::Other(id) => Some(crate::ui::MouseButton::Other(id as u8)),
        }
    }

    pub(super) fn to_ui_key_code(key: &Key) -> Option<crate::ui::KeyCode> {
        match key {
            Key::Named(NamedKey::Escape) => Some(crate::ui::KeyCode::Escape),
            Key::Named(NamedKey::Enter) => Some(crate::ui::KeyCode::Enter),
            Key::Named(NamedKey::Space) => Some(crate::ui::KeyCode::Space),
            Key::Named(NamedKey::Tab) => Some(crate::ui::KeyCode::Tab),
            Key::Named(NamedKey::Backspace) => Some(crate::ui::KeyCode::Backspace),
            Key::Named(NamedKey::Delete) => Some(crate::ui::KeyCode::Delete),
            Key::Named(NamedKey::Home) => Some(crate::ui::KeyCode::Home),
            Key::Named(NamedKey::End) => Some(crate::ui::KeyCode::End),
            Key::Named(NamedKey::ArrowLeft) => Some(crate::ui::KeyCode::Left),
            Key::Named(NamedKey::ArrowRight) => Some(crate::ui::KeyCode::Right),
            Key::Named(NamedKey::ArrowUp) => Some(crate::ui::KeyCode::Up),
            Key::Named(NamedKey::ArrowDown) => Some(crate::ui::KeyCode::Down),
            Key::Named(NamedKey::F1) => Some(crate::ui::KeyCode::F1),
            Key::Named(NamedKey::F2) => Some(crate::ui::KeyCode::F2),
            Key::Named(NamedKey::F3) => Some(crate::ui::KeyCode::F3),
            Key::Named(NamedKey::F4) => Some(crate::ui::KeyCode::F4),
            Key::Named(NamedKey::F5) => Some(crate::ui::KeyCode::F5),
            Key::Named(NamedKey::F6) => Some(crate::ui::KeyCode::F6),
            Key::Named(NamedKey::F7) => Some(crate::ui::KeyCode::F7),
            Key::Named(NamedKey::F8) => Some(crate::ui::KeyCode::F8),
            Key::Named(NamedKey::F9) => Some(crate::ui::KeyCode::F9),
            Key::Named(NamedKey::F10) => Some(crate::ui::KeyCode::F10),
            Key::Named(NamedKey::F11) => Some(crate::ui::KeyCode::F11),
            Key::Named(NamedKey::F12) => Some(crate::ui::KeyCode::F12),
            Key::Character(ch) if ch.len() == 1 => {
                let c = ch.chars().next()?;
                match c.to_ascii_uppercase() {
                    'A' => Some(crate::ui::KeyCode::A),
                    'B' => Some(crate::ui::KeyCode::B),
                    'C' => Some(crate::ui::KeyCode::C),
                    'D' => Some(crate::ui::KeyCode::D),
                    'E' => Some(crate::ui::KeyCode::E),
                    'F' => Some(crate::ui::KeyCode::F),
                    'G' => Some(crate::ui::KeyCode::G),
                    'H' => Some(crate::ui::KeyCode::H),
                    'I' => Some(crate::ui::KeyCode::I),
                    'J' => Some(crate::ui::KeyCode::J),
                    'K' => Some(crate::ui::KeyCode::K),
                    'L' => Some(crate::ui::KeyCode::L),
                    'M' => Some(crate::ui::KeyCode::M),
                    'N' => Some(crate::ui::KeyCode::N),
                    'O' => Some(crate::ui::KeyCode::O),
                    'P' => Some(crate::ui::KeyCode::P),
                    'Q' => Some(crate::ui::KeyCode::Q),
                    'R' => Some(crate::ui::KeyCode::R),
                    'S' => Some(crate::ui::KeyCode::S),
                    'T' => Some(crate::ui::KeyCode::T),
                    'U' => Some(crate::ui::KeyCode::U),
                    'V' => Some(crate::ui::KeyCode::V),
                    'W' => Some(crate::ui::KeyCode::W),
                    'X' => Some(crate::ui::KeyCode::X),
                    'Y' => Some(crate::ui::KeyCode::Y),
                    'Z' => Some(crate::ui::KeyCode::Z),
                    '0' => Some(crate::ui::KeyCode::Key0),
                    '1' => Some(crate::ui::KeyCode::Key1),
                    '2' => Some(crate::ui::KeyCode::Key2),
                    '3' => Some(crate::ui::KeyCode::Key3),
                    '4' => Some(crate::ui::KeyCode::Key4),
                    '5' => Some(crate::ui::KeyCode::Key5),
                    '6' => Some(crate::ui::KeyCode::Key6),
                    '7' => Some(crate::ui::KeyCode::Key7),
                    '8' => Some(crate::ui::KeyCode::Key8),
                    '9' => Some(crate::ui::KeyCode::Key9),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<(), String> {
        if self.golden_logic_frozen() {
            return Ok(());
        }
        if matches!(self.current_state, GameState::Menu | GameState::Loading) {
            // C++ shell/loading progression is driven by the engine's fixed update cadence, not
            // by renderer timing. WW3D timing can remain effectively stuck during startup/menu
            // and starve shell scripts/model streaming if we trust it here.
            self.update_with_frame_clock()?;
            return Ok(());
        }
        let dt = self.apply_frame_timing(*timing);
        self.update_internal(dt)?;
        self.finish_display_after_update()?;
        Ok(())
    }

    /// Allows external orchestrators (e.g., integration diagnostics pipeline) to push
    /// the latest subsystem health snapshot for the in-game debug overlay.
    pub fn set_diagnostics_overlay(&mut self, stats: DiagnosticsOverlayStats) {
        self.diagnostics_overlay = Some(stats);
    }


    /// Clears any externally provided diagnostics snapshot, falling back to
    /// locally-derived estimates.
    pub fn clear_diagnostics_overlay(&mut self) {
        self.diagnostics_overlay = None;
    }

    /// Advance simulation using the internal fallback clock (no WW3D timing).
    pub fn update_with_frame_clock(&mut self) -> Result<(), String> {
        const SHELL_MENU_STEP: Duration = Duration::from_nanos(33_333_333);
        if self.golden_logic_frozen() {
            return Ok(());
        }

        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.menu_loading_last_tick);
        self.menu_loading_last_tick = now;
        self.menu_loading_tick_accumulator =
            (self.menu_loading_tick_accumulator + elapsed).min(Duration::from_millis(250));

        if self.menu_loading_tick_accumulator < SHELL_MENU_STEP {
            self.finish_display_after_update()?;
            return Ok(());
        }
        // C++ GameClient/TransitionHandler update once per logic frame (~30Hz).
        // A 220ms–1.4s Menu stall used to consume only one 33ms step, so
        // Difficulty FLASH never reached Easy unhide. Drain a bounded catch-up.
        let mut steps = 0u32;
        let catchup_started = Instant::now();
        while self.menu_loading_tick_accumulator >= SHELL_MENU_STEP && steps < 8 {
            if self.golden_remaining_logic_steps() == Some(0) {
                break;
            }
            // One slow shell step must not be repeated eight times in the same
            // present. That catch-up used to turn a ~100ms tick into a ~900ms
            // update and the next frame then caught up again.
            if steps > 0 && catchup_started.elapsed() > Duration::from_millis(12) {
                break;
            }
            self.menu_loading_tick_accumulator -= SHELL_MENU_STEP;
            steps += 1;
            let clock_timing = self.frame_clock.advance_fixed(SHELL_MENU_STEP);
            let timing = Self::to_engine_timing(clock_timing, Instant::now());
            let dt = self.apply_frame_timing(timing);
            self.update_internal(dt)?;
            // Each actual catch-up update completes its Client continuation
            // before the next update, preserving every scheduled logic step.
            self.finish_display_after_update()?;
        }
        Ok(())
    }

    pub fn update(&mut self, dt: f32) -> Result<(), String> {
        let delta = Duration::from_secs_f32(dt.max(0.0));
        let clock_timing = self.frame_clock.advance_fixed(delta);
        let timing = Self::to_engine_timing(clock_timing, Instant::now());
        let adjusted_dt = self.apply_frame_timing(timing);
        self.update_internal(adjusted_dt)?;
        self.finish_display_after_update()?;
        Ok(())
    }

    fn finish_display_after_update(&mut self) -> Result<(), String> {
        self.complete_native_display_step()
    }

    pub(super) fn apply_frame_timing(&mut self, timing: FrameTiming) -> f32 {
        if matches!(self.current_state, GameState::Menu | GameState::Loading) {
            // Shell/loading frame cadence is managed by update_with_frame_clock() and event-loop
            // pacing. Running gameplay script FPS spin-waits here can stall the UI thread.
            self.fps_limiter_last_tick = None;
        } else {
            self.apply_script_frame_limit();
        }
        NetworkClock::override_with_duration(timing.total_time);
        let dt = timing.delta_seconds().max(0.0);
        self.last_frame_timing = Some(timing);
        let incoming_frame = timing.frame_number as u32;
        self.frame_counter = if incoming_frame > self.frame_counter {
            incoming_frame
        } else {
            self.frame_counter.saturating_add(1)
        };
        if timing.fps > 0.0 {
            self.fps = timing.fps;
        } else if dt > 0.0 {
            self.fps = 1.0 / dt;
        }
        dt
    }

    /// Get current game state
    pub fn get_state(&self) -> GameState {
        self.current_state
    }

    /// Request state transition - will be applied at next update cycle
    /// Matches C++ GameEngine::setQuitting() pattern for deferred state changes
    pub fn request_state_change(&mut self, new_state: GameState) {
        if new_state == self.current_state || self.pending_state == Some(new_state) {
            return;
        }

        info!(
            "State transition requested: {:?} -> {:?}",
            self.current_state, new_state
        );
        self.pending_state = Some(new_state);
    }

    pub fn is_state_change_pending(&self, state: GameState) -> bool {
        self.pending_state == Some(state)
    }

    /// Process pending state transitions
    /// Called at beginning of update cycle to handle state changes
    pub(super) fn process_state_transitions(&mut self) -> Result<(), String> {
        if let Some(new_state) = self.pending_state.take() {
            self.transition_to_state(new_state)?;
        }
        Ok(())
    }

    /// Execute state transition with proper setup/cleanup
    /// Matches C++ GameEngine reset() and initialization patterns
    /// Wave 612: via `host_transition_to_state`.
    pub(super) fn transition_to_state(&mut self, new_state: GameState) -> Result<(), String> {
        // Wave 612: thin wrapper — residual via host helper.
        self.host_transition_to_state(new_state)?;
        Ok(())
    }

    /// Execute state transition with proper setup/cleanup
    /// Matches C++ GameEngine reset() and initialization patterns
    pub(super) fn host_transition_to_state(&mut self, new_state: GameState) -> Result<(), String> {
        self.host_transition_with_load_setup(new_state, |engine| {
            engine.ensure_shell_loading_overlay()?;
            engine.update_shell_loading_progress(0.0, Some("Loading assets..."))
        })
    }

    /// The receiving roster installs its loading screen after the outgoing world resets.
    pub(super) fn enter_loading_without_screen(&mut self, phase: &str) -> Result<(), String> {
        self.host_transition_with_load_setup(GameState::Loading, |engine| {
            if engine.current_state != GameState::Loading {
                engine.hide_shell_loading_overlay();
            }
            engine.update_shell_loading_progress(0.0, Some(phase))
        })
    }

    fn host_transition_with_load_setup(
        &mut self,
        new_state: GameState,
        setup_loading: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        if new_state == GameState::Exiting {
            self.abandon_startup_load_worker();
        }
        // Wave 612: host residual helper.
        let old_state = self.current_state;

        info!("State transition: {:?} -> {:?}", old_state, new_state);

        // Exit current state
        match old_state {
            GameState::Menu => {
                debug!("Exiting Menu state");
                // C++ GameLogic::startNewGame GAME_SHELL (GameLogic.cpp:2195-2203)
                // never hideShell / MainMenuShutdown. Menu→Menu after shell-map
                // apply must keep MainMenu.wnd (hq-3vo4).
                if new_state != GameState::Menu {
                    #[cfg(feature = "game_client")]
                    {
                        self.runtime_host_campaign_map_override = None;
                    }
                    self.hide_shell_menu()?;
                }
            }
            GameState::Loading => {
                debug!("Exiting Loading state");
                self.hide_shell_loading_overlay();
            }
            GameState::InGame => {
                debug!("Exiting InGame state");
                // Could pause audio, save state, etc.
            }
            GameState::Paused => {
                debug!("Exiting Paused state");
            }
            GameState::Victory | GameState::Defeat => {
                debug!("Exiting end-of-match screen state");
            }
            GameState::Exiting => {
                debug!("Already exiting");
            }
            GameState::Initializing => {}
        }

        // Enter new state
        match new_state {
            GameState::Menu => {
                info!("Entering Menu state — transition_to_state start");
                // Latch Menu *before* show_shell_menu so status/control can observe
                // Menu even if MainMenu.wnd init / map-cache work is slow. Without
                // this, a hang inside MainMenuInit leaves state stuck at Loading and
                // windowed inject never runs.
                self.current_state = GameState::Menu;
                // C++ GameText.cpp SetWindowText(ApplicationHWnd) uses the product
                // name. Boot writes "Loading {phase} (92%)" from update_startup_loading;
                // timeout Loading→Menu never reached host_finalize_startup_map_load,
                // so the load-screen title and ShellGame overlay stayed up.
                self.apply_shell_menu_window_chrome();
                // C++ shell menus keep the shell map simulation alive behind the UI.
                self.host_set_paused(false);
                self.active_menu_shell_hook = None;
                info!("Menu transition: calling hide_gameplay_layouts");
                self.hide_gameplay_layouts();
                self.ui_manager.suspend_for_shell_overlay();
                self.set_runtime_ui_state_projection(Screen::MainMenu);
                info!("Menu transition: calling prime_subsystems_before_menu_transition");
                self.prime_subsystems_before_menu_transition()?;
                if self.is_quitting() {
                    return Ok(());
                }
                self.show_shell_menu()?;
                info!("Menu transition: prime_subsystems done. transition_to_state complete.");
                self.last_slow_menu_tick_log = None;
            }
            GameState::Loading => {
                info!("Entering Loading state");
                setup_loading(self)?;
                self.ui_manager.suspend_for_shell_overlay();
                self.set_runtime_ui_state_projection(Screen::Loading);
                self.last_slow_menu_tick_log = None;
            }
            GameState::InGame => {
                info!("Entering InGame state");
                self.ingame_entered_at = Some(Instant::now());
                self.host_set_paused(false);
                #[cfg(feature = "game_client")]
                {
                    if let Err(error) = self.with_receiving_menu_shell(|shell, effects| {
                        shell.hide_with_effects(true, effects);
                        shell.set_shell_active(false);
                    }) {
                        log::warn!("receiving Shell hide failed: {error}");
                    }
                    self.game_client
                        .window_manager_owner()
                        .with_manager(|manager| {
                            for name in [
                                "SkirmishGameOptionsMenu.wnd:SkirmishGameOptionsMenuParent",
                                "MainMenu.wnd:MainMenuParent",
                            ] {
                                if let Some(window) = manager.find_window_by_name(name) {
                                    let _ = manager.hide_window(&window, true);
                                }
                            }
                        });
                    self.shell_menu_active = false;
                }
                self.ensure_gameplay_layouts();
                self.ui_manager
                    .transition_to_screen(crate::ui::Screen::GameHUD);
                self.set_runtime_ui_state_projection(Screen::GameHUD);
                self.runtime_host_ui_screen_override = None;
            }
            GameState::Paused => {
                info!("Entering Paused state");
                // Freeze game logic, show pause menu
                self.host_set_paused(true);
                self.ui_manager
                    .transition_to_screen(crate::ui::Screen::PauseMenu);
                self.set_runtime_ui_state_projection(Screen::PauseMenu);
            }
            GameState::Exiting => {
                info!("Entering Exiting state - beginning shutdown");
            }
            GameState::Victory => {
                info!("Entering Victory state - match won");
                self.host_set_paused(true);
                if self.ui_manager.current_screen() != Some(crate::ui::Screen::Victory) {
                    self.ui_manager
                        .show_match_result(true, self.current_player_id);
                }
                self.set_runtime_ui_state_projection(Screen::Victory);
            }
            GameState::Defeat => {
                info!("Entering Defeat state - match lost");
                self.host_set_paused(true);
                if self.ui_manager.current_screen() != Some(crate::ui::Screen::Victory) {
                    self.ui_manager
                        .show_match_result(false, self.current_player_id);
                }
                self.set_runtime_ui_state_projection(Screen::Victory);
            }
            GameState::Initializing => {
                info!("Entering Initializing state");
            }
        }

        self.current_state = new_state;
        if matches!(new_state, GameState::Menu | GameState::Loading) {
            self.menu_loading_tick_accumulator = Duration::ZERO;
            self.menu_loading_last_tick = Instant::now();
        }
        if new_state == GameState::Menu {
            self.menu_enter_frame = Some(self.current_startup_logic_frame());
            self.last_shell_prewarm_log = None;
            self.shell_prewarm_completion_logged = false;
        } else {
            self.menu_enter_frame = None;
            self.shell_ui_enqueued_frame = None;
            self.active_menu_shell_hook = None;
            self.last_shell_prewarm_log = None;
            self.shell_prewarm_completion_logged = false;
        }
        Ok(())
    }

    /// Check if engine should quit
    /// Matches C++ GameEngine::isQuitting()
    pub fn is_quitting(&self) -> bool {
        self.current_state == GameState::Exiting
    }

    pub(super) fn network_frame_data_ready_gate(
        &mut self,
        multiplayer_session_active: bool,
    ) -> Option<bool> {
        if !multiplayer_session_active {
            // C++ startup leaves `TheNetwork` unset until a live multiplayer session exists.
            return None;
        }

        let has_network_backend = crate::network::has_active_network_interface();
        if !has_network_backend {
            return None;
        }

        let frame_ready = crate::network::active_session_frame_data_ready().unwrap_or(true);

        let manager = &mut self.subsystem_manager;
        if manager.get::<NetworkSubsystem>().is_none() {
            let mut network = NetworkSubsystem::new();
            if let Err(err) = <NetworkSubsystem as SubsystemInterface>::init(&mut network) {
                warn!(
                    "Failed to lazily initialize the network subsystem during multiplayer gating: {}",
                    err
                );
                return Some(false);
            }
            let _ = manager.add_subsystem(network);
        }

        if let Some(network) = manager.get_mut::<NetworkSubsystem>() {
            network.set_session_state(true, frame_ready);
            Some(network.is_frame_data_ready())
        } else {
            Some(frame_ready)
        }
    }

    pub(super) fn should_update_game_logic_frame(
        game_paused: bool,
        network_frame_data_ready: Option<bool>,
    ) -> bool {
        match network_frame_data_ready {
            Some(frame_ready) => frame_ready,
            None => !game_paused,
        }
    }

    pub(super) fn update_runtime_subsystems(&mut self, dt: f32) -> Result<(), String> {
        #[cfg(feature = "game_client")]
        {
            let timing = self.last_frame_timing;
            let mut resume = None;
            loop {
                let facts = self.receiving_menu_world_facts();
                let (progress, steps, rank_action) =
                    self.with_receiving_client_translation(|client, phases, manager| {
                        manager.update_all_receiving_client(
                            dt,
                            timing.as_ref(),
                            client,
                            facts,
                            resume.take(),
                            phases,
                        )
                    })?;
                if let Some(action) = rank_action {
                    self.apply_receiving_rank_science_action(action)?;
                }
                match progress {
                    Ok(crate::subsystem_manager::ReceivingClientUpdateProgress::HostBoundary(
                        cursor,
                    )) => {
                        for step in steps {
                            step.complete(self)?;
                        }
                        let reset = self.complete_receiving_menu_host_requests()?;
                        if self.is_quitting() {
                            break;
                        }
                        resume = Some(if reset {
                            cursor.after_world_reset()
                        } else {
                            cursor
                        });
                    }
                    Ok(crate::subsystem_manager::ReceivingClientUpdateProgress::Complete(
                        messages,
                    )) => {
                        self.game_logic.replay_pending.receive_client_messages(messages);
                        for step in steps {
                            step.complete(self)?;
                        }
                        break;
                    }
                    Err(error) => return Err(error.to_string()),
                }
            }
        }
        #[cfg(not(feature = "game_client"))]
        {
            if let Some(timing) = self.last_frame_timing {
                if let Err(error) = self
                    .subsystem_manager
                    .update_all_with_timing(&timing, &mut self.game_logic.session_view.audio_random)
                {
                    error!("Error updating subsystems: {error}");
                }
            } else if let Err(error) = self
                .subsystem_manager
                .update_all(dt, &mut self.game_logic.session_view.audio_random)
            {
                error!("Error updating subsystems: {error}");
            }
        }
        Ok(())
    }

    pub(super) fn prime_subsystems_before_menu_transition(&mut self) -> Result<(), String> {
        let started = Instant::now();
        let mut max_step = Duration::ZERO;
        let mut steps = 0usize;

        // Particle-slot init can fail during boot; Menu message translation still
        // requires a receiving InGameUI. Install a default shell UI if missing.
        #[cfg(feature = "game_client")]
        if self.game_client.in_game_ui_subsystem().is_none() {
            self.game_client.set_in_game_ui_subsystem(
                game_client::core::subsystems::InGameUISubsystem::default(),
            );
        }

        // Keep warmup bounded. This should absorb one-time startup work, not become a new stall.
        while steps < 2 && started.elapsed() < Duration::from_millis(900) {
            let step_started = Instant::now();
            self.update_runtime_subsystems(0.0)?;
            let elapsed = step_started.elapsed();
            max_step = max_step.max(elapsed);
            steps += 1;

            if elapsed < Duration::from_millis(50) {
                break;
            }
        }

        info!(
            "Shell subsystem warmup before menu: steps={} elapsed={:?} max_step={:?}",
            steps,
            started.elapsed(),
            max_step
        );
        Ok(())
    }

    pub(super) fn update_internal(&mut self, dt: f32) -> Result<(), String> {
        self.runtime_host_update_timings = (self.runtime_host_active && !self.runtime_host_headless)
            .then(super::runtime::RuntimeUpdateTimings::default);
        // Process any pending state transitions first
        self.process_state_transitions()?;

        // Early exit if we're shutting down
        if self.is_quitting() {
            return Ok(());
        }

        let dt = dt.max(0.0);
        // Wave 251: prefer presentation visual speed residual when a frame is installed.
        let visual_speed = self.presentation_or_boot_visual_speed();
        let visual_dt = dt * visual_speed.max(0.0);

        #[cfg(gpui_menu_native)]
        {
            self.tick_native_credits()?;
            self.tick_native_score()?;
            if self.current_state == GameState::Menu && self.gpui_menu.is_some() {
                self.tick_lan()?;
            }
        }

        // Diagnostic: log first few Menu update_internal calls
        if matches!(self.current_state, GameState::Menu) && self.menu_world_frames_rendered < 5 {
            debug!(
                "update_internal: Menu state, about to call update_runtime_subsystems (menu_frame={})",
                self.menu_world_frames_rendered
            );
        }
        // C++ parity: radar/audio/client/message/network/cd updates happen each frame.
        self.update_runtime_subsystems(dt)?;
        if self.is_quitting() {
            return Ok(());
        }
        // A Control Bar click belongs to the world visible when the click was
        // made.  Drain it before a same-frame PopupSaveLoad request can swap
        // the authoritative world underneath it.
        #[cfg(feature = "game_client")]
        self.host_tick_control_bar_bridge();
        // OptionsMenu owns its retail checkbox WND; Main owns the live camera
        // input path. Drain preference updates after the callback unwinds and
        // before state-specific camera work observes them.
        #[cfg(feature = "game_client")]
        self.host_tick_options_bridge();
        // `ControlBar.wnd:LeftHUD` is also part of the retail Control Bar.
        // Its WND callback queues typed geometry/provenance, while Main owns
        // the WGPU minimap/FOW conversion and the authoritative world order.
        #[cfg(feature = "game_client")]
        self.host_tick_minimap_bridge();
        // PopupSaveLoad owns the retail WND sequence, but Main owns the only
        // Rust snapshot world.  Drain requests after input/UI callbacks have
        // unwound, before the frame's state-specific work observes a load.
        #[cfg(feature = "game_client")]
        self.host_tick_popup_save_load_bridge();
        // C++ `ToggleQuitMenu` owns the visible WND, while Main owns the only
        // offline simulation.  Reconcile after popup callbacks have unwound so
        // a real QuitMenu ButtonReturn/Exit/Restart cannot leave host time
        // paused (or running) independently of the rendered WND.
        #[cfg(feature = "game_client")]
        self.host_tick_quit_menu_bridge()?;
        // C++ ScriptEngine.cpp:5514-5518 appends MSG_CLEAR_GAME_DATA when the
        // end-game timer expires. QuitMenu Exit uses the same message. Consume
        // it here so scripted VICTORY/DEFEAT actually ends the live match even
        // when QuitMenu is not the poster.
        self.host_consume_leftover_dispatch_messages();
        if self.host_consume_clear_game_data()? {
            return Ok(());
        }
        if self.current_state == GameState::InGame && self.game_logic.game_mode() == GameMode::None
        {
            // C++ GameLogic::update does not run a GAME_NONE world. A failed
            // synchronous replay header can leave the native shell/score layout
            // visible while the host was previously InGame. Keep the client
            // phase alive without a second reset or fabricated world.
            if let Err(error) = self.host_tick_menu_client_residuals(visual_dt, dt) {
                error!("Native shell simulation failed: {error}");
                return Err(error);
            }
            return Ok(());
        }
        if matches!(self.current_state, GameState::Menu) && self.menu_world_frames_rendered < 5 {
            debug!(
                "update_internal: Menu state, update_runtime_subsystems done, entering state match"
            );
        }
        // State-based update logic - matches C++ GameEngine::update() conditional updates
        match self.current_state {
            GameState::Menu => {
                // First-run C++ hides the dropdown until CHAR/mouse. If the
                // player is staring at terrain with no chrome, reveal after
                // ~1.5s so Single Player / Skirmish become visible.
                #[cfg(feature = "game_client")]
                if self.menu_world_frames_rendered == 45 {
                    let _ = self.with_receiving_menu_effects(|effects| {
                        game_client::gui::reveal_main_menu_first_input_like_cpp(effects)
                    });
                }
                // Wave 605: Menu client residual via host helper.
                match self.host_tick_menu_client_residuals(visual_dt, dt) {
                    Ok(true) => return Ok(()),
                    Ok(false) => {}
                    Err(error) => {
                        error!("Native shell simulation failed: {error}");
                        return Err(error);
                    }
                }
                return Ok(());
            }
            GameState::Loading => {
                #[cfg(all(feature = "network", feature = "game_client"))]
                if let Some(session) = self.live_multiplayer.as_mut()
                    && session.is_waiting_for_players()
                {
                    return match session.poll_loading() {
                        Ok(false) => Ok(()),
                        Ok(true) => self.transition_to_state(GameState::InGame),
                        Err(error) => self.abort_lan_start(error),
                    };
                }
                // Wave 604: loading client residual via host helper.
                if let Err(err) = self.host_tick_loading_client_residuals() {
                    error!("Startup loading failed: {}", err);
                    return Err(err.to_string());
                }
                return Ok(());
            }
            GameState::Paused => {
                // Wave 603: paused client residual via host helper.
                self.host_tick_paused_client_residuals(visual_dt, dt);
                return Ok(());
            }
            GameState::InGame => {
                // Full update - continue below
            }
            GameState::Exiting => {
                // Exiting: no updates needed
                return Ok(());
            }
            GameState::Victory | GameState::Defeat => {
                // Wave 603: endgame client residual via host helper.
                self.host_tick_endgame_client_residuals(visual_dt, dt);
                return Ok(());
            }
            GameState::Initializing => {
                return Ok(());
            }
        }

        // Full update cycle for InGame state (matches C++ GameEngine::update())
        if self.live_multiplayer.is_some() {
            let mut incoming_chat = Vec::new();
            let mut executed_frame = None;
            let mut out_of_sync_now = false;
            let mut local_slot = 0u8;
            if let Some(session) = self.live_multiplayer.as_mut() {
                if let Err(err) = session.poll() {
                    warn!("Live multiplayer poll error: {err}");
                }
                local_slot = session.local_player_id();
                incoming_chat = session.drain_incoming_chat();
                executed_frame = session.pop_executed_frame();
                out_of_sync_now = session.is_out_of_sync();
            }
            for line in incoming_chat {
                let sender_name = self
                    .game_logic
                    .get_player(u32::from(line.sender_id))
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| format!("Player {}", line.sender_id));
                // C++ ConnectionManager.cpp:599-612: DisconnectChat routes to
                // TheDisconnectMenu->showChat, never to the in-game chat panel.
                if line.is_disconnect {
                    let formatted = format!("[{sender_name}] {}", line.message);
                    #[cfg(feature = "game_client")]
                    self.game_client.show_disconnect_chat(&formatted);
                    #[cfg(not(feature = "game_client"))]
                    let _ = formatted;
                    continue;
                }
                // C++ ConnectionManager.cpp:639-652: enforce target_mask,
                // observer visibility, and mute flags before displaying chat.
                #[cfg(feature = "game_client")]
                let (local_is_observer, sender_is_observer, sender_is_muted) = {
                    let lan = self.game_client.lan_setup();
                    let guard = lan.lock().unwrap_or_else(|e| e.into_inner());
                    let info = guard.game_info();
                    let local_obs = info
                        .get_slot(usize::from(local_slot))
                        .is_some_and(|s| s.is_observer());
                    let sender_slot = info.get_slot(usize::from(line.sender_id));
                    let sender_obs = sender_slot.is_some_and(|s| s.is_observer());
                    let sender_muted = sender_slot.is_some_and(|s| s.is_muted());
                    (local_obs, sender_obs, sender_muted)
                };
                #[cfg(not(feature = "game_client"))]
                let (local_is_observer, sender_is_observer, sender_is_muted) = (false, false, false);
                if !crate::live_multiplayer::should_display_incoming_chat(
                    local_slot,
                    local_is_observer,
                    sender_is_observer,
                    sender_is_muted,
                    line.target_mask,
                ) {
                    continue;
                }
                let target = if line.target_mask == 0xFF {
                    crate::ui::ChatTarget::All
                } else {
                    crate::ui::ChatTarget::Allies
                };
                self.chat_panel
                    .add_player_message(&sender_name, &line.message, target);
                self.host_push_info_message(&format!("{sender_name}: {}", line.message));
            }
            if out_of_sync_now {
                error!("Multiplayer session detected CRC out-of-sync!");
                self.host_push_info_message("GAME HAS DETECTED A MISMATCH (OUT OF SYNC)");
            }
            if let Some(exec_frame) = executed_frame {
                // Inject synchronized peer commands directly into GameLogic's
                // command queue (bypassing host_queue_command so they are not
                // re-broadcast over UDP).
                for command in exec_frame.commands {
                    let _ = self.game_logic.apply_command_pipeline_op(
                        crate::game_logic::CommandPipelineOp::Queue { command },
                    );
                }
                for slot in exec_frame.destroy_players {
                    let _ = self.game_logic.apply_command_pipeline_op(
                        crate::game_logic::CommandPipelineOp::Queue {
                            command: crate::command_system::GameCommand {
                                command_type: crate::command_system::CommandType::SelfDestruct {
                                    transfer_to_ally: false,
                                },
                                player_id: u32::from(slot),
                                command_id: 0,
                                timestamp: std::time::SystemTime::UNIX_EPOCH,
                                selected_units: Vec::new(),
                                modifier_keys: crate::command_system::ModifierKeys::default(),
                            },
                        },
                    );
                }
                // Advance exactly one deterministic fixed logic frame matching
                // the executed network frame.
                let fixed_dt = game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL;
                if let Err(error) = self.host_run_ingame_logic_presentation_frame(fixed_dt) {
                    error!("Native simulation/presentation could not be published: {error}");
                    return Err(error);
                }
                let crc = self.game_logic.logic_crc();
                if let Some(session) = self.live_multiplayer.as_mut() {
                    if let Err(err) = session.submit_logic_crc_if_due(exec_frame.frame, crc) {
                        warn!("Failed to broadcast live multiplayer LogicCRC: {err}");
                    }
                    if let Err(err) = session.seal_future_frame(exec_frame.frame) {
                        warn!("Failed to seal future multiplayer frame: {err}");
                    }
                }
            }
        } else {
            // C++ parity gate:
            //   (Network == NULL && !isGamePaused()) || (Network && Network->isFrameDataReady()).
            let network_frame_data_ready =
                self.network_frame_data_ready_gate(self.host_is_in_multiplayer_game());
            if self.frame_counter.is_multiple_of(30) {
                info!(
                    "ingame_logic_gate paused={} gl_paused={} net={:?} dt={:.4} logic_frame={} pres_frame={}",
                    self.game_paused,
                    self.game_logic.is_paused(),
                    network_frame_data_ready,
                    dt,
                    // Wave 560 fail-closed: boot residual frame, no live dual-read.
                    self.presentation_or_boot_logic_frame(),
                    self.last_presentation_frame
                        .as_ref()
                        .map(|p| p.frame.0)
                        .unwrap_or(u32::MAX),
                );
            }

            // A planning pause keeps the command/UI path live, freezing only offline steps.
            #[cfg(gpui_menu_native)]
            let planning = self.live_multiplayer.is_none()
                && self.replay_seek_target.is_none()
                && self.gpui_menu.as_ref().is_some_and(|h| {
                    h.hud_enabled && (h.freeze || h.fork_prompt)
                        && (h.modern_camera || self.presentation_or_boot_in_replay_game())
                });
            #[cfg(not(gpui_menu_native))]
            let planning = false;
            if !planning && Self::should_update_game_logic_frame(self.game_paused, network_frame_data_ready) {
                self.issue_ready_orders();
                self.issue_repeat_training();
                // Wave 602: host InGame logic+shadow+presentation residual via helper.
                if let Err(error) = self.host_run_ingame_logic_presentation_frame(dt) {
                    error!("Native simulation/presentation could not be published: {error}");
                    return Err(error);
                }
            }
        }

        // A ClearGameData or NewGame command can leave gameplay mid-tick.
        // The destination screen owns input and UI from that point on.
        if matches!(self.current_state, GameState::Menu | GameState::Loading | GameState::Exiting) {
            return Ok(());
        }
        let hud_started = self.runtime_host_update_timings.is_some().then(Instant::now);
        // Wave 598: InGame HUD presentation residual via host helper.
        self.host_apply_ingame_hud_from_presentation(dt);
        // Wave 600: post-HUD camera/audio/UI/popup-music residual via host helper.
        self.host_tick_post_presentation_client_residuals(visual_dt, dt);
        // Wave 599: defeat/alliance/victory broadcast residual via host helper.
        self.host_broadcast_match_outcome_residuals();
        self.tick_autosave();
        if let Some((timings, started)) = self.runtime_host_update_timings.as_mut().zip(hud_started) {
            timings.hud_and_post_update = started.elapsed();
        }
        Ok(())
    }

    /// Wave 542: mouse command classification is presentation-only when freeze installed.
    /// Wave 609: via `host_presentation_mouse_game_logic`.
    pub(super) fn presentation_mouse_game_logic(&self) -> Option<&crate::game_logic::GameLogic> {
        // Wave 609: thin wrapper — UI/presentation residual via host helper.
        // Wave 236: None when last_presentation_frame.is_some(); boot Some(&self.game_logic).
        if self.last_presentation_frame.is_some() {
            self.host_presentation_mouse_game_logic()
        } else {
            crate::game_logic::mouse_game_logic_for_process_mouse_input(false, &self.game_logic)
                .or(Some(&self.game_logic))
        }
    }

    /// Wave 542: mouse command classification is presentation-only when freeze installed.
    pub(super) fn host_presentation_mouse_game_logic(
        &self,
    ) -> Option<&crate::game_logic::GameLogic> {
        // Wave 609/841/906: always presentation-only mouse classification.
        // No live GameLogic dual-read for cursor/command classification.
        let _ = self;
        None
    }

    /// Last immutable presentation snapshot after the most recent logic step.
    pub fn last_presentation_frame(&self) -> Option<&crate::presentation_frame::PresentationFrame> {
        self.last_presentation_frame.as_deref()
    }

    /// Last presentation-overlaid UI state (selection health / minimap identity).
    pub fn last_ui_state(&self) -> Option<&GameUIState> {
        self.last_ui_state.as_ref()
    }

    /// Production HUD consumer: apply last presentation to GameHUD without re-reading live objects.
    pub fn apply_presentation_to_hud(&mut self) -> bool {
        let Some(pres) = self.last_presentation_frame.clone() else {
            return false;
        };
        let selection = pres.selected_unit_display_infos();
        self.apply_presentation_to_huds(&pres, selection.clone());
        self.sync_eva_messages_from_logic();
        #[cfg(feature = "game_client")]
        self.host_apply_presentation_control_bar(&pres, &selection);
        true
    }

    /// ControlBar selection panel health from last presentation (headless-safe).
    #[cfg(feature = "game_client")]
    pub fn control_bar_selection_health(&self) -> Option<(f32, f32)> {
        self.control_bar.selection_panel_health()
    }

    /// After map load / load-game / skirmish StartGame: seed PresentationFrame + HUD so
    /// the first InGame frame has units/minimap/selection identity without waiting for
    /// the next dual-tick. Does not advance logic frames.
    /// Wave 590: via `host_seed_presentation_after_match_start`.
    pub(super) fn seed_presentation_after_match_start(&mut self) -> Result<(), String> {
        self.host_seed_presentation_after_match_start()
    }

    pub fn render(&mut self) -> Result<()> {
        // One render sees one frozen frame: its per-frame derivations are
        // computed once for every consumer, never across renders.
        if let Some(frame) = self.render_pipeline.presentation_frame() {
            frame.arm_render_memo();
        }
        if let Some(frame) = self.last_presentation_frame.as_deref() {
            frame.arm_render_memo();
        }
        let result = self.render_frozen_frame();
        if let Some(frame) = self.render_pipeline.presentation_frame() {
            frame.disarm_render_memo();
        }
        if let Some(frame) = self.last_presentation_frame.as_deref() {
            frame.disarm_render_memo();
        }
        result
    }

    fn render_frozen_frame(&mut self) -> Result<()> {
        self.render_pipeline.reset_surface_presented();
        let render_started = Instant::now();
        #[cfg(feature = "game_client")]
        {
            let size = self.window.inner_size();
            if size.width > 0 && size.height > 0 {
                let (logical_w, logical_h) =
                    logical_window_extent_for_mode(&self.window, self.runtime_host_headless);
                if let Some(renderer) = self.game_client.ui_renderer_mut() {
                    renderer.set_screen_size(logical_w, logical_h);
                }
                self.game_client
                    .window_manager_owner()
                    .with_manager(|manager| {
                        manager.set_screen_size(logical_w as i32, logical_h as i32);
                    });
                self.apply_pending_display_mode();
            }
        }
        self.apply_live_draw_dynamic_lod();
        struct RenderCallCountSlot(std::sync::atomic::AtomicU32);
        static RENDER_CALL_COUNT: RenderCallCountSlot =
            RenderCallCountSlot(std::sync::atomic::AtomicU32::new(0));
        let render_call = RENDER_CALL_COUNT.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if render_call < 30 || render_call.is_multiple_of(300) {
            info!(
                "render() called #{}, state={:?}",
                render_call, self.current_state
            );
        }

        if !matches!(self.current_state, GameState::Loading | GameState::Menu) {
            // Production presentation consumer: when a post-logic snapshot exists,
            // GameUIState is built from PresentationFrame only (no live object walks).
            // Wave 591: render UI presentation consumer via host helper.
            let mut ui_state = self.host_build_render_ui_state_from_presentation();
            // Wave 592: radar/script/clock/diag overlays via host helper.
            self.host_apply_render_ui_presentation_overlays(&mut ui_state);
            self.process_ui_events().map_err(anyhow::Error::msg)?;
            // Wave 593: minimap/radar/victory UI residual via host helper.
            self.host_finalize_render_ui_state(ui_state);
        }

        // Execute the main game render pipeline using the WW3D frame.
        // Wave 250: prefer presentation freeze residual when a frame is installed.
        let time_frozen = self.presentation_or_boot_time_frozen();
        // Wave 251: prefer presentation visual speed residual when a frame is installed.
        let visual_speed = self.presentation_or_boot_visual_speed();
        let render_time_delta = if time_frozen {
            0.0
        } else {
            self.render_limit.draw_delta().map(|dt| dt.as_secs_f32())
                .or_else(|| self.last_frame_timing.map(|t| t.delta_seconds()))
                .unwrap_or(0.0) * visual_speed.max(0.0)
        };
        let startup_frame = self.shell_start_frame();
        let current_startup_logic_frame = self.current_startup_logic_frame();
        let deferred_startup_model_load_budget = Self::startup_deferred_model_load_budget(
            self.current_state,
            startup_frame,
            current_startup_logic_frame,
        );
        let allow_sync_model_loads = deferred_startup_model_load_budget == 0;
        let skip_world_scene = self.should_skip_world_scene_for_shell_menu();
        #[cfg(gpui_menu_native)]
        let capture_shell_backdrop = if self.current_state == GameState::Menu
            && !skip_world_scene
            && self.render_pipeline.debug_render_item_count() != 0
        {
            self.gpui_menu
                .as_mut()
                .and_then(|menu| menu.take_shell_backdrop_capture())
        } else {
            None
        };
        #[cfg(gpui_menu_native)]
        if let Some(path) = &capture_shell_backdrop {
            self.ww3d.lock().make_screenshot(path);
        }
        let (use_shadow_decals, occluded_luminance) = if skip_world_scene {
            (false, None)
        } else {
            let settings = self
                .game_logic
                .world_services
                .common()
                .system
                .runtime_global_data
                .read();
            (
                settings.writable.use_shadow_decals,
                (settings.enable_behind_building_markers
                    && self.game_logic.show_behind_building_markers())
                    .then_some(settings.occluded_luminance_scale),
            )
        };
        #[cfg(feature = "game_client")]
        {
            let waypoints = self.game_client.in_game_ui_subsystem()
                .filter(|_| !skip_world_scene)
                .map(|ui| {
                    let in_waypoint_mode = self.sticky_waypoint_mode
                        || self.keys_pressed.contains(&Key::Named(NamedKey::Alt));
                    // Main's receiving hover catalog stores a host ObjectId.
                    let hovered = ui.get_moused_over_drawable_id();
                    let hovered = (!in_waypoint_mode && hovered != 0)
                        .then(|| self.game_client.get_drawable_for_object(hovered))
                        .flatten()
                        .map(|_| ObjectId(hovered));
                    if self.look_at_modes.formation_drag.is_some()
                        && self.rmb_deselect_down_screen.is_none()
                    {
                        self.formation_drag_preview()
                    } else if self.modern_camera_enabled() && !in_waypoint_mode {
                        self.modern_order_paths(hovered)
                    } else {
                        crate::presentation_frame::waypoint_overlay::capture(
                            &self.game_logic,
                            in_waypoint_mode,
                            hovered,
                        )
                    }
                })
                .unwrap_or_default();
            self.render_pipeline.stage_native_waypoint_overlay(
                &mut self.graphics_system,
                waypoints,
            );
        }

        #[cfg(feature = "game_client")]
        {
            if !skip_world_scene && matches!(self.current_state, GameState::Menu) {
                let prev = self.menu_world_frames_rendered;
                self.menu_world_frames_rendered += 1;
                if prev < 3 {
                    info!(
                        "Menu world render frame {}/3 (skip=false for first time)",
                        self.menu_world_frames_rendered
                    );
                }
            }
        }

        #[cfg(feature = "game_client")]
        {
            // C++ has a single render path: W3DDisplay::draw() which does 3D scene + UI + mouse.
            // We use render_pipeline.execute() below as that unified path.
            // game_client.draw_display() was a second competing render path that acquired
            // its own surface frame and called present(), stomping the render_pipeline output.
        }

        let render_pipeline_started = Instant::now();
        if render_call < 30 || (render_call < 50 && matches!(self.current_state, GameState::Menu)) {
            info!(
                "render() #{}, calling render_pipeline.execute skip_world={} state={:?}",
                render_call, skip_world_scene, self.current_state
            );
        }
        // The display owner already committed camera/view/projection before
        // native CPU Draw. GPU collection consumes those exact matrices.
        // Full presentation snapshot for render collect (transforms/model/selection/health).
        // Boot/Menu residual: if no frame yet, freeze one from host logic so execute
        // never dual-reads live GameLogic (immutable presentation boundary).
        // Wave 590: boot/render presentation seed via helper.
        self.host_ensure_presentation_frame_for_render()
            .map_err(anyhow::Error::msg)?;
        #[cfg(feature = "game_client")]
        let frozen_direct_shroud_states = self
            .last_presentation_frame
            .as_ref()
            .map(|pres| {
                pres.direct_host_drawables
                    .iter()
                    .filter(|direct| direct.resident)
                    .filter_map(|direct| {
                        // Direct visual residency is host-object lifetime,
                        // not gameplay `destroyed`/HP.  The GameClient query
                        // returns a complete runtime association key, so this
                        // immutable sidecar cannot cull a replacement that
                        // reused the same raw ObjectID.
                        direct.object.drawable_shroud.direct_game_client_status()?;
                        let state = self.game_client.presentation_direct_drawable_state(
                            self.host_direct_visual_world_epoch,
                            direct.object.id.0,
                        )?;
                        Some(
                            crate::graphics::render_pipeline::FrozenDirectDrawableShroudState {
                                host_epoch: state.binding_key.host_epoch,
                                object_id: direct.object.id,
                                drawable_id: state.binding_key.drawable_id.0,
                                binding_generation: state.binding_key.binding_generation,
                                scene_effectively_hidden: state.scene_effectively_hidden,
                                fully_obscured: state.fully_obscured,
                            },
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.render_pipeline
            .set_presentation_frame(self.last_presentation_frame.clone());
        // Use the presentation deadline between fixed ticks. Legacy hosts
        // retain the explicit -interpolate accumulator path.
        let phase = self.render_limit.alpha();
        self.render_pipeline.set_render_interpolation_enabled(
            phase.is_some() || self.render_interpolation,
        );
        // The animated shell also owns fixed ticks. Only use its scheduled
        // phase, never a stale match accumulator during a menu transition.
        let live_shell = phase.is_some()
            && self.current_state == GameState::Menu
            && self.last_presentation_frame.as_ref().is_some_and(|frame| frame.game_mode == GameMode::Shell);
        let interpolation_alpha = if (phase.is_some() || self.render_interpolation)
            && (matches!(self.current_state, GameState::InGame) || live_shell)
            && !self.game_logic.is_paused()
            && !self.presentation_or_boot_time_frozen()
            && self.fixed_logic_step.is_none()
            && self
                .golden_capture
                .as_ref()
                .is_none_or(|golden| !golden.logic_frozen())
        {
            Some(phase.unwrap_or_else(|| self.game_logic.logic_interpolation_alpha()))
        } else {
            None
        };
        self.render_pipeline
            .set_interpolation_alpha(interpolation_alpha);
        self.render_pipeline.prepare_interpolation();
        #[cfg(feature = "game_client")]
        {
            let ui = self.game_client.in_game_ui_subsystem();
            let camera = crate::graphics::radar_view::RadarCamera::capture(
                &self.game_logic.session_view,
                self.game_logic.radar().terrain_average_z(),
            );
            self.render_pipeline.set_native_radar_frame(
                crate::graphics::ui_radar::NativeRadarFrame::capture(
                    camera,
                    self.game_logic.radar(),
                    ui,
                ),
            );
        }
        #[cfg(feature = "game_client")]
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            self.render_pipeline.ensure_specialized_draw_inputs(
                frame,
                &self.game_client,
                self.host_direct_visual_world_epoch,
            );
            self.render_pipeline.capture_material_draw_inputs(
                frame,
                &self.game_client,
                self.host_direct_visual_world_epoch,
            );
        }
        #[cfg(feature = "game_client")]
        self.render_pipeline
            .set_presentation_direct_shroud_states(frozen_direct_shroud_states);
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            self.render_pipeline
                .set_skybox_enabled(pres.world_env.skybox_enabled);
            if let Some(textures) = pres.world_env.skybox_textures.clone() {
                self.render_pipeline.set_skybox_hint(textures);
            }
        }

        // RTS3DScene::Flush draws projected shadows on every rendered world,
        // including the shell map, before the gameplay selection overlay.
        #[cfg(feature = "game_client")]
        let projected_shadow_ids = {
            let assets = &self.application_assets;
            self.render_pipeline.admit_native_projected_shadows(
                &self.game_logic,
                use_shadow_decals,
                |path| {
                    assets
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .archive_file_system_mut()
                        .open_file_sync(path)
                        .ok()
                },
            )
        };
        #[cfg(not(feature = "game_client"))]
        let projected_shadow_ids = std::collections::HashSet::new();

        // Screen-space health bars and drag marquee use the frozen presentation.
        if !skip_world_scene && matches!(self.current_state, GameState::InGame | GameState::Paused)
        {
            let (display_w, display_h) = super::types::logical_window_extent_for_mode(&self.window, self.runtime_host_headless);
            let drag_rect = if self.host_is_selecting() {
                self.selection_start_screen.map(|start| {
                    crate::graphics::selection_renderer::DragSelectRect {
                        start: glam::Vec2::new(start.0.trunc(), start.1.trunc()),
                        end: glam::Vec2::new(
                            self.mouse_position.0.trunc(),
                            self.mouse_position.1.trunc(),
                        ),
                        window_width: display_w as f32,
                        window_height: display_h as f32,
                    }
                })
            } else {
                None
            };
            // C++ InGameUI::postDraw renders this only while LookAtXlat has a
            // live RMB scroll anchor. Main owns that gesture in AuthorityOnly,
            // so derive the visual residual from Main input rather than the
            // legacy GameClient singleton.
            let rmb_scroll_anchor =
                crate::cnc_game_engine::options_bridge::active_rmb_scroll_anchor_overlay(
                    self.draw_rmb_scroll_anchor && !self.modern_camera_enabled(),
                    self.is_rmb_scrolling,
                    self.rmb_scroll_anchor,
                    (display_w as f32, display_h as f32),
                );
            let ground_markers = self.collect_ground_marker_circles();
            #[cfg(feature = "game_client")]
            let hovered_drawable = self
                .game_client
                .in_game_ui_subsystem()
                .map(|ui| ui.get_moused_over_drawable_id())
                .filter(|id| *id != 0);
            #[cfg(not(feature = "game_client"))]
            let hovered_drawable = None;
            crate::graphics::selection_renderer::enqueue_selection_render(
                &mut self.render_pipeline,
                &self.game_logic.session_view.camera.view_matrix,
                &self.game_logic.session_view.camera.projection_matrix,
                drag_rect,
                rmb_scroll_anchor,
                self.last_presentation_frame.as_deref(),
                &projected_shadow_ids,
                ground_markers,
                self.show_move_lines,
                self.show_attack_lines,
                (display_w as f32, display_h as f32),
                self.game_logic.session_view.camera.camera_zoom,
                hovered_drawable,
            );
            let outline_units = self.modern_camera_enabled();
            crate::graphics::occlusion_bridge::stage_occluded_player_color_pass(
                &mut self.render_pipeline,
                self.last_presentation_frame.as_deref(),
                self.game_logic.session_view.camera.camera_position,
                occluded_luminance,
                outline_units,
            );
        }
        // C++ only refreshes Drawable::m_shroudClearFrame after the current
        // W3D view accepted a direct RenderObj and it produced real source
        // geometry. RenderPipeline exposes that frozen candidate ledger before
        // forward submission, but remains independent of GameClient/live
        // logic. Resolve its full binding keys here at the Main boundary.
        let presentation_logic_frame = self
            .last_presentation_frame
            .as_ref()
            .map_or(0, |presentation| presentation.frame.0);
        let view_matrix = self.game_logic.session_view.camera.view_matrix;
        let projection_matrix = self.game_logic.session_view.camera.projection_matrix;
        let camera_position = self.game_logic.session_view.camera.camera_position;
        #[cfg(feature = "game_client")]
        {
            self.game_logic.session_view.camera.native_filter_scroll =
                self.native_filter_render_scroll();
        }
        #[cfg(feature = "game_client")]
        let native_radius_items = {
            let live_terrain_decals = self
                .last_presentation_frame
                .as_ref()
                .map(|frame| {
                    crate::presentation_frame::live_terrain_decal_specs(
                        &frame.objects,
                        frame.local_team,
                    )
                })
                .unwrap_or_default();
            let render_pipeline = &self.render_pipeline;
            let native_specs = live_terrain_decals.into_iter().map(|spec| {
                // `-interpolate`: the decal center rides the blended pose of
                // the object it is anchored to; identity otherwise.
                let position = render_pipeline.interpolate_object_point(
                    spec.object_id,
                    glam::Vec3::from(spec.position),
                );
                game_client::radius_decal::LiveTerrainDecalSpec {
                    texture: spec.texture,
                    radius: spec.radius,
                    position: [position.x, position.y, position.z],
                    color: spec.color,
                    opacity: spec.opacity,
                }
            });
            self.game_client.collect_native_radius_render_items(native_specs)
        };
        #[cfg(feature = "game_client")]
        let reduced_surface_motion = self.modern_setting("ModernMotion", 0) != 0;
        #[cfg(feature = "game_client")]
        let projection_matrix = {
            use ww3d_renderer_3d::rendering::post_process::SceneEffects;
            #[cfg(gpui_menu_native)]
            let (detail, effects) = self.gpui_menu.as_ref().filter(|host| host.in_process_mode)
                .map_or((0, SceneEffects::default()), |host| {
                    let detail = host.play_value("SurfaceDetail");
                    (detail, SceneEffects::from_options(
                        detail == 2, host.play_value("SceneAA"),
                        host.play_value("SceneOcclusion"), host.play_value("SceneBloom"),
                    ))
                });
            #[cfg(not(gpui_menu_native))]
            let (detail, effects) = (0, SceneEffects::default());
            let view_projection = projection_matrix * view_matrix;
            // Water history samples completed ticks. Live surface pressure,
            // dust and vegetation follow the same interpolated root as the hull.
            let wakes = game_client::terrain::terrain_visual::TerrainVisualImpl::select_surface_wakes(self.last_presentation_frame.iter()
                .filter(|_| detail != 0 && !reduced_surface_motion)
                .flat_map(|frame| frame.objects.iter().map(move |o| (frame, o)))
                .filter_map(|(frame, o)| {
                    if o.destroyed || o.drawable_hidden || o.contained_by.is_some()
                        || o.effectively_stealthed || o.fow_visibility.fully_obscures_drawable()
                        || o.drawable_shroud.raw_status as u8 >= crate::presentation_frame::PresentationObjectShroudStatus::Fogged as u8
                    {
                        return None;
                    }
                    let p = o.position;
                    let clip = view_projection * p.extend(1.);
                    if clip.w <= 0. || clip.x.abs().max(clip.y.abs()) > 1.2 * clip.w {
                        return None;
                    }
                    let radius = if o.kind_of.contains(&crate::game_logic::KindOf::Aircraft)
                        && p.y > o.ground_height + 2.
                        && frame.physics_visual_facts(o.id).is_some_and(|f|
                            f.appearance == game_client::physics_visual::PhysicsVisualAppearance::Hover
                                && !f.object_disabled_held)
                    {
                        (o.selection_radius * 3.).clamp(28., 58.)
                    } else if o.kind_of.contains(&crate::game_logic::KindOf::Vehicle)
                        && o.velocity.length_squared() > 4. && !o.airborne_target
                    {
                        -16.
                    } else {
                        return None;
                    };
                    let draw = self.render_pipeline.interpolate_object_point(o.id, p);
                    Some([[p.x, p.y, p.z, radius], [draw.x, draw.y, draw.z, radius]])
                }));
            if let Some(terrain) = self.render_pipeline.native_terrain_mut() {
                terrain.set_surface_detail(detail != 0, reduced_surface_motion);
                terrain.set_ultra_surfaces(detail == 2);
                // Surface reactions must not reveal hidden units. Only submit
                // visible sources near this view and never advance their poses.
                // Shell scenery is public. Keep hidden gameplay objects out of
                // the water uniforms and cull beyond the cluster footprint.
                terrain.admit_coastal_rocks(self.last_presentation_frame.iter()
                    .filter(|frame| detail != 0 && frame.game_mode == crate::game_logic::GameMode::Shell)
                    .flat_map(|frame| frame.objects.iter())
                    .filter_map(|o| {
                        // Decorative props can have zero hit points while visible.
                        if o.drawable_hidden || !o.template_name.starts_with("RocksG") {
                            return None;
                        }
                        let p = o.position;
                        let clip = view_projection * p.extend(1.);
                        if clip.w <= 0. || clip.x.abs().max(clip.y.abs()) > 1.4 * clip.w {
                            return None;
                        }
                        // World-space footprints of the stock PRG clusters.
                        let radius = match o.template_name.as_str() {
                            "RocksG05" | "RocksG07" | "RocksG14" => 76.,
                            "RocksG02" | "RocksG17" => 43.,
                            _ => 57.,
                        };
                        Some([p.x, p.y, p.z, radius])
                    }));
                if let Some(scene) = &self.last_presentation_frame {
                    terrain.present_surface_wakes(wakes, scene.world_env.terrain_motion.frame);
                } else {
                    terrain.admit_surface_wakes([]);
                }
                self.render_pipeline.scene_projection(effects, projection_matrix)
            } else {
                self.render_pipeline.scene_projection(SceneEffects::default(), projection_matrix)
            }
        };
        #[cfg(feature = "game_client")]
        let mut prepared_particles = self.render_pipeline.capture_native_particles(
            self.game_client.particle_systems_mut(),
            view_matrix,
            projection_matrix,
            camera_position,
            render_time_delta,
        );
        #[cfg(feature = "game_client")]
        if prepared_particles.is_none()
            && self.render_pipeline.native_terrain().is_some_and(|map| map.surface_wakes()[0][3] > 0.)
        {
            let min_height = self.last_presentation_frame.as_ref()
                .and_then(|scene| scene.world_env.runtime_heightmap.as_ref())
                .map_or(0., |map| map.min_height);
            prepared_particles = crate::graphics::render_pipeline::NativeParticleFrame::for_downwash(
                view_matrix, projection_matrix, camera_position, render_time_delta, min_height,
            );
        }
        #[cfg(feature = "game_client")]
        if let Some(frame) = prepared_particles.as_mut() {
            // The renderer already uses enhanced sprites when there is no
            // GPUI preferences host. Terrain intersection follows that same
            // choice, including WND matches and reflected particles.
            #[cfg(gpui_menu_native)]
            let style = self.gpui_menu.as_ref().filter(|host| host.in_process_mode)
                .map_or(2, |host| host.play_value("ParticleEffects"));
            #[cfg(not(gpui_menu_native))]
            let style = 2;
            frame.apply_sprite_preferences(style == 0, style == 1 || reduced_surface_motion);
            if style != 0 && let Ok(terrain) = self.game_logic.world_services.terrain().read() {
                let sample = |x, y| {
                    let mut normal = Default::default();
                    let height = terrain.get_ground_height(x, y, Some(&mut normal));
                    (height, [normal.x, normal.y, normal.z])
                };
                if let Some(map) = self.render_pipeline.native_terrain() {
                    frame.apply_impact_surfaces(map);
                    if style == 2 && !reduced_surface_motion
                        && let Some(scene) = self.last_presentation_frame.as_ref()
                    {
                        let motion = scene.world_env.terrain_motion;
                        let wind = motion.breeze.map_or(glam::Vec2::ZERO, |b| {
                            let period = b.period.max(1) as u32;
                            let phase = (motion.frame % period) as f32 * std::f32::consts::TAU / period as f32;
                            glam::Vec2::from(b.direction).normalize_or_zero()
                                * (b.lean + b.intensity * phase.cos()).sin()
                        });
                        frame.apply_airflow(motion.frame, wind, map.surface_wakes(), |x, y| {
                            if terrain.is_underwater(x, y, None, None) { return None; }
                            let (height, normal) = sample(x, y);
                            (normal[2] > 0.72).then(|| (height, map.impact_surface_at(x, y)))
                        });
                    }
                }
                frame.soften_ground_contacts(sample);
            }
        }
        #[cfg(feature = "game_client")]
        let render_result = {
            let world_bounds = self.presentation_world_bounds();
            // This operation owns GameLogic for its entire render continuation.
            // The only Client callback evaluates shroud outcomes; it cannot
            // create/remove/rebind a Drawable or change this camera's slave name.
            // Capture current source/association facts, never a previous pose.
            let slave_source = self
                .game_logic
                .session_view
                .camera
                .camera_slave_mode
                .as_ref()
                .map(|mode| {
                    self.game_logic
                        .owned_named_script_object(&mode.thing_template_name, None)
                        .map(|id| {
                            self.game_logic
                                .current_native_slave_source(id, self.current_player_id)
                        })
                        .transpose()
                })
                .transpose()
                .map_err(anyhow::Error::msg)?
                .flatten();
            let slave_binding_key = slave_source.as_ref().and_then(|source| {
                self.game_client
                    .presentation_direct_drawable_state(
                        self.host_direct_visual_world_epoch,
                        source.identity.object_id(),
                    )
                    .map(|state| state.binding_key)
            });
            let filter_scroll = self.game_logic.session_view.camera.native_filter_scroll;
            let snow = self.game_client.snow_render_state();
            let receiving_power = self.receiving_power_observation();
            #[cfg(not(target_arch = "wasm32"))]
            let capture_preview = self.save_capture.prepare(
                self.host_direct_visual_world_epoch,
                self.current_state == GameState::InGame && !skip_world_scene,
                self.quit_menu_host_active,
            );
            #[cfg(not(target_arch = "wasm32"))]
            let viewport = self.render_pipeline.tactical_viewport();
            let text_scale = self.battlefield_text_scale();
            let caption_scale = match self.modern_setting("ModernCaptions", 0) {
                1 => Some(1.),
                2 => Some(1.35),
                _ => None,
            };
            let (render_pipeline, graphics_system, game_client) = (
                &mut self.render_pipeline,
                &mut self.graphics_system,
                &mut self.game_client,
            );
            let display_facts = game_client.script_display_receiver().fx().draw_facts();
            let command_hints = game_client.command_hint_snapshot();
            let client_frame = game_client.get_frame();
            let (
                render_bridge,
                mut scene_drawables,
                ui_renderer,
                window_owner,
                ime,
                receiving_ui,
                mouse,
                display_overlay,
            ) = game_client.split_render_bridge_drawables_and_ui_renderer();
            #[cfg(gpui_menu_native)]
            let menu_projected = capture_shell_backdrop.is_some()
                || self.gpui_menu.as_ref().is_some_and(|menu| menu.renders_in_process_overlay());
            let mut ui_draw = ui_renderer.map(|renderer| {
                renderer.set_construction_text_scale(text_scale);
                let draw = crate::graphics::ui_render_pass::NativeUiDraw::new(
                    renderer,
                    window_owner,
                    display_facts,
                    mouse,
                    ime,
                )
                .with_display_overlay(display_overlay, self.is_windowed, caption_scale)
                .with_command_hints(command_hints, client_frame)
                .with_receiving_power_observation(receiving_power)
                .with_receiving_ui(receiving_ui);
                #[cfg(gpui_menu_native)]
                let draw = match self.gpui_menu.as_mut() {
                    Some(host) if host.hud_enabled && !menu_projected => draw.with_gpui_surface(
                        &mut host.surface, &host.hud.delegated,
                    ),
                    _ => draw,
                };
                draw
            });
            let mut ui_overlay =
                |frame: &mut ww3d_engine::RenderFrame,
                 radar: Option<&crate::graphics::ui_radar::NativeRadarFrame>| {
                    // Record the tactical scene before the control bar or WND overlays.
                    #[cfg(not(target_arch = "wasm32"))]
                    if capture_preview {
                        let rect = viewport.attachment_rect(frame.size());
                        self.save_capture.record(frame, rect);
                    }
                    // The GPUI shell presents this scene underneath its own
                    // controls. Skip duplicate WND menu buttons when GPUI is
                    // rendering the active menu overlay (or capturing a frame).
                    #[cfg(gpui_menu_native)]
                    if menu_projected {
                        return Ok(());
                    }
                    if let Some(ui) = ui_draw.as_mut() {
                        ui.flush(frame, radar)
                    } else {
                        Ok(())
                    }
                };
            let mut receiver = super::native_frame_receiver::NativeFrameReceiver {
                audio: super::native_audio_effects::NativeAudioService::receiving(
                    &mut self.subsystem_manager,
                ),
                world: &mut self.game_logic,
                drawables: scene_drawables,
                look_at_modes: &mut self.look_at_modes,
                world_bounds,
                slave_source,
                slave_binding_key,
                host_epoch: self.host_direct_visual_world_epoch,
                local_player_id: self.current_player_id,
                assets: self.application_assets.as_ref(),
                logic_frame: presentation_logic_frame,
                use_shadow_decals,
            };
            let result = render_pipeline.execute(
                graphics_system,
                render_bridge,
                &view_matrix,
                &projection_matrix,
                camera_position,
                render_time_delta,
                allow_sync_model_loads,
                deferred_startup_model_load_budget,
                skip_world_scene,
                &mut receiver,
                native_radius_items,
                prepared_particles,
                &snow,
                filter_scroll,
                presentation_logic_frame,
                Some(&mut ui_overlay),
            );
            result
        };
        #[cfg(feature = "game_client")]
        {
            render_result?;
        }
        #[cfg(not(feature = "game_client"))]
        self.render_pipeline.execute(
            &mut self.graphics_system,
            &view_matrix,
            &projection_matrix,
            camera_position,
            render_time_delta,
            allow_sync_model_loads,
            deferred_startup_model_load_budget,
            skip_world_scene,
            None,
            None,
            None,
        )?;
        self.game_logic
            .admit_host_ghost_draws(self.render_pipeline.take_committed_host_ghost_draws());
        let render_pipeline_elapsed = render_pipeline_started.elapsed();

        let attachments_started = Instant::now();
        self.drain_renderer_attachments();
        let attachments_elapsed = attachments_started.elapsed();
        let total_elapsed = render_started.elapsed();
        if total_elapsed >= Duration::from_millis(200) {
            warn!(
                "Render breakdown: total={:?} pipeline={:?} attachments={:?} state={:?} render_items={} model_missing={} deferred_loads={}/{} startup_progress={:.0}%",
                total_elapsed,
                render_pipeline_elapsed,
                attachments_elapsed,
                self.current_state,
                self.render_pipeline.debug_render_item_count(),
                self.render_pipeline.debug_last_model_missing(),
                self.render_pipeline.debug_last_deferred_model_loads(),
                self.render_pipeline.debug_last_deferred_model_load_budget(),
                self.startup_last_reported_progress * 100.0
            );
        }
        if render_call < 30 || (render_call < 50 && matches!(self.current_state, GameState::Menu)) {
            info!(
                "render() #{} done, pipeline={:?} total={:?} state={:?}",
                render_call,
                render_pipeline_elapsed,
                render_started.elapsed(),
                self.current_state
            );
        }
        #[cfg(feature = "game_client")]
        self.game_client.decrement_cinematic_overlay_frame();
        #[cfg(feature = "game_client")]
        self.flush_display_capture();
        Ok(())
    }

    #[cfg(feature = "game_client")]
    fn apply_pending_display_mode(&mut self) {
        let Some(mode) = self.game_client.take_pending_display_mode() else {
            return;
        };
        // C++ TheDisplay width/height is the logical client size; winit maps it
        // to the physical backbuffer via scale_factor, so request LogicalSize.
        let logical = winit::dpi::LogicalSize::new(f64::from(mode.xres), f64::from(mode.yres));
        let _ = self.window.request_inner_size(logical);
        if let Err(err) = self.set_fullscreen(!mode.windowed) {
            warn!("W3DDisplay setDisplayMode fullscreen failed: {err:?}");
        }
        let scale = self.window.scale_factor().max(0.0001);
        self.resize(logical.to_physical(scale));
        // Sync the logical client size (C++ TheDisplay width/height) immediately
        // so the UI renderer and window manager track the new mode this frame.
        let size = self.window.inner_size();
        if size.width > 0 && size.height > 0 {
            let (logical_w, logical_h) =
                logical_window_extent_for_mode(&self.window, self.runtime_host_headless);
            if let Some(renderer) = self.game_client.ui_renderer_mut() {
                renderer.set_screen_size(logical_w, logical_h);
            }
            self.game_client
                .window_manager_owner()
                .with_manager(|manager| {
                    manager.set_screen_size(logical_w as i32, logical_h as i32);
                });
        }
    }

    #[cfg(feature = "game_client")]
    fn flush_display_capture(&mut self) {
        // C++ W3DDisplay::takeScreenShot writes user-data sshotNNN.bmp of the backbuffer.
        if let Some(path) = self
            .game_client
            .script_display_receiver()
            .fx_mut()
            .take_pending_screenshot()
        {
            if !self
                .game_client
                .script_display_receiver()
                .fx_mut()
                .write_backbuffer_screenshot(&path)
            {
                self.ww3d.lock().make_screenshot(&path);
            }
        }
        // C++ WW3D::Toggle_Movie_Capture("Movie", 30) dumps the presented framebuffer.
        if self
            .game_client
            .script_display_receiver()
            .fx_mut()
            .is_movie_capture_enabled()
        {
            if !self
                .game_client
                .script_display_receiver()
                .fx_mut()
                .write_backbuffer_movie_frame()
            {
                let dir = game_client::display::display_fx::movie_capture_dir();
                self.ww3d.lock().set_movie_capture_output(dir.clone(), "Movie".to_string());
                self.ww3d.lock().set_movie_capture_enabled(true);
            }
        } else {
            self.ww3d.lock().set_movie_capture_enabled(false);
        }
    }

    pub(super) fn update_minimap_viewport(&self, ui_state: &mut GameUIState) {
        // Prefer last_presentation_frame.world_bounds_vec3 via presentation_world_bounds.
        // Boot residual without a frame still uses host GameLogic bounds.
        let (world_min, world_max) = self.presentation_world_bounds();
        let world_extent_x = (world_max.x - world_min.x).max(1.0);
        let world_extent_z = (world_max.z - world_min.z).max(1.0);

        let Some(corners) = self.tactical_view_box_world_corners() else {
            return;
        };

        let mut norm = [crate::ui::UiPos2::ZERO; 4];
        let mut min_x = f32::MAX;
        let mut max_x = f32::MIN;
        let mut min_y = f32::MAX;
        let mut max_y = f32::MIN;
        for (index, world) in corners.iter().enumerate() {
            let nx = ((world.x - world_min.x) / world_extent_x).clamp(0.0, 1.0);
            let ny = ((world.z - world_min.z) / world_extent_z).clamp(0.0, 1.0);
            norm[index] = crate::ui::UiPos2::new(nx, ny);
            min_x = min_x.min(nx);
            max_x = max_x.max(nx);
            min_y = min_y.min(ny);
            max_y = max_y.max(ny);
        }

        ui_state.minimap_view_box = norm;
        ui_state.minimap_viewport = crate::ui::normalized_minimap_rect(min_x, min_y, max_x, max_y);
    }

    /// C++ `W3DRadar::reconstructViewBox` / `View::getScreenCornerWorldPointsAtZ`:
    /// unproject the tactical view's four screen corners onto the terrain plane.
    /// Order is UL, UR, LR, LL so the radar box rotates with camera yaw.
    fn tactical_view_box_world_corners(&self) -> Option<[glam::Vec3; 4]> {
        crate::graphics::radar_view::RadarCamera::capture(
            &self.game_logic.session_view,
            self.game_logic.radar().terrain_average_z(),
        )
        .corners()
    }

    /// Process UI events emitted by UIManager and apply to engine/game state.
    pub(super) fn process_ui_events(&mut self) -> Result<(), String> {
        while !self.is_quitting()
            && let Some(event) = self.ui_manager.pop_event()
        {
            if ui_event_requires_gameplay_input(&event) && !self.lookat_input_enabled() {
                debug!("discarded gameplay UI event while input is disabled");
                continue;
            }
            match event {
                UIEvent::StartGame {
                    mode,
                    faction,
                    map,
                    skirmish,
                } => {
                    self.start_game_from_ui(HostStartRequest::without_player_template(
                        mode, faction, map, skirmish,
                    ))?;
                }
                UIEvent::LoadGame(slot) => {
                    if slot == "quicksave" {
                        self.quick_load_from_hotkey("UI quick-load");
                    } else {
                        #[cfg(gpui_menu_native)]
                        if self.queue_gpui_restore(&slot, None) {
                            break;
                        }
                        let _ = self.load_game_from_ui(&slot);
                    }
                }
                UIEvent::SaveGame { slot, display_name } => {
                    if slot == "quicksave" {
                        self.quick_save_from_hotkey("UI quick-save");
                    } else {
                        let _ = self.save_game_from_ui(&slot, &display_name);
                    }
                }
                UIEvent::RestartMission => {
                    self.restart_mission_from_ui()?;
                }
                UIEvent::PlayGuiClick => {
                    #[cfg(feature = "game_client")]
                    self.with_receiving_menu_effects(|effects| {
                        effects.play_menu_audio("GUIClick");
                    })?;
                    #[cfg(not(feature = "game_client"))]
                    self.queue_receiving_audio_event(crate::game_logic::AudioEventRequest::new("GUIClick"));
                }
                UIEvent::TogglePause => {
                    self.toggle_pause()?;
                }
                UIEvent::ExitToMenu => {
                    info!("UI requested exit to menu");
                    self.return_to_main_menu_after_match()?;
                }
                UIEvent::ExitGame => {
                    info!("UI requested exit");
                    self.request_state_change(GameState::Exiting);
                }
                UIEvent::ChangeScreen(screen) => {
                    if screen == Screen::Loading
                        && matches!(self.current_state, GameState::Menu | GameState::Loading)
                    {
                        self.ensure_shell_loading_overlay()?;
                        self.update_shell_loading_progress(0.0, Some("Loading assets..."))?;
                        self.ui_manager.suspend_for_shell_overlay();
                        self.set_runtime_ui_state_projection(Screen::Loading);
                        continue;
                    }

                    if self.current_state == GameState::Menu && screen.is_shell_owned_pregame() {
                        self.route_shell_owned_screen_change(screen)?;
                        continue;
                    }

                    self.ui_manager.transition_to_screen(screen);
                    match screen {
                        Screen::MainMenu => self.set_runtime_ui_state_projection(Screen::MainMenu),
                        Screen::Loading => self.set_runtime_ui_state_projection(Screen::Loading),
                        Screen::GameHUD => self.set_runtime_ui_state_projection(Screen::GameHUD),
                        Screen::PauseMenu => {
                            self.set_runtime_ui_state_projection(Screen::PauseMenu)
                        }
                        Screen::Victory => self.set_runtime_ui_state_projection(Screen::Victory),
                        _ => {}
                    }
                }
                UIEvent::FocusCamera(world_pos) => {
                    // C++ HUD/minimap lookAt — cancel scripted rotate/path/lock.
                    self.host_player_look_at(world_pos);
                }
                UIEvent::QueueUnitProduction {
                    template_name,
                    quantity,
                } => {
                    // C++ ControlBar: Shift queues five; Ctrl queues to factory max residual.
                    let mut qty = quantity.max(1);
                    let shift = self.keys_pressed.contains(&Key::Named(NamedKey::Shift));
                    let ctrl = self.keys_pressed.contains(&Key::Named(NamedKey::Control));
                    if ctrl {
                        qty = 9; // DEFAULT_PRODUCTION_QUEUE_LIMIT residual fill
                    } else if shift {
                        qty = qty.saturating_mul(5).max(5);
                    }
                    self.queue_unit_production_from_ui(&template_name, qty);
                }
                UIEvent::CancelUnitProduction {
                    template_name,
                    production_id,
                    queue_index,
                } => {
                    self.cancel_unit_production_from_ui(&template_name, production_id, queue_index);
                }
                UIEvent::CancelUpgradeProduction {
                    upgrade_name,
                    production_id,
                    queue_index,
                } => {
                    self.cancel_upgrade_production_from_ui(
                        &upgrade_name,
                        production_id,
                        queue_index,
                    );
                }
                UIEvent::IssueCommand { command_name } => {
                    self.issue_named_command_from_ui(&command_name);
                }
                UIEvent::BeginStructurePlacement { template_name } => {
                    self.begin_structure_placement_from_ui(&template_name);
                }
                UIEvent::PlaceStructureAt {
                    template_name,
                    location,
                } => {
                    self.place_structure_from_ui(&template_name, location);
                }
                UIEvent::CancelStructurePlacement => {
                    self.cancel_structure_placement_from_ui();
                }
                UIEvent::ShowOptions => {
                    // Retail OPTIONS residual from pause menu / shell.
                    if matches!(self.current_state, GameState::InGame) {
                        self.request_state_change(GameState::Paused);
                    }
                    self.ui_manager
                        .transition_to_screen(crate::ui::Screen::Options);
                    info!("UI requested options menu residual");
                }
                UIEvent::SettingsChanged => {
                    if let Some(v) = self.ui_manager.options_bool("game.show_health_bars") {
                        self.show_health_bars = v;
                        self.game_hud_mut().set_show_selection_health(v);
                        info!("Settings: show_health_bars={v}");
                    }
                    if let Some(v) = self.ui_manager.options_bool("game.show_fps") {
                        self.show_fps = v;
                        info!("Settings: show_fps={v}");
                    }
                }
            }
        }
        Ok(())
    }

    /// C++ ControlBar production cameo → QueueUnitCreate residual.
    /// Route the frozen presentation snapshot to the sole host gameplay HUD.

    /// C++ TheEva residual → chat EVA lines when honesty counters advance.
    pub(super) fn sync_eva_messages_from_logic(&mut self) {
        // Prefer presentation-frozen EVA counters when a frame is installed
        // (no live GameLogic dual-read mid-HUD apply).
        if let Some(pres) = self.last_presentation_frame.clone() {
            self.sync_eva_messages_from_presentation(&pres);
            return;
        }
        // Wave 583: boot residual EVA counters via helper bundle.
        let (lp, funds, base, ally) = self.boot_eva_counter_bundle_from_host();
        self.sync_eva_messages_from_host_counts(lp, funds, base, ally);
    }

    pub(super) fn sync_eva_messages_from_presentation(
        &mut self,
        pres: &crate::presentation_frame::PresentationFrame,
    ) {
        // Wave 536/537: EvaAlert first (full matrix). Classic counter path runs after and
        // only fills gaps when no matching alert advanced last_* this frame (no double chat).
        self.apply_presentation_eva_alerts(pres);
        self.sync_eva_messages_from_host_counts(
            pres.eva_low_power_count,
            pres.eva_insufficient_funds_count,
            pres.eva_base_under_attack_count,
            pres.eva_ally_under_attack_count,
        );
    }

    /// Wave 536/537: map presentation `EvaAlert` names onto chat/HUD and GameClient Eva.
    ///
    /// Names arrive as `EVA_` + C++ `TheEvaMessageNames` token from `host_eva_log`.
    /// Client `EvaMessage::from_name` expects table tokens (`LOWPOWER`, …).
    /// Wave 538/539: presentation-only radar ping + GUIMessageReceived SFX.
    /// Fail-closed: does not dual-write GameLogic mid-frame.
    /// Wave 606: via `host_notify_presentation_ui_message`.
    pub(super) fn notify_presentation_ui_message(&mut self, message: &str) {
        // Wave 606: thin wrapper — presentation UI notify via host helper.
        self.host_notify_presentation_ui_message(message);
    }

    /// Wave 606: host presentation UI message residual.
    ///
    /// Wave 536/537/538/539: presentation-only radar ping + GUIMessageReceived SFX.
    /// Fail-closed: does not dual-write GameLogic mid-frame.
    pub(super) fn host_notify_presentation_ui_message(&mut self, message: &str) {
        // Wave 606: host presentation UI notify residual.
        self.game_hud_mut()
            .add_radar_message(message, None, crate::ui::RadarPingKind::Generic);
        let req =
            crate::game_logic::AudioEventRequest::new("GUIMessageReceived").with_priority(150);
        self.queue_receiving_audio_event(req);
    }

    /// Wave 566/603: boot residual radar + GUIMessageReceived via host GameLogic.
    /// Presentation freeze must use `notify_presentation_ui_message` instead
    /// (no mid-frame GameLogic dual-write).
    pub(super) fn notify_boot_ui_message(
        &mut self,
        message: &str,
        team: Option<crate::game_logic::Team>,
    ) {
        // Wave 603: thin wrapper.
        self.host_notify_boot_ui_message(message, team);
    }

    /// Wave 603: host boot UI message residual (radar queue + GUIMessageReceived).
    pub(super) fn host_notify_boot_ui_message(
        &mut self,
        message: &str,
        team: Option<crate::game_logic::Team>,
    ) {
        // Wave 603/869/900: always route through presentation UI residual
        // (HUD radar + audio subsystem) — no GameLogic dual-write.
        let _ = team;
        self.host_notify_presentation_ui_message(message);
    }

    /// Retired dual-path residual: presentation events map to AudioManager via
    /// `PresentationFrame::dispatch_audio_events_direct`. Kept for call-site
    /// source tests; no-op so engine SFX does not double-play.
    /// Retired dual-path residual: presentation events map to AudioManager via
    /// `PresentationFrame::dispatch_audio_events_direct`. No-op so engine SFX
    /// does not double-play construction/production/upgrade cues.
    pub(super) fn play_presentation_event_sfx(
        &mut self,
        _frame: &crate::presentation_frame::PresentationFrame,
    ) {
        let _ = self;
    }

    pub(super) fn apply_presentation_to_huds(
        &mut self,
        pres: &crate::presentation_frame::PresentationFrame,
        selection: Vec<crate::ui::UnitDisplayInfo>,
    ) {
        // One HUD receives each snapshot apply; events are applied once per LogicFrame.
        // Resources/minimap/selection re-sync every render; events apply once
        // per LogicFrame inside apply_events_to_game_hud (same freeze is reused).
        let world_epoch = self.host_direct_visual_world_epoch;
        self.game_hud_mut().prepare_presentation_world(world_epoch);
        pres.apply_to_game_hud_with_selection(self.game_hud_mut(), selection);
    }
}

#[cfg(test)]
mod tests {
    use super::{CnCGameEngine, WorldMouseAction, world_mouse_action};
    use winit::event::MouseButton;
    use winit::keyboard::{KeyCode, PhysicalKey};

    #[test]
    fn open_chat_escape_owns_the_key_with_or_without_pending_placement() {
        use crate::ui::KeyCode as UiKey;
        use crate::ui::{ChatPanel, Screen, UIManager};
        for placement_pending in [false, true] {
            let mut ui = UIManager::new(1024, 768);
            ui.transition_to_screen(Screen::GameHUD);
            assert!(matches!(
                ui.pop_event(),
                Some(crate::ui::UIEvent::PlayGuiClick)
            ));
            if placement_pending {
                ui.game_hud_mut()
                    .construction_panel
                    .arm_structure_placement_with_facts(
                        "AmericaBarracks".into(),
                        0.0,
                        (30.0, 30.0),
                    );
            }
            let mut chat = ChatPanel::new();
            chat.open();
            let consumed = super::route_host_ui_key(&mut ui, UiKey::Escape, chat.is_open(), true);
            // This is the actual host arbitration used before mapped key handling.
            if !consumed {
                assert!(chat.press_key(UiKey::Escape));
            }
            assert!(
                !chat.is_open(),
                "focused chat must close instead of pausing the game"
            );
            assert_eq!(ui.current_screen(), Some(Screen::GameHUD));
            assert!(
                ui.pop_event().is_none(),
                "chat Escape must not queue a pause or placement cancel"
            );
            assert_eq!(
                ui.game_hud()
                    .construction_panel
                    .pending_structure_placement()
                    .is_some(),
                placement_pending
            );
        }
    }

    #[test]
    fn closed_chat_escape_retains_cpp_disabled_input_options_exception() {
        use crate::ui::{Screen, UIManager};
        let mut ui = UIManager::new(1024, 768);
        ui.transition_to_screen(Screen::GameHUD);
        assert!(!super::route_host_ui_key(
            &mut ui,
            crate::ui::KeyCode::Escape,
            false,
            false
        ));
        assert_eq!(ui.current_screen(), Some(Screen::GameHUD));
    }

    #[test]
    fn escape_keeps_placement_cancel_and_options_back_on_their_ui_owner() {
        use crate::ui::{KeyCode as UiKey, Screen, UIEvent, UIManager};
        let mut ui = UIManager::new(1024, 768);
        ui.transition_to_screen(Screen::GameHUD);
        while ui.pop_event().is_some() {}
        ui.game_hud_mut()
            .construction_panel
            .arm_structure_placement_with_facts("AmericaBarracks".into(), 0.0, (30.0, 30.0));
        assert!(super::route_host_ui_key(
            &mut ui,
            UiKey::Escape,
            false,
            true
        ));
        assert_eq!(ui.current_screen(), Some(Screen::GameHUD));
        assert!(matches!(
            ui.pop_event(),
            Some(UIEvent::CancelStructurePlacement)
        ));
        assert!(ui.pop_event().is_none());

        for underlying in [Screen::GameHUD, Screen::PauseMenu] {
            ui.transition_to_screen(underlying);
            ui.transition_to_screen(Screen::Options);
            while ui.pop_event().is_some() {}
            assert!(super::route_host_ui_key(
                &mut ui,
                UiKey::Escape,
                false,
                true
            ));
            assert_eq!(ui.current_screen(), Some(underlying));
        }
    }

    #[test]
    fn ordinary_escape_defers_to_authoritative_options_instead_of_ui_only_pause() {
        use crate::ui::{KeyCode as UiKey, Screen, UIManager};
        for screen in [Screen::GameHUD, Screen::PauseMenu] {
            for input_enabled in [false, true] {
                let mut ui = UIManager::new(1024, 768);
                ui.transition_to_screen(screen);
                while ui.pop_event().is_some() {}
                // The real OS path calls the mapped OPTIONS handler only
                // when this arbitration declines the key. C++ QuitMenu,
                // rather than a UI-only screen change, owns offline pause.
                assert!(!super::route_host_ui_key(
                    &mut ui,
                    UiKey::Escape,
                    false,
                    input_enabled,
                ));
                assert_eq!(ui.current_screen(), Some(screen));
                assert!(ui.pop_event().is_none());
            }
        }
    }

    #[test]
    fn focus_transitions_release_camera_keys_and_modifiers_for_only_the_owner() {
        use super::{
            Event, HashSet, Key, NamedKey, WindowEvent, reset_pressed_keys_for_focus_event,
        };
        let window = winit::window::WindowId::from(1);
        let other_window = winit::window::WindowId::from(2);
        let held = HashSet::from([
            Key::Named(NamedKey::ArrowUp),
            Key::Named(NamedKey::Control),
            Key::Named(NamedKey::Shift),
            Key::Named(NamedKey::Alt),
        ]);
        for focused in [false, true] {
            let mut keys = held.clone();
            let event = Event::WindowEvent {
                window_id: window,
                event: WindowEvent::Focused(focused),
            };
            reset_pressed_keys_for_focus_event(&mut keys, &event, other_window);
            assert_eq!(keys, held);
            reset_pressed_keys_for_focus_event(&mut keys, &Event::AboutToWait, window);
            assert_eq!(keys, held);
            reset_pressed_keys_for_focus_event(&mut keys, &event, window);
            assert!(
                keys.is_empty(),
                "focus={focused} must release all held keys"
            );
        }
    }

    #[test]
    fn alternate_mouse_preserves_cpp_world_button_roles_and_lmb_targeting_priority() {
        // C++ CommandXlat/SelectionXlat: classic mode gives LMB the context
        // route and RMB cancel/deselect; Alternate Mouse restores the modern
        // LMB-select/RMB-context layout.  Place/GUI targeting remains LMB.
        assert_eq!(
            world_mouse_action(MouseButton::Left, false, false),
            Some(WorldMouseAction::ContextCommand)
        );
        assert_eq!(
            world_mouse_action(MouseButton::Right, false, false),
            Some(WorldMouseAction::CancelOrDeselect)
        );
        assert_eq!(
            world_mouse_action(MouseButton::Left, true, false),
            Some(WorldMouseAction::Selection)
        );
        assert_eq!(
            world_mouse_action(MouseButton::Right, true, false),
            Some(WorldMouseAction::ContextCommand)
        );
        assert_eq!(
            world_mouse_action(MouseButton::Left, false, true),
            Some(WorldMouseAction::Targeting)
        );
        assert_eq!(
            world_mouse_action(MouseButton::Left, true, true),
            Some(WorldMouseAction::Targeting)
        );
    }

    #[test]
    fn control_groups_use_physical_number_row_not_shifted_text_or_numpad() {
        assert_eq!(
            CnCGameEngine::control_group_from_physical_number_row(&PhysicalKey::Code(
                KeyCode::Digit0,
            )),
            Some(0)
        );
        assert_eq!(
            CnCGameEngine::control_group_from_physical_number_row(&PhysicalKey::Code(
                KeyCode::Digit1,
            )),
            Some(1)
        );
        assert_eq!(
            CnCGameEngine::control_group_from_physical_number_row(&PhysicalKey::Code(
                KeyCode::Numpad1,
            )),
            None,
            "retail CommandMap only binds KEY_1, never KEY_KP1"
        );
    }

    #[test]
    fn quit_menu_destroys_world_left_click() {
        assert!(!super::selection_hud::world_lmb_selection_allowed(true));
    }
}

#[cfg(feature = "game_client")]
impl CnCGameEngine {
    #[cfg(feature = "game_client")]
    pub(super) fn receiving_control_bar_callback_observation(
        &self,
    ) -> game_client::gui::callbacks::control_bar_observation::ControlBarCallbackObservation {
        use game_client::gui::callbacks::control_bar_observation::{
            ControlBarCallbackObservation, ControlBarMouseObservation, ControlBarPlayerObservation,
        };
        let local_player = self.game_logic.local_player_id().and_then(|id| {
            self.game_logic
                .get_players()
                .get(&id)
                .map(|player| ControlBarPlayerObservation {
                    id,
                    active: player.is_alive && !player.is_observer,
                    selection_count: self.ui_selected_ids(id).len(),
                })
        });
        let local_player_side = self.game_logic.local_player_id().and_then(|id| {
            let player = self.game_logic.get_players().get(&id)?;
            let side = match self.game_logic.player_template_identity(id) {
                Some(identity) => identity
                    .resolve_in(self.game_logic.player_template_definitions.as_ref()?)?
                    .get_side(),
                None => match player.team {
                    crate::game_logic::Team::USA => "America",
                    crate::game_logic::Team::China => "China",
                    crate::game_logic::Team::GLA => "GLA",
                    crate::game_logic::Team::Neutral => "Observer",
                },
            };
            Some(if side.is_empty() {
                "Observer".to_string()
            } else {
                side.to_string()
            })
        });
        let mouse = self
            .game_client
            .input_mouse()
            .map(|mouse| ControlBarMouseObservation {
                middle_held: mouse
                    .get_mouse_status()
                    .is_button_down(game_client::input::MouseButton::Middle),
                alternate_mouse: self.use_alternate_mouse,
            });
        ControlBarCallbackObservation {
            game_ending: self.game_logic.owned_script_game_ending(),
            multiplayer: matches!(
                self.game_logic.game_mode(),
                GameMode::Lan | GameMode::Internet | GameMode::Multiplayer
            ),
            local_player,
            local_player_side,
            mouse,
        }
    }

    pub(super) fn receiving_menu_world_facts(
        &self,
    ) -> game_client::gui::campaign_launch_host_bridge::MenuWorldFacts {
        let mode = self.game_logic.game_mode();
        game_client::gui::campaign_launch_host_bridge::MenuWorldFacts {
            script_engine_available: self.game_logic.script_interpreter().is_some(),
            chat: self.receiving_chat_world_facts(),
            client_frame: self.game_client.get_frame(),
            logic_frame: self.game_logic.get_frame(),
            game_mode: match mode {
                GameMode::SinglePlayer => gamelogic::system::game_logic::GAME_SINGLE_PLAYER,
                GameMode::Skirmish => gamelogic::system::game_logic::GAME_SKIRMISH,
                GameMode::Replay => gamelogic::system::game_logic::GAME_REPLAY,
                GameMode::Shell => gamelogic::system::game_logic::GAME_SHELL,
                GameMode::Internet => gamelogic::system::game_logic::GAME_INTERNET,
                GameMode::Lan | GameMode::Multiplayer => gamelogic::system::game_logic::GAME_LAN,
                GameMode::None => gamelogic::system::game_logic::GAME_NONE,
            },
            in_game: mode != GameMode::None,
            in_shell_game: mode == GameMode::Shell,
        }
    }
    pub(super) fn with_receiving_menu_effects<R>(
        &mut self,
        operation: impl FnOnce(&mut game_client::gui::game_window::WindowEventEffects<'_>) -> R,
    ) -> Result<R, String> {
        let facts = self.receiving_menu_world_facts();
        let control_bar_observation = self.receiving_control_bar_callback_observation();
        let diplomacy = self.receiving_diplomacy_world_facts().ok();
        self.menu_audio.require_bound()?;
        let locality = self.game_logic.receiving_audio_locality_for_player(-1);
        let audio_view = super::audio_view::CompletedAudioView::capture(&self.game_logic);
        let mut menu_audio = self.menu_audio.lend(
            &mut self.game_logic.session_view.audio_random,
            self.game_logic.queued_audio_events.policy(),
            locality,
            audio_view,
        );
        let result = self.game_client.with_window_event_effects_and_menu_audio(
            Some(facts),
            &mut menu_audio,
            |effects| {
                effects.admit_control_bar_callback_observation(control_bar_observation);
                effects.with_diplomacy_facts(diplomacy.as_ref(), operation)
            },
        );
        drop(menu_audio);
        self.complete_receiving_menu_host_requests()?;
        Ok(result)
    }
    pub(super) fn with_receiving_menu_effects_and_ui<R>(
        &mut self,
        operation: impl FnOnce(
            &mut crate::ui::UIManager,
            &mut dyn FnMut(TerrainLodEffect),
            &mut game_client::gui::game_window::WindowEventEffects<'_>,
        ) -> R,
    ) -> Result<R, String> {
        let facts = self.receiving_menu_world_facts();
        let control_bar_observation = self.receiving_control_bar_callback_observation();
        let diplomacy = self.receiving_diplomacy_world_facts().ok();
        let ui = &mut self.ui_manager;
        self.menu_audio.require_bound()?;
        let locality = self.game_logic.receiving_audio_locality_for_player(-1);
        let audio_view = super::audio_view::CompletedAudioView::capture(&self.game_logic);
        let mut menu_audio = self.menu_audio.lend(
            &mut self.game_logic.session_view.audio_random,
            self.game_logic.queued_audio_events.policy(),
            locality,
            audio_view,
        );
        let mut terrain_lod = super::options_bridge::receiving_terrain_lod(
            &mut self.game_logic.lighting_definitions,
            &mut self.render_pipeline,
        );
        let result = self.game_client.with_window_event_effects_and_menu_audio(
            Some(facts),
            &mut menu_audio,
            |effects| {
                effects.admit_control_bar_callback_observation(control_bar_observation);
                effects.with_diplomacy_facts(diplomacy.as_ref(), |effects| {
                    operation(ui, &mut terrain_lod, effects)
                })
            },
        );
        drop(terrain_lod);
        drop(menu_audio);
        self.complete_receiving_menu_host_requests()?;
        Ok(result)
    }
    pub(super) fn with_receiving_menu_shell<R>(
        &mut self,
        operation: impl FnOnce(
            &mut game_client::gui::shell::base::Shell,
            &mut game_client::gui::game_window::WindowEventEffects<'_>,
        ) -> R,
    ) -> Result<Option<R>, String> {
        let facts = self.receiving_menu_world_facts();
        let control_bar_observation = self.receiving_control_bar_callback_observation();
        let diplomacy = self.receiving_diplomacy_world_facts().ok();
        self.menu_audio.require_bound()?;
        let locality = self.game_logic.receiving_audio_locality_for_player(-1);
        let audio_view = super::audio_view::CompletedAudioView::capture(&self.game_logic);
        let mut menu_audio = self.menu_audio.lend(
            &mut self.game_logic.session_view.audio_random,
            self.game_logic.queued_audio_events.policy(),
            locality,
            audio_view,
        );
        let result = self
            .game_client
            .with_receiving_shell_and_menu_audio(Some(facts), &mut menu_audio, |shell, effects| {
                effects.admit_control_bar_callback_observation(control_bar_observation);
                effects
                    .with_diplomacy_facts(diplomacy.as_ref(), |effects| operation(shell, effects))
            })
            .ok_or_else(|| "menu operation requires released receiving Shell".to_string())?;
        drop(menu_audio);
        self.complete_receiving_menu_host_requests()?;
        Ok(Some(result))
    }
    pub(super) fn complete_receiving_menu_event_messages(
        &mut self,
        messages: Vec<game_engine::common::message_stream::GameMessage>,
    ) -> Result<(), String> {
        let facts = self.receiving_menu_world_facts();
        self.game_client
            .complete_window_event_messages(messages, Some(facts));
        self.complete_receiving_menu_host_requests()?;
        Ok(())
    }
    fn complete_source_main_menu_update(
        &mut self,
        layout: Option<std::rc::Weak<std::cell::RefCell<game_client::gui::WindowLayout>>>,
    ) -> Result<(), String> {
        let owner = self.game_client.window_manager_owner_ref();
        let shell_finished = owner
            .with_manager_ref(|manager| {
                owner.with_shell_ref(|shell| shell.is_anim_finished_with_manager(manager))
            })
            .ok_or_else(|| "source Menu suffix requires released Shell".to_string())?;
        let transition_finished = owner
            .try_with_manager_ref(|manager| manager.transitions_finished())
            .ok_or_else(|| "source Menu suffix requires released WindowManager".to_string())?;
        if !shell_finished || !transition_finished {
            return Ok(());
        }
        let layout = match layout {
            None => None,
            Some(weak) => {
                let Some(layout) = weak.upgrade() else {
                    return Ok(());
                };
                let valid = owner
                    .try_with_manager_ref(|manager| {
                        let Some(window) = layout.borrow().get_first_window() else {
                            return false;
                        };
                        let guard = window.borrow();
                        let Some(registered) = manager.get_window_by_id(guard.get_id()) else {
                            return false;
                        };
                        std::rc::Rc::ptr_eq(&registered, &window)
                            && !guard
                                .get_status()
                                .contains(game_client::gui::WindowStatus::DESTROYED)
                            && guard
                                .get_layout()
                                .is_some_and(|actual| std::rc::Rc::ptr_eq(&actual, &layout))
                    })
                    .ok_or_else(|| {
                        "source Menu suffix requires released WindowManager".to_string()
                    })?;
                if !valid {
                    return Ok(());
                }
                Some(layout)
            }
        };
        // MainMenu.cpp337: the flag changes before hide can release focus.
        self.game_client.finish_source_menu_campaign_shutdown();
        if let Some(layout) = layout {
            self.game_client
                .window_manager_owner_ref()
                .try_with_manager(|manager| layout.borrow().hide_with_manager(manager, true))
                .ok_or_else(|| "source Menu suffix requires released WindowManager".to_string())?;
        }
        let facts = self.receiving_menu_world_facts();
        self.game_client
            .with_receiving_shell(Some(facts), |shell, effects| {
                shell.shutdown_complete(None, false, effects)
            })
            .ok_or_else(|| "source Menu suffix requires released Shell".to_string())?
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Complete source UI lifecycle actions only after all native UI/view loans end.
    /// Returns whether the source reset invalidated the old message-list positions.
    pub(super) fn complete_receiving_menu_host_requests(&mut self) -> Result<bool, String> {
        // Complete queued camera and compatibility preferences before input
        // returns to its caller and the next render boundary.
        #[cfg(feature = "game_client")]
        self.host_tick_options_bridge();
        use game_client::gui::campaign_launch_host_bridge::{
            MenuHostMailbox, MenuHostRequest, MenuLaunchSource, WndMenuCompletion,
        };
        let mut reset = false;
        loop {
            let requests = self.game_client.take_menu_host_requests();
            if requests.is_empty() {
                break;
            }
            for request in requests {
                let (request, wnd_completion) = request.into_parts();
                match request {
                    MenuHostRequest::ClearSelection { player_id } => {
                        self.host_set_selection(player_id, Vec::new());
                    }
                    MenuHostRequest::AcknowledgePopup { generation } => {
                        self.host_dismiss_in_game_popup_message(generation);
                    }
                    MenuHostRequest::StartCampaign {
                        mut descriptor,
                        clear_previous,
                        source,
                    } => {
                        if matches!(source, MenuLaunchSource::MainMenu) {
                            if let Some(map) = self.runtime_host_campaign_map_override.take() {
                                descriptor.map_name = map;
                            }
                        }
                        let mut cleared_here = false;
                        if clear_previous && self.game_logic.game_mode() != GameMode::None {
                            self.require_native_world_boundary("Menu source campaign clear")
                                .map_err(|error| format!("{error:?}"))?;
                            let cleared = self.clear_receiving_game_data(false)?;
                            if !cleared {
                                return Err(
                                    "Source campaign clear failed on its receiving native world"
                                        .into(),
                                );
                            }
                            reset |= cleared;
                            cleared_here = cleared;
                        }
                        // The immutable descriptor remains owned locally across reset.
                        // Its message is published only after the original clear phase.
                        self.game_client
                            .message_stream_mut()
                            .append_message_value(MenuHostMailbox::campaign_message(descriptor));
                        self.game_logic.seed_fx_random(0);
                        self.game_client
                            .particle_systems_mut()
                            .seed_presentation_random(0);
                        self.game_logic.set_logic_random_seed(0);
                        if let Some(WndMenuCompletion::CampaignLaunch { layout }) = wnd_completion {
                            self.game_client.finish_source_menu_campaign_start();
                            self.complete_source_main_menu_update(layout)?;
                        }
                        if cleared_here {
                            // The iterator drops the unconsumed old-session tail.
                            // Post-clear callbacks live in the receiving mailbox instead.
                            break;
                        }
                    }
                    MenuHostRequest::SaveCampaignCheckpoint(checkpoint) => {
                        let saved = self.host_save_campaign_checkpoint(checkpoint);
                        if let Some(WndMenuCompletion::CampaignCheckpoint { parent }) = wnd_completion {
                            let facts = self.receiving_menu_world_facts();
                            self.game_client.with_window_event_effects(Some(facts), |effects| {
                                game_client::gui::callbacks::score_screen::complete_mission_checkpoint(
                                    &parent, saved, effects,
                                );
                            });
                        }
                    }
                    MenuHostRequest::SeedLogic(seed) => {
                        self.game_logic.set_logic_random_seed(seed);
                    }
                    MenuHostRequest::Quit => {
                        self.pending_state = None;
                        self.transition_to_state(GameState::Exiting)?;
                        return Ok(reset);
                    }
                    MenuHostRequest::SignalUiInteract(hook) => {
                        if let Some(interpreter) = self.game_logic.script_interpreter() {
                            interpreter
                                .frame_mut()
                                .ui_interactions
                                .push(hook.to_owned());
                            log::debug!("UI interaction: {hook}");
                        }
                    }
                    MenuHostRequest::SetDifficulty(code) => {
                        self.game_logic.prepare_native_command_difficulty(code)
                    }
                    MenuHostRequest::SetCursorVisibility(visible) => {
                        self.game_client
                            .set_receiving_menu_cursor_visibility(visible);
                        self.window.set_cursor_visible(visible);
                    }
                    MenuHostRequest::ResetPlacement => {
                        let owner = self.game_client.window_manager_owner_ref();
                        owner.with_manager(|manager| {
                            self.control_bar.hide_purchase_science(manager)
                        });
                        self.cancel_structure_placement_from_ui();
                        if matches!(
                            self.pending_map_command,
                            Some(
                                PendingMapCommand::SpecialPower(_)
                                    | PendingMapCommand::ShortcutSpecialPower { .. }
                            )
                        ) {
                            self.pending_map_command = None;
                            self.clear_radius_cursor_overlays();
                        }
                        self.game_client.reset_receiving_menu_placement();
                    }
                }
            }
        }
        Ok(reset)
    }
}

impl CnCGameEngine {
    pub(super) fn battlefield_text_scale(&self) -> f32 {
        match self.modern_setting("ModernText", 0) {
            1 => 1.15,
            2 => 1.3,
            _ => 1.,
        }
    }
}
