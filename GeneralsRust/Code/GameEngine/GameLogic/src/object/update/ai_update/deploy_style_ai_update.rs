//! DeployStyleAIUpdate - AI update logic for deploy/pack units.
//!
//! Ported from GameLogic/Object/Update/AIUpdate/DeployStyleAIUpdate.cpp.

use std::sync::Arc;

use crate::ai::states::AIStateType;
use crate::common::{
    Bool, MODELCONDITION_DEPLOYED, MODELCONDITION_MOVING, MODELCONDITION_PACKING,
    MODELCONDITION_UNPACKING, ObjectID, ObjectStatusMaskType, ObjectStatusTypes, UnsignedInt,
};
use crate::helpers::{TheAudio, TheGameLogic};
use crate::modules::AIUpdateInterface;
use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeployStateType {
    ReadyToMove,
    Deploy,
    ReadyToAttack,
    Undeploy,
    AligningTurrets,
}

pub use generals_sim::object::ai_subclass_data::DeployStyleAIUpdateModuleData;

/// Module wrapper for DeployStyleAIUpdate to align with module system expectations.
#[derive(Debug)]
pub struct DeployStyleAIUpdateModule {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
}

impl DeployStyleAIUpdateModule {
    pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
        Self {
            module_name_key,
            data,
        }
    }
}

impl Module for DeployStyleAIUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}


/// Deploy style AI update logic.
#[derive(Debug, Clone)]
pub struct DeployStyleAIUpdate {
    /// C++ TheAudio of the engine this Object was born into.
    audio: Option<crate::helpers::TheAudio>,
    data: ModuleDataHandle,
    owner_id: ObjectID,
    state: DeployStateType,
    frame_to_wait_for_deploy: UnsignedInt,
}

impl DeployStyleAIUpdate {
    /// Bind the engine this module's Object was assembled in.
    pub(crate) fn bind_audio(&mut self, audio: Option<crate::helpers::TheAudio>) {
        self.audio = audio;
    }

    pub fn new(data: ModuleDataHandle, owner_id: ObjectID) -> Self {
        Self {
            audio: None,
            data,
            owner_id,
            state: DeployStateType::ReadyToMove,
            frame_to_wait_for_deploy: 0,
        }
    }

