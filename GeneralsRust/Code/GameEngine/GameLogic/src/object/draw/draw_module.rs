//! Base DrawModule trait and interfaces
//!
//! Port of C++ DrawModule.h
//! Reference: /GeneralsMD/Code/GameEngine/Include/Common/DrawModule.h

use crate::common::*;
use crate::effects::FXList;

#[path = "client_particle_bones.rs"]
mod client_particle_bones;
#[path = "projectile_launch.rs"]
mod projectile_launch;
// `RGBColor` moved to `generals_presentation::draw` under hq-z1ahpj.1.
pub use generals_presentation::draw::{RGBColor, TracerVisualInput};

pub use client_particle_bones::{
    ClientParticleBoneRuntime, ClientParticleStateRuntime, InstalledStateParticleRow,
    NativeStateParticleContext, NativeStateParticlePreparation,
};
use game_engine::common::thing::module::{Module, ModuleData, ModuleInterfaceType, ModuleType};
pub use projectile_launch::ProjectileLaunchPlan;
use std::any::Any;
use std::fmt::Debug;

/// Terrain decal types for ground effects
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerrainDecalType {
    Demoralized,
    Horde,
    HordeWithNationalismUpgrade,
    HordeVehicle,
    HordeWithNationalismUpgradeVehicle,
    Crate,
    HordeWithFanaticismUpgrade,
    ChemSuit,
    None,
    ShadowTexture,
}

/// Shadow types for drawable objects
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowType {
    None,
    Volume, // 3D shadow volume
    Decal,  // Projected shadow decal
    Blob,   // Simple blob shadow
    Hybrid, // Combination approach
}

/// Base trait for all DrawModule data
pub trait DrawModuleData: ModuleData + Debug {
    fn as_any(&self) -> &dyn Any;
}

/// Values borrowed from the driving Drawable for one synchronous callback.
/// They are never retained by a draw module and do not mirror its runtime.
#[derive(Debug, Clone, Copy)]
pub struct ModelDrawContext {
    pub(crate) instance_scale: Real,
    pub(crate) state_particles: bool,
}

/// Exact owner facts needed by W3D binding; no Object ID rediscovery.
/// The visual-owner link is the Drawable's already admitted world, narrowed
/// to presentation hooks. It is weak for the same reason as the Drawable link:
/// the world may own presentation drawables and must never be retained by a
/// module. Legacy ownerless construction leaves it empty.
#[derive(Debug, Clone)]
pub struct DrawModuleBindingContext {
    pub(crate) owner_id: ObjectID,
    pub(crate) indicator_color: Color,
    pub(crate) visual_owner: Option<crate::helpers::DrawableVisualOwner>,
}

impl DrawModuleBindingContext {
    pub(crate) fn from_owner(owner: &crate::object::Object) -> Self {
        let night = crate::helpers::TheGlobalData::get()
            .map(|data| data.get_time_of_day() == crate::common::audio::TimeOfDay::Night)
            .unwrap_or(false);
        Self {
            owner_id: owner.get_id(),
            indicator_color: if night {
                owner.get_night_indicator_color()
            } else {
                owner.get_indicator_color()
            },
            visual_owner: None,
        }
    }
}

/// Base trait for all Draw Modules
///
/// Draw modules handle the visual representation of game objects.
/// They are responsible for rendering, animation, and visual effects.
///
/// Reference: DrawModule in /GeneralsMD/Code/GameEngine/Include/Common/DrawModule.h
pub trait DrawModule: Module {
    /// Handle exact-owner binding without reacquiring Object or Drawable.
    /// False keeps the existing non-model binding and Module callback path.
    fn on_drawable_bound_to_object_with_context(
        &mut self,
        _binding: &DrawModuleBindingContext,
        _drawable: &ModelDrawContext,
    ) -> bool {
        false
    }

    /// Render the module with the given transform
    ///
    /// # Arguments
    /// * `transform_mtx` - World transform matrix for positioning
    fn do_draw_module(
        &mut self,
        transform_mtx: &Matrix3D,
        time: &crate::helpers::DrawTimeObservation,
    );

    /// Render with the driving Drawable borrowed for this synchronous callback.
    /// The borrow is never retained; unrelated modules keep their existing callback.
    fn do_draw_module_for_owner(
        &mut self,
        transform_mtx: &Matrix3D,
        _driver: Option<&crate::object::drawable::DrawableRenderOwner<'_>>,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        self.do_draw_module(transform_mtx, time);
    }

