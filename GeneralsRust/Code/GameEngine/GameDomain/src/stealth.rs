//! Shared StealthUpdate settings and disguise identity.

/// The template and player copied from a disguise target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisguiseIdentity {
    pub template_name: String,
    pub player_index: i32,
}

/// C++ `StealthLevel` bits in `TheStealthLevelNames` order (StealthUpdate.h:43-62).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StealthForbiddenConditions(u32);

impl StealthForbiddenConditions {
    pub const ATTACKING: Self = Self(1 << 0);
    pub const MOVING: Self = Self(1 << 1);
    pub const USING_ABILITY: Self = Self(1 << 2);
    pub const FIRING_PRIMARY: Self = Self(1 << 3);
    pub const FIRING_SECONDARY: Self = Self(1 << 4);
    pub const FIRING_TERTIARY: Self = Self(1 << 5);
    pub const NO_BLACK_MARKET: Self = Self(1 << 6);
    pub const TAKING_DAMAGE: Self = Self(1 << 7);
    pub const RIDERS_ATTACKING: Self = Self(1 << 8);
    /// C++ `STEALTH_NOT_WHILE_FIRING_WEAPON`.
    pub const FIRING_WEAPON: Self =
        Self(Self::FIRING_PRIMARY.0 | Self::FIRING_SECONDARY.0 | Self::FIRING_TERTIARY.0);

    const NAMES: [(&'static str, Self); 9] = [
        ("ATTACKING", Self::ATTACKING),
        ("MOVING", Self::MOVING),
        ("USING_ABILITY", Self::USING_ABILITY),
        ("FIRING_PRIMARY", Self::FIRING_PRIMARY),
        ("FIRING_SECONDARY", Self::FIRING_SECONDARY),
        ("FIRING_TERTIARY", Self::FIRING_TERTIARY),
        ("NO_BLACK_MARKET", Self::NO_BLACK_MARKET),
        ("TAKING_DAMAGE", Self::TAKING_DAMAGE),
        ("RIDERS_ATTACKING", Self::RIDERS_ATTACKING),
    ];

    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Any bit of `other` is set.
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Every bit of `other` is set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// C++ `INI::parseBitString32` against `TheStealthLevelNames`
    /// (INI.cpp:880-910): `NONE` clears, names OR together. Unknown names
    /// reject the value.
    pub fn parse(value: &str) -> Option<Self> {
        let mut bits = Self::empty();
        for token in value.split_whitespace() {
            if token.eq_ignore_ascii_case("NONE") {
                bits = Self::empty();
                continue;
            }
            let (_, flag) = Self::NAMES
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(token))?;
            bits = bits.union(*flag);
        }
        Some(bits)
    }
}

/// C++ `StealthUpdateModuleData` (StealthUpdate.cpp:45-104).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StealthUpdateData {
    /// `StealthDelay` (parseDurationUnsignedInt). C++ default `UINT_MAX`.
    pub stealth_delay_frames: u32,
    /// `StealthForbiddenConditions` (`m_stealthLevel`).
    pub forbidden_conditions: StealthForbiddenConditions,
    /// `MoveThresholdSpeed` (parseVelocityReal, distance per frame).
    pub move_threshold_speed: f32,
    /// `HintDetectableConditions`.
    pub hint_detectable_status: u64,
    /// Status bits all required for stealth.
    pub required_status: u64,
    /// Status bits that prohibit stealth when any is set.
    pub forbidden_status: u64,
    /// `FriendlyOpacityMin` (parsePercentToReal).
    pub friendly_opacity_min: f32,
    /// `FriendlyOpacityMax` (parsePercentToReal).
    pub friendly_opacity_max: f32,
    /// `PulseFrequency` (parseDurationUnsignedInt).
    pub pulse_frames: u32,
    /// Authored gain and reveal transition durations in logic frames.
    pub disguise_transition_frames: u32,
    pub disguise_reveal_transition_frames: u32,
    /// `DisguisesAsTeam` (`m_teamDisguised`).
    pub disguises_as_team: bool,
    /// `RevealDistanceFromTarget`.
    pub reveal_distance_from_target: f32,
    /// `OrderIdleEnemiesToAttackMeUponReveal`.
    pub order_idle_enemies_to_attack_me_upon_reveal: bool,
    /// `InnateStealth`. C++ default true.
    pub innate_stealth: bool,
    /// `UseRiderStealth`.
    pub use_rider_stealth: bool,
    /// `BlackMarketCheckDelay` (parseDurationUnsignedInt).
    pub black_market_check_frames: u32,
    /// `GrantedBySpecialPower`: the module sleeps until `receiveGrant`.
    pub granted_by_special_power: bool,
}

impl Default for StealthUpdateData {
    /// C++ `StealthUpdateModuleData::StealthUpdateModuleData` (StealthUpdate.cpp:45-68).
    fn default() -> Self {
        Self {
            stealth_delay_frames: u32::MAX,
            forbidden_conditions: StealthForbiddenConditions::empty(),
            move_threshold_speed: 0.0,
            hint_detectable_status: 0,
            required_status: 0,
            forbidden_status: 0,
            friendly_opacity_min: 0.5,
            friendly_opacity_max: 1.0,
            pulse_frames: 30,
            disguise_transition_frames: 0,
            disguise_reveal_transition_frames: 0,
            disguises_as_team: false,
            reveal_distance_from_target: 0.0,
            order_idle_enemies_to_attack_me_upon_reveal: false,
            innate_stealth: true,
            use_rider_stealth: false,
            black_market_check_frames: 0,
            granted_by_special_power: false,
        }
    }
}
