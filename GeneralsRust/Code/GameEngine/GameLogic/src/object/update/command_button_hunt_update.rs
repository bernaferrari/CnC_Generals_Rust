// CommandButtonHuntUpdate - Handles "Hunting" using a special power
// Author: John Ahlquist, Sept. 2002
// Ported to Rust
//
// If the unit is idle and the power is not active, it targets a new unit with the power.
// This is an update rather than an AI state because many special abilities use the AI
// to perform portions of the special ability.

use std::any::Any;
use std::cmp::Ordering;
use std::sync::{Arc, Mutex};

use crate::action_manager::TheActionManager;
use crate::ai::the_ai;
use crate::command_button::MAX_COMMANDS_PER_SET;
use crate::commands::command::CommandType;
use crate::common::{
    AsciiString, Bool, CommandSourceType, KindOf, LOGICFRAMES_PER_SECOND, ObjectID, Real,
    Relationship, UnsignedInt,
};
use crate::helpers::{TheGameLogic, ThePartitionManager};
use crate::modules::{
    AIUpdateInterface, AIUpdateInterfaceExt, BehaviorModuleInterface, SpecialAbilityUpdateExt,
    UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::behavior::behavior_module::xfer_update_module_base_state;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::special_power_template::{SpecialPowerTemplate, get_special_power_store};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::xfer::XferMode;
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{
    CommandButtonHuntControlInterface, Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType,
};

/// Wave 384: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

#[derive(Debug, Clone)]
pub struct CommandButtonHuntUpdateModuleData {
    module_tag_name_key: NameKeyType,
    pub scan_frames: UnsignedInt,
    pub scan_range: Real,
}

impl Default for CommandButtonHuntUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            scan_frames: LOGICFRAMES_PER_SECOND,
            scan_range: 9999.0,
        }
    }
}

impl CommandButtonHuntUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, COMMAND_BUTTON_HUNT_UPDATE_FIELDS)
    }
}

impl ModuleData for CommandButtonHuntUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl Snapshotable for CommandButtonHuntUpdateModuleData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.scan_frames)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut self.scan_range)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

fn first_value_token<'a>(tokens: &'a [&str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn parse_duration_frames(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(value)
}

fn parse_real(tokens: &[&str]) -> Result<Real, INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    value.parse::<Real>().map_err(|_| INIError::InvalidData)
}

