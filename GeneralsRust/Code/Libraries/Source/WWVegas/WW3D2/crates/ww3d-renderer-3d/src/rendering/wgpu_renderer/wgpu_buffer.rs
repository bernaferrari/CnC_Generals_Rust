//! WGPU Buffer Management
//!
//! This module handles vertex and index buffer management for WGPU,
//! equivalent to the DirectX8 vertex/index buffer functionality.

use crate::core::error::{Error, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use bytemuck::{Pod, Zeroable};
use wgpu::{Buffer, BufferDescriptor, BufferUsages, Device};

/// CPU view returned by vertex/index `lock`. `unlock` uploads `data` at `offset`.
#[derive(Debug, Clone)]
pub struct BufferLock {
    pub offset: u64,
    pub data: Vec<u8>,
}

/// Reference counting for engine resources
pub trait EngineRef {
    fn add_engine_ref(&self);
    fn release_engine_ref(&self);
    fn engine_ref_count(&self) -> u32;
}

/// WGPU Vertex Buffer wrapper
#[derive(Debug)]
pub struct WgpuVertexBuffer {
    /// WGPU buffer handle
    buffer: Arc<Buffer>,
    size: u64,
    /// Number of vertices
    vertex_count: u32,
    /// Vertex stride/size in bytes (FVF stride)
    vertex_stride: u32,
    /// True while a CPU lock is outstanding.
    locked: Arc<AtomicBool>,
    /// Reference count
    ref_count: std::sync::atomic::AtomicU32,
}

impl WgpuVertexBuffer {
    /// Create a new vertex buffer
    pub fn new(
        device: &Device,
        data: &[u8],
        vertex_stride: u32,
        usage: BufferUsages,
    ) -> Result<Self> {
        let size = data.len() as u64;
        let vertex_count = size / vertex_stride as u64;

        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("WW3D Vertex Buffer"),
            size,
            usage: usage | BufferUsages::VERTEX,
            mapped_at_creation: true,
        });

        // Copy data to buffer
        {
            let mut view = buffer.slice(..).get_mapped_range_mut().expect("buffer map");
            view.copy_from_slice(data);
        }
        buffer.unmap();

        Ok(Self {
            buffer: Arc::new(buffer),
            size,
            vertex_count: vertex_count as u32,
            vertex_stride,
            locked: Arc::new(AtomicBool::new(false)),
            ref_count: std::sync::atomic::AtomicU32::new(1),
        })
    }

    /// Create a vertex buffer with initial data
    pub fn with_data<T: Pod>(device: &Device, vertices: &[T], usage: BufferUsages) -> Result<Self> {
        let data = bytemuck::cast_slice(vertices);
        let vertex_stride = std::mem::size_of::<T>() as u32;
        Self::new(device, data, vertex_stride, usage)
    }

    /// Create an empty vertex buffer
    pub fn empty(
        device: &Device,
        vertex_count: u32,
        vertex_stride: u32,
        usage: BufferUsages,
    ) -> Result<Self> {
        let size = vertex_count as u64 * vertex_stride as u64;

        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("WW3D Empty Vertex Buffer"),
            size,
            usage: usage | BufferUsages::VERTEX,
            mapped_at_creation: false,
        });

        Ok(Self {
            buffer: Arc::new(buffer),
            size,
            vertex_count,
            vertex_stride,
            locked: Arc::new(AtomicBool::new(false)),
            ref_count: std::sync::atomic::AtomicU32::new(1),
        })
    }

    /// Get the WGPU buffer handle
    pub fn buffer(&self) -> &Arc<Buffer> {
        &self.buffer
    }

    /// Get buffer size in bytes
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Get vertex count
    pub fn vertex_count(&self) -> u32 {
        self.vertex_count
    }

    /// Get vertex stride
    pub fn vertex_stride(&self) -> u32 {
        self.vertex_stride
    }

    /// Update buffer data
    pub fn update_data(&self, queue: &wgpu::Queue, offset: u64, data: &[u8]) -> Result<()> {
        if offset + data.len() as u64 > self.size {
            return Err(Error::BufferOverflow("Buffer size exceeded".to_string()));
        }

        queue.write_buffer(&self.buffer, offset, data);
        Ok(())
    }

    /// DX8 `VertexBuffer::Lock`. Returns a zeroed writable byte view of `size`
    /// bytes at `offset`. `discard` matches `D3DLOCK_DISCARD` (contents are not
    /// preserved). [`unlock`](Self::unlock) uploads the view into this buffer.
    pub fn lock(&self, offset: u64, size: u64, discard: bool) -> Result<BufferLock> {
        if size == 0 || offset.saturating_add(size) > self.size {
            return Err(Error::BufferOverflow("Vertex buffer lock range".to_string()));
        }
        if self.locked.swap(true, Ordering::AcqRel) {
            return Err(Error::BufferOverflow("Vertex buffer already locked".to_string()));
        }
        let _ = discard;
        Ok(BufferLock {
            offset,
            data: vec![0u8; size as usize],
        })
    }

    /// DX8 `VertexBuffer::Unlock`. Writes the locked bytes into the existing GPU buffer.
    pub fn unlock(&self, queue: &wgpu::Queue, view: BufferLock) -> Result<()> {
        if !self.locked.load(Ordering::Acquire) {
            return Err(Error::BufferOverflow("Vertex buffer not locked".to_string()));
        }
        self.update_data(queue, view.offset, &view.data)?;
        self.locked.store(false, Ordering::Release);
        Ok(())
    }

    /// Get buffer usage
    pub fn usage(&self) -> BufferUsages {
        // This information isn't directly available from the buffer
        // In practice, we'd need to store this separately
        BufferUsages::VERTEX
    }
}