    fn data(&self) -> parking_lot::MappedRwLockReadGuard<'_, DeployStyleAIUpdateModuleData> {
        game_engine::common::thing::module::ModuleDataGuard::map(self.data.read(), |data| {
            data.downcast_ref::<DeployStyleAIUpdateModuleData>().expect("DeployStyle data type")
        })
    }

    pub fn update(
        &mut self,
        ai: &mut dyn AIUpdateInterface,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return Ok(());
        };
        let Ok(owner_guard) = owner.read() else {
            return Ok(());
        };

        let weapon = owner_guard.get_current_weapon().map(|(weapon, _)| weapon);
        let now = TheGameLogic::get_frame();

        let is_trying_to_move = ai.is_waiting_for_path() || ai.get_path().is_some();
        let is_trying_to_attack = ai.is_in_attack_state();
        let is_in_guard_idle_state = ai.is_in_guard_idle_state();

        let mut is_in_range = false;
        if is_trying_to_attack {
            if let Some(weapon) = weapon {
                let _source_pos = owner_guard.get_position();

                if let Some(victim_id) = ai
                    .get_current_victim()
                    .filter(|id| *id != crate::common::INVALID_ID)
                {
                    if TheGameLogic::find_object_by_id(victim_id).is_some() {
                        is_in_range = weapon.is_within_attack_range(
                            owner_guard.get_id(),
                            Some(victim_id),
                            None,
                        );
                    }
                } else if let Some(pos) = ai.get_current_victim_pos() {
                    is_in_range =
                        weapon.is_within_attack_range(owner_guard.get_id(), None, Some(&pos));
                }
            }
        }
        drop(owner_guard);

        if self.frame_to_wait_for_deploy != 0 && now >= self.frame_to_wait_for_deploy {
            match self.state {
                DeployStateType::Deploy => {
                    self.set_my_state(ai, DeployStateType::ReadyToAttack, false)
                }
                DeployStateType::Undeploy => {
                    self.set_my_state(ai, DeployStateType::ReadyToMove, false)
                }
                _ => {}
            }
        }

        if is_in_range || is_in_guard_idle_state {
            match self.state {
                DeployStateType::ReadyToMove => {
                    self.set_my_state(ai, DeployStateType::Deploy, false);
                }
                DeployStateType::ReadyToAttack => {}
                DeployStateType::Deploy => {}
                DeployStateType::Undeploy => {
                    if self.frame_to_wait_for_deploy != 0 {
                        self.set_my_state(ai, DeployStateType::Deploy, true);
                    }
                }
                DeployStateType::AligningTurrets => {
                    self.set_my_state(ai, DeployStateType::ReadyToAttack, false);
                }
            }
        } else if is_trying_to_move {
            match self.state {
                DeployStateType::ReadyToMove => {}
                DeployStateType::ReadyToAttack => {
                    let turret = ai.get_which_turret_for_cur_weapon();
                    if turret != crate::common::TurretType::Invalid
                        && self.data().turrets_must_center_before_packing
                    {
                        self.set_my_state(ai, DeployStateType::AligningTurrets, false);
                    } else {
                        self.set_my_state(ai, DeployStateType::Undeploy, false);
                    }
                }
                DeployStateType::Deploy => {
                    if self.frame_to_wait_for_deploy != 0 {
                        self.set_my_state(ai, DeployStateType::Undeploy, true);
                    }
                }
                DeployStateType::Undeploy => {}
                DeployStateType::AligningTurrets => {
                    let turret = ai.get_which_turret_for_cur_weapon();
                    if turret != crate::common::TurretType::Invalid
                        && ai.is_turret_in_natural_position(turret)
                    {
                        self.set_my_state(ai, DeployStateType::Undeploy, false);
                    }
                }
            }
        }

        if let Ok(mut owner_guard) = owner.write() {
            match self.state {
                DeployStateType::ReadyToMove => {
                    if is_trying_to_move {
                        owner_guard.set_model_condition_state(MODELCONDITION_MOVING);
                    }
                }
                DeployStateType::ReadyToAttack => {}
                DeployStateType::Deploy => {
                    if self.data().manual_deploy_animations {
                        let total_frames = self.get_pack_time();
                        let frames_left = self.frame_to_wait_for_deploy.saturating_sub(now);
                        owner_guard.set_animation_frame((total_frames - frames_left) as i32);
                    }
                }
                DeployStateType::Undeploy => {
                    if self.data().manual_deploy_animations {
                        let frames_left = self.frame_to_wait_for_deploy.saturating_sub(now);
                        owner_guard.set_animation_frame(frames_left as i32);
                    }
                }
                DeployStateType::AligningTurrets => {}
            }
        }

        if matches!(
            self.state,
            DeployStateType::Deploy | DeployStateType::Undeploy | DeployStateType::AligningTurrets
        ) {
            ai.set_temporary_state(AIStateType::Busy, 0);
            ai.set_locomotor_goal_none();
        }

        Ok(())
    }

    fn get_unpack_time(&self) -> UnsignedInt {
        self.data().unpack_time
    }

    fn get_pack_time(&self) -> UnsignedInt {
        self.data().pack_time
    }

    fn set_my_state(
        &mut self,
        ai: &mut dyn AIUpdateInterface,
        state: DeployStateType,
        reverse_deploy: Bool,
    ) {
        self.state = state;
        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return;
        };
        let Ok(mut owner_guard) = owner.write() else {
            return;
        };
        let now = TheGameLogic::get_frame();
        let mut turret_action: Option<(crate::common::TurretType, bool, bool)> = None;

        match state {
            DeployStateType::Deploy => {
                let clear = MODELCONDITION_PACKING;
                let set = MODELCONDITION_UNPACKING;
                let _ = owner_guard.clear_and_set_model_condition_flags(clear, set);

                if reverse_deploy {
                    let total_frames = self.get_unpack_time();
                    let frames_left = self.frame_to_wait_for_deploy.saturating_sub(now);
                    self.frame_to_wait_for_deploy = now + total_frames.saturating_sub(frames_left);
                    if self.data().manual_deploy_animations {
                        owner_guard.set_animation_frame((total_frames - frames_left) as i32);
                    }
                } else {
                    self.frame_to_wait_for_deploy = self.get_unpack_time() + now;
                }

                if let Some(mut sound) = owner_guard.get_template().get_per_unit_sound("Deploy") {
                    sound.set_object_id(owner_guard.get_id());
                    if let Some(audio) = self.audio.clone() {
                        let _ = audio.add_audio_event(&sound);
                    }
                }
            }
            DeployStateType::Undeploy => {
                owner_guard.clear_status(ObjectStatusMaskType::DEPLOYED);
                let clear = MODELCONDITION_UNPACKING | MODELCONDITION_DEPLOYED;
                let set = MODELCONDITION_PACKING;
                let _ = owner_guard.clear_and_set_model_condition_flags(clear, set);

                if reverse_deploy {
                    let total_frames = self.get_unpack_time();
                    let frames_left = self.frame_to_wait_for_deploy.saturating_sub(now);
                    self.frame_to_wait_for_deploy = now + total_frames.saturating_sub(frames_left);
                    if self.data().manual_deploy_animations {
                        owner_guard.set_animation_frame(frames_left as i32);
                    }
                } else {
                    self.frame_to_wait_for_deploy = self.get_pack_time() + now;
                }

                if self.data().turrets_function_only_when_deployed {
                    let turret = ai.get_which_turret_for_cur_weapon();
                    if turret != crate::common::TurretType::Invalid {
                        turret_action = Some((turret, false, false));
                    }
                }

                if let Some(mut sound) = owner_guard.get_template().get_per_unit_sound("Undeploy") {
                    sound.set_object_id(owner_guard.get_id());
                    if let Some(audio) = self.audio.clone() {
                        let _ = audio.add_audio_event(&sound);
                    }
                }
            }
            DeployStateType::ReadyToMove => {
                self.frame_to_wait_for_deploy = 0;
                if let Err(err) = owner_guard.clear_model_condition_flags(MODELCONDITION_PACKING) {
                    log::warn!(
                        "DeployStyleAIUpdate: failed clearing PACKING model condition for object {}: {}",
                        owner_guard.get_id(),
                        err
                    );
                }
            }
            DeployStateType::ReadyToAttack => {
                owner_guard.set_status(ObjectStatusMaskType::DEPLOYED, true);
                self.frame_to_wait_for_deploy = 0;
                let clear = MODELCONDITION_UNPACKING;
                let set = MODELCONDITION_DEPLOYED;
                let _ = owner_guard.clear_and_set_model_condition_flags(clear, set);

                if self.data().turrets_function_only_when_deployed {
                    let turret = ai.get_which_turret_for_cur_weapon();
                    if turret != crate::common::TurretType::Invalid {
                        turret_action = Some((turret, true, false));
                    }
                }
            }
            DeployStateType::AligningTurrets => {
                self.frame_to_wait_for_deploy = 0;
                let turret = ai.get_which_turret_for_cur_weapon();
                if turret != crate::common::TurretType::Invalid {
                    turret_action = Some((turret, true, true));
                }
            }
        }

        drop(owner_guard);
        if let Some((turret, enable, recenter)) = turret_action {
            if recenter {
                ai.recenter_turret(turret);
            } else {
                ai.set_turret_enabled(turret, enable);
            }
        }
    }
}

