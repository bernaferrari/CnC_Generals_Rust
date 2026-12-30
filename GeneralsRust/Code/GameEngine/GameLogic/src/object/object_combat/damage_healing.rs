//! Health mutations use the body installed on this exact object.

use super::*;
use crate::object::body::{BodyDamageContext, BodyError, BodyResult};

impl Object {
    pub fn apply_structure_rubble_pose(&mut self) {}

    fn damage_frame(&self) -> u32 {
        self.owning_world_services()
            .map_or(0, |world| world.logic_frame())
    }

    fn mutate_body(
        &mut self,
        apply: impl FnOnce(&Self, &mut dyn BodyModuleInterface) -> BodyResult<()>,
    ) -> Result<(), ObjectError> {
        let dead = {
            let body = self
                .installed
                .body
                .as_ref()
                .ok_or(ObjectError::NoBodyModule)?;
            let mut body = body.try_lock().map_err(|err| match err {
                std::sync::TryLockError::Poisoned(_) => ObjectError::LockPoisoned,
                std::sync::TryLockError::WouldBlock => ObjectError::InvalidState,
            })?;
            let before = body.get_health();
            apply(self, &mut *body).map_err(|error| match error {
                BodyError::InvalidDamage(amount) => ObjectError::InvalidDamage(amount),
                other => ObjectError::BodyModuleError(other.to_string()),
            })?;
            let after = body.get_health();
            (before != after).then_some(after <= 0.0)
        };
        if let Some(dead) = dead {
            // World-owned death callbacks must run after the shot releases
            // its source and target. Report the crossing in DamageInfo.
            self.flags
                .set_private(ObjectPrivateStatusBits::EffectivelyDead, dead);
        }
        Ok(())
    }

    pub fn attempt_damage(
        &mut self,
        damage: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.attempt_damage_at(damage, self.damage_frame())?;
        Ok(())
    }

    pub(crate) fn attempt_damage_at(
        &mut self,
        damage: &mut DamageInfo,
        frame: u32,
    ) -> Result<(), ObjectError> {
        damage.sync_from_input();
        damage.output = Default::default();
        damage.output.no_effect = true;
        if self.is_effectively_dead() || self.is_destroyed() {
            return Ok(());
        }
        self.mutate_body(|recipient, body| {
            body.attempt_damage_with_context(
                damage,
                &BodyDamageContext {
                    recipient,
                    attacker: None,
                    frame,
                },
            )
        })
    }

    pub(crate) fn set_body_max_health_with_owner(
        &mut self,
        max_health: f32,
        change_type: MaxHealthChangeType,
    ) -> bool {
        self.mutate_body(|_, body| body.set_max_health(max_health, change_type))
            .is_ok()
    }

    pub(crate) fn set_body_initial_health_with_owner(&mut self, initial_health: i32) -> bool {
        self.mutate_body(|_, body| body.set_initial_health(initial_health))
            .is_ok()
    }

    pub fn attempt_healing(
        &mut self,
        amount: Real,
        source: Option<&Object>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let mut packet = DamageInfo::with_simple(
            amount,
            source.map_or(INVALID_ID, Object::get_id),
            DamageType::Healing,
            DeathType::None,
        );
        packet.input.source_template = source.map(|object| object.get_template().clone());
        self.attempt_damage(&mut packet)
    }

    pub fn attempt_healing_from_sole_benefactor(
        &mut self,
        _amount: Real,
        _source: Option<&Object>,
        _duration: UnsignedInt,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(false)
    }

    pub fn get_sole_healing_benefactor(&self) -> ObjectID {
        INVALID_ID
    }

    pub fn estimate_damage(&self, input: &DamageInfoInput) -> Real {
        if self.is_effectively_dead()
            || self.is_destroyed()
            || (input.damage_type == DamageType::Sniper
                && self.is_kind_of(KindOf::Structure)
                && self.is_under_construction())
        {
            return 0.0;
        }
        self.installed
            .body
            .as_ref()
            .and_then(|body| body.try_lock().ok()?.estimate_damage(input).ok())
            .unwrap_or(0.0)
    }

    pub fn kill(&mut self, damage_type: Option<DamageType>, death_type: Option<DeathType>) {
        let mut damage = DamageInfo::with_simple(
            self.get_max_health(),
            INVALID_ID,
            damage_type.unwrap_or(DamageType::Unresistable),
            death_type.unwrap_or(DeathType::Normal),
        );
        damage.input.kill = true;
        if let Err(error) = self.attempt_damage(&mut damage) {
            log::warn!("Could not kill object {}: {error}", self.id);
        }
    }

    pub fn do_status_damage(&mut self, _status: ObjectStatusTypes, _duration: Real) {}

    pub fn do_temp_weapon_bonus(
        &mut self,
        _status: WeaponBonusConditionType,
        _duration: UnsignedInt,
    ) {
    }

    pub fn get_health_percentage(&self) -> f32 {
        let Some(body) = self
            .installed
            .body
            .as_ref()
            .and_then(|body| body.try_lock().ok())
        else {
            return 0.0;
        };
        let max = body.get_max_health();
        if max > 0.0 {
            body.get_health() / max
        } else {
            0.0
        }
    }

    pub fn get_health(&self) -> f32 {
        self.installed
            .body
            .as_ref()
            .map_or(0.0, |body| body.get_health())
    }

    pub fn get_last_damage_info(&self) -> Option<DamageInfo> {
        self.installed.body.as_ref()?.get_last_damage_info()
    }

    pub fn get_max_health(&self) -> f32 {
        self.installed
            .body
            .as_ref()
            .map_or(0.0, |body| body.get_max_health())
    }

