//! DumbProjectileBehavior – Rust conversion of the C++ DumbProjectileBehavior module.
//!
//! The legacy module creates a simple ballistic arc via Bezier control points and lets the
//! projectile detonate either on impact or when its lifespan expires. The full physics stack,
//! garrison interaction, and weapon detonation pipeline are still being ported, so this file
//! focuses on wiring module data parsing, module-factory integration, and a faithful state
//! machine scaffold. Remaining engine hooks are wired as dependent systems land.

use std::any::Any;
use std::sync::{Arc, RwLock, Weak};

use crate::common::{AsciiString, Bool, Coord3D, MODELCONDITION_JAMMED, ObjectID, ObjectStatusMaskType, PathfindLayerEnum, Real, UnsignedInt, WeaponBonusConditionFlags};
use crate::effects::FXList;
use crate::helpers::{TheGameLogic, ThePartitionManager, get_game_logic_random_value_real};
use crate::modules::{
    BehaviorModuleInterface, CollideModuleInterface, ProjectileUpdateInterface,
    UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::{
    DrawableArcExt, INVALID_ID as OBJECT_INVALID_ID, Object as GameObject,
    registry::OBJECT_REGISTRY,
};
use crate::weapon::{WeaponSlotType, WeaponTemplate};
use game_engine::common::ini::INI;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module as EngineModule, ModuleData as ThingModuleData, NameKeyType, Object as ModuleObject,
    Thing as ModuleThing,
};
use log::warn;

/// Wave 286: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

fn terrain_layer_to_logic_layer(layer: crate::path::PathfindLayerEnum) -> PathfindLayerEnum {
    match layer {
        crate::path::PathfindLayerEnum::Invalid => {
            PathfindLayerEnum::Ground
        }
        other => PathfindLayerEnum::from_u32(other as u32),
    }
}

pub use generals_sim::object::dumb_projectile_behavior::DumbProjectileBehaviorModuleData;


// -------------------------------------------------------------------------------------------------
// Behavior implementation
// -------------------------------------------------------------------------------------------------

pub struct DumbProjectileBehavior {
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    object_id: ObjectID,
    owner: Weak<RwLock<GameObject>>,
    next_call_frame_and_phase: UnsignedInt,
    launcher_id: ObjectID,
    victim_id: ObjectID,
    detonation_weapon: Option<Arc<WeaponTemplate>>,
    extra_bonus_flags: WeaponBonusConditionFlags,
    target_pos: Option<Coord3D>,
    flight_path_segments: usize,
    flight_path_speed: Real,
    flight_path_start: Coord3D,
    flight_path_end: Coord3D,
    flight_path: Vec<Coord3D>,
    current_step: UnsignedInt,
    lifespan_frame: UnsignedInt,
    has_detonated: Bool,
}

pub use generals_sim::combat::bezier::calc_dumb_projectile_bezier_points;

impl DumbProjectileBehavior {
    fn construct_with_object(
        object_id: ObjectID,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
        object: Option<Arc<RwLock<GameObject>>>,
    ) -> Self {
        Self {
            module_data,
            object_id,
            owner: object.as_ref().map(Arc::downgrade).unwrap_or_default(),
            next_call_frame_and_phase: 0,
            launcher_id: OBJECT_INVALID_ID,
            victim_id: OBJECT_INVALID_ID,
            detonation_weapon: None,
            extra_bonus_flags: WeaponBonusConditionFlags::none(),
            target_pos: None,
            flight_path_segments: 0,
            flight_path_speed: 0.0,
            flight_path_start: Coord3D::new(0.0, 0.0, 0.0),
            flight_path_end: Coord3D::new(0.0, 0.0, 0.0),
            flight_path: Vec::new(),
            current_step: 0,
            lifespan_frame: 0,
            has_detonated: false,
        }
    }

    pub fn new_from_object(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let object_id = object
            .read()
            .map(|obj| obj.get_id())
            .unwrap_or(OBJECT_INVALID_ID);
        Self::construct_with_object(object_id, module_data, Some(object))
    }

    pub fn from_module_thing(
        thing: Arc<dyn ModuleThing>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let object = crate::object::object_thing::supplied_module_owner(thing.as_ref())?;
        Ok(Self::new_from_object(object, module_data))
    }

