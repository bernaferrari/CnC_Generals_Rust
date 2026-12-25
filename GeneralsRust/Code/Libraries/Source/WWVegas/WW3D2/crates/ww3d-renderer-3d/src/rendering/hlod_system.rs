//! Hierarchical Level of Detail (HLOD) System
//!
//! This module implements HLOD (Hierarchical LOD) which provides advanced
//! level-of-detail management with hierarchical transitions and mesh switching.

use crate::render_object_system::SphereClass;
use crate::rendering::lod_system::{LODLevel, LODManager};
use crate::rendering::mesh_system::{MeshClass, MeshModelClass};
use glam::{Mat4, Vec3};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;
use ww3d_core::w3d_format::{W3dTexCoordStruct, W3dTriangleStruct, W3dVectorStruct};

/// HLOD node representing a hierarchical LOD structure
#[derive(Debug)]
pub struct HLODNode {
    pub name: String,
    pub bounding_sphere: SphereClass,
    pub lod_levels: Vec<HLODLevel>,
    pub children: Vec<HLODNode>,
    pub parent: Option<usize>, // parent node index
    pub current_lod: LODLevel,
    pub transform: Mat4,
    pub visible: bool,
}

impl HLODNode {
    /// Create a new HLOD node
    pub fn new(name: &str, center: Vec3, radius: f32) -> Self {
        Self {
            name: name.to_string(),
            bounding_sphere: SphereClass::new(center, radius),
            lod_levels: Vec::new(),
            children: Vec::new(),
            parent: None,
            current_lod: LODLevel::Highest,
            transform: Mat4::IDENTITY,
            visible: true,
        }
    }

    /// Add an LOD level to this node
    pub fn add_lod_level(&mut self, lod_level: HLODLevel) {
        self.lod_levels.push(lod_level);
        // Sort by distance threshold (assuming levels are added in order)
        self.lod_levels
            .sort_by(|a, b| a.distance_threshold.total_cmp(&b.distance_threshold));
    }

    /// Add a child node
    pub fn add_child(&mut self, mut child: HLODNode) {
        child.parent = Some(self.children.len());
        self.children.push(child);
    }

    /// Update the current LOD based on distance to camera
    pub fn update_lod(&mut self, camera_pos: Vec3, lod_manager: &LODManager) {
        let distance = (self.bounding_sphere.center - camera_pos).length();

        // Determine appropriate LOD level
        let mut best_lod = LODLevel::Lowest;
        for lod_level in &self.lod_levels {
            if distance <= lod_level.distance_threshold {
                best_lod = lod_level.lod_level;
                break;
            }
        }

        // Update transition if needed
        self.current_lod = best_lod;

        // Update children
        for child in &mut self.children {
            child.update_lod(camera_pos, lod_manager);
        }
    }

    /// Set visibility
    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    /// Set transform
    pub fn set_transform(&mut self, transform: Mat4) {
        self.transform = transform;
    }

}

/// HLOD level containing mesh data for a specific LOD
#[derive(Debug)]
pub struct HLODLevel {
    pub lod_level: LODLevel,
    pub distance_threshold: f32,
    pub mesh: MeshClass,
    pub screen_size_threshold: f32,
}

impl HLODLevel {
    /// Create a new HLOD level
    pub fn new(lod_level: LODLevel, distance_threshold: f32, mesh: MeshClass) -> Self {
        Self {
            lod_level,
            distance_threshold,
            mesh,
            screen_size_threshold: 0.0, // Will be calculated based on mesh size
        }
    }

}

/// HLOD manager for handling hierarchical LOD systems
pub struct HLODManager {
    pub lod_manager: LODManager,
    pub root_nodes: Vec<HLODNode>,
    pub node_map: HashMap<String, usize>, // name to index mapping
}

impl HLODManager {
    /// Create a new HLOD manager
    pub fn new() -> Self {
        Self {
            lod_manager: LODManager::new(),
            root_nodes: Vec::new(),
            node_map: HashMap::new(),
        }
    }

