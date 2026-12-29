// Complete window events and dispatch messages to the client or receiving owner.

impl GameClient {
    /// Finish the synchronous WND event before admitting its messages to this client's stream.
    pub fn complete_window_event_messages(
        &mut self,
        mut messages: Vec<GameMessage>,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
    ) {
        self.scripts.display
            .bind(self.subsystem_manager.display.as_ref());
        let owner = &self.ui.window_manager_owner;
        let mut effects = crate::gui::game_window::WindowEventEffects {
            cursor_mouse: self.subsystem_manager.input_mouse.as_mut(),
            control_bar_observation: None,
            menu_audio: None,
            input_provenance:
                crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
            standalone_view: None,
            client_frame: Some(self.frame),
            logic_frame: menu_world.map(|facts| facts.logic_frame),
            ui: self.subsystem_manager.in_game_ui.as_mut(),
            payloads: Default::default(),
            pending_window_callbacks: Default::default(),
            diplomacy_world: None,
            menus: Some(self.shell.menu_manager.receiving_menus(self.input.authority)),
            manager: None,
            ime: Some(&mut self.ui.ime),
            window_manager_owner: Some(owner),
            selected_window: None,
            lent_windows: Vec::new(),
            emitted_messages: &mut messages,
            pending_control_bar_clicks: None,
            campaign_manager: Some(&mut self.shell.campaign_manager),
            main_menu: Some(&mut self.shell.main_menu),
            menu_world,
            menu_host: Some(&mut self.shell.menu_host),
            script_display: Some(&mut self.scripts.display),
            window_videos: Some(&mut self.media.window_videos.challenge),
            pending_main_menu_actions: Vec::new(),
        };
        owner.complete_event_callbacks(&mut effects);
        drop(effects);
        for message in messages {
            self.input.message_stream.append_message_value(message);
        }
    }

    fn take_completed_client_messages(
        &mut self,
        playback: bool,
        logic_frame: u32,
        game_mode: i32,
        mut view: Option<&mut crate::display::view::View>,
    ) -> GameClientResult<Vec<GameMessage>> {
        let client_frame = self.frame;
        let mut standalone =
            |owner: &crate::gui::window_manager::WindowManagerOwner,
             campaign_manager: &mut crate::gui::campaign_manager::CampaignManager,
             main_menu: &mut crate::gui::shell::main_menu::MainMenu,
             menu_host: &mut crate::gui::campaign_launch_host_bridge::MenuHostMailbox,
             menus: &mut crate::gui::callbacks::menu_callbacks::MenuCallbackRecipients<'_>,
             display: &mut crate::core::script_action_handler::ScriptDisplayReceiver,
             videos: &mut crate::gui::window_video_manager::ClientWindowVideos,
             ime: &mut crate::gui::ime_manager::ImeManager,
             ui: &mut crate::core::subsystems::InGameUISubsystem,
             cursor_mouse: Option<&mut crate::input::Mouse>,
             request,
             _emitted_messages: &mut Vec<GameMessage>| {
                if let game_engine::common::message_stream::WindowInputDispatch::Camera(action) =
                    request
                {
                    return view.as_deref_mut().map(|view| {
                        game_engine::common::message_stream::WindowInputDispatchResult::Camera(
                            crate::gui::callbacks::control_bar_callbacks::apply_camera_input(
                                view, action,
                            ),
                        )
                    });
                }
                let mut pending_clicks = Vec::new();
                let mut effects = crate::gui::game_window::WindowEventEffects {
                    cursor_mouse,
                    control_bar_observation: None,
                    menu_audio: None,
                    input_provenance:
                        crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
                    standalone_view: view.as_deref_mut(),
                    client_frame: Some(client_frame),
                    logic_frame: Some(logic_frame),
                    ui: Some(ui),
                    payloads: Default::default(),
                    pending_window_callbacks: Default::default(),
                    diplomacy_world: None,
                    menus: Some(menus.reborrow()),
                    manager: None,
                    ime: Some(ime),
                    window_manager_owner: Some(owner),
                    selected_window: None,
                    lent_windows: Vec::new(),
                    emitted_messages: _emitted_messages,
                    pending_control_bar_clicks: Some(&mut pending_clicks),
                    campaign_manager: Some(campaign_manager),
                    main_menu: Some(main_menu),
                    menu_world: None,
                    menu_host: Some(menu_host),
                    script_display: Some(display),
                    window_videos: Some(&mut videos.challenge),
                    pending_main_menu_actions: Vec::new(),
                };
                if let game_engine::common::message_stream::WindowInputDispatch::Ui(action) =
                    request
                {
                    let result = owner.with_manager(|manager| {
                        crate::message_stream::meta_event::execute_ui_input_action(
                            action,
                            manager,
                            &mut effects,
                            false,
                        )
                    });
                    owner.complete_event_callbacks(&mut effects);
                    return Some(
                        game_engine::common::message_stream::WindowInputDispatchResult::Ui(result),
                    );
                }
                if matches!(
                    request,
                    game_engine::common::message_stream::WindowInputDispatch::RankScience(_)
                ) {
                    return None;
                }
                let result = owner.try_with_manager(|manager| match request {
                    game_engine::common::message_stream::WindowInputDispatch::RankScience(_) => unreachable!(),
                    game_engine::common::message_stream::WindowInputDispatch::Camera(_) | game_engine::common::message_stream::WindowInputDispatch::OpaqueWindowAtScreen{..} | game_engine::common::message_stream::WindowInputDispatch::Display(_) | game_engine::common::message_stream::WindowInputDispatch::Ui(_) => {
                        unreachable!("display dispatch is completed before the window manager loan")
                    }
                    game_engine::common::message_stream::WindowInputDispatch::Mouse {
                        message,
                        x,
                        y,
                        data,
                        delta,
                    } => manager.process_mouse_event_with_delta_and_message_sink(
                        crate::gui::game_window::WindowMessage::from(message),
                        x,
                        y,
                        data as crate::gui::WindowMsgData,
                        delta,
                        &mut effects,
                    ),
                    game_engine::common::message_stream::WindowInputDispatch::Key {
                        key,
                        state,
                    } => manager.process_key_event_with_message_sink(key, state, &mut effects),
                });
                owner.complete_event_callbacks(&mut effects);
                drop(effects);
                assert!(
                    pending_clicks.is_empty(),
                    "bound ControlBar commands require a receiving native input driver"
                );
                result.map(|code| {
                    if code == crate::gui::game_window::WindowInputReturnCode::Used {
                        game_engine::common::message_stream::WindowInputDispatchResult::Used
                    } else {
                        game_engine::common::message_stream::WindowInputDispatchResult::NotUsed
                    }
                })
            };
        self.take_message_stream_with_native_input(
            playback,
            logic_frame,
            game_mode,
            &mut standalone,
        )
    }

