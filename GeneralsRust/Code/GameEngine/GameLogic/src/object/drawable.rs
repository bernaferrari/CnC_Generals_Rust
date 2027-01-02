//! Entry points through which the client drives one native draw module.

use crate::common::ObjectID;
use crate::object::draw::draw_module::{DrawModule, ObjectDrawInterface};
use game_engine::common::thing::module::Module;

/// Original Drawable constructor callbacks execute before Object association.
pub fn create_native_draw_module_unbound(
    module: &mut dyn Module,
    landing_sound: Option<&str>,
    powerslide_sound: Option<&str>,
) {
    if let Some(draw) = crate::object::draw::as_draw_module_mut(module) {
        draw.on_created_with_receiving_sounds(landing_sound, powerslide_sound);
    } else {
        module.on_object_created();
    }
}

/// Refresh receiving Object identity/color without a process object lookup.
pub fn bind_native_draw_module_owner(
    module: &mut dyn Module,
    owner_id: ObjectID,
    indicator_rgb: [u8; 3],
) {
    if let Some(interface) = crate::object::draw::as_draw_module_mut(module)
        .and_then(|draw| draw.get_object_draw_interface_mut())
    {
        interface.bind_native_owner(owner_id, indicator_rgb);
    }
}

/// Count systems owned by the installed native module; this does not clone it.
pub fn native_state_particle_count(module: &mut dyn Module) -> usize {
    crate::object::draw::as_draw_module(module)
        .map_or(0, |draw| draw.native_state_particle_count())
}

/// Synchronize only existing emitters when Drawable visibility skips Draw.
pub fn set_native_particle_visibility(
    module: &mut dyn Module,
    hidden: bool,
    fully_obscured: bool,
    receiver: &mut dyn crate::object::draw::draw_module::ClientParticleStateRuntime,
) {
    if let Some(interface) = crate::object::draw::as_draw_module_mut(module)
        .and_then(|draw| draw.get_object_draw_interface_mut())
    {
        interface.set_native_particle_visibility(hidden, fully_obscured, receiver);
    }
}

/// Mark this installed module's systems for destruction in original tracker order.
pub fn retire_native_state_particles(
    module: &mut dyn Module,
    receiver: &mut dyn crate::object::draw::draw_module::ClientParticleStateRuntime,
) {
    if let Some(draw) = crate::object::draw::as_draw_module_mut(module) {
        draw.retire_native_state_particles(receiver);
    }
}

/// Advance only the installed native model state and its particle runtime.
/// This performs no mesh submission and never creates another model instance.
pub fn prepare_native_state_particles(
    module: &mut dyn Module,
    context: &crate::object::draw::draw_module::NativeStateParticleContext,
    receiver: &mut dyn crate::object::draw::draw_module::ClientParticleStateRuntime,
) -> Option<Result<crate::object::draw::draw_module::NativeStateParticlePreparation, String>> {
    crate::object::draw::as_draw_module_mut(module)
        .and_then(|draw| draw.get_object_draw_interface_mut())
        .map(|interface| interface.prepare_state_particles_with_receiver(context, receiver))
}

/// Dispatch using the existing native class table and ObjectDraw inheritance.
/// The receiving Drawable retains declaration order and stops at the first true.
pub fn update_client_particle_bones(
    module: &mut dyn Module,
    receiver: &mut dyn crate::object::draw::draw_module::ClientParticleBoneRuntime,
) -> bool {
    crate::object::draw::as_draw_module_mut(module)
        .is_some_and(|draw| draw.update_particle_bones_with_receiver(receiver))
}

fn with_draw_module_mut<F>(module: &mut dyn Module, func: F)
where
    F: FnOnce(&mut dyn DrawModule),
{
    if let Some(draw) = crate::object::draw::as_draw_module_mut(module) {
        func(draw);
    }
}

fn with_object_draw_interface_mut<F>(module: &mut dyn Module, func: F)
where
    F: FnOnce(&mut dyn ObjectDrawInterface),
{
    with_draw_module_mut(module, |draw| {
        if let Some(interface) = draw.get_object_draw_interface_mut() {
            func(interface);
        }
    });
}

/// Clone the installed receiving terrain-track binding, if this module owns one.
pub fn native_receiving_track_binding(
    module: &mut dyn Module,
) -> Option<generals_presentation::draw::NativeTerrainTrackBinding> {
    let mut result = None;
    with_object_draw_interface_mut(module, |interface| {
        result = interface.receiving_terrain_track().cloned();
    });
    result
}

/// Bind the receiving terrain track through the interface-erased native module.
pub fn bind_native_receiving_track(
    module: &mut dyn Module,
    mut bind: impl FnMut(&str) -> Option<generals_presentation::draw::NativeTerrainTrackBinding>,
) -> bool {
    let mut bound = false;
    with_object_draw_interface_mut(module, |interface| {
        bound = interface.bind_receiving_terrain_track(&mut bind);
    });
    bound
}

/// Visit the installed receiving track binding with its shroud-obscured state.
pub fn with_native_receiving_track<R>(
    module: &mut dyn Module,
    visit: impl FnOnce(&generals_presentation::draw::NativeTerrainTrackBinding, bool) -> R,
) -> Option<R> {
    let mut result = None;
    with_object_draw_interface_mut(module, |interface| {
        if let Some(binding) = interface.receiving_terrain_track() {
            let obscured = interface.receiving_track_obscured_by_shroud();
            result = Some(visit(binding, obscured));
        }
    });
    result
}
