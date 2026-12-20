//! Weapon selection, attack eligibility, victim queries, crush/squish, anti-mask, and countermeasures for [`Object`].

use super::*;

impl Object {
    pub fn choose_best_weapon_for_target(
        &mut self,
        target: &Object,
        criteria: WeaponChoiceCriteria,
        cmd_source: CommandSourceType,
    ) -> bool {
        self.choose_best_weapon_for_target_id(target.get_id(), criteria, cmd_source)
    }

    /// Command entry already holds this Object and its AI runtime. Select
    /// through those exact borrows, then change only the chosen weapon slot.
    pub(crate) fn choose_best_weapon_for_target_with_ai(
        &mut self,
        target: &Object,
        criteria: WeaponChoiceCriteria,
        cmd_source: CommandSourceType,
        ai: &dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<bool, String> {
        let frame = ai
            .world()
            .map_or_else(crate::helpers::TheGameLogic::get_frame, |w| w.frame());
        self.weapon_set
            .observe_selection_statuses_at(frame, cmd_source);
        let selection = self.weapon_set.select_weapon_for_objects(
            self,
            target,
            criteria,
            cmd_source,
            Some(ai),
        )?;
        Ok(self.weapon_set.apply_weapon_selection(selection))
    }

    pub fn choose_best_weapon_for_target_id(
        &mut self,
        target_id: ObjectID,
        criteria: WeaponChoiceCriteria,
        cmd_source: CommandSourceType,
    ) -> bool {
        self.weapon_set
            .choose_best_weapon_for_target(self.id, target_id, criteria, cmd_source)
            .unwrap_or(false)
    }

    pub fn is_able_to_attack(&self) -> bool {
        self.is_able_to_attack_inner(None)
    }
    /// Pointer-native eligibility after the driving AI admitted its component
    /// family. Spawn callbacks still need their own explicit runtime adapter.
    pub(crate) fn is_able_to_attack_with_world(
        &self,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<bool, String> {
        if self.get_spawn_behavior_interface_public().is_some() {
            return Err("supplied attack eligibility does not admit spawn callbacks".into());
        }
        Ok(self.is_able_to_attack_inner(Some(world)))
    }
    fn is_able_to_attack_inner(
        &self,
        world: Option<&dyn crate::modules::ai_world::AiWorld>,
    ) -> bool {
        // C++ Object.cpp:3153-3307.
        if self.test_status(ObjectStatusTypes::NoAttack) {
            return false;
        }
        if let Some(container_id) = self.get_contained_by() {
            let container = match world {
                Some(world) => world.object(container_id),
                None => crate::helpers::TheGameLogic::find_object_by_id(container_id),
            };
            if let Some(container) = container {
                if let Ok(guard) = container.try_read() {
                    if let Some(contain) = guard.get_contain() {
                        if let Ok(contain) = contain.try_lock() {
                            if !contain.is_passenger_allowed_to_fire(Some(self.id)) {
                                return false;
                            }
                        }
                    }
                }
            }
        }
        if self.test_status(ObjectStatusTypes::UnderConstruction)
            || self.test_status(ObjectStatusTypes::Sold)
            || self.is_disabled_by_type(DisabledType::DisabledSubdued)
        {
            return false;
        }
        if self.is_kind_of(KindOf::PortableStructure)
            || self.is_kind_of(KindOf::SpawnsAreTheWeapons)
        {
            if self.is_disabled_by_type(DisabledType::DisabledHacked)
                || self.is_disabled_by_type(DisabledType::DisabledEmp)
            {
                return false;
            }
            if self.is_kind_of(KindOf::Infantry) {
                let slaver_subdued = self
                    .with_slaved_update_interface(|slaved| slaved.slaver_id())
                    .flatten()
                    .and_then(|id| match world {
                        Some(world) => world.object(id),
                        None => crate::helpers::TheGameLogic::find_object_by_id(id),
                    })
                    .and_then(|slaver| {
                        let guard = slaver.try_read().ok()?;
                        Some(guard.is_disabled_by_type(DisabledType::DisabledSubdued))
                    })
                    .unwrap_or(false);
                if slaver_subdued {
                    return false;
                }
            }
        }
        if !self.is_kind_of(KindOf::CanAttack) {
            if let Some(ai) = self.get_ai() {
                if let Ok(ai) = ai.try_lock() {
                    let mut any_weapon = false;
                    let mut any_enabled = false;
                    for slot in [
                        WeaponSlotType::Primary,
                        WeaponSlotType::Secondary,
                        WeaponSlotType::Tertiary,
                    ] {
                        if self.get_weapon_in_weapon_slot(slot).is_none() {
                            continue;
                        }
                        any_weapon = true;
                        let turret = ai.get_which_turret_for_weapon_slot(slot);
                        if turret == crate::common::types::TurretType::Invalid
                            || ai.is_turret_enabled(turret)
                        {
                            any_enabled = true;
                            break;
                        }
                    }
                    if any_weapon && !any_enabled {
                        return false;
                    }
                }
            }
        }
        if self.is_kind_of(KindOf::CanAttack) || self.test_status(ObjectStatusTypes::CanAttack) {
            return true;
        }
        if let Some(contain) = self.get_contain() {
            if let Ok(contain) = contain.try_lock() {
                if contain.is_passenger_allowed_to_fire(Some(self.id))
                    && contain.get_contain_count() > 0
                {
                    return true;
                }
            }
        }
        if self.get_ai().is_some() && self.has_any_weapon() {
            return true;
        }
        if self
            .with_spawn_behavior_full_interface(|spawn| spawn.can_any_slaves_attack())
            .unwrap_or(false)
        {
            return true;
        }
        self.get_template().is_enter_guard()
    }

    pub fn get_able_to_attack_specific_object(
        &self,
        attack_type: AbleToAttackType,
        target: &Object,
        cmd_source: CommandSourceType,
    ) -> CanAttackResult {
        // C++ Object/WeaponSet take Object* for source and victim. Prefer the
        // borrowed-object overload so callers that already hold both objects
        // (CommandXlat selection attack) do not re-lock by id through the
        // registry — nested std::sync::RwLock reads are unsafe/lossy.
        self.weapon_set
            .get_able_to_attack_specific_object_for_objects(
                attack_type,
                self,
                target,
                cmd_source,
                None,
            )
    }

    /// Evaluate eligibility on the Objects already held by an AI transition.
    /// C++ WeaponSet takes these same Object pointers throughout the query.
    pub(crate) fn get_able_to_attack_specific_object_for_objects(
        &self,
        attack_type: AbleToAttackType,
        target: &Object,
        cmd_source: CommandSourceType,
    ) -> CanAttackResult {
        self.weapon_set
            .get_able_to_attack_specific_object_for_objects(
                attack_type,
                self,
                target,
                cmd_source,
                None,
            )
    }

    pub(crate) fn get_able_to_attack_specific_object_with_world(
        &self,
        attack_type: AbleToAttackType,
        target: &Object,
        cmd_source: CommandSourceType,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<CanAttackResult, String> {
        self.weapon_set
            .get_able_to_attack_specific_object_with_world(
                attack_type,
                self,
                target,
                cmd_source,
                None,
                world,
            )
    }

    pub fn get_able_to_use_weapon_against_target(
        &self,
        attack_type: AbleToAttackType,
        victim: &Object,
        pos: &Coord3D,
        cmd_source: CommandSourceType,
    ) -> CanAttackResult {
        self.weapon_set.get_able_to_use_weapon_against_target(
            attack_type,
            self.get_id(),
            Some(victim.get_id()),
            Some(pos),
            cmd_source,
            None,
        )
    }

    pub fn get_able_to_use_weapon_against_position(
        &self,
        attack_type: AbleToAttackType,
        pos: &Coord3D,
        cmd_source: CommandSourceType,
    ) -> CanAttackResult {
        self.weapon_set.get_able_to_use_weapon_against_target(
            attack_type,
            self.get_id(),
            None,
            Some(pos),
            cmd_source,
            None,
        )
    }

    /// Get the current victim/target of this object
    /// Returns the object this unit is currently targeting
    pub fn get_current_victim_id(&self) -> Option<ObjectID> {
        let ai = self.ai.as_ref()?;
        let guard = ai.lock().ok()?;
        guard.get_current_victim()
    }

    pub fn get_current_victim(&self) -> Option<Arc<RwLock<Object>>> {
        // Wave 264: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let victim_id = self.get_current_victim_id()?;
        crate::object::registry::OBJECT_REGISTRY.get_object(victim_id)
    }

    /// Get the current victim/target position of this object
    pub fn get_current_victim_pos(&self) -> Option<Coord3D> {
        // Wave 264: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let victim_id = self.get_current_victim_id()?;
        crate::object::registry::OBJECT_REGISTRY.with_object(victim_id, |v| *v.get_position())
    }

    /// Returns the crushing power rating for this object.
    /// C++ Reference: Object.cpp line 1156 (Object::getCrusherLevel)
    pub fn get_crusher_level(&self) -> u32 {
        self.thing_template.get_crusher_level() as u32
    }

    /// Returns the crushable vulnerability level for this object.
    /// C++ Reference: Object.cpp line 1162 (Object::getCrushableLevel)
    pub fn get_crushable_level(&self) -> u32 {
        self.thing_template.get_crushable_level() as u32
    }

    /// Check if this object can crush or squish another object.
    /// C++ Reference: Object.cpp line 1076 (Object::canCrushOrSquish)
    pub fn can_crush_or_squish(&self, other: &Object, test_type: CrushSquishTestType) -> bool {
        self.can_crush_or_squish_with_relationship_observation(other, test_type, || {
            self.relationship_to(other)
        })
    }

    /// The directional relationship was observed by this operation's player owner.
    pub(crate) fn can_crush_or_squish_with_relationship(
        &self,
        other: &Object,
        test_type: CrushSquishTestType,
        relationship: Relationship,
    ) -> bool {
        self.can_crush_or_squish_with_relationship_observation(other, test_type, || relationship)
    }

    fn can_crush_or_squish_with_relationship_observation(
        &self,
        other: &Object,
        test_type: CrushSquishTestType,
        relationship: impl FnOnce() -> Relationship,
    ) -> bool {
        if self.is_disabled_by_type(DisabledType::DisabledUnmanned) {
            return false;
        }

        let crusher_level = self.get_crusher_level();

        // Order matters: we want to know if I consider it to be an ally, not vice versa
        if relationship() == Relationship::Allies {
            return false;
        }

        if crusher_level == 0 {
            return false;
        }

        // Check squish module on other object
        if test_type == CrushSquishTestType::TestSquishOnly
            || test_type == CrushSquishTestType::TestCrushOrSquish
        {
            if other.find_module_by_name("SquishCollide").is_some() {
                return true;
            }
        }

        let crushable_level = other.get_crushable_level();

        if test_type == CrushSquishTestType::TestCrushOnly
            || test_type == CrushSquishTestType::TestCrushOrSquish
        {
            if crusher_level > crushable_level {
                return true;
            }
        }

        false
    }

    pub fn get_anti_mask(&self) -> u32 {
        let mut mask = 0;

        if self.is_kind_of(KindOf::Projectile) {
            mask |= WeaponAntiMask::PROJECTILE;
        }
        if self.is_kind_of(KindOf::Mine) {
            mask |= WeaponAntiMask::MINE;
        }
        if self.test_status(ObjectStatusTypes::Parachuting) {
            mask |= WeaponAntiMask::PARACHUTE;
        }

        if self.is_airborne_target() || self.is_kind_of(KindOf::Aircraft) {
            if self.is_kind_of(KindOf::Infantry) {
                mask |= WeaponAntiMask::AIRBORNE_INFANTRY;
            } else {
                mask |= WeaponAntiMask::AIRBORNE_VEHICLE;
            }
        } else if mask == 0 {
            mask |= WeaponAntiMask::GROUND;
        }

        mask
    }

    /// Match C++ Object::calculateCountermeasureToDivertTo.
    pub fn calculate_countermeasure_to_divert_to(&self, victim: &Object) -> ObjectID {
        if self.get_ai_update_interface().is_none() {
            return INVALID_ID;
        }

        let countermeasures_key = NameKeyGenerator::name_to_key("CountermeasuresBehavior");
        victim
            .with_friend_module::<
                crate::object::behavior::countermeasures_behavior::CountermeasuresBehaviorModule,
                _,
                _,
            >(countermeasures_key, |module| {
                module
                    .behavior()
                    .calculate_countermeasure_to_divert_to(victim.get_id())
                    .unwrap_or(INVALID_ID)
            })
            .unwrap_or(INVALID_ID)
    }

    /// Check if this object is currently attacking
    /// C++ Reference: Object.cpp - Combat state query
    ///
    /// # Returns
    /// * `true` - Object is currently attacking
    /// * `false` - Object is not attacking
    pub fn is_attacking(&self) -> bool {
        // Check multiple indicators of attack state
        // Matches C++ Object::isAttacking() behavior

        if let Some(ai) = self.get_ai_update_interface() {
            if let Ok(ai_guard) = ai.lock() {
                if ai_guard.is_attacking() {
                    return true;
                }
            }
        }

        // Status flags exposed by combat systems.
        if self.status.test(ObjectStatusTypes::IsAttacking)
            || self.status.test(ObjectStatusTypes::IsFiringWeapon)
        {
            return true;
        }

        if let Some((weapon, _slot)) = self.weapon_set.get_current_weapon() {
            if matches!(
                weapon.peek_status_at(crate::helpers::TheGameLogic::get_frame()),
                crate::weapon::WeaponStatus::PreAttack
                    | crate::weapon::WeaponStatus::BetweenFiringShots
                    | crate::weapon::WeaponStatus::ReloadingClip
            ) {
                return true;
            }
        }

        // Check if we recently fired (within last second)
        let last_shot_frame = self.get_last_shot_fired_frame();
        if last_shot_frame > 0 {
            let current_frame = crate::helpers::TheGameLogic::get_frame();
            let frames_since_shot = current_frame.saturating_sub(last_shot_frame);
            // 30 frames = 1 second at 30 FPS
            if frames_since_shot < 30 {
                return true;
            }
        }

        false
    }

    // ========================================================================
    // COUNTERMEASURES (3 methods)
    // C++ Reference: Object.cpp hasCountermeasures, reportMissileForCountermeasures, etc.
    // ========================================================================

    pub fn has_countermeasures(&self) -> bool {
        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            let Ok(guard) = behavior.access() else {
                continue;
            };
            if let Some(cbi) = guard.get_countermeasures_behavior_interface_const() {
                if cbi.is_active() {
                    return true;
                }
            }
        }
        false
    }

    pub fn report_missile_for_countermeasures(&self, missile_id: ObjectID) {
        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            let Ok(mut guard) = behavior.access() else {
                continue;
            };
            if let Some(cbi) = guard.get_countermeasures_behavior_interface() {
                let _ = cbi.report_missile_for_countermeasures(missile_id);
            }
        }
    }

    pub fn get_countermeasures_behavior_interface(&self) -> Option<BehaviorInterfaceHandle> {
        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            let Ok(mut guard) = behavior.access() else {
                continue;
            };
            if guard.get_countermeasures_behavior_interface().is_some() {
                drop(guard);
                return Some(behavior);
            }
        }
        None
    }
}