    fn owner_object_id(&self) -> ObjectID {
        self.object_id
    }

    fn with_object<R>(
        &self,
        f: impl FnOnce(&GameObject) -> R,
    ) -> Result<R, Box<dyn std::error::Error + Send + Sync>> {
        let owner = self.get_object()?;
        let object = owner
            .read()
            .map_err(|_| "DumbProjectileBehavior owner poisoned")?;
        Ok(f(&object))
    }

    fn with_object_mut<R>(
        &self,
        f: impl FnOnce(&mut GameObject) -> R,
    ) -> Result<R, Box<dyn std::error::Error + Send + Sync>> {
        let owner = self.get_object()?;
        let mut object = owner
            .write()
            .map_err(|_| "DumbProjectileBehavior owner poisoned")?;
        Ok(f(&mut object))
    }

    fn get_object(
        &self,
    ) -> Result<Arc<RwLock<GameObject>>, Box<dyn std::error::Error + Send + Sync>> {
        self.owner
            .upgrade()
            .ok_or_else(|| "DumbProjectileBehavior owning object has retired".into())
    }

    fn get_current_frame(&self) -> UnsignedInt {
        TheGameLogic::get_frame()
    }

    /// Initialize flight path using Bezier curve calculation
    /// Matches C++ DumbProjectileBehavior::calcFlightPath() from DumbProjectileBehavior.cpp:389-435
    fn init_flight_path(
        &mut self,
        recalc_num_segments: bool,
        reset_step: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let start = if self.flight_path_segments == 0 && self.current_step == 0 {
            self.with_object(|obj_guard| *obj_guard.get_position())?
        } else {
            self.flight_path_start
        };
        let target = self.flight_path_end;
        self.flight_path_start = start;

        // Calculate highest terrain along path (C++ lines 382-387)
        // Matches C++ PartitionManager::estimateTerrainExtremesAlongLine usage.
        let mut highest_intervening = 0.0;
        if let Some(partition) = ThePartitionManager::get() {
            if !partition.estimate_terrain_extremes_along_line(
                start,
                target,
                &mut highest_intervening,
            ) {
                return Err("DumbProjectileBehavior calcFlightPath off-map".into());
            }
        }
        let highest_terrain = highest_intervening.max(start.z).max(target.z);

        let guard = self.module_data.read();
        let data = guard.downcast_ref::<DumbProjectileBehaviorModuleData>().expect("Invalid module data");
        let (points, segs) = calc_dumb_projectile_bezier_points(
            start,
            target,
            data.first_height,
            data.second_height,
            data.first_percent_indent,
            data.second_percent_indent,
            highest_terrain,
            self.flight_path_speed,
            if recalc_num_segments {
                0
            } else {
                self.flight_path_segments
            },
        );
        drop(guard);
        self.flight_path_segments = segs;
        self.flight_path = points;
        if reset_step {
            self.current_step = 0;
        }

        Ok(())
    }

