//! Local conditions shared by the referee and planner. Grip changes the
//! rate of acceleration and turning, so entering mud never snaps velocity.
use crate::{Grid, Kind};
use glam::Vec2;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Ground {
    #[default]
    Firm = 0,
    Mud = 2,
    Exposed = 3,
    Draining = 4,
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub speed: f32,
    pub acceleration: f32,
    pub turn_rate: f32,
}

impl Grid {
    pub fn ground_at(&self, p: Vec2) -> Ground {
        let (x, y) = self.tile(p);
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return Ground::Firm;
        }
        self.ground[y as usize * self.width + x as usize]
    }

    pub fn limits(&self, kind: Kind, p: Vec2) -> Limits {
        let (pace, grip) = match (self.ground_at(p), kind) {
            (Ground::Mud, Kind::Infantry) => (0.85, 0.90_f32),
            (Ground::Mud, k) if k.tracked() => (0.68, 0.72),
            (Ground::Mud, Kind::Car) => (0.38, 0.50),
            _ => (1., 1.),
        };
        Limits {
            speed: self.speed(kind) * pace,
            acceleration: self.accel(kind) * grip,
            turn_rate: self.turn_rate(kind) * grip.sqrt(),
        }
    }
}
