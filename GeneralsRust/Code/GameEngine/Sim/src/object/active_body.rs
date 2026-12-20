//! Plain-data ActiveBody ledger owned by one simulated object.
//!
//! C++ `ActiveBody` mixes this small serde-able ledger with object identity,
//! damage dispatch, armor/FX lookup, particle systems, and visual callbacks.
//! This type owns only the object-local plain data. Host `Object` code keeps
//! identity-bearing attacker state and all execution/dispatch behavior.
//!
//! Behavioral references: `ActiveBody.cpp:138-164` (construction),
//! `ActiveBody.cpp:1509-1562` (xfer ledger), and
//! `SubdualDamageHelper.cpp:16-20,80-92` (heal countdown ownership).

use serde::{Deserialize, Serialize};

use super::body::Health;
use super::BodyDamageType;
use crate::damage::CombatDamage;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Mutable ActiveBody ledger for one object.
///
/// Field names intentionally match the legacy Main `Object` fields. Stage 1
/// embeds this owner behind a compatibility facade, so `object.health`,
/// `object.body_damage_state`, and the other legacy field paths keep their
/// existing meaning instead of being renamed to C++ member spellings.
///
/// `max_health` deliberately remains a legacy fallback mirror next to
/// `health.maximum`; ActiveBody damage execution owns the rules for when the
/// fallback is consulted. This type stores both values and does not try to
/// consolidate them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveBodyLedger {
    /// C++ `ActiveBody::m_currentHealth` and `m_maxHealth` body-store pair.
    pub health: Health,
    /// C++ `ActiveBody::m_prevHealth`.
    #[serde(default)]
    pub previous_health: f32,
    /// C++ `ActiveBody::m_initialHealth`. Distinct from current maximum:
    /// `setMaxHealth` overwrites it while `setInitialHealth` does not.
    #[serde(default)]
    pub initial_health: f32,
    /// Legacy host fallback maximum used when the body-store maximum is zero.
    /// Do not treat this as a second authoritative maximum.
    pub max_health: f32,
    /// C++ `ActiveBody::m_curDamageState` (`BodyDamageType` ordinal identity).
    #[serde(default)]
    pub body_damage_state: BodyDamageType,

    /// C++ `ActiveBody::m_currentSubdualDamage`.
    #[serde(default)]
    pub subdual_damage: f32,
    /// C++ `ActiveBodyModuleData::m_subdualDamageCap`. Zero means the body
    /// cannot be subdued.
    #[serde(default)]
    pub subdual_damage_cap: f32,
    /// C++ `SubdualDamageHealRate` in logic frames; zero disables auto-heal.
    #[serde(default)]
    pub subdual_heal_rate_frames: u32,
    /// C++ `SubdualDamageHealAmount` per heal step.
    #[serde(default)]
    pub subdual_heal_amount: f32,
    /// C++ `SubdualDamageHelper::m_healingStepCountdown`.
    #[serde(default)]
    pub subdual_heal_countdown: u32,

    /// C++ `ActiveBody::m_frontCrushed`.
    #[serde(default)]
    pub front_crushed: bool,
    /// C++ `ActiveBody::m_backCrushed`.
    #[serde(default)]
    pub back_crushed: bool,
    /// C++ `ActiveBody::m_indestructible`.
    #[serde(default)]
    pub indestructible: bool,

    /// C++ `ActiveBody::m_lastDamageCleared`; does not erase last DamageInfo.
    #[serde(default)]
    pub last_damage_cleared: bool,
    /// C++ `BodyModule::getLastDamageTimestamp` residual. `None` represents
    /// the initial/unknown older-save state used by the Main host.
    #[serde(default)]
    pub last_damage_timestamp: Option<u32>,
    /// C++ `ActiveBody::m_lastHealingTimestamp` residual.
    #[serde(default)]
    pub last_healing_timestamp: Option<u32>,
    /// C++ `ActiveBody::m_lastDamageFXDone` per-type FX throttle memory.
    #[serde(default)]
    pub last_damage_fx_done: Option<CombatDamage>,
    /// Non-identity damage type retained from the last DamageInfo.
    #[serde(default)]
    pub last_damage_info_type: Option<CombatDamage>,
    /// C++ `ActiveBody::m_nextDamageFXTime` logic-frame throttle gate.
    #[serde(default)]
    pub next_damage_fx_time: u32,
    /// C++ kill XP/score receipt latch; written once per death episode.
    #[serde(default)]
    pub kill_experience_awarded: bool,
}

