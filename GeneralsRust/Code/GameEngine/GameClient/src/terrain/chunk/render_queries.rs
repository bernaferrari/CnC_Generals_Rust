use super::*;

impl ChunkManager {
    /// Validate renderable chunk state for the current frame.
    ///
    /// GPU submission is handled by `TerrainVisualImpl`, but this method mirrors the C++ split
    /// between visibility/update traversal and the draw step.
    pub fn render(&self, _view_matrix: &Mat4, _projection_matrix: &Mat4) -> TerrainResult<()> {
        for chunk in self.chunks.values().filter(|chunk| chunk.visible) {
            if chunk.vertices.is_empty() || chunk.indices.is_empty() {
                // Dirty chunks are expected to be regenerated before they become renderable.
                if !chunk.dirty {
                    log::debug!(
                        "Chunk {} is visible but missing geometry (lod={}, verts={}, indices={})",
                        chunk.id,
                        chunk.lod_level,
                        chunk.vertices.len(),
                        chunk.indices.len()
                    );
                }
            }
        }
        Ok(())
    }

    /// Validate visible chunk state while a render pass is active.
    pub fn render_pass<'a>(&'a self, render_pass: &mut RenderPass<'a>) -> TerrainResult<()> {
        let _ = render_pass;
        self.render(
            &self.view_frustum.view_matrix,
            &self.view_frustum.projection_matrix,
        )
    }

    /// Validate visible chunk state while a depth-only render pass is active.
    pub fn render_depth<'a>(&'a self, render_pass: &mut RenderPass<'a>) -> TerrainResult<()> {
        self.render_pass(render_pass)
    }

    /// Submit GPU draw calls for all visible chunks.
    ///
    /// Caller must set the terrain pipeline and camera bind group (group 0) first.
    /// `bind_group_fn` returns per-chunk texture bind group (group 1). `mesh_fn`
    /// returns (vertex_slice, index_slice, index_count).
    pub fn render_pass_draw<'a, FBindGroup, FMesh>(
        &'a self,
        render_pass: &mut RenderPass<'_>,
        mut bind_group_fn: FBindGroup,
        mut mesh_fn: FMesh,
    ) -> TerrainResult<()>
    where
        FBindGroup: FnMut(ChunkId) -> Option<wgpu::BindGroup>,
        FMesh: FnMut(ChunkId) -> Option<(wgpu::BufferSlice<'a>, wgpu::BufferSlice<'a>, u32)>,
    {
        self.render(
            &self.view_frustum.view_matrix,
            &self.view_frustum.projection_matrix,
        )?;

        for chunk in self.chunks.values().filter(|chunk| {
            chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
        }) {
            if let Some(bg) = bind_group_fn(chunk.id) {
                render_pass.set_bind_group(1, &bg, &[]);
            }

            let Some((vertex_slice, index_slice, index_count)) = mesh_fn(chunk.id) else {
                continue;
            };

            render_pass.set_vertex_buffer(0, vertex_slice);
            render_pass.set_index_buffer(index_slice, wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..index_count, 0, 0..1);
        }

        Ok(())
    }

    /// Number of visible chunks with generated geometry.
    pub fn renderable_chunk_count(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
            })
            .count()
    }

    /// Number of visible chunks still waiting for geometry.
    pub fn pending_visible_chunk_count(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty())
            })
            .count()
    }

    /// Total triangle count for visible chunks.
    pub fn visible_triangle_count(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| chunk.visible)
            .map(|chunk| chunk.indices.len() / 3)
            .sum()
    }

    /// Total vertex count for visible chunks.
    pub fn visible_vertex_count(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| chunk.visible)
            .map(|chunk| chunk.vertices.len())
            .sum()
    }

    /// Returns true when every visible chunk has geometry ready for drawing.
    pub fn all_visible_chunks_renderable(&self) -> bool {
        self.pending_visible_chunk_count() == 0
    }

    /// Convenience used by renderer diagnostics.
    pub fn visible_chunk_ids(&self) -> Vec<ChunkId> {
        self.chunks
            .values()
            .filter(|chunk| chunk.visible)
            .map(|chunk| chunk.id)
            .collect()
    }

    /// Convenience used by renderer diagnostics.
    pub fn pending_visible_chunk_ids(&self) -> Vec<ChunkId> {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty())
            })
            .map(|chunk| chunk.id)
            .collect()
    }

    /// Convenience used by renderer diagnostics.
    pub fn chunk_geometry_revision(&self, chunk_id: ChunkId) -> Option<u64> {
        self.chunks
            .get(&chunk_id)
            .map(|chunk| chunk.geometry_revision)
    }

    /// Sum of all chunk geometry revisions, used by renderer diagnostics/tests.
    pub fn total_geometry_revision(&self) -> u64 {
        self.chunks
            .values()
            .map(|chunk| chunk.geometry_revision)
            .sum()
    }

    /// Number of chunks waiting for terrain geometry regeneration.
    pub fn dirty_chunk_count(&self) -> usize {
        self.chunks.values().filter(|chunk| chunk.dirty).count()
    }

    /// Clear chunk dirty flags for diagnostics that need to observe a later invalidation.
    pub fn clear_dirty_flags_for_diagnostics(&mut self) {
        for chunk in self.chunks.values_mut() {
            chunk.dirty = false;
        }
    }

    /// Total number of chunks currently tracked.
    pub fn total_chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Expose immutable iterator support for downstream render code.
    pub fn iter_chunks(&self) -> impl Iterator<Item = &TerrainChunk> {
        self.chunks.values()
    }

    /// Expose immutable iterator over visible chunks for renderer code.
    pub fn iter_visible_chunks(&self) -> impl Iterator<Item = &TerrainChunk> {
        self.chunks.values().filter(|chunk| chunk.visible)
    }

    /// Expose immutable iterator over renderable visible chunks for renderer code.
    pub fn iter_renderable_visible_chunks(&self) -> impl Iterator<Item = &TerrainChunk> {
        self.chunks.values().filter(|chunk| {
            chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
        })
    }

    /// Expose immutable iterator over pending visible chunks for renderer code.
    pub fn iter_pending_visible_chunks(&self) -> impl Iterator<Item = &TerrainChunk> {
        self.chunks.values().filter(|chunk| {
            chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty())
        })
    }

    /// Report whether any chunks are currently visible.
    pub fn has_visible_chunks(&self) -> bool {
        self.chunks.values().any(|chunk| chunk.visible)
    }

    /// Report whether any visible chunks are awaiting geometry.
    pub fn has_pending_visible_chunks(&self) -> bool {
        self.chunks
            .values()
            .any(|chunk| chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty()))
    }

    /// Report whether any visible chunk is renderable.
    pub fn has_renderable_visible_chunks(&self) -> bool {
        self.chunks
            .values()
            .any(|chunk| chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty())
    }

    /// Count visible chunks by LOD level.
    pub fn visible_chunk_count_by_lod(&self) -> [usize; (MAX_LOD_LEVEL as usize) + 1] {
        let mut counts = [0usize; (MAX_LOD_LEVEL as usize) + 1];
        for chunk in self.chunks.values().filter(|chunk| chunk.visible) {
            let lod = chunk.lod_level.min(MAX_LOD_LEVEL) as usize;
            counts[lod] += 1;
        }
        counts
    }

    /// Count renderable visible chunks by LOD level.
    pub fn renderable_chunk_count_by_lod(&self) -> [usize; (MAX_LOD_LEVEL as usize) + 1] {
        let mut counts = [0usize; (MAX_LOD_LEVEL as usize) + 1];
        for chunk in self.chunks.values().filter(|chunk| {
            chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
        }) {
            let lod = chunk.lod_level.min(MAX_LOD_LEVEL) as usize;
            counts[lod] += 1;
        }
        counts
    }

    /// Count pending visible chunks by LOD level.
    pub fn pending_chunk_count_by_lod(&self) -> [usize; (MAX_LOD_LEVEL as usize) + 1] {
        let mut counts = [0usize; (MAX_LOD_LEVEL as usize) + 1];
        for chunk in self.chunks.values().filter(|chunk| {
            chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty())
        }) {
            let lod = chunk.lod_level.min(MAX_LOD_LEVEL) as usize;
            counts[lod] += 1;
        }
        counts
    }

    /// Aggregate visible geometry memory estimate in bytes.
    pub fn visible_geometry_memory_bytes(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| chunk.visible)
            .map(|chunk| {
                chunk.vertices.len() * std::mem::size_of::<TerrainVertex>()
                    + chunk.indices.len() * std::mem::size_of::<u32>()
            })
            .sum()
    }

    /// Aggregate renderable geometry memory estimate in bytes.
    pub fn renderable_geometry_memory_bytes(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
            })
            .map(|chunk| {
                chunk.vertices.len() * std::mem::size_of::<TerrainVertex>()
                    + chunk.indices.len() * std::mem::size_of::<u32>()
            })
            .sum()
    }

    /// Aggregate pending geometry memory estimate in bytes.
    pub fn pending_geometry_memory_bytes(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty())
            })
            .map(|chunk| {
                chunk.vertices.len() * std::mem::size_of::<TerrainVertex>()
                    + chunk.indices.len() * std::mem::size_of::<u32>()
            })
            .sum()
    }

    /// Returns true when the visible chunk set is empty.
    pub fn visible_set_is_empty(&self) -> bool {
        !self.has_visible_chunks()
    }

    /// Returns true when the renderable visible chunk set is empty.
    pub fn renderable_visible_set_is_empty(&self) -> bool {
        !self.has_renderable_visible_chunks()
    }

    /// Returns true when the pending visible chunk set is empty.
    pub fn pending_visible_set_is_empty(&self) -> bool {
        !self.has_pending_visible_chunks()
    }

    /// Diagnostic summary string for renderer logging.
    pub fn render_diagnostic_summary(&self) -> String {
        let mut lod_counts = [0usize; (MAX_LOD_LEVEL as usize) + 1];
        for chunk in self.chunks.values().filter(|chunk| chunk.visible) {
            let lod = chunk.lod_level.min(MAX_LOD_LEVEL) as usize;
            lod_counts[lod] += 1;
        }

        format!(
            "chunks total={} visible={} renderable={} pending={} tris={} verts={} lods={:?}",
            self.total_chunk_count(),
            self.get_visible_chunks().len(),
            self.renderable_chunk_count(),
            self.pending_visible_chunk_count(),
            self.visible_triangle_count(),
            self.visible_vertex_count(),
            lod_counts,
        )
    }

    /// Generate a concise chunk-id list for diagnostics.
    pub fn renderable_visible_chunk_ids(&self) -> Vec<ChunkId> {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
            })
            .map(|chunk| chunk.id)
            .collect()
    }

    /// Returns true when chunk geometry revisions are monotonically non-zero for visible chunks.
    pub fn visible_chunk_revisions_valid(&self) -> bool {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
            })
            .all(|chunk| chunk.geometry_revision > 0)
    }

    /// Render-time sanity check used by diagnostics.
    pub fn validate_visible_chunk_geometry(&self) -> TerrainResult<()> {
        for chunk in self.chunks.values().filter(|chunk| chunk.visible) {
            if chunk.vertices.is_empty() || chunk.indices.is_empty() {
                continue;
            }
            if chunk.indices.len() % 3 != 0 {
                return Err(TerrainError::InvalidData(format!(
                    "Chunk {} has non-triangle index count {}",
                    chunk.id,
                    chunk.indices.len()
                )));
            }
        }
        Ok(())
    }
}
