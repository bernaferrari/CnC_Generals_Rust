//! Unit tests for mood policy, common targets, enemy scanning, and weapon/attack admission.
use super::*;

mod common_target_parity {
    use super::*;
    use crate::game_logic::{
        GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate, Weapon,
    };

    fn adjust_goal_to_ground(
        logic: &GameLogic,
        cell: crate::game_logic::pathfinding::GridPos,
        center: bool,
    ) -> glam::Vec3 {
        let ground_owner = logic.world_services.terrain();
        let ground_loan = ground_owner
            .read()
            .unwrap_or_else(|error| error.into_inner());
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            logic.map_loaded,
            logic.terrain.as_ref(),
            &logic.pathfinding_system.grid,
        );
        logic
            .pathfinding_system
            .grid
            .adjust_coord_to_ground_cell(cell, center, &ground_source)
    }

    fn rebuild_dynamic_obstacles(logic: &mut GameLogic) {
        let ground_owner = logic.world_services.terrain();
        let ground_loan = ground_owner
            .read()
            .unwrap_or_else(|error| error.into_inner());
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            logic.map_loaded,
            logic.terrain.as_ref(),
            &logic.pathfinding_system.grid,
        );
        logic
            .pathfinding_system
            .grid
            .update_dynamic_obstacles(logic.objects.read(), &ground_source);
    }

    #[test]
    fn set_common_target_skips_easy_and_human() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA AI", false));
        logic.add_player(Player::new(2, Team::USA, "Human", true));
        let mut ranger = ThingTemplate::new("W21Ranger");
        ranger.add_kind_of(KindOf::Infantry);
        ranger.add_kind_of(KindOf::Attackable);
        logic.templates.insert("W21Ranger".into(), ranger);
        let attacker = logic
            .create_object("W21Ranger", Team::USA, glam::Vec3::ZERO)
            .expect("atk");
        if let Some(o) = logic.host_object_mut(attacker) {
            o.owner_player_id = Some(1);
            o.team_instance_name = "USA_AttackSquad".into();
        }
        let victim = logic
            .create_object("W21Ranger", Team::GLA, glam::Vec3::new(12.0, 0.0, 0.0))
            .expect("vic");

        logic.bind_common_target_fixture(attacker, "USA_AttackSquad");
        logic.admit_session_difficulty(0);
        logic.set_host_team_common_target(attacker, Some(victim));
        assert!(
            logic.fixture_common_target(attacker).is_none(),
            "Easy must not seed a shared victim"
        );

        logic.admit_session_difficulty(1);
        if let Some(o) = logic.host_object_mut(attacker) {
            o.owner_player_id = Some(2);
        }
        logic.set_fixture_team_controller(attacker, 2);
        logic.set_host_team_common_target(attacker, Some(victim));
        assert!(
            logic.fixture_common_target(attacker).is_none(),
            "human teams must not seed a shared victim"
        );

        if let Some(o) = logic.host_object_mut(attacker) {
            o.owner_player_id = Some(1);
        }
        logic.set_fixture_team_controller(attacker, 1);
        logic.set_host_team_common_target(attacker, Some(victim));
        assert_eq!(
            logic.fixture_common_target(attacker),
            Some(victim),
            "computer Medium may share a victim"
        );
    }

    #[test]
    fn set_common_target_uses_controller_difficulty_not_session() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA AI", false));
        logic.add_ai_opponent(1, Team::USA, crate::ai::AIDifficulty::Easy);
        let mut ranger = ThingTemplate::new("W26RangerCtrl");
        ranger.add_kind_of(KindOf::Infantry);
        ranger.add_kind_of(KindOf::Attackable);
        logic.templates.insert("W26RangerCtrl".into(), ranger);
        let attacker = logic
            .create_object("W26RangerCtrl", Team::USA, glam::Vec3::ZERO)
            .expect("atk");
        if let Some(o) = logic.host_object_mut(attacker) {
            o.owner_player_id = Some(1);
            o.team_instance_name = "USA_AttackSquad".into();
        }
        let victim = logic
            .create_object("W26RangerCtrl", Team::GLA, glam::Vec3::new(12.0, 0.0, 0.0))
            .expect("vic");

        logic.bind_common_target_fixture(attacker, "USA_AttackSquad");
        logic.admit_session_difficulty(2);
        logic.set_host_team_common_target(attacker, Some(victim));
        assert!(
            logic.fixture_common_target(attacker).is_none(),
            "Easy controller in a Hard session must not seed a shared victim"
        );

        logic.set_ai_difficulty(1, crate::ai::AIDifficulty::Hard);
        logic.admit_session_difficulty(0);
        logic.set_host_team_common_target(attacker, Some(victim));
        assert_eq!(
            logic.fixture_common_target(attacker),
            Some(victim),
            "Hard controller in an Easy session may share a victim"
        );
    }

    #[test]
    fn get_common_target_clears_garrisoned_and_aircraft() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA AI", false));
        let mut ranger = ThingTemplate::new("W21Ranger2");
        ranger.add_kind_of(KindOf::Infantry);
        ranger.add_kind_of(KindOf::Attackable);
        logic.templates.insert("W21Ranger2".into(), ranger);
        let mut jet = ThingTemplate::new("W21Jet");
        jet.add_kind_of(KindOf::Aircraft);
        jet.add_kind_of(KindOf::Attackable);
        logic.templates.insert("W21Jet".into(), jet);

        let attacker = logic
            .create_object("W21Ranger2", Team::USA, glam::Vec3::ZERO)
            .expect("atk");
        if let Some(o) = logic.host_object_mut(attacker) {
            o.owner_player_id = Some(1);
            o.team_instance_name = "USA_AttackSquad2".into();
        }
        let plane = logic
            .create_object("W21Jet", Team::GLA, glam::Vec3::new(20.0, 40.0, 0.0))
            .expect("plane");
        logic.bind_common_target_fixture(attacker, "USA_AttackSquad2");
        logic.set_fixture_common_target(attacker, plane);
        assert!(logic.host_team_common_target(attacker).is_none());
        assert!(
            logic.fixture_common_target(attacker).is_none(),
            "aircraft common target must be cleared"
        );

        let garrisoned = logic
            .create_object("W21Ranger2", Team::GLA, glam::Vec3::new(8.0, 0.0, 0.0))
            .expect("garr");
        if let Some(o) = logic.host_object_mut(garrisoned) {
            o.contained_by = Some(crate::game_logic::ObjectId(99));
        }
        logic.set_fixture_common_target(attacker, garrisoned);
        assert!(logic.host_team_common_target(attacker).is_none());
        assert!(
            logic.fixture_common_target(attacker).is_none(),
            "garrisoned common target must be cleared"
        );
    }

    #[test]
    fn detected_stealthed_idle_requires_stealthed_bit() {
        use game_engine::common::thing::ai_update_data::{
            AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_STEALTHED,
        };
        let mut logic = GameLogic::new();
        logic.set_ai_definition_base(game_engine::common::ini::AIData {
            guard_outer_modifier_ai: 2.2,
            ..Default::default()
        });
        logic.frame = 100;
        let mut at = ThingTemplate::new("StealthScout");
        at.set_authored_ai_update_interface(Some(true));
        at.add_kind_of(KindOf::Infantry);
        at.add_kind_of(KindOf::Attackable);
        at.stealth_update = Some(crate::game_logic::object::StealthUpdateData::default());
        let mut granted_template = at.clone();
        granted_template.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
            granted_by_special_power: true,
            ..Default::default()
        });
        let aid = ObjectId(2601);
        logic.objects.insert(aid, {
            let mut o = Object::new(at, aid, Team::USA);
            o.set_position(glam::Vec3::ZERO);
            o.ai_attitude = 0;
            o.vision_range = 200.0;
            o.next_mood_check_time = 0;
            o.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE;
            o.status.stealthed = true;
            o.status.detected = true;
            crate::fixture_content::arm_with_stats(
                &mut o,
                Weapon {
                    range: 80.0,
                    damage: 10.0,
                    can_target_ground: true,
                    ..Default::default()
                },
            );
            o
        });
        let mut vt = ThingTemplate::new("StealthVic");
        vt.add_kind_of(KindOf::Infantry);
        vt.add_kind_of(KindOf::Attackable);
        let vid = ObjectId(2602);
        logic.objects.insert(vid, {
            let mut o = Object::new(vt, vid, Team::GLA);
            o.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
            o
        });
        assert!(
            logic.get_next_mood_target(aid, true, true).is_none(),
            "DETECTED must not lift the STEALTHED idle veto"
        );
        if let Some(o) = logic.objects.get_mut(&aid) {
            o.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE | AUTO_ACQUIRE_IDLE_STEALTHED;
            o.next_mood_check_time = 0;
        }
        assert_eq!(
            logic.get_next_mood_target(aid, true, true),
            Some(vid),
            "Stealthed INI bit must allow idle acquire"
        );
        let granted_id = ObjectId(2603);
        let mut granted = Object::new(granted_template, granted_id, Team::USA);
        granted.set_position(glam::Vec3::ZERO);
        granted.ai_attitude = 0;
        granted.vision_range = 200.0;
        granted.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE;
        granted.status.stealthed = true;
        crate::fixture_content::arm_with_stats(
            &mut granted,
            Weapon {
                range: 80.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        logic.objects.insert(granted_id, granted);
        assert_eq!(
            logic.get_next_mood_target(granted_id, true, true),
            Some(vid),
            "authored special-power stealth permits idle acquisition even before a grant"
        );
    }

    #[test]
    fn mood_scan_ignores_insignificant_buildings() {
        use game_engine::common::thing::ai_update_data::{
            AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS,
        };
        let mut logic = GameLogic::new();
        logic.set_ai_definition_base(game_engine::common::ini::AIData {
            guard_outer_modifier_ai: 2.2,
            ..Default::default()
        });
        let mut definitions = logic.ai_definitions.data().clone();
        definitions.attack_ignore_insignificant_buildings = true;
        logic.set_ai_definition_base(definitions);
        logic.frame = 100;
        let mut at = ThingTemplate::new("MoodHutAtk");
        at.set_authored_ai_update_interface(Some(true));
        at.add_kind_of(KindOf::Infantry);
        at.add_kind_of(KindOf::Attackable);
        let aid = ObjectId(2701);
        logic.objects.insert(aid, {
            let mut o = Object::new(at, aid, Team::USA);
            o.set_position(glam::Vec3::ZERO);
            o.ai_attitude = 0;
            o.vision_range = 200.0;
            o.next_mood_check_time = 0;
            o.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE | AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS;
            crate::fixture_content::arm_with_stats(
                &mut o,
                Weapon {
                    range: 80.0,
                    damage: 10.0,
                    can_target_ground: true,
                    ..Default::default()
                },
            );
            o
        });
        let mut hut_t = ThingTemplate::new("CivilianHut");
        hut_t.add_kind_of(KindOf::Structure);
        hut_t.add_kind_of(KindOf::Attackable);
        let hut = ObjectId(2702);
        logic.objects.insert(hut, {
            let mut o = Object::new(hut_t, hut, Team::GLA);
            o.set_position(glam::Vec3::new(30.0, 0.0, 0.0));
            o
        });
        assert!(
            logic.get_next_mood_target(aid, true, true).is_none(),
            "ATTACK_BUILDINGS + ignore-insig must skip civilian huts"
        );
        if let Some(o) = logic.objects.get_mut(&aid) {
            o.next_mood_check_time = 0;
        }
        let mut inf_t = ThingTemplate::new("MoodHutInf");
        inf_t.add_kind_of(KindOf::Infantry);
        inf_t.add_kind_of(KindOf::Attackable);
        let inf = ObjectId(2703);
        logic.objects.insert(inf, {
            let mut o = Object::new(inf_t, inf, Team::GLA);
            o.set_position(glam::Vec3::new(45.0, 0.0, 0.0));
            o
        });
        assert_eq!(
            logic.get_next_mood_target(aid, true, true),
            Some(inf),
            "ignore-insig must still acquire units"
        );
    }

    #[test]
    fn resting_infantry_keep_watch_and_wake_on_orders_and_impact() {
        let mut world = GameLogic::new();
        let mut template = ThingTemplate::new("Sentry");
        template
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Attackable)
            .set_health(100.);
        template.set_authored_ai_update_interface(Some(true));
        let id = ObjectId(2710);
        let mut sentry = Object::new(template, id, Team::USA);
        sentry.pathfind_layer = generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
        sentry.set_position(glam::Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut sentry,
            Weapon {
                range: 120.,
                can_target_ground: true,
                damage: 5.,
                ..Default::default()
            },
        );
        sentry.auto_acquire_idle_bits =
            game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
        sentry.set_auto_acquire_when_idle(true);
        sentry.mood_attack_check_rate = 30;
        world.objects.insert(id, sentry);
        world.settle_ground_units();
        assert!(
            !world.objects.is_resting(&id),
            "idle entry still owes a mood reset"
        );
        world.apply_pending_idle_mood_reset(id);
        world.objects.schedule_mood_scan(id, 31);
        world.settle_ground_units();
        assert!(world.objects.is_resting(&id));
        let ember = 1u128 << crate::game_logic::host_enum_table_residual::smoldering_model_bit();
        world.objects.get_mut(&id).unwrap().model_condition_bits |= ember;
        world.settle_ground_units();
        assert!(!world.objects.is_resting(&id), "embers still heat the ground");
        world.objects.get_mut(&id).unwrap().model_condition_bits &= !ember;
        world.settle_ground_units();
        assert!(world.objects.is_resting(&id));
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.integrate_owned_physics_motion_with_effects(&mut Default::default()).unwrap();
        assert!(world.objects.is_resting(&id), "checking for loose debris woke a sentry");
        world.frame = 30;
        world.tick_mood_auto_acquire_for_test(&[id]);
        assert_eq!(world.objects[&id].next_mood_check_time, 31);
        world.frame = 31;
        world.tick_mood_auto_acquire_for_test(&[id]);
        assert_eq!(world.objects[&id].next_mood_check_time, 61);
        assert!(
            world.objects.is_resting(&id),
            "scheduling a scan is not movement"
        );

        world.world_services.shroud().lock().unwrap()
            .init_shroud_grid_at_origin_with_cell_size([0., 0.], 100., 60., 10.).unwrap();
        world.update_main_crate_vision();
        assert_eq!(world.vision_work().0, 1);
        world.update_main_crate_vision();
        assert_eq!(world.vision_work().0, 0, "resting observer must reuse its sighting");
        world.host_object_mut(id).unwrap().status.selected = true;
        assert!(!world.objects.is_resting(&id));
        world.update_main_crate_vision();
        assert_eq!(world.vision_work().0, 1, "mutating the sentry wakes its observer");
        world.settle_ground_units();
        assert!(!world.objects.is_resting(&id));
        world.host_object_mut(id).unwrap().status.selected = false;
        world.settle_ground_units();
        assert!(world.objects.is_resting(&id));
        world
            .host_object_mut(id)
            .unwrap()
            .special_powers.authored_special_power_timers
            .insert(1, (2., 0));
        world.settle_ground_units();
        assert!(!world.objects.is_resting(&id), "active timer must continue");
        world
            .host_object_mut(id)
            .unwrap()
            .special_powers.authored_special_power_timers
            .insert(1, (2., 1));
        world.settle_ground_units();
        assert!(
            world.objects.is_resting(&id),
            "paused timer can wait for a write"
        );
        world
            .host_object_mut(id)
            .unwrap()
            .apply_physics_force(glam::Vec3::X, 31);
        assert!(!world.objects.is_resting(&id));
        world.settle_ground_units();
        assert!(!world.objects.is_resting(&id));
    }

    #[test]
    fn find_closest_enemy_rejects_opposite_off_map() {
        use crate::game_logic::find_enemy_flags;
        let mut logic = GameLogic::new();
        let mut at = ThingTemplate::new("HuntOnMap");
        at.add_kind_of(KindOf::Infantry);
        at.add_kind_of(KindOf::Attackable);
        let aid = ObjectId(2710);
        logic.objects.insert(aid, {
            let mut o = Object::new(at, aid, Team::USA);
            o.set_position(glam::Vec3::ZERO);
            crate::fixture_content::arm_with_stats(
                &mut o,
                Weapon {
                    range: 9999.0,
                    can_target_ground: true,
                    damage: 5.0,
                    ..Default::default()
                },
            );
            o
        });
        let mut et = ThingTemplate::new("HuntOffMapCargo");
        et.add_kind_of(KindOf::Aircraft);
        et.add_kind_of(KindOf::Attackable);
        let eid = ObjectId(2711);
        let (_, mx) = logic.world_bounds();
        let off = glam::Vec3::new(mx.x + 200.0, 0.0, mx.z + 200.0);
        logic.objects.insert(eid, {
            let mut o = Object::new(et, eid, Team::GLA);
            o.set_position(off);
            // Detached Object fixture: the owning boundary callback normally
            // writes this status when the object is admitted or moved.
            o.status.off_map = true;
            o
        });
        assert!(
            logic
                .find_closest_enemy(aid, 9999.9, find_enemy_flags::CAN_ATTACK)
                .is_none(),
            "on-map hunt must not acquire off-map cargo/A10"
        );
    }

    #[test]
    fn find_closest_enemy_ranks_by_bounding_sphere_2d() {
        use crate::game_logic::{HostGeometryInfo, HostGeometryType, ObjectType, find_enemy_flags};
        let mut logic = GameLogic::new();
        let mut at = ThingTemplate::new("HuntHullRanker");
        at.add_kind_of(KindOf::Infantry);
        at.add_kind_of(KindOf::Attackable);
        at.geometry_info = HostGeometryInfo {
            geom_type: HostGeometryType::Sphere,
            is_small: true,
            height: 5.0,
            major_radius: 5.0,
            minor_radius: 5.0,
            authored: true,
        };
        let aid = ObjectId(2720);
        logic.objects.insert(aid, {
            let mut o = Object::new(at, aid, Team::USA);
            o.set_position(glam::Vec3::ZERO);
            crate::fixture_content::arm_with_stats(
                &mut o,
                Weapon {
                    range: 9999.0,
                    can_target_ground: true,
                    damage: 5.0,
                    ..Default::default()
                },
            );
            o
        });

        let mut bt = ThingTemplate::new("HuntHullBuilding");
        bt.add_kind_of(KindOf::Structure);
        bt.add_kind_of(KindOf::Attackable);
        bt.geometry_info = HostGeometryInfo {
            geom_type: HostGeometryType::Sphere,
            is_small: false,
            height: 50.0,
            major_radius: 50.0,
            minor_radius: 50.0,
            authored: true,
        };
        let bid = ObjectId(2721);
        logic.objects.insert(bid, {
            let mut o = Object::new(bt, bid, Team::GLA);
            o.object_type = ObjectType::Building;
            o.set_position(glam::Vec3::new(200.0, 0.0, 0.0));
            o
        });

        let mut it = ThingTemplate::new("HuntHullInfantry");
        it.add_kind_of(KindOf::Infantry);
        it.add_kind_of(KindOf::Attackable);
        it.geometry_info = HostGeometryInfo {
            geom_type: HostGeometryType::Sphere,
            is_small: true,
            height: 5.0,
            major_radius: 5.0,
            minor_radius: 5.0,
            authored: true,
        };
        let iid = ObjectId(2722);
        logic.objects.insert(iid, {
            let mut o = Object::new(it, iid, Team::GLA);
            o.set_position(glam::Vec3::new(180.0, 0.0, 0.0));
            o
        });

        // Center: infantry 180 < building 200. Hull: building 145 < infantry 170.
        // C++ AI.cpp:624 applies PartitionFilterRejectBuildings without the
        // ATTACK_BUILDINGS qualifier, independently of distance ranking.
        assert_eq!(
            logic.find_closest_enemy(aid, 9999.9, find_enemy_flags::CAN_ATTACK),
            Some(iid)
        );
        assert_eq!(
            logic.find_closest_enemy(
                aid,
                9999.9,
                find_enemy_flags::CAN_ATTACK | find_enemy_flags::ATTACK_BUILDINGS,
            ),
            Some(bid),
            "FROM_BOUNDINGSPHERE_2D ranks nearer hull (building) over nearer center (infantry)"
        );
    }

    #[test]
    fn find_closest_enemy_uses_exact_disguise_player_on_the_same_faction() {
        use crate::game_logic::Player;
        use game_engine::common::game_common::Relationship;
        let mut logic = GameLogic::new();
        let mut observer = Player::new(1, Team::USA, "Observer", true);
        let mut enemy = Player::new(2, Team::China, "Enemy", false);
        let same_faction_enemy = Player::new(3, Team::USA, "EnemyUS", false);
        observer.set_map_relationship(2, Relationship::Enemies);
        observer.set_map_relationship(3, Relationship::Enemies);
        enemy.set_map_relationship(1, Relationship::Enemies);
        logic.add_player(observer);
        logic.add_player(enemy);
        logic.add_player(same_faction_enemy);

        let source_id = ObjectId(2740);
        let mut source = Object::new(ThingTemplate::new("ObserverUnit"), source_id, Team::USA);
        source.owner_player_id = Some(1);
        source.set_position(glam::Vec3::ZERO);
        logic.objects.insert(source_id, source);

        let target_id = ObjectId(2741);
        let mut template = ThingTemplate::new("CloakedDisguiser");
        template.add_kind_of(KindOf::Disguiser);
        let mut target = Object::new(template, target_id, Team::China);
        target.owner_player_id = Some(2);
        target.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
        target.status.stealthed = true;
        target.status.disguised = true;
        target.disguise.shown_template = Some("CopiedUSAUnit".into());
        target.disguise.shown_team = Some(Team::USA);
        target.disguise.shown_player_id = Some(1);
        logic.objects.insert(target_id, target);

        assert_eq!(logic.find_closest_enemy(source_id, 100.0, 0), None);
        logic
            .objects
            .get_mut(&target_id)
            .unwrap()
            .disguise.shown_player_id = Some(3);
        assert_eq!(
            logic.find_closest_enemy(source_id, 100.0, 0),
            Some(target_id)
        );
    }

    #[test]
    fn find_closest_enemy_checks_garrisons_apparent_owner_and_first_passenger() {
        use crate::game_logic::{
            BuildingData, BuildingType, ContainModuleKind, ContainModuleMetadata, Player,
            find_enemy_flags,
        };
        use game_engine::common::game_common::Relationship;

        let mut logic = GameLogic::new();
        let mut observer = Player::new(1, Team::USA, "Observer", true);
        let mut enemy = Player::new(2, Team::China, "Enemy", false);
        observer.set_map_relationship(2, Relationship::Enemies);
        enemy.set_map_relationship(1, Relationship::Enemies);
        logic.add_player(observer);
        logic.add_player(enemy);

        let source_id = ObjectId(2742);
        let mut source = Object::new(ThingTemplate::new("ObserverUnit"), source_id, Team::USA);
        source.owner_player_id = Some(1);
        source.set_position(glam::Vec3::ZERO);
        logic.objects.insert(source_id, source);

        let first_id = ObjectId(2743);
        let second_id = ObjectId(2744);
        for id in [first_id, second_id] {
            let mut rider = Object::new(ThingTemplate::new("StealthRider"), id, Team::China);
            rider.owner_player_id = Some(2);
            rider.set_position(glam::Vec3::new(1000.0, 0.0, 0.0));
            rider.status.stealthed = true;
            rider.status.detected = id == second_id;
            logic.objects.insert(id, rider);
        }

        let target_id = ObjectId(2745);
        let mut template = ThingTemplate::new("OccupiedGarrison");
        template.add_kind_of(KindOf::Structure);
        template.contain_module = ContainModuleMetadata {
            kind: ContainModuleKind::Garrison,
            slots: Some(4),
            ..Default::default()
        };
        let mut target = Object::new(template, target_id, Team::China);
        target.owner_player_id = Some(2);
        target.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
        let mut building = BuildingData::new(BuildingType::Bunker);
        building.garrisoned_units = vec![first_id, second_id];
        building.max_garrison = 4;
        target.building_data = Some(Box::new(building));
        logic.objects.insert(target_id, target);

        let search = |logic: &GameLogic| {
            logic.find_closest_enemy(source_id, 100.0, find_enemy_flags::ATTACK_BUILDINGS)
        };
        assert_eq!(
            search(&logic),
            None,
            "a detected second rider does not reveal the garrison"
        );
        logic.objects.get_mut(&first_id).unwrap().status.detected = true;
        assert_eq!(
            search(&logic),
            Some(target_id),
            "the first rider reveals the garrison"
        );
        logic.objects.get_mut(&first_id).unwrap().status.detected = false;

        let building = logic
            .objects
            .get_mut(&target_id)
            .unwrap()
            .building_data
            .as_mut()
            .unwrap();
        building.hide_garrisoned_state = true;
        building.original_team = Some(Team::USA);
        building.original_garrison_player_id = Some(1);
        assert_eq!(
            search(&logic),
            Some(target_id),
            "the apparent original owner is allied"
        );
    }

    #[test]
    fn find_closest_enemy_skips_undetected_defector() {
        // C++ PartitionFilterLiveMapEnemies uses getRelationship == ENEMIES.
        use crate::game_logic::{Player, find_enemy_flags};
        use game_engine::common::game_common::Relationship;
        let mut logic = GameLogic::new();
        let mut usa = Player::new(0, Team::USA, "PlyrAmerica", true);
        let mut gla = Player::new(1, Team::GLA, "PlyrGLA", false);
        usa.set_map_relationship(1, Relationship::Enemies);
        gla.set_map_relationship(0, Relationship::Enemies);
        logic.add_player(usa);
        logic.add_player(gla);

        let mut at = ThingTemplate::new("HuntDefectorOwner");
        at.add_kind_of(KindOf::Infantry);
        at.add_kind_of(KindOf::Attackable);
        let aid = ObjectId(2730);
        logic.objects.insert(aid, {
            let mut o = Object::new(at, aid, Team::USA);
            o.owner_player_id = Some(0);
            o.set_position(glam::Vec3::ZERO);
            crate::fixture_content::arm_with_stats(
                &mut o,
                Weapon {
                    range: 9999.0,
                    can_target_ground: true,
                    damage: 5.0,
                    ..Default::default()
                },
            );
            o
        });

        let mut dt = ThingTemplate::new("FlashingDefector");
        dt.add_kind_of(KindOf::Infantry);
        dt.add_kind_of(KindOf::Attackable);
        let did = ObjectId(2731);
        logic.objects.insert(did, {
            let mut o = Object::new(dt, did, Team::GLA);
            o.owner_player_id = Some(1);
            o.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
            o.begin_undetected_defection(0, 30, false);
            o
        });

        let mut et = ThingTemplate::new("LiveEnemy");
        et.add_kind_of(KindOf::Infantry);
        et.add_kind_of(KindOf::Attackable);
        let eid = ObjectId(2732);
        logic.objects.insert(eid, {
            let mut o = Object::new(et, eid, Team::GLA);
            o.owner_player_id = Some(1);
            o.set_position(glam::Vec3::new(80.0, 0.0, 0.0));
            o
        });

        assert_eq!(
            logic.find_closest_enemy(aid, 9999.9, find_enemy_flags::CAN_ATTACK),
            Some(eid),
            "closer undetected defector must lose to farther live enemy"
        );

        if let Some(o) = logic.objects.get_mut(&aid) {
            o.begin_undetected_defection(0, 30, false);
        }
        assert!(
            logic
                .find_closest_enemy(aid, 9999.9, find_enemy_flags::CAN_ATTACK)
                .is_none(),
            "undetected defector hunter must not auto-acquire"
        );
    }

    #[test]
    fn idle_enter_delays_the_mood_check_then_jitters_once() {
        use game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
        let mut logic = GameLogic::new();
        // C++ resetNextMoodCheckTime uses AIData.forceIdleFramesCount.
        logic.set_ai_definition_base(game_engine::common::ini::AIData {
            force_idle_frames_count: 3,
            ..Default::default()
        });
        // The victim jet authors JetAIUpdate LockonTime: JetAIUpdate::addTargeter
        // keeps a targeter list only for a nonzero lockon (JetAIUpdate.cpp:1667).
        logic
            .admit_object_ini_sources([(
                "idle-mood.ini".into(),
                "Object Ranger\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface AI\n End\nEnd\n\
                 Object TestStealthFighter\n KindOf = AIRCRAFT\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = JetAIUpdate AI\n LockonTime = 1000\n End\nEnd\n"
                    .into(),
            )])
            .unwrap();
        let jet_id = logic
            .create_object(
                "TestStealthFighter",
                Team::GLA,
                glam::Vec3::new(500.0, 0.0, 500.0),
            )
            .expect("jet");
        logic.frame = 50;
        let id = logic
            .create_object("Ranger", Team::USA, glam::Vec3::ZERO)
            .expect("ranger");
        let frame = logic.frame;
        if let Some(o) = logic.host_object_mut(id) {
            // AIUpdateInterface::onObjectCreated runs initDefaultState after
            // Object caches m_ai (Object.cpp:426, AIUpdate.cpp:603-612), so
            // AIIdleState::onEnter resets the mood check at spawn
            // (AIStates.cpp:1297-1298, AIUpdate.cpp:4443-4448).
            assert_eq!(
                (o.next_mood_check_time, o.randomly_offset_mood_check),
                (53, true),
                "spawn starts in Idle and must arm resetNextMoodCheckTime"
            );
            o.set_ai_state(
                crate::game_logic::AIState::Moving,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            o.set_ai_state(
                crate::game_logic::AIState::Idle,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            assert!(o.idle_mood_reset_pending);
            o.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE;
            o.mood_attack_check_rate = 30;
            o.requested_victim_id = Some(ObjectId(4));
            o.target = Some(jet_id);
            o.locomotor_goal_type = crate::game_logic::object::LocoGoalType::PositionOnPath;
        }
        logic
            .host_object_mut(jet_id)
            .expect("jet")
            .jet_ai
            .targeted_by
            .push(id);
        logic.apply_pending_idle_mood_reset(id);
        let o = logic.host_object(id).expect("ranger");
        assert_eq!(o.next_mood_check_time, 53);
        assert!(o.randomly_offset_mood_check);
        assert!(!o.idle_mood_reset_pending);
        assert_eq!(o.requested_victim_id, Some(ObjectId(4)));
        assert!(o.target.is_none());
        assert!(
            logic
                .host_object(jet_id)
                .expect("jet")
                .jet_ai
                .targeted_by
                .is_empty()
        );
        assert_eq!(
            o.locomotor_goal_type,
            crate::game_logic::object::LocoGoalType::None
        );
        assert!(logic.get_next_mood_target(id, true, true).is_none());
        assert!(logic.host_object(id).unwrap().randomly_offset_mood_check);

        let frame = logic.frame;
        if let Some(o) = logic.host_object_mut(id) {
            o.set_ai_state(
                crate::game_logic::AIState::Idle,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            assert!(!o.idle_mood_reset_pending, "already idle must not rearm");
        }

        logic.frame = 53;
        logic.logic_random.seed_random(0xC0FFEE);
        let jitter = logic.logic_random.next_int(-15, 15);
        logic.logic_random.seed_random(0xC0FFEE);
        assert!(logic.get_next_mood_target(id, true, true).is_none());
        let o = logic.host_object(id).expect("ranger");
        assert!(!o.randomly_offset_mood_check);
        assert_eq!(
            o.next_mood_check_time,
            (53i32 + 30).wrapping_add(jitter) as u32
        );
    }

    #[test]
    fn owned_idle_entry_commits_mood_now_and_doinit_consumes_only_receiving_leaf() {
        let mut logic = GameLogic::new();
        // AIData ForceIdleMSEC authored as 3 frames; the C++ default is 1
        // (AI.cpp:884).
        logic.set_ai_definition_base(game_engine::common::ini::AIData {
            force_idle_frames_count: 3,
            ..Default::default()
        });
        // setCurrentVictim(NULL) drops the targeter through the victim's own
        // AI (AIUpdate.cpp:4180-4183); JetAIUpdate keeps that list only for a
        // nonzero LockonTime (JetAIUpdate.cpp:1667).
        logic
            .admit_object_ini_sources([(
                "idle-entry.ini".into(),
                "Object Ranger\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface AI\n End\nEnd\n\
                 Object TestStealthFighter\n KindOf = AIRCRAFT\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = JetAIUpdate AI\n LockonTime = 1000\n End\nEnd\n"
                    .into(),
            )])
            .unwrap();
        let jet_id = logic
            .create_object(
                "TestStealthFighter",
                Team::GLA,
                glam::Vec3::new(500.0, 0.0, 500.0),
            )
            .expect("jet");
        logic.frame = 50;
        let id = logic
            .create_object("Ranger", Team::USA, glam::Vec3::ZERO)
            .expect("ranger");
        let frame = logic.frame;
        if let Some(unit) = logic.host_object_mut(id) {
            unit.set_ai_state(
                crate::game_logic::AIState::Moving,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            unit.target = Some(jet_id);
            unit.locomotor_goal_type = crate::game_logic::object::LocoGoalType::PositionOnPath;
        }
        logic
            .host_object_mut(jet_id)
            .expect("target")
            .jet_ai
            .targeted_by
            .push(id);

        assert!(
            logic
                .unit_command_set_ai_state(id, crate::game_logic::AIState::Idle)
                .expect("owned Idle entry")
        );
        {
            let unit = logic.host_object(id).expect("ranger");
            assert_eq!(unit.next_mood_check_time, 53);
            assert!(unit.randomly_offset_mood_check);
            assert!(!unit.idle_mood_reset_pending);
            assert!(unit.unit_ai_runtime.machine().idle_initialized);
        }

        logic.apply_pending_idle_mood_reset(id);
        let unit = logic.host_object(id).expect("ranger");
        assert_eq!(
            unit.next_mood_check_time, 53,
            "doInit does not re-enter Idle"
        );
        assert!(!unit.unit_ai_runtime.machine().idle_initialized);
        assert!(unit.target.is_none());
        assert_eq!(
            unit.locomotor_goal_type,
            crate::game_logic::object::LocoGoalType::None
        );
        assert!(
            logic
                .host_object(jet_id)
                .expect("target")
                .jet_ai
                .targeted_by
                .is_empty()
        );
    }

    #[test]
    fn idle_frame_one_snaps_onto_the_stored_goal_cell() {
        let mut logic = GameLogic::new();
        logic.frame = 1;
        let mut tmpl = ThingTemplate::new("Ranger");
        tmpl.add_kind_of(KindOf::Infantry);
        logic.templates.insert("Ranger".into(), tmpl);
        let start = glam::Vec3::new(3.0, 0.0, 3.0);
        let id = logic
            .create_object("Ranger", Team::USA, start)
            .expect("ranger");
        let binding = crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding(
            "BasicHumanLocomotor",
        )
        .expect("authored infantry locomotor");
        let unit = logic.host_object_mut(id).expect("ranger");
        unit.locomotor_set_names = vec!["BasicHumanLocomotor".into()];
        unit.cur_locomotor_name = Some("BasicHumanLocomotor".into());
        crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(unit, &binding);
        let radius = logic.host_object(id).expect("ranger").selection_radius;
        let cell_size = logic.pathfinding_system.grid.grid_size();
        let (_, center) = crate::game_logic::PathfindingGrid::radius_and_center(radius, cell_size);
        let cell = logic
            .pathfinding_system
            .grid
            .cell_for_unit_position(start, center);
        let expected = adjust_goal_to_ground(&logic, cell, center);
        assert!(
            (expected.x - start.x).abs() > 0.1,
            "the fixture must not already sit on the cell point"
        );
        logic.apply_pending_idle_mood_reset(id);
        let (stored, snapped_pos) = {
            let o = logic.host_object(id).expect("ranger");
            (o.pathfind_goal_cell, o.get_position())
        };
        assert_eq!(stored, (cell.x, cell.y));
        assert_eq!(logic.pathfinding_system.grid.ground_goal_unit(cell), id.0);
        rebuild_dynamic_obstacles(&mut logic);
        assert_eq!(
            logic.pathfinding_system.grid.ground_goal_unit(cell),
            id.0,
            "the occupancy rebuild must keep the stored idle cell"
        );
        assert!(
            (snapped_pos.x - expected.x).abs() < 0.01 && (snapped_pos.z - expected.z).abs() < 0.01,
            "frame <= 1 must setPosition to the stored goal cell"
        );

        let frame = logic.frame;
        if let Some(o) = logic.host_object_mut(id) {
            o.set_ai_state(
                crate::game_logic::AIState::Moving,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            o.set_ai_state(
                crate::game_logic::AIState::Idle,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        logic.set_fixture_object_position(id, start);
        logic.frame = 2;
        logic.apply_pending_idle_mood_reset(id);
        let o = logic.host_object(id).expect("ranger");
        assert_eq!(o.get_position(), start, "later frames must not slide");
        assert_eq!(o.pathfind_goal_cell, (cell.x, cell.y));
        let far = glam::Vec3::new(80.0, 0.0, 80.0);
        let frame = logic.frame;
        if let Some(o) = logic.host_object_mut(id) {
            o.set_ai_state(
                crate::game_logic::AIState::Moving,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            o.set_ai_state(
                crate::game_logic::AIState::Idle,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        logic.set_fixture_object_position(id, far);
        logic.frame = 5;
        logic.apply_pending_idle_mood_reset(id);
        assert_eq!(logic.pathfinding_system.grid.ground_goal_unit(cell), 0);
        let o = logic.host_object(id).expect("ranger");
        assert_ne!(o.pathfind_goal_cell, (cell.x, cell.y));
        let moved = crate::game_logic::pathfinding::GridPos::new(
            o.pathfind_goal_cell.0,
            o.pathfind_goal_cell.1,
        );
        assert_eq!(logic.pathfinding_system.grid.ground_goal_unit(moved), id.0);
    }

    #[test]
    fn finished_move_does_not_keep_the_old_idle_goal() {
        let mut logic = GameLogic::new();
        logic.frame = 1;
        let mut tmpl = ThingTemplate::new("Ranger");
        tmpl.add_kind_of(KindOf::Infantry);
        logic.templates.insert("Ranger".into(), tmpl);
        let start = glam::Vec3::new(3.0, 0.0, 3.0);
        let id = logic
            .create_object("Ranger", Team::USA, start)
            .expect("ranger");
        logic.apply_pending_idle_mood_reset(id);
        let idle_cell = {
            let o = logic.host_object(id).expect("ranger");
            crate::game_logic::pathfinding::GridPos::new(
                o.pathfind_goal_cell.0,
                o.pathfind_goal_cell.1,
            )
        };
        let far = glam::Vec3::new(80.0, 0.0, 80.0);
        if let Some(o) = logic.host_object_mut(id) {
            o.movement.set_path_coords(vec![start, far]);
            o.movement.target_position = Some(far);
        }
        rebuild_dynamic_obstacles(&mut logic);
        assert_eq!(
            logic.pathfinding_system.grid.ground_goal_unit(idle_cell),
            0,
            "a live path must reserve its goal, not the old idle cell"
        );
        if let Some(o) = logic.host_object_mut(id) {
            o.movement.path.clear();
            o.movement.target_position = None;
        }
        logic.set_fixture_object_position(id, far);
        rebuild_dynamic_obstacles(&mut logic);
        assert_eq!(
            logic.pathfinding_system.grid.ground_goal_unit(idle_cell),
            0,
            "after the move, the pre-move idle cell must not be reserved"
        );
        let o = logic.host_object(id).expect("ranger");
        assert_eq!(
            (o.pathfind_goal_cell.0, o.pathfind_goal_cell.1),
            (idle_cell.x, idle_cell.y),
            "the stale field is what the rebuild must ignore"
        );
    }

    #[test]
    fn ground_movement_keeps_the_cpp_exceptions() {
        use crate::game_logic::PathfindingGrid;
        let mut heli_template = ThingTemplate::new("AmericaVehicleComanche");
        heli_template.add_kind_of(KindOf::Aircraft);
        // Retail Comanche authors KindOf PRODUCED_AT_HELIPAD.
        heli_template.add_kind_of(KindOf::ProducedAtHelipad);
        let mut heli = Object::new(heli_template, ObjectId(1), Team::USA);
        heli.loco_appearance = crate::game_logic::object::LocomotorAppearance::Thrust;
        heli.cur_locomotor_name = Some("ComancheLocomotor".into());
        heli.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
        assert!(GameLogic::object_is_produced_at_helipad(&heli));
        assert!(
            !PathfindingGrid::is_doing_ground_movement(&heli),
            "an air-only locomotor is not ground movement"
        );
        heli.status.disabled_unmanned = true;
        assert!(PathfindingGrid::is_doing_ground_movement(&heli));
        assert!(PathfindingGrid::is_doing_ground_movement_full(&heli));

        let mut tank = Object::new(ThingTemplate::new("Tank"), ObjectId(2), Team::USA);
        tank.locomotor_set_names = vec!["Basic".into()];
        assert!(!PathfindingGrid::is_doing_ground_movement(&tank));
        assert!(
            !PathfindingGrid::is_doing_ground_movement_full(&tank),
            "a set with no current locomotor is not ground movement"
        );
        tank.cur_locomotor_name = Some("Basic".into());
        tank.status.disabled_held = true;
        assert!(!PathfindingGrid::is_doing_ground_movement(&tank));
        assert!(!PathfindingGrid::is_doing_ground_movement_full(&tank));
        tank.status.disabled_held = false;
        tank.set_position(glam::Vec3::new(0.0, 5.0, 0.0));
        tank.ground_height = 0.0;
        tank.physics_motion.allow_to_fall = true;
        assert!(!PathfindingGrid::is_doing_ground_movement(&tank));
        assert!(!PathfindingGrid::is_doing_ground_movement_full(&tank));
        tank.physics_motion.allow_to_fall = false;
        assert!(PathfindingGrid::is_doing_ground_movement(&tank));
        assert!(PathfindingGrid::is_doing_ground_movement_full(&tank));
    }
}

mod get_able_weapon_parity {
    use super::*;
    use crate::game_logic::{
        BuildingData, BuildingType, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;

    #[test]
    fn garrisoned_building_recurses_to_occupant_fire() {
        let mut logic = GameLogic::new();
        let mut bt = ThingTemplate::new("CivBunker");
        bt.add_kind_of(KindOf::Structure);
        bt.add_kind_of(KindOf::Immobile);
        let bid = ObjectId(4001);
        logic.objects.insert(bid, {
            let mut o = Object::new(bt, bid, Team::USA);
            o.set_position(Vec3::ZERO);
            let mut bd = BuildingData::new(BuildingType::Bunker);
            bd.garrisoned_units = vec![ObjectId(4002)];
            bd.garrison_fire_points = vec![Vec3::new(70.0, 0.0, 0.0)];
            bd.garrison_point_occupant = vec![Some(ObjectId(4002))];
            o.building_data = Some(Box::new(bd));
            o
        });
        let mut rt = ThingTemplate::new("AmericaRanger");
        rt.add_kind_of(KindOf::Infantry);
        rt.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4002), {
            let mut o = Object::new(rt, ObjectId(4002), Team::USA);
            o.set_position(Vec3::ZERO);
            o.contained_by = Some(bid);
            o.movement.max_speed = 10.0;
            crate::fixture_content::arm_with_stats(
                &mut o,
                Weapon {
                    range: 40.0,
                    damage: 10.0,
                    can_target_ground: true,
                    ..Default::default()
                },
            );
            o
        });
        let mut vt = ThingTemplate::new("GlaRebel");
        vt.add_kind_of(KindOf::Infantry);
        vt.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4003), {
            let mut o = Object::new(vt, ObjectId(4003), Team::GLA);
            o.set_position(Vec3::new(100.0, 0.0, 0.0));
            o
        });
        assert_eq!(
            logic.get_able_to_use_weapon_against_target(
                bid,
                Some(ObjectId(4003)),
                None,
                AbleToAttackType::NewTarget,
            ),
            CanAttackResult::Possible,
            "garrisoned bunker with no own weapon must inherit occupant FIREPOINT shot"
        );
    }

    #[test]
    fn contained_infantry_oor_is_invalid_shot_not_after_moving() {
        let mut logic = GameLogic::new();
        let mut rt = ThingTemplate::new("GarrRangerOor");
        rt.add_kind_of(KindOf::Infantry);
        rt.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4010), {
            let mut o = Object::new(rt, ObjectId(4010), Team::USA);
            o.set_position(Vec3::ZERO);
            o.contained_by = Some(ObjectId(4099));
            o.movement.max_speed = 10.0;
            crate::fixture_content::arm_with_stats(
                &mut o,
                Weapon {
                    range: 30.0,
                    damage: 10.0,
                    can_target_ground: true,
                    ..Default::default()
                },
            );
            o
        });
        let mut vt = ThingTemplate::new("GarrVicOor");
        vt.add_kind_of(KindOf::Infantry);
        vt.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4011), {
            let mut o = Object::new(vt, ObjectId(4011), Team::GLA);
            o.set_position(Vec3::new(200.0, 0.0, 0.0));
            o
        });
        assert_eq!(
            logic.get_able_to_use_weapon_against_target(
                ObjectId(4010),
                Some(ObjectId(4011)),
                None,
                AbleToAttackType::NewTarget,
            ),
            CanAttackResult::InvalidShot,
            "contained infantry cannot show walk-there cursor"
        );
    }

    #[test]
    fn pitch_limited_weapon_is_invalid_shot() {
        let mut logic = GameLogic::new();
        let mut at = ThingTemplate::new("PitchLimitedVehicle");
        at.add_kind_of(KindOf::Vehicle);
        logic.objects.insert(ObjectId(4020), {
            let mut o = Object::new(at, ObjectId(4020), Team::USA);
            o.set_position(Vec3::ZERO);
            crate::fixture_content::arm_with_slot_stats_and_fields(
                &mut o,
                [
                    Some(Weapon {
                        range: 200.0,
                        damage: 10.0,
                        can_target_ground: true,
                        ..Default::default()
                    }),
                    None,
                    None,
                ],
                [&["MinTargetPitch = -15", "MaxTargetPitch = 15"], &[], &[]],
            );
            o
        });
        let mut vt = ThingTemplate::new("HighInf");
        vt.add_kind_of(KindOf::Infantry);
        vt.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4021), {
            let mut o = Object::new(vt, ObjectId(4021), Team::GLA);
            o.set_position(Vec3::new(10.0, 50.0, 0.0));
            o
        });
        assert_eq!(
            logic.get_able_to_use_weapon_against_target(
                ObjectId(4020),
                Some(ObjectId(4021)),
                None,
                AbleToAttackType::NewTarget,
            ),
            CanAttackResult::InvalidShot,
            "pitch-limited tank gun must reject a steep loft"
        );
    }

    #[test]
    fn stinger_site_falls_through_to_hive_slaves() {
        // C++ WeaponSet::getAbleToUseWeaponAgainstTarget: a weaponless
        // SPAWNS_ARE_THE_WEAPONS site asks its live SpawnBehavior slaves.
        let mut logic = GameLogic::new();
        logic
            .admit_object_ini_sources([(
                "StingerSite.ini".into(),
                "Object FixtureStingerSite\n KindOf = STRUCTURE IMMOBILE SPAWNS_ARE_THE_WEAPONS\n Body = ActiveBody Body\n MaxHealth = 500\n InitialHealth = 500\n End\n Behavior = DefaultProductionExitUpdate Exit\n End\n Behavior = SpawnBehavior Spawn\n OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = FixtureStingerSoldier\n End\nEnd\n\
                 Object FixtureStingerSoldier\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n\
                 Object FixtureStingerVictim\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n"
                    .into(),
            )])
            .unwrap();
        logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "Site", true));
        logic.add_player(crate::game_logic::Player::new(
            2,
            Team::USA,
            "Victim",
            false,
        ));
        for (player, other) in [(1, 2), (2, 1)] {
            logic.get_player_mut(player).unwrap().set_map_relationship(
                other,
                game_engine::common::game_common::Relationship::Enemies,
            );
        }
        let site = logic
            .create_object_for_player("FixtureStingerSite", 1, Vec3::ZERO)
            .unwrap();
        let victim = logic
            .create_object_for_player("FixtureStingerVictim", 2, Vec3::new(80.0, 0.0, 0.0))
            .unwrap();
        logic.frame = 1;
        logic
            .update_spawn_behavior_with_effects(&mut Default::default())
            .unwrap();
        let slaves = logic
            .host_object(site)
            .unwrap()
            .spawn_behavior
            .child_births();
        assert_eq!(slaves.len(), 1, "the site spawned its slave");
        crate::fixture_content::arm_with_stats(
            logic.objects.get_mut(&slaves[0].0).unwrap(),
            Weapon {
                range: 200.0,
                damage: 10.0,
                ..Default::default()
            },
        );
        assert_eq!(
            logic.get_able_to_use_weapon_against_target(
                site,
                Some(victim),
                None,
                AbleToAttackType::NewTarget,
            ),
            CanAttackResult::Possible,
            "immobile SPAWNS_ARE_THE_WEAPONS site must inherit slave POSSIBLE"
        );
    }

    #[test]
    fn get_able_accepts_non_enclosing_firebase_crew() {
        use crate::game_logic::{ContainModuleKind, ContainModuleMetadata};
        let mut logic = GameLogic::new();
        let mut at = ThingTemplate::new("AbleAtk");
        at.add_kind_of(KindOf::Infantry);
        at.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4101), {
            let mut o = Object::new(at, ObjectId(4101), Team::USA);
            o.set_position(Vec3::ZERO);
            crate::fixture_content::arm_with_stats(
                &mut o,
                Weapon {
                    range: 100.0,
                    damage: 10.0,
                    ..Default::default()
                },
            );
            o
        });
        let mut fb = ThingTemplate::new("AmericaFireBase");
        fb.add_kind_of(KindOf::Structure);
        fb.contain_module = ContainModuleMetadata {
            kind: ContainModuleKind::Garrison,
            slots: Some(4),
            is_enclosing_container: false,
            ..Default::default()
        };
        let bid = ObjectId(4102);
        logic.objects.insert(bid, {
            let mut o = Object::new(fb, bid, Team::GLA);
            o.set_position(Vec3::new(10.0, 0.0, 0.0));
            let mut bd = BuildingData::new(BuildingType::Bunker);
            bd.max_garrison = 4;
            bd.garrisoned_units = vec![ObjectId(4103)];
            o.building_data = Some(Box::new(bd));
            o
        });
        let mut crew = ThingTemplate::new("AbleCrew");
        crew.add_kind_of(KindOf::Infantry);
        crew.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4103), {
            let mut o = Object::new(crew, ObjectId(4103), Team::GLA);
            o.set_position(Vec3::new(10.0, 0.0, 0.0));
            o.set_contained_by_enclosing(Some(bid), false);
            o
        });
        assert_eq!(
            logic.get_able_to_attack_specific_object(
                ObjectId(4101),
                ObjectId(4103),
                AbleToAttackType::NewTarget,
                false,
            ),
            CanAttackResult::Possible,
            "Fire Base crew is non-enclosing and must stay targetable"
        );
    }

    #[test]
    fn get_able_rejects_enclosing_garrison_occupant() {
        use crate::game_logic::{ContainModuleKind, ContainModuleMetadata};
        let mut logic = GameLogic::new();
        let mut at = ThingTemplate::new("AbleAtk2");
        at.add_kind_of(KindOf::Infantry);
        logic.objects.insert(ObjectId(4111), {
            let mut o = Object::new(at, ObjectId(4111), Team::USA);
            o.set_position(Vec3::ZERO);
            crate::fixture_content::arm_with_stats(
                &mut o,
                Weapon {
                    range: 100.0,
                    damage: 10.0,
                    ..Default::default()
                },
            );
            o
        });
        let mut bunker = ThingTemplate::new("CivBunkerAble");
        bunker.add_kind_of(KindOf::Structure);
        bunker.contain_module = ContainModuleMetadata {
            kind: ContainModuleKind::Garrison,
            slots: Some(5),
            is_enclosing_container: true,
            ..Default::default()
        };
        let bid = ObjectId(4112);
        logic.objects.insert(bid, {
            let mut o = Object::new(bunker, bid, Team::GLA);
            o.set_position(Vec3::new(10.0, 0.0, 0.0));
            let mut bd = BuildingData::new(BuildingType::Bunker);
            bd.max_garrison = 5;
            bd.garrisoned_units = vec![ObjectId(4113)];
            o.building_data = Some(Box::new(bd));
            o
        });
        let mut occ = ThingTemplate::new("AbleOcc");
        occ.add_kind_of(KindOf::Infantry);
        logic.objects.insert(ObjectId(4113), {
            let mut o = Object::new(occ, ObjectId(4113), Team::GLA);
            o.set_position(Vec3::new(10.0, 0.0, 0.0));
            o.set_contained_by_enclosing(Some(bid), true);
            o
        });
        assert_eq!(
            logic.get_able_to_attack_specific_object(
                ObjectId(4111),
                ObjectId(4113),
                AbleToAttackType::NewTarget,
                false,
            ),
            CanAttackResult::NotPossible,
            "enclosing garrison occupants stay untargetable"
        );
    }
}

