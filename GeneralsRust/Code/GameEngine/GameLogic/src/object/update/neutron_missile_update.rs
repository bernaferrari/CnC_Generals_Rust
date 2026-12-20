// NeutronMissileUpdate - Implementation of missile behavior
// Author: Michael S. Booth, December 2001
// Ported to Rust

use crate::object::drawable::DrawableArcExt;
use crate::player::ThePlayerList;
use crate::prelude::*;
use game_engine::common::ini::INI;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module, ModuleData as EngineModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType, Object as ModuleObject,
    Thing as ModuleThing,
};
use log::warn;
use std::sync::Arc;

const STRAIGHT_DOWN_SLOW_FACTOR: f32 = 0.5;

pub use generals_sim::object::neutron_missile_update::NeutronMissileUpdateModuleData;

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MissileStateType {
    PreLaunch,
    Launch,
    Attack,
    Dead,
}

#[derive(Debug, Clone)]
pub struct NeutronMissileUpdate {
    thing: ThingId,
    module_data: ModuleDataHandle,
    module_name_key: NameKeyType,
    state: MissileStateType,
    next_call_frame_and_phase: UnsignedInt,
    target_pos: Coord3D,
    intermed_pos: Coord3D,
    launcher_id: ObjectId,
    attach_wslot: WeaponSlotType,
    attach_specific_barrel_to_use: i32,
    accel: Coord3D,
    vel: Coord3D,
    state_timestamp: u32,
    is_launched: bool,
    is_armed: bool,
    no_turn_dist_left: f32,
    reached_intermediate_pos: bool,
    frame_at_launch: u32,
    height_at_launch: f32,
    exhaust_sys_tmpl: Option<AsciiString>,
    delivery_decal: RadiusDecal,
}

impl NeutronMissileUpdate {
    pub fn new(
        thing: ThingId,
        module_data: ModuleDataHandle,
        module_name: &AsciiString,
    ) -> Self {
        let initial_dist = {
            let data = module_data.read();
            data.as_any().downcast_ref::<NeutronMissileUpdateModuleData>().expect("invalid NeutronMissileUpdate data").initial_dist
        };
        Self {
            thing,
            module_name_key: NameKeyGenerator::name_to_key(module_name.as_str()),
            no_turn_dist_left: initial_dist,
            reached_intermediate_pos: true,
            module_data,
            target_pos: Coord3D::origin(),
            intermed_pos: Coord3D::origin(),
            accel: Coord3D::origin(),
            vel: Coord3D::origin(),
            state: MissileStateType::PreLaunch,
            next_call_frame_and_phase: 0,
            state_timestamp: TheGameLogic::get_frame(),
            is_armed: false,
            is_launched: false,
            launcher_id: INVALID_OBJECT_ID,
            attach_wslot: WeaponSlotType::Primary,
            attach_specific_barrel_to_use: 0,
            height_at_launch: 0.0,
            frame_at_launch: 0,
            exhaust_sys_tmpl: None,
            delivery_decal: RadiusDecal::new(Coord3D::origin(), 0.0),
        }
    }

