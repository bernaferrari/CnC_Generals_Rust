//! Host combat-particle orchestration seam.
//!
//! The canonical registry state, core behavior, and save-wire representation
//! live in `generals_sim::combat_particles`. This module owns only Main-side
//! resources and sequencing: client receipt bindings, receiving bone/pose
//! resolution, object-store pose following, and FX-list dispatch adaptation.
//! Legacy method syntax is supplied by `CombatParticleRegistryMainExt` on
//! `CombatParticleHost`, following the special-power-strike migration shape.

use super::ObjectId;
pub use generals_game_domain::CombatParticleKind;
pub use generals_sim::combat_particles::{
    CombatParticleAttachment, CombatParticleAttachmentRow, CombatParticleAttachmentsFooterSnapshot,
    CombatParticleReceiptSink, CombatParticleRegistry, CombatParticleRegistrySnapshot,
    CombatParticleSystemEntry, MAX_BODY_PARTICLE_BONES, body_auto_particle_specs,
    host_local_to_cpp, rotate_yaw_host, spawn_attached_system, usable_particle_template_name,
};
use glam::Vec3;
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};

#[path = "combat_particle_bindings.rs"]
mod client_bindings;
pub use client_bindings::ParticleBindingAccess;
pub(crate) use client_bindings::ReceivingParticlePoseAccess;
use client_bindings::{ClientParticleBindings, with_receipt_sink};

/// Main host wrapper around the simulation-owned combat particle registry.
///
/// Client receipt bindings are host resources, not save state. They remain
/// outside the Sim registry so `CombatParticleRegistry` has exactly one
/// definition and can travel through the typed world snapshot unchanged.
pub struct CombatParticleHost {
    registry: CombatParticleRegistry,
    receipts: ClientParticleBindings,
}

impl CombatParticleHost {
    pub fn new() -> Self {
        Self {
            registry: CombatParticleRegistry::new(),
            receipts: ClientParticleBindings::default(),
        }
    }
}

impl Default for CombatParticleHost {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for CombatParticleHost {
    fn clone(&self) -> Self {
        Self {
            registry: self.registry.clone(),
            // Client numeric IDs are runtime resource handles owned by the
            // receiving presentation namespace. A cloned host must re-admit
            // or re-stamp them rather than aliasing the source namespace.
            receipts: ClientParticleBindings::default(),
        }
    }
}

impl Deref for CombatParticleHost {
    type Target = CombatParticleRegistry;

    fn deref(&self) -> &Self::Target {
        &self.registry
    }
}

impl DerefMut for CombatParticleHost {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.registry
    }
}

fn host_dispatch_fx(
    name: &str,
    position: Vec3,
    secondary: Option<Vec3>,
    speed: f32,
    radius: f32,
    matrix: Option<glam::Mat4>,
) -> bool {
    crate::game_logic::dispatch_fx_list_at_pos_oriented(
        name, position, secondary, speed, radius, matrix,
    )
}

fn spawn_host_attached_system<P: ParticleBindingAccess + ?Sized>(
    host: &mut CombatParticleHost,
    kind: CombatParticleKind,
    template: &str,
    owner: ObjectId,
    origin: Vec3,
    yaw: f32,
    local: Vec3,
    frame: u32,
    lifetime: Option<u32>,
    local_z_rot: f32,
    is_shrouded: bool,
    particle_owner: &mut P,
) -> u32 {
    with_receipt_sink(host, particle_owner, |registry, receipts| {
        spawn_attached_system(
            registry,
            kind,
            template,
            owner,
            origin,
            yaw,
            local,
            frame,
            lifetime,
            local_z_rot,
            is_shrouded,
            receipts,
        )
    })
}