    /// Advance projectile one step along flight path
    /// Matches C++ DumbProjectileBehavior::Update() movement logic
    fn advance_one_step(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // C++ DumbProjectileBehavior.cpp:568-575 never rebuilds the path here:
        // an empty path (unlaunched, or not serialized across a save/load)
        // falls straight into the end-of-path detonation below.

        if (self.current_step as usize) >= self.flight_path.len() {
            // Reached end of path - detonate
            self.detonate()?;
            return Ok(());
        }

        let step = self.flight_path[self.current_step as usize];
        let orient = {
            let guard = self.module_data.read();
            let data = guard.downcast_ref::<DumbProjectileBehaviorModuleData>().expect("Invalid module data");
            data.orient_to_flight_path && !data.tumble_randomly
        };
        let current_step = self.current_step as usize;
        let flight_path = self.flight_path.clone();
        let should_detonate = self.with_object_mut(|obj_guard| {
            let old_pos = *obj_guard.get_position();
            obj_guard.set_position(&step)?;

            if orient {
                let (prev_pos, cur_pos) = if current_step > 0 {
                    let prev = flight_path[current_step - 1];
                    (prev, step)
                } else if flight_path.len() > 1 {
                    (flight_path[0], flight_path[1])
                } else {
                    (old_pos, step)
                };

                let direction = Coord3D::new(
                    cur_pos.x - prev_pos.x,
                    cur_pos.y - prev_pos.y,
                    cur_pos.z - prev_pos.z,
                );

                if direction.length() > 0.001 {
                    let forward = direction.normalize();
                    let transform = crate::common::build_transform_matrix(step, forward);
                    obj_guard.set_transform_matrix(&transform);
                }
            }

            // Update layer and detect bridge transition (C++ lines 654-669).
            let old_layer = obj_guard.get_layer();
            if let Ok(terrain) = crate::terrain::get_terrain_logic().read() {
                let new_layer_path =
                    terrain.get_highest_layer_for_destination(obj_guard.get_position());
                let new_layer = terrain_layer_to_logic_layer(new_layer_path);
                obj_guard.set_layer(new_layer);

                if old_layer != PathfindLayerEnum::Ground && new_layer == PathfindLayerEnum::Ground
                {
                    let mut tmp = *obj_guard.get_position();
                    tmp.z = 9999.0;
                    let test_layer = terrain.get_highest_layer_for_destination(&tmp);
                    if terrain_layer_to_logic_layer(test_layer) == old_layer {
                        const FUDGE: Real = 2.0;
                        tmp.z =
                            terrain.get_layer_height(tmp.x, tmp.y, test_layer, None, true) + FUDGE;
                        let _ = obj_guard.set_position(&tmp);
                        return Ok::<bool, Box<dyn std::error::Error + Send + Sync>>(true);
                    }
                }
            }
            Ok(false)
        })??;

        if should_detonate {
            self.detonate()?;
            return Ok(());
        }
        // C++ update() does not query overlap. Object/ground hits come from
        // PhysicsBehavior::onCollide -> projectileHandleCollision.

        self.current_step += 1;
        Ok(())
    }

    /// C++ DumbProjectileBehavior::projectileHandleCollision (DumbProjectileBehavior.cpp:445-532).
    /// Driven by PhysicsBehavior::onCollide, not per-step partition overlap.
    /// `detonate()` guards `has_detonated` internally; subsequent collisions still
    /// run garrison-hit-kill and NO_COLLISIONS checks.
    pub fn projectile_handle_collision(&mut self, other: Option<ObjectID>) -> bool {
        if dual_world_registry_unavailable() {
            return true;
        }

        if let Some(other_id) = other {
            if other_id == self.object_id {
                return true;
            }
            if let Some(template) = &self.detonation_weapon {
                if !template.should_projectile_collide_with(
                    self.launcher_id,
                    self.object_id,
                    other_id,
                    self.victim_id,
                ) {
                    return true;
                }
            }

            if self.handle_garrison_hit_kill(other_id) {
                return true;
            }
        }

        let _ = self.detonate();
        let _ = self.with_object_mut(|projectile| {
            projectile.set_status(ObjectStatusMaskType::NO_COLLISIONS, true);
        });
        true
    }

