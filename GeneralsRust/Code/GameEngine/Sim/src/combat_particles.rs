//! Combat-particle registry state, behavior, and save-wire types.
//!
//! The client receipt namespace and presentation pose/bone resolution remain
//! host-owned. This module owns the canonical registry and its saved records.
//! Client resources enter core behavior only through the
//! foreign-type-free [`CombatParticleReceiptSink`] seam.

use generals_game_domain::math::PortableMath as _;
use crate::damage::DeathOutcome;
use game_engine::common::fast_hash::FxHashMap;
use generals_game_domain::{CombatParticleKind, ObjectId, Team};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

type FxDispatch<'a> =
    dyn FnMut(&str, Vec3, Option<Vec3>, f32, f32, Option<glam::Mat4>) -> bool + 'a;

/// Host-supplied receipt operations for particles mirrored into a client
/// namespace. Implementations do not own registry state; they only perform
/// the client-facing operations interleaved with registry mutation.
pub trait CombatParticleReceiptSink {
    /// Whether a canonical host particle currently has a client receipt.
    fn has_receipt(&mut self, id: u32) -> bool;
    /// Create/stamp the client receipt for one not-yet-inserted host entry.
    fn stamp_receipt(&mut self, entry: &CombatParticleSystemEntry) -> Option<u32>;
    /// Retire the client resource for a receipt without dropping the receipt record.
    fn retire_receipt(&mut self, id: u32) -> bool;
    /// Drop the receipt record after registry retirement has succeeded.
    fn remove_receipt(&mut self, id: u32);
    /// Move the already-bound client system after the canonical entry moved.
    fn update_receipt_position(&mut self, id: u32, position: Vec3);
}

impl CombatParticleReceiptSink for () {
    fn has_receipt(&mut self, _id: u32) -> bool {
        false
    }

    fn stamp_receipt(&mut self, _entry: &CombatParticleSystemEntry) -> Option<u32> {
        None
    }

    fn retire_receipt(&mut self, _id: u32) -> bool {
        true
    }

    fn remove_receipt(&mut self, _id: u32) {}

    fn update_receipt_position(&mut self, _id: u32, _position: Vec3) {}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CombatParticleAttachment {
    pub owner: ObjectId,
    pub local_offset: Vec3,
    pub lifetime: Option<u32>,
    pub local_z_rotation: f32,
    /// Authored ParticleSysBone row identity for the live Draw binding.
    pub bone_name: Option<String>,
}

/// One active combat particle system entry in the host registry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CombatParticleSystemEntry {
    pub id: u32,
    pub kind: CombatParticleKind,
    pub template_name: String,
    pub position: Vec3,
    pub source_object: Option<ObjectId>,
    pub target_object: Option<ObjectId>,
    pub spawned_frame: u32,
    pub active: bool,
    /// Optional mirror id in GameClient ParticleSystemManager (when bridged).
    pub client_system_id: Option<u32>,
    /// C++ Weapon.ini FireFX / DetonationFX residual name (empty = preset only).
    #[serde(default)]
    pub fx_list_name: String,
    /// C++ Weapon.ini FireOCL / ProjectileDetonationOCL residual name (empty = none).
    #[serde(default)]
    pub ocl_list_name: String,
    /// Host-local bone offset from the owning object origin (Y-up).
    /// C++ `ParticleSystem::setPosition` + `attachToObject` local bone space.
    #[serde(default)]
    pub attach_offset: Vec3,
    /// Attachment carried by this system, including its authored bone identity.
    pub attachment: Option<CombatParticleAttachment>,
}

/// Snapshot of [`CombatParticleRegistry`] for save/load residual.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombatParticleRegistrySnapshot {
    /// Next allocator id after restore.
    pub next_id: u32,
    /// Active + inactive host particle system entries (presentation residual).
    pub systems: Vec<CombatParticleSystemEntry>,
}

impl Default for CombatParticleRegistrySnapshot {
    fn default() -> Self {
        Self {
            next_id: 1,
            systems: Vec::new(),
        }
    }
}

impl CombatParticleRegistrySnapshot {
    /// Validate the canonical system rows before admitting the receiving world.
    pub fn validate(&self) -> Result<(), String> {
        let mut ids = HashSet::with_capacity(self.systems.len());
        for particle in &self.systems {
            if particle.id == 0 || !ids.insert(particle.id) {
                return Err("invalid or duplicate saved particle ID".into());
            }
            if let Some(attachment) = &particle.attachment
                && (!particle.active
                    || attachment.owner.0 == 0
                    || particle.source_object != Some(attachment.owner)
                    || !attachment.local_offset.is_finite()
                    || !attachment.local_z_rotation.is_finite())
            {
                return Err("invalid saved particle attachment".into());
            }
        }
        Ok(())
    }
}

/// Lightweight host particle system registry for combat/build feedback.
///
/// Independent of WGPU so unit tests and headless golden host paths can assert
/// that kills/fires produce registry entries.
#[derive(Debug)]
pub struct CombatParticleRegistry {
    next_id: u32,
    active_systems: BTreeMap<u32, CombatParticleSystemEntry>,
    /// Built on the first owner query. Raw mutable entries can change owner
    /// or kind, so exposing one invalidates this derived, unsaved index.
    attachments: Option<FxHashMap<ObjectId, Vec<u32>>>,
    /// Historical observations remain addressable and serializable.
    retired_systems: HashMap<u32, CombatParticleSystemEntry>,
    /// Destruction notifications for PresentationFrame events this frame.
    destroyed_this_frame: Vec<(ObjectId, Team)>,
    /// Particle ids spawned this frame (presentation event drain).
    spawned_this_frame: Vec<u32>,
    /// C++ `setMuzzleFlashHidden(false)` for one RecoilStart frame.
    muzzle_flash_until: HashMap<ObjectId, u32>,
    /// Newest logic frame observed through spawns / per-frame syncs. The
    /// expiry sweep in `clear_frame_events_core` measures elapsed lifetimes
    /// against it.
    current_frame: u32,
    /// Immutable application GameData baseline plus the current map projection.
    body_auto_particle_base: game_engine::common::ini::ini_game_data::BodyAutoParticleRules,
    body_auto_particle_effective: game_engine::common::ini::ini_game_data::BodyAutoParticleRules,
}