/// Legacy Main call surface for the simulation-owned registry.
///
/// Every receipt-coupled method delegates to the Sim `_core` operation with a
/// short-lived foreign-type-free sink adapter. Pure registry methods are not
/// repeated here; they resolve through `Deref<Target = CombatParticleRegistry>`.
pub trait CombatParticleRegistryMainExt {
    fn can_clear(&self) -> bool;
    fn clear(&mut self) -> Result<(), String>;
    fn restore_from_snapshot(
        &mut self,
        next_id: u32,
        systems: impl IntoIterator<Item = CombatParticleSystemEntry>,
    ) -> Result<(), String>;
    fn restore_from_snapshot_with_attachments(
        &mut self,
        next_id: u32,
        systems: Vec<CombatParticleSystemEntry>,
        attachments: &HashMap<u32, CombatParticleAttachment>,
    ) -> Result<(), String>;
    fn clear_frame_events(&mut self);
    fn sweep_expired_systems(&mut self, frame: u32);
    fn spawn_named<P: ParticleBindingAccess + ?Sized>(
        &mut self,
        kind: CombatParticleKind,
        template_name: impl Into<String>,
        position: Vec3,
        frame: u32,
        source: Option<ObjectId>,
        target: Option<ObjectId>,
        particle_owner: &mut P,
    ) -> u32;
    fn spawn_projectile_exhaust(
        &mut self,
        position: Vec3,
        frame: u32,
        shooter: ObjectId,
        projectile_id: Option<ObjectId>,
        exhaust_name: &str,
        particle_owner: &mut dyn ParticleBindingAccess,
    ) -> Option<u32>;
    fn sync_projectile_exhausts(
        &mut self,
        frame: u32,
        projectiles: &[(ObjectId, ObjectId, Vec3, String)],
        particle_owner: &mut dyn ParticleBindingAccess,
    );
    fn attach_named_to_object(
        &mut self,
        owner: ObjectId,
        origin: Vec3,
        frame: u32,
        template_name: &str,
        particle_owner: &mut dyn ParticleBindingAccess,
    ) -> Option<u32>;
    fn attach_named_to_object_with_visibility(
        &mut self,
        owner: ObjectId,
        origin: Vec3,
        frame: u32,
        template_name: &str,
        is_shrouded: bool,
        particle_owner: &mut dyn ParticleBindingAccess,
    ) -> Option<u32>;
    fn attach_named_to_object_local(
        &mut self,
        owner: ObjectId,
        origin: Vec3,
        yaw: f32,
        local: Vec3,
        frame: u32,
        template_name: &str,
        kind: CombatParticleKind,
        lifetime: Option<u32>,
        particle_owner: &mut dyn ParticleBindingAccess,
    ) -> Option<u32>;
    fn attach_named_to_object_local_with_visibility(
        &mut self,
        owner: ObjectId,
        origin: Vec3,
        yaw: f32,
        local: Vec3,
        frame: u32,
        template_name: &str,
        kind: CombatParticleKind,
        lifetime: Option<u32>,
        is_shrouded: bool,
        particle_owner: &mut dyn ParticleBindingAccess,
    ) -> Option<u32>;
    fn destroy_attached_to_object(
        &mut self,
        owner: ObjectId,
        particle_owner: &mut dyn ParticleBindingAccess,
    );
    fn deactivate<P: ParticleBindingAccess + ?Sized>(&mut self, id: u32, particle_owner: &mut P);
    fn try_deactivate<P: ParticleBindingAccess + ?Sized>(
        &mut self,
        id: u32,
        particle_owner: &mut P,
    ) -> bool;

    fn spawn_weapon_fire_fx(
        &mut self,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
    ) -> Vec<u32>;
    fn spawn_weapon_fire_fx_named(
        &mut self,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
        fire_fx_name: &str,
        detonation_fx_name: &str,
    ) -> Vec<u32>;
    #[allow(clippy::too_many_arguments)]
    fn spawn_weapon_fire_fx_named_ocl(
        &mut self,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
        fire_fx_name: &str,
        detonation_fx_name: &str,
        fire_ocl_name: &str,
        detonation_ocl_name: &str,
        primary_speed: f32,
        override_radius: f32,
    ) -> Vec<u32>;
    #[allow(clippy::too_many_arguments)]
    fn spawn_weapon_fire_fx_named_ocl_oriented(
        &mut self,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
        fire_fx_name: &str,
        detonation_fx_name: &str,
        fire_ocl_name: &str,
        detonation_ocl_name: &str,
        primary_speed: f32,
        override_radius: f32,
        drawable_matrix: Option<glam::Mat4>,
    ) -> Vec<u32>;
    #[cfg(feature = "game_client")]
    #[allow(clippy::too_many_arguments)]
    fn spawn_weapon_fire_fx_named_ocl_oriented_with_view(
        &mut self,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
        fire_fx_name: &str,
        detonation_fx_name: &str,
        fire_ocl_name: &str,
        detonation_ocl_name: &str,
        primary_speed: f32,
        override_radius: f32,
        drawable_matrix: Option<glam::Mat4>,
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    ) -> Vec<u32>;

