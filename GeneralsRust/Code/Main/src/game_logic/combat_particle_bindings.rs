//! Runtime receipts connect canonical host entries to the actual receiving
//! client manager namespace. Saved numeric IDs alone never confer ownership.
use super::*;
use std::collections::{HashMap, HashSet};

#[cfg(feature = "game_client")]
use game_client::effects::particle_manager::ParticleSystemOwner;

#[derive(Debug)]
pub(super) struct ClientParticleBinding {
    pub(super) id: u32,
    #[cfg(feature = "game_client")]
    owner: ParticleSystemOwner,
}

#[derive(Debug, Default)]
pub(super) struct ClientParticleBindings {
    entries: HashMap<u32, ClientParticleBinding>,
    // Only one namespace may have live receipts. The older entries retain
    // their own generation so a reset can reuse IDs without aliasing them.
    #[cfg(feature = "game_client")]
    receiving: Option<(ParticleSystemOwner, usize)>,
}

impl ClientParticleBindings {
    pub(super) fn get(&self, host_id: &u32) -> Option<&ClientParticleBinding> {
        self.entries.get(host_id)
    }

    #[cfg(feature = "game_client")]
    fn accepts(&self, owner: &ParticleSystemOwner) -> bool {
        self.receiving
            .as_ref()
            .is_none_or(|(current, _)| current == owner || !current.is_live())
    }

    pub(super) fn can_clear(&self) -> bool {
        #[cfg(feature = "game_client")]
        {
            self.receiving
                .as_ref()
                .is_none_or(|(owner, _)| !owner.is_live())
        }
        #[cfg(not(feature = "game_client"))]
        true
    }

    #[cfg(feature = "game_client")]
    fn insert(&mut self, host_id: u32, binding: ClientParticleBinding) {
        debug_assert!(self.accepts(&binding.owner));
        match &mut self.receiving {
            Some((owner, count)) if *owner == binding.owner => *count += 1,
            _ => self.receiving = Some((binding.owner.clone(), 1)),
        }
        if let Some(previous) = self.entries.insert(host_id, binding) {
            self.release(&previous.owner);
        }
    }

    #[cfg(feature = "game_client")]
    fn release(&mut self, owner: &ParticleSystemOwner) {
        if let Some((current, count)) = self.receiving.as_mut() {
            if current == owner {
                *count -= 1;
                if *count == 0 {
                    self.receiving = None;
                }
            }
        }
    }

    pub(super) fn remove(&mut self, host_id: &u32) -> Option<ClientParticleBinding> {
        let binding = self.entries.remove(host_id)?;
        #[cfg(feature = "game_client")]
        self.release(&binding.owner);
        Some(binding)
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        #[cfg(feature = "game_client")]
        {
            self.receiving = None;
        }
    }
}

/// A short, explicit loan of the exact receiving presentation lifetime.
/// An absent manager is an actual headless capability, never an active slot.
pub trait ParticleBindingAccess {
    #[cfg(feature = "game_client")]
    fn particle_systems_mut(&mut self) -> Option<&mut game_client::effects::ParticleSystemManager>;
}

