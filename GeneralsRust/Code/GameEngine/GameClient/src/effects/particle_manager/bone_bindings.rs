//! BoneFXUpdate.cpp:412–435, 464–472, 560–609. The match saves the
//! ordered system IDs. Only the receiving client can bind them to a manager.
use super::{
    ObjectId, ParticleBindingAccess, ParticleSystemId, ParticleSystemManager, ParticleSystemOwner,
    ParticleSystemRestoreReceipt,
};
use glam::Vec3;

/// The current generation of one object's running BoneFX systems.
/// A query clone or detached save must never carry retirement authority.
#[derive(Debug, Default)]
pub struct BoneParticleBindings {
    owner: Option<ParticleSystemOwner>,
}

impl BoneParticleBindings {
    /// Use a single synchronous manager loan for creation and registration.
    /// The bone position is already in the source object's local Z-up axes.
    pub fn spawn(
        &mut self,
        ids: &mut Vec<ParticleSystemId>,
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
        let namespace = manager.runtime_owner();
        let system = manager
            .find_particle_system_mut(id)
            .ok_or_else(|| "created BoneFX particle system absent".to_owned())?;
        if self.owner.as_ref() != Some(&namespace) {
            ids.clear();
        }
        self.owner = Some(namespace);
        ids.push(id);
        system.set_position(local);
        system.attach_to_object(object);
        if hidden {
            system.stop();
        }
        Ok(())
    }

    /// Called after the body-state callback or physical unlink, never on a query clone.
    pub fn retire(self, ids: Vec<ParticleSystemId>, client: &mut dyn ParticleBindingAccess) {
        if let Some(manager) = client.particle_systems_mut()
            && self.owner.as_ref() == Some(&manager.runtime_owner())
        {
            for id in ids {
                manager.destroy_particle_system(id);
            }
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

    pub fn adopt(&self, object: ObjectId, ids: &mut Vec<ParticleSystemId>) -> BoneParticleBindings {
        ids.retain(|id| {
            self.receipt.contains_system(*id)
                && self
                    .manager
                    .find_particle_system(*id)
                    .is_some_and(|system| system.attached_object_id() == object)
        });
        BoneParticleBindings {
            owner: Some(self.manager.runtime_owner()),
        }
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

    fn spawn(
        manager: &mut ParticleSystemManager,
        object: ObjectId,
    ) -> (BoneParticleBindings, Vec<ParticleSystemId>) {
        let mut bindings = BoneParticleBindings::default();
        let mut ids = Vec::new();
        bindings
            .spawn(
                &mut ids,
                manager,
                "BoneSmoke",
                object,
                Vec3::new(3., 8., 2.),
                true,
            )
            .unwrap();
        (bindings, ids)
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
        let mut bindings = BoneParticleBindings::default();
        let mut ids = vec![91];
        let local = Vec3::new(3., 8., 2.);
        bindings
            .spawn(&mut ids, &mut client, "Unknown", 7, local, false)
            .unwrap();
        bindings
            .spawn(&mut ids, &mut (), "BoneSmoke", 7, local, false)
            .unwrap();
        assert_eq!(ids, [91]);
        bindings
            .spawn(&mut ids, &mut client, "BoneSmoke", 7, local, true)
            .unwrap();
        assert_eq!(
            client.1, 2,
            "one borrow per request, including missing template"
        );
        let mut manager = client.0;
        assert_eq!(ids, [1]);
        let system = manager.find_particle_system(1).unwrap();
        assert_eq!(system.position(), local);
        assert_eq!(system.attached_object_id(), 7);
        assert!(system.is_stopped());
        bindings.retire(ids, &mut manager);
        assert!(manager.find_particle_system(1).unwrap().is_destroyed());
    }

    #[test]
    fn retirement_cannot_cross_a_peer_or_reused_manager_generation() {
        let mut a = manager();
        let mut b = manager();
        let (old, ids) = spawn(&mut a, 7);
        let (peer, other_ids) = spawn(&mut b, 7);
        assert_eq!(ids, other_ids);
        peer.retire(other_ids, &mut a);
        assert!(!a.find_particle_system(1).unwrap().is_destroyed());
        a.reset_runtime();
        let (new, fresh) = spawn(&mut a, 7);
        assert_eq!(ids, fresh);
        old.retire(ids, &mut a);
        assert!(!a.find_particle_system(1).unwrap().is_destroyed());
        new.retire(fresh, &mut a);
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
        let (_, later) = spawn(&mut target, 7);
        let mut ids = vec![3, 2, later[0], 1, 99];
        assert!(BoneParticleRestore::new(&source, &receipt).is_err());
        let bindings = BoneParticleRestore::new(&target, &receipt)
            .unwrap()
            .adopt(7, &mut ids);
        assert_eq!(ids, [3, 1]);
        bindings.retire(ids, &mut target);
        for id in [1, 2, 3, later[0]] {
            assert_eq!(
                target.find_particle_system(id).unwrap().is_destroyed(),
                id == 1 || id == 3
            );
        }
        target.reset_runtime();
        assert!(BoneParticleRestore::new(&target, &receipt).is_err());
    }
}