const COMMAND_BUTTON_HUNT_UPDATE_FIELDS: &[FieldParse<CommandButtonHuntUpdateModuleData>] = &[
    FieldParse {
        token: "ScanRate",
        parse: |_, data, tokens| {
            data.scan_frames = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ScanRange",
        parse: |_, data, tokens| {
            data.scan_range = parse_real(tokens)?;
            Ok(())
        },
    },
];

#[derive(Debug)]
pub struct CommandButtonHuntUpdate {
    object_id: ObjectID,
    module_data: ModuleDataHandle,
    next_call_frame_and_phase: UnsignedInt,
    command_button_name: String,
    command_button: Option<String>,
}

impl CommandButtonHuntUpdate {
    pub fn new(object_id: ObjectID, module_data: ModuleDataHandle) -> Self {
        Self {
            object_id,
            module_data,
            next_call_frame_and_phase: UpdateSleepTime::Forever.to_u32(),
            command_button_name: String::new(),
            command_button: None,
        }
    }

    fn data(&self) -> parking_lot::MappedRwLockReadGuard<'_, CommandButtonHuntUpdateModuleData> {
        game_engine::common::thing::module::ModuleDataGuard::map(self.module_data.read(), |data| {
            data.as_any().downcast_ref::<CommandButtonHuntUpdateModuleData>().expect("invalid CommandButtonHunt data")
        })
    }

    fn object_arc(&self) -> Option<Arc<std::sync::RwLock<crate::object::Object>>> {
        // Wave 384: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        TheGameLogic::find_object_by_id(self.object_id)
    }

    pub fn on_object_created(&mut self) {
        self.next_call_frame_and_phase = UpdateSleepTime::Forever.to_u32();
        if let Some(object_arc) = self.object_arc() {
            if let Ok(object) = object_arc.read() {
                object.reschedule_installed_update(&self.module_data, self.next_call_frame_and_phase);
            }
        }
    }

    pub fn set_command_button(&mut self, button_name: String) {
        self.command_button_name = button_name.clone();
        self.command_button = None;

        let Some(object_arc) = self.object_arc() else {
            return;
        };
        let Ok(object) = object_arc.read() else {
            return;
        };

        // Find the command button in the command set. Resolve in the owning
        // world's catalog first so the exact-then-uppercase compatibility
        // spelling canonicalizes before the C++ command-set membership scan.
        if let Some(control_bar) = crate::control_bar::control_bar_bridge_for(&object) {
            let canonical_name = control_bar
                .find_command_button_by_name(&button_name)
                .map(|button| button.get_name().to_owned())
                .unwrap_or_else(|| button_name.clone());
            if let Some(command_set) =
                control_bar.find_command_set_by_name(object.get_command_set_string())
            {
                for i in 0..MAX_COMMANDS_PER_SET {
                    if let Some(button) = command_set.get_command_button(i) {
                        if !button.get_name().is_empty() && button.get_name() == canonical_name.as_str() {
                            self.command_button = Some(button.get_name().to_owned());
                            break;
                        }
                    }
                }
            }
        }

        if self.command_button.is_some() {
            if let Some(ai) = object.get_ai_update_interface() {
                ai.ai_idle(CommandSourceType::FromAi);
            }
            let _ = self.update_simple();
            let now = TheGameLogic::get_frame();
            self.next_call_frame_and_phase = now.saturating_add(1);
            object.reschedule_installed_update(&self.module_data, self.next_call_frame_and_phase);
        }
    }

    pub fn update(&mut self) -> UpdateSleepTime {
        let Some(object_arc) = self.object_arc() else {
            return UpdateSleepTime::Forever;
        };
        let Ok(object) = object_arc.read() else {
            return UpdateSleepTime::Forever;
        };

        let Some(ai) = object.get_ai_update_interface() else {
            return UpdateSleepTime::Forever;
        };

        let Some(button_name) = self.command_button.clone() else {
            return UpdateSleepTime::Forever;
        };

        // If a script or the player gave a command, quit hunting
        if ai.get_last_command_source() != CommandSourceType::FromAi {
            self.command_button = None;
            self.command_button_name.clear();
            return UpdateSleepTime::Forever;
        }

        let Some(control_bar) = crate::control_bar::control_bar_bridge_for(&object) else {
            return UpdateSleepTime::Forever;
        };

        let Some(button) = control_bar.find_command_button_by_name(&button_name) else {
            return UpdateSleepTime::Forever;
        };

        #[allow(unreachable_patterns)]
        match button.get_command_type() {
            CommandType::SpecialPower => self.hunt_special_power(ai),
            CommandType::SwitchWeapon | CommandType::FireWeapon => self.hunt_weapon(ai),
            CommandType::Enter
            | CommandType::HijackVehicle
            | CommandType::ConvertToCarBomb
            | CommandType::SabotageBuilding => self.hunt_enter(ai),
            _ => UpdateSleepTime::Forever,
        }
    }

    fn hunt_weapon(&self, ai: Arc<Mutex<dyn AIUpdateInterface>>) -> UpdateSleepTime {
        let Some(object_arc) = self.object_arc() else {
            return UpdateSleepTime::None;
        };
        let Ok(mut object) = object_arc.write() else {
            return UpdateSleepTime::None;
        };

        if ai.is_idle() {
            ai.ai_hunt(CommandSourceType::FromAi);
        }

        if let Some(button_name) = self.command_button.as_deref() {
            if let Some(control_bar) = crate::control_bar::control_bar_bridge_for(&object) {
                if let Some(button) = control_bar.find_command_button_by_name(button_name) {
                    let weapon_slot = button.get_weapon_slot();
                    object.set_weapon_lock(
                        weapon_slot,
                        crate::weapon::WeaponLockType::LockedTemporarily,
                    );
                }
            }
        }

        UpdateSleepTime::None
    }

    fn hunt_special_power(&self, ai: Arc<Mutex<dyn AIUpdateInterface>>) -> UpdateSleepTime {
        // Wave 384: empty dual-world → Forever.
        if dual_world_registry_unavailable() {
            return UpdateSleepTime::Forever;
        }

        let Some(object_arc) = self.object_arc() else {
            return UpdateSleepTime::Forever;
        };
        {
            let Ok(object) = object_arc.read() else {
                return UpdateSleepTime::Forever;
            };

            if !ai.is_idle() {
                return UpdateSleepTime::Frames(self.data().scan_frames);
            }

            let Some(button_name) = self.command_button.as_deref() else {
                return UpdateSleepTime::Forever;
            };

            let Some(control_bar) = crate::control_bar::control_bar_bridge_for(&object) else {
                return UpdateSleepTime::Forever;
            };

            let Some(button) = control_bar.find_command_button_by_name(button_name) else {
                return UpdateSleepTime::Forever;
            };

            if let Some(sp_template) = button.get_special_power_template() {
                let power_type_value = sp_template.get_special_power_type() as u32;
                let Some(common_power_type) =
                    crate::common::types::SpecialPowerType::from_u32(power_type_value)
                else {
                    return UpdateSleepTime::Forever;
                };
                let Some(sp_update) = object.find_special_ability_update(common_power_type) else {
                    return UpdateSleepTime::Forever;
                };
                if sp_update.is_active() {
                    return UpdateSleepTime::Frames(self.data().scan_frames);
                }
            }
        }

        // Periodic scanning (expensive)
        if let Some(victim_id) = self.scan_closest_target() {
            if let Some(button_name) = self.command_button.as_deref() {
                let _ = crate::object::registry::OBJECT_REGISTRY.with_object(victim_id, |victim_guard| {
                    if let Ok(mut object) = object_arc.write() {
                        if let Err(err) = object.do_command_button_at_object(
                            button_name,
                            &victim_guard,
                            CommandSourceType::FromAi,
                        ) {
                            log::debug!(
                                "CommandButtonHuntUpdate::idle_enter do_command_button_at_object failed: {}",
                                err
                            );
                        }
                    }
                    });
            }
        }

        UpdateSleepTime::Frames(self.data().scan_frames)
    }

    fn hunt_enter(&self, ai: Arc<Mutex<dyn AIUpdateInterface>>) -> UpdateSleepTime {
        // Wave 384: empty dual-world → Forever.
        if dual_world_registry_unavailable() {
            return UpdateSleepTime::Forever;
        }

        let Some(object_arc) = self.object_arc() else {
            return UpdateSleepTime::Forever;
        };
        if object_arc.read().is_err() {
            return UpdateSleepTime::Forever;
        }

        if !ai.is_idle() {
            return UpdateSleepTime::Frames(self.data().scan_frames);
        }

        // Periodic scanning (expensive)
        if let Some(victim_id) = self.scan_closest_target() {
            if let Some(button_name) = self.command_button.as_deref() {
                let _ = crate::object::registry::OBJECT_REGISTRY.with_object(victim_id, |victim_guard| {
                    if let Ok(mut object) = object_arc.write() {
                        if let Err(err) = object.do_command_button_at_object(
                            button_name,
                            &victim_guard,
                            CommandSourceType::FromAi,
                        ) {
                            log::debug!(
                                "CommandButtonHuntUpdate::hunt_enter do_command_button_at_object failed: {}",
                                err
                            );
                        }
                    }
                    });
            }
        }

        UpdateSleepTime::Frames(self.data().scan_frames)
    }

    fn scan_closest_target(&self) -> Option<ObjectID> {
        // Wave 384: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let Some(object_arc) = self.object_arc() else {
            return None;
        };
        let Ok(object) = object_arc.read() else {
            return None;
        };

        let Some(button_name) = self.command_button.as_deref() else {
            return None;
        };

        let Some(control_bar) = crate::control_bar::control_bar_bridge_for(&object) else {
            return None;
        };

        let Some(button) = control_bar.find_command_button_by_name(button_name) else {
            return None;
        };

        let command_type = button.get_command_type();

        let mut allow_neutral_only = false;
        let mut is_enter = false;
        #[allow(unreachable_patterns)]
        match command_type {
            CommandType::ConvertToCarBomb => {
                allow_neutral_only = true;
                is_enter = true;
            }
            CommandType::Enter | CommandType::HijackVehicle | CommandType::SabotageBuilding => {
                is_enter = true;
            }
            _ => {}
        }

        let mut is_black_lotus_vehicle_hack = false;
        let mut is_capture_building = false;
        let mut is_place_explosive = false;
        let mut sp_template = None;

        if !is_enter {
            sp_template = button.get_special_power_template().cloned();
            let Some(template) = sp_template.as_ref() else {
                return None;
            };
            if object.get_special_power_module(template.get_id()).is_none() {
                return None;
            }
            let sp_type = template.get_special_power_type();
            is_black_lotus_vehicle_hack = sp_type
                == crate::object::special_power_types::SpecialPowerType::BlackLotusDisableVehicleHack;
            is_capture_building = sp_type
                == crate::object::special_power_types::SpecialPowerType::InfantryCaptureBuilding;
            if is_capture_building {
                if sp_type == crate::object::special_power_types::SpecialPowerType::TimedCharges {
                    is_place_explosive = true;
                }
                if sp_type
                    == crate::object::special_power_types::SpecialPowerType::TankHunterTntAttack
                {
                    is_place_explosive = true;
                }
            }
        }

        let me_pos = *object.get_position();
        let scan_range = self.data().scan_range;
        let mut best_target = None;
        let mut best_priority: i32 = 0;
        let mut best_raw_priority: i32 = 0;
        let attack_priority_distance_modifier = the_ai()
            .read()
            .ok()
            .map(|ai| ai.get_ai_data().attack_priority_distance_modifier)
            .unwrap_or(0.0);

        let Some(partition) = ThePartitionManager::get() else {
            return None;
        };

        let mut candidates: Vec<(ObjectID, Real)> = partition
            .get_objects_in_range(&me_pos, scan_range)
            .into_iter()
            .filter_map(|id| {
                let dist_sqr = OBJECT_REGISTRY.with_object(id, |other| {
                    ThePartitionManager::get_distance_squared(
                        &object,
                        other,
                        crate::common::FROM_BOUNDING_SPHERE_2D,
                    )
                })?;
                Some((id, dist_sqr))
            })
            .collect();

        candidates.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal));

        for (id, dist_sqr) in candidates {
            enum HuntDecision {
                Enter,
                Skip,
                Consider,
            }
            let decision = OBJECT_REGISTRY
                .with_object(id, |other| {
                    if other.is_effectively_dead() {
                        return HuntDecision::Skip;
                    }

                    if other.is_off_map() != object.is_off_map() {
                        return HuntDecision::Skip;
                    }

                    if other.is_stealthed() && !other.is_detected() {
                        return HuntDecision::Skip;
                    }

                    let relationship = object.relationship_to(other);
                    if allow_neutral_only {
                        if relationship != Relationship::Neutral {
                            return HuntDecision::Skip;
                        }
                    } else if is_capture_building {
                        let object_player_index =
                            object.get_controlling_player().and_then(|player| {
                                player.read().ok().map(|guard| guard.get_player_index())
                            });
                        let other_player_index =
                            other.get_controlling_player().and_then(|player| {
                                player.read().ok().map(|guard| guard.get_player_index())
                            });
                        if object.get_controlling_player().is_some()
                            && object_player_index == other_player_index
                        {
                            return HuntDecision::Skip;
                        }
                        if matches!(relationship, Relationship::Allies) {
                            return HuntDecision::Skip;
                        }
                    } else if relationship != Relationship::Enemies {
                        return HuntDecision::Skip;
                    }

                    if is_black_lotus_vehicle_hack && other.is_disabled() {
                        return HuntDecision::Skip;
                    }

                    if is_enter {
                        if Self::is_valid_enter_hunt_target(&object, other, command_type) {
                            return HuntDecision::Enter;
                        }
                        return HuntDecision::Skip;
                    }

                    if let Some(template) = sp_template.as_ref() {
                        if let Some(store_arc) = get_special_power_store() {
                            if let Ok(store) = store_arc.read() {
                                if !store.can_use_special_power(object.get_id(), template) {
                                    return HuntDecision::Skip;
                                }
                            }
                        }

                        if !Self::is_valid_special_power_hunt_target(&object, other, template) {
                            return HuntDecision::Skip;
                        }

                        if is_place_explosive {
                            let range = template.get_view_object_range();
                            if let Some(partition) = ThePartitionManager::get() {
                                let mut found_mine = false;
                                for mine_id in partition
                                    .get_objects_in_range_boundary_2d(other.get_position(), range)
                                {
                                    let same_player = OBJECT_REGISTRY
                                        .with_object(mine_id, |mine| {
                                            if !mine.is_kind_of(KindOf::Mine) {
                                                return false;
                                            }
                                            let mine_player_index =
                                                mine.get_controlling_player().and_then(|player| {
                                                    player
                                                        .read()
                                                        .ok()
                                                        .map(|guard| guard.get_player_index())
                                                });
                                            let object_player_index = object
                                                .get_controlling_player()
                                                .and_then(|player| {
                                                    player
                                                        .read()
                                                        .ok()
                                                        .map(|guard| guard.get_player_index())
                                                });
                                            mine.get_controlling_player().is_some()
                                                && mine_player_index == object_player_index
                                        })
                                        .unwrap_or(false);
                                    if same_player {
                                        found_mine = true;
                                        break;
                                    }
                                }
                                if found_mine {
                                    return HuntDecision::Skip;
                                }
                            }
                        }
                    }

                    HuntDecision::Consider
                })
                .unwrap_or(HuntDecision::Skip);
            match decision {
                HuntDecision::Enter => return Some(id),
                HuntDecision::Skip => continue,
                HuntDecision::Consider => {}
            }

            let dist = dist_sqr.sqrt();
            let raw_priority = (scan_range - dist) as i32;
            if raw_priority <= 0 {
                continue;
            }
            let modifier = if attack_priority_distance_modifier > 0.0 {
                (dist / attack_priority_distance_modifier) as i32
            } else {
                0
            };
            let mut effective_priority = raw_priority - modifier;
            if effective_priority < 1 {
                effective_priority = 1;
            }

            if effective_priority > best_priority
                || (effective_priority == best_priority && raw_priority > best_raw_priority)
            {
                best_priority = effective_priority;
                best_raw_priority = raw_priority;
                best_target = Some(id);
            }
        }

        best_target
    }

    fn is_valid_enter_hunt_target(
        object: &crate::object::Object,
        other: &crate::object::Object,
        command_type: CommandType,
    ) -> bool {
        #[allow(unreachable_patterns)]
        match command_type {
            CommandType::HijackVehicle => {
                TheActionManager::can_hijack_vehicle(object, other, CommandSourceType::FromAi)
            }
            CommandType::SabotageBuilding => {
                TheActionManager::can_sabotage_building(object, other, CommandSourceType::FromAi)
            }
            CommandType::ConvertToCarBomb => TheActionManager::can_convert_object_to_car_bomb(
                object,
                other,
                CommandSourceType::FromAi,
            ),
            _ => false,
        }
    }

    fn is_valid_special_power_hunt_target(
        object: &crate::object::Object,
        other: &crate::object::Object,
        template: &SpecialPowerTemplate,
    ) -> bool {
        TheActionManager::can_do_special_power_at_object(
            object,
            other,
            CommandSourceType::FromAi,
            template,
            0,
            false,
        )
    }
}