    fn data(&self) -> parking_lot::MappedRwLockReadGuard<'_, NeutronMissileUpdateModuleData> {
        game_engine::common::thing::module::ModuleDataGuard::map(self.module_data.read(), |data| {
            data.as_any().downcast_ref::<NeutronMissileUpdateModuleData>().expect("invalid NeutronMissileUpdate data")
        })
    }

    pub fn projectile_launch_at_object_or_position(
        &mut self,
        victim: Option<&Object>,
        victim_pos: Option<&Coord3D>,
        launcher: Option<&Object>,
        wslot: WeaponSlotType,
        specific_barrel_to_use: i32,
        det_weap: Option<&WeaponTemplate>,
        exhaust_sys_override: Option<AsciiString>,
    ) {
        debug_assert!(specific_barrel_to_use >= 0);

        self.launcher_id = launcher.map(|l| l.id()).unwrap_or(INVALID_OBJECT_ID);
        self.attach_wslot = wslot;
        self.attach_specific_barrel_to_use = specific_barrel_to_use;

        self.vel = Coord3D::origin();
        if let Some(launcher_obj) = launcher {
            if let Some(phys) = launcher_obj.get_physics() {
                self.vel = phys.get_velocity();
            }
        }

        self.projectile_fire_at_object_or_position(
            victim,
            victim_pos,
            det_weap,
            exhaust_sys_override,
        );
    }

    fn projectile_fire_at_object_or_position(
        &mut self,
        victim: Option<&Object>,
        victim_pos: Option<&Coord3D>,
        _det_weap: Option<&WeaponTemplate>,
        exhaust_sys_override: Option<AsciiString>,
    ) {
        self.exhaust_sys_tmpl = exhaust_sys_override;

        self.state = MissileStateType::Launch;
        self.state_timestamp = TheGameLogic::get_frame();
        let (target_above, decal_template, decal_radius) = {
            let data = self.data();
            (data.target_from_directly_above, data.delivery_decal_template.clone(), data.delivery_decal_radius)
        };

        if let Some(victim_obj) = victim {
            self.target_pos = *victim_obj.get_position();
            self.intermed_pos = self.target_pos;
            self.intermed_pos.z += target_above;
        } else if let Some(pos) = victim_pos {
            self.target_pos = *pos;
            self.intermed_pos = self.target_pos;
            self.intermed_pos.z += target_above;
        }

        // Create delivery decal (radius override matches C++)
        self.delivery_decal.clear();
        let owner_index = TheGameLogic::find_object_by_id(self.thing).and_then(|obj_arc| {
            let obj = obj_arc.read().ok()?;
            let player = obj.get_controlling_player()?;
            let player_guard = player.read().ok()?;
            Some(player_guard.get_player_index())
        });
        let __player_list_arc = ThePlayerList();
            let local_index = __player_list_arc.read()
            .ok()
            .map(|list| list.get_local_player_index());
        let allow_decal = if decal_template.only_visible_to_owning_player
        {
            matches!((local_index, owner_index), (Some(local), Some(owner)) if local == owner)
        } else {
            true
        };
        if allow_decal {
            let mut decal =
                RadiusDecal::from_template_with_radius(&decal_template, self.target_pos, decal_radius);
            if !decal.is_empty() {
                if decal_template.color == 0 {
                    if let (Some(owner), Ok(list)) = (owner_index, ThePlayerList().read()) {
                        if let Some(player) = list.get_player(owner).and_then(|p| p.read().ok()) {
                            decal.set_player_color(player.get_player_color());
                        }
                    }
                }
                self.delivery_decal = decal;
            }
        }
    }

    fn do_launch(&mut self, ctx: &mut UpdateContext<'_>) {
        if !self.is_launched {
            let Some(launcher) = ctx.game_logic.find_object(self.launcher_id) else {
                // If our launch vehicle is gone, destroy ourselves
                self.launcher_id = INVALID_OBJECT_ID;
                if let Some(object) = ctx.game_logic.find_object(self.thing) {
                    ctx.game_logic.destroy_object(object.id());
                }
                return;
            };

            // Get launch offset from drawable
            let attach_transform = if let Some(drawable) = launcher.get_drawable() {
                let launch = drawable.get_projectile_launch_offset(
                    self.attach_wslot,
                    self.attach_specific_barrel_to_use,
                    TurretType::Invalid,
                );
                if launch.is_none() {
                    log::warn!(
                        "ProjectileLaunchPos {:?} {} not found for launcher {}",
                        self.attach_wslot,
                        self.attach_specific_barrel_to_use,
                        launcher.get_id()
                    );
                    debug_assert!(
                        false,
                        "ProjectileLaunchPos {:?} {} not found for launcher {}",
                        self.attach_wslot,
                        self.attach_specific_barrel_to_use,
                        launcher.get_id()
                    );
                }
                launch
                    .map(|launch| launch.transform)
                    .unwrap_or(Matrix3D::IDENTITY)
            } else {
                Matrix3D::IDENTITY
            };

            let world_transform =
                launcher.convert_bone_pos_to_world_pos(None, Some(&attach_transform));

            let translation = world_transform.w_axis;
            let world_pos = Coord3D {
                x: translation.x,
                y: translation.y,
                z: translation.z,
            };

            // Rotate the missile on end (45 degrees adjustment)
            let adjusted_transform =
                world_transform * Matrix3D::from_rotation_x(std::f32::consts::PI / 2.0);

            if let Some(object) = ctx.game_logic.find_object_mut(self.thing) {
                if let Some(drawable) = object.get_drawable() {
                    drawable.set_drawable_hidden(false);
                }
                object.set_transform_matrix(&adjusted_transform);
                if let Err(err) = object.set_position(&world_pos) {
                    log::debug!("NeutronMissileUpdate::do_launch set_position failed: {err}");
                }

                let _ = object
                    .with_experience_tracker_mut(|t| t.set_experience_sink(self.launcher_id));
            }

            self.is_launched = true;

            let (target_above, launch_fx) = {
                let data = self.data();
                (data.target_from_directly_above, data.launch_fx)
            };
            if target_above > 0.0 {
                self.reached_intermediate_pos = false;
            }

            // Do launch FX
            if let Some(fx) = launch_fx {
                if let Some(fx_list) = ctx.fx_list {
                    fx_list.do_fx_obj(fx, self.thing);
                }
            }

            if let Some(object) = ctx.game_logic.find_object(self.thing) {
                self.height_at_launch = object.get_position().z;
                self.frame_at_launch = ctx.game_logic.get_frame();
            }
        }

        // Fall
        if let Some(object) = ctx.game_logic.find_object_mut(self.thing) {
            let mut pos = *object.get_position();
            pos.x += self.vel.x;
            pos.y += self.vel.y;
            pos.z += self.vel.z;
            if let Err(err) = object.set_position(&pos) {
                log::debug!("NeutronMissileUpdate::do_launch drift set_position failed: {err}");
            }
        }

        // Do ignition FX
        let ignition_fx = self.data().ignition_fx;
        if let Some(fx) = ignition_fx {
            if let Some(fx_list) = ctx.fx_list {
                fx_list.do_fx_obj(fx, self.thing);
            }
        }

        if let Some(exhaust_name) = self.exhaust_sys_tmpl.as_ref() {
            if let Some(mgr) = ctx.particle_system_manager.as_mut() {
                if let Some(template_id) = mgr.find_template(exhaust_name.as_str()) {
                    mgr.create_attached_particle_system_id(template_id, self.thing);
                }
            }
        }

        self.state = MissileStateType::Attack;
        self.state_timestamp = ctx.game_logic.get_frame();

        // Arm the missile's warhead
        self.is_armed = true;
    }

    fn do_attack(&mut self, ctx: &mut UpdateContext<'_>) {
        // Get frame now before mutable borrow
        let now = ctx.game_logic.get_frame();
        let (mut speed, target_above, max_turn_rate, damping, special_speed_time,
            special_accel_factor, special_speed_height, special_jitter_distance) = {
            let data = self.data();
            (data.relative_speed, data.target_from_directly_above, data.max_turn_rate,
                data.forward_damping, data.special_speed_time, data.special_accel_factor,
                data.special_speed_height, data.special_jitter_distance)
        };

        let Some(object) = ctx.game_logic.find_object_mut(self.thing) else {
            return;
        };

        if target_above > 0.0 && self.reached_intermediate_pos {
            speed *= STRAIGHT_DOWN_SLOW_FACTOR;
        }

        // Orient toward destination
        let target_pos = if self.reached_intermediate_pos {
            &self.target_pos
        } else {
            &self.intermed_pos
        };

        let mx = if self.no_turn_dist_left > 0.0 {
            object.get_transform_matrix()
        } else {
            calc_transform(object, target_pos, max_turn_rate)
        };

        // Get true forward direction of missile
        let true_dir = mx.x_axis.truncate().normalize();

        // Move forward along forward direction
        self.accel.x = speed * true_dir.x - damping * self.vel.x;
        self.accel.y = speed * true_dir.y - damping * self.vel.y;
        self.accel.z = speed * true_dir.z - damping * self.vel.z;

        self.vel.x += self.accel.x;
        self.vel.y += self.accel.y;
        self.vel.z += self.accel.z;

        let mut pos = *object.get_position();

        // Handle special speed/height logic
        if special_speed_time > 0
            && now <= self.frame_at_launch + special_speed_time
        {
            if let Some(drawable) = object.get_drawable() {
                drawable.set_instance_matrix(None);
            }

            let elapsed = now - self.frame_at_launch;
            if elapsed < special_speed_time {
                let time_frac = elapsed as f32 / special_speed_time as f32;
                let mut accel_factor = special_accel_factor;
                if accel_factor < 0.01 {
                    accel_factor = 0.01;
                }

                let mut new_pos = pos;
                // C++: z = heightAtLaunch + (sqr(accelFactor * timeFrac) / accelFactor) * specialSpeedHeight
                new_pos.z = self.height_at_launch
                    + ((accel_factor * time_frac).powi(2) / accel_factor)
                        * special_speed_height;

                self.vel.x = new_pos.x - pos.x;
                self.vel.y = new_pos.y - pos.y;
                self.vel.z = new_pos.z - pos.z;

                // Handle jitter
                if special_jitter_distance > 0.0 {
                    let amplitude = (1.0 - time_frac) * special_jitter_distance;
                    let jitter = Vector3 {
                        x: 0.0,
                        y: GameLogicRandomValueReal(-1.0, 1.0) * amplitude,
                        z: GameLogicRandomValueReal(-1.0, 1.0) * amplitude,
                    };
                    let rotated_jitter = mx.transform_vector3(jitter);
                    let jitter_matrix = Matrix3D::from_translation(rotated_jitter);

                    if let Some(drawable) = object.get_drawable() {
                        drawable.set_instance_matrix(Some(&jitter_matrix));
                    }
                }
            }
        }

        pos.x += self.vel.x;
        pos.y += self.vel.y;
        pos.z += self.vel.z;

        object.set_transform_matrix(&mx);
        if let Err(err) = object.set_position(&pos) {
            log::debug!("NeutronMissileUpdate::do_attack set_position failed: {err}");
        }
    }

    pub fn projectile_handle_collision(
        &mut self,
        other: Option<ObjectId>,
        ctx: &mut UpdateContext<'_>,
    ) -> bool {
        // Check if warhead is armed
        if !self.projectile_is_armed() {
            return true;
        }

        // Don't hit your own launcher
        if let Some(other_id) = other {
            if other_id == self.launcher_id {
                return true;
            }
        }

        // Collided - blow up!
        self.detonate(ctx);

        // Mark as no collisions (since we might still exist in slow death mode)
        if let Some(object) = ctx.game_logic.find_object_mut(self.thing) {
            object.set_status(ObjectStatus::NoCollisions.into(), true);
        }

        true
    }

    pub fn on_die(&mut self, _damage_info: &DamageInfo) {
        self.delivery_decal.clear();
    }

    fn detonate(&mut self, ctx: &mut UpdateContext<'_>) {
        self.delivery_decal.clear();

        if let Some(object) = ctx.game_logic.find_object_mut(self.thing) {
            object.kill(None, None);
            self.state = MissileStateType::Dead;

            if let Some(drawable) = object.get_drawable() {
                drawable.set_drawable_hidden(true);
            }
        }
    }

    fn projectile_is_armed(&self) -> bool {
        self.is_armed
    }

    pub fn update(&mut self, ctx: &mut UpdateContext<'_>) -> UpdateSleepTime {
        self.delivery_decal.update();

        if !self.reached_intermediate_pos {
            if let Some(object) = ctx.game_logic.find_object_mut(self.thing) {
                let dist_sqr = ctx.partition_manager.get_distance_squared_to_pos(
                    &object,
                    &self.intermed_pos,
                    PartitionDistanceType::Center3D,
                );
                let bound_sqr = object
                    .get_geometry_info()
                    .get_bounding_sphere_radius()
                    .powi(2);

                if dist_sqr <= bound_sqr {
                    self.reached_intermediate_pos = true;
                    if let Err(err) = object.set_position(&self.intermed_pos) {
                        log::debug!(
                            "NeutronMissileUpdate::update intermediate set_position failed: {err}"
                        );
                    }

                    let vel_len = self.vel.length();
                    self.vel.x = 0.0;
                    self.vel.y = 0.0;
                    self.vel.z = -vel_len * STRAIGHT_DOWN_SLOW_FACTOR;
                }
            }
        }

        let old_pos = if let Some(object) = ctx.game_logic.find_object(self.thing) {
            *object.get_position()
        } else {
            Coord3D::origin()
        };

        let old_pos_valid = self.state == MissileStateType::Attack;

        match self.state {
            MissileStateType::PreLaunch => {}
            MissileStateType::Launch => self.do_launch(ctx),
            MissileStateType::Attack => self.do_attack(ctx),
            MissileStateType::Dead => {}
        }

        if self.no_turn_dist_left > 0.0 && old_pos_valid {
            if let Some(object) = ctx.game_logic.find_object(self.thing) {
                let new_pos = object.get_position();
                let dist_this_turn = ((new_pos.x - old_pos.x).powi(2)
                    + (new_pos.y - old_pos.y).powi(2)
                    + (new_pos.z - old_pos.z).powi(2))
                .sqrt();
                self.no_turn_dist_left -= dist_this_turn;
            }
        }

        // Check if hit terrain
        if self.state != MissileStateType::PreLaunch
            && self.state != MissileStateType::Dead
            && !self.is_above_terrain(ctx)
        {
            let normal = Coord3D {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            };

            if let Some(object) = ctx.game_logic.find_object_mut(self.thing) {
                let pos = *object.get_position();
                object.on_collide(None, &pos, &normal);
            }
        }

        UpdateSleepTime::None
    }

    fn is_above_terrain(&self, ctx: &UpdateContext<'_>) -> bool {
        if let Some(object) = ctx.game_logic.find_object(self.thing) {
            object.is_above_terrain()
        } else {
            true
        }
    }


}


