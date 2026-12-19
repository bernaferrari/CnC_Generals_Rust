// Included by `game_client/impl_update.rs`: asset preload, startup movies, shell visibility, pre/post-draw UI updates, beacons, and frame rate.

impl GameClient {
    fn preload_template_assets_from_factory(
        &mut self,
        time_of_day: TimeOfDay,
    ) -> GameClientResult<()> {
        let preload_everything = get_global_data()
            .map(|global| global.read().preload_everything)
            .unwrap_or(false);

        let Ok(thing_factory_guard) = get_thing_factory() else {
            return Ok(());
        };
        let Some(thing_factory) = thing_factory_guard.as_ref() else {
            return Ok(());
        };

        let mut templates_to_preload: Vec<Arc<ThingTemplate>> = Vec::new();

        let mut current = thing_factory.first_template().cloned();
        while let Some(template) = current {
            if Self::should_preload_template(template.as_ref(), preload_everything) {
                templates_to_preload.push(template.clone());
            }

            let mut override_template = template.get_next_override();
            while let Some(override_entry) = override_template {
                if Self::should_preload_template(override_entry.as_ref(), preload_everything) {
                    templates_to_preload.push(override_entry.clone());
                }
                override_template = override_entry.get_next_override();
            }

            current = template.get_next_template().clone();
        }

        drop(thing_factory_guard);

        for template in templates_to_preload {
            self.preload_template_assets(template.as_ref(), time_of_day);
        }

        Ok(())
    }

    fn should_preload_template(template: &ThingTemplate, preload_everything: bool) -> bool {
        // C++ parity: GameClient.cpp::preloadAssets checks KINDOF_PRELOAD unless preloadEverything is forced.
        const KINDOF_PRELOAD: u64 = 26;
        preload_everything || template.is_kind_of(KINDOF_PRELOAD)
    }

    fn preload_template_assets(&mut self, template: &ThingTemplate, time_of_day: TimeOfDay) {
        // C++ parity: create temp drawable from template, preload, then destroy.
        let temp_id = match self.create_drawable_from_template(template) {
            Ok(id) => id,
            Err(err) => {
                log::warn!(
                    "Failed to create temporary preload drawable for template '{}': {}",
                    template.get_name(),
                    err
                );
                return;
            }
        };

        if let Some(drawable) = self.find_drawable_by_id(temp_id) {
            if let Err(err) = drawable.preload_assets(time_of_day) {
                log::warn!(
                    "Failed to preload assets for template '{}': {}",
                    template.get_name(),
                    err
                );
            }
        }

        if let Err(err) = self.destroy_drawable(temp_id) {
            log::warn!(
                "Failed to destroy temporary preload drawable for template '{}': {}",
                template.get_name(),
                err
            );
        }
    }

    fn update_display_only(&mut self) -> GameClientResult<()> {
        if let Some(ref display) = self.subsystem_manager.display {
            lock_or_recover(display).update_receiving(self.script_display.fx_mut())?;
        } else {
            // Main presents this receiver's DisplayFxState through its existing WGPU overlay.
            self.script_display.update_native_movie();
        }
        Ok(())
    }

    fn update_startup_movie_display(&mut self) -> GameClientResult<()> {
        if let Some(ref display) = self.subsystem_manager.display {
            let mut display = lock_or_recover(display);
            display.draw_owned(
                self.script_display.fx_mut(),
                self.ui_renderer.as_mut(),
                Some(&self.window_manager_owner),
                self.subsystem_manager.in_game_ui.as_ref(),
                self.frame,
                &mut self.drawable_manager,
                &mut self.render_bridge,
                &self.drawables.fx,
                &self.drawables.projected_decals.manager,
&mut self.client_random,
            )?;
            display.update_receiving(self.script_display.fx_mut())?;
        }
        Ok(())
    }

    fn startup_movies_active(&self) -> bool {
        get_global_data()
            .map(|data| {
                let data = data.read();
                data.play_intro || data.after_intro
            })
            .unwrap_or(false)
    }

    fn should_activate_shell_after_startup(&self) -> bool {
        !self.host_presents_startup() && self.menu_host.shell_map_settings().initial_file.is_empty()
    }

