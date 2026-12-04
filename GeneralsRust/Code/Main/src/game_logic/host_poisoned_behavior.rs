//! Host PoisonedBehavior residual (DoT after poison/toxin hit).
//!
//! C++: `PoisonedBehavior::onDamage` starts effects when `DAMAGE_POISON`.
//! Every `PoisonDamageInterval` retakes the original poison amount as
//! UNRESISTABLE (with poison FX override) until `PoisonDuration` after last dose.
//! Healing clears poison. Tint TINT_STATUS_POISONED while active.
//!
//! Residual playability slice:
//! - Interval 100ms → 3 frames @ 30 FPS
//! - Duration 3000ms → 90 frames after last poison hit
//! - Retake damage amount = last poison hit dealt
//! - DeathType POISONED residual
//! - Presentation tint poisoned while active
//!
//! Fail-closed: not full Drawable tint pulse matrix / sleep-frame optimizer /
//! death-type beta/gamma matrix beyond residual death type field.

use crate::game_logic::host_usa_pilot::HostDeathType;
use serde::{Deserialize, Serialize};

pub const POISON_LOGIC_FPS: f32 = 30.0;
/// Retail PoisonDamageInterval residual (msec).
pub const POISON_DAMAGE_INTERVAL_MS: u32 = 100;
/// Retail PoisonDuration residual (msec).
pub const POISON_DURATION_MS: u32 = 3000;

#[inline]
pub fn ms_to_frames(ms: u32) -> u32 {
    ((ms as f32) * POISON_LOGIC_FPS / 1000.0).round().max(1.0) as u32
}

pub fn poison_interval_frames() -> u32 {
    ms_to_frames(POISON_DAMAGE_INTERVAL_MS)
}

pub fn poison_duration_frames() -> u32 {
    ms_to_frames(POISON_DURATION_MS)
}

/// Immutable C++ PoisonedBehaviorModuleData timing in logic frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostPoisonedBehaviorTiming {
    pub damage_interval_frames: u32,
    pub duration_frames: u32,
}

/// Compatibility timing used by residual tests and pre-module instances.
pub fn legacy_retail_timing() -> HostPoisonedBehaviorTiming {
    HostPoisonedBehaviorTiming {
        damage_interval_frames: poison_interval_frames(),
        duration_frames: poison_duration_frames(),
    }
}

fn authored_duration_frames(
    module: &crate::assets::BehaviorModuleDefinition,
    field: &str,
) -> u32 {
    module
        .attribute(field)
        .and_then(|value| game_engine::common::ini::INI::parse_duration_unsigned_int(value.trim()).ok())
        .unwrap_or(0)
}

/// First authored PoisonedBehavior module on this effective Object definition.
/// C++ module data defaults both durations to zero when fields are omitted.
pub fn timing_from_object_definition(
    definition: &crate::assets::ObjectDefinition,
) -> Option<HostPoisonedBehaviorTiming> {
    definition
        .behavior_modules
        .iter()
        .find(|module| module.class_name.eq_ignore_ascii_case("PoisonedBehavior"))
        .map(|module| HostPoisonedBehaviorTiming {
            damage_interval_frames: authored_duration_frames(module, "PoisonDamageInterval"),
            duration_frames: authored_duration_frames(module, "PoisonDuration"),
        })
}

/// True if damage type should start PoisonedBehavior residual.
/// C++ `DAMAGE_POISON` maps to host Toxin / Anthrax. Field ticks must
/// apply Toxin (not Unresistable) so this matches and infects.
pub fn is_poison_damage_type(damage_type: crate::game_logic::combat::DamageType) -> bool {
    use crate::game_logic::combat::DamageType;
    matches!(damage_type, DamageType::Toxin | DamageType::Anthrax)
}

/// C++ DAMAGE_POISON — FireWeaponUpdate puddle ticks and infection.
pub fn poison_weapon_damage_type() -> crate::game_logic::combat::DamageType {
    crate::game_logic::combat::DamageType::Toxin
}

/// C++ `m_damageFXOverride = DAMAGE_POISON` on Unresistable DoT pulses.
pub fn poison_dot_fx_override() -> crate::game_logic::combat::DamageType {
    crate::game_logic::combat::DamageType::Toxin
}

