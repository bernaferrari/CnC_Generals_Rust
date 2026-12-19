use super::*;

impl BodyModuleInterface for ActiveBody {
    fn assess_owned_native_damage(&mut self, damage: &DamageInfo) -> BodyResult<bool> {
        self.assess_owned_native_damage_impl(damage)
    }
    fn begin_owned_native_damage(
        &mut self,
        damage: &mut DamageInfo,
        observations: OwnedDamageObservation,
    ) -> BodyResult<OwnedDamageOutcome> {
        self.begin_owned_native_damage_impl(damage, observations)
    }

    fn validate_owned_ordinary_damage(&mut self, damage: &DamageInfo) -> BodyResult<()> {
        self.validate_owned_ordinary_damage_impl(damage)
    }
    fn begin_owned_ordinary_damage(
        &mut self,
        damage: &mut DamageInfo,
        observations: OwnedDamageObservation,
    ) -> BodyResult<OwnedDamageOutcome> {
        self.begin_owned_ordinary_damage_impl(damage, observations)
    }

    fn validate_owned_damage_estimate(&self) -> BodyResult<()> {
        if !self.state.armor_flags_dirty && self.armor.template().is_some() {
            return Ok(());
        }
        let (name, _) = self.with_module_data(|data| {
            Self::resolve_armor_choice(
                self.engine_template.as_ref(),
                &self.state.armor_set_flags,
                data.default_armor_template.as_ref(),
            )
        });
        if name.is_none() {
            Ok(())
        } else {
            Err(BodyError::ArmorValidationFailed)
        }
    }

    fn emit_damage_fx(&mut self, damage_info: &DamageInfo) {
        let _ = self.do_damage_fx(damage_info);
    }

    fn attempt_damage(&mut self, damage_info: &mut DamageInfo) -> BodyResult<()> {
        self.attempt_damage_with_owner_context(damage_info, None)
    }

    fn attempt_damage_with_context(
        &mut self,
        damage_info: &mut DamageInfo,
        context: &super::super::body_module::BodyDamageContext,
    ) -> BodyResult<()> {
        self.attempt_damage_with_owner_context(damage_info, Some(context))
    }

    fn attempt_healing(&mut self, healing_info: &mut DamageInfo) -> BodyResult<()> {
        self.heal_body(healing_info, None, false).map(|_| ())
    }

    fn prepare_scheduled_healing(
        &mut self,
        healing_info: &mut DamageInfo,
        loading_map: Option<bool>,
    ) -> BodyResult<Option<PendingBodyHealing>> {
        self.heal_body(healing_info, loading_map, true)
    }

    fn estimate_damage(&self, damage_info: &DamageInfoInput) -> BodyResult<f32> {
        // C++ estimateDamage is const and calls validateArmorAndDamageFX, which
        // mutates mutable armor fields. That cache write needs `&mut self` here.
        // Resolve the same armor into a local value so this `&self` path does
        // not mutate the cached armor.
        let armor = self.armor_resolved_for_read()?;

        // Handle subdual damage
        if is_subdual_damage(damage_info.damage_type) && !self.can_be_subdued() {
            return Ok(0.0);
        }

        // Handle special damage types
        match damage_info.damage_type {
            DamageType::KillGarrisoned => {
                if let Some(owner) = self.get_owner() {
                    if let Ok(owner_guard) = owner.read() {
                        if let Some(contain) = owner_guard.get_contain() {
                            if let Ok(contain_guard) = contain.lock() {
                                if contain_guard.get_contained_count() > 0
                                    && contain_guard.is_garrisonable()
                                    && !contain_guard.is_immune_to_clear_building_attacks()
                                {
                                    return Ok(1.0);
                                }
                            }
                        }
                    }
                }
                return Ok(0.0);
            }
            DamageType::Sniper => {
                // C++ ActiveBody.cpp:281-287 — pathfinder vs stinger site.
                if let Some(owner) = self.get_owner() {
                    if let Ok(owner_guard) = owner.read() {
                        if owner_guard.is_kind_of(KindOf::Structure)
                            && owner_guard.test_status(ObjectStatusTypes::UnderConstruction)
                        {
                            return Ok(0.0);
                        }
                    }
                }
            }
            _ => {}
        }

        // C++ parity: estimate damage after armor adjustments only.
        let amount = armor.adjust_damage(damage_info.damage_type, damage_info.amount);

        Ok(amount)
    }