    /// Enable or disable shadow casting
    ///
    /// # Arguments
    /// * `enable` - True to enable shadows, false to disable
    fn set_shadows_enabled(&mut self, enable: bool);

    /// Release shadow resources (for Options screen)
    fn release_shadows(&mut self);

    /// Allocate shadow resources (for Options screen)
    fn allocate_shadows(&mut self);

    /// Set terrain decal type
    ///
    /// # Arguments
    /// * `decal_type` - Type of terrain decal to display
    fn set_terrain_decal(&mut self, decal_type: TerrainDecalType) {
        // Default implementation does nothing
        let _ = decal_type;
    }

    /// Set terrain decal size
    ///
    /// # Arguments
    /// * `x` - Width of decal
    /// * `y` - Height of decal
    fn set_terrain_decal_size(&mut self, _x: Real, _y: Real) {
        // Default implementation does nothing
    }

    /// Set drawable hidden state (matches C++ DrawModule::setHidden).
    fn set_hidden(&mut self, _hidden: bool) {
        // PARITY_NOTE: C++ DrawModule has no shared hidden-state storage at the base class.
        // Modules that own concrete client primitives must override this hook themselves.
    }

    /// Set terrain decal opacity
    ///
    /// # Arguments
    /// * `opacity` - Opacity value (0.0 = transparent, 1.0 = opaque)
    fn set_terrain_decal_opacity(&mut self, _opacity: Real) {
        // Default implementation does nothing
    }

    /// Set whether this object is fully obscured by shroud
    ///
    /// # Arguments
    /// * `fully_obscured` - True if completely hidden by fog of war
    fn set_fully_obscured_by_shroud(&mut self, fully_obscured: bool);

    /// Check if this drawable is currently visible
    ///
    /// Used for limiting tree sway and other performance optimizations
    /// to visible objects only.
    ///
    /// # Returns
    /// True if visible, false if culled or hidden
    fn is_visible(&self) -> bool {
        true // Default to visible
    }

    /// React to object transform change
    ///
    /// Called when the object's position, rotation, or scale changes.
    ///
    /// # Arguments
    /// * `old_mtx` - Previous transform matrix
    /// * `old_pos` - Previous position
    /// * `old_angle` - Previous rotation angle
    fn react_to_transform_change(&mut self, old_mtx: &Matrix3D, old_pos: &Coord3D, old_angle: Real);

    /// React to geometry change
    ///
    /// Called when the object's geometry (model, mesh, etc.) changes.
    fn react_to_geometry_change(&mut self);

    /// Update particle systems that are attached to animated bones.
    fn update_bones_for_client_particle_systems(&mut self) -> bool {
        false
    }

    /// Update against the particle manager and pose of the receiving Drawable.
    /// No object registry or active-world lookup is permitted by this operation.
    fn update_particle_bones_with_receiver(
        &mut self,
        receiver: &mut dyn ClientParticleBoneRuntime,
    ) -> bool {
        self.get_object_draw_interface_mut()
            .is_some_and(|draw| draw.update_particle_bones_with_receiver(receiver))
    }

    /// Update from the Drawable that is already driving this callback.
    fn update_bones_for_client_particle_systems_for_owner(
        &mut self,
        _owner: &crate::object::drawable::DrawableRenderOwner<'_>,
    ) -> bool {
        self.update_bones_for_client_particle_systems()
    }

    /// Include resources owned by derived Draw modules, not only their model base.
    fn native_state_particle_count(&self) -> usize {
        self.get_object_draw_interface()
            .map_or(0, |draw| draw.native_state_particle_count())
    }

    /// Retire the installed module through its receiving manager before Drop.
    fn retire_native_state_particles(&mut self, receiver: &mut dyn ClientParticleStateRuntime) {
        if let Some(draw) = self.get_object_draw_interface_mut() {
            draw.retire_native_state_particles(receiver);
        }
    }

    /// Check if this is a laser beam
    ///
    /// # Returns
    /// True if this is a laser draw module
    fn is_laser(&self) -> bool {
        false
    }

    /// Get ObjectDrawInterface if this module supports it
    fn get_object_draw_interface(&self) -> Option<&dyn ObjectDrawInterface> {
        None
    }