    fn handle_garrison_hit_kill(&self, other_id: ObjectID) -> bool {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<DumbProjectileBehaviorModuleData>().expect("Invalid module data");
        if data.garrison_hit_kill_count <= 0 {
            return false;
        }

        let Some((contain_handle, immune)) = OBJECT_REGISTRY
            .with_object(other_id, |other_guard| {
                if other_guard.is_effectively_dead() {
                    return None;
                }
                let immune = other_guard
                    .get_garrison_contain_module_data()
                    .ok()
                    .map(|data| data.immune_to_clear_building_attacks)
                    .unwrap_or(false);
                Some((other_guard.get_contain(), immune))
            })
            .flatten()
        else {
            return false;
        };

        let Some(contain_handle) = contain_handle else {
            return false;
        };
        let Ok(contain_guard) = contain_handle.lock() else {
            return false;
        };
        let garrisoned = contain_guard.get_contained_count() > 0;
        let garrisonable = contain_guard.is_garrisonable();
        if !garrisoned || !garrisonable || immune {
            return false;
        }

        let contained_ids = contain_guard.get_contained_objects().into_owned();
        drop(contain_guard);

        let mut num_killed = 0;
        for contained_id in contained_ids {
            if num_killed >= data.garrison_hit_kill_count {
                break;
            }
            let kindof = data.garrison_hit_kill_kindof;
            let kindof_not = data.garrison_hit_kill_kindof_not;
            let launcher_id = self.launcher_id;
            let Some(killed) = OBJECT_REGISTRY.with_object_mut(contained_id, |contained_guard| {
                if contained_guard.is_effectively_dead() {
                    return false;
                }
                if !contained_guard.is_kind_of_multi(kindof, kindof_not) {
                    return false;
                }
                if launcher_id != OBJECT_INVALID_ID {
                    let _ = OBJECT_REGISTRY.with_object_mut(launcher_id, |launcher_guard| {
                        launcher_guard.score_the_kill(contained_guard);
                    });
                }
                contained_guard.kill(None, None);
                true
            }) else {
                continue;
            };
            if killed {
                num_killed += 1;
            }
        }

        if num_killed == 0 {
            return false;
        }

        if let Some(fx) = &data.garrison_hit_kill_fx {
            let _ = FXList::new(fx.as_str()).do_fx_obj_ids(other_id, None, None);
        }
        let _ = OBJECT_REGISTRY.with_object(self.object_id, |projectile_guard| {
            projectile_guard.with_controlling_player_mut(|player_guard| {
                player_guard
                    .get_academy_stats_mut()
                    .record_cleared_garrisoned_building();
            })
        });
        let _ = TheGameLogic::destroy_object_by_id(self.owner_object_id());
        true
    }

    /// Detonate projectile and trigger weapon effects
    /// Matches C++ DumbProjectileBehavior::Detonation() from DumbProjectileBehavior.cpp:505-532
    fn detonate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.has_detonated {
            return Ok(());
        }

        let Ok((position, object_id)) =
            self.with_object(|obj_guard| (*obj_guard.get_position(), obj_guard.get_id()))
        else {
            return Ok(()); // Object already destroyed
        };

        if let Some(weapon_template) = &self.detonation_weapon {
            crate::weapon::WeaponStore::handle_projectile_detonation(
                weapon_template,
                object_id,
                &position,
                self.extra_bonus_flags,
                true,
            )
            .map_err(|error| std::io::Error::other(error.to_string()))?;

            if self.module_data.read().downcast_ref::<DumbProjectileBehaviorModuleData>().expect("Invalid module data").detonate_calls_kill {
                let max_health = self.with_object(|obj| obj.get_max_health())?;
                let mut damage_info = crate::damage::DamageInfo::with_simple(
                    max_health,
                    OBJECT_INVALID_ID,
                    crate::damage::DamageType::Unresistable,
                    crate::damage::DeathType::Detonated,
                );
                damage_info.sync_from_input();
                self.with_object_mut(|obj_guard| {
                    obj_guard.attempt_damage(&mut damage_info).map_err(
                        |err: Box<dyn std::error::Error + Send + Sync>| {
                            std::io::Error::other(err.to_string())
                        },
                    )
                })??;
            } else {
                let _ = TheGameLogic::destroy_object_by_id(object_id);
            }
        } else {
            let max_health = self.with_object(|obj| obj.get_max_health())?;
            let mut damage_info = crate::damage::DamageInfo::with_simple(
                max_health,
                OBJECT_INVALID_ID,
                crate::damage::DamageType::Unresistable,
                crate::damage::DeathType::Detonated,
            );
            damage_info.sync_from_input();
            self.with_object_mut(|obj_guard| {
                obj_guard.attempt_damage(&mut damage_info).map_err(
                    |err: Box<dyn std::error::Error + Send + Sync>| {
                        std::io::Error::other(err.to_string())
                    },
                )
            })??;
        }

        let _ = self.with_object(|obj_guard| {
            if let Some(drawable) = obj_guard.get_drawable() {
                drawable.set_drawable_hidden(true);
            }
        });

        self.has_detonated = true;

