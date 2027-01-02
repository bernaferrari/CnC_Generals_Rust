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

    /// Drain the queued messages that leave this client, in the order they were queued.
    /// A replay supplies its own commands, so playback keeps only the checksum.
    pub fn take_client_messages(&mut self, playback: bool) -> Vec<GameMessage> {
        self.scripts.display
            .bind(self.subsystem_manager.display.as_ref());
        // C++ TheInGameUI is already present when the message stream runs.
        self.ensure_receiving_in_game_ui();
        let frame = self.frame;
        let ui = self
            .subsystem_manager
            .in_game_ui
            .as_mut()
            .expect("receiving InGameUI");
        let mut messages = self.input.message_stream.take_messages();
        messages.retain(|message| {
            let message = message.get_type();
            crate::message_stream::client_commands::admit(message, ui, frame)
                && (!playback
                    || !is_network_command_message(message)
                    || matches!(message, GameMessageType::LogicCRC(_)))
        });
        messages
    }

    pub fn pump_message_stream(&mut self) -> GameClientResult<()> {
        let playback =
            game_engine::common::recorder::with_recorder(|recorder| recorder.is_playback())
                .unwrap_or(false);
        let messages = self.take_client_messages(playback);
        if messages.is_empty() {
            return Ok(());
        }
        // Standalone Core retains its original command queue route.
        route_commands_to_gamelogic(self, messages, self.frame).map_err(|err| {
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
    ) -> GameClientResult<()> {
        let messages = self.take_client_messages(recorder.is_playback());
        if messages.is_empty() {
            return Ok(());
        }
        receive(messages)
    }
}
