//! Per-world runtime weather state and its save/load serde shape.
//!
//! Simulation-owned weather facts: the authored weather kind, intensity,
//! change timers, and script-driven visibility. C++ behavioral references:
//!
//! - `GlobalData.cpp:673` — `m_weather = WEATHER_NORMAL` constructor default.
//! - `W3DDevice/GameClient/WorldHeightMap.cpp:744-747` —
//!   `ParseWorldDictDataChunk` writes `TheWritableGlobalData->m_weather` when
//!   the world dict carries `TheKey_weather` (`WEATHER_NORMAL=0` /
//!   `WEATHER_SNOWY=1`).
//! - `ScriptActions.cpp` `doWeather` — `TheSnowManager->setVisible(showWeather)`;
//!   the host treats visibility as authored presentation intent and the
//!   receiving Client loan delivers the physical snow.
//! - `Object.cpp:3595-3605` plus GameData `ForceModelsToFollowWeather` —
//!   model-condition snow translation observes the world weather through
//!   [`RuntimeWeatherState::is_snowy`].
//!
//! Zero Hour weather is mostly cosmetic: no C++ system decrements the
//! duration or advances the change timer, and this port preserves that —
//! both timers are write/normalize/persist only. The serde shape of
//! [`RuntimeWeatherState`] *is* the on-disk weather snapshot layout
//! (`Code/Main/src/save_load/snapshot/terrain.rs` re-exports this type as
//! `WeatherSnapshot`): field declaration order is the positional bincode
//! order and the `weather_intensity` / `weather_duration` /
//! `next_weather_change` wire names must not change.

use game_engine::common::system::game_type::Weather;
use serde::{Deserialize, Serialize};

/// Legacy snapshots predate the visibility field; a missing `visible` wire
/// key decodes as the C++ default (snow shown).
fn default_visible() -> bool {
    true
}

/// Runtime weather state for one world.
///
/// Capture copies this state verbatim into the save; restore re-admits it
/// through [`RuntimeWeatherState::set_weather`], so stored values are
/// re-normalized on load exactly as scripted writes are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuntimeWeatherState {
    pub current_weather: String,
    #[serde(rename = "weather_intensity")]
    pub intensity: f32,
    #[serde(rename = "weather_duration")]
    pub duration_remaining: f32,
    #[serde(rename = "next_weather_change")]
    pub next_change_time: f32,
    #[serde(default = "default_visible")]
    pub visible: bool,
}

impl Default for RuntimeWeatherState {
    fn default() -> Self {
        Self {
            // C++ GlobalData::m_weather defaults to WEATHER_NORMAL.
            current_weather: "normal".to_string(),
            intensity: 0.0,
            duration_remaining: 0.0,
            next_change_time: 0.0,
            visible: true,
        }
    }
}

impl RuntimeWeatherState {
    /// World-model snow translation input: ASCII case-insensitive scan for a
    /// contiguous `snow` byte window anywhere in the weather name. Strings
    /// shorter than four bytes never match; interior words containing
    /// `snow` (`"snowplow"`) do.
    pub fn is_snowy(&self) -> bool {
        self.current_weather
            .as_bytes()
            .windows(b"snow".len())
            .any(|word| word.eq_ignore_ascii_case(b"snow"))
    }

    /// Visibility controls the renderer only. Snow and dust storms do not wet roads.
    pub fn rain_intensity(&self) -> f32 {
        if self.intensity > 0. && self.intensity.is_finite()
            && self.current_weather.split(|c: char| !c.is_ascii_alphabetic()).any(|word| {
                ["rain", "rainy", "rainstorm", "drizzle", "downpour", "thunderstorm"]
                    .iter().any(|kind| word.eq_ignore_ascii_case(kind))
            })
        {
            self.intensity.min(1.)
        } else {
            0.
        }
    }

    /// Scripted/authored weather write with host normalization: the name is
    /// trimmed and falls back to `"normal"` when empty, intensity is clamped
    /// to `[0, 1]`, and both timers floor at zero. Visibility is not part of
    /// a weather write and is preserved untouched.
    pub fn set_weather(
        &mut self,
        current_weather: impl Into<String>,
        intensity: f32,
        duration_remaining: f32,
        next_change_time: f32,
    ) {
        let mut weather = current_weather.into();
        weather = weather.trim().to_string();
        if weather.is_empty() {
            weather = "normal".to_string();
        }

        self.current_weather = weather;
        self.intensity = intensity.clamp(0.0, 1.0);
        self.duration_remaining = duration_remaining.max(0.0);
        self.next_change_time = next_change_time.max(0.0);
    }

