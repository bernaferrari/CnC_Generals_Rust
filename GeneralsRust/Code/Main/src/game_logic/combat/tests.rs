// Characterization coverage for the live C++ weapon/projectile behavior seams.

#[cfg(test)]
pub(in crate::game_logic) mod tests {
    use super::*;
    use crate::game_logic::{KindOf, Object, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    /// Serialize fixtures which install or inspect shared native WeaponStore
    /// state or temporarily change the remaining compatibility clock. Pure
    /// source-contract checks have no shared state and need no guard.
    static COMBAT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    pub(in crate::game_logic) fn combat_test_guard() -> std::sync::MutexGuard<'static, ()> {
        COMBAT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn admit_flat_projectile_terrain(world: &mut crate::game_logic::GameLogic) {
        let mut map = game_engine::map_data::MapData::new();
        map.width = 32;
        map.height = 32;
        map.heightmap = vec![0; 1024];
        map.boundaries = vec![glam::IVec2::new(32, 32)];
        world.services.world_services.terrain().write().unwrap().map_state_mut().admit_geometry(map).unwrap();
        world.initialize_receiving_partition_grid().unwrap();
    }

    // Standalone combat fixtures admit a real flat logical map and its grid;
    // authored DumbProjectile paths require a partition owner.
    pub(super) fn drain_pending_projectiles(
        combat: &mut CombatSystem,
        objects: crate::game_logic::HostObjectRead<'_>,
        frame: u32,
        definitions: &crate::game_logic::projectile_definitions::ProjectileDefinitions,
    ) {
        let mut world = crate::game_logic::GameLogic::new();
        admit_flat_projectile_terrain(&mut world);
        let mut next = combat.projectiles.take_fixture_cursor();
        drain_pending_projectiles_with_partition(
            combat, objects, frame, definitions, Some(&world.partition_manager), &mut next,
            &game_engine::common::random_value::SessionRandom::default(),
        );
        combat.projectiles.set_fixture_cursor(next);
    }

    pub(in crate::game_logic) fn queue_delayed_impact_for_test(
        combat: &mut CombatSystem,
        apply_frame: u32,
        projectile: PendingProjectile,
        position: Vec3,
    ) {
        // The C++ delayed entry carries the victim pointer for object shots
        // (Weapon.cpp m_weaponDDI); the seeded pending's target is that victim.
        let victim = projectile.target_id;
        queue_live_projectileless_delayed(combat, apply_frame, projectile, position, victim);
    }

    fn make_obj(
        name: &str,
        id: ObjectId,
        team: Team,
        pos: Vec3,
        kinds: &[KindOf],
        radius: f32,
    ) -> Object {
        let mut tmpl = ThingTemplate::new(name);
        tmpl.set_health(200.0);
        for k in kinds {
            tmpl.add_kind_of(*k);
        }
        let mut obj = Object::new(tmpl, id, team);
        obj.set_position(pos);
        obj.display.selection_radius = radius;
        obj
    }

    /// A long coordinate flight keeps lifecycle tests away from ordinary
    /// target/ground collision, so the assertion exercises the parsed Object
    /// behavior which owns the C++ timeout result.
    pub(in crate::game_logic) fn lifecycle_test_pending_projectile(
        projectile_object_name: &str,
        target_id: Option<ObjectId>,
        target_pos: Vec3,
    ) -> PendingProjectile {
        PendingProjectile {
            shooter_id: ObjectId(9_001),
            shooter_pos: Vec3::ZERO,
            self_damage_position: None,
            selected_weapon_is_laser: false,
            stream_binding: None,
            source_context: Some(ProjectileLaunchContext {
                source_team: Team::China,
                projectile_team_id: None,
                source_owner_player_id: None,
                source_veterancy: crate::game_logic::VeterancyLevel::Rookie,
                source_orientation: 0.0,
                source_velocity: Vec3::ZERO,
                launch_transform: None,
                launcher_bonus_mask: 0,
            }),
            target_id,
            target_pos: Some(target_pos),
            damage: 25.0,
            speed: 1.0,
            speed_unit: ProjectileSpeedUnit::DistancePerSecond,
            splash_radius: 8.0,
            is_homing: false,
            damage_type: DamageType::Explosive,
            death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            projectile_object_name: projectile_object_name.into(),
            projectile_lifecycle: None,
            fire_fx_name: String::new(),
            fire_ocl_name: String::new(),
            detonation_fx_name: "FX_AuthoredLifecycleImpact".into(),
            detonation_ocl_name: String::new(),
            exhaust_name: String::new(),
            secondary_damage: 0.0,
            secondary_damage_radius: 0.0,
            shock_wave_amount: 0.0,
            shock_wave_radius: 0.0,
            shock_wave_taper_off: 0.0,
            radius_damage_angle: std::f32::consts::PI,
            radius_damage_affects:
                generals_sim::weapon::WeaponAffectsMask::ENEMIES
                    | generals_sim::weapon::WeaponAffectsMask::NEUTRALS,
            projectile_collides: 0,
            scatter_radius: 0.0,
            scatter_table_offset: None,
            min_weapon_speed: 0.0,
            scale_weapon_speed: false,
            attack_range: 0.0,
            min_attack_range: 0.0,
            historic_weapon_key: String::new(),
            damage_status_type: None,
            historic_bonus_time_frames: 0,
            historic_bonus_count: 0,
            historic_bonus_radius: 0.0,
            historic_bonus_weapon: String::new(),
            die_on_detonate: false,
        }
    }

    fn projectileless_pending(
        speed: f32,
        target_pos: Vec3,
        historic_weapon_key: &str,
    ) -> PendingProjectile {
        PendingProjectile {
            shooter_id: ObjectId(501),
            shooter_pos: Vec3::ZERO,
            self_damage_position: None,
            selected_weapon_is_laser: false,
            stream_binding: None,
            source_context: Some(ProjectileLaunchContext {
                source_team: Team::USA,
                projectile_team_id: None,
                source_owner_player_id: Some(1),
                source_veterancy: crate::game_logic::VeterancyLevel::Rookie,
                source_orientation: 0.0,
                source_velocity: Vec3::ZERO,
                launch_transform: None,
                launcher_bonus_mask: 0,
            }),
            target_id: Some(ObjectId(502)),
            target_pos: Some(target_pos),
            damage: 40.0,
            speed,
            speed_unit: ProjectileSpeedUnit::DistancePerLogicFrame,
            splash_radius: 0.0,
            is_homing: false,
            damage_type: DamageType::Bullet,
            death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            projectile_object_name: String::new(),
            projectile_lifecycle: None,
            fire_fx_name: String::new(),
            fire_ocl_name: String::new(),
            detonation_fx_name: String::new(),
            detonation_ocl_name: String::new(),
            exhaust_name: String::new(),
            secondary_damage: 0.0,
            secondary_damage_radius: 0.0,
            shock_wave_amount: 0.0,
            shock_wave_radius: 0.0,
            shock_wave_taper_off: 0.0,
            radius_damage_angle: std::f32::consts::PI,
            radius_damage_affects:
                generals_sim::weapon::WeaponAffectsMask::ENEMIES
                    | generals_sim::weapon::WeaponAffectsMask::NEUTRALS,
            projectile_collides: crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_DEFAULT,
            scatter_radius: 0.0,
            scatter_table_offset: None,
            min_weapon_speed: 0.0,
            scale_weapon_speed: false,
            attack_range: 200.0,
            min_attack_range: 0.0,
            historic_weapon_key: historic_weapon_key.into(),
            damage_status_type: None,
            historic_bonus_time_frames: 0,
            historic_bonus_count: 0,
            historic_bonus_radius: 0.0,
            historic_bonus_weapon: String::new(),
            die_on_detonate: false,
        }
    }

    fn cpp_weapon_speed_per_frame_for_test(weapon_speed_per_second: f32) -> f32 {
        // GameCommon.h: SECONDS_PER_LOGICFRAME_REAL = 1.0f / 30.0f;
        // INI::parseVelocityReal multiplies the authored units/sec by it.
        weapon_speed_per_second * (1.0_f32 / 30.0_f32)
    }

    fn parse_test_weapon_speed() -> game_engine::common::ini::ini_weapon::WeaponTemplate {
        let mut properties = HashMap::new();
        properties.insert("WeaponSpeed".to_string(), "300.0".to_string());
        properties.insert(
            "ProjectileObject".to_string(),
            "FrameSpeedTestProjectile".to_string(),
        );
        game_engine::common::ini::ini_weapon::IniWeapon::parse_weapon_template_block(
            game_engine::common::ascii_string::AsciiString::from("FrameSpeedTestWeapon"),
            properties,
        )
        .expect("parse actual WeaponSpeed field")
    }

    mod projectile_motion;
    mod projectile_impact;
    mod splash_damage;
    mod scatter_and_collision;
    mod weapon_delivery;
    mod missile_guidance;
}
