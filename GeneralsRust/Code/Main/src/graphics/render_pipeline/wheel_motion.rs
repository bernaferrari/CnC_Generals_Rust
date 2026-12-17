//! Wheel articulation from the same interpolated chassis and frozen ground
//! that the player sees. No second vehicle simulation or per-model profiles.
use super::{Mat4, ObjectID, Vec3};
use crate::presentation_frame::PresentationFrame;
use game_engine::common::fast_hash::FxHashMap;

#[derive(Default)]
pub(super) struct Wheels {
    hubs: FxHashMap<(ObjectID, u32, usize), Hub>,
}

struct Hub {
    position: Vec3,
    forward: Vec3,
    roll: f32,
    steer: f32,
    lift: f32,
    generation: u64,
    seen: bool,
}

pub(super) struct Chassis {
    pub root: Mat4,
    pub rear: f32,
    pub front: f32,
    pub generation: u64,
    pub dt: f32,
}

impl Wheels {
    pub(super) fn begin_draw(&mut self) {
        self.hubs.retain(|_, hub| std::mem::take(&mut hub.seen));
    }

    pub(super) fn articulate(
        &mut self,
        key: (ObjectID, u32, usize),
        chassis: &Chassis,
        local: Mat4,
        radius: f32,
        frame: Option<&PresentationFrame>,
    ) -> Mat4 {
        let pose = chassis.root * local;
        let position = pose.w_axis.truncate();
        let forward = chassis.root.x_axis.truncate().normalize_or_zero();
        let scale = chassis.root.y_axis.truncate().length();
        let radius = radius * scale;
        if !position.is_finite() || !radius.is_finite() || radius < 0.01 || forward == Vec3::ZERO {
            return local;
        }
        let mut steer_limit = 0.57_f32;
        let mut stroke = radius * 0.33;
        let mut ground: Option<f32> = None;
        #[cfg(feature = "game_client")]
        if let Some(frame) = frame
            && let Some(object) = frame.host_physics_visuals.objects.get(&key.0)
            && object.generation == chassis.generation
        {
            use game_client::physics_visual::PhysicsVisualAppearance::*;
            let facts = &object.facts;
            let params = facts.params;
            if !matches!(facts.appearance, WheelsFour | Motorcycle | Treads) {
                return local;
            }
            if facts.appearance == Treads {
                steer_limit = 0.;
            } else if params.wheel_turn_angle.abs() > 0.01 {
                steer_limit = params.wheel_turn_angle.abs().min(0.75);
            }
            if params.max_wheel_extension.abs() > 0.01 {
                stroke = stroke.min(params.max_wheel_extension.abs());
            }
            // A deck is its own floor. Never pull a wheel down to terrain
            // beneath a bridge, or push a jumping vehicle up a cliff.
            if facts.body.significantly_above_terrain {
                ground = Some(position.y - radius - stroke);
            } else if object.layer == 0 && !facts.object_disabled_held {
                ground = frame
                    .world_env
                    .sample_gameplay_terrain_height(position.x, position.z);
            }
        }
        let target = contact_lift(position.y, radius, stroke, ground);
        let start = || Hub {
            position,
            forward,
            roll: 0.,
            steer: 0.,
            lift: target,
            generation: chassis.generation,
            seen: true,
        };
        let hub = self.hubs.entry(key).or_insert_with(start);
        if hub.generation != chassis.generation
            || hub.position.distance_squared(position) > (radius * 6.).powi(2)
        {
            *hub = start();
        }
        hub.seen = true;
        if chassis.dt > 0. {
            let travel = position - hub.position;
            let mean = (forward + hub.forward).normalize_or_zero();
            let advance = travel.dot(mean);
            // Curvature at each hub accounts for inside/outside turn radii.
            // A signed distance also reverses steering when backing up.
            let span = chassis.front - chassis.rear;
            let axle = local.w_axis.x - chassis.rear;
            let turn = hub.forward.cross(forward).y;
            let desired = if axle > span * 0.75 && advance.abs() > radius * 0.0001 {
                let wheelbase = axle * chassis.root.x_axis.truncate().length();
                (turn * wheelbase / advance)
                    .atan()
                    .clamp(-steer_limit, steer_limit)
            } else {
                0.
            };
            let response = |rate: f32| 1. - (-rate * chassis.dt).exp();
            hub.steer += (desired - hub.steer) * response(13.);
            // A bump pushes the tire up immediately. Let it extend more
            // slowly on the far side, without clipping into the upslope.
            hub.lift = (hub.lift + (target - hub.lift) * response(24.)).max(target);
            hub.roll = (hub.roll - advance / radius) % std::f32::consts::TAU;
            hub.position = position;
            hub.forward = forward;
        }
        // Spin around the chassis axle, preserving the authored mesh basis.
        // Some trucks export opposite sides with different local axes.
        let mut basis = local;
        basis.w_axis = glam::Vec4::W;
        let mut result = Mat4::from_rotation_y(hub.steer) * Mat4::from_rotation_z(hub.roll) * basis;
        result.w_axis = local.w_axis;
        result.w_axis.y += hub.lift / scale;
        result
    }
}

