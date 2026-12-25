//! Hierarchical Level of Detail (HLOD) System
//!
//! This module implements HLOD (Hierarchical LOD) which provides advanced
//! level-of-detail management with hierarchical transitions and mesh switching.

use crate::render_object_system::SphereClass;
use crate::rendering::lod_system::LODLevel;
use crate::rendering::mesh_system::{MeshClass, MeshModelClass};
use glam::{Mat4, Vec3};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;
use ww3d_core::w3d_format::{W3dTexCoordStruct, W3dTriangleStruct, W3dVectorStruct};

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_mesh(name: &str) -> MeshClass {
        let mut mesh = MeshClass::new();
        mesh.name = name.to_string();

        let mut model = MeshModelClass::new(name);
        model.vertices = vec![
            W3dVectorStruct {
                x: -1.0,
                y: -1.0,
                z: 0.0,
            },
            W3dVectorStruct {
                x: 1.0,
                y: -1.0,
                z: 0.0,
            },
            W3dVectorStruct {
                x: 1.0,
                y: 1.0,
                z: 0.0,
            },
            W3dVectorStruct {
                x: -1.0,
                y: 1.0,
                z: 0.0,
            },
            W3dVectorStruct {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        ];
        model.normals = vec![
            W3dVectorStruct {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            };
            model.vertices.len()
        ];
        model.texture_coords = vec![
            W3dTexCoordStruct { u: 0.0, v: 1.0 },
            W3dTexCoordStruct { u: 1.0, v: 1.0 },
            W3dTexCoordStruct { u: 1.0, v: 0.0 },
            W3dTexCoordStruct { u: 0.0, v: 0.0 },
            W3dTexCoordStruct { u: 0.5, v: 0.5 },
        ];
        model.stage_texture_coords = vec![model.texture_coords.clone()];
        model.triangles = vec![
            W3dTriangleStruct {
                vindex: [0, 1, 4],
                attributes: 0,
                normal: W3dVectorStruct {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                distance: 0.0,
            },
            W3dTriangleStruct {
                vindex: [1, 2, 4],
                attributes: 0,
                normal: W3dVectorStruct {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                distance: 0.0,
            },
            W3dTriangleStruct {
                vindex: [2, 3, 4],
                attributes: 0,
                normal: W3dVectorStruct {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                distance: 0.0,
            },
            W3dTriangleStruct {
                vindex: [3, 0, 4],
                attributes: 0,
                normal: W3dVectorStruct {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                distance: 0.0,
            },
        ];
        model.vertex_count = model.vertices.len() as u32;
        model.index_count = (model.triangles.len() * 3) as u32;
        mesh.model = Some(Arc::new(model));
        mesh.update_cached_bounding_volumes();
        mesh
    }

}