impl EngineRef for WgpuVertexBuffer {
    fn add_engine_ref(&self) {
        self.ref_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn release_engine_ref(&self) {
        let old_count = self
            .ref_count
            .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        if old_count == 1 {
            // Buffer will be dropped when this Arc goes out of scope
        }
    }

    fn engine_ref_count(&self) -> u32 {
        self.ref_count.load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl Clone for WgpuVertexBuffer {
    fn clone(&self) -> Self {
        Self {
            buffer: Arc::clone(&self.buffer),
            size: self.size,
            vertex_count: self.vertex_count,
            vertex_stride: self.vertex_stride,
            locked: Arc::clone(&self.locked),
            ref_count: std::sync::atomic::AtomicU32::new(
                self.ref_count.load(std::sync::atomic::Ordering::Relaxed),
            ),
        }
    }
}

impl PartialEq for WgpuVertexBuffer {
    fn eq(&self, other: &Self) -> bool {
        // Compare Arc pointers and other fields
        Arc::ptr_eq(&self.buffer, &other.buffer)
            && self.size == other.size
            && self.vertex_count == other.vertex_count
            && self.vertex_stride == other.vertex_stride
    }
}

/// WGPU Index Buffer wrapper
#[derive(Debug)]
pub struct WgpuIndexBuffer {
    /// WGPU buffer handle
    buffer: Arc<Buffer>,
    /// Buffer size in bytes
    size: u64,
    /// Number of indices
    index_count: u32,
    /// Index format
    index_format: wgpu::IndexFormat,
    /// DX8 `IndexBufferClass::Type`: 0 DX8, 1 sorting, 2 dynamic DX8, 3 dynamic sorting.
    buffer_type: u32,
    /// True while a CPU lock is outstanding.
    locked: Arc<AtomicBool>,
    /// Reference count
    ref_count: std::sync::atomic::AtomicU32,
}

impl WgpuIndexBuffer {
    /// Create a new index buffer
    pub fn new(
        device: &Device,
        data: &[u8],
        index_format: wgpu::IndexFormat,
        usage: BufferUsages,
    ) -> Result<Self> {
        let size = data.len() as u64;
        let index_count = match index_format {
            wgpu::IndexFormat::Uint16 => size / 2,
            wgpu::IndexFormat::Uint32 => size / 4,
        } as u32;

        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("WW3D Index Buffer"),
            size,
            usage: usage | BufferUsages::INDEX,
            mapped_at_creation: true,
        });

        // Copy data to buffer
        {
            let mut view = buffer.slice(..).get_mapped_range_mut().expect("buffer map");
            view.copy_from_slice(data);
        }
        buffer.unmap();

        Ok(Self {
            buffer: Arc::new(buffer),
            size,
            index_count,
            index_format,
            buffer_type: 0,
            locked: Arc::new(AtomicBool::new(false)),
            ref_count: std::sync::atomic::AtomicU32::new(1),
        })
    }

    /// Create an empty index buffer
    pub fn empty(
        device: &Device,
        index_count: u32,
        index_format: wgpu::IndexFormat,
        usage: BufferUsages,
    ) -> Result<Self> {
        let size = match index_format {
            wgpu::IndexFormat::Uint16 => index_count as u64 * 2,
            wgpu::IndexFormat::Uint32 => index_count as u64 * 4,
        };

        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("WW3D Empty Index Buffer"),
            size,
            usage: usage | BufferUsages::INDEX,
            mapped_at_creation: false,
        });

