//! Collision Response System (stubbed to match external signatures).


/// Minimal no-op collision response handler matching the external surface.
pub(crate) struct CollisionResponseHandler;

impl CollisionResponseHandler {
    pub(crate) fn new() -> Self {
        Self
    }
}

impl Default for CollisionResponseHandler {
    fn default() -> Self {
        Self::new()
    }
}

