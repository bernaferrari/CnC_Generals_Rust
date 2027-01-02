// GameClient errors and startup-movie action helpers.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

/// Error types for GameClient operations
#[derive(Debug, thiserror::Error)]
pub enum GameClientError {
    #[error("Initialization failed: {0}")]
    InitializationFailed(String),

    #[error("Subsystem error: {0}")]
    SubsystemError(String),

    #[error("Drawable not found: {0:?}")]
    DrawableNotFound(DrawableId),

    #[error("Resource loading failed: {0}")]
    ResourceLoadingFailed(String),

    #[error("Invalid operation: {0}")]
    InvalidOperation(String),

    #[error("Memory allocation failed")]
    OutOfMemory,

    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),

    #[error("Generic error: {0}")]
    GenericError(#[from] Box<dyn std::error::Error + Send + Sync>),
}

impl From<Box<dyn std::error::Error>> for GameClientError {
    fn from(error: Box<dyn std::error::Error>) -> Self {
        // Convert the error to a string and create a Send + Sync box
        let error_string = error.to_string();
        let sendable_error: Box<dyn std::error::Error + Send + Sync> =
            Box::new(std::io::Error::other(error_string));
        GameClientError::GenericError(sendable_error)
    }
}
