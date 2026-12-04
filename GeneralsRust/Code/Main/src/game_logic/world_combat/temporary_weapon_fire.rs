//! Live `FireWeaponWhenDamagedBehavior` / `FireWeaponWhenDeadBehavior` fire.
//!
//! C++: `FireWeaponWhenDamagedBehavior.cpp:147-241`,
//! `FireWeaponWhenDeadBehavior.cpp:60-94`.

use super::super::*;
use super::temporary_weapon_status::promote_temporary_weapon_status;
use generals_sim::object::BodyDamageType;
use crate::game_logic::host_temporary_weapon_behavior::{
    FireWeaponBodyDamageState, FireWeaponWhenDamagedWeaponRole, TemporaryWeaponRuntimeKey,
    TemporaryWeaponStatus,
};

impl GameLogic {
    pub(in super::super) fn execute_temporary_weapon_on_damage(
        &mut self,
        source: ObjectId,
        actual_damage: f32,
        damage_type_ordinal: u32,
    ) -> generals_sim::GameLogicResult<u32> {
        self.execute_temporary_weapon_on_damage_with_effects(
            source,
            actual_damage,
            damage_type_ordinal,
            &mut Default::default(),
        )
    }

    pub(in super::super) fn execute_temporary_weapon_on_damage_with_effects(
        &mut self,
        source: ObjectId,
        actual_damage: f32,
        damage_type_ordinal: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        // C++ Object::onDamage delivers to every damage module; leftover
        // FireWeaponWhenDamagedBehavior::on_damage fires each instance whose
        // reaction weapon is READY_TO_FIRE. Do not stop at the first ready.
        let Some(object) = self.objects.get(&source) else {
            return Ok(0);
        };
        let identity = self.live_draw_playback_identity(object);
        let modules: Vec<_> = object
            .temporary_weapon_runtime
            .damaged
            .iter()
            .map(|runtime| runtime.module_source_index)
            .collect();
        let mut hits = 0u32;
        for module in modules {
            if !self
                .objects
                .get(&source)
                .is_some_and(|object| self.live_draw_playback_identity(object) == identity)
            {
                break;
            }
            hits = hits.saturating_add(self.execute_temporary_weapon_damage_slot_with_effects(
                source,
                module,
                actual_damage,
                damage_type_ordinal,
                effects,
            )?);
        }
        Ok(hits)
    }

    /// One actual authored DamageModule slot; shared by the complete weapon
    /// walk and the interleaved Minefield/weapon callback walk.
    pub(in crate::game_logic) fn execute_temporary_weapon_damage_slot_with_effects(
        &mut self,
        source: ObjectId,
        module: u32,
        actual_damage: f32,
        damage_type_ordinal: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        let Some(object) = self.objects.get(&source) else {
            return Ok(0);
        };
        let identity = self.live_draw_playback_identity(object);
        let plans = self.damaged_reaction_plan_for_module(
            source,
            actual_damage,
            damage_type_ordinal,
            Some(module),
        );
        let mut hits = 0u32;
        for plan in plans {
            if !self
                .objects
                .get(&source)
                .is_some_and(|object| self.live_draw_playback_identity(object) == identity)
            {
                break;
            }
            hits = hits.saturating_add(
                self.force_fire_temporary_runtime_with_effects(source, plan, effects)?,
            );
        }
        Ok(hits)
    }

    pub(in super::super) fn execute_temporary_weapon_continuous(
        &mut self,
        source: ObjectId,
    ) -> generals_sim::GameLogicResult<u32> {
        self.execute_temporary_weapon_continuous_with_effects(source, &mut Default::default())
    }