#[test]
fn player_attack_rejects_neutral_without_script_targetable() {
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TgtAtk");
    at.add_kind_of(KindOf::Infantry);
    logic.objects.insert(ObjectId(4201), {
        let mut o = Object::new(at, ObjectId(4201), Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 100.0,
                damage: 10.0,
                ..Default::default()
            },
        );
        o
    });
    let mut nt = ThingTemplate::new("CivInfantry");
    nt.add_kind_of(KindOf::Infantry);
    nt.add_kind_of(KindOf::Attackable);
    logic.objects.insert(ObjectId(4202), {
        let mut o = Object::new(nt, ObjectId(4202), Team::Neutral);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4201),
            ObjectId(4202),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::NotPossible,
        "CMD_FROM_PLAYER must reject neutrals without SCRIPT_TARGETABLE"
    );
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4201),
            ObjectId(4202),
            AbleToAttackType::NewTarget,
            false,
        ),
        CanAttackResult::Possible,
        "AI/script attacks ignore SCRIPT_TARGETABLE"
    );
    logic
        .objects
        .get_mut(&ObjectId(4202))
        .unwrap()
        .apply_object_panel_flag("Player Targetable", true);
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4201),
            ObjectId(4202),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible,
        "leftover_sa objectTargetable must admit player attack on neutrals"
    );
    logic
        .objects
        .get_mut(&ObjectId(4202))
        .unwrap()
        .set_script_targetable(false);
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4201),
            ObjectId(4202),
            AbleToAttackType::NewTargetForced,
            true,
        ),
        CanAttackResult::Possible,
        "force attack still ignores SCRIPT_TARGETABLE"
    );
}

