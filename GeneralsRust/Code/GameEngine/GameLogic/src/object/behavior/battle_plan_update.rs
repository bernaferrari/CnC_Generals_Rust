//! BattlePlanUpdate - Handle building states and battle plan execution & changes
//! Author: Kris Morness, September 2002 (C++ version) | Rust conversion: 2025

use crate::object::ObjectDeletionServices;
use crate::common::audio::AudioEventRts;
use crate::common::{
    AsciiString, CommandSourceType, Coord3D, DisabledType, KindOf, KindOfMask, ModelConditionFlag,
    ObjectID, SpecialPowerTemplateId, TurretType, UnsignedInt, kindof_from_name,
};
use crate::helpers::{TheAudio, TheGameLogic, TheGameText, TheInGameUI, TheRadar};
use crate::modules::{
    AIUpdateInterfaceExt, BehaviorModuleInterface, SpecialPowerCommandOptions,
    SpecialPowerUpdateInterface, UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::Object as GameObject;
use crate::object::behavior::behavior_module::{BehaviorModuleData, xfer_update_module_base_state};
use crate::object::body::body_module::MaxHealthChangeType;
use crate::object::special_power_template::{
    SpecialPowerTemplate, find_or_create_special_power_template,
};
use crate::player::{BattlePlanType, PlayerArcExt};
use crate::waypoint::Waypoint;
use crate::weapon::{WeaponLockType, WeaponSetType, WeaponSlotType};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::kind_of::{KIND_OF_BIT_NAMES, kind_of_bit_from_name};
use game_engine::common::system::radar::RadarEventType;
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{Module, ModuleData as EngineModuleData, NameKeyType};
use game_engine::common::thing::update_module::{UpdateModulePtr, UpdateScheduleContext};
use std::sync::{Arc, RwLock};

/// Existing standalone update bridge. Production ModuleUpdateProxy dispatch
/// supplies the driving schedule instead; this adapter never stores a world.
struct LegacyBattlePlanSchedule {
    frame: u32,
}

impl UpdateScheduleContext for LegacyBattlePlanSchedule {
    fn frame(&self) -> u32 {
        self.frame
    }
    fn awaken(&mut self, module: &UpdateModulePtr, wake_frame: u32) {
        // Registration already belongs to the canonical owner; friendAwaken
        // updates that exact identity rather than replacing its category.
        let logic = crate::system::game_logic::get_game_logic();
        if let Ok(mut logic) = logic.lock() {
            logic.friend_awaken_update_module(module, wake_frame);
        }
    }
    fn unregister(&mut self, module: &UpdateModulePtr) {
        let logic = crate::system::game_logic::get_game_logic();
        if let Ok(mut logic) = logic.lock() {
            logic.unregister_update_module(crate::common::INVALID_ID, module.clone());
        }
    }
}

const BATTLE_PLAN_RADAR_EVENT_SECONDS: f32 = 4.0;

fn named_audio_event(name: &str) -> AudioEventRts {
    if name.is_empty() {
        AudioEventRts::default()
    } else {
        AudioEventRts::new(name)
    }
}

fn play_object_audio(audio: Option<&TheAudio>, event: &mut AudioEventRts, object_id: ObjectID) {
    if event.get_event_name().is_empty() {
        return;
    }
    event.set_object_id(object_id);
    if let Some(audio) = audio {
        let handle = audio.add_audio_event(event);
        event.set_playing_handle(handle);
    }
}

fn play_announcement_audio(audio: Option<&TheAudio>, event: &mut AudioEventRts, position: &Coord3D) {
    if event.get_event_name().is_empty() {
        return;
    }
    event.set_position(&(position.x, position.y, position.z));
    if let Some(audio) = audio {
        audio.add_audio_event(event);
    }
}

fn stop_audio(audio: Option<&TheAudio>, event: &mut AudioEventRts) {
    let handle = event.get_playing_handle();
    if handle == 0 {
        return;
    }
    if let Some(audio) = audio {
        audio.remove_audio_event(handle);
    }
    event.set_playing_handle(0);
}

/// C++ `TheInGameUI->message(TheGameText->fetch(label))` of the engine that
/// owns the battle plan structure.
fn display_plan_message(
    world: Option<&std::sync::Arc<crate::system::engine_stores::WorldServices>>,
    label: &str,
) {
    if label.is_empty() {
        return;
    }
    TheInGameUI::display_message_from(world, &TheGameText::fetch_from(world, label));
}

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattlePlanStatus {
    None = 0,
    Bombardment = 1,
    HoldTheLine = 2,
    SearchAndDestroy = 3,
}

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionStatus {
    Idle = 0,
    Unpacking = 1,
    Active = 2,
    Packing = 3,
}

#[derive(Debug, Clone)]
pub struct BattlePlanBonuses {
    pub armor_scalar: f32,
    pub sight_range_scalar: f32,
    pub bombardment: i32,
    pub search_and_destroy: i32,
    pub hold_the_line: i32,
    pub valid_kind_of: KindOfMask,
    pub invalid_kind_of: KindOfMask,
}

#[derive(Debug, Clone)]
pub struct BattlePlanUpdateModuleData {
    pub base: BehaviorModuleData,
    pub special_power_template: Option<SpecialPowerTemplateId>,
    pub bombardment_plan_animation_frames: u32,
    pub hold_the_line_plan_animation_frames: u32,
    pub search_and_destroy_plan_animation_frames: u32,
    pub transition_idle_frames: u32,
    pub battle_plan_paralyze_frames: u32,
    pub hold_the_line_armor_damage_scalar: f32,
    pub search_and_destroy_sight_range_scalar: f32,
    pub strategy_center_search_and_destroy_sight_range_scalar: f32,
    pub strategy_center_search_and_destroy_detects_stealth: bool,
    pub strategy_center_hold_the_line_max_health_scalar: f32,
    pub strategy_center_hold_the_line_max_health_change_type: MaxHealthChangeType,
    pub valid_member_kind_of: KindOfMask,
    pub invalid_member_kind_of: KindOfMask,
    pub vision_object_name: String,
    pub bombardment_unpack_name: String,
    pub bombardment_pack_name: String,
    pub bombardment_message_label: String,
    pub bombardment_announcement_name: String,
    pub search_and_destroy_unpack_name: String,
    pub search_and_destroy_idle_name: String,
    pub search_and_destroy_pack_name: String,
    pub search_and_destroy_message_label: String,
    pub search_and_destroy_announcement_name: String,
    pub hold_the_line_unpack_name: String,
    pub hold_the_line_pack_name: String,
    pub hold_the_line_message_label: String,
    pub hold_the_line_announcement_name: String,
}

impl Default for BattlePlanUpdateModuleData {
    fn default() -> Self {
        Self {
            base: BehaviorModuleData::default(),
            special_power_template: None,
            bombardment_plan_animation_frames: 0,
            hold_the_line_plan_animation_frames: 0,
            search_and_destroy_plan_animation_frames: 0,
            transition_idle_frames: 0,
            battle_plan_paralyze_frames: 0,
            hold_the_line_armor_damage_scalar: 1.0,
            search_and_destroy_sight_range_scalar: 1.0,
            strategy_center_search_and_destroy_sight_range_scalar: 1.0,
            strategy_center_search_and_destroy_detects_stealth: true,
            strategy_center_hold_the_line_max_health_scalar: 1.0,
            strategy_center_hold_the_line_max_health_change_type:
                MaxHealthChangeType::PreserveRatio,
            valid_member_kind_of: 0,
            invalid_member_kind_of: 0,
            vision_object_name: String::new(),
            bombardment_unpack_name: String::new(),
            bombardment_pack_name: String::new(),
            bombardment_message_label: String::new(),
            bombardment_announcement_name: String::new(),
            search_and_destroy_unpack_name: String::new(),
            search_and_destroy_idle_name: String::new(),
            search_and_destroy_pack_name: String::new(),
            search_and_destroy_message_label: String::new(),
            search_and_destroy_announcement_name: String::new(),
            hold_the_line_unpack_name: String::new(),
            hold_the_line_pack_name: String::new(),
            hold_the_line_message_label: String::new(),
            hold_the_line_announcement_name: String::new(),
        }
    }
}

crate::impl_behavior_module_data_via_base!(BattlePlanUpdateModuleData, base);

impl BattlePlanUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, BATTLE_PLAN_UPDATE_FIELDS)
    }
}

fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_kind_of_mask(tokens: &[&str]) -> Result<KindOfMask, INIError> {
    let mut mask = 0;
    for token in tokens.iter().copied().filter(|token| *token != "=") {
        for name in token.split(['|', '+', ',']) {
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            let kind = kindof_from_name(name).ok_or(INIError::InvalidData)?;
            mask |= kindof_bit(kind).ok_or(INIError::InvalidData)?;
        }
    }
    Ok(mask)
}

fn parse_max_health_change_type(token: &str) -> Result<MaxHealthChangeType, INIError> {
    match token.to_ascii_uppercase().as_str() {
        "SAME_CURRENTHEALTH" => Ok(MaxHealthChangeType::SameCurrentHealth),
        "PRESERVE_RATIO" => Ok(MaxHealthChangeType::PreserveRatio),
        "ADD_CURRENT_HEALTH_TOO" => Ok(MaxHealthChangeType::AddCurrentHealthToo),
        "FULLY_HEAL" => Ok(MaxHealthChangeType::FullyHeal),
        _ => Err(INIError::InvalidData),
    }
}

macro_rules! string_field {
    ($token:literal, $field:ident) => {
        FieldParse {
            token: $token,
            parse: |_, data, tokens| {
                data.$field = required_value(tokens)?.to_string();
                Ok(())
            },
        }
    };
}

