//! W3DTankDraw - Tank drawing with animated treads and turret
//!
//! Port of C++ W3DTankDraw.h/cpp
//! Reference: /GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/Module/W3DTankDraw.h
//!
//! Extends W3DModelDraw with:
//! - Animated tank treads with UV scrolling
//! - Tread debris particle effects
//! - Pivot vs drive speed handling
//! - Independent left/right/middle tread support

use super::draw_module::*;
use super::w3d_model_draw::*;
use crate::common::*;
use crate::helpers::{MeshUvOverrideState, TheGameClient, TheGameLogic, TheParticleSystemManager};
use game_engine::common::ini::{INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType, TimeOfDay};
use std::any::Any;

/// C++ `W3DTankDraw.cpp:286` ground-speed gate for TrackDebrisDirt.
const DEBRIS_THRESHOLD: Real = 0.00001;

/// Tread type classification
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreadType {
    Left,   // Left tread
    Right,  // Right tread
    Middle, // Middle tread (for some vehicles)
}

/// Information about a single tread sub-object
#[derive(Debug, Clone)]
struct TreadObjectInfo {
    /// Type of this tread
    tread_type: TreadType,

    /// Current UV scroll offset
    uv_offset: Real,

    /// Leaf mesh name after the W3D `Model.TREADS*` dot (C++ `meshName`).
    mesh_name: String,
}

impl TreadObjectInfo {
    fn new(tread_type: TreadType) -> Self {
        Self {
            tread_type,
            uv_offset: 0.0,
            mesh_name: String::new(),
        }
    }

    fn with_mesh(tread_type: TreadType, mesh_name: String) -> Self {
        Self {
            tread_type,
            uv_offset: 0.0,
            mesh_name,
        }
    }
}

fn tread_leaf_name(full_name: &str) -> Option<&str> {
    let leaf = full_name.rsplit_once('.').map(|(_, leaf)| leaf)?;
    if leaf.len() >= 6 && leaf[..6].eq_ignore_ascii_case("TREADS") {
        Some(leaf)
    } else {
        None
    }
}

fn classify_tread_leaf(leaf: &str) -> TreadType {
    match leaf.as_bytes().get(6).map(|b| b.to_ascii_uppercase()) {
        Some(b'L') => TreadType::Left,
        Some(b'R') => TreadType::Right,
        _ => TreadType::Middle,
    }
}

pub use game_engine::common::thing::draw_module_data::W3DTankDrawModuleData;

fn tank_data(data: &dyn ModuleData) -> &W3DTankDrawModuleData {
    let any = data as &dyn Any;
    if let Some(data) = any.downcast_ref::<W3DTankDrawModuleData>() {
        data
    } else {
        &any.downcast_ref::<super::w3d_overlord_tank_draw::W3DOverlordTankDrawModuleData>()
            .expect("expected tank draw data").base
    }
}

/// W3DTankDraw module instance
///
/// Reference: W3DTankDraw in W3DTankDraw.h
pub struct W3DTankDraw {
    /// Module data
    data: ModuleDataHandle,

    /// Base W3DModelDraw functionality
    base: W3DModelDraw,

    /// Tread sub-objects (up to MAX_TREADS_PER_TANK)
    treads: Vec<TreadObjectInfo>,

    /// Last direction vector (for calculating rotation)
    last_direction: Coord3D,

    /// Particle system IDs for tread debris
    tread_debris_left: Option<u32>,
    tread_debris_right: Option<u32>,

    /// Whether debris emitters are active
    debris_active: bool,

    /// Current velocity (for tread animation)
    current_velocity: Real,

    /// Maximum velocity (for speed fraction calculations)
    max_velocity: Real,
}

impl W3DTankDraw {

    pub fn new(data: W3DTankDrawModuleData) -> Self {
        Self::new_with_module_data(ModuleDataHandle::new(data))
    }

    pub fn new_with_module_data(data: ModuleDataHandle) -> Self {
        let base = W3DModelDraw::new_with_module_data(data.clone());

        Self {
            data,
            base,
            treads: Vec::new(),
            last_direction: Coord3D::new(1.0, 0.0, 0.0),
            tread_debris_left: None,
            tread_debris_right: None,
            debris_active: false,
            current_velocity: 0.0,
            max_velocity: 1.0,
        }
    }
    pub(crate) fn fx_bone_name_for_shot(
        &self,
        weapon_slot: usize,
        barrel_index: i32,
    ) -> Option<String> {
        self.base.fx_bone_name_for_shot(weapon_slot, barrel_index)
    }

