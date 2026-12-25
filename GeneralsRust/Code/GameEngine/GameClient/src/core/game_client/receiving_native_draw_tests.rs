use super::*;
use crate::effects::particle_manager::{
    ParticlePriorityType, ParticleSystemManager, ParticleSystemTemplate,
    get_particle_system_manager_mut,
};
use game_engine::common::thing::module::{BaseModuleData, ModuleInterfaceType};
use game_engine::common::thing::draw_module_data::{ModelConditionInfo, ParticleSysBoneInfo};
use ww3d_assets::prototypes::{
    HierarchyPrototype, HlodLodEntry, HlodPrototype, HlodSubObject, MeshPrototype,
};
use ww3d_core::{W3dPivotStruct, W3dTriangleStruct, W3dVectorStruct};

pub(super) fn static_asset() -> ww3d_assets::AssetManager {
    static_asset_at([2., 3., 4.])
}

fn static_asset_at(offset: [f32; 3]) -> ww3d_assets::AssetManager {
    let mut assets = ww3d_assets::AssetManager::new();
    let mut tree = HierarchyPrototype::new("NativeEmitterTree".into());
    for (name, parent, position) in [("ROOT", -1, [0., 0., 0.]), ("FXBONE", 0, offset)] {
        let mut archive = [0u8; 16];
        archive[..name.len()].copy_from_slice(name.as_bytes());
        tree.pivots.push(W3dPivotStruct {
            name: archive,
            parent_idx: parent,
            translation: W3dVectorStruct {
                x: position[0],
                y: position[1],
                z: position[2],
            },
            euler_angles: W3dVectorStruct {
                x: 0.,
                y: 0.,
                z: 0.,
            },
        });
    }
    tree.num_pivots = 2;
    tree.recompute_bind_transforms();
    assets.add_prototype("NativeEmitterTree".into(), Box::new(tree));
    let mut mesh = MeshPrototype::new("NativeEmitterMesh".into());
    mesh.vertices = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]
        .map(|v| W3dVectorStruct {
            x: v[0],
            y: v[1],
            z: v[2],
        })
        .to_vec();
    mesh.normals = vec![
        W3dVectorStruct {
            x: 0.,
            y: 0.,
            z: 1.
        };
        3
    ];
    mesh.triangles.push(W3dTriangleStruct {
        vindex: [0, 1, 2],
        attributes: 0,
        normal: W3dVectorStruct {
            x: 0.,
            y: 0.,
            z: 1.,
        },
        distance: 0.,
    });
    assets.add_prototype("NativeEmitterMesh".into(), Box::new(mesh));
    assets.add_prototype(
        "NativeEmitterModel".into(),
        Box::new(HlodPrototype {
            name: "NativeEmitterModel".into(),
            hierarchy_name: "NativeEmitterTree".into(),
            version: 1,
            lods: vec![HlodLodEntry {
                max_screen_size: f32::MAX,
                models: vec![HlodSubObject {
                    name: "NativeEmitterMesh".into(),
                    bone_index: 0,
                }],
            }],
            aggregates: vec![],
            proxy_entries: vec![],
        }),
    );
    assert!(
        assets.create_instance("NativeEmitterModel").is_some(),
        "real admitted static model exists"
    );
    assets
}

pub(super) fn authored_template() -> ThingTemplate {
    let mut state = ModelConditionInfo::new();
    state.model_name = "NativeEmitterModel".into();
    state.particle_sys_bones.push(ParticleSysBoneInfo {
        bone_name: "FXBONE".into(),
        particle_system: "NativeBoneSmoke".into(),
    });
    let mut data = W3DModelDrawModuleData::new();
    data.condition_states.push(state);
    data.default_state = 0;
    let mut template = ThingTemplate::new();
    template.set_template_name("NativeBoneOwner".into());
    template.add_draw_module_info(
        "W3DModelDraw".into(),
        "NativeDraw".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(data),
        ModuleInterfaceType::DRAW,
    );
    template.add_client_update_module_info(
        "AnimatedParticleSysBoneClientUpdate".into(),
        "NativeCU".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(BaseModuleData::new()),
        ModuleInterfaceType::CLIENT_UPDATE,
    );
    template
}

