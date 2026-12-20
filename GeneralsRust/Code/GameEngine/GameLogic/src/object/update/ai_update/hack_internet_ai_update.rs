//! HackInternetAIUpdate - AI update logic for internet hacking (cash generation).
//!
//! Ported from GameLogic/Object/Update/AIUpdate/HackInternetAIUpdate.cpp.

use crate::ai::states::AIStateMachineDriver;
use crate::ai::AiCommandParams;
use crate::common::CommandSourceType;
use crate::common::{
    Color, GameLogicRandomValueReal, Int, ObjectID, Real, UnsignedInt,
    VeterancyLevel,
};
use crate::helpers::{
    TheAudio, TheGameLogic, TheGameText, TheInGameUI, };
use crate::modules::ai_state_runtime::AiStateRuntime;
use crate::modules::{AIUpdateInterface, HackInternetAIUpdateInterface};
use crate::object::unit::UnitAiStateLoan;
use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType};

/// Wave 358: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HackInternetState {
    Idle,
    Unpacking { frames_remaining: UnsignedInt },
    Hacking { frames_remaining: UnsignedInt },
    Packing { frames_remaining: UnsignedInt },
}

pub use generals_sim::object::ai_subclass_data::HackInternetAIUpdateModuleData;

/// Module wrapper for HackInternetAIUpdate to align with module system expectations.
#[derive(Debug)]
pub struct HackInternetAIUpdateModule {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
}

impl HackInternetAIUpdateModule {
    pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
        Self {
            module_name_key,
            data,
        }
    }
}

impl Module for HackInternetAIUpdateModule {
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


/// HackInternet AI runtime logic.
#[derive(Debug, Clone)]
pub struct HackInternetAIUpdate {
    /// C++ TheAudio of the engine this Object was born into.
    audio: Option<crate::helpers::TheAudio>,
    data: ModuleDataHandle,
    owner_id: ObjectID,
    state: HackInternetState,
    pending_command: Option<AiCommandParams>,
}

impl HackInternetAIUpdate {
    /// Bind the engine this module's Object was assembled in.
    pub(crate) fn bind_audio(&mut self, audio: Option<crate::helpers::TheAudio>) {
        self.audio = audio;
    }

    fn data(&self) -> parking_lot::MappedRwLockReadGuard<'_, HackInternetAIUpdateModuleData> {
        game_engine::common::thing::module::ModuleDataGuard::map(self.data.read(), |data| {
            data.downcast_ref::<HackInternetAIUpdateModuleData>().expect("HackInternet data type")
        })
    }

    pub fn new(data: ModuleDataHandle, owner_id: ObjectID) -> Self {
        Self {
            audio: None,
            data,
            owner_id,
            state: HackInternetState::Idle,
            pending_command: None,
        }
    }

    pub fn has_pending_command(&self) -> bool {
        self.pending_command.is_some()
    }

    pub fn is_hacking_state(&self) -> bool {
        matches!(self.state, HackInternetState::Hacking { .. })
    }

    pub fn is_hacking_packing_or_unpacking_state(&self) -> bool {
        matches!(
            self.state,
            HackInternetState::Hacking { .. }
                | HackInternetState::Packing { .. }
                | HackInternetState::Unpacking { .. }
        )
    }

    pub fn handle_command_with_runtime(
        &mut self,
        params: &AiCommandParams,
        runtime: &mut UnitAiStateLoan<'_, '_>,
        _driver: &mut AIStateMachineDriver<'_>,
    ) -> bool {
        if matches!(
            self.state,
            HackInternetState::Hacking { .. } | HackInternetState::Packing { .. }
        ) {
            self.pending_command = Some(params.clone());
            if matches!(self.state, HackInternetState::Hacking { .. }) {
                runtime.set_last_command_source(CommandSourceType::FromAi);
                self.enter_packing();
            }
            return true;
        }
        false
    }