    /// Get mutable ObjectDrawInterface if this module supports it
    fn get_object_draw_interface_mut(&mut self) -> Option<&mut dyn ObjectDrawInterface> {
        None
    }

    /// Get DebrisDrawInterface if this module supports it
    fn get_debris_draw_interface(&self) -> Option<&dyn DebrisDrawInterface> {
        None
    }

    /// Get mutable DebrisDrawInterface if this module supports it
    fn get_debris_draw_interface_mut(&mut self) -> Option<&mut dyn DebrisDrawInterface> {
        None
    }

    /// Get TracerDrawInterface if this module supports it
    fn get_tracer_draw_interface(&self) -> Option<&dyn TracerDrawInterface> {
        None
    }

    /// Get mutable TracerDrawInterface if this module supports it
    fn get_tracer_draw_interface_mut(&mut self) -> Option<&mut dyn TracerDrawInterface> {
        None
    }

    /// Get RopeDrawInterface if this module supports it
    fn get_rope_draw_interface(&self) -> Option<&dyn RopeDrawInterface> {
        None
    }

    /// Get mutable RopeDrawInterface if this module supports it
    fn get_rope_draw_interface_mut(&mut self) -> Option<&mut dyn RopeDrawInterface> {
        None
    }

    /// Get LaserDrawInterface if this module supports it
    fn get_laser_draw_interface(&self) -> Option<&dyn LaserDrawInterface> {
        None
    }

    /// Get mutable LaserDrawInterface if this module supports it
    fn get_laser_draw_interface_mut(&mut self) -> Option<&mut dyn LaserDrawInterface> {
        None
    }

    /// Original unbound creation callback with receiving template sounds.
    /// Modules without truck-family sound slots keep the plain creation callback.
    fn on_created_with_receiving_sounds(
        &mut self,
        _landing: Option<&str>,
        _powerslide: Option<&str>,
    ) {
        self.on_object_created();
    }

    /// Rebind the receiving Object identity on the installed module.
    /// Modules without owner-dependent state keep the no-op default.
    fn bind_owner_id(&mut self, _object_id: ObjectID) {}

    /// Set animation to loop in N frames (C++ Drawable::setAnimationLoopDuration).
    fn set_animation_loop_duration(&mut self, _num_frames: u32) {}

    /// Set animation completion time (C++ Drawable::setAnimationCompletionTime).
    fn set_animation_completion_time(&mut self, _num_frames: u32) {}

    /// Manually set the current animation to a specific frame.
    fn set_animation_frame(&mut self, _frame: i32) {}

    /// Show or hide a named sub-object (C++ Drawable::showSubObject).
    fn show_sub_object(&mut self, _name: &str, _show: bool) {}

    /// Apply pending sub-object visibility changes (C++ Drawable::updateSubObjects).
    fn update_sub_objects(&mut self) {}

    /// Resolve the firing FX bone for a shot, if this module tracks weapon barrels.
    fn fx_bone_name_for_shot(&self, _weapon_slot: usize, _barrel_index: i32) -> Option<String> {
        None
    }

    /// Preserve requested draw state for an object-aware terrain decal.
    /// Returns true when the module owns the model-style decal flow and the
    /// driving Drawable must continue the object-aware allocation sequence.
    fn set_terrain_decal_type_for_object(
        &mut self,
        _decal_type: TerrainDecalType,
        _owner: &crate::object::Object,
    ) -> bool {
        false
    }

    /// Missing attach-cache query needed by the driving Drawable.
    fn terrain_decal_attachment_query(&self) -> Option<AsciiString> {
        None
    }

    /// C++ setTerrainDecal/adjustTransformMtx using the actual borrowed owner.
    fn prepare_terrain_decal_for_object(
        &mut self,
        _decal_type: TerrainDecalType,
        _owner: &crate::object::Object,
        _drawable_transform: &Matrix3D,
        _queried_offset: Option<Coord3D>,
    ) -> Option<crate::object::draw::client_visual::TerrainDecalDesc> {
        None
    }
}