#[test]
fn player_attack_allows_non_allied_mine_without_script_targetable() {
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("MineAtk");
    at.add_kind_of(KindOf::Infantry);
    logic.objects.insert(ObjectId(4211), {
        let mut o = Object::new(at, ObjectId(4211), Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 100.0,
                damage: 10.0,
                ..Default::default()
            },
        );
        o
    });
    let mut mt = ThingTemplate::new("DemoTrap");
    mt.add_kind_of(KindOf::Mine);
    logic.objects.insert(ObjectId(4212), {
        let mut o = Object::new(mt, ObjectId(4212), Team::Neutral);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4211),
            ObjectId(4212),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible,
        "non-allied mines stay player-targetable without SCRIPT_TARGETABLE"
    );
}

#[test]
fn player_attack_rejects_hidden_garrison_without_script_targetable() {
    use crate::game_logic::{
        BuildingData, BuildingType, ContainModuleKind, ContainModuleMetadata, Player,
    };
    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.alliance_team = 1;
    let mut gla = Player::new(1, Team::GLA, "GLA", false);
    gla.alliance_team = 2;
    let civ = Player::new(9, Team::Neutral, "Civilian", false);
    logic.add_player(usa);
    logic.add_player(gla);
    logic.add_player(civ);

    let mut at = ThingTemplate::new("HideAtk");
    at.add_kind_of(KindOf::Infantry);
    logic.objects.insert(ObjectId(4301), {
        let mut o = Object::new(at, ObjectId(4301), Team::USA);
        o.set_position(Vec3::ZERO);
        o.owner_player_id = Some(0);
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 100.0,
                damage: 10.0,
                ..Default::default()
            },
        );
        o
    });

    let mut bunker = ThingTemplate::new("CivBunkerHide");
    bunker.add_kind_of(KindOf::Structure);
    bunker.add_kind_of(KindOf::Attackable);
    bunker.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(5),
        is_enclosing_container: true,
        ..Default::default()
    };
    logic.objects.insert(ObjectId(4302), {
        let mut o = Object::new(bunker, ObjectId(4302), Team::Neutral);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.max_garrison = 5;
        bd.original_team = Some(Team::Neutral);
        bd.hide_garrisoned_state = true;
        o.building_data = Some(Box::new(bd));
        o.set_team_and_owner(Team::GLA, Some(1), &mut logic.ownership_events);
        o
    });

    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::NotPossible,
        "FROM_PLAYER must reject hide-garrison whose apparent controller is the original non-enemy owner"
    );
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTarget,
            false,
        ),
        CanAttackResult::Possible,
        "AI/script attacks ignore apparent-controller hide"
    );
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTargetForced,
            true,
        ),
        CanAttackResult::Possible,
        "force attack skips leftover apparent_controller_blocks_player"
    );
    logic
        .objects
        .get_mut(&ObjectId(4302))
        .unwrap()
        .apply_object_panel_flag("Player Targetable", true);
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible,
        "SCRIPT_TARGETABLE admits player attack on hidden garrison"
    );
    logic
        .objects
        .get_mut(&ObjectId(4302))
        .unwrap()
        .set_script_targetable(false);
    if let Some(bd) = logic
        .objects
        .get_mut(&ObjectId(4302))
        .unwrap()
        .building_data
        .as_mut()
    {
        bd.hide_garrisoned_state = false;
    }
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible,
        "visible occupant-owned garrison stays player-attackable"
    );
}

