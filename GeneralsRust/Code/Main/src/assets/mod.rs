////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// Asset loading system - Rust implementation based on C++ Win32BIGFile system
// Includes WW3D asset manager and INI parsing for object definitions

pub mod archive;
pub(crate) mod armor_content;
pub(crate) mod object_ini_boot;
pub mod audio;
pub mod big_file;
pub(crate) mod draw_playback;
pub mod ini_parser;
pub mod ini_template_loader;
pub mod local_file_system;
pub mod manager;
pub mod mesh_asset_resolve;
pub mod models;
pub(crate) mod pristine_bones;
pub mod resolver;
pub mod sound_effects;
pub mod textures;
pub mod ww3d_asset_manager;

pub use archive::*;
pub use audio::*;
pub use big_file::*;
pub(crate) use draw_playback::{
    LiveDrawAnimationCompletionTarget, LiveDrawPlayback, LiveDrawPlaybackIdentity,
    LiveDrawPlaybackKey, NativeDrawOwnerId,
};
pub use ini_parser::*;
pub use local_file_system::LocalFileSystem;
pub use manager::*;
pub use mesh_asset_resolve::{
    MeshResolveHonesty, MeshResolveResult, PLACEHOLDER_MODEL_KEY, create_placeholder_mesh_model,
    drawable_w3d_model_key, model_key_from_presentation, model_key_from_template,
    remap_model_key_alias, resolve_mesh_for_model_key,
};
pub use models::*;
pub use resolver::LiveAssetResolver;
pub use sound_effects::*;
pub use textures::*;
pub use ww3d_asset_manager::*;

mod receiving_object_definitions;
pub(crate) use receiving_object_definitions::ReceivingObjectDefinitions;

mod receiving_object_content;
pub(crate) use receiving_object_content::ReceivingObjectContent;
pub use receiving_object_content::ReceivingStartupContent;

/// Stable, filesystem-safe key for cached map bytes and model inputs.
pub(crate) fn cache_key(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut key = String::with_capacity(64);
    for b in Sha256::digest(bytes).iter() {
        let _ = write!(key, "{b:02x}");
    }
    key
}