/// Interface for full object drawing with model conditions
///
/// Reference: ObjectDrawInterface in DrawModule.h
pub trait ObjectDrawInterface {
    /// Bind this model's receiving terrain track through the client callback.
    /// Type-erased replacement for the concrete W3DModelDraw leak.
    fn bind_receiving_terrain_track(
        &mut self,
        _bind: &mut dyn FnMut(&str) -> Option<generals_presentation::draw::NativeTerrainTrackBinding>,
    ) -> bool {
        false
    }

    /// Borrow the installed receiving terrain track binding, if any.
    fn receiving_terrain_track(
        &self,
    ) -> Option<&generals_presentation::draw::NativeTerrainTrackBinding> {
        None
    }

    /// Whether the receiving track is currently obscured by shroud.
    fn receiving_track_obscured_by_shroud(&self) -> bool {
        false
    }

    /// Receiving native Object facts, before original onObjectCreated callbacks.
    fn bind_native_owner(&mut self, _owner_id: ObjectID, _indicator_rgb: [u8; 3]) {}
    fn native_state_particle_count(&self) -> usize {
        0
    }
    fn set_native_particle_visibility(
        &mut self,
        _hidden: bool,
        _fully_obscured: bool,
        _receiver: &mut dyn ClientParticleStateRuntime,
    ) {
    }
    fn retire_native_state_particles(&mut self, _receiver: &mut dyn ClientParticleStateRuntime) {}

    fn prepare_state_particles_with_receiver(
        &mut self,
        _context: &NativeStateParticleContext,
        _receiver: &mut dyn ClientParticleStateRuntime,
    ) -> Result<NativeStateParticlePreparation, String> {
        Ok(NativeStateParticlePreparation::UnsupportedModule)
    }

    /// Query without discovering an active Drawable or object registry.
    /// Original ObjectDrawInterface first-success animated-particle operation.
    fn update_particle_bones_with_receiver(
        &mut self,
        _receiver: &mut dyn ClientParticleBoneRuntime,
    ) -> bool {
        false
    }

    /// Get render object information (client-only)
    ///
    /// WARNING: This method must ONLY be called from the client, NEVER from game logic.
    ///
    /// # Arguments
    /// * `pos` - Output position
    /// * `bounding_sphere_radius` - Output bounding sphere radius
    /// * `transform` - Output transform matrix
    ///
    /// # Returns
    /// True if successful, false if render object not available
    fn client_only_get_render_obj_info(
        &self,
        pos: &mut Coord3D,
        bounding_sphere_radius: &mut Real,
        transform: &mut Matrix3D,
    ) -> bool;

    /// Get render object bounding box (client-only)
    ///
    /// # Arguments
    /// * `boundbox` - Output oriented bounding box
    ///
    /// # Returns
    /// True if successful
    fn client_only_get_render_obj_bound_box(&self, boundbox: &mut BoundingBox) -> bool;

    /// Get bone transform by name (client-only)
    ///
    /// # Arguments
    /// * `bone_name` - Name of bone to query
    /// * `transform` - Output transform matrix
    ///
    /// # Returns
    /// True if bone found
    fn client_only_get_render_obj_bone_transform(
        &self,
        bone_name: &AsciiString,
        transform: &mut Matrix3D,
    ) -> bool;

    /// Query without rediscovering the already borrowed Drawable.
    fn client_only_get_render_obj_bone_transform_for_owner(
        &self,
        _owner: &crate::object::drawable::DrawableRenderOwner<'_>,
        bone_name: &AsciiString,
        transform: &mut Matrix3D,
    ) -> bool {
        self.client_only_get_render_obj_bone_transform(bone_name, transform)
    }

    /// Get pristine bone positions for a condition state
    ///
    /// Returns bone positions from the default model state (at origin, default rotation).
    /// Looks for bones named "boneNamePrefixQQ" where QQ is 01, 02, 03, etc.
    ///
    /// # Arguments
    /// * `condition` - Model condition to query
    /// * `bone_name_prefix` - Prefix of bone names to search for
    /// * `start_index` - Starting index (1-based, use 0 for no suffix)
    /// * `positions` - Output array for bone positions
    /// * `transforms` - Output array for bone transforms
    /// * `max_bones` - Maximum number of bones to retrieve
    ///
    /// # Returns
    /// Number of bones found and copied
    fn get_pristine_bone_positions(
        &self,
        condition: &ModelConditionFlags,
        bone_name_prefix: &str,
        start_index: i32,
        positions: &mut [Coord3D],
        transforms: &mut [Matrix3D],
        max_bones: usize,
    ) -> usize;

