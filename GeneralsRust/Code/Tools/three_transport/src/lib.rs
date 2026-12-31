//! HTTP and WebSocket delivery of immutable Three.js snapshots.
//! Each host owns its command queue, publications and asset cache.

pub mod server;
pub mod wire;

mod publication;
use publication::PublishedView;
pub use publication::SharedBridgeState;
use std::sync::Arc;

/// Read-only asset catalog with mutable access for lazy decoding and caching.
/// The server holds the owning host's asset lock only during synchronous access.
pub trait AssetSource: Send + 'static {
    fn list_maps(&self) -> &[String];
    fn list_models(&self) -> &[String];
    fn load_model(&mut self, name: &str) -> Option<Arc<wire::WireW3DModel>>;
    fn load_texture_png(&mut self, name: &str) -> Option<Arc<Vec<u8>>>;
}