impl Snapshotable for CommandButtonHuntUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to xfer version: {:?}", e))?;
        let mut next_call_frame_and_phase = self.next_call_frame_and_phase;
        xfer_update_module_base_state(xfer, &mut next_call_frame_and_phase)?;
        let mut command_button_name = self.command_button_name.clone();
        xfer.xfer_ascii_string(&mut command_button_name)
            .map_err(|e| format!("Failed to xfer command button name: {:?}", e))?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to xfer version: {:?}", e))?;
        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase)?;

        xfer.xfer_ascii_string(&mut self.command_button_name)
            .map_err(|e| format!("Failed to xfer command button name: {:?}", e))?;

        if xfer.get_xfer_mode() == XferMode::Load {
            self.command_button = None;
            if !self.command_button_name.is_empty() {
                let Some(object_arc) = self.object_arc() else {
                    return Ok(());
                };
                let Ok(object) = object_arc.read() else {
                    return Ok(());
                };
                let Some(control_bar) = crate::control_bar::control_bar_bridge_for(&object) else {
                    return Ok(());
                };
                let canonical_name = control_bar
                    .find_command_button_by_name(&self.command_button_name)
                    .map(|button| button.get_name().to_owned())
                    .unwrap_or_else(|| self.command_button_name.clone());
                if let Some(command_set) =
                    control_bar.find_command_set_by_name(object.get_command_set_string())
                {
                    for i in 0..MAX_COMMANDS_PER_SET {
                        if let Some(button) = command_set.get_command_button(i) {
                            if !button.get_name().is_empty()
                                && button.get_name() == canonical_name.as_str()
                            {
                                self.command_button = Some(button.get_name().to_owned());
                                break;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl UpdateModuleInterface for CommandButtonHuntUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        self.update()
    }
}

impl BehaviorModuleInterface for CommandButtonHuntUpdate {
    fn get_module_name(&self) -> &'static str {
        "CommandButtonHuntUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn on_object_created(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.on_object_created();
        Ok(())
    }
}

/// Glue that exposes CommandButtonHuntUpdate through the common Module trait.
pub struct CommandButtonHuntUpdateModule {
    behavior: CommandButtonHuntUpdate,
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
}

impl CommandButtonHuntUpdateModule {
    pub fn initial_wake_frame(&self) -> UnsignedInt {
        self.behavior.next_call_frame_and_phase
    }

    pub fn new(
        mut behavior: CommandButtonHuntUpdate,
        module_name: &AsciiString,
        module_data: ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        behavior.module_data = module_data.clone();
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut CommandButtonHuntUpdate {
        &mut self.behavior
    }
}

impl Snapshotable for CommandButtonHuntUpdateModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.behavior.load_post_process()
    }
}

impl Module for CommandButtonHuntUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }

    fn get_command_button_hunt_control_interface(
        &mut self,
    ) -> Option<&mut dyn CommandButtonHuntControlInterface> {
        Some(self)
    }

    /// C++ `UpdateModule : Module` interface query
    /// (`Module::DynamicInterfaceCast(ModuleInterfaceType::UPDATE)`): forwards
    /// to the wrapped behavior's per-frame hooks. Replaces the former
    /// `as_any().downcast_mut::<Self>()` branch in `ModuleUpdateProxy`.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    /// C++ `UpdateModule` initial wake frame, reached through the typed
    /// `Module::get_initial_wake_frame()` accessor instead of the former
    /// `as_any().downcast_ref::<Self>()` chain in `initial_update_wake_frame`.
    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.initial_wake_frame())
    }
}

