//! Object-owned PointDefenseLaserUpdate continuation.

use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};

/// Target and frame countdowns for one authored point-defense module.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointDefenseState {
    pub target: Option<ObjectId>,
    pub in_range: bool,
    pub next_scan: u32,
    pub next_shot: u32,
}

use crate::weapon::{WeaponAntiMask, WeaponDefinition, attack_range_with_multiplier};

/// PointDefenseLaserUpdate.cpp:216-347. In-range secondary targets take
/// precedence over out-of-range primary targets. Ties preserve iteration order.
pub struct PointDefenseScan {
    primary: u128,
    secondary: u128,
    scan_sq: f32,
    fire_sq: f32,
    ground: bool,
    best: Option<(u8, f32, ObjectId)>,
}

impl PointDefenseScan {
    pub fn new(primary: u128, secondary: u128, range: f32, weapon: &WeaponDefinition) -> Self {
        Self {
            primary,
            secondary,
            scan_sq: range * range,
            fire_sq: attack_range_with_multiplier(weapon.attack_range, 1.0).powi(2),
            ground: weapon.anti_mask.contains(WeaponAntiMask::GROUND),
            best: None,
        }
    }

    /// The original calculation predicts a position but then re-reads the
    /// actual center distance. Do not extrapolate projectile velocity here.
    pub fn consider(
        &mut self,
        id: ObjectId,
        kinds: u128,
        airborne: bool,
        distance_sq: f32,
        visible_enemy: impl FnOnce() -> bool,
    ) {
        if !distance_sq.is_finite() || distance_sq > self.scan_sq || (!airborne && !self.ground) {
            return;
        }
        let priority = if kinds & self.primary != 0 {
            0
        } else if kinds & self.secondary != 0 {
            1
        } else {
            return;
        };
        let band = priority + if distance_sq <= self.fire_sq { 0 } else { 2 };
        if self
            .best
            .is_none_or(|(b, d, _)| band < b || (band == b && distance_sq < d))
            && visible_enemy()
        {
            self.best = Some((band, distance_sq, id));
        }
    }

    pub fn selected(self) -> (Option<ObjectId>, bool) {
        (
            self.best.map(|(_, _, id)| id),
            self.best.is_some_and(|(band, _, _)| band < 2),
        )
    }
}

impl PointDefenseState {
    /// C++ update / fireWhenReady. The host lends the exact object table and
    /// RNG so that an immediate rescan sees the same frame and consumes one draw.
    pub fn prepare<H, T>(
        &mut self,
        host: &mut H,
        frames: u32,
        weapon: &WeaponDefinition,
        scan: impl Fn(&H) -> (Option<ObjectId>, bool),
        observe: impl Fn(&H, ObjectId) -> Option<(f32, T)>,
        jitter: impl FnOnce(&mut H) -> u32,
    ) -> Option<(ObjectId, T)> {
        if self.next_scan == 0 {
            self.next_scan = frames;
            (self.target, self.in_range) = scan(host);
            self.target?;
        } else {
            self.next_scan -= 1;
        }
        let mut target = self
            .target
            .and_then(|id| observe(host, id).map(|(distance_sq, value)| (id, distance_sq, value)));
        if let Some((_, distance_sq, _)) = &target {
            let range = attack_range_with_multiplier(weapon.attack_range, 1.0);
            if *distance_sq < range * range {
                self.in_range = true;
            } else if self.in_range && self.release_target(frames, jitter(host), || scan(host)) {
                target = None;
            }
        }
        if self.next_shot > 0 {
            self.next_shot -= 1;
            return None;
        }
        target
            .filter(|_| self.in_range)
            .map(|(id, _, value)| (id, value))
    }

    /// A zero-delay rescan updates the lock without firing recursively.
    pub fn release_target(
        &mut self,
        frames: u32,
        delay: u32,
        scan: impl FnOnce() -> (Option<ObjectId>, bool),
    ) -> bool {
        self.target = None;
        self.next_scan = delay;
        if delay != 0 {
            return false;
        }
        (self.target, self.in_range) = scan();
        self.next_scan = frames;
        true
    }
}

/// The temporary weapon performs its own range check after the center scan.
pub fn admits_point_defense_shot(
    weapon: &WeaponDefinition,
    range_bonus: f32,
    center_distance: f32,
    carrier_radius: f32,
    target_radius: f32,
) -> bool {
    let boundary = (center_distance - carrier_radius - target_radius).max(0.);
    (weapon.is_leech_range_weapon()
        || boundary <= attack_range_with_multiplier(weapon.attack_range, range_bonus))
        && boundary >= weapon.get_minimum_attack_range()
}
