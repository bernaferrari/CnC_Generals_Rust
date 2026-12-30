//! Attack capability and target queries on the owning object.

use super::*;

impl Object {
    pub fn choose_best_weapon_for_target(
        &mut self,
        target: &Object,
        criteria: WeaponChoiceCriteria,
        cmd_source: CommandSourceType,
    ) -> bool {
        let frame = self
            .owning_world_services()
            .map_or(0, |world| world.logic_frame());
        self.weapon_set
            .observe_selection_statuses_at(frame, cmd_source);
        match self.weapon_set.select_weapon_inner(
            self.id,
            target.get_id(),
            criteria,
            cmd_source,
            Some((self, target)),
            None,
        ) {
            Ok(selection) => self.weapon_set.apply_weapon_selection(selection),
            Err(error) => {
                log::warn!("weapon selection failed for object {}: {error}", self.id);
                false
            }
        }
    }

    pub fn is_able_to_attack(&self) -> bool {
        if let Some(id) = self.get_contained_by() {
            if id == self.id {
                return false;
            }
            let carrier = self
                .owning_world_services()
                .and_then(|world| world.object_registry().get_object(id));
            return carrier.is_some_and(|actor| {
                actor
                    .try_read()
                    .is_ok_and(|carrier| self.can_attack_from(&carrier))
            });
        }
        self.attack_capable()
    }

    pub(crate) fn can_attack_from(&self, carrier: &Object) -> bool {
        carrier.get_contain().is_some_and(|contain| {
            contain
                .try_lock()
                .is_ok_and(|guard| guard.is_passenger_allowed_to_fire(Some(self.id)))
        }) && self.attack_capable()
    }

    /// Object.cpp:3153. The order-level capability check is separate from
    /// checking a specific target, which can be queried before deployment.
    fn attack_capable(&self) -> bool {
        if self.is_destroyed()
            || self.is_effectively_dead()
            || self.test_status(ObjectStatusTypes::NoAttack)
            || self.test_status(ObjectStatusTypes::UnderConstruction)
            || self.test_status(ObjectStatusTypes::Sold)
            || self.is_disabled_by_type(DisabledType::DisabledSubdued)
        {
            return false;
        }
        if self.is_any_kind_of(&[KindOf::PortableStructure, KindOf::SpawnsAreTheWeapons])
            && (self.is_disabled_by_type(DisabledType::DisabledHacked)
                || self.is_disabled_by_type(DisabledType::DisabledEmp))
        {
            return false;
        }
        if self.is_kind_of(KindOf::CanAttack) {
            return true;
        }
        if self.has_any_weapon()
            && let Some(ai) = self.get_ai()
        {
            // The calling AI may itself be driving this query.
            return ai.try_lock().is_ok_and(|ai| {
                self.weapon_set.equipped().any(|weapon| {
                    let turret = ai.get_which_turret_for_weapon_slot(weapon.get_weapon_slot());
                    turret == TurretType::Invalid || ai.is_turret_enabled(turret)
                })
            });
        }
        self.test_status(ObjectStatusTypes::CanAttack)
            || self.get_contain().is_some_and(|contain| {
                contain.try_lock().is_ok_and(|guard| {
                    guard.is_passenger_allowed_to_fire(Some(self.id))
                        && guard.get_contained_count() != 0
                })
            })
            || self
                .spawn_attack_fact(|spawn| spawn.can_any_slaves_attack())
                .unwrap_or(false)
    }

    fn spawn_attack_fact<T>(
        &self,
        read: impl Fn(&dyn crate::object::behavior::spawn_behavior::SpawnBehaviorInterface) -> T,
    ) -> Option<T> {
        self.installed.entries.iter().find_map(|entry| {
            entry
                .try_with_module(|module| {
                    module_spawn_behavior_full_interface(module).map(|spawn| read(spawn))
                })
                .flatten()
        })
    }

    pub(crate) fn attack_slave_ids(&self) -> Option<Vec<ObjectID>> {
        self.spawn_attack_fact(|spawn| spawn.slave_ids())
    }

    pub(crate) fn can_fire_at(
        &self,
        slot: WeaponSlotType,
        victim: Option<&Object>,
        pos: &Coord3D,
    ) -> bool {
        if victim.is_some_and(|target| {
            target.id == self.id
                || target.is_destroyed()
                || target.is_effectively_dead()
                || target.test_status(ObjectStatusTypes::Masked)
                || target.is_kind_of(KindOf::Unattackable)
        }) {
            return false;
        }
        self.weapon_set.slot_covers(self, slot, victim, pos)
    }

    pub fn get_able_to_attack_specific_object(
        &self,
        attack_type: AbleToAttackType,
        target: &Object,
        cmd_source: CommandSourceType,
    ) -> CanAttackResult {
        self.weapon_set
            .eligible_target(attack_type, self, target, cmd_source, None)
    }