    /// Get current bone positions in world space
    ///
    /// # Arguments
    /// * `bone_name_prefix` - Prefix of bone names
    /// * `start_index` - Starting index
    /// * `positions` - Output positions
    /// * `transforms` - Output transforms
    /// * `max_bones` - Maximum bones to retrieve
    ///
    /// # Returns
    /// Number of bones found
    fn get_current_bone_positions(
        &self,
        bone_name_prefix: &str,
        start_index: i32,
        positions: &mut [Coord3D],
        transforms: &mut [Matrix3D],
        max_bones: usize,
    ) -> usize;

    /// Get projectile launch offset for weapon
    ///
    /// # Arguments
    /// * `condition` - Current model condition
    /// * `weapon_slot` - Weapon slot index
    /// * `barrel_index` - Specific barrel to use
    /// * `launch_pos` - Output launch position
    /// * `turret_type` - Turret to use for pivot data
    /// * `turret_rot_pos` - Output turret rotation pivot position
    /// * `turret_pitch_pos` - Output turret pitch pivot position
    ///
    /// # Returns
    /// True if launch position found
    fn get_projectile_launch_offset(
        &self,
        condition: &ModelConditionFlags,
        weapon_slot: usize,
        barrel_index: i32,
        launch_pos: &mut Matrix3D,
        turret_type: TurretType,
        turret_rot_pos: &mut Coord3D,
        turret_pitch_pos: &mut Coord3D,
    ) -> bool;

    /// Freeze the selected state outputs before querying the driving Drawable.
    /// The returned plan performs no callbacks and never retains module state.
    fn prepare_projectile_launch_offset(
        &self,
        condition: &ModelConditionFlags,
        weapon_slot: usize,
        barrel_index: i32,
        turret_type: TurretType,
    ) -> Option<ProjectileLaunchPlan>;

    /// Commit a cold query after the caller has released every module guard.
    /// Returns the first cache result, including a missing bone's zero offset.
    fn cache_projectile_attachment(&mut self, bone: &str, offset: Coord3D) -> Coord3D;

    /// Update projectile clip status
    ///
    /// Shows/hides projectile geometry based on remaining ammo.
    ///
    /// # Arguments
    /// * `shots_remaining` - Shots left in clip
    /// * `max_shots` - Maximum shots in clip
    /// * `weapon_slot` - Weapon slot index
    fn update_projectile_clip_status(
        &mut self,
        shots_remaining: u32,
        max_shots: u32,
        weapon_slot: usize,
    );

    /// Update visual representation of carried supplies
    ///
    /// # Arguments
    /// * `max_supply` - Maximum supply capacity
    /// * `current_supply` - Current supply amount
    fn update_supply_status(&mut self, max_supply: i32, current_supply: i32);

    /// Set hidden state
    ///
    /// # Arguments
    /// * `hidden` - True to hide, false to show
    fn set_hidden(&mut self, hidden: bool);

    /// Notify the draw module that a dependent drawable is ready for explicit draw.
    /// Mirrors C++ `ObjectDrawInterface::notifyDrawModuleDependencyCleared`.
    fn notify_draw_module_dependency_cleared(&mut self) {
        // PARITY_NOTE: only object/model draw modules participate in dependency-driven
        // explicit draw unblocking; non-model implementations intentionally do nothing.
    }

    /// Replace model condition state
    ///
    /// # Arguments
    /// * `condition` - New model condition flags
    fn replace_model_condition_state(&mut self, condition: &ModelConditionFlags);

    /// Use the exact borrowed Drawable facts during synchronous propagation.
    fn replace_model_condition_state_with_context(
        &mut self,
        condition: &ModelConditionFlags,
        _drawable: &ModelDrawContext,
    ) {
        self.replace_model_condition_state(condition);
    }

    /// C++ `ObjectDrawInterface::replaceIndicatorColor`.
    fn replace_indicator_color(&mut self, _color: i32) {}

    fn replace_indicator_color_with_context(&mut self, color: i32, _drawable: &ModelDrawContext) {
        self.replace_indicator_color(color);
    }

