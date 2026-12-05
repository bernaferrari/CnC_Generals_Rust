//! JetAIUpdate's two-leg helicopter takeoff and landing continuation.

use std::collections::{BTreeMap, HashSet};

use generals_game_domain::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};

pub const HELIPAD_ARRIVAL_DISTANCE_SQUARED: f32 = 9.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HelipadLeg {
    First,
    Second,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HelipadMotion {
    points: [Vec3; 2],
    leg: HelipadLeg,
    pub landing: bool,
    pub airfield_id: ObjectId,
}

impl HelipadMotion {
    pub fn new(airfield_id: ObjectId, parking: Vec3, approach: Vec3, landing: bool) -> Self {
        Self {
            points: if landing {
                [approach, parking]
            } else {
                [parking, approach]
            },
            leg: HelipadLeg::First,
            landing,
            airfield_id,
        }
    }

    pub fn points(&self) -> [Vec3; 2] {
        self.points
    }

    pub fn leg(&self) -> HelipadLeg {
        self.leg
    }

    pub fn goal(&self) -> Vec3 {
        match self.leg {
            HelipadLeg::First => self.points[0],
            HelipadLeg::Second => self.points[1],
        }
    }

    /// Advance after issuing the current leg's goal. Returns false when the
    /// second leg has finished and the caller should complete the motion.
    pub fn advance_leg(&mut self) -> bool {
        if self.leg == HelipadLeg::Second {
            return false;
        }
        self.leg = HelipadLeg::Second;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HelipadMotionSnapshot {
    pub aircraft: ObjectId,
    pub motion: HelipadMotion,
}

#[derive(Debug, Default)]
pub struct HelipadMotions {
    active: BTreeMap<ObjectId, HelipadMotion>,
}

impl HelipadMotions {
    pub fn set_motion(&mut self, aircraft: ObjectId, motion: HelipadMotion) {
        self.active.insert(aircraft, motion);
    }

    pub fn motion(&self, aircraft: ObjectId) -> Option<HelipadMotion> {
        self.active.get(&aircraft).copied()
    }

    pub fn remove(&mut self, aircraft: ObjectId) {
        self.active.remove(&aircraft);
    }

    pub fn aircraft(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.active.keys().copied()
    }

    pub fn clear(&mut self) {
        self.active.clear();
    }

    pub fn snapshot(&self) -> Vec<HelipadMotionSnapshot> {
        self.active
            .iter()
            .map(|(&aircraft, &motion)| HelipadMotionSnapshot { aircraft, motion })
            .collect()
    }

    pub fn validate_snapshot(rows: &[HelipadMotionSnapshot]) -> bool {
        let mut aircraft = HashSet::with_capacity(rows.len());
        rows.iter().all(|row| {
            row.aircraft.0 != 0
                && row.motion.airfield_id.0 != 0
                && aircraft.insert(row.aircraft)
                && row.motion.points.iter().all(|point| point.is_finite())
        })
    }

    pub fn restore(&mut self, rows: &[HelipadMotionSnapshot]) {
        self.active.clear();
        self.active
            .extend(rows.iter().map(|row| (row.aircraft, row.motion)));
    }
}