fn emitter_manager() -> ParticleSystemManager {
    let mut manager = ParticleSystemManager::new();
    let mut template = ParticleSystemTemplate::new("NativeBoneSmoke".into());
    template.info_mut().slave_system_name = "NativeBoneSlave".into();
    template.info_mut().priority = ParticlePriorityType::AlwaysRender;
    template.info_mut().lifetime =
        crate::effects::particle_manager::GameClientRandomVariable::new(100., 100.);
    manager.register_template(Arc::new(template));
    let mut child = ParticleSystemTemplate::new("NativeBoneSlave".into());
    child.info_mut().priority = ParticlePriorityType::AlwaysRender;
    child.info_mut().lifetime =
        crate::effects::particle_manager::GameClientRandomVariable::new(100., 100.);
    manager.register_template(Arc::new(child));
    manager
}

#[test]
fn receiving_native_draw_admits_authored_emitter_before_next_client_bone_update() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "receiving_native_draw_admits_authored_emitter_before_next_client_bone_update",
    ) {
        return;
    }
    // This is the actual existing native parent boundary. The containing test
    // runs serially/in isolation; local receiver tests cover module ownership.
    // A fresh standalone public shell routes to the real local player queue.
    gamelogic::commands::command_queue::get_command_queue_manager()
        .lock()
        .expect("standalone command manager")
        .initialize_player(0)
        .expect("fresh local player command queue");
    let assets = static_asset();
    let observed = (|| -> Result<_, String> {
        let mut client = GameClient::new().map_err(|e| e.to_string())?;
        // Receiving public shell draws through DrawableWorld.particles and the
        // client's own render bridge (there is no process bridge).
        *client.render_bridge_mut().asset_manager_mut() = static_asset();
        client.drawables.particles = Some(emitter_manager());
        client
            .window_manager_owner()
            .shell_handle()
            .init()
            .map_err(|e| e.to_string())?;
        client.initialized = true;
        let id = client
            .create_drawable_from_template(&authored_template())
            .map_err(|e| e.to_string())?;
        client
            .bind_drawable_to_object(id, 77)
            .map_err(|e| e.to_string())?;
        client
            .find_drawable_by_id_mut(id)
            .unwrap()
            .set_position(Vector3::new(10., 20., 30.));
        client.set_frame(37);
        client
            .update_presentation_shell(0., 0, 0)
            .map_err(|e| e.to_string())?;
        let birth = {
            let manager = client.drawables.particles.as_ref().unwrap();
            manager
                .all_particle_systems()
                .find(|system| system.template().name() == "NativeBoneSmoke")
                .map(|system| {
                    (
                        system.system_id(),
                        system.start_frame(),
                        system.is_saveable(),
                        system.attached_drawable_id(),
                    )
                })
        };
        let chain_frames = {
            let manager = client.drawables.particles.as_ref().unwrap();
            manager
                .all_particle_systems()
                .map(|system| (system.template().name().to_string(), system.start_frame()))
                .collect::<Vec<_>>()
        };
        client
            .find_drawable_by_id_mut(id)
            .unwrap()
            .set_position(Vector3::new(40., 50., 60.));
        client.set_frame(38);
        client
            .update_drawables_local(
                0.,
                NativeParticleFrames {
                    logic_frame: 105,
                    client_frame: 38,
                },
            )
            .map_err(|e| e.to_string())?;
        let moved = {
            let manager = client.drawables.particles.as_ref().unwrap();
            manager
                .all_particle_systems()
                .find(|system| system.template().name() == "NativeBoneSmoke")
                .map(|system| system.position())
        };
        client.destroy_drawable(id).map_err(|e| e.to_string())?;
        let retired = {
            let manager = client.drawables.particles.as_ref().unwrap();
            manager
                .all_particle_systems()
                .map(|system| system.is_destroyed())
                .collect::<Vec<_>>()
        };
        drop(client);
        Ok((id, birth, moved, chain_frames, retired))
    })();
    let (id, birth, moved, chain_frames, retired) = observed.unwrap();
    let (_, frame, saveable, attached) =
        birth.expect("actual authored native Draw phase must create its state emitter");
    assert_eq!(frame, 37, "creation uses actual receiving Client frame");
    assert_eq!(
        chain_frames,
        [
            ("NativeBoneSlave".to_string(), 37),
            ("NativeBoneSmoke".to_string(), 37)
        ],
        "slave ctor observes same actual frame and child-before-parent admission"
    );
    assert!(!saveable);
    assert_eq!(attached, id);
    assert_eq!(
        moved,
        Some(glam::Vec3::new(42., 53., 64.)),
        "next CU updates real installed tracker against receiving world pose"
    );
    assert_eq!(
        retired,
        [true, true],
        "actual Drawable destruction marks installed emitter and slave before another frame/save"
    );
}