    pub fn get_able_to_use_weapon_against_target(
        &self,
        attack_type: AbleToAttackType,
        victim: &Object,
        pos: &Coord3D,
        cmd_source: CommandSourceType,
    ) -> CanAttackResult {
        self.weapon_set
            .eligible_weapon(attack_type, self, Some(victim), pos, cmd_source, None)
    }

    pub fn get_able_to_use_weapon_against_position(
        &self,
        attack_type: AbleToAttackType,
        pos: &Coord3D,
        cmd_source: CommandSourceType,
    ) -> CanAttackResult {
        self.weapon_set
            .eligible_weapon(attack_type, self, None, pos, cmd_source, None)
    }

    pub fn get_current_victim(&self) -> Option<Arc<RwLock<Object>>> {
        let id = self
            .attack_fire
            .current_victim
            .filter(|&id| id != INVALID_ID && id != self.id)?;
        self.owning_world_services()?
            .object_registry()
            .get_object(id)
    }

    /// AIUpdate.cpp:4211. Only an attack on a position has a victim position.
    /// Losing an object target does not turn the order into a ground attack.
    pub fn get_current_victim_pos(&self) -> Option<Coord3D> {
        if self.is_attacking() && self.attack_fire.current_victim.is_none() {
            self.attack_fire.original_victim_pos
        } else {
            None
        }
    }

    pub fn get_crusher_level(&self) -> u32 {
        0
    }

    pub fn get_crushable_level(&self) -> u32 {
        0
    }

    pub fn can_crush_or_squish(&self, _other: &Object, _test_type: CrushSquishTestType) -> bool {
        false
    }

    pub fn get_anti_mask(&self) -> u32 {
        self.weapon_set.total_anti_mask()
    }

    pub fn calculate_countermeasure_to_divert_to(&self, _victim: &Object) -> ObjectID {
        INVALID_ID
    }

    pub fn is_attacking(&self) -> bool {
        self.test_status(ObjectStatusTypes::IsAttacking)
            || self.test_status(ObjectStatusTypes::IsFiringWeapon)
    }

    pub fn has_countermeasures(&self) -> bool {
        false
    }

    pub fn report_missile_for_countermeasures(&self, _missile_id: ObjectID) {}

    pub fn get_countermeasures_behavior_interface(&self) -> Option<BehaviorInterfaceHandle> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weapon::{WeaponTemplate, WeaponTemplateSet};

    fn actor(id: ObjectID, kinds: &[KindOf], x: f32, height: f32) -> Object {
        let mut template = DefaultThingTemplate::new("Unit".into());
        for &kind in kinds {
            template.add_kind_of(kind);
        }
        let mut actor = Object::new_test_from_template(id, 100.0, Arc::new(template));
        actor.set_prepared_position(&Coord3D::new(x, 0.0, height));
        actor
    }

    fn shooter(kinds: &[KindOf], masks: &[u32]) -> Object {
        let mut source = actor(1, kinds, 0.0, 0.0);
        let mut set = WeaponTemplateSet::new();
        for (entry, &mask) in set.weapon_templates.iter_mut().zip(masks) {
            let mut weapon = WeaponTemplate::new("TestCannon".into());
            weapon.attack_range = 100.0;
            weapon.primary_damage = 10.0;
            weapon.min_target_pitch = -0.1;
            weapon.max_target_pitch = 0.1;
            weapon.anti_mask = WeaponAntiMask::new(mask);
            *entry = Some(Arc::new(weapon));
        }
        source.weapon_set.add_weapon_template_set(set);
        source.weapon_set.refresh(0);
        source
    }

    #[test]
    fn weapon_target_admission_precedes_geometry_and_does_not_require_weapon_owner_locks() {
        let source = RwLock::new(shooter(&[KindOf::CanAttack], &[WeaponAntiMask::GROUND]));
        let target = RwLock::new(actor(2, &[], 40.0, 0.0));
        let mut source = source.write().unwrap();
        let mut target = target.write().unwrap();
        let admit = |victim: &Object| {
            source.get_able_to_attack_specific_object(
                AbleToAttackType::NewTarget,
                victim,
                CommandSourceType::FromAi,
            )
        };
        assert_eq!(admit(&source), CanAttackResult::NotPossible);
        assert_eq!(admit(&target), CanAttackResult::Possible);
        target.flags.status.set_status(ObjectStatusTypes::Stealthed);
        assert_eq!(admit(&target), CanAttackResult::NotPossible);
        target.flags.status.set_status(ObjectStatusTypes::Detected);
        assert_eq!(admit(&target), CanAttackResult::Possible);
        target.flags.status.set_status(ObjectStatusTypes::Masked);
        assert_eq!(admit(&target), CanAttackResult::NotPossible);
        assert!(!source.can_fire_at(
            WeaponSlotType::Primary,
            Some(&target),
            target.get_position()
        ));
        assert!(source.is_able_to_attack());
        source.flags.status.set_status(ObjectStatusTypes::NoAttack);
        assert!(!source.is_able_to_attack());
    }

