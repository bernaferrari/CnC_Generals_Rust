//! FireSpreadUpdate and FlammableUpdate state and scheduling.
//!
//! C++:
//! - `FlammableUpdate` manages AFLAME / BURNED and `tryToIgnite` / `wouldIgnite`
//! - `FireSpreadUpdate` while AFLAME: spawn OCL embers + ignite closest flammable
//!   in `SpreadTryRange`, then sleep random `[MinSpreadDelay, MaxSpreadDelay]`
//!
//! Retail peels (`NatureProp.ini` Dogwood tree):
//! - FlameDamageLimit **2**, FlameDamageExpiration **2000**ms → **60**f
//! - BurnedDelay **2500**ms → **75**f, AflameDuration **3500**ms → **105**f
//! - MinSpreadDelay **1000**ms → **30**f, MaxSpreadDelay **2000**ms → **60**f
//! - SpreadTryRange **50**, OCLEmbers `OCL_BurningEmbers`
//!
//! Buildings with FlammableUpdate (oil derrick / black market / PUC) ignite
//! but do not carry FireSpreadUpdate unless the template is a tree.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Logic FPS residual.
pub const FIRE_SPREAD_LOGIC_FPS: f32 = 30.0;

/// Retail tree FlammableUpdate peels.
pub const TREE_FLAME_DAMAGE_LIMIT: f32 = 2.0;
/// C++ default FlameDamageExpiration = 2s → 60f (`LOGICFRAMES_PER_SECOND * 2`).
pub const TREE_FLAME_DAMAGE_EXPIRATION_MS: u32 = 2_000;
pub const TREE_FLAME_DAMAGE_EXPIRATION_FRAMES: u32 = 60;
pub const TREE_BURNED_DELAY_MS: u32 = 2_500;
pub const TREE_BURNED_DELAY_FRAMES: u32 = 75; // 2500ms
pub const TREE_AFLAME_DURATION_MS: u32 = 3_500;
pub const TREE_AFLAME_DURATION_FRAMES: u32 = 105; // 3500ms
/// Retail tree FlammableUpdate AflameDamageAmount residual.
pub const TREE_AFLAME_DAMAGE_AMOUNT: f32 = 5.0;
/// Retail tree FlammableUpdate AflameDamageDelay residual (msec).
pub const TREE_AFLAME_DAMAGE_DELAY_MS: u32 = 500;
/// AflameDamageDelay 500ms → 15 frames @ 30 FPS.
pub const TREE_AFLAME_DAMAGE_DELAY_FRAMES: u32 = 15;
pub const TREE_BURNING_SOUND: &str = "GenericFireMediumLoop";

/// Retail FireSpreadUpdate peels.
pub const TREE_MIN_SPREAD_DELAY_MS: u32 = 1_000;
pub const TREE_MIN_SPREAD_DELAY_FRAMES: u32 = 30;
pub const TREE_MAX_SPREAD_DELAY_MS: u32 = 2_000;
pub const TREE_MAX_SPREAD_DELAY_FRAMES: u32 = 60;
pub const TREE_SPREAD_TRY_RANGE: f32 = 50.0;
pub const TREE_OCL_EMBERS: &str = "OCL_BurningEmbers";

/// Module data for FlammableUpdate.
/// Matches C++ FlammableUpdate.cpp.
#[derive(Clone, Debug)]
pub struct FlammableUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Delay before object becomes "burned" (permanent state)
    pub burned_delay: generals_game_domain::primitives::UnsignedInt,
    /// Duration of aflame state
    pub aflame_duration: generals_game_domain::primitives::UnsignedInt,
    /// Delay between aflame damage ticks
    pub aflame_damage_delay: generals_game_domain::primitives::UnsignedInt,
    /// Damage dealt per aflame tick
    pub aflame_damage_amount: generals_game_domain::primitives::Real,
    /// Damage threshold to catch fire
    pub flame_damage_limit: generals_game_domain::primitives::Real,
    /// Time before flame damage threshold resets
    pub flame_damage_expiration_delay: generals_game_domain::primitives::UnsignedInt,
    /// C++ data includes this; audio playback is still handled by the sound runtime layer.
    pub burning_sound_name: game_engine::common::ascii_string::AsciiString,
}

impl Default for FlammableUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            burned_delay: 0,
            aflame_duration: 0,
            aflame_damage_delay: 0,
            aflame_damage_amount: 0.0,
            flame_damage_limit: 20.0,
            flame_damage_expiration_delay: 60, // 2 seconds at 30 FPS
            burning_sound_name: game_engine::common::ascii_string::AsciiString::new(),
        }
    }
}

