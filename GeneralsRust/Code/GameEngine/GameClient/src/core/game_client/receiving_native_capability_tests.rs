//! Valid missing native services must not stop independent presentation work.
use game_engine::common::thing::draw_module_data::W3DModelDrawModuleData;
use super::*;
use crate::effects::particle_manager::{GameClientRandomVariable, ParticleShaderType};
use crate::effects::particle_system::{Particle, ParticleInfo};
use game_engine::common::thing::draw_module_data::W3DAnimationInfo;

fn unsupported_template(name: &str, animation: bool, tracks: bool) -> ThingTemplate {
    let mut state = ModelConditionInfo::new();
    state.model_name = "NativeEmitterModel".into();
    state.particle_sys_bones.push(ParticleSysBoneInfo {
        bone_name: "FXBONE".into(),
        particle_system: "NativeBoneSmoke".into(),
    });
    if animation {
        state.animations.push(W3DAnimationInfo::new(
            "NativeEmitterModel.AuthoredAnimation".into(),
            false,
            0.,
        ));
    }
    let mut data = W3DModelDrawModuleData::new();
    data.condition_states.push(state);
    if tracks {
        data.track_file = "AuthoredTankTracks.tga".into();
    }
    let mut template = ThingTemplate::new();
    template.set_template_name(name.into());
    template.add_draw_module_info(
        "W3DModelDraw".into(),
        "UnsupportedNativeDraw".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(data),
        ModuleInterfaceType::DRAW,
    );
    template
}

fn admit_mixed_drawables(client: &mut GameClient) -> [DrawableId; 3] {
    let supported = client
        .create_drawable_from_template(&authored_template())
        .unwrap();
    let animated = client
        .create_drawable_from_template(&unsupported_template("AnimatedEmitter", true, false))
        .unwrap();
    let tracks = client
        .create_drawable_from_template(&unsupported_template("TrackedEmitter", false, true))
        .unwrap();
    assert_eq!(
        client.drawables.native_drawable_order,
        [tracks, animated, supported],
        "unsupported modules precede the supported producer in the actual CPP roster"
    );
    [supported, animated, tracks]
}

fn admit_independent_particle(manager: &mut ParticleSystemManager, frame: u32) -> u32 {
    let mut template = ParticleSystemTemplate::new("IndependentFiniteEffect".into());
    template.info_mut().priority = ParticlePriorityType::AlwaysRender;
    template.info_mut().shader_type = ParticleShaderType::AlphaTest;
    template.info_mut().system_lifetime = 10;
    template.info_mut().burst_count = GameClientRandomVariable::new(0., 0.);
    let id = manager
        .create_particle_system_for_client_frame(&Arc::new(template), false, frame)
        .unwrap();
    manager
        .admit_particle(
            id,
            Particle::new(
                &ParticleInfo {
                    lifetime: 100,
                    ..Default::default()
                },
                1_000_000,
                frame,
            ),
        )
        .unwrap();
    id
}

fn independent_lifetime(manager: &ParticleSystemManager, id: u32) -> u32 {
    manager
        .find_particle_system(id)
        .expect("independent effect remains alive")
        .particles()
        .iter()
        .find(|particle| particle.personality == 1_000_000)
        .expect("actual admitted finite particle remains visible")
        .lifetime_left
}

fn capability_gaps(client: &GameClient) -> Vec<(DrawableId, usize, bool, bool, bool)> {
    client
        .render
        .native_particle_capability_gaps
        .iter()
        .map(|gap| {
            (
                gap.drawable_id,
                gap.module_index,
                gap.module_preparation,
                gap.animation_pose,
                gap.terrain_tracks,
            )
        })
        .collect()
}