    fn get_health(&self) -> f32 {
        self.state.current_health
    }

    fn get_max_health(&self) -> f32 {
        self.state.max_health
    }

    fn get_initial_health(&self) -> f32 {
        self.state.initial_health
    }

    fn get_previous_health(&self) -> f32 {
        self.state.previous_health
    }

    fn get_subdual_damage_heal_rate(&self) -> u32 {
        self.with_module_data(|data| data.subdual_damage_heal_rate)
    }

    fn get_subdual_damage_heal_amount(&self) -> f32 {
        self.with_module_data(|data| data.subdual_damage_heal_amount)
    }

    fn has_any_subdual_damage(&self) -> bool {
        self.state.current_subdual_damage > 0.0
    }

    fn get_current_subdual_damage_amount(&self) -> f32 {
        self.state.current_subdual_damage
    }

    fn get_damage_state(&self) -> BodyDamageType {
        self.state.current_damage_state
    }

    fn set_damage_state(&mut self, new_state: BodyDamageType) -> BodyResult<()> {
        let thresholds = match &self.definitions {
            Some(definitions) => definitions.thresholds(),
            None => global_data::read_safe().ok().map(|global| {
                (
                    global.unit_damaged_thresh,
                    global.unit_really_damaged_thresh,
                )
            }),
        };
        let Some((damaged_thresh, really_damaged_thresh)) = thresholds else {
            return self.set_correct_damage_state();
        };

        let desired_health = generals_sim::object::body::health_for_body_damage_state(
            self.get_max_health(),
            new_state,
            (damaged_thresh, really_damaged_thresh),
        );
        let current_health = self.get_health();
        let delta = desired_health - current_health;

        self.internal_change_health(delta)?;
        self.set_correct_damage_state()?;

        Ok(())
    }

    fn set_aflame(&mut self, _setting: bool) -> BodyResult<()> {
        // This would set/clear the aflame object status
        // and update particle systems accordingly
        self.update_body_particle_systems()
    }

    fn on_veterancy_level_changed(
        &mut self,
        old_level: VeterancyLevel,
        new_level: VeterancyLevel,
        provide_feedback: bool,
    ) -> BodyResult<()> {
        if old_level == new_level {
            return Ok(());
        }

        // Promotion audio is played by Object::on_veterancy_level_changed.
        // owner.read() here deadlocks score_the_kill's write lock.
        let _ = provide_feedback;

        let (old_bonus, new_bonus) = if let Some(data) = game_engine::common::ini::get_global_data()
        {
            let guard = data.read();
            let old = guard
                .health_bonus
                .get(old_level as usize)
                .copied()
                .unwrap_or(1.0);
            let new = guard
                .health_bonus
                .get(new_level as usize)
                .copied()
                .unwrap_or(1.0);
            (old, new)
        } else {
            (1.0, 1.0)
        };
        let multiplier = if old_bonus == 0.0 {
            1.0
        } else {
            new_bonus / old_bonus
        };

        // Change max health preserving ratio
        let new_max_health = self.get_max_health() * multiplier;
        self.set_max_health(new_max_health, MaxHealthChangeType::PreserveRatio)?;

        // Set appropriate armor flags based on level
        match new_level {
            VeterancyLevel::Regular => {
                self.clear_armor_set_flag(ArmorSetType::Veteran)?;
                self.clear_armor_set_flag(ArmorSetType::Elite)?;
                self.clear_armor_set_flag(ArmorSetType::Hero)?;
            }
            VeterancyLevel::Veteran => {
                self.set_armor_set_flag(ArmorSetType::Veteran)?;
                self.clear_armor_set_flag(ArmorSetType::Elite)?;
                self.clear_armor_set_flag(ArmorSetType::Hero)?;
            }
            VeterancyLevel::Elite => {
                self.clear_armor_set_flag(ArmorSetType::Veteran)?;
                self.set_armor_set_flag(ArmorSetType::Elite)?;
                self.clear_armor_set_flag(ArmorSetType::Hero)?;
            }
            VeterancyLevel::Heroic => {
                self.clear_armor_set_flag(ArmorSetType::Veteran)?;
                self.clear_armor_set_flag(ArmorSetType::Elite)?;
                self.set_armor_set_flag(ArmorSetType::Hero)?;
            }
        }

        Ok(())
    }

