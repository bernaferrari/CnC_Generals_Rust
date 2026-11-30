//! Host adapter binding legacy GameLogic objects to the sim-owned
//! `WeaponSet::chooseBestWeaponForTarget` decision chain.

use super::weapon_set_able::{get_victim_anti_mask, get_victim_anti_mask_for_object};
use super::{WeaponChoiceCriteria, WeaponSet, WeaponSlotType, WeaponStatus};
use crate::common::{CommandSourceType, ObjectID};
use crate::object::Object;
use generals_sim::weapon::{
    WeaponSelectionDecision, WeaponSelectionHost, WeaponSelectionQuery,
    WeaponSelectionVictimFacts, WeaponSlotSelectionFacts, command_source_mask_allows_weapon,
    evaluate_weapon_selection,
};

impl WeaponSet {
    /// Select against Objects the caller already owns. The result is separate
    /// from mutation so an Object can release its immutable WeaponSet borrow
    /// before applying the selected slot.
    pub(crate) fn select_weapon_for_objects(
        &self,
        source: &Object,
        target: &Object,
        criteria: WeaponChoiceCriteria,
        command_source: CommandSourceType,
        ai: Option<&dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<(WeaponSlotType, bool), String> {
        self.select_weapon_inner(
            source.get_id(),
            target.get_id(),
            criteria,
            command_source,
            Some((source, target)),
            ai,
        )
    }

    /// Apply the sim decision after the caller's immutable borrow ends.
    pub(crate) fn apply_weapon_selection(&mut self, selection: (WeaponSlotType, bool)) -> bool {
        self.current_weapon = selection.0;
        selection.1
    }

    /// hq-2qedt.80: mutable-owner half of C++ chooseBestWeaponForTarget's
    /// `Weapon::getStatus` calls. Observes exactly the slots C++ reaches
    /// (not locked; passes the auto-choose mask) so the `mutable m_status`
    /// write lands on the owner, letting the selector itself stay a pure peek.
    pub(crate) fn observe_selection_statuses_at(
        &mut self,
        current_frame: u32,
        command_source: CommandSourceType,
    ) {
        if self.is_current_weapon_locked() {
            return;
        }
        for slot in [
            WeaponSlotType::Tertiary,
            WeaponSlotType::Secondary,
            WeaponSlotType::Primary,
        ] {
            if !self.slot_passes_auto_choose(slot, command_source) {
                continue;
            }
            if let Some(weapon) = self.get_weapon_in_slot_mut(slot) {
                weapon.observe_status_at(current_frame);
            }
        }
    }

    /// Pure status read for the `&self` selector.
    pub(crate) fn peek_selection_status_at(
        &self,
        slot: WeaponSlotType,
        current_frame: u32,
    ) -> Option<WeaponStatus> {
        self.get_weapon_in_slot(slot)
            .map(|weapon| weapon.peek_status_at(current_frame))
    }

    fn slot_passes_auto_choose(
        &self,
        slot: WeaponSlotType,
        command_source: CommandSourceType,
    ) -> bool {
        match &self.current_weapon_template_set {
            Some(template_set) => command_source_mask_allows_weapon(
                template_set.get_auto_choose_mask(slot),
                command_source as u32,
            ),
            None => true,
        }
    }

    fn selection_slot_facts(&self) -> [Option<WeaponSlotSelectionFacts>; 3] {
        std::array::from_fn(|index| {
            let slot = match index {
                0 => WeaponSlotType::Primary,
                1 => WeaponSlotType::Secondary,
                _ => WeaponSlotType::Tertiary,
            };
            let weapon = self.get_weapon_in_slot(slot)?;
            let template_set = self.current_weapon_template_set.as_ref();
            Some(WeaponSlotSelectionFacts {
                command_source_mask: template_set
                    .map(|set| set.get_auto_choose_mask(slot))
                    .unwrap_or(u32::MAX),
                anti_mask: weapon.get_template().anti_mask.bits(),
                damage_type: weapon.get_damage_type(),
                auto_reloads_clip: weapon.get_template().get_auto_reloads_clip(),
                preferred_against_mask: template_set
                    .map(|set| set.get_preferred_against_mask(slot).bits())
                    .unwrap_or(0),
            })
        })
    }

    pub(super) fn select_weapon_inner(
        &self,
        source_obj: ObjectID,
        target_obj: ObjectID,
        criteria: WeaponChoiceCriteria,
        command_source: CommandSourceType,
        objects: Option<(&Object, &Object)>,
        ai: Option<&dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<(WeaponSlotType, bool), String> {
        let victim = if target_obj != 0 || objects.is_some() {
            let anti_mask = objects
                .map(|(_, target)| get_victim_anti_mask_for_object(target))
                .unwrap_or_else(|| get_victim_anti_mask(target_obj));
            let kind_of_mask = objects
                .map(|(_, target)| target.get_kind_of())
                .or_else(|| {
                    crate::object::registry::OBJECT_REGISTRY
                        .with_object(target_obj, |target| target.get_kind_of())
                })
                .unwrap_or(0);
            Some(WeaponSelectionVictimFacts {
                anti_mask,
                kind_of_mask,
            })
        } else {
            None
        };

        let world = ai.and_then(|ai| ai.world());
        let frame = world.map_or_else(crate::helpers::TheGameLogic::get_frame, |w| w.frame());
        let query = WeaponSelectionQuery {
            criteria,
            command_source,
            current_weapon_locked: self.is_current_weapon_locked(),
            victim,
            slots: self.selection_slot_facts(),
        };
        let mut host = LegacySelectionHost {
            weapon_set: self,
            source_obj,
            target_obj,
            objects,
            ai,
            world,
            frame,
            error: None,
        };
        let decision = evaluate_weapon_selection(query, &mut host);
        if let Some(error) = host.error {
            return Err(error);
        }
        Ok(match decision {
            WeaponSelectionDecision::LockedCurrentWeapon => (self.current_weapon, true),
            WeaponSelectionDecision::ResetPrimaryForGround => (WeaponSlotType::Primary, true),
            WeaponSelectionDecision::Victim {
                slot_to_commit,
                found,
            } => (slot_to_commit, found),
        })
    }
}

struct LegacySelectionHost<'a> {
    weapon_set: &'a WeaponSet,
    source_obj: ObjectID,
    target_obj: ObjectID,
    objects: Option<(&'a Object, &'a Object)>,
    ai: Option<&'a dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    world: Option<&'a dyn crate::modules::ai_world::AiWorld>,
    frame: u32,
    error: Option<String>,
}

impl LegacySelectionHost<'_> {
    fn weapon(&self, slot: WeaponSlotType) -> Option<&super::Weapon> {
        self.weapon_set.get_weapon_in_slot(slot)
    }