    #[test]
    fn weapon_position_range_uses_current_radius_and_inclusive_ground_bounds() {
        let mut source = actor(1, &[], 0.0, 0.0);
        let mut template = WeaponTemplate::new("Mortar".into());
        template.minimum_attack_range = 10.0;
        template.attack_range = 100.0;
        let mut set = WeaponTemplateSet::new();
        set.weapon_templates[WeaponSlotType::Primary as usize] = Some(Arc::new(template));
        source.weapon_set.add_weapon_template_set(set);
        source.weapon_set.refresh(0);
        let covers = |source: &Object, x| {
            source.can_fire_at(WeaponSlotType::Primary, None, &Coord3D::new(x, 0.0, 50.0))
        };
        assert!(!covers(&source, 100.0));
        // A 2.5 radius exactly offsets the quarter-cell adjustment.
        let mut shape = GeometryInfo::default();
        shape.shape.set(
            game_engine::common::system::GeometryType::Cylinder,
            false,
            1.0,
            2.5,
            2.5,
        );
        source.set_geometry_info(shape);
        assert!(!covers(&source, 9.99));
        assert!(covers(&source, 10.0));
        assert!(covers(&source, 100.0));
        assert!(!covers(&source, 100.01));
        source
            .get_weapon_in_slot_mut(WeaponSlotType::Primary)
            .unwrap()
            .set_leech_range_active(true);
        assert!(covers(&source, 500.0));
        assert!(!covers(&source, 9.99));
    }

    #[test]
    fn weapon_range_distinguishes_repositioning_from_an_impossible_shot() {
        let mobile = shooter(&[], &[WeaponAntiMask::GROUND]);
        let immobile = shooter(&[KindOf::Immobile], &[WeaponAntiMask::GROUND]);
        let far = Coord3D::new(500.0, 0.0, 0.0);
        let ground = |source: &Object| {
            source.get_able_to_use_weapon_against_position(
                AbleToAttackType::NewTarget,
                &far,
                CommandSourceType::FromAi,
            )
        };
        assert_eq!(ground(&mobile), CanAttackResult::PossibleAfterMoving);
        assert_eq!(ground(&immobile), CanAttackResult::InvalidShot);
        assert!(!mobile.can_fire_at(WeaponSlotType::Primary, None, &far));
        let high = actor(2, &[], 20.0, 80.0);
        assert_eq!(
            mobile.get_able_to_use_weapon_against_target(
                AbleToAttackType::NewTarget,
                &high,
                &far,
                CommandSourceType::FromAi,
            ),
            CanAttackResult::InvalidShot
        );
        assert!(!mobile.can_fire_at(WeaponSlotType::Primary, Some(&high), &far));
    }

    #[test]
    fn weapon_delivery_checks_the_selected_slot_and_specific_missile_mask() {
        let source = shooter(
            &[],
            &[WeaponAntiMask::PROJECTILE, WeaponAntiMask::SMALL_MISSILE],
        );
        assert_eq!(
            source.get_anti_mask(),
            WeaponAntiMask::PROJECTILE | WeaponAntiMask::SMALL_MISSILE
        );
        let missile = actor(2, &[KindOf::Projectile, KindOf::SmallMissile], 45.0, 0.0);
        let stale = Coord3D::new(900.0, 0.0, 0.0);
        assert!(!source.can_fire_at(WeaponSlotType::Primary, Some(&missile), &stale));
        assert!(source.can_fire_at(WeaponSlotType::Secondary, Some(&missile), &stale));
        assert!(!source.can_fire_at(WeaponSlotType::Secondary, None, missile.get_position()));
    }

    #[test]
    fn weapon_target_queries_stay_in_the_owning_world_and_distinguish_ground_orders() {
        use crate::system::engine_stores::{new_world_services, with_world_services};
        let owner = new_world_services();
        let peer = new_world_services();
        let mut source = actor(1, &[], 0.0, 0.0);
        source.bind_owner_world_for_test(&owner);
        let target = Arc::new(RwLock::new(actor(2, &[], 40.0, 0.0)));
        let unrelated = Arc::new(RwLock::new(actor(2, &[], 500.0, 0.0)));
        owner.object_registry().register_object(2, &target);
        peer.object_registry().register_object(2, &unrelated);
        let ground = Coord3D::new(80.0, 5.0, 0.0);
        source.attack_fire.original_victim_pos = Some(ground);
        assert_eq!(source.get_current_victim_pos(), None);
        source
            .flags
            .status
            .set_status(ObjectStatusTypes::IsFiringWeapon);
        assert_eq!(source.get_current_victim_pos(), Some(ground));
        source.attack_fire.current_victim = Some(2);
        with_world_services(&peer, || {
            assert!(Arc::ptr_eq(&source.get_current_victim().unwrap(), &target));
            assert_eq!(source.get_current_victim_pos(), None);
            owner.object_registry().unregister_object(2);
            assert!(source.get_current_victim().is_none());
            assert_eq!(source.get_current_victim_pos(), None);
        });
    }
}
