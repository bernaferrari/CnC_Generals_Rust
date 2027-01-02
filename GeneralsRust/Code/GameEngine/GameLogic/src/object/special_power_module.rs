// FILE: special_power_module.rs
// Port of SpecialPowerModule.h and SpecialPowerModule.cpp
// Author: Rust Port
// Desc: Special power module interface and base implementation

use crate::common::AsciiString;
pub(crate) use crate::common::ObjectID as ObjectId;
use crate::common::{KindOf, ObjectStatusMaskType};
use crate::helpers::{TheGameLogic, TheGlobalData, TheInGameUI};
use crate::modules::{ BehaviorModuleInterface,
    SpecialPowerModuleInterface as EngineSpecialPowerModuleInterface,
};
use crate::object::special_power_template::SpecialPowerTemplate;
use crate::object::special_power_template::find_or_create_special_power_template;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, ModuleDataRead};
use std::fmt;
use std::sync::Arc;

/// Frame counter type
pub(crate) type FrameCount = u32;

/// Module data for special power modules (owned by `generals_sim`).
pub(crate) use generals_sim::object::special_power_data::SpecialPowerModuleData;

/// Parses `SpecialPowerModuleData` and its subclasses using `GameLogic`'s
/// canonical `SpecialPowerStore` so `Arc<SpecialPowerTemplate>` pointer
/// identity (`Arc::ptr_eq`) is preserved across modules and upgrades.
pub(crate) trait SpecialPowerDataParseFromIni {
    fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError>;
}

/// Special power module interface trait
pub(crate) trait SpecialPowerModuleInterface: EngineSpecialPowerModuleInterface {

    /// Get the percent ready (1.0 = ready now, 0.5 = half charged, etc.)
    fn get_percent_ready(&self) -> f32;

    /// Set ready frame (for scripting)
    fn set_ready_frame(&mut self, frame: FrameCount);

    /// Pause or unpause countdown
    fn pause_countdown(&mut self, pause: bool);

    /// Is this script only?
    fn is_script_only(&self) -> bool;
}

/// Base special power module implementation
#[derive(Clone)]
pub(crate) struct SpecialPowerModule {
    /// Module data
    module_data: Arc<SpecialPowerModuleData>,

    /// Owner object ID
    owner_object_id: ObjectId,

    /// Frame when power becomes available
    available_on_frame: FrameCount,

    /// Reference count of sources pausing
    paused_count: i32,

    /// Frame when paused
    paused_on_frame: FrameCount,

    /// Percent ready when paused
    paused_percent: f32,
}

impl SpecialPowerModule {

    /// Initialize using the owner object's current state (C++ constructor flow).
    pub(crate) fn initialize_from_owner(&mut self) {
        // Wave 353: empty dual-world → no-op.
        return;
    }

    fn special_power_template(&self) -> Option<Arc<SpecialPowerTemplate>> {
        self.module_data.special_power_template.clone()
    }

    /// CPP pauseCountdown728-752. The observation is taken before incrementing
    /// the reference count; final unpause extends the original ready deadline.
    fn apply_countdown_pause(&mut self, pause: bool, frame: u32, percent: f32) {
        if pause {
            if self.paused_count == 0 {
                self.paused_on_frame = frame;
                self.paused_percent = percent;
            }
            self.paused_count = self.paused_count.wrapping_add(1);
        } else if self.paused_count > 0 {
            self.paused_count -= 1;
            if self.paused_count == 0 {
                self.available_on_frame = self
                    .available_on_frame
                    .wrapping_add(frame.wrapping_sub(self.paused_on_frame));
            }
        }
    }
}

impl SpecialPowerModuleInterface for SpecialPowerModule {

    fn get_percent_ready(&self) -> f32 {
        // Wave 353: empty dual-world → 0.0.
        return 0.0;
    }


    fn set_ready_frame(&mut self, frame: FrameCount) {
        // Set the ready frame (used by scripts to control power availability)
        // Matches C++ SpecialPowerModule::setReadyFrame() lines 217-221
        self.available_on_frame = frame;

        // Update paused frame to current frame
        // This prevents the pause system from thinking we've been paused for a long time
        self.paused_on_frame = crate::helpers::TheGameLogic::get_frame();
    }