    fn remember_error(&mut self, error: String) {
        if self.error.is_none() {
            self.error = Some(error);
        }
    }
}

impl WeaponSelectionHost for LegacySelectionHost<'_> {
    fn weapon_status(&mut self, slot: WeaponSlotType) -> WeaponStatus {
        self.weapon(slot)
            .map(|weapon| weapon.peek_status_at(self.frame))
            .unwrap_or(WeaponStatus::OutOfAmmo)
    }

    fn slot_within_target_pitch(&mut self, slot: WeaponSlotType) -> bool {
        self.weapon(slot).is_some_and(|weapon| {
            self.objects.map_or_else(
                || weapon.is_within_target_pitch(self.source_obj, self.target_obj),
                |(source, target)| weapon.is_within_target_pitch_for_objects(source, target),
            )
        })
    }

    fn estimate_slot_damage(&mut self, slot: WeaponSlotType) -> f32 {
        let Some(weapon) = self.weapon(slot) else {
            return 0.0;
        };
        if let Some(world) = self.world {
            let Some((source, target)) = self.objects else {
                self.remember_error(
                    "supplied weapon selection requires borrowed objects".to_string(),
                );
                return 0.0;
            };
            match world.weapon_bonus(source, weapon) {
                Ok(bonus) => weapon.estimate_weapon_damage_for_objects_with_bonus(
                    source,
                    target,
                    &bonus,
                    weapon.peek_status_at(self.frame),
                ),
                Err(error) => {
                    self.remember_error(error);
                    0.0
                }
            }
        } else {
            self.objects.map_or_else(
                || weapon.estimate_weapon_damage(self.source_obj, Some(self.target_obj), None),
                |(source, target)| weapon.estimate_weapon_damage_for_objects(source, target),
            )
        }
    }

    fn slot_attack_range(&mut self, slot: WeaponSlotType) -> f32 {
        let Some(weapon) = self.weapon(slot) else {
            return 0.0;
        };
        if let Some(world) = self.world {
            let Some((source, _)) = self.objects else {
                self.remember_error(
                    "supplied weapon selection requires borrowed objects".to_string(),
                );
                return 0.0;
            };
            match world.weapon_bonus(source, weapon) {
                Ok(bonus) => weapon.get_template().get_attack_range(&bonus),
                Err(error) => {
                    self.remember_error(error);
                    0.0
                }
            }
        } else {
            self.objects.map_or_else(
                || weapon.get_attack_range(self.source_obj),
                |(source, _)| weapon.get_attack_range_for_object(source),
            )
        }
    }

    fn weapon_slot_turret_aiming_at_target(&mut self, slot: WeaponSlotType) -> bool {
        if self.objects.is_some() {
            self.ai.is_some_and(|ai| {
                ai.is_weapon_slot_on_turret_and_aiming_at_target(slot, self.target_obj)
            })
        } else {
            crate::object::registry::OBJECT_REGISTRY
                .with_object(self.source_obj, |source| {
                    source.get_ai().is_some_and(|ai| {
                        ai.lock().ok().is_some_and(|ai| {
                            ai.is_weapon_slot_on_turret_and_aiming_at_target(slot, self.target_obj)
                        })
                    })
                })
                .unwrap_or(false)
        }
    }
}