    pub fn take_message_stream_with_native_input(
        &mut self,
        playback: bool,
        logic_frame: u32,
        game_mode: i32,
        driver: &mut NativeWindowInputDriver<'_>,
    ) -> GameClientResult<Vec<GameMessage>> {
        // This adapter is the standalone Core path. Do not reuse a prior
        // Main-host selection snapshot if one was bound before a reset.
        match self.take_message_stream_until_menu_host(
            playback,
            logic_frame,
            game_mode,
            driver,
            None,
            None,
        )? {
            game_engine::common::message_stream::PropagationProgress::Complete(messages) => {
                Ok(messages)
            }
            game_engine::common::message_stream::PropagationProgress::HostBoundary(_) => {
                Err(GameClientError::SubsystemError(
                    "menu lifecycle requires receiving host continuation".into(),
                ))
            }
        }
    }

    pub fn take_message_stream_until_menu_host(
        &mut self,
        playback: bool,
        logic_frame: u32,
        game_mode: i32,
        driver: &mut NativeWindowInputDriver<'_>,
        cursor: Option<game_engine::common::message_stream::PropagationCursor>,
        pick_view: Option<&game_engine::common::message_stream::TranslatorPickObjectView>,
    ) -> GameClientResult<game_engine::common::message_stream::PropagationProgress> {
        self.take_message_stream_until_menu_host_with_receiving_eva(
            playback,
            logic_frame,
            game_mode,
            driver,
            cursor,
            pick_view,
            None,
            None,
        )
    }

