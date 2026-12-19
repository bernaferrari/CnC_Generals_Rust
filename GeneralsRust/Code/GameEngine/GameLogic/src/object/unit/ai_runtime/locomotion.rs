//! Locomotor selection, goal distance, and ground-movement classification for `UnitAiState`.

use super::super::ai_core::UnitAiState;
use super::super::ai_helpers::to_locomotor_body_damage_type;
use super::super::ai_loco::NativePathMovementContext;
use super::super::ai_owned_locomotion;
use super::super::registry::get_unit_arc;
use crate::ai::pathfind::PathfindLayerEnum;
use crate::ai::pathfind_complete::SURFACE_AIR;
use crate::ai::the_ai;
use crate::common::{Coord3D, DisabledType, INVALID_ID, KindOf, LocomotorSetType, Real};
use crate::locomotor::{
    BodyDamageType, Locomotor, LocomotorAppearance, LocomotorSet, LocomotorTemplateLookup,
};
use crate::modules::ai_world::AiWorld;
use crate::object::Object;
use crate::path::{PATHFIND_CELL_SIZE_F, PATHFIND_CLOSE_ENOUGH};

fn clamp_goal_distance(
    distance: Real,
    horizontal_distance_squared: Real,
    treat_as_aircraft: bool,
) -> Real {
    if treat_as_aircraft {
        if distance * distance > horizontal_distance_squared {
            horizontal_distance_squared.sqrt()
        } else {
            distance
        }
    } else if distance < PATHFIND_CELL_SIZE_F || distance * distance < horizontal_distance_squared {
        horizontal_distance_squared.sqrt()
    } else {
        distance
    }
}

impl UnitAiState {
    /// C++ `AIUpdateInterface::getLocomotorDistanceToGoal` over this runtime's
    /// construction-bound Object and serialized `AiPath`. Mutable path access is
    /// required because `computePointOnPath` updates its path-local CPOP cache.
    pub(in crate::object::unit) fn get_locomotor_distance_to_goal(
        &mut self,
        fallback_goal: Option<Coord3D>,
    ) -> Real {
        self.get_locomotor_distance_to_goal_with_world(fallback_goal, None)
    }

    pub(in crate::object::unit) fn get_locomotor_distance_to_goal_with_world(
        &mut self,
        fallback_goal: Option<Coord3D>,
        mut world: Option<&mut dyn AiWorld>,
    ) -> Real {
        // C++ POSITION_EXPLICIT is unimplemented and NONE/ANGLE are already there.
        if self.data.locomotor_goal_type != 1 {
            return 0.0;
        }
        let Some(owner_arc) = self.native_owner() else {
            return Real::INFINITY;
        };
        let Some(locomotor) = self.data.locomotor_set.get_active() else {
            return 0.0;
        };
        let legal_surfaces = locomotor.get_legal_surfaces();
        let close_enough_3d = locomotor.is_close_enough_dist_3d();
        let appearance = locomotor.get_appearance();
        let path_extra_distance = self.data.path_extra_distance;
        let ignore_obstacle_id =
            (self.data.ignore_obstacle_id != INVALID_ID).then_some(self.data.ignore_obstacle_id);
        let (position, layer, is_projectile, is_ground) = {
            let Ok(owner) = owner_arc.read() else {
                return Real::INFINITY;
            };
            (
                *owner.get_position(),
                PathfindLayerEnum::from_u32(owner.get_layer() as u32),
                owner.is_kind_of(KindOf::Projectile),
                self.is_doing_ground_movement_for_owner_with_world(&owner, world.as_deref())
                    .expect("admitted ground movement services"),
            )
        };
        let treat_as_aircraft = self.components.jet_ai.as_ref().map_or_else(
            || {
                !is_ground
                    || path_extra_distance > PATHFIND_CLOSE_ENOUGH
                    || appearance == LocomotorAppearance::Hover
            },
            |jet| jet.get_treat_as_aircraft_for_loco_dist_to_goal(),
        );

        let Some(path) = self.data.current_path_snapshot.as_mut() else {
            // C++ returns zero (after its debug assertion) when POSITION_ON_PATH
            // has no Path. The native view does not consult a Unit projection.
            return 0.0;
        };
        let last_node = path.get_last_node_position().copied();
        if close_enough_3d || is_projectile {
            let Some(goal_position) = last_node.or(fallback_goal) else {
                // C++ reads the parent FSM goal on this branch. If neither that
                // goal nor a path tail exists, infinity avoids false arrival.
                return Real::INFINITY;
            };
            return (goal_position - position).length();
        }

        let (distance, mut goal_position) = if treat_as_aircraft {
            path.compute_flight_dist_to_goal(&position)
        } else {
            let info = if let Some(world) = world.as_deref_mut() {
                let Ok(ignore_cells) =
                    ai_owned_locomotion::ignored_obstacle_cells(world, ignore_obstacle_id)
                else {
                    return Real::INFINITY;
                };
                let pathfinder = world.pathfinder().expect("admitted owner pathfinder");
                let mut context = NativePathMovementContext::borrowed(
                    pathfinder,
                    legal_surfaces,
                    ignore_obstacle_id,
                    layer,
                    ignore_cells,
                );
                path.compute_point_on_path(&position, &mut context)
            } else {
                let Some(pathfinder) = the_ai().read().ok().and_then(|ai| ai.pathfinder()) else {
                    return Real::INFINITY;
                };
                let mut context = NativePathMovementContext::new(
                    pathfinder,
                    legal_surfaces,
                    ignore_obstacle_id,
                    layer,
                );
                path.compute_point_on_path(&position, &mut context)
            };
            (info.dist_along_path, info.pos_on_path)
        };
        if let Some(last_node) = last_node {
            goal_position = last_node;
        }

        let dx = goal_position.x - position.x;
        let dy = goal_position.y - position.y;
        clamp_goal_distance(distance, dx * dx + dy * dy, treat_as_aircraft)
    }