    /// Handle weapon fire FX
    ///
    /// # Arguments
    /// * `weapon_slot` - Weapon slot that fired
    /// * `barrel_index` - Specific barrel that fired
    /// * `victim_pos` - Position of target
    ///
    /// # Returns
    /// True if FX handled
    fn handle_weapon_fire_fx(
        &mut self,
        weapon_slot: usize,
        barrel_index: i32,
        fx: Option<&crate::effects::FXList>,
        victim_pos: &Coord3D,
        weapon_speed: f32,
        damage_radius: f32,
        source_pose: Option<&WeaponFireFxSource>,
        live_bone: Option<&crate::common::Matrix3D>,
    ) -> bool;

    /// Get number of weapon barrels for a slot
    ///
    /// # Arguments
    /// * `weapon_slot` - Weapon slot to query
    ///
    /// # Returns
    /// Number of barrels
    fn get_barrel_count(&self, weapon_slot: usize) -> i32;
}

/// Logic pose captured at the firing boundary. Draw modules consume these
/// values without looking up or locking the live shooter again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponFireFxSource {
    pub position: Coord3D,
    pub transform: crate::common::Matrix3D,
}

/// Interface for debris particles
///
/// Reference: DebrisDrawInterface in DrawModule.h
pub trait DebrisDrawInterface {
    /// Set debris model name and appearance
    ///
    /// # Arguments
    /// * `name` - Model name
    /// * `color` - Color tint
    /// * `shadow_type` - Type of shadow to cast
    fn set_model_name(&mut self, name: AsciiString, color: Color, shadow_type: ShadowType);

    /// Set debris animation names
    ///
    /// # Arguments
    /// * `initial` - Initial animation
    /// * `flying` - Animation while airborne
    /// * `final_anim` - Final landing animation
    /// * `final_fx` - FX to play on final impact
    fn set_anim_names(
        &mut self,
        initial: AsciiString,
        flying: AsciiString,
        final_anim: AsciiString,
        final_fx: Option<&FXList>,
    );
}

/// Interface for tracer bullets
///
/// Reference: TracerDrawInterface in DrawModule.h
pub trait TracerDrawInterface {
    /// Set tracer parameters
    ///
    /// # Arguments
    /// * `speed` - Speed of tracer in units/second
    /// * `length` - Length of tracer trail
    /// * `width` - Width of tracer
    /// * `color` - RGB color
    /// * `initial_opacity` - Starting opacity (0.0-1.0)
    fn set_tracer_parms(
        &mut self,
        speed: Real,
        length: Real,
        width: Real,
        color: &RGBColor,
        initial_opacity: Real,
    );

    /// Apply the renderer-owned visual/lifetime snapshot in C++ order:
    /// tracer parameters first, then the expiration date consumed by draw.
    fn set_tracer_input(&mut self, input: &TracerVisualInput) {
        self.set_tracer_parms(
            input.speed_in_dist_per_frame,
            input.length,
            input.width,
            &input.color,
            input.initial_opacity,
        );
        self.set_expiration_date(input.expiration_date);
    }

    /// C++ `Drawable::setExpirationDate` consumed by `W3DTracerDraw::doDrawModule`.
    fn set_expiration_date(&mut self, _expiration_date: UnsignedInt) {}

    /// Advance tracer Line3D state and return its presentation geometry for `current_frame`.
    fn draw_geometry_at_frame(
        &mut self,
        _transform_mtx: &Matrix3D,
        _current_frame: u32,
    ) -> Option<game_engine::common::system::SceneLineDesc> {
        None
    }
}

/// Interface for rope rendering
///
/// Reference: RopeDrawInterface in DrawModule.h
pub trait RopeDrawInterface {
    /// Initialize rope parameters
    fn init_rope_parms(
        &mut self,
        length: Real,
        width: Real,
        color: &RGBColor,
        wobble_len: Real,
        wobble_amp: Real,
        wobble_rate: Real,
    );

    /// Set current rope length
    fn set_rope_cur_len(&mut self, length: Real);

    /// Set rope speed and acceleration
    fn set_rope_speed(&mut self, cur_speed: Real, max_speed: Real, accel: Real);
}

/// Interface for laser beams
///
/// Reference: LaserDrawInterface in DrawModule.h
pub trait LaserDrawInterface {
    /// Get laser template width
    ///
    /// # Returns
    /// Width of laser beam from template
    fn get_laser_template_width(&self) -> Real;

