//! Immediate slave admission at the successful master-particle boundary.
use super::*;

/// Build only when a system retires. Restored and newly admitted links use
/// the same lookup. Eviction may leave stale parent IDs, so check the actual
/// particle before clearing a link. No index survives a tick or a restore.
#[derive(Default)]
pub(super) struct ControlLinks(Option<HashMap<ParticleSystemId, Vec<ParticleSystemId>>>);

impl ControlLinks {
    pub(super) fn attach(&mut self, parent: ParticleSystemId, child: ParticleSystemId) {
        if let Some(index) = self.0.as_mut() {
            index.entry(child).or_default().push(parent);
        }
    }

    fn detach(&mut self, manager: &mut ParticleSystemManager, child: ParticleSystemId) {
        let index = self.0.get_or_insert_with(|| {
            let mut index = HashMap::<_, Vec<_>>::new();
            for (&parent, system) in &manager.active_systems {
                for particle in system.particles() {
                    if let Some(controlled) = particle.controlled_system {
                        index.entry(controlled).or_default().push(parent);
                    }
                }
            }
            index
        });
        let Some(parents) = index.remove(&child) else { return };
        for parent in parents {
            if let Some(system) = manager.active_systems.get_mut(&parent) {
                for particle in system.particles_mut() {
                    if particle.controlled_system == Some(child) {
                        particle.controlled_system = None;
                    }
                }
            }
        }
    }
}

impl ParticleSystemManager {
    /// Integrate this receiver's system at its original particle-update phase.
    /// Each removal releases its local borrow, performs controlled-emitter
    /// destruction, and decrements the global budget before the next particle.
    pub fn integrate_particle_system(
        &mut self,
        id: ParticleSystemId,
        frame: u32,
    ) -> Result<(), ParticleSystemError> {
        self.integrate_on_terrain(id, frame, None)
    }

    pub(super) fn integrate_on_terrain(
        &mut self,
        id: ParticleSystemId,
        frame: u32,
        ground: Option<ParticleTerrain<'_>>,
    ) -> Result<(), ParticleSystemError> {
        use crate::effects::particle_system::ParticleIntegrationStep;
        let (bucket, old_front, ground, mut cursor) = {
            let system = self
                .active_systems
                .get(&id)
                .ok_or(ParticleSystemError::InvalidSystemId(id))?;
            let bucket = evictable_priority_bucket(system.priority());
            let old_front = bucket.and_then(|_| {
                system.particles().front().map(|particle| {
                    particle
                        .admission_ordinal
                        .expect("receiver particle has admission identity")
                })
            });
            let ground = ground.filter(|_| system.uses_debris_contact());
            let cursor = system.begin_particle_integration(frame, ground.is_some());
            (bucket, old_front, ground, cursor)
        };
        loop {
            let step = self
                .active_systems
                .get_mut(&id)
                .expect("integrating system remains admitted")
                .step_particle_integration(&mut cursor, ground);
            match step {
                ParticleIntegrationStep::Alive => {}
                ParticleIntegrationStep::Removed(particle) => {
                    self.finish_removed_particle(particle)
                }
                ParticleIntegrationStep::Complete => break,
            }
        }
        let new_front = {
            let system = self
                .active_systems
                .get_mut(&id)
                .expect("integrated system remains admitted");
            system.finish_system_lifetime();
            bucket.and_then(|_| {
                system.particles().front().map(|particle| {
                    particle
                        .admission_ordinal
                        .expect("receiver particle has admission identity")
                })
            })
        };
        if let Some(bucket) = bucket {
            if new_front != old_front {
                if let Some(old_ordinal) = old_front {
                    let removed = self.priority_heads[bucket].remove(&(old_ordinal, id));
                    debug_assert!(removed);
                }
                if let Some(new_ordinal) = new_front {
                    self.priority_heads[bucket].insert((new_ordinal, id));
                }
            }
        }
        Ok(())
    }

    /// C++ destructor detaches links; explicit destroy's cascade is separate.
    pub(super) fn retire_particle_system(
        &mut self,
        id: ParticleSystemId,
        links: &mut ControlLinks,
    ) {
        let retired = self
            .active_systems
            .remove(&id)
            .expect("retiring particle system is registered");
        debug_assert!(retired.particles().is_empty());
        if let Some(slave_id) = retired.slave_system_id() {
            if let Some(slave) = self.active_systems.get_mut(&slave_id) {
                debug_assert_eq!(slave.master_system_id(), Some(id));
                if slave.master_system_id() == Some(id) {
                    slave.set_master(None);
                }
            }
        }
        if let Some(master_id) = retired.master_system_id() {
            if let Some(master) = self.active_systems.get_mut(&master_id) {
                debug_assert_eq!(master.slave_system_id(), Some(id));
                if master.slave_system_id() == Some(id) {
                    master.set_slave(None);
                }
            }
        }
        links.detach(self, id);
        self.system_count = self.active_systems.len();
    }

    /// Release the parent's particle borrow before updating controlled emitters.
    pub(super) fn refresh_controlled_particle_origins(&mut self, parent_id: ParticleSystemId) {
        let pairs: Vec<_> = self
            .active_systems
            .get(&parent_id)
            .into_iter()
            .flat_map(|system| system.particles().iter())
            .filter_map(|particle| particle.controlled_system.map(|id| (id, particle.position)))
            .collect();
        for (id, position) in pairs {
            if let Some(system) = self.active_systems.get_mut(&id) {
                system.set_control_particle_position(position);
            }
        }
    }

    pub(super) fn admit_slave_for_master(
        &mut self,
        master_id: ParticleSystemId,
        priority: ParticlePriorityType,
        current_frame: u32,
        lod: &mut dyn ParticleLod,
        random: &mut game_engine::common::random_value::RandomState,
    ) {
        let Some(slave_id) = self
            .active_systems
            .get(&master_id)
            .and_then(|s| s.slave_system_id())
        else {
            return;
        };
        if !self.active_systems.contains_key(&slave_id) {
            return;
        }
        // C++ generates a fresh master observation, then the slave observation.
        // Each borrow ends before another object or the admission policy is accessed.
        let Some(master_info) = self
            .active_systems
            .get_mut(&master_id)
            .and_then(|s| s.generate_particle_info(1, 1, random))
        else {
            return;
        };
        let Some((slave_info, offset, ground_aligned, count)) =
            self.active_systems.get_mut(&slave_id).and_then(|s| {
                s.generate_particle_info(1, 1, random).map(|info| {
                    (
                        info,
                        s.slave_position_offset(),
                        s.info().is_ground_aligned,
                        s.particle_count(),
                    )
                })
            })
        else {
            return;
        };
        let info = crate::effects::particle_system::merge_related_particle_infos(
            master_info,
            slave_info,
            offset,
        );
        // C++ passes the MASTER priority to slave createParticle (2009).
        if !self.can_create_particle_for_system_with_lod(
            priority,
            ground_aligned,
            count,
            false,
            lod,
        ) {
            return;
        }
        if let Some(slave) = self.active_systems.get_mut(&slave_id) {
            let particle = crate::effects::particle_system::Particle::new(
                &info,
                slave.personality_counter(),
                current_frame,
            );
            self.admit_particle(slave_id, particle)
                .expect("particle admission identity available");
        }
    }
}

#[cfg(test)]
#[path = "emission_tests.rs"]
mod tests;
