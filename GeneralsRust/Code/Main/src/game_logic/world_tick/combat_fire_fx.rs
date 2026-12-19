//! Residual muzzle/impact spawn for the direct `update_combat` finalizer.
//!
//! Wave-3 moved named FireFX playback to `world_combat::play_dispatch_fire_fx`.
//! That path fail-closes when the weapon has no FireFX list. This file owns the
//! host residual registry entries the combat tests observe for nameless weapons.
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    /// Spawn host residual muzzle/impact when visual dispatch will not.
    ///
    /// C++ `Weapon.cpp:904-939`: `FXList::doFXPos` only when `getFireFX` /
    /// `getProjectileDetonateFX` is non-null. `play_dispatch_fire_fx` mirrors
    /// that (`selected_fx_name` empty → return). `Weapon.cpp:889` still calls
    /// `Drawable::handleWeaponFireFX` (`Drawable.cpp:4216`) when FXList is null
    /// so recoil/barrel run; the host `MuzzleFlash`/`BulletImpact` registry is
    /// the residual stand-in for that client fire cue.
    ///
    /// Named FireFX stays on the dispatch path (do not double-spawn).
    /// Stealth gate matches `Weapon.cpp:911-919` (pretend handled, no FX).
    pub(in super::super) fn spawn_residual_muzzle_when_dispatch_has_no_fire_fx(
        &mut self,
        suppress_fire_fx: bool,
        fire_fx: &str,
        det_fx: &str,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        fire_frame: u32,
        attacker_id: ObjectId,
        fire_target: Option<ObjectId>,
    ) {
        if suppress_fire_fx || !fire_fx.is_empty() {
            return;
        }
        let _ = self.combat_particles.spawn_weapon_fire_fx_named(
            muzzle_pos,
            impact_pos,
            fire_frame,
            attacker_id,
            fire_target,
            fire_fx,
            det_fx,
        );
    }

    /// C++ FlammableUpdate::stopBurningSound removeAudioEvent.
    pub(crate) fn stop_fire_spread_burning_sound(
        &mut self,
        object_id: ObjectId,
        pos: Vec3,
        sound_name: &str,
    ) {
        if sound_name.is_empty() {
            return;
        }
        self.queue_audio_event(
            AudioEventRequest::new(sound_name)
                .with_object(object_id)
                .with_position(pos)
                .stopping_object_loop(),
        );
    }

    /// Select the exact admitted Object definition for this world. Admission
    /// is explicit: an admitted catalog miss stays empty instead of falling
    /// through to the application AssetManager.
    fn receiving_particle_sys_bones(
        &self,
        template_name: &str,
        condition_bits: u128,
        object: Option<&Object>,
        particle_owner: &mut dyn crate::game_logic::combat_particles::ReceivingParticlePoseAccess,
    ) -> Vec<(String, String)> {
        if self.receiving_module_content.is_some() {
            self.receiving_object_definitions.as_ref().map_or_else(Vec::new, |definitions| {
                let mut identity = None;
                definitions.particle_sys_bones(template_name, condition_bits, |module_tag, has_transition| {
                    object.is_some_and(|object| {
                        let identity = identity
                            .get_or_insert_with(|| self.live_draw_playback_identity(object));
                        particle_owner.skips_host_state_particles(identity, module_tag, has_transition)
                    })
                })
            })
        } else {
            crate::game_logic::combat_particles::particle_sys_bones_for_template(
                template_name,
                condition_bits,
            )
        }
    }

    /// C++ `recalcBonesForClientParticleSystems` on create.
    pub(crate) fn spawn_particle_sys_bones_for_object(
        &mut self,
        object_id: ObjectId,
        particle_owner: &mut dyn crate::game_logic::combat_particles::ReceivingParticlePoseAccess,
    ) {
        let Some(obj) = self.objects.get(&object_id) else {
            return;
        };
        let bones = self.receiving_particle_sys_bones(
            &obj.template_name, obj.model_condition_bits, Some(obj), particle_owner,
        );
        let pos = obj.get_position();
        let model = obj
            .thing()
            .template
            .model_name_for_conditions(obj.model_condition_bits);
        let scale = obj.thing().template.asset_scale;
        let yaw = obj.get_orientation();
        let frame = self.frame;
        let pose = crate::game_logic::combat_particles::BodyAutoParticlePose::with_visibility(
            &model,
            scale,
            yaw,
            self.host_fx_object_is_shrouded(object_id.0),
        );
        let source = particle_owner
            .receiving_local_player_id()
            .or_else(|| self.local_player_id())
            .and_then(
                |player| match self.current_native_slave_source(object_id, player) {
                    Ok(source) => Some(source),
                    Err(error) => {
                        log::error!(
                            "receiving ParticleSysBone source unavailable for {:?}: {error}",
                            object_id
                        );
                        None
                    }
                },
            );
        self.combat_particles.sync_particle_sys_bones(
            frame,
            object_id,
            pos,
            &bones,
            pose,
            source.as_ref(),
            particle_owner,
        );
    }

    /// Keep ParticleSysBone and damaged-body fire/smoke attached to live objects.
    pub(crate) fn sync_live_state_particles(
        &mut self,
        particle_owner: &mut dyn crate::game_logic::combat_particles::ReceivingParticlePoseAccess,
    ) {
        let frame = self.frame;
        let receiving_active = self.receiving_module_content.is_some();
        let has_bone_poses = particle_owner.has_bone_pose_capability();
        let has_client_view = particle_owner.has_client_view();
        let can_cache_bones = !has_client_view && receiving_active;
        let local_player_hint = particle_owner
            .receiving_local_player_id()
            .or_else(|| self.local_player_id());
        let mut bone_systems = std::mem::take(&mut self.particle_bone_owners_scratch);
        self.combat_particles
            .fill_active_bone_systems_by_owner(&mut bone_systems);
        if !can_cache_bones && !self.particle_bone_sync_cache.is_empty() {
            self.particle_bone_sync_cache.clear();
        }
        let fx_local_player = self.local_player_id();
        let shroud_owner = self.world_services.shroud();
        let mut shroud_guard = None;
        for (&id, obj) in self.objects.registered() {
            // Contiguous hot-row prefilter: a template that authors no
            // ParticleSysBone in any DrawModule can never produce bones in
            // either the receiving or standalone enumeration, so with no
            // live owner-keyed bone systems the iteration below is provably
            // inert for this object (empty bones + empty owned hit the
            // "nothing authored" continue after needlessly building the sync
            // key, taking the shroud lock and probing the catalog). The bit
            // mirrors `has_particle_sys_bones` and the runtime template flag
            // is re-checked here, so the skip stays exact even if a rebind
            // mutates template flags after admission. Objects whose bit is
            // set (or whose row is missing) fall through to the exact legacy
            // checks unchanged.
            if self
                    .objects
                    .hot_identity_for(&id)
                    .is_some_and(|hot| {
                    hot.alive_status_bits
                        & (crate::game_logic::game_logic::hot_components::alive_bits::PARTICLE_BONES_ALWAYS
                            | crate::game_logic::game_logic::hot_components::alive_bits::PARTICLE_BONES_CONDITIONAL)
                        == 0
                })
                && (bone_systems.is_empty() || !bone_systems.contains_key(&id))
                && !obj.thing().template.has_particle_sys_bones
            {
                continue;
            }
            if receiving_active
                && obj.thing().template.receiving_object_definition.is_some()
                && (!obj.thing().template.has_particle_sys_bones
                    || (!has_bone_poses && !obj.thing().template.has_origin_particle_sys_bones)
                    || (obj.model_condition_bits == 0
                        && !obj.thing().template.has_default_particle_sys_bones))
                && (bone_systems.is_empty() || !bone_systems.contains_key(&id))
            {
                continue;
            }
            let pos = obj.get_position();
            let yaw = obj.get_orientation();
            let shrouded = match fx_local_player {
                Some(player) => {
                    let guard = shroud_guard.get_or_insert_with(|| {
                        shroud_owner
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                    });
                    guard
                        .get_host_object_shroud_status(player, id.0)
                        .is_some_and(|status| {
                            (status as u8)
                                >= generals_sim::object::ObjectShroudStatus::Fogged as u8
                        })
                }
                None => true,
            };
            let owned_count = bone_systems.get(&id).map_or(0, Vec::len);
            let sync_key = (
                obj.visual_object_generation,
                obj.model_condition_bits,
                [pos.x.to_bits(), pos.y.to_bits(), pos.z.to_bits()],
                yaw.to_bits(),
                shrouded,
                local_player_hint,
                owned_count,
            );
            if can_cache_bones
                && self.particle_bone_sync_cache.get(&id) == Some(&sync_key)
            {
                continue;
            }
            // Drop shroud lock before particle sync callbacks that may read shroud.
            shroud_guard = None;
            let bones = self.receiving_particle_sys_bones(
                &obj.template_name, obj.model_condition_bits, Some(obj), particle_owner,
            );
            let owned = bone_systems.remove(&id).unwrap_or_default();
            if bones.is_empty() && owned.is_empty() {
                if can_cache_bones {
                    self.particle_bone_sync_cache.insert(id, sync_key);
                }
                // Nothing authored and nothing live to retire.
                continue;
            }
            let template = &obj.thing().template;
            let model = template.model_name_for_conditions(obj.model_condition_bits);
            let pose = crate::game_logic::combat_particles::BodyAutoParticlePose::with_visibility(
                &model,
                template.asset_scale,
                yaw,
                shrouded,
            );
            let source = local_player_hint.and_then(
                |player| match self.current_native_slave_source(id, player) {
                    Ok(source) => Some(source),
                    Err(error) => {
                        log::error!(
                            "receiving ParticleSysBone source unavailable for {:?}: {error}",
                            id
                        );
                        None
                    }
                },
            );
            self.combat_particles.sync_particle_sys_bones_with_owned(
                frame,
                id,
                pos,
                &bones,
                pose,
                source.as_ref(),
                particle_owner,
                owned,
            );
            if can_cache_bones {
                // Re-read live count after sync so a freshly spawned bone count
                // matches the next frame's `owned_count`.
                let post_count = self
                    .combat_particles
                    .active_bone_system_count_for_owner(id);
                let mut stored_key = sync_key;
                stored_key.6 = post_count;
                self.particle_bone_sync_cache.insert(id, stored_key);
            }
        }
        self.particle_bone_owners_scratch = bone_systems;
        // ActiveBody replaces its auto particles at its own visual and
        // AFLAME callbacks, not by reconciling Body state each frame.
        self.combat_particles
            .follow_attached_body_particles_for(&self.objects);
    }
}