impl ActiveBodyLedger {
    /// Construct the exact plain-data portion of an ActiveBody at object
    /// construction. Damage-state classification remains an explicit input
    /// because its thresholds belong to the receiving session's rules.
    pub fn new(
        initial_health: f32,
        max_health: f32,
        body_damage_state: BodyDamageType,
        subdual_damage_cap: f32,
        subdual_heal_rate_frames: u32,
        subdual_heal_amount: f32,
    ) -> Self {
        Self {
            health: Health {
                current: initial_health,
                maximum: max_health,
            },
            previous_health: initial_health,
            initial_health,
            max_health,
            body_damage_state,
            subdual_damage: 0.0,
            subdual_damage_cap,
            subdual_heal_rate_frames,
            subdual_heal_amount,
            subdual_heal_countdown: 0,
            front_crushed: false,
            back_crushed: false,
            indestructible: false,
            last_damage_cleared: false,
            last_damage_timestamp: None,
            last_healing_timestamp: None,
            last_damage_fx_done: None,
            last_damage_info_type: None,
            next_damage_fx_time: 0,
            kill_experience_awarded: false,
        }
    }
}

impl Default for ActiveBodyLedger {
    fn default() -> Self {
        Self::new(
            0.0,
            0.0,
            BodyDamageType::Pristine,
            0.0,
            0,
            0.0,
        )
    }
}

/// Configuration data specific to active bodies.
#[derive(Debug, Clone)]
pub struct ActiveBodyModuleData {
    /// Module tag name key (replaces the legacy `BodyModuleData` base field).
    pub module_tag_name_key: NameKeyType,
    /// Maximum health this body can have.
    pub max_health: f32,
    /// Initial health value.
    pub initial_health: f32,
    /// Maximum subdual damage that can accumulate.
    pub subdual_damage_cap: f32,
    /// How often subdual damage heals (in frames).
    pub subdual_damage_heal_rate: u32,
    /// How much subdual damage heals each time.
    pub subdual_damage_heal_amount: f32,
    /// Default armor template name to apply when the body initializes.
    pub default_armor_template: Option<AsciiString>,
}

impl Default for ActiveBodyModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            max_health: 0.0,
            initial_health: 0.0,
            subdual_damage_cap: 0.0,
            subdual_damage_heal_rate: 0,
            subdual_damage_heal_amount: 0.0,
            default_armor_template: None,
        }
    }
}

fn parse_max_health(
    _ini: &mut INI,
    data: &mut ActiveBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.max_health = INI::parse_real(token)?;
    Ok(())
}

fn parse_initial_health(
    _ini: &mut INI,
    data: &mut ActiveBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.initial_health = INI::parse_real(token)?;
    Ok(())
}

fn parse_subdual_damage_cap(
    _ini: &mut INI,
    data: &mut ActiveBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.subdual_damage_cap = INI::parse_real(token)?;
    Ok(())
}

fn parse_subdual_damage_heal_rate(
    _ini: &mut INI,
    data: &mut ActiveBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.subdual_damage_heal_rate = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

fn parse_subdual_damage_heal_amount(
    _ini: &mut INI,
    data: &mut ActiveBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.subdual_damage_heal_amount = INI::parse_real(token)?;
    Ok(())
}

pub const ACTIVE_BODY_FIELDS: &[FieldParse<ActiveBodyModuleData>] = &[
    FieldParse {
        token: "MaxHealth",
        parse: parse_max_health,
    },
    FieldParse {
        token: "InitialHealth",
        parse: parse_initial_health,
    },
    FieldParse {
        token: "SubdualDamageCap",
        parse: parse_subdual_damage_cap,
    },
    FieldParse {
        token: "SubdualDamageHealRate",
        parse: parse_subdual_damage_heal_rate,
    },
    FieldParse {
        token: "SubdualDamageHealAmount",
        parse: parse_subdual_damage_heal_amount,
    },
];

impl ActiveBodyModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, ACTIVE_BODY_FIELDS)
    }
}

impl ModuleData for ActiveBodyModuleData {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_ledger_matches_active_body_construction_sentinels() {
        let ledger = ActiveBodyLedger::default();
        assert_eq!(ledger.health.current.to_bits(), 0.0f32.to_bits());
        assert_eq!(ledger.health.maximum.to_bits(), 0.0f32.to_bits());
        assert_eq!(ledger.previous_health.to_bits(), 0.0f32.to_bits());
        assert_eq!(ledger.initial_health.to_bits(), 0.0f32.to_bits());
        assert_eq!(ledger.max_health.to_bits(), 0.0f32.to_bits());
        assert_eq!(ledger.body_damage_state, BodyDamageType::Pristine);
        assert_eq!(ledger.subdual_damage.to_bits(), 0.0f32.to_bits());
        assert_eq!(ledger.subdual_damage_cap.to_bits(), 0.0f32.to_bits());
        assert_eq!(ledger.subdual_heal_rate_frames, 0);
        assert_eq!(ledger.subdual_heal_amount.to_bits(), 0.0f32.to_bits());
        assert_eq!(ledger.subdual_heal_countdown, 0);
        assert!(!ledger.front_crushed);
        assert!(!ledger.back_crushed);
        assert!(!ledger.indestructible);
        assert!(!ledger.last_damage_cleared);
        assert_eq!(ledger.last_damage_timestamp, None);
        assert_eq!(ledger.last_healing_timestamp, None);
        assert_eq!(ledger.last_damage_fx_done, None);
        assert_eq!(ledger.last_damage_info_type, None);
        assert_eq!(ledger.next_damage_fx_time, 0);
        assert!(!ledger.kill_experience_awarded);
    }

