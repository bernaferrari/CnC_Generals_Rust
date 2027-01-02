// Message filter/translator traits and command-evaluator adapters.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

/// Video player interface for playing cutscenes and videos
pub trait VideoPlayerInterface: SubsystemInterface + Send + Sync {
    // Video player methods would be defined here
    // For now it's just a marker trait
}