/// Crate-private receiving pose capability. Keep NativeSlaveSource out of the
/// public particle binding API; only admitted Main presentation paths need it.
pub(crate) trait ReceivingParticlePoseAccess: ParticleBindingAccess {
    fn skips_host_state_particles(
        &mut self,
        _identity: &crate::assets::LiveDrawPlaybackIdentity,
        _module_tag: &str,
        _has_transition: bool,
    ) -> bool {
        false
    }
    /// Receiving live bones for one already admitted Draw source. None means
    /// this adapter has no native installed-pose capability.
    fn current_bone_transforms(
        &mut self,
        _source: &crate::game_logic::NativeSlaveSource,
        _bone: &str,
        _start: i32,
        _limit: usize,
    ) -> Result<Option<Vec<glam::Mat4>>, String> {
        Ok(None)
    }
    /// Immutable receiving asset pose for a bone when no installed pose is
    /// available (headless mode or a genuine current-pose bone miss).
    fn pristine_bone_transforms(
        &mut self,
        _source: &crate::game_logic::NativeSlaveSource,
        _bone: &str,
        _start: i32,
        _limit: usize,
    ) -> Result<Option<Vec<glam::Mat4>>, String> {
        Ok(None)
    }
    fn receiving_local_player_id(&self) -> Option<u32> {
        None
    }
    /// Whether this adapter can supply named bone poses (`current_bone_transforms`
    /// or `pristine_bone_transforms`). When false, named-bone ParticleSysBone
    /// entries are guaranteed no-ops and do not need per-frame resolution.
    fn has_bone_pose_capability(&self) -> bool {
        true
    }
    /// Whether this adapter holds a live client view whose transition-skipping
    /// state can vary independently of `Object::model_condition_bits`.
    fn has_client_view(&self) -> bool {
        true
    }
}
#[cfg(feature = "game_client")]
impl ParticleBindingAccess for game_client::effects::ParticleSystemManager {
    fn particle_systems_mut(&mut self) -> Option<&mut game_client::effects::ParticleSystemManager> {
        Some(self)
    }
}
impl ParticleBindingAccess for () {
    #[cfg(feature = "game_client")]
    fn particle_systems_mut(&mut self) -> Option<&mut game_client::effects::ParticleSystemManager> {
        None
    }
}
impl<T: ParticleBindingAccess + ?Sized> ParticleBindingAccess for Option<&mut T> {
    #[cfg(feature = "game_client")]
    fn particle_systems_mut(&mut self) -> Option<&mut game_client::effects::ParticleSystemManager> {
        self.as_deref_mut()?.particle_systems_mut()
    }
}
impl ParticleBindingAccess for crate::game_logic::ScriptPresentationEffects<'_> {
    #[cfg(feature = "game_client")]
    fn particle_systems_mut(&mut self) -> Option<&mut game_client::effects::ParticleSystemManager> {
        self.particle_systems_mut()
    }
}
impl ReceivingParticlePoseAccess for () {
    fn has_bone_pose_capability(&self) -> bool {
        false
    }
    fn has_client_view(&self) -> bool {
        false
    }
}
impl ReceivingParticlePoseAccess for crate::game_logic::ScriptPresentationEffects<'_> {
    fn skips_host_state_particles(
        &mut self,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        module_tag: &str,
        has_transition: bool,
    ) -> bool {
        self.view.as_deref_mut().is_some_and(|view| {
            view.skips_host_state_particles(identity, module_tag, has_transition)
        })
    }

    fn current_bone_transforms(
        &mut self,
        source: &crate::game_logic::NativeSlaveSource,
        bone: &str,
        start: i32,
        limit: usize,
    ) -> Result<Option<Vec<glam::Mat4>>, String> {
        #[cfg(feature = "game_client")]
        {
            self.view
                .as_deref_mut()
                .map(|view| view.current_client_bone_transforms(source, bone, start, limit))
                .transpose()
        }
        #[cfg(not(feature = "game_client"))]
        {
            let _ = (source, bone, start, limit);
            Ok(None)
        }
    }
    fn pristine_bone_transforms(
        &mut self,
        source: &crate::game_logic::NativeSlaveSource,
        bone: &str,
        start: i32,
        limit: usize,
    ) -> Result<Option<Vec<glam::Mat4>>, String> {
        self.pristine_bones
            .map(|assets| assets.pristine_bone_transforms(source, bone, start, limit))
            .transpose()
    }
    fn receiving_local_player_id(&self) -> Option<u32> {
        self.view.as_ref().map(|view| view.local_player_id())
    }
    fn has_bone_pose_capability(&self) -> bool {
        self.view.is_some() || self.pristine_bones.is_some()
    }
    fn has_client_view(&self) -> bool {
        self.view.is_some()
    }
}
#[cfg(feature = "game_client")]
impl ParticleBindingAccess for crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_> {
    fn particle_systems_mut(&mut self) -> Option<&mut game_client::effects::ParticleSystemManager> {
        self.particle_systems_mut()
    }
}


/// Short-lived adapter pairing the host receipt store with the exact particle
/// owner already borrowed by the caller. The adapter never stores registry
/// state; it exists only for one Sim `_core` operation so client operations
/// remain textually interleaved with registry mutation.
struct MainCombatParticleReceiptSink<'a, P: ParticleBindingAccess + ?Sized> {
    bindings: &'a mut ClientParticleBindings,
    particle_owner: &'a mut P,
}

impl<P: ParticleBindingAccess + ?Sized> CombatParticleReceiptSink
    for MainCombatParticleReceiptSink<'_, P>
{
    fn has_receipt(&mut self, id: u32) -> bool {
        self.bindings.get(&id).is_some()
    }

    fn stamp_receipt(&mut self, entry: &CombatParticleSystemEntry) -> Option<u32> {
        spawn_client_binding(entry, self.bindings, self.particle_owner)
    }

    fn retire_receipt(&mut self, id: u32) -> bool {
        if let Some(binding) = self.bindings.get(&id) {
            if !retire_client_binding(binding, self.particle_owner) {
                return false;
            }
        }
        true
    }

    fn remove_receipt(&mut self, id: u32) {
        let _ = self.bindings.remove(&id);
    }

    fn update_receipt_position(&mut self, id: u32, position: Vec3) {
        #[cfg(feature = "game_client")]
        {
            let Some(manager) = self.particle_owner.particle_systems_mut() else {
                return;
            };
            if let Some(binding) = self
                .bindings
                .entries
                .get(&id)
                .filter(|binding| binding.owner == manager.runtime_owner())
            {
                if let Some(system) = manager.find_particle_system_mut(binding.id) {
                    let position = host_local_to_cpp(position);
                    system.set_position(Vec3::new(position.x, position.y, position.z));
                }
            }
        }
        #[cfg(not(feature = "game_client"))]
        let _ = (id, position);
    }
}