    fn activate_shell_after_startup(&mut self) -> GameClientResult<()> {
        if !self.should_activate_shell_after_startup() {
            return Ok(());
        }
        log::info!("Activating receiving Shell after startup movie flow");
        self.with_receiving_shell(None, |shell, effects| {
            shell.show_shell_map(true, effects);
            shell.show_shell(true, effects)
        })
        .ok_or_else(|| GameClientError::SubsystemError("startup Shell is already borrowed".into()))?
        .map_err(|error| {
            GameClientError::SubsystemError(format!("Failed to activate startup Shell: {error}"))
        })
    }

    fn show_low_memory_legal_page(
        &mut self,
        display: &mut GraphicsDisplay,
    ) -> GameClientResult<()> {
        let Some((layout, _info)) = self.with_window_event_effects(None, |effects| {
            effects.with_manager(|manager, effects| {
                manager
                    .create_layout_with_windows("Menus/LegalPage.wnd", effects)
                    .ok()
            })
        }) else {
            return Ok(());
        };

        self.window_manager_owner.with_manager(|manager| {
            let mut layout_mut = layout.borrow_mut();
            layout_mut.hide(manager, false);
            layout_mut.bring_forward(manager);
        });

        let begin = Instant::now();
        while begin.elapsed() < Duration::from_millis(4000) {
            self.with_window_event_effects(None, |effects| {
                effects.with_manager(|manager, effects| manager.update(effects))
            });
            display.draw_owned(
                self.script_display.fx_mut(),
                self.ui_renderer.as_mut(),
                Some(&self.window_manager_owner),
                self.subsystem_manager.in_game_ui.as_ref(),
                self.frame,
                &mut self.drawable_manager,
                &mut self.render_bridge,
                &self.drawables.fx,
                &self.drawables.projected_decals.manager,
&mut self.client_random,
            )?;
            thread::sleep(Duration::from_millis(100));
        }

        self.with_window_event_effects(None, |effects| {
            effects.with_manager(|manager, effects| manager.destroy_layout(&layout, effects))
        });
        Ok(())
    }

    fn finish_unavailable_startup_movies(&mut self) -> GameClientResult<()> {
        let Some(global_data) = get_global_data() else {
            return Ok(());
        };

        {
            let mut global = global_data.write();
            global.break_the_movie = true;
            global.allow_exit_out_of_movies = true;
            global.after_intro = false;
            global.play_intro = false;
            self.startup_sizzle_pending = false;
        }

        self.activate_shell_after_startup()
    }

    fn update_startup_movies(&mut self) -> GameClientResult<()> {
        let Some(global_data) = get_global_data() else {
            return Ok(());
        };
        let Some(display_arc) = self.subsystem_manager.display.as_ref().cloned() else {
            return self.finish_unavailable_startup_movies();
        };

        let mut display = display_arc
            .lock()
            .map_err(|_| GameClientError::SubsystemError("Display lock poisoned".to_string()))?;
        if display.is_movie_playing() {
            return Ok(());
        }

        let mut global = global_data.write();
        let low_res_movies = prefers_low_res_movies();
        let Some(action) = startup_movie_action(
            global.play_intro,
            global.after_intro,
            global.play_sizzle,
            self.startup_sizzle_pending,
            low_res_movies,
        ) else {
            return Ok(());
        };

        match action {
            StartupMovieAction::PlayLogo(movie_name) => {
                display.play_logo_movie(
                    self.script_display.fx_mut(),
                    movie_name.to_string(),
                    5000,
                    3000,
                );
                global.play_intro = false;
                global.after_intro = true;
                self.startup_sizzle_pending = true;
            }
            StartupMovieAction::PlaySizzle(movie_name) => {
                global.allow_exit_out_of_movies = true;
                if display.play_movie(self.script_display.fx_mut(), movie_name.to_string()) {
                    self.startup_sizzle_pending = false;
                    return Ok(());
                }
                self.startup_sizzle_pending = false;
                global.break_the_movie = true;
                global.after_intro = false;
                drop(global);
                drop(display);
                self.activate_shell_after_startup()?;
            }
            StartupMovieAction::FinalizeStartup => {
                global.break_the_movie = true;
                global.allow_exit_out_of_movies = true;
                global.after_intro = false;
                drop(global);
                if low_res_movies && !self.host_presents_startup() {
                    self.show_low_memory_legal_page(&mut display)?;
                }
                drop(display);
                self.activate_shell_after_startup()?;
            }
        }
        Ok(())
    }