        Ok(())
    }

    /// Set projectile launcher
    /// Matches C++ ProjectileUpdate::SetLauncherObjectID()
    pub fn set_launcher_id(&mut self, launcher_id: ObjectID) {
        self.launcher_id = launcher_id;
    }

    /// C++ DumbProjectileBehavior::projectileLaunchAtObjectOrPosition.
    /// Positions at the weapon slot/barrel bone, then builds the Bezier path.
    pub fn projectile_launch_at_object_or_position(
        &mut self,
        victim: Option<ObjectID>,
        victim_pos: &Coord3D,
        launcher: ObjectID,
        weapon_slot: WeaponSlotType,
        specific_barrel_to_use: i32,
        detonation_weapon: Option<Arc<WeaponTemplate>>,
    ) {
        self.set_launcher_id(launcher);
        self.victim_id = victim.unwrap_or(OBJECT_INVALID_ID);
        self.target_pos = Some(*victim_pos);
        self.detonation_weapon = detonation_weapon;
        self.extra_bonus_flags = if launcher != OBJECT_INVALID_ID {
            OBJECT_REGISTRY
                .with_object(launcher, |obj| obj.get_weapon_bonus_condition())
                .unwrap_or_else(WeaponBonusConditionFlags::none)
        } else {
            WeaponBonusConditionFlags::none()
        };
        self.lifespan_frame = self.get_current_frame() + self.module_data.read().downcast_ref::<DumbProjectileBehaviorModuleData>().expect("Invalid module data").max_lifespan;

        if let Ok(projectile_arc) = self.get_object() {
            let _ = WeaponTemplate::position_projectile_for_launch(
                &projectile_arc,
                launcher,
                weapon_slot,
                specific_barrel_to_use,
            );
        }

        self.projectile_fire_at_object_or_position(victim, victim_pos);
    }

    /// C++ DumbProjectileBehavior::projectileFireAtObjectOrPosition.
    fn projectile_fire_at_object_or_position(
        &mut self,
        victim: Option<ObjectID>,
        victim_pos: &Coord3D,
    ) {
        if let Ok(pos) = self.with_object(|obj_guard| *obj_guard.get_position()) {
            self.flight_path_start = pos;
        }
        if self.module_data.read().downcast_ref::<DumbProjectileBehaviorModuleData>().expect("Invalid module data").tumble_randomly {
            let _ = self.with_object(|obj_guard| {
                if let Some(physics) = obj_guard.get_physics() {
                    if let Ok(mut phys_guard) = physics.access() {
                        let min = -1.0 / std::f32::consts::PI;
                        let max = 1.0 / std::f32::consts::PI;
                        phys_guard.set_pitch_rate(get_game_logic_random_value_real(min, max));
                        phys_guard.set_yaw_rate(get_game_logic_random_value_real(min, max));
                        phys_guard.set_roll_rate(get_game_logic_random_value_real(min, max));
                    }
                }
            });
        }
        let end_pos = if let Some(victim_id) = victim {
            OBJECT_REGISTRY
                .with_object(victim_id, |victim_guard| {
                    victim_guard
                        .get_geometry_info()
                        .get_center_position(victim_guard.get_position())
                })
                .unwrap_or(*victim_pos)
        } else {
            *victim_pos
        };
        self.flight_path_end = end_pos;
        if let Some(weapon) = &self.detonation_weapon {
            if weapon.is_scale_weapon_speed {
                let min_range = weapon.get_minimum_attack_range();
                let max_range = weapon.get_unmodified_attack_range();
                let range = self
                    .with_object(|guard| {
                        ThePartitionManager::get_distance_squared_to_pos(
                            guard,
                            &end_pos,
                            crate::common::FROM_CENTER_2D,
                        )
                        .sqrt()
                    })
                    .unwrap_or(0.0);
                let mut range_ratio = 1.0;
                if max_range > min_range {
                    range_ratio = (range - min_range) / (max_range - min_range);
                }
                self.flight_path_speed = (range_ratio
                    * (weapon.weapon_speed - weapon.min_weapon_speed))
                    + weapon.min_weapon_speed;
            } else {
                self.flight_path_speed = weapon.weapon_speed;
            }
        } else {
            self.flight_path_speed = 0.0;
        }
        self.flight_path_segments = 0;
        self.flight_path.clear();
        self.current_step = 0;
        if self.init_flight_path(true, true).is_err() {
            let _ = TheGameLogic::destroy_object_by_id(self.owner_object_id());
        }
    }
}

impl UpdateModuleInterface for DumbProjectileBehavior {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 286: empty dual-world → sleep none.
        if dual_world_registry_unavailable() {
            return Ok(UpdateSleepTime::None);
        }

