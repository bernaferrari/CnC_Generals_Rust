//! Deterministic traffic laboratory. The planner receives one immutable
//! snapshot per tick. The simulator is the sole owner of movement.
use glam::Vec2;
use serde::Serialize;

#[cfg(all(target_arch = "wasm32", not(feature = "demo")))]
mod guest;
#[cfg(feature = "judge")]
pub mod judge;
#[cfg(any(all(target_arch = "wasm32", not(feature = "demo")), feature = "judge"))]
mod wire;

pub const RELEASE: &str = "traffic-0.5";
#[cfg(any(feature = "flow", feature = "direct", feature = "hybrid"))]
pub mod baselines;
pub mod evaluation;
mod ground;
#[cfg(feature = "hybrid")]
pub mod hybrid;
pub mod physics;
pub mod replay;
pub mod scenarios;
pub mod solver;
#[cfg(not(target_arch = "wasm32"))]
pub mod trace;
pub use ground::{Ground, Limits};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Profile {
    pub half: Vec2,
    pub speed: f32,
    pub acceleration: f32,
    pub turn_rate: f32,
}

/// Public facilities are observable. Service admission and occupancy belong to the referee.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[repr(u32)]
pub enum Service {
    Supply = 1,
    Repair,
    Transport,
    Tunnel,
    Overpass,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Facility {
    pub kind: Service,
    pub entry: Vec2,
    pub exit: Vec2,
    pub radius: f32,
    pub dwell: u32,
    pub capacity: u32,
}

/// Keep at least this many members in range for an uninterrupted interval.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Capture {
    pub center: Vec2,
    pub radius: f32,
    pub group: u16,
    pub quorum: u16,
    pub hold_ticks: u32,
    pub closes: u32,
}

pub const HZ: u32 = 30;
pub const DT: f32 = 1.0 / HZ as f32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Kind {
    Tank = 0,
    Car = 1,
    Infantry = 2,
    // Fixed playground profiles. ABI 4 and imported traces have three slots.
    #[cfg(feature = "demo")]
    LightTank = 3,
    #[cfg(feature = "demo")]
    HeavyTank = 4,
}

impl Kind {
    fn profile(self) -> Profile {
        let (length, width, speed, acceleration, turn_rate) = match self {
            Self::Tank => (32., 20., 48., 55., 1.65),
            Self::Car => (24., 16., 72., 95., 2.4),
            Self::Infantry => (5., 5., 38., 160., 7.),
            #[cfg(feature = "demo")]
            Self::LightTank => (22., 14., 68., 88., 2.45),
            #[cfg(feature = "demo")]
            Self::HeavyTank => (44., 28., 30., 32., 1.05),
        };
        Profile {
            half: Vec2::new(length, width) * 0.5,
            speed,
            acceleration,
            turn_rate,
        }
    }

    pub fn tracked(self) -> bool {
        !matches!(self, Self::Car | Self::Infantry)
    }

    /// Half length along the heading and half width across it.
    pub fn half(self) -> Vec2 {
        self.profile().half
    }

    pub fn speed(self) -> f32 {
        self.profile().speed
    }

    pub fn accel(self) -> f32 {
        self.profile().acceleration
    }

