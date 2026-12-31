//! Host integration for Helix firestorm particle and FX updates.

use crate::game_logic::{GameLogic, ScriptPresentationEffects};
use glam::Vec3;
pub use generals_sim::helix_napalm::*;

/// C++ `isWithinStartAbilityRange` for Helix NapalmBomb (StartAbilityRange 3).
/// Location target has no object radius; uses leftover bounding-sphere 2D.
pub fn helix_napalm_in_start_range(helix_pos: Vec3, helix_radius: f32, target_pos: Vec3) -> bool {
    let edge = crate::game_logic::host_hero_abilities::distance_bounding_sphere_2d(
        helix_pos,
        helix_radius,
        target_pos,
        0.0,
    );
    crate::game_logic::host_hero_abilities::within_start_ability_range(
        edge,
        HELIX_NAPALM_START_ABILITY_RANGE,
    )
}

impl GameLogic {
    pub(crate) fn update_helix_firestorm_visuals(
        &mut self,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        for index in 0..self.weapons.bombs.helix_napalm.active_count() {
            let zone = &mut self.weapons.bombs.helix_napalm.active_zones_mut()[index];
            zone.advance_geometry(self.timing.frame);
            let mut ids = zone.leftover_particle_system_ids;
            let mut fired = zone.leftover_effects_fired;
            let zone_id = zone.id;
            let position = zone.position;
            let radius = zone.radius;
            let black_napalm = zone.black_napalm;
            let definition = if fired {
                FirestormVisualDefinition::default()
            } else {
                self.helix_firestorm_visual_definition(black_napalm)
            };

            update_firestorm_visuals(
                &definition,
                position,
                radius,
                &mut ids,
                &mut fired,
                &mut ReceivingFirestormVisuals { zone_id, world: self, effects },
            );
            let zone = &mut self.weapons.bombs.helix_napalm.active_zones_mut()[index];
            zone.leftover_particle_system_ids = ids;
            zone.leftover_effects_fired = fired;
        }
    }

    fn helix_firestorm_visual_definition(&self, black_napalm: bool) -> FirestormVisualDefinition {
        let name = if black_napalm { "BlackNapalmFirestormSmall" } else { "FirestormSmall" };
        // FirestormSmall is excluded from ordinary map Object spawning, but
        // its authored behavior is present in the full receiving catalog.
        if let Some(template) = self.definitions.object_content.receiving_module_content.as_ref()
            .and_then(|content| content.admitted_template(name))
        {
            return firestorm_module_visuals(template.behavior_modules()).unwrap_or_default();
        }
        let factory = self.services.world_services.common().thing_factory.lock();
        factory.as_ref()
            .and_then(|factory| factory.find_effective_template(name))
            .and_then(|template| firestorm_module_visuals(template.get_behavior_module_info()))
            .unwrap_or_default()
    }
}

fn firestorm_module_visuals(
    modules: &game_engine::common::thing::thing_template::ModuleInfo,
) -> Option<FirestormVisualDefinition> {
    for entry in modules.iter() {
        if !entry.name.as_str().eq_ignore_ascii_case("FirestormDynamicGeometryInfoUpdate") {
            continue;
        }
        let module_data = entry.data.read();
        if let Some(data) = module_data.downcast_ref::<
            generals_sim::object::firestorm_dynamic_geometry_info_update::FirestormDynamicGeometryInfoUpdateModuleData,
        >() {
            return Some(data.visual.clone());
        }
        let mut visual = FirestormVisualDefinition::default();
        let mut present = false;
        if let Some(fx) = module_data.get_ini_field("FXList") {
            let fx = fx.trim();
            if !fx.is_empty() && !fx.eq_ignore_ascii_case("None") {
                visual.fx_list = Some(fx.to_owned());
                present = true;
            }
        }
        if let Some(height) = module_data.get_ini_field("ParticleOffsetZ")
            .and_then(|value| value.trim().parse::<f32>().ok())
        {
            visual.particle_offset_z = height;
            present = true;
        }
        for (index, slot) in visual.particle_systems.iter_mut().enumerate() {
            let key = format!("ParticleSystem{}", index + 1);
            if let Some(name) = module_data.get_ini_field(&key).map(str::trim)
                && !name.is_empty() && !name.eq_ignore_ascii_case("None")
            {
                *slot = Some(name.to_owned());
                present = true;
            }
        }
        if present {
            return Some(visual);
        }
    }
    None
}

struct ReceivingFirestormVisuals<'borrow, 'session> {
    zone_id: u32,
    world: &'borrow mut GameLogic,
    effects: &'borrow mut ScriptPresentationEffects<'session>,
}