impl ModuleData for FlammableUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}


impl FlammableUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, FLAMMABLE_UPDATE_FIELDS)
    }
}

fn parse_flammable_duration_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(generals_game_domain::primitives::UnsignedInt),
    tokens: &[&str],
) -> Result<(), INIError> {
    setter(INI::parse_duration_unsigned_int(flammable_required_value(tokens)?)?);
    Ok(())
}

fn parse_flammable_real_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(generals_game_domain::primitives::Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    setter(INI::parse_real(flammable_required_value(tokens)?)?);
    Ok(())
}

fn parse_flammable_int_as_real_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(generals_game_domain::primitives::Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    setter(INI::parse_int(flammable_required_value(tokens)?)? as generals_game_domain::primitives::Real);
    Ok(())
}

fn parse_flammable_ascii_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(game_engine::common::ascii_string::AsciiString),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = INI::parse_ascii_string(flammable_required_value(tokens)?)?;
    setter(game_engine::common::ascii_string::AsciiString::from(value.as_str()));
    Ok(())
}

fn flammable_required_value<'a>(tokens: &'a [&str]) -> Result<&'a str, INIError> {
    match tokens {
        ["=", value, ..] => Ok(*value),
        [value, ..] if *value != "=" => Ok(*value),
        _ => Err(INIError::InvalidData),
    }
}

const FLAMMABLE_UPDATE_FIELDS: &[FieldParse<FlammableUpdateModuleData>] = &[
    FieldParse {
        token: "BurnedDelay",
        parse: |ini, data, tokens| {
            parse_flammable_duration_field(ini, &mut |v| data.burned_delay = v, tokens)
        },
    },
    FieldParse {
        token: "AflameDuration",
        parse: |ini, data, tokens| {
            parse_flammable_duration_field(ini, &mut |v| data.aflame_duration = v, tokens)
        },
    },
    FieldParse {
        token: "AflameDamageDelay",
        parse: |ini, data, tokens| {
            parse_flammable_duration_field(ini, &mut |v| data.aflame_damage_delay = v, tokens)
        },
    },
    FieldParse {
        token: "AflameDamageAmount",
        parse: |ini, data, tokens| {
            parse_flammable_int_as_real_field(ini, &mut |v| data.aflame_damage_amount = v, tokens)
        },
    },
    FieldParse {
        token: "BurningSoundName",
        parse: |ini, data, tokens| {
            parse_flammable_ascii_field(ini, &mut |v| data.burning_sound_name = v, tokens)
        },
    },
    FieldParse {
        token: "FlameDamageLimit",
        parse: |ini, data, tokens| {
            parse_flammable_real_field(ini, &mut |v| data.flame_damage_limit = v, tokens)
        },
    },
    FieldParse {
        token: "FlameDamageExpiration",
        parse: |ini, data, tokens| {
            parse_flammable_duration_field(ini, &mut |v| data.flame_damage_expiration_delay = v, tokens)
        },
    },
];

/// Module data for FireSpreadUpdate
/// Matches C++ FireSpreadUpdate.cpp
#[derive(Debug, Clone)]
pub struct FireSpreadUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Object creation list for ember effects, kept as the authored name —
    /// the store keys by authored string, which a numeric NameKey cannot
    /// recover once the catalog moves.
    pub ocl_embers: Option<Arc<str>>,
    /// Minimum delay between spread attempts (frames)
    pub min_spread_try_delay: u32,
    /// Maximum delay between spread attempts (frames)
    pub max_spread_try_delay: u32,
    /// Range within which fire can spread
    pub spread_try_range: f32,
}

impl Default for FireSpreadUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            ocl_embers: None,
            min_spread_try_delay: 0,
            max_spread_try_delay: 0,
            spread_try_range: 0.0,
        }
    }
}

impl ModuleData for FireSpreadUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}


impl FireSpreadUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, FIRE_SPREAD_UPDATE_FIELDS)
    }
}

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_ocl_embers(
    _ini: &mut INI,
    data: &mut FireSpreadUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let name = first_value_token(tokens)?;
    data.ocl_embers = if name.eq_ignore_ascii_case("None") {
        None
    } else {
        // Preserve name-key allocation order without storing the local key.
        let _ = NameKeyGenerator::name_to_key(name);
        Some(Arc::from(name))
    };
    Ok(())
}

fn parse_min_spread_delay(
    _ini: &mut INI,
    data: &mut FireSpreadUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_spread_try_delay = INI::parse_duration_unsigned_int(first_value_token(tokens)?)?;
    Ok(())
}