mod mood_matrix_cluster {
    use super::*;
    use crate::game_logic::mood_action_adjust::{
        ACTION_OK, ACTION_TO_IDLE, AFFECT_RANGE_IGNORE_ALL,
    };
    use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate};

    /// Human/mob mood exemptions:
    /// controlling PlayerType and IGNORED_IN_GUI infantry force ACTION_OK.
    #[test]
    fn ai_update_cluster_mood_matrix_human_and_mob_exemptions() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA AI", false));
        logic.add_player(Player::new(2, Team::USA, "Human", true));

        let mut ai_t = ThingTemplate::new("MoodAiTank");
        ai_t.set_authored_ai_update_interface(Some(true));
        ai_t.add_kind_of(KindOf::Vehicle);
        let ai_id = ObjectId(5101);
        logic.objects.insert(ai_id, {
            let mut o = Object::new(ai_t, ai_id, Team::USA);
            o.owner_player_id = Some(1);
            o.ai_attitude = -2; // Sleep would otherwise force idle on Attack
            o
        });

        let sleep_attack = logic.get_mood_matrix_action_adjustment(ai_id, MoodMatrixAction::Attack);
        assert_eq!(
            sleep_attack & ACTION_TO_IDLE,
            ACTION_TO_IDLE,
            "AI sleep mood must rewrite Attack to idle"
        );

        // Human controller exemption.
        if let Some(o) = logic.objects.get_mut(&ai_id) {
            o.owner_player_id = Some(2);
        }
        assert_eq!(
            logic.get_mood_matrix_action_adjustment(ai_id, MoodMatrixAction::Attack),
            ACTION_OK,
            "human controller must keep ACTION_OK regardless of Sleep"
        );

        // Mob infantry exemption (Infantry + IGNORED_IN_GUI) under AI controller.
        let mut mob_t = ThingTemplate::new("MoodMob");
        mob_t.set_authored_ai_update_interface(Some(true));
        mob_t.add_kind_of(KindOf::Infantry);
        mob_t.add_kind_of(KindOf::IgnoredInGui);
        let mob_id = ObjectId(5102);
        logic.objects.insert(mob_id, {
            let mut o = Object::new(mob_t, mob_id, Team::USA);
            o.owner_player_id = Some(1);
            o.ai_attitude = -2;
            o
        });
        assert_eq!(
            logic.get_mood_matrix_action_adjustment(mob_id, MoodMatrixAction::Move),
            ACTION_OK,
            "IGNORED_IN_GUI infantry must skip mood rewrite"
        );

        // No controller → ACTION_OK default.
        if let Some(o) = logic.objects.get_mut(&ai_id) {
            o.owner_player_id = None;
            o.ai_attitude = 2;
        }
        assert_eq!(
            logic.get_mood_matrix_action_adjustment(ai_id, MoodMatrixAction::Idle),
            ACTION_OK
        );
        let _ = AFFECT_RANGE_IGNORE_ALL; // keep import used if attitude paths change
    }
}