    pub fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.base.bind_owner_id(owner_id);
    }

    pub fn owner_id(&self) -> Option<ObjectID> {
        self.base.owner_id()
    }

    pub fn set_animation_loop_duration(&mut self, num_frames: u32) {
        self.base.set_animation_loop_duration(num_frames);
    }

    pub fn set_animation_completion_time(&mut self, num_frames: u32) {
        self.base.set_animation_completion_time(num_frames);
    }

    pub fn set_animation_frame(&mut self, frame: i32) {
        self.base.set_animation_frame(frame);
    }

    pub fn show_sub_object(&mut self, name: &str, show: bool) {
        self.base.show_sub_object(name, show);
    }

    pub fn update_sub_objects(&mut self) {
        self.base.update_sub_objects();
    }

    /// Create tread debris particle emitters
    fn create_emitters(&mut self) {
        let Some(ps_manager) = TheParticleSystemManager::get() else {
            return;
        };
        let owner_id = self.base.owner_id();
        let drawable_attached = owner_id.is_some_and(|id| {
            TheGameClient::get().is_some_and(|client| client.find_drawable_by_id(id).is_some())
        });
        let guard = self.data.read();
        let data = tank_data(&*guard);

        if self.tread_debris_left.is_none() && !data.tread_debris_name_left.is_empty() {
            if let Some(id) =
                ps_manager.create_particle_system(Some(data.tread_debris_name_left.as_str()))
            {
                if drawable_attached {
                    if let Some(owner_id) = owner_id {
                        ps_manager.attach_particle_system_to_drawable(id, owner_id);
                    }
                }
                // C++ marks these do-not-save and creates them stopped.
                ps_manager.set_particle_system_saveable(id, false);
                ps_manager.stop_particle_system(id);
                self.tread_debris_left = Some(id);
            }
        }

        if self.tread_debris_right.is_none() && !data.tread_debris_name_right.is_empty() {
            if let Some(id) =
                ps_manager.create_particle_system(Some(data.tread_debris_name_right.as_str()))
            {
                if drawable_attached {
                    if let Some(owner_id) = owner_id {
                        ps_manager.attach_particle_system_to_drawable(id, owner_id);
                    }
                }
                // C++ marks these do-not-save and creates them stopped.
                ps_manager.set_particle_system_saveable(id, false);
                ps_manager.stop_particle_system(id);
                self.tread_debris_right = Some(id);
            }
        }
    }

    /// Destroy tread debris emitters
    fn toss_emitters(&mut self) {
        self.debris_active = false;
        if self.tread_debris_left.is_none() && self.tread_debris_right.is_none() {
            return;
        }
        let ids = [
            self.tread_debris_left.take(),
            self.tread_debris_right.take(),
        ];
        self.debris_active = false;
        if let Some(manager) = TheParticleSystemManager::get() {
            for id in ids.into_iter().flatten() {
                manager.destroy_particle_system(id);
            }
        }
    }

    /// Start creating move debris from tank treads
    fn start_move_debris(&mut self) {
        if self.debris_active {
            return;
        }
        if self.base.is_hidden() || self.base.fully_obscured_by_shroud() {
            return;
        }
        if self.tread_debris_left.is_none() && self.tread_debris_right.is_none() {
            return;
        }
        self.debris_active = true;
        if let Some(ps_manager) = TheParticleSystemManager::get() {
            if let Some(id) = self.tread_debris_left {
                ps_manager.start_particle_system(id);
            }
            if let Some(id) = self.tread_debris_right {
                ps_manager.start_particle_system(id);
            }
        }
    }

    /// Stop creating move debris
    fn stop_move_debris(&mut self) {
        if self.debris_active {
            self.debris_active = false;
            if let Some(ps_manager) = TheParticleSystemManager::get() {
                if let Some(id) = self.tread_debris_left {
                    ps_manager.stop_particle_system(id);
                }
                if let Some(id) = self.tread_debris_right {
                    ps_manager.stop_particle_system(id);
                }
            }
        }
    }

    fn place_emitters_at(&self, position: &Coord3D) {
        let Some(ps_manager) = TheParticleSystemManager::get() else {
            return;
        };
        if let Some(id) = self.tread_debris_left {
            ps_manager.set_particle_system_position(id, position);
        }
        if let Some(id) = self.tread_debris_right {
            ps_manager.set_particle_system_position(id, position);
        }
    }

    /// C++ `W3DTankDraw.cpp:309-335` start/stop + velocity/burst multipliers.
    fn update_move_debris(&mut self, vel_mag_sq: Real) {
        if vel_mag_sq > DEBRIS_THRESHOLD
            && !self.base.is_hidden()
            && !self.base.fully_obscured_by_shroud()
        {
            self.start_move_debris();
        } else {
            self.stop_move_debris();
        }

        let Some(ps_manager) = TheParticleSystemManager::get() else {
            return;
        };
        let vel_mag = vel_mag_sq.sqrt();
        let x = (0.5 * vel_mag + 0.1).min(1.0);
        let z = (vel_mag + 0.1).min(1.0);
        let vel_mult = Coord3D::new(x, x, z);
        if let Some(id) = self.tread_debris_left {
            ps_manager.set_particle_system_velocity_multiplier(id, &vel_mult);
            ps_manager.set_particle_system_burst_count_multiplier(id, z);
        }
        if let Some(id) = self.tread_debris_right {
            ps_manager.set_particle_system_velocity_multiplier(id, &vel_mult);
            ps_manager.set_particle_system_burst_count_multiplier(id, z);
        }
    }

    /// Live host pose/velocity. Emitter ids stay on this module.
    pub fn tick_live_move_debris(
        &mut self,
        position: [f32; 3],
        vel_mag_sq: Real,
        hidden: bool,
        shrouded: bool,
    ) {
        DrawModule::set_hidden(self, hidden);
        self.set_fully_obscured_by_shroud(shrouded);
        self.create_emitters();
        self.place_emitters_at(&Coord3D::new(position[0], position[1], position[2]));
        self.update_move_debris(vel_mag_sq);
    }

    /// Update tread sub-object pointers
    ///
    /// Finds tread sub-objects in the model and caches them for animation.
    fn update_tread_objects(&mut self) {
        if tank_data(&*self.data.read()).tread_animation_rate == 0.0 {
            self.treads.clear();
            return;
        }
        let Some(owner_id) = self.base.owner_id() else {
            self.treads.clear();
            return;
        };
        let Some(children) = self.base.peek_hlod_live_child_states_for_owner(owner_id) else {
            return;
        };
        if children.is_empty() {
            return;
        }
        let any_linear_offset = children.iter().any(|child| child.uv_animations_disabled);
        let previous = std::mem::take(&mut self.treads);
        for child in children {
            if self.treads.len() >= MAX_TREADS_PER_TANK {
                break;
            }
            let Some(leaf) = tread_leaf_name(&child.name) else {
                continue;
            };
            if any_linear_offset && !child.uv_animations_disabled {
                continue;
            }
            let uv_offset = previous
                .iter()
                .find(|tread| tread.mesh_name.eq_ignore_ascii_case(leaf))
                .map(|tread| tread.uv_offset)
                .unwrap_or(0.0);
            self.treads.push(TreadObjectInfo {
                tread_type: classify_tread_leaf(leaf),
                uv_offset,
                mesh_name: leaf.to_string(),
            });
        }
    }

    /// Update tread UV coordinates for animation
    ///
    /// # Arguments
    /// * `uv_delta` - Amount to scroll UV coordinates (based on speed and time)
    fn update_tread_positions(&mut self, uv_delta: Real) {
        for tread in &mut self.treads {
            let offset = match tread.tread_type {
                TreadType::Left => tread.uv_offset + uv_delta,
                TreadType::Right => tread.uv_offset - uv_delta,
                // The C++ path only explicitly handles L/R for pivot mode.
                // Keep middle treads moving in the same direction as left for stability.
                TreadType::Middle => tread.uv_offset + uv_delta,
            };
            tread.uv_offset = wrap_uv_offset(offset);
        }
    }

    fn publish_tread_uv_overrides(&self) {
        let Some(owner_id) = self.base.owner_id() else {
            return;
        };
        let Some(client) = TheGameClient::get() else {
            return;
        };
        let overrides: Vec<MeshUvOverrideState> = self
            .treads
            .iter()
            .filter(|tread| !tread.mesh_name.is_empty())
            .map(|tread| MeshUvOverrideState {
                mesh_name_prefix: tread.mesh_name.clone(),
                u_offset: tread.uv_offset,
                v_offset: 0.0,
            })
            .collect();
        if overrides.is_empty() {
            return;
        }
        let _ = client.with_active_object_model_draw(owner_id, |state| {
            state.mesh_uv_overrides = overrides;
        });
    }

    /// Update tread animation based on movement
    fn update_tread_animation(
        &mut self,
        velocity: Real,
        max_velocity: Real,
        turning: Real,
        is_motive: bool,
        direction: &Coord3D,
    ) {
        let handle = self.data.clone();
        let guard = handle.read();
        let data = tank_data(&*guard);
        if data.tread_animation_rate == 0.0 {
            self.last_direction = *direction;
            return;
        }

        let speed_fraction = if max_velocity > 0.0 {
            velocity / max_velocity
        } else {
            0.0
        };
        let tread_scroll_speed = data.tread_animation_rate;

        if self.treads.is_empty() {
            self.last_direction = *direction;
            return;
        }

        // C++ parity: when mostly stationary and turning, use left/right differential scrolling.
        if turning != 0.0 && speed_fraction < data.tread_pivot_speed_fraction {
            let angle_to_goal =
                direction.x * self.last_direction.x + direction.y * self.last_direction.y;
            if (1.0 - angle_to_goal).abs() > 0.00001 {
                if turning < 0.0 {
                    self.update_tread_positions(-tread_scroll_speed);
                } else {
                    self.update_tread_positions(tread_scroll_speed);
                }
            }
            self.last_direction = *direction;
            return;
        }

        // C++ parity: moving straight at speed uses uniform scroll on all treads.
        // `m_lastDirection` is updated only in the pivot branch (W3DTankDraw.cpp:362).
        if is_motive && speed_fraction >= data.tread_drive_speed_fraction {
            for tread in &mut self.treads {
                let offset = tread.uv_offset - tread_scroll_speed;
                tread.uv_offset = wrap_uv_offset(offset);
            }
        }
    }
}

