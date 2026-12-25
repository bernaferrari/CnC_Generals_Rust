//! Mesh Optimization Algorithms
//!
//! This module provides various mesh optimization techniques including
//! vertex cache optimization, mesh simplification, and performance improvements.

use crate::mesh_geometry::{MeshStats, MeshTriangle};
use crate::*;
use std::collections::{HashMap, HashSet};

/// Mesh optimization utilities
pub struct MeshOptimizer;

impl MeshOptimizer {
    /// Optimize mesh for vertex cache efficiency
    pub fn optimize_vertex_cache(mesh: &mut MeshGeometry) {
        let triangles = mesh.triangles.clone();
        let mut vertex_scores = vec![0.0; mesh.vertices.len()];

        // Calculate vertex scores based on triangle adjacency
        for triangle in &triangles {
            for &vertex_index in &triangle.indices {
                vertex_scores[vertex_index as usize] += 1.0;
            }
        }

        // Sort triangles by average vertex score (highest first)
        let mut triangle_indices: Vec<usize> = (0..triangles.len()).collect();
        triangle_indices.sort_by(|&a, &b| {
            let score_a = triangles[a]
                .indices
                .iter()
                .map(|&idx| vertex_scores[idx as usize])
                .sum::<f32>()
                / 3.0;
            let score_b = triangles[b]
                .indices
                .iter()
                .map(|&idx| vertex_scores[idx as usize])
                .sum::<f32>()
                / 3.0;
            score_b.total_cmp(&score_a)
        });

        // Reorder triangles
        let mut new_triangles = Vec::new();
        for &index in &triangle_indices {
            new_triangles.push(triangles[index]);
        }

        mesh.triangles = new_triangles;
    }

    /// Remove duplicate vertices within a threshold
    pub fn remove_duplicate_vertices(mesh: &mut MeshGeometry, threshold: f32) {
        let mut vertex_map = HashMap::new();
        let mut new_vertices = Vec::new();
        let mut index_map = vec![0; mesh.vertices.len()];

        for (i, vertex) in mesh.vertices.iter().enumerate() {
            let position_key = (
                (vertex.position.x / threshold).round() as i32,
                (vertex.position.y / threshold).round() as i32,
                (vertex.position.z / threshold).round() as i32,
            );

            if let Some(&existing_index) = vertex_map.get(&position_key) {
                index_map[i] = existing_index;
            } else {
                let new_index = new_vertices.len();
                new_vertices.push(*vertex);
                vertex_map.insert(position_key, new_index);
                index_map[i] = new_index;
            }
        }

        // Update triangle indices
        for triangle in &mut mesh.triangles {
            triangle.indices[0] = index_map[triangle.indices[0] as usize] as u32;
            triangle.indices[1] = index_map[triangle.indices[1] as usize] as u32;
            triangle.indices[2] = index_map[triangle.indices[2] as usize] as u32;
        }

        mesh.vertices = new_vertices;
    }

    /// Compute mesh statistics
    pub fn compute_mesh_stats(mesh: &MeshGeometry) -> MeshStats {
        let vertex_count = mesh.vertex_count();
        let triangle_count = mesh.triangle_count();

        // Calculate bounding box volume
        let bb_volume = mesh.bounding_box.extent.x
            * mesh.bounding_box.extent.y
            * mesh.bounding_box.extent.z
            * 8.0;

        // Calculate surface area
        let surface_area = mesh
            .triangles
            .iter()
            .map(|triangle| {
                let v0 = mesh.vertices[triangle.indices[0] as usize].position;
                let v1 = mesh.vertices[triangle.indices[1] as usize].position;
                let v2 = mesh.vertices[triangle.indices[2] as usize].position;

                let edge1 = v1 - v0;
                let edge2 = v2 - v0;
                edge1.cross(edge2).length() * 0.5
            })
            .sum();

        MeshStats {
            vertex_count,
            triangle_count,
            material_count: mesh.materials.len(),
            bounding_box_volume: bb_volume,
            surface_area,
        }
    }

    /// Get the total number of indices in a set of triangle strips
    ///
    /// Strips are stored as: [length, index1, index2, ..., length, index1, ...]
    pub fn get_strip_index_count(strips: &[Vec<u32>]) -> usize {
        strips.iter().map(|strip| strip.len()).sum()
    }

    /// Combine multiple triangle strips into a single optimized strip
    ///
    /// This implements the C++ `StripOptimizerClass::Combine_Strips` algorithm.
    /// Uses degenerate triangles to connect separate strips.
    pub fn combine_strips(strips: &[Vec<u32>]) -> Vec<u32> {
        if strips.is_empty() {
            return Vec::new();
        }

        if strips.len() == 1 {
            return strips[0].clone();
        }

        // Calculate output size: sum of all strip lengths + 3 indices per join
        let total_indices: usize = strips.iter().map(|s| s.len()).sum();
        let join_count = strips.len() - 1;
        let mut combined = Vec::with_capacity(total_indices + join_count * 3);

        let mut prev_even = true;

        for (i, strip) in strips.iter().enumerate() {
            if strip.is_empty() {
                continue;
            }

            if i != 0 {
                // Duplicate first vertex of new strip to create degenerate triangle
                combined.push(strip[0]);

                // If previous strip had odd length, add another duplicate
                // to maintain proper winding order
                if !prev_even {
                    combined.push(strip[0]);
                }
            }

            // Copy the entire strip
            combined.extend_from_slice(strip);

            // If not the last strip, duplicate last vertex
            if i != strips.len() - 1 {
                if let Some(&last) = strip.last() {
                    combined.push(last);
                }
            }

            // Track if this strip has even length (affects winding)
            prev_even = strip.len() % 2 == 0;
        }

        combined
    }