    #[allow(clippy::too_many_arguments)]
    fn sync_particle_sys_bones(
        &mut self,
        frame: u32,
        owner: ObjectId,
        position: Vec3,
        bones: &[(String, String)],
        pose: BodyAutoParticlePose<'_>,
        source: Option<&crate::game_logic::NativeSlaveSource>,
        particle_owner: &mut dyn ReceivingParticlePoseAccess,
    );
    #[allow(clippy::too_many_arguments)]
    fn sync_particle_sys_bones_with_owned(
        &mut self,
        frame: u32,
        owner: ObjectId,
        position: Vec3,
        bones: &[(String, String)],
        pose: BodyAutoParticlePose<'_>,
        source: Option<&crate::game_logic::NativeSlaveSource>,
        particle_owner: &mut dyn ReceivingParticlePoseAccess,
        owned: Vec<u32>,
    );
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn replace_body_auto_particles_with_bones(
        &mut self,
        owner: ObjectId,
        position: Vec3,
        frame: u32,
        aflame: bool,
        prefix_bones: &[(String, Vec<Vec3>)],
        particle_owner: &mut dyn ReceivingParticlePoseAccess,
        random: &mut game_engine::common::random_value::RandomState,
    );
    fn replace_body_auto_particles(
        &mut self,
        owner: ObjectId,
        position: Vec3,
        frame: u32,
        aflame: bool,
        pose: BodyAutoParticlePose<'_>,
        particle_owner: &mut dyn ReceivingParticlePoseAccess,
        random: &mut game_engine::common::random_value::RandomState,
    );
    fn follow_attached_body_particles_for(&mut self, objects: &super::HostObjectStore);
}

impl CombatParticleRegistryMainExt for CombatParticleHost {
    fn can_clear(&self) -> bool {
        self.receipts.can_clear()
    }

    fn clear(&mut self) -> Result<(), String> {
        if !self.receipts.can_clear() {
            return Err("particle registry requires its actual live receiving manager".into());
        }
        self.receipts.clear();
        self.registry.clear_state();
        Ok(())
    }

    fn restore_from_snapshot(
        &mut self,
        next_id: u32,
        systems: impl IntoIterator<Item = CombatParticleSystemEntry>,
    ) -> Result<(), String> {
        if !self.receipts.can_clear() {
            return Err("particle registry requires its actual live receiving manager".into());
        }
        self.receipts.clear();
        self.registry.restore_core(next_id, systems)
    }

    fn restore_from_snapshot_with_attachments(
        &mut self,
        next_id: u32,
        systems: Vec<CombatParticleSystemEntry>,
        attachments: &HashMap<u32, CombatParticleAttachment>,
    ) -> Result<(), String> {
        if !self.receipts.can_clear() {
            return Err("particle registry requires its actual live receiving manager".into());
        }
        self.receipts.clear();
        self.registry
            .restore_with_attachments(next_id, systems, attachments)
    }

    fn clear_frame_events(&mut self) {
        let mut particle_owner = ();
        with_receipt_sink(self, &mut particle_owner, |registry, receipts| {
            registry.clear_frame_events_core(receipts);
        });
    }

    fn sweep_expired_systems(&mut self, frame: u32) {
        let mut particle_owner = ();
        with_receipt_sink(self, &mut particle_owner, |registry, receipts| {
            registry.sweep_expired_systems_core(frame, receipts);
        });
    }

    fn spawn_named<P: ParticleBindingAccess + ?Sized>(
        &mut self,
        kind: CombatParticleKind,
        template_name: impl Into<String>,
        position: Vec3,
        frame: u32,
        source: Option<ObjectId>,
        target: Option<ObjectId>,
        particle_owner: &mut P,
    ) -> u32 {
        with_receipt_sink(self, particle_owner, |registry, receipts| {
            registry.spawn_named_core(
                kind,
                template_name,
                position,
                frame,
                source,
                target,
                receipts,
            )
        })
    }

