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
        world.world_services.terrain().write().unwrap().try_load_map_geometry(map).unwrap();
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
        obj.selection_radius = radius;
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

    #[test]
    fn neutral_projectile_keeps_launch_ownership_across_reuse_and_restore() {
        let source = ObjectId(9_001);
        let mut objects = crate::game_logic::HostObjectStore::new();
        objects.insert(source, make_obj("Launcher", source, Team::Neutral, Vec3::ZERO, &[], 1.0));

        let mut pending = lifecycle_test_pending_projectile("TestProjectile", None, Vec3::X);
        pending.source_context.as_mut().unwrap().source_team = Team::Neutral;
        pending.detonation_ocl_name = "OCL_Impact".into();
        let mut original = CombatSystem::new();
        queue_projectile(&mut original, pending);
        objects.remove(&source);
        let mut replacement = make_obj("Replacement", source, Team::USA, Vec3::ZERO, &[], 1.0);
        replacement.owner_player_id = Some(42);
        objects.insert(source, replacement);
        drain_pending_projectiles(
            &mut original, objects.read(), 0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        let snapshot = original.live_projectile_arena_snapshot();
        assert_eq!(snapshot.projectiles.len(), 1);
        assert_eq!(snapshot.projectiles[0].source_owner_player_id, None);
        let mut restored = CombatSystem::new();
        restored.restore_live_projectile_arena(snapshot.validate().unwrap());
        let mut unrelated = CombatSystem::new();
        assert_eq!(unrelated.projectile_count(), 0);

        for combat in [&mut original, &mut restored] {
            let id = combat.projectiles_snapshot()[0].id;
            let (events, removed) = combat.prepare_projectile_impact(
                id, 1.0, &mut objects, None, 1, None,
                &mut crate::game_logic::host_owner_log::OwnershipEvents::default(), 0,
            );
            assert_eq!(removed, vec![id]);
            match &events[0] {
                DamageEvent::Area { shooter_team, shooter_owner_player_id, .. } => {
                    assert_eq!(*shooter_team, Team::Neutral);
                    assert_eq!(*shooter_owner_player_id, None);
                }
                _ => panic!("expected projectile splash"),
            }
            let impacts = combat.take_impact_fx();
            assert_eq!(impacts.len(), 1);
            let ProjectileDetonationSource::VirtualProjectile(impact) =
                &impacts[0].detonation_source
            else {
                panic!("expected virtual projectile detonation");
            };
            assert_eq!(impact.team, Team::Neutral);
            assert_eq!(impact.controller, None);
            assert_eq!(impacts[0].detonation_ocl_name, "OCL_Impact");
        }
        assert!(unrelated.take_impact_fx().is_empty());
    }

    #[test]
    fn retail_dumb_projectile_expiry_detonates_through_pending_host_path() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();

        let mut objects = crate::game_logic::HostObjectStore::new();
        queue_projectile(
            &mut combat,
            lifecycle_test_pending_projectile(
                "RangerFlashBangGrenade",
                None,
                Vec3::new(10_000.0, 0.0, 0.0),
            ),
        );
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );

        let projectile = combat
            .projectiles_snapshot()
            .into_iter()
            .next()
            .expect("parsed DumbProjectile must materialize");
        assert_eq!(
            projectile.projectile_lifecycle,
            Some(
                crate::game_logic::weapon_bootstrap::HostProjectileLifecycle::DumbProjectile {
                    max_lifespan_frames: 300,
                    detonate_calls_kill: false,
                }
            )
        );

        for _ in 0..299 {
            let _ = combat.update_projectiles(
                1.0 / 30.0,
                &mut objects,
                &mut health_events,
                &mut _ownership_output,
            );
            assert_eq!(combat.projectile_count(), 1);
            assert!(combat.take_impact_fx().is_empty());
        }
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        assert_eq!(combat.projectile_count(), 0);
        let impacts = combat.take_impact_fx();
        assert_eq!(impacts.len(), 1);
        assert_eq!(impacts[0].detonation_fx_name, "FX_AuthoredLifecycleImpact");
        assert!(
            impacts[0].position.x < 20.0,
            "expiry must detonate at its in-flight pose rather than the distant target"
        );
    }

    #[test]
    fn retail_missile_fuel_detonation_and_target_loss_use_distinct_authored_paths() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();

        // DragonTankFlameProjectile has FuelLifetime=350ms and
        // DetonateOnNoFuel=Yes in retail WeaponObjects.ini. C++ rounds that
        // duration up to 11 logic frames and invokes its detonation weapon.
        let mut fuel_combat = CombatSystem::new();
        let mut fuel_objects = crate::game_logic::HostObjectStore::new();
        queue_projectile(
            &mut fuel_combat,
            lifecycle_test_pending_projectile(
                "DragonTankFlameProjectile",
                None,
                Vec3::new(10_000.0, 0.0, 0.0),
            ),
        );
        drain_pending_projectiles(
            &mut fuel_combat,
            fuel_objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        for _ in 0..11 {
            let _ = fuel_combat.update_projectiles(
                1.0 / 30.0,
                &mut fuel_objects,
                &mut health_events,
                &mut _ownership_output,
            );
            assert_eq!(fuel_combat.projectile_count(), 1);
            assert!(fuel_combat.take_impact_fx().is_empty());
        }
        let _ = fuel_combat.update_projectiles(
            1.0 / 30.0,
            &mut fuel_objects,
            &mut health_events,
            &mut _ownership_output,
        );
        assert_eq!(
            fuel_combat.projectile_count(),
            1,
            "C++ MissileAIUpdate keeps the detonated object for KillSelfDelay"
        );
        assert_eq!(fuel_combat.take_impact_fx().len(), 1);
        for _ in 0..2 {
            let _ = fuel_combat.update_projectiles(
                1.0 / 30.0,
                &mut fuel_objects,
                &mut health_events,
                &mut _ownership_output,
            );
            assert_eq!(fuel_combat.projectile_count(), 1);
            assert!(fuel_combat.take_impact_fx().is_empty());
        }
        let _ = fuel_combat.update_projectiles(
            1.0 / 30.0,
            &mut fuel_objects,
            &mut health_events,
            &mut _ownership_output,
        );
        assert_eq!(fuel_combat.projectile_count(), 0);

        // PatriotMissile follows an object and has DetonateOnNoFuel=No. Its
        // C++ airborneTargetGone transition instead enters KILL_SELF for the
        // parsed three-frame delay, producing neither a guessed explosion nor
        // impact FX when that target vanishes.
        let target = ObjectId(9_002);
        let mut target_loss_combat = CombatSystem::new();
        let mut target_loss_objects = crate::game_logic::HostObjectStore::new();
        target_loss_objects.insert(
            target,
            make_obj(
                "LifecycleTarget",
                target,
                Team::GLA,
                Vec3::new(10_000.0, 0.0, 0.0),
                &[KindOf::Aircraft, KindOf::Attackable],
                5.0,
            ),
        );
        queue_projectile(
            &mut target_loss_combat,
            lifecycle_test_pending_projectile(
                "PatriotMissile",
                Some(target),
                Vec3::new(10_000.0, 0.0, 0.0),
            ),
        );
        drain_pending_projectiles(
            &mut target_loss_combat,
            target_loss_objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        let projectile = target_loss_combat
            .projectiles_snapshot()
            .into_iter()
            .next()
            .expect("parsed MissileAIUpdate must materialize");
        assert!(projectile.is_homing);
        target_loss_objects.remove(&target);
        for _ in 0..4 {
            let _ = target_loss_combat.update_projectiles(
                1.0 / 30.0,
                &mut target_loss_objects,
                &mut health_events,
                &mut _ownership_output,
            );
            assert_eq!(target_loss_combat.projectile_count(), 1);
            assert!(target_loss_combat.take_impact_fx().is_empty());
        }
        let _ = target_loss_combat.update_projectiles(
            1.0 / 30.0,
            &mut target_loss_objects,
            &mut health_events,
            &mut _ownership_output,
        );
        assert_eq!(target_loss_combat.projectile_count(), 0);
        assert!(target_loss_combat.take_impact_fx().is_empty());
    }

    #[test]
    fn missile_kill_self_retires_the_published_projectile_at_its_deadline() {
        use crate::game_logic::GameLogic;
        use crate::presentation_frame::PresentationFrame;

        let mut owner = GameLogic::new();
        let id = owner.combat_system.fire_projectile(
            Vec3::ZERO,
            Vec3::new(1_000.0, 0.0, 0.0),
            &Weapon::default(),
            ObjectId(17),
            None,
            100.0,
        );
        let projectile = owner.combat_system.projectile_mut(id).expect("projectile");
        projectile.set_projectile_lifecycle(Some(
            crate::game_logic::weapon_bootstrap::HostProjectileLifecycle::Missile {
                try_to_follow_target: false,
                fuel_lifetime_frames: 0,
                detonate_on_no_fuel: false,
                detonate_calls_kill: false,
                kill_self_delay_frames: 3,
            },
        ));
        projectile.missile_kill_self_started_frame = Some(11);
        projectile.lifetime = 11.0 / 30.0;
        owner.frame = 11;
        assert!(projectile.is_missile_kill_self_holding());
        let initial = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
        let observed = initial.projectiles.iter().find(|row| row.id == id).unwrap();
        assert_eq!(observed.lifetime, 11.0 / 30.0);
        assert_eq!(
            owner.combat_system.projectile_mut(id).unwrap().lifetime,
            11.0 / 30.0,
            "observation must not integrate its receiving projectile"
        );

        for frame in 12..14 {
            owner.frame = frame;
            let removed = owner.combat_system.update_projectiles_with_countermeasures(
                1.0 / 30.0,
                &mut owner.objects,
                None,
                frame,
                &mut owner.health_events,
                &mut owner.ownership_events,
            );
            assert!(removed.is_empty());
            assert!(owner.combat_system.take_impact_fx().is_empty());
            let current = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
            let held = current.projectiles.iter().find(|row| row.id == id).unwrap();
            assert_eq!(held.position, observed.position);
            assert_eq!(held.target_position, observed.target_position);
            assert_eq!(held.velocity, observed.velocity);
            assert!((held.lifetime - frame as f32 / 30.0).abs() < 1e-6);
        }
        owner.frame = 14;
        let removed = owner.combat_system.update_projectiles_with_countermeasures(
            1.0 / 30.0,
            &mut owner.objects,
            None,
            owner.frame,
            &mut owner.health_events,
            &mut owner.ownership_events,
        );
        assert_eq!(removed, vec![id]);
        assert_eq!(owner.combat_system.projectile_count(), 0);
        assert!(
            owner.combat_system.take_impact_fx().is_empty(),
            "KILL_SELF retirement must not detonate"
        );
        let retired = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
        assert!(retired.projectiles.iter().all(|row| row.id != id));
        assert_eq!(observed.lifetime, 11.0 / 30.0);
        assert_eq!(owner.combat_system.projectile_count(), 0);
    }

    #[test]
    fn projectile_hits_intervening_structure() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();

        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(1);
        let wall = ObjectId(2);
        let tgt = ObjectId(3);
        objects.insert(
            atk,
            make_obj(
                "PrAtk",
                atk,
                Team::USA,
                Vec3::new(0.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            wall,
            make_obj(
                "PrWall",
                wall,
                Team::Neutral,
                Vec3::new(40.0, 0.0, 0.0),
                &[KindOf::Structure],
                20.0,
            ),
        );
        objects.insert(
            tgt,
            make_obj(
                "PrTgt",
                tgt,
                Team::GLA,
                Vec3::new(80.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 40.0,
            range: 200.0,
            projectile_speed: 40.0,
            ..Weapon::default()
        };
        combat.fire_projectile(
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::new(80.0, 5.0, 0.0),
            &w,
            atk,
            Some(tgt),
            40.0,
        );
        let wall_hp0 = objects.get(&wall).unwrap().health.current;
        let tgt_hp0 = objects.get(&tgt).unwrap().health.current;
        for _ in 0..120 {
            let _ = combat.update_projectiles(
                1.0 / 30.0,
                &mut objects,
                &mut health_events,
                &mut _ownership_output,
            );
            if combat.projectile_count() == 0 {
                break;
            }
        }
        let wall_hp1 = objects.get(&wall).unwrap().health.current;
        let tgt_hp1 = objects.get(&tgt).unwrap().health.current;
        assert!(
            wall_hp1 < wall_hp0 - 1.0,
            "intervening structure must take projectile damage (wall {wall_hp0}->{wall_hp1})"
        );
        assert!(
            (tgt_hp1 - tgt_hp0).abs() < 0.01,
            "target behind wall must not be hit (tgt {tgt_hp0}->{tgt_hp1})"
        );
    }

    #[test]
    fn aa_projectile_detonates_on_intervening_building() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();

        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(21);
        let factory = ObjectId(22);
        let jet = ObjectId(23);
        objects.insert(
            atk,
            make_obj(
                "AaAtk",
                atk,
                Team::USA,
                Vec3::new(0.0, 5.0, 0.0),
                &[KindOf::Structure, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            factory,
            make_obj(
                "AaFactory",
                factory,
                Team::Neutral,
                Vec3::new(40.0, 0.0, 0.0),
                &[KindOf::Structure],
                20.0,
            ),
        );
        objects.insert(
            jet,
            make_obj(
                "AaJet",
                jet,
                Team::GLA,
                Vec3::new(80.0, 20.0, 0.0),
                &[KindOf::Aircraft, KindOf::Attackable],
                5.0,
            ),
        );
        objects.get_mut(&jet).unwrap().status.airborne_target = true;
        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 40.0,
            range: 200.0,
            projectile_speed: 40.0,
            can_target_air: true,
            ..Weapon::default()
        };
        combat.fire_projectile(
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::new(80.0, 20.0, 0.0),
            &w,
            atk,
            Some(jet),
            40.0,
        );
        let factory_hp0 = objects.get(&factory).unwrap().health.current;
        let jet_hp0 = objects.get(&jet).unwrap().health.current;
        for _ in 0..120 {
            let _ = combat.update_projectiles(
                1.0 / 30.0,
                &mut objects,
                &mut health_events,
                &mut _ownership_output,
            );
            if combat.projectile_count() == 0 {
                break;
            }
        }
        let factory_hp1 = objects.get(&factory).unwrap().health.current;
        let jet_hp1 = objects.get(&jet).unwrap().health.current;
        assert!(
            factory_hp1 < factory_hp0 - 1.0,
            "AA shot must detonate on intervening building ({factory_hp0}->{factory_hp1})"
        );
        assert!(
            (jet_hp1 - jet_hp0).abs() < 0.01,
            "jet behind factory must not be hit ({jet_hp0}->{jet_hp1})"
        );
    }

    #[test]
    fn projectile_skips_own_structure_unless_controlled_bit() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();

        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(91);
        let factory = ObjectId(92);
        let tgt = ObjectId(93);
        objects.insert(
            atk,
            make_obj(
                "OwnAtk",
                atk,
                Team::USA,
                Vec3::new(0.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            factory,
            make_obj(
                "OwnFactory",
                factory,
                Team::USA,
                Vec3::new(40.0, 0.0, 0.0),
                &[KindOf::Structure],
                20.0,
            ),
        );
        objects.insert(
            tgt,
            make_obj(
                "OwnTgt",
                tgt,
                Team::GLA,
                Vec3::new(80.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.get_mut(&atk).unwrap().owner_player_id = Some(1);
        objects.get_mut(&factory).unwrap().owner_player_id = Some(1);
        objects.get_mut(&tgt).unwrap().owner_player_id = Some(2);

        let factory0 = objects.get(&factory).unwrap().health.current;
        let tgt0 = objects.get(&tgt).unwrap().health.current;

        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 40.0,
            range: 200.0,
            projectile_speed: 40.0,
            ..Weapon::default()
        };
        let pid = combat.fire_projectile(
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::new(80.0, 5.0, 0.0),
            &w,
            atk,
            Some(tgt),
            40.0,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            p.projectile_collides = crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_DEFAULT;
            p.source_owner_player_id = Some(1);
            p.source_team = Team::USA;
        }
        for _ in 0..120 {
            let _ = combat.update_projectiles(
                1.0 / 30.0,
                &mut objects,
                &mut health_events,
                &mut _ownership_output,
            );
            if combat.projectile_count() == 0 {
                break;
            }
        }
        let factory1 = objects.get(&factory).unwrap().health.current;
        let tgt1 = objects.get(&tgt).unwrap().health.current;
        assert_eq!(
            factory1, factory0,
            "own factory must not intercept without CONTROLLED_STRUCTURES"
        );
        assert!(
            tgt1 < tgt0 - 1.0,
            "shot must pass through own factory to the target"
        );

        objects.get_mut(&factory).unwrap().health.current = factory0;
        objects.get_mut(&tgt).unwrap().health.current = tgt0;
        let pid = combat.fire_projectile(
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::new(80.0, 5.0, 0.0),
            &w,
            atk,
            Some(tgt),
            40.0,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            p.projectile_collides =
                crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_CONTROLLED_STRUCTURES;
            p.source_owner_player_id = Some(1);
            p.source_team = Team::USA;
        }
        for _ in 0..120 {
            let _ = combat.update_projectiles(
                1.0 / 30.0,
                &mut objects,
                &mut health_events,
                &mut _ownership_output,
            );
            if combat.projectile_count() == 0 {
                break;
            }
        }
        let factory2 = objects.get(&factory).unwrap().health.current;
        let tgt2 = objects.get(&tgt).unwrap().health.current;
        assert!(
            factory2 < factory0 - 1.0,
            "CONTROLLED_STRUCTURES must intercept own factory"
        );
        assert!(
            (tgt2 - tgt0).abs() < 0.01,
            "target behind own factory must not be hit when collide-controlled"
        );
    }

    #[test]
    fn projectile_reaches_target_without_wall() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();

        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(10);
        let tgt = ObjectId(11);
        objects.insert(
            atk,
            make_obj(
                "PrAtk2",
                atk,
                Team::USA,
                Vec3::new(0.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            tgt,
            make_obj(
                "PrTgt2",
                tgt,
                Team::GLA,
                Vec3::new(30.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 40.0,
            range: 200.0,
            projectile_speed: 200.0,
            ..Weapon::default()
        };
        combat.fire_projectile(
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::new(30.0, 5.0, 0.0),
            &w,
            atk,
            Some(tgt),
            200.0,
        );
        let tgt_hp0 = objects.get(&tgt).unwrap().health.current;
        for _ in 0..60 {
            let _ = combat.update_projectiles(
                1.0 / 30.0,
                &mut objects,
                &mut health_events,
                &mut _ownership_output,
            );
            if combat.projectile_count() == 0 {
                break;
            }
        }
        let tgt_hp1 = objects.get(&tgt).unwrap().health.current;
        assert!(
            tgt_hp1 < tgt_hp0 - 1.0,
            "open-field projectile must still hit target ({tgt_hp0}->{tgt_hp1})"
        );
    }

    #[test]
    fn projectile_splash_damages_nearby() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();

        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(20);
        let tgt = ObjectId(21);
        let near = ObjectId(22);
        objects.insert(
            atk,
            make_obj(
                "SpAtk",
                atk,
                Team::USA,
                Vec3::new(0.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            tgt,
            make_obj(
                "SpTgt",
                tgt,
                Team::GLA,
                Vec3::new(20.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            near,
            make_obj(
                "SpNear",
                near,
                Team::GLA,
                Vec3::new(25.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 50.0,
            range: 200.0,
            projectile_speed: 500.0,
            splash_radius: 15.0,
            ..Weapon::default()
        };
        combat.fire_projectile(
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::new(20.0, 5.0, 0.0),
            &w,
            atk,
            Some(tgt),
            500.0,
        );
        let tgt0 = objects.get(&tgt).unwrap().health.current;
        let near0 = objects.get(&near).unwrap().health.current;
        for _ in 0..60 {
            let _ = combat.update_projectiles(
                1.0 / 30.0,
                &mut objects,
                &mut health_events,
                &mut _ownership_output,
            );
            if combat.projectile_count() == 0 {
                break;
            }
        }
        let tgt1 = objects.get(&tgt).unwrap().health.current;
        let near1 = objects.get(&near).unwrap().health.current;
        assert!(tgt1 < tgt0 - 1.0, "splash center must damage target");
        assert!(
            near1 < near0 - 1.0,
            "nearby unit within splash_radius must take area damage ({near0}->{near1})"
        );
    }

    /// C++ Weapon.cpp:1438 dealDamageInternal: amount is primaryDamage inside
    /// primaryRadius and secondaryDamage outside it. No quadratic falloff.
    #[test]
    fn projectile_splash_is_flat_primary_not_quadratic() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();

        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(70);
        let tgt = ObjectId(71);
        let edge = ObjectId(72);
        objects.insert(
            atk,
            make_obj(
                "StepAtk",
                atk,
                Team::USA,
                Vec3::new(0.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            tgt,
            make_obj(
                "StepTgt",
                tgt,
                Team::GLA,
                Vec3::new(20.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            edge,
            make_obj(
                "StepEdge",
                edge,
                Team::GLA,
                Vec3::new(24.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 50.0,
            range: 200.0,
            projectile_speed: 500.0,
            splash_radius: 10.0,
            ..Weapon::default()
        };
        combat.fire_projectile(
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::new(20.0, 5.0, 0.0),
            &w,
            atk,
            Some(tgt),
            500.0,
        );
        let tgt0 = objects.get(&tgt).unwrap().health.current;
        let edge0 = objects.get(&edge).unwrap().health.current;
        for _ in 0..60 {
            let _ = combat.update_projectiles(
                1.0 / 30.0,
                &mut objects,
                &mut health_events,
                &mut _ownership_output,
            );
            if combat.projectile_count() == 0 {
                break;
            }
        }
        let tgt1 = objects.get(&tgt).unwrap().health.current;
        let edge1 = objects.get(&edge).unwrap().health.current;
        let tgt_lost = tgt0 - tgt1;
        let edge_lost = edge0 - edge1;
        assert!(
            (tgt_lost - 50.0).abs() < 0.1,
            "center of primary ring takes full PrimaryDamage, lost={tgt_lost}"
        );
        assert!(
            (edge_lost - 50.0).abs() < 0.1,
            "edge of primary ring still takes full PrimaryDamage (Weapon.cpp:1438), lost={edge_lost}"
        );
        assert_eq!(
            objects.get(&tgt).unwrap().last_damage_source,
            Some(atk),
            "splash must stamp launcher as last_damage_source"
        );
    }

    #[test]
    fn instant_hit_laser_damages_same_frame() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(30);
        let tgt = ObjectId(31);
        objects.insert(
            atk,
            make_obj(
                "LasAtk",
                atk,
                Team::USA,
                Vec3::new(0.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            tgt,
            make_obj(
                "LasTgt",
                tgt,
                Team::GLA,
                Vec3::new(50.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 40.0,
            range: 200.0,
            projectile_speed: 0.0, // instant residual
            ..Weapon::default()
        };
        combat.fire_projectile(
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::new(50.0, 5.0, 0.0),
            &w,
            atk,
            Some(tgt),
            0.0,
        );
        let hp0 = objects.get(&tgt).unwrap().health.current;
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        let hp1 = objects.get(&tgt).unwrap().health.current;
        assert!(
            hp1 < hp0 - 1.0,
            "instant laser must damage on first projectile step ({hp0}->{hp1})"
        );
        assert_eq!(
            combat.projectile_count(),
            0,
            "instant projectile should resolve and clear"
        );
    }

    #[test]
    fn homing_projectile_tracks_moving_target() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();

        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(40);
        let tgt = ObjectId(41);
        objects.insert(
            atk,
            make_obj(
                "HomAtk",
                atk,
                Team::USA,
                Vec3::new(0.0, 0.0, 0.0),
                &[KindOf::Vehicle, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            tgt,
            make_obj(
                "HomTgt",
                tgt,
                Team::GLA,
                Vec3::new(30.0, 0.0, 0.0),
                &[KindOf::Aircraft, KindOf::Attackable],
                5.0,
            ),
        );
        objects.get_mut(&tgt).unwrap().status.airborne_target = true;
        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 30.0,
            range: 200.0,
            projectile_speed: 80.0,
            can_target_air: true,
            can_target_ground: false,
            ..Weapon::default()
        };
        // Aim at stale point (origin line); target will drift +Z so ballistic would miss.
        combat.fire_projectile_ex(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(30.0, 0.0, 0.0),
            &w,
            atk,
            Some(tgt),
            80.0,
            true,
        );
        assert!(
            combat
                .get_projectiles()
                .values()
                .next()
                .map(|p| p.is_homing)
                .unwrap_or(false),
            "projectile must be marked homing"
        );
        // Drift target off the initial aim line.
        for step in 0..120 {
            if let Some(o) = objects.get_mut(&tgt) {
                // Move +Z so a non-homing shot at (30,0,0) would miss.
                o.set_position(Vec3::new(30.0, 0.0, (step as f32) * 0.35));
            }
            let _ = combat.update_projectiles(
                1.0 / 30.0,
                &mut objects,
                &mut health_events,
                &mut _ownership_output,
            );
            if combat.projectile_count() == 0 {
                break;
            }
        }
        let hp = objects.get(&tgt).unwrap().health.current;
        assert!(
            hp < 200.0 - 1.0,
            "homing missile must hit target that drifted off aim line (hp={hp})"
        );
    }

    #[test]
    fn projectile_impact_queues_detonation_fx() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();
        let mut combat = CombatSystem::new();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let shooter = ObjectId(1);
        let target = ObjectId(2);
        let mut t = Object::new_simple(
            target,
            crate::game_logic::ObjectType::Infantry,
            "GLARebel".to_string(),
        );
        t.set_position(Vec3::new(5.0, 0.0, 0.0));
        objects.insert(target, t);

        // Instant residual: same-frame impact (ProjectileDetonationFX at hit).
        let pid = combat.fire_projectile_ex(
            Vec3::ZERO,
            Vec3::new(5.0, 0.0, 0.0),
            &Weapon {
                damage: 10.0,
                range: 100.0,
                min_range: 0.0,
                reload_time: 1.0,
                last_fire_time: 0.0,
                last_fire_frame: 0,
                ammo: None,
                clip_size: 0,
                clip_reload_time: 0.0,
                can_target_air: true,
                can_target_ground: true,
                projectile_speed: 0.0,
                pre_attack_delay: 0.0,
                splash_radius: 0.0,
                suspend_fx_frame: 0,
                reloading_clip: false,
                last_bonus_rof: 0.0,
                next_fire_frame: 0,
                reload_started_frame: 0,
                frame_clock_active: false,
                frame_clock_status: Default::default(),
            },
            shooter,
            Some(target),
            0.0,
            false,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            p.detonation_fx_name = "FX_GenericTankShellDetonation".into();
            p.detonation_ocl_name = "OCL_FireFieldSmall".into();
        }
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        let fx = combat.take_impact_fx();
        assert_eq!(fx.len(), 1, "impact must queue detonation fx");
        assert_eq!(fx[0].detonation_fx_name, "FX_GenericTankShellDetonation");
        assert_eq!(fx[0].detonation_ocl_name, "OCL_FireFieldSmall");
        assert_eq!(fx[0].target_id, Some(target));
    }

    #[test]
    fn garrison_hit_kill_fx_uses_do_fx_obj_not_detonation_pos() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();
        let mut combat = CombatSystem::new();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let shooter = ObjectId(1);
        let building = ObjectId(2);
        let occupant = ObjectId(3);

        let mut rider = Object::new_simple(
            occupant,
            crate::game_logic::ObjectType::Infantry,
            "GLARebel".to_string(),
        );
        rider.set_position(Vec3::new(5.0, 0.0, 0.0));
        objects.insert(occupant, rider);

        let mut bunker = Object::new_simple(
            building,
            crate::game_logic::ObjectType::Building,
            "CivilianBuilding".to_string(),
        );
        bunker.set_position(Vec3::new(5.0, 0.0, 0.0));
        bunker.template_mut().contain_module.kind = crate::game_logic::ContainModuleKind::Garrison;
        bunker.template_mut().garrison_contain_max = Some(5);
        let mut bd = crate::game_logic::buildings::BuildingData::new(
            crate::game_logic::buildings::BuildingType::Bunker,
        );
        bd.garrisoned_units = vec![occupant];
        bunker.building_data = Some(Box::new(bd));
        objects.insert(building, bunker);

        let pid = combat.fire_projectile_ex(
            Vec3::ZERO,
            Vec3::new(5.0, 0.0, 0.0),
            &Weapon {
                damage: 10.0,
                range: 100.0,
                min_range: 0.0,
                reload_time: 1.0,
                last_fire_time: 0.0,
                last_fire_frame: 0,
                ammo: None,
                clip_size: 0,
                clip_reload_time: 0.0,
                can_target_air: true,
                can_target_ground: true,
                projectile_speed: 0.0,
                pre_attack_delay: 0.0,
                splash_radius: 0.0,
                suspend_fx_frame: 0,
                reloading_clip: false,
                last_bonus_rof: 0.0,
                next_fire_frame: 0,
                reload_started_frame: 0,
                frame_clock_active: false,
                frame_clock_status: Default::default(),
            },
            shooter,
            Some(building),
            0.0,
            false,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            p.flight = Some(
                crate::game_logic::weapon_bootstrap::HostProjectileFlight::Dumb(
                    crate::game_logic::weapon_bootstrap::HostDumbProjectileFlight {
                        garrison_hit_kill_count: 1,
                        garrison_hit_kill_fx: "FX_FlashBang".into(),
                        ..Default::default()
                    },
                ),
            );
            p.detonation_fx_name = "FX_ShouldNotPlay".into();
        }
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        assert_eq!(
            combat.projectile_count(),
            0,
            "garrison clear must consume the projectile without detonation"
        );
        let fx = combat.take_impact_fx();
        assert!(
            fx.is_empty(),
            "GarrisonHitKillFX must not queue Weapon.cpp detonation pos form, got {fx:?}"
        );
        let rider = objects.get(&occupant).expect("occupant");
        assert!(
            !rider.is_alive(),
            "GarrisonHitKillCount must still kill the occupant"
        );
        assert!(
            objects
                .get(&building)
                .expect("building")
                .contained_units()
                .is_empty()
        );
    }

    #[test]
    fn missile_calls_on_die_uses_receiving_definition_and_not_global_name_lookup() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();
        let mut combat = CombatSystem::new();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let shooter = ObjectId(1);
        let target = ObjectId(2);
        let mut t = Object::new_simple(
            target,
            crate::game_logic::ObjectType::Infantry,
            "GLARebel".to_string(),
        );
        t.set_position(Vec3::new(5.0, 0.0, 0.0));
        t.health.current = 1.0;
        t.health.maximum = 1.0;
        objects.insert(target, t);

        let pid = combat.fire_projectile_ex(
            Vec3::ZERO,
            Vec3::new(5.0, 0.0, 0.0),
            &Weapon {
                damage: 50.0,
                range: 100.0,
                min_range: 0.0,
                reload_time: 1.0,
                last_fire_time: 0.0,
                last_fire_frame: 0,
                ammo: None,
                clip_size: 0,
                clip_reload_time: 0.0,
                can_target_air: true,
                can_target_ground: true,
                projectile_speed: 0.0,
                pre_attack_delay: 0.0,
                splash_radius: 0.0,
                suspend_fx_frame: 0,
                reloading_clip: false,
                last_bonus_rof: 0.0,
                next_fire_frame: 0,
                reload_started_frame: 0,
                frame_clock_active: false,
                frame_clock_status: Default::default(),
            },
            shooter,
            Some(target),
            0.0,
            false,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            p.death_type = crate::game_logic::host_usa_pilot::HostDeathType::Exploded;
            p.die_on_detonate = true;
            p.projectile_object_name = "ScudStormMissile".into();
        }
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(
                "Object ScudStormMissile\nBehavior = FXListDie MissileDie\nDeathFX = FX_AuthoredMissileDie\nEnd\nEnd\n",
                "receiving projectile die test",
            )
            .expect("parse receiving projectile definition");
        let receiving = crate::assets::ReceivingObjectDefinitions::new(
            parser.get_all_definitions().clone().into_iter(),
        );
        let mut peer_parser = crate::assets::IniParser::new();
        peer_parser
            .parse_ini_content(
                "Object ScudStormMissile\nBehavior = FXListDie MissileDie\nDeathFX = FX_PeerMissileDie\nEnd\nEnd\n",
                "peer projectile die test",
            )
            .expect("parse peer projectile definition");
        let peer_receiving = crate::assets::ReceivingObjectDefinitions::new(
            peer_parser.get_all_definitions().clone().into_iter(),
        );
        let peer_projectile = combat
            .projectile_mut(pid)
            .expect("same numeric projectile id in peer")
            .clone();
        let peer_death = CombatSystem::collect_virtual_projectile_death(
            &peer_projectile,
            Some(&peer_receiving),
        )
        .expect("receiving projectile defines Die callbacks");
        assert!(peer_death.effects.iter().any(
            |effect| matches!(effect, ProjectileDieEffect::Fx { name, .. } if name == "FX_PeerMissileDie"),
        ));
        assert!(
            CombatSystem::collect_virtual_projectile_death(&peer_projectile, None).is_none(),
            "missing receiving definitions fail closed"
        );
        let impact = combat.prepare_projectile_impact_with_runtime(
            pid,
            ProjectileCallback::Update(1.0 / 30.0),
            &mut objects,
            None,
            0,
            None,
            None,
            &mut _ownership_output,
            0,
            Some(&receiving),
            &mut (),
        );
        combat.apply_damage_events(
            &impact.damage,
            &mut objects,
            None,
            None,
            0,
            &mut health_events,
            &mut _ownership_output,
        );
        let victim = objects.get(&target).expect("victim");
        assert_eq!(
            victim.status.death_type,
            crate::game_logic::host_usa_pilot::HostDeathType::Exploded,
            "MissileCallsOnDie must not remap victim DeathType"
        );
        let death = impact.virtual_death.expect("authored missile Die callbacks");
        assert!(
            death.effects.iter().any(|effect| matches!(effect, ProjectileDieEffect::Fx { name, .. } if name == "FX_AuthoredMissileDie")),
            "authored missile FXListDie must fire on die_on_detonate"
        );
        assert!(
            !death.effects.iter().any(|effect| matches!(effect, ProjectileDieEffect::Fx { name, .. } if name == "FX_ScudMissileDie")),
            "must not invent a projectile FX from its name"
        );
    }

    #[test]
    fn pending_projectile_preserves_exhaust_and_frozen_fire_effect_context() {
        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();
        let objects = crate::game_logic::HostObjectStore::new();
        queue_projectile(&mut combat, PendingProjectile {
            shooter_id: ObjectId(1),
            shooter_pos: Vec3::ZERO,
            self_damage_position: None,
            selected_weapon_is_laser: false,
            stream_binding: None,
            source_context: Some(ProjectileLaunchContext {
                source_team: Team::China,
                projectile_team_id: None,
                source_owner_player_id: None,
                source_veterancy: crate::game_logic::VeterancyLevel::Heroic,
                source_orientation: std::f32::consts::FRAC_PI_2,
                source_velocity: Vec3::new(12.0, 0.0, -4.0),
                launch_transform: None,
                launcher_bonus_mask: 0,
            }),
            target_id: Some(ObjectId(2)),
            target_pos: Some(Vec3::new(10.0, 0.0, 0.0)),
            damage: 10.0,
            speed: 100.0,
            speed_unit: ProjectileSpeedUnit::DistancePerSecond,
            splash_radius: 24.0,
            is_homing: false,
            damage_type: DamageType::Explosive,
            death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            projectile_object_name: "GenericTankShell".into(),
            projectile_lifecycle: None,
            fire_fx_name: "FX_HeroicGenericTankGunNoTracer".into(),
            fire_ocl_name: "OCL_FireFieldSmall".into(),
            detonation_fx_name: String::new(),
            detonation_ocl_name: String::new(),
            exhaust_name: "MissileExhaust".into(),
            secondary_damage: 0.0,
            secondary_damage_radius: 0.0,
            shock_wave_amount: 0.0,
            shock_wave_radius: 0.0,
            shock_wave_taper_off: 0.0,
            radius_damage_angle: std::f32::consts::PI,
            radius_damage_affects: generals_sim::weapon::WeaponAffectsMask::ENEMIES
                | generals_sim::weapon::WeaponAffectsMask::NEUTRALS,
            projectile_collides: crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_DEFAULT,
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
        });
        // Need a dummy target for drain to resolve? target_pos is Some so OK.
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        let snaps: Vec<_> = combat.projectiles_snapshot();
        assert_eq!(snaps.len(), 1);
        assert_eq!(snaps[0].exhaust_name, "MissileExhaust");
        assert_eq!(snaps[0].source_team, Team::China);
        assert_eq!(
            snaps[0].source_veterancy,
            crate::game_logic::VeterancyLevel::Heroic
        );

        // There is intentionally no source object in `objects`: the queued
        // FireOCL must retain the fire-time transform rather than sampling a
        // deleted/re-owned object during the later combat drain.
        let fire_ocls = combat.take_fire_ocl();
        assert_eq!(fire_ocls.len(), 1);
        assert_eq!(fire_ocls[0].fire_fx_name, "FX_HeroicGenericTankGunNoTracer");
        assert_eq!(fire_ocls[0].target_id, Some(ObjectId(2)));
        assert_eq!(fire_ocls[0].target_position, Some(Vec3::new(10.0, 0.0, 0.0)));
        assert_eq!(fire_ocls[0].primary_damage_radius, 24.0);
        assert_eq!(fire_ocls[0].weapon_speed, 100.0 / 30.0);
        assert_eq!(fire_ocls[0].fire_ocl_name, "OCL_FireFieldSmall");
        assert_eq!(fire_ocls[0].source_team, Team::China);
        assert_eq!(
            fire_ocls[0].source_veterancy,
            crate::game_logic::VeterancyLevel::Heroic
        );
        assert!((fire_ocls[0].source_orientation - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!(fire_ocls[0].source_velocity, Vec3::new(12.0, 0.0, -4.0));
    }

    #[test]
    fn dual_ring_secondary_damage_residual() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(40);
        let near = ObjectId(41);
        let far = ObjectId(42);
        objects.insert(
            near,
            Object::new_simple(
                near,
                crate::game_logic::ObjectType::Infantry,
                "GLARebel".into(),
            ),
        );
        objects.insert(
            far,
            Object::new_simple(
                far,
                crate::game_logic::ObjectType::Infantry,
                "GLARebel".into(),
            ),
        );
        objects
            .get_mut(&near)
            .unwrap()
            .set_position(Vec3::new(5.0, 0.0, 0.0));
        objects
            .get_mut(&far)
            .unwrap()
            .set_position(Vec3::new(18.0, 0.0, 0.0));
        // Pin pick-radius so this case tests ring amounts, not hull slack.
        objects.get_mut(&near).unwrap().selection_radius = 0.0;
        objects.get_mut(&far).unwrap().selection_radius = 0.0;
        let near0 = objects.get(&near).unwrap().health.current;
        let far0 = objects.get(&far).unwrap().health.current;

        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 100.0,
            splash_radius: 10.0,
            projectile_speed: 0.0,
            ..Weapon::default()
        };
        let pid = combat.fire_projectile_ex(
            Vec3::ZERO,
            Vec3::new(5.0, 0.0, 0.0),
            &w,
            atk,
            Some(near),
            0.0,
            false,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            p.secondary_damage = 25.0;
            p.secondary_damage_radius = 25.0;
            // Primary ring uses explosion_radius from splash_radius.
            p.explosion_radius = 10.0;
        }
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        let near1 = objects.get(&near).unwrap().health.current;
        let far1 = objects.get(&far).unwrap().health.current;
        assert!(
            near1 <= near0 - 99.0,
            "inner ring must take primary damage ({near0}->{near1})"
        );
        assert!(
            far1 <= far0 - 24.0 && far1 > far0 - 99.0,
            "outer ring must take secondary only ({far0}->{far1})"
        );
    }

    #[test]
    fn projectile_with_only_secondary_radius_hits_outer_ring() {
        let _combat_serial = combat_test_guard();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let shooter = ObjectId(140);
        let target = ObjectId(141);
        let outer = ObjectId(142);
        let outside = ObjectId(143);
        for (id, x) in [(target, 5.0), (outer, 20.0), (outside, 27.0)] {
            let mut victim = make_obj(
                "SecondaryOnlyVictim",
                id,
                Team::GLA,
                Vec3::new(x, 0.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                0.0,
            );
            victim.physics_mass = 1.0;
            victim.shock.resistance = 0.0;
            objects.insert(id, victim);
        }
        let mut combat = CombatSystem::new();
        let projectile = combat.fire_projectile_ex(
            Vec3::ZERO,
            Vec3::new(5.0, 0.0, 0.0),
            &Weapon { damage: 25.0, splash_radius: 0.0, projectile_speed: 0.0, ..Weapon::default() },
            shooter,
            Some(target),
            0.0,
            false,
        );
        let projectile = combat.projectile_mut(projectile).unwrap();
        projectile.secondary_damage = 5.0;
        projectile.secondary_damage_radius = 20.0;
        projectile.shock_wave_amount = 40.0;
        projectile.shock_wave_radius = 100.0;
        projectile.shock_wave_taper_off = 1.0;
        let mut health_events = crate::game_logic::HostHealthEvents::default();
        let mut ownership_events = crate::game_logic::host_owner_log::OwnershipEvents::default();
        combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut ownership_events,
        );
        assert_eq!(objects[&target].health.current, 175.0);
        assert_eq!(objects[&outer].health.current, 195.0);
        assert!((objects[&outer].physics_accel - Vec3::new(40.0, 40.0, 0.0)).length() < 0.001);
        assert_eq!(objects[&outside].health.current, 200.0);
        assert_eq!(objects[&outside].physics_accel, Vec3::ZERO);
    }

    #[test]
    fn shock_wave_pushes_mobile_units_outward() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(50);
        let tgt = ObjectId(51);
        let mut unit = make_obj(
            "GLARebel",
            tgt,
            Team::GLA,
            Vec3::new(5.0, 0.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        );
        objects.insert(tgt, unit);

        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 5.0,
            splash_radius: 20.0,
            projectile_speed: 0.0,
            ..Weapon::default()
        };
        let pid = combat.fire_projectile_ex(
            Vec3::ZERO,
            Vec3::new(5.0, 0.0, 0.0),
            &w,
            atk,
            Some(tgt),
            0.0,
            false,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            p.explosion_radius = 20.0;
            p.shock_wave_amount = 50.0;
            p.shock_wave_radius = 30.0;
            p.shock_wave_taper_off = 0.5;
        }
        let pos0 = objects.get(&tgt).unwrap().get_position();
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        let victim = objects.get(&tgt).unwrap();
        assert!(
            victim.is_shock_stunned(),
            "C++ attemptDamage must stun / STUNNED_FLAILING"
        );
        assert!(
            victim.physics_accel.length() > 0.0,
            "shockwave must enter applyForce's acceleration accumulator"
        );
        assert_eq!(
            victim.movement.velocity,
            Vec3::ZERO,
            "shock admission itself must not mutate velocity"
        );
        assert!(
            (victim.get_position() - pos0).length() < 0.01,
            "detonation frame must not nudge position ({pos0:?} -> {:?})",
            victim.get_position()
        );
    }

    #[test]
    fn radius_damage_affects_skips_allies_by_default() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(60);
        let ally = ObjectId(61);
        let enemy = ObjectId(62);
        objects.insert(
            atk,
            make_obj(
                "USA_Ranger",
                atk,
                Team::USA,
                Vec3::ZERO,
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            ally,
            make_obj(
                "USA_Ranger",
                ally,
                Team::USA,
                Vec3::new(3.0, 0.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            enemy,
            make_obj(
                "GLARebel",
                enemy,
                Team::GLA,
                Vec3::new(4.0, 0.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        let ally0 = objects.get(&ally).unwrap().health.current;
        let enemy0 = objects.get(&enemy).unwrap().health.current;

        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 40.0,
            splash_radius: 20.0,
            projectile_speed: 0.0,
            ..Weapon::default()
        };
        let pid = combat.fire_projectile_ex(
            Vec3::ZERO,
            Vec3::new(4.0, 0.0, 0.0),
            &w,
            atk,
            Some(enemy),
            0.0,
            false,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            // Weapon.cpp:1080 creates the projectile on the firing player's
            // default team; the splash relationship reads that team.
            p.source_team = Team::USA;
            p.explosion_radius = 20.0;
            p.radius_damage_affects =
                generals_sim::weapon::WeaponAffectsMask::ENEMIES
                    | generals_sim::weapon::WeaponAffectsMask::NEUTRALS;
        }
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        let ally1 = objects.get(&ally).unwrap().health.current;
        let enemy1 = objects.get(&enemy).unwrap().health.current;
        assert_eq!(ally1, ally0, "ENEMIES|NEUTRALS INI must skip allies");
        assert!(enemy1 < enemy0 - 1.0, "enemies must take splash");
    }

    #[test]
    fn radius_damage_affects_cpp_default_hits_allies() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(70);
        let ally = ObjectId(71);
        objects.insert(
            atk,
            make_obj(
                "USA_Ranger",
                atk,
                Team::USA,
                Vec3::ZERO,
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            ally,
            make_obj(
                "USA_Ranger",
                ally,
                Team::USA,
                Vec3::new(3.0, 0.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        let ally0 = objects.get(&ally).unwrap().health.current;
        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 40.0,
            splash_radius: 20.0,
            projectile_speed: 0.0,
            ..Weapon::default()
        };
        let pid = combat.fire_projectile_ex(
            Vec3::ZERO,
            Vec3::new(3.0, 0.0, 0.0),
            &w,
            atk,
            Some(ally),
            0.0,
            false,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            p.explosion_radius = 20.0;
            p.radius_damage_affects = crate::game_logic::weapon_bootstrap::WEAPON_AFFECTS_DEFAULT;
            p.target_id = None; // splash neighbor, not primary victim
        }
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        let ally1 = objects.get(&ally).unwrap().health.current;
        assert!(
            ally1 < ally0 - 1.0,
            "C++ default ALLIES|ENEMIES|NEUTRALS must friendly-fire"
        );
    }

    #[test]
    fn radius_damage_affects_not_airborne_skips_significantly_above() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(72);
        let ground = ObjectId(73);
        let high = ObjectId(74);
        objects.insert(
            atk,
            make_obj(
                "USA_Ranger",
                atk,
                Team::USA,
                Vec3::ZERO,
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            ground,
            make_obj(
                "GLARebel",
                ground,
                Team::GLA,
                Vec3::new(5.0, 0.0, 0.0),
                &[KindOf::Vehicle, KindOf::Attackable],
                5.0,
            ),
        );
        let mut flyer = make_obj(
            "GLAQuad",
            high,
            Team::GLA,
            Vec3::new(5.0, 12.0, 0.0),
            &[KindOf::Vehicle, KindOf::Attackable],
            5.0,
        );
        flyer.ground_height = 0.0;
        flyer.selection_radius = 0.0;
        flyer.template_mut().geometry_info.authored = true;
        flyer.template_mut().geometry_info.major_radius = 0.0;
        flyer.template_mut().geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
        flyer.template_mut().geometry_info.height = 0.0;
        objects.insert(high, flyer);
        let ground0 = objects.get(&ground).unwrap().health.current;
        let high0 = objects.get(&high).unwrap().health.current;

        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 40.0,
            splash_radius: 20.0,
            projectile_speed: 0.0,
            ..Weapon::default()
        };
        let pid = combat.fire_projectile_ex(
            Vec3::ZERO,
            Vec3::new(5.0, 0.0, 0.0),
            &w,
            atk,
            Some(ground),
            0.0,
            false,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            p.explosion_radius = 20.0;
            p.radius_damage_affects =
                generals_sim::weapon::WeaponAffectsMask::ENEMIES
                    | generals_sim::weapon::WeaponAffectsMask::NEUTRALS
                    | generals_sim::weapon::WeaponAffectsMask::DOESNT_AFFECT_AIRBORNE;
            p.target_id = None;
        }
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        let ground1 = objects.get(&ground).unwrap().health.current;
        let high1 = objects.get(&high).unwrap().health.current;
        assert!(
            ground1 < ground0 - 1.0,
            "grounded enemy must take splash ({ground0}->{ground1})"
        );
        assert_eq!(
            high1, high0,
            "NOT_AIRBORNE must use isSignificantlyAboveTerrain, not KindOf::Aircraft"
        );
    }

    #[test]
    fn splash_uses_from_bounding_sphere_3d() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(80);
        let building = ObjectId(81);
        let mut bldg = make_obj(
            "ChinaWarFactory",
            building,
            Team::GLA,
            Vec3::new(15.0, 0.0, 0.0),
            &[KindOf::Structure, KindOf::Attackable],
            1.0,
        );
        bldg.template_mut().geometry_info.authored = true;
        bldg.template_mut().geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
        bldg.template_mut().geometry_info.major_radius = 8.0;
        objects.insert(building, bldg);

        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 50.0,
            splash_radius: 10.0,
            projectile_speed: 0.0,
            ..Weapon::default()
        };
        let pid = combat.fire_projectile_ex(
            Vec3::ZERO,
            Vec3::new(15.0, 0.0, 0.0),
            &w,
            atk,
            Some(building),
            0.0,
            false,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            p.explosion_radius = 10.0;
        }
        let hp0 = objects.get(&building).unwrap().health.current;
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        let hp1 = objects.get(&building).unwrap().health.current;
        assert!(
            hp1 <= hp0 - 49.0,
            "hull inside ring must take splash ({hp0}->{hp1})"
        );
    }

    #[test]
    fn splash_primary_victim_skips_radius_damage_affects() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(90);
        let ally = ObjectId(91);
        let bystander = ObjectId(92);
        objects.insert(
            atk,
            make_obj(
                "USA_Ranger",
                atk,
                Team::USA,
                Vec3::ZERO,
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            ally,
            make_obj(
                "USA_Ranger",
                ally,
                Team::USA,
                Vec3::new(3.0, 0.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            bystander,
            make_obj(
                "USA_MissileDefender",
                bystander,
                Team::USA,
                Vec3::new(4.0, 0.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        let ally0 = objects.get(&ally).unwrap().health.current;
        let by0 = objects.get(&bystander).unwrap().health.current;

        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 40.0,
            splash_radius: 20.0,
            projectile_speed: 0.0,
            ..Weapon::default()
        };
        let pid = combat.fire_projectile_ex(
            Vec3::ZERO,
            Vec3::new(3.0, 0.0, 0.0),
            &w,
            atk,
            Some(ally),
            0.0,
            false,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            // Weapon.cpp:1080 creates the projectile on the firing player's
            // default team; the splash relationship reads that team.
            p.source_team = Team::USA;
            p.explosion_radius = 20.0;
            p.radius_damage_affects =
                generals_sim::weapon::WeaponAffectsMask::ENEMIES
                    | generals_sim::weapon::WeaponAffectsMask::NEUTRALS;
        }
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        let ally1 = objects.get(&ally).unwrap().health.current;
        let by1 = objects.get(&bystander).unwrap().health.current;
        assert!(
            ally1 < ally0 - 1.0,
            "intended ally must take splash ({ally0}->{ally1})"
        );
        assert_eq!(by1, by0, "bystander ally must still be skipped");
    }

    #[test]
    fn moving_self_damage_uses_projectile_pose_and_clears_primary_victim() {
        let objects = crate::game_logic::HostObjectStore::new();
        let mut projectile = Projectile::new(
            ObjectId(190),
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(80.0, 0.0, 0.0),
            40.0,
            DamageType::Explosive,
            ObjectId(191),
            Some(ObjectId(192)),
        );
        let impact = Vec3::new(80.0, 0.0, 0.0);
        projectile.damage_at_self = true;
        let event = CombatSystem::splash_area_event(&projectile, objects.read(), impact, true);
        let area = AreaDamage::new(&event, objects.read()).unwrap();
        assert_eq!(area.position, projectile.position);
        assert_eq!(area.primary_victim, None);

        projectile.damage_at_self = false;
        let event = CombatSystem::splash_area_event(&projectile, objects.read(), impact, true);
        let ordinary = AreaDamage::new(&event, objects.read()).unwrap();
        assert_eq!(ordinary.position, impact);
        assert_eq!(ordinary.primary_victim, Some(ObjectId(192)));
    }

    #[test]
    fn moving_splash_applies_kills_self_to_projectile_and_spares_launcher() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(100);
        let enemy = ObjectId(101);
        objects.insert(
            atk,
            make_obj(
                "GLADemoTruck",
                atk,
                Team::GLA,
                Vec3::ZERO,
                &[KindOf::Vehicle, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            enemy,
            make_obj(
                "USA_Ranger",
                enemy,
                Team::USA,
                Vec3::new(3.0, 0.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 10.0,
            splash_radius: 20.0,
            projectile_speed: 0.0,
            ..Weapon::default()
        };
        let pid = combat.fire_projectile_ex(
            Vec3::ZERO,
            Vec3::new(3.0, 0.0, 0.0),
            &w,
            atk,
            Some(enemy),
            0.0,
            false,
        );
        // Weapon.cpp:1321 compares the victim to the detonating Object.
        // Install that source separately from its producer. The fixture's
        // normal health exceeds the weapon's authored splash damage.
        objects.insert(pid, make_obj(
            "DetonatingShell", pid, Team::GLA, Vec3::new(3.0, 0.0, 0.0),
            &[KindOf::Projectile], 5.0,
        ));
        let launcher_health = objects[&atk].health.current;
        let projectile = combat.projectile_mut(pid).unwrap();
        projectile.damage_type = DamageType::Unresistable;
        projectile.explosion_radius = 20.0;
        projectile.source_team = Team::GLA;
        projectile.radius_damage_affects =
            generals_sim::weapon::WeaponAffectsMask::ENEMIES
                | generals_sim::weapon::WeaponAffectsMask::NEUTRALS
                | generals_sim::weapon::WeaponAffectsMask::KILLS_SELF;
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        assert!(!objects[&pid].is_alive());
        assert_eq!(objects[&atk].health.current, launcher_health);
    }

    #[test]
    fn projectile_collides_mask_gates_structure_intercept() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let _combat_serial = combat_test_guard();

        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(70);
        let wall = ObjectId(71);
        let tgt = ObjectId(72);
        objects.insert(
            atk,
            make_obj(
                "Atk",
                atk,
                Team::USA,
                Vec3::new(0.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        objects.insert(
            wall,
            make_obj(
                "Wall",
                wall,
                Team::Neutral,
                Vec3::new(40.0, 0.0, 0.0),
                &[KindOf::Structure],
                20.0,
            ),
        );
        objects.insert(
            tgt,
            make_obj(
                "Tgt",
                tgt,
                Team::GLA,
                Vec3::new(80.0, 5.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        let wall0 = objects.get(&wall).unwrap().health.current;
        let tgt0 = objects.get(&tgt).unwrap().health.current;

        let mut combat = CombatSystem::new();
        let w = Weapon {
            damage: 50.0,
            projectile_speed: 500.0,
            ..Weapon::default()
        };
        // No structure collide residual (laser-like).
        let pid = combat.fire_projectile_ex(
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::new(80.0, 5.0, 0.0),
            &w,
            atk,
            Some(tgt),
            500.0,
            false,
        );
        if let Some(p) = combat.projectile_mut(pid) {
            p.projectile_collides = 0;
        }
        for _ in 0..60 {
            let _ = combat.update_projectiles(
                1.0 / 30.0,
                &mut objects,
                &mut health_events,
                &mut _ownership_output,
            );
            if combat.projectile_count() == 0 {
                break;
            }
        }
        let wall1 = objects.get(&wall).unwrap().health.current;
        let tgt1 = objects.get(&tgt).unwrap().health.current;
        assert_eq!(wall1, wall0, "mask=0 must not intercept structure");
        assert!(
            tgt1 < tgt0 - 1.0,
            "projectile must reach target when collides mask empty"
        );
    }

    #[test]
    fn scatter_radius_offsets_aim_and_clears_target() {
        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(80);
        let tgt = ObjectId(81);
        objects.insert(
            tgt,
            make_obj(
                "GLARebel",
                tgt,
                Team::GLA,
                Vec3::new(50.0, 0.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        queue_projectile(&mut combat, PendingProjectile {
            shooter_id: atk,
            shooter_pos: Vec3::ZERO,
            self_damage_position: None,
            selected_weapon_is_laser: false,
            stream_binding: None,
            source_context: None,
            target_id: Some(tgt),
            target_pos: Some(Vec3::new(50.0, 0.0, 0.0)),
            damage: 10.0,
            speed: 200.0,
            speed_unit: ProjectileSpeedUnit::DistancePerSecond,
            splash_radius: 0.0,
            is_homing: false,
            damage_type: DamageType::Bullet,
            death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            projectile_object_name: "GenericTankShell".into(),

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
            scatter_radius: 10.0,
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
        });
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        let snaps: Vec<_> = combat.projectiles_snapshot();
        assert_eq!(snaps.len(), 1);
        // Target cleared when scatter applied.
        assert!(snaps[0].target_id.is_none());
        // Aim point moved off exact target.
        let aim = snaps[0].target_position;
        let d = (aim - Vec3::new(50.0, 0.0, 0.0)).length();
        assert!(d > 0.01 && d <= 10.0 + 1e-2, "scatter offset length {d}");
    }

    #[test]
    fn scale_weapon_speed_slows_close_shots() {
        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let atk = ObjectId(90);
        let tgt = ObjectId(91);
        // Place target at firebase min range (50).
        objects.insert(
            tgt,
            make_obj(
                "GLATunnelNetwork",
                tgt,
                Team::GLA,
                Vec3::new(50.0, 0.0, 0.0),
                &[KindOf::Structure, KindOf::Attackable],
                20.0,
            ),
        );
        queue_projectile(&mut combat, PendingProjectile {
            shooter_id: atk,
            shooter_pos: Vec3::ZERO,
            self_damage_position: None,
            selected_weapon_is_laser: false,
            stream_binding: None,
            source_context: None,
            target_id: Some(tgt),
            target_pos: Some(Vec3::new(50.0, 0.0, 0.0)),
            damage: 50.0,
            speed: 300.0,
            speed_unit: ProjectileSpeedUnit::DistancePerSecond,
            splash_radius: 10.0,
            is_homing: false,
            damage_type: DamageType::Explosive,
            death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            projectile_object_name: "GenericTankShell".into(),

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
            min_weapon_speed: 75.0,
            scale_weapon_speed: true,
            attack_range: 375.0,
            min_attack_range: 50.0,
            historic_weapon_key: String::new(),
            damage_status_type: None,
            historic_bonus_time_frames: 0,
            historic_bonus_count: 0,
            historic_bonus_radius: 0.0,
            historic_bonus_weapon: String::new(),
            die_on_detonate: false,
        });
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        let snaps: Vec<_> = combat.projectiles_snapshot();
        assert_eq!(snaps.len(), 1);
        assert!(
            (snaps[0].speed - 76.71756).abs() < 1e-3,
            "close lob speed {}, want rationalized-min ~76.71756",
            snaps[0].speed
        );

        // Far shot at max range → full speed.
        let mut combat2 = CombatSystem::new();
        queue_projectile(&mut combat2, PendingProjectile {
            shooter_id: atk,
            shooter_pos: Vec3::ZERO,
            self_damage_position: None,
            selected_weapon_is_laser: false,
            stream_binding: None,
            source_context: None,
            target_id: None,
            target_pos: Some(Vec3::new(375.0, 0.0, 0.0)),
            damage: 50.0,
            speed: 300.0,
            speed_unit: ProjectileSpeedUnit::DistancePerSecond,
            splash_radius: 10.0,
            is_homing: false,
            damage_type: DamageType::Explosive,
            death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            projectile_object_name: "GenericTankShell".into(),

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
            min_weapon_speed: 75.0,
            scale_weapon_speed: true,
            attack_range: 375.0,
            min_attack_range: 50.0,
            historic_weapon_key: String::new(),
            damage_status_type: None,
            historic_bonus_time_frames: 0,
            historic_bonus_count: 0,
            historic_bonus_radius: 0.0,
            historic_bonus_weapon: String::new(),
            die_on_detonate: false,
        });
        drain_pending_projectiles(
            &mut combat2,
            objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        let snaps2: Vec<_> = combat2.projectiles_snapshot();
        assert_eq!(snaps2.len(), 1);
        assert!(
            (snaps2[0].speed - 300.0).abs() < 1e-2,
            "far lob speed {}, want ~300",
            snaps2[0].speed
        );
    }

    #[test]
    fn scaled_shell_speed_uses_selected_launch_position() {
        let _combat_serial = combat_test_guard();
        let common = std::sync::Arc::new(game_engine::common::common_services::CommonServices::new());
        game_engine::common::common_services::with_common_services(&common, || {
            let source = crate::game_logic::game_logic::accepted_projectile_owner_tests
                ::patriot_retail_battery_tests::base_ini("Object/WeaponObjects.ini");
            let mut lines = source.lines().skip_while(|line| !line.trim().eq_ignore_ascii_case("Object GenericTankShell"));
            let mut definition = String::new();
            for line in &mut lines {
                definition.push_str(line);
                definition.push('\n');
                if line.trim_end().eq_ignore_ascii_case("End") {
                    break;
                }
            }
            let mut parser = crate::assets::IniParser::new();
            parser.parse_ini_content(&definition, "retail-WeaponObjects.ini").unwrap();
            let shell = parser.get_definition("GenericTankShell").expect("retail shell");
            let mut definitions = crate::game_logic::projectile_definitions::ProjectileDefinitions::default();
            let gravity = crate::game_logic::physics_rules::default_host_physics_rules().gravity;
            assert!(definitions.admit_definition("GenericTankShell", shell, gravity).unwrap());
            assert!(matches!(
                &definitions.get("GenericTankShell").unwrap().flight,
                crate::game_logic::weapon_bootstrap::HostProjectileFlight::Dumb(_)
            ));

            let mut combat = CombatSystem::new();
            let mut objects = crate::game_logic::HostObjectStore::new();
            let target = ObjectId(91);
            let mut template = ThingTemplate::new("ShellTarget");
            template.geometry_info = crate::game_logic::HostGeometryInfo {
                geom_type: crate::game_logic::HostGeometryType::Box,
                height: 20.0,
                ..Default::default()
            };
            let mut victim = Object::new(template, target, Team::GLA);
            victim.set_position(Vec3::new(275.0, 0.0, 0.0));
            objects.insert(target, victim);
            let mut shot = lifecycle_test_pending_projectile(
                "GenericTankShell", Some(target), Vec3::new(275.0, 0.0, 0.0),
            );
            shot.speed = 300.0;
            shot.min_weapon_speed = 75.0;
            shot.scale_weapon_speed = true;
            shot.attack_range = 375.0;
            shot.min_attack_range = 50.0;
            shot.source_context.as_mut().unwrap().launch_transform =
                Some(glam::Mat4::from_translation(Vec3::new(225.0, 0.0, 0.0)));
            queue_projectile(&mut combat, shot);
            drain_pending_projectiles(&mut combat, objects.read(), 0, &definitions);
            let shots = combat.projectiles_snapshot();
            assert_eq!(shots.len(), 1);
            let shot = shots[0];
            assert_eq!(shot.position, Vec3::new(225.0, 0.0, 0.0));
            assert!((shot.speed - 76.71756).abs() < 0.001);
            assert!(matches!(&shot.flight, Some(crate::game_logic::weapon_bootstrap::HostProjectileFlight::Dumb(_))));
            assert_eq!(shot.flight_runtime.path_start, Vec3::new(225.0, 0.0, 0.0));
            assert_eq!(shot.flight_runtime.path_end, Vec3::new(275.0, 10.0, 0.0));
            assert!(!shot.flight_runtime.path.is_empty(), "retail shell binds its Bezier flight");
        });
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

    #[test]
    fn parsed_weapon_speed_controls_linear_dumb_projectile_samples() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();

        let parsed = parse_test_weapon_speed();
        let expected_speed_per_frame = cpp_weapon_speed_per_frame_for_test(300.0);
        let expected_speed_per_second = expected_speed_per_frame * 30.0_f32;
        assert_eq!(
            parsed.projectile_speed, expected_speed_per_frame,
            "300 units/sec parses through C++'s rounded 1/30f conversion"
        );

        let destination = Vec3::new(1_000.0, 0.0, 0.0);
        let mut pending = lifecycle_test_pending_projectile(
            parsed.effects.projectile_object.as_str(),
            None,
            destination,
        );
        pending.speed = parsed.projectile_speed;
        pending.speed_unit = ProjectileSpeedUnit::DistancePerLogicFrame;
        queue_projectile(&mut combat, pending);

        let mut objects = crate::game_logic::HostObjectStore::new();
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        let projectile = combat
            .projectiles_snapshot()
            .into_iter()
            .next()
            .expect("parsed finite-speed shot materializes");
        assert_eq!(
            projectile.speed, expected_speed_per_second,
            "frame speed is converted back to runtime units/second"
        );

        // DumbProjectileBehavior.cpp:428 and BezFwdIterator.cpp:29–49:
        // ceil(length / speed) total samples, starting at the muzzle and
        // including the endpoint. This fixture authors a straight curve.
        let segments = (destination.x / expected_speed_per_frame).ceil() as usize;
        assert_eq!(projectile.flight_runtime.path_segments, segments);
        for expected_x in [0.0, destination.x / (segments - 1) as f32] {
            let _ = combat.update_projectiles(
                1.0 / 30.0,
                &mut objects,
                &mut health_events,
                &mut _ownership_output,
            );
            let projectile = combat
                .projectiles_snapshot()
                .pop()
                .expect("projectile remains in flight");
            assert!((projectile.position.x - expected_x).abs() < 1e-4);
        }
    }

    #[test]
    fn parsed_weapon_speed_uses_frame_units_for_authored_dumb_path() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();

        crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();
        let parsed = parse_test_weapon_speed();
        let expected_speed_per_frame = cpp_weapon_speed_per_frame_for_test(300.0);
        let expected_speed_per_second = expected_speed_per_frame * 30.0_f32;
        let start = Vec3::ZERO;
        let destination = Vec3::new(1_000.0, 0.0, 0.0);
        let projectile_name = "RangerFlashBangGrenade";
        let crate::game_logic::weapon_bootstrap::HostProjectileFlight::Dumb(authored) =
            crate::game_logic::weapon_bootstrap::host_projectile_flight_for_object_name(
                &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
                projectile_name,
            )
            .expect("retail grenade authors DumbProjectileBehavior")
        else {
            panic!("retail grenade must use DumbProjectileBehavior");
        };
        // C++ DumbProjectileBehavior.cpp:428 uses ceil(curve length /
        // m_flightPathSpeed), where Weapon.h:486 defines that speed in
        // distance per logic frame. Construct the curve directly here instead
        // of calling the Rust path builder under test.
        let to_cpp =
            |position: Vec3| glam::Vec3::new(position.x, position.z, position.y);
        let highest = 0.0; // Flat logical terrain admitted by the fixture below.
        let curve = gamelogic::weapon::bezier::BezierSegment::create_projectile_arc(
            to_cpp(start),
            to_cpp(destination),
            authored.first_height,
            authored.second_height,
            authored.first_percent_indent,
            authored.second_percent_indent,
            highest,
        );
        let expected_segments =
            (curve.get_approximate_length() / expected_speed_per_frame).ceil() as usize;

        let mut pending = lifecycle_test_pending_projectile(projectile_name, None, destination);
        pending.shooter_pos = start;
        pending.speed = parsed.projectile_speed;
        pending.speed_unit = ProjectileSpeedUnit::DistancePerLogicFrame;
        queue_projectile(&mut combat, pending);

        let mut objects = crate::game_logic::HostObjectStore::new();
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        let projectile = combat
            .projectiles_snapshot()
            .into_iter()
            .next()
            .expect("DumbProjectile materializes");
        assert_eq!(projectile.speed, expected_speed_per_second);
        assert_eq!(
            projectile.flight_runtime.path_speed_per_frame,
            expected_speed_per_second / 30.0_f32,
            "the flight runtime converts its units/sec speed back to frame units",
        );
        assert_eq!(projectile.flight_runtime.path_segments, expected_segments);
        assert_eq!(projectile.flight_runtime.path.len(), expected_segments);
        let first_path_position = projectile.flight_runtime.path[0];

        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        let stepped = combat
            .projectiles_snapshot()
            .into_iter()
            .next()
            .expect("authored projectile remains in flight");
        assert_eq!(stepped.flight_runtime.step, 1);
        assert_eq!(stepped.position, first_path_position);
    }

    #[test]
    fn parsed_minimum_weapon_speed_scales_in_logic_frames_before_materialization() {
        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();

        let mut parsed = parse_test_weapon_speed();
        parsed.min_weapon_speed = 2.5;
        parsed.scale_weapon_speed = true;
        parsed.range = 375.0;
        parsed.min_range = 50.0;

        // Weapon.cpp:454 subtracts a quarter of the 10-unit pathfind cell
        // before DumbProjectileBehavior.cpp:351 uses the minimum range.
        let destination = Vec3::new(47.5, 0.0, 0.0);
        let mut pending = lifecycle_test_pending_projectile(
            parsed.effects.projectile_object.as_str(),
            None,
            destination,
        );
        pending.speed = parsed.projectile_speed;
        pending.speed_unit = ProjectileSpeedUnit::DistancePerLogicFrame;
        pending.min_weapon_speed = parsed.min_weapon_speed;
        pending.scale_weapon_speed = parsed.scale_weapon_speed;
        pending.attack_range = parsed.range;
        pending.min_attack_range = parsed.min_range;
        queue_projectile(&mut combat, pending);

        let objects = crate::game_logic::HostObjectStore::new();
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        let projectile = combat
            .projectiles_snapshot()
            .into_iter()
            .next()
            .expect("scaled finite-speed shot materializes");
        assert_eq!(projectile.speed, 75.0, "minimum speed is 2.5 units/frame");
    }

    #[test]
    fn missile_coordinate_shot_uses_half_lock_distance_after_arena_restore() {
        use crate::game_logic::weapon_bootstrap::HostMissilePhase;

        let _combat_serial = combat_test_guard();
        let mut combat = CombatSystem::new();
        let pending = lifecycle_test_pending_projectile(
            "PatriotMissile",
            None,
            Vec3::new(50.0, 0.0, 0.0),
        );
        queue_projectile(&mut combat, pending);
        let objects = crate::game_logic::HostObjectStore::new();
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        let id = combat.projectiles_snapshot()[0].id;
        let p = combat.projectile_mut(id).unwrap();
        assert!(!p.is_homing, "a coordinate shot has no tracked object");
        assert_eq!(p.update(1.0 / 30.0, true), ProjectileStep::Alive);

        let bytes = generals_save::codec::encode(&combat.live_projectile_arena_snapshot()).unwrap();
        let arena: LiveProjectileArenaSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
        let mut restored = CombatSystem::new();
        restored.restore_live_projectile_arena(arena.validate().unwrap());
        for owner in [&mut combat, &mut restored] {
            let p = owner.projectile_mut(id).unwrap();
            assert_eq!(p.update(1.0 / 30.0, true), ProjectileStep::Alive);
            assert_eq!(
                p.flight_runtime.missile_phase,
                HostMissilePhase::Attack,
                "50 units is outside the 37.5-unit coordinate lock radius"
            );
        }
    }

    #[test]
    fn missile_object_shot_keeps_full_tracking_lock_distance() {
        use crate::game_logic::weapon_bootstrap::HostMissilePhase;

        let _combat_serial = combat_test_guard();
        let target = ObjectId(42);
        let position = Vec3::new(50.0, 0.0, 0.0);
        let mut objects = crate::game_logic::HostObjectStore::new();
        objects.insert(target, make_obj("Target", target, Team::USA, position, &[], 1.0));
        let mut combat = CombatSystem::new();
        queue_projectile(
            &mut combat,
            lifecycle_test_pending_projectile("PatriotMissile", Some(target), position),
        );
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        let id = combat.projectiles_snapshot()[0].id;
        let p = combat.projectile_mut(id).unwrap();
        assert!(p.is_homing);
        assert_eq!(p.update(1.0 / 30.0, true), ProjectileStep::Alive);
        assert_eq!(p.update(1.0 / 30.0, true), ProjectileStep::Alive);
        assert_eq!(p.flight_runtime.missile_phase, HostMissilePhase::Kill);
    }

    #[test]
    fn materialized_missile_weapon_speed_is_normalized() {
        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();

        crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();
        let parsed = parse_test_weapon_speed();
        let expected_speed_per_frame = cpp_weapon_speed_per_frame_for_test(300.0);
        let expected_speed_per_second = expected_speed_per_frame * 30.0_f32;
        assert_eq!(parsed.projectile_speed, expected_speed_per_frame);
        let destination = Vec3::new(8.0, 0.0, 0.0);
        let mut pending = lifecycle_test_pending_projectile("PatriotMissile", None, destination);
        pending.speed = parsed.projectile_speed;
        pending.speed_unit = ProjectileSpeedUnit::DistancePerLogicFrame;
        queue_projectile(&mut combat, pending);

        let objects = crate::game_logic::HostObjectStore::new();
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            0,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        let projectile_id = combat
            .projectiles_snapshot()
            .into_iter()
            .next()
            .expect("missile materializes")
            .id;
        let projectile = combat.projectile_mut(projectile_id).unwrap();
        assert_eq!(projectile.speed, expected_speed_per_second);
    }

    #[test]
    fn projectileless_finite_speed_queues_leftover_delayed_damage() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();

        let _ = crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();
        let parsed = parse_test_weapon_speed();
        const NAME: &str = "Hq0c9b4CombatRifleDelayed";
        let _ = gamelogic::weapon::with_weapon_store_mut(|store| {
            let mut template = generals_sim::weapon::WeaponDefinition::new(NAME.to_string());
            template.weapon_speed = parsed.projectile_speed;
            template.projectile_name.clear();
            template.primary_damage = 40.0;
            store.add_weapon_template(template);
        });
        let leftover_before = leftover_delayed_damage_count_for_test();

        let mut objects = crate::game_logic::HostObjectStore::new();
        objects.insert(
            ObjectId(502),
            make_obj(
                "GLARebel",
                ObjectId(502),
                Team::GLA,
                Vec3::new(100.0, 0.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        let hp0 = objects.get(&ObjectId(502)).unwrap().health.current;
        let mut pending =
            projectileless_pending(parsed.projectile_speed, Vec3::new(100.0, 0.0, 0.0), NAME);
        pending.detonation_fx_name = "FX_ProjectileOnly".into();
        pending.detonation_ocl_name = "OCL_ProjectileOnly".into();
        queue_projectile(&mut combat, pending);
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            20,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        assert_eq!(
            combat.projectile_count(),
            0,
            "projectileless fire must not spawn a dummy CombatSystem projectile"
        );
        assert_eq!(
            leftover_delayed_damage_count_for_test(),
            leftover_before,
            "receiving Main delayed damage must not append a second Core delivery"
        );
        assert_eq!(live_projectileless_delayed_count_for_test(&combat), 1);

        // The parsed 300 * (1/30f) is one float beyond 10.0. With the
        // original REAL_TO_INT_CEIL bias, 100 / that speed still gives 10 frames.
        apply_ready_projectileless_delayed_damage(
            &mut combat,
            &mut objects,
            29,
            None,
            &mut health_events,
            &mut _ownership_output,
        );
        let hp_mid = objects.get(&ObjectId(502)).unwrap().health.current;
        assert_eq!(hp_mid, hp0, "damage waits travel frames");

        apply_ready_projectileless_delayed_damage(
            &mut combat,
            &mut objects,
            30,
            None,
            &mut health_events,
            &mut _ownership_output,
        );
        let hp1 = objects.get(&ObjectId(502)).unwrap().health.current;
        assert!(
            hp1 < hp0 - 1.0,
            "leftover delayed damage must apply on the live host ({hp0}->{hp1})"
        );
        assert_eq!(live_projectileless_delayed_count_for_test(&combat), 0);
        assert!(combat.take_impact_fx().is_empty(), "only projectiles run detonation effects");
    }

    #[test]
    fn projectileless_subframe_delay_applies_same_frame() {
        let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();

        let leftover_before = leftover_delayed_damage_count_for_test();

        let mut objects = crate::game_logic::HostObjectStore::new();
        objects.insert(
            ObjectId(502),
            make_obj(
                "GLARebel",
                ObjectId(502),
                Team::GLA,
                Vec3::new(5.0, 0.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        let hp0 = objects.get(&ObjectId(502)).unwrap().health.current;
        queue_projectile(
            &mut combat,
            projectileless_pending(10.0, Vec3::new(5.0, 0.0, 0.0), "Hq0c9b4CombatRifleNow"),
        );
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            7,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
        assert_eq!(combat.projectile_count(), 0);
        assert_eq!(
            leftover_delayed_damage_count_for_test(),
            leftover_before,
            "sub-frame travel must dealDamageInternal now, not setDelayedDamage"
        );
        apply_ready_projectileless_delayed_damage(
            &mut combat,
            &mut objects,
            7,
            None,
            &mut health_events,
            &mut _ownership_output,
        );
        let hp1 = objects.get(&ObjectId(502)).unwrap().health.current;
        assert!(hp1 < hp0 - 1.0, "sub-frame projectileless must apply now");
    }

    #[test]
    fn projectileless_delay_uses_unsigned_frame_wrap_not_saturating() {
        // Weapon.cpp:1060-1061 — UnsignedInt when = getFrame() + ceil(delay).
        // Saturating addition would pin near u32::MAX and never match C++ wrap.
        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();
        let frame = u32::MAX - 2;
        let delay_whole = 5u32;
        let when = frame.wrapping_add(delay_whole);
        assert_eq!(when, 2, "C++ UnsignedInt addition wraps");
        assert_ne!(
            frame.saturating_add(delay_whole),
            when,
            "saturating addition must not be used for projectileless delay"
        );
        queue_delayed_impact_for_test(
            &mut combat,
            when,
            lifecycle_test_pending_projectile("WrapDelayShot", None, Vec3::ZERO),
            Vec3::ZERO,
        );
        assert_eq!(live_projectileless_delayed_count_for_test(&combat), 1);
        // Weapon.cpp:1593-1594 — unsigned curFrame >= when is already true after
        // wrap, so the entry is ready before the clock returns to `when`.
        let ready_early = take_ready_projectileless_delayed_damage(&mut combat, u32::MAX - 1);
        assert_eq!(ready_early.len(), 1);
        assert_eq!(ready_early[0].frame(), 2);
    }

    #[test]
    fn delayed_damage_same_frame_callback_append_runs_before_update_returns() {
        // Weapon.cpp:1589-1604 — erase after dealDamageInternal and continue the
        // same list walk. Extract-all-then-apply would leave callback-appended
        // due entries until the next frame.
        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();
        queue_delayed_impact_for_test(
            &mut combat,
            10,
            lifecycle_test_pending_projectile("DelaySeedShot", None, Vec3::ZERO),
            Vec3::ZERO,
        );
        let mut applied = Vec::new();
        drain_ready_projectileless_delayed(&mut combat, 10, |combat, shot| {
            let name = shot.pending.projectile_object_name.clone();
            applied.push(name.clone());
            if name == "DelaySeedShot" {
                queue_delayed_impact_for_test(
                    combat,
                    10,
                    lifecycle_test_pending_projectile("DelayCallbackShot", None, Vec3::ZERO),
                    Vec3::ZERO,
                );
            }
        });
        assert_eq!(
            applied,
            vec!["DelaySeedShot".to_string(), "DelayCallbackShot".to_string()],
            "same-frame callback append must fire in this WeaponStore::update"
        );
        assert_eq!(live_projectileless_delayed_count_for_test(&combat), 0);
    }

    #[test]
    fn fire_at_projectileless_weapon_skips_dummy_projectile() {
        let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

        let mut combat = CombatSystem::new();
        let _combat_serial = combat_test_guard();

        let _ = crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();
        const NAME: &str = "Hq0c9b4CombatRifleFireAt";
        let leftover_before = leftover_delayed_damage_count_for_test();
        let _ = gamelogic::weapon::with_weapon_store_mut(|store| {
            let mut template = generals_sim::weapon::WeaponDefinition::new(NAME.to_string());
            template.weapon_speed = 10.0;
            template.projectile_name.clear();
            template.primary_damage = 15.0;
            store.add_weapon_template(template);
        });

        let mut tmpl = ThingTemplate::new("Hq0c9b4Shooter");
        tmpl.set_primary_weapon_name(NAME);
        tmpl.set_health(100.0);
        tmpl.add_kind_of(KindOf::Infantry);
        tmpl.add_kind_of(KindOf::Attackable);
        let mut atk = Object::new(tmpl, ObjectId(1), Team::USA);
        // C++ fireWeaponTemplate always fires at a live victim whose position
        // feeds the travel vector (Weapon.cpp:998-1003).  The Object-only
        // fire path resolves that stand-in from prev_victim_pos.
        atk.set_position(Vec3::ZERO);
        atk.set_prev_victim_pos(Some(Vec3::new(100.0, 0.0, 0.0)));
        atk.weapon = Some(Weapon {
            damage: 15.0,
            range: 200.0,
            projectile_speed: 10.0,
            last_fire_time: -10.0,
            ..Weapon::default()
        });
        assert!(atk.fire_at(
            ObjectId(2),
            1.0,
            3,
            &mut combat,
            &mut _attack_output,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
        ));
        let mut objects = crate::game_logic::HostObjectStore::new();
        objects.insert(
            ObjectId(2),
            make_obj(
                "GLARebel",
                ObjectId(2),
                Team::GLA,
                Vec3::new(100.0, 0.0, 0.0),
                &[KindOf::Infantry, KindOf::Attackable],
                5.0,
            ),
        );
        // The same name in a different world is a laser. Applying the queued
        // shot under that world must still honor the original finite travel.
        let peer = gamelogic::system::engine_stores::new_for_world();
        gamelogic::system::engine_stores::with_active_stores(&peer, || {
            crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();
            gamelogic::weapon::with_weapon_store_mut(|store| {
                let mut template = generals_sim::weapon::WeaponDefinition::new(NAME.to_string());
                template.laser_name = "PeerLaser".to_owned();
                store.add_weapon_template(template);
            })
            .unwrap();
            assert!(gamelogic::weapon::with_weapon_store(|store| {
                store.find_weapon_template_ci(NAME).is_some_and(|rule| rule.is_laser())
            }).unwrap());
            drain_pending_projectiles(
                &mut combat,
                objects.read(),
                3,
                &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
            );
        });

        assert_eq!(combat.projectile_count(), 0);
        assert_eq!(leftover_delayed_damage_count_for_test(), leftover_before);
        assert!(take_ready_projectileless_delayed_damage(&mut combat, 3).is_empty());
        assert_eq!(live_projectileless_delayed_count_for_test(&combat), 1);
    }

    #[test]
    fn unbound_weapon_uses_slot_damage_and_speed_without_peer_impact_rules() {
        let _combat_serial = combat_test_guard();
        let mut combat = CombatSystem::new();
        let mut output = crate::game_logic::host_attack_log::AttackEvents::default();
        let mut shooter = make_obj(
            "UnboundWeaponShooter",
            ObjectId(1),
            Team::USA,
            Vec3::ZERO,
            &[KindOf::Infantry, KindOf::Attackable],
            100.0,
        );
        shooter.set_prev_victim_pos(Some(Vec3::new(100.0, 0.0, 0.0)));

        // Set the name after constructing the object so it has no authored
        // WeaponSet entry. The peer's same-named rule belongs to its own world.
        const NAME: &str = "Lazr_UnboundShot";
        shooter.template_mut().set_primary_weapon_name(NAME);
        shooter.weapon = Some(Weapon {
            damage: 15.0,
            range: 200.0,
            projectile_speed: 10.0,
            last_fire_time: -10.0,
            ..Weapon::default()
        });
        assert_eq!(shooter.weapon_name_for_slot(0), Some(NAME));
        assert!(shooter.borrow_selected_native_weapon_rule(0).is_none());

        let peer = gamelogic::system::engine_stores::new_for_world();
        gamelogic::system::engine_stores::with_active_stores(&peer, || {
            crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();
            gamelogic::weapon::with_weapon_store_mut(|store| {
                let mut rule = generals_sim::weapon::WeaponDefinition::new(NAME.to_owned());
                rule.weapon_speed = 100.0;
                rule.projectile_name = "PeerProjectile".to_owned();
                rule.capable_of_following_waypoint = true;
                rule.primary_damage = 90.0;
                rule.secondary_damage = 80.0;
                rule.secondary_damage_radius = 70.0;
                rule.shock_wave_amount = 60.0;
                rule.damage_type = generals_sim::damage::DamageType::Flame;
                rule.death_type = generals_sim::damage::DeathType::Burned;
                rule.damage_dealt_at_self_position = true;
                rule.die_on_detonate = true;
                rule.scatter_targets.push(generals_sim::weapon::Coord2D { x: 3.0, y: 4.0 });
                rule.scatter_target_scalar = 30.0;
                rule.scatter_radius = 40.0;
                rule.historic_bonus_count = 3;
                rule.historic_bonus_time = 90;
                rule.historic_bonus_radius = 20.0;
                rule.historic_bonus_weapon_name = "PeerFirestorm".into();
                rule.leech_range_weapon = true;
                store.add_weapon_template(rule);
            }).unwrap();
            assert_eq!(shooter.find_waypoint_following_capable_weapon_slot(), None);
            assert!(shooter.fire_at(
                ObjectId(2),
                1.0,
                3,
                &mut combat,
                &mut output,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            ));
        });

        let pending = combat.take_pending_projectiles();
        assert_eq!(pending.len(), 1);
        assert!(!pending[0].selected_weapon_is_laser);
        assert!(pending[0].projectile_object_name.is_empty());
        assert_eq!(pending[0].speed, 10.0);
        assert_eq!(pending[0].damage, 15.0);
        assert_eq!(pending[0].damage_type, DamageType::Explosive);
        assert_eq!(pending[0].death_type, crate::game_logic::host_usa_pilot::HostDeathType::Normal);
        assert_eq!(pending[0].secondary_damage, 0.0);
        assert_eq!(pending[0].secondary_damage_radius, 0.0);
        assert_eq!(pending[0].shock_wave_amount, 0.0);
        assert!(pending[0].self_damage_position.is_none());
        assert!(!pending[0].die_on_detonate);
        assert!(pending[0].scatter_table_offset.is_none());
        assert_eq!(pending[0].scatter_radius, 0.0);
        assert_eq!(pending[0].historic_bonus_count, 0);
        assert!(pending[0].historic_bonus_weapon.is_empty());
        assert!(!shooter.leech_range_active_primary);
    }

    #[test]
    fn missile_ai_ignition_fx_plays_on_delay_zero_and_after_delay() {
        let _combat_serial = combat_test_guard();
        use crate::game_logic::weapon_bootstrap::{
            HostMissileFlight, HostMissilePhase, HostProjectileFlight,
        };

        let mut delay0 = Projectile::new(
            ObjectId(100_001),
            Vec3::ZERO,
            Vec3::new(100.0, 0.0, 0.0),
            10.0,
            DamageType::Explosive,
            ObjectId(1),
            None,
        );
        delay0.speed = 100.0;
        delay0.flight = Some(HostProjectileFlight::Missile(HostMissileFlight {
            ignition_delay_frames: 0,
            ignition_fx: "FX_MissileIgnition".into(),
            ..HostMissileFlight::default()
        }));
        delay0.bind_authored_flight(Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), 100.0, |_, _| None);
        assert!(
            !delay0.is_warhead_armed(),
            "C++ delay 0 still starts LAUNCH so IgnitionFX can play"
        );
        assert_eq!(
            delay0.flight_runtime.missile_phase,
            HostMissilePhase::Launch
        );
        let _ = delay0.update(1.0 / 30.0, true);
        assert!(delay0.is_warhead_armed());
        assert_eq!(
            delay0.flight_runtime.missile_phase,
            HostMissilePhase::Attack
        );

        let mut delayed = Projectile::new(
            ObjectId(100_002),
            Vec3::ZERO,
            Vec3::new(100.0, 0.0, 0.0),
            10.0,
            DamageType::Explosive,
            ObjectId(1),
            None,
        );
        delayed.speed = 100.0;
        delayed.flight = Some(HostProjectileFlight::Missile(HostMissileFlight {
            ignition_delay_frames: 2,
            ignition_fx: "FX_MissileIgnition".into(),
            ..HostMissileFlight::default()
        }));
        delayed.bind_authored_flight(Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), 100.0, |_, _| None);
        assert!(!delayed.is_warhead_armed());
        let _ = delayed.update(1.0 / 30.0, true);
        assert!(
            !delayed.is_warhead_armed(),
            "frame 1 must stay in LAUNCH when IgnitionDelay is 2"
        );
        let _ = delayed.update(1.0 / 30.0, true);
        assert!(delayed.is_warhead_armed());
        assert_eq!(
            delayed.flight_runtime.missile_phase,
            HostMissilePhase::Attack
        );
    }

    #[test]
    fn missile_ignition_precedes_target_loss_and_fuel_expiration() {
        use crate::game_logic::weapon_bootstrap::{
            HostMissileFlight, HostProjectileFlight, HostProjectileLifecycle,
        };

        let make_missile = |target, detonate_on_no_fuel| {
            let mut missile = Projectile::new(
                ObjectId(100_004), Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0),
                10.0, DamageType::Explosive, ObjectId(1), target,
            );
            missile.speed = 30.0;
            missile.velocity = Vec3::X * 30.0;
            missile.is_homing = target.is_some();
            missile.flight = Some(HostProjectileFlight::Missile(HostMissileFlight::default()));
            missile.set_projectile_lifecycle(Some(HostProjectileLifecycle::Missile {
                try_to_follow_target: true,
                fuel_lifetime_frames: 1,
                detonate_on_no_fuel,
                detonate_calls_kill: false,
                kill_self_delay_frames: 3,
            }));
            missile.bind_authored_flight(Vec3::ZERO, missile.target_position, 30.0, |_, _| None);
            missile
        };

        let mut lost = make_missile(Some(ObjectId(2)), false);
        assert_eq!(lost.update(1.0 / 30.0, false), ProjectileStep::Alive);
        assert!(lost.is_warhead_armed());
        assert_eq!(lost.update(1.0 / 30.0, false), ProjectileStep::Hold);

        let mut fuel = make_missile(None, true);
        assert_eq!(fuel.update(1.0 / 30.0, true), ProjectileStep::Alive);
        let pose = glam::Mat4::from_translation(fuel.position);
        assert_eq!(fuel.update(1.0 / 30.0, true), ProjectileStep::Detonate {
            retain_actor: true, pre_physics_pose: Some(pose),
        });

        let mut terminal = make_missile(None, false);
        assert_eq!(terminal.update(1.0 / 30.0, true), ProjectileStep::Alive);
        terminal.flight_runtime.missile_phase =
            crate::game_logic::weapon_bootstrap::HostMissilePhase::Kill;
        assert_eq!(terminal.update(1.0 / 30.0, true), ProjectileStep::Hold);
    }

    #[test]
    fn countermeasure_dispatch_respects_following_goal_and_tracks_real_flare_loss() {
        use generals_sim::combat::countermeasures::{
            CountermeasuresRegistry, report_missile_for_countermeasures,
            MISSILE_DECOY_DELAY_FRAMES,
        };
        use crate::game_logic::weapon_bootstrap::{
            HostMissileFlight, HostProjectileFlight, HostProjectileLifecycle,
        };
        let aircraft = ObjectId(3);
        let flare = ObjectId(4);
        let shot_id = ObjectId(100_006);
        let report_frame = 10;
        for follows in [false, true] {
            let mut objects = crate::game_logic::HostObjectStore::new();
            let mut victim = make_obj("Aircraft", aircraft, Team::USA,
                Vec3::new(1000.0, 10.0, 0.0), &[KindOf::Aircraft], 0.0);
            victim.applied_upgrades.insert("Upgrade_AmericaCountermeasures".into());
            objects.insert(aircraft, victim);
            let mut decoy = make_obj("CountermeasureFlare", flare, Team::USA,
                Vec3::new(1000.0, 10.0, 5.0), &[], 0.0);
            decoy.payload.countermeasure_flare = true;
            decoy.producer_id = Some(aircraft);
            objects.insert(flare, decoy);
            let mut registry = CountermeasuresRegistry::new();
            registry.record_flare_id(aircraft, flare);
            let mut combat = CombatSystem::new();
            combat.fire_projectile_ex_with_id(shot_id, Vec3::new(0.0, 10.0, 0.0),
                Vec3::new(1000.0, 10.0, 0.0), &Weapon::default(), ObjectId(1),
                Some(aircraft), 30.0, follows);
            let missile = combat.projectile_mut(shot_id).unwrap();
            missile.is_small_missile = true;
            missile.flight = Some(HostProjectileFlight::Missile(HostMissileFlight::default()));
            missile.set_projectile_lifecycle(Some(HostProjectileLifecycle::Missile {
                try_to_follow_target: follows, fuel_lifetime_frames: 0,
                detonate_on_no_fuel: false, detonate_calls_kill: false, kill_self_delay_frames: 3,
            }));
            missile.bind_authored_flight(missile.position, missile.target_position, 30.0, |_, _| None);
            // Production reporting now happens synchronously when the projectile
            // materializes. This update-only fixture models the already-launched
            // missile state that follows an admitted report.
            let random = game_engine::common::random_value::SessionRandom::default();
            random.script_raw([0]);
            assert!(report_missile_for_countermeasures(
                &mut registry, aircraft, shot_id, report_frame, true,
                &random,
            ));
            missile.frames_till_decoyed = report_frame + MISSILE_DECOY_DELAY_FRAMES;
            missile.cm_reported = true;
            let mut health = crate::game_logic::HostHealthEvents::default();
            let mut ownership = crate::game_logic::host_owner_log::OwnershipEvents::default();
            combat.update_projectiles_with_countermeasures(1.0 / 30.0, &mut objects,
                Some(&mut registry), report_frame, &mut health, &mut ownership);
            combat.update_projectiles_with_countermeasures(1.0 / 30.0, &mut objects,
                Some(&mut registry), report_frame + MISSILE_DECOY_DELAY_FRAMES, &mut health, &mut ownership);
            let missile = combat.projectile_mut(shot_id).unwrap();
            assert!(missile.no_damage);
            assert_eq!(missile.target_id, Some(if follows { flare } else { aircraft }));
            objects.remove(&flare);
            combat.update_projectiles_with_countermeasures(1.0 / 30.0, &mut objects,
                Some(&mut registry), report_frame + MISSILE_DECOY_DELAY_FRAMES + 1, &mut health, &mut ownership);
            assert_eq!(combat.projectile_mut(shot_id).unwrap().missile_kill_self_started_frame.is_some(), follows);
        }
    }

    #[test]
    fn missile_below_world_is_removed_before_ignition() {
        use crate::game_logic::weapon_bootstrap::{HostMissileFlight, HostProjectileFlight};
        let mut missile = Projectile::new(
            ObjectId(100_005), Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(100.0, 0.0, 0.0), 10.0, DamageType::Explosive,
            ObjectId(1), None,
        );
        missile.flight = Some(HostProjectileFlight::Missile(HostMissileFlight::default()));
        missile.bind_authored_flight(missile.position, missile.target_position, 30.0, |_, _| None);
        assert_eq!(missile.update(1.0 / 30.0, true), ProjectileStep::Remove);
        assert!(!missile.is_warhead_armed());
    }

    #[test]
    fn missile_ignition_and_lock_use_separate_update_states() {
        use crate::game_logic::weapon_bootstrap::{
            HostMissileFlight, HostMissilePhase, HostProjectileFlight,
        };
        let mut missile = Projectile::new(
            ObjectId(100_003), Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0),
            10.0, DamageType::Explosive, ObjectId(1), None,
        );
        missile.speed = 30.0;
        missile.velocity = Vec3::X * 30.0;
        missile.flight = Some(HostProjectileFlight::Missile(HostMissileFlight::default()));
        missile.bind_authored_flight(Vec3::ZERO, missile.target_position, 30.0, |_, _| None);

        missile.update(1.0 / 30.0, true);
        assert_eq!(missile.flight_runtime.missile_phase, HostMissilePhase::Attack);
        missile.update(1.0 / 30.0, true);
        assert_eq!(missile.flight_runtime.missile_phase, HostMissilePhase::Kill);
        assert_eq!(missile.position, Vec3::new(2.0, 0.0, 0.0));
    }
}

    #[test]
    fn directional_splash_cone_skips_behind_source() {
        use super::leftover_radius_damage_cone_allows;
        let source = Vec3::new(0.0, 0.0, 0.0);
        let facing = (1.0_f32, 0.0_f32); // +X
        let ahead = Vec3::new(10.0, 0.0, 0.0);
        let behind = Vec3::new(-10.0, 0.0, 0.0);
        let narrow = 0.1_f32;
        assert!(leftover_radius_damage_cone_allows(
            narrow,
            Some(source),
            Some(facing),
            ahead,
        ));
        assert!(!leftover_radius_damage_cone_allows(
            narrow,
            Some(source),
            Some(facing),
            behind,
        ));
        assert!(leftover_radius_damage_cone_allows(
            std::f32::consts::PI,
            Some(source),
            Some(facing),
            behind,
        ));
        assert!(
            !leftover_radius_damage_cone_allows(narrow, None, Some(facing), ahead),
            "missing source must skip when directional"
        );
    }

    #[test]
    fn splash_template_equivalence_is_case_insensitive_and_rejects_empty() {
        use crate::game_logic::weapon_bootstrap::splash_templates_equivalent;
        assert!(splash_templates_equivalent("AmericaTankCrusader", "americatankcrusader"));
        assert!(!splash_templates_equivalent("", "AmericaTankCrusader"));
        assert!(!splash_templates_equivalent("AmericaTankCrusader", ""));
        assert!(!splash_templates_equivalent(
            "AmericaTankCrusader",
            "AmericaInfantryRanger"
        ));
    }