    fn pause_countdown(&mut self, pause: bool) {
        let frame = crate::helpers::TheGameLogic::get_frame();
        let percent = if pause && self.paused_count == 0 {
            SpecialPowerModuleInterface::get_percent_ready(self)
        } else {
            self.paused_percent
        };
        self.apply_countdown_pause(pause, frame, percent);
    }


    fn is_script_only(&self) -> bool {
        self.module_data.scripted_special_power_only
    }
}

impl EngineSpecialPowerModuleInterface for SpecialPowerModule {

    fn get_ready_frame(&self) -> u32 {
        // Wave 353: empty dual-world → 0.
        return 0;
    }


    fn get_special_power_template(&self) -> Option<Arc<dyn std::any::Any>> {
        self.special_power_template()
            .map(|t| t as Arc<dyn std::any::Any>)
    }

    fn is_script_only(&self) -> bool {
        SpecialPowerModuleInterface::is_script_only(self)
    }

    fn get_special_power_template_full(&self) -> Option<Arc<SpecialPowerTemplate>> {
        self.special_power_template()
    }

    fn set_ready_frame(&mut self, frame: u32) {
        SpecialPowerModuleInterface::set_ready_frame(self, frame)
    }


    fn pause_countdown(&mut self, pause: bool) {
        SpecialPowerModuleInterface::pause_countdown(self, pause)
    }
}

pub(crate) fn parse_special_power_module_from_ini(
    data: &mut SpecialPowerModuleData,
    ini: &mut INI,
) -> Result<(), INIError> {
    ini.init_from_ini_with_fields(data, SPECIAL_POWER_MODULE_FIELDS)
}

impl SpecialPowerDataParseFromIni for SpecialPowerModuleData {
    fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        parse_special_power_module_from_ini(self, ini)
    }
}

fn parse_special_power_template_field(
    ini: &mut INI,
    data: &mut SpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    let name = AsciiString::from(token);
    data.special_power_template =
        crate::object::special_power_template::special_power_template_from_ini(ini, &name);
    Ok(())
}

pub(crate) const SPECIAL_POWER_MODULE_FIELDS: &[FieldParse<SpecialPowerModuleData>] = &[
    FieldParse {
        token: "SpecialPowerTemplate",
        parse: parse_special_power_template_field,
    },
    FieldParse {
        token: "UpdateModuleStartsAttack",
        parse: generals_sim::object::special_power_data::parse_update_module_starts_attack,
    },
    FieldParse {
        token: "StartsPaused",
        parse: generals_sim::object::special_power_data::parse_starts_paused,
    },
    FieldParse {
        token: "InitiateSound",
        parse: generals_sim::object::special_power_data::parse_initiate_sound,
    },
    FieldParse {
        token: "ScriptedSpecialPowerOnly",
        parse: generals_sim::object::special_power_data::parse_scripted_special_power_only,
    },
];

impl BehaviorModuleInterface for SpecialPowerModule {

    fn get_special_power_module_interface(
        &mut self,
    ) -> Option<&mut dyn EngineSpecialPowerModuleInterface> {
        Some(self)
    }

    fn get_special_power_module_interface_const(
        &self,
    ) -> Option<&dyn EngineSpecialPowerModuleInterface> {
        Some(self)
    }
}

impl game_engine::common::thing::module::Module for SpecialPowerModule {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn get_module_name_key(&self) -> game_engine::common::thing::module::NameKeyType {
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("SpecialPowerModule")
    }
    fn get_module_tag_name_key(&self) -> game_engine::common::thing::module::NameKeyType {
        self.module_data.get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::borrowed(self.module_data.as_ref())
    }

    fn on_object_created(&mut self) {
        self.initialize_from_owner();
    }
}

impl fmt::Debug for SpecialPowerModule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpecialPowerModule")
            .field("owner", &self.owner_object_id)
            .field("available_on_frame", &self.available_on_frame)
            .field("paused_count", &self.paused_count)
            .finish()
    }
}
