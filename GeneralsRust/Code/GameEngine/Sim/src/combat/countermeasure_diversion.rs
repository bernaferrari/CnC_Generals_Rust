//! Missile countermeasure diversion decisions from MissileAIUpdate and
//! CountermeasuresBehavior.

use super::projectile::Projectile;
use generals_game_domain::ObjectId;
use glam::Vec3;

/// Outcome of one MissileAIUpdate countermeasure-decoy timer check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountermeasureDiversionStep {
    /// No timer exists, or its absolute expiration frame is still in the future.
    NotDue,
    /// The timer expired and the warhead became inert, but no valid flare was acquired.
    ExpiredWithoutRetarget,
    /// The timer expired and the missile acquired this countermeasure object.
    Retargeted(ObjectId),
}

/// Lazy receiving-world facts used only after the decoy timer expires.
pub trait CountermeasureDiversionWorld {
    /// C++ `TheGameLogic->findObjectByID(m_victimID)` at MissileAIUpdate.cpp:644.
    fn victim_exists(&mut self, victim_id: ObjectId) -> bool;
    /// C++ `missile->calculateCountermeasureToDivertTo(*victim)` at
    /// MissileAIUpdate.cpp:646. Implementations select and resolve the flare;
    /// returning its current position lets the missile bind the same AI goal
    /// without exposing host objects to the simulation.
    fn select_diversion_target(&mut self, victim_id: ObjectId) -> Option<(ObjectId, Vec3)>;
}

impl Projectile {
    /// MissileAIUpdate.cpp:638-660. When the absolute decoy frame arrives,
    /// C++ clears the timer and sets `m_noDamage` before victim lookup. Only a
    /// missile that is already tracking an object victim can acquire the
    /// victim's selected flare; a valid acquisition replaces the move goal,
    /// original target position, tracking flag, and victim identity.
    pub fn countermeasure_diversion_step(
        &mut self,
        frame: u32,
        world: &mut impl CountermeasureDiversionWorld,
    ) -> CountermeasureDiversionStep {
        if self.frames_till_decoyed == 0 || self.frames_till_decoyed > frame {
            return CountermeasureDiversionStep::NotDue;
        }

        self.frames_till_decoyed = 0;
        self.no_damage = true;

        let Some(victim_id) = self.target_id.filter(|_| self.is_homing) else {
            return CountermeasureDiversionStep::ExpiredWithoutRetarget;
        };
        if !world.victim_exists(victim_id) {
            return CountermeasureDiversionStep::ExpiredWithoutRetarget;
        }
        let Some((flare_id, flare_position)) = world.select_diversion_target(victim_id) else {
            return CountermeasureDiversionStep::ExpiredWithoutRetarget;
        };

        self.target_id = Some(flare_id);
        self.target_position = flare_position;
        self.flight_runtime.original_target_pos = flare_position;
        // MissileAIUpdate.cpp:650-653 both installs the flare as the goal
        // object and stores its current position as the state machine's goal
        // position. If that goal object later disappears, AIStates.cpp:2101-
        // 2110 must resume from this machine goal rather than the pre-decoy
        // victim position.
        self.flight_runtime.path_end = flare_position;
        self.is_homing = true;
        if let Some(motion) = &mut self.missile_motion {
            motion.restart_move();
        }
        CountermeasureDiversionStep::Retargeted(flare_id)
    }
}

