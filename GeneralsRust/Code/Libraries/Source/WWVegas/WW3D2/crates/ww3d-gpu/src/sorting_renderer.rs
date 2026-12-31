//! Per-triangle sorting renderer (C++ `SortingRendererClass`,
//! `WW3D2/sortingrenderer.cpp`).
//!
//! Translucent passes of sorting meshes are not drawn when they are inserted.
//! `Flush` pools every queued node, computes each triangle's view-space depth
//! at its centroid, sorts all triangles of all nodes together back to front,
//! and draws each run of consecutive triangles that belong to one node with
//! that node's render state (`Flush_Sorting_Pool`). Triangles of different
//! meshes therefore interleave by depth instead of whole meshes being ordered.
//!
//! C++ `SortingRendererClass` is a static class; here every renderer owns its
//! own [`SortingRenderer`] so two game instances never flush each other's
//! triangles.

use std::ops::Range;
use std::sync::Arc;

/// CPU geometry of one inserted draw, read by the depth sort.
#[derive(Clone)]
pub struct SortingGeometry {
    /// Model-space positions, numbered like the node's vertex buffer.
    pub positions: Arc<[glam::Vec3]>,
    /// Posed homogeneous positions, when the vertex shader performs skinning.
    pub skinned_positions: Option<Arc<[glam::Vec4]>>,
    /// Triangle list indices into `positions` / the vertex buffer.
    pub indices: Arc<[u32]>,
    /// The node's triangles within `indices` (multiple of 3 long).
    pub index_range: Range<u32>,
    /// Model to view transform at insertion (C++ `sorting_state.world *
    /// sorting_state.view`).
    pub world_view: glam::Mat4,
}

impl SortingGeometry {
    fn triangle_count(&self) -> u32 {
        (self.index_range.end.saturating_sub(self.index_range.start)) / 3
    }
}

/// Sample the same palette and influences as the live skinned vertex shader.
/// The homogeneous component is retained: shader weights are not normalized.
pub fn skin_sorting_positions(
    positions: &[glam::Vec3],
    influences: &[([u32; 4], [f32; 4])],
    palette: &[glam::Mat4],
) -> Arc<[glam::Vec4]> {
    assert_eq!(positions.len(), influences.len());
    assert!(!palette.is_empty());
    positions.iter().zip(influences).map(|(position, (indices, weights))| {
        let mut result = glam::Vec4::ZERO;
        for (&index, &weight) in indices.iter().zip(weights) {
            if weight > 0.0 {
                result += (palette[(index as usize).min(palette.len() - 1)] * position.extend(1.0)) * weight;
            }
        }
        result
    }).collect()
}

/// Render state a node was inserted with (C++ `RenderStateStruct`).
#[derive(Clone)]
pub struct SortingState {
    pub vertex_buffer: Arc<wgpu::Buffer>,
    pub pipeline: Arc<wgpu::RenderPipeline>,
    pub bind_groups: Vec<Arc<wgpu::BindGroup>>,
    /// Dynamic offsets per bind group (empty = none), parallel to `bind_groups`.
    pub bind_group_offsets: Vec<Vec<u32>>,
}

/// One inserted translucent draw (C++ `SortingNodeStruct`).
#[derive(Clone)]
pub struct SortingNode {
    pub state: SortingState,
    pub geometry: SortingGeometry,
}

fn pool_triangles<'a>(
    geometries: impl IntoIterator<Item = &'a SortingGeometry>,
    pool: &mut Vec<PooledTriangle>,
) {
    pool.clear();
    for (node_index, geometry) in geometries.into_iter().enumerate() {
        let depth_row = geometry.world_view.row(2);
        let range = geometry.index_range.start as usize..geometry.index_range.end as usize;
        let Some(indices) = geometry.indices.get(range) else {
            continue;
        };
        for (triangle, corners) in indices.chunks_exact(3).enumerate() {
            let Some(sum) = corners.iter().try_fold(glam::Vec4::ZERO, |sum, &index| {
                let index = index as usize;
                let position = match &geometry.skinned_positions {
                    Some(positions) => *positions.get(index)?,
                    None => geometry.positions.get(index)?.extend(1.0),
                };
                Some(sum + position)
            }) else {
                continue;
            };
            pool.push(PooledTriangle {
                node: node_index as u32,
                first_index: geometry.index_range.start + triangle as u32 * 3,
                depth: depth_row.dot(sum / 3.0),
            });
        }
    }
    sort_pool(pool);
}