        let now = self.get_current_frame();
        if self.lifespan_frame != 0 && now >= self.lifespan_frame {
            self.detonate()?;
            return Ok(crate::modules::UPDATE_SLEEP_NONE);
        }

        // C++ DumbProjectileBehavior.cpp:568-575: no empty-path exception —
        // step 0 >= len 0 after a save/load (the path is never serialized), so
        // the shell detonates on its first update instead of re-flying.
        if (self.current_step as usize) >= self.flight_path.len() {
            self.detonate()?;
            return Ok(crate::modules::UPDATE_SLEEP_NONE);
        }

        let adjust_dist = self.module_data.read().downcast_ref::<DumbProjectileBehaviorModuleData>().expect("Invalid module data").flight_path_adjust_dist_per_frame;
        if self.victim_id != OBJECT_INVALID_ID && adjust_dist > 0.0 {
            if let Some((dist_sqr, delta)) =
                OBJECT_REGISTRY.with_object(self.victim_id, |victim_guard| {
                    let new_victim_pos = victim_guard
                        .get_geometry_info()
                        .get_center_position(victim_guard.get_position());
                    let delta = Coord3D::new(
                        new_victim_pos.x - self.flight_path_end.x,
                        new_victim_pos.y - self.flight_path_end.y,
                        new_victim_pos.z - self.flight_path_end.z,
                    );
                    let dist_sqr = delta.x * delta.x + delta.y * delta.y + delta.z * delta.z;
                    (dist_sqr, delta)
                })
            {
                if dist_sqr > 0.1 {
                    let mut dist = dist_sqr.sqrt();
                    if dist > adjust_dist {
                        dist = adjust_dist;
                    }
                    if dist > 0.0 {
                        let inv = 1.0 / dist_sqr.sqrt();
                        self.flight_path_end.x += dist * delta.x * inv;
                        self.flight_path_end.y += dist * delta.y * inv;
                        self.flight_path_end.z += dist * delta.z * inv;
                        self.flight_path_segments = self.flight_path_segments.max(1);
                        if self.init_flight_path(false, false).is_err() {
                            self.detonate()?;
                            return Ok(crate::modules::UPDATE_SLEEP_NONE);
                        }
                    }
                }
            }
        }

        self.advance_one_step()?;
        if self.has_detonated {
            return Ok(crate::modules::UPDATE_SLEEP_NONE);
        }
        Ok(UpdateSleepTime::None)
    }
}

impl ProjectileUpdateInterface for DumbProjectileBehavior {
    fn projectile_update(&mut self, _object_id: ObjectID, _delta_time: Real) {
        let _ = UpdateModuleInterface::update(self);
    }

    fn projectile_get_launcher_id(&self) -> ObjectID {
        self.launcher_id
    }

    fn projectile_now_jammed(&mut self) {
        // Wave 286: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        let _ = OBJECT_REGISTRY.with_object_mut(self.object_id, |guard| {
            guard.set_model_condition_state(MODELCONDITION_JAMMED);
        });
    }
}

impl BehaviorModuleInterface for DumbProjectileBehavior {
    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_projectile_update_interface(&mut self) -> Option<&mut dyn ProjectileUpdateInterface> {
        Some(self)
    }

    fn get_collide(&mut self) -> Option<&mut dyn CollideModuleInterface> {
        Some(self)
    }
}

impl CollideModuleInterface for DumbProjectileBehavior {
    fn on_collision(&mut self, _object_id: ObjectID, other_id: ObjectID) {
        let other = if other_id == OBJECT_INVALID_ID {
            None
        } else {
            Some(other_id)
        };
        let _ = self.projectile_handle_collision(other);
    }
}