/// Split the host wrapper into its disjoint registry/receipt halves and run
/// one core operation with the receipt adapter. This helper is intentionally
/// crate-private: the sink never escapes the synchronous operation.
pub(super) fn with_receipt_sink<P, R>(
    host: &mut CombatParticleHost,
    particle_owner: &mut P,
    operation: impl FnOnce(&mut CombatParticleRegistry, &mut dyn CombatParticleReceiptSink) -> R,
) -> R
where
    P: ParticleBindingAccess + ?Sized,
{
    let registry = &mut host.registry;
    let bindings = &mut host.receipts;
    let mut sink = MainCombatParticleReceiptSink {
        bindings,
        particle_owner,
    };
    operation(registry, &mut sink)
}

#[cfg(feature = "game_client")]
fn create_binding(
    manager: &mut game_client::effects::ParticleSystemManager,
    entry: &CombatParticleSystemEntry,
) -> Option<u32> {
    manager.admit_effective_definitions().ok()?;
    let id = if let Some(attachment) = &entry.attachment {
        let template = manager.find_template(&entry.template_name)?;
        let id = manager.create_particle_system(&template, true).ok()?;
        let system = manager.find_particle_system_mut(id)?;
        let local = host_local_to_cpp(attachment.local_offset);
        system.set_position(Vec3::new(local.x, local.y, local.z));
        if attachment.local_z_rotation != 0.0 {
            system.rotate_local_transform_z(attachment.local_z_rotation);
        }
        system.attach_to_object(attachment.owner.0);
        if let Some(lifetime) = attachment.lifetime {
            system.set_system_lifetime(lifetime);
        }
        id
    } else {
        let position = host_local_to_cpp(entry.position);
        let template = manager.find_template(&entry.template_name)?;
        let id = manager.create_particle_system(&template, true).ok()?;
        manager
            .find_particle_system_mut(id)?
            .set_position(Vec3::new(position.x, position.y, position.z));
        id
    };
    Some(id)
}

pub(super) fn spawn_client_binding<P: ParticleBindingAccess + ?Sized>(
    entry: &CombatParticleSystemEntry,
    bindings: &mut ClientParticleBindings,
    particle_owner: &mut P,
) -> Option<u32> {
    #[cfg(feature = "game_client")]
    {
        let manager = particle_owner.particle_systems_mut()?;
        let owner = manager.runtime_owner();
        if !bindings.accepts(&owner) {
            log::error!("particle source does not own registry namespace");
            return None;
        }
        let id = create_binding(manager, entry)?;
        bindings.insert(entry.id, ClientParticleBinding { id, owner });
        Some(id)
    }
    #[cfg(not(feature = "game_client"))]
    {
        let _ = (entry, bindings, particle_owner);
        None
    }
}
pub(super) fn retire_client_binding<P: ParticleBindingAccess + ?Sized>(
    binding: &ClientParticleBinding,
    particle_owner: &mut P,
) -> bool {
    #[cfg(feature = "game_client")]
    {
        if !binding.owner.is_live() {
            return true;
        }
        let Some(manager) = particle_owner.particle_systems_mut() else {
            return false;
        };
        if binding.owner != manager.runtime_owner() {
            return false;
        }
        manager.destroy_particle_system(binding.id);
        true
    }
    #[cfg(not(feature = "game_client"))]
    {
        let _ = (binding, particle_owner);
        true
    }
}
#[cfg(feature = "game_client")]
impl CombatParticleHost {
    /// Whether every still-live client receipt belongs to this exact receiving
    /// manager. Historical/dead receipts need no native teardown authority.
    pub(crate) fn can_clear_with_client_manager(
        &self,
        manager: &game_client::effects::particle_manager::ParticleSystemManager,
    ) -> bool {
        self.receipts.accepts(&manager.runtime_owner())
    }

    /// Checked version for reset boundaries: reject a peer manager before any
    /// registry or native particle mutation.
    pub(crate) fn clear_with_client_manager_checked(
        &mut self,
        manager: &mut game_client::effects::particle_manager::ParticleSystemManager,
    ) -> Result<(), String> {
        if !self.can_clear_with_client_manager(manager) {
            return Err("combat particle reset requires its exact live receiving manager".into());
        }
        self.clear_with_client_manager(manager);
        Ok(())
    }

