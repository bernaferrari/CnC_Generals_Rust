impl CnCGameEngine {
    /// Both HUDs must follow the same player and the same simulation frame.
    #[cfg(feature = "game_client")]
    pub(super) fn receiving_power_observation(
        &self,
    ) -> Option<game_client::gui::window_draw_context::ReceivingPowerObservation> {
        if let Some(display) = self.game_logic.displayed() {
            return display.power;
        }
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
            crate::write_or_recover(self.game_client.game_text_store())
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
        self.resize_with_surface(new_size, Some(new_size));
    }

    // The camera, HUD and hit tests live in window points. A supersampled
    // backing texture can have a different aspect before the compositor fills
    // the window. Only the renderer should see those backing dimensions.
    pub(super) fn resize_with_surface(
        &mut self,
        new_size: winit::dpi::PhysicalSize<u32>,
        surface: Option<winit::dpi::PhysicalSize<u32>>,
    ) {
        if new_size.width > 0 && new_size.height > 0 {
            let (logical_w, logical_h) = super::types::logical_surface_extent_for_mode(
                new_size,
                self.window.scale_factor(),
                self.runtime_host_headless,
            );
            if let Some(surface) = surface {
                let mut renderer = self.ww3d.lock();
                if self.runtime_host_headless {
                    renderer.resize(logical_w, logical_h);
                } else {
                    renderer.resize(surface.width, surface.height);
                }
            }

            // Resize the displayed view now. The returning camera needs only
            // the latest logical extent, never the backing texture dimensions.
            #[cfg(feature = "game_client")]
            if self.game_logic.is_simulating() {
                self.sim_worker.as_mut().expect("worker owns the match")
                    .pending_viewport_size = Some((logical_w, logical_h));
            }
            self.resize_tactical_camera(logical_w, logical_h);
            self.ui_manager.resize(logical_w, logical_h);
            #[cfg(feature = "game_client")]
            if let Some(mouse) = self.game_client.input_mouse_mut() {
                mouse.set_mouse_limits(logical_w, logical_h);
            }
        }
    }

    #[cfg(feature = "game_client")]
    pub(super) fn apply_deferred_camera_resize(&mut self) {
        if let Some((width, height)) = self.sim_worker.as_mut()
            .and_then(|worker| worker.pending_viewport_size.take())
        {
            self.resize_tactical_camera(width, height);
        }
    }

    fn resize_tactical_camera(&mut self, width: u32, height: u32) {
        #[cfg(feature = "game_client")]
        let camera = self.game_logic.displayed_camera_mut();
        #[cfg(not(feature = "game_client"))]
        let camera = &mut self.game_logic.session_view.camera;
        if let Err(error) = camera.resize_display(width, height) {
            warn!("Tactical view resize rejected: {error}");
        }
        #[cfg(gpui_menu_native)]
        if self.control_bar.native_hud()
            && matches!(self.current_state, GameState::InGame | GameState::Paused)
        {
            self.control_bar.sync_native_viewport(camera);
        }
        self.render_pipeline.set_tactical_3d_viewport(camera.viewport);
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
                // Focus transitions notify the match's audio service.
                if self.game_logic.is_simulating() {
                    self.sync_sim_worker().map_err(anyhow::Error::msg)?;
                }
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
        if self.game_logic.is_simulating() {
            self.sync_sim_worker()?;
        }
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
        if self.game_logic.is_simulating() {
            self.sync_sim_worker()?;
        }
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
                                // Construction cameo / Escape placement cancel.
                            }
                            _ => {
                                // Retail numpad camera (physical hold keys).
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
        // GPUI delivers queued motion after handoff. Direct winit and injected
        // motion also need the live window callbacks, even for passive hover.
        if self.game_logic.is_simulating() {
            self.sync_sim_worker()?;
        }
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
        if self.game_logic.is_simulating() {
            self.sync_sim_worker()?;
        }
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
        let shell_hit = game_client::gui::os_wnd_widget_under_cursor_name_for_owner(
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
        let shell_hit = false;
        let wnd_used = if in_world {
            wnd_used_raw && (!live_hit_available || live_hit) && !shell_hit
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
                                            // Physical + inject share this order.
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
}