    pub fn take_message_stream_until_menu_host_with_receiving_eva(
        &mut self,
        playback: bool,
        logic_frame: u32,
        game_mode: i32,
        driver: &mut NativeWindowInputDriver<'_>,
        cursor: Option<game_engine::common::message_stream::PropagationCursor>,
        pick_view: Option<&game_engine::common::message_stream::TranslatorPickObjectView>,
        eva: Option<&mut dyn game_engine::common::message_stream::ReceivingEvaFeedback>,
        world: Option<&gamelogic::system::engine_stores::WorldServices>,
    ) -> GameClientResult<game_engine::common::message_stream::PropagationProgress> {
        let bound_world = if self.input.authority == ClientInputAuthority::StandaloneCore {
            self.visual_world
                .as_ref()
                .map(|handle| std::sync::Arc::clone(handle.world_services()))
        } else {
            None
        };
        let world = world.or(bound_world.as_deref());
        self.scripts.display
            .bind(self.subsystem_manager.display.as_ref());
        // C++ TheInGameUI is already present when the message stream runs.
        self.ensure_receiving_in_game_ui();
        use game_engine::common::message_stream::PropagationProgress;
        let yielded = std::cell::Cell::new(false);
        let frame = self.frame;
        let native_hosted = self.input.authority == ClientInputAuthority::NativeHosted;
        let time_of_day = self.environment.time_of_day;
        let weather_is_snowy = self.environment.weather_is_snowy;
        let force_models_to_follow_time_of_day = self.environment.force_models_to_follow_time_of_day;
        let force_models_to_follow_weather = self.environment.force_models_to_follow_weather;
        let owner = &self.ui.window_manager_owner;
        let campaign = &mut self.shell.campaign_manager;
        let menu = &mut self.shell.main_menu;
        let host = &mut self.shell.menu_host;
        let mut menus = self.shell.menu_manager.receiving_menus(self.input.authority);
        let command_map = menus.command_map;
        let display = &mut self.scripts.display;
        let videos = &mut self.media.window_videos;
        let ime = &mut self.ui.ime;
        let ui = self
            .subsystem_manager
            .in_game_ui
            .as_mut()
            .expect("receiving InGameUI");
        let mut mouse = self.subsystem_manager.input_mouse.as_mut();
        let mut dispatch = |request,
                            emitted: &mut Vec<GameMessage>,
                            client_ui: &mut dyn std::any::Any| {
            let ui = client_ui
                .downcast_mut::<crate::core::subsystems::InGameUISubsystem>()
                .expect("GameClient passes canonical UI to its translator driver");
            if let game_engine::common::message_stream::WindowInputDispatch::OpaqueWindowAtScreen{x,y} = request {
                return owner.try_with_manager_ref(|manager| game_engine::common::message_stream::WindowInputDispatchResult::OpaqueWindow(crate::gui::window_manager::opaque_window_at_screen(manager,x,y)));
            }

            if let game_engine::common::message_stream::WindowInputDispatch::Display(action) =
                request
            {
                return crate::message_stream::meta_event::execute_display_input_action(
                    action,
                    display,
                    owner,
                    Some(&mut videos.in_game),
                )
                .map(game_engine::common::message_stream::WindowInputDispatchResult::Display);
            }
            let result = driver(
                owner,
                campaign,
                menu,
                host,
                &mut menus,
                display,
                videos,
                ime,
                ui,
                mouse.as_deref_mut(),
                request,
                emitted,
            );
            yielded.set(host.has_requests() || matches!(result, Some(game_engine::common::message_stream::WindowInputDispatchResult::RankScienceAccepted)));
            result
        };
        let mut receiving_pick_view = pick_view.cloned();
        if let Some(view) = receiving_pick_view.as_mut() {
            view.native_drawables = self.drawables.borrow_native().translator_pick_drawables();
        }
        let mut progress = self
            .input.message_stream
            .propagate_messages_until_host_boundary_with_receiving_eva(
                &mut dispatch,
                cursor,
                &mut || yielded.get(),
                &mut || {
                    owner.shell_is_active().map(|shell_active| {
                        game_engine::common::message_stream::TranslatorClientObservation {
                            frame,
                            logic_frame,
                            game_mode,
                            shell_active,
                            native_hosted,
                            time_of_day,
                            weather_is_snowy,
                            force_models_to_follow_time_of_day,
                            force_models_to_follow_weather,
                        }
                    })
                },
                ui,
                Some(&mut self.drawable_manager as &mut dyn std::any::Any),
                receiving_pick_view.as_ref(),
                eva,
                world.map(|world| world as &dyn std::any::Any),
                native_hosted.then_some(command_map as &dyn std::any::Any),
            )
            .map_err(|error| {
                GameClientError::SubsystemError(format!("Message stream update failed: {error}"))
            })?;
        if playback {
            if let PropagationProgress::Complete(messages) = &mut progress {
                messages.retain(|message| {
                    !is_network_command_message(message.get_type())
                        || matches!(message.get_type(), GameMessageType::LogicCRC(_))
                });
            }
        }
        Ok(progress)
    }

    pub fn pump_message_stream(
        &mut self,
        logic_frame: u32,
        game_mode: i32,
        view: Option<&mut crate::display::view::View>,
    ) -> GameClientResult<()> {
        let playback =
            game_engine::common::recorder::with_recorder(|recorder| recorder.is_playback())
                .unwrap_or(false);
        let completed_messages =
            self.take_completed_client_messages(playback, logic_frame, game_mode, view)?;
        if completed_messages.is_empty() {
            return Ok(());
        }
        // Standalone Core retains its original command queue route.
        route_commands_to_gamelogic(self, completed_messages, self.frame).map_err(|err| {
            GameClientError::SubsystemError(format!("Failed to route commands: {err}"))
        })?;
        Ok(())
    }

    /// Native Main lends the receiving command owner for this operation only.
    /// Do not also publish this batch to Core's independent player queues.
    pub fn pump_message_stream_to_receiving_owner(
        &mut self,
        recorder: &game_engine::common::recorder::Recorder,
        receive: &mut dyn FnMut(Vec<GameMessage>) -> GameClientResult<()>,
        logic_frame: u32,
        game_mode: i32,
    ) -> GameClientResult<()> {
        let completed_messages = self.take_completed_client_messages(
            recorder.is_playback(),
            logic_frame,
            game_mode,
            None,
        )?;
        if completed_messages.is_empty() {
            return Ok(());
        }
        receive(completed_messages)
    }
}