    fn spawn_projectile_exhaust(
        &mut self,
        position: Vec3,
        frame: u32,
        shooter: ObjectId,
        projectile_id: Option<ObjectId>,
        exhaust_name: &str,
        particle_owner: &mut dyn ParticleBindingAccess,
    ) -> Option<u32> {
        with_receipt_sink(self, particle_owner, |registry, receipts| {
            registry.spawn_projectile_exhaust_core(
                position,
                frame,
                shooter,
                projectile_id,
                exhaust_name,
                receipts,
            )
        })
    }

    fn sync_projectile_exhausts(
        &mut self,
        frame: u32,
        projectiles: &[(ObjectId, ObjectId, Vec3, String)],
        particle_owner: &mut dyn ParticleBindingAccess,
    ) {
        with_receipt_sink(self, particle_owner, |registry, receipts| {
            registry.sync_projectile_exhausts_core(frame, projectiles, receipts);
        });
    }

    fn attach_named_to_object(
        &mut self,
        owner: ObjectId,
        origin: Vec3,
        frame: u32,
        template_name: &str,
        particle_owner: &mut dyn ParticleBindingAccess,
    ) -> Option<u32> {
        with_receipt_sink(self, particle_owner, |registry, receipts| {
            registry.attach_named_to_object_core(owner, origin, frame, template_name, receipts)
        })
    }

    fn attach_named_to_object_with_visibility(
        &mut self,
        owner: ObjectId,
        origin: Vec3,
        frame: u32,
        template_name: &str,
        is_shrouded: bool,
        particle_owner: &mut dyn ParticleBindingAccess,
    ) -> Option<u32> {
        with_receipt_sink(self, particle_owner, |registry, receipts| {
            registry.attach_named_to_object_with_visibility_core(
                owner,
                origin,
                frame,
                template_name,
                is_shrouded,
                receipts,
            )
        })
    }

    fn attach_named_to_object_local(
        &mut self,
        owner: ObjectId,
        origin: Vec3,
        yaw: f32,
        local: Vec3,
        frame: u32,
        template_name: &str,
        kind: CombatParticleKind,
        lifetime: Option<u32>,
        particle_owner: &mut dyn ParticleBindingAccess,
    ) -> Option<u32> {
        with_receipt_sink(self, particle_owner, |registry, receipts| {
            registry.attach_named_to_object_local_core(
                owner,
                origin,
                yaw,
                local,
                frame,
                template_name,
                kind,
                lifetime,
                receipts,
            )
        })
    }

    fn attach_named_to_object_local_with_visibility(
        &mut self,
        owner: ObjectId,
        origin: Vec3,
        yaw: f32,
        local: Vec3,
        frame: u32,
        template_name: &str,
        kind: CombatParticleKind,
        lifetime: Option<u32>,
        is_shrouded: bool,
        particle_owner: &mut dyn ParticleBindingAccess,
    ) -> Option<u32> {
        with_receipt_sink(self, particle_owner, |registry, receipts| {
            registry.attach_named_to_object_local_with_visibility_core(
                owner,
                origin,
                yaw,
                local,
                frame,
                template_name,
                kind,
                lifetime,
                is_shrouded,
                receipts,
            )
        })
    }

    fn destroy_attached_to_object(
        &mut self,
        owner: ObjectId,
        particle_owner: &mut dyn ParticleBindingAccess,
    ) {
        let ids: Vec<_> = self
            .active_systems()
            .filter(|entry| match entry.kind {
                CombatParticleKind::ParticleSysBone
                | CombatParticleKind::BodyFire
                | CombatParticleKind::BodySmoke
                | CombatParticleKind::DisableFx => entry.source_object == Some(owner),
                CombatParticleKind::DeathSmoke => entry
                    .attachment
                    .as_ref()
                    .is_some_and(|attachment| attachment.owner == owner),
                CombatParticleKind::ProjectileExhaust => {
                    entry.target_object == Some(owner)
                        || (entry.target_object.is_none() && entry.source_object == Some(owner))
                }
                _ => false,
            })
            .map(|entry| entry.id)
            .collect();
        for id in ids {
            self.deactivate(id, particle_owner);
        }
    }

