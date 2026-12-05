//! Legacy effects compatibility surface.
//!
//! The authoritative C++ particle-system port lives in
//! `game_client::effects::particle_manager` / `game_client::effects::particle_system`.
//! This module is intentionally reduced to the legacy Main-crate particle shim because
//! `release_candidate.rs` still constructs those types in a verification-only smoke path.
//! Do not add new callers here; wire production effects through the GameClient port.

pub mod particle_system;
