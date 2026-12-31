//! FirestormDynamicGeometryInfoUpdate.cpp:99–175, 264–285. The zone saves
//! its ordered IDs. A live manager generation supplies the authority to use
//! them. Expiring a zone ends radius updates, not particle lifetimes.
use super::{
    EmissionVolumeType, ParticleBindingAccess, ParticleSystemManager, ParticleSystemOwner,
    ParticleSystemRestoreReceipt,
};
use generals_sim::helix_napalm::{
    FirestormVisualDefinition, HelixNapalmRecordSnapshot, HostHelixFirestormZone,
};
use glam::Vec3;
use std::collections::HashMap;

#[derive(Debug)]
struct ZoneBinding {
    owner: ParticleSystemOwner,
    ids: Vec<u32>,
}

/// Runtime only. Neither a cloned simulation nor a bare world snapshot can
/// claim a client particle by reproducing its numeric ID.
#[derive(Default, Debug)]
pub struct FirestormParticleBindings {
    zones: HashMap<u32, ZoneBinding>,
}

impl FirestormParticleBindings {
    pub fn spawn(
        &mut self,
        zone: u32,
        client: &mut dyn ParticleBindingAccess,
        name: &str,
        position: Vec3,
    ) -> Option<u32> {
        let manager = client.particle_systems_mut()?;
        let owner = manager.runtime_owner();
        if self
            .zones
            .get(&zone)
            .is_some_and(|binding| binding.owner != owner)
        {
            return None;
        }
        let id = manager
            .create_particle_system_at(
                name,
                generals_sim::combat_particles::host_local_to_cpp(position),
            )
            .ok()?;
        self.zones
            .entry(zone)
            .or_insert_with(|| ZoneBinding {
                owner,
                ids: Vec::new(),
            })
            .ids
            .push(id);
        Some(id)
    }

    /// A missing loan or a peer cannot attest that the original system died.
    pub fn follow_radius(
        &mut self,
        zone: u32,
        client: &mut dyn ParticleBindingAccess,
        id: u32,
        radius: f32,
    ) -> bool {
        let Some(binding) = self.zones.get_mut(&zone) else {
            return true;
        };
        let Some(manager) = client.particle_systems_mut() else {
            return true;
        };
        if binding.owner != manager.runtime_owner() || !binding.ids.contains(&id) {
            return true;
        }
        let Some(system) = manager.find_particle_system_mut(id) else {
            binding.ids.retain(|&live| live != id);
            return false;
        };
        match system.get_emission_volume_type() {
            EmissionVolumeType::Cylinder => system.set_emission_volume_cylinder_radius(radius),
            EmissionVolumeType::Sphere => system.set_emission_volume_sphere_radius(radius),
            _ => {}
        }
        true
    }

    pub fn forget(&mut self, zone: u32) {
        self.zones.remove(&zone);
    }

    /// Only filter the copy paired with this manager's particle archive.
    /// Its archive omits destroyed and non-saveable systems (ParticleSys.cpp:3261).
    pub fn filter_saved(
        &self,
        manager: &ParticleSystemManager,
        saved: &mut HelixNapalmRecordSnapshot,
    ) {
        let owner = manager.runtime_owner();
        for zone in &mut saved.active {
            let binding = self.zones.get(&zone.id).filter(|b| b.owner == owner);
            for id in &mut zone.leftover_particle_system_ids {
                if *id != 0
                    && !(binding.is_some_and(|b| b.ids.contains(id))
                        && manager
                            .find_particle_system(*id)
                            .is_some_and(|s| !s.is_destroyed() && s.is_saveable()))
                {
                    *id = 0;
                }
            }
        }
    }

    /// Bind only systems in the just-restored payload, never replacements
    /// created later at a missing ID. Horizontal position is stable even if
    /// terrain height changed after the first fire.
    pub fn restore<'a>(
        manager: &ParticleSystemManager,
        receipt: &ParticleSystemRestoreReceipt,
        zones: &mut [HostHelixFirestormZone],
        definition: impl Fn(bool) -> &'a FirestormVisualDefinition,
    ) -> Result<Self, String> {
        if !receipt.belongs_to(manager) {
            return Err("Firestorm particle receipt names another manager".into());
        }
        let mut bindings = Self::default();
        for zone in zones {
            if zone.leftover_particle_system_ids.iter().all(|&id| id == 0) {
                continue;
            }
            let visual = definition(zone.black_napalm);
            let mut ids = Vec::new();
            for (id, name) in zone
                .leftover_particle_system_ids
                .iter_mut()
                .zip(&visual.particle_systems)
            {
                if *id == 0 {
                    continue;
                }
                if zone.leftover_effects_fired
                    && receipt.contains_system(*id)
                    && let Some(system) = manager.find_particle_system(*id)
                    && name
                        .as_ref()
                        .is_some_and(|n| system.template().name().eq_ignore_ascii_case(n))
                    && system.position().x == zone.position.x
                    && system.position().y == zone.position.z
                {
                    ids.push(*id);
                } else {
                    *id = 0;
                }
            }
            if !ids.is_empty() {
                bindings.zones.insert(
                    zone.id,
                    ZoneBinding {
                        owner: manager.runtime_owner(),
                        ids,
                    },
                );
            }
        }
        Ok(bindings)
    }
}