const BATTLE_PLAN_UPDATE_FIELDS: &[FieldParse<BattlePlanUpdateModuleData>] = &[
    FieldParse {
        token: "SpecialPowerTemplate",
        parse: |ini, data, tokens| {
            let name = AsciiString::from(required_value(tokens)?);
            data.special_power_template =
                crate::object::special_power_template::special_power_template_from_ini(ini, &name)
                    .map(|value| value.get_id());
            Ok(())
        },
    },
    FieldParse {
        token: "BombardmentPlanAnimationTime",
        parse: |_, data, tokens| {
            data.bombardment_plan_animation_frames =
                INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "HoldTheLinePlanAnimationTime",
        parse: |_, data, tokens| {
            data.hold_the_line_plan_animation_frames =
                INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SearchAndDestroyPlanAnimationTime",
        parse: |_, data, tokens| {
            data.search_and_destroy_plan_animation_frames =
                INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "TransitionIdleTime",
        parse: |_, data, tokens| {
            data.transition_idle_frames =
                INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    string_field!("BombardmentPlanUnpackSoundName", bombardment_unpack_name),
    string_field!("BombardmentPlanPackSoundName", bombardment_pack_name),
    string_field!("BombardmentMessageLabel", bombardment_message_label),
    string_field!("BombardmentAnnouncementName", bombardment_announcement_name),
    string_field!(
        "SearchAndDestroyPlanUnpackSoundName",
        search_and_destroy_unpack_name
    ),
    string_field!(
        "SearchAndDestroyPlanIdleLoopSoundName",
        search_and_destroy_idle_name
    ),
    string_field!(
        "SearchAndDestroyPlanPackSoundName",
        search_and_destroy_pack_name
    ),
    string_field!(
        "SearchAndDestroyMessageLabel",
        search_and_destroy_message_label
    ),
    string_field!(
        "SearchAndDestroyAnnouncementName",
        search_and_destroy_announcement_name
    ),
    string_field!("HoldTheLinePlanUnpackSoundName", hold_the_line_unpack_name),
    string_field!("HoldTheLinePlanPackSoundName", hold_the_line_pack_name),
    string_field!("HoldTheLineMessageLabel", hold_the_line_message_label),
    string_field!(
        "HoldTheLineAnnouncementName",
        hold_the_line_announcement_name
    ),
    FieldParse {
        token: "ValidMemberKindOf",
        parse: |_, data, tokens| {
            data.valid_member_kind_of = parse_kind_of_mask(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "InvalidMemberKindOf",
        parse: |_, data, tokens| {
            data.invalid_member_kind_of = parse_kind_of_mask(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "BattlePlanChangeParalyzeTime",
        parse: |_, data, tokens| {
            data.battle_plan_paralyze_frames =
                INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "HoldTheLinePlanArmorDamageScalar",
        parse: |_, data, tokens| {
            data.hold_the_line_armor_damage_scalar = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SearchAndDestroyPlanSightRangeScalar",
        parse: |_, data, tokens| {
            data.search_and_destroy_sight_range_scalar = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "StrategyCenterSearchAndDestroySightRangeScalar",
        parse: |_, data, tokens| {
            data.strategy_center_search_and_destroy_sight_range_scalar =
                INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "StrategyCenterSearchAndDestroyDetectsStealth",
        parse: |_, data, tokens| {
            data.strategy_center_search_and_destroy_detects_stealth =
                INI::parse_bool(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "StrategyCenterHoldTheLineMaxHealthScalar",
        parse: |_, data, tokens| {
            data.strategy_center_hold_the_line_max_health_scalar =
                INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "StrategyCenterHoldTheLineMaxHealthChangeType",
        parse: |_, data, tokens| {
            data.strategy_center_hold_the_line_max_health_change_type =
                parse_max_health_change_type(required_value(tokens)?)?;
            Ok(())
        },
    },
    string_field!("VisionObjectName", vision_object_name),
];

pub struct BattlePlanUpdate {
    /// C++ TheAudio of the engine this Object was born into.
    audio: Option<TheAudio>,
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    next_call_frame_and_phase: UnsignedInt,
    status: TransitionStatus,
    current_plan: BattlePlanStatus,
    desired_plan: BattlePlanStatus,
    plan_affecting_army: BattlePlanStatus,
    next_ready_frame: u32,
    invalid_settings: bool,
    centering_turret: bool,
    bonuses: BattlePlanBonuses,
    vision_object_id: Option<ObjectID>,
    special_power_module: Option<SpecialPowerTemplateId>,
    bombardment_unpack: AudioEventRts,
    bombardment_pack: AudioEventRts,
    bombardment_announcement: AudioEventRts,
    search_and_destroy_unpack: AudioEventRts,
    search_and_destroy_idle: AudioEventRts,
    search_and_destroy_pack: AudioEventRts,
    search_and_destroy_announcement: AudioEventRts,
    hold_the_line_unpack: AudioEventRts,
    hold_the_line_pack: AudioEventRts,
    hold_the_line_announcement: AudioEventRts,
}

impl BattlePlanUpdate {

    pub fn new_with_module_data(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let guard = module_data.read();
        let specific_data = guard.downcast_ref::<BattlePlanUpdateModuleData>().ok_or("Invalid module data")?;

        let bonuses = BattlePlanBonuses {
            armor_scalar: 1.0,
            sight_range_scalar: 1.0,
            bombardment: 0,
            search_and_destroy: 0,
            hold_the_line: 0,
            valid_kind_of: specific_data.valid_member_kind_of,
            invalid_kind_of: specific_data.invalid_member_kind_of,
        };

        Ok(Self {
            audio: object.read().ok().and_then(|o| TheAudio::of_object(&o)),
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data: module_data.clone(),
            next_call_frame_and_phase: 0,
            status: TransitionStatus::Idle,
            current_plan: BattlePlanStatus::None,
            desired_plan: BattlePlanStatus::None,
            plan_affecting_army: BattlePlanStatus::None,
            next_ready_frame: 0,
            invalid_settings: false,
            centering_turret: false,
            bonuses,
            vision_object_id: None,
            special_power_module: None,
            bombardment_unpack: named_audio_event(&specific_data.bombardment_unpack_name),
            bombardment_pack: named_audio_event(&specific_data.bombardment_pack_name),
            bombardment_announcement: named_audio_event(
                &specific_data.bombardment_announcement_name,
            ),
            search_and_destroy_unpack: named_audio_event(
                &specific_data.search_and_destroy_unpack_name,
            ),
            search_and_destroy_idle: named_audio_event(&specific_data.search_and_destroy_idle_name),
            search_and_destroy_pack: named_audio_event(&specific_data.search_and_destroy_pack_name),
            search_and_destroy_announcement: named_audio_event(
                &specific_data.search_and_destroy_announcement_name,
            ),
            hold_the_line_unpack: named_audio_event(&specific_data.hold_the_line_unpack_name),
            hold_the_line_pack: named_audio_event(&specific_data.hold_the_line_pack_name),
            hold_the_line_announcement: named_audio_event(
                &specific_data.hold_the_line_announcement_name,
            ),
        })
    }

    fn object_arc(&self) -> Option<Arc<RwLock<GameObject>>> {
        (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        })
    }

    fn with_object<R>(&self, func: impl FnOnce(&GameObject) -> R) -> Option<R> {
        let obj = self.object_arc()?;
        let guard = obj.read().ok()?;
        Some(func(&*guard))
    }

    fn with_object_mut<R>(&self, func: impl FnOnce(&mut GameObject) -> R) -> Option<R> {
        let obj = self.object_arc()?;
        let mut guard = obj.write().ok()?;
        Some(func(&mut *guard))
    }

    fn with_controlling_player_mut<R>(
        &self,
        action: impl FnOnce(&mut crate::player::Player) -> R,
    ) -> Option<R> {
        // Player callbacks can mutate this owner while iterating its army.
        // Resolve only the controller ID under the owner borrow, then release it.
        let player_id = self
            .with_object(|owner| owner.get_controlling_player_id())
            .flatten()?;
        crate::player::with_player_mut(player_id as crate::player::PlayerIndex, action)
    }

    fn enable_turret(&self, enable: bool) {
        self.with_object(|object| {
            if let Some(ai) = object.get_ai() {
                if let Ok(mut ai_guard) = ai.lock() {
                    let turret = ai_guard.get_which_turret_for_cur_weapon();
                    if turret != TurretType::Invalid {
                        ai_guard.set_turret_enabled(turret, enable);
                    }
                }
            }
        });
    }

    fn recenter_turret(&self) {
        self.with_object(|object| {
            if let Some(ai) = object.get_ai() {
                if let Ok(mut ai_guard) = ai.lock() {
                    let turret = ai_guard.get_which_turret_for_cur_weapon();
                    if turret != TurretType::Invalid {
                        ai_guard.recenter_turret(turret);
                    }
                }
            }
        });
    }

    fn is_turret_in_natural_position(&self) -> bool {
        self.with_object(|object| {
            if let Some(ai) = object.get_ai() {
                if let Ok(ai_guard) = ai.lock() {
                    let turret = ai_guard.get_which_turret_for_cur_weapon();
                    if turret != TurretType::Invalid {
                        return ai_guard.is_turret_in_natural_position(turret);
                    }
                }
            }
            false
        })
        .unwrap_or(false)
    }

    fn set_status(
        &mut self,
        new_status: TransitionStatus,
        context: &mut dyn UpdateScheduleContext,
    ) {
        if self.status == new_status {
            return;
        }

        let old_status = self.status;
        self.clear_old_status_states(old_status);

        let now = context.frame();
        match new_status {
            TransitionStatus::Idle => {
                self.current_plan = BattlePlanStatus::None;
                let guard = self.module_data.read();
                let data = guard.downcast_ref::<BattlePlanUpdateModuleData>().expect("invalid battle plan module data");
                self.next_ready_frame = now + data.transition_idle_frames;
            }
            TransitionStatus::Unpacking => {
                self.apply_unpacking_states(now);
            }
            TransitionStatus::Active => {
                self.set_battle_plan(self.current_plan, context);
                self.apply_active_states();
            }
            TransitionStatus::Packing => {
                self.set_battle_plan(BattlePlanStatus::None, context);
                self.apply_packing_states(now);
            }
        }

        self.status = new_status;
    }

    fn clear_old_status_states(&mut self, old_status: TransitionStatus) {
        self.with_object_mut(|object| match old_status {
            TransitionStatus::Unpacking => match self.current_plan {
                BattlePlanStatus::Bombardment => {
                    object.clear_model_condition_state(ModelConditionFlag::Door1Opening);
                }
                BattlePlanStatus::HoldTheLine => {
                    object.clear_model_condition_state(ModelConditionFlag::Door2Opening);
                }
                BattlePlanStatus::SearchAndDestroy => {
                    object.clear_model_condition_state(ModelConditionFlag::Door3Opening);
                }
                _ => {}
            },
            TransitionStatus::Active => match self.current_plan {
                BattlePlanStatus::Bombardment => {
                    object.clear_model_condition_state(ModelConditionFlag::Door1WaitingToClose);
                }
                BattlePlanStatus::HoldTheLine => {
                    object.clear_model_condition_state(ModelConditionFlag::Door2WaitingToClose);
                }
                BattlePlanStatus::SearchAndDestroy => {
                    object.clear_model_condition_state(ModelConditionFlag::Door3WaitingToClose);
                }
                _ => {}
            },
            TransitionStatus::Packing => match self.current_plan {
                BattlePlanStatus::Bombardment => {
                    object.clear_model_condition_state(ModelConditionFlag::Door1Closing);
                }
                BattlePlanStatus::HoldTheLine => {
                    object.clear_model_condition_state(ModelConditionFlag::Door2Closing);
                }
                BattlePlanStatus::SearchAndDestroy => {
                    object.clear_model_condition_state(ModelConditionFlag::Door3Closing);
                }
                _ => {}
            },
            _ => {}
        });

        match old_status {
            TransitionStatus::Unpacking => match self.current_plan {
                BattlePlanStatus::Bombardment => stop_audio(self.audio.as_ref(), &mut self.bombardment_unpack),
                BattlePlanStatus::HoldTheLine => stop_audio(self.audio.as_ref(), &mut self.hold_the_line_unpack),
                BattlePlanStatus::SearchAndDestroy => {
                    stop_audio(self.audio.as_ref(), &mut self.search_and_destroy_unpack)
                }
                _ => {}
            },
            TransitionStatus::Active => {
                if self.current_plan == BattlePlanStatus::SearchAndDestroy {
                    stop_audio(self.audio.as_ref(), &mut self.search_and_destroy_idle);
                }
            }
            TransitionStatus::Packing => match self.current_plan {
                BattlePlanStatus::Bombardment => stop_audio(self.audio.as_ref(), &mut self.bombardment_pack),
                BattlePlanStatus::HoldTheLine => stop_audio(self.audio.as_ref(), &mut self.hold_the_line_pack),
                BattlePlanStatus::SearchAndDestroy => stop_audio(self.audio.as_ref(), &mut self.search_and_destroy_pack),
                _ => {}
            },
            _ => {}
        }
    }

    fn apply_unpacking_states(&mut self, now: u32) {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<BattlePlanUpdateModuleData>().expect("invalid battle plan module data");
        let (door, frames, message_label) = match self.current_plan {
            BattlePlanStatus::Bombardment => (
                Some(ModelConditionFlag::Door1Opening),
                data.bombardment_plan_animation_frames,
                data.bombardment_message_label.clone(),
            ),
            BattlePlanStatus::HoldTheLine => (
                Some(ModelConditionFlag::Door2Opening),
                data.hold_the_line_plan_animation_frames,
                data.hold_the_line_message_label.clone(),
            ),
            BattlePlanStatus::SearchAndDestroy => (
                Some(ModelConditionFlag::Door3Opening),
                data.search_and_destroy_plan_animation_frames,
                data.search_and_destroy_message_label.clone(),
            ),
            BattlePlanStatus::None => (None, 0, String::new()),
        };
        drop(guard);

        let mut object_id = self.object_id;
        let mut position = None;
        let mut world = None;
        self.with_object_mut(|object| {
            world = object.owning_world_services();
            if let Some(door) = door {
                object.set_model_condition_state(door);
                object.set_animation_loop_duration(frames);
            }
            object_id = object.get_id();
            position = Some(*object.get_position());
        });
        self.next_ready_frame = now + frames;

        if let Some(pos) = position {
            if let Some(radar) = TheRadar::get() {
                radar.create_event(
                    &pos,
                    RadarEventType::BattlePlan,
                    BATTLE_PLAN_RADAR_EVENT_SECONDS,
                );
            }
            display_plan_message(world.as_ref(), &message_label);
            match self.current_plan {
                BattlePlanStatus::Bombardment => {
                    play_object_audio(self.audio.as_ref(), &mut self.bombardment_unpack, object_id);
                    play_announcement_audio(self.audio.as_ref(), &mut self.bombardment_announcement, &pos);
                }
                BattlePlanStatus::HoldTheLine => {
                    play_object_audio(self.audio.as_ref(), &mut self.hold_the_line_unpack, object_id);
                    play_announcement_audio(self.audio.as_ref(), &mut self.hold_the_line_announcement, &pos);
                }
                BattlePlanStatus::SearchAndDestroy => {
                    play_object_audio(self.audio.as_ref(), &mut self.search_and_destroy_unpack, object_id);
                    play_announcement_audio(self.audio.as_ref(), &mut self.search_and_destroy_announcement, &pos);
                }
                BattlePlanStatus::None => {}
            }
        }
    }

    fn apply_active_states(&mut self) {
        self.with_object_mut(|object| match self.current_plan {
            BattlePlanStatus::Bombardment => {
                object.set_model_condition_state(ModelConditionFlag::Door1WaitingToClose);
            }
            BattlePlanStatus::HoldTheLine => {
                object.set_model_condition_state(ModelConditionFlag::Door2WaitingToClose);
            }
            BattlePlanStatus::SearchAndDestroy => {
                object.set_model_condition_state(ModelConditionFlag::Door3WaitingToClose);
            }
            _ => {}
        });

        if self.current_plan == BattlePlanStatus::SearchAndDestroy {
            play_object_audio(self.audio.as_ref(), &mut self.search_and_destroy_idle, self.object_id);
        }
    }

    fn apply_packing_states(&mut self, now: u32) {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<BattlePlanUpdateModuleData>().expect("invalid battle plan module data");
        let (door, frames) = match self.current_plan {
            BattlePlanStatus::Bombardment => (
                Some(ModelConditionFlag::Door1Closing),
                data.bombardment_plan_animation_frames,
            ),
            BattlePlanStatus::HoldTheLine => (
                Some(ModelConditionFlag::Door2Closing),
                data.hold_the_line_plan_animation_frames,
            ),
            BattlePlanStatus::SearchAndDestroy => (
                Some(ModelConditionFlag::Door3Closing),
                data.search_and_destroy_plan_animation_frames,
            ),
            BattlePlanStatus::None => (None, 0),
        };
        drop(guard);

        let mut object_id = self.object_id;
        self.with_object_mut(|object| {
            if let Some(door) = door {
                object.set_model_condition_state(door);
                object.set_animation_loop_duration(frames);
            }
            object_id = object.get_id();
        });
        self.next_ready_frame = now + frames;

        // C++ BattlePlanUpdate.cpp:618-641 deliberately gates each pack sound
        // on the corresponding *unpack* event name, then plays the pack event.
        match self.current_plan {
            BattlePlanStatus::Bombardment => {
                if !self.bombardment_unpack.get_event_name().is_empty() {
                    self.bombardment_pack.set_object_id(object_id);
                    if let Some(audio) = self.audio.as_ref() {
                        let handle = audio.add_audio_event(&mut self.bombardment_pack);
                        self.bombardment_pack.set_playing_handle(handle);
                    }
                }
            }
            BattlePlanStatus::HoldTheLine => {
                if !self.hold_the_line_unpack.get_event_name().is_empty() {
                    self.hold_the_line_pack.set_object_id(object_id);
                    if let Some(audio) = self.audio.as_ref() {
                        let handle = audio.add_audio_event(&mut self.hold_the_line_pack);
                        self.hold_the_line_pack.set_playing_handle(handle);
                    }
                }
            }
            BattlePlanStatus::SearchAndDestroy => {
                if !self.search_and_destroy_unpack.get_event_name().is_empty() {
                    self.search_and_destroy_pack.set_object_id(object_id);
                    if let Some(audio) = self.audio.as_ref() {
                        let handle = audio.add_audio_event(&mut self.search_and_destroy_pack);
                        self.search_and_destroy_pack.set_playing_handle(handle);
                    }
                }
            }
            BattlePlanStatus::None => {}
        }
    }

    fn stop_all_transition_audio(&mut self) {
        stop_audio(self.audio.as_ref(), &mut self.bombardment_unpack);
        stop_audio(self.audio.as_ref(), &mut self.bombardment_pack);
        stop_audio(self.audio.as_ref(), &mut self.search_and_destroy_unpack);
        stop_audio(self.audio.as_ref(), &mut self.search_and_destroy_idle);
        stop_audio(self.audio.as_ref(), &mut self.search_and_destroy_pack);
        stop_audio(self.audio.as_ref(), &mut self.hold_the_line_unpack);
        stop_audio(self.audio.as_ref(), &mut self.hold_the_line_pack);
    }

    fn army_plan_type(&self) -> Option<BattlePlanType> {
        match self.plan_affecting_army {
            BattlePlanStatus::Bombardment => Some(BattlePlanType::Bombard),
            BattlePlanStatus::HoldTheLine => Some(BattlePlanType::HoldTheLine),
            BattlePlanStatus::SearchAndDestroy => Some(BattlePlanType::SearchAndDestroy),
            BattlePlanStatus::None => None,
        }
    }

    fn destroy_vision_object(&self, services: Option<&mut (dyn ObjectDeletionServices + '_)>) {
        if let (Some(vision_id), Some(services)) = (self.vision_object_id, services) {
            services.destroy_object(vision_id);
        }
    }

    /// C++ `BattlePlanUpdate::onDelete` (`BattlePlanUpdate.cpp:164-191`).
    /// Vision object teardown + invert army bonuses. Not `onDie`.
    fn on_delete(&mut self) {
        // No driving owner here, so there is nobody to ask to destroy the
        // vision object; the owner-aware path below handles that.
        if let Some(plan_type) = self.army_plan_type() {
            self.with_controlling_player_mut(|player| {
                player.change_battle_plan(plan_type, -1, &self.bonuses);
            });
        }
    }

    fn on_delete_with_owner(
        &mut self,
        owner: &mut GameObject,
        services: Option<&mut (dyn ObjectDeletionServices + '_)>,
    ) {
        self.destroy_vision_object(services);
        if let (Some(plan_type), Some(player_id)) =
            (self.army_plan_type(), owner.get_controlling_player_id())
        {
            crate::player::with_player_mut(player_id as crate::player::PlayerIndex, |player| {
                player.change_battle_plan_with_owner(plan_type, -1, &self.bonuses, owner);
            });
        }
    }

    fn set_battle_plan(&mut self, plan: BattlePlanStatus, context: &mut dyn UpdateScheduleContext) {
        let Some(player) = self.with_object(|object| object.get_controlling_player()) else {
            return;
        };
        let Some(player) = player else {
            return;
        };

        // Remove old plan bonuses.
        if self.plan_affecting_army != BattlePlanStatus::None {
            let plan_type = match self.plan_affecting_army {
                BattlePlanStatus::Bombardment => BattlePlanType::Bombard,
                BattlePlanStatus::HoldTheLine => BattlePlanType::HoldTheLine,
                BattlePlanStatus::SearchAndDestroy => BattlePlanType::SearchAndDestroy,
                BattlePlanStatus::None => unreachable!(),
            };
            player.change_battle_plan(plan_type, -1, &self.bonuses);
            self.remove_building_bonuses(context);
        }

        self.bonuses.armor_scalar = 1.0;
        self.bonuses.sight_range_scalar = 1.0;
        self.bonuses.bombardment = 0;
        self.bonuses.search_and_destroy = 0;
        self.bonuses.hold_the_line = 0;

        match plan {
            BattlePlanStatus::None => {
                let guard = self.module_data.read();
                let data = guard.downcast_ref::<BattlePlanUpdateModuleData>().expect("invalid battle plan module data");
                let now = context.frame();
                let _ = player.iterate_object_ids(|obj_id| {
                    let obj = match crate::helpers::TheGameLogic::find_object_by_id(obj_id)
                        .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(obj_id))
                    {
                        Some(a) => a,
                        None => return Ok(()),
                    };
                    if let Ok(mut guard) = obj.write() {
                        let kind_of = guard.get_kind_of();
                        if (kind_of & data.valid_member_kind_of) != 0
                            && (kind_of & data.invalid_member_kind_of) == 0
                        {
                            guard.set_disabled_until(
                                DisabledType::Paralyzed,
                                now + data.battle_plan_paralyze_frames,
                            );
                        }
                    }
                    Ok(())
                });
            }
            BattlePlanStatus::Bombardment => {
                self.bonuses.bombardment = 1;
                player.change_battle_plan(BattlePlanType::Bombard, 1, &self.bonuses);
            }
            BattlePlanStatus::HoldTheLine => {
                self.apply_hold_the_line_bonuses();
                let guard = self.module_data.read();
                let data = guard.downcast_ref::<BattlePlanUpdateModuleData>().expect("invalid battle plan module data");
                self.bonuses.armor_scalar = data.hold_the_line_armor_damage_scalar;
                drop(guard);
                self.bonuses.hold_the_line = 1;
                player.change_battle_plan(BattlePlanType::HoldTheLine, 1, &self.bonuses);
            }
            BattlePlanStatus::SearchAndDestroy => {
                self.apply_search_and_destroy_bonuses(context);
                self.bonuses.search_and_destroy = 1;
                let guard = self.module_data.read();
                let data = guard.downcast_ref::<BattlePlanUpdateModuleData>().expect("invalid battle plan module data");
                self.bonuses.sight_range_scalar = data.search_and_destroy_sight_range_scalar;
                drop(guard);
                player.change_battle_plan(BattlePlanType::SearchAndDestroy, 1, &self.bonuses);
            }
        }

        self.plan_affecting_army = plan;
    }

    fn apply_hold_the_line_bonuses(&self) {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<BattlePlanUpdateModuleData>().expect("invalid battle plan module data");
        // C++ BattlePlanUpdate.cpp:791 tests the scalar as a boolean: every
        // non-zero scalar is applied, including exactly 1.0. This matters for
        // FULLY_HEAL, where application can raise current health even when max
        // health is numerically unchanged.
        if data.strategy_center_hold_the_line_max_health_scalar == 0.0 {
            return;
        }

        self.with_object(|object| {
            if let Some(body) = object.get_body_module() {
                if let Ok(mut body_guard) = body.lock() {
                    let current_max = body_guard.get_max_health();
                    let new_max = current_max
                        * data.strategy_center_hold_the_line_max_health_scalar;
                    if let Err(_err) = body_guard.set_max_health(
                        new_max,
                        data.strategy_center_hold_the_line_max_health_change_type,
                    ) {
                        // Keep C++ flow (best-effort bonus application) even if body update fails.
                    }
                }
            }
        });
    }

    fn apply_search_and_destroy_bonuses(&self, context: &mut dyn UpdateScheduleContext) {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<BattlePlanUpdateModuleData>().expect("invalid battle plan module data");
        let frame = context.frame();
        let mut detector_wake = None;
        self.with_object_mut(|object| {
            if data.strategy_center_search_and_destroy_sight_range_scalar != 1.0 {
                let scalar = data.strategy_center_search_and_destroy_sight_range_scalar;
                object.set_vision_range(object.get_vision_range() * scalar);
                object.set_shroud_clearing_range(object.get_shroud_clearing_range() * scalar);
            }

            if data.strategy_center_search_and_destroy_detects_stealth {
                detector_wake = object.set_stealth_detector_enabled(true, frame);
            }
        });
        // Both owner and module borrows ended; apply the original immediate
        // wake before subsequent player bonuses or the next update callback.
        if let Some((wake, registrations)) = detector_wake {
            for module in registrations {
                context.awaken(&module, wake);
            }
        }
    }

    fn remove_building_bonuses(&self, context: &mut dyn UpdateScheduleContext) {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<BattlePlanUpdateModuleData>().expect("invalid battle plan module data");
        let frame = context.frame();
        let mut detector_wake = None;
        self.with_object_mut(|object| match self.plan_affecting_army {
            BattlePlanStatus::HoldTheLine => {
                if data.strategy_center_hold_the_line_max_health_scalar != 1.0 {
                    if let Some(body) = object.get_body_module() {
                        if let Ok(mut body_guard) = body.lock() {
                            let current_max = body_guard.get_max_health();
                            let new_max = current_max
                                / data.strategy_center_hold_the_line_max_health_scalar;
                            if let Err(_err) = body_guard.set_max_health(
                                new_max,
                                data.strategy_center_hold_the_line_max_health_change_type,
                            ) {
                                // Keep C++ flow (best-effort bonus removal) even if body update fails.
                            }
                        }
                    }
                }
            }
            BattlePlanStatus::SearchAndDestroy => {
                if data.strategy_center_search_and_destroy_sight_range_scalar != 1.0 {
                    let scalar = data.strategy_center_search_and_destroy_sight_range_scalar;
                    object.set_vision_range(object.get_vision_range() / scalar);
                    object.set_shroud_clearing_range(object.get_shroud_clearing_range() / scalar);
                }

                if data.strategy_center_search_and_destroy_detects_stealth {
                    detector_wake = object.set_stealth_detector_enabled(false, frame);
                }
            }
            _ => {}
        });
        if let Some((wake, registrations)) = detector_wake {
            for module in registrations {
                context.awaken(&module, wake);
            }
        }
    }

    pub fn get_active_battle_plan(&self) -> BattlePlanStatus {
        if self.status == TransitionStatus::Active {
            self.plan_affecting_army
        } else {
            BattlePlanStatus::None
        }
    }

    /// C++ `BattlePlanUpdate::getCommandOption` as a read-only behavior fact.
    pub fn battle_plan_command_option(&self) -> SpecialPowerCommandOptions {
        SpecialPowerUpdateInterface::get_command_option(self)
    }
}

impl BattlePlanUpdate {
    fn update_with_schedule(&mut self, context: &mut dyn UpdateScheduleContext) -> UpdateSleepTime {
        if self.invalid_settings {
            return UpdateSleepTime::None;
        }

        if self.object_arc().is_none() {
            return UpdateSleepTime::Forever;
        }

        let now = context.frame();

        if self.next_ready_frame <= now {
            match self.status {
                TransitionStatus::Idle => {
                    if self.desired_plan != BattlePlanStatus::None {
                        self.current_plan = self.desired_plan;
                        self.set_status(TransitionStatus::Unpacking, context);
                    }
                }
                TransitionStatus::Unpacking => {
                    self.set_status(TransitionStatus::Active, context);
                    if self.current_plan == BattlePlanStatus::Bombardment {
                        self.enable_turret(true);
                    }
                }
                TransitionStatus::Active => {
                    if self.current_plan != self.desired_plan {
                        if self.current_plan == BattlePlanStatus::Bombardment {
                            // C++ BattlePlanUpdate.cpp:346-363 does nothing at
                            // all when the object has no AI; absence of an AI is
                            // not treated as a natural turret.
                            let ai_present = self.with_object(|object| object.get_ai().is_some()).unwrap_or(false);
                            if ai_present {
                                if self.is_turret_in_natural_position() {
                                    self.set_status(TransitionStatus::Packing, context);
                                    self.centering_turret = false;
                                    self.enable_turret(false);
                                } else if !self.centering_turret {
                                    self.with_object(|object| {
                                        if let Some(ai) = object.get_ai() {
                                            ai.ai_idle(CommandSourceType::FromAI);
                                        }
                                    });
                                    self.recenter_turret();
                                    self.centering_turret = true;
                                }
                            }
                        } else {
                            self.set_status(TransitionStatus::Packing, context);
                        }
                    }
                }
                TransitionStatus::Packing => {
                    self.set_status(TransitionStatus::Idle, context);
                }
            }
        }

        UpdateSleepTime::None
    }
}

impl UpdateModuleInterface for BattlePlanUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        let mut context = LegacyBattlePlanSchedule {
            frame: TheGameLogic::get_frame(),
        };
        self.update_with_schedule(&mut context)
    }

    fn update_scheduled(
        &mut self,
        context: &mut dyn UpdateScheduleContext,
    ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Ok(self.update_with_schedule(context))
    }
}

impl SpecialPowerUpdateInterface for BattlePlanUpdate {
    fn initiate_intent_to_do_special_power(
        &mut self,
        special_power_template: &SpecialPowerTemplate,
        _target_obj: Option<ObjectID>,
        _target_pos: Option<&Coord3D>,
        _waypoint: Option<&Waypoint>,
        command_options: SpecialPowerCommandOptions,
    ) -> bool {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<BattlePlanUpdateModuleData>().expect("invalid battle plan module data");
        let Some(expected_template) = data.special_power_template else {
            return false;
        };
        drop(guard);
        if special_power_template.get_id() != expected_template {
            return false;
        }

        if command_options.contains(SpecialPowerCommandOptions::OPTION_ONE) {
            self.desired_plan = BattlePlanStatus::Bombardment;
        } else if command_options.contains(SpecialPowerCommandOptions::OPTION_TWO) {
            self.desired_plan = BattlePlanStatus::HoldTheLine;
        } else if command_options.contains(SpecialPowerCommandOptions::OPTION_THREE) {
            self.desired_plan = BattlePlanStatus::SearchAndDestroy;
        } else {
            return false;
        }

        self.with_controlling_player_mut(|player| {
            player.get_academy_stats_mut().record_battle_plan_selected();
        });

        true
    }

    fn is_special_ability(&self) -> bool {
        false
    }

    fn is_special_power(&self) -> bool {
        true
    }

    fn is_active(&self) -> bool {
        // C++ BattlePlanUpdate.h:119: active for every non-IDLE transition,
        // including UNPACKING and PACKING.
        self.status != TransitionStatus::Idle
    }
    fn get_command_option(&self) -> crate::modules::SpecialPowerCommandOption {
        match self.desired_plan {
            BattlePlanStatus::Bombardment => SpecialPowerCommandOptions::OPTION_ONE,
            BattlePlanStatus::HoldTheLine => SpecialPowerCommandOptions::OPTION_TWO,
            BattlePlanStatus::SearchAndDestroy => SpecialPowerCommandOptions::OPTION_THREE,
            BattlePlanStatus::None => SpecialPowerCommandOptions::NONE,
        }
    }

    fn does_special_power_have_overridable_destination_active(&self) -> bool {
        false
    }

    fn does_special_power_have_overridable_destination(&self) -> bool {
        false
    }

    fn set_special_power_overridable_destination(&mut self, _location: &Coord3D) {}

    fn is_power_currently_in_use(
        &self,
        _command: Option<&crate::command_button::CommandButton>,
    ) -> bool {
        false
    }
}

impl BehaviorModuleInterface for BattlePlanUpdate {
    fn get_module_name(&self) -> &'static str {
        "BattlePlanUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_special_power_update_interface(
        &mut self,
    ) -> Option<&mut dyn SpecialPowerUpdateInterface> {
        Some(self)
    }

    fn on_object_created(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<BattlePlanUpdateModuleData>().expect("invalid battle plan module data");
        if data.special_power_template.is_none() {
            self.invalid_settings = true;
            return Ok(());
        }

        self.bombardment_unpack
            .set_event_name(data.bombardment_unpack_name.clone());
        self.bombardment_pack
            .set_event_name(data.bombardment_pack_name.clone());
        self.bombardment_announcement
            .set_event_name(data.bombardment_announcement_name.clone());
        self.search_and_destroy_unpack
            .set_event_name(data.search_and_destroy_unpack_name.clone());
        self.search_and_destroy_idle
            .set_event_name(data.search_and_destroy_idle_name.clone());
        self.search_and_destroy_pack
            .set_event_name(data.search_and_destroy_pack_name.clone());
        self.search_and_destroy_announcement.set_event_name(
            data.search_and_destroy_announcement_name.clone(),
        );
        self.hold_the_line_unpack
            .set_event_name(data.hold_the_line_unpack_name.clone());
        self.hold_the_line_pack
            .set_event_name(data.hold_the_line_pack_name.clone());
        self.hold_the_line_announcement
            .set_event_name(data.hold_the_line_announcement_name.clone());
        let template_id = data.special_power_template;
        drop(guard);

        let mut special_power_module = None;
        self.with_object_mut(|object| {
            if let Some(template_id) = template_id {
                special_power_module = object.get_special_power_module(template_id);
            }

            object.set_weapon_set_flag(WeaponSetType::Veteran);

            if object.get_ai().is_some() {
                object.set_weapon_lock(WeaponSlotType::Primary, WeaponLockType::LockedTemporarily);
            }
        });
        self.special_power_module = special_power_module;

        self.enable_turret(false);
        Ok(())
    }
}

impl Drop for BattlePlanUpdate {
    fn drop(&mut self) {
        self.stop_all_transition_audio();
    }
}

pub struct BattlePlanUpdateFactory;
impl BattlePlanUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(BattlePlanUpdate::new_with_module_data(thing, module_data)?))
    }
}

pub struct BattlePlanUpdateModule {
    behavior: BattlePlanUpdate,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl BattlePlanUpdateModule {
    pub fn new(
        behavior: BattlePlanUpdate,
        module_name: &AsciiString,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut BattlePlanUpdate {
        &mut self.behavior
    }

    /// C++ `BattlePlanUpdate::getActiveBattlePlan` for read-only UI queries.
    pub fn active_battle_plan(&self) -> BattlePlanStatus {
        self.behavior.get_active_battle_plan()
    }

    /// C++ `BattlePlanUpdate::getCommandOption` for read-only UI queries.
    pub fn battle_plan_command_option(&self) -> SpecialPowerCommandOptions {
        self.behavior.battle_plan_command_option()
    }

    /// Object's onDestroy already owns its mutable state. Preserve onDelete
    /// order without rediscovering that owner through the global registry.
    pub(crate) fn on_delete_with_owner(
        &mut self,
        owner: &mut GameObject,
        services: Option<&mut (dyn ObjectDeletionServices + '_)>,
    ) {
        self.behavior.on_delete_with_owner(owner, services);
    }
}

fn xfer_battle_plan_status(
    xfer: &mut dyn Xfer,
    status: &mut BattlePlanStatus,
) -> Result<(), String> {
    // C++ xferUser writes the native i32 enum representation directly.
    let mut bytes = (*status as i32).to_ne_bytes();
    xfer.xfer_user(&mut bytes)
        .map_err(|e| format!("BattlePlanStatus xfer failed: {:?}", e))?;

    if xfer.is_reading() {
        *status = match i32::from_ne_bytes(bytes) {
            0 => BattlePlanStatus::None,
            1 => BattlePlanStatus::Bombardment,
            2 => BattlePlanStatus::HoldTheLine,
            3 => BattlePlanStatus::SearchAndDestroy,
            _ => BattlePlanStatus::None,
        };
    }

    Ok(())
}

fn xfer_transition_status(
    xfer: &mut dyn Xfer,
    status: &mut TransitionStatus,
) -> Result<(), String> {
    // C++ xferUser writes the native i32 enum representation directly.
    let mut bytes = (*status as i32).to_ne_bytes();
    xfer.xfer_user(&mut bytes)
        .map_err(|e| format!("TransitionStatus xfer failed: {:?}", e))?;

    if xfer.is_reading() {
        *status = match i32::from_ne_bytes(bytes) {
            0 => TransitionStatus::Idle,
            1 => TransitionStatus::Unpacking,
            2 => TransitionStatus::Active,
            3 => TransitionStatus::Packing,
            _ => TransitionStatus::Idle,
        };
    }

    Ok(())
}

fn xfer_kind_of_mask(xfer: &mut dyn Xfer, mask: &mut KindOfMask) -> Result<(), String> {
    let mut version = 1;
    xfer.xfer_version(&mut version, 1)
        .map_err(|e| format!("KindOfMask version xfer failed: {:?}", e))?;

    match xfer.get_xfer_mode() {
        game_engine::system::XferMode::Save => {
            // BitFlagsIO.h walks each retail bit once in numerical order.
            // GameLogic KindOf aliases share bits and are not snapshot names.
            let mut count = KIND_OF_BIT_NAMES
                .iter()
                .enumerate()
                .filter(|(bit, _)| (*mask & (1u128 << bit)) != 0)
                .count() as i32;
            xfer.xfer_int(&mut count)
                .map_err(|e| format!("KindOfMask count xfer failed: {:?}", e))?;

            for (bit, name) in KIND_OF_BIT_NAMES.iter().enumerate() {
                if (*mask & (1u128 << bit)) != 0 {
                    let mut name = name.to_string();
                    xfer.xfer_ascii_string(&mut name)
                        .map_err(|e| format!("KindOfMask name xfer failed: {:?}", e))?;
                }
            }
            Ok(())
        }
        game_engine::system::XferMode::Load => {
            *mask = 0;
            let mut count = 0;
            xfer.xfer_int(&mut count)
                .map_err(|e| format!("KindOfMask count xfer failed: {:?}", e))?;

            for _ in 0..count {
                let mut name = String::new();
                xfer.xfer_ascii_string(&mut name)
                    .map_err(|e| format!("KindOfMask name xfer failed: {:?}", e))?;
                let bit = kind_of_bit_from_name(&name)
                    .ok_or_else(|| format!("KindOfMask unknown kind '{}'", name))?;
                *mask |= 1u128 << bit;
            }
            Ok(())
        }
        game_engine::system::XferMode::Crc => xfer
            .xfer_readonly(&mask.to_ne_bytes())
            .map_err(|e| format!("KindOfMask crc xfer failed: {:?}", e)),
        mode => Err(format!("KindOfMask unsupported xfer mode: {:?}", mode)),
    }
}

fn kindof_bit(kind: KindOf) -> Option<KindOfMask> {
    let mask = kind.cpp_mask();
    if mask == 0 { None } else { Some(mask) }
}

impl Snapshotable for BattlePlanUpdateModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let current_version: u8 = 1;
        let mut version = current_version;
        xfer.xfer_version(&mut version, current_version)
            .map_err(|e| e.to_string())?;

        let b = &mut self.behavior;

        xfer_update_module_base_state(xfer, &mut b.next_call_frame_and_phase)?;

        xfer_battle_plan_status(xfer, &mut b.current_plan)?;
        xfer_battle_plan_status(xfer, &mut b.desired_plan)?;
        xfer_battle_plan_status(xfer, &mut b.plan_affecting_army)?;
        xfer_transition_status(xfer, &mut b.status)?;

        xfer.xfer_unsigned_int(&mut b.next_ready_frame)
            .map_err(|e| e.to_string())?;
        xfer.xfer_bool(&mut b.invalid_settings)
            .map_err(|e| e.to_string())?;
        xfer.xfer_bool(&mut b.centering_turret)
            .map_err(|e| e.to_string())?;

        xfer.xfer_real(&mut b.bonuses.armor_scalar)
            .map_err(|e| e.to_string())?;
        xfer.xfer_int(&mut b.bonuses.bombardment)
            .map_err(|e| e.to_string())?;
        xfer.xfer_int(&mut b.bonuses.search_and_destroy)
            .map_err(|e| e.to_string())?;
        xfer.xfer_int(&mut b.bonuses.hold_the_line)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut b.bonuses.sight_range_scalar)
            .map_err(|e| e.to_string())?;
        xfer_kind_of_mask(xfer, &mut b.bonuses.valid_kind_of)?;
        xfer_kind_of_mask(xfer, &mut b.bonuses.invalid_kind_of)?;

        let mut vision_id = b.vision_object_id.unwrap_or(0u32);
        xfer.xfer_object_id(&mut vision_id)
            .map_err(|e| e.to_string())?;
        if xfer.is_reading() {
            b.vision_object_id = if vision_id == 0 {
                None
            } else {
                Some(vision_id)
            };
        }

        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl Module for BattlePlanUpdateModule {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
            game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
        }

    fn on_object_created(&mut self) {
        // C++ BattlePlanUpdate::onObjectCreated (BattlePlanUpdate.cpp:196-240)
        // Live dispatch is Module::on_object_created, not BehaviorModuleInterface.
        let _ = BehaviorModuleInterface::on_object_created(&mut self.behavior);
    }

    fn on_delete(&mut self) {
        // C++ BattlePlanUpdate::onDelete (BattlePlanUpdate.cpp:164-191)
        // Object::onDestroy walks Module::on_delete; BattlePlanUpdate is not a Die module.
        self.behavior.on_delete();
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

    /// Sleepy-update subset (disabled-state mask + phase hint); see
    /// `Module::get_sleepy_update_interface` for why this set is narrower than
    /// the full update interface.
    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::registry::{OBJECT_REGISTRY, test_isolation_lock};
    use crate::player::{Player, player_list};
    use crate::team::Team;

    pub(super) fn make_module(
        object: Arc<RwLock<GameObject>>,
        special_power_template: Option<SpecialPowerTemplateId>,
    ) -> BattlePlanUpdateModule {
        let mut data = BattlePlanUpdateModuleData::default();
        data.special_power_template = special_power_template;
        let data = game_engine::common::thing::module::ModuleDataHandle::new(data);
        let behavior = BattlePlanUpdate::new_with_module_data(object, data.clone()).expect("BattlePlanUpdate");
        BattlePlanUpdateModule::new(behavior, &AsciiString::from("BattlePlanUpdate"), data)
    }

    #[test]
    fn module_on_object_created_sets_veteran_weapon_set_like_cpp() {
        // C++ BattlePlanUpdate::onObjectCreated (BattlePlanUpdate.cpp:232)
        // Live Object::invoke_on_object_created_after_install calls Module::on_object_created.
        let _lock = test_isolation_lock().lock().unwrap();
        OBJECT_REGISTRY.clear();
        let id: ObjectID = 0x00B0_7001;
        let object = Arc::new(RwLock::new(GameObject::new_test(id, 100.0)));
        OBJECT_REGISTRY.register_object(id, &object);

        let mut module = make_module(Arc::clone(&object), Some(1));
        assert!(
            !object
                .read()
                .unwrap()
                .test_weapon_set_flag(WeaponSetType::Veteran)
        );

        Module::on_object_created(&mut module);

        assert!(
            object
                .read()
                .unwrap()
                .test_weapon_set_flag(WeaponSetType::Veteran),
            "Strategy Center must select WEAPONSET_VETERAN on create"
        );

        OBJECT_REGISTRY.unregister_object(id);
        OBJECT_REGISTRY.clear();
    }

    #[test]
    fn module_on_delete_clears_army_battle_plan_like_cpp() {
        // C++ BattlePlanUpdate::onDelete (BattlePlanUpdate.cpp:186-189)
        // Cleanup is onDelete, not onDie. Object::onDestroy walks Module::on_delete.
        let _lock = test_isolation_lock().lock().unwrap();
        let _players = super::delete_tests::PlayerListRestore::new();
        OBJECT_REGISTRY.clear();
        let id: ObjectID = 0x00B0_7002;
        let object = Arc::new(RwLock::new(GameObject::new_test(id, 100.0)));
        OBJECT_REGISTRY.register_object(id, &object);

        let player = Arc::new(RwLock::new(Player::new(0)));
        let player_index = {
            let __player_list_arc = player_list();
        let mut list = __player_list_arc.write().unwrap();
            list.add_player(Arc::clone(&player));
            (list.get_player_count() - 1) as u32
        };

        let team = Arc::new(RwLock::new(Team::new("BattlePlanTest".into(), 0x00B0_7102)));
        team.write()
            .unwrap()
            .set_controlling_player_id(Some(player_index));
        object
            .write()
            .unwrap()
            .set_team(Some(team))
            .expect("set_team");

        let mut module = make_module(Arc::clone(&object), Some(1));
        module.behavior.plan_affecting_army = BattlePlanStatus::Bombardment;
        module.behavior.bonuses.bombardment = 1;

        player.write().unwrap().change_battle_plan(
            BattlePlanType::Bombard,
            1,
            &module.behavior.bonuses,
        );
        assert_eq!(
            player
                .read()
                .unwrap()
                .get_battle_plan_count(BattlePlanType::Bombard),
            1
        );

        Module::on_delete(&mut module);

        assert_eq!(
            player
                .read()
                .unwrap()
                .get_battle_plan_count(BattlePlanType::Bombard),
            0,
            "selling/destroying Strategy Center must invert army battle-plan bonuses"
        );

        OBJECT_REGISTRY.unregister_object(id);
        OBJECT_REGISTRY.clear();
    }

    struct DirectSchedule {
        frame: u32,
    }

    impl UpdateScheduleContext for DirectSchedule {
        fn frame(&self) -> u32 {
            self.frame
        }

        fn awaken(&mut self, _module: &UpdateModulePtr, _wake_frame: u32) {}

        fn unregister(&mut self, _module: &UpdateModulePtr) {}
    }

    #[test]
    fn special_power_active_means_non_idle_transition_like_cpp() {
        // C++ BattlePlanUpdate.h:119: isActive is `m_status != TRANSITIONSTATUS_IDLE`.
        let object = Arc::new(RwLock::new(GameObject::new_test(0x00B0_7301, 100.0)));
        let mut module = make_module(object, Some(1));
        assert!(!SpecialPowerUpdateInterface::is_active(&module.behavior));
        for status in [
            TransitionStatus::Unpacking,
            TransitionStatus::Active,
            TransitionStatus::Packing,
        ] {
            module.behavior.status = status;
            assert!(
                SpecialPowerUpdateInterface::is_active(&module.behavior),
                "{status:?} is an active non-IDLE transition in C++"
            );
            assert_eq!(
                module.behavior.get_active_battle_plan(),
                BattlePlanStatus::None,
                "getActiveBattlePlan separately remains NONE during transitions"
            );
        }
    }

    #[test]
    fn bombardment_without_ai_does_not_pack_like_cpp() {
        // C++ BattlePlanUpdate.cpp:346-363 nests every Bombardment pack decision
        // under `if (ai)`. Absence of AI leaves ACTIVE unchanged; it is not a
        // natural-turret success.
        let object = Arc::new(RwLock::new(GameObject::new_test(0x00B0_7302, 100.0)));
        OBJECT_REGISTRY.register_object(0x00B0_7302, &object);
        assert!(object.read().unwrap().get_ai().is_none());
        let mut module = make_module(object, Some(1));
        module.behavior.status = TransitionStatus::Active;
        module.behavior.current_plan = BattlePlanStatus::Bombardment;
        module.behavior.desired_plan = BattlePlanStatus::HoldTheLine;
        module.behavior.next_ready_frame = 0;
        let mut schedule = DirectSchedule { frame: 10 };

        let sleep = module.behavior.update_with_schedule(&mut schedule);

        assert_eq!(sleep, UpdateSleepTime::None);
        assert_eq!(module.behavior.status, TransitionStatus::Active);
        assert!(!module.behavior.centering_turret);
        OBJECT_REGISTRY.unregister_object(0x00B0_7302);
        OBJECT_REGISTRY.clear();
    }

    #[test]
    fn hold_the_line_scalar_one_fully_heals_on_apply_like_cpp() {
        // C++ BattlePlanUpdate.cpp:791 uses the scalar as a boolean, so 1.0 is
        // still applied. With FULLY_HEAL the unchanged max health nevertheless
        // restores current health; removal uses the distinct `!= 1.0f` gate.
        let object = Arc::new(RwLock::new(GameObject::new_test(0x00B0_7303, 100.0)));
        OBJECT_REGISTRY.register_object(0x00B0_7303, &object);
        {
            let body = object.read().unwrap().get_body_module().expect("test body");
            let mut body = body.lock().unwrap();
            body.set_health(40.0).unwrap();
            assert_eq!(body.get_health(), 40.0);
        }
        let mut data = BattlePlanUpdateModuleData::default();
        data.special_power_template = Some(1);
        data.strategy_center_hold_the_line_max_health_scalar = 1.0;
        data.strategy_center_hold_the_line_max_health_change_type = MaxHealthChangeType::FullyHeal;
        let data = game_engine::common::thing::module::ModuleDataHandle::new(data);
        let behavior = BattlePlanUpdate::new_with_module_data(object.clone(), data.clone()).unwrap();
        let module = BattlePlanUpdateModule::new(behavior, &AsciiString::from("BattlePlanUpdate"), data);

        module.behavior.apply_hold_the_line_bonuses();

        let body = object.read().unwrap().get_body_module().expect("test body");
        assert_eq!(
            body.lock().unwrap().get_health(),
            100.0,
            "scalar 1.0 + FULLY_HEAL must still execute the building health effect"
        );
        OBJECT_REGISTRY.unregister_object(0x00B0_7303);
        OBJECT_REGISTRY.clear();
    }
}

#[cfg(test)]
#[path = "battle_plan_delete_tests.rs"]
mod delete_tests;

#[cfg(test)]
#[path = "battle_plan_schedule_tests.rs"]
mod schedule_tests;
