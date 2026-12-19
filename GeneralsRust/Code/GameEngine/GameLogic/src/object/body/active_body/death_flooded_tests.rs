use super::*;
use crate::damage::HUGE_DAMAGE_AMOUNT;

#[test]
fn attempt_damage_water_death_flooded_records_last_death_type() {
    // ActiveBody.cpp:547 compares against unsigned frame - 1. At frame zero,
    // the initial FFFFFFFF timestamp takes the attacker-preference branch.
    // Environmental damage has no attacker, so record this blow at logic frame one.
    let _frame = crate::system::game_logic::enter_update_frame(1);
    let mut module_data = ActiveBodyModuleData::default();
    module_data.max_health = 10.0;
    module_data.initial_health = 10.0;
    let mut body = ActiveBody::new(module_data);

    assert_eq!(body.get_health(), 10.0);
    assert!(body.get_last_damage_info().is_none());

    let mut info = DamageInfo::with_simple(
        HUGE_DAMAGE_AMOUNT,
        INVALID_ID,
        DamageType::Water,
        DeathType::Flooded,
    );
    body.attempt_damage(&mut info)
        .expect("water+flooded damage must apply even without a dual-world registry");

    assert!(body.get_health() <= 0.0);
    let last = body
        .get_last_damage_info()
        .expect("last damage info must record the killing blow");
    assert_eq!(last.input.damage_type, DamageType::Water);
    assert_eq!(last.input.death_type, DeathType::Flooded);
    assert_eq!(last.damage_type, DamageType::Water);
    assert_eq!(last.death_type, DeathType::Flooded);
    assert_eq!(body.get_last_damage_timestamp(), 1);
}

#[derive(Debug)]
struct TestContain {
    ids: Vec<ObjectId>,
    rider_change: bool,
}

impl crate::modules::ContainModuleInterface for TestContain {
    fn can_contain(&self, _object_id: ObjectId) -> bool {
        true
    }
    fn contain_object(&mut self, object_id: ObjectId) -> Result<(), String> {
        self.ids.push(object_id);
        Ok(())
    }
    fn release_object(&mut self, object_id: ObjectId) -> Result<(), String> {
        self.ids.retain(|id| *id != object_id);
        Ok(())
    }
    fn get_contained_objects(&self) -> std::borrow::Cow<'_, [ObjectId]> {
        std::borrow::Cow::Borrowed(&self.ids)
    }
    fn get_contained_count(&self) -> usize {
        self.ids.len()
    }
    fn get_max_capacity(&self) -> usize {
        8
    }
    fn is_rider_change_contain(&self) -> bool {
        self.rider_change
    }
}

#[derive(Debug)]
struct TestAi {
    moving: bool,
}

impl crate::modules::AIUpdateInterface for TestAi {
    fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn is_moving(&self) -> bool {
        self.moving
    }
    fn is_idle(&self) -> bool {
        !self.moving
    }
    fn set_movement_target(&mut self, _target: &crate::common::Coord3D) -> Result<(), String> {
        Ok(())
    }
}

fn with_kill_pilot_services<R>(f: impl FnOnce() -> R) -> R {
    let common = std::sync::Arc::new(game_engine::common::common_services::CommonServices::new());
    // Kill paths reach Core AI (EngineStores::active), so bind Core stores.
    game_engine::common::common_services::with_common_services(&common, || {
        let stores =
            std::sync::Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        crate::system::engine_stores::with_active_stores(&stores, f)
    })
}

fn vehicle_with_contain(
    id: ObjectId,
    rider_change: bool,
    moving: bool,
    occupants: Vec<ObjectId>,
) -> std::sync::Arc<std::sync::RwLock<Object>> {
    let mut template = crate::common::DefaultThingTemplate::new(format!("Veh{id}"));
    template.add_kind_of(crate::common::KindOf::Vehicle);
    let mut obj = Object::new_test_from_template(id, 100.0, std::sync::Arc::new(template));
    obj.set_contain(Some(std::sync::Arc::new(std::sync::Mutex::new(
        TestContain {
            ids: occupants,
            rider_change,
        },
    ))));
    obj.set_ai_update_interface(Some(std::sync::Arc::new(std::sync::Mutex::new(TestAi {
        moving,
    }))));
    let arc = std::sync::Arc::new(std::sync::RwLock::new(obj));
    OBJECT_REGISTRY.register_object(id, &arc);
    arc
}

