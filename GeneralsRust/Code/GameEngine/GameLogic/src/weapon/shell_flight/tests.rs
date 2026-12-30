use super::*;
use crate::contain_module_overrides::register_native_module_data_catalog;
use game_engine::common::name_key_generator::NameKeyNamespace;
use game_engine::common::thing::{module_factory::ModuleFactory, thing_factory::ThingFactory};

fn world_with(class: &str, fields: &str, typed: bool) -> WorldServices {
    let world = WorldServices::new_for_world();
    let mut templates = ThingFactory::new();
    let ini = format!("Object Shell\n Behavior = {class} ModuleTag_Flight\n{fields}\n End\nEnd\n");
    let count = if typed {
        let mut catalog = ModuleFactory::new_receiving(NameKeyNamespace::new());
        register_native_module_data_catalog(&mut catalog).unwrap();
        templates.load_ini_text_with_module_factory(&ini, &mut catalog)
    } else {
        templates.load_ini_text(&ini)
    };
    assert_eq!(count, 1);
    *world.common().thing_factory.lock() = Some(templates);
    world
}

fn weapon() -> WeaponTemplate {
    let mut rule = WeaponTemplate::new("Artillery".into());
    rule.projectile_name = "Shell".into();
    rule.weapon_speed = 10.0;
    rule
}

#[test]
fn shell_uses_world_arc_and_scaled_speed_in_logic_frames() {
    let flat = world_with("DumbProjectileBehavior", " FirstHeight = 0", true);
    let raised = world_with(
        "DumbProjectileBehavior",
        " FirstHeight = 100\n SecondHeight = 100",
        true,
    );
    let mut rule = weapon();
    let end = Vec3::new(60.0, 80.0, 0.0);
    let duration = |world, rule: &WeaponTemplate| {
        Flight::launch(world, rule, Vec3::ZERO, end)
            .unwrap()
            .state
            .path_segments
    };
    assert_eq!(duration(&flat, &rule), 10);
    assert!(duration(&raised, &rule) > 10);
    rule.attack_range = 200.0;
    rule.minimum_attack_range = 0.0;
    rule.min_weapon_speed = 2.0;
    rule.is_scale_weapon_speed = true;
    assert_eq!(duration(&flat, &rule), 17);
}

#[test]
fn a_ridge_lifts_the_shell_and_expiry_detonates_at_its_current_pose() {
    let world = world_with("DumbProjectileBehavior", " MaxLifespan = 50", true);
    let rule = weapon();
    let end = Vec3::Y * (4.0 * MAP_XY_FACTOR);
    world
        .terrain()
        .write()
        .unwrap()
        .height_map_mut()
        .admit(1, 5, 0, vec![0, 0, 160, 0, 0])
        .unwrap();
    let mut shot = Flight::launch(&world, &rule, Vec3::ZERO, end).unwrap();
    assert!(shot.state.path_segments > 4);
    assert_eq!(shot.advance(&world, None).unwrap(), Step::Flying);
    let point = shot.position();
    assert!(point.z > 0.0 && point.y < end.y);
    assert_eq!(
        shot.advance(&world, None).unwrap(),
        Step::Detonate {
            point,
            retain: false
        }
    );
}

#[test]
fn moving_shell_rebuilds_only_the_remaining_course_without_extending_the_deadline() {
    let world = world_with(
        "DumbProjectileBehavior",
        " FlightPathAdjustDistPerSecond = 30",
        true,
    );
    let mut shot = Flight::launch(&world, &weapon(), Vec3::ZERO, Vec3::X * 50.0).unwrap();
    let goal = Some(Vec3::new(50.0, 30.0, 0.0));
    for _ in 0..4 {
        assert_eq!(shot.advance(&world, goal).unwrap(), Step::Flying);
    }
    let Step::Detonate {
        point,
        retain: false,
    } = shot.advance(&world, goal).unwrap()
    else {
        panic!("no shell impact")
    };
    assert!(
        point.distance(Vec3::new(50.0, 4.0, 0.0)) < 0.001,
        "{point:?}"
    );
}

#[test]
fn fuel_expiry_wins_over_target_loss_and_retires_after_one_impact() {
    for typed in [true, false] {
        let world = world_with(
            "MissileAIUpdate",
            " IgnitionDelay = 50\n FuelLifetime = 50\n DetonateOnNoFuel = Yes\n KillSelfDelay = 50\n TryToFollowTarget = Yes",
            typed,
        );
        let end = Vec3::X * 200.0;
        let mut shot = Flight::launch(&world, &weapon(), Vec3::ZERO, end).unwrap();
        shot.set_object_goal();
        assert_eq!(shot.advance(&world, Some(end)).unwrap(), Step::Flying);
        assert_eq!(shot.position(), Vec3::ZERO);
        for _ in 0..2 {
            assert_eq!(shot.advance(&world, Some(end)).unwrap(), Step::Flying);
        }
        let point = shot.position();
        assert!(point.x > 0.0 && point.x < end.x);
        assert_eq!(
            shot.advance(&world, None).unwrap(),
            Step::Detonate {
                point,
                retain: true
            }
        );
        assert_eq!(shot.advance(&world, None).unwrap(), Step::Flying);
        assert_eq!(shot.advance(&world, None).unwrap(), Step::Retire);
    }
}

#[test]
fn missile_follows_a_live_goal_and_quietly_retires_after_losing_it() {
    let world = world_with(
        "MissileAIUpdate",
        " TryToFollowTarget = Yes\n KillSelfDelay = 1",
        true,
    );
    let mut shot = Flight::launch(&world, &weapon(), Vec3::ZERO, Vec3::X * 200.0).unwrap();
    shot.set_object_goal();
    let moved = Vec3::new(120.0, 70.0, 35.0);
    assert_eq!(shot.advance(&world, Some(moved)).unwrap(), Step::Flying);
    assert!(shot.position().y > shot.position().z && shot.position().z > 0.0);
    assert_eq!(shot.advance(&world, None).unwrap(), Step::Flying);
    assert_eq!(shot.advance(&world, None).unwrap(), Step::Retire);
}

#[test]
fn unsupported_launches_cannot_become_instant_hits() {
    let world = world_with("DumbProjectileBehavior", " FirstHeight = 0", true);
    let mut rule = weapon();
    rule.weapon_speed = 0.0;
    assert!(Flight::launch(&world, &rule, Vec3::ZERO, Vec3::X).is_err());
    rule.projectile_name = "Unknown".into();
    assert!(
        Flight::launch(&world, &rule, Vec3::ZERO, Vec3::X)
            .unwrap_err()
            .to_string()
            .contains("missing template")
    );
}