mod snapshot_parity {
    use super::*;
    use crate::game_logic::{
        GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate, Weapon,
        find_enemy_flags,
    };

    fn armed_infantry(template: &str) -> ThingTemplate {
        let mut t = ThingTemplate::new(template);
        t.add_kind_of(KindOf::Infantry);
        t.add_kind_of(KindOf::Attackable);
        t
    }

    fn insert_unit(
        logic: &mut GameLogic,
        template: ThingTemplate,
        id: u32,
        team: Team,
        pos: glam::Vec3,
        owner: Option<u32>,
    ) -> ObjectId {
        let oid = ObjectId(id);
        logic.objects.insert(oid, {
            let mut o = Object::new(template, oid, team);
            o.set_position(pos);
            o.owner_player_id = owner;
            crate::fixture_content::arm_with_stats(
                &mut o,
                Weapon {
                    range: 500.0,
                    can_target_ground: true,
                    damage: 5.0,
                    ..Default::default()
                },
            );
            o
        });
        oid
    }

    #[test]
    fn sleeping_sentries_still_find_an_approaching_scout_and_a_sleeping_enemy() {
        let mut world = GameLogic::new();
        let mut friend = Player::new(1, Team::USA, "Sentry", true);
        friend.alliance_team = 0;
        let mut foe = Player::new(2, Team::GLA, "Scout", false);
        foe.alliance_team = 1;
        world.add_player(friend);
        world.add_player(foe);
        for id in 1..=128 {
            insert_unit(
                &mut world,
                armed_infantry("Sentry"),
                id,
                Team::USA,
                glam::Vec3::X * id as f32,
                Some(1),
            );
        }
        world.objects.settle(|_| true);
        let hunter = ObjectId(1);
        let scout = insert_unit(
            &mut world,
            armed_infantry("Scout"),
            410,
            Team::GLA,
            glam::Vec3::Z * 60.,
            Some(2),
        );
        for sleeping in [false, true] {
            if sleeping {
                world.objects.settle(|_| true);
            }
            let snapshot = super::enemy_scan::MoodScanSnapshot::for_shooters(&world, &[hunter]);
            assert_eq!(
                world.scan_enemy(hunter, 90., 0, None, Some(&snapshot)),
                Some(scout)
            );
            assert_eq!(world.scan_enemy(hunter, 90., 0, None, None), Some(scout));
        }
    }

