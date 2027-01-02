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

/// Wave 353: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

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

    /// Get the power name
    fn get_power_name(&self) -> String;

    /// Set ready frame (for scripting)
    fn set_ready_frame(&mut self, frame: FrameCount);

    /// Pause or unpause countdown
    fn pause_countdown(&mut self, pause: bool);

    /// Start power recharge
    fn start_power_recharge_at(&mut self, current_frame: FrameCount);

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

    fn resolve_special_power(&mut self) {
        let Some(template) = &self.module_data.special_power_template else {
            return;
        };
        let name = AsciiString::from(template.get_name());
        let resolved = find_or_create_special_power_template(&name);
        Arc::make_mut(&mut self.module_data).special_power_template = Some(resolved);
    }

    /// Initialize the module (called after construction)
    pub(crate) fn initialize(
        &mut self,
        current_frame: FrameCount,
        is_under_construction: bool,
        is_structure: bool,
    ) {
        // Wave 353: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        // If pre-built, start counting down
        if !is_under_construction
            && let Some(template) = &self.special_power_template()
                && !template.is_shared_n_sync() {
                    self.start_power_recharge_at(current_frame);
                }

        // Some powers need to be activated by upgrade
        if self.module_data.starts_paused {
            SpecialPowerModuleInterface::pause_countdown(self, true);
        }

        self.resolve_special_power();

        // Register with UI if has public timer
        if self.paused_count == 0
            && let Some(template) = &self.special_power_template()
                && template.is_shared_n_sync() && template.has_public_timer() && is_structure {
                    let _ = crate::object::registry::OBJECT_REGISTRY.with_object(
                        self.owner_object_id,
                        |owner_guard| {
                            owner_guard.with_controlling_player(|player_guard| {
                                let player_index = player_guard.get_player_index();
                                TheInGameUI::add_superweapon(
                                    owner_guard.owning_world_services().as_deref(),
                                    player_index,
                                    self.get_power_name(),
                                    self.owner_object_id,
                                    template,
                                );
                            });
                        },
                    );
                }
    }

    /// Initialize using the owner object's current state (C++ constructor flow).
    pub(crate) fn initialize_from_owner(&mut self) {
        // Wave 353: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let current_frame = TheGameLogic::get_frame();
        let mut is_under_construction = false;
        let mut is_structure = false;

        let _ = crate::object::registry::OBJECT_REGISTRY.with_object(
            self.owner_object_id,
            |owner_guard| {
                is_under_construction = owner_guard
                    .get_status_bits()
                    .contains(ObjectStatusMaskType::UNDER_CONSTRUCTION);
                is_structure = owner_guard.is_kind_of(KindOf::Structure);
            },
        );

        self.initialize(current_frame, is_under_construction, is_structure);
    }

    fn special_power_template(&self) -> Option<Arc<SpecialPowerTemplate>> {
        self.module_data.special_power_template.clone()
    }

    /// Compatibility wrapper for call sites that invoke trait methods directly on the struct.
    pub(crate) fn get_power_name(&self) -> String {
        SpecialPowerModuleInterface::get_power_name(self)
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

    /// Compatibility wrapper for call sites that invoke trait methods directly on the struct.
    pub(crate) fn start_power_recharge_at(&mut self, current_frame: FrameCount) {
        SpecialPowerModuleInterface::start_power_recharge_at(self, current_frame);
    }

    /// Compatibility wrapper for call sites that invoke trait methods directly on the struct.
    pub(crate) fn is_ready(&self) -> bool {
        EngineSpecialPowerModuleInterface::is_ready(self)
    }
}

impl SpecialPowerModuleInterface for SpecialPowerModule {

    fn get_percent_ready(&self) -> f32 {
        // Wave 353: empty dual-world → 0.0.
        if dual_world_registry_unavailable() {
            return 0.0;
        }

        // If paused and was ready, return almost ready (not 1.0 to indicate paused state)
        // Matches C++ SpecialPowerModule::getPercentReady() lines 145-148
        if self.paused_count > 0 && self.paused_percent == 1.0 {
            return 0.99999;
        }

        // If delays are disabled in global data, return 1.0 immediately
        // Matches C++ SpecialPowerModule::getPercentReady() lines 150-152
        if let Some(global_data) = TheGlobalData::get()
            && !global_data.get_special_power_uses_delay() {
                return 1.0;
            }

        // Easy case - is ready
        if self.is_ready() {
            return 1.0;
        }

        // If paused, return paused percent (frozen progress)
        if self.paused_count > 0 {
            return self.paused_percent;
        }

        // Calculate percent based on ready frame vs current frame
        // Matches C++ SpecialPowerModule::getPercentReady() lines 154-163
        if let Some(template) = &self.special_power_template() {
            let reload_time = template.get_reload_time() as f32;
            if reload_time > 0.0 {
                let current_frame = crate::helpers::TheGameLogic::get_frame();
                let mut ready_frame = self.available_on_frame;

                if template.is_shared_n_sync()
                    && let Some(owner) =
                        crate::helpers::TheGameLogic::find_object_by_id(self.owner_object_id)
                        && let Ok(owner_guard) = owner.read()
                            && let Some(frame) =
                                owner_guard.with_controlling_player_mut(|player_guard| {
                                    player_guard.get_or_start_special_power_ready_frame(template)
                                })
                            {
                                ready_frame = frame;
                            }

                let frames_remaining = ready_frame.saturating_sub(current_frame) as f32;
                return 1.0 - (frames_remaining / reload_time);
            }
        }

        0.0
    }