/// Route a physics collide event to this object's DumbProjectileBehavior.
/// C++ PhysicsBehavior::onCollide -> ProjectileUpdateInterface::projectileHandleCollision.
pub(crate) fn dispatch_dumb_projectile_handle_collision(
    object_id: ObjectID,
    other: Option<ObjectID>,
) -> bool {
    if dual_world_registry_unavailable() {
        return false;
    }
    let Some(obj_arc) = TheGameLogic::find_object_by_id(object_id)
        .or_else(|| OBJECT_REGISTRY.get_object(object_id))
    else {
        return false;
    };
    let handle = {
        let Ok(obj) = obj_arc.try_read() else {
            return false;
        };
        obj.behavior_modules().into_iter().find(|handle| {
            handle.with_module(|module| {
                module.as_any().is::<DumbProjectileBehavior>()
                    || module.as_any().is::<DumbProjectileBehaviorModule>()
            })
        })
    };
    let Some(handle) = handle else {
        return false;
    };
    handle.with_module(|module| {
        if let Some(dumb) = (module as &mut dyn Any).downcast_mut::<DumbProjectileBehavior>() {
            return dumb.projectile_handle_collision(other);
        }
        if let Some(wrap) = (module as &mut dyn Any).downcast_mut::<DumbProjectileBehaviorModule>()
        {
            return wrap.behavior_mut().projectile_handle_collision(other);
        }
        false
    })
}

// -------------------------------------------------------------------------------------------------
// Module wrapper glue
// -------------------------------------------------------------------------------------------------

pub struct DumbProjectileBehaviorModule {
    behavior: DumbProjectileBehavior,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl DumbProjectileBehaviorModule {
    pub fn new(
        behavior: DumbProjectileBehavior,
        module_name: &AsciiString,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut DumbProjectileBehavior {
        &mut self.behavior
    }
}


impl EngineModule for DumbProjectileBehaviorModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
    }

    fn on_object_created(&mut self) {}

    fn on_delete(&mut self) {}

    /// C++ `UpdateModule : Module` interface query
    /// (`Module::DynamicInterfaceCast(ModuleInterfaceType::UPDATE)`): forwards
    /// to the wrapped behavior's per-frame hooks. Replaces the former
    /// `as_any().downcast_mut::<Self>()` branch in `ModuleUpdateProxy`.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    /// Sleepy-update subset (disabled-state mask + phase hint); see
    /// `Module::get_sleepy_update_interface` for why this set is narrower than
    /// the full update interface.
    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }
}

// -------------------------------------------------------------------------------------------------
// Factory helpers
// -------------------------------------------------------------------------------------------------

pub fn dumb_projectile_behavior_module_data_factory(
    ini: Option<&mut INI>,
) -> Box<dyn ThingModuleData> {
    let mut data = DumbProjectileBehaviorModuleData::default();

    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse DumbProjectileBehavior module data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
    }

    Box::new(data)
}

pub fn dumb_projectile_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
) -> Box<dyn EngineModule> {
    assert!(module_data.is::<DumbProjectileBehaviorModuleData>());
    let behavior =
        DumbProjectileBehavior::from_module_thing(Arc::clone(&thing), module_data.clone())
            .expect("DumbProjectileBehavior requires an owning object");

    let module_name = AsciiString::from("DumbProjectileBehavior");
    Box::new(DumbProjectileBehaviorModule::new(
        behavior,
        &module_name,
        module_data,
    ))
}

