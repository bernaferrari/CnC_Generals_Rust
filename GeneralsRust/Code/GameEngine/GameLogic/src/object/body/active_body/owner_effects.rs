use super::*;

pub(super) fn record_neutral_vehicle_sniped() {
    let __player_list_arc = player_list();
    let Ok(list) = __player_list_arc.read() else {
        return;
    };
    let Some(neutral) = list.get_neutral_player() else {
        return;
    };
    if let Ok(mut player) = neutral.write() {
        player.get_academy_stats_mut().record_vehicle_sniped();
    }
}

pub(super) fn record_cleared_garrison_for_object(victim: &Object) {
    victim.with_controlling_player_mut(|guard| {
        guard
            .get_academy_stats_mut()
            .record_cleared_garrisoned_building();
    });
}

pub(super) fn play_object_template_sound(
    owner: &Object,
    mut event: crate::common::audio::AudioEventRts,
) {
    if event.get_event_name().is_empty() {
        return;
    }
    event.set_object_id(owner.get_id());
    if let Some(audio) = TheAudio::of_object(owner) {
        audio.add_audio_event(&event);
    }
}

pub(super) fn play_voice_fear(owner: &Object) {
    let mut event = owner.get_template().get_voice_fear();
    if event.get_event_name().is_empty() {
        return;
    }
    let pos = *owner.get_position();
    event.set_position(&(pos.x, pos.y, pos.z));
    if let Some(index) = owner.with_controlling_player(|guard| guard.get_player_index()) {
        event.set_player_index(index as u32);
    }
    if let Some(audio) = TheAudio::of_object(owner) {
        audio.add_audio_event(&event);
    }
}

fn should_retaliate_against_aggressor(obj: &Object, damager: &Object) -> bool {
    if damager.is_airborne_target() {
        return false;
    }
    if damager.relationship_to(obj) != Relationship::Enemies {
        return false;
    }
    let max_dist = the_ai()
        .read()
        .ok()
        .map(|ai| ai.get_ai_data().max_retaliate_distance)
        .unwrap_or(210.0);
    let dist_sqr = ThePartitionManager::get_distance_squared(obj, damager, FROM_BOUNDING_SPHERE_2D);
    if dist_sqr > max_dist * max_dist {
        return false;
    }
    if obj.with_controlling_player(|g| g.get_player_type()) != Some(PlayerType::Human) {
        return false;
    }
    if obj.is_kind_of(KindOf::Drone) {
        return false;
    }
    true
}

fn should_retaliate(obj: &Object) -> bool {
    if obj.is_kind_of(KindOf::CannotRetaliate) || obj.is_kind_of(KindOf::Immobile) {
        return false;
    }
    if obj.is_kind_of(KindOf::Drone) {
        return false;
    }
    let Some(ai) = obj.get_ai() else {
        return false;
    };
    if !ai.is_idle() {
        return false;
    }
    if obj.test_status(ObjectStatusTypes::Stealthed)
        && !obj.test_status(ObjectStatusTypes::Detected)
    {
        return false;
    }
    if obj.test_status(ObjectStatusTypes::IsUsingAbility) {
        return false;
    }
    true
}