impl Drop for W3DTankDraw {
    fn drop(&mut self) {
        self.toss_emitters();
    }
}

impl Module for W3DTankDraw {
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_object_created(&mut self) {
        self.base.on_object_created();
    }

    fn on_drawable_bound_to_object(&mut self) {
        self.base.on_drawable_bound_to_object();
        self.create_emitters();
        self.update_tread_objects();
    }

    fn preload_assets(&mut self, time_of_day: TimeOfDay) {
        self.base.preload_assets(time_of_day);
    }

    fn on_delete(&mut self) {
        self.toss_emitters();
        self.base.on_delete();
    }

    fn get_module_name_key(&self) -> NameKeyType {
        NameKeyGenerator::name_to_key("W3DTankDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DTankDraw")
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}

impl DrawModule for W3DTankDraw {
    fn bind_owner_id(&mut self, owner_id: ObjectID) {
        W3DTankDraw::bind_owner_id(self, owner_id);
    }

    fn set_animation_loop_duration(&mut self, num_frames: u32) {
        W3DTankDraw::set_animation_loop_duration(self, num_frames);
    }

    fn set_animation_completion_time(&mut self, num_frames: u32) {
        W3DTankDraw::set_animation_completion_time(self, num_frames);
    }

    fn set_animation_frame(&mut self, frame: i32) {
        W3DTankDraw::set_animation_frame(self, frame);
    }

