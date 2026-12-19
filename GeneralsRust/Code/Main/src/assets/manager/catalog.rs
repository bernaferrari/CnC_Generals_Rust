////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! Object/INI definition catalogs, snapshots, overrides, and archive file access.

use super::{AssetManager, W3dAssetSource};
use crate::assets::archive::ArchiveFileSystem;
use crate::assets::ini_parser::{AuthoredConditionModelSelection, AuthoredDrawModel};
use anyhow::{Result, anyhow};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl AssetManager {
    /// Get texture for an object from WW3D Asset Manager
    /// Returns the texture filename defined for the object in INI files
    pub fn get_texture_for_object(&self, object_name: &str) -> Option<String> {
        self.ww3d_manager.get_texture_for_object(object_name)
    }

    /// Get model for an object from WW3D Asset Manager
    /// Returns the model filename defined for the object in INI files
    pub fn get_model_for_object(&self, object_name: &str) -> Option<String> {
        self.ww3d_manager.get_model_for_object(object_name)
    }

    /// Select the first source-authored Draw model for this exact Object INI
    /// identity and the frozen ModelConditionFlags bit bank.
    ///
    /// This intentionally does not route through `get_model_for_object`: that
    /// cache holds the pristine/default model and would overwrite a condition
    /// model such as `AVPaladin_D`.
    pub fn select_model_for_object_conditions(
        &self,
        object_name: &str,
        condition_bits: u128,
    ) -> Option<AuthoredConditionModelSelection> {
        self.ww3d_manager
            .select_model_for_object_conditions(object_name, condition_bits)
    }

    /// Select every exact model supplied by the Object's source-authored Draw
    /// modules, preserving declaration order and repeated W3D names.
    pub fn select_draw_models_for_object_conditions(
        &self,
        object_name: &str,
        condition_bits: u128,
    ) -> Option<Vec<AuthoredDrawModel>> {
        self.ww3d_manager
            .select_draw_models_for_object_conditions(object_name, condition_bits)
    }

    /// Immutable view retained while a presentation roster resolves its Draw rows.
    pub(crate) fn object_catalog(&self) -> Arc<crate::assets::ww3d_asset_manager::ObjectCatalog> {
        self.ww3d_manager.object_catalog()
    }

    /// Apply C++ `findTransitionForSig` playback for one live object.
    pub(crate) fn apply_live_draw_transition_playback(
        &self,
        playback_by_module: &mut HashMap<
            crate::assets::LiveDrawPlaybackKey,
            crate::assets::LiveDrawPlayback,
        >,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        object_name: &str,
        dest_models: Vec<AuthoredDrawModel>,
    ) -> Vec<AuthoredDrawModel> {
        match self
            .ww3d_manager
            .resolve_object_definition(object_name, None)
        {
            Some(definition) => definition.apply_live_draw_transition_playback(
                playback_by_module,
                identity,
                dest_models,
            ),
            None => dest_models,
        }
    }

    /// Get full object definition from WW3D Asset Manager
    pub fn get_object_definition(
        &self,
        object_name: &str,
    ) -> Option<&crate::assets::ObjectDefinition> {
        self.ww3d_manager.get_object_definition(object_name)
    }

    /// Resolve object definition using name with optional model hint fallback
    pub fn resolve_object_definition(
        &self,
        object_name: &str,
        model_hint: Option<&str>,
    ) -> Option<&crate::assets::ObjectDefinition> {
        self.ww3d_manager
            .resolve_object_definition(object_name, model_hint)
    }

    /// Check if an object is defined in the WW3D Asset Manager
    pub fn has_object_definition(&self, object_name: &str) -> bool {
        self.ww3d_manager.has_object(object_name)
    }

    /// Get total count of loaded object definitions
    pub fn get_object_definition_count(&self) -> usize {
        self.ww3d_manager.object_count()
    }

    /// Return an owned, deterministically ordered snapshot of the resolved
    /// retail Object INI definitions.
    ///
    /// GameLogic uses this at world initialization to seed exact template
    /// identities without holding the global asset-manager lock while it
    /// constructs gameplay state.
    /// Owned receiving-content snapshot. Never query an ambient WeaponStore.
    pub(crate) fn weapon_definitions_snapshot(&self) -> generals_sim::weapon::WeaponCatalog {
        self.weapon_definitions.clone()
    }

    /// Admit only this application's upgrade definitions to a new session.
    pub(crate) fn upgrade_definitions_snapshot(
        &self,
    ) -> Option<game_engine::common::system::upgrade::UpgradeCenter> {
        self.upgrade_definitions.clone()
    }

    /// Freeze only the sciences admitted by this application for a new session.
    pub(crate) fn science_facts_snapshot(
        &self,
    ) -> Option<game_engine::common::rts::science::ScienceNameFacts> {
        self.science_definitions
            .as_ref()
            .map(game_engine::common::rts::science::ScienceNameFacts::from_store)
    }

    pub fn object_definitions_snapshot(&self) -> Vec<(String, crate::assets::ObjectDefinition)> {
        self.ww3d_manager.object_definitions_snapshot()
    }

    /// Overlay leftover map.ini Object CREATE_OVERRIDES onto WW3D object definitions.
    pub fn overlay_object_create_overrides(
        &mut self,
        name: &str,
        reskin_from: &str,
        properties: &std::collections::HashMap<String, String>,
    ) {
        self.ww3d_manager
            .overlay_object_create_overrides(name, reskin_from, properties);
    }

    #[cfg(test)]
    pub(crate) fn admit_test_object_definition(
        &mut self,
        definition: crate::assets::ObjectDefinition,
    ) {
        self.ww3d_manager.admit_test_object_definition(definition);
    }

    /// Check if file exists in archives
    pub fn does_file_exist(&self, filename: &str) -> bool {
        if !self.initialized {
            return false;
        }
        self.archive_system.does_file_exist(filename)
    }

    /// Resolve the archive that currently owns the provided file.
    pub fn get_archive_filename_for_file(&self, filename: &str) -> Option<String> {
        self.archive_system.get_archive_filename_for_file(filename)
    }

    /// Check if a virtual archive path can be opened with the active mount set.
    pub fn can_open_file_sync(&mut self, filename: &str) -> bool {
        if !self.initialized {
            return false;
        }
        self.archive_system.open_reader(filename).is_ok()
    }

    /// Borrow the exact local/BIG filesystem mounted by this asset manager.
    /// Receiving terrain passes this borrow through source-tile hydration so a
    /// virtual filename is resolved by the active application's mount owner.
    pub(crate) fn archive_file_system_mut(&mut self) -> &mut ArchiveFileSystem {
        &mut self.archive_system
    }

    /// Resolve an extracted W3D file through this owner's configured language,
    /// mod, install, and repository roots. The owned miss cache follows this
    /// AssetManager's lifetime and cannot suppress another manager's lookup.
    pub fn find_filesystem_w3d(&mut self, model_key: &str) -> Option<PathBuf> {
        self.archive_system.find_filesystem_w3d(model_key)
    }

    /// C++ W3DFileSystem asks FileSystem to open the local file before the
    /// ArchiveFileSystem fallback. Keep this source choice attached to the
    /// manager that owns both the local roots and BIG mounts.
    pub(crate) fn w3d_asset_source(&mut self, model_key: &str) -> W3dAssetSource {
        self.find_filesystem_w3d(model_key)
            .map(W3dAssetSource::Extracted)
            .unwrap_or(W3dAssetSource::Archive)
    }

    /// Extract raw file data from archives
    pub async fn extract_file(&mut self, filename: &str) -> Result<Vec<u8>> {
        self.extract_file_sync(filename)
    }

    pub fn extract_file_sync(&mut self, filename: &str) -> Result<Vec<u8>> {
        if !self.initialized {
            return Err(anyhow!("AssetManager not initialized"));
        }
        self.archive_system.open_file_sync(filename)
    }

    pub(crate) fn selected_mod(&self) -> Option<&Path> {
        self.archive_system.selected_mod()
    }

    pub(crate) fn read_mod_definition(&mut self, path: &str) -> Result<Option<Vec<u8>>> {
        self.archive_system.read_mod_definition(path)
    }

    /// Read startup definitions through this application's mounted archive.
    /// The archive reads synchronously, so no asset lock crosses an await.
    pub(crate) fn read_ordered_ini_sources<'a>(
        &mut self,
        paths: &[&'a str],
        read_loose: impl FnMut(&str) -> Option<String>,
    ) -> std::result::Result<Vec<(&'a str, String)>, String> {
        if !self.initialized {
            return Err("asset manager not initialized".into());
        }
        self.archive_system
            .read_ordered_ini_sources(paths, read_loose)
    }

    /// Strict receiving definition admission preserves missing/read-error identity.
    pub(crate) fn read_optional_definition_source(
        &mut self,
        filename: &str,
    ) -> Result<Option<Vec<u8>>> {
        if !self.initialized {
            return Err(anyhow!("AssetManager not initialized"));
        }
        self.archive_system
            .read_optional_definition_source(filename)
    }

    /// List all available files in archives
    pub fn list_all_files(&self) -> Vec<String> {
        if !self.initialized {
            return Vec::new();
        }
        self.archive_system.list_all_files()
    }

    /// Get loaded archives
    pub fn get_loaded_archives(&self) -> Vec<String> {
        if !self.initialized {
            return Vec::new();
        }
        self.archive_system.get_loaded_archives()
    }

    /// Mount `-mod` BIG/dir into the live extract archive (overwrite).
    pub fn load_user_mods(&mut self, mod_dir: &str, mod_big: &str) -> anyhow::Result<()> {
        self.archive_system.load_user_mods(mod_dir, mod_big)
    }
}
