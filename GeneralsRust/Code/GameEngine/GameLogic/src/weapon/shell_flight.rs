//! Fixed-endpoint shell timing (DumbProjectileBehavior.cpp:340-431).
//! The delayed impact owns the endpoint. No per-frame path allocation is needed.

use super::{WeaponTemplate, bezier::BezierSegment};
use crate::object::ObjectError;
use crate::system::engine_stores::WorldServices;
use game_engine::common::thing::module::{CapturedModuleData, ModuleData};
use generals_sim::combat::projectile_lifecycle::{
    ProjectileLifecycle, optional_percent, optional_real, optional_velocity_per_frame,
    parse_dumb_projectile_lifecycle,
};
use generals_sim::object::dumb_projectile_behavior::DumbProjectileBehaviorModuleData as Shell;
use generals_sim::terrain::{MAP_XY_FACTOR, TerrainHeightMap};
use generals_sim::weapon::{WeaponSpeedScalingFacts, center_distance_2d, scaled_weapon_speed};
use glam::Vec3;

pub(super) fn travel_frames(
    world: &WorldServices,
    rule: &WeaponTemplate,
    from: Vec3,
    to: Vec3,
) -> Result<u32, ObjectError> {
    let name = rule.projectile_name.trim();
    let failed =
        |reason: &str| ObjectError::WeaponFireFailed(format!("projectile {name}: {reason}"));
    let template = world
        .common()
        .thing_factory
        .try_lock()
        .ok_or(ObjectError::InvalidState)?
        .as_ref()
        .and_then(|factory| factory.find_effective_template(name))
        .ok_or_else(|| failed("missing template"))?;
    let module = template
        .get_behavior_module_info()
        .iter()
        .find(|entry| {
            entry
                .name
                .as_str()
                .eq_ignore_ascii_case("DumbProjectileBehavior")
        })
        .ok_or_else(|| failed("expected an authored DumbProjectileBehavior"))?;
    let shell = shell_profile(&*module.data.read()).ok_or_else(|| failed("invalid shell data"))?;
    if shell.flight_path_adjust_dist_per_frame != 0.0 {
        return Err(failed("target tracking requires live flight"));
    }
    let speed = scaled_weapon_speed(WeaponSpeedScalingFacts {
        weapon_speed: rule.weapon_speed,
        min_weapon_speed: rule.min_weapon_speed,
        scale_weapon_speed: rule.is_scale_weapon_speed,
        unmodified_attack_range: rule.attack_range,
        authored_minimum_attack_range: rule.minimum_attack_range,
        center_range: center_distance_2d((from.x, from.y), (to.x, to.y)),
    });
    if !speed.is_finite() || speed <= 0.0 {
        return Err(failed("invalid launch speed"));
    }
    if !from.distance(to).is_finite() {
        return Err(ObjectError::TargetInvalid);
    }
    let highest = {
        let terrain = world
            .terrain()
            .try_read()
            .map_err(|_| ObjectError::InvalidState)?;
        terrain_high(terrain.height_map(), from, to)
    };
    let arc = BezierSegment::create_projectile_arc(
        from,
        to,
        shell.first_height,
        shell.second_height,
        shell.first_percent_indent,
        shell.second_percent_indent,
        highest,
    );
    let frames = (arc.get_approximate_length() / speed).ceil();
    if !frames.is_finite() || frames >= u32::MAX as f32 {
        return Err(failed("invalid flight duration"));
    }
    let frames = frames as u32;
    if frames > shell.max_lifespan {
        return Err(failed("in-flight expiry requires live flight"));
    }
    Ok(frames)
}

// Standalone INI loads retain the original fields when no receiving module
// catalog is installed. Use Sim's field readers, including velocity units.
fn shell_profile(data: &dyn ModuleData) -> Option<Shell> {
    if let Some(typed) = data.as_any().downcast_ref::<Shell>() {
        return Some(typed.clone());
    }
    let fields = data.as_any().downcast_ref::<CapturedModuleData>()?;
    let ProjectileLifecycle::DumbProjectile {
        max_lifespan_frames,
        ..
    } = parse_dumb_projectile_lifecycle(fields)?
    else {
        return None;
    };
    Some(Shell {
        max_lifespan: max_lifespan_frames,
        first_height: optional_real(fields, "FirstHeight")?.unwrap_or_default(),
        second_height: optional_real(fields, "SecondHeight")?.unwrap_or_default(),
        first_percent_indent: optional_percent(fields, "FirstPercentIndent")?.unwrap_or_default(),
        second_percent_indent: optional_percent(fields, "SecondPercentIndent")?.unwrap_or_default(),
        flight_path_adjust_dist_per_frame: optional_velocity_per_frame(
            fields,
            "FlightPathAdjustDistPerSecond",
        )?
        .unwrap_or_default(),
        ..Default::default()
    })
}

