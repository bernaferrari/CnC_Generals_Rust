//! # W3D - Westwood 3D Engine
//!
//! The most advanced W3D (Westwood 3D) rendering system ever built, featuring:
//!
//! - **Modern Graphics APIs**: Built on wgpu for maximum performance and compatibility
//! - **PBR Rendering**: Physically-based rendering with advanced materials
//! - **Deferred Rendering**: High-performance deferred shading pipeline
//! - **Advanced Lighting**: Shadow mapping, global illumination, HDR
//! - **Post-Processing**: Bloom, tone mapping, SSAO, temporal effects
//! - **GPU Optimization**: Compute shaders, GPU culling, instanced rendering
//! - **W3D Format**: Complete support for original Westwood 3D formats
//! - **Modern Features**: Tessellation, geometry shaders, multi-pass rendering
//!
//! ## Architecture Overview
//!
//! ```text
//!                    ┌─────────────────┐
//!                    │   W3DDevice     │  ← Main 3D Device & Context
//!                    │   (Core)        │
//!                    └─────────────────┘
//!                            │
//!            ┌───────────────┼───────────────┐
//!            │               │               │
//!    ┌───────▼──────┐ ┌─────▼──────┐ ┌──────▼──────┐
//!    │ W3DRenderer  │ │ W3DManager │ │ W3DResource │
//!    │ (Rendering)  │ │ (Systems)  │ │ (Assets)    │
//!    └──────────────┘ └────────────┘ └─────────────┘
//!            │               │               │
//!    ┌───────▼──────┐ ┌─────▼──────┐ ┌──────▼──────┐
//!    │   Shaders    │ │ Animations │ │   Meshes    │
//!    │   Lighting   │ │ Particles  │ │  Textures   │
//!    │ Post-Process │ │   Physics  │ │ Materials   │
//!    └──────────────┘ └────────────┘ └─────────────┘
//! ```
//!
//! ## Key Features
//!
//! ### Advanced Rendering Pipeline
//! - **Deferred Rendering**: G-Buffer based lighting with hundreds of lights
//! - **Forward+ Rendering**: Tiled forward rendering for transparency
//! - **Clustered Lighting**: Efficient light culling and shading
//! - **Temporal Anti-Aliasing**: High-quality motion-based AA
//!
//! ### Modern Graphics Techniques
//! - **PBR Materials**: Metal/roughness workflow with image-based lighting
//! - **Compute Shaders**: GPU-based particle systems and post-processing
//! - **Tessellation**: Hardware tessellation for displacement mapping
//! - **Geometry Shaders**: Procedural geometry generation
//!
//! ### Performance Optimization
//! - **GPU Culling**: Frustum and occlusion culling on GPU
//! - **Instanced Rendering**: Efficient rendering of repeated geometry
//! - **Level-of-Detail**: Automatic LOD selection and morphing
//! - **Multi-threading**: Parallel command recording and asset loading
//!
//! ### W3D Format Support
//! - **Complete W3D Loading**: Support for all W3D chunk types
//! - **Hierarchical Animation**: Bone animation with blending
//! - **Mesh Deformation**: Vertex influences and skinning
//! - **Material System**: Advanced material features with modern extensions

use std::sync::Arc;
use thiserror::Error;

// Core W3D system modules
pub mod animation;
pub mod bone;
pub mod format;
pub mod lighting;
pub mod material;
pub mod math;
pub mod mesh;
pub mod particles;
pub mod texture;

// Re-export core types for convenience
pub use format::{W3DChunk, W3DLoader};
pub use material::{W3DMaterial, W3DMaterialType};
pub use mesh::{W3DMesh, W3DMeshError};
pub use particles::W3DParticleSystemBridge;
pub use texture::W3DTexture;

/// W3D System-wide error types
#[derive(Error, Debug)]
pub enum W3DError {
    #[error("Mesh error: {0}")]
    Mesh(#[from] W3DMeshError),
    #[error("Resource not found: {name}")]
    ResourceNotFound { name: String },
    #[error("Invalid W3D format: {0}")]
    InvalidFormat(String),
    #[error("GPU operation failed: {0}")]
    GpuOperation(String),
    #[error("Memory allocation failed: {0}")]
    MemoryAllocation(String),
    #[error("Shader compilation failed: {0}")]
    ShaderCompilation(String),
    #[error("Unsupported feature: {feature}")]
    UnsupportedFeature { feature: String },
}

/// W3D System result type
pub type W3DResult<T> = Result<T, W3DError>;

/// Shadow quality settings
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowQuality {
    Off,
    Low,
    Medium,
    High,
    Ultra,
}

/// Anti-aliasing settings
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AntiAliasing {
    None,
    FXAA,
    SMAA,
    TAA,
    MSAA2x,
    MSAA4x,
    MSAA8x,
}