    pub(in super::super) fn execute_temporary_weapon_continuous_with_effects(
        &mut self,
        source: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        // Each update observes Body/upgrade state after the preceding module's
        // synchronous fire callbacks (FireWeaponWhenDamagedBehavior.cpp:208).
        let Some(object) = self.objects.get(&source) else { return Ok(0); };
        // First visual capture can assign a generation to an unstamped live
        // object. The stable birth token, not that lazy stamp, identifies it.
        let identity = object.visual_draw_identity_token.clone();
        let epoch = self.visual_world_epoch;
        let modules: Vec<_> = object.temporary_weapon_runtime.damaged.iter()
            .map(|runtime| runtime.module_source_index).collect();
        let mut hits = 0u32;
        for module in modules {
            if self.visual_world_epoch != epoch || !self.objects.get(&source)
                .is_some_and(|object| std::sync::Arc::ptr_eq(&identity, &object.visual_draw_identity_token))
            {
                break;
            }
            for plan in self.damaged_continuous_plan_for_module(source, Some(module)) {
                hits = hits.saturating_add(
                    self.force_fire_temporary_runtime_with_effects(source, plan, effects)?,
                );
            }
        }
        Ok(hits)
    }

    pub(in super::super) fn execute_temporary_weapon_on_die(&mut self, source: ObjectId) -> generals_sim::GameLogicResult<u32> {
        self.execute_temporary_weapon_on_die_with_effects(source, &mut Default::default())
    }

    pub(in super::super) fn execute_temporary_weapon_on_die_with_effects(
        &mut self,
        source: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        let specs = self.dead_ephemeral_specs(source);
        if specs.is_empty() {
            return Ok(0);
        }
        let mut hits = 0u32;
        let mut fired = false;
        for spec in specs {
            if let Some(fired_hits) =
                self.create_and_fire_temp_weapon_with_effects(source, &spec, effects)?
            {
                fired = true;
                hits = hits.saturating_add(fired_hits);
            }
        }
        // The legacy pending-death adapter can revisit the same object.
        // Authored die declarations have independent callback receipts instead.
        if fired {
            if let Some(object) = self.objects.get_mut(&source) {
                object.fire_weapon_when_dead_fired = true;
            }
        }
        Ok(hits)
    }


    pub(in super::super) fn execute_temporary_weapon_die_slot_with_effects(
        &mut self,
        source: ObjectId,
        source_index: usize,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        let specs = self.dead_ephemeral_specs_for(source, Some(source_index), Some(death_type));
        let mut hits = 0;
        for spec in specs
            .into_iter()
            .filter(|spec| spec.module_source_index as usize == source_index)
        {
            if let Some(count) =
                self.create_and_fire_temp_weapon_with_effects(source, &spec, effects)?
            {
                hits += count;
            }
        }
        Ok(hits)
    }

    pub(in super::super) fn fire_temporary_weapons_for_pending_deaths(&mut self) -> generals_sim::GameLogicResult<()> {
        self.fire_temporary_weapons_for_pending_deaths_with_effects(&mut Default::default())
    }

