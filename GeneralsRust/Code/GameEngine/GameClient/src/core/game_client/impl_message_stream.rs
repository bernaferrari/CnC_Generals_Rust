// Complete window events and dispatch messages to the client or receiving owner.

impl GameClient {
    /// Drain the queued messages that leave this client, in the order they were queued.
    /// A replay supplies its own commands, so playback keeps only the checksum.
    pub fn take_client_messages(&mut self, playback: bool) -> Vec<GameMessage> {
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