    fn set_armor_set_flag(&mut self, armor_type: ArmorSetType) -> BodyResult<()> {
        {
            let state = &mut self.state;
            let index = armor_type as usize;
            if !state.armor_set_flags.test(index) {
                state.armor_set_flags.set(index, true);
                state.armor_flags_dirty = true;
            }
            Ok(())
        }
    }

    fn clear_armor_set_flag(&mut self, armor_type: ArmorSetType) -> BodyResult<()> {
        {
            let state = &mut self.state;
            let index = armor_type as usize;
            if state.armor_set_flags.test(index) {
                state.armor_set_flags.set(index, false);
                state.armor_flags_dirty = true;
            }
            Ok(())
        }
    }

    fn test_armor_set_flag(&self, armor_type: ArmorSetType) -> bool {
        {
            let state = &self.state;
            state.armor_set_flags.test(armor_type as usize)
        }
    }

    fn get_last_damage_info(&self) -> Option<DamageInfo> {
        self.state.last_damage_info.clone()
    }

    fn get_last_damage_timestamp(&self) -> u32 {
        self.state.last_damage_timestamp
    }

    fn get_last_healing_timestamp(&self) -> u32 {
        self.state.last_healing_timestamp
    }

    fn get_clearable_last_attacker(&self) -> ObjectId {
        {
            let state = &self.state;
            if state.last_damage_cleared {
                INVALID_ID
            } else {
                state
                    .last_damage_info
                    .as_ref()
                    .map(|info| info.source_id)
                    .unwrap_or(INVALID_ID)
            }
        }
    }

    fn clear_last_attacker(&mut self) {
        {
            let state = &mut self.state;
            state.last_damage_cleared = true;
        }
    }

    fn get_front_crushed(&self) -> bool {
        self.state.front_crushed
    }

    fn get_back_crushed(&self) -> bool {
        self.state.back_crushed
    }

    fn set_initial_health(&mut self, initial_percent: i32) -> BodyResult<()> {
        let factor = initial_percent as f32 / 100.0;
        let initial_health = self.get_initial_health();
        let new_health = factor * initial_health;
        let current_health = self.get_health();

        self.internal_change_health(new_health - current_health)
    }

    fn set_initial_health_for_borrowed_owner(
        &mut self,
        initial_percent: i32,
        is_structure: bool,
    ) -> BodyResult<Option<super::super::body_module::OwnerHealthTransition>> {
        // C++ setInitialHealth uses the current initialHealth, including a
        // preceding map max-health assignment. Preserve the derived floor
        // and previous-health bookkeeping through the canonical kernel.
        let factor = initial_percent as f32 / 100.0;
        let new_health = factor * self.get_initial_health();
        let delta = new_health - self.get_health();
        self.change_health_for_borrowed_owner(delta, is_structure)
            .map(Some)
    }

    fn begin_owner_max_health_change(
        &mut self,
        max_health: f32,
        change_type: MaxHealthChangeType,
    ) -> BodyResult<super::super::body_module::OwnerMaxHealthChange> {
        let prev_max_health = self.get_max_health();
        let current_health = self.get_health();
        self.state.max_health = max_health;
        self.state.initial_health = max_health;
        let first_delta = match change_type {
            MaxHealthChangeType::PreserveRatio => {
                let ratio = if prev_max_health > 0.0 {
                    current_health / prev_max_health
                } else {
                    1.0
                };
                Some(max_health * ratio - current_health)
            }
            MaxHealthChangeType::AddCurrentHealthToo => Some(max_health - prev_max_health),
            MaxHealthChangeType::SameCurrentHealth => None,
            MaxHealthChangeType::FullyHeal => Some(max_health - current_health),
        };
        Ok(super::super::body_module::OwnerMaxHealthChange::Active { first_delta })
    }

    fn set_max_health(
        &mut self,
        max_health: f32,
        change_type: MaxHealthChangeType,
    ) -> BodyResult<()> {
        if let super::super::body_module::OwnerMaxHealthChange::Active {
            first_delta: Some(delta),
        } = self.begin_owner_max_health_change(max_health, change_type)?
        {
            self.internal_change_health(delta)?;
        }
        let now = self.get_health();
        if now > max_health {
            self.internal_change_health(max_health - now)?;
        }
        Ok(())
    }

