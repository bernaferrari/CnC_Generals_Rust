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

    pub fn update_display_string_manager(&self) -> GameClientResult<()> {
        crate::display_string_manager::update_display_string_manager()
            .map_err(|err| GameClientError::SubsystemError(format!("{err}")))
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
