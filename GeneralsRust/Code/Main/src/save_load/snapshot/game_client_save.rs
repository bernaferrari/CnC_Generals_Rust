//! Drawable records and their receiving GameClient adapter.

use crate::save_load::{SaveLoadError, SaveLoadResult};

pub use generals_presentation::drawable_archive::GameClientArchive;

#[cfg(test)]
pub fn capture_game_client_archive(
    client: &mut game_client::core::game_client::GameClient,
) -> SaveLoadResult<GameClientArchive> {
    client
        .capture_archive()
        .map_err(SaveLoadError::Serialization)
}

/// Rust owner-managed auxiliaries are persisted by their module's template continuation.
#[cfg(feature = "game_client")]
pub(crate) fn capture_game_client_archive_excluding_owned(
    client: &mut game_client::core::game_client::GameClient,
    owned: &[game_client::core::game_client::NativeAuxiliaryReceipt],
) -> SaveLoadResult<GameClientArchive> {
    client
        .capture_archive_with_owned_auxiliaries(owned)
        .map_err(SaveLoadError::Serialization)
}

/// Validate the typed companion before a staged world can commit. Nested
/// module payload validity remains owned by GameClient's post-commit native
/// reconstruction, exactly as in the positional implementation.
pub fn validate_game_client_archive(archive: &GameClientArchive) -> SaveLoadResult<()> {
    archive
        .validate()
        .map_err(|error| SaveLoadError::Serialization(format!("invalid CHUNK_GameClient: {error}")))
}

#[cfg(test)]
pub fn restore_game_client_from_archive(
    client: &mut game_client::core::game_client::GameClient,
    archive: &GameClientArchive,
) -> SaveLoadResult<()> {
    client
        .restore_from_archive(archive)
        .map_err(SaveLoadError::Serialization)
}
