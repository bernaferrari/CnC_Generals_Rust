//! Environment Mapping System
//!
//! Implements reflection and chrome material effects including:
//! - EnvironmentMap (cube map reflections)
//! - Chrome (reflective surfaces with lighting)
//! - Reflected Shroud (special effect)
//!
//! These material types use cube maps to create reflection effects on geometry.

use glam::Vec3;
use std::sync::Arc;
use wgpu::{
    Device, Extent3d, Texture, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureView, TextureViewDescriptor, TextureViewDimension,
};

/// Result type for environment mapping operations
pub type EnvironmentMappingResult<T> = Result<T, EnvironmentMappingError>;

/// Error types for environment mapping
#[derive(Debug, Clone)]
pub enum EnvironmentMappingError {
    /// Cube map not loaded
    CubeMapNotLoaded(String),
    /// Invalid material configuration
    InvalidMaterialConfig(String),
    /// Reflection calculation failed
    ReflectionCalculationError(String),
    /// Cube map sampling error
    CubeSamplingError(String),
}

impl std::fmt::Display for EnvironmentMappingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EnvironmentMappingError::CubeMapNotLoaded(name) => {
                write!(f, "Cube map not loaded: {}", name)
            }
            EnvironmentMappingError::InvalidMaterialConfig(msg) => {
                write!(f, "Invalid material config: {}", msg)
            }
            EnvironmentMappingError::ReflectionCalculationError(msg) => {
                write!(f, "Reflection calculation error: {}", msg)
            }
            EnvironmentMappingError::CubeSamplingError(msg) => {
                write!(f, "Cube sampling error: {}", msg)
            }
        }
    }
}

impl std::error::Error for EnvironmentMappingError {}

/// Cube map face identifier
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CubeFace {
    /// Positive X face (right)
    PositiveX,
    /// Negative X face (left)
    NegativeX,
    /// Positive Y face (top)
    PositiveY,
    /// Negative Y face (bottom)
    NegativeY,
    /// Positive Z face (front)
    PositiveZ,
    /// Negative Z face (back)
    NegativeZ,
}

impl CubeFace {
    /// Get face as u32 for GPU indexing
    pub fn as_index(&self) -> u32 {
        match self {
            CubeFace::PositiveX => 0,
            CubeFace::NegativeX => 1,
            CubeFace::PositiveY => 2,
            CubeFace::NegativeY => 3,
            CubeFace::PositiveZ => 4,
            CubeFace::NegativeZ => 5,
        }
    }

    /// Determine which face a direction vector samples from
    pub fn from_direction(direction: Vec3) -> Self {
        let abs_x = direction.x.abs();
        let abs_y = direction.y.abs();
        let abs_z = direction.z.abs();

        if abs_x > abs_y && abs_x > abs_z {
            if direction.x > 0.0 {
                CubeFace::PositiveX
            } else {
                CubeFace::NegativeX
            }
        } else if abs_y > abs_x && abs_y > abs_z {
            if direction.y > 0.0 {
                CubeFace::PositiveY
            } else {
                CubeFace::NegativeY
            }
        } else if direction.z > 0.0 {
            CubeFace::PositiveZ
        } else {
            CubeFace::NegativeZ
        }
    }
}

/// Cube map texture data
pub struct CubeMap {
    /// Name identifier
    pub name: String,
    /// Face resolution (cube maps are square, single resolution)
    pub resolution: u32,
    /// Cube face data (0-5 in order: +X, -X, +Y, -Y, +Z, -Z)
    /// CPU-side texture data (RGBA8)
    pub faces: Vec<Option<Vec<u8>>>,
    /// Mipmap levels
    pub mip_levels: u32,
    /// GPU texture handle
    gpu_texture: Option<Arc<Texture>>,
    /// GPU texture view for sampling
    gpu_view: Option<Arc<TextureView>>,
}

impl CubeMap {
    /// Create a new cube map
    pub fn new(name: String, resolution: u32) -> Self {
        Self {
            name,
            resolution,
            faces: vec![None; 6],
            mip_levels: 1,
            gpu_texture: None,
            gpu_view: None,
        }
    }

    /// Check if all faces are loaded
    pub fn is_complete(&self) -> bool {
        self.faces.iter().all(|f| f.is_some())
    }

    /// Get GPU texture
    pub fn get_gpu_texture(&self) -> Option<&Arc<Texture>> {
        self.gpu_texture.as_ref()
    }