    fn deactivate<P: ParticleBindingAccess + ?Sized>(&mut self, id: u32, particle_owner: &mut P) {
        let _ = self.try_deactivate(id, particle_owner);
    }

    fn try_deactivate<P: ParticleBindingAccess + ?Sized>(
        &mut self,
        id: u32,
        particle_owner: &mut P,
    ) -> bool {
        with_receipt_sink(self, particle_owner, |registry, receipts| {
            registry.try_deactivate_core(id, receipts)
        })
    }

    fn spawn_weapon_fire_fx(
        &mut self,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
    ) -> Vec<u32> {
        self.spawn_weapon_fire_fx_named(muzzle_pos, impact_pos, frame, shooter, target, "", "")
    }

    fn spawn_weapon_fire_fx_named(
        &mut self,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
        fire_fx_name: &str,
        detonation_fx_name: &str,
    ) -> Vec<u32> {
        self.spawn_weapon_fire_fx_named_ocl(
            muzzle_pos,
            impact_pos,
            frame,
            shooter,
            target,
            fire_fx_name,
            detonation_fx_name,
            "",
            "",
            0.0,
            0.0,
        )
    }

    fn spawn_weapon_fire_fx_named_ocl(
        &mut self,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
        fire_fx_name: &str,
        detonation_fx_name: &str,
        fire_ocl_name: &str,
        detonation_ocl_name: &str,
        primary_speed: f32,
        override_radius: f32,
    ) -> Vec<u32> {
        self.spawn_weapon_fire_fx_named_ocl_oriented(
            muzzle_pos,
            impact_pos,
            frame,
            shooter,
            target,
            fire_fx_name,
            detonation_fx_name,
            fire_ocl_name,
            detonation_ocl_name,
            primary_speed,
            override_radius,
            None,
        )
    }

    fn spawn_weapon_fire_fx_named_ocl_oriented(
        &mut self,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
        fire_fx_name: &str,
        detonation_fx_name: &str,
        fire_ocl_name: &str,
        detonation_ocl_name: &str,
        primary_speed: f32,
        override_radius: f32,
        drawable_matrix: Option<glam::Mat4>,
    ) -> Vec<u32> {
        self.registry
            .spawn_weapon_fire_fx_named_ocl_oriented_with_dispatch(
                muzzle_pos,
                impact_pos,
                frame,
                shooter,
                target,
                fire_fx_name,
                detonation_fx_name,
                fire_ocl_name,
                detonation_ocl_name,
                primary_speed,
                override_radius,
                drawable_matrix,
                &mut |name, position, secondary, speed, radius, matrix| {
                    host_dispatch_fx(name, position, secondary, speed, radius, matrix)
                },
            )
    }

    #[cfg(feature = "game_client")]
    fn spawn_weapon_fire_fx_named_ocl_oriented_with_view(
        &mut self,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
        fire_fx_name: &str,
        detonation_fx_name: &str,
        fire_ocl_name: &str,
        detonation_ocl_name: &str,
        primary_speed: f32,
        override_radius: f32,
        drawable_matrix: Option<glam::Mat4>,
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    ) -> Vec<u32> {
        self.registry
            .spawn_weapon_fire_fx_named_ocl_oriented_with_dispatch(
                muzzle_pos,
                impact_pos,
                frame,
                shooter,
                target,
                fire_fx_name,
                detonation_fx_name,
                fire_ocl_name,
                detonation_ocl_name,
                primary_speed,
                override_radius,
                drawable_matrix,
                &mut |name, position, secondary, speed, radius, matrix| {
                    crate::game_logic::GameLogic::dispatch_fx_list_at_position_with_view(
                        name, position, secondary, speed, radius, matrix, view,
                    )
                },
            )
    }

    fn sync_particle_sys_bones(
        &mut self,
        frame: u32,
        owner: ObjectId,
        position: Vec3,
        bones: &[(String, String)],
        pose: BodyAutoParticlePose<'_>,
        source: Option<&crate::game_logic::NativeSlaveSource>,
        particle_owner: &mut dyn ReceivingParticlePoseAccess,
    ) {
        let owned = self
            .active_bone_systems_by_owner()
            .remove(&owner)
            .unwrap_or_default();
        self.sync_particle_sys_bones_with_owned(
            frame,
            owner,
            position,
            bones,
            pose,
            source,
            particle_owner,
            owned,
        );
    }

