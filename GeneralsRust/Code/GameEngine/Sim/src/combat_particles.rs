//! Combat-particle registry state, behavior, and save-wire types.
//!
//! The client receipt namespace and presentation pose/bone resolution remain
//! host-owned. This module owns the canonical registry and its saved records.
//! Client resources enter core behavior only through the
//! foreign-type-free [`CombatParticleReceiptSink`] seam.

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

    /// Death feedback: explosion + smoke at the corpse position.
    pub fn spawn_death_fx(
        &mut self,
        position: Vec3,
        frame: u32,
        victim: ObjectId,
        is_structure: bool,
        victim_team: Team,
    ) -> Vec<u32> {
        self.spawn_death_fx_for_type(
            position,
            frame,
            victim,
            is_structure,
            victim_team,
            DeathOutcome::Normal,
        )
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

    /// Audio event name residual for death scream / die cue by DeathType.
    pub fn death_audio_event_name(is_structure: bool, death_type: DeathOutcome) -> &'static str {
        if is_structure {
            return "BuildingDie";
        }
        match death_type {
            DeathOutcome::Burned => "UnitDieBurned",
            DeathOutcome::Poisoned | DeathOutcome::PoisonedBeta | DeathOutcome::PoisonedGamma => {
                "UnitDiePoisoned"
            }
            DeathOutcome::Lasered => "UnitDieLasered",
            DeathOutcome::Exploded | DeathOutcome::Detonated | DeathOutcome::Suicided => {
                "UnitDieExploded"
            }
            DeathOutcome::Crushed | DeathOutcome::Splatted => "UnitDieCrushed",
            _ => "UnitDie",
        }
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

    /// True while the live drawable should show muzzle-flash subobjects.
    pub fn muzzle_flash_is_visible(&self, source: ObjectId, frame: u32) -> bool {
        self.muzzle_flash_until
            .get(&source)
            .is_some_and(|until| frame <= *until)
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
    let (sin, cos) = yaw.sin_cos();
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
mod tests {
    use super::*;

    fn noop_dispatch(
        _: &str,
        _: Vec3,
        _: Option<Vec3>,
        _: f32,
        _: f32,
        _: Option<glam::Mat4>,
    ) -> bool {
        true
    }

    fn spawn_weapon_fire_fx_for_test(
        registry: &mut CombatParticleRegistry,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
    ) -> Vec<u32> {
        registry.spawn_weapon_fire_fx_named_ocl_oriented_with_dispatch(
            muzzle_pos,
            impact_pos,
            frame,
            shooter,
            target,
            "",
            "",
            "",
            "",
            0.0,
            0.0,
            None,
            &mut noop_dispatch,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_weapon_fire_fx_named_for_test(
        registry: &mut CombatParticleRegistry,
        muzzle_pos: Vec3,
        impact_pos: Option<Vec3>,
        frame: u32,
        shooter: ObjectId,
        target: Option<ObjectId>,
        fire_fx_name: &str,
        detonation_fx_name: &str,
    ) -> Vec<u32> {
        registry.spawn_weapon_fire_fx_named_ocl_oriented_with_dispatch(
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
            None,
            &mut noop_dispatch,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_weapon_fire_fx_named_ocl_for_test(
        registry: &mut CombatParticleRegistry,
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
        registry.spawn_weapon_fire_fx_named_ocl_oriented_with_dispatch(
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
            &mut noop_dispatch,
        )
    }

    #[test]
    fn pristine_body_still_resolves_authored_auto_particle_bones() {
        use game_engine::common::ini::ini_game_data::BodyAutoParticleRules;
        let mut rules = BodyAutoParticleRules::default();
        rules.fire_small_prefix = "FIRESMALL".into();
        rules.fire_small_system = "PristineFireWitness".into();
        rules.fire_small_max = 1;
        let mut registry = CombatParticleRegistry::new();
        registry.admit_body_auto_particle_baseline(rules);
        let owner = ObjectId(901);
        registry.replace_body_auto_particles_with_bones_core(
            owner,
            Vec3::ZERO,
            7,
            false,
            &[("FIRESMALL".into(), vec![Vec3::new(1.0, 0.0, 0.0)])],
            &mut (),
            &mut Default::default(),
        );
        assert!(
            registry
                .systems_of_kind(CombatParticleKind::BodyFire)
                .iter()
                .any(|entry| entry.source_object == Some(owner)
                    && entry.template_name == "PristineFireWitness")
        );
        registry.clear_state();
    }

    #[test]
    fn body_particle_rules_follow_each_registry_and_map_reset_uses_its_baseline() {
        use game_engine::common::ini::ini_game_data::BodyAutoParticleRules;
        let mut a_rules = BodyAutoParticleRules::default();
        a_rules.fire_small_prefix = "FIRESMALL".into();
        a_rules.fire_small_system = "WorldAFire".into();
        a_rules.fire_small_max = 1;
        let mut b_rules = BodyAutoParticleRules::default();
        b_rules.fire_small_prefix = "FIRESMALL".into();
        b_rules.fire_small_system = "WorldBFire".into();
        b_rules.fire_small_max = 2;

        let mut a = CombatParticleRegistry::new();
        let mut b = CombatParticleRegistry::new();
        a.admit_body_auto_particle_baseline(a_rules.clone());
        b.admit_body_auto_particle_baseline(b_rules.clone());
        let map_rules = a_rules
            .clone()
            .overlay_ini_text("GameData\nAutoFireParticleSmallSystem = WorldAMapFire\nEnd")
            .unwrap();
        a.apply_body_auto_particle_map_rules(map_rules);

        let a_map = body_auto_particle_specs(false, &a.body_auto_particle_effective);
        let b_live = body_auto_particle_specs(false, &b.body_auto_particle_effective);
        assert_eq!(a_map[0].template, "WorldAMapFire");
        assert_eq!(b_live[0].template, "WorldBFire");
        a.reset_body_auto_particle_map_rules();
        let a_reset = body_auto_particle_specs(false, &a.body_auto_particle_effective);
        assert_eq!(a_reset[0].template, "WorldAFire");
        assert_eq!(b_live[0].template, "WorldBFire");
    }

    #[test]
    fn body_particle_specs_preserve_empty_templates_prefixes_and_nonpositive_counts() {
        use game_engine::common::ini::ini_game_data::BodyAutoParticleRules;
        let mut rules = BodyAutoParticleRules::default();
        rules.fire_small_prefix.clear();
        rules.fire_small_system.clear();
        rules.fire_small_max = 0;
        rules.fire_medium_prefix = "AuthoredMediumBone".into();
        rules.fire_medium_system = "None".into();
        rules.fire_medium_max = -3;

        let specs = body_auto_particle_specs(false, &rules);
        assert_eq!(specs[0].prefix, "");
        assert_eq!(specs[0].template, "");
        assert_eq!(specs[0].max_systems, 0);
        assert_eq!(specs[1].prefix, "AuthoredMediumBone");
        assert_eq!(specs[1].template, "None");
        assert_eq!(specs[1].max_systems, -3);
    }

    #[test]
    fn leftover_manager_feed_swizzles_host_y_up_to_z_up() {
        // Host `(x, height, z_ground)` → leftover/C++ `(x, y_ground, z_height)`.
        let leftover = host_local_to_cpp(Vec3::new(10.0, 20.0, 30.0));
        assert!((leftover.x - 10.0).abs() < f32::EPSILON);
        assert!((leftover.y - 30.0).abs() < f32::EPSILON);
        assert!((leftover.z - 20.0).abs() < f32::EPSILON);
    }

    #[test]
    fn registry_spawn_death_creates_explosion_and_smoke_entries() {
        let mut reg = CombatParticleRegistry::new();
        let ids = reg.spawn_death_fx(
            Vec3::new(10.0, 0.0, 20.0),
            5,
            ObjectId(42),
            false,
            Team::GLA,
        );
        assert_eq!(ids.len(), 2);
        assert_eq!(reg.active_count(), 2);
        assert_eq!(
            reg.systems_of_kind(CombatParticleKind::DeathExplosion)
                .len(),
            1
        );
        assert_eq!(reg.systems_of_kind(CombatParticleKind::DeathSmoke).len(), 1);
        assert_eq!(reg.destroyed_this_frame().len(), 1);
        assert_eq!(reg.destroyed_this_frame()[0].0, ObjectId(42));
        let explosion = reg.get(ids[0]).expect("explosion entry");
        assert_eq!(explosion.template_name, "MediumExplosion");
        assert!((explosion.position.x - 10.0).abs() < f32::EPSILON);
    }

    #[test]
    fn registry_spawn_fire_creates_muzzle_entry_only() {
        let mut reg = CombatParticleRegistry::new();
        let ids = spawn_weapon_fire_fx_for_test(
            &mut reg,
            Vec3::new(1.0, 0.0, 1.0),
            Some(Vec3::new(50.0, 0.0, 50.0)),
            3,
            ObjectId(1),
            Some(ObjectId(2)),
        );
        // C++ Weapon.cpp:903-939: without an authored DetonationFX list the
        // impact plays nothing — no generic BulletImpact preset spawn.
        assert_eq!(ids.len(), 1);
        assert_eq!(
            reg.systems_of_kind(CombatParticleKind::WeaponMuzzleFlash)
                .len(),
            1
        );
        assert_eq!(
            reg.systems_of_kind(CombatParticleKind::WeaponImpact).len(),
            0
        );
        let muzzle = reg.get(ids[0]).unwrap();
        assert_eq!(muzzle.template_name, "MuzzleFlash");
        assert_eq!(muzzle.source_object, Some(ObjectId(1)));
    }

    #[test]
    fn registry_entries_are_not_just_logs() {
        let mut reg = CombatParticleRegistry::new();
        let id = reg.spawn(
            CombatParticleKind::DeathExplosion,
            Vec3::ZERO,
            0,
            None,
            None,
        );
        // Observable registry entry with stable identity + template.
        let entry = reg.get(id).expect("must exist in registry");
        assert!(entry.active);
        assert!(!entry.template_name.is_empty());
        assert_eq!(reg.system_count(), 1);
        assert_eq!(reg.spawned_this_frame(), &[id]);
    }

    #[test]
    fn restore_from_snapshot_preserves_active_and_retired_systems_in_id_order() {
        let mut reg = CombatParticleRegistry::new();
        let id = reg.spawn(
            CombatParticleKind::WeaponMuzzleFlash,
            Vec3::new(3.0, 0.0, 4.0),
            12,
            Some(ObjectId(1)),
            None,
        );
        let later = reg.spawn(
            CombatParticleKind::DeathExplosion,
            Vec3::ONE,
            13,
            None,
            None,
        );
        reg.deactivate_core(later, &mut ());
        let snap = reg.systems_snapshot();
        let next = reg.next_id();

        let mut loaded = CombatParticleRegistry::new();
        loaded
            .restore_core(next, snap.iter().rev().cloned())
            .unwrap();
        assert_eq!(loaded.active_count(), 1);
        assert_eq!(loaded.system_count(), 2);
        assert_eq!(
            loaded
                .active_systems()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            [id]
        );
        assert!(!loaded.get(later).unwrap().active);
        assert_eq!(loaded.systems_snapshot(), snap);
        let entries: Vec<_> = loaded.systems_in_id_order().collect();
        assert_eq!([entries[0].id, entries[1].id], [id, later]);
        assert!(std::ptr::eq(entries[0], loaded.get(id).unwrap()));
        let entry = loaded.get(id).expect("restored system");
        assert!(entry.active);
        assert_eq!(entry.kind, CombatParticleKind::WeaponMuzzleFlash);
        assert!((entry.position.x - 3.0).abs() < f32::EPSILON);
        assert_eq!(loaded.next_id(), next);
    }

    #[test]
    fn death_type_selects_burn_and_poison_fx() {
        use crate::damage::DeathOutcome as HostDeathType;
        use glam::Vec3;
        let mut reg = CombatParticleRegistry::new();
        let ids = reg.spawn_death_fx_for_type(
            Vec3::ZERO,
            1,
            ObjectId(1),
            false,
            Team::USA,
            HostDeathType::Burned,
        );
        assert_eq!(ids.len(), 2);
        let kinds: Vec<_> = ids
            .iter()
            .filter_map(|id| reg.get(*id).map(|e| e.kind))
            .collect();
        assert!(kinds.contains(&CombatParticleKind::DeathBurn));
        assert!(kinds.contains(&CombatParticleKind::DeathSmoke));

        let mut reg2 = CombatParticleRegistry::new();
        let ids2 = reg2.spawn_death_fx_for_type(
            Vec3::ZERO,
            2,
            ObjectId(2),
            false,
            Team::GLA,
            HostDeathType::Poisoned,
        );
        let kinds2: Vec<_> = ids2
            .iter()
            .filter_map(|id| reg2.get(*id).map(|e| e.kind))
            .collect();
        assert!(kinds2.contains(&CombatParticleKind::DeathPoison));
        assert_eq!(
            CombatParticleRegistry::death_audio_event_name(false, HostDeathType::Lasered),
            "UnitDieLasered"
        );
        assert_eq!(
            CombatParticleRegistry::death_audio_event_name(true, HostDeathType::Burned),
            "BuildingDie"
        );
    }

    #[test]
    fn fire_fx_name_stamped_on_muzzle_and_impact() {
        use glam::Vec3;
        let mut reg = CombatParticleRegistry::new();
        let ids = spawn_weapon_fire_fx_named_for_test(
            &mut reg,
            Vec3::ZERO,
            Some(Vec3::new(1.0, 0.0, 0.0)),
            3,
            ObjectId(9),
            Some(ObjectId(10)),
            "WeaponFX_GenericTankGunNoTracer",
            "WeaponFX_JetMissileDetonation",
        );
        assert_eq!(ids.len(), 2);
        let muzzle = reg.get(ids[0]).expect("muzzle");
        assert_eq!(muzzle.fx_list_name, "WeaponFX_GenericTankGunNoTracer");
        assert_eq!(muzzle.template_name, "WeaponFX_GenericTankGunNoTracer");
        let impact = reg.get(ids[1]).expect("impact");
        assert_eq!(impact.fx_list_name, "WeaponFX_JetMissileDetonation");
    }

    #[test]
    fn impact_detonation_fx_stamps_name() {
        let mut reg = CombatParticleRegistry::new();
        let ids = spawn_weapon_fire_fx_named_for_test(
            &mut reg,
            Vec3::ZERO,
            Some(Vec3::ONE),
            1,
            ObjectId(1),
            Some(ObjectId(2)),
            "FX_Muzzle",
            "FX_Detonate",
        );
        assert_eq!(ids.len(), 2);
        let impact = reg.get(ids[1]).expect("impact");
        assert_eq!(impact.fx_list_name, "FX_Detonate");
        assert_eq!(impact.template_name, "FX_Detonate");
    }

    #[test]
    fn authored_fire_and_detonation_fx_do_not_mirror_client_presets() {
        let mut reg = CombatParticleRegistry::new();
        let ids = spawn_weapon_fire_fx_named_for_test(
            &mut reg,
            Vec3::ZERO,
            Some(Vec3::ONE),
            1,
            ObjectId(1),
            Some(ObjectId(2)),
            "WeaponFX_GenericTankGunNoTracer",
            "WeaponFX_JetMissileDetonation",
        );
        assert_eq!(ids.len(), 2);
        let muzzle = reg.get(ids[0]).expect("muzzle");
        assert!(
            muzzle.client_system_id.is_none(),
            "FireFX is an FXList; ParticleSystems come from dispatch only"
        );
        let impact = reg.get(ids[1]).expect("impact");
        assert!(
            impact.client_system_id.is_none(),
            "DetonationFX is an FXList; ParticleSystems come from dispatch only"
        );
    }

    #[test]
    fn impact_detonation_ocl_stamps_name() {
        let mut reg = CombatParticleRegistry::new();
        let ids = spawn_weapon_fire_fx_named_ocl_for_test(
            &mut reg,
            Vec3::ZERO,
            Some(Vec3::ONE),
            1,
            ObjectId(1),
            Some(ObjectId(2)),
            "FX_Muzzle",
            "FX_Detonate",
            "OCL_FireFieldSmall",
            "OCL_PoisonFieldMedium",
            0.0,
            0.0,
        );
        assert_eq!(ids.len(), 2);
        let muzzle = reg.get(ids[0]).expect("muzzle");
        assert_eq!(muzzle.ocl_list_name, "OCL_FireFieldSmall");
        let impact = reg.get(ids[1]).expect("impact");
        assert_eq!(impact.fx_list_name, "FX_Detonate");
        assert_eq!(impact.ocl_list_name, "OCL_PoisonFieldMedium");
    }

    #[test]
    fn fire_fx_dispatch_accepts_weapon_speed() {
        let mut reg = CombatParticleRegistry::new();
        let ids = spawn_weapon_fire_fx_named_ocl_for_test(
            &mut reg,
            Vec3::ZERO,
            Some(Vec3::new(30.0, 0.0, 0.0)),
            1,
            ObjectId(1),
            Some(ObjectId(2)),
            "WeaponFX_HumveeMachineGun",
            "",
            "",
            "",
            600.0,
            0.0,
        );
        assert!(!ids.is_empty());
    }

    #[test]
    fn fire_fx_dispatch_threads_primary_damage_radius() {
        let mut reg = CombatParticleRegistry::new();
        let ids = spawn_weapon_fire_fx_named_ocl_for_test(
            &mut reg,
            Vec3::ZERO,
            Some(Vec3::new(30.0, 0.0, 0.0)),
            1,
            ObjectId(1),
            Some(ObjectId(2)),
            "WeaponFX_TomahawkMissile",
            "WeaponFX_TomahawkMissileDetonation",
            "",
            "",
            0.0,
            25.0,
        );
        assert_eq!(ids.len(), 2);
    }

    #[test]
    fn empty_detonation_fx_spawns_no_generic_impact_preset() {
        let mut reg = CombatParticleRegistry::new();
        let ids = spawn_weapon_fire_fx_named_ocl_for_test(
            &mut reg,
            Vec3::ZERO,
            Some(Vec3::ONE),
            1,
            ObjectId(1),
            Some(ObjectId(2)),
            "FX_Muzzle",
            "",
            "",
            "",
            0.0,
            0.0,
        );
        // C++ Weapon.cpp:903-939 plays nothing at the impact without an
        // authored DetonationFX list — never a generic BulletImpact preset.
        assert_eq!(ids.len(), 1, "only the muzzle entry may spawn");
        assert!(
            !reg.active_systems
                .values()
                .any(|entry| entry.kind == CombatParticleKind::WeaponImpact),
        );
    }

    #[test]
    fn one_shot_systems_deactivate_once_system_lifetime_elapses() {
        let mut reg = CombatParticleRegistry::new();
        let explosion = reg.spawn(
            CombatParticleKind::DeathExplosion,
            Vec3::ZERO,
            5,
            Some(ObjectId(1)),
            None,
        );
        let smoke = reg.spawn(
            CombatParticleKind::DeathSmoke,
            Vec3::ZERO,
            5,
            Some(ObjectId(1)),
            None,
        );

        // Registry frame still at 0: lifetime has not elapsed.
        reg.clear_frame_events_core(&mut ());
        assert!(reg.get(explosion).expect("explosion").active);

        // frame - spawned_frame reaches the 2-frame MediumExplosion lifetime.
        reg.sync_projectile_exhausts_core(7, &[], &mut ());
        reg.clear_frame_events_core(&mut ());
        assert!(!reg.get(explosion).expect("explosion").active);
        // SmokePlume residual lives 600 frames — untouched at 7.
        assert!(reg.get(smoke).expect("smoke").active);

        reg.sync_projectile_exhausts_core(605, &[], &mut ());
        reg.clear_frame_events_core(&mut ());
        assert!(!reg.get(smoke).expect("smoke").active);
    }

    #[test]
    fn salvo_keeps_newest_trail_and_observes_repeated_updates_in_order() {
        let mut reg = CombatParticleRegistry::new();
        let shooter = ObjectId(12);
        let mut spawn = |id| reg.spawn_with_template(
            CombatParticleKind::ProjectileExhaust, "Jet".into(), Vec3::ZERO,
            8, Some(shooter), id,
        );
        let old = spawn(Some(ObjectId(1)));
        let newest = spawn(Some(ObjectId(1)));
        let stale = spawn(Some(ObjectId(2)));
        let free = spawn(None);
        reg.clear_frame_events_core(&mut ());
        let mut salvo: Vec<_> = (3..1027)
            .map(|i| (ObjectId(i), shooter, Vec3::X, "Jet".to_owned()))
            .collect();
        salvo.extend([
            (ObjectId(1), shooter, Vec3::Y, "Jet".into()),
            (ObjectId(3), shooter, Vec3::ZERO, "None".into()),
            (ObjectId(4), shooter, Vec3::Z, "Smoke".into()),
        ]);
        reg.sync_projectile_exhausts_core(9, &salvo, &mut ());
        let trails = &reg.active_systems;
        assert_eq!(trails.len(), 1025);
        assert!(trails.contains_key(&free));
        assert!(!trails.contains_key(&old));
        assert!(!trails.contains_key(&stale));
        assert_eq!(trails[&newest].position, Vec3::Y);
        assert_eq!(trails.last_key_value().unwrap().1.template_name, "Smoke");
        assert_eq!(reg.spawned_this_frame().len(), 1025);
    }

    #[test]
    fn projectile_exhaust_reuses_one_named_system_and_stops_with_projectile() {
        let mut reg = CombatParticleRegistry::new();
        let projectile = ObjectId(700);
        let shooter = ObjectId(42);
        let first_position = Vec3::new(4.0, 2.0, 8.0);

        reg.sync_projectile_exhausts_core(
            10,
            &[(
                projectile,
                shooter,
                first_position,
                "TowMissileExhaust".to_string(),
            )],
            &mut (),
        );
        let exhaust = reg
            .systems_of_kind(CombatParticleKind::ProjectileExhaust)
            .pop()
            .expect("one live projectile exhaust");
        let exhaust_id = exhaust.id;
        assert_eq!(exhaust.template_name, "TowMissileExhaust");
        assert!(exhaust.fx_list_name.is_empty());
        assert_eq!(reg.spawned_this_frame(), &[exhaust_id]);

        let moved_position = Vec3::new(12.0, 3.0, 20.0);
        reg.clear_frame_events_core(&mut ());
        reg.sync_projectile_exhausts_core(
            11,
            &[(
                projectile,
                shooter,
                moved_position,
                "TowMissileExhaust".to_string(),
            )],
            &mut (),
        );
        let exhausts = reg.systems_of_kind(CombatParticleKind::ProjectileExhaust);
        assert_eq!(
            exhausts.len(),
            1,
            "one C++-style attached exhaust per missile"
        );
        assert_eq!(
            exhausts[0].id, exhaust_id,
            "trail keeps its identity while flying"
        );
        assert_eq!(exhausts[0].position, moved_position);
        assert_eq!(
            reg.spawned_this_frame(),
            &[] as &[u32],
            "a position update must not create another particle system"
        );

        let no_projectiles: [(ObjectId, ObjectId, Vec3, String); 0] = [];
        reg.sync_projectile_exhausts_core(12, &no_projectiles, &mut ());
        assert!(
            !reg.get(exhaust_id).expect("retained history entry").active,
            "trail is destroyed when the projectile impacts or expires"
        );
        assert!(
            reg.systems_of_kind(CombatParticleKind::ProjectileExhaust)
                .is_empty()
        );

        reg.sync_projectile_exhausts_core(
            13,
            &[(ObjectId(701), shooter, Vec3::ZERO, "None".to_string())],
            &mut (),
        );
        assert_eq!(
            reg.systems_of_kind(CombatParticleKind::ProjectileExhaust)
                .len(),
            0,
            "the C++ ParticleSystem `None` sentinel must not become a live trail"
        );
    }

    #[test]
    fn authored_fire_fx_is_not_generic_muzzle_preset() {
        let mut reg = CombatParticleRegistry::new();
        let ids = spawn_weapon_fire_fx_named_for_test(
            &mut reg,
            Vec3::new(4.0, 1.0, 8.0),
            Some(Vec3::new(10.0, 0.0, 10.0)),
            7,
            ObjectId(3),
            Some(ObjectId(4)),
            "WeaponFX_GenericTankGunNoTracer",
            "",
        );
        assert!(!ids.is_empty());
        let muzzle = reg.get(ids[0]).expect("muzzle");
        assert_eq!(muzzle.fx_list_name, "WeaponFX_GenericTankGunNoTracer");
        assert_ne!(
            muzzle.template_name, "MuzzleFlash",
            "authored FireFX must not spawn the generic MuzzleFlash preset"
        );
        assert!(reg.muzzle_flash_is_visible(ObjectId(3), 7));
        assert!(reg.muzzle_flash_is_visible(ObjectId(3), 8));
        assert!(!reg.muzzle_flash_is_visible(ObjectId(3), 9));
    }

    #[test]
    fn particle_sys_bone_sits_on_local_offset_not_origin() {
        let mut reg = CombatParticleRegistry::new();
        let owner = ObjectId(21);
        let origin = Vec3::new(10.0, 0.0, 4.0);
        let local = Vec3::new(3.0, 2.0, 1.0);
        let id = reg
            .attach_named_to_object_local_core(
                owner,
                origin,
                0.0,
                local,
                1,
                "DieselSmoke",
                CombatParticleKind::ParticleSysBone,
                None,
                &mut (),
            )
            .expect("bone system");
        let entry = reg.get(id).expect("entry");
        assert!((entry.attach_offset - local).length() < 0.01);
        assert!((entry.position - (origin + local)).length() < 0.01);
        assert!((entry.position - origin).length() > 0.5);
    }

    #[test]
    fn burst_cleanup_tracks_live_owners_restore_and_reassignment() {
        use CombatParticleKind::*;
        let mut reg = CombatParticleRegistry::new();
        let (a, b) = (ObjectId(1), ObjectId(2));
        let fire = reg.spawn(BodyFire, Vec3::ZERO, 1, Some(a), None);
        let trail = reg.spawn(ProjectileExhaust, Vec3::ZERO, 1, Some(b), Some(a));
        let other = reg.spawn(DisableFx, Vec3::ZERO, 1, Some(b), None);
        assert_eq!(reg.attached_ids(a, |_| true), [fire, trail]);
        let smoke = reg.spawn(BodySmoke, Vec3::ZERO, 1, Some(a), None);
        assert_eq!(reg.attached_ids(a, |_| true), [fire, trail, smoke]);
        reg.retire_system(trail).unwrap();
        assert_eq!(reg.attached_ids(a, |_| true), [fire, smoke]);
        reg.get_active_mut(smoke).unwrap().source_object = Some(b);
        assert_eq!(reg.attached_ids(b, |_| true), [other, smoke]);
        let mut saved = reg.systems_snapshot();
        saved.reverse();
        reg.restore_core(reg.next_id(), saved).unwrap();
        assert_eq!(reg.attached_ids(b, |_| true), [other, smoke]);
        reg.destroy_attached_to_object_core(b, &mut ());
        assert_eq!(reg.active_count(), 1);
        assert_eq!(reg.attached_ids(a, |_| true), [fire]);
        assert!(reg.attached_ids(b, |_| true).is_empty());
    }

    #[test]
    fn attached_fire_follows_parent_times_local_yaw() {
        use game_engine::common::ini::ini_game_data::BodyAutoParticleRules;
        let mut reg = CombatParticleRegistry::new();
        let mut rules = BodyAutoParticleRules::default();
        rules.fire_small_prefix = "FIRESMALL".into();
        rules.fire_small_system = "FireSmall".into();
        rules.fire_small_max = 1;
        reg.admit_body_auto_particle_baseline(rules);
        let owner = ObjectId(3);
        let origin = Vec3::new(0.0, 0.0, 0.0);
        let fire_bone = Vec3::new(5.0, 2.0, 0.0);
        reg.replace_body_auto_particles_with_bones_core(
            owner,
            origin,
            1,
            false,
            &[("FIRESMALL".to_string(), vec![fire_bone])],
            &mut (),
            &mut Default::default(),
        );
        let yaw = std::f32::consts::FRAC_PI_2;
        reg.follow_attached_body_particles(owner, origin, yaw);
        let fire = reg
            .systems_of_kind(CombatParticleKind::BodyFire)
            .into_iter()
            .next()
            .expect("fire");
        let expected = rotate_yaw_host(origin, yaw, fire_bone);
        assert!(
            (fire.position - expected).length() < 0.01,
            "fire must rotate with hull, got {:?} expected {:?}",
            fire.position,
            expected
        );
        assert!(
            (fire.position - fire_bone).length() > 0.5,
            "world translation follow would stay at {:?}",
            fire_bone
        );
    }

    #[test]
    fn archived_attachment_retains_exact_coordinates_and_authored_bone() {
        let owner = ObjectId(77);
        let mut registry = CombatParticleRegistry::new();
        let id = registry.spawn(
            CombatParticleKind::ParticleSysBone,
            Vec3::new(91.0, 92.0, 93.0),
            7,
            Some(owner),
            None,
        );
        let attachment = CombatParticleAttachment {
            owner,
            local_offset: Vec3::new(2.5, -3.25, -0.0),
            lifetime: Some(45),
            local_z_rotation: 0.75,
            bone_name: Some("SMOKE01".to_owned()),
        };
        registry.get_active_mut(id).unwrap().attachment = Some(attachment.clone());
        let bytes = generals_save::codec::encode(&registry.snapshot_for_save()).unwrap();
        let saved: CombatParticleRegistrySnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
        saved.validate().unwrap();

        let mut receiver = CombatParticleRegistry::new();
        receiver.restore_core(saved.next_id, saved.systems).unwrap();
        let restored = receiver.get_active(id).unwrap().attachment.as_ref().unwrap();
        assert_eq!(restored, &attachment);
        assert_eq!(restored.local_offset.z.to_bits(), (-0.0f32).to_bits());

        registry.retire_system(id).unwrap();
        assert!(registry.get(id).unwrap().attachment.is_some());
        let retired = registry.snapshot_for_save();
        retired.validate().unwrap();
        assert!(retired.systems[0].attachment.is_none());
    }

    #[test]
    fn active_system_iteration_and_expiry_sweep_follow_id_order() {
        struct RecordingSink(Vec<u32>);

        impl CombatParticleReceiptSink for RecordingSink {
            fn has_receipt(&mut self, id: u32) -> bool {
                self.0.push(id);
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

        let mut source = CombatParticleRegistry::new();
        let ids: Vec<u32> = (0..5)
            .map(|_| {
                source.spawn(
                    CombatParticleKind::DeathExplosion,
                    Vec3::ZERO,
                    0,
                    None,
                    None,
                )
            })
            .collect();
        let snap = source.systems_snapshot();
        let scrambled = [
            snap[4].clone(),
            snap[1].clone(),
            snap[3].clone(),
            snap[0].clone(),
            snap[2].clone(),
        ];

        let mut reg = CombatParticleRegistry::new();
        reg.restore_core(source.next_id(), scrambled).unwrap();
        assert_eq!(
            reg.active_systems()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            ids
        );
        assert_eq!(
            reg.systems_of_kind(CombatParticleKind::DeathExplosion)
                .into_iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            ids
        );
        assert_eq!(
            reg.active_system_entries_mut()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            ids
        );

        let mut sink = RecordingSink(Vec::new());
        reg.sweep_expired_systems_core(100, &mut sink);
        // `has_receipt` runs in ascending ID order during both expiry scan (line 403)
        // and retire confirmation (line 1311).
        let expected_calls = [ids.as_slice(), ids.as_slice()].concat();
        assert_eq!(sink.0, expected_calls);
        assert_eq!(reg.active_count(), 0);
    }
}