    pub fn ensure_shell_visible(
        &mut self,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
    ) -> GameClientResult<()> {
        if !self.should_activate_shell_after_startup() {
            return Ok(());
        }
        // Standalone/Core update and unit tests call with None; admit authored
        // GlobalData shell-map settings (same as init_display_subsystems) and
        // synthesize MenuWorldFacts from ambient GameLogic so request_shell_map
        // can queue NewGame the way C++ Shell::showShellMap does.
        // Refresh when the caller omitted MenuWorldFacts so flipped test/global
        // shell_map_on bits are visible (C++ rereads TheGlobalData each show).
        if !self.menu_host.shell_map_is_configured() || menu_world.is_none() {
            if let Some(global) = get_global_data() {
                let definitions = global.read();
                self.menu_host.configure_shell_map(
                    crate::gui::campaign_launch_host_bridge::ShellMapSettings {
                        initial_file: definitions.initial_file.clone(),
                        enabled: definitions.shell_map_on,
                        map: definitions.shell_map_name.clone(),
                    },
                );
            }
        }
        let menu_world = Some(menu_world.unwrap_or_else(|| {
            // C++ GameLogic::isInGame(): any mode other than GAME_NONE.
            let (in_game, in_shell_game, game_mode, logic_frame) =
                if let Ok(logic) = gamelogic::system::game_logic::get_game_logic().lock() {
                    let mode = logic.get_game_mode();
                    (
                        mode != generals_game_domain::primitives::GAME_NONE,
                        mode == generals_game_domain::primitives::GAME_SHELL,
                        mode,
                        logic.get_frame(),
                    )
                } else {
                    (false, false, generals_game_domain::primitives::GAME_NONE, 0)
                };
            crate::gui::campaign_launch_host_bridge::MenuWorldFacts {
                script_engine_available: false,
                chat: None,
                game_mode,
                client_frame: self.frame,
                logic_frame,
                in_game,
                in_shell_game,
            }
        }));
        self.with_receiving_shell(menu_world, |shell, effects| {
            let needs_screen = shell.get_screen_count() == 0 && !shell.is_shell_map_on();
            if needs_screen || !shell.is_shell_active() {
                shell.show_shell_map(true, effects);
                shell.show_shell(true, effects)?;
            }
            Ok::<(), crate::gui::shell::base::ShellError>(())
        })
        .ok_or_else(|| {
            GameClientError::SubsystemError("receiving Shell is already borrowed".into())
        })?
        .map_err(|error| {
            GameClientError::SubsystemError(format!(
                "Failed to ensure receiving Shell visibility: {error}"
            ))
        })
    }

    pub fn update_pre_draw_ui(&mut self) -> GameClientResult<()> {
        self.update_pre_draw_ui_with_menu_audio(None)
    }

    pub fn update_pre_draw_ui_with_menu_audio(
        &mut self,
        audio: Option<&mut dyn crate::gui::menu_audio::MenuAudioEffects>,
    ) -> GameClientResult<()> {
        if self.subsystem_manager.window_manager_initialized {
            // C++ WindowManager::update dispatches transition sounds before the video tick.
            self.with_window_and_control_bar_effects_and_audio(None, audio, |effects, _| {
                effects.with_manager(|manager, effects| manager.update(effects))
            });
        }

        if let Some(ref video_player) = self.subsystem_manager.video_player {
            lock_or_recover(video_player).update()?;
        }

        Ok(())
    }