    /// Add a root HLOD node
    pub fn add_root_node(&mut self, node: HLODNode) {
        let index = self.root_nodes.len();
        self.node_map.insert(node.name.clone(), index);
        self.root_nodes.push(node);
    }

    /// Get a node by name
    pub fn get_node(&self, name: &str) -> Option<&HLODNode> {
        self.node_map
            .get(name)
            .and_then(|&index| self.root_nodes.get(index))
    }

    fn default_screen_size_threshold(lod_level: LODLevel) -> f32 {
        match lod_level {
            LODLevel::Highest => 1000.0,
            LODLevel::High => 500.0,
            LODLevel::Medium => 200.0,
            LODLevel::Low => 75.0,
            LODLevel::Lowest => 25.0,
        }
    }

    fn optimize_node_structure(node: &mut HLODNode) {
        let mut levels = std::mem::take(&mut node.lod_levels);
        levels.sort_by(|a, b| {
            a.distance_threshold
                .partial_cmp(&b.distance_threshold)
                .unwrap_or(Ordering::Equal)
        });

        let mut seen_lods = [false; 5];
        let mut normalized_levels = Vec::with_capacity(levels.len());
        for mut level in levels {
            let lod_index = level.lod_level as usize;
            if lod_index >= seen_lods.len() || seen_lods[lod_index] {
                continue;
            }
            seen_lods[lod_index] = true;
            if level.screen_size_threshold <= 0.0 {
                level.screen_size_threshold = Self::default_screen_size_threshold(level.lod_level);
            }
            normalized_levels.push(level);
        }

        let mut previous_distance = 0.0f32;
        for level in &mut normalized_levels {
            if level.distance_threshold <= previous_distance {
                level.distance_threshold = previous_distance + 0.01;
            }
            previous_distance = level.distance_threshold;
        }
        node.lod_levels = normalized_levels;

        for (child_index, child) in node.children.iter_mut().enumerate() {
            child.parent = Some(child_index);
            Self::optimize_node_structure(child);
        }
    }

    fn build_billboard_impostor_mesh(
        node_name: &str,
        bounds: SphereClass,
        source_mesh: &MeshClass,
    ) -> MeshClass {
        let mut impostor = source_mesh.clone();
        impostor.name = format!("{}_impostor", node_name);

        let mut model = source_mesh
            .model
            .as_ref()
            .map(|existing| (**existing).clone())
            .unwrap_or_else(|| MeshModelClass::new(&impostor.name));

        let radius = bounds.radius.max(0.01);
        let center = bounds.center;
        let normal = W3dVectorStruct {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        };

        model.name = impostor.name.clone();
        model.vertices = vec![
            W3dVectorStruct {
                x: center.x - radius,
                y: center.y - radius,
                z: center.z,
            },
            W3dVectorStruct {
                x: center.x + radius,
                y: center.y - radius,
                z: center.z,
            },
            W3dVectorStruct {
                x: center.x + radius,
                y: center.y + radius,
                z: center.z,
            },
            W3dVectorStruct {
                x: center.x - radius,
                y: center.y + radius,
                z: center.z,
            },
        ];
        model.normals = vec![normal; 4];
        model.triangles = vec![
            W3dTriangleStruct {
                vindex: [0, 1, 2],
                attributes: 0,
                normal,
                distance: 0.0,
            },
            W3dTriangleStruct {
                vindex: [0, 2, 3],
                attributes: 0,
                normal,
                distance: 0.0,
            },
        ];
        model.texture_coords = vec![
            W3dTexCoordStruct { u: 0.0, v: 1.0 },
            W3dTexCoordStruct { u: 1.0, v: 1.0 },
            W3dTexCoordStruct { u: 1.0, v: 0.0 },
            W3dTexCoordStruct { u: 0.0, v: 0.0 },
        ];
        model.stage_texture_coords = vec![model.texture_coords.clone()];
        model.per_stage_face_texcoord_ids = vec![vec![[0, 1, 2], [0, 2, 3]]];
        model.vertex_count = model.vertices.len() as u32;
        model.index_count = (model.triangles.len() * 3) as u32;

        impostor.model = Some(Arc::new(model));
        impostor.update_cached_bounding_volumes();
        impostor
    }