    pub(in super::super) fn fire_temporary_weapons_for_pending_deaths_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, object)| {
                ((object.status.destroyed || object.health.current <= 0.0)
                    && object.thing().template.native_die_declarations.is_none())
                .then_some(*id)
            })
            .collect();
        for id in ids {
            self.execute_temporary_weapon_on_die_with_effects(id, effects)?;
        }
        Ok(())
    }
    /// FireWeaponUpdate owns a private Weapon, independent of Object's slots.
    /// The native lifecycle walker calls this at the declaration's position.
    pub(in crate::game_logic) fn tick_native_fire_weapon_update_with_effects(
        &mut self,
        source: ObjectId,
        index: usize,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::native_lifecycle::NativeLifecycleState;
        use crate::game_logic::native_lifecycle_definition::NativeLifecycleKind;
        use crate::game_logic::host_temporary_weapon_behavior::{
            FireWeaponWhenDeadEphemeralWeaponSpec, TemporaryWeaponSlot,
        };
        let Some(object) = self.objects.get_mut(&source) else { return Ok(()); };
        if object.status.under_construction { return Ok(()); }
        let last_shot = (0..3)
            .filter_map(|slot| object.weapon_slot(slot).map(|weapon| weapon.last_fire_frame))
            .max().unwrap_or(0);
        let identity = object.visual_draw_identity_token.clone();
        let Some(runtime) = object.native_lifecycle.as_mut() else { return Ok(()); };
        let Some(NativeLifecycleKind::FireWeapon(definition)) =
            runtime.definitions.get(index).map(|definition| &definition.kind)
        else { return Ok(()); };
        if definition.exclusive_delay > 0
            && self.frame < last_shot.wrapping_add(definition.exclusive_delay)
        {
            return Ok(());
        }
        let Some(NativeLifecycleState::FireWeapon { initial_delay_frame, weapon: Some(weapon) }) =
            runtime.states.get_mut(index)
        else { return Ok(()); };
        if self.frame < *initial_delay_frame
            || promote_temporary_weapon_status(weapon, self.frame) != TemporaryWeaponStatus::ReadyToFire
        {
            return Ok(());
        }
        let spec = FireWeaponWhenDeadEphemeralWeaponSpec {
            module_source_index: weapon.key.module_source_index,
            weapon_template_name: weapon.weapon_template_name.clone(),
            weapon_slot: TemporaryWeaponSlot::Primary,
        };
        let mut fire_state = (weapon.current_barrel, weapon.suspend_fx_frame, weapon.ammo_in_clip);
        let Some(mut fields) = self.temporary_weapon_fields(&spec.weapon_template_name) else { return Ok(()); };
        // Weapon.cpp:2577-2582 compares the private Weapon cursor with the
        // current PRIMARY Drawable barrel topology before every accepted
        // shot. Main keeps that validated topology on the object slots; the
        // private FireWeaponUpdate Weapon still uses PRIMARY_WEAPON.
        let primary_barrel_count = self.objects.get(&source)
            .and_then(|object| object.weapon_barrel_state_for_slot(0))
            .map_or(1, |state| state.barrel_count);
        if let Some(NativeLifecycleState::FireWeapon { weapon: Some(weapon), .. }) = self
            .objects.get_mut(&source)
            .and_then(|object| object.native_lifecycle.as_mut())
            .and_then(|runtime| runtime.states.get_mut(index))
        {
            if primary_barrel_count == 0
                || weapon.current_barrel >= i32::from(primary_barrel_count)
            {
                weapon.current_barrel = 0;
                weapon.num_shots_for_current_barrel = fields.defaults.shots_per_barrel;
            }
            fire_state = (weapon.current_barrel, weapon.suspend_fx_frame, weapon.ammo_in_clip);
        }
        // Weapon.cpp:2480-2490 latches Leech Range before fireWeaponTemplate;
        // the private FireWeaponUpdate Weapon retains that bit just like a
        // damaged-behavior Weapon does.
        if fields.defaults.leech_range_weapon {
            if let Some(NativeLifecycleState::FireWeapon { weapon: Some(weapon), .. }) = self
                .objects.get_mut(&source)
                .and_then(|object| object.native_lifecycle.as_mut())
                .and_then(|runtime| runtime.states.get_mut(index))
            {
                weapon.leech_weapon_range_active = true;
            }
        }
        let rule = self.weapon_definitions.as_ref()
            .and_then(|catalog| catalog.get(&spec.weapon_template_name.to_ascii_lowercase()))
            .cloned();
        let mut bonus = generals_sim::weapon::WeaponBonus::new();
        if let (Some(object), Some(rule)) = (self.objects.get(&source), rule.as_ref()) {
            let rate = self.receiving_weapon_bonus_fields(object, Some(rule)).2;
            bonus.set_field(generals_sim::weapon::WeaponBonusField::RateOfFire, rate);
        }
        // Weapon.cpp:2584-2609 consumes one unused ScatterTarget index before
        // fireWeaponTemplate and aims at that table position, snapped to raw
        // terrain ground. FireWeaponUpdate already passes a coordinate victim
        // (its own feet), so no victim identity is lost here.
        let scatter_targets = rule.as_ref().map(|rule| {
            rule.scatter_targets.iter().map(|point| (point.x, point.y)).collect::<Vec<_>>()
        }).unwrap_or_else(|| {
            crate::game_logic::weapon_bootstrap::host_scatter_targets_for_weapon_name(
                &spec.weapon_template_name,
            )
        });
        let scatter_scalar = rule.as_ref().map(|rule| rule.scatter_target_scalar)
            .unwrap_or_else(|| {
                crate::game_logic::weapon_bootstrap::host_scatter_target_scalar_for_weapon_name(
                    &spec.weapon_template_name,
                )
            });
        let source_position = self.objects.get(&source).map(|object| object.get_position());
        let scatter_offset = self.objects.get_mut(&source)
            .and_then(|object| object.native_lifecycle.as_mut())
            .and_then(|runtime| runtime.states.get_mut(index))
            .and_then(|state| match state {
                NativeLifecycleState::FireWeapon { weapon: Some(weapon), .. } => Some(weapon),
                _ => None,
            })
            .and_then(|weapon| {
                if weapon.scatter_targets_unused.is_empty() {
                    return None;
                }
                let last = weapon.scatter_targets_unused.len() as i32 - 1;
                let pick = self.logic_random.next_int(0, last) as usize;
                let target_index = weapon.scatter_targets_unused.swap_remove(pick) as usize;
                scatter_targets.get(target_index)
                    .map(|(x, y)| (x * scatter_scalar, y * scatter_scalar))
            });
        let scatter_target_position = scatter_offset.and_then(|(x, z)| {
            source_position.map(|mut position| {
                position.x += x;
                position.z += z;
                position.y = self.raw_terrain_ground_height_at(position);
                position
            })
        });
        if self.fire_named_temporary_at_with_owned_state(
            source, &spec, Some(fire_state), None, scatter_target_position, effects,
        )?.is_none() {
            return Ok(());
        }
        if let Some(rule) = rule {
            if fire_state.2 > 1 {
                fields.delay_between_shots =
                    crate::game_logic::weapon_bootstrap::weapon_delay_between_shots(
                        &rule, &bonus, Some(&self.logic_random),
                    ).max(0) as u32;
            } else {
                fields.defaults.clip_reload_frames = rule.get_clip_reload_time(&bonus).max(0) as u32;
            }
        }
        let Some(object) = self.objects.get_mut(&source) else { return Ok(()); };
        if !std::sync::Arc::ptr_eq(&identity, &object.visual_draw_identity_token) { return Ok(()); }
        let share_weapon_reload_time = object.thing().template.share_weapon_reload_time;
        if let Some(NativeLifecycleState::FireWeapon { weapon: Some(weapon), .. }) =
            object.native_lifecycle.as_mut().and_then(|runtime| runtime.states.get_mut(index))
        {
            super::temporary_weapon_status::apply_private_fire_mutation(weapon, fields, self.frame);
            // Weapon.cpp:2655-2665 and 1898-1909 propagate the private
            // Weapon's post-fire deadline to the object's real WeaponSet when
            // ShareWeaponReloadTime is authored.
            if share_weapon_reload_time {
                let reloading = weapon.status == TemporaryWeaponStatus::ReloadingClip;
                if reloading || weapon.status == TemporaryWeaponStatus::BetweenFiringShots {
                    let deadline = weapon.when_we_can_fire_again;
                    for slot in 0..3 {
                        if let Some(slot_weapon) = object.weapon_slot_mut(slot) {
                            slot_weapon.next_fire_frame = deadline;
                            slot_weapon.frame_clock_active = true;
                            slot_weapon.reloading_clip = reloading;
                            slot_weapon.frame_clock_status = if reloading {
                                generals_sim::weapon::WeaponFireStatus::ReloadingClip
                            } else {
                                generals_sim::weapon::WeaponFireStatus::BetweenFiringShots
                            };
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(in super::super) fn damaged_reaction_plan(
        &mut self,
        source: ObjectId,
        actual_damage: f32,
        damage_type_ordinal: u32,
    ) -> Vec<TemporaryWeaponRuntimeKey> {
        self.damaged_reaction_plan_for_module(source, actual_damage, damage_type_ordinal, None)
    }

    fn damaged_reaction_plan_for_module(
        &mut self,
        source: ObjectId,
        actual_damage: f32,
        damage_type_ordinal: u32,
        source_index: Option<u32>,
    ) -> Vec<TemporaryWeaponRuntimeKey> {
        let Some((object_tags, player_tags)) = self.fire_when_owned_upgrade_tags(source) else {
            return Vec::new();
        };
        let Some(object) = self.objects.get_mut(&source) else {
            return Vec::new();
        };
        let body = body_state_of(object);
        let logic_frame = self.frame;
        let owned = owned_upgrade_tag_refs(&object_tags, &player_tags);
        let mut chosen = Vec::new();
        for (runtime, metadata) in object.damaged_temporary_weapon_instances_mut() {
            if source_index.is_some_and(|index| index != metadata.module_source_index) {
                continue;
            }
            // StartsActive is applied by construction, not every callback.
            // Conflicts prevent a new upgrade; unlike onDie, onDamage does
            // not veto an already-active UpgradeMux (C++ .h:137, .cpp:149).
            if !runtime.upgrade_executed
                && !metadata.upgrade_mux.conflicts_with_owned(&owned)
                && metadata.upgrade_mux.triggered_by_owned(&owned)
            {
                runtime.upgrade_executed = true;
            }
            if !runtime.upgrade_executed {
                continue;
            }
            if !metadata.damage_types.contains_ordinal(damage_type_ordinal) {
                continue;
            }
            if actual_damage < metadata.damage_amount {
                continue;
            }
            let role = reaction_role(body);
            let key = TemporaryWeaponRuntimeKey {
                module_source_index: runtime.module_source_index,
                role,
            };
            let Some(weapon) = runtime.weapon_mut(key) else {
                continue;
            };
            if promote_temporary_weapon_status(weapon, logic_frame)
                == TemporaryWeaponStatus::ReadyToFire
            {
                chosen.push(key);
            }
        }
        chosen
    }

    pub(in super::super) fn damaged_continuous_plan(
        &mut self,
        source: ObjectId,
    ) -> Vec<TemporaryWeaponRuntimeKey> {
        self.damaged_continuous_plan_for_module(source, None)
    }

    fn damaged_continuous_plan_for_module(
        &mut self,
        source: ObjectId,
        source_index: Option<u32>,
    ) -> Vec<TemporaryWeaponRuntimeKey> {
        let Some((object_tags, player_tags)) = self.fire_when_owned_upgrade_tags(source) else {
            return Vec::new();
        };
        let Some(object) = self.objects.get_mut(&source) else {
            return Vec::new();
        };
        let body = body_state_of(object);
        let logic_frame = self.frame;
        let owned = owned_upgrade_tag_refs(&object_tags, &player_tags);
        let mut chosen = Vec::new();
        for (runtime, metadata) in object.damaged_temporary_weapon_instances_mut() {
            if source_index.is_some_and(|index| index != metadata.module_source_index) {
                continue;
            }
            if !runtime.upgrade_executed
                && !metadata.upgrade_mux.conflicts_with_owned(&owned)
                && metadata.upgrade_mux.triggered_by_owned(&owned)
            {
                runtime.upgrade_executed = true;
            }
            if !runtime.upgrade_executed {
                continue;
            }
            let role = continuous_role(body);
            let key = TemporaryWeaponRuntimeKey {
                module_source_index: runtime.module_source_index,
                role,
            };
            let Some(weapon) = runtime.weapon_mut(key) else {
                continue;
            };
            if promote_temporary_weapon_status(weapon, logic_frame)
                == TemporaryWeaponStatus::ReadyToFire
            {
                chosen.push(key);
            }
        }
        chosen
    }

    fn fire_when_owned_upgrade_tags(&self, source: ObjectId) -> Option<(Vec<String>, Vec<String>)> {
        let object = self.objects.get(&source)?;
        let object_tags = object.applied_upgrades.iter().cloned().collect();
        let player_tags = object
            .owner_player_id
            .and_then(|pid| self.players.get(&pid))
            .map(|p| p.completed_upgrades.iter().cloned().collect())
            .unwrap_or_default();
        Some((object_tags, player_tags))
    }

    pub(in super::super) fn dead_ephemeral_specs(
        &mut self,
        source: ObjectId,
    ) -> Vec<crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadEphemeralWeaponSpec>
    {
        self.dead_ephemeral_specs_for(source, None, None)
    }

    fn dead_ephemeral_specs_for(
        &mut self,
        source: ObjectId,
        source_index: Option<usize>,
        death_type: Option<crate::game_logic::host_usa_pilot::HostDeathType>,
    ) -> Vec<crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadEphemeralWeaponSpec>
    {
        let Some(object) = self.objects.get(&source) else {
            return Vec::new();
        };
        if object.status.under_construction
            || (source_index.is_none() && object.fire_weapon_when_dead_fired)
        {
            return Vec::new();
        }
        let death_ordinal = u32::from(death_type.unwrap_or(object.status.death_type).ordinal());
        let veterancy_ordinal = object.experience.level as u32;
        let statuses = object.object_status_mask_for_queries();
        let Some((object_tags, player_tags)) = self.fire_when_owned_upgrade_tags(source) else {
            return Vec::new();
        };
        let Some(object) = self.objects.get_mut(&source) else {
            return Vec::new();
        };
        let owned = owned_upgrade_tag_refs(&object_tags, &player_tags);
        let mut specs = Vec::new();
        for (runtime, metadata) in object.dead_temporary_weapon_instances_mut() {
            if source_index.is_some_and(|index| metadata.module_source_index as usize != index) {
                continue;
            }
            if !runtime.upgrade_executed
                && !metadata.upgrade_mux.conflicts_with_owned(&owned)
                && metadata.upgrade_mux.triggered_by_owned(&owned)
            {
                runtime.upgrade_executed = true;
            }
            if !runtime.upgrade_executed {
                continue;
            }
            if !metadata.die_mux_allows(death_ordinal, veterancy_ordinal, statuses) {
                continue;
            }
            if metadata.upgrade_mux.conflicts_with_owned(&owned) {
                continue;
            }
            // C++ each FireWeaponWhenDead module onDie independently.
            if let Some(spec) = metadata.ephemeral_weapon_spec() {
                specs.push(spec);
            }
        }
        specs
    }
}

fn body_state_of(object: &Object) -> FireWeaponBodyDamageState {
    // CPP FireWeaponWhenDamagedBehavior.cpp163/209 observes the Body state,
    // including SAME_CURRENT max-health changes that have not reclassified it.
    match object.body_damage_state {
        BodyDamageType::Pristine => FireWeaponBodyDamageState::Pristine,
        BodyDamageType::Damaged => FireWeaponBodyDamageState::Damaged,
        BodyDamageType::ReallyDamaged => FireWeaponBodyDamageState::ReallyDamaged,
        BodyDamageType::Rubble => FireWeaponBodyDamageState::Rubble,
    }
}

const fn reaction_role(body: FireWeaponBodyDamageState) -> FireWeaponWhenDamagedWeaponRole {
    match body {
        FireWeaponBodyDamageState::Pristine => FireWeaponWhenDamagedWeaponRole::ReactionPristine,
        FireWeaponBodyDamageState::Damaged => FireWeaponWhenDamagedWeaponRole::ReactionDamaged,
        FireWeaponBodyDamageState::ReallyDamaged => {
            FireWeaponWhenDamagedWeaponRole::ReactionReallyDamaged
        }
        FireWeaponBodyDamageState::Rubble => FireWeaponWhenDamagedWeaponRole::ReactionRubble,
    }
}

const fn continuous_role(body: FireWeaponBodyDamageState) -> FireWeaponWhenDamagedWeaponRole {
    match body {
        FireWeaponBodyDamageState::Pristine => FireWeaponWhenDamagedWeaponRole::ContinuousPristine,
        FireWeaponBodyDamageState::Damaged => FireWeaponWhenDamagedWeaponRole::ContinuousDamaged,
        FireWeaponBodyDamageState::ReallyDamaged => {
            FireWeaponWhenDamagedWeaponRole::ContinuousReallyDamaged
        }
        FireWeaponBodyDamageState::Rubble => FireWeaponWhenDamagedWeaponRole::ContinuousRubble,
    }
}

fn owned_upgrade_tag_refs<'a>(
    object_tags: &'a [String],
    player_tags: &'a [String],
) -> Vec<&'a str> {
    object_tags
        .iter()
        .chain(player_tags.iter())
        .map(|s| s.as_str())
        .collect()
}