    fn sync_particle_sys_bones_with_owned(
        &mut self,
        frame: u32,
        owner: ObjectId,
        position: Vec3,
        bones: &[(String, String)],
        pose: BodyAutoParticlePose<'_>,
        source: Option<&crate::game_logic::NativeSlaveSource>,
        particle_owner: &mut dyn ReceivingParticlePoseAccess,
        mut owned: Vec<u32>,
    ) {
        let mut wanted: Vec<_> = bones
            .iter()
            .filter_map(|(bone, system)| {
                usable_particle_template_name(system).map(|system| (bone.as_str(), system, None))
            })
            .collect();
        // C++ creates one system per authored row. A template can appear on
        // multiple bones, and even identical rows have distinct trackers.
        for (bone, system, existing) in &mut wanted {
            let mut legacy_slot = None;
            let slot = owned.iter().enumerate().find_map(|(slot, id)| {
                let entry = self.get_active(*id)?;
                if entry.template_name != *system {
                    return None;
                }
                let bound_bone = entry
                    .attachment
                    .as_ref()
                    .and_then(|attachment| attachment.bone_name.as_deref());
                match bound_bone {
                    Some(name) => (name == *bone).then_some(slot),
                    None => {
                        legacy_slot.get_or_insert(slot);
                        None
                    }
                }
            });
            *existing = slot.or(legacy_slot).map(|slot| owned.remove(slot));
        }
        for id in owned {
            self.deactivate(id, particle_owner);
        }
        for (bone, system, existing) in wanted {
            // C++ treats a missing bone name (`NONE`) as the object's origin.
            // An authored named bone is different: missing receiving pose data
            // must not invent an origin spawn or overwrite an existing binding.
            let (local, z_rot) = if bone.trim().is_empty() || bone.eq_ignore_ascii_case("none") {
                (Vec3::ZERO, 0.0)
            } else {
                let Some(source) = source else {
                    log::error!(
                        "receiving ParticleSysBone source unavailable for named bone {} on {:?}",
                        bone,
                        owner
                    );
                    continue;
                };
                match particle_sys_bone_pose_from_receiver(bone, source, particle_owner) {
                    Ok(Some(pose)) => pose,
                    Ok(None) => {
                        log::error!(
                            "receiving ParticleSysBone named bone {} has no transform on {:?}",
                            bone,
                            owner
                        );
                        continue;
                    }
                    Err(error) => {
                        log::error!(
                            "receiving ParticleSysBone pose unavailable for named bone {} on {:?}: {error}",
                            bone,
                            owner
                        );
                        continue;
                    }
                }
            };
            let world = rotate_yaw_host(position, pose.yaw, local);
            // C++ rotateLocalTransformZ is incremental. Apply it only when
            // this particular authored system is created.
            let id = match existing {
                Some(id) => id,
                None => spawn_host_attached_system(
                    self,
                    CombatParticleKind::ParticleSysBone,
                    system,
                    owner,
                    position,
                    pose.yaw,
                    local,
                    frame,
                    None,
                    z_rot,
                    pose.is_shrouded.unwrap_or(true),
                    particle_owner,
                ),
            };
            if let Some(entry) = self.get_active_mut(id) {
                entry.attach_offset = local;
                entry.position = world;
                if let Some(attachment) = entry.attachment.as_mut() {
                    attachment.bone_name.get_or_insert_with(|| bone.to_owned());
                }
            }
        }
    }

    #[cfg(test)]
    fn replace_body_auto_particles_with_bones(
        &mut self,
        owner: ObjectId,
        position: Vec3,
        frame: u32,
        aflame: bool,
        prefix_bones: &[(String, Vec<Vec3>)],
        particle_owner: &mut dyn ReceivingParticlePoseAccess,
        random: &mut game_engine::common::random_value::RandomState,
    ) {
        with_receipt_sink(self, particle_owner, |registry, receipts| {
            registry.replace_body_auto_particles_with_bones_core(
                owner,
                position,
                frame,
                aflame,
                prefix_bones,
                receipts,
                random,
            );
        });
    }

