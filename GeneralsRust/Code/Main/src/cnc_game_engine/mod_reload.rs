//! An edited mod file takes effect with the next match, without a restart.
//!
//! Units and weapons are read again when a file of the active mods changed
//! since they were last read, and so are models and textures. Buttons,
//! sciences and upgrades are wired into the menus once and need a restart.

use super::*;
use std::hash::{Hash, Hasher};
use std::path::Path;

/// Names, sizes and dates of the files in the active mods.
pub(super) fn stamp(selected: Option<&Path>) -> u64 {
    fn walk(path: &Path, depth: u32, files: &mut Vec<(std::path::PathBuf, u64, Option<std::time::SystemTime>)>) {
        let Ok(facts) = std::fs::metadata(path) else { return };
        if facts.is_file() {
            files.push((path.to_owned(), facts.len(), facts.modified().ok()));
        } else if depth < 16 {
            for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
                walk(&entry.path(), depth + 1, files);
            }
        }
    }
    let mut files = Vec::new();
    if let Some(selected) = selected {
        walk(selected, 0, &mut files);
    }
    files.sort_unstable();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    files.hash(&mut hasher);
    hasher.finish()
}

impl CnCGameEngine {
    /// Called right before a map is loaded, while no unit exists.
    pub(super) fn reload_edited_mod(&mut self) {
        let assets = std::sync::Arc::clone(&self.application.application_assets);
        let content = {
            let mut manager = crate::lock_or_recover(&assets);
            let now = stamp(manager.selected_mod());
            if now == self.application.mod_stamp {
                return;
            }
            self.application.mod_stamp = now;
            manager.clear_caches();
            self.read_edited_mod(&mut manager)
        };
        let result = content.and_then(|content| {
            let view = content.objects.module_content().compatibility_template_view();
            self.game_logic.replace_startup_content(content)?;
            *game_engine::common::thing::thing_factory::get_thing_factory()
                .map_err(|_| "Thing factory lock poisoned".to_owned())? = Some(view);
            // Another player's copy was started with these files, or it was
            // not: either way it no longer matches one that changed underway.
            let (crc, now) = (game_engine::common::global_data::read().files.ini_crc, self.application.mod_stamp);
            super::ini_crc_boot::publish_ini_crc(crc ^ now as u32 ^ (now >> 32) as u32);
            Ok(())
        });
        match result {
            Ok(()) => info!("The mod's files changed: units and weapons were read again"),
            Err(error) => {
                error!("The edited mod was not loaded: {error}");
                self.host_push_info_message(&format!("Mod not reloaded: {error}"));
            }
        }
    }

    fn read_edited_mod(
        &self,
        manager: &mut crate::assets::manager::AssetManager,
    ) -> Result<crate::assets::ReceivingStartupContent, String> {
        let current = self.game_logic.definitions.object_content.receiving_module_content.as_ref().ok_or("nothing was loaded yet")?;
        let (sciences, actions) = (current.science_facts(), current.action_definitions_shared());
        manager.reload_weapons()?;
        let objects = super::object_ini_boot::capture_receiving_object_sources(
            manager,
            &crate::assets::object_ini_boot::startup_ini_disk_roots(),
        )?
        .admit_with_catalogs(sciences, actions)?;
        Ok(crate::assets::ReceivingStartupContent::from_admitted(objects, manager.weapon_definitions_snapshot()))
    }
}

#[cfg(test)]
mod tests {
    use crate::game_logic::{GameLogic, Player, Team};

    fn content(health: &str) -> crate::assets::ReceivingStartupContent {
        crate::assets::ReceivingStartupContent::from_sources(
            [("mod.ini".into(), format!(
                "Object ModUnit\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = {health}\nInitialHealth = {health}\nEnd\nEnd\n"
            ))],
            Default::default(),
            Default::default(),
            Vec::new(),
        )
        .unwrap()
    }

    #[test]
    fn a_new_match_uses_the_edited_unit_and_a_running_one_does_not() {
        let mut world = GameLogic::new();
        world.admit_startup_content(content("100")).unwrap();
        world.replace_startup_content(content("250")).unwrap();
        world.add_player(Player::new(0, Team::USA, "USA", true));
        let id = world.create_object_for_player("ModUnit", 0, glam::Vec3::ZERO).unwrap();
        assert_eq!(world.get_object(id).unwrap().active_body_ledger.health.maximum, 250.);
        assert!(world.replace_startup_content(content("9")).is_err());
        assert_eq!(world.get_object(id).unwrap().active_body_ledger.health.maximum, 250.);
    }

    #[test]
    fn all_mods_together_are_read_in_name_order() {
        let root = tempfile::tempdir().unwrap();
        let mods = root.path().join("Mods");
        for name in ["b", "A", ".hidden", "notes"] {
            let data = if name == "notes" { mods.join(name) } else { mods.join(name).join("Data") };
            std::fs::create_dir_all(data).unwrap();
        }
        let names: Vec<_> = crate::config::mod_selection::layers(&mods)
            .iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["A", "b"]);
        let before = super::stamp(Some(&mods));
        std::fs::write(mods.join("A/Data/Unit.ini"), "x").unwrap();
        assert_ne!(super::stamp(Some(&mods)), before);
    }
}
