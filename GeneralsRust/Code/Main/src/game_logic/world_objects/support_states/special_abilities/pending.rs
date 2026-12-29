//! An incoming order may cancel an active channel. Restoring a saved order
//! must preserve any channel already restored from the same snapshot.
use super::{GameLogic, ObjectId, PendingSpecialAbility};

impl GameLogic {
    pub fn queue_pending_special_ability(
        &mut self,
        object_id: ObjectId,
        ability: PendingSpecialAbility,
    ) {
        self.queue_pending_special_ability_with_effects(object_id, ability, &mut Default::default())
    }

    pub(crate) fn queue_pending_special_ability_with_effects(
        &mut self,
        object_id: ObjectId,
        ability: PendingSpecialAbility,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if Self::special_ability_exclusive_pending(ability) {
            self.abort_special_ability_on_new_order_with_effects(object_id, effects);
        }
        self.special_ops
            .tactical_powers
            .pending_special_abilities
            .insert(object_id, ability);
    }

    /// Live pending special-ability command (C++ SpecialAbilityUpdate target).
    pub fn pending_special_ability(&self, object_id: ObjectId) -> Option<PendingSpecialAbility> {
        self.special_ops
            .tactical_powers
            .pending_special_abilities
            .get(&object_id)
            .copied()
    }

    /// Load-time pending ability insert. Does not abort an already-restored leftover channel.
    pub fn restore_pending_special_ability(
        &mut self,
        object_id: ObjectId,
        ability: PendingSpecialAbility,
    ) {
        self.special_ops
            .tactical_powers
            .pending_special_abilities
            .insert(object_id, ability);
    }
}
