// Route legacy ScriptEngine event entry points through the simulation owner.

impl ScriptEngine {

    pub(crate) fn notify_of_acquired_science(&self, player: usize, science: ScienceType) {
        self.runtime.events().record_science(player, science);
    }

    pub(super) fn standalone_audio_duration_ms(&self, name: &str) -> f32 {
        self.owning_world_services().map_or(0.0, |world| {
            let event = game_engine::common::audio::AudioEventRts::with_event_name(name);
            TheAudio::of(&world).get_audio_length_ms(&event)
        })
    }
}