#[cfg(test)]
mod particle_sys_bone_owner_tests {
    use super::*;

    fn world_with_receiving_template(particle: &str) -> GameLogic {
        let source = format!(
            "Object SharedFxOwner\nDraw = W3DModelDraw OwnerDraw\nDefaultConditionState\nModel = SharedFxOwner.w3d\nParticleSysBone = fire {particle}\nEnd\nEnd\nEnd"
        );
        let content = crate::assets::ReceivingObjectContent::from_sources([(
            "owner-test.ini".to_owned(),
            source,
        )])
        .unwrap();
        let (modules, definitions) = content.into_parts();
        let mut world = GameLogic::new();
        world.receiving_module_content = Some(modules);
        world.receiving_object_definitions = Some(definitions);
        world
    }

    fn world_with_empty_receiving_template(name: &str) -> GameLogic {
        let content = crate::assets::ReceivingObjectContent::from_sources([(
            "owner-test-empty.ini".to_owned(),
            format!("Object {name}\nEnd"),
        )])
        .unwrap();
        let (modules, definitions) = content.into_parts();
        let mut world = GameLogic::new();
        world.receiving_module_content = Some(modules);
        world.receiving_object_definitions = Some(definitions);
        world
    }

    #[test]
    fn live_bone_lookup_uses_each_receiving_catalog_and_keeps_admitted_misses_empty() {
        let a = world_with_receiving_template("WorldAFire");
        let b = world_with_receiving_template("WorldBFire");
        assert_eq!(
            a.receiving_particle_sys_bones("SharedFxOwner", 0, None, &mut ()),
            vec![("fire".to_owned(), "WorldAFire".to_owned())]
        );
        assert_eq!(
            b.receiving_particle_sys_bones("SharedFxOwner", 0, None, &mut ()),
            vec![("fire".to_owned(), "WorldBFire".to_owned())]
        );
        assert!(a
            .receiving_particle_sys_bones("MissingInReceivingCatalog", 0, None, &mut ())
            .is_empty());
        let empty = world_with_empty_receiving_template("RepairVehiclesInAreaMarker");
        assert!(
            empty
                .receiving_particle_sys_bones("RepairVehiclesInAreaMarker", 0, None, &mut ())
                .is_empty(),
            "admitted empty definitions do not select legacy global or name fallback"
        );
    }

