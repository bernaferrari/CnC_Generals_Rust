//! Mesh Optimization Algorithms
//!
//! This module provides various mesh optimization techniques including
//! vertex cache optimization, mesh simplification, and performance improvements.

use crate::mesh_geometry::{MeshStats, MeshTriangle};
use crate::*;
use std::collections::{HashMap, HashSet};

/// Edge representation for mesh operations
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Edge {
    pub v0: usize,
    pub v1: usize,
}

impl Edge {
    pub fn new(v0: usize, v1: usize) -> Self {
        Self { v0, v1 }
    }
}