    fn show_sub_object(&mut self, name: &str, show: bool) {
        W3DTankDraw::show_sub_object(self, name, show);
    }

    fn update_sub_objects(&mut self) {
        W3DTankDraw::update_sub_objects(self);
    }

    fn fx_bone_name_for_shot(&self, weapon_slot: usize, barrel_index: i32) -> Option<String> {
        W3DTankDraw::fx_bone_name_for_shot(self, weapon_slot, barrel_index)
    }

    fn native_state_particle_count(&self) -> usize {
        self.base.native_state_particle_count()
            + [self.tread_debris_left, self.tread_debris_right]
                .into_iter()
                .flatten()
                .count()
    }

    fn retire_native_state_particles(&mut self, receiver: &mut dyn ClientParticleStateRuntime) {
        // Derived vehicle emitters retire before W3DModelDraw's state emitters.
        // Clear the actual slots before callbacks so Drop cannot rediscover a manager.
        let ids = [
            self.tread_debris_left.take(),
            self.tread_debris_right.take(),
        ];
        self.debris_active = false;
        for id in ids.into_iter().flatten() {
            receiver.destroy_particle_system(id);
        }
        self.base.retire_native_state_particles(receiver);
    }

    fn on_drawable_bound_to_object_with_context(
        &mut self,
        binding: &DrawModuleBindingContext,
        drawable: &ModelDrawContext,
    ) -> bool {
        let handled = self
            .base
            .on_drawable_bound_to_object_with_context(binding, drawable);
        self.create_emitters();
        self.update_tread_objects();
        handled
    }

