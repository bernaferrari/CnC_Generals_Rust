//! Freeze the receiving world's flight rules at launch. The typed catalog
//! stores velocities per frame. The compatibility INI contains raw text.

use super::*;
use game_engine::common::thing::module::{CapturedModuleData, ModuleData};
use generals_sim::combat::projectile_flight::{
    DumbProjectileFlight, MissileFlight, parse_dumb_flight, parse_missile_flight,
};
use generals_sim::combat::projectile_lifecycle::{
    optional_bool, optional_velocity_per_frame, parse_dumb_projectile_lifecycle,
    parse_missile_lifecycle,
};
use generals_sim::object::dumb_projectile_behavior::DumbProjectileBehaviorModuleData;
use generals_sim::object::missile_ai_update::MissileAIUpdateModuleData;

pub(super) struct Profile {
    pub flight: ProjectileFlight,
    pub lifetime: ProjectileLifecycle,
    pub initial_speed: f32,
}

impl Profile {
    pub fn resolve(world: &WorldServices, rule: &WeaponTemplate) -> Result<Self, ObjectError> {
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
        for module in template.get_behavior_module_info().iter() {
            let class = module.name.as_str();
            let missile = class.eq_ignore_ascii_case("MissileAIUpdate");
            if missile || class.eq_ignore_ascii_case("DumbProjectileBehavior") {
                return Self::parse(&*module.data.read(), missile, rule.weapon_speed)
                    .ok_or_else(|| failed("invalid projectile behavior"));
            }
        }
        Err(failed("no projectile behavior"))
    }

    fn parse(data: &dyn ModuleData, missile: bool, weapon_speed: f32) -> Option<Self> {
        let data = data.as_any();
        if let Some(shell) = data.downcast_ref::<DumbProjectileBehaviorModuleData>() {
            return Some(Self {
                flight: ProjectileFlight::Dumb(DumbProjectileFlight {
                    first_height: shell.first_height,
                    second_height: shell.second_height,
                    first_percent_indent: shell.first_percent_indent,
                    second_percent_indent: shell.second_percent_indent,
                    flight_path_adjust_per_frame: shell.flight_path_adjust_dist_per_frame,
                    ..Default::default()
                }),
                lifetime: ProjectileLifecycle::DumbProjectile {
                    max_lifespan_frames: shell.max_lifespan,
                    detonate_calls_kill: shell.detonate_calls_kill,
                },
                initial_speed: 0.0,
            });
        }
        if let Some(missile) = data.downcast_ref::<MissileAIUpdateModuleData>() {
            return Some(Self {
                flight: ProjectileFlight::Missile(MissileFlight {
                    ignition_delay_frames: missile.ignition_delay,
                    lock_distance: missile.lock_distance,
                    ..Default::default()
                }),
                lifetime: ProjectileLifecycle::Missile {
                    try_to_follow_target: missile.try_to_follow_target,
                    fuel_lifetime_frames: missile.fuel_lifetime,
                    detonate_on_no_fuel: missile.detonate_on_no_fuel,
                    detonate_calls_kill: missile.detonate_calls_kill,
                    kill_self_delay_frames: missile.kill_self_delay,
                },
                initial_speed: if missile.use_weapon_speed {
                    weapon_speed
                } else {
                    missile.initial_velocity
                },
            });
        }
        let fields = data.downcast_ref::<CapturedModuleData>()?;
        Some(if missile {
            Self {
                flight: ProjectileFlight::Missile(parse_missile_flight(fields)),
                lifetime: parse_missile_lifecycle(fields)?,
                initial_speed: if optional_bool(fields, "UseWeaponSpeed")?.unwrap_or(false) {
                    weapon_speed
                } else {
                    optional_velocity_per_frame(fields, "InitialVelocity")?.unwrap_or_default()
                },
            }
        } else {
            Self {
                flight: ProjectileFlight::Dumb(parse_dumb_flight(fields)),
                lifetime: parse_dumb_projectile_lifecycle(fields)?,
                initial_speed: 0.0,
            }
        })
    }
}