    /// The shared-snapshot fast path must select the exact same target as the
    /// live-roster scan across mixed ownership, ownerless legacies, undetected
    /// defectors, off-map candidates, tie distances, and LOS qualifiers.
    #[test]
    fn snapshot_scan_matches_live_scan_across_mixed_rosters() {
        let mut logic = GameLogic::new();
        let mut p1 = Player::new(1, Team::USA, "A", false);
        p1.alliance_team = 0;
        let mut p2 = Player::new(2, Team::GLA, "B", false);
        p2.alliance_team = 1;
        let mut p3 = Player::new(3, Team::China, "C", false);
        p3.alliance_team = 0;
        logic.add_player(p1);
        logic.add_player(p2);
        logic.add_player(p3);

        let hunter = insert_unit(
            &mut logic,
            armed_infantry("SnapHunter"),
            900,
            Team::USA,
            glam::Vec3::ZERO,
            Some(1),
        );
        // Enemy in range (owner player 2, enemies with player 1).
        insert_unit(
            &mut logic,
            armed_infantry("SnapEnemyNear"),
            901,
            Team::GLA,
            glam::Vec3::new(100.0, 0.0, 0.0),
            Some(2),
        );
        // Allied same-team player (alliance 0) must never be picked.
        insert_unit(
            &mut logic,
            armed_infantry("SnapAlly"),
            902,
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
            Some(3),
        );
        // Ownerless legacy object (no ownership provenance path).
        insert_unit(
            &mut logic,
            armed_infantry("SnapOwnerless"),
            903,
            Team::GLA,
            glam::Vec3::new(120.0, 0.0, 0.0),
            None,
        );
        // Undetected defector enemy: treated as allied, never acquired.
        let defector = insert_unit(
            &mut logic,
            armed_infantry("SnapDefector"),
            904,
            Team::GLA,
            glam::Vec3::new(60.0, 0.0, 0.0),
            Some(2),
        );
        if let Some(o) = logic.host_object_mut(defector) {
            o.defection_helper = Some(crate::game_logic::host_defection_helper::HostDefectionHelperData {
                undetected_defector: true,
                ..Default::default()
            });
        }
        // Off-map enemy must be rejected for an on-map hunter.
        let off = insert_unit(
            &mut logic,
            armed_infantry("SnapOffMap"),
            905,
            Team::GLA,
            glam::Vec3::new(30.0, 0.0, 0.0),
            Some(2),
        );
        if let Some(o) = logic.host_object_mut(off) {
            o.status.off_map = true;
        }
        // Far enemy outside any realistic vision range.
        insert_unit(
            &mut logic,
            armed_infantry("SnapEnemyFar"),
            906,
            Team::GLA,
            glam::Vec3::new(300.0, 0.0, 0.0),
            Some(2),
        );
        // Tie-distance pair: ascending ObjectId must win either way.
        insert_unit(
            &mut logic,
            armed_infantry("SnapTieA"),
            907,
            Team::GLA,
            glam::Vec3::new(150.0, 0.0, 0.0),
            Some(2),
        );
        insert_unit(
            &mut logic,
            armed_infantry("SnapTieB"),
            908,
            Team::GLA,
            glam::Vec3::new(-150.0, 0.0, 0.0),
            Some(2),
        );

        // Exercise the shared spatial index against the independent flat
        // scan, including friendly-only bins, negative cells and range ties.
        for i in 0..160 {
            insert_unit(
                &mut logic,
                armed_infantry("SnapReserve"),
                1000 + i,
                Team::USA,
                glam::Vec3::new((i % 16) as f32 * 60. - 480., 0., (i / 16) as f32 * 60. - 300.),
                Some(1),
            );
        }
        let snapshot = super::enemy_scan::MoodScanSnapshot::build(&logic);
        for flags in [
            0u32,
            find_enemy_flags::CAN_ATTACK,
            find_enemy_flags::CAN_ATTACK | find_enemy_flags::ATTACK_BUILDINGS,
            find_enemy_flags::CAN_ATTACK | find_enemy_flags::CAN_SEE,
        ] {
            for range in [50.0f32, 160.0, 9999.0] {
                let live = logic.scan_enemy(hunter, range, flags, None, None);
                let snapped = logic.scan_enemy(hunter, range, flags, None, Some(&snapshot));
                assert_eq!(
                    live, snapped,
                    "flags={flags} range={range}: snapshot must match live scan"
                );
            }
        }
        // And the closest legal enemy is actually found through the snapshot.
        assert_eq!(
            logic.scan_enemy(hunter, 160.0, find_enemy_flags::CAN_ATTACK, None, Some(&snapshot)),
            logic.scan_enemy(hunter, 160.0, find_enemy_flags::CAN_ATTACK, None, None),
        );
    }
}