    /// C++ `WorldHeightMap::ParseWorldDictDataChunk` writes `m_weather` when
    /// WorldInfo carries `TheKey_weather` (`WEATHER_NORMAL=0` /
    /// `WEATHER_SNOWY=1`). A missing key leaves the state untouched; unknown
    /// values fall back to the enum default (`Normal`). Intensity and both
    /// timers carry over — only the weather kind is replaced.
    pub fn apply_world_info_weather(&mut self, weather: Option<i32>) {
        let Some(weather) = weather else {
            return;
        };
        let name = match Weather::from_value(weather as u32).unwrap_or_default() {
            Weather::Normal => "normal",
            Weather::Snowy => "snowy",
        };
        let intensity = self.intensity;
        let duration_remaining = self.duration_remaining;
        let next_change_time = self.next_change_time;
        self.set_weather(name, intensity, duration_remaining, next_change_time);
    }

    /// Authored presentation intent; an explicit Client loan delivers physical snow.
    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rain_is_independent_of_visibility_and_snow() {
        let mut state = RuntimeWeatherState::default();
        state.visible = false;
        for name in ["normal", "Snowy", "Terrain", "Sandstorm"] {
            state.set_weather(name, 0.6, 0., 0.);
            assert_eq!(state.rain_intensity(), 0.);
        }
        state.set_weather("heavy_RAIN", 0.6, 0., 0.);
        assert_eq!(state.rain_intensity(), 0.6);
    }

    #[test]
    fn default_is_normal_zeroed_and_visible() {
        // C++ GlobalData.cpp:673 — m_weather = WEATHER_NORMAL.
        let state = RuntimeWeatherState::default();
        assert_eq!(state.current_weather, "normal");
        assert_eq!(state.intensity, 0.0);
        assert_eq!(state.duration_remaining, 0.0);
        assert_eq!(state.next_change_time, 0.0);
        assert!(state.visible);
    }

    #[test]
    fn set_weather_trims_name_and_preserves_interior_whitespace() {
        let mut state = RuntimeWeatherState::default();
        state.set_weather("  snowy  ", 0.5, 30.0, 60.0);
        assert_eq!(state.current_weather, "snowy");

        state.set_weather("\tlight snow flurries\n", 0.5, 30.0, 60.0);
        assert_eq!(state.current_weather, "light snow flurries");
    }

    #[test]
    fn set_weather_empty_after_trim_falls_back_to_normal() {
        let mut state = RuntimeWeatherState::default();
        state.set_weather("sandstorm", 0.5, 30.0, 60.0);
        assert_eq!(state.current_weather, "sandstorm");

        state.set_weather("", 0.5, 30.0, 60.0);
        assert_eq!(state.current_weather, "normal");

        state.set_weather("sandstorm", 0.5, 30.0, 60.0);
        state.set_weather("   \t\n  ", 0.5, 30.0, 60.0);
        assert_eq!(state.current_weather, "normal");
    }

    #[test]
    fn set_weather_clamps_intensity_into_unit_range() {
        let mut state = RuntimeWeatherState::default();
        state.set_weather("snowy", 1.5, 30.0, 60.0);
        assert_eq!(state.intensity, 1.0);

        state.set_weather("snowy", -0.5, 30.0, 60.0);
        assert_eq!(state.intensity, 0.0);

        state.set_weather("snowy", 0.5, 30.0, 60.0);
        assert_eq!(state.intensity, 0.5);
    }

    #[test]
    fn set_weather_floors_both_timers_at_zero() {
        let mut state = RuntimeWeatherState::default();
        state.set_weather("snowy", 0.5, -10.0, -20.0);
        assert_eq!(state.duration_remaining, 0.0);
        assert_eq!(state.next_change_time, 0.0);

        state.set_weather("snowy", 0.5, 90.0, 30.0);
        assert_eq!(state.duration_remaining, 90.0);
        assert_eq!(state.next_change_time, 30.0);
    }

    #[test]
    fn set_weather_does_not_touch_visibility() {
        let mut state = RuntimeWeatherState::default();
        state.set_visible(false);
        state.set_weather("snowy", 0.5, 30.0, 60.0);
        assert!(!state.visible);

        state.set_visible(true);
        state.set_weather("normal", 0.5, 30.0, 60.0);
        assert!(state.visible);
    }

    #[test]
    fn apply_world_info_weather_none_is_a_no_op() {
        let mut state = RuntimeWeatherState::default();
        state.set_weather("sandstorm", 0.7, 90.0, 30.0);
        let before = state.clone();
        state.apply_world_info_weather(None);
        assert_eq!(state, before);
    }