    pub fn handle_command(
        &mut self,
        params: &AiCommandParams,
        ai: &mut dyn AIUpdateInterface,
    ) -> bool {
        if matches!(
            self.state,
            HackInternetState::Hacking { .. } | HackInternetState::Packing { .. }
        ) {
            self.pending_command = Some(params.clone());
            if matches!(self.state, HackInternetState::Hacking { .. }) {
                ai.set_last_command_source(CommandSourceType::FromAi);
                self.enter_packing();
            }
            return true;
        }
        false
    }

    pub fn hack_internet(&mut self) {
        self.enter_unpacking();
    }

    pub fn update(
        &mut self,
        ai: &mut dyn AIUpdateInterface,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if matches!(self.state, HackInternetState::Idle) {
            if let Some(command) = self.pending_command.clone() {
                if ai.is_idle_unrestricted() {
                    self.pending_command = None;
                    let _ = ai.execute_command(&command);
                }
            }
        }

        match self.state {
            HackInternetState::Idle => {}
            HackInternetState::Unpacking { frames_remaining } => {
                self.update_unpacking(frames_remaining);
            }
            HackInternetState::Packing { frames_remaining } => {
                self.update_packing(frames_remaining);
            }
            HackInternetState::Hacking { frames_remaining } => {
                self.update_hacking(frames_remaining)?;
            }
        }

        Ok(())
    }

    fn enter_unpacking(&mut self) {
        // Wave 358: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return;
        };
        let Ok(mut owner_guard) = owner.write() else {
            return;
        };

        if let Err(err) = owner_guard.clear_model_condition_flags(
            crate::common::ModelConditionFlags::Packing
                | crate::common::ModelConditionFlags::FiringA
                | crate::common::ModelConditionFlags::Unpacking,
        ) {
            log::debug!(
                "HackInternetAIUpdate::enter_unpacking clear_model_condition_flags failed: {}",
                err
            );
        }
        owner_guard.set_model_condition_state(crate::common::ModelConditionFlags::Unpacking);

        if let Some(mut sound) = owner_guard.get_template().get_per_unit_sound("UnitUnpack") {
            sound.set_object_id(owner_guard.get_id());
            if let Some(audio) = self.audio.clone() {
                let _ = audio.add_audio_event(&sound);
            }
        }

        let variation = self.random_pack_unpack_variation();
        let frames = (self.data().unpack_time as Real * variation) as UnsignedInt;
        owner_guard.set_animation_loop_duration(frames);