// -------------------------------------------------------------------------------------------------
// Tests
// -------------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::LOGICFRAMES_PER_SECOND;
    use game_engine::common::thing::module::ModuleData as ThingModuleDataTrait;
    use generals_sim::object::dumb_projectile_behavior::{parse_duration_frames, parse_fx_field};

    #[test]
    fn data_factory_sets_defaults() {
        let data_box = dumb_projectile_behavior_module_data_factory(None);
        let typed = data_box
            .as_ref()
            .downcast_ref::<DumbProjectileBehaviorModuleData>()
            .expect("dumb projectile data");
        assert_eq!(
            typed.max_lifespan,
            (10 * LOGICFRAMES_PER_SECOND) as UnsignedInt
        );
        assert!(typed.garrison_hit_kill_fx.is_none());
    }

    #[test]
    fn module_factory_downcasts() {
        use game_engine::common::thing::module::{ModuleInterfaceType, ModuleType};
        use game_engine::common::thing::module_factory::ModuleFactory;

        // Exercise the real data and module factories on the supplied owner,
        // without publishing a registry or selecting an object by numeric ID.
        let mut factory = ModuleFactory::new();
        factory.add_module_internal(
            Some(dumb_projectile_behavior_module_factory),
            Some(dumb_projectile_behavior_module_data_factory),
            ModuleType::Behavior,
            "DumbProjectileBehavior",
            ModuleInterfaceType::UPDATE,
        );
        let data = factory
            .new_module_data_from_ini(
                None,
                "DumbProjectileBehavior",
                ModuleType::Behavior,
                "ModuleTag_Projectile",
            )
            .unwrap();
        let guard = data.read();
        let typed = guard.downcast_ref::<DumbProjectileBehaviorModuleData>()
            .expect("real factory retains DumbProjectileBehavior data");
        assert_eq!(
            typed.max_lifespan,
            (10 * LOGICFRAMES_PER_SECOND) as UnsignedInt
        );
        drop(guard);
        let owner = Arc::new(RwLock::new(GameObject::new_test(0xD00B_0001, 100.0)));
        let thing: Arc<dyn ModuleThing> =
            Arc::new(crate::object::object_thing::ObjectThingHandle::new(&owner));
        let mut module = factory
            .new_module(
                thing.clone(),
                "DumbProjectileBehavior",
                data.clone(),
                ModuleType::Behavior,
            )
            .unwrap();
        assert_eq!(
            module
                .as_ref()
                .as_any()
                .downcast_ref::<DumbProjectileBehaviorModule>()
                .unwrap()
                .behavior
                .owner_object_id(),
            owner.read().unwrap().get_id()
        );
        assert!(
            module
                .as_ref()
                .as_any()
                .downcast_ref::<DumbProjectileBehaviorModule>()
                .is_some()
        );
        assert!(
            module
                .get_module_data()
                .as_any()
                .downcast_ref::<DumbProjectileBehaviorModuleData>()
                .is_some()
        );
        assert!(module.get_update_module_interface().is_some());
        assert!(module.get_sleepy_update_interface().is_some());
        drop(module);
        assert_eq!(owner.read().unwrap().get_id(), 0xD00B_0001);
        let peer = Arc::new(RwLock::new(GameObject::new_test(0xD00B_0001, 250.0)));
        let supplied = crate::object::object_thing::supplied_module_owner(thing.as_ref()).unwrap();
        assert!(Arc::ptr_eq(&supplied, &owner));
        assert!(!Arc::ptr_eq(&supplied, &peer));
        drop(supplied);
        let behavior = DumbProjectileBehavior::from_module_thing(
            thing.clone(),
            game_engine::common::thing::module::ModuleDataHandle::new(DumbProjectileBehaviorModuleData::default()),
        )
        .unwrap();
        behavior
            .with_object_mut(|object| object.set_producer_id(77))
            .unwrap();
        assert_eq!(
            behavior
                .with_object(|object| object.get_producer_id())
                .unwrap(),
            77
        );
        assert_eq!(peer.read().unwrap().get_producer_id(), OBJECT_INVALID_ID);
        drop(owner);
        assert!(behavior.get_object().is_err());
        assert!(
            behavior
                .with_object_mut(|object| object.set_producer_id(88))
                .is_err()
        );
        assert!(
            DumbProjectileBehavior::from_module_thing(
                thing,
                game_engine::common::thing::module::ModuleDataHandle::new(DumbProjectileBehaviorModuleData::default())
            )
            .is_err()
        );
        assert_eq!(peer.read().unwrap().get_producer_id(), OBJECT_INVALID_ID);
    }


    #[test]
    fn parse_fx_field_keeps_missing_reference_none() {
        let mut data = DumbProjectileBehaviorModuleData::default();
        let mut ini = INI::new();
        parse_fx_field(
            &mut ini,
            &mut data,
            &["MissingDumbProjectileFx_ParityTest_20260302"],
        )
        .expect("parse should succeed");
        assert!(data.garrison_hit_kill_fx.is_none());
    }

    #[test]
    fn parse_duration_frames_matches_cpp_scan_unsigned_int() {
        assert_eq!(parse_duration_frames("1500ms").expect("duration"), 45);
        // C++ INI::parseDurationUnsignedInt (INI.cpp:1693-1697) uses scanUnsignedInt ("%u"):
        // "1.5s" scans 1 ms -> ceil(1 * 30 / 1000) == 1 frame.
        assert_eq!(parse_duration_frames("1.5s").expect("duration"), 1);
    }
}