    pub fn turn_rate(self) -> f32 {
        self.profile().turn_rate
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Agent {
    pub kind: Kind,
    pub group: u16,
    pub pos: Vec2,
    pub heading: f32,
    pub velocity: Vec2,
    /// None means a bystander. Its original location remains its home.
    pub goal: Option<Vec2>,
}

impl Agent {
    /// Reserved wire identity for a vacant slot. No hull, no goal, no collision.
    pub fn active(&self) -> bool {
        self.group != u16::MAX
    }

    pub fn tolerance(&self) -> f32 {
        match self.kind {
            Kind::Infantry => 5.,
            _ => 10.,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Command {
    /// Back a tracked vehicle toward the desired world velocity.
    pub reverse: bool,
    /// Desired velocity in world units per second. Zero requests a stop.
    pub velocity: Vec2,
}

/// Reachable by native and Wasm solvers. Dimensions multiply both hull axes.
/// Grip controls traction on the current surface, including braking.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Dynamics {
    pub size: f32,
    pub speed: f32,
    pub acceleration: f32,
    pub steering: f32,
    pub grip: f32,
}

impl Default for Dynamics {
    fn default() -> Self {
        Self {
            size: 1.,
            speed: 1.,
            acceleration: 1.,
            steering: 1.,
            grip: 1.,
        }
    }
}

impl Dynamics {
    fn sample(seed: u64) -> Self {
        if seed < 8 {
            return Self::default();
        }
        let mut state = (seed >> 3).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut sample = |min: f32, range: f32| {
            let r = (state & 255) as f32 / 255.;
            state >>= 8;
            min + range * r
        };
        Self {
            size: sample(0.90, 0.10),
            speed: sample(0.91, 0.18),
            acceleration: sample(0.85, 0.30),
            steering: sample(0.84, 0.32),
            grip: sample(0.72, 0.28),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
pub struct Objective {
    pub profiles: [Option<Profile>; 3],
    pub rally_radius: Option<f32>,
    pub facility: Option<Facility>,
    pub capture: Option<Capture>,
    /// This formation follows its orders under referee control.
    pub independent: Option<u16>,
    pub priority: Option<u16>,
    pub escort: Option<(u16, u16, f32)>,
    pub deadline: Option<u32>,
    pub shuttle: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Grid {
    pub dynamics: Dynamics,
    pub objective: Objective,
    pub revision: u32,
    pub width: usize,
    pub height: usize,
    pub cell: f32,
    pub blocked: Vec<bool>,
    pub ground: Vec<Ground>,
}

impl Grid {
    pub fn new(width: usize, height: usize, cell: f32) -> Self {
        assert!(width > 0 && height > 0 && cell.is_finite() && cell > 0.);
        Self {
            width,
            height,
            cell,
            dynamics: Dynamics::default(),
            objective: Objective::default(),
            revision: 0,
            blocked: vec![false; width * height],
            ground: vec![Ground::Firm; width * height],
        }
    }

    fn profile(&self, kind: Kind) -> Profile {
        self.objective
            .profiles
            .get(kind as usize)
            .copied()
            .flatten()
            .unwrap_or_else(|| kind.profile())
    }

    pub fn speed(&self, kind: Kind) -> f32 {
        self.profile(kind).speed * self.dynamics.speed
    }
    pub fn accel(&self, kind: Kind) -> f32 {
        self.profile(kind).acceleration * self.dynamics.acceleration * self.dynamics.grip
    }
    pub fn turn_rate(&self, kind: Kind) -> f32 {
        self.profile(kind).turn_rate * self.dynamics.steering * self.dynamics.grip.sqrt()
    }
    pub fn half(&self, kind: Kind) -> Vec2 {
        self.profile(kind).half * self.dynamics.size
    }

    pub fn block(&mut self, x: usize, y: usize) {
        assert!(x < self.width && y < self.height);
        self.blocked[y * self.width + x] = true;
    }

    pub fn solid(&self, x: i32, y: i32) -> bool {
        (x as usize) >= self.width
            || (y as usize) >= self.height
            || self.blocked[y as usize * self.width + x as usize]
    }

    pub fn tile(&self, pos: Vec2) -> (i32, i32) {
        let p = (pos / self.cell).floor();
        (p.x as i32, p.y as i32)
    }

    /// Walkable terrain depends on the occupied deck. At a grade-separated
    /// junction, the entry-to-exit vector is parallel to group zero's road.
    pub fn solid_for(&self, group: u16, x: i32, y: i32) -> bool {
        if self.solid(x, y) {
            return true;
        }
        let Some(link) = self
            .objective
            .facility
            .filter(|f| f.kind == Service::Overpass)
        else {
            return false;
        };
        let axis = link.exit - link.entry;
        let across = (self.center(x, y) - link.entry).abs();
        let horizontal = (axis.x != 0.) == (group == 0);
        (if horizontal { across.y } else { across.x }) > axis.abs().max_element()
    }

    pub fn center(&self, x: i32, y: i32) -> Vec2 {
        Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * self.cell
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Scene {
    pub rules: scenarios::Rules,
    pub redirect: Option<Redirect>,
    pub name: &'static str,
    pub grid: Grid,
    pub agents: Vec<Agent>,
    pub ticks: u32,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Redirect {
    pub tick: u32,
    pub initial_offset: Vec2,
}

impl Scene {
    /// Apply the selected map symmetry to terrain, poses and orders together.
    fn variant(mut self, seed: u64, order: u64) -> Self {
        let grid = &mut self.grid;
        let reflect_x = seed & 1 != 0;
        let reflect_y = seed & 2 != 0;
        // Reversing the full array reflects both axes at once.
        if reflect_y {
            grid.blocked.reverse();
            grid.ground.reverse();
        }
        if reflect_x != reflect_y {
            for row in grid.ground.chunks_mut(grid.width) {
                row.reverse();
            }
            for row in grid.blocked.chunks_mut(grid.width) {
                row.reverse();
            }
        }
        let extent = Vec2::new(grid.width as f32, grid.height as f32) * grid.cell;
        let reflect = |p: Vec2| {
            Vec2::new(
                if reflect_x { extent.x - p.x } else { p.x },
                if reflect_y { extent.y - p.y } else { p.y },
            )
        };
        if let Some(c) = &mut self.rules.capture {
            c.center = reflect(c.center);
        }
        for a in &mut self.agents {
            a.pos = reflect(a.pos);
            a.goal = a.goal.map(reflect);
            if reflect_x {
                a.heading = std::f32::consts::PI - a.heading;
                a.velocity.x = -a.velocity.x;
            }
            if reflect_y {
                a.heading = -a.heading;
                a.velocity.y = -a.velocity.y;
            }
        }
        if seed & 4 != 0 {
            let mut transposed = Grid::new(grid.height, grid.width, grid.cell);
            for (i, &blocked) in grid.blocked.iter().enumerate() {
                transposed.ground[(i % grid.width) * grid.height + i / grid.width] = grid.ground[i];
                if blocked {
                    transposed.block(i / grid.width, i % grid.width);
                }
            }
            *grid = transposed;
            let swap = |p: Vec2| Vec2::new(p.y, p.x);
            if let Some(c) = &mut self.rules.capture {
                c.center = swap(c.center);
            }
            for a in &mut self.agents {
                a.pos = swap(a.pos);
                a.goal = a.goal.map(swap);
                a.velocity = swap(a.velocity);
                a.heading = std::f32::consts::FRAC_PI_2 - a.heading;
            }
        }
        if let Some(event) = &mut self.redirect {
            let offset = &mut event.initial_offset;
            if reflect_x {
                offset.x = -offset.x;
            }
            if reflect_y {
                offset.y = -offset.y;
            }
            if seed & 4 != 0 {
                *offset = Vec2::new(offset.y, offset.x);
            }
        }
        self.grid.dynamics = Dynamics::sample(seed);
        self.grid.objective = Objective {
            profiles: [None; 3],
            rally_radius: self.rules.rally_radius,
            facility: self.rules.facility,
            capture: self.rules.capture,
            independent: self.rules.independent,
            priority: self.rules.priority,
            escort: self.rules.escort,
            deadline: self.rules.deadline,
            shuttle: self.rules.shuttle,
        };
        let mut state = seed ^ order.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        if state == 0 {
            return self;
        }
        for i in (1..self.agents.len()).rev() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            self.agents.swap(i, (state % (i + 1) as u64) as usize);
        }
        self
    }
}
