//! Base DrawModule trait and interfaces
//!
//! Port of C++ DrawModule.h
//! Reference: /GeneralsMD/Code/GameEngine/Include/Common/DrawModule.h

use crate::common::*;
use crate::effects::FXList;

#[path = "client_particle_bones.rs"]
mod client_particle_bones;
// `RGBColor` moved to `generals_presentation::draw` under hq-z1ahpj.1.
pub(crate) use generals_presentation::draw::RGBColor;
pub(crate) use generals_presentation::draw::TracerVisualInput;

pub(crate) use client_particle_bones::ClientParticleBoneRuntime;
pub use client_particle_bones::ClientParticleStateRuntime;
pub(crate) use client_particle_bones::InstalledStateParticleRow;
pub use client_particle_bones::NativeStateParticleContext;
pub(crate) use client_particle_bones::NativeStateParticlePreparation;
use game_engine::common::thing::module::{Module, ModuleData};
use std::any::Any;
use std::fmt::Debug;

/// Borrow the installed definition, preserving snapshot and copy-on-write identity.
/// Derived data sometimes delegates as_any to a base. Check the allocation itself.
pub(super) fn draw_data<T: ModuleData>(
    handle: &game_engine::common::thing::module::ModuleDataHandle,
) -> Option<parking_lot::MappedRwLockReadGuard<'_, T>> {
    game_engine::common::thing::module::ModuleDataGuard::try_map(handle.read(), |data| {
        (data as &dyn Any).downcast_ref::<T>()
    })
}

pub(super) fn validate_draw_data<T: ModuleData>(
    handle: &game_engine::common::thing::module::ModuleDataHandle,
) -> Result<(), String> {
    if handle.is::<T>() {
        Ok(())
    } else {
        Err(format!("expected draw definition {}", std::any::type_name::<T>()))
    }
}

/// Terrain decal types for ground effects
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TerrainDecalType {
    None,
    ShadowTexture,
}

/// Shadow types for drawable objects
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShadowType {
    None,
}

/// Values borrowed from the driving Drawable for one synchronous callback.
/// They are never retained by a draw module and do not mirror its runtime.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ModelDrawContext {
    pub(crate) instance_scale: Real,
    pub(crate) state_particles: bool,
}

/// Exact owner facts needed by W3D binding; no Object ID rediscovery.
/// The visual-owner link is the Drawable's already admitted world, narrowed
/// to presentation hooks. It is weak for the same reason as the Drawable link:
/// the world may own presentation drawables and must never be retained by a
/// module. Legacy ownerless construction leaves it empty.
#[derive(Debug, Clone)]
pub(crate) struct DrawModuleBindingContext {
    pub(crate) owner_id: ObjectID,
    pub(crate) indicator_color: Color,
    pub(crate) visual_owner: Option<crate::helpers::DrawableVisualOwner>,
}

/// Base trait for all Draw Modules
///
/// Draw modules handle the visual representation of game objects.
/// They are responsible for rendering, animation, and visual effects.
///
/// Reference: DrawModule in /GeneralsMD/Code/GameEngine/Include/Common/DrawModule.h
pub trait DrawModule: Module {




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



    /// Update against the particle manager and pose of the receiving Drawable.
    /// No object registry or active-world lookup is permitted by this operation.
    fn update_particle_bones_with_receiver(
        &mut self,
        receiver: &mut dyn ClientParticleBoneRuntime,
    ) -> bool {
        self.get_object_draw_interface_mut()
            .is_some_and(|draw| draw.update_particle_bones_with_receiver(receiver))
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




    /// Get mutable TracerDrawInterface if this module supports it
    fn get_tracer_draw_interface_mut(&mut self) -> Option<&mut dyn TracerDrawInterface> {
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




    /// Apply pending sub-object visibility changes (C++ Drawable::updateSubObjects).
    fn update_sub_objects(&mut self) {}


}

/// Interface for full object drawing with model conditions
///
/// Reference: ObjectDrawInterface in DrawModule.h
pub(crate) trait ObjectDrawInterface {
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
}

/// Interface for debris particles
///
/// Reference: DebrisDrawInterface in DrawModule.h
pub(crate) trait DebrisDrawInterface {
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
pub(crate) trait RopeDrawInterface {
}

/// Interface for laser beams
///
/// Reference: LaserDrawInterface in DrawModule.h
pub trait LaserDrawInterface {

    /// Whether the laser geometry cache needs a fresh update input.
    fn is_self_dirty(&self) -> bool {
        false
    }

    /// Texture name used to query aspect ratio for laser beam geometry.
    fn laser_texture_name(&self) -> Option<String>;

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
pub(crate) struct DrawModuleCast {
    cast_ref: fn(&dyn Module) -> Option<&dyn DrawModule>,
    cast_mut: fn(&mut dyn Module) -> Option<&mut dyn DrawModule>,
}

impl DrawModuleCast {
    pub(crate) const fn for_type<T: DrawModule + 'static>() -> Self {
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
pub(crate) fn draw_module_cast_token<T: DrawModule + 'static>() -> Option<&'static dyn Any> {
    Some(&const { DrawModuleCast::for_type::<T>() })
}

/// Recover `&dyn DrawModule` from any `Module` implementing `draw_module_cast_token`.
pub(crate) fn as_draw_module(module: &dyn Module) -> Option<&dyn DrawModule> {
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

// `RGBColor` moved to `generals_presentation::draw` under hq-z1ahpj.1
// (re-exported at the top of this file).