// Source bounds are Z-up. Use the hub as the pivot, including dual tires
// whose geometry extends farther inward on one side of that pivot.
pub(super) fn fit(mut local: Mat4, min: Vec3, max: Vec3) -> Option<(Mat4, f32)> {
    let center = (min + max) * 0.5;
    let offset = local.transform_vector3(Vec3::new(center.x, center.z, center.y));
    let half = (max - min) * 0.5;
    let axes = [
        local.x_axis * half.x,
        local.y_axis * half.z,
        local.z_axis * half.y,
    ];
    let extent = |i: usize| axes.iter().map(|v| v[i] * v[i]).sum::<f32>().sqrt();
    let (x, y) = (extent(0), extent(1));
    // Reject merged bodywork masquerading as a wheel. Low-poly tires
    // can have fewer than eight sides, so allow modest eccentricity.
    let r = x.max(y);
    if !(r > 0.01 && x.min(y) >= 0.75 * r && offset.x.hypot(offset.y) < 0.25 * r) {
        return None;
    }
    // Wide, single tires authored almost flush with the body need clearance
    // for their inside shoulder to sweep past the fender. Keep the outside
    // track fixed and fit once in bind space, never resize while turning.
    let half_width = extent(2);
    let side = local.w_axis.z;
    if half_width > 0.68 * r && side.abs() > r && offset.z.abs() < 0.1 * r {
        let width = (0.68 * r).max(half_width * 0.8);
        let ratio = width / half_width;
        local.x_axis.z *= ratio;
        local.y_axis.z *= ratio;
        local.z_axis.z *= ratio;
        local.w_axis.z += side.signum() * (half_width - width) + offset.z * (1. - ratio);
    }
    Some((local, r))
}

pub(super) fn tire(name: &str) -> bool {
    let leaf = name.rsplit('.').next().unwrap_or(name);
    ["TIRE", "WHEEL", "WHEELS"].into_iter().any(|prefix| {
        leaf.get(..prefix.len())
            .is_some_and(|part| part.eq_ignore_ascii_case(prefix))
            && leaf.len() > prefix.len()
            && leaf[prefix.len()..].bytes().all(|b| b.is_ascii_digit())
    })
}

