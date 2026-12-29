//! Map weather, scripted overrides, and per-object snow conditions.
use super::{GameLogic, ObjectId, RuntimeWeatherState};

impl GameLogic {
    pub fn weather_state(&self) -> &RuntimeWeatherState {
        &self.battle.environment.weather_state
    }

    /// The sky above this world right now: the forecast for its seed and
    /// land, unless a map or script asked for something else.
    pub fn sky(&self) -> generals_sim::sky::Sky {
        self.sky_at(self.timing.frame)
    }

    pub(in crate::game_logic) fn sky_at(&self, frame: u32) -> generals_sim::sky::Sky {
        use generals_sim::sky::{Land, Sky};
        if !self.rules.motion_rules.enhanced() {
            return Sky::default();
        }
        let seed = self.timing.logic_base_seed;
        let sky = match &self.battle.environment.ground_surface {
            Some(ground) if !self.isInShellGame() => Sky::at(
                frame,
                seed,
                Land {
                    aridity: ground.aridity,
                    snowy: self.battle.environment.weather_state.is_snowy(),
                },
            ),
            _ => Sky::default(),
        };
        let asked = &self.battle.environment.weather_state;
        sky.authored(&asked.current_weather, asked.intensity)
    }

    /// Scripted/authored weather write. Normalization (trim/empty fallback,
    /// intensity clamp, timer floors) is owned by `generals_sim::weather`.
    pub fn set_weather_state(
        &mut self,
        current_weather: impl Into<String>,
        intensity: f32,
        duration_remaining: f32,
        next_change_time: f32,
    ) {
        self.battle.environment.weather_state.set_weather(
            current_weather,
            intensity,
            duration_remaining,
            next_change_time,
        );
    }

    /// C++ `WorldHeightMap::ParseWorldDictDataChunk` writes `m_weather` when
    /// WorldInfo carries `TheKey_weather` (`WEATHER_NORMAL=0` / `WEATHER_SNOWY=1`).
    pub fn apply_world_info_weather(&mut self, weather: Option<i32>) {
        self.battle
            .environment
            .weather_state
            .apply_world_info_weather(weather);
    }

    pub(super) fn apply_spawned_object_weather(&mut self, id: ObjectId, object_weather: i32) {
        let follow = self.lighting_rules().force_models_to_follow_weather;
        let world_is_snow = follow && self.battle.environment.weather_state.is_snowy();
        let snow = crate::game_logic::script_loader::resolve_object_weather_snow(
            object_weather,
            world_is_snow,
        );
        let snow_b = crate::game_logic::host_enum_table_residual::snow_model_bit();
        if let Some(created) = self.objects.get_mut(&id) {
            created.display.appearance.object_weather = object_weather;
            if snow {
                created.model_condition_bits |= 1u128 << snow_b;
            } else {
                created.model_condition_bits &= !(1u128 << snow_b);
            }
        }
    }

    /// Authored presentation intent; an explicit Client loan delivers physical snow.
    pub fn set_weather_visible(&mut self, visible: bool) {
        self.battle.environment.weather_state.set_visible(visible);
    }
}
