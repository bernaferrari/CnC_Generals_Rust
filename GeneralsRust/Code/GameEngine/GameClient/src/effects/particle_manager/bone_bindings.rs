//! BoneFXUpdate.cpp:412–435, 464–472, 560–609. The match saves the
//! ordered system IDs. Only the receiving client can bind them to a manager.
use super::{ObjectId, ParticleBindingAccess, ParticleSystemManager, ParticleSystemRestoreReceipt};
use glam::Vec3;

use generals_sim::object::bone_fx::BoneFxSystems;

/// Use a single synchronous manager loan for creation and registration.
/// The bone position is already in the source object's local Z-up axes.
pub fn spawn_bone_particle(
    systems: &mut BoneFxSystems,
    client: &mut dyn ParticleBindingAccess,
    name: &str,
    object: ObjectId,
    local: Vec3,
    hidden: bool,
) -> Result<(), String> {
    let Some(manager) = client.particle_systems_mut() else {
        return Ok(());
    };
    manager
        .admit_effective_definitions()
        .map_err(|e| e.to_string())?;
    let Some(template) = manager.find_template(name) else {
        return Ok(());
    };
    let id = manager
        .create_particle_system(&template, true)
        .map_err(|e| e.to_string())?;
    let generation = manager.runtime_owner.clone();
    let system = manager
        .find_particle_system_mut(id)
        .ok_or_else(|| "created BoneFX particle system absent".to_owned())?;
    systems.record(&generation, id);
    system.set_position(local);
    system.attach_to_object(object);
    if hidden {
        system.stop();
    }
    Ok(())
}

/// Called after the body-state callback or physical unlink.
pub fn retire_bone_particles(systems: BoneFxSystems, client: &mut dyn ParticleBindingAccess) {
    if let Some(manager) = client.particle_systems_mut() {
        for id in systems.into_ids_for(&manager.runtime_owner) {
            manager.destroy_particle_system(id);
        }
    }
}

/// Validate once, before any object is changed. The shared loan keeps the
/// admitted generation stable until the last object has been rebound.
pub struct BoneParticleRestore<'a> {
    manager: &'a ParticleSystemManager,
    receipt: &'a ParticleSystemRestoreReceipt,
}

impl<'a> BoneParticleRestore<'a> {
    pub fn new(
        manager: &'a ParticleSystemManager,
        receipt: &'a ParticleSystemRestoreReceipt,
    ) -> Result<Self, String> {
        if !receipt.belongs_to(manager) {
            return Err("BoneFX particle receipt names another manager".into());
        }
        Ok(Self { manager, receipt })
    }

    pub fn adopt(&self, object: ObjectId, systems: &mut BoneFxSystems) {
        systems.restore(&self.manager.runtime_owner, |id| {
            self.receipt.contains_system(id)
                && self
                    .manager
                    .find_particle_system(id)
                    .is_some_and(|system| system.attached_object_id() == object)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager() -> ParticleSystemManager {
        crate::test_support::ensure_ambient_host();
        let mut manager = ParticleSystemManager::new();
        manager.new_template("BoneSmoke".into());
        manager.finish_definition_admission();
        manager
    }

    fn spawn(manager: &mut ParticleSystemManager, object: ObjectId) -> BoneFxSystems {
        let mut systems = BoneFxSystems::default();
        spawn_bone_particle(
            &mut systems,
            manager,
            "BoneSmoke",
            object,
            Vec3::new(3., 8., 2.),
            true,
        )
        .unwrap();
        systems
    }

    #[test]
    fn one_manager_loan_sets_local_position_attachment_and_hidden_state() {
        struct Counted(ParticleSystemManager, usize);
        impl ParticleBindingAccess for Counted {
            fn particle_systems_mut(&mut self) -> Option<&mut ParticleSystemManager> {
                self.1 += 1;
                Some(&mut self.0)
            }
        }
        let mut client = Counted(manager(), 0);
        let mut systems: BoneFxSystems = serde_json::from_str("[91]").unwrap();
        let local = Vec3::new(3., 8., 2.);
        spawn_bone_particle(&mut systems, &mut client, "Unknown", 7, local, false).unwrap();
        spawn_bone_particle(&mut systems, &mut (), "BoneSmoke", 7, local, false).unwrap();
        assert_eq!(systems.ids(), [91]);
        spawn_bone_particle(&mut systems, &mut client, "BoneSmoke", 7, local, true).unwrap();
        assert_eq!(
            client.1, 2,
            "one borrow per request, including missing template"
        );
        let mut manager = client.0;
        assert_eq!(systems.ids(), [1]);
        let system = manager.find_particle_system(1).unwrap();
        assert_eq!(system.position(), local);
        assert_eq!(system.attached_object_id(), 7);
        assert!(system.is_stopped());
        retire_bone_particles(systems.clone(), &mut manager);
        assert!(!manager.find_particle_system(1).unwrap().is_destroyed());
        retire_bone_particles(systems, &mut manager);
        assert!(manager.find_particle_system(1).unwrap().is_destroyed());
    }

    #[test]
    fn retirement_cannot_cross_a_peer_or_reused_manager_generation() {
        let mut a = manager();
        let mut b = manager();
        let old = spawn(&mut a, 7);
        let peer = spawn(&mut b, 7);
        assert_eq!(old.ids(), peer.ids());
        retire_bone_particles(peer, &mut a);
        assert!(!a.find_particle_system(1).unwrap().is_destroyed());
        a.reset_runtime();
        let new = spawn(&mut a, 7);
        assert_eq!(old.ids(), new.ids());
        retire_bone_particles(old, &mut a);
        assert!(!a.find_particle_system(1).unwrap().is_destroyed());
        retire_bone_particles(new, &mut a);
        assert!(a.find_particle_system(1).unwrap().is_destroyed());
        assert!(!b.find_particle_system(1).unwrap().is_destroyed());
    }

    #[test]
    fn restore_keeps_only_admitted_attachments_in_saved_order() {
        let mut source = manager();
        for object in [7, 8, 7] {
            spawn(&mut source, object);
        }
        let mut target = manager();
        let receipt = target.restore_archive(&source.capture_archive()).unwrap();
        let later = spawn(&mut target, 7).ids()[0];
        let mut systems: BoneFxSystems =
            serde_json::from_str(&format!("[3,2,{later},1,99]")).unwrap();
        assert!(BoneParticleRestore::new(&source, &receipt).is_err());
        BoneParticleRestore::new(&target, &receipt)
            .unwrap()
            .adopt(7, &mut systems);
        assert_eq!(systems.ids(), [3, 1]);
        retire_bone_particles(systems, &mut target);
        for id in [1, 2, 3, later] {
            assert_eq!(
                target.find_particle_system(id).unwrap().is_destroyed(),
                id == 1 || id == 3
            );
        }
        target.reset_runtime();
        assert!(BoneParticleRestore::new(&target, &receipt).is_err());
    }
}
