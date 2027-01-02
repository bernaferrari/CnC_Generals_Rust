// Included by `game_client/impl_update.rs`: asset preload, startup movies, shell visibility, pre/post-draw UI updates, beacons, and frame rate.

impl GameClient {

    fn update_display_only(&mut self) -> GameClientResult<()> {
        // Main presents this receiver's DisplayFxState through its own WGPU overlay.
        self.scripts.display.update_native_movie();
        Ok(())
    }

    pub fn update_pre_draw_ui(&mut self) -> GameClientResult<()> {
        if let Some(ref video_player) = self.subsystem_manager.video_player {
            lock_or_recover(video_player).update()?;
        }

        Ok(())
    }

    pub fn update_post_draw_ui(
        &mut self,
        eva_logic_frame: Option<u32>,
    ) -> GameClientResult<()> {
        if self.input.authority == ClientInputAuthority::StandaloneCore {
            // C++ Eva belongs to this client; it reads its own world's logic
            // EVA queue and roster (Eva.cpp:265-300).
            if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
                // Eva.cpp:265-275 gates on this client's own logic frame.
                if let Some(frame) = eva_logic_frame {
                    ui.eva.set_host_frame(frame);
                }
                if let Some(world) = self.visual_world.as_ref() {
                    crate::eva::update_eva_system_for_world(
                        &mut ui.eva,
                        world.world_services(),
                        &mut self.client_random,
                    );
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
        if self.input.authority == ClientInputAuthority::NativeHosted {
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

        self.timing.target_frame_duration = duration_per_frame;
        log::info!(
            "Target frame duration set to {:?} (~{:.2} FPS)",
            duration_per_frame,
            1.0 / duration_per_frame.as_secs_f64()
        );
        Ok(())
    }
}