impl FirestormVisualEffects for ReceivingFirestormVisuals<'_, '_> {
    fn ground_height(&self, position: Vec3) -> f32 {
        self.world.terrain_ground_height_at(position).unwrap_or(0.0)
    }

    fn spawn_particle(&mut self, _name: &str, _position: Vec3) -> Option<u32> {
        #[cfg(feature = "game_client")]
        return self.world.weapons.bombs.firestorm_particles.spawn(
            self.zone_id, self.effects, _name, _position,
        );
        #[cfg(not(feature = "game_client"))]
        None
    }

    fn play_fx(&mut self, _name: &str, _position: Vec3) {
        #[cfg(feature = "game_client")]
        self.world.dispatch_fx_list_at_host_position_with_effects(_name, _position, self.effects);
    }

    fn follow_radius(&mut self, _id: u32, _radius: f32) -> bool {
        #[cfg(feature = "game_client")]
        return self.world.weapons.bombs.firestorm_particles.follow_radius(
            self.zone_id, self.effects, _id, _radius,
        );
        #[cfg(not(feature = "game_client"))]
        true
    }
}

#[cfg(feature = "game_client")]
impl GameLogic {
    pub(crate) fn filter_saved_firestorm_particles(
        &self,
        manager: &game_client::effects::ParticleSystemManager,
        saved: &mut HelixNapalmRecordSnapshot,
    ) {
        self.weapons.bombs.firestorm_particles.filter_saved(manager, saved);
    }

    pub(crate) fn adopt_loaded_firestorm_particle_systems(
        &mut self,
        manager: &game_client::effects::ParticleSystemManager,
        receipt: &game_client::effects::particle_manager::ParticleSystemRestoreReceipt,
    ) -> Result<(), String> {
        use game_client::effects::particle_manager::FirestormParticleBindings;

        // Resolve each authored definition at most once, before mutably
        // borrowing the receiving zones. Never fire their FXList on load.
        let visuals = [false, true].map(|black| {
            if self.weapons.bombs.helix_napalm.active_zones().iter().any(|zone| {
                zone.black_napalm == black && zone.leftover_particle_system_ids.iter().any(|&id| id != 0)
            }) {
                self.helix_firestorm_visual_definition(black)
            } else {
                FirestormVisualDefinition::default()
            }
        });
        self.weapons.bombs.firestorm_particles = FirestormParticleBindings::restore(
            manager, receipt, self.weapons.bombs.helix_napalm.active_zones_mut(),
            |black| &visuals[usize::from(black)],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};

    #[test]
    fn helix_napalm_caster_name_matrix() {
        assert!(is_helix_napalm_caster("ChinaVehicleHelix"));
        assert!(is_helix_napalm_caster("China_Helix"));
        assert!(is_helix_napalm_caster("Nuke_ChinaVehicleHelix"));
        assert!(is_helix_napalm_caster("TestHelix"));
        assert!(!is_helix_napalm_caster("NapalmBomb"));
        assert!(!is_helix_napalm_caster("BlackNapalmBomb"));
        assert!(!is_helix_napalm_caster("FirestormSmall"));
        assert!(!is_helix_napalm_caster("ChinaTankBattleMaster"));
        assert!(!is_helix_napalm_caster("ChinaHelixGattlingCannon"));
    }

    #[test]
    fn unlock_requires_upgrade_except_test_host() {
        assert!(helix_napalm_unlocked("TestHelix", false));
        assert!(!helix_napalm_unlocked("ChinaVehicleHelix", false));
        assert!(helix_napalm_unlocked("ChinaVehicleHelix", true));
        assert!(!helix_napalm_unlocked("USA_Ranger", true));
    }

    #[test]
    fn blast_damage_rings() {
        assert!((helix_napalm_blast_damage_at(0.0) - HELIX_NAPALM_PRIMARY_DAMAGE).abs() < 0.01);
        assert!((helix_napalm_blast_damage_at(4.0) - HELIX_NAPALM_PRIMARY_DAMAGE).abs() < 0.01);
        assert!((helix_napalm_blast_damage_at(10.0) - HELIX_NAPALM_SECONDARY_DAMAGE).abs() < 0.01);
        assert!(helix_napalm_blast_damage_at(HELIX_NAPALM_SECONDARY_RADIUS + 1.0) <= 0.0);
    }

    #[test]
    fn drop_spawns_firestorm_and_ticks() {
        let mut reg = HostHelixNapalmRegistry::new();
        assert_eq!(reg.drops, 0);
        let id = reg.record_drop_and_spawn_firestorm(
            ObjectId(1),
            Team::China,
            Vec3::new(50.0, 0.0, 0.0),
            0,
            false,
            1,
            75.0,
        );
        assert_eq!(reg.drops, 1);
        assert!(reg.blast_hits >= 1 && reg.blast_damage_dealt > 0.0);
        assert_eq!(reg.active_count(), 1);
        assert_eq!(reg.active_zones()[0].id, id);

        let impact = reg.active_zones()[0].position;
        let objects = vec![
            (ObjectId(1), Vec3::ZERO, Team::China, true),
            (ObjectId(2), impact, Team::GLA, true),
            (ObjectId(3), Vec3::new(0.0, 0.0, 500.0), Team::GLA, true),
        ];
        let plans = reg.plan_due_ticks(0, &objects);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].hits.len(), 1);
        assert_eq!(plans[0].hits[0].target_id, ObjectId(2));
        assert!((plans[0].hits[0].damage - HELIX_FIRESTORM_DAMAGE_PER_TICK).abs() < 0.01);