fn parse_max_spread_delay(
    _ini: &mut INI,
    data: &mut FireSpreadUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_spread_try_delay = INI::parse_duration_unsigned_int(first_value_token(tokens)?)?;
    Ok(())
}

fn parse_spread_try_range(
    _ini: &mut INI,
    data: &mut FireSpreadUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.spread_try_range = INI::parse_real(first_value_token(tokens)?)?;
    Ok(())
}

const FIRE_SPREAD_UPDATE_FIELDS: &[FieldParse<FireSpreadUpdateModuleData>] = &[
    FieldParse {
        token: "OCLEmbers",
        parse: parse_ocl_embers,
    },
    FieldParse {
        token: "MinSpreadDelay",
        parse: parse_min_spread_delay,
    },
    FieldParse {
        token: "MaxSpreadDelay",
        parse: parse_max_spread_delay,
    },
    FieldParse {
        token: "SpreadTryRange",
        parse: parse_spread_try_range,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostFlammableState {
    Normal,
    Aflame,
    Burned,
}

impl Default for HostFlammableState {
    fn default() -> Self {
        Self::Normal
    }
}

/// Combined FlammableUpdate + FireSpreadUpdate residual state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostFireSpreadData {
    pub state: HostFlammableState,
    pub flame_damage_accum: f32,
    /// Remaining flame threshold (C++ `m_flameDamageLimit`).
    pub flame_damage_limit: f32,
    /// Authored FlameDamageLimit (C++ `m_flameDamageLimitData`).
    #[serde(default = "default_flame_damage_limit_data")]
    pub flame_damage_limit_data: f32,
    /// FlameDamageExpiration in frames (C++ default 60).
    #[serde(default = "default_flame_damage_expiration")]
    pub flame_damage_expiration: u32,
    /// C++ `m_lastFlameDamageDealt`.
    #[serde(default)]
    pub last_flame_damage_dealt: u32,
    pub aflame_end_frame: u32,
    pub burned_end_frame: u32,
    pub next_spread_frame: u32,
    pub min_spread_delay: u32,
    pub max_spread_delay: u32,
    pub spread_try_range: f32,
    pub aflame_duration: u32,
    pub burned_delay: u32,
    pub active: bool,
    pub spread_enabled: bool,
    /// C++ FlammableUpdateModuleData::m_aflameDamageAmount.
    #[serde(default = "default_aflame_damage_amount")]
    pub aflame_damage_amount: f32,
    /// C++ FlammableUpdateModuleData::m_aflameDamageDelay (frames).
    #[serde(default = "default_aflame_damage_delay")]
    pub aflame_damage_delay: u32,
    /// C++ FlammableUpdate::m_damageEndFrame.
    #[serde(default)]
    pub damage_end_frame: u32,
    /// C++ BurningSoundName / startBurningSound.
    #[serde(default = "default_burning_sound_name")]
    pub burning_sound_name: String,
    /// C++ FireSpreadUpdateModuleData::m_oclEmbers.
    #[serde(default = "default_ocl_embers")]
    pub ocl_embers: String,
    /// OBJECT_STATUS_BURNED + MODELCONDITION_SMOLDERING while still AFLAME.
    #[serde(default)]
    pub smoldering: bool,
    /// C++ BodyModule::setAflame.
    #[serde(default)]
    pub body_aflame: bool,
    /// Live playback receipt. FlammableUpdate::xfer omits m_audioHandle.
    #[serde(skip)]
    pub burning_sound_active: bool,
}

fn default_aflame_damage_amount() -> f32 {
    TREE_AFLAME_DAMAGE_AMOUNT
}

fn default_aflame_damage_delay() -> u32 {
    TREE_AFLAME_DAMAGE_DELAY_FRAMES
}

fn default_flame_damage_limit_data() -> f32 {
    TREE_FLAME_DAMAGE_LIMIT
}

fn default_flame_damage_expiration() -> u32 {
    TREE_FLAME_DAMAGE_EXPIRATION_FRAMES
}

fn default_burning_sound_name() -> String {
    TREE_BURNING_SOUND.to_string()
}

fn default_ocl_embers() -> String {
    TREE_OCL_EMBERS.to_string()
}

impl Default for HostFireSpreadData {
    fn default() -> Self {
        Self::tree_default()
    }
}

impl HostFireSpreadData {
    pub fn tree_default() -> Self {
        Self {
            state: HostFlammableState::Normal,
            flame_damage_accum: 0.0,
            flame_damage_limit: TREE_FLAME_DAMAGE_LIMIT,
            flame_damage_limit_data: TREE_FLAME_DAMAGE_LIMIT,
            flame_damage_expiration: TREE_FLAME_DAMAGE_EXPIRATION_FRAMES,
            last_flame_damage_dealt: 0,
            aflame_end_frame: 0,
            burned_end_frame: 0,
            next_spread_frame: u32::MAX,
            min_spread_delay: TREE_MIN_SPREAD_DELAY_FRAMES,
            max_spread_delay: TREE_MAX_SPREAD_DELAY_FRAMES,
            spread_try_range: TREE_SPREAD_TRY_RANGE,
            aflame_duration: TREE_AFLAME_DURATION_FRAMES,
            burned_delay: TREE_BURNED_DELAY_FRAMES,
            active: true,
            spread_enabled: true,
            aflame_damage_amount: TREE_AFLAME_DAMAGE_AMOUNT,
            aflame_damage_delay: TREE_AFLAME_DAMAGE_DELAY_FRAMES,
            damage_end_frame: 0,
            burning_sound_name: TREE_BURNING_SOUND.to_string(),
            ocl_embers: TREE_OCL_EMBERS.to_string(),
            smoldering: false,
            body_aflame: false,
            burning_sound_active: false,
        }
    }

    /// C++ `wouldIgnite`: normal and not already aflame/burned.
    pub fn would_ignite(&self) -> bool {
        self.active && matches!(self.state, HostFlammableState::Normal)
    }

    /// Standalone compatibility for `tryToIgnite` fixtures. Production owners
    /// use the Body callback continuation before committing ignition.
    #[cfg(test)]
    fn try_to_ignite(&mut self, current_frame: u32) -> bool {
        if !self.would_ignite() {
            return false;
        }
        self.burning_sound_active = false;
        self.start_fire_spreading_with_draw(current_frame, |minimum, _| minimum);
        self.finish_ignition(current_frame);
        true
    }

    /// Standalone compatibility startFireSpreading. Production owners call
    /// the `with_random` form at the receiving callback boundary.
    pub fn start_fire_spreading_with_draw(
        &mut self,
        current_frame: u32,
        draw: impl FnOnce(i32, i32) -> i32,
    ) {
        if self.spread_enabled {
            let delay = self.calc_next_spread_delay(draw);
            self.next_spread_frame = current_frame.saturating_add(delay);
        }
    }

    /// Receiving production path; preserves one inclusive logic draw at the
    /// original startFireSpreading point on this world's stream.
    pub fn start_fire_spreading_with_random(
        &mut self,
        current_frame: u32,
        random: &game_engine::common::random_value::SessionRandom,
    ) {
        if self.spread_enabled {
            self.next_spread_frame =
                current_frame.saturating_add(self.calc_next_spread_delay_with_random(random));
        }
    }

    /// Commit FlammableUpdate state/timers after the receiving visual callback.
    pub fn finish_ignition(&mut self, current_frame: u32) {
        self.state = HostFlammableState::Aflame;
        self.smoldering = false;
        self.body_aflame = true;
        self.aflame_end_frame = current_frame.saturating_add(self.aflame_duration);
        // C++: `m_burnedEndFrame = burnedDelay ? now + burnedDelay : 0` (0 = never).
        self.burned_end_frame = if self.burned_delay > 0 {
            current_frame.saturating_add(self.burned_delay)
        } else {
            0
        };
        self.damage_end_frame = if self.aflame_damage_delay > 0 {
            current_frame.saturating_add(self.aflame_damage_delay)
        } else {
            0
        };
    }
    /// Standalone convenience API. Production Object damage uses
    /// `apply_flame_damage_before_ignite` and the receiving Body callback.
    #[cfg(test)]
    fn apply_flame_damage(&mut self, amount: f32, current_frame: u32) -> bool {
        let can_accumulate = self.would_ignite();
        if self.apply_flame_damage_before_ignite(amount, current_frame, can_accumulate) {
            return self.try_to_ignite(current_frame);
        }
        false
    }

    /// Update flame accumulation without committing FS_AFLAME. The receiving
    /// Object must run status/Body/model/audio callbacks before finalization.
    /// `can_accumulate` carries the caller's Object status check: C++ tests
    /// OBJECT_STATUS_AFLAME/BURNED after the threshold reset and timestamp,
    /// so a status-burned object still records the hit without accumulating.
    pub fn apply_flame_damage_before_ignite(
        &mut self,
        amount: f32,
        current_frame: u32,
        can_accumulate: bool,
    ) -> bool {
        // The original compares an unsigned frame difference, including
        // before the first expiration window has elapsed.
        if current_frame.wrapping_sub(self.flame_damage_expiration) > self.last_flame_damage_dealt {
            self.flame_damage_limit = self.flame_damage_limit_data;
            self.flame_damage_accum = 0.0;
        }
        self.last_flame_damage_dealt = current_frame;
        if !can_accumulate {
            return false;
        }
        let dealt = amount.max(0.0);
        self.flame_damage_accum += dealt;
        self.flame_damage_limit -= dealt;
        self.flame_damage_limit <= 0.0 && self.would_ignite()
    }

    /// Standalone compatibility draw. Receiving GameLogic code uses the
    /// explicit-session variant below.
    fn calc_next_spread_delay(&self, draw: impl FnOnce(i32, i32) -> i32) -> u32 {
        let lo = self.min_spread_delay as i32;
        let hi = self.max_spread_delay.max(self.min_spread_delay) as i32;
        draw(lo, hi).max(1) as u32
    }

    /// C++ `GameLogicRandomValue(MinSpreadDelay, MaxSpreadDelay)` — one draw,
    /// inclusive, unsigned result floored at 1 frame.
    pub fn calc_next_spread_delay_with_random(
        &self,
        random: &game_engine::common::random_value::SessionRandom,
    ) -> u32 {
        let delay =
            random.next_int(self.min_spread_delay as i32, self.max_spread_delay as i32) as u32;
        delay.max(1)
    }

    /// Read the saved flame budget without mutating the authored ignition
    /// timer or consuming random numbers. Residual warmth fades between hits.
    pub fn heat_at(&self, frame: u32) -> f32 {
        if self.is_aflame() {
            return 1.;
        }
        if !self.would_ignite() || self.flame_damage_limit_data <= 0. || self.flame_damage_expiration == 0 {
            return 0.;
        }
        let age = frame.wrapping_sub(self.last_flame_damage_dealt);
        let remaining = self.flame_damage_expiration.saturating_sub(age);
        (self.flame_damage_accum / self.flame_damage_limit_data).clamp(0., 1.)
            * (remaining as f32 / self.flame_damage_expiration as f32)
    }

    pub fn is_aflame(&self) -> bool {
        matches!(self.state, HostFlammableState::Aflame)
    }

    /// Per-frame flammable status progression (`FlammableUpdate.cpp:105-145`).
    pub fn tick_flammable(&mut self, current_frame: u32) -> FlammableTickResult {
        let aflame_damage = self.begin_tick_flammable(current_frame);
        FlammableTickResult {
            aflame_damage,
            ..self.finish_tick_flammable(current_frame)
        }
    }

    /// FlammableUpdate.cpp:113–117 runs damage before the burned/end timers.
    pub fn begin_tick_flammable(&mut self, current_frame: u32) -> f32 {
        if self.is_aflame() && self.damage_end_frame != 0 && current_frame >= self.damage_end_frame
        {
            self.damage_end_frame = current_frame.saturating_add(self.aflame_damage_delay.max(1));
            self.aflame_damage_amount
        } else {
            0.0
        }
    }

    /// C++ FlammableUpdate::update burned/end timer phase, after doAflameDamage.
    pub fn finish_tick_flammable(&mut self, current_frame: u32) -> FlammableTickResult {
        let object_burned = self.smoldering;
        self.finish_tick_flammable_with_burned_status(current_frame, object_burned)
    }

    /// The C++ expiry branch reads Object::BURNED independently of the
    /// FlammableUpdate module's private state.
    pub fn finish_tick_flammable_with_burned_status(
        &mut self,
        current_frame: u32,
        object_burned: bool,
    ) -> FlammableTickResult {
        let mut r = FlammableTickResult::default();
        match self.state {
            HostFlammableState::Normal => {}
            HostFlammableState::Aflame => {
                r.aflame = true;
                // Independent burned timer: BURNED + SMOLDERING while still AFLAME.
                if self.burned_end_frame != 0 && current_frame >= self.burned_end_frame {
                    r.smoldering = true;
                    if !self.smoldering {
                        self.smoldering = true;
                        r.became_smoldering = true;
                    }
                }
                if self.aflame_end_frame != 0 && current_frame >= self.aflame_end_frame {
                    self.body_aflame = false;
                    if self.burning_sound_active {
                        r.stop_burning_sound = true;
                        self.burning_sound_active = false;
                    }
                    r.aflame = false;
                    if r.smoldering || object_burned {
                        self.state = HostFlammableState::Burned;
                        r.became_burned = true;
                        r.burned = true;
                    } else {
                        self.state = HostFlammableState::Normal;
                        r.returned_to_normal = true;
                    }
                }
            }
            HostFlammableState::Burned => {
                r.burned = true;
                r.smoldering = self.smoldering;
            }
        }
        r
    }

    /// Standalone compatibility update. Production schedules after its effects.
    #[cfg(test)]
    fn tick_spread(&mut self, current_frame: u32) -> SpreadTickResult {
        if !self.is_aflame() || !self.spread_due(current_frame) {
            return SpreadTickResult::default();
        }
        let delay = self.calc_next_spread_delay(|minimum, _| minimum);
        self.finish_spread_tick(current_frame, delay)
    }

    /// C++ schedules the next wake after creating embers and igniting a target.
    pub fn schedule_next_spread_with_random(
        &mut self,
        current_frame: u32,
        random: &game_engine::common::random_value::SessionRandom,
    ) {
        let delay = self.calc_next_spread_delay_with_random(random);
        self.next_spread_frame = current_frame.saturating_add(delay);
    }

    /// Due-clock predicate only — `u32::MAX` is the Forever sentinel an
    /// extinguished source is retired to. The original gates the wake on the
    /// Object's AFLAME status bit, not the private module state.
    pub fn spread_due(&self, current_frame: u32) -> bool {
        self.spread_enabled
            && self.next_spread_frame != u32::MAX
            && current_frame >= self.next_spread_frame
    }

    /// C++ FlammableUpdate work this frame still owes the clock: pending DOT,
    /// a smoldering transition, or the aflame-end transition. Authored
    /// ignition queues the burning sound synchronously
    /// (`Object::complete_flammable_ignition`), so a sleeping sound is not
    /// part of the predicate.
    pub fn flammable_due(&self, frame: u32) -> bool {
        // C++ calcSleepTime gates every timer behind a future nonzero aflame
        // end frame. At zero duration the module sleeps forever, even when
        // DOT or BurnedDelay deadlines were also authored.
        self.is_aflame()
            && self.aflame_duration > 0
            && ((self.damage_end_frame != 0 && frame >= self.damage_end_frame)
                || (!self.smoldering
                    && self.burned_end_frame != 0
                    && frame >= self.burned_end_frame)
                || (self.aflame_end_frame != 0 && frame >= self.aflame_end_frame))
    }

    #[cfg(test)]
    fn finish_spread_tick(&mut self, current_frame: u32, delay: u32) -> SpreadTickResult {
        let mut r = SpreadTickResult::default();
        r.try_spread = true;
        r.spawn_embers = !self.ocl_embers.is_empty();
        self.next_spread_frame = current_frame.saturating_add(delay);
        r
    }
}

#[derive(Debug, Clone, Default)]
pub struct FlammableTickResult {
    pub aflame: bool,
    pub burned: bool,
    pub became_burned: bool,
    /// C++ burned timer: SMOLDERING while still AFLAME.
    pub smoldering: bool,
    pub became_smoldering: bool,
    /// Aflame ended without BURNED — object can catch fire again.
    pub returned_to_normal: bool,
    pub stop_burning_sound: bool,
    /// C++ FlammableUpdate::doAflameDamage amount this frame (0 = none).
    pub aflame_damage: f32,
}

#[cfg(test)]
#[derive(Debug, Clone, Default)]
struct SpreadTickResult {
    pub try_spread: bool,
    pub spawn_embers: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ocl_embers_stores_the_authored_name() {
        let mut data = FireSpreadUpdateModuleData::default();
        let mut ini = INI::new();
        parse_ocl_embers(&mut ini, &mut data, &["=", "CustomEmberList"]).unwrap();
        assert_eq!(data.ocl_embers.as_deref(), Some("CustomEmberList"));
    }

    #[test]
    fn flame_damage_ignites_and_spreads() {
        let mut d = HostFireSpreadData::tree_default();
        assert!(d.would_ignite());
        // Frame 60: `60 - expiration(60) == 0 <= last`, so neither hit resets.
        assert!(!d.apply_flame_damage(1.0, 60));
        assert!(d.apply_flame_damage(1.0, 60)); // limit 2
        assert!(d.is_aflame());
        assert!(!d.would_ignite());
        d.next_spread_frame = 10;
        let s = d.tick_spread(10);
        assert!(s.try_spread);
        assert!(s.spawn_embers);
        assert!(d.next_spread_frame > 10);
    }

    #[test]
    fn flame_damage_expiration_resets_threshold() {
        // C++ FlammableUpdate.cpp:82-88 — spaced hits do not accumulate.
        let mut d = HostFireSpreadData::tree_default();
        assert!(!d.apply_flame_damage(1.0, 0));
        assert!(!d.apply_flame_damage(1.0, 90)); // 3s later, threshold reset
        assert!(!d.is_aflame());
        assert!(d.apply_flame_damage(1.0, 91));
        assert!(d.is_aflame());
    }

    #[test]
    fn smoldering_while_aflame_then_burned() {
        // Trees: BurnedDelay 75f, AflameDuration 105f.
        let mut d = HostFireSpreadData::tree_default();
        assert!(d.try_to_ignite(0));
        assert_eq!(d.burned_end_frame, TREE_BURNED_DELAY_FRAMES);
        assert_eq!(d.aflame_end_frame, TREE_AFLAME_DURATION_FRAMES);
        let r75 = d.tick_flammable(TREE_BURNED_DELAY_FRAMES);
        assert!(r75.became_smoldering);
        assert!(r75.smoldering);
        assert!(d.is_aflame());
        assert!(d.body_aflame);
        let r105 = d.tick_flammable(TREE_AFLAME_DURATION_FRAMES);
        assert!(r105.became_burned);
        assert!(matches!(d.state, HostFlammableState::Burned));
        assert!(!d.body_aflame);
        assert!(!d.would_ignite());
    }

    #[test]
    fn aflame_without_burned_delay_returns_to_normal() {
        let mut d = HostFireSpreadData {
            burned_delay: 0,
            spread_enabled: false,
            ..HostFireSpreadData::tree_default()
        };
        assert_eq!(d.burned_delay, 0);
        assert!(d.try_to_ignite(0));
        assert_eq!(d.burned_end_frame, 0);
        d.aflame_end_frame = 5;
        let r = d.tick_flammable(5);
        assert!(r.returned_to_normal);
        assert!(!r.became_burned);
        assert!(matches!(d.state, HostFlammableState::Normal));
        assert!(d.would_ignite());
    }

    #[test]
    fn zero_duration_end_sleeps_forever_even_with_other_timer_deadlines() {
        let mut sleeping = HostFireSpreadData::tree_default();
        sleeping.aflame_duration = 0;
        sleeping.burned_delay = 4;
        sleeping.aflame_damage_delay = 3;
        assert!(sleeping.try_to_ignite(17));
        assert_eq!(sleeping.aflame_end_frame, 17);
        assert!(!sleeping.flammable_due(17));
        assert!(!sleeping.flammable_due(18));
        assert!(!sleeping.flammable_due(20));
        assert!(!sleeping.flammable_due(21));
        assert!(sleeping.is_aflame());
    }

    #[test]
    fn aflame_expiry_uses_object_burned_bit_even_without_private_smoldering() {
        let mut d = HostFireSpreadData::tree_default();
        assert!(d.try_to_ignite(0));
        d.aflame_end_frame = 5;
        assert!(!d.smoldering);
        let r = d.finish_tick_flammable_with_burned_status(5, true);
        assert!(r.became_burned);
        assert!(!r.returned_to_normal);
        assert!(matches!(d.state, HostFlammableState::Burned));
    }

    #[test]
    fn active_burning_sound_stops_on_extinction() {
        let mut d = HostFireSpreadData::tree_default();
        assert!(d.try_to_ignite(0));
        d.burning_sound_active = true;
        assert!(!d.tick_flammable(1).stop_burning_sound);
        d.aflame_end_frame = 5;
        d.smoldering = true;
        let r5 = d.tick_flammable(5);
        assert!(r5.stop_burning_sound);
        assert!(!d.burning_sound_active);
    }

    #[test]
    fn aflame_dot_applies_after_damage_delay() {
        let mut d = HostFireSpreadData::tree_default();
        assert!(d.try_to_ignite(0));
        assert_eq!(d.damage_end_frame, TREE_AFLAME_DAMAGE_DELAY_FRAMES);
        let r0 = d.tick_flammable(0);
        assert_eq!(r0.aflame_damage, 0.0);
        let r = d.tick_flammable(TREE_AFLAME_DAMAGE_DELAY_FRAMES);
        assert!((r.aflame_damage - TREE_AFLAME_DAMAGE_AMOUNT).abs() < 0.001);
        assert!(d.is_aflame());
    }

    #[test]
    fn spread_delay_follows_the_logic_draw_across_the_authored_range() {
        // FireSpreadUpdate: GameLogicRandomValue(MinSpreadDelay, MaxSpreadDelay).
        let d = HostFireSpreadData::tree_default();
        let random = game_engine::common::random_value::SessionRandom::default();
        let reference = game_engine::common::random_value::SessionRandom::default();
        for _ in 0..8 {
            let expected = reference.next_int(
                TREE_MIN_SPREAD_DELAY_FRAMES as i32,
                TREE_MAX_SPREAD_DELAY_FRAMES as i32,
            );
            assert_eq!(
                d.calc_next_spread_delay_with_random(&random),
                expected as u32
            );
            assert_eq!(
                random.seed_words(),
                reference.seed_words(),
                "one draw per delay"
            );
        }
    }

    #[test]
    fn flammable_field_parsers_use_cpp_ini_token_handling() {
        let mut ini = INI::new();
        let mut data = FlammableUpdateModuleData::default();

        parse_flammable_duration_field(&mut ini, &mut |v| data.burned_delay = v, &["=", "1000ms"]).unwrap();
        parse_flammable_duration_field(&mut ini, &mut |v| data.aflame_duration = v, &["=", "2s"]).unwrap();
        parse_flammable_duration_field(
            &mut ini,
            &mut |v| data.aflame_damage_delay = v,
            &["=", "500ms"],
        )
        .unwrap();
        parse_flammable_int_as_real_field(
            &mut ini,
            &mut |v| data.aflame_damage_amount = v,
            &["=", "7"],
        )
        .unwrap();
        parse_flammable_ascii_field(
            &mut ini,
            &mut |v| data.burning_sound_name = v,
            &["=", "FireLoop"],
        )
        .unwrap();
        parse_flammable_real_field(
            &mut ini,
            &mut |v| data.flame_damage_limit = v,
            &["=", "42.5"],
        )
        .unwrap();
        parse_flammable_duration_field(
            &mut ini,
            &mut |v| data.flame_damage_expiration_delay = v,
            &["=", "3s"],
        )
        .unwrap();

        assert_eq!(
            data.burned_delay,
            INI::parse_duration_unsigned_int("1000ms").unwrap()
        );
        assert_eq!(
            data.aflame_duration,
            INI::parse_duration_unsigned_int("2s").unwrap()
        );
        assert_eq!(
            data.aflame_damage_delay,
            INI::parse_duration_unsigned_int("500ms").unwrap()
        );
        assert_eq!(data.aflame_damage_amount, 7.0);
        assert_eq!(data.burning_sound_name.as_str(), "FireLoop");
        assert_eq!(data.flame_damage_limit, 42.5);
        assert_eq!(
            data.flame_damage_expiration_delay,
            INI::parse_duration_unsigned_int("3s").unwrap()
        );
    }

    #[test]
    fn flammable_field_parsers_reject_missing_values() {
        let mut ini = INI::new();
        let mut duration = 0;
        let mut real = 0.0;
        let mut text = game_engine::common::ascii_string::AsciiString::new();

        let duration_err =
            parse_flammable_duration_field(&mut ini, &mut |v| duration = v, &["="]).unwrap_err();
        let real_err = parse_flammable_real_field(&mut ini, &mut |v| real = v, &["="]).unwrap_err();
        let int_err = parse_flammable_int_as_real_field(&mut ini, &mut |v| real = v, &["="]).unwrap_err();
        let ascii_err = parse_flammable_ascii_field(&mut ini, &mut |v| text = v, &["="]).unwrap_err();

        assert!(matches!(duration_err, INIError::InvalidData));
        assert!(matches!(real_err, INIError::InvalidData));
        assert!(matches!(int_err, INIError::InvalidData));
        assert!(matches!(ascii_err, INIError::InvalidData));
        assert_eq!(duration, 0);
        assert_eq!(real, 0.0);
        assert_eq!(text.as_str(), "");
    }
}

#[test]
fn residual_heat_uses_saved_damage_and_expires_without_ticking() {
    let mut fire = HostFireSpreadData::tree_default();
    fire.flame_damage_limit_data = 10.;
    fire.flame_damage_expiration = 20;
    fire.last_flame_damage_dealt = 100;
    fire.flame_damage_accum = 5.;
    assert_eq!(fire.heat_at(100), 0.5);
    assert_eq!(fire.heat_at(110), 0.25);
    assert_eq!(fire.heat_at(120), 0.);
    assert_eq!(fire.flame_damage_accum, 5.);
}