    /// Optimize the order of triangle strips for better cache coherency
    ///
    /// Reorders strips so that strips with shared vertices are placed adjacently.
    /// This implements the C++ `StripOptimizerClass::Optimize_Strip_Order` algorithm.
    pub fn optimize_strip_order(strips: &mut Vec<Vec<u32>>) {
        if strips.len() <= 1 {
            return;
        }

        let mut optimized = Vec::with_capacity(strips.len());
        let mut used = vec![false; strips.len()];

        // Start with the first strip
        optimized.push(strips[0].clone());
        used[0] = true;

        // Greedily select the next strip that shares the most vertices
        for _ in 1..strips.len() {
            let Some(prev_strip) = optimized.last() else {
                break;
            };
            let mut best_index = None;
            let mut best_similarity = 0;

            for (j, strip) in strips.iter().enumerate() {
                if used[j] {
                    continue;
                }

                let similarity = Self::compute_strip_similarity(prev_strip, strip);
                if similarity > best_similarity {
                    best_similarity = similarity;
                    best_index = Some(j);
                }
            }

            if let Some(index) = best_index {
                optimized.push(strips[index].clone());
                used[index] = true;
            } else {
                // Find any unused strip
                for (j, strip) in strips.iter().enumerate() {
                    if !used[j] {
                        optimized.push(strip.clone());
                        used[j] = true;
                        break;
                    }
                }
            }
        }

        *strips = optimized;
    }

    /// Compute similarity between two strips (number of shared vertices)
    fn compute_strip_similarity(strip_a: &[u32], strip_b: &[u32]) -> usize {
        let mut count = 0;

        for &index_a in strip_a {
            for &index_b in strip_b {
                if index_a == index_b {
                    count += 1;
                    break; // Count each shared vertex only once
                }
            }
        }

        count
    }

    /// Optimize triangle order for better vertex cache performance
    ///
    /// Reorders triangles so triangles that share vertices are placed adjacently.
    /// This implements the C++ `StripOptimizerClass::Optimize_Triangle_Order` algorithm.
    pub fn optimize_triangle_order(mesh: &mut MeshGeometry) {
        if mesh.triangles.is_empty() {
            return;
        }

        let mut optimized = Vec::with_capacity(mesh.triangles.len());
        let mut used = vec![false; mesh.triangles.len()];

        // Start with the first triangle
        optimized.push(mesh.triangles[0]);
        used[0] = true;

        // Greedily select the next triangle that shares the most vertices
        for _ in 1..mesh.triangles.len() {
            let Some(prev) = optimized.last() else {
                break;
            };
            let mut best_index = None;
            let mut best_similarity = 0;

            for (j, triangle) in mesh.triangles.iter().enumerate() {
                if used[j] {
                    continue;
                }

                let similarity = Self::compute_triangle_similarity(prev, triangle);
                if similarity > best_similarity {
                    best_similarity = similarity;
                    best_index = Some(j);

                    // If we found 2 shared vertices (an edge), that's the best we can get
                    if similarity >= 2 {
                        break;
                    }
                }
            }

            if let Some(index) = best_index {
                optimized.push(mesh.triangles[index]);
                used[index] = true;
            } else {
                // Find any unused triangle
                for (j, triangle) in mesh.triangles.iter().enumerate() {
                    if !used[j] {
                        optimized.push(*triangle);
                        used[j] = true;
                        break;
                    }
                }
            }
        }

        mesh.triangles = optimized;
    }

