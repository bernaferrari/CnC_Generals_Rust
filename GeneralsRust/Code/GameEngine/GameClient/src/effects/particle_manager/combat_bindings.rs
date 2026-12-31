//! Instance-local authority for systems admitted by the receiving client.
//! A saved numeric ID is not a runtime receipt. Only the manager owns the
//! strong namespace token, so a reset may safely reuse its system IDs.

use super::{ParticleSystemManager, ParticleSystemOwner, ParticleSystemRestoreReceipt};
use generals_sim::combat_particles::{
    CombatParticleReceiptSink, CombatParticleRegistry, CombatParticleSystemEntry, host_local_to_cpp,
};
use glam::Vec3;
use std::collections::{HashMap, HashSet};

#[derive(Debug)]
struct Binding {
    id: u32,
    owner: ParticleSystemOwner,
}

/// One match's receipts for its current manager and historical generations.
/// Never clone or serialize these alongside the simulation registry.
#[derive(Debug, Default)]
pub struct CombatParticleBindings {
    entries: HashMap<u32, Binding>,
    // Only the current generation contributes to the live receipt count.
    receiving: Option<(ParticleSystemOwner, usize)>,
}

impl CombatParticleBindings {
    /// An absent manager can reset a host only after its client namespace dies.
    pub fn can_clear(&self) -> bool {
        self.receiving
            .as_ref()
            .is_none_or(|(owner, _)| !owner.is_live())
    }

    /// Preflight the exact receiving namespace before any world reset mutation.
    pub fn accepts(&self, manager: &ParticleSystemManager) -> bool {
        self.accepts_owner(&manager.runtime_owner())
    }