impl Default for CombatParticleRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for CombatParticleRegistry {
    fn clone(&self) -> Self {
        Self {
            next_id: self.next_id,
            active_systems: self.active_systems.clone(),
            attachments: None,
            retired_systems: self.retired_systems.clone(),
            destroyed_this_frame: self.destroyed_this_frame.clone(),
            spawned_this_frame: self.spawned_this_frame.clone(),
            muzzle_flash_until: self.muzzle_flash_until.clone(),
            current_frame: self.current_frame,
            body_auto_particle_base: self.body_auto_particle_base.clone(),
            body_auto_particle_effective: self.body_auto_particle_effective.clone(),
        }
    }
}

impl CombatParticleRegistry {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            active_systems: BTreeMap::new(),
            attachments: None,
            retired_systems: HashMap::new(),
            destroyed_this_frame: Vec::new(),
            spawned_this_frame: Vec::new(),
            muzzle_flash_until: HashMap::new(),
            current_frame: 0,
            body_auto_particle_base: Default::default(),
            body_auto_particle_effective: Default::default(),
        }
    }

    pub fn admit_body_auto_particle_baseline(
        &mut self,
        rules: game_engine::common::ini::ini_game_data::BodyAutoParticleRules,
    ) {
        self.body_auto_particle_base = rules.clone();
        self.body_auto_particle_effective = rules;
    }

    pub fn body_auto_particle_baseline(
        &self,
    ) -> &game_engine::common::ini::ini_game_data::BodyAutoParticleRules {
        &self.body_auto_particle_base
    }

    /// Effective Body particle definitions for this receiving session.
    pub fn body_auto_particle_rules(
        &self,
    ) -> &game_engine::common::ini::ini_game_data::BodyAutoParticleRules {
        &self.body_auto_particle_effective
    }

    pub fn apply_body_auto_particle_map_rules(
        &mut self,
        rules: game_engine::common::ini::ini_game_data::BodyAutoParticleRules,
    ) {
        self.body_auto_particle_effective = rules;
    }

    pub fn reset_body_auto_particle_map_rules(&mut self) {
        self.body_auto_particle_effective = self.body_auto_particle_base.clone();
    }

    /// Clear all registry state after the host has retired or validated every
    /// client receipt. The fail-closed receipt gate deliberately stays in the
    /// host wrapper; this state core itself is infallible.
    pub fn clear_state(&mut self) {
        self.active_systems.clear();
        self.attachments = None;
        self.retired_systems.clear();
        self.destroyed_this_frame.clear();
        self.spawned_this_frame.clear();
        self.muzzle_flash_until.clear();
        self.next_id = 1;
    }

    /// Replace registry contents from a save/load snapshot after the host
    /// receipt gate has passed. Frame-local drains are cleared. Client mirror
    /// ids are preserved as stored historical handles.
    pub fn restore_core(
        &mut self,
        next_id: u32,
        systems: impl IntoIterator<Item = CombatParticleSystemEntry>,
    ) -> Result<(), String> {
        self.clear_state();
        let mut max_id = 0_u32;
        for entry in systems {
            max_id = max_id.max(entry.id);
            self.insert_system(entry);
        }
        self.next_id = next_id.max(max_id.saturating_add(1)).max(1);
        Ok(())
    }

    /// Allocator cursor for next system id (survives save/load).
    pub fn next_id(&self) -> u32 {
        self.next_id
    }

    fn attachment_owner(entry: &CombatParticleSystemEntry) -> Option<ObjectId> {
        use CombatParticleKind::*;
        match entry.kind {
            ParticleSysBone | BodyFire | BodySmoke | DisableFx => entry.source_object,
            DeathSmoke => entry.attachment.as_ref().map(|a| a.owner),
            ProjectileExhaust => entry.target_object.or(entry.source_object),
            _ => None,
        }
    }

    /// Walk the ordered registry once even when a blast hits hundreds of
    /// units. Each owner's receipts still retire in ascending system order.
    fn attached_ids(
        &mut self,
        owner: ObjectId,
        include: impl Fn(CombatParticleKind) -> bool,
    ) -> Vec<u32> {
        let index = self.attachments.get_or_insert_with(|| {
            let mut by_owner = FxHashMap::<ObjectId, Vec<u32>>::default();
            for (&id, entry) in &self.active_systems {
                if let Some(owner) = Self::attachment_owner(entry) {
                    by_owner.entry(owner).or_default().push(id);
                }
            }
            by_owner
        });
        let Some(ids) = index.get(&owner) else { return Vec::new() };
        ids.iter().copied().filter(|id| include(self.active_systems[id].kind)).collect()
    }

    fn insert_system(&mut self, entry: CombatParticleSystemEntry) {
        let id = entry.id;
        let old = if entry.active {
            self.retired_systems.remove(&id);
            if let Some(index) = &mut self.attachments
                && let Some(owner) = Self::attachment_owner(&entry)
            {
                let ids = index.entry(owner).or_default();
                ids.insert(ids.partition_point(|&value| value < id), id);
            }
            self.active_systems.insert(id, entry)
        } else {
            self.retired_systems.insert(id, entry);
            self.active_systems.remove(&id)
        };
        // Duplicate restored IDs or a saturated allocator can replace a row.
        if old.is_some() {
            self.attachments = None;
        }
    }

    pub fn active_count(&self) -> usize {
        self.active_systems.len()
    }

    pub fn system_count(&self) -> usize {
        self.active_systems.len() + self.retired_systems.len()
    }

    pub fn get(&self, id: u32) -> Option<&CombatParticleSystemEntry> {
        self.active_systems
            .get(&id)
            .or_else(|| self.retired_systems.get(&id))
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut CombatParticleSystemEntry> {
        self.attachments = None;
        self.active_systems
            .get_mut(&id)
            .or_else(|| self.retired_systems.get_mut(&id))
    }

    /// Active-entry lookup for host orchestration that reconciles legacy bone rows.
    pub fn get_active(&self, id: u32) -> Option<&CombatParticleSystemEntry> {
        self.active_systems.get(&id)
    }

    /// Mutable active-entry lookup for host orchestration that recomputes live poses.
    pub fn get_active_mut(&mut self, id: u32) -> Option<&mut CombatParticleSystemEntry> {
        self.attachments = None;
        self.active_systems.get_mut(&id)
    }

    /// Mutable active-entry iteration for host object/presentation drivers.
    pub fn active_system_entries_mut(
        &mut self,
    ) -> impl Iterator<Item = &mut CombatParticleSystemEntry> {
        self.attachments = None;
        self.active_systems.values_mut()
    }

    /// Retire one active entry and return its mutable historical row. Client
    /// receipt teardown remains the caller's sink-interleaved responsibility.
    pub fn retire_system(&mut self, id: u32) -> Option<&mut CombatParticleSystemEntry> {
        let mut entry = self.active_systems.remove(&id)?;
        if let Some(index) = &mut self.attachments
            && let Some(owner) = Self::attachment_owner(&entry)
            && let Some(ids) = index.get_mut(&owner)
        {
            ids.retain(|&known| known != id);
            if ids.is_empty() {
                index.remove(&owner);
            }
        }
        entry.active = false;
        Some(
            self.retired_systems
                .entry(id)
                .insert_entry(entry)
                .into_mut(),
        )
    }

    pub fn set_unbound_smoke_metadata(&mut self, id: u32, name: &str, offset: Vec3) {
        if let Some(entry) = self.active_systems.get_mut(&id) {
            entry.template_name = name.to_owned();
            entry.attach_offset = offset;
        }
    }

    pub fn update_active_position(&mut self, id: u32, position: Vec3) {
        if let Some(entry) = self.active_systems.get_mut(&id) {
            entry.position = position;
        }
    }

    pub fn active_systems(&self) -> impl Iterator<Item = &CombatParticleSystemEntry> {
        self.active_systems.values()
    }

    pub fn systems_in_id_order(&self) -> impl ExactSizeIterator<Item = &CombatParticleSystemEntry> {
        let mut systems = Vec::with_capacity(self.system_count());
        systems.extend(self.active_systems.values());
        systems.extend(self.retired_systems.values());
        systems.sort_by_key(|system| system.id);
        systems.into_iter()
    }

    pub fn systems_snapshot(&self) -> Vec<CombatParticleSystemEntry> {
        self.systems_in_id_order().cloned().collect()
    }

    pub fn snapshot_for_save(&self) -> CombatParticleRegistrySnapshot {
        let mut systems = self.systems_snapshot();
        for entry in systems.iter_mut().filter(|entry| !entry.active) {
            // Retired entries are history. The snapshot carries continuations
            // only for the systems that can advance after restore.
            entry.attachment = None;
        }
        CombatParticleRegistrySnapshot {
            next_id: self.next_id,
            systems,
        }
    }

    pub fn systems_of_kind(&self, kind: CombatParticleKind) -> Vec<&CombatParticleSystemEntry> {
        self.active_systems
            .values()
            .filter(|s| s.kind == kind)
            .collect()
    }

    pub fn note_destroyed(&mut self, id: ObjectId, team: Team) {
        self.destroyed_this_frame.push((id, team));
    }

    pub fn destroyed_this_frame(&self) -> &[(ObjectId, Team)] {
        &self.destroyed_this_frame
    }

    pub fn spawned_this_frame(&self) -> &[u32] {
        &self.spawned_this_frame
    }

    pub fn clear_frame_events_core(&mut self, receipts: &mut dyn CombatParticleReceiptSink) {
        // Per-frame expiry sweep (called once per host logic tick): one-shot
        // systems deactivate_core once their system_lifetime elapses since spawn so
        // the registry cannot grow unbounded.
        self.sweep_expired_systems_core(self.current_frame, receipts);
        self.destroyed_this_frame.clear();
        self.spawned_this_frame.clear();
    }

    /// C++ finite `SystemLifetime` sweep (ParticleSys.cpp:2066-2081):
    /// deactivate_core one-shot feedback systems once their lifetime has elapsed
    /// since spawn. Attached/continuous kinds (exhausts, bone systems, body
    /// fire/smoke) are owned by object updates and never expire here.
    pub fn sweep_expired_systems_core(
        &mut self,
        frame: u32,
        receipts: &mut dyn CombatParticleReceiptSink,
    ) {
        let expired: Vec<u32> = self
            .active_systems
            .values()
            .filter(|entry| {
                if receipts.has_receipt(entry.id)
                    || (entry.kind == CombatParticleKind::DeathSmoke && entry.attachment.is_some())
                {
                    return false;
                }
                let Some(lifetime) = entry.kind.sweep_system_lifetime() else {
                    return false;
                };
                frame.saturating_sub(entry.spawned_frame) >= lifetime
            })
            .map(|entry| entry.id)
            .collect();
        for id in expired {
            self.deactivate_core(id, receipts);
        }
    }

    fn bind_source_entry(&mut self, id: u32, receipts: &mut dyn CombatParticleReceiptSink) {
        let Some(entry) = self.active_systems.get(&id) else {
            return;
        };
        if let Some(id_on_client) = receipts.stamp_receipt(entry)
            && let Some(entry) = self.active_systems.get_mut(&id)
        {
            entry.client_system_id = Some(id_on_client);
        }
    }

    fn update_receipt_position(
        &mut self,
        id: u32,
        position: Vec3,
        receipts: &mut dyn CombatParticleReceiptSink,
    ) {
        if let Some(entry) = self
            .active_systems
            .get_mut(&id)
            .or_else(|| self.retired_systems.get_mut(&id))
        {
            entry.position = position;
        }
        receipts.update_receipt_position(id, position);
    }

    /// Spawn a combat particle system entry. Returns the host registry id.
    pub fn spawn(
        &mut self,
        kind: CombatParticleKind,
        position: Vec3,
        frame: u32,
        source: Option<ObjectId>,
        target: Option<ObjectId>,
    ) -> u32 {
        self.spawn_with_template(
            kind,
            kind.template_name().to_string(),
            position,
            frame,
            source,
            target,
        )
    }

    /// Spawn a named particle-system template (DisableFX BinaryShower, etc.).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_named_core(
        &mut self,
        kind: CombatParticleKind,
        template_name: impl Into<String>,
        position: Vec3,
        frame: u32,
        source: Option<ObjectId>,
        target: Option<ObjectId>,
        receipts: &mut dyn CombatParticleReceiptSink,
    ) -> u32 {
        let id =
            self.spawn_with_template(kind, template_name.into(), position, frame, source, target);
        self.bind_source_entry(id, receipts);
        id
    }

    /// Spawn with an exact particle-system template rather than the generic
    /// kind preset. `ProjectileExhaust` needs this because Weapon.ini names a
    /// ParticleSystem template directly; it is not an FXList entry.
    pub fn spawn_with_template(
        &mut self,
        kind: CombatParticleKind,
        template_name: String,
        position: Vec3,
        frame: u32,
        source: Option<ObjectId>,
        target: Option<ObjectId>,
    ) -> u32 {
        let id = self.next_id;
        self.current_frame = self.current_frame.max(frame);
        self.next_id = self.next_id.saturating_add(1).max(1);

        let entry = CombatParticleSystemEntry {
            id,
            kind,
            template_name,
            position,
            source_object: source,
            target_object: target,
            spawned_frame: frame,
            active: true,
            client_system_id: None,
            fx_list_name: String::new(),
            ocl_list_name: String::new(),
            attach_offset: Vec3::ZERO,
            attachment: None,
        };
        self.insert_system(entry);
        self.spawned_this_frame.push(id);
        id
    }

    /// C++ DeathType residual death FX peel (not full FXList.ini / SlowDeath).
    pub fn spawn_death_fx_for_type(
        &mut self,
        position: Vec3,
        frame: u32,
        victim: ObjectId,
        is_structure: bool,
        victim_team: Team,
        death_type: DeathOutcome,
    ) -> Vec<u32> {
        self.note_destroyed(victim, victim_team);
        let mut ids = Vec::with_capacity(3);
        match death_type {
            DeathOutcome::Burned => {
                ids.push(self.spawn(
                    CombatParticleKind::DeathBurn,
                    position,
                    frame,
                    Some(victim),
                    None,
                ));
                ids.push(self.spawn(
                    CombatParticleKind::DeathSmoke,
                    position,
                    frame,
                    Some(victim),
                    None,
                ));
            }
            DeathOutcome::Poisoned | DeathOutcome::PoisonedBeta | DeathOutcome::PoisonedGamma => {
                ids.push(self.spawn(
                    CombatParticleKind::DeathPoison,
                    position,
                    frame,
                    Some(victim),
                    None,
                ));
                ids.push(self.spawn(
                    CombatParticleKind::DeathSmoke,
                    position,
                    frame,
                    Some(victim),
                    None,
                ));
            }
            DeathOutcome::Lasered => {
                ids.push(self.spawn(
                    CombatParticleKind::DeathLaser,
                    position,
                    frame,
                    Some(victim),
                    None,
                ));
                // Light smoke residual after laser kill.
                ids.push(self.spawn(
                    CombatParticleKind::DeathSmoke,
                    position,
                    frame,
                    Some(victim),
                    None,
                ));
            }
            DeathOutcome::Exploded | DeathOutcome::Detonated | DeathOutcome::Suicided => {
                let _ = is_structure;
                ids.push(self.spawn(
                    CombatParticleKind::DeathExplosion,
                    position,
                    frame,
                    Some(victim),
                    None,
                ));
                ids.push(self.spawn(
                    CombatParticleKind::DeathSmoke,
                    position,
                    frame,
                    Some(victim),
                    None,
                ));
            }
            // Normal / crushed / splatted / toppled / flooded / none
            _ => {
                ids.push(self.spawn(
                    CombatParticleKind::DeathExplosion,
                    position,
                    frame,
                    Some(victim),
                    None,
                ));
                ids.push(self.spawn(
                    CombatParticleKind::DeathSmoke,
                    position,
                    frame,
                    Some(victim),
                    None,
                ));
            }
        }
        ids
    }

    /// Weapon-fire bookkeeping core with the C++ FX dispatch injected by the host.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_weapon_fire_fx_named_ocl_oriented_with_dispatch(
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
        dispatch_fx: &mut FxDispatch<'_>,
    ) -> Vec<u32> {
        self.note_muzzle_flash_unhide(shooter, frame);
        let mut ids = Vec::new();
        if let Some(fx) = usable_particle_template_name(fire_fx_name) {
            // C++ Weapon::fireWeaponTemplate plays FireFX exactly once via
            // FXList::doFXPos. Host registry keeps a marker; ParticleSystem
            // nuggets are created only by dispatch (not spawn_with_template).
            let muzzle_id = self.spawn_fx_list_marker(
                CombatParticleKind::WeaponMuzzleFlash,
                fx,
                muzzle_pos,
                frame,
                Some(shooter),
                target,
            );
            if !fire_ocl_name.is_empty()
                && let Some(e) = self.active_systems.get_mut(&muzzle_id)
            {
                e.ocl_list_name = fire_ocl_name.to_string();
            }
            ids.push(muzzle_id);
            let _ = dispatch_fx(
                fx,
                muzzle_pos,
                impact_pos,
                primary_speed,
                override_radius,
                drawable_matrix,
            );
        } else {
            let muzzle_id = self.spawn(
                CombatParticleKind::WeaponMuzzleFlash,
                muzzle_pos,
                frame,
                Some(shooter),
                target,
            );
            if !fire_ocl_name.is_empty()
                && let Some(e) = self.active_systems.get_mut(&muzzle_id)
            {
                e.ocl_list_name = fire_ocl_name.to_string();
            }
            ids.push(muzzle_id);
        }
        if let Some(impact) = impact_pos
            && let Some(fx) = usable_particle_template_name(detonation_fx_name)
        {
            let impact_id = self.spawn_fx_list_marker(
                CombatParticleKind::WeaponImpact,
                fx,
                impact,
                frame,
                Some(shooter),
                target,
            );
            if let Some(e) = self.active_systems.get_mut(&impact_id)
                && !detonation_ocl_name.is_empty()
            {
                e.ocl_list_name = detonation_ocl_name.to_string();
            }
            let _ = dispatch_fx(
                fx,
                impact,
                Some(impact),
                0.0,
                override_radius,
                drawable_matrix,
            );
            ids.push(impact_id);
        }
        ids
    }

    /// Host marker for an authored FXList that is not itself a ParticleSystem.
    /// Skips the generic preset client mirror (C++ never creates `MuzzleFlash`).
    pub fn spawn_fx_list_marker(
        &mut self,
        kind: CombatParticleKind,
        fx_list_name: &str,
        position: Vec3,
        frame: u32,
        source: Option<ObjectId>,
        target: Option<ObjectId>,
    ) -> u32 {
        let id = self.next_id;
        self.current_frame = self.current_frame.max(frame);
        self.next_id = self.next_id.saturating_add(1).max(1);
        let entry = CombatParticleSystemEntry {
            id,
            kind,
            template_name: fx_list_name.to_string(),
            position,
            source_object: source,
            target_object: target,
            spawned_frame: frame,
            active: true,
            client_system_id: None,
            fx_list_name: fx_list_name.to_string(),
            ocl_list_name: String::new(),
            attach_offset: Vec3::ZERO,
            attachment: None,
        };
        self.insert_system(entry);
        self.spawned_this_frame.push(id);
        id
    }

    /// C++ `W3DModelDraw::handleWeaponFireFX` `setMuzzleFlashHidden(false)`.
    pub fn note_muzzle_flash_unhide(&mut self, source: ObjectId, frame: u32) {
        self.muzzle_flash_until
            .insert(source, frame.saturating_add(1));
    }

    /// C++ ProjectileExhaust residual: in-flight trail particle at projectile pos.
    ///
    /// C++ `WeaponTemplate::fireProjectile` passes one template to the
    /// projectile, and `MissileAIUpdate::doIgnitionState` creates one attached
    /// particle system. Keep the same one-system-per-projectile lifetime here;
    /// the host projectile has no client drawable to attach to, so its world
    /// position is synchronized instead.
    pub fn spawn_projectile_exhaust_core(
        &mut self,
        position: Vec3,
        frame: u32,
        shooter: ObjectId,
        projectile_id: Option<ObjectId>,
        exhaust_name: &str,
        receipts: &mut dyn CombatParticleReceiptSink,
    ) -> Option<u32> {
        let exhaust_name = usable_particle_template_name(exhaust_name)?;
        if let Some(projectile_id) = projectile_id {
            let existing = self.newest_projectile_exhaust(projectile_id, receipts);
            return Some(self.upsert_projectile_exhaust(
                position,
                frame,
                shooter,
                projectile_id,
                exhaust_name,
                existing,
                receipts,
            ));
        }

        let id = self.spawn_with_template(
            CombatParticleKind::ProjectileExhaust,
            exhaust_name.to_string(),
            position,
            frame,
            Some(shooter),
            None,
        );
        Some(id)
    }

    /// Synchronize named projectile exhausts to the current projectile set.
    ///
    /// The C++ missile owns a single attached particle system from ignition to
    /// detonation. The old host residual spawned a new system each logic frame,
    /// leaving every old trail alive. This updates the one live entry and tears
    /// it down as soon as its projectile is absent from the combat snapshot.
    pub fn sync_projectile_exhausts_core(
        &mut self,
        frame: u32,
        projectiles: &[(ObjectId, ObjectId, Vec3, String)],
        receipts: &mut dyn CombatParticleReceiptSink,
    ) {
        self.current_frame = self.current_frame.max(frame);
        // Index this tick only. In the common case each missile has one
        // exhaust and each entry is visited once, independent of salvo size.
        // Duplicates (including failed receipt retirements) must observe the
        // mutations from the previous request, in the original request order.
        enum Trail {
            Missing,
            Single(u32),
            Rescan,
        }
        let mut live = FxHashMap::with_capacity_and_hasher(projectiles.len(), Default::default());
        for &(id, ..) in projectiles {
            live.insert(id, Trail::Missing);
        }
        let mut stale = Vec::new();
        for entry in self.active_systems.values() {
            if entry.kind != CombatParticleKind::ProjectileExhaust {
                continue;
            }
            let Some(id) = entry.target_object else { continue };
            match live.get_mut(&id) {
                None => stale.push(entry.id),
                Some(slot) => {
                    *slot = match slot {
                        Trail::Missing => Trail::Single(entry.id),
                        _ => Trail::Rescan,
                    };
                }
            }
        }

        for (id, shooter, position, name) in projectiles {
            let slot = live.get_mut(id).expect("indexed projectile");
            let trail = std::mem::replace(slot, Trail::Rescan);
            let Some(name) = usable_particle_template_name(name) else {
                match trail {
                    Trail::Missing => {}
                    Trail::Single(system) => self.deactivate_core(system, receipts),
                    Trail::Rescan => self.deactivate_projectile_exhausts_for(*id, receipts),
                }
                continue;
            };
            let existing = match trail {
                Trail::Missing => None,
                Trail::Single(system) => Some(system),
                Trail::Rescan => self.newest_projectile_exhaust(*id, receipts),
            };
            self.upsert_projectile_exhaust(
                *position, frame, *shooter, *id, name, existing, receipts,
            );
        }

        // Keep stale retirement after all updates, in registry order.
        for id in stale {
            self.deactivate_core(id, receipts);
        }
    }

    fn newest_projectile_exhaust(
        &mut self,
        projectile_id: ObjectId,
        receipts: &mut dyn CombatParticleReceiptSink,
    ) -> Option<u32> {
        let mut matching: Vec<(u32, u32)> = self
            .active_systems
            .values()
            .filter(|entry| {
                entry.kind == CombatParticleKind::ProjectileExhaust
                    && entry.target_object == Some(projectile_id)
            })
            .map(|entry| (entry.spawned_frame, entry.id))
            .collect();
        matching.sort_unstable();

        let existing_id = matching.pop().map(|(_, id)| id);
        for (_, duplicate_id) in matching {
            self.deactivate_core(duplicate_id, receipts);
        }

        existing_id
    }

    fn upsert_projectile_exhaust(
        &mut self,
        position: Vec3,
        frame: u32,
        shooter: ObjectId,
        projectile_id: ObjectId,
        exhaust_name: &str,
        existing_id: Option<u32>,
        receipts: &mut dyn CombatParticleReceiptSink,
    ) -> u32 {
        let Some(existing_id) = existing_id else {
            return self.spawn_projectile_exhaust_entry(
                position,
                frame,
                shooter,
                projectile_id,
                exhaust_name,
                receipts,
            );
        };

        let template_matches = self
            .active_systems
            .get(&existing_id)
            .is_some_and(|entry| entry.template_name == exhaust_name);
        if !template_matches {
            self.deactivate_core(existing_id, receipts);
            return self.spawn_projectile_exhaust_entry(
                position,
                frame,
                shooter,
                projectile_id,
                exhaust_name,
                receipts,
            );
        }

        self.update_receipt_position(existing_id, position, receipts);

        if let Some(entry) = self.active_systems.get_mut(&existing_id) {
            entry.position = position;
            entry.source_object = Some(shooter);
            // `ProjectileExhaust` is a ParticleSystem name, not an FXList name.
            entry.fx_list_name.clear();
        }
        existing_id
    }

    fn spawn_projectile_exhaust_entry(
        &mut self,
        position: Vec3,
        frame: u32,
        shooter: ObjectId,
        projectile_id: ObjectId,
        exhaust_name: &str,
        receipts: &mut dyn CombatParticleReceiptSink,
    ) -> u32 {
        let id = self.spawn_with_template(
            CombatParticleKind::ProjectileExhaust,
            exhaust_name.to_string(),
            position,
            frame,
            Some(shooter),
            Some(projectile_id),
        );
        self.bind_source_entry(id, receipts);
        id
    }

    fn deactivate_projectile_exhausts_for(
        &mut self,
        projectile_id: ObjectId,
        receipts: &mut dyn CombatParticleReceiptSink,
    ) {
        let ids: Vec<u32> = self
            .active_systems
            .values()
            .filter(|entry| {
                entry.kind == CombatParticleKind::ProjectileExhaust
                    && entry.target_object == Some(projectile_id)
            })
            .map(|entry| entry.id)
            .collect();
        for id in ids {
            self.deactivate_core(id, receipts);
        }
    }

    /// C++ `ObjectCreationList.cpp:962-969` attach ParticleSystem to a spawned object.
    pub fn attach_named_to_object_core(
        &mut self,
        owner: ObjectId,
        position: Vec3,
        frame: u32,
        template_name: &str,
        receipts: &mut dyn CombatParticleReceiptSink,
    ) -> Option<u32> {
        self.attach_named_to_object_local_core(
            owner,
            position,
            0.0,
            Vec3::ZERO,
            frame,
            template_name,
            CombatParticleKind::ParticleSysBone,
            None,
            receipts,
        )
    }

    pub fn attach_named_to_object_with_visibility_core(
        &mut self,
        owner: ObjectId,
        position: Vec3,
        frame: u32,
        template_name: &str,
        is_shrouded: bool,
        receipts: &mut dyn CombatParticleReceiptSink,
    ) -> Option<u32> {
        self.attach_named_to_object_local_with_visibility_core(
            owner,
            position,
            0.0,
            Vec3::ZERO,
            frame,
            template_name,
            CombatParticleKind::ParticleSysBone,
            None,
            is_shrouded,
            receipts,
        )
    }

    /// C++ create + `setPosition` (local) + `attachToObject` [+ `setSystemLifetime`].
    #[allow(clippy::too_many_arguments)]
    pub fn attach_named_to_object_local_core(
        &mut self,
        owner: ObjectId,
        origin: Vec3,
        yaw: f32,
        local: Vec3,
        frame: u32,
        template_name: &str,
        kind: CombatParticleKind,
        lifetime: Option<u32>,
        receipts: &mut dyn CombatParticleReceiptSink,
    ) -> Option<u32> {
        self.attach_named_to_object_local_with_visibility_core(
            owner,
            origin,
            yaw,
            local,
            frame,
            template_name,
            kind,
            lifetime,
            true,
            receipts,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn attach_named_to_object_local_with_visibility_core(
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
        receipts: &mut dyn CombatParticleReceiptSink,
    ) -> Option<u32> {
        Some(spawn_attached_system(
            self,
            kind,
            template_name,
            owner,
            origin,
            yaw,
            local,
            frame,
            lifetime,
            0.0,
            is_shrouded,
            receipts,
        ))
    }

    /// Active ParticleSysBone IDs per source Object, in creation order.
    /// One registry pass serves a whole live-state sync.
    pub fn active_bone_systems_by_owner(&self) -> FxHashMap<ObjectId, Vec<u32>> {
        let mut by_owner: FxHashMap<ObjectId, Vec<u32>> = FxHashMap::default();
        self.fill_active_bone_systems_by_owner(&mut by_owner);
        by_owner
    }

    /// Populate `out` with active ParticleSysBone IDs per source Object in
    /// creation order, reusing existing map and Vec allocations across frames.
    pub fn fill_active_bone_systems_by_owner(&self, out: &mut FxHashMap<ObjectId, Vec<u32>>) {
        for ids in out.values_mut() {
            ids.clear();
        }
        if self.active_systems.is_empty() {
            out.retain(|_, ids| !ids.is_empty());
            return;
        }
        for entry in self.active_systems.values() {
            if entry.kind == CombatParticleKind::ParticleSysBone
                && let Some(owner) = entry.source_object
            {
                out.entry(owner).or_default().push(entry.id);
            }
        }
        out.retain(|_, ids| {
            if ids.is_empty() {
                false
            } else {
                if ids.len() > 1 {
                    ids.sort_unstable();
                }
                true
            }
        });
    }

    pub fn active_system_count(&self) -> usize {
        self.active_systems.len()
    }

    /// Count active ParticleSysBone systems owned by `owner` without allocating.
    pub fn active_bone_system_count_for_owner(&self, owner: ObjectId) -> usize {
        if self.active_systems.is_empty() {
            return 0;
        }
        self.active_systems
            .values()
            .filter(|entry| {
                entry.kind == CombatParticleKind::ParticleSysBone
                    && entry.source_object == Some(owner)
            })
            .count()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn replace_body_auto_particles_with_bones_core(
        &mut self,
        owner: ObjectId,
        position: Vec3,
        frame: u32,
        aflame: bool,
        prefix_bones: &[(String, Vec<Vec3>)],
        receipts: &mut dyn CombatParticleReceiptSink,
        random: &mut game_engine::common::random_value::RandomState,
    ) {
        let specs = body_auto_particle_specs(aflame, &self.body_auto_particle_effective);
        let locals = specs
            .iter()
            .map(|spec| {
                prefix_bones
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(&spec.prefix))
                    .map(|(_, bones)| bones.iter().map(|world| *world - position).collect())
                    .unwrap_or_default()
            })
            .collect();
        self.replace_body_auto_particles_resolved_core(
            owner, position, frame, specs, locals, 0.0, None, receipts, random,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn replace_body_auto_particles_resolved_core<P: CombatParticleReceiptSink + ?Sized>(
        &mut self,
        owner: ObjectId,
        position: Vec3,
        frame: u32,
        specs: Vec<BodyAutoParticleSpec>,
        locals: Vec<Vec<Vec3>>,
        yaw: f32,
        is_shrouded: Option<bool>,
        receipts: &mut P,
        random: &mut game_engine::common::random_value::RandomState,
    ) {
        let stale = self.attached_ids(owner, |kind| {
            matches!(
                kind,
                CombatParticleKind::BodyFire | CombatParticleKind::BodySmoke
            )
        });
        for id in stale {
            self.deactivate_core(id, receipts);
        }
        for (spec, locals) in specs.into_iter().zip(locals) {
            let Some(template) = usable_particle_template_name(spec.template.as_str()) else {
                continue;
            };
            spawn_body_systems_on_bones(
                self,
                spec.kind,
                template,
                owner,
                position,
                yaw,
                frame,
                spec.max_systems,
                &locals,
                is_shrouded.unwrap_or(true),
                receipts,
                random,
            );
        }
    }

    pub fn has_body_particles(&self, owner: ObjectId) -> bool {
        self.active_systems.values().any(|entry| {
            matches!(
                entry.kind,
                CombatParticleKind::BodyFire | CombatParticleKind::BodySmoke
            ) && entry.source_object == Some(owner)
        })
    }

    pub fn follow_attached_body_particles(&mut self, owner: ObjectId, position: Vec3, yaw: f32) {
        let ids = self.attached_ids(owner, |kind| {
            matches!(
                kind,
                CombatParticleKind::BodyFire
                    | CombatParticleKind::BodySmoke
                    | CombatParticleKind::DisableFx
            )
        });
        for id in ids {
            if let Some(entry) = self.active_systems.get_mut(&id) {
                // C++ `ParticleSystem::update`: parentXfrm * local. Do not write
                // world into leftover `setPosition` (that field is local).
                entry.position = rotate_yaw_host(position, yaw, entry.attach_offset);
            }
        }
    }

    /// HeightDie destroys systems attached to this receiving object only.
    pub fn destroy_attached_to_object_core(
        &mut self,
        owner: ObjectId,
        receipts: &mut dyn CombatParticleReceiptSink,
    ) {
        let ids = self.attached_ids(owner, |_| true);
        for id in ids {
            self.deactivate_core(id, receipts);
        }
    }

    pub fn deactivate_core<P: CombatParticleReceiptSink + ?Sized>(
        &mut self,
        id: u32,
        receipts: &mut P,
    ) {
        let _ = self.try_deactivate_core(id, receipts);
    }

    /// Keep the ownership receipt until its actual client resource retires.
    /// Callers holding an attached ID must retain it when this returns false.
    pub fn try_deactivate_core<P: CombatParticleReceiptSink + ?Sized>(
        &mut self,
        id: u32,
        receipts: &mut P,
    ) -> bool {
        if receipts.has_receipt(id) && !receipts.retire_receipt(id) {
            return false;
        }
        let Some(entry) = self.retire_system(id) else {
            return true;
        };
        entry.client_system_id = None;
        receipts.remove_receipt(id);
        true
    }
}

/// C++ `INI::parseParticleSystemTemplate` treats `None` as a null template.
/// Keep that sentinel out of the runtime registry rather than inventing a
/// system named `None`.
pub fn usable_particle_template_name(name: &str) -> Option<&str> {
    let name = name.trim();
    (!name.is_empty() && !name.eq_ignore_ascii_case("none")).then_some(name)
}

/// C++ `MAX_BONES` in `ActiveBody::createParticleSystems`.
pub const MAX_BODY_PARTICLE_BONES: usize = 16;

pub struct BodyAutoParticleSpec {
    pub kind: CombatParticleKind,
    pub prefix: String,
    pub template: String,
    pub max_systems: i32,
}

/// C++ `ActiveBody::updateBodyParticleSystems` Small+Medium+Large + aflame swap.
pub fn body_auto_particle_specs(
    aflame: bool,
    data: &game_engine::common::ini::ini_game_data::BodyAutoParticleRules,
) -> Vec<BodyAutoParticleSpec> {
    let count_modifier = if aflame { 2i32 } else { 1i32 };
    let mut specs = vec![
        BodyAutoParticleSpec {
            kind: CombatParticleKind::BodyFire,
            prefix: data.fire_small_prefix.clone(),
            template: if aflame {
                data.fire_medium_system.clone()
            } else {
                data.fire_small_system.clone()
            },
            max_systems: data.fire_small_max.saturating_mul(count_modifier),
        },
        BodyAutoParticleSpec {
            kind: CombatParticleKind::BodyFire,
            prefix: data.fire_medium_prefix.clone(),
            template: if aflame {
                data.fire_large_system.clone()
            } else {
                data.fire_medium_system.clone()
            },
            max_systems: data.fire_medium_max.saturating_mul(count_modifier),
        },
        BodyAutoParticleSpec {
            kind: CombatParticleKind::BodyFire,
            prefix: data.fire_large_prefix.clone(),
            template: data.fire_large_system.clone(),
            max_systems: data.fire_large_max.saturating_mul(count_modifier),
        },
        BodyAutoParticleSpec {
            kind: CombatParticleKind::BodySmoke,
            prefix: data.smoke_small_prefix.clone(),
            template: if aflame {
                data.fire_small_system.clone()
            } else {
                data.smoke_small_system.clone()
            },
            max_systems: data.smoke_small_max.saturating_mul(count_modifier),
        },
        BodyAutoParticleSpec {
            kind: CombatParticleKind::BodySmoke,
            prefix: data.smoke_medium_prefix.clone(),
            template: if aflame {
                data.fire_small_system.clone()
            } else {
                data.smoke_medium_system.clone()
            },
            max_systems: data.smoke_medium_max.saturating_mul(count_modifier),
        },
        BodyAutoParticleSpec {
            kind: CombatParticleKind::BodySmoke,
            prefix: data.smoke_large_prefix.clone(),
            template: if aflame {
                data.fire_small_system.clone()
            } else {
                data.smoke_large_system.clone()
            },
            max_systems: data.smoke_large_max.saturating_mul(count_modifier),
        },
    ];
    if aflame {
        specs.push(BodyAutoParticleSpec {
            kind: CombatParticleKind::BodyFire,
            prefix: data.aflame_prefix.clone(),
            template: data.aflame_system.clone(),
            max_systems: data.aflame_max.saturating_mul(count_modifier),
        });
    }
    specs
}

pub fn host_local_to_cpp(local: Vec3) -> glam::Vec3 {
    glam::Vec3::new(local.x, local.z, local.y)
}

pub fn rotate_yaw_host(origin: Vec3, yaw: f32, local: Vec3) -> Vec3 {
    let (sin, cos) = yaw.p_sin_cos();
    Vec3::new(
        origin.x + local.x * cos - local.z * sin,
        origin.y + local.y,
        origin.z + local.x * sin + local.z * cos,
    )
}

/// C++ create + local `setPosition` + attach. Never an unattached xyz preset.
#[allow(clippy::too_many_arguments)]
pub fn spawn_attached_system<P: CombatParticleReceiptSink + ?Sized>(
    registry: &mut CombatParticleRegistry,
    kind: CombatParticleKind,
    template: &str,
    owner: ObjectId,
    origin: Vec3,
    yaw: f32,
    local: Vec3,
    frame: u32,
    lifetime: Option<u32>,
    local_z_rot: f32,
    _is_shrouded: bool,
    receipts: &mut P,
) -> u32 {
    let world = rotate_yaw_host(origin, yaw, local);
    let id = registry.next_id;
    registry.next_id = registry.next_id.saturating_add(1).max(1);
    registry.current_frame = registry.current_frame.max(frame);
    let mut entry = CombatParticleSystemEntry {
        id,
        kind,
        template_name: template.to_string(),
        position: world,
        source_object: Some(owner),
        target_object: None,
        spawned_frame: frame,
        active: true,
        client_system_id: None,
        fx_list_name: String::new(),
        ocl_list_name: String::new(),
        attach_offset: local,
        attachment: Some(CombatParticleAttachment {
            owner,
            local_offset: local,
            lifetime,
            local_z_rotation: local_z_rot,
            bone_name: None,
        }),
    };
    entry.client_system_id = receipts.stamp_receipt(&entry);
    registry.insert_system(entry);
    registry.spawned_this_frame.push(id);
    id
}

/// C++ `ActiveBody::createParticleSystems` random unused-bone pick.
#[allow(clippy::too_many_arguments)]
fn spawn_body_systems_on_bones<P: CombatParticleReceiptSink + ?Sized>(
    registry: &mut CombatParticleRegistry,
    kind: CombatParticleKind,
    template: &str,
    owner: ObjectId,
    object_origin: Vec3,
    yaw: f32,
    frame: u32,
    max_systems: i32,
    bone_locals: &[Vec3],
    is_shrouded: bool,
    receipts: &mut P,
    random: &mut game_engine::common::random_value::RandomState,
) {
    if max_systems <= 0 || bone_locals.is_empty() {
        return;
    }
    let num_bones = bone_locals.len();
    let target_count = usize::min(max_systems as usize, num_bones);
    let mut used = vec![false; num_bones];
    for i in 0..target_count {
        let available = target_count - i;
        // ActiveBody.cpp999-1002: pick among this operation's unused prefix
        // slots. Empty/single choices never consume the receiving stream.
        let pick = if available <= 1 {
            0
        } else {
            random.next_u32() as usize % available
        };
        let mut selected = None;
        let mut free_count = 0usize;
        for (idx, used_bone) in used.iter().enumerate() {
            if *used_bone {
                continue;
            }
            if free_count == pick {
                selected = Some(idx);
                break;
            }
            free_count += 1;
        }
        let Some(bone_index) = selected else {
            continue;
        };
        used[bone_index] = true;
        spawn_attached_system(
            registry,
            kind,
            template,
            owner,
            object_origin,
            yaw,
            bone_locals[bone_index],
            frame,
            None,
            0.0,
            is_shrouded,
            receipts,
        );
    }
}

#[cfg(test)]
mod tests;