    /// Compute similarity between two triangles (number of shared vertices)
    fn compute_triangle_similarity(tri_a: &MeshTriangle, tri_b: &MeshTriangle) -> usize {
        let mut count = 0;

        for &va in &tri_a.indices {
            for &vb in &tri_b.indices {
                if va == vb {
                    count += 1;
                    break;
                }
            }
        }

        count
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh_geometry::MeshVertex;
    use glam::Vec2;

    #[test]
    fn test_vertex_cache_optimization() {
        let mut mesh = MeshGeometry::new();

        // Add some vertices and triangles
        mesh.add_vertex(MeshVertex::new(Vec3::ZERO, Vec3::Y, Vec2::ZERO));
        mesh.add_vertex(MeshVertex::new(Vec3::X, Vec3::Y, Vec2::new(1.0, 0.0)));
        mesh.add_vertex(MeshVertex::new(Vec3::Z, Vec3::Y, Vec2::new(0.0, 1.0)));
        mesh.add_vertex(MeshVertex::new(
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::Y,
            Vec2::ONE,
        ));

        mesh.add_triangle(MeshTriangle::new(0, 1, 2, 0));
        mesh.add_triangle(MeshTriangle::new(1, 2, 3, 0));

        let original_triangles = mesh.triangles.clone();
        MeshOptimizer::optimize_vertex_cache(&mut mesh);

        // The triangles should be reordered (though in this simple case it might stay the same)
        assert_eq!(mesh.triangle_count(), original_triangles.len());
    }

    #[test]
    fn test_duplicate_vertex_removal() {
        let mut mesh = MeshGeometry::new();

        // Add duplicate vertices
        mesh.add_vertex(MeshVertex::new(Vec3::ZERO, Vec3::Y, Vec2::ZERO));
        mesh.add_vertex(MeshVertex::new(
            Vec3::new(0.001, 0.0, 0.0),
            Vec3::Y,
            Vec2::ZERO,
        ));

        mesh.add_triangle(MeshTriangle::new(0, 1, 0, 0)); // Degenerate triangle

        MeshOptimizer::remove_duplicate_vertices(&mut mesh, 0.01);

        // Should have welded the vertices
        assert_eq!(mesh.vertex_count(), 1);
    }

    #[test]
    fn test_mesh_stats() {
        let cube = MeshBuilder::create_cube(2.0);
        let stats = MeshOptimizer::compute_mesh_stats(&cube);

        assert_eq!(stats.vertex_count, 8);
        assert_eq!(stats.triangle_count, 12);
        assert!(stats.surface_area > 0.0);
    }

    #[test]
    fn test_combine_strips() {
        let strip1 = vec![0, 1, 2, 3, 4];
        let strip2 = vec![5, 6, 7, 8];
        let strip3 = vec![9, 10, 11];

        let strips = vec![strip1.clone(), strip2.clone(), strip3.clone()];
        let combined = MeshOptimizer::combine_strips(&strips);

        // Combined strip should be longer than individual strips
        // and contain all original indices plus degenerate triangles
        assert!(combined.len() > strip1.len() + strip2.len() + strip3.len());

        // Should contain all original indices
        for &idx in &strip1 {
            assert!(combined.contains(&idx));
        }
        for &idx in &strip2 {
            assert!(combined.contains(&idx));
        }
        for &idx in &strip3 {
            assert!(combined.contains(&idx));
        }
    }

    #[test]
    fn test_combine_empty_strips() {
        let empty: Vec<Vec<u32>> = Vec::new();
        let combined = MeshOptimizer::combine_strips(&empty);
        assert!(combined.is_empty());

        let single = vec![vec![0, 1, 2, 3]];
        let combined_single = MeshOptimizer::combine_strips(&single);
        assert_eq!(combined_single, vec![0, 1, 2, 3]);
    }

    #[test]
    fn test_optimize_strip_order() {
        // Create strips with some shared vertices
        let mut strips = vec![
            vec![0, 1, 2, 3], // Shares 0 and 1 with strip 1
            vec![0, 1, 4, 5], // Shares 0 and 1 with strip 0
            vec![6, 7, 8, 9], // No shared vertices
        ];

        MeshOptimizer::optimize_strip_order(&mut strips);

        // After optimization, strips 0 and 1 should be adjacent
        assert_eq!(strips.len(), 3);

        // First two strips should share vertices
        let similarity = MeshOptimizer::compute_strip_similarity(&strips[0], &strips[1]);
        assert!(similarity > 0, "First two strips should share vertices");
    }

    #[test]
    fn test_optimize_triangle_order() {
        let mut mesh = MeshGeometry::new();

        // Create vertices
        for i in 0..6 {
            mesh.add_vertex(MeshVertex::new(
                Vec3::new(i as f32, 0.0, 0.0),
                Vec3::Y,
                Vec2::ZERO,
            ));
        }

        // Add triangles with some shared edges
        mesh.add_triangle(MeshTriangle::new(0, 1, 2, 0)); // Shares edge 1-2 with tri 1
        mesh.add_triangle(MeshTriangle::new(1, 2, 3, 0)); // Shares edge 1-2 with tri 0
        mesh.add_triangle(MeshTriangle::new(4, 5, 3, 0)); // Less connected

        MeshOptimizer::optimize_triangle_order(&mut mesh);

        // After optimization, triangles 0 and 1 should be adjacent
        assert_eq!(mesh.triangle_count(), 3);

        // First two triangles should share vertices
        let similarity =
            MeshOptimizer::compute_triangle_similarity(&mesh.triangles[0], &mesh.triangles[1]);
        assert!(similarity >= 2, "First two triangles should share an edge");
    }

    #[test]
    fn test_get_strip_index_count() {
        let strips = vec![vec![0, 1, 2, 3], vec![4, 5, 6], vec![7, 8, 9, 10, 11]];

        let count = MeshOptimizer::get_strip_index_count(&strips);
        assert_eq!(count, 4 + 3 + 5);
    }
}