impl CommandButtonHuntControlInterface for CommandButtonHuntUpdateModule {
    fn set_command_button(&mut self, button_name: String) {
        self.behavior.set_command_button(button_name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{DefaultThingTemplate, ObjectStatusMaskType};
    use crate::object::special_power_types::SpecialPowerType;
    use crate::team::Team;
    use std::collections::HashMap;
    use std::sync::RwLock;

    #[test]
    fn parse_duration_frames_accepts_duration_suffixes() {
        assert_eq!(parse_duration_frames(&["1500ms"]).expect("duration"), 45);
        assert_eq!(parse_duration_frames(&["1.5s"]).expect("duration"), 45);
    }

    #[test]
    fn parse_duration_frames_ignores_equals_token() {
        assert_eq!(parse_duration_frames(&["=", "1.5s"]).expect("duration"), 45);
    }

    fn object_with_kind(id: ObjectID, kind_of: &str) -> crate::object::Object {
        let mut template = DefaultThingTemplate::new(format!("HuntTarget{id}"));
        let mut fields = HashMap::new();
        fields.insert("KindOf".to_string(), kind_of.to_string());
        template
            .parse_object_fields_from_ini(&fields)
            .expect("valid template fixture");
        crate::object::Object::new_raw(Arc::new(template), id, ObjectStatusMaskType::none(), None)
    }

    fn enemy_pair(
        source_kind: &str,
        target_kind: &str,
    ) -> (crate::object::Object, crate::object::Object) {
        let source_team = Arc::new(RwLock::new(Team::new(AsciiString::from("SourceTeam"), 1)));
        let target_team = Arc::new(RwLock::new(Team::new(AsciiString::from("TargetTeam"), 2)));
        source_team
            .write()
            .unwrap()
            .set_override_team_relationship(2, Relationship::Enemies);
        target_team
            .write()
            .unwrap()
            .set_override_team_relationship(1, Relationship::Enemies);

        let mut source = object_with_kind(1, source_kind);
        source.set_team(Some(source_team)).unwrap();

        let mut target = object_with_kind(2, target_kind);
        target.set_team(Some(target_team)).unwrap();

        (source, target)
    }

    #[test]
    fn enter_hunt_uses_action_manager_vehicle_gates() {
        let (source, aircraft) = enemy_pair("INFANTRY", "VEHICLE | AIRCRAFT");

        assert!(aircraft.is_kind_of(KindOf::Vehicle));
        assert!(!CommandButtonHuntUpdate::is_valid_enter_hunt_target(
            &source,
            &aircraft,
            CommandType::HijackVehicle
        ));
    }

    #[test]
    fn special_power_hunt_rejects_targets_action_manager_rejects() {
        let source = object_with_kind(1, "INFANTRY");
        let aircraft = object_with_kind(2, "VEHICLE | AIRCRAFT");
        let ground_vehicle = object_with_kind(3, "VEHICLE");
        let template = SpecialPowerTemplate::new("Disguise".to_string(), 1)
            .with_power_type(SpecialPowerType::DisguiseAsVehicle);

        assert!(
            !CommandButtonHuntUpdate::is_valid_special_power_hunt_target(
                &source, &aircraft, &template
            )
        );
        assert!(CommandButtonHuntUpdate::is_valid_special_power_hunt_target(
            &source,
            &ground_vehicle,
            &template
        ));
    }
}