    fn owner_particle_head(&self) -> Option<u32> {
        self.state
            .particle_systems
            .as_ref()
            .map(|node| node.particle_system_id)
    }
    fn remove_owner_particle_head(&mut self) {
        if let Some(node) = self.state.particle_systems.take() {
            self.state.particle_systems = node.next;
        }
    }
    fn record_owner_particle(&mut self, id: u32) {
        owner_effects::record_body_particle_system(&mut self.state, id);
    }

    fn set_front_crushed(&mut self, crushed: bool) -> BodyResult<()> {
        {
            let state = &mut self.state;
            state.front_crushed = crushed;
            Ok(())
        }
    }

    fn set_back_crushed(&mut self, crushed: bool) -> BodyResult<()> {
        {
            let state = &mut self.state;
            state.back_crushed = crushed;
            Ok(())
        }
    }

    fn apply_damage_scalar(&mut self, scalar: f32) -> BodyResult<()> {
        BodyModuleInterface::apply_damage_scalar(&mut self.base, scalar)
    }

    fn get_damage_scalar(&self) -> f32 {
        BodyModuleInterface::get_damage_scalar(&self.base)
    }

    fn change_health_for_borrowed_owner(
        &mut self,
        delta: f32,
        is_structure: bool,
    ) -> BodyResult<super::super::body_module::OwnerHealthTransition> {
        let mut changed_state = false;
        let mut effectively_dead = false;
        let floor = self.min_health_floor;
        // C++ ImmortalBody.cpp:34 — clamp delta before ActiveBody so we
        // never die and then un-die. attempt_damage calls this method
        // directly (no Rust virtual), so the floor lives here.
        let thresholds = match &self.definitions {
            Some(definitions) => definitions.thresholds(),
            None => global_data::read_safe().ok().map(|global| {
                (
                    global.unit_damaged_thresh,
                    global.unit_really_damaged_thresh,
                )
            }),
        };
        {
            let state = &mut self.state;
            // C++ ActiveBody::internalChangeHealth (ActiveBody.cpp:1195-1209)
            // owns health clamping, damage-state classification, and the
            // effectivelyDead observation. ImmortalBody supplies only the
            // pre-delta one-hit-point floor (ImmortalBody.cpp:31-37).
            let decision = generals_sim::object::body_damage::evaluate_internal_health_change(
                generals_sim::object::body_damage::InternalHealthChangeFacts {
                    current_health: state.current_health,
                    maximum_health: state.max_health,
                    classification_maximum_health: state.max_health,
                    delta,
                    delta_health_floor: (floor > 0.0).then_some(floor),
                    current_state: state.current_damage_state,
                    damage_thresholds: thresholds,
                    force_rubble: false,
                    under_construction: false,
                    is_structure,
                },
            );
            state.previous_health = decision.previous_health;
            state.current_health = decision.new_health;
            state.current_damage_state = decision.new_state;
            changed_state = decision.state_changed;
            effectively_dead = decision.effectively_dead;
        }

        Ok(super::super::body_module::OwnerHealthTransition {
            damage_state: self.get_damage_state(),
            changed_state,
            effectively_dead,
        })
    }

    fn internal_change_health(&mut self, delta: f32) -> BodyResult<()> {
        self.change_health_with_loading_state(delta, None)
    }

    fn set_indestructible(&mut self, indestructible: bool) -> BodyResult<()> {
        {
            let state = &mut self.state;
            state.indestructible = indestructible;
        }
        // C++ ActiveBody.cpp:1350-1384 — bridges mirror to towers.
        self.mirror_indestructible_to_bridge_towers(indestructible);
        Ok(())
    }

    fn is_indestructible(&self) -> bool {
        self.state.indestructible
    }

    fn evaluate_visual_condition(&mut self) -> BodyResult<()> {
        self.evaluate_visual_condition_with_loading_state(None)
    }

    fn update_body_particle_systems(&mut self) -> BodyResult<()> {
        self.delete_all_particle_systems()?;

        let aflame = if let Some(owner) = self.get_owner() {
            if let Ok(guard) = owner.try_read() {
                guard.test_status(ObjectStatusTypes::Aflame)
            } else {
                false
            }
        } else {
            false
        };
        for group in super::super::owner_health::body_particle_groups(aflame) {
            self.create_particle_systems(&group.prefix, &group.system, group.count)?;
        }

        Ok(())
    }
}
