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
    pub(in super::super) fn spawn_muzzle_when_dispatch_has_no_fire_fx(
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

    /// A missing row in an admitted world never falls through to the
    /// application catalog. Borrow the Draw rows while the registry mutates.
    fn receiving_particle_sys_bones<'a>(
        definitions: Option<&'a crate::assets::ReceivingObjectDefinitions>,
        selections: &mut crate::assets::ParticleSelections<'a>,
        template_name: &str,
        condition_bits: u128,
        mut skip_module: impl FnMut(&str, bool) -> bool,
    ) -> std::borrow::Cow<'a, [(String, String)]> {
        definitions.map_or_else(Default::default, |catalog| {
            catalog.particle_sys_bones(selections, template_name, condition_bits, &mut skip_module)
        })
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
        let definitions = self.receiving_object_definitions.as_ref();
        let mut selections = crate::assets::ParticleSelections::default();
        // Existing emitters must receive their final stop even after losing
        // the last eligible state. Unknown or freshly changed rows always run.
        let wanted = if receiving_active && bone_systems.is_empty() {
            Self::STATE_PARTICLES
        } else {
            0
        };
        for (&id, obj) in self.objects.candidates(wanted) {
            if receiving_active
                && obj.thing().template.receiving_object_definition.is_some()
                && (!obj.thing().template.has_particle_sys_bones
                    || (!has_bone_poses && !obj.thing().template.has_origin_particle_sys_bones)
                    || (obj.model_condition_bits == 0
                        && !obj.thing().template.has_default_particle_sys_bones)
                    || (!obj.thing().template.has_default_particle_sys_bones
                        && (obj.model_condition_bits
                            & obj.thing().template.particle_sys_bone_condition_mask)
                            == 0))
                && (bone_systems.is_empty() || !bone_systems.contains_key(&id))
            {
                continue;
            }
            let mut select_bones = |receiver: &mut dyn crate::game_logic::combat_particles::ReceivingParticlePoseAccess| {
                if !receiving_active {
                    return std::borrow::Cow::Owned(
                        crate::game_logic::combat_particles::particle_sys_bones_for_template(
                            &obj.template_name, obj.model_condition_bits,
                        ),
                    );
                }
                let mut identity = None;
                Self::receiving_particle_sys_bones(
                    definitions,
                    &mut selections,
                    &obj.template_name,
                    obj.model_condition_bits,
                    |module_tag, transition| {
                        let key = identity.get_or_insert_with(|| {
                            Self::live_draw_playback_identity_in_world(
                                &self.live_draw_playback_world, self.visual_world_epoch, obj,
                            )
                        });
                        receiver.skips_host_state_particles(key, module_tag, transition)
                    },
                )
            };
            let pos = obj.get_position();
            let yaw = obj.get_orientation();
            // Without the bone cache the scan runs anyway; do it before the
            // shroud query so empty objects never take the shroud lock.
            let pre_scanned = if can_cache_bones {
                None
            } else {
                let bones = select_bones(particle_owner);
                let owned = bone_systems.remove(&id).unwrap_or_default();
                if bones.is_empty() && owned.is_empty() {
                    continue;
                }
                Some((bones, owned))
            };
            let shrouded = match fx_local_player {
                Some(player) => {
                    let guard = shroud_guard.get_or_insert_with(|| {
                        crate::lock_or_recover(shroud_owner)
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
            let (bones, owned) = match pre_scanned {
                Some(pair) => pair,
                None => {
                    let bones = select_bones(particle_owner);
                    let owned = bone_systems.remove(&id).unwrap_or_default();
                    (bones, owned)
                }
            };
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
            // Origin emitters have no hierarchy dependency. In particular
            // retiring a stale system must not resolve a fresh native pose.
            let source = local_player_hint.filter(|_| bones.iter().any(|(bone, _)|
                crate::game_logic::combat_particles::needs_particle_pose(bone)
            )).and_then(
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
            let before_sync = self.combat_particles.active_system_count();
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
                // A freshly spawned bone must match the next frame's
                // `owned_count`. The sync touches this owner's bones only, so
                // what the registry gained or lost was his.
                let post_count = (owned_count + self.combat_particles.active_system_count())
                    .saturating_sub(before_sync);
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
        let mut selections = crate::assets::ParticleSelections::default();
        let a = world_with_receiving_template("WorldAFire");
        let b = world_with_receiving_template("WorldBFire");
        assert!(matches!(
            GameLogic::receiving_particle_sys_bones(a.receiving_object_definitions.as_ref(), &mut selections, "SharedFxOwner", 0, |_, _| false),
            std::borrow::Cow::Borrowed(_)
        ));
        assert_eq!(
            GameLogic::receiving_particle_sys_bones(a.receiving_object_definitions.as_ref(), &mut selections, "SharedFxOwner", 0, |_, _| false),
            vec![("fire".to_owned(), "WorldAFire".to_owned())]
        );
        assert_eq!(
            GameLogic::receiving_particle_sys_bones(b.receiving_object_definitions.as_ref(), &mut selections, "SharedFxOwner", 0, |_, _| false),
            vec![("fire".to_owned(), "WorldBFire".to_owned())]
        );
        assert!(GameLogic::receiving_particle_sys_bones(a.receiving_object_definitions.as_ref(), &mut selections, "MissingInReceivingCatalog", 0, |_, _| false)
            .is_empty());
        let empty = world_with_empty_receiving_template("RepairVehiclesInAreaMarker");
        assert!(
            GameLogic::receiving_particle_sys_bones(empty.receiving_object_definitions.as_ref(), &mut selections, "RepairVehiclesInAreaMarker", 0, |_, _| false)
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