    fn generate_node_impostors(node: &mut HLODNode) {
        if let Some(last_lod) = node.lod_levels.last_mut() {
            let has_complex_geometry = last_lod
                .mesh
                .model
                .as_ref()
                .map(|model| model.vertices.len() > 4 || model.triangles.len() > 2)
                .unwrap_or(true);

            if has_complex_geometry {
                let source_mesh = last_lod.mesh.clone();
                last_lod.mesh = Self::build_billboard_impostor_mesh(
                    &node.name,
                    node.bounding_sphere,
                    &source_mesh,
                );
                if last_lod.screen_size_threshold <= 0.0 {
                    last_lod.screen_size_threshold =
                        Self::default_screen_size_threshold(last_lod.lod_level);
                }
            }
        }

        for child in &mut node.children {
            Self::generate_node_impostors(child);
        }
    }

    /// Optimize HLOD tree structure and LOD thresholds.
    pub fn optimize_tree(&mut self) {
        for node in &mut self.root_nodes {
            Self::optimize_node_structure(node);
        }

        // Render larger nodes first to improve front-loaded culling.
        self.root_nodes.sort_by(|a, b| {
            b.bounding_sphere
                .radius
                .partial_cmp(&a.bounding_sphere.radius)
                .unwrap_or(Ordering::Equal)
        });

        self.node_map.clear();
        for (index, node) in self.root_nodes.iter().enumerate() {
            self.node_map.insert(node.name.clone(), index);
        }
    }

}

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

    #[test]
    fn optimize_tree_deduplicates_lods_and_populates_thresholds() {
        let mesh = make_test_mesh("optimize_mesh");
        let mut node = HLODNode::new("node_a", Vec3::ZERO, 5.0);
        node.add_lod_level(HLODLevel::new(LODLevel::Medium, 50.0, mesh.clone()));
        node.add_lod_level(HLODLevel::new(LODLevel::Highest, 10.0, mesh.clone()));
        node.add_lod_level(HLODLevel::new(LODLevel::Medium, 25.0, mesh.clone()));

        let mut manager = HLODManager::new();
        manager.add_root_node(node);
        manager.optimize_tree();

        let optimized = manager.get_node("node_a").expect("node must exist");
        assert_eq!(optimized.lod_levels.len(), 2);
        assert_eq!(optimized.lod_levels[0].lod_level, LODLevel::Highest);
        assert_eq!(optimized.lod_levels[1].lod_level, LODLevel::Medium);
        assert!(
            optimized.lod_levels[0].distance_threshold < optimized.lod_levels[1].distance_threshold
        );
        assert!(
            optimized
                .lod_levels
                .iter()
                .all(|level| level.screen_size_threshold > 0.0)
        );
    }

    #[test]
    fn generate_node_impostors_replaces_farthest_lod_with_billboard_mesh() {
        let mesh = make_test_mesh("impostor_source");
        let mut node = HLODNode::new("node_impostor", Vec3::new(2.0, 3.0, 4.0), 6.0);
        node.add_lod_level(HLODLevel::new(LODLevel::High, 20.0, mesh.clone()));
        node.add_lod_level(HLODLevel::new(LODLevel::Lowest, 80.0, mesh));

        HLODManager::generate_node_impostors(&mut node);

        let far_lod = node.lod_levels.last().expect("farthest lod should exist");
        let model = far_lod
            .mesh
            .model
            .as_ref()
            .expect("impostor model should exist");
        assert_eq!(model.vertices.len(), 4);
        assert_eq!(model.triangles.len(), 2);
        assert_eq!(model.index_count, 6);
        assert!(far_lod.mesh.name.ends_with("_impostor"));
    }
}