pub(super) fn retaliate_nearby_friends(
    victim: &Object,
    target: crate::modules::AiCommandTarget<'_>,
) {
    let damager = target.object;
    if !should_retaliate_against_aggressor(victim, damager) {
        return;
    }
    let friends_radius = the_ai()
        .read()
        .ok()
        .map(|ai| ai.get_ai_data().retaliate_friends_radius)
        .unwrap_or(120.0)
        + victim.get_geometry_info().get_bounding_circle_radius();
    let Some(partition) = ThePartitionManager::get() else {
        return;
    };
    let damager_id = damager.get_id();
    let victim_position = *victim.get_position();
    // The original query reads live positions. Both actors are already
    // available, and neither can respond as a nearby friend below.
    let candidates = partition.get_objects_in_range_with_borrowed_positions(
        &victim_position,
        friends_radius,
        &[
            (victim.get_id(), victim_position),
            (damager_id, *damager.get_position()),
        ],
    );
    for friend_id in candidates {
        if friend_id == victim.get_id() || friend_id == damager_id {
            continue;
        }
        let response = OBJECT_REGISTRY
            .with_object(friend_id, |them| {
                if them.is_off_map()
                    || them.relationship_to(victim) != Relationship::Allies
                    || !should_retaliate(them)
                    || them.is_kind_of(KindOf::Immobile)
                {
                    return None;
                }
                let ai = them.get_ai()?;
                let can_attack = matches!(
                    them.get_able_to_attack_specific_object(
                        AbleToAttackType::NewTarget,
                        damager,
                        CommandSourceType::FromAi,
                    ),
                    CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                );
                can_attack.then(|| (ai, *them.get_position()))
            })
            .flatten();
        if let Some((ai, position)) = response {
            // AI.h:555–561 passes the actual aggressor through this command.
            if let Ok(mut ai) = ai.try_lock() {
                let mut command = crate::ai::AiCommandParams::new(
                    crate::ai::AiCommandType::GuardRetaliate,
                    CommandSourceType::FromAi,
                );
                command.obj = Some(damager_id);
                command.pos = position;
                command.int_value = crate::weapon::NO_MAX_SHOTS_LIMIT;
                let _ = ai.execute_command_with_aim_target(&command, target);
            }
        }
    }
}

pub(super) fn record_body_particle_system(state: &mut ActiveBodyState, particle_system_id: u32) {
    let node = BodyParticleSystem {
        particle_system_id,
        next: state.particle_systems.take(),
    };
    state.particle_systems = Some(Box::new(node));
}

impl ActiveBody {
    /// Resolve an owning object handle if still alive.
    pub(super) fn get_owner(&self) -> Option<Arc<RwLock<Object>>> {
        // Wave 291: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        OBJECT_REGISTRY.get_object(self.owner_id)
    }

    /// C++ ActiveBody::setIndestructible mirrors the flag onto KINDOF_BRIDGE towers.
    pub(super) fn mirror_indestructible_to_bridge_towers(&mut self, indestructible: bool) {
        use crate::object::behavior::behavior_module::BridgeTowerType;
        let Some(owner) = self.get_owner() else {
            return;
        };
        let Ok(owner_guard) = owner.read() else {
            return;
        };
        if !owner_guard.is_kind_of(KindOf::Bridge) {
            return;
        }
        let mut tower_ids = Vec::new();
        for mut behavior in owner_guard.get_behavior_modules() {
            let Ok(mut guard) = behavior.access() else {
                continue;
            };
            if let Some(interface) = guard.get_bridge_behavior_interface() {
                for tower_type in [
                    BridgeTowerType::North,
                    BridgeTowerType::South,
                    BridgeTowerType::East,
                    BridgeTowerType::West,
                ] {
                    let id = interface.get_tower_id(tower_type);
                    if id != INVALID_ID {
                        tower_ids.push(id);
                    }
                }
                break;
            }
        }
        drop(owner_guard);
        for id in tower_ids {
            let _ = OBJECT_REGISTRY.with_object(id, |tower| {
                if let Some(body) = tower.get_body() {
                    if let Ok(mut body_guard) = body.lock() {
                        let _ = body_guard.set_indestructible(indestructible);
                    }
                }
            });
        }
    }

    fn for_each_damage_module_mut(
        &self,
        f: impl FnMut(&mut dyn crate::modules::DamageModuleInterface),
    ) {
        if let Some(owner) = self.get_owner() {
            Self::for_each_damage_module_mut_for_owner(&owner, f);
        }
    }

    fn for_each_damage_module_mut_for_owner(
        owner: &Arc<RwLock<Object>>,
        mut f: impl FnMut(&mut dyn crate::modules::DamageModuleInterface),
    ) {
        let behaviors = match owner.try_read() {
            Ok(owner_guard) => owner_guard.get_behavior_modules(),
            Err(_) => return,
        };

        for mut behavior in behaviors {
            if let Ok(mut behavior_guard) = behavior.access() {
                if let Some(damage_module) = behavior_guard.get_damage() {
                    f(damage_module);
                }
            }
        }
    }