// Port of sortingrenderer.cpp Sort. Its quicksort exchanges equal keys,
// unlike a stable sort; that affects alpha blending of coplanar triangles.
fn sort_pool(pool: &mut [PooledTriangle]) {
    if pool.len() <= 16 {
        for i in 1..pool.len() {
            let value = pool[i];
            let mut j = i;
            while j > 0 && pool[j - 1].depth > value.depth {
                pool[j] = pool[j - 1];
                j -= 1;
            }
            pool[j] = value;
        }
        return;
    }

    let last = pool.len() - 1;
    pool.swap(pool.len() / 2, 1);
    if pool[1].depth > pool[last].depth {
        pool.swap(1, last);
    }
    if pool[0].depth > pool[last].depth {
        pool.swap(0, last);
    }
    if pool[1].depth > pool[0].depth {
        pool.swap(1, 0);
    }
    let pivot = pool[0].depth;
    let mut left = 1;
    let mut right = last;
    loop {
        left += 1;
        while left < last && pool[left].depth < pivot {
            left += 1;
        }
        right -= 1;
        while right > 1 && pool[right].depth > pivot {
            right -= 1;
        }
        if right < left {
            break;
        }
        pool.swap(left, right);
    }
    pool.swap(0, right);
    let (lower, pivot_and_upper) = pool.split_at_mut(right);
    let upper = &mut pivot_and_upper[1..];
    if lower.len() > upper.len() {
        sort_pool(upper);
        sort_pool(lower);
    } else {
        sort_pool(lower);
        sort_pool(upper);
    }
}

/// C++ `TempIndexStruct`: one pooled triangle and its sort depth.
#[derive(Clone, Copy)]
struct PooledTriangle {
    node: u32,
    /// Offset of the triangle's first index in its node's `indices`.
    first_index: u32,
    /// View-space z of the centroid.
    depth: f32,
}

/// Smallest sorted index buffer, in bytes.
const MIN_INDEX_BUFFER_BYTES: u64 = 64 * 1024;

/// Sorting renderer for translucent triangles.
pub struct SortingRenderer {
    nodes: Vec<SortingNode>,
    pool: Vec<PooledTriangle>,
    sorted_indices: Vec<u32>,
    /// Grow-only sorted index buffer; flushes within a frame append at
    /// `index_cursor` so a later flush never overwrites indices an earlier
    /// one's draws still read.
    index_buffer: Option<wgpu::Buffer>,
    index_cursor: u64,
    enable_triangle_draw: bool,
}

