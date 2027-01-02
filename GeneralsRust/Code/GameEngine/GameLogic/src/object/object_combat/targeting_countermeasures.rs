//! Attack capability and target queries on the owning object.

use super::*;

impl Object {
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