    fn replace_body_auto_particles(
        &mut self,
        owner: ObjectId,
        position: Vec3,
        frame: u32,
        aflame: bool,
        pose: BodyAutoParticlePose<'_>,
        particle_owner: &mut dyn ReceivingParticlePoseAccess,
        random: &mut game_engine::common::random_value::RandomState,
    ) {
        let specs = body_auto_particle_specs(aflame, self.body_auto_particle_rules());
        let locals = specs
            .iter()
            .map(|spec| match pose.source {
                Some(source) => match body_prefix_bone_locals_from_receiver(
                    source,
                    spec.prefix.as_str(),
                    MAX_BODY_PARTICLE_BONES,
                    particle_owner,
                ) {
                    Ok(locals) => locals,
                    Err(error) => {
                        log::error!("receiving body particle bones unavailable: {error}");
                        Vec::new()
                    }
                },
                None => Vec::new(),
            })
            .collect();
        with_receipt_sink(self, particle_owner, |registry, receipts| {
            registry.replace_body_auto_particles_resolved_core(
                owner,
                position,
                frame,
                specs,
                locals,
                pose.yaw,
                pose.is_shrouded,
                receipts,
                random,
            );
        });
    }

    fn follow_attached_body_particles_for(&mut self, objects: &super::HostObjectStore) {
        for entry in self.active_system_entries_mut() {
            let crash_smoke =
                entry.kind == CombatParticleKind::DeathSmoke && entry.attachment.is_some();
            if !(crash_smoke
                || matches!(
                    entry.kind,
                    CombatParticleKind::BodyFire
                        | CombatParticleKind::BodySmoke
                        | CombatParticleKind::DisableFx
                ))
            {
                continue;
            }
            let Some(object) = entry
                .source_object
                .and_then(|owner| objects.get_registered(&owner))
            else {
                continue;
            };
            entry.position = if crash_smoke {
                // ParticleSystem::update transforms the local mount by the
                // complete pose, including the wreck's roll and pitch.
                object
                    .get_transform_matrix()
                    .transform_point3(entry.attach_offset)
            } else {
                rotate_yaw_host(
                    object.get_position(),
                    object.get_orientation(),
                    entry.attach_offset,
                )
            };
        }
    }
}

impl super::GameLogic {
    pub(crate) fn body_auto_particle_baseline(
        &self,
    ) -> &game_engine::common::ini::ini_game_data::BodyAutoParticleRules {
        self.combat_particles.body_auto_particle_baseline()
    }

    pub(crate) fn admit_body_auto_particle_baseline(
        &mut self,
        rules: game_engine::common::ini::ini_game_data::BodyAutoParticleRules,
    ) {
        self.combat_particles
            .admit_body_auto_particle_baseline(rules);
    }
}

/// Live-host pose for FIRE/SMOKE/AFLAME prefix bone lookup.
#[derive(Clone, Copy, Debug)]
pub struct BodyAutoParticlePose<'a> {
    pub model: &'a str,
    pub scale: f32,
    pub yaw: f32,
    pub is_shrouded: Option<bool>,
    pub(crate) source: Option<&'a crate::game_logic::NativeSlaveSource>,
}

impl<'a> BodyAutoParticlePose<'a> {
    pub fn new(model: &'a str, scale: f32, yaw: f32) -> Self {
        Self {
            model,
            scale,
            yaw,
            is_shrouded: None,
            source: None,
        }
    }
    pub fn with_visibility(model: &'a str, scale: f32, yaw: f32, is_shrouded: bool) -> Self {
        Self {
            model,
            scale,
            yaw,
            is_shrouded: Some(is_shrouded),
            source: None,
        }
    }
    pub(crate) fn with_receiving_source(
        model: &'a str,
        scale: f32,
        yaw: f32,
        is_shrouded: bool,
        source: &'a crate::game_logic::NativeSlaveSource,
    ) -> Self {
        Self {
            model,
            scale,
            yaw,
            is_shrouded: Some(is_shrouded),
            source: Some(source),
        }
    }
}