pub(super) fn visible_emitter_manager() -> ParticleSystemManager {
    let mut manager = emitter_manager();
    // Lifetime tests need particles that survive the original visibility gate.
    // Alpha defaults to zero opacity; C++ AlphaTest never retires for opacity.
    for name in ["NativeBoneSmoke", "NativeBoneSlave"] {
        let mut template = (*manager.find_template(name).unwrap()).clone();
        template.info_mut().shader_type =
            crate::effects::particle_manager::ParticleShaderType::AlphaTest;
        manager.register_template(Arc::new(template));
    }
    manager
}

fn local_draw_phase(
    client: &mut GameClient,
    particles: &mut ParticleSystemManager,
    assets: &ww3d_assets::AssetManager,
    logic_frame: u32,
    frame: u32,
    frozen: bool,
) {
    client.set_frame(frame);
    assert!(
        client
            .tick_mapped_drawables_with_particles(
                NativeParticleFrames {
                    logic_frame,
                    client_frame: frame
                },
                0.,
                Some(particles),
                Some(assets)
            )
            .unwrap()
            .is_empty()
    );
    let draw_models = client.admit_native_draw_frame(frozen);
    client
        .run_native_draw_particle_phase_with_services(
            particles,
            Some(assets),
            &[],
            NativeParticleFrames {
                logic_frame,
                client_frame: frame,
            },
            draw_models,
            true,
        )
        .unwrap();
}

#[test]
fn receiving_native_real_factory_failure_stops_before_later_authored_rows() {
    crate::test_support::ensure_ambient_host();
    let assets = static_asset();
    let mut state = ModelConditionInfo::new();
    state.model_name = "NativeEmitterModel".into();
    for name in ["NativeBoneCycle", "NativeBoneLater"] {
        state.particle_sys_bones.push(ParticleSysBoneInfo {
            bone_name: "FXBONE".into(),
            particle_system: name.into(),
        });
    }
    let mut data = W3DModelDrawModuleData::new();
    data.condition_states.push(state);
    data.default_state = 0;
    let mut template = ThingTemplate::new();
    template.set_template_name("NativeCreationError".into());
    template.add_draw_module_info(
        "W3DModelDraw".into(),
        "ErrorDraw".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(data),
        ModuleInterfaceType::DRAW,
    );
    let mut client = GameClient::new().unwrap();
    let id = client.create_drawable_from_template(&template).unwrap();
    client.bind_drawable_to_object(id, 77).unwrap();
    client.set_frame(37);
    let mut particles = ParticleSystemManager::new();
    let mut cycle = ParticleSystemTemplate::new("NativeBoneCycle".into());
    cycle.info_mut().slave_system_name = "NativeBoneCycle".into();
    particles.register_template(Arc::new(cycle));
    particles.register_template(Arc::new(ParticleSystemTemplate::new(
        "NativeBoneLater".into(),
    )));
    assert!(client.admit_native_draw_frame(false));
    let error = client
        .run_native_draw_particle_phase_with_services(
            &mut particles,
            Some(&assets),
            &[],
            NativeParticleFrames {
                logic_frame: 104,
                client_frame: 37,
            },
            true,
            true,
        )
        .unwrap_err();
    assert!(error.to_string().contains("cyclic"));
    assert_eq!(
        particles.system_count(),
        0,
        "later valid row cannot run after actual first factory error"
    );
    assert!(
        !client.admit_native_draw_frame(false),
        "Display observed frame before the failing callback, matching original lastFrame placement"
    );
    client.try_invalidate_presentation_drawable_world().unwrap();
}

#[path = "receiving_native_capability_tests.rs"]
mod receiving_native_capability_tests;

