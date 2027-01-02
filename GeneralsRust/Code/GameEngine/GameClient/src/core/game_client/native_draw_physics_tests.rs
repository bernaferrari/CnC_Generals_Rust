//! Native Drawable pose on the receiving view, binding, and particle owners.
use game_engine::common::thing::draw_module_data::W3DModelDrawModuleData;
use super::*;

#[test]
fn installed_draw_bone_observes_completed_cpu_physics_before_particle_phase() {
    use super::receiving_native_draw_tests::{static_asset, visible_emitter_manager};
    use game_engine::common::thing::module::{ModuleDataHandle, ModuleInterfaceType};
    use game_engine::common::thing::draw_module_data::{ModelConditionInfo, ParticleSysBoneInfo};

    crate::test_support::ensure_ambient_host();
    let assets = static_asset();
    let mut client = GameClient::new().unwrap();
    let mut state = ModelConditionInfo::new();
    state.model_name = "NativeEmitterModel".into();
    state.particle_sys_bones.push(ParticleSysBoneInfo {
        bone_name: "FXBONE".into(),
        particle_system: "NativeBoneSmoke".into(),
    });
    let mut data = W3DModelDrawModuleData::new();
    data.condition_states.push(state);
    data.default_state = 0;
    data.particles_attached_to_animated_bones = true;
    let mut template = ThingTemplate::new();
    template.set_template_name("CompletedNativePhysicsBone".into());
    template.add_draw_module_info(
        "W3DModelDraw".into(),
        "NativeDraw".into(),
        ModuleDataHandle::new(data),
        ModuleInterfaceType::DRAW,
    );
    let id = client.create_drawable_from_template(&template).unwrap();
    let mut manager = visible_emitter_manager();
    let draw = client
        .find_drawable_by_id_mut(id)
        .unwrap()
        .as_any_mut()
        .downcast_mut::<BasicDrawable>()
        .unwrap();
    draw.set_position(Vector3::new(10., 0., 20.));
    draw.set_instance_transform(Matrix4::translation(Vector3::new(1., 2., 3.)));
    let local = glam::Mat4::from_translation(glam::Vec3::new(4., 5., 6.));
    draw.prepare_native_state_particles_for_draw(
        &mut manager,
        Some(&assets),
        &[],
        17,
        None,
        Some(local),
    )
    .unwrap();
    let system = manager
        .all_particle_systems()
        .find(|system| system.template().name() == "NativeBoneSmoke")
        .unwrap();
    // Main world parent (15, 7, 29) is converted to C++ Z-up before adding
    // the installed model's real (2, 3, 4) bone.
    assert_eq!(system.position(), glam::Vec3::new(17., 32., 11.));
    assert_eq!(system.attached_drawable_id(), id);
    assert_eq!(
        draw.native_particle_parent_transform()
            .transform_point3(glam::Vec3::ZERO),
        glam::Vec3::new(10., 0., 20.),
        "ordinary attachment queries still observe the Object transform",
    );
}