    fn get_power_name(&self) -> String {
        if let Some(template) = &self.special_power_template() {
            template.get_name().to_string()
        } else {
            String::from("Unknown")
        }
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






    fn start_power_recharge_at(&mut self, current_frame: FrameCount) {
        // Wave 353: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        // Start the cooldown timer after power use
        // Matches C++ SpecialPowerModule::startPowerRecharge() lines 368-396

        // If cheat flag is enabled (debug/internal builds only), skip recharge entirely
        // Matches C++ SpecialPowerModule::startPowerRecharge() lines 369-372
        #[cfg(any(debug_assertions, feature = "internal"))]
        if let Some(global_data) = TheGlobalData::get()
            && !global_data.get_special_power_uses_delay() {
                return;
            }

        // C++ SpecialPowerModule.cpp:382-401 returns early when getObject()
        // or getControllingPlayer() is null, leaving m_availableOnFrame untouched.
        let Some(owner) = crate::helpers::TheGameLogic::find_object_by_id(self.owner_object_id)
        else {
            return;
        };
        let Ok(owner_guard) = owner.read() else {
            return;
        };

        if let Some(template) = &self.special_power_template() {
            if template.is_shared_n_sync() {
                // Reset or start the shared timer in player's special power manager
                let _ = owner_guard.with_controlling_player_mut(|player_guard| {
                    player_guard.reset_or_start_special_power_ready_frame(template);
                    true
                });
            } else if owner_guard
                .with_controlling_player_mut(|_| true)
                .is_some()
            {
                self.available_on_frame = current_frame + template.get_reload_time();
            }
        } else {
            log::error!("SpecialPowerModule missing special power template");
        }
    }


    fn is_script_only(&self) -> bool {
        self.module_data.scripted_special_power_only
    }

}

impl EngineSpecialPowerModuleInterface for SpecialPowerModule {




    fn get_ready_frame(&self) -> u32 {
        // Wave 353: empty dual-world → 0.
        if dual_world_registry_unavailable() {
            return 0;
        }

        if let Some(template) = &self.special_power_template()
            && template.is_shared_n_sync()
                && let Some(owner) =
                    crate::helpers::TheGameLogic::find_object_by_id(self.owner_object_id)
                    && let Ok(owner_guard) = owner.read()
                        && let Some(ready_frame) =
                            owner_guard.with_controlling_player_mut(|player_guard| {
                                player_guard.get_or_start_special_power_ready_frame(template)
                            })
                        {
                            return ready_frame;
                        }

        let mut ready_frame = self.available_on_frame;
        let mut is_disabled = false;
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object(
            self.owner_object_id,
            |owner_guard| {
                is_disabled = owner_guard.is_disabled();
            },
        );
        if self.paused_count > 0 || is_disabled {
            let current_frame = crate::helpers::TheGameLogic::get_frame();
            let paused_frames = current_frame.saturating_sub(self.paused_on_frame);
            ready_frame = ready_frame.saturating_add(paused_frames);
        }
        ready_frame
    }


    fn is_ready(&self) -> bool {
        // Wave 353: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        // Cheat for debug/internal builds only - if global data disables delays, all powers are ready
        // Matches C++ SpecialPowerModule::isReady() lines 269-273
        #[cfg(any(debug_assertions, feature = "internal"))]
        if let Some(global_data) = TheGlobalData::get()
            && !global_data.get_special_power_uses_delay() {
                return true;
            }

        if let Some(template) = &self.special_power_template()
            && template.is_shared_n_sync()
                && let Some(owner) =
                    crate::helpers::TheGameLogic::find_object_by_id(self.owner_object_id)
                    && let Ok(owner_guard) = owner.read()
                        && let Some(ready) =
                            owner_guard.with_controlling_player_mut(|player_guard| {
                                crate::helpers::TheGameLogic::get_frame()
                                    >= player_guard.get_or_start_special_power_ready_frame(template)
                            })
                        {
                            return ready;
                        }

        let current_frame = crate::helpers::TheGameLogic::get_frame();
        (self.paused_count == 0) && (current_frame >= self.available_on_frame)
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

    fn get_power_name(&self) -> String {
        SpecialPowerModuleInterface::get_power_name(self)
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