    fn with_contain_module_for_owner(
        owner: &Arc<RwLock<Object>>,
        mut f: impl FnMut(&mut dyn crate::modules::ContainModuleInterface),
    ) {
        let contain = match owner.try_read() {
            Ok(owner_guard) => owner_guard.get_contain(),
            Err(_) => return,
        };
        if let Some(contain) = contain {
            if let Ok(mut contain_guard) = contain.lock() {
                f(&mut *contain_guard);
            }
        }
    }

    pub(super) fn notify_damage_modules_on_damage(&self, damage_info: &mut DamageInfo) {
        self.for_each_damage_module_mut(|damage_module| {
            if let Err(err) = damage_module.on_damage(damage_info) {
                log::trace!("ActiveBody damage callback failed: {err}");
            }
        });
    }

    pub(super) fn notify_damage_modules_on_healing(&self, damage_info: &mut DamageInfo) {
        self.for_each_damage_module_mut(|damage_module| {
            if let Err(err) = damage_module.on_healing(damage_info) {
                log::trace!("ActiveBody healing callback failed: {err}");
            }
        });
    }

    pub(super) fn notify_damage_modules_on_state_change(
        &self,
        damage_info: &DamageInfo,
        old_state: BodyDamageType,
        new_state: BodyDamageType,
    ) {
        if let Some(owner) = self.get_owner() {
            Self::notify_damage_state_for_owner(&owner, damage_info, old_state, new_state);
        }
    }

    pub(super) fn notify_damage_state_for_owner(
        owner: &Arc<RwLock<Object>>,
        damage_info: &DamageInfo,
        old_state: BodyDamageType,
        new_state: BodyDamageType,
    ) {
        Self::for_each_damage_module_mut_for_owner(owner, |damage_module| {
            if let Err(err) =
                damage_module.on_body_damage_state_change(damage_info, old_state, new_state)
            {
                log::trace!("ActiveBody body state callback failed: {err}");
            }
        });
        Self::with_contain_module_for_owner(owner, |contain_module| {
            if let Err(err) =
                contain_module.on_body_damage_state_change(damage_info, old_state, new_state)
            {
                log::trace!("ActiveBody contain body state callback failed: {err}");
            }
        });
    }

    /// Resolve an owning object handle for external callers.
    pub fn owner_handle(&self) -> Option<Arc<RwLock<Object>>> {
        // Wave 291: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        OBJECT_REGISTRY.get_object(self.owner_id)
    }

    /// Internal method to add subdual damage
    fn internal_add_subdual_damage(&mut self, delta: f32) -> BodyResult<()> {
        let cap = self.with_module_data(|data| data.subdual_damage_cap);
        {
            let state = &mut self.state;
            state.current_subdual_damage += delta;
            state.current_subdual_damage = state.current_subdual_damage.min(cap);
            Ok(())
        }
    }

    /// Delete all particle systems
    pub(super) fn delete_all_particle_systems(&mut self) -> BodyResult<()> {
        if let Some(ps_manager) = TheParticleSystemManager::get() {
            {
                let state = &self.state;
                let mut cursor = state.particle_systems.as_ref();
                while let Some(system) = cursor {
                    ps_manager.destroy_particle_system(system.particle_system_id);
                    cursor = system.next.as_ref();
                }
            }
        }

        {
            let state = &mut self.state;
            state.particle_systems = None;
            Ok(())
        }
    }