#[test]
fn kill_pilot_unmans_ordinary_vehicle_without_hull_damage() {
    // C++ ActiveBody.cpp:399-410 ordinary vehicle DAMAGE_KILLPILOT path.
    with_kill_pilot_services(|| {
        OBJECT_REGISTRY.clear();
        let tank = vehicle_with_contain(501, false, false, vec![502]);
        let rider = std::sync::Arc::new(std::sync::RwLock::new(Object::new_test(502, 50.0)));
        OBJECT_REGISTRY.register_object(502, &rider);

        let mut body = ActiveBody::new_with_owner(ActiveBodyModuleData::default(), 501);
        let mut info =
            DamageInfo::with_simple(1.0, INVALID_ID, DamageType::KillPilot, DeathType::Normal);
        body.attempt_damage(&mut info).expect("killpilot");

        let tank_g = tank.read().unwrap();
        assert!(
            (tank_g.get_health() - 100.0).abs() < 1e-3,
            "KillPilot must not apply hull HP, got {}",
            tank_g.get_health()
        );
        assert!(tank_g.is_disabled_by_type(crate::common::DisabledType::DisabledUnmanned));
        assert!(!tank_g.is_effectively_dead());
        drop(tank_g);
        OBJECT_REGISTRY.clear();
        // Object::drop runs the Core AI destructor tail; skip teardown.
        std::mem::forget((tank, rider));
    });
}

#[test]
fn sniper_kill_pilot_unmans_and_neutralizes_but_ordinary_lethal_does_not() {
    // C++ ActiveBody.cpp:399-410: DAMAGE_KILLPILOT on an ordinary vehicle sets
    // DISABLED_UNMANNED and setTeam(neutral default team); hull HP untouched.
    // An ordinary lethal hit kills without unmanning or changing owner.
    const TEST_NAME: &str = concat!(
        "object::body::active_body::death_flooded_tests::",
        "sniper_kill_pilot_unmans_and_neutralizes_but_ordinary_lethal_does_not"
    );
    if let crate::test_process::TestProcess::ParentVerified =
        crate::test_process::run_bounded(TEST_NAME, "GENERALS_SNIPER_UNMANNED_NEUTRAL_CHILD")
    {
        return;
    }
    use crate::player::{player_list, Player, PlayerType};
    use crate::team::Team;
    use std::sync::{Arc, RwLock};
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    let services = crate::system::engine_stores::new_world_services();
    game_engine::common::common_services::with_common_services(&common, || {
        crate::system::engine_stores::with_world_services(&services, || {
            let mut teams = Vec::new();
            for (index, team_id, neutral) in [(0, 0x5A1u32, false), (1, 0x5A2u32, true)] {
                let player = Arc::new(RwLock::new(Player::new(index)));
                if neutral {
                    player
                        .write()
                        .unwrap()
                        .set_player_type(PlayerType::Neutral, false);
                }
                let team = Arc::new(RwLock::new(Team::new(format!("Team{index}").into(), team_id)));
                team.write()
                    .unwrap()
                    .set_controlling_player_id(Some(index as u32));
                player.write().unwrap().set_default_team(Some(team.clone()));
                player_list().write().unwrap().add_player(player);
                teams.push(team);
            }
            OBJECT_REGISTRY.clear();
            let sniped = vehicle_with_contain(801, false, false, vec![]);
            let shot = vehicle_with_contain(802, false, false, vec![]);
            for veh in [&sniped, &shot] {
                veh.write()
                    .unwrap()
                    .set_team(Some(teams[0].clone()))
                    .unwrap();
                assert_eq!(veh.read().unwrap().get_team_id(), Some(0x5A1));
            }

            let mut body = ActiveBody::new_with_owner(ActiveBodyModuleData::default(), 801);
            let mut info =
                DamageInfo::with_simple(1.0, INVALID_ID, DamageType::KillPilot, DeathType::Normal);
            body.attempt_damage(&mut info).expect("killpilot");
            {
                let g = sniped.read().unwrap();
                assert!(g.is_disabled_by_type(crate::common::DisabledType::DisabledUnmanned));
                assert_eq!(
                    g.get_team_id(),
                    Some(0x5A2),
                    "sniped vehicle must go neutral"
                );
                assert!((g.get_health() - 100.0).abs() < 1e-3);
            }

            let mut body = ActiveBody::new_with_owner(ActiveBodyModuleData::default(), 802);
            let mut info = DamageInfo::with_simple(
                HUGE_DAMAGE_AMOUNT,
                INVALID_ID,
                DamageType::Explosion,
                DeathType::Normal,
            );
            let _ = body.attempt_damage(&mut info);
            {
                let g = shot.read().unwrap();
                assert!(!g.is_disabled_by_type(crate::common::DisabledType::DisabledUnmanned));
                assert_eq!(g.get_team_id(), Some(0x5A1), "ordinary lethal keeps owner");
            }
            OBJECT_REGISTRY.clear();
            // Object::drop runs the Core AI destructor tail; this fixture
            // binds only Main world services, so skip teardown.
            std::mem::forget((sniped, shot));
        })
    });
}

