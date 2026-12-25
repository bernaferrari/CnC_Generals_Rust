//! Helpers to convert asset prototypes into runtime LOD objects.

use super::lod_object::{LodLevel, TransformNodeInstance};
use glam::{Mat4, Vec3};
use std::collections::HashSet;
use std::sync::Arc;
use ww3d_assets::{
    AggregatePrototype,
    assets::AssetManager,
    prototypes::{
        CollectionPrototype, HlodAggregateEntry, HlodPrototype, LodModelPrototype, MeshPrototype,
    },
};

#[derive(Debug, Clone)]
struct MeshBounds {
    min: Vec3,
    max: Vec3,
    triangles: usize,
    vertices: usize,
}