    pub(in crate::object::unit) fn get_legacy_locomotor_distance_to_goal(&self) -> Real {
        let Some(unit) = get_unit_arc(self.unit_id) else {
            return 0.0;
        };
        let Ok(guard) = unit.read() else {
            return 0.0;
        };
        let Some(loc_guard) = self.data.locomotor_set.get_active() else {
            return 0.0;
        };

        let obj_pos = guard.get_position();
        let is_projectile = guard
            .base_arc()
            .read()
            .ok()
            .map(|obj| obj.is_kind_of(KindOf::Projectile))
            .unwrap_or(false);
        let mut treat_as_aircraft = guard.path_extra_distance > PATHFIND_CLOSE_ENOUGH
            || loc_guard.get_appearance() == LocomotorAppearance::Hover;
        if let Some(jet_ai) = self.components.jet_ai.as_ref() {
            treat_as_aircraft = jet_ai.get_treat_as_aircraft_for_loco_dist_to_goal();
        }

        if let Some(active_path) = loc_guard.active_path.as_ref() {
            let last_waypoint = active_path.waypoints.last().copied();
            let goal_pos = last_waypoint
                .or(guard.target_position)
                .or_else(|| {
                    guard
                        .path_following_state
                        .as_ref()
                        .map(|state| state.goal_position)
                })
                .unwrap_or(obj_pos);

            if loc_guard.is_close_enough_dist_3d() || is_projectile {
                return (goal_pos - obj_pos).length();
            }

            let dx = goal_pos.x - obj_pos.x;
            let dy = goal_pos.y - obj_pos.y;
            let dist_sqr = dx * dx + dy * dy;
            if treat_as_aircraft {
                return clamp_goal_distance((goal_pos - obj_pos).length(), dist_sqr, true);
            }

            let dist_remaining = active_path.distance_remaining().max(0.0);
            let dist = if let Some(current_target) = active_path.current_target() {
                let delta = current_target - obj_pos;
                (delta.x * delta.x + delta.y * delta.y).sqrt() + dist_remaining
            } else {
                dist_remaining
            };
            return clamp_goal_distance(dist, dist_sqr, false);
        }

        if let Some(state) = guard.path_following_state.as_ref() {
            let delta = state.goal_position - obj_pos;
            return (delta.x * delta.x + delta.y * delta.y).sqrt();
        }

        0.0
    }

    pub(in crate::object::unit) fn set_locomotor_goal_none(&mut self) {
        let jet_keeps_air_goal = self.components.jet_ai.as_ref().is_some_and(|jet_ai| {
            jet_ai.is_takeoff_or_landing_in_progress()
                && jet_ai.allow_air_loco()
                && !jet_ai.allow_circling()
        });
        if jet_keeps_air_goal
            && let Some(owner) = self.native_owner()
            && let Ok(guard) = owner.read()
        {
            let (dir_x, dir_y) = guard.get_unit_direction_vector_2d();
            let mut desired = *guard.get_position();
            desired.x += dir_x * 1000.0;
            desired.y += dir_y * 1000.0;
            drop(guard);
            self.set_locomotor_goal_position_explicit(desired);
            return;
        }
        self.data.locomotor_goal_type = 0;
    }

    pub(in crate::object::unit) fn is_allowed_to_adjust_destination(&self) -> bool {
        let Some(chinook) = self.components.chinook_ai.as_ref() else {
            return true;
        };
        if self
            .data
            .locomotor_set
            .get_active()
            .is_some_and(|loco| loco.is_allowing_invalid_positions())
        {
            return false;
        }
        chinook.is_allowed_to_adjust_destination()
    }

    pub(in crate::object::unit) fn choose_locomotor_set(
        &mut self,
        set: LocomotorSetType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.choose_locomotor_set_with_lookup(set, None)
    }