fn contact_lift(height: f32, radius: f32, stroke: f32, ground: Option<f32>) -> f32 {
    ground
        .filter(|y| y.is_finite())
        .map_or(0., |y| (y + radius - height).clamp(-stroke, stroke))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig() -> Chassis {
        Chassis {
            root: Mat4::IDENTITY,
            rear: -3.,
            front: 3.,
            generation: 1,
            dt: 1. / 60.,
        }
    }

    #[test]
    fn wheel_roll_follows_scaled_hub_motion_and_stops_on_rest() {
        let mut wheels = Wheels::default();
        let mut sample = |x, y| {
            let root =
                Mat4::from_translation(Vec3::new(x, y, 0.)) * Mat4::from_scale(Vec3::splat(2.));
            wheels.articulate(
                (ObjectID(1), 0, 0),
                &Chassis { root, ..rig() },
                Mat4::IDENTITY,
                2.,
                None,
            )
        };
        assert_eq!(sample(0., 0.), Mat4::IDENTITY);
        let rolled = sample(4., 0.);
        assert_eq!(rolled, Mat4::from_rotation_z(-1.));
        assert_eq!(sample(4., 0.), rolled);
        assert_eq!(sample(4., 1.), rolled);
        assert_eq!(sample(0., 1.), Mat4::IDENTITY);
        assert_eq!(sample(500., 1.), Mat4::IDENTITY);
        assert!(tire("TIRE04") && tire("truck.Wheel07") && tire("tire00"));
        assert!(tire("WHEELS04"));
        assert!(!tire("TIREFX01"));
    }

    #[test]
    fn front_steers_into_the_curve_rear_stays_fixed_and_reverse_changes_sign() {
        for dx in [1., -1.] {
            let mut wheels = Wheels::default();
            let mut car = rig();
            for idx in 0..2 {
                let key = (ObjectID(1), 0, idx);
                let local = Mat4::from_translation(Vec3::X * [car.front, car.rear][idx]);
                car.root = Mat4::IDENTITY;
                wheels.articulate(key, &car, local, 1., None);
                car.root = Mat4::from_translation(Vec3::X * dx) * Mat4::from_rotation_y(0.07);
                let result = wheels.articulate(key, &car, local, 1., None);
                assert_eq!(result.w_axis, local.w_axis);
                if idx == 0 {
                    assert!(result.z_axis.x * dx > 0.);
                } else {
                    assert_eq!(result.z_axis.x, 0.);
                }
                car.dt = 0.;
                assert_eq!(result, wheels.articulate(key, &car, local, 1., None));
                car.dt = 1. / 60.;
                car.generation += 1;
                assert_eq!(local, wheels.articulate(key, &car, local, 1., None));
            }
        }
    }

    #[test]
    fn rotated_dual_tires_turn_about_the_chassis_axle_without_orbiting() {
        let basis = Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let min = Vec3::new(-3., -3., -1.);
        let max = Vec3::new(3., 3., 3.);
        assert_eq!(fit(basis, min, max), Some((basis, 3.)));
        assert_eq!(fit(Mat4::IDENTITY, min, max), None);
        let mut wheels = Wheels::default();
        let mut car = rig();
        let key = (ObjectID(1), 0, 0);
        wheels.articulate(key, &car, basis, 3., None);
        car.root = Mat4::from_translation(Vec3::X * 3.);
        let pose = wheels.articulate(key, &car, basis, 3., None);
        assert!(pose.abs_diff_eq(Mat4::from_rotation_z(-1.) * basis, 1e-5));
    }

    #[test]
    fn wide_tires_clear_the_body_at_lock_without_widening_the_track_at_rest() {
        let half = Vec3::new(3.32, 2.86, 3.32);
        for side in [-1., 1.] {
            let local = Mat4::from_translation(Vec3::Z * (side * 7.1));
            let (fit, radius) = fit(local, -half, half).unwrap();
            let width = half.y * fit.z_axis.z;
            assert!((fit.w_axis.z.abs() + width - (7.1 + half.y)).abs() < 1e-5);
            let lock = 30_f32.to_radians();
            let inner = fit.w_axis.z.abs() - radius * lock.sin() - width * lock.cos();
            assert!(inner > 3.7);
        }
    }

    #[test]
    fn suspension_compresses_and_droops_only_within_its_travel() {
        assert_eq!(contact_lift(3., 3., 1., Some(0.5)), 0.5);
        assert_eq!(contact_lift(3., 3., 1., Some(-0.5)), -0.5);
        assert_eq!(contact_lift(3., 3., 1., Some(90.)), 1.);
        assert_eq!(contact_lift(3., 3., 1., Some(-90.)), -1.);
        assert_eq!(contact_lift(3., 3., 1., None), 0.);
    }
}