        Ok(Self {
            buffer: Arc::new(buffer),
            size,
            index_count,
            index_format,
            buffer_type: 0,
            locked: Arc::new(AtomicBool::new(false)),
            ref_count: std::sync::atomic::AtomicU32::new(1),
        })
    }

    /// Get the WGPU buffer handle
    pub fn buffer(&self) -> &Arc<Buffer> {
        &self.buffer
    }

    /// Get buffer size in bytes
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Get index count
    pub fn index_count(&self) -> u32 {
        self.index_count
    }

    /// Get index format
    pub fn index_format(&self) -> wgpu::IndexFormat {
        self.index_format
    }

    /// C++ `IndexBufferClass::Type`.
    pub fn buffer_type(&self) -> u32 {
        self.buffer_type
    }

    /// Update buffer data
    pub fn update_data(&self, queue: &wgpu::Queue, offset: u64, data: &[u8]) -> Result<()> {
        if offset + data.len() as u64 > self.size {
            return Err(Error::BufferOverflow("Buffer size exceeded".to_string()));
        }

        queue.write_buffer(&self.buffer, offset, data);
        Ok(())
    }

    /// DX8 `IndexBuffer::Lock`. Writable byte view uploaded by [`unlock`](Self::unlock).
    pub fn lock(&self, offset: u64, size: u64, discard: bool) -> Result<BufferLock> {
        if size == 0 || offset.saturating_add(size) > self.size {
            return Err(Error::BufferOverflow("Index buffer lock range".to_string()));
        }
        if self.locked.swap(true, Ordering::AcqRel) {
            return Err(Error::BufferOverflow("Index buffer already locked".to_string()));
        }
        let _ = discard;
        Ok(BufferLock {
            offset,
            data: vec![0u8; size as usize],
        })
    }

    /// DX8 `IndexBuffer::Unlock`. Writes the locked bytes into the existing GPU buffer.
    pub fn unlock(&self, queue: &wgpu::Queue, view: BufferLock) -> Result<()> {
        if !self.locked.load(Ordering::Acquire) {
            return Err(Error::BufferOverflow("Index buffer not locked".to_string()));
        }
        self.update_data(queue, view.offset, &view.data)?;
        self.locked.store(false, Ordering::Release);
        Ok(())
    }
}

impl EngineRef for WgpuIndexBuffer {
    fn add_engine_ref(&self) {
        self.ref_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn release_engine_ref(&self) {
        let old_count = self
            .ref_count
            .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        if old_count == 1 {
            // Buffer will be dropped when this Arc goes out of scope
        }
    }

    fn engine_ref_count(&self) -> u32 {
        self.ref_count.load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl Clone for WgpuIndexBuffer {
    fn clone(&self) -> Self {
        Self {
            buffer: Arc::clone(&self.buffer),
            size: self.size,
            index_count: self.index_count,
            index_format: self.index_format,
            buffer_type: self.buffer_type,
            locked: Arc::clone(&self.locked),
            ref_count: std::sync::atomic::AtomicU32::new(
                self.ref_count.load(std::sync::atomic::Ordering::Relaxed),
            ),
        }
    }
}

impl PartialEq for WgpuIndexBuffer {
    fn eq(&self, other: &Self) -> bool {
        // Compare Arc pointers and other fields
        Arc::ptr_eq(&self.buffer, &other.buffer)
            && self.size == other.size
            && self.index_count == other.index_count
            && self.index_format == other.index_format
            && self.buffer_type == other.buffer_type
    }
}

/// Implement EngineRef for Arc<WgpuVertexBuffer> for convenience
impl EngineRef for Arc<WgpuVertexBuffer> {
    fn add_engine_ref(&self) {
        (**self).add_engine_ref()
    }

    fn release_engine_ref(&self) {
        (**self).release_engine_ref()
    }

    fn engine_ref_count(&self) -> u32 {
        (**self).engine_ref_count()
    }
}

/// Implement EngineRef for Arc<WgpuIndexBuffer> for convenience
impl EngineRef for Arc<WgpuIndexBuffer> {
    fn add_engine_ref(&self) {
        (**self).add_engine_ref()
    }

    fn release_engine_ref(&self) {
        (**self).release_engine_ref()
    }

    fn engine_ref_count(&self) -> u32 {
        (**self).engine_ref_count()
    }
}

/// Common vertex format enumeration
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VertexFormat {
    Position,
    PositionNormal,
    PositionColor,
    PositionTexCoord,
    PositionNormalTexCoord,
    PositionNormalColorTexCoord,
}