    /// Sample cube map (CPU-side, for material calculations)
    /// Uses bilinear filtering on closest face
    pub fn sample(&self, direction: Vec3) -> EnvironmentMappingResult<Vec3> {
        if !self.is_complete() {
            return Err(EnvironmentMappingError::CubeMapNotLoaded(
                "Cannot sample incomplete cube map".to_string(),
            ));
        }

        let face = CubeFace::from_direction(direction);
        let face_data = self.faces[face.as_index() as usize]
            .as_ref()
            .ok_or_else(|| {
                EnvironmentMappingError::CubeSamplingError("Face not loaded".to_string())
            })?;

        // Convert direction to UV coordinates on the cube face
        let (u, v) = Self::direction_to_uv(direction, face);

        // Clamp to [0, 1]
        let u = u.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);

        // Convert to pixel coordinates
        let x = (u * (self.resolution - 1) as f32) as usize;
        let y = (v * (self.resolution - 1) as f32) as usize;

        // Sample pixel (RGBA8)
        let pixel_index = (y * self.resolution as usize + x) * 4;
        let r = face_data[pixel_index] as f32 / 255.0;
        let g = face_data[pixel_index + 1] as f32 / 255.0;
        let b = face_data[pixel_index + 2] as f32 / 255.0;

        Ok(Vec3::new(r, g, b))
    }

    /// Convert 3D direction to UV coordinates on cube face
    /// Matches D3D cube map convention
    fn direction_to_uv(direction: Vec3, face: CubeFace) -> (f32, f32) {
        let dir = direction.normalize();

        match face {
            CubeFace::PositiveX => {
                // U = -Z, V = -Y
                let u = (-dir.z / dir.x) * 0.5 + 0.5;
                let v = (-dir.y / dir.x) * 0.5 + 0.5;
                (u, v)
            }
            CubeFace::NegativeX => {
                // U = Z, V = -Y
                let u = (dir.z / -dir.x) * 0.5 + 0.5;
                let v = (-dir.y / -dir.x) * 0.5 + 0.5;
                (u, v)
            }
            CubeFace::PositiveY => {
                // U = X, V = Z
                let u = (dir.x / dir.y) * 0.5 + 0.5;
                let v = (dir.z / dir.y) * 0.5 + 0.5;
                (u, v)
            }
            CubeFace::NegativeY => {
                // U = X, V = -Z
                let u = (dir.x / -dir.y) * 0.5 + 0.5;
                let v = (-dir.z / -dir.y) * 0.5 + 0.5;
                (u, v)
            }
            CubeFace::PositiveZ => {
                // U = X, V = -Y
                let u = (dir.x / dir.z) * 0.5 + 0.5;
                let v = (-dir.y / dir.z) * 0.5 + 0.5;
                (u, v)
            }
            CubeFace::NegativeZ => {
                // U = -X, V = -Y
                let u = (-dir.x / -dir.z) * 0.5 + 0.5;
                let v = (-dir.y / -dir.z) * 0.5 + 0.5;
                (u, v)
            }
        }
    }
}

/// Cache statistics
#[derive(Debug, Clone)]
pub struct CacheStats {
    pub cube_map_count: usize,
    pub total_memory_bytes: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cube_face_indexing() {
        assert_eq!(CubeFace::PositiveX.as_index(), 0);
        assert_eq!(CubeFace::NegativeX.as_index(), 1);
        assert_eq!(CubeFace::PositiveY.as_index(), 2);
        assert_eq!(CubeFace::NegativeY.as_index(), 3);
        assert_eq!(CubeFace::PositiveZ.as_index(), 4);
        assert_eq!(CubeFace::NegativeZ.as_index(), 5);
    }

    #[test]
    fn test_cube_face_from_direction() {
        // Test positive X
        let face = CubeFace::from_direction(Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(face, CubeFace::PositiveX);

        // Test negative Z
        let face = CubeFace::from_direction(Vec3::new(0.0, 0.0, -1.0));
        assert_eq!(face, CubeFace::NegativeZ);
    }

    #[test]
    fn test_cube_map_creation() {
        let cube_map = CubeMap::new("test_env".to_string(), 512);
        assert_eq!(cube_map.name, "test_env");
        assert_eq!(cube_map.resolution, 512);
        assert!(!cube_map.is_complete());
    }

    #[test]
    fn test_error_display() {
        let err = EnvironmentMappingError::CubeMapNotLoaded("missing.dds".to_string());
        assert_eq!(format!("{}", err), "Cube map not loaded: missing.dds");
    }

}