    #[test]
    fn apply_world_info_weather_maps_zero_and_one() {
        let mut state = RuntimeWeatherState::default();
        state.apply_world_info_weather(Some(1));
        assert_eq!(state.current_weather, "snowy");

        state.apply_world_info_weather(Some(0));
        assert_eq!(state.current_weather, "normal");
    }

    #[test]
    fn apply_world_info_weather_unknown_values_fall_back_to_normal() {
        // Rust hardening over the C++ raw `(Weather)` cast: out-of-range
        // values decode as the enum default. Pin the exact fallback,
        // including negative inputs wrapping through `as u32`.
        let mut state = RuntimeWeatherState::default();
        state.apply_world_info_weather(Some(1));
        assert_eq!(state.current_weather, "snowy");

        state.apply_world_info_weather(Some(2));
        assert_eq!(state.current_weather, "normal");

        state.apply_world_info_weather(Some(1));
        state.apply_world_info_weather(Some(-1));
        assert_eq!(state.current_weather, "normal");
    }

    #[test]
    fn apply_world_info_weather_preserves_intensity_and_timers() {
        let mut state = RuntimeWeatherState::default();
        state.set_weather("clear", 0.4, 90.0, 30.0);
        state.apply_world_info_weather(Some(1));
        assert_eq!(state.current_weather, "snowy");
        assert_eq!(state.intensity, 0.4);
        assert_eq!(state.duration_remaining, 90.0);
        assert_eq!(state.next_change_time, 30.0);
    }

    #[test]
    fn is_snowy_is_ascii_case_insensitive_substring_scan() {
        let mut state = RuntimeWeatherState::default();
        assert!(!state.is_snowy());

        for snowy in ["snowy", "SNOW", "snow", "Light SNoW flurries", "snowplow"] {
            state.set_weather(snowy, 0.5, 30.0, 60.0);
            assert!(state.is_snowy(), "{snowy} must read as snow");
        }

        for clear in ["normal", "sno", "sn", "sn ow", "sandstorm", ""] {
            state.set_weather(clear, 0.5, 30.0, 60.0);
            assert!(!state.is_snowy(), "{clear} must not read as snow");
        }
    }

    #[test]
    fn set_visible_flips_only_visibility() {
        let mut state = RuntimeWeatherState::default();
        state.set_weather("snowy", 0.5, 30.0, 60.0);
        let before = state.clone();

        state.set_visible(false);
        assert!(!state.visible);
        assert_eq!(state.current_weather, before.current_weather);
        assert_eq!(state.intensity, before.intensity);
        assert_eq!(state.duration_remaining, before.duration_remaining);
        assert_eq!(state.next_change_time, before.next_change_time);

        state.set_visible(true);
        assert!(state.visible);
    }

    #[test]
    fn serde_json_wire_shape_uses_legacy_snapshot_names_in_order() {
        // The positional bincode order is the struct declaration order; the
        // self-describing wire names are the legacy `WeatherSnapshot` keys.
        let mut state = RuntimeWeatherState::default();
        state.set_weather("snowy", 1.0, 2.0, 3.0);
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(
            json,
            concat!(
                "{\"current_weather\":\"snowy\",\"weather_intensity\":1.0,",
                "\"weather_duration\":2.0,\"next_weather_change\":3.0,",
                "\"visible\":true}"
            )
        );
    }

    #[test]
    fn serde_missing_visible_decodes_as_true() {
        let json = concat!(
            "{\"current_weather\":\"snowy\",\"weather_intensity\":0.5,",
            "\"weather_duration\":90.0,\"next_weather_change\":30.0}"
        );
        let state: RuntimeWeatherState = serde_json::from_str(json).unwrap();
        assert!(state.visible);
        assert_eq!(state.current_weather, "snowy");
        assert_eq!(state.intensity, 0.5);
        assert_eq!(state.duration_remaining, 90.0);
        assert_eq!(state.next_change_time, 30.0);
    }

    #[test]
    fn serde_roundtrip_preserves_state_verbatim() {
        // Capture copies raw values without re-normalizing; pin that the
        // duration/change timers persist exactly (no countdown exists).
        let mut state = RuntimeWeatherState::default();
        state.set_weather("sandstorm", 0.7, 90.0, 30.0);
        state.set_visible(false);
        let json = serde_json::to_string(&state).unwrap();
        let restored: RuntimeWeatherState = serde_json::from_str(&json).unwrap();
        assert_eq!(state, restored);
        assert_eq!(restored.duration_remaining, 90.0);
        assert_eq!(restored.next_change_time, 30.0);
    }
}