/// Weapon.ini DeathType residual for anthrax field tier.
pub fn death_type_for_anthrax_tier(
    tier: crate::game_logic::host_toxin_tractor::AnthraxResidualTier,
) -> HostDeathType {
    use crate::game_logic::host_toxin_tractor::AnthraxResidualTier;
    match tier {
        AnthraxResidualTier::None => HostDeathType::Poisoned,
        AnthraxResidualTier::Beta => HostDeathType::PoisonedBeta,
        AnthraxResidualTier::Gamma => HostDeathType::PoisonedGamma,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostPoisonedBehaviorData {
    /// Absolute frame for next DoT tick (0 = inactive).
    pub poison_damage_frame: u32,
    /// Absolute frame when poison ends (0 = inactive).
    pub poison_overall_stop_frame: u32,
    /// Damage amount retaken each interval.
    pub poison_damage_amount: f32,
    /// C++ death type residual while poisoned.
    pub death_type: HostDeathType,
    /// Presentation: TINT_STATUS_POISONED residual.
    pub tint_poisoned: bool,
    /// Cumulative DoT applications this infection.
    pub tick_count: u32,
    /// Cumulative DoT damage applied.
    pub total_dot_damage: f32,
    /// When true, absolute frames are synced on first tick with real `now`.
    pub needs_frame_sync: bool,
}

impl Default for HostPoisonedBehaviorData {
    fn default() -> Self {
        Self {
            poison_damage_frame: 0,
            poison_overall_stop_frame: 0,
            poison_damage_amount: 0.0,
            death_type: HostDeathType::Poisoned,
            tint_poisoned: false,
            tick_count: 0,
            total_dot_damage: 0.0,
            needs_frame_sync: false,
        }
    }
}

impl HostPoisonedBehaviorData {
    pub fn is_active(&self) -> bool {
        self.poison_overall_stop_frame != 0 || self.needs_frame_sync
    }

    /// C++ startPoisonedEffects residual using the compatibility retail timing.
    pub fn start_poisoned_effects(
        &mut self,
        now: u32,
        damage_dealt: f32,
        death_type: HostDeathType,
    ) {
        self.start_poisoned_effects_with_timing(
            now,
            damage_dealt,
            death_type,
            legacy_retail_timing(),
        );
    }

    /// C++ startPoisonedEffects with this module's immutable authored timing.
    pub fn start_poisoned_effects_with_timing(
        &mut self,
        now: u32,
        damage_dealt: f32,
        death_type: HostDeathType,
        timing: HostPoisonedBehaviorTiming,
    ) {
        let interval = timing.damage_interval_frames;
        let duration = timing.duration_frames;
        self.poison_damage_amount = damage_dealt.max(0.0);
        self.death_type = death_type;
        self.tint_poisoned = true;
        if now == 0 {
            // Defer absolute frame anchors until GameLogic tick provides `now`.
            self.needs_frame_sync = true;
            if self.poison_overall_stop_frame == 0 {
                self.poison_damage_frame = 0;
                self.poison_overall_stop_frame = 0;
            }
            // Keep active marker via tint + amount; frames filled on sync.
            self.poison_overall_stop_frame = self.poison_overall_stop_frame.max(1); // active sentinel
            return;
        }
        self.needs_frame_sync = false;
        self.poison_overall_stop_frame = now.saturating_add(duration);
        if self.poison_damage_frame != 0 {
            // Re-poison: don't push damage counter later than now+interval.
            self.poison_damage_frame = self.poison_damage_frame.min(now.saturating_add(interval));
        } else {
            self.poison_damage_frame = now.saturating_add(interval);
        }
    }

    fn sync_frames_if_needed_with_timing(
        &mut self,
        now: u32,
        timing: HostPoisonedBehaviorTiming,
    ) {
        if !self.needs_frame_sync || now == 0 {
            return;
        }
        self.poison_overall_stop_frame = now.saturating_add(timing.duration_frames);
        self.poison_damage_frame = now.saturating_add(timing.damage_interval_frames);
        self.needs_frame_sync = false;
    }

    /// C++ stopPoisonedEffects residual.
    pub fn stop_poisoned_effects(&mut self) {
        self.poison_damage_frame = 0;
        self.poison_overall_stop_frame = 0;
        self.poison_damage_amount = 0.0;
        self.tint_poisoned = false;
        self.needs_frame_sync = false;
    }

    /// C++ update residual using compatibility retail timing.
    pub fn tick(&mut self, now: u32) -> Option<(f32, HostDeathType)> {
        self.tick_with_timing(now, legacy_retail_timing())
    }

    /// C++ update residual. Returns Some(damage) when a DoT tick fires.
    pub fn tick_with_timing(
        &mut self,
        now: u32,
        timing: HostPoisonedBehaviorTiming,
    ) -> Option<(f32, HostDeathType)> {
        if self.poison_overall_stop_frame == 0 && !self.needs_frame_sync {
            return None;
        }
        self.sync_frames_if_needed_with_timing(now, timing);
        if self.poison_overall_stop_frame == 0 {
            return None;
        }
        let mut dmg = None;
        if self.poison_damage_frame != 0 && now >= self.poison_damage_frame {
            let amount = self.poison_damage_amount;
            if amount > 0.0 {
                dmg = Some((amount, self.death_type));
                self.tick_count = self.tick_count.saturating_add(1);
                self.total_dot_damage += amount;
            }
            self.poison_damage_frame = now.saturating_add(timing.damage_interval_frames);
        }
        if now >= self.poison_overall_stop_frame {
            // Stop only if not effectively dead — caller decides; we clear when alive path.
            // Caller should call stop if object still "alive enough".
            // We clear stop frames here only after reporting last tick.
            if dmg.is_none() {
                // duration elapsed between ticks
            }
        }
        dmg
    }

    /// True if duration elapsed and effects should clear (when not dead).
    pub fn should_stop(&self, now: u32) -> bool {
        self.poison_overall_stop_frame != 0 && now >= self.poison_overall_stop_frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poison_ticks_then_stops() {
        let mut p = HostPoisonedBehaviorData::default();
        p.start_poisoned_effects(0, 10.0, HostDeathType::Poisoned);
        assert!(p.is_active());
        assert!(p.tint_poisoned);
        let interval = poison_interval_frames();
        let mut ticks = 0;
        for f in 0..200 {
            if let Some((d, _)) = p.tick(f) {
                assert!((d - 10.0).abs() < 0.01);
                ticks += 1;
            }
            if p.should_stop(f) && f > interval {
                p.stop_poisoned_effects();
                break;
            }
        }
        assert!(ticks >= 1);
        assert!(!p.is_active());
    }

    #[test]
    fn repoison_extends_duration() {
        let mut p = HostPoisonedBehaviorData::default();
        p.start_poisoned_effects(0, 5.0, HostDeathType::Poisoned);
        let stop1 = p.poison_overall_stop_frame;
        p.start_poisoned_effects(20, 8.0, HostDeathType::Poisoned);
        assert!(p.poison_overall_stop_frame > stop1);
        assert!((p.poison_damage_amount - 8.0).abs() < 0.01);
    }

    #[test]
    fn poison_type_helpers_match_cpp_poison() {
        use crate::game_logic::combat::DamageType;
        use crate::game_logic::host_toxin_tractor::AnthraxResidualTier;
        assert!(is_poison_damage_type(DamageType::Toxin));
        assert!(is_poison_damage_type(DamageType::Anthrax));
        assert!(!is_poison_damage_type(DamageType::Unresistable));
        assert_eq!(poison_weapon_damage_type(), DamageType::Toxin);
        assert_eq!(poison_dot_fx_override(), DamageType::Toxin);
        assert_eq!(
            death_type_for_anthrax_tier(AnthraxResidualTier::None),
            HostDeathType::Poisoned
        );
        assert_eq!(
            death_type_for_anthrax_tier(AnthraxResidualTier::Beta),
            HostDeathType::PoisonedBeta
        );
        assert_eq!(
            death_type_for_anthrax_tier(AnthraxResidualTier::Gamma),
            HostDeathType::PoisonedGamma
        );
    }
}