/// CountermeasuresBehavior.cpp:132-172 newest-volley diversion selection.
///
/// `recorded_flare_ids` is the victim behavior's `m_counterMeasures` order
/// (oldest to newest; C++ pushes launched flares with `push_back` at line 328).
/// Only the trailing `volley_size.max(1)` IDs are eligible. `candidates`
/// carries lazy host object facts for flares that still exist and are valid
/// diversion objects. Distances are C++ FROM_CENTER_2D, represented as host XZ.
///
/// This intentionally preserves the shipped loop shape at lines 143-165: the
/// iterator walks backward only while an ID cannot be resolved. Once an object
/// is found, the loop neglects to decrement the iterator, so no older flare can
/// displace the newest resolvable flare. The distance expression is still part
/// of the observable admission check because C++ initializes `closestDist` to
/// `1e15f`; ordinary in-map distances satisfy it, but NaN/outlying positions do
/// not. This is the compiled behavior, despite the nearby comment describing a
/// closest-flare scan.
pub fn select_newest_volley_countermeasure(
    recorded_flare_ids: &[ObjectId],
    volley_size: u32,
    victim_xz: (f32, f32),
    candidates: &[(ObjectId, f32, f32)],
) -> Option<ObjectId> {
    const CPP_CLOSEST_DIST_SEED_SQUARED: f32 = 1e15;
    let max_check = volley_size.max(1) as usize;
    let Some(mut index) = recorded_flare_ids.len().checked_sub(1) else {
        return None;
    };
    for _ in 0..max_check {
        let recorded_id = recorded_flare_ids[index];
        if let Some(&(flare_id, flare_x, flare_z)) = candidates
            .iter()
            .find(|(candidate_id, _, _)| *candidate_id == recorded_id)
        {
            let dx = flare_x - victim_xz.0;
            let dz = flare_z - victim_xz.1;
            let distance_squared = dx * dx + dz * dz;
            if distance_squared < CPP_CLOSEST_DIST_SEED_SQUARED {
                return Some(flare_id);
            }
            // C++ only decrements the reverse iterator in the missing-object
            // branch. A resolvable flare that fails the 1e15 admission check
            // is therefore examined repeatedly and never exposes older flares.
        } else {
            if index == 0 {
                break;
            }
            index -= 1;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::projectile_flight::{MissileFlight, ProjectileFlight},
        damage::CombatDamage,
    };

    #[derive(Default)]
    struct FakeWorld {
        victim_exists: bool,
        target: Option<(ObjectId, Vec3)>,
        victim_queries: usize,
        selection_queries: usize,
    }

    impl CountermeasureDiversionWorld for FakeWorld {
        fn victim_exists(&mut self, _victim_id: ObjectId) -> bool {
            self.victim_queries += 1;
            self.victim_exists
        }

        fn select_diversion_target(&mut self, _victim_id: ObjectId) -> Option<(ObjectId, Vec3)> {
            self.selection_queries += 1;
            self.target
        }
    }

    fn missile(target_id: Option<ObjectId>, homing: bool) -> Projectile {
        let mut projectile = Projectile::new(
            ObjectId(99),
            Vec3::ZERO,
            Vec3::new(100.0, 0.0, 0.0),
            10.0,
            CombatDamage::Explosive,
            ObjectId(1),
            target_id,
        );
        projectile.is_homing = homing;
        projectile.flight = Some(ProjectileFlight::Missile(MissileFlight::default()));
        projectile
    }

    #[test]
    fn timer_expiry_marks_no_damage_before_victim_lookup() {
        let mut projectile = missile(Some(ObjectId(7)), true);
        projectile.frames_till_decoyed = 4;
        let mut world = FakeWorld {
            victim_exists: false,
            ..FakeWorld::default()
        };
        assert_eq!(
            projectile.countermeasure_diversion_step(4, &mut world),
            CountermeasureDiversionStep::ExpiredWithoutRetarget
        );
        assert_eq!(projectile.frames_till_decoyed, 0);
        assert!(projectile.no_damage);
        assert_eq!(world.victim_queries, 1);
        assert_eq!(world.selection_queries, 0);
        assert_eq!(projectile.target_id, Some(ObjectId(7)));
    }

    #[test]
    fn untracked_or_future_timers_do_not_query_lazy_facts() {
        for (homing, frame, expected_queries) in [(false, 4, 0), (true, 3, 0)] {
            let mut projectile = missile(Some(ObjectId(7)), homing);
            projectile.frames_till_decoyed = 4;
            let mut world = FakeWorld {
                victim_exists: true,
                target: Some((ObjectId(8), Vec3::X)),
                ..FakeWorld::default()
            };
            projectile.countermeasure_diversion_step(frame, &mut world);
            assert_eq!(world.victim_queries, expected_queries);
            assert_eq!(world.selection_queries, 0);
        }
    }

    #[test]
    fn valid_expiry_retargets_goal_identity_position_and_tracking() {
        let flare_pos = Vec3::new(20.0, 5.0, 30.0);
        let mut projectile = missile(Some(ObjectId(7)), true);
        projectile.frames_till_decoyed = 4;
        let mut world = FakeWorld {
            victim_exists: true,
            target: Some((ObjectId(8), flare_pos)),
            ..FakeWorld::default()
        };
        assert_eq!(
            projectile.countermeasure_diversion_step(4, &mut world),
            CountermeasureDiversionStep::Retargeted(ObjectId(8))
        );
        assert_eq!(projectile.target_id, Some(ObjectId(8)));
        assert_eq!(projectile.target_position, flare_pos);
        assert_eq!(projectile.flight_runtime.original_target_pos, flare_pos);
        assert_eq!(projectile.flight_runtime.path_end, flare_pos);
        assert!(projectile.is_homing);
        assert!(projectile.no_damage);
        assert_eq!(world.victim_queries, 1);
        assert_eq!(world.selection_queries, 1);
    }


    #[test]
    fn selector_failed_distance_on_newest_flare_does_not_expose_older_flare() {
        let old = ObjectId(1);
        let newest = ObjectId(2);
        // The retail loop initializes closestDist to 1e15 and decrements the
        // object iterator only when lookup fails. A resolvable newest flare at
        // the boundary/NaN therefore blocks older flares instead of falling through.
        for bad_x in [1e15, f32::NAN] {
            assert_eq!(
                select_newest_volley_countermeasure(
                    &[old, newest],
                    4,
                    (0.0, 0.0),
                    &[(old, 1.0, 0.0), (newest, bad_x, 0.0)],
                ),
                None
            );
        }
    }

    #[test]
    fn selector_preserves_shipped_newest_resolvable_flare_loop() {
        let old = ObjectId(1);
        let near = ObjectId(2);
        let far_but_newer = ObjectId(3);
        let newest = ObjectId(4);
        let recorded = [old, near, far_but_newer, newest];
        let candidates = [
            (old, 0.5, 0.0),
            (near, 1.0, 0.0),
            (far_but_newer, 8.0, 0.0),
            (newest, 4.0, 0.0),
        ];
        // CountermeasuresBehavior.cpp:143-165 resolves newest-first, but does
        // not decrement the iterator after a successful object lookup. The
        // newest in-volley flare therefore wins even when an older flare is closer.
        assert_eq!(
            select_newest_volley_countermeasure(&recorded, 3, (0.0, 0.0), &candidates),
            Some(newest)
        );
        // With the newest object absent, lookup failure is what advances to
        // the next older flare; that flare likewise cannot be displaced.
        let without_newest = [
            (old, 0.5, 0.0),
            (near, 1.0, 0.0),
            (far_but_newer, 8.0, 0.0),
        ];
        assert_eq!(
            select_newest_volley_countermeasure(&recorded, 3, (0.0, 0.0), &without_newest),
            Some(far_but_newer)
        );
        // The trailing volley bound still applies to unresolved/older IDs.
        assert_eq!(
            select_newest_volley_countermeasure(&recorded, 1, (0.0, 0.0), &without_newest),
            None
        );
    }
}
