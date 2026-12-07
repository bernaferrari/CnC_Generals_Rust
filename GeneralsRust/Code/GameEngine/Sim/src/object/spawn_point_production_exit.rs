//! Authored SpawnPointProductionExitUpdate data and slot selection.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{BaseModuleData, ModuleData, NameKeyType};
use game_engine::common::thing::thing_template::ModuleInfo;

pub const MODULE_NAME: &str = "SpawnPointProductionExitUpdate";

#[derive(Debug, Clone)]
pub struct SpawnPointProductionExitModuleData {
    base: BaseModuleData,
    spawn_point_bone_name: AsciiString,
}

impl Default for SpawnPointProductionExitModuleData {
    fn default() -> Self {
        Self {
            base: BaseModuleData::new(),
            spawn_point_bone_name: AsciiString::new(),
        }
    }
}

impl SpawnPointProductionExitModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SPAWN_POINT_PRODUCTION_EXIT_FIELDS)
    }

    pub fn bone_prefix(&self) -> &str {
        self.spawn_point_bone_name.as_str()
    }

    /// Read the first matching admitted module, preserving template order.
    pub fn authored_bone_prefix(modules: &ModuleInfo) -> Option<String> {
        let entry = modules
            .iter()
            .find(|entry| entry.name.as_str().eq_ignore_ascii_case(MODULE_NAME))?;
        let data = entry.data.read();
        Some(data.downcast_ref::<Self>()?.bone_prefix().to_owned())
    }
}

impl ModuleData for SpawnPointProductionExitModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl Snapshotable for SpawnPointProductionExitModuleData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

/// C++ checks the occupied slots in bone order for reservation and placement.
pub fn first_free_slot(
    bone_count: usize,
    mut is_occupied: impl FnMut(usize) -> bool,
) -> Option<usize> {
    (0..bone_count).find(|&slot| !is_occupied(slot))
}

fn parse_spawn_point_bone_name(
    _ini: &mut INI,
    data: &mut SpawnPointProductionExitModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    data.spawn_point_bone_name = AsciiString::from(token);
    Ok(())
}

const SPAWN_POINT_PRODUCTION_EXIT_FIELDS: &[FieldParse<SpawnPointProductionExitModuleData>] =
    &[FieldParse {
        token: "SpawnPointBoneName",
        parse: parse_spawn_point_bone_name,
    }];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_spawn_point_bone_name_ignores_equals() {
        let mut data = SpawnPointProductionExitModuleData::default();
        let mut ini = INI::new();
        parse_spawn_point_bone_name(&mut ini, &mut data, &["=", "DockStart"])
            .expect("spawn point bone parse should succeed");
        assert_eq!(data.spawn_point_bone_name.as_str(), "DockStart");
    }
}