        reg.record_tick_complete(id, HELIX_FIRESTORM_DAMAGE_PER_TICK, 1, 0, 0);
        assert!(reg.zones_spawned >= 1);
        assert!(reg.fire_damage_applications >= 1 && reg.total_fire_damage_applied > 0.0);
    }

    #[test]
    fn black_napalm_uses_higher_firestorm_damage() {
        let mut reg = HostHelixNapalmRegistry::new();
        reg.record_drop_and_spawn_firestorm(ObjectId(1), Team::China, Vec3::ZERO, 0, true, 0, 0.0);
        assert_eq!(reg.black_napalm_drops, 1);
        assert!(
            (reg.active_zones()[0].damage_per_tick - HELIX_FIRESTORM_DAMAGE_UPGRADED).abs() < 0.01
        );
    }

    #[test]
    fn prune_expired_firestorm() {
        let mut reg = HostHelixNapalmRegistry::new();
        reg.record_drop_and_spawn_firestorm(
            ObjectId(1),
            Team::China,
            Vec3::ZERO,
            10,
            false,
            0,
            0.0,
        );
        reg.prune_expired(10 + HELIX_FIRESTORM_DURATION_FRAMES - 1);
        assert_eq!(reg.active_count(), 1);
        reg.prune_expired(10 + HELIX_FIRESTORM_DURATION_FRAMES);
        assert_eq!(reg.active_count(), 0);
        assert_eq!(reg.expirations, 1);
    }

    #[test]
    fn helix_napalm_timing_matrix() {
        assert_eq!(helix_napalm_ms_to_frames(10_000), 300);
        assert_eq!(helix_napalm_ms_to_frames(500), 15);
        assert_eq!(helix_napalm_ms_to_frames(6_000), 180);
        assert_eq!(HELIX_NAPALM_UPGRADE_BUILD_TIME_FRAMES, 600);
        assert_eq!(HELIX_NAPALM_FIRE_OCL, "OCL_FirestormSmall");
        assert_eq!(HELIX_NAPALM_DAMAGE_TYPE, "EXPLOSION");
        assert!((HELIX_NAPALM_START_ABILITY_RANGE - 3.0).abs() < 0.01);
    }

    /// C++ FirestormDynamicGeometryInfoUpdate.cpp:235-237 — objects whose
    /// height is above firestorm.z + MaxHeightForDamage (default 20) take no DoT.
    #[test]
    fn firestorm_skips_objects_above_max_height_for_damage() {
        let mut reg = HostHelixNapalmRegistry::new();
        let impact = Vec3::new(50.0, 0.0, 0.0);
        let _id =
            reg.record_drop_and_spawn_firestorm(ObjectId(1), Team::China, impact, 0, false, 0, 0.0);
        let objects = vec![
            (ObjectId(1), Vec3::ZERO, Team::China, true),
            (ObjectId(2), impact, Team::GLA, true),
            (
                ObjectId(3),
                Vec3::new(
                    impact.x,
                    HELIX_FIRESTORM_MAX_HEIGHT_FOR_DAMAGE + 1.0,
                    impact.z,
                ),
                Team::GLA,
                true,
            ),
            (
                ObjectId(4),
                Vec3::new(impact.x, HELIX_FIRESTORM_MAX_HEIGHT_FOR_DAMAGE, impact.z),
                Team::GLA,
                true,
            ),
        ];
        let plans = reg.plan_due_ticks(0, &objects);
        assert_eq!(plans.len(), 1);
        let mut hits: Vec<_> = plans[0].hits.iter().map(|h| h.target_id).collect();
        hits.sort_by_key(|id| id.0);
        assert_eq!(
            hits,
            vec![ObjectId(2), ObjectId(4)],
            "aircraft above MaxHeightForDamage must not burn; equal height still burns"
        );
    }

    /// Rim units enter the DoT only as the circle grows, then leave as it shrinks.
    /// Reverse-at-transition scorch arms once at TransitionTime.
    #[test]
    fn firestorm_expand_reverse_radius_and_scorch() {
        let mut reg = HostHelixNapalmRegistry::new();
        let impact = Vec3::ZERO;
        let id =
            reg.record_drop_and_spawn_firestorm(ObjectId(1), Team::China, impact, 0, false, 0, 0.0);
        assert!(
            (reg.active_zones()[0].radius - HELIX_FIRESTORM_INITIAL_RADIUS).abs() < 0.01,
            "spawn must start at InitialMajorRadius, not FinalMajorRadius"
        );

        let rim = Vec3::new(80.0, 0.0, 0.0);
        let objects = vec![
            (ObjectId(1), Vec3::new(500.0, 0.0, 0.0), Team::China, true),
            (ObjectId(2), rim, Team::GLA, true),
        ];

        let early = reg.plan_due_ticks(0, &objects);
        assert_eq!(early.len(), 1);
        assert!(early[0].hits.is_empty(), "r1 must miss rim at 80");
        assert!(!early[0].place_scorch);
        assert!((early[0].damage_radius - HELIX_FIRESTORM_INITIAL_RADIUS).abs() < 0.01);
        reg.record_tick_complete(id, 0.0, 0, 0, 0);

        // Grow ticks before reverse: rim at 80 still outside.
        let mut frame = HELIX_FIRESTORM_TICK_INTERVAL_FRAMES;
        while frame < HELIX_FIRESTORM_TRANSITION_FRAMES {
            let mid = reg.plan_due_ticks(frame, &objects);
            assert_eq!(mid.len(), 1);
            assert!(
                mid[0].hits.is_empty(),
                "pre-reverse radius {} must miss rim at 80",
                mid[0].damage_radius
            );
            assert!(!mid[0].place_scorch);
            reg.record_tick_complete(id, 0.0, 0, 0, frame);
            frame = frame.saturating_add(HELIX_FIRESTORM_TICK_INTERVAL_FRAMES);
        }

        let peak = reg.plan_due_ticks(HELIX_FIRESTORM_TRANSITION_FRAMES, &objects);
        assert_eq!(peak.len(), 1);
        assert_eq!(peak[0].hits.len(), 1);
        assert_eq!(peak[0].hits[0].target_id, ObjectId(2));
        assert!(peak[0].place_scorch);
        assert!((peak[0].damage_radius - HELIX_FIRESTORM_RADIUS).abs() < 0.01);
        reg.record_tick_complete(
            id,
            HELIX_FIRESTORM_DAMAGE_PER_TICK,
            1,
            0,
            HELIX_FIRESTORM_TRANSITION_FRAMES,
        );
        assert!(reg.active_zones()[0].switched_directions);
        assert!(reg.active_zones()[0].scorch_placed);

        // Shrink ticks: last due frame at 165 (90+5*15).
        let mut last_radius = HELIX_FIRESTORM_RADIUS;
        frame = HELIX_FIRESTORM_TRANSITION_FRAMES + HELIX_FIRESTORM_TICK_INTERVAL_FRAMES;
        while frame < HELIX_FIRESTORM_DURATION_FRAMES {
            let late = reg.plan_due_ticks(frame, &objects);
            assert_eq!(late.len(), 1);
            assert!(!late[0].place_scorch, "scorch only once at reverse");
            last_radius = late[0].damage_radius;
            if last_radius < 80.0 {
                assert!(
                    late[0].hits.is_empty(),
                    "shrunk radius {} must miss rim at 80",
                    last_radius
                );
            }
            reg.record_tick_complete(id, 0.0, 0, 0, frame);
            frame = frame.saturating_add(HELIX_FIRESTORM_TICK_INTERVAL_FRAMES);
        }
        assert!(
            last_radius < 20.0,
            "late shrink must be well below FinalMajorRadius, got {last_radius}"
        );
    }

    #[test]
    fn helix_firestorm_without_presentation_records_first_fire() {
        let mut world = crate::game_logic::GameLogic::new();
        world.weapons.bombs.helix_napalm.record_drop_and_spawn_firestorm(
            ObjectId(1), Team::China, Vec3::ZERO, 0, false, 0, 0.0,
        );
        assert!(!world.weapons.bombs.helix_napalm.active_zones()[0].leftover_effects_fired);
        world.update_helix_firestorm_visuals(&mut Default::default());
        assert!(world.weapons.bombs.helix_napalm.active_zones()[0].leftover_effects_fired);
    }
}