        self.state = HackInternetState::Unpacking {
            frames_remaining: frames,
        };
    }

    fn enter_packing(&mut self) {
        // Wave 358: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return;
        };
        let Ok(mut owner_guard) = owner.write() else {
            return;
        };

        let clear = crate::common::ModelConditionFlags::FiringA;
        let set = crate::common::ModelConditionFlags::Packing;
        if let Err(err) = owner_guard.clear_and_set_model_condition_flags(clear, set) {
            log::debug!(
                "HackInternetAIUpdate::enter_packing clear_and_set_model_condition_flags failed: {}",
                err
            );
        }

        if let Some(mut sound) = owner_guard.get_template().get_per_unit_sound("UnitPack") {
            sound.set_object_id(owner_guard.get_id());
            if let Some(audio) = self.audio.clone() {
                let _ = audio.add_audio_event(&sound);
            }
        }

        let variation = self.random_pack_unpack_variation();
        let frames = (self.get_pack_time() as Real * variation) as UnsignedInt;
        owner_guard.set_animation_loop_duration(frames);

        self.state = HackInternetState::Packing {
            frames_remaining: frames,
        };
    }

    fn enter_hacking(&mut self) {
        // Wave 358: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return;
        };
        let Ok(mut owner_guard) = owner.write() else {
            return;
        };

        let clear = crate::common::ModelConditionFlags::Unpacking;
        let set = crate::common::ModelConditionFlags::FiringA;
        if let Err(err) = owner_guard.clear_and_set_model_condition_flags(clear, set) {
            log::debug!(
                "HackInternetAIUpdate::enter_hacking clear_and_set_model_condition_flags failed: {}",
                err
            );
        }

        self.state = HackInternetState::Hacking {
            frames_remaining: self.get_cash_update_delay(),
        };
    }

    fn update_unpacking(&mut self, frames_remaining: UnsignedInt) {
        // Wave 358: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return;
        };
        let Ok(mut owner_guard) = owner.write() else {
            return;
        };

        owner_guard.set_model_condition_state(crate::common::ModelConditionFlags::Unpacking);

        if frames_remaining > 0 {
            self.state = HackInternetState::Unpacking {
                frames_remaining: frames_remaining.saturating_sub(1),
            };
        } else {
            owner_guard.clear_model_condition_state(crate::common::ModelConditionFlags::Unpacking);
            self.enter_hacking();
        }
    }

    fn update_packing(&mut self, frames_remaining: UnsignedInt) {
        // Wave 358: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        if frames_remaining > 0 {
            self.state = HackInternetState::Packing {
                frames_remaining: frames_remaining.saturating_sub(1),
            };
        } else {
            let _ = crate::object::registry::OBJECT_REGISTRY.with_object_mut(
                self.owner_id,
                |owner_guard| {
                    owner_guard
                        .clear_model_condition_state(crate::common::ModelConditionFlags::Packing);
                },
            );
            self.state = HackInternetState::Idle;
        }
    }

    fn update_hacking(
        &mut self,
        frames_remaining: UnsignedInt,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 358: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return Ok(());
        };
        let Ok(owner_guard) = owner.read() else {
            return Ok(());
        };

        if owner_guard.is_disabled_by_type(crate::common::DisabledType::DisabledHacked) {
            return Ok(());
        }

        if frames_remaining > 0 {
            self.state = HackInternetState::Hacking {
                frames_remaining: frames_remaining.saturating_sub(1),
            };
            return Ok(());
        }

        drop(owner_guard);
        self.do_cash_update()?;
        self.state = HackInternetState::Hacking {
            frames_remaining: self.get_cash_update_delay(),
        };
        Ok(())
    }

    fn do_cash_update(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 358: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return Ok(());
        };
        let Ok(owner_guard) = owner.read() else {
            return Ok(());
        };

        let Some(player) = owner_guard.get_controlling_player() else {
            return Ok(());
        };
        let mut player_guard = player.write().map_err(|_| "player lock poisoned")?;

        let amount = self.cash_amount_for_level(owner_guard.get_veterancy_level());
        player_guard.get_money_mut().add_money(amount as Int);
        player_guard
            .get_score_keeper_mut()
            .add_money_earned(amount as u32);

        // C++ HackInternetAIUpdate.cpp:515 calls
        // `xp->addExperiencePoints(ai->getXpPerCashUpdate())` with the
        // ExperienceTracker.h:32 default `canScaleForBonus = TRUE`, and the C++
        // tracker fires Object::onVeterancyLevelChanged itself on promotion
        // (ExperienceTracker.cpp:158-164).
        drop(owner_guard);
        let mut owner_guard = match owner.write() {
            Ok(guard) => guard,
            Err(_) => return Ok(()),
        };
        owner_guard
            .add_experience_points_with_side_effects(self.data().xp_per_cash_update as i32, true);

        let mut display_money = true;
        if owner_guard.test_status(crate::common::ObjectStatusTypes::Stealthed) {
            if !owner_guard.is_locally_controlled()
                && !owner_guard.test_status(crate::common::ObjectStatusTypes::Detected)
            {
                display_money = false;
            }
        }

        if let Some(container_id) = owner_guard.get_contained_by() {
            let _ = crate::object::registry::OBJECT_REGISTRY.with_object(
                container_id,
                |container_guard| {
                    if container_guard.test_status(crate::common::ObjectStatusTypes::Stealthed) {
                        if !container_guard.is_locally_controlled()
                            && !container_guard
                                .test_status(crate::common::ObjectStatusTypes::Detected)
                        {
                            display_money = false;
                        }
                    }
                },
            );
        }

        if display_money {
            let caption = format_add_cash(&owner_guard, amount as Int);
            let mut pos = *owner_guard.get_position();
            pos.z += 20.0;

            if let Some(container_id) = owner_guard.get_contained_by() {
                let _ = crate::object::registry::OBJECT_REGISTRY.with_object(
                    container_id,
                    |container_guard| {
                        let geom = container_guard.get_geometry_info();
                        let width = geom.get_major_radius() * 0.3;
                        let depth = geom.get_minor_radius() * 0.3;
                        pos.x += crate::system::engine_stores::active_services().client_random_value_real(-width, width);
                        pos.y += crate::system::engine_stores::active_services().client_random_value_real(-depth, depth);
                    },
                );
            }

            TheInGameUI::add_floating_text_for(&owner_guard, &caption, &pos, Color::new(0, 255, 0, 255));
        }

        if let Some(mut sound) = owner_guard
            .get_template()
            .get_per_unit_sound("UnitCashPing")
        {
            sound.set_object_id(owner_guard.get_id());
            if let Some(audio) = self.audio.clone() {
                let _ = audio.add_audio_event(&sound);
            }
        }

        Ok(())
    }

    fn get_pack_time(&self) -> UnsignedInt {
        // Wave 358: empty dual-world → base pack time.
        if dual_world_registry_unavailable() {
            return self.data().pack_time;
        }

        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return self.data().pack_time;
        };
        let Ok(owner_guard) = owner.read() else {
            return self.data().pack_time;
        };
        if owner_guard.get_contained_by().is_some() {
            return 0;
        }
        self.data().pack_time
    }

    fn get_cash_update_delay(&self) -> UnsignedInt {
        // Wave 358: empty dual-world → base cash delay.
        if dual_world_registry_unavailable() {
            return self.data().cash_update_delay;
        }

        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return self.data().cash_update_delay;
        };
        let Ok(owner_guard) = owner.read() else {
            return self.data().cash_update_delay;
        };
        if owner_guard.get_contained_by().is_some() {
            return self.data().cash_update_delay_fast;
        }
        self.data().cash_update_delay
    }

    fn cash_amount_for_level(&self, level: VeterancyLevel) -> UnsignedInt {
        let mut amount = match level {
            VeterancyLevel::Heroic => self.data().heroic_cash_amount,
            VeterancyLevel::Elite => self.data().elite_cash_amount,
            VeterancyLevel::Veteran => self.data().veteran_cash_amount,
            VeterancyLevel::Regular => self.data().regular_cash_amount,
        };

        if amount == 0 {
            if level == VeterancyLevel::Heroic {
                amount = self.data().elite_cash_amount;
            }
            if amount == 0 && level >= VeterancyLevel::Elite {
                amount = self.data().veteran_cash_amount;
            }
            if amount == 0 && level >= VeterancyLevel::Veteran {
                amount = self.data().regular_cash_amount;
            }
            if amount == 0 {
                amount = 1;
            }
        }

        amount
    }

    fn random_pack_unpack_variation(&self) -> Real {
        let factor = self.data().pack_unpack_variation_factor;
        if factor <= 0.0 {
            return 1.0;
        }
        GameLogicRandomValueReal(1.0 - factor, 1.0 + factor)
    }
}

fn format_add_cash(object: &crate::object::Object, amount: Int) -> String {
    let template = TheGameText::fetch_for(object, "GUI:AddCash");
    if template.contains("%d") || template.contains("%i") {
        template
            .replace("%d", &amount.to_string())
            .replace("%i", &amount.to_string())
    } else if template.contains("%f") {
        template.replace("%f", &format!("{:.0}", amount))
    } else {
        format!("+${}", amount)
    }
}

impl HackInternetAIUpdateInterface for HackInternetAIUpdate {
    fn is_hacking(&self) -> bool {
        self.is_hacking_state()
    }

    fn is_hacking_packing_or_unpacking(&self) -> bool {
        self.is_hacking_packing_or_unpacking_state()
    }
}
