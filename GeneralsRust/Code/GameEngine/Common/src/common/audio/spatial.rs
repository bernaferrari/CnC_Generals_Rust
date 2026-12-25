//! 3D Spatial Audio System with HRTF Support
//!
//! This module implements advanced 3D spatial audio processing including:
//! - Head-Related Transfer Function (HRTF) processing
//! - Distance-based attenuation
//! - Doppler effect simulation
//! - Environmental occlusion and reverb
//! - Multi-listener support for split-screen scenarios

use generals_game_domain::math::PortableMath as _;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[cfg(feature = "audio")]
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::common::audio::{AudioHandle, Coord3D, Real, TimeOfDay};

/// 3D audio position in world space
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position3D {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Position3D {
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn distance_to(&self, other: &Position3D) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        let dz = self.z - other.z;
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    pub fn lerp(&self, other: &Position3D, t: f32) -> Position3D {
        Position3D {
            x: self.x + t * (other.x - self.x),
            y: self.y + t * (other.y - self.y),
            z: self.z + t * (other.z - self.z),
        }
    }
}

impl Default for Position3D {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    }
}

impl From<[f32; 3]> for Position3D {
    fn from(array: [f32; 3]) -> Self {
        Self::new(array[0], array[1], array[2])
    }
}

impl From<Position3D> for [f32; 3] {
    fn from(pos: Position3D) -> Self {
        [pos.x, pos.y, pos.z]
    }
}

/// 3D direction vector (normalized)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Direction3D {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Direction3D {
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        let magnitude = (x * x + y * y + z * z).sqrt();
        if magnitude > 0.0 {
            Self {
                x: x / magnitude,
                y: y / magnitude,
                z: z / magnitude,
            }
        } else {
            Self {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            }
        }
    }

    pub fn dot(&self, other: &Direction3D) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(&self, other: &Direction3D) -> Direction3D {
        Direction3D::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub fn angle_between(&self, other: &Direction3D) -> f32 {
        self.dot(other).clamp(-1.0, 1.0).p_acos()
    }
}

impl Default for Direction3D {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z: -1.0,
        } // Forward direction
    }
}

impl From<[f32; 3]> for Direction3D {
    fn from(array: [f32; 3]) -> Self {
        Self::new(array[0], array[1], array[2])
    }
}

impl From<Direction3D> for [f32; 3] {
    fn from(dir: Direction3D) -> [f32; 3] {
        [dir.x, dir.y, dir.z]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_position_3d_operations() {
        let pos1 = Position3D::new(0.0, 0.0, 0.0);
        let pos2 = Position3D::new(3.0, 4.0, 0.0);
        assert_eq!(pos1.distance_to(&pos2), 5.0);

        let direction = pos1.direction_to(&pos2);
        assert_eq!(direction.x, 0.6);
        assert_eq!(direction.y, 0.8);
        assert_eq!(direction.z, 0.0);
    }

    #[test]
    fn test_direction_3d_operations() {
        let dir1 = Direction3D::new(1.0, 0.0, 0.0);
        let dir2 = Direction3D::new(0.0, 1.0, 0.0);

        assert_eq!(dir1.dot(&dir2), 0.0);

        let cross = dir1.cross(&dir2);
        assert_eq!(cross.z, 1.0);

        let angle = dir1.angle_between(&dir2);
        assert!((angle - std::f32::consts::PI / 2.0).abs() < 0.001);
    }

}
