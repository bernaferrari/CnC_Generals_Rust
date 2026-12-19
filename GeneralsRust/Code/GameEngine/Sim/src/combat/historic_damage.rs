//! Per-world WeaponTemplate impact history and pending bonus weapon effects.
//! Weapon.cpp:1169–1251 trims, counts, and clears one template at a time.
use generals_game_domain::{ObjectId, Team};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// C++ Weapon.ini HistoricBonus residual peels.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct HistoricBonusRule {
    /// Frames window (HistoricBonusTime msec → frames @ 30 FPS).
    pub time_frames: u32,
    pub count: i32,
    pub radius: f32,
    /// Bonus weapon template name (FirestormSmallCreationWeapon residual).
    pub bonus_weapon: String,
}

impl HistoricBonusRule {
    pub fn is_active(&self) -> bool {
        self.count > 0 && self.time_frames > 0 && !self.bonus_weapon.is_empty()
    }

    pub fn is_black_napalm_bonus(&self) -> bool {
        let n = self.bonus_weapon.to_ascii_lowercase();
        n.contains("black")
    }
}

/// One historic damage sample (C++ HistoricWeaponDamageInfo).
#[derive(Debug, Clone, Copy)]
struct HistoricSample {
    frame: u32,
    pos: Vec3,
}

/// Pending firestorm spawn from a historic bonus trigger.
#[derive(Debug, Clone)]
pub struct PendingHistoricFirestorm {
    pub source_id: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    pub black_napalm: bool,
    pub bonus_weapon: String,
    pub trigger_frame: u32,
}

/// C++ WeaponTemplate history is shared by all users of that template in one
/// game. Each simulation has its own samples and ordered pending effects.
#[derive(Debug, Default)]
pub struct HistoricDamageHistory {
    samples: BTreeMap<String, VecDeque<HistoricSample>>,
    pending: Vec<PendingHistoricFirestorm>,
}

type HistoricSampleSnapshot = (u32, [u32; 3]);
type HistoricTemplateSamplesSnapshot = (String, Vec<HistoricSampleSnapshot>);

/// Template order is canonical. Sample and effect order follow impact admission.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoricDamageSnapshot {
    samples: Vec<HistoricTemplateSamplesSnapshot>,
    pending: Vec<HistoricFirestormSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct HistoricFirestormSnapshot {
    source_id: ObjectId,
    source_team: Team,
    position: [u32; 3],
    black_napalm: bool,
    bonus_weapon: String,
    trigger_frame: u32,
}

impl HistoricDamageSnapshot {
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty() && self.pending.is_empty()
    }

    pub fn restore(&self) -> Result<HistoricDamageHistory, &'static str> {
        let mut history = HistoricDamageHistory::default();
        let position = |bits: [u32; 3]| {
            let value = Vec3::from_array(bits.map(f32::from_bits));
            value
                .is_finite()
                .then_some(value)
                .ok_or("nonfinite historic impact position")
        };
        for (name, entries) in &self.samples {
            if name.is_empty() || entries.is_empty() || history.samples.contains_key(name) {
                return Err("invalid historic weapon template history");
            }
            let samples = entries
                .iter()
                .map(|&(frame, bits)| {
                    Ok(HistoricSample {
                        frame,
                        pos: position(bits)?,
                    })
                })
                .collect::<Result<_, &'static str>>()?;
            history.samples.insert(name.clone(), samples);
        }
        for effect in &self.pending {
            if effect.bonus_weapon.is_empty() {
                return Err("empty historic bonus weapon");
            }
            history.pending.push(PendingHistoricFirestorm {
                source_id: effect.source_id,
                source_team: effect.source_team,
                position: position(effect.position)?,
                black_napalm: effect.black_napalm,
                bonus_weapon: effect.bonus_weapon.clone(),
                trigger_frame: effect.trigger_frame,
            });
        }
        Ok(history)
    }
}

impl HistoricDamageHistory {
    pub fn snapshot(&self) -> HistoricDamageSnapshot {
        HistoricDamageSnapshot {
            samples: self
                .samples
                .iter()
                .filter(|(_, entries)| !entries.is_empty())
                .map(|(key, entries)| {
                    (
                        key.clone(),
                        entries
                            .iter()
                            .map(|sample| (sample.frame, sample.pos.to_array().map(f32::to_bits)))
                            .collect(),
                    )
                })
                .collect(),
            pending: self
                .pending
                .iter()
                .map(|effect| HistoricFirestormSnapshot {
                    source_id: effect.source_id,
                    source_team: effect.source_team,
                    position: effect.position.to_array().map(f32::to_bits),
                    black_napalm: effect.black_napalm,
                    bonus_weapon: effect.bonus_weapon.clone(),
                    trigger_frame: effect.trigger_frame,
                })
                .collect(),
        }
    }