    /// Whether the laser geometry cache needs a fresh update input.
    fn is_self_dirty(&self) -> bool {
        false
    }

    /// Render the canonical laser using its driving Drawable's current update.
    fn draw_from_update(
        &mut self,
        _input: generals_presentation::draw::LaserDrawInput,
        _driver: Option<&crate::object::drawable::DrawableRenderOwner<'_>>,
    ) {
    }

    /// Texture name used to query aspect ratio for laser beam geometry.
    fn laser_texture_name(&self) -> String {
        String::new()
    }

    /// Recompute laser geometry with caller-supplied texture aspect and terrain height query.
    fn geometry_with_services(
        &mut self,
        _input: generals_presentation::draw::LaserDrawInput,
        _texture_aspect: Real,
        _terrain_height: &mut dyn FnMut(Real, Real) -> Option<Real>,
    ) -> Vec<game_engine::common::system::SceneLineDesc> {
        Vec::new()
    }

    /// Current cached laser line descriptions.
    fn current_geometry(&self) -> Vec<game_engine::common::system::SceneLineDesc> {
        Vec::new()
    }
}

/// Safe O(1) caster bridging `&dyn Module` / `&mut dyn Module` to `dyn DrawModule`
/// without any concrete `W3D*Draw` type ladder or `unsafe` code.
pub struct DrawModuleCast {
    cast_ref: fn(&dyn Module) -> Option<&dyn DrawModule>,
    cast_mut: fn(&mut dyn Module) -> Option<&mut dyn DrawModule>,
}

impl DrawModuleCast {
    pub const fn for_type<T: DrawModule + 'static>() -> Self {
        Self {
            cast_ref: |module| {
                module
                    .as_any()
                    .downcast_ref::<T>()
                    .map(|concrete| concrete as &dyn DrawModule)
            },
            cast_mut: |module| {
                module
                    .as_any_mut()
                    .downcast_mut::<T>()
                    .map(|concrete| concrete as &mut dyn DrawModule)
            },
        }
    }
}

/// Return a `'static` type-erased cast token for `T: DrawModule + 'static` to
/// be returned from `Module::draw_module_cast_token`.
pub fn draw_module_cast_token<T: DrawModule + 'static>() -> Option<&'static dyn Any> {
    Some(&const { DrawModuleCast::for_type::<T>() })
}

/// Recover `&dyn DrawModule` from any `Module` implementing `draw_module_cast_token`.
pub fn as_draw_module(module: &dyn Module) -> Option<&dyn DrawModule> {
    let cast = module
        .draw_module_cast_token()?
        .downcast_ref::<DrawModuleCast>()?;
    (cast.cast_ref)(module)
}

/// Recover `&mut dyn DrawModule` from any `Module` implementing `draw_module_cast_token`.
pub fn as_draw_module_mut(module: &mut dyn Module) -> Option<&mut dyn DrawModule> {
    let cast = module
        .draw_module_cast_token()?
        .downcast_ref::<DrawModuleCast>()?;
    (cast.cast_mut)(module)
}

#[cfg(test)]
mod type_erased_hop_tests {
    use super::*;
    use crate::object::draw::{
        W3DDebrisDraw, W3DDebrisDrawModuleData, W3DDefaultDraw, W3DDefaultDrawModuleData,
        W3DDependencyModelDraw, W3DDependencyModelDrawModuleData, W3DLaserDraw,
        W3DLaserDrawModuleData, W3DModelDraw, W3DModelDrawModuleData, W3DOverlordAircraftDraw,
        W3DOverlordAircraftDrawModuleData, W3DOverlordTankDraw, W3DOverlordTankDrawModuleData,
        W3DOverlordTruckDraw, W3DOverlordTruckDrawModuleData, W3DPoliceCarDraw,
        W3DPoliceCarDrawModuleData, W3DProjectileStreamDraw, W3DProjectileStreamDrawModuleData,
        W3DPropDraw, W3DPropDrawModuleData, W3DRopeDraw, W3DRopeDrawModuleData,
        W3DScienceModelDraw, W3DScienceModelDrawModuleData, W3DSupplyDraw,
        W3DSupplyDrawModuleData, W3DTankDraw, W3DTankDrawModuleData, W3DTankTruckDraw,
        W3DTankTruckDrawModuleData, W3DTracerDraw, W3DTracerDrawModuleData, W3DTreeDraw,
        W3DTreeDrawModuleData, W3DTruckDraw, W3DTruckDrawModuleData,
    };