#[test]
fn kill_pilot_same_id_worlds_unman_only_the_bound_world() {
    // C++ ActiveBody.cpp:399-410 acts on the owning world's object only;
    // a same-ID vehicle in another world must stay manned.
    const TEST_NAME: &str = concat!(
        "object::body::active_body::death_flooded_tests::",
        "kill_pilot_same_id_worlds_unman_only_the_bound_world"
    );
    if let crate::test_process::TestProcess::ParentVerified =
        crate::test_process::run_bounded(TEST_NAME, "GENERALS_KILL_PILOT_SAME_ID_CHILD")
    {
        return;
    }
    let common = std::sync::Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        use crate::system::engine_stores::{with_active_stores, EngineStores};
        let a = std::sync::Arc::new(EngineStores::new_for_world());
        let b = std::sync::Arc::new(EngineStores::new_for_world());
        let veh_a = with_active_stores(&a, || vehicle_with_contain(901, false, false, vec![]));
        let veh_b = with_active_stores(&b, || vehicle_with_contain(901, false, false, vec![]));
        with_active_stores(&a, || {
            let mut body = ActiveBody::new_with_owner(ActiveBodyModuleData::default(), 901);
            let mut info =
                DamageInfo::with_simple(1.0, INVALID_ID, DamageType::KillPilot, DeathType::Normal);
            body.attempt_damage(&mut info).expect("killpilot");
        });
        assert!(veh_a
            .read()
            .unwrap()
            .is_disabled_by_type(crate::common::DisabledType::DisabledUnmanned));
        assert!(
            !veh_b
                .read()
                .unwrap()
                .is_disabled_by_type(crate::common::DisabledType::DisabledUnmanned),
            "same-ID vehicle in other world must stay manned"
        );
        std::mem::forget((veh_a, veh_b, a, b));
    });
}

#[test]
fn kill_pilot_destroys_moving_rider_change_bike() {
    const TEST_NAME: &str = concat!(
        "object::body::active_body::death_flooded_tests::",
        "kill_pilot_destroys_moving_rider_change_bike"
    );
    if let crate::test_process::TestProcess::ParentVerified =
        crate::test_process::run_bounded(TEST_NAME, "GENERALS_KILL_PILOT_MOVING_CHILD")
    {
        return;
    }

    // C++ ActiveBody.cpp:380-385: moving RiderChangeContain bike is killed.
    with_kill_pilot_services(|| {
        OBJECT_REGISTRY.clear();
        let bike = vehicle_with_contain(601, true, true, vec![602]);
        let rider = std::sync::Arc::new(std::sync::RwLock::new(Object::new_test(602, 50.0)));
        OBJECT_REGISTRY.register_object(602, &rider);

        let mut body = ActiveBody::new_with_owner(ActiveBodyModuleData::default(), 601);
        let mut info =
            DamageInfo::with_simple(1.0, INVALID_ID, DamageType::KillPilot, DeathType::Normal);
        body.attempt_damage(&mut info).expect("killpilot");

        let bike_g = bike.read().unwrap();
        assert!(
            bike_g.is_effectively_dead() || bike_g.get_health() <= 0.0,
            "moving combat bike must be destroyed (C++ obj->kill)"
        );
        assert!(!bike_g.is_disabled_by_type(crate::common::DisabledType::DisabledUnmanned));
        drop(bike_g);
        OBJECT_REGISTRY.clear();
        // Object::drop runs the Core AI destructor tail; skip teardown.
        std::mem::forget((bike, rider));
    });
}