    /// C++ Weapon.cpp:1169-1251: trim chronological history, count previous
    /// same-template impacts, then dispatch/clear or append the current hit.
    /// Frame and immutable retention rules come from the driving operation.
    #[allow(clippy::too_many_arguments)]
    pub fn record_impact(
        &mut self,
        frame: u32,
        historic_damage_limit: u32,
        weapon_key: &str,
        peel: &HistoricBonusRule,
        pos: Vec3,
        source_id: ObjectId,
        source_team: Team,
    ) -> bool {
        if !peel.is_active() || weapon_key.is_empty() {
            return false;
        }
        let list = self.samples.entry(weapon_key.to_string()).or_default();
        while list.front().is_some_and(|sample| {
            !super::damage_admission::historic_sample_retained(
                sample.frame,
                frame,
                historic_damage_limit,
            )
        }) {
            list.pop_front();
        }
        let samples = list
            .iter()
            .map(|sample| super::damage_admission::HistoricDamageSample {
                frame: sample.frame,
                ground_x: sample.pos.x,
                ground_y: sample.pos.z,
            });
        // Weapon.cpp:1216-1251 trim/count/append-or-clear ordering is
        // shared across every launcher using this template in this world.
        match super::damage_admission::evaluate_historic_bonus(
            true,
            peel.count,
            peel.time_frames,
            peel.radius,
            frame,
            pos.x,
            pos.z,
            samples,
        ) {
            super::damage_admission::HistoricDamageDecision::FireBonusAndClear => {
                self.pending.push(PendingHistoricFirestorm {
                    source_id,
                    source_team,
                    position: pos,
                    black_napalm: peel.is_black_napalm_bonus(),
                    bonus_weapon: peel.bonus_weapon.clone(),
                    trigger_frame: frame,
                });
                list.clear();
                true
            }
            super::damage_admission::HistoricDamageDecision::RecordSample => {
                list.push_back(HistoricSample { frame, pos });
                false
            }
            super::damage_admission::HistoricDamageDecision::Inactive => false,
        }
    }

    pub fn drain_pending_firestorms(&mut self) -> Vec<PendingHistoricFirestorm> {
        std::mem::take(&mut self.pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historic_bonus_triggers_on_third_close_impact() {
        let mut history = HistoricDamageHistory::default();
        let peel = HistoricBonusRule {
            time_frames: 90,
            count: 3,
            radius: 20.0,
            bonus_weapon: "FirestormSmallCreationWeapon".into(),
        };
        let key = "InfernoCannonGun";
        let pos = Vec3::ZERO;
        assert!(!history.record_impact(100, 90, key, &peel, pos, ObjectId(1), Team::China));
        assert!(!history.record_impact(100, 90, key, &peel, pos, ObjectId(1), Team::China));
        assert!(history.record_impact(100, 90, key, &peel, pos, ObjectId(1), Team::China));
        let pending = history.drain_pending_firestorms();
        assert_eq!(pending.len(), 1);
        assert!(!pending[0].black_napalm);
        assert!(history.drain_pending_firestorms().is_empty());
    }

    #[test]
    fn historic_bonus_ignores_far_impacts() {
        let mut history = HistoricDamageHistory::default();
        let peel = HistoricBonusRule {
            time_frames: 90,
            count: 3,
            radius: 20.0,
            bonus_weapon: "FirestormSmallCreationWeapon".into(),
        };
        assert!(!history.record_impact(
            100,
            90,
            "InfernoCannonGun",
            &peel,
            Vec3::ZERO,
            ObjectId(1),
            Team::China
        ));
        assert!(!history.record_impact(
            100,
            90,
            "InfernoCannonGun",
            &peel,
            Vec3::new(100.0, 0.0, 0.0),
            ObjectId(1),
            Team::China
        ));
        assert!(!history.record_impact(
            100,
            90,
            "InfernoCannonGun",
            &peel,
            Vec3::new(200.0, 0.0, 0.0),
            ObjectId(1),
            Team::China
        ));
        assert!(history.drain_pending_firestorms().is_empty());
    }
    #[test]
    fn historic_bonus_unsigned_thresholds_match_cpp() {
        // Weapon.cpp:1171 expirationDate and :1221 oldestThatWillCount
        // subtract UnsignedInt. Expiry is <=; qualifying time is >=.
        let cases = [
            (100, 108, 8, 8, false),
            (1, 1, 8, 1, false),
            (1, 1, 1, 8, false),
            (u32::MAX - 1, 1, 8, 8, true),
            (100, 180, 90, 80, true),
            (100, 181, 90, 80, false),
        ];
        for (first_frame, next_frame, limit, time_frames, expected) in cases {
            let mut history = HistoricDamageHistory::default();
            let peel = HistoricBonusRule {
                time_frames,
                count: 2,
                radius: 20.0,
                bonus_weapon: "FirestormSmallCreationWeapon".into(),
            };
            assert!(!history.record_impact(
                first_frame,
                limit,
                "WrapGun",
                &peel,
                Vec3::ZERO,
                ObjectId(1),
                Team::China,
            ));
            assert_eq!(
                history.record_impact(
                    next_frame,
                    limit,
                    "WrapGun",
                    &peel,
                    Vec3::ZERO,
                    ObjectId(2),
                    Team::China,
                ),
                expected,
                "first={first_frame}, next={next_frame}, limit={limit}, window={time_frames}",
            );
        }
    }
}