    #[test]
    fn constructor_preserves_initial_previous_and_maximum_health_distinctly() {
        let ledger = ActiveBodyLedger::new(
            75.0,
            200.0,
            BodyDamageType::Damaged,
            300.0,
            15,
            12.5,
        );
        assert_eq!(ledger.health.current.to_bits(), 75.0f32.to_bits());
        assert_eq!(ledger.health.maximum.to_bits(), 200.0f32.to_bits());
        assert_eq!(ledger.previous_health.to_bits(), 75.0f32.to_bits());
        assert_eq!(ledger.initial_health.to_bits(), 75.0f32.to_bits());
        assert_eq!(ledger.max_health.to_bits(), 200.0f32.to_bits());
        assert_eq!(ledger.body_damage_state, BodyDamageType::Damaged);
        assert_eq!(ledger.subdual_damage_cap.to_bits(), 300.0f32.to_bits());
        assert_eq!(ledger.subdual_heal_rate_frames, 15);
        assert_eq!(ledger.subdual_heal_amount.to_bits(), 12.5f32.to_bits());
        assert_eq!(ledger.subdual_damage.to_bits(), 0.0f32.to_bits());
        assert_eq!(ledger.subdual_heal_countdown, 0);
    }

    #[test]
    fn bincode_round_trip_preserves_exact_f32_bits() {
        let mut ledger = ActiveBodyLedger::new(
            f32::from_bits(0x7fc0_0001),
            -0.0,
            BodyDamageType::ReallyDamaged,
            f32::MIN_POSITIVE,
            u32::MAX,
            -0.0,
        );
        ledger.previous_health = f32::from_bits(0x007f_0001);
        ledger.initial_health = -f32::MAX;
        ledger.max_health = f32::from_bits(0x8000_0001);
        ledger.subdual_damage = f32::from_bits(0xffc0_0001);
        ledger.last_damage_timestamp = Some(u32::MAX);
        ledger.last_healing_timestamp = Some(0);
        ledger.last_damage_fx_done = Some(CombatDamage::Microwave);
        ledger.last_damage_info_type = Some(CombatDamage::Healing);
        ledger.next_damage_fx_time = u32::MAX;
        ledger.kill_experience_awarded = true;

        let bytes = generals_save::codec::encode(&ledger).expect("serialize ledger");
        let decoded: ActiveBodyLedger =
            generals_save::codec::decode_exact(&bytes).expect("deserialize ledger");

        assert_eq!(decoded.health.current.to_bits(), ledger.health.current.to_bits());
        assert_eq!(decoded.health.maximum.to_bits(), ledger.health.maximum.to_bits());
        assert_eq!(decoded.previous_health.to_bits(), ledger.previous_health.to_bits());
        assert_eq!(decoded.initial_health.to_bits(), ledger.initial_health.to_bits());
        assert_eq!(decoded.max_health.to_bits(), ledger.max_health.to_bits());
        assert_eq!(decoded.subdual_damage.to_bits(), ledger.subdual_damage.to_bits());
        assert_eq!(decoded.subdual_damage_cap.to_bits(), ledger.subdual_damage_cap.to_bits());
        assert_eq!(decoded.subdual_heal_amount.to_bits(), ledger.subdual_heal_amount.to_bits());
        assert_eq!(decoded.body_damage_state, ledger.body_damage_state);
        assert_eq!(decoded.subdual_heal_rate_frames, ledger.subdual_heal_rate_frames);
        assert_eq!(decoded.subdual_heal_countdown, ledger.subdual_heal_countdown);
        assert_eq!(decoded.last_damage_timestamp, ledger.last_damage_timestamp);
        assert_eq!(decoded.last_healing_timestamp, ledger.last_healing_timestamp);
        assert_eq!(decoded.last_damage_fx_done, ledger.last_damage_fx_done);
        assert_eq!(decoded.last_damage_info_type, ledger.last_damage_info_type);
        assert_eq!(decoded.next_damage_fx_time, ledger.next_damage_fx_time);
        assert_eq!(decoded.kill_experience_awarded, ledger.kill_experience_awarded);
    }
}
