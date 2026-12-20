//! Stubbed TurretAI targeting methods (signatures preserved for callers).
use super::*;

impl TurretAI {
    pub fn get_current_target_id(&self) -> Option<ObjectID> {
        None
    }

    pub fn get_current_target(&self) -> Option<SharedObjectHandle> {
        None
    }

    pub fn set_current_target(&mut self, _target: Option<ObjectID>) {}

    pub fn set_current_target_from_idle_mood(&mut self, _target: Option<ObjectID>) {}

    pub fn assign_idle_mood_target(&mut self, _target: Option<ObjectID>) {}

    pub fn set_weapon_slot(&mut self, _slot: WeaponSlotType) {}

    pub fn friend_get_which_turret(&self) -> TurretType {
        TurretType::Invalid
    }

    pub fn set_current_target_with_force(
        &mut self,
        _target: Option<ObjectID>,
        _force_attacking: bool,
    ) {
    }

    pub fn set_target_position(&mut self, _pos: Option<Coord3D>) {}

    pub fn set_turret_target_position(&mut self, _pos: Option<Coord3D>) {}

    pub fn get_target_kind(&self) -> TurretTargetKind {
        TurretTargetKind::None
    }

    pub(super) fn sync_goal_object(&mut self) {}

    pub fn note_transferred_victim(&mut self, _victim: ObjectID) {}

    pub(super) fn remove_self_as_targeter(&self) {}

    pub fn friend_get_turret_target(
        &mut self,
        _clear_dead: bool,
    ) -> (TurretTargetKind, Option<ObjectID>, Coord3D) {
        (TurretTargetKind::None, None, Coord3D::new(0.0, 0.0, 0.0))
    }
}
