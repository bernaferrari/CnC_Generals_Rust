//! Real native Draw selection, material ordering and receiving particle lifetime.
use super::receiving_native_draw_tests::{authored_template, static_asset, visible_emitter_manager};
use super::*;
use crate::drawable::drawable::StealthLook;
use crate::effects::particle_manager::ParticleSystemManager;
use crate::effects::particle_system::{Particle, ParticleInfo};

fn region(lo: [f32; 3], hi: [f32; 3]) -> NativeDrawView {
    NativeDrawView {
        region: crate::display::client_draw_schedule::ViewAabb { lo, hi },
    }
}
fn receiver(client: &mut GameClient, id: DrawableId) -> &mut BasicDrawable {
    client
        .find_drawable_by_id_mut(id)
        .unwrap()
        .as_any_mut()
        .downcast_mut()
        .unwrap()
}
fn opacity(client: &GameClient, id: DrawableId) -> f32 {
    client
        .find_drawable_by_id(id)
        .unwrap()
        .as_any()
        .downcast_ref::<BasicDrawable>()
        .unwrap()
        .material_pass_opacity()
}
fn frames(client: &mut GameClient, logic_frame: u32, client_frame: u32) -> NativeParticleFrames {
    client.set_frame(client_frame);
    NativeParticleFrames {
        logic_frame,
        client_frame,
    }
}
fn direct(client: &mut GameClient, epoch: u64, position: [f32; 3]) -> NativeMaterialObservation {
    client
        .sync_presentation_drawables([super::tests::presentation_drawable_sync_for_test(
            41,
            epoch,
            "DirectViewMaterial",
            true,
            false,
            position,
            0.,
        )])
        .unwrap();
    let binding_key = client
        .presentation_direct_drawable_state(epoch, 41)
        .unwrap()
        .binding_key;
    let fact = NativeMaterialObservation {
        binding_key,
        effectively_dead: false,
        frenzy: false,
        look: StealthLook::None,
        is_disguised: false,
        is_mine: false,
        friendly_opacity: 0.5,
        pending_opacity: Some(1.),
    };
    client.prepare_presentation_materials(&[fact]).unwrap();
    fact
}

