#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::system::xfer_load::XferLoad;
    use game_engine::common::system::xfer_save::XferSave;
    use std::io::Cursor;

    struct RegisteredObjectCleanup(ObjectID);

    /// A fixture-owned store holding the movement-class templates these
    /// tests name; no world catalog invents them.
    fn fixture_store() -> LocomotorStore {
        let store = LocomotorStore::new();
        store.register_template(LocomotorTemplate::new_infantry("Infantry".to_string()));
        store.register_template(LocomotorTemplate::new_wheeled("Wheeled".to_string()));
        store.register_template(LocomotorTemplate::new_hover("Hover".to_string()));
        store
    }

    #[test]
    fn other_motive_force_caps_acceleration_and_default_braking_to_speed_delta() {
        let mut template = LocomotorTemplate::new("SpeedDelta".into());
        template.max_speed = 3.0;
        template.acceleration = 0.1;
        let mut loco = Locomotor::new(Arc::new(template));
        for (actual_speed, expected) in [(2.95, 0.05), (3.1, -0.1), (3.0, 0.0)] {
            let (_, _, acceleration) = loco.move_towards_position_other_physics(
                Coord3D::ZERO,
                0.0,
                Coord3D::new(180.0, 0.0, 0.0),
                180.0,
                3.0,
                actual_speed,
                BodyDamageType::Pristine,
                0.0,
            );
            assert!(
                (acceleration - expected).abs() < 0.00001,
                "C++ caps force to the remaining speed delta: {actual_speed}, {acceleration}"
            );
        }
    }

    #[test]
    fn treads_motive_force_caps_acceleration_and_default_braking_to_speed_delta() {
        let mut template = LocomotorTemplate::new("TreadsSpeedDelta".into());
        template.appearance = LocomotorAppearance::Treads;
        template.max_speed = 3.0;
        template.acceleration = 0.4;
        let mut loco = Locomotor::new(Arc::new(template));
        for (actual_speed, expected) in [(0.0, 0.4), (2.9, 0.1), (3.1, -0.1), (3.0, 0.0)] {
            let (_, _, acceleration) = loco.move_towards_position_treads_physics(
                Coord3D::ZERO,
                0.0,
                Coord3D::new(180.0, 0.0, 0.0),
                180.0,
                3.0,
                actual_speed,
                BodyDamageType::Pristine,
                0.0,
            );
            assert!(
                (acceleration - expected).abs() < 0.00001,
                "treaded unit at {actual_speed}: expected {expected}, got {acceleration}"
            );
        }
    }

    impl Drop for RegisteredObjectCleanup {
        fn drop(&mut self) {
            OBJECT_REGISTRY.unregister_object(self.0);
        }
    }

    #[test]
    fn test_locomotor_creation() {
        let template = Arc::new(LocomotorTemplate::new_infantry("TestInfantry".to_string()));
        let loco = Locomotor::new(template);

        assert_eq!(loco.get_appearance(), LocomotorAppearance::LegsTwo);
        assert!(loco.get_legal_surfaces() & SURFACE_GROUND != 0);
    }
    #[test]
    fn pivot_rotation_uses_object_bounding_circle_radius() {
        let mut template = LocomotorTemplate::new("PivotRadius".into());
        template.turn_pivot_offset = 1.0;
        let mut loco = Locomotor::new(Arc::new(template));

        let rotated = loco.rotate_obj_around_loco_pivot(
            Coord3D::ZERO,
            0.0,
            Coord3D::new(0.0, 10.0, 0.0),
            100.0,
            10.0,
        );

        assert!(
            (rotated - std::f32::consts::FRAC_PI_4 * 3.0).abs() < 0.00001,
            "pivot at the object's 10-unit bounding radius must measure the goal from (10, 0), got {rotated}"
        );
    }


    #[test]
    fn test_damage_affects_speed() {
        let template = Arc::new(LocomotorTemplate::new_wheeled("TestVehicle".to_string()));
        let loco = Locomotor::new(template);

        let pristine_speed = loco.get_max_speed_for_condition(BodyDamageType::Pristine);
        let damaged_speed = loco.get_max_speed_for_condition(BodyDamageType::Damaged);
        let really_damaged = loco.get_max_speed_for_condition(BodyDamageType::ReallyDamaged);

        // C++ IS_CONDITION_BETTER(Damaged, ReallyDamaged) → undamaged stats.
        assert_eq!(damaged_speed, pristine_speed);
        assert!(really_damaged < pristine_speed);
    }

    #[test]
    fn test_terrain_speed_multipliers() {
        let table = TerrainSpeedTable::new();
        // C++ Locomotor.cpp has no appearance×terrain speed table.
        assert_eq!(
            table.get_multiplier(LocomotorAppearance::WheelsFour, 5),
            1.0
        );
        assert_eq!(table.get_multiplier(LocomotorAppearance::Wings, 2), 1.0);
        assert_eq!(table.get_multiplier(LocomotorAppearance::Treads, 5), 1.0);
    }

    #[test]
    fn test_movement_capabilities_conversion_basic() {
        let hover_template = Arc::new(LocomotorTemplate::new_hover("TestHover".to_string()));
        let hover = Locomotor::new(hover_template);

        let caps = hover.to_movement_capabilities();
        assert!(caps.amphibious);
        assert_eq!(caps.layer, PathfindLayerEnum::Ground);
    }

    #[test]
    fn test_requester_capabilities_include_crusher_level() {
        let template = Arc::new(LocomotorTemplate::new_tracked("CrusherLoco".to_string()));
        let loco = Locomotor::new(template);
        let mut thing_template =
            crate::common::DefaultThingTemplate::new("CrusherUnit".to_string());
        thing_template.set_crusher_level(2);
        assert_eq!(
            crate::common::ThingTemplate::get_crusher_level(&thing_template),
            2
        );
        let object = crate::object::Object::new_with_id(
            Arc::new(thing_template),
            77,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )
        .expect("crusher object");
        let _object_cleanup = RegisteredObjectCleanup(77);
        assert_eq!(object.read().expect("object lock").get_crusher_level(), 2);
        assert_eq!(
            OBJECT_REGISTRY
                .get_object(77)
                .expect("registered object")
                .read()
                .expect("registered object lock")
                .get_crusher_level(),
            2
        );

        let caps = Locomotor::apply_requester_capabilities(loco.to_movement_capabilities(), 77);

        assert!(caps.crusher);
        drop(object);
    }

    #[test]
    fn test_locomotor_store() {
        let template = fixture_store().get_template("Infantry");
        assert!(template.is_some());

        let loco = fixture_store().create_locomotor("Infantry");
        assert!(loco.is_some());
    }

    #[test]
    fn locomotor_xfer_roundtrips_maintain_pos() {
        let mut saved = fixture_store().create_locomotor("Hover").unwrap();
        saved.maintain_pos = Coord3D::new(12.0, 34.0, 5.0);

        let mut bytes = Vec::new();
        {
            let mut xfer = XferSave::new(Cursor::new(&mut bytes), 1);
            saved.loco_xfer(&mut xfer).unwrap();
        }

        let mut loaded = fixture_store().create_locomotor("Hover").unwrap();
        {
            let mut xfer = XferLoad::new(Cursor::new(bytes), 1);
            loaded.loco_xfer(&mut xfer).unwrap();
        }

        assert_eq!(loaded.maintain_pos, Coord3D::new(12.0, 34.0, 5.0));
    }

    #[test]
    fn locomotor_set_xfer_roundtrips_current_locomotor_pointer() {
        let store = std::sync::Arc::new(fixture_store());
        let infantry = store.create_locomotor("Infantry").unwrap();
        let wheeled = store.create_locomotor("Wheeled").unwrap();
        let mut saved = LocomotorSet::new();
        saved.add_locomotor("Infantry".to_string(), infantry);
        saved.add_locomotor("Wheeled".to_string(), wheeled);
        assert!(saved.set_active("Wheeled"));
        let mut saved_current = Some("Wheeled".to_string());

        let mut bytes = Vec::new();
        {
            let mut xfer = XferSave::new(Cursor::new(&mut bytes), 1);
            saved
                .xfer_self_and_cur_loco_ptr(&mut xfer, &mut saved_current, Some(&store))
                .unwrap();
        }

        let mut loaded = LocomotorSet::new();
        let mut loaded_current = None;
        {
            let mut xfer = XferLoad::new(Cursor::new(bytes), 1);
            loaded
                .xfer_self_and_cur_loco_ptr(&mut xfer, &mut loaded_current, Some(&store))
                .unwrap();
        }

        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded_current.as_deref(), Some("Wheeled"));
        assert_eq!(loaded.active_name(), Some("Wheeled"));
        assert!(loaded.get_locomotor("Infantry").is_some());
        assert_eq!(
            loaded.get_locomotor("Wheeled").unwrap().get_template_name(),
            "Wheeled"
        );
    }

    #[test]
    fn test_active_path_creation() {
        let waypoints = vec![
            Coord3D::new(0.0, 0.0, 0.0),
            Coord3D::new(10.0, 0.0, 0.0),
            Coord3D::new(10.0, 10.0, 0.0),
        ];

        let path = ActivePath::new(waypoints.clone(), 0);
        assert_eq!(path.waypoint_count(), 3);
        assert_eq!(path.current_waypoint, 0);
        assert!((path.total_distance - 20.0).abs() < 0.1);
    }

    #[test]
    fn test_active_path_navigation() {
        let waypoints = vec![
            Coord3D::new(0.0, 0.0, 0.0),
            Coord3D::new(10.0, 0.0, 0.0),
            Coord3D::new(10.0, 10.0, 0.0),
        ];

        let mut path = ActivePath::new(waypoints, 0);

        // First waypoint
        assert_eq!(path.current_target().unwrap(), Coord3D::new(0.0, 0.0, 0.0));

        // Advance to next
        assert!(path.advance_waypoint());
        assert_eq!(path.current_target().unwrap(), Coord3D::new(10.0, 0.0, 0.0));

        // Advance to last
        assert!(path.advance_waypoint());
        assert_eq!(
            path.current_target().unwrap(),
            Coord3D::new(10.0, 10.0, 0.0)
        );

        // No more waypoints
        assert!(!path.advance_waypoint());
        assert!(path.is_complete());
    }

    #[test]
    fn test_path_following_update() {
        let template = Arc::new(LocomotorTemplate::new_infantry("TestInfantry".to_string()));
        let mut loco = Locomotor::new(template);

        // Set up a simple path
        let waypoints = vec![
            Coord3D::new(0.0, 0.0, 0.0),
            Coord3D::new(10.0, 0.0, 0.0),
            Coord3D::new(20.0, 0.0, 0.0),
        ];
        let path = crate::ai::pathfinding_system::Path {
            waypoints: waypoints
                .iter()
                .enumerate()
                .map(|(i, pos)| crate::ai::pathfinding_system::PathWaypoint {
                    position: *pos,
                    layer: crate::ai::pathfinding_system::PathfindLayerEnum::Ground,
                    distance: (i * 10) as f32,
                })
                .collect(),
            total_cost: 20.0,
            complete: true,
            optimized: false,
            created_frame: 0,
        };

        loco.set_path(path, 0);
        assert!(loco.active_path.is_some());

        // Simulate update
        let current_pos = Coord3D::new(0.0, 0.0, 0.0);
        let result = loco.update_path_following(
            current_pos,
            0.0,
            0.0,
            BodyDamageType::Pristine,
            0.0,
            0,
            0.033,
        );

        assert!(result.is_some());
    }

    #[test]
    fn test_movement_capabilities_conversion() {
        // Test ground unit
        let ground_template = Arc::new(LocomotorTemplate::new_infantry("Infantry".to_string()));
        let ground_loco = Locomotor::new(ground_template);
        let ground_caps = ground_loco.to_movement_capabilities();
        assert_eq!(
            ground_caps.layer,
            crate::ai::pathfinding_system::PathfindLayerEnum::Ground
        );
        assert!(!ground_caps.amphibious);

        // Test air unit
        let air_template = Arc::new(LocomotorTemplate::new_thrust("Helicopter".to_string()));
        let air_loco = Locomotor::new(air_template);
        let air_caps = air_loco.to_movement_capabilities();
        assert_eq!(
            air_caps.layer,
            crate::ai::pathfinding_system::PathfindLayerEnum::Air
        );
        assert!(air_caps.flying);

        // Test hover unit
        let hover_template = Arc::new(LocomotorTemplate::new_hover("Hovercraft".to_string()));
        let hover_loco = Locomotor::new(hover_template);
        let hover_caps = hover_loco.to_movement_capabilities();
        assert!(hover_caps.amphibious);
    }

    #[test]
    fn test_braking_distance_calculation() {
        let template = Arc::new(LocomotorTemplate::new_wheeled("TestVehicle".to_string()));
        let loco = Locomotor::new(template);

        let current_speed = 10.0;
        let desired_speed = 0.0;
        let braking = loco.get_braking();

        let slow_down_dist = Locomotor::calc_slow_down_dist(current_speed, desired_speed, braking);

        // Should have a reasonable braking distance
        assert!(slow_down_dist > 0.0);
        assert!(slow_down_dist < 100.0); // Should not be excessively long
    }

    fn test_path_with_waypoints(waypoints: Vec<Coord3D>) -> crate::ai::pathfinding_system::Path {
        crate::ai::pathfinding_system::Path {
            waypoints: waypoints
                .iter()
                .enumerate()
                .map(|(i, pos)| crate::ai::pathfinding_system::PathWaypoint {
                    position: *pos,
                    layer: crate::ai::pathfinding_system::PathfindLayerEnum::Ground,
                    distance: (i * 10) as f32,
                })
                .collect(),
            total_cost: 0.0,
            complete: true,
            optimized: false,
            created_frame: 0,
        }
    }

    /// C++ `moveTowardsPositionWheels` (Locomotor.cpp:1437-1444):
    /// `turnFactor = |actualSpeed|/turnSpeed` so a stopped truck has turnAmount 0.
    #[test]
    fn wheeled_turn_factor_zero_speed_does_not_spin() {
        let mut template = LocomotorTemplate::new_wheeled("Humvee".to_string());
        template.min_turn_speed = template.max_speed / 4.0;
        let template = Arc::new(template);
        let mut loco = Locomotor::new(template);
        let current = Coord3D::new(0.0, 0.0, 0.0);
        // Stay below C++'s 15-degree look-ahead gate (Locomotor.cpp:1340-1389).
        // Without map terrain a sharp turn takes the full-rate invalid-terrain branch.
        let target = Coord3D::new(100.0, 10.0, 0.0);
        let dt = 1.0 / LOGICFRAMES_PER_SECOND as Real;
        let (_pos, angle, _speed) = loco.move_towards(
            current,
            0.0,
            0.0,
            target,
            15.0,
            BodyDamageType::Pristine,
            dt,
        );
        assert_eq!(
            angle, 0.0,
            "stationary wheeled unit must not rotate (C++ turnFactor=0)"
        );
    }

    /// C++ Locomotor.cpp:1438-1444: turnAmount scales with |actualSpeed|/turnSpeed.
    #[test]
    fn wheeled_turn_factor_scales_with_speed() {
        let mut template = LocomotorTemplate::new_wheeled("Humvee".to_string());
        template.min_turn_speed = template.max_speed / 4.0;
        let template = Arc::new(template);
        let mut slow = Locomotor::new(template.clone());
        let turn_speed = template.min_turn_speed;
        let max_turn_rate = template.max_turn_rate;
        let mut fast = Locomotor::new(template);
        let current = Coord3D::new(0.0, 0.0, 0.0);
        // Stay below C++'s 15-degree look-ahead gate (Locomotor.cpp:1340-1389).
        // Without map terrain a sharp turn takes the full-rate invalid-terrain branch.
        let target = Coord3D::new(100.0, 10.0, 0.0);
        let dt = 1.0 / LOGICFRAMES_PER_SECOND as Real;
        let (_, slow_angle, _) = slow.move_towards(
            current,
            0.0,
            1.0,
            target,
            15.0,
            BodyDamageType::Pristine,
            dt,
        );
        let (_, fast_angle, _) = fast.move_towards(
            current,
            0.0,
            10.0,
            target,
            15.0,
            BodyDamageType::Pristine,
            dt,
        );
        assert!(
            fast_angle.abs() > slow_angle.abs(),
            "faster wheeled unit must turn more (fast={fast_angle}, slow={slow_angle})"
        );
        assert!(slow_angle.abs() > 0.0, "rolling wheels must still turn");
        let expected_slow = (1.0 / turn_speed) * max_turn_rate * dt;
        let expected_fast = max_turn_rate * dt; // 10 / turn_speed exceeds the C++ cap of 1.
        assert!((slow_angle - expected_slow).abs() < 1.0e-7);
        assert!((fast_angle - expected_fast).abs() < 1.0e-7);
    }

    /// C++ `locoUpdate_moveTowardsPosition` (Locomotor.cpp:941-946, 1393-1396):
    /// far path clears IS_BRAKING; near dest sets it. Ground path must use the dispatcher.
    #[test]
    fn path_following_dispatcher_sets_braking_near_goal() {
        let template = Arc::new(LocomotorTemplate::new_wheeled("Truck".to_string()));
        let mut far = Locomotor::new(template.clone());
        far.set_path(
            test_path_with_waypoints(vec![Coord3D::new(200.0, 0.0, 0.0)]),
            0,
        );
        let dt = 1.0 / LOGICFRAMES_PER_SECOND as Real;
        let _ = far.update_path_following(
            Coord3D::new(0.0, 0.0, 0.0),
            0.0,
            10.0,
            BodyDamageType::Pristine,
            15.0,
            0,
            dt,
        );
        assert!(
            !far.is_braking(),
            "far on-path distance must clear IS_BRAKING (Locomotor.cpp:941-946)"
        );

        let mut near = Locomotor::new(template);
        near.set_path(
            test_path_with_waypoints(vec![Coord3D::new(20.0, 0.0, 0.0)]),
            0,
        );
        let _ = near.update_path_following(
            Coord3D::new(0.0, 0.0, 0.0),
            0.0,
            10.0,
            BodyDamageType::Pristine,
            15.0,
            0,
            dt,
        );
        assert!(
            near.is_braking(),
            "near dest must set IS_BRAKING (Locomotor.cpp:1393-1396)"
        );
    }

    /// C++ `handleBehaviorZ` Z_NO_Z_MOTIVE_FORCE (Locomotor.cpp:2196+) does not climb.
    /// Pre-fix `advance_position` walked Z by `speed_limit_z` toward the waypoint.
    #[test]
    fn path_following_ground_ignores_speed_limit_z_stepper() {
        let mut template = LocomotorTemplate::new_wheeled("Truck".to_string());
        template.behavior_z = LocomotorBehaviorZ::NoZMotiveForce;
        template.speed_limit_z = 999999.0;
        let mut loco = Locomotor::new(Arc::new(template));
        loco.set_path(
            test_path_with_waypoints(vec![Coord3D::new(100.0, 0.0, 50.0)]),
            0,
        );
        let dt = 1.0 / LOGICFRAMES_PER_SECOND as Real;
        let (pos, _angle, _speed) = loco
            .update_path_following(
                Coord3D::new(0.0, 0.0, 0.0),
                0.0,
                10.0,
                BodyDamageType::Pristine,
                15.0,
                0,
                dt,
            )
            .expect("path following should continue");
        assert_eq!(
            pos.z, 0.0,
            "ground NoZMotiveForce must not climb via speed_limit_z"
        );
    }

    /// C++ Locomotor.cpp:1502-1544 — dozers are exempt; already-leaving velocity is not shoved.
    #[test]
    fn fix_invalid_position_dozer_and_dot() {
        let template = Arc::new(LocomotorTemplate::new_wheeled("Truck".to_string()));
        let loco = Locomotor::new(template);
        let pos = Coord3D::new(0.0, 0.0, 0.0);
        let is_valid = |p: Coord3D| p.x >= 0.0;
        assert!(
            loco.fix_invalid_position_with(true, pos, Coord3D::new(-1.0, 0.0, 0.0), 10.0, is_valid)
                .is_none(),
            "KINDOF_DOZER must not be corrected (Locomotor.cpp:1502-1504)"
        );
        let leaving =
            loco.fix_invalid_position_with(false, pos, Coord3D::new(5.0, 0.0, 0.0), 10.0, is_valid);
        assert!(
            leaving.is_none(),
            "dot > 0.25 already-leaving must return false (Locomotor.cpp:1542-1544)"
        );
        let fix = loco
            .fix_invalid_position_with(false, pos, Coord3D::new(-2.0, 0.0, 0.0), 10.0, is_valid)
            .expect("invalid west neighbor should vote +x correction");
        assert!(
            fix.correction.x > 0.0,
            "correction must push away from invalid -x cells"
        );
        assert!(
            fix.extra_push.is_some(),
            "opposing velocity (dot < 0) adds extra push (Locomotor.cpp:1551-1556)"
        );
    }

    /// C++ Locomotor.cpp:2208-2221 — DISABLED_HELD skips SeaLevel snap.
    #[test]
    fn sea_level_respects_held_and_layer() {
        let mut template = LocomotorTemplate::new_hover("Ship".to_string());
        template.behavior_z = LocomotorBehaviorZ::SeaLevel;
        let loco = Locomotor::new(Arc::new(template));
        let pos = Coord3D::new(10.0, 20.0, 50.0);
        let held = loco.handle_behavior_z_for(
            pos,
            pos,
            BodyDamageType::Pristine,
            -1.0,
            0.0,
            true,
            crate::common::PathfindLayerEnum::Bridge1,
        );
        assert!(
            held.snapped_z.is_none(),
            "DISABLED_HELD must not snap z (Locomotor.cpp:2210)"
        );
        let free = loco.handle_behavior_z_for(
            pos,
            pos,
            BodyDamageType::Pristine,
            -1.0,
            0.0,
            false,
            crate::common::PathfindLayerEnum::Bridge1,
        );
        assert!(
            free.snapped_z.is_some(),
            "unheld SeaLevel still snaps (Locomotor.cpp:2211-2219)"
        );
        assert!(free.requires_constant);
    }

    /// C++ handleBehaviorZ updates the Object before Locomotor's braking correction.
    /// The correction starts from owner XY, not the predicted XY returned by the mover.
    #[test]
    fn braking_cheat_preserves_owner_z_snap_without_double_xy_step() {
        let object_id = 19_042_781;
        let template = crate::common::DefaultThingTemplate::new("BrakingOwner".to_string());
        let braking_status = crate::common::ObjectStatusMaskType::from_status(
            crate::common::ObjectStatusTypes::Braking,
        );
        let owner =
            crate::object::Object::new_with_id(Arc::new(template), object_id, braking_status, None)
                .expect("braking owner");
        let _owner_cleanup = RegisteredObjectCleanup(object_id);
        let current = Coord3D::new(10.0, 20.0, 3.0);
        owner
            .write()
            .expect("owner lock")
            .set_position(&current)
            .expect("initial owner position");

        let mut template = LocomotorTemplate::new_wheeled("BrakingWheels".to_string());
        template.behavior_z = LocomotorBehaviorZ::FixedAbsoluteHeight;
        let mut loco = Locomotor::new(Arc::new(template));
        loco.preferred_height = 42.0;
        loco.set_allow_invalid_position(true);

        let target = Coord3D::new(60.0, 20.0, 3.0);
        let (returned, _, speed) = {
            let mut owner = owner.write().expect("owner lock");
            loco.loco_update_move_towards_position(
                current,
                0.0,
                8.0,
                target,
                1.0,
                8.0,
                BodyDamageType::Pristine,
                1.0,
                false,
                None,
                Some(&mut *owner),
            )
        };
        let actual = *owner.read().expect("owner lock").get_position();
        let min_vel = PATHFIND_CELL_SIZE_F / LOGICFRAMES_PER_SECOND as Real;
        let cheat_step = speed.abs().max(min_vel).min(target.x - current.x);

        assert!((actual.x - (current.x + cheat_step)).abs() < 0.001);
        assert!((actual.y - current.y).abs() < 0.001);
        assert!((actual.z - 42.0).abs() < 0.001);
        assert!((returned.x - actual.x).abs() < 0.001);
        assert!((returned.z - actual.z).abs() < 0.001);
    }

    /// C++ Locomotor.cpp:761-765 — startMove resets only the donut timer.
    #[test]
    fn start_move_does_not_clear_braking() {
        let template = Arc::new(LocomotorTemplate::new_wheeled("Truck".to_string()));
        let mut loco = Locomotor::new(template);
        loco.set_flag(FLAG_IS_BRAKING, true);
        loco.braking_factor = 3.0;
        loco.start_move();
        assert!(
            loco.is_braking(),
            "startMove must not clear IS_BRAKING (Locomotor.cpp:761-765)"
        );
        assert_eq!(
            loco.braking_factor, 3.0,
            "startMove must not reset braking_factor"
        );
    }

    /// C++ Locomotor.cpp:1340-1389 — look-ahead rejects invalid terrain on sharp turns.
    #[test]
    fn wheels_look_ahead_rejects_invalid_terrain() {
        let current = Coord3D::new(0.0, 0.0, 0.0);
        let rel = std::f32::consts::PI / 6.0;
        let blocked = Locomotor::wheels_look_ahead_blocked(
            current,
            0.0,
            rel,
            10.0,
            10.0,
            10.0,
            0.2,
            // 10 is dist/frame. The half-second arc is 15*10 = 150.
            // A 30× smaller per-frame speed stays inside x<20.
            |pos| pos.x < 20.0,
        );
        assert!(
            blocked,
            "C++ arc (15*(goal+actual)/2) must hit terrain past the short probe"
        );
        let short = Locomotor::wheels_look_ahead_blocked(
            current,
            0.0,
            rel,
            10.0 / 30.0,
            10.0 / 30.0,
            10.0 / 30.0,
            0.2 / 30.0,
            |pos| pos.x < 20.0,
        );
        assert!(
            !short,
            "dividing speeds by 30 keeps the probe inside x<20 and must not block"
        );
        let clear =
            Locomotor::wheels_look_ahead_blocked(current, 0.0, rel, 10.0, 10.0, 10.0, 0.2, |_| {
                true
            });
        assert!(!clear, "valid look-ahead must not block");
        let shallow = Locomotor::wheels_look_ahead_blocked(
            current,
            0.0,
            std::f32::consts::PI / 20.0,
            10.0,
            10.0,
            10.0,
            0.2,
            |_| false,
        );
        assert!(
            !shallow,
            "|relAngle| <= PI/12 skips look-ahead (Locomotor.cpp:1342)"
        );
    }

    /// C++ Locomotor.cpp:947-957 — stun blocks locomotor update.
    #[test]
    fn stun_model_condition_blocks_loco_update() {
        assert!(
            model_condition_is_stunned(crate::common::ModelConditionFlags::STUNNED),
            "MODELCONDITION_STUNNED is C++ getIsStunned live signal"
        );
        assert!(model_condition_is_stunned(
            crate::common::ModelConditionFlags::STUNNED_FLAILING
        ));
        assert!(!model_condition_is_stunned(
            crate::common::ModelConditionFlags::empty()
        ));
    }

    /// C++ Locomotor.cpp:1190 squares the whole two-cell radius:
    /// `sqr(2*PATHFIND_CELL_SIZE_F)`, not `2*cell²` (a sqrt(2)-cell radius).
    #[test]
    fn treads_tight_turn_slowdown_uses_two_cell_radius() {
        let mut template = LocomotorTemplate::new_tracked("TightTurnTank".to_string());
        template.acceleration = 10.0;
        template.braking = 10.0;
        let mut loco = Locomotor::new(Arc::new(template));

        // (12,12) is 1.70 cells from the goal: outside the erroneous
        // sqrt(2)-cell zone, inside C++'s two-cell zone. At a 45-degree
        // heading error angleCoeff=1, so only the tight-turn rule can raise
        // goalSpeed from 0 to actualSpeed*0.6 = 3.
        let (_, _, acceleration) = loco.move_towards_position_treads_physics(
            Coord3D::ZERO,
            0.0,
            Coord3D::new(12.0, 12.0, 0.0),
            1000.0,
            10.0,
            5.0,
            BodyDamageType::Pristine,
            0.0,
        );

        assert!(
            (acceleration - (-2.0)).abs() < 0.00001,
            "two-cell tight-turn rule must produce speed delta -2, got {acceleration}"
        );
    }

    /// C++ Locomotor.cpp:1296,1306 compares remaining path distance with
    /// `5*obj->getGeometryInfo().getMajorRadius()`, never CloseEnoughDist.
    #[test]
    fn wheeled_reverse_latch_uses_object_major_radius_not_close_enough() {
        let object_id = 19_042_782;
        let template = crate::common::DefaultThingTemplate::new("ReverseTruckOwner".to_string());
        let owner = crate::object::Object::new_with_id(
            Arc::new(template),
            object_id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )
        .expect("reverse owner");
        let _owner_cleanup = RegisteredObjectCleanup(object_id);
        {
            let mut owner_guard = owner.write().expect("owner lock");
            let mut geometry = *owner_guard.get_geometry_info();
            geometry.shape.set(
                geometry.get_geometry_type(),
                geometry.get_is_small(),
                4.0,
                10.0,
                6.0,
            );
            owner_guard.set_geometry_info(geometry);
        }

        let mut template = LocomotorTemplate::new_wheeled("ReverseTruck".to_string());
        template.close_enough_dist = 1.0;
        let mut loco = Locomotor::new(Arc::new(template));
        loco.set_allow_invalid_position(true);
        {
            let mut owner_guard = owner.write().expect("owner lock");
            let _ = loco.loco_update_move_towards_position(
                Coord3D::ZERO,
                0.0,
                0.0,
                Coord3D::new(-30.0, 0.0, 0.0),
                30.0,
                10.0,
                BodyDamageType::Pristine,
                1.0,
                false,
                None,
                Some(&mut *owner_guard),
            );
        }

        assert!(
            loco.is_moving_backwards(),
            "a stopped wheeled unit facing away must enter MOVING_BACKWARDS"
        );
        assert!(
            !loco.get_flag(FLAG_DOING_THREE_POINT_TURN),
            "30 < 5*majorRadius(10), so C++ stays in the near reverse arm"
        );
    }

    /// C++ Locomotor.cpp has no naval/jump/tunnel/wings invented speed taxes.
    #[test]
    fn no_fabricated_naval_jump_tunnel_wings_speed_constraints() {
        let mut water = LocomotorTemplate::new_wheeled("Boat".to_string());
        water.surfaces = SURFACE_WATER | SURFACE_GROUND;
        let mut loco = Locomotor::new(Arc::new(water));
        let dt = 1.0 / LOGICFRAMES_PER_SECOND as Real;
        let current = Coord3D::new(0.0, 0.0, 10.0);
        let target = Coord3D::new(80.0, 0.0, 10.0);
        let (pos, _, _) = loco.move_towards(
            current,
            0.0,
            10.0,
            target,
            15.0,
            BodyDamageType::Pristine,
            dt,
        );
        assert!(
            pos.x > current.x,
            "WATER-bit loco must not hard-stop on land (no is_naval_blocked_at)"
        );

        let mut legs = LocomotorTemplate::new_infantry("Ranger".to_string());
        legs.wander_about_point_radius = 50.0;
        let mut near = Locomotor::new(Arc::new(legs.clone()));
        let mut far = Locomotor::new(Arc::new(legs));
        let near_goal = Coord3D::new(10.0, 0.0, 0.0);
        let far_goal = Coord3D::new(200.0, 0.0, 0.0);
        let start = Coord3D::new(0.0, 0.0, 0.0);
        let (_, _, near_accel) = near.move_towards_position_legs_physics(
            start,
            0.0,
            near_goal,
            200.0,
            10.0,
            10.0,
            BodyDamageType::Pristine,
            0.0,
        );
        let (_, _, far_accel) = far.move_towards_position_legs_physics(
            start,
            0.0,
            far_goal,
            200.0,
            10.0,
            10.0,
            BodyDamageType::Pristine,
            0.0,
        );
        assert_eq!(
            near_accel, far_accel,
            "TwoLegs must not invent 0.5x jump slowdown near wander radius"
        );

        let mut wings = LocomotorTemplate::new_wings("Raptor".to_string());
        wings.min_turn_speed = 20.0;
        let mut wing_loco = Locomotor::new(Arc::new(wings));
        let (_, _, wing_accel) = wing_loco.move_towards_position_other_physics(
            start,
            0.0,
            far_goal,
            200.0,
            5.0,
            5.0,
            BodyDamageType::Pristine,
            0.0,
        );
        assert_eq!(
            wing_accel, 0.0,
            "Wings must not raise desiredSpeed to min_turn_speed (Locomotor.cpp:2326-2404)"
        );
    }

    /// cnc-bmzk: C++ moveTowardsPositionWings delegates to moveTowardsPositionOther
    /// with no rudder/elevator clamp or circling heading rewrite.
    #[test]
    fn wings_move_towards_ignores_circling_radius_and_rudder_correction() {
        let mut template = LocomotorTemplate::new_wings("ParityJet".to_string());
        template.circling_radius = 100.0;
        template.rudder_correction_degree = 5.0;
        template.rudder_correction_rate = 0.01;
        template.elevator_correction_degree = 1.0;
        template.max_turn_rate = 1.0;
        let mut loco = Locomotor::new(Arc::new(template));

        // Goal is inside circling_radius (20 < 100) and 45 deg off heading.
        let target = Coord3D::new(20.0, 20.0, 50.0);
        let (_, desired_angle, _) = loco.move_towards_position_wings_physics(
            Coord3D::ZERO,
            0.0,
            target,
            20.0,
            10.0,
            5.0,
            BodyDamageType::Pristine,
        );
        let expected = std::f32::consts::FRAC_PI_4;
        assert!(
            (desired_angle - expected).abs() < 1.0e-4,
            "wings moveTowards must aim straight at target even inside circling_radius with rudder_correction_degree set, got {desired_angle}"
        );
        // step_angle must use max_turn_rate, not rudder_correction_rate.
        let stepped = loco.step_angle(0.0, expected, BodyDamageType::Pristine, 1.0);
        assert!(
            (stepped - expected).abs() < 1.0e-4,
            "rudder_correction_rate must not throttle locomotor turn rate, got {stepped}"
        );
    }

    /// cnc-hs7h: C++ moveTowardsPositionThrust operates in 3-D (3-D forward,
    /// 3-D velocity, and non-zero vertical acceleration).
    #[test]
    fn thrust_mover_uses_3d_forward_velocity_and_applies_vertical_accel() {
        let mut template = LocomotorTemplate::new_thrust("ParityChopper".to_string());
        template.max_speed = 10.0;
        template.acceleration = 4.0;
        template.braking = 4.0;
        template.max_turn_rate = 1.0;
        template.max_thrust_angle = std::f32::consts::FRAC_PI_2;
        let mut loco = Locomotor::new(Arc::new(template));
        loco.set_flag(FLAG_PRECISE_Z_POS, true);

        // Climbing toward a goal straight above + forward.
        let forward = Coord3D::new(0.6, 0.0, 0.8);
        let cur_vel = Coord3D::new(1.0, 0.0, 2.0);
        let goal = Coord3D::new(50.0, 0.0, 100.0);
        let _ = loco.move_towards_position_thrust_physics_3d(
            Coord3D::new(0.0, 0.0, 10.0),
            0.0,
            forward,
            cur_vel,
            goal,
            100.0,
            10.0,
            BodyDamageType::Pristine,
        );
        assert!(
            loco.last_motive_accel.z.abs() > 0.1,
            "3-D thrust mover must produce non-zero vertical acceleration, got {:?}",
            loco.last_motive_accel
        );
    }

    /// cnc-pyiw & cnc-9g2q: Treads/Wheels/Climber apply motive force along the
    /// post-turn facing; Hover/Wings/Other apply force along pre-rotation facing.
    #[test]
    fn appearance_force_direction_matches_cpp_pre_vs_post_turn() {
        let goal = Coord3D::new(86.60254, 50.0, 0.0); // +30 deg (~0.5236 rad) from facing 0.

        // Treads: rotates by max_turn_rate (0.2 rad), then applies force at 0.2 rad.
        let mut treads_t = LocomotorTemplate::new_tracked("ParityTank".to_string());
        treads_t.max_turn_rate = 0.2;
        treads_t.acceleration = 5.0;
        treads_t.max_speed = 10.0;
        let mut treads = Locomotor::new(Arc::new(treads_t));
        let _ = treads.dispatch_appearance_move(
            Coord3D::ZERO,
            0.0,
            0.0,
            goal,
            100.0,
            10.0,
            BodyDamageType::Pristine,
            1.0,
            crate::common::PathfindLayerEnum::Ground,
            0.0,
            10.0,
            None,
            None,
        );
        assert!(
            treads.last_motive_accel.length() > 0.0,
            "treads should apply non-zero acceleration at 30 deg goal"
        );
        let treads_dir = treads.last_motive_accel.y.atan2(treads.last_motive_accel.x);
        assert!(
            (treads_dir - 0.2).abs() < 1.0e-4,
            "treads must apply force along post-turn angle (0.2), got {treads_dir}"
        );

        // Hover: delegates to Other, capturing dirToApplyForce BEFORE turning (0.0 rad).
        let mut hover_t = LocomotorTemplate::new_hover("ParityHover".to_string());
        hover_t.max_turn_rate = 0.2;
        hover_t.acceleration = 5.0;
        hover_t.max_speed = 10.0;
        let mut hover = Locomotor::new(Arc::new(hover_t));
        let _ = hover.dispatch_appearance_move(
            Coord3D::ZERO,
            0.0,
            0.0,
            goal,
            100.0,
            10.0,
            BodyDamageType::Pristine,
            1.0,
            crate::common::PathfindLayerEnum::Ground,
            0.0,
            10.0,
            None,
            None,
        );
        assert!(
            hover.last_motive_accel.length() > 0.0,
            "hover should apply non-zero acceleration at 30 deg goal"
        );
        let hover_dir = hover.last_motive_accel.y.atan2(hover.last_motive_accel.x);
        assert!(
            hover_dir.abs() < 1.0e-4,
            "hover must apply force along pre-turn angle (0.0), got {hover_dir}"
        );
    }
}