    /// Create particle systems for visual effects
    pub(super) fn create_particle_systems(
        &mut self,
        bone_base_name: &str,
        system_template: &str,
        max_systems: i32,
    ) -> BodyResult<()> {
        if system_template.is_empty() || max_systems <= 0 {
            return Ok(());
        }

        let Some(owner) = self.get_owner() else {
            return Ok(());
        };
        let Ok(owner_guard) = owner.read() else {
            return Ok(());
        };
        // C++ ActiveBody.cpp:963-969. MAX_BONES is 16. maxSystems only limits
        // how many systems are spawned, not how many bones are queried.
        const MAX_BONES: usize = 16;
        let bone_positions = owner_guard.get_multi_logical_bone_position(bone_base_name, MAX_BONES);
        drop(owner_guard);

        let num_bones = bone_positions.len();
        if num_bones == 0 {
            return Ok(());
        }
        let target_count = usize::min(max_systems as usize, num_bones);

        let Some(ps_manager) = TheParticleSystemManager::get() else {
            return Ok(());
        };

        let mut used_bone_indices = vec![false; num_bones];
        let mut spawned_ids = Vec::with_capacity(target_count);

        for i in 0..target_count {
            let slot_hi = (target_count - i - 1) as i32;
            let pick = crate::system::engine_stores::active_services()
                .client_random_value(0, slot_hi) as usize;

            let mut selected_index = None;
            let mut free_count = 0usize;
            for (idx, used) in used_bone_indices.iter().enumerate() {
                if *used {
                    continue;
                }
                if free_count == pick {
                    selected_index = Some(idx);
                    break;
                }
                free_count += 1;
            }

            let Some(bone_index) = selected_index else {
                continue;
            };
            used_bone_indices[bone_index] = true;

            let Some(system_id) = ps_manager.create_particle_system(Some(system_template)) else {
                continue;
            };

            ps_manager.set_particle_system_position(system_id, &bone_positions[bone_index]);
            ps_manager.attach_particle_system_to_object(system_id, self.owner_id);

            spawned_ids.push(system_id);
        }

        {
            let state = &mut self.state;
            for system_id in spawned_ids {
                record_body_particle_system(state, system_id);
            }
            Ok(())
        }
    }

    /// Check if this body can be subdued
    pub fn can_be_subdued(&self) -> bool {
        generals_sim::object::body_damage::active_body_can_be_subdued(
            self.with_module_data(|data| data.subdual_damage_cap),
        )
    }

    /// Check if this body is currently subdued
    pub fn is_subdued(&self) -> bool {
        {
            let state = &self.state;
            generals_sim::object::body_damage::active_body_is_subdued(
                state.max_health,
                state.current_subdual_damage,
            )
        }
    }

    /// Handle subdual state change
    pub fn on_subdual_change(&mut self, is_now_subdued: bool) -> BodyResult<()> {
        if let Some(owner) = self.get_owner() {
            if let Ok(mut obj) = owner.write() {
                if !obj.is_kind_of(crate::common::KindOf::Projectile) {
                    if is_now_subdued {
                        // C++ ActiveBody.cpp:1258 setDisabled(DISABLED_SUBDUED)
                        // is setDisabledUntil(type, FOREVER) (Object.cpp:2044-2047):
                        // routes through the special-power pause, rider and
                        // spawn-slave propagation that plain set_disabled skips.
                        obj.set_disabled_until(
                            crate::common::DisabledType::DisabledSubdued,
                            game_engine::common::game_common::FOREVER,
                        );
                        if let Some(contain) = obj.get_contain() {
                            if let Ok(mut contain_guard) = contain.lock() {
                                let _ = contain_guard
                                    .order_all_passengers_to_idle(CommandSourceType::FromAi);
                            }
                        }
                    } else {
                        obj.clear_disabled(crate::common::DisabledType::DisabledSubdued);
                        if obj.is_kind_of(crate::common::KindOf::FSInternetCenter) {
                            if let Some(contain) = obj.get_contain() {
                                if let Ok(mut contain_guard) = contain.lock() {
                                    let _ = contain_guard.order_all_passengers_to_hack_internet(
                                        CommandSourceType::FromAi,
                                    );
                                }
                            }
                        }
                    }
                } else if is_now_subdued {
                    for mut behavior in obj.get_behavior_modules() {
                        if let Ok(mut behavior_guard) = behavior.access() {
                            if let Some(projectile) =
                                behavior_guard.get_projectile_update_interface()
                            {
                                projectile.projectile_now_jammed();
                                break;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