    #[test]
    fn live_body_particles_follow_only_registered_owners() {
        use crate::game_logic::combat_particles::CombatParticleKind;

        let mut world = world_with_empty_receiving_template("AttachedActor");
        let owner = ObjectId(16);
        let position = glam::Vec3::new(15.0, 4.0, 7.0);
        let offset = glam::Vec3::X;
        let mut actor = Object::new(ThingTemplate::new("AttachedActor"), owner, Team::USA);
        actor.set_position(position);
        let receipt = world.objects.admit_constructor_lookup(actor).unwrap();
        let particle = world
            .combat_particles
            .attach_named_to_object_local(
                owner,
                glam::Vec3::ZERO,
                0.0,
                offset,
                1,
                "DisabledEffectBinaryShower0",
                CombatParticleKind::DisableFx,
                None,
                &mut (),
            )
            .unwrap();

        world.sync_live_state_particles(&mut ());
        assert_eq!(
            world.combat_particles.get(particle).unwrap().position,
            offset,
        );

        world.objects.register_constructor_lookup(&receipt).unwrap();
        world.objects.suspend_ordinary_lookup_for_reset();
        assert!(world.objects.lookup(&owner).is_none());
        world.sync_live_state_particles(&mut ());
        assert_eq!(
            world.combat_particles.get(particle).unwrap().position,
            position + offset,
        );
    }
}