    pub fn set_health(&mut self, health: f32) -> Result<(), ObjectError> {
        if !health.is_finite() {
            return Err(ObjectError::InvalidDamage(health));
        }
        self.mutate_body(|_, body| body.internal_change_health(health - body.get_health()))
    }

    pub fn heal(&mut self, amount: f32) -> Result<(), ObjectError> {
        let mut packet =
            DamageInfo::with_simple(amount, INVALID_ID, DamageType::Healing, DeathType::None);
        self.attempt_damage_at(&mut packet, self.damage_frame())
    }

    pub fn heal_completely(&mut self) -> Result<(), ObjectError> {
        self.heal((self.get_max_health() - self.get_health()).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::body::active_body::{
        ActiveBody, ActiveBodyModuleData, BodyDefinitionCatalog,
    };
    use crate::system::engine_stores::{new_world_services, with_world_services};
    use std::sync::atomic::Ordering;

    #[test]
    fn weapon_damage_updates_only_the_bound_body_and_clips_a_kill_once() {
        let owner = new_world_services();
        let other = new_world_services();
        let mut victim = Object::new_test(17, 100.0);
        victim.bind_owner_world_for_test(&owner);
        let mut peer = Object::new_test(17, 100.0);
        peer.bind_owner_world_for_test(&other);
        owner
            .session_flags()
            .in_update_frame_plus_one
            .store(11, Ordering::Relaxed);
        other
            .session_flags()
            .in_update_frame_plus_one
            .store(61, Ordering::Relaxed);
        let mut hit = DamageInfo::with_simple(25.0, 42, DamageType::SmallArms, DeathType::Normal);
        assert_eq!(victim.estimate_damage(&hit.input), 25.0);
        assert_eq!(victim.get_health(), 100.0);
        with_world_services(&other, || victim.attempt_damage(&mut hit).unwrap());
        assert_eq!(victim.get_health_percentage(), 0.75);
        assert_eq!(hit.output.actual_damage_dealt, 25.0);
        assert_eq!(hit.output.actual_damage_clipped, 25.0);
        assert!(!hit.output.killed_target);
        let body = victim.get_body().unwrap();
        assert_eq!(body.lock().unwrap().get_last_damage_timestamp(), 10);
        assert_eq!(victim.get_last_damage_info().unwrap().input.source_id, 42);

        hit.input.amount = 90.0;
        victim.attempt_damage_at(&mut hit, 15).unwrap();
        assert_eq!(hit.output.actual_damage_dealt, 90.0);
        assert_eq!(hit.output.actual_damage_clipped, 75.0);
        assert!(hit.output.killed_target);
        assert!(!victim.is_alive());
        victim.attempt_damage_at(&mut hit, 16).unwrap();
        assert!(hit.output.no_effect);
        assert!(!hit.output.killed_target);
        assert_eq!(body.lock().unwrap().get_last_damage_timestamp(), 15);
        victim.heal_completely().unwrap();
        assert_eq!(victim.get_health(), 0.0);
        assert_eq!(peer.get_health(), 100.0);
        assert!(peer.get_last_damage_info().is_none());
    }

    #[test]
    fn armor_estimate_precedes_scalar_and_unresistable_damage_bypasses_both() {
        let mut armor = crate::object::armor::ArmorTemplate::new();
        armor.set_coefficient(DamageType::SmallArms, 0.5);
        let definitions = BodyDefinitionCatalog::new(
            None,
            [("Plating".into(), Arc::new(armor))].into(),
            Default::default(),
        )
        .unwrap();
        let mut victim = Object::new_test(17, 100.0);
        let mut body = ActiveBody::new(ActiveBodyModuleData {
            max_health: 100.0,
            initial_health: 100.0,
            default_armor_template: Some("Plating".into()),
            ..Default::default()
        });
        body.bind_object_template_with_definitions(
            victim.get_template().clone(),
            Arc::new(definitions),
        )
        .unwrap();
        body.apply_damage_scalar(0.5).unwrap();
        victim.set_body_module(Some(Arc::new(Mutex::new(body))));
        let mut hit = DamageInfo::with_simple(40.0, 42, DamageType::SmallArms, DeathType::Normal);
        assert_eq!(victim.estimate_damage(&hit.input), 20.0);
        victim.attempt_damage_at(&mut hit, 1).unwrap();
        assert_eq!(victim.get_health(), 90.0);
        hit.input.damage_type = DamageType::Unresistable;
        victim.attempt_damage_at(&mut hit, 2).unwrap();
        assert_eq!(victim.get_health(), 50.0);
        victim.heal(10.0).unwrap();
        assert_eq!(victim.get_health(), 60.0);
        victim.heal_completely().unwrap();
        assert_eq!(victim.get_health(), victim.get_max_health());
    }

    #[test]
    fn invalid_damage_and_busy_body_do_not_commit_a_hit() {
        let mut victim = Object::new_test(17, 80.0);
        let mut hit =
            DamageInfo::with_simple(f32::NAN, 42, DamageType::SmallArms, DeathType::Normal);
        assert!(matches!(
            victim.attempt_damage_at(&mut hit, 3),
            Err(ObjectError::InvalidDamage(_))
        ));
        hit.input.amount = 10.0;
        let body = victim.get_body().unwrap();
        let held = body.lock().unwrap();
        assert!(matches!(
            victim.attempt_damage_at(&mut hit, 4),
            Err(ObjectError::InvalidState)
        ));
        drop(held);
        assert_eq!(victim.get_health(), 80.0);
        assert!(victim.get_last_damage_info().is_none());
        assert!(hit.output.no_effect);
    }
}