impl Default for SortingRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl SortingRenderer {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            pool: Vec::new(),
            sorted_indices: Vec::new(),
            index_buffer: None,
            index_cursor: 0,
            enable_triangle_draw: true,
        }
    }

    /// Start a frame: sorted indices are written from the buffer start again.
    pub fn begin_frame(&mut self) {
        self.index_cursor = 0;
    }

    /// C++ `Insert_Triangles`: queue a node for the next flush.
    pub fn insert_triangles(&mut self, node: SortingNode) {
        if node.geometry.triangle_count() > 0 {
            self.nodes.push(node);
        }
    }

    /// Queued nodes.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Queued triangles over every node.
    pub fn triangle_count(&self) -> usize {
        self.nodes
            .iter()
            .map(|node| node.geometry.triangle_count() as usize)
            .sum()
    }

    pub fn is_triangle_draw_enabled(&self) -> bool {
        self.enable_triangle_draw
    }

    /// Drop queued nodes without drawing.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.pool.clear();
    }

    /// Draw every queued triangle back to front into `pass`, then clear.
    ///
    /// The sorted index stream goes into one grow-only index buffer; each
    /// run of triangles sharing a node is one indexed draw against that
    /// node's vertex buffer (C++ `Flush_Sorting_Pool`).
    pub fn flush(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pass: &mut wgpu::RenderPass<'_>,
    ) {
        if !self.enable_triangle_draw || self.nodes.is_empty() {
            self.clear();
            return;
        }
        pool_triangles(self.nodes.iter().map(|node| &node.geometry), &mut self.pool);
        if self.pool.is_empty() {
            self.clear();
            return;
        }

        self.sorted_indices.clear();
        for triangle in &self.pool {
            let indices = &self.nodes[triangle.node as usize].geometry.indices;
            let first = triangle.first_index as usize;
            self.sorted_indices.extend_from_slice(&indices[first..first + 3]);
        }
        let bytes: &[u8] = bytemuck::cast_slice(&self.sorted_indices);
        let size = bytes.len() as wgpu::BufferAddress;
        let fits = self
            .index_buffer
            .as_ref()
            .is_some_and(|buffer| self.index_cursor + size <= buffer.size());
        if !fits {
            // The old buffer stays alive while earlier draws reference it.
            let needed = self.index_cursor.max(MIN_INDEX_BUFFER_BYTES / 2) + size;
            self.index_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Sorting Renderer Indices"),
                size: needed.next_power_of_two().max(MIN_INDEX_BUFFER_BYTES),
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.index_cursor = 0;
        }
        let Some(index_buffer) = self.index_buffer.as_ref() else {
            self.clear();
            return;
        };
        let offset = self.index_cursor;
        queue.write_buffer(index_buffer, offset, bytes);
        // Index data is 4-byte aligned already; keep `write_buffer`'s alignment.
        self.index_cursor = offset + size.next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
        pass.set_index_buffer(index_buffer.slice(offset..offset + size), wgpu::IndexFormat::Uint32);

        let mut run_start = 0usize;
        while run_start < self.pool.len() {
            let node_index = self.pool[run_start].node;
            let run_end = self.pool[run_start..]
                .iter()
                .position(|triangle| triangle.node != node_index)
                .map_or(self.pool.len(), |offset| run_start + offset);
            let state = &self.nodes[node_index as usize].state;
            pass.set_pipeline(&state.pipeline);
            for (slot, bind_group) in state.bind_groups.iter().enumerate() {
                let offsets = state
                    .bind_group_offsets
                    .get(slot)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                pass.set_bind_group(slot as u32, bind_group.as_ref(), offsets);
            }
            pass.set_vertex_buffer(0, state.vertex_buffer.slice(..));
            pass.draw_indexed((run_start * 3) as u32..(run_end * 3) as u32, 0, 0..1);
            run_start = run_end;
        }
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad_geometry(z: f32, world: glam::Mat4) -> SortingGeometry {
        // Two triangles, the second one 10 units farther along -Z.
        let positions: Arc<[glam::Vec3]> = Arc::from(vec![
            glam::Vec3::new(0.0, 0.0, z),
            glam::Vec3::new(1.0, 0.0, z),
            glam::Vec3::new(0.0, 1.0, z),
            glam::Vec3::new(0.0, 0.0, z - 10.0),
            glam::Vec3::new(1.0, 0.0, z - 10.0),
            glam::Vec3::new(0.0, 1.0, z - 10.0),
        ]);
        SortingGeometry {
            positions,
            skinned_positions: None,
            indices: Arc::from(vec![0, 1, 2, 3, 4, 5]),
            index_range: 0..6,
            world_view: world,
        }
    }

    #[test]
    fn translucent_triangles_interleave_in_view_depth_order_across_draws() {
        let front = quad_geometry(-1.0, glam::Mat4::IDENTITY);
        let rear = quad_geometry(-1.0, glam::Mat4::from_translation(glam::Vec3::NEG_Z * 5.0));
        let mut pool = Vec::new();
        pool_triangles([&front, &rear], &mut pool);
        let order: Vec<_> = pool.iter().map(|face| (face.node, face.first_index)).collect();
        assert_eq!(order, [(1, 3), (0, 3), (1, 0), (0, 0)]);
    }
}