impl Module for NeutronMissileUpdate {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }
}

pub fn neutron_missile_update_data_factory(ini: Option<&mut INI>) -> Box<dyn EngineModuleData> {
    let mut data = NeutronMissileUpdateModuleData::default();
    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse NeutronMissileUpdate data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
    }
    Box::new(data)
}

pub fn neutron_missile_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    assert!(module_data.is::<NeutronMissileUpdateModuleData>(), "NeutronMissileUpdateModuleData expected");
    let object_id = thing
        .as_object()
        .map(ModuleObject::get_object_id)
        .unwrap_or(INVALID_OBJECT_ID);

    Box::new(NeutronMissileUpdate::new(
        object_id,
        module_data,
        &AsciiString::from("NeutronMissileUpdate"),
    ))
}

fn calc_transform(obj: &Object, pos: &Coord3D, max_turn_rate: f32) -> Matrix3D {
    // Convert to Vector3
    let obj_pos = Vector3 {
        x: obj.get_position().x,
        y: obj.get_position().y,
        z: obj.get_position().z,
    };
    let other_pos = Vector3 {
        x: pos.x,
        y: pos.y,
        z: pos.z,
    };

    let obj_dir = obj.get_transform_matrix().transform_vector3(Vector3::X);
    let mut other_dir = other_pos - obj_pos;
    other_dir = other_dir.normalize();

    // Dot of two unit vectors is cos of angle between them
    let c = obj_dir.dot(other_dir).clamp(-1.0, 1.0);
    let angle = c.acos();

    let new_dir = if angle.abs() < max_turn_rate {
        other_dir
    } else {
        // Turn as much as we can
        let obj_cross_other = obj_dir.cross(other_dir).normalize();
        let rot_mtx = Matrix3D::from_axis_angle(obj_cross_other, max_turn_rate);
        rot_mtx.transform_vector3(obj_dir)
    };

    let x_axis = new_dir.normalize();
    crate::common::build_transform_matrix(obj_pos, x_axis)
}
