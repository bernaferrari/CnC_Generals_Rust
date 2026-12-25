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

    /// Number of visible chunks still waiting for geometry.
    pub fn pending_visible_chunk_count(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty())
            })
            .count()
    }

    /// Convenience used by renderer diagnostics.
    pub fn visible_chunk_ids(&self) -> Vec<ChunkId> {
        self.chunks
            .values()
            .filter(|chunk| chunk.visible)
            .map(|chunk| chunk.id)
            .collect()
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

}