// Sample this world's terrain at map spacing. Bound the walk by the grid
// dimensions even when the target lies outside the map.
fn terrain_high(map: &TerrainHeightMap, from: Vec3, to: Vec3) -> f32 {
    let baseline = from.z.max(to.z);
    if !map.has_height_map() || map.vertical_range().1 <= baseline {
        return baseline;
    }
    let (width, height) = map.extents();
    let span = (to - from).truncate().abs().max_element();
    let steps = ((span / MAP_XY_FACTOR).ceil() as i32).clamp(1, width.max(height));
    (0..=steps).fold(baseline, |high, step| {
        let p = from.lerp(to, step as f32 / steps as f32);
        high.max(map.get_ground_height(p.x, p.y, None))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contain_module_overrides::register_native_module_data_catalog;
    use game_engine::common::name_key_generator::NameKeyNamespace;
    use game_engine::common::thing::{module_factory::ModuleFactory, thing_factory::ThingFactory};

    fn shell_world(fields: &str) -> WorldServices {
        let world = WorldServices::new_for_world();
        let mut catalog = ModuleFactory::new_receiving(NameKeyNamespace::new());
        register_native_module_data_catalog(&mut catalog).unwrap();
        let mut templates = ThingFactory::new();
        let ini = format!(
            "Object Shell\n Behavior = DumbProjectileBehavior ModuleTag_Flight\n{fields}\n End\nEnd\n"
        );
        assert_eq!(
            templates.load_ini_text_with_module_factory(&ini, &mut catalog),
            1
        );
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
        let flat = shell_world(" FirstHeight = 0");
        let raised = shell_world(" FirstHeight = 100\n SecondHeight = 100");
        let mut rule = weapon();
        let end = Vec3::new(60.0, 80.0, 0.0);
        let duration =
            |world, rule: &WeaponTemplate| travel_frames(world, rule, Vec3::ZERO, end).unwrap();
        assert_eq!(duration(&flat, &rule), 10);
        assert!(duration(&raised, &rule) > 10);
        rule.attack_range = 200.0;
        rule.minimum_attack_range = 0.0;
        rule.min_weapon_speed = 2.0;
        rule.is_scale_weapon_speed = true;
        assert_eq!(duration(&flat, &rule), 17);
    }

    #[test]
    fn a_ridge_changes_the_duration_and_premature_expiry_is_rejected() {
        let world = shell_world(" FirstHeight = 0");
        let mut rule = weapon();
        let end = Vec3::X * (4.0 * MAP_XY_FACTOR);
        let launch = |rule: &WeaponTemplate| travel_frames(&world, rule, Vec3::ZERO, end);
        let flat = launch(&rule).unwrap();
        world
            .terrain()
            .write()
            .unwrap()
            .height_map_mut()
            .admit(5, 1, 0, vec![0, 0, 160, 0, 0])
            .unwrap();
        assert!(launch(&rule).unwrap() > flat);
        rule.weapon_speed = 0.01;
        assert!(launch(&rule).unwrap_err().to_string().contains("expiry"));
        rule.weapon_speed = 0.0;
        assert!(launch(&rule).unwrap_err().to_string().contains("speed"));
    }

    #[test]
    fn unsupported_launches_cannot_become_instant_hits() {
        let world = shell_world(" FlightPathAdjustDistPerSecond = 30");
        let mut rule = weapon();
        let launch = |rule: &WeaponTemplate| travel_frames(&world, rule, Vec3::ZERO, Vec3::X);
        assert!(launch(&rule).unwrap_err().to_string().contains("tracking"));
        rule.projectile_name = "Unknown".into();
        assert!(
            launch(&rule)
                .unwrap_err()
                .to_string()
                .contains("missing template")
        );
    }
}
