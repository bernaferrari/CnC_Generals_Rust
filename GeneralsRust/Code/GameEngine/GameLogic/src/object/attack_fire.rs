//! Object state read while AIAttackFireWeaponState holds the parent AI borrow.
//! Other commands and movement requests go to the executing AiStateRuntime.
use super::{CommandSourceType, Coord3D, ObjectID, WeaponSlotType};

pub(crate) struct AttackFireState {
    pub(crate) attack_ok: bool,
    pub(crate) turrets_linked: bool,
    has_primary: bool,
    has_secondary: bool,
    primary_enabled: bool,
    secondary_enabled: bool,
    pub(crate) current_victim: Option<ObjectID>,
    pub(crate) original_victim_pos: Option<Coord3D>,
    pub(crate) last_command_source: CommandSourceType,
    /// The parent machine observes this ID after releasing the fire callback's owner lock.
    pub(crate) pending_victim: Option<ObjectID>,
}

impl Default for AttackFireState {
    fn default() -> Self {
        Self {
            attack_ok: true,
            turrets_linked: false,
            has_primary: false,
            has_secondary: false,
            primary_enabled: false,
            secondary_enabled: false,
            current_victim: None,
            original_victim_pos: None,
            last_command_source: CommandSourceType::FromAi,
            pending_victim: None,
        }
    }
}

impl AttackFireState {
    /// AIStates.cpp: AIAttackFireWeaponState::update checks the slot before firing FX.
    pub(crate) fn allows_slot(&self, slot: WeaponSlotType) -> bool {
        if self.turrets_linked || (!self.has_primary && !self.has_secondary) {
            return true;
        }
        match slot {
            WeaponSlotType::Primary => self.has_primary && self.primary_enabled,
            WeaponSlotType::Secondary => self.has_secondary && self.secondary_enabled,
            WeaponSlotType::Tertiary => false,
        }
    }

    /// A shot can switch victims. A later continue-range search can still override this ID.
    #[cfg(test)]
    pub(crate) fn observe_shot_target(&mut self, target: Option<ObjectID>) {
        if let Some(victim) = self.current_victim
            && Some(victim) != target {
                self.pending_victim = Some(victim);
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{DefaultThingTemplate, ObjectStatusMaskType};
    use crate::object::Object;
    use std::sync::Arc;

    fn raw_object(id: ObjectID) -> Object {
        let template = DefaultThingTemplate::new("AttackOwner".into());
        Object::new_raw(Arc::new(template), id, ObjectStatusMaskType::NONE, None)
    }

    #[test]
    fn independent_turrets_require_a_present_and_enabled_slot() {
        use WeaponSlotType::{Primary, Secondary, Tertiary};
        let mut fire = AttackFireState::default();
        assert!(fire.attack_ok);
        assert!(fire.allows_slot(Primary));
        assert!(fire.allows_slot(Secondary));
        assert!(fire.allows_slot(Tertiary));

        fire.has_primary = true;
        fire.secondary_enabled = true;
        assert!(!fire.allows_slot(Primary));
        assert!(!fire.allows_slot(Secondary));
        assert!(!fire.allows_slot(Tertiary));
        fire.primary_enabled = true;
        fire.has_secondary = true;
        assert!(fire.allows_slot(Primary));
        assert!(fire.allows_slot(Secondary));
        assert!(!fire.allows_slot(Tertiary));
        fire.turrets_linked = true;
        assert!(fire.allows_slot(Tertiary));
    }

    #[test]
    fn shot_retarget_and_partition_reset_are_local_to_each_object() {
        let mut first = raw_object(1);
        let mut second = raw_object(2);
        first.attack_fire.current_victim = Some(3);
        first.attack_fire.observe_shot_target(Some(3));
        assert_eq!(first.attack_fire.pending_victim, None);
        first.attack_fire.observe_shot_target(Some(4));
        assert_eq!(first.attack_fire.pending_victim, Some(3));
        assert_eq!(second.attack_fire.pending_victim, None);
        first.attack_fire.observe_shot_target(Some(3));
        assert_eq!(first.attack_fire.pending_victim, Some(3));

        assert!(first.vision.sightings.look.is_invalid());
        first.vision.sightings.look.how_far = 50.0;
        first.vision.sightings.shroud.how_far = 20.0;
        second.vision.sightings.look.how_far = 100.0;
        first.vision.sightings.look.reset();
        assert!(first.vision.sightings.look.is_invalid());
        assert_eq!(first.vision.sightings.shroud.how_far, 20.0);
        assert_eq!(second.vision.sightings.look.how_far, 100.0);
    }
}
