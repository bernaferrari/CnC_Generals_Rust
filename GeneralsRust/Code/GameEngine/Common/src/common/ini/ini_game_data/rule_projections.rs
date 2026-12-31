//! Private, per-session GameData rule projections parsed without global publication.

use super::*;

/// Effective GameData construction and production rules, owned by one session.
/// Saved-map admission reconstructs this projection from startup and the
/// pristine map's INI companions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProductionEnergyRules {
    pub penalty: f32,
    pub min_speed: f32,
    pub max_speed: f32,
    /// Signed CPP parseInt value; even zero/negative still permits the first tile.
    pub max_line_build_objects: i32,
    /// C++ GlobalData::m_baseValuePerSupplyBox.
    pub value_per_supply_box: i32,
}

impl Default for ProductionEnergyRules {
    fn default() -> Self {
        Self {
            penalty: 0.0,
            min_speed: 0.0,
            max_speed: 0.0,
            max_line_build_objects: 0,
            value_per_supply_box: 100,
        }
    }
}

impl ProductionEnergyRules {
    /// Parse actual GameData fields through the existing field table into
    /// private scratch. No global publication or OptionPreferences side effect.
    /// Other GameData fields are validated but outside this narrow projection.
    pub fn overlay_ini_text(self, contents: &str) -> Result<Self, String> {
        let mut draft = GlobalData::new();
        draft.economy.low_energy_penalty_modifier = self.penalty;
        draft.economy.min_low_energy_production_speed = self.min_speed;
        draft.economy.max_low_energy_production_speed = self.max_speed;
        draft.economy.max_line_build_objects = self.max_line_build_objects;
        draft.economy.base_value_per_supply_box = self.value_per_supply_box;
        let mut ini = INI::new();
        ini.with_inline_source(contents, |ini| {
            loop {
                ini.read_line()?;
                if ini.is_eof() {
                    break;
                }
                if ini
                    .get_next_token_or_null()
                    .is_some_and(|key| key.eq_ignore_ascii_case("GameData"))
                {
                    parse_game_data_block(ini, &mut draft)?;
                }
            }
            Ok(())
        })
        .map_err(|err| err.to_string())?;
        Ok(Self {
            penalty: draft.economy.low_energy_penalty_modifier,
            min_speed: draft.economy.min_low_energy_production_speed,
            max_speed: draft.economy.max_low_energy_production_speed,
            max_line_build_objects: draft.economy.max_line_build_objects,
            value_per_supply_box: draft.economy.base_value_per_supply_box,
        })
    }
}

/// Session combat history retention admitted from ordered GameData sources.
/// This projection uses the canonical GameData field parser without publishing
/// to the Common process-lifetime GlobalData singleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HistoricDamageLimitRules {
    pub frames: u32,
}
impl HistoricDamageLimitRules {
    pub fn overlay_ini_text(self, text: &str) -> Result<Self, String> {
        let mut draft = GlobalData::new();
        draft.physics.historic_damage_limit = self.frames;
        let mut ini = INI::new();
        ini.with_inline_source(text, |ini| {
            loop {
                ini.read_line()?;
                if ini.is_eof() {
                    break;
                }
                if ini
                    .get_next_token_or_null()
                    .is_some_and(|key| key.eq_ignore_ascii_case("GameData"))
                {
                    parse_game_data_block(ini, &mut draft)?;
                }
            }
            Ok(())
        })
        .map_err(|error| error.to_string())?;
        Ok(Self {
            frames: draft.physics.historic_damage_limit,
        })
    }
}

/// Sell refund percentage admitted from the ordered application GameData sources.
/// This projection uses the canonical GameData parser without publishing the
/// result to Common's process-lifetime GlobalData.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SellPercentageRules {
    pub percentage: f32,
}
impl Default for SellPercentageRules {
    fn default() -> Self {
        Self { percentage: 1.0 }
    }
}
impl SellPercentageRules {
    pub fn overlay_ini_text(self, text: &str) -> Result<Self, String> {
        let mut draft = GlobalData::new();
        draft.economy.sell_percentage = self.percentage;
        let mut ini = INI::new();
        ini.with_inline_source(text, |ini| {
            loop {
                ini.read_line()?;
                if ini.is_eof() {
                    break;
                }
                if ini
                    .get_next_token_or_null()
                    .is_some_and(|key| key.eq_ignore_ascii_case("GameData"))
                {
                    parse_game_data_block(ini, &mut draft)?;
                }
            }
            Ok(())
        })
        .map_err(|error| error.to_string())?;
        Ok(Self {
            percentage: draft.economy.sell_percentage,
        })
    }
}

/// Private startup GameData projection; never installs writable global data.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PromotionContentRules {
    pub animation_name: String,
    pub display_seconds: f32,
    pub rise_per_second: f32,
}
impl PromotionContentRules {
    pub fn overlay_ini_text(self, text: &str) -> Result<Self, String> {
        let mut draft = GlobalData::new();
        draft.markers.level_gain_animation_name = self.animation_name;
        draft.markers.level_gain_animation_display_time_in_seconds = self.display_seconds;
        draft.markers.level_gain_animation_z_rise_per_second = self.rise_per_second;
        let mut ini = INI::new();
        ini.with_inline_source(text, |ini| {
            loop {
                ini.read_line()?;
                if ini.is_eof() {
                    break;
                }
                if ini
                    .get_next_token_or_null()
                    .is_some_and(|key| key.eq_ignore_ascii_case("GameData"))
                {
                    parse_game_data_block(ini, &mut draft)?;
                }
            }
            Ok(())
        })
        .map_err(|error| error.to_string())?;
        Ok(Self {
            animation_name: draft.markers.level_gain_animation_name,
            display_seconds: draft.markers.level_gain_animation_display_time_in_seconds,
            rise_per_second: draft.markers.level_gain_animation_z_rise_per_second,
        })
    }
}

/// Drawable.cpp:3834 consults the receiving GameData. Distinguish an absent
/// block from an authored block with the C++ constructor default (false).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectHealthRules(Option<bool>);

impl ObjectHealthRules {
    pub fn overlay_ini_text(mut self, text: &str) -> Result<Self, String> {
        let mut draft = GlobalData::new();
        if let Some(show) = self.0 {
            draft.diagnostics.show_object_health = show;
        }
        let mut ini = INI::new();
        ini.with_inline_source(text, |ini| {
            loop {
                ini.read_line()?;
                if ini.is_eof() {
                    break;
                }
                if ini
                    .get_next_token_or_null()
                    .is_some_and(|key| key.eq_ignore_ascii_case("GameData"))
                {
                    parse_game_data_block(ini, &mut draft)?;
                    self.0 = Some(draft.diagnostics.show_object_health);
                }
            }
            Ok(())
        })
        .map_err(|err| err.to_string())?;
        Ok(self)
    }

    /// An installation without any GameData block uses the shipped
    /// GameData.ini value, ShowObjectHealth = Yes.
    pub fn visible(self) -> bool {
        self.0.unwrap_or(true)
    }
}