    /// Same retirement operation with the actual receiving manager already
    /// borrowed, used by callers which own that service directly.
    pub(crate) fn deactivate_with_client_manager(
        &mut self,
        id: u32,
        manager: &mut game_client::effects::ParticleSystemManager,
    ) {
        if self.receipts.entries.get(&id).is_some_and(|binding| {
            binding.owner.is_live() && binding.owner != manager.runtime_owner()
        }) {
            return;
        }
        let Some(entry) = self.registry.retire_system(id) else {
            return;
        };
        entry.client_system_id = None;
        if let Some(binding) = self.receipts.remove(&id) {
            if binding.owner == manager.runtime_owner() {
                manager.destroy_particle_system(binding.id);
            }
        }
    }

    pub(crate) fn clear_with_client_manager(
        &mut self,
        manager: &mut game_client::effects::ParticleSystemManager,
    ) {
        if !self.can_clear_with_client_manager(manager) {
            return;
        }
        let ids: Vec<_> = self.registry.active_systems().map(|entry| entry.id).collect();
        for id in ids {
            self.deactivate_with_client_manager(id, manager);
        }
        // Inactive entries cannot retain a live ownership receipt.
        self.receipts.clear();
        self.registry.clear_state();
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "combat_particle_bindings_tests.rs"]
mod tests;

#[cfg(feature = "game_client")]
impl CombatParticleHost {
    /// The companion loader's exact successful namespace receipt authorizes
    /// adoption of saved IDs. Bare host snapshot restoration never calls this.
    pub(crate) fn adopt_loaded_client_systems(
        &mut self,
        manager: &game_client::effects::ParticleSystemManager,
        receipt: &game_client::effects::particle_manager::ParticleSystemRestoreReceipt,
    ) -> Result<usize, String> {
        if !receipt.belongs_to(manager) {
            return Err("particle companion receipt does not name the receiving manager".into());
        }
        let owner = manager.runtime_owner();
        if !self.receipts.accepts(&owner) {
            return Err("particle registry still belongs to another live manager".into());
        }
        let mut seen = HashSet::new();
        for entry in self.registry.active_systems() {
            if let Some(id) = entry.client_system_id {
                if !seen.insert(id) {
                    return Err("duplicate client particle ID in paired host snapshot".into());
                }
                if receipt.contains_system(id) {
                    if let Some(system) = manager.find_particle_system(id) {
                        let expected =
                            manager.find_template(&entry.template_name).ok_or_else(|| {
                                format!(
                                    "missing receiving particle template {}",
                                    entry.template_name
                                )
                            })?;
                        // Resolve aliases through this manager's admitted definitions.
                        // Restored runtime parameters are independent of the immutable
                        // authored template; this row names its canonical definition.
                        if expected.name() != system.template().name() {
                            return Err(format!(
                                "loaded particle system {id} does not match host template {}",
                                entry.template_name
                            ));
                        }
                    }
                }
            }
        }
        self.receipts.clear();
        let mut adopted = 0;
        let mut retired = Vec::new();
        let registry = &mut self.registry;
        let bindings = &mut self.receipts;
        for entry in registry.active_system_entries_mut() {
            let Some(id) = entry.client_system_id else {
                continue;
            };
            if receipt.contains_system(id) && manager.find_particle_system(id).is_some() {
                bindings.insert(
                    entry.id,
                    ClientParticleBinding {
                        id,
                        owner: owner.clone(),
                    },
                );
                adopted += 1;
            } else {
                // The actual C++ companion omits destroyed/non-saveable
                // systems. A historical host row must not replay them.
                entry.client_system_id = None;
                retired.push(entry.id);
            }
        }
        for id in retired {
            registry.retire_system(id);
        }
        Ok(adopted)
    }
}

#[cfg(feature = "game_client")]
impl CombatParticleHost {
    /// Receipt from actual per-system attachment resolution, after initial delay
    /// and wind. This stops host emission observations, never deletes/drains the
    /// Client system early; its manager retains the exact source lifetime.
    pub(crate) fn admit_client_object_attachment_lost(
        &mut self,
        manager: &game_client::effects::particle_manager::ParticleSystemOwner,
        client_id: u32,
        object_id: u32,
    ) -> bool {
        let Some(host_id) = self.receipts.entries.iter().find_map(|(id, binding)| {
            (binding.id == client_id && &binding.owner == manager).then_some(*id)
        }) else {
            return false;
        };
        let Some(entry) = self.registry.get_mut(host_id) else {
            return false;
        };
        if !entry
            .attachment
            .as_ref()
            .is_some_and(|value| value.owner.0 == object_id)
        {
            return false;
        }
        entry.attachment = None;
        self.registry.retire_system(host_id);
        // Retain the namespace receipt while Client particles drain; clear/reset
        // still owns that real resource and cannot acquire a peer's numeric ID.
        true
    }
}
