//! The installed PowerPlantUpdate module's per-object rod continuation.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use serde::{Deserialize, Serialize};

/// Authored module data for PowerPlantUpdate (`RodsExtendTime`).
#[derive(Clone, Debug, Default)]
pub struct PowerPlantUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub rods_extend_time: u32,
}

impl ModuleData for PowerPlantUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl PowerPlantUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, POWER_PLANT_UPDATE_FIELDS)
    }
}

const POWER_PLANT_UPDATE_FIELDS: &[FieldParse<PowerPlantUpdateModuleData>] = &[FieldParse {
    token: "RodsExtendTime",
    parse: |_, data, tokens| {
        let value = tokens.iter().copied().find(|token| *token != "=");
        data.rods_extend_time =
            INI::parse_duration_unsigned_int(value.ok_or(INIError::InvalidData)?)?;
        Ok(())
    },
}];

/// C++ `PowerPlantUpdate::m_extended` plus the host wake-frame bookkeeping.
///
/// PowerPlantUpdate.cpp: `extendRods(TRUE)` sets `m_extended` immediately and
/// sleeps `RodsExtendTime` frames; `update()` then swaps
/// POWER_PLANT_UPGRADING for POWER_PLANT_UPGRADED and sleeps forever, while
/// `extendRods(FALSE)` retracts instantly. The host residual retains the
/// absolute completion frame explicitly (`0` = no pending completion).
///
/// The idle pair (`extended == false && done_frame == 0`) is the canonical
/// absent state in the sparse roster: roster writes normalize it to removal.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerPlantRods {
    /// C++ `PowerPlantUpdate::m_extended` (PowerPlantUpdate.cpp:42,69,81,97).
    pub extended: bool,
    /// Absolute frame when POWER_PLANT_UPGRADING → UPGRADED (0 = idle).
    pub done_frame: u32,
}

impl PowerPlantRods {
    /// The canonical idle state occupies no sparse roster slot.
    pub fn is_idle(self) -> bool {
        !self.extended && self.done_frame == 0
    }
}