    pub fn update_post_draw_ui(
        &mut self,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
        eva_logic_frame: Option<u32>,
        mut audio: Option<&mut dyn crate::gui::menu_audio::MenuAudioEffects>,
    ) -> GameClientResult<()> {
        self.script_display
            .bind(self.subsystem_manager.display.as_ref());
        {
            let mut shell = self.window_manager_owner.shell_handle();
            let mut messages = Vec::new();
            let mut effects = crate::gui::game_window::WindowEventEffects {
                cursor_mouse: self.subsystem_manager.input_mouse.as_mut(),
                control_bar_observation: None,
                menu_audio: audio
                    .as_mut()
                    .map(|audio| &mut **audio as &mut dyn crate::gui::menu_audio::MenuAudioEffects),
                input_provenance:
                    crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
                standalone_view: None,
                client_frame: Some(self.frame),
                logic_frame: menu_world.map(|facts| facts.logic_frame),
                ui: self.subsystem_manager.in_game_ui.as_mut(),
                payloads: Default::default(),
                pending_window_callbacks: Default::default(),
                diplomacy_world: None,
                menus: Some(self.menu_manager.receiving_menus(self.input_authority)),
                ime: Some(&mut self.ime),
                manager: None,
                script_display: Some(&mut self.script_display),
                window_videos: Some(&mut self.window_videos.challenge),
                window_manager_owner: Some(&self.window_manager_owner),
                selected_window: None,
                lent_windows: Vec::new(),
                emitted_messages: &mut messages,
                pending_control_bar_clicks: None,
                campaign_manager: Some(&mut self.campaign_manager),
                main_menu: Some(&mut self.main_menu),
                menu_world,
                menu_host: Some(&mut self.menu_host),
                pending_main_menu_actions: Vec::new(),
            };
            shell.update(&mut effects).map_err(|err| {
                GameClientError::SubsystemError(format!("Shell update failed: {err}"))
            })?;
            // Shell update callbacks may enqueue owned continuations. Complete
            // them with this same world's effects after the Shell loan ends.
            self.window_manager_owner.complete_event_callbacks(&mut effects);
            for message in messages {
                self.message_stream.append_message_value(message);
            }
        }

        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            self.window_videos.in_game.update_in_game_movies();
            self.window_manager_owner.with_manager(|manager| {
                ui.update_receiving(manager, self.menu_manager.diplomacy_mut())
            })?;
        }

        if self.input_authority == ClientInputAuthority::StandaloneCore {
            // C++ Eva belongs to this client; it reads its own world's logic
            // EVA queue and roster (Eva.cpp:265-300).
            let world = self
                .visual_world
                .as_ref()
                .map(|handle| std::sync::Arc::clone(handle.world_services()));
            if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
                // Eva.cpp:265-275 gates on this client's own logic frame.
                if let Some(frame) = eva_logic_frame {
                    ui.eva.set_host_frame(frame);
                }
                match world.as_deref() {
                    Some(world) => crate::eva::update_eva_system_for_world(
                        &mut ui.eva,
                        world,
                        &mut self.client_random,
                    ),
                    // No bound world: no logic EVA queue or roster to read.
                    None => {}
                }
            }
        }

        Ok(())
    }

    pub fn update_display_string_manager(&self) -> GameClientResult<()> {
        crate::display_string_manager::update_display_string_manager()
            .map_err(|err| GameClientError::SubsystemError(format!("{err}")))
    }

    fn process_beacon_notifications(&mut self, logic_frame: u32) -> GameClientResult<()> {
        // Native Main projects its own world beacon records in camera_drain.
        // Its UI must never drain another standalone Core session's queue.
        if self.input_authority == ClientInputAuthority::NativeHosted {
            return Ok(());
        }
        let notifications = beacon_display::drain_notifications(self.beacons_mut());
        if notifications.is_empty() {
            return Ok(());
        }

        for notification in notifications {
            if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
                let ui_guard = ui;
                ui_guard
                    .handle_beacon_notification(&notification, logic_frame)
                    .map_err(|err| {
                        GameClientError::SubsystemError(format!(
                            "Failed to handle beacon notification: {err}"
                        ))
                    })?;
            } else {
                log::info!("Beacon event: {:?}", notification);
            }
        }

        Ok(())
    }

    fn set_frame_rate(&mut self, duration_per_frame: Duration) -> GameClientResult<()> {
        if duration_per_frame.is_zero() {
            return Err(GameClientError::InvalidOperation(
                "frame duration must be greater than zero".to_string(),
            ));
        }

        self.target_frame_duration = duration_per_frame;
        log::info!(
            "Target frame duration set to {:?} (~{:.2} FPS)",
            duration_per_frame,
            1.0 / duration_per_frame.as_secs_f64()
        );
        Ok(())
    }
}
