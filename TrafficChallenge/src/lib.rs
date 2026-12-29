//! Deterministic traffic laboratory. The planner receives one immutable
//! snapshot per tick. The simulator is the sole owner of movement.
use glam::Vec2;
use serde::Serialize;

#[cfg(target_arch = "wasm32")]
mod guest;
#[cfg(feature = "judge")]
pub mod judge;
#[cfg(any(target_arch = "wasm32", feature = "judge"))]
mod wire;

pub const RELEASE: &str = "traffic-0.2";
#[cfg(any(feature = "flow", feature = "direct"))]
pub mod baselines;
pub mod evaluation;
pub mod physics;
pub mod replay;
pub mod scenarios;
pub mod solver;

pub const HZ: u32 = 30;
pub const DT: f32 = 1.0 / HZ as f32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Kind {
    Tank,
    Car,
    Infantry,
}

impl Kind {
    /// Half length along the heading and half width across it.
    pub fn half(self) -> Vec2 {
        match self {
            Self::Tank => Vec2::new(16., 10.),
            Self::Car => Vec2::new(12., 8.),
            Self::Infantry => Vec2::splat(2.5),
        }
    }

    pub fn speed(self) -> f32 {
        match self {
            Self::Tank => 48.,
            Self::Car => 72.,
            Self::Infantry => 38.,
        }
    }

    pub fn accel(self) -> f32 {
        match self {
            Self::Tank => 55.,
            Self::Car => 95.,
            Self::Infantry => 160.,
        }
    }

    pub fn turn_rate(self) -> f32 {
        match self {
            Self::Tank => 1.65,
            Self::Car => 2.4,
            Self::Infantry => 7.,
        }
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
    pub fn tolerance(&self) -> f32 {
        match self.kind {
            Kind::Infantry => 5.,
            Kind::Tank | Kind::Car => 10.,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Command {
    /// Desired velocity in world units per second. Zero requests a stop.
    pub velocity: Vec2,
}

#[derive(Debug, Clone, Serialize)]
pub struct Grid {
    pub width: usize,
    pub height: usize,
    pub cell: f32,
    pub blocked: Vec<bool>,
}

impl Grid {
    pub fn new(width: usize, height: usize, cell: f32) -> Self {
        assert!(width > 0 && height > 0 && cell.is_finite() && cell > 0.);
        Self {
            width,
            height,
            cell,
            blocked: vec![false; width * height],
        }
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

    pub fn center(&self, x: i32, y: i32) -> Vec2 {
        Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * self.cell
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Scene {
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
        if seed == 0 && order == 0 {
            return self;
        }
        let grid = &mut self.grid;
        let reflect_x = seed & 1 != 0;
        let reflect_y = seed & 2 != 0;
        // Reversing the full array reflects both axes at once.
        if reflect_y {
            grid.blocked.reverse();
        }
        if reflect_x != reflect_y {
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
                if blocked {
                    transposed.block(i / grid.width, i % grid.width);
                }
            }
            *grid = transposed;
            let swap = |p: Vec2| Vec2::new(p.y, p.x);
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