    pub(in crate::object::unit) fn choose_locomotor_set_with_lookup(
        &mut self,
        set: LocomotorSetType,
        mut lookup: Option<&mut LocomotorTemplateLookup<'_>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let mut target_set = set;
        if self
            .components
            .chinook_ai
            .as_ref()
            .is_some_and(|chinook| chinook.is_landed())
        {
            target_set = LocomotorSetType::Taxiing;
        }
        if target_set == LocomotorSetType::Normal && self.data.locomotor_upgraded {
            target_set = LocomotorSetType::NormalUpgraded;
        }
        if let Some(desired) = self
            .components
            .jet_ai
            .as_ref()
            .and_then(|jet_ai| jet_ai.desired_locomotor_set())
        {
            target_set = desired;
        }

        if target_set == self.data.current_locomotor_set {
            return Ok(());
        }

        let Some(locomotors) = self.data.locomotor_sets.get(&target_set) else {
            return Ok(());
        };

        self.data.current_locomotor_set = target_set;

        let mut new_set = LocomotorSet::new();
        let owning_store = if lookup.is_some() {
            None
        } else {
            self.owning_locomotor_store()
        };
        for name in locomotors {
            let detached = lookup.is_some();
            let template = match lookup.as_deref_mut() {
                Some(lookup) => lookup(name.as_str())?.ok_or_else(|| {
                    format!("receiving locomotor definition {} absent", name.as_str())
                })?,
                None => match owning_store
                    .as_ref()
                    .and_then(|store| store.get_template(name.as_str()))
                {
                    Some(template) => template,
                    None => {
                        log::warn!("Locomotor template '{}' not found", name.as_str());
                        continue;
                    }
                },
            };
            new_set.add_locomotor(
                name.as_str().to_string(),
                if detached {
                    Locomotor::new_for_snapshot(template)
                } else {
                    Locomotor::new(template)
                },
            );
        }

        let prev_name = self
            .data
            .locomotor_set
            .active_name()
            .map(|name| name.to_string());
        self.data.locomotor_set = new_set;
        let new_name = self
            .data
            .locomotor_set
            .active_name()
            .map(|name| name.to_string());
        if prev_name != new_name
            && let Some(loco) = self.data.locomotor_set.get_active_mut()
        {
            loco.set_precise_z_pos(false);
            loco.set_no_slow_down(false);
            loco.set_ultra_accurate(false);
        }

        Ok(())
    }

    pub(in crate::object::unit) fn get_speed(&self) -> f32 {
        if let Some(owner) = self.owner.as_ref() {
            let Some(owner) = owner.upgrade() else {
                return 0.0;
            };
            let Ok(owner) = owner.read() else {
                return 0.0;
            };
            let Some(locomotor) = self.data.locomotor_set.get_active() else {
                return 0.0;
            };
            let body_state = owner
                .get_body_module()
                .and_then(|body| {
                    body.lock()
                        .ok()
                        .map(|body| to_locomotor_body_damage_type(body.get_damage_state()))
                })
                .unwrap_or(BodyDamageType::Pristine);
            // C++ AIGroup::recompute asks AIUpdateInterface::getCurLocomotorSpeed.
            return locomotor.get_max_speed_for_condition(body_state);
        }

        // Preserve the standalone Unit adapter when no native owner was captured.
        get_unit_arc(self.unit_id)
            .and_then(|unit| unit.read().ok().map(|guard| guard.current_speed))
            .unwrap_or(0.0)
    }

    pub(in crate::object::unit) fn is_doing_ground_movement(&self) -> bool {
        let Some(owner) = self.native_owner() else {
            return false;
        };
        let Ok(owner) = owner.read() else {
            return false;
        };
        self.is_doing_ground_movement_for_owner(&owner)
    }

    pub(super) fn is_doing_ground_movement_for_owner(&self, object: &Object) -> bool {
        self.is_doing_ground_movement_for_owner_with_world(object, None)
            .unwrap_or(false)
    }

    pub(in crate::object::unit) fn is_doing_ground_movement_for_owner_with_world(
        &self,
        object: &Object,
        world: Option<&dyn AiWorld>,
    ) -> Result<bool, String> {
        if self
            .components
            .jet_ai
            .as_ref()
            .is_some_and(|jet| jet.is_doing_ground_movement())
        {
            return Ok(true);
        }
        if object.is_disabled_by_type(DisabledType::DisabledUnmanned)
            && object.is_kind_of(KindOf::ProducedAtHelipad)
        {
            return Ok(true);
        }
        if self.data.locomotor_set.get_valid_surfaces() == SURFACE_AIR {
            return Ok(false);
        }
        let Some(locomotor) = self.data.locomotor_set.get_active() else {
            return Ok(false);
        };
        if locomotor.get_legal_surfaces() & SURFACE_AIR != 0 {
            return Ok(false);
        }
        if object.is_disabled_by_type(DisabledType::Held) {
            return Ok(false);
        }
        let above = match world {
            Some(world) => world.above_terrain(object)?,
            None => object.is_above_terrain(),
        };
        if above && let Some(physics) = object.get_physics() {
            let allows_fall = match physics.access() {
                Ok(physics) => physics.get_allow_to_fall(),
                Err(_) if world.is_none() => false,
                Err(_) => return Err("admitted owner physics poisoned".into()),
            };
            if allows_fall {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