    #[test]
    fn all_concrete_w3d_draw_modules_resolve_through_type_erased_hop() {
        let mut modules: Vec<Box<dyn Module>> = vec![
            Box::new(W3DModelDraw::new(W3DModelDrawModuleData::new())),
            Box::new(W3DTankDraw::new(W3DTankDrawModuleData::new())),
            Box::new(W3DTankTruckDraw::new(W3DTankTruckDrawModuleData::new())),
            Box::new(W3DOverlordAircraftDraw::new(
                W3DOverlordAircraftDrawModuleData::new(),
            )),
            Box::new(W3DOverlordTankDraw::new(
                W3DOverlordTankDrawModuleData::new(),
            )),
            Box::new(W3DOverlordTruckDraw::new(
                W3DOverlordTruckDrawModuleData::new(),
            )),
            Box::new(W3DTruckDraw::new(W3DTruckDrawModuleData::new())),
            Box::new(W3DPoliceCarDraw::new(W3DPoliceCarDrawModuleData::new())),
            Box::new(W3DScienceModelDraw::new(
                W3DScienceModelDrawModuleData::new(),
            )),
            Box::new(W3DDependencyModelDraw::new(
                W3DDependencyModelDrawModuleData::new(),
            )),
            Box::new(W3DTracerDraw::new(W3DTracerDrawModuleData::new())),
            Box::new(W3DLaserDraw::new(W3DLaserDrawModuleData::new())),
            Box::new(W3DRopeDraw::new(W3DRopeDrawModuleData::new())),
            Box::new(W3DProjectileStreamDraw::new(
                W3DProjectileStreamDrawModuleData::new(),
            )),
            Box::new(W3DTreeDraw::new(W3DTreeDrawModuleData::new())),
            Box::new(W3DPropDraw::new(W3DPropDrawModuleData::new())),
            Box::new(W3DDebrisDraw::new(W3DDebrisDrawModuleData::new())),
            Box::new(W3DSupplyDraw::new(W3DSupplyDrawModuleData::new())),
            Box::new(W3DDefaultDraw::new(W3DDefaultDrawModuleData::new())),
        ];

        for module in &mut modules {
            assert!(
                as_draw_module(module.as_ref()).is_some(),
                "as_draw_module failed for {:?}",
                module.get_module_name_key()
            );
            assert!(
                as_draw_module_mut(module.as_mut()).is_some(),
                "as_draw_module_mut failed for {:?}",
                module.get_module_name_key()
            );
        }
    }

    #[test]
    fn laser_and_tracer_interfaces_work_without_concrete_downcast() {
        let mut laser: Box<dyn Module> =
            Box::new(W3DLaserDraw::new(W3DLaserDrawModuleData::new()));
        let draw = as_draw_module_mut(laser.as_mut()).expect("laser draw module");
        let laser_iface = draw
            .get_laser_draw_interface_mut()
            .expect("laser interface");
        assert!(laser_iface.is_self_dirty());
        assert!(laser_iface.current_geometry().is_empty());

        let mut tracer: Box<dyn Module> =
            Box::new(W3DTracerDraw::new(W3DTracerDrawModuleData::new()));
        let draw = as_draw_module_mut(tracer.as_mut()).expect("tracer draw module");
        let tracer_iface = draw
            .get_tracer_draw_interface_mut()
            .expect("tracer interface");
        let line = tracer_iface
            .draw_geometry_at_frame(&Matrix3D::IDENTITY, 1)
            .expect("tracer line");
        assert!(line.visible);
    }
}

// `RGBColor` moved to `generals_presentation::draw` under hq-z1ahpj.1
// (re-exported at the top of this file).

/// Oriented bounding box
#[derive(Debug, Clone)]
pub struct BoundingBox {
    pub center: Coord3D,
    pub extents: Coord3D,
    pub rotation: Matrix3D,
}

impl BoundingBox {
    pub fn new() -> Self {
        Self {
            center: Coord3D::origin(),
            extents: Coord3D::new(1.0, 1.0, 1.0),
            rotation: Matrix3D::IDENTITY,
        }
    }
}

impl Default for BoundingBox {
    fn default() -> Self {
        Self::new()
    }
}