/// C++ `W3DModelDraw::recalcBonesForClientParticleSystems` uses the receiving
/// installed draw's bone lookup. A successful lookup with zero matches is a
/// valid origin placement; absence of that receiving capability is an error.
fn particle_sys_bone_pose_from_receiver(
    bone: &str,
    source: &crate::game_logic::NativeSlaveSource,
    particle_owner: &mut dyn crate::game_logic::combat_particles::ReceivingParticlePoseAccess,
) -> Result<Option<(Vec3, f32)>, String> {
    if bone.trim().is_empty() || bone.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    let transforms = particle_owner
        .current_bone_transforms(source, bone, 0, 1)?
        .ok_or_else(|| "receiving installed-draw bone capability unavailable".to_string())?;
    let Some(transform) = transforms.into_iter().next() else {
        // C++ Get_Bone_Index returns zero for an unknown name; its caller then
        // still creates the system at the object origin.
        return Ok(Some((Vec3::ZERO, 0.0)));
    };
    let translation = transform.w_axis.truncate();
    let cols = transform.to_cols_array();
    let z_rotation = cols[1].atan2(cols[0]);
    Ok(Some((
        Vec3::new(translation.x, translation.z, translation.y),
        z_rotation,
    )))
}

fn body_prefix_bone_locals_from_receiver(
    source: &crate::game_logic::NativeSlaveSource,
    prefix: &str,
    max: usize,
    particle_owner: &mut dyn crate::game_logic::combat_particles::ReceivingParticlePoseAccess,
) -> Result<Vec<Vec3>, String> {
    if prefix.is_empty() || max == 0 {
        return Ok(Vec::new());
    }
    // ActiveBody::createParticleSystems specifically calls the receiving
    // pristine-bone path; current animated HAnim transforms are not equivalent.
    let transforms = particle_owner
        .pristine_bone_transforms(source, prefix, 1, max)?
        .ok_or_else(|| "receiving pristine-bone capability unavailable".to_string())?;
    Ok(transforms
        .into_iter()
        .map(|transform| {
            let translation = transform.w_axis.truncate();
            Vec3::new(translation.x, translation.z, translation.y)
        })
        .collect())
}

/// C++ current-state `ParticleSysBone` list for a live host object.
/// Resolve current-state ParticleSysBone rows from an already admitted
/// receiving Object projection. `None` is an explicit miss; callers must not
/// select another world's process AssetManager catalog.
pub fn particle_sys_bones_for_receiving_definition(
    definition: Option<&crate::assets::ObjectDefinition>,
    _template_name: &str,
    condition_bits: u128,
) -> Vec<(String, String)> {
    definition
        .map(|definition| definition.particle_sys_bones_for_conditions(condition_bits))
        .unwrap_or_default()
}

fn standalone_particle_sys_bone_fallback(template_name: &str) -> Vec<(String, String)> {
    let mut bones = Vec::new();
    if template_name.contains("RepairVehiclesInArea") {
        bones.push((
            "NONE".to_string(),
            crate::game_logic::host_emergency_repair::EMERGENCY_REPAIR_CLOUD_PARTICLE.to_string(),
        ));
    }
    if template_name.contains("Frenzy") && template_name.contains("Marker") {
        bones.push((
            "NONE".to_string(),
            crate::game_logic::host_frenzy::FRENZY_CLOUD_PARTICLE.to_string(),
        ));
    }
    bones
}

/// Unadmitted standalone compatibility route. Live admitted sessions call
/// `particle_sys_bones_for_receiving_definition` against their own projection.
pub fn particle_sys_bones_for_template(
    template_name: &str,
    condition_bits: u128,
) -> Vec<(String, String)> {
    let definition = crate::assets::get_asset_manager().and_then(|manager| {
        manager.lock().ok().and_then(|guard| {
            guard
                .get_object_definition(template_name)
                .or_else(|| guard.resolve_object_definition(template_name, None))
                .cloned()
        })
    });
    let bones = particle_sys_bones_for_receiving_definition(
        definition.as_ref(),
        template_name,
        condition_bits,
    );
    if bones.is_empty() {
        standalone_particle_sys_bone_fallback(template_name)
    } else {
        bones
    }
}

#[cfg(test)]
#[path = "combat_particles_host_tests.rs"]
mod host_tests;