    fn do_draw_module(
        &mut self,
        transform_mtx: &Matrix3D,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        self.do_draw_module_for_owner(transform_mtx, None, time);
    }

    fn do_draw_module_for_owner(
        &mut self,
        transform_mtx: &Matrix3D,
        driver: Option<&crate::object::drawable::DrawableRenderOwner<'_>>,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        // C++ W3DTankDraw.cpp:288-291 — frozen tactical view or script time skips the whole draw.
        if time.is_frozen() {
            return;
        }
        self.update_tread_objects();
        let mut direction = Coord3D::new(transform_mtx.x_axis.x, transform_mtx.x_axis.y, 0.0);
        let mut turning = 0.0;
        let mut is_motive = false;

        if let Some(owner_id) = self.base.owner_id() {
            let _ = crate::object::registry::OBJECT_REGISTRY.with_object(owner_id, |owner_guard| {
                let (dir_x, dir_y) = owner_guard.get_unit_direction_vector_2d();
                if dir_x != 0.0 || dir_y != 0.0 {
                    direction = Coord3D::new(dir_x, dir_y, 0.0);
                }

                if let Some(physics) = owner_guard.get_physics() {
                    if let Ok(physics_guard) = physics.access() {
                        let velocity = physics_guard.get_velocity();
                        self.current_velocity =
                            (velocity.x * velocity.x + velocity.y * velocity.y).sqrt();
                        turning = physics_guard.get_turning();
                        is_motive = physics_guard.is_motive();
                    }
                }

                if let Some(ai) = owner_guard.get_ai_update_interface() {
                    if let Ok(ai_guard) = ai.lock() {
                        let locomotor_speed = owner_guard.cur_locomotor_speed_with_ai(&*ai_guard);
                        if locomotor_speed > 0.0 {
                            self.max_velocity = locomotor_speed;
                        }
                    }
                }
            });
        }

        if self.max_velocity <= 0.0 {
            self.max_velocity = 1.0;
        }

        // Update tread animation
        self.update_tread_animation(
            self.current_velocity,
            self.max_velocity,
            turning,
            is_motive,
            &direction,
        );

        self.update_move_debris(self.current_velocity * self.current_velocity);

        // Draw base model (includes turret positioning and recoil)
        self.base
            .do_draw_module_for_owner(transform_mtx, driver, time);
        self.publish_tread_uv_overrides();

        // When render object system is implemented:
        // Reference: C++ W3DTankDraw.cpp - tread rendering
        // - Treads are rendered as part of the base model
        // - UV offsets have already been applied to tread materials
        // - No additional rendering needed here
    }

    fn set_shadows_enabled(&mut self, enable: bool) {
        self.base.set_shadows_enabled(enable);
    }

    fn release_shadows(&mut self) {
        self.base.release_shadows();
    }

    fn allocate_shadows(&mut self) {
        self.base.allocate_shadows();
    }

    fn set_fully_obscured_by_shroud(&mut self, fully_obscured: bool) {
        if fully_obscured && self.base.fully_obscured_by_shroud() != fully_obscured {
            self.stop_move_debris();
        }
        self.base.set_fully_obscured_by_shroud(fully_obscured);
    }

    fn set_hidden(&mut self, hidden: bool) {
        DrawModule::set_hidden(&mut self.base, hidden);
        if hidden {
            self.stop_move_debris();
        }
    }

    fn is_visible(&self) -> bool {
        self.base.is_visible()
    }

    fn react_to_transform_change(
        &mut self,
        old_mtx: &Matrix3D,
        old_pos: &Coord3D,
        old_angle: Real,
    ) {
        self.base
            .react_to_transform_change(old_mtx, old_pos, old_angle);
    }

    fn react_to_geometry_change(&mut self) {
        self.base.react_to_geometry_change();

        // Model changed, re-find tread sub-objects
        self.update_tread_objects();
    }

    fn get_object_draw_interface(&self) -> Option<&dyn ObjectDrawInterface> {
        Some(&self.base as &dyn ObjectDrawInterface)
    }

    fn get_object_draw_interface_mut(&mut self) -> Option<&mut dyn ObjectDrawInterface> {
        Some(&mut self.base as &mut dyn ObjectDrawInterface)
    }
}

super::drawable_archive::delegate_model_continuation!(W3DTankDraw);

/// Maximum number of treads per tank
#[allow(dead_code)]
const MAX_TREADS_PER_TANK: usize = 4;

fn wrap_uv_offset(offset: Real) -> Real {
    offset - offset.floor()
}