    /// Borrow the client at the original Sim callback, including operations
    /// that have receipts to inspect but no mutable manager to lend.
    pub fn sink<'a, P: ParticleBindingAccess + ?Sized>(
        &'a mut self,
        owner: &'a mut P,
    ) -> impl CombatParticleReceiptSink + 'a {
        ReceiptSink {
            bindings: self,
            particle_owner: owner,
        }
    }

    /// Match the namespace and ID supplied by the actual attachment callback.
    pub fn host_id(&self, owner: &ParticleSystemOwner, client_id: u32) -> Option<u32> {
        self.entries.iter().find_map(|(id, binding)| {
            (binding.id == client_id && &binding.owner == owner).then_some(*id)
        })
    }

    /// Resolve the live receipt in the exact namespace that created it.
    /// A save, another manager or a reset may carry the same numeric ID.
    fn bound_system_mut<'a, P: ParticleBindingAccess + ?Sized>(
        &self,
        host_id: u32,
        owner: &'a mut P,
    ) -> Option<&'a mut super::ParticleSystem> {
        let binding = self.entries.get(&host_id)?;
        let manager = owner.particle_systems_mut()?;
        if binding.owner != manager.runtime_owner() {
            return None;
        }
        manager.find_particle_system_mut(binding.id)
    }

    /// Apply the house color only to the receiving beacon's fallback system.
    pub fn tint_beacon_smoke(
        &self,
        host_id: u32,
        color: generals_game_domain::primitives::Color,
        owner: &mut dyn ParticleBindingAccess,
    ) {
        if let Some(system) = self.bound_system_mut(host_id, owner) {
            system.tint_all_colors([color.r, color.g, color.b].map(|c| f32::from(c) / 255.0));
        }
    }

    pub fn set_initial_delay(
        &self,
        host_id: u32,
        delay: u32,
        owner: &mut dyn ParticleBindingAccess,
    ) {
        if let Some(system) = self.bound_system_mut(host_id, owner) {
            system.set_initial_delay(delay);
        }
    }

    fn accepts_owner(&self, owner: &ParticleSystemOwner) -> bool {
        self.receiving
            .as_ref()
            .is_none_or(|(current, _)| current == owner || !current.is_live())
    }

    fn insert(&mut self, host_id: u32, binding: Binding) {
        debug_assert!(self.accepts_owner(&binding.owner));
        match &mut self.receiving {
            Some((owner, count)) if *owner == binding.owner => *count += 1,
            _ => self.receiving = Some((binding.owner.clone(), 1)),
        }
        if let Some(previous) = self.entries.insert(host_id, binding) {
            self.release(&previous.owner);
        }
    }

    fn release(&mut self, owner: &ParticleSystemOwner) {
        if let Some((current, count)) = self.receiving.as_mut()
            && current == owner
        {
            *count -= 1;
            if *count == 0 {
                self.receiving = None;
            }
        }
    }

    fn remove(&mut self, host_id: &u32) -> Option<Binding> {
        let binding = self.entries.remove(host_id)?;
        self.release(&binding.owner);
        Some(binding)
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.receiving = None;
    }

    /// Reset follows the registry's retirement order. A peer manager cannot
    /// retire an active host row or destroy a system with the same numeric ID.
    pub fn deactivate(
        &mut self,
        registry: &mut CombatParticleRegistry,
        id: u32,
        manager: &mut ParticleSystemManager,
    ) {
        if self.entries.get(&id).is_some_and(|binding| {
            binding.owner.is_live() && binding.owner != manager.runtime_owner()
        }) {
            return;
        }
        let Some(entry) = registry.retire_system(id) else {
            return;
        };
        entry.client_system_id = None;
        if let Some(binding) = self.remove(&id)
            && binding.owner == manager.runtime_owner()
        {
            manager.destroy_particle_system(binding.id);
        }
    }

    /// Release all active systems and discard historical receipts on reset.
    pub fn clear_with_manager(
        &mut self,
        registry: &mut CombatParticleRegistry,
        manager: &mut ParticleSystemManager,
    ) -> Result<(), String> {
        if !self.accepts(manager) {
            return Err("combat particle reset requires its exact live receiving manager".into());
        }
        let ids: Vec<_> = registry.active_systems().map(|entry| entry.id).collect();
        for id in ids {
            self.deactivate(registry, id, manager);
        }
        self.clear();
        registry.clear_state();
        Ok(())
    }

    /// The companion loader's exact successful namespace receipt authorizes
    /// adoption of saved IDs. Bare host snapshot restoration never calls this.
    pub fn adopt_loaded(
        &mut self,
        registry: &mut CombatParticleRegistry,
        manager: &ParticleSystemManager,
        receipt: &ParticleSystemRestoreReceipt,
    ) -> Result<usize, String> {
        if !receipt.belongs_to(manager) {
            return Err("particle companion receipt does not name the receiving manager".into());
        }
        let owner = manager.runtime_owner();
        if !self.accepts_owner(&owner) {
            return Err("particle registry still belongs to another live manager".into());
        }
        let mut seen = HashSet::new();
        for entry in registry.active_systems() {
            if let Some(id) = entry.client_system_id {
                if !seen.insert(id) {
                    return Err("duplicate client particle ID in paired host snapshot".into());
                }
                if receipt.contains_system(id)
                    && let Some(system) = manager.find_particle_system(id)
                {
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
        self.clear();
        let mut adopted = 0;
        let mut retired = Vec::new();
        for entry in registry.active_system_entries_mut() {
            let Some(id) = entry.client_system_id else {
                continue;
            };
            if receipt.contains_system(id) && manager.find_particle_system(id).is_some() {
                self.insert(
                    entry.id,
                    Binding {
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

/// A short, explicit loan of the exact receiving presentation lifetime.
/// An absent manager is an actual headless capability, never an active slot.
pub trait ParticleBindingAccess {
    fn particle_systems_mut(&mut self) -> Option<&mut ParticleSystemManager>;
}

impl ParticleBindingAccess for ParticleSystemManager {
    fn particle_systems_mut(&mut self) -> Option<&mut ParticleSystemManager> {
        Some(self)
    }
}
impl ParticleBindingAccess for () {
    fn particle_systems_mut(&mut self) -> Option<&mut ParticleSystemManager> {
        None
    }
}
impl<T: ParticleBindingAccess + ?Sized> ParticleBindingAccess for Option<&mut T> {
    fn particle_systems_mut(&mut self) -> Option<&mut ParticleSystemManager> {
        self.as_deref_mut()?.particle_systems_mut()
    }
}

struct ReceiptSink<'a, P: ParticleBindingAccess + ?Sized> {
    bindings: &'a mut CombatParticleBindings,
    particle_owner: &'a mut P,
}

impl<P: ParticleBindingAccess + ?Sized> CombatParticleReceiptSink for ReceiptSink<'_, P> {
    fn has_receipt(&mut self, id: u32) -> bool {
        self.bindings.entries.contains_key(&id)
    }

    fn stamp_receipt(&mut self, entry: &CombatParticleSystemEntry) -> Option<u32> {
        let manager = self.particle_owner.particle_systems_mut()?;
        let owner = manager.runtime_owner();
        if !self.bindings.accepts_owner(&owner) {
            log::error!("particle source does not own registry namespace");
            return None;
        }
        let id = create_binding(manager, entry)?;
        self.bindings.insert(entry.id, Binding { id, owner });
        Some(id)
    }

    fn retire_receipt(&mut self, id: u32) -> bool {
        let Some(binding) = self.bindings.entries.get(&id) else {
            return true;
        };
        if !binding.owner.is_live() {
            return true;
        }
        let Some(manager) = self.particle_owner.particle_systems_mut() else {
            return false;
        };
        if binding.owner != manager.runtime_owner() {
            return false;
        }
        manager.destroy_particle_system(binding.id);
        true
    }

    fn remove_receipt(&mut self, id: u32) {
        self.bindings.remove(&id);
    }

    fn update_receipt_position(&mut self, id: u32, position: Vec3) {
        if let Some(system) = self.bindings.bound_system_mut(id, self.particle_owner) {
            system.set_position(host_local_to_cpp(position));
        }
    }
}

fn create_binding(
    manager: &mut ParticleSystemManager,
    entry: &CombatParticleSystemEntry,
) -> Option<u32> {
    manager.admit_effective_definitions().ok()?;
    let id = if let Some(attachment) = &entry.attachment {
        let template = manager.find_template(&entry.template_name)?;
        let id = manager.create_particle_system(&template, true).ok()?;
        let system = manager.find_particle_system_mut(id)?;
        system.set_position(host_local_to_cpp(attachment.local_offset));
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
        manager.find_particle_system_mut(id)?.set_position(position);
        id
    };
    Some(id)
}
