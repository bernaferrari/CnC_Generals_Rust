// Message filter/translator traits and command-evaluator adapters.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

/// In-Game UI interface for managing game interface elements
pub trait InGameUI: SubsystemInterface + Send + Sync {
    /// Stop tracking a drawable object in the UI
    fn disregard_drawable(
        &mut self,
        drawable: &dyn Drawable,
    ) -> Result<(), Box<dyn std::error::Error>>;

    /// React to beacon changes so the HUD/radar can display the correct data.
    fn handle_beacon_notification(
        &mut self,
        _notification: &BeaconNotification,
        _logic_frame: u32,
    ) -> Result<(), Box<dyn std::error::Error>> {
        Ok(())
    }
}

/// Video player interface for playing cutscenes and videos
pub trait VideoPlayerInterface: SubsystemInterface + Send + Sync {
    // Video player methods would be defined here
    // For now it's just a marker trait
}

fn map_client_time_of_day_to_ini(time_of_day: TimeOfDay) -> IniTimeOfDay {
    match time_of_day {
        TimeOfDay::Morning => IniTimeOfDay::Morning,
        TimeOfDay::Afternoon => IniTimeOfDay::Afternoon,
        TimeOfDay::Evening => IniTimeOfDay::Evening,
        TimeOfDay::Night => IniTimeOfDay::Night,
    }
}
