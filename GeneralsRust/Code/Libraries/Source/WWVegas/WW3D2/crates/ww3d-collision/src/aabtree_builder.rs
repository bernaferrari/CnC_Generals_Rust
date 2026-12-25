/// AABTree Builder - Constructs collision trees from geometry (ported from aabtreebuilder.cpp)
///
/// This module builds AABTrees using a recursive partitioning algorithm with:
/// - Surface Area Heuristic (SAH) for plane selection
/// - Axis-aligned splitting planes
/// - Cost-based tree optimization
use crate::aabtree::{AABTree, CullNode};
use glam::Vec3;

const SMALL_VERTEX: f32 = -100000.0;
const BIG_VERTEX: f32 = 100000.0;
/// Matches C++ colmath.cpp:40 - for near-coincident sphere/feature detection
const COINCIDENCE_EPSILON: f32 = 0.000001;

/// Triangle index (matches C++ TriIndex)
#[derive(Debug, Clone, Copy)]
pub struct TriIndex {
    pub i: u32,
    pub j: u32,
    pub k: u32,
}

impl TriIndex {
    pub fn new(i: u32, j: u32, k: u32) -> Self {
        Self { i, j, k }
    }

    pub fn get(&self, index: usize) -> u32 {
        match index {
            0 => self.i,
            1 => self.j,
            2 => self.k,
            _ => panic!("Triangle index out of bounds"),
        }
    }
}

/// Axis-aligned plane
#[derive(Debug, Clone, Copy)]
pub enum AAPlaneAxis {
    X = 0,
    Y = 1,
    Z = 2,
}

#[derive(Debug, Clone)]
pub struct AAPlane {
    pub axis: AAPlaneAxis,
    pub dist: f32,
}

impl AAPlane {
    pub fn new(axis: AAPlaneAxis, dist: f32) -> Self {
        Self { axis, dist }
    }

}

/// Splitting plane evaluation result
struct SplitChoice {
    cost: f32,
    front_count: usize,
    back_count: usize,
    b_min: Vec3,
    b_max: Vec3,
    f_min: Vec3,
    f_max: Vec3,
    plane: AAPlane,
}

impl SplitChoice {
    fn new() -> Self {
        Self {
            cost: f32::MAX,
            front_count: 0,
            back_count: 0,
            b_min: Vec3::splat(BIG_VERTEX),
            b_max: Vec3::splat(SMALL_VERTEX),
            f_min: Vec3::splat(BIG_VERTEX),
            f_max: Vec3::splat(SMALL_VERTEX),
            plane: AAPlane::new(AAPlaneAxis::X, 0.0),
        }
    }
}

/// MSVC CRT `rand()` (the source C++ `AABTreeBuilderClass::Select_Splitting_Plane` uses) over an explicit
/// `holdrand` stream that starts at 1 for each build: `holdrand = holdrand * 214013
/// + 2531011`, result bits 16..30.
fn c_runtime_rand(holdrand: &mut u32) -> u32 {
    *holdrand = holdrand.wrapping_mul(214_013).wrapping_add(2_531_011);
    (*holdrand >> 16) & 0x7fff
}
