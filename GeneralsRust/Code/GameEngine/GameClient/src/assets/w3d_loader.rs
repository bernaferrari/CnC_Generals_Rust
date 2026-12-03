//! GameClient admission for retail Westwood chunk files.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub use ww3d_assets::W3DModel;
pub use ww3d_core::W3DError;

use super::AssetError;

#[derive(Default)]
pub struct W3DLoader {
    stats: Mutex<(u64, Duration)>,
}

impl W3DLoader {
    pub fn new() -> Result<Self, W3DError> {
        Ok(Self::default())
    }

    /// Parse the bytes supplied by the caller. AssetManager owns the cache and
    /// passes replacement bytes here when a file changes.
    pub async fn load_model(&self, data: &[u8], path: &Path) -> Result<Arc<W3DModel>, AssetError> {
        let started = Instant::now();
        let model = ww3d_assets::W3DLoader::load_from_bytes(data).map_err(|error| {
            AssetError::LoadingFailed {
                path: path.display().to_string(),
                error: error.to_string(),
            }
        })?;
        if model.meshes.is_empty()
            && model.hierarchies.is_empty()
            && model.animations.is_empty()
            && model.hlods.is_empty()
            && model.hmodels.is_empty()
        {
            return Err(AssetError::LoadingFailed {
                path: path.display().to_string(),
                error: "W3D contains no supported model data".into(),
            });
        }
        let mut stats = self.stats.lock().unwrap_or_else(|error| error.into_inner());
        stats.0 += 1;
        stats.1 += started.elapsed();
        Ok(Arc::new(model))
    }

    pub fn get_stats(&self) -> W3DLoaderStats {
        let (models_loaded, total_parse_time) =
            *self.stats.lock().unwrap_or_else(|error| error.into_inner());
        W3DLoaderStats {
            models_loaded,
            total_parse_time_ms: total_parse_time.as_millis() as u64,
            average_parse_time_ms: if models_loaded == 0 {
                0.0
            } else {
                total_parse_time.as_secs_f32() * 1000.0 / models_loaded as f32
            },
        }
    }
}

#[derive(Debug)]
pub struct W3DLoaderStats {
    pub models_loaded: u64,
    pub total_parse_time_ms: u64,
    pub average_parse_time_ms: f32,
}