#[test]
fn kill_pilot_kills_rider_on_stationary_bike() {
    const TEST_NAME: &str = concat!(
        "object::body::active_body::death_flooded_tests::",
        "kill_pilot_kills_rider_on_stationary_bike"
    );
    if let crate::test_process::TestProcess::ParentVerified =
        crate::test_process::run_bounded(TEST_NAME, "GENERALS_KILL_PILOT_STATIONARY_CHILD")
    {
        return;
    }

    // C++ ActiveBody.cpp:387-396: stationary bike evacuates + kills rider.
    with_kill_pilot_services(|| {
        OBJECT_REGISTRY.clear();
        let bike = vehicle_with_contain(701, true, false, vec![702]);
        let rider = std::sync::Arc::new(std::sync::RwLock::new(Object::new_test(702, 50.0)));
        OBJECT_REGISTRY.register_object(702, &rider);

        let mut body = ActiveBody::new_with_owner(ActiveBodyModuleData::default(), 701);
        let mut info =
            DamageInfo::with_simple(1.0, INVALID_ID, DamageType::KillPilot, DeathType::Normal);
        body.attempt_damage(&mut info).expect("killpilot");

        let bike_g = bike.read().unwrap();
        assert!(
            (bike_g.get_health() - 100.0).abs() < 1e-3,
            "stationary bike hull must survive KillPilot"
        );
        assert!(
            !bike_g.is_disabled_by_type(crate::common::DisabledType::DisabledUnmanned),
            "stationary bike is scuttled via rider evacuate, not UNMANNED"
        );
        drop(bike_g);
        let rider_g = rider.read().unwrap();
        assert!(
            rider_g.is_effectively_dead() || rider_g.get_health() <= 0.0,
            "stationary bike rider must be killed (C++ rider->kill)"
        );
        drop(rider_g);
        OBJECT_REGISTRY.clear();
        // Object::drop runs the Core AI destructor tail; skip teardown.
        std::mem::forget((bike, rider));
    });
}

#[test]
fn set_max_health_routes_through_internal_change_health() {
    // C++ ActiveBody::setMaxHealth (ActiveBody.cpp:873-922) uses
    // internalChangeHealth. Pre-fix wrote current_health directly,
    // skipping evaluateVisualCondition (UndeadBody second-life art)
    // and the 0-HP low cap.
    let mut module_data = ActiveBodyModuleData::default();
    module_data.max_health = 100.0;
    module_data.initial_health = 100.0;
    let mut body = ActiveBody::new(module_data);
    assert!(body.internal_change_health(-50.0).is_ok());
    assert_eq!(body.get_health(), 50.0);

    assert!(body
        .set_max_health(10.0, MaxHealthChangeType::AddCurrentHealthToo)
        .is_ok());
    assert_eq!(body.get_max_health(), 10.0);
    assert_eq!(
        body.get_health(),
        0.0,
        "ADD_CURRENT_HEALTH_TOO must go through internalChangeHealth low cap"
    );

    let mut module_data = ActiveBodyModuleData::default();
    module_data.max_health = 100.0;
    module_data.initial_health = 100.0;
    let mut body = ActiveBody::new(module_data);
    assert!(body.internal_change_health(-90.0).is_ok());
    assert_eq!(body.get_damage_state(), BodyDamageType::ReallyDamaged);
    assert!(body
        .set_max_health(25.0, MaxHealthChangeType::FullyHeal)
        .is_ok());
    assert_eq!(body.get_health(), 25.0);
    assert_eq!(body.get_previous_health(), 10.0);
    assert_eq!(body.get_damage_state(), BodyDamageType::Pristine);
}
