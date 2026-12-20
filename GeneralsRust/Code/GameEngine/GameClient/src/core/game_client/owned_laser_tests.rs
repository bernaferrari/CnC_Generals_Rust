use super::*;
use game_engine::common::thing::module::ModuleInterfaceType;
use glam::Vec3 as Coord3D;

fn template() -> ThingTemplate {
    let mut template = ThingTemplate::new();
    template.add_draw_module_info(
        "W3DLaserDraw".into(),
        "Beam".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(W3DLaserDrawModuleData {
            inner_beam_width: 4.0,
            outer_beam_width: 8.0,
            ..W3DLaserDrawModuleData::default()
        }),
        ModuleInterfaceType::DRAW,
    );
    template.add_client_update_module_info(
        "LaserUpdate".into(),
        "Laser".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(LaserUpdateModuleData::default()),
        ModuleInterfaceType::CLIENT_UPDATE,
    );
    template
}
#[test]
fn owned_tracer_lifetime_uses_cpp_rounding_per_client() {
    crate::test_support::ensure_ambient_host();
    let mut template = ThingTemplate::new();
    template.add_draw_module_info(
        "W3DTracerDraw".into(),
        "Tracer".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(
            game_engine::common::thing::draw_module_data::W3DTracerDrawModuleData::new(),
        ),
        ModuleInterfaceType::DRAW,
    );
    let mut first = GameClient::new().unwrap();
    let mut peer = GameClient::new().unwrap();
    let mut request = crate::fx_list::FxTracerRequest {
        template: "Tracer",
        primary: Coord3D::new(17.0, 50.0, 4.0),
        secondary: Coord3D::new(17.0, 10.0, 4.0),
        speed: 10.0,
        length: 10.0,
        width: 1.0,
        color: [1.0, 1.0, 1.0],
        decay_at: 1.0,
        frame: 10,
    };
    first.borrow_native_drawable_owner().create_owned_tracer(&template, &request).unwrap();
    request.frame = 20;
    peer.borrow_native_drawable_owner().create_owned_tracer(&template, &request).unwrap();

    // A second snapshot while paused or rendering faster than simulation
    // must neither shift the visible segment nor fade it twice.
    for frame in [10, 10, 11, 11] {
        let line = first.owned_tracer_geometry(frame).remove(0);
        let step = (frame - 9) as f32;
        let y = 50.0 - 10.0 * step;
        assert_eq!((line.start.x, line.start.y, line.start.z), (17.0, y, 4.0));
        assert_eq!((line.end.x, line.end.y, line.end.z), (17.0, y - 10.0, 4.0));
        assert_eq!(line.opacity, 1.0 - 0.25 * step);
    }

    // REAL_TO_INT_CEIL(3.0) is 4, not mathematical ceil's 3.
    assert_eq!(first.owned_tracer_geometry(13).len(), 1);
    assert!(first.owned_tracer_geometry(14).is_empty());
    assert_eq!(peer.owned_tracer_geometry(23).len(), 1);
    assert!(peer.owned_tracer_geometry(24).is_empty());
}


#[test]
fn fx_drawable_execution_spawns_authored_tracer_in_receiving_client() {
    crate::test_support::ensure_ambient_host();
    use crate::fx_list::FxDrawableExecution;

    fn tracer_data(
        _ini: Option<&mut game_engine::common::ini::INI>,
    ) -> Box<dyn game_engine::common::thing::module::ModuleData> {
        Box::new(game_engine::common::thing::draw_module_data::W3DTracerDrawModuleData::new())
    }
    let mut module_factory = game_engine::common::thing::module_factory::ModuleFactory::new();
    module_factory.add_module_internal(
        None,
        Some(tracer_data),
        game_engine::common::thing::module::ModuleType::Draw,
        "W3DTracerDraw",
        ModuleInterfaceType::DRAW,
    );
    let mut definitions = game_engine::common::thing::ThingFactory::new();
    assert_eq!(
        definitions.load_ini_text_with_module_factory(
            "Object FxOwnedTracer
  KindOf = DRAWABLE_ONLY
  Draw = W3DTracerDraw ModuleTag_01
  End
End
",
            &mut module_factory,
        ),
        1
    );
    let mut client = GameClient::new().unwrap();
    let mut peer = GameClient::new().unwrap();
    let request = crate::fx_list::FxTracerRequest {
        template: "FxOwnedTracer",
        primary: Coord3D::new(0.0, 0.0, 0.0),
        secondary: Coord3D::new(40.0, 0.0, 0.0),
        speed: 10.0,
        length: 10.0,
        width: 1.0,
        color: [1.0, 0.5, 0.25],
        decay_at: 1.0,
        frame: 10,
    };
    {
        let mut drawables = ClientFxDrawables {
            client: &mut client,
            definitions: &definitions,
        };
        drawables.validate_tracer("FxOwnedTracer").unwrap();
        drawables.spawn_tracer(&request).unwrap();
    }

    assert_eq!(client.owned_tracer_geometry(13).len(), 1);
    assert!(client.owned_tracer_geometry(14).is_empty());
    assert!(peer.owned_tracer_geometry(13).is_empty());
    assert!(peer.drawables.drawable_map.is_empty());
}

#[test]
fn actual_ray_factory_and_geometry_use_the_receiving_installed_modules() {
    crate::test_support::ensure_ambient_host();
    let mut first = GameClient::new().unwrap();
    let mut peer = GameClient::new().unwrap();
    let template = template();
    let start = Coord3D::new(10.0, 20.0, 30.0);
    let end = Coord3D::new(40.0, 20.0, 30.0);
    let ray = first.create_owned_ray(&template, start, end).unwrap();
    let peer_ray = peer.create_owned_ray(&template, start, end).unwrap();
    // Match constructor does not import another client's registry.
    assert_eq!(first.drawables.ray_effects.iter().count(), 1);
    assert_eq!(peer.drawables.ray_effects.iter().count(), 1);
    assert_eq!(
        first.find_drawable_by_id(ray).unwrap().get_position().x,
        25.0
    );
    let mut particles = crate::effects::particle_manager::ParticleSystemManager::new();
    let mut random = RandomState::default();
    let mut services = ClientLaserServices {
        frame: 10,
        particles: &mut particles,
        random: &mut random,
        effectively_dead: &|_| Ok(false),
    };
    first
        .initialize_owned_laser(
            ray,
            None,
            None,
            Some(start),
            Some(end),
            "",
            -4,
            &mut services,
        )
        .unwrap();
    let lines = first
        .owned_laser_geometry(ray, &|_| Err("unexpected texture".into()), &mut |_, _| None)
        .unwrap();
    assert!(!lines.is_empty());
    assert_eq!(lines[0].start.x, 10.0);
    assert_eq!(lines[0].end.x, 40.0);
    let width = lines[0].width;
    services.frame = 12;
    first.update_owned_laser(ray, &mut services).unwrap();
    let halfway = first
        .owned_laser_geometry(ray, &|_| Err("unexpected texture".into()), &mut |_, _| None)
        .unwrap();
    assert_eq!(halfway[0].width, width * 0.5);
    // C++ decay reaches zero, but never independently destroys the Drawable.
    services.frame = 14;
    first.update_owned_laser(ray, &mut services).unwrap();
    let finished = first
        .owned_laser_geometry(ray, &|_| Err("unexpected texture".into()), &mut |_, _| None)
        .unwrap();
    assert_eq!(finished[0].width, 0.0);
    assert!(first.find_drawable_by_id(ray).is_some());
    assert!(peer.find_drawable_by_id(peer_ray).is_some());
    first.destroy_drawable(ray).unwrap();
    assert_eq!(first.drawables.ray_effects.iter().count(), 0);
    assert_eq!(peer.drawables.ray_effects.iter().count(), 1);
}

#[test]
fn invalid_ray_template_never_creates_a_synthetic_drawable() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    assert!(
        client
            .create_owned_ray(&ThingTemplate::new(), Coord3D::ZERO, Coord3D::ZERO)
            .is_err()
    );
    assert!(client.drawables.drawable_map.is_empty());
    assert_eq!(client.drawables.ray_effects.iter().count(), 0);
}

#[test]
fn full_cpp_ray_registry_keeps_the_real_factory_drawable_alive() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    let template = template();
    let mut last = DrawableId::INVALID;
    for _ in 0..=crate::effects::ray_effect_registry::MAX_RAY_EFFECTS {
        last = client
            .create_owned_ray(&template, Coord3D::ZERO, Coord3D::new(1.0, 0.0, 0.0))
            .unwrap();
    }
    assert_eq!(client.drawables.ray_effects.iter().count(), 128);
    assert_eq!(client.drawables.drawable_map.len(), 129);
    assert!(client.find_drawable_by_id(last).is_some());
}

#[test]
fn same_id_actual_laser_destructor_retires_only_its_receiving_particle_manager() {
    crate::test_support::ensure_ambient_host();
    let mut template = template();
    // A separate actual template carries the original Lens/Target definitions.
    let mut particle_template = ThingTemplate::new();
    for entry in template.get_draw_module_info().iter() {
        particle_template.add_draw_module_info(
            entry.name.clone(),
            entry.module_tag.clone(),
            entry.data.clone(),
            ModuleInterfaceType::DRAW,
        );
    }
    particle_template.add_client_update_module_info(
        "LaserUpdate".into(),
        "Laser".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(LaserUpdateModuleData {
            particle_system_name: "Lens".into(),
            target_particle_system_name: "Target".into(),
            ..LaserUpdateModuleData::default()
        }),
        ModuleInterfaceType::CLIENT_UPDATE,
    );
    let mut first = GameClient::new().unwrap();
    let mut peer = GameClient::new().unwrap();
    let start = Coord3D::new(4.0, 5.0, 6.0);
    let end = Coord3D::new(20.0, 5.0, 6.0);
    let id = first
        .create_owned_ray(&particle_template, start, end)
        .unwrap();
    let peer_id = peer
        .create_owned_ray(&particle_template, start, end)
        .unwrap();
    // Match-load-style exact identity installation. No process counter/registry
    // publication participates in the actual runtime or destructor assertions.
    let (mut peer_drawable, roster_position) = peer
        .drawables
        .take_native_drawable_for_load(peer_id)
        .unwrap();
    peer_drawable.set_id(id);
    peer.drawables
        .restore_native_drawable_after_load(id, peer_drawable, roster_position);
    peer.with_owned_laser(id, |module| {
        module.bind_owned_drawable(id.0);
        Ok(())
    })
    .unwrap();
    peer.drawables.owned_laser_order = vec![id];
    peer.drawables.ray_effects.delete(peer_id);
    peer.drawables.ray_effects.add(id, start, end);
    let mut first_particles = crate::effects::particle_manager::ParticleSystemManager::new();
    let mut peer_particles = crate::effects::particle_manager::ParticleSystemManager::new();
    for manager in [&mut first_particles, &mut peer_particles] {
        manager.new_template("Lens".into());
        manager.new_template("Target".into());
    }
    let mut first_random = RandomState::default();
    let mut peer_random = RandomState::default();
    let mut first_services = ClientLaserServices {
        frame: 17,
        particles: &mut first_particles,
        random: &mut first_random,
        effectively_dead: &|_| Ok(false),
    };
    let mut peer_services = ClientLaserServices {
        frame: 17,
        particles: &mut peer_particles,
        random: &mut peer_random,
        effectively_dead: &|_| Ok(false),
    };
    first
        .initialize_owned_laser(
            id,
            None,
            None,
            Some(start),
            Some(end),
            "",
            0,
            &mut first_services,
        )
        .unwrap();
    peer.initialize_owned_laser(
        id,
        None,
        None,
        Some(start),
        Some(end),
        "",
        0,
        &mut peer_services,
    )
    .unwrap();
    assert_eq!(first_services.particles.active_system_count(), 2);
    assert_eq!(peer_services.particles.active_system_count(), 2);
    assert!(
        first.destroy_drawable(id).is_err(),
        "unsupplied destruction cannot silently abandon actual particles"
    );
    assert!(first.find_drawable_by_id(id).is_some());
    first.destroy_owned_laser(id, &mut first_services).unwrap();
    // ParticleSys.cpp1255 destroy marks systems; 2059/2923 retires empty
    // systems only during the receiving manager's next update phase.
    assert_eq!(first_services.particles.active_system_count(), 2);
    assert!(
        first_services
            .particles
            .all_particle_systems()
            .all(|system| system.is_destroyed())
    );
    assert!(
        peer_services
            .particles
            .all_particle_systems()
            .all(|system| !system.is_destroyed())
    );
    first_services.particles.update(0, 18);
    assert_eq!(first_services.particles.active_system_count(), 0);
    assert_eq!(peer_services.particles.active_system_count(), 2);
    assert!(first.find_drawable_by_id(id).is_none());
    assert!(peer.find_drawable_by_id(id).is_some());
    peer.destroy_owned_laser(id, &mut peer_services).unwrap();
    assert!(
        peer_services
            .particles
            .all_particle_systems()
            .all(|system| system.is_destroyed())
    );
    peer_services.particles.update(0, 18);
    assert_eq!(peer_services.particles.active_system_count(), 0);
}

#[test]
fn actual_multibeam_arc_preserves_cpp_draw_order_and_receiving_terrain_clamp() {
    crate::test_support::ensure_ambient_host();
    let mut template = ThingTemplate::new();
    template.add_draw_module_info(
        "W3DLaserDraw".into(),
        "Beam".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(W3DLaserDrawModuleData {
            inner_beam_width: 2.0,
            outer_beam_width: 8.0,
            num_beams: 4,
            segments: 3,
            arc_height: 10.0,
            ..W3DLaserDrawModuleData::default()
        }),
        ModuleInterfaceType::DRAW,
    );
    template.add_client_update_module_info(
        "LaserUpdate".into(),
        "Laser".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(LaserUpdateModuleData::default()),
        ModuleInterfaceType::CLIENT_UPDATE,
    );
    let mut client = GameClient::new().unwrap();
    let start = Coord3D::new(0.0, 0.0, 0.0);
    let end = Coord3D::new(30.0, 0.0, 0.0);
    let id = client.create_owned_ray(&template, start, end).unwrap();
    let mut particles = crate::effects::particle_manager::ParticleSystemManager::new();
    let mut random = RandomState::default();
    let mut services = ClientLaserServices {
        frame: 10,
        particles: &mut particles,
        random: &mut random,
        effectively_dead: &|_| Ok(false),
    };
    client
        .initialize_owned_laser(id, None, None, Some(start), Some(end), "", 0, &mut services)
        .unwrap();
    let lines = client
        .owned_laser_geometry(id, &|_| Err("no texture authored".into()), &mut |_, _| {
            Some(100.0)
        })
        .unwrap();
    assert_eq!(lines.len(), 12);
    for segment in lines.chunks(4) {
        assert_eq!(
            segment.iter().map(|line| line.width).collect::<Vec<_>>(),
            vec![8.0, 6.0, 4.0, 2.0]
        );
        assert!(
            segment
                .iter()
                .all(|line| line.start.z == 102.0 && line.end.z == 102.0)
        );
    }
    // A second read retains actual draw-cache state; it does not reread another
    // session's terrain when LaserUpdate and the draw's own flags are clean.
    let unchanged = client
        .owned_laser_geometry(id, &|_| Err("no texture authored".into()), &mut |_, _| {
            Some(-100.0)
        })
        .unwrap();
    assert!(
        unchanged
            .iter()
            .all(|line| line.start.z == 102.0 && line.end.z == 102.0)
    );
}

#[test]
fn actual_host_direct_drawable_is_converted_once_into_cpp_laser_coordinates() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    let source = presentation_drawable_sync_for_test(
        77,
        4,
        "HostSource",
        true,
        false,
        [13.0, 47.0, 29.0],
        0.0,
    );
    client.sync_presentation_drawables([source]).unwrap();
    let source_id = client.get_drawable_for_object(77).unwrap();
    assert!(
        client
            .drawables
            .presentation_direct_drawable_bindings
            .contains_key(&source_id)
    );
    let parent = LaserObjectObservation {
        position: Coord3D::new(13.0, 29.0, 47.0),
        drawable: Some(source_id.0),
        visible_to_local_player: true,
    };
    let id = client
        .create_owned_ray(&template(), parent.position, Coord3D::new(50.0, 29.0, 47.0))
        .unwrap();
    let mut particles = crate::effects::particle_manager::ParticleSystemManager::new();
    let mut random = RandomState::default();
    let mut services = ClientLaserServices {
        frame: 20,
        particles: &mut particles,
        random: &mut random,
        effectively_dead: &|_| Ok(false),
    };
    client
        .initialize_owned_laser(
            id,
            Some(parent),
            None,
            None,
            Some(Coord3D::new(50.0, 29.0, 47.0)),
            "",
            0,
            &mut services,
        )
        .unwrap();
    let geometry = client
        .owned_laser_geometry(id, &|_| Err("no texture".into()), &mut |_, _| None)
        .unwrap();
    assert_eq!(
        (
            geometry[0].start.x,
            geometry[0].start.y,
            geometry[0].start.z
        ),
        (13.0, 29.0, 47.0)
    );
    let actual_source = client
        .find_drawable_by_id(source_id)
        .unwrap()
        .get_position();
    assert_eq!(
        (actual_source.x, actual_source.y, actual_source.z),
        (13.0, 47.0, 29.0)
    );
    // Named worldspace bone belongs to that same host projection and receives
    // the identical one-time input conversion before the C++ kernel.
    let mut bones = crate::drawable::BoneData::default();
    bones.worldspace_bones.insert(
        "Muzzle".into(),
        crate::drawable::Matrix4::translation(crate::drawable::Vector3::new(17.0, 53.0, 31.0)),
    );
    client
        .drawables
        .drawable_map
        .get_mut(&source_id)
        .unwrap()
        .as_any_mut()
        .downcast_mut::<BasicDrawable>()
        .unwrap()
        .set_bone_data(bones);
    client
        .initialize_owned_laser(
            id,
            Some(parent),
            None,
            None,
            Some(Coord3D::new(50.0, 29.0, 47.0)),
            "Muzzle",
            0,
            &mut services,
        )
        .unwrap();
    let geometry = client
        .owned_laser_geometry(id, &|_| Err("no texture".into()), &mut |_, _| None)
        .unwrap();
    assert_eq!(
        (
            geometry[0].start.x,
            geometry[0].start.y,
            geometry[0].start.z
        ),
        (17.0, 31.0, 53.0)
    );
}

#[test]
fn actual_classic_module_rejects_owned_services_before_any_mutation() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    let mut drawable = BasicDrawable::new(DrawableId::INVALID);
    drawable.set_position(crate::drawable::Vector3::new(13.0, 29.0, 47.0));
    drawable.add_draw_module(Box::new(
        LogicDrawModuleSnapshotAdapter::client_update_module(
            "ClassicLaser",
            Box::new(LaserUpdateModule::new_with_module_data(
                NameKeyGenerator::name_to_key("LaserUpdate"),
                game_engine::common::thing::module::ModuleDataHandle::new(LaserUpdateModuleData::default()),
                None,
            )),
        ),
    ));
    let id = client
        .register_drawable_with_template(Box::new(drawable), Some("ClassicLaser".into()))
        .unwrap();
    let mut particles = crate::effects::particle_manager::ParticleSystemManager::new();
    let mut random = RandomState::default();
    let mut services = ClientLaserServices {
        frame: 20,
        particles: &mut particles,
        random: &mut random,
        effectively_dead: &|_| Ok(false),
    };
    let result = client.initialize_owned_laser(
        id,
        None,
        None,
        Some(Coord3D::ZERO),
        Some(Coord3D::new(50.0, 0.0, 0.0)),
        "",
        -4,
        &mut services,
    );
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("classic LaserUpdate")
    );
    assert_eq!(services.particles.active_system_count(), 0);
    assert!(
        client
            .owned_laser_geometry(id, &|_| Err("unexpected texture".into()), &mut |_, _| None)
            .unwrap_err()
            .to_string()
            .contains("classic LaserUpdate")
    );
    let drawable = client.drawables.drawable_map.get_mut(&id).unwrap();
    let position = drawable.get_position();
    assert_eq!((position.x, position.y, position.z), (13.0, 29.0, 47.0));
    let basic = drawable
        .as_any_mut()
        .downcast_mut::<BasicDrawable>()
        .unwrap();
    let module = basic.get_draw_modules_mut()[0]
        .logic_module_mut()
        .unwrap()
        .as_any_mut()
        .downcast_mut::<LaserUpdateModule>()
        .unwrap();
    assert!(!module.uses_owned_services());
    assert_eq!(module.update_mut().get_width_scale(), 1.0);
    assert!(!module.update_mut().is_dirty());
    assert_eq!(module.tracked_drawables().0, None);
    assert_eq!(module.tracked_drawables().1, None);
    assert!(client.drawables.owned_laser_order.is_empty());
    assert_eq!(client.drawables.ray_effects.iter().count(), 0);
}

#[test]
fn normal_template_factory_binds_one_owned_callback_without_ray_enrollment() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    let template = template();
    let first = client.create_drawable_from_template(&template).unwrap();
    let second = client.create_drawable_from_template(&template).unwrap();
    assert_eq!(client.drawables.owned_laser_order, vec![second, first]);
    assert_eq!(client.drawables.ray_effects.iter().count(), 0);
    for id in [first, second] {
        let drawable = client.drawables.drawable_map.get_mut(&id).unwrap();
        assert_eq!(GameClient::owned_laser_count(drawable.as_mut()), 1);
        client
            .with_owned_laser(id, |module| {
                assert!(module.uses_owned_services());
                Ok(())
            })
            .unwrap();
    }
    let mut particles = crate::effects::particle_manager::ParticleSystemManager::new();
    let mut random = RandomState::default();
    let mut services = ClientLaserServices {
        frame: 10,
        particles: &mut particles,
        random: &mut random,
        effectively_dead: &|_| Ok(false),
    };
    client
        .initialize_owned_laser(
            first,
            None,
            None,
            Some(Coord3D::ZERO),
            Some(Coord3D::new(30.0, 0.0, 0.0)),
            "",
            -4,
            &mut services,
        )
        .unwrap();
    services.frame = 12;
    client.tick_owned_lasers(&mut services).unwrap();
    let first_geometry = client
        .owned_laser_geometry(first, &|_| Err("no texture".into()), &mut |_, _| None)
        .unwrap();
    assert_eq!(first_geometry[0].width, 2.0);
    assert_eq!(client.drawables.owned_laser_order, vec![second, first]);
    assert_eq!(client.drawables.ray_effects.iter().count(), 0);
}

#[test]
fn invalid_normal_laser_data_is_rejected_before_native_id_or_slot_admission() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    let mut malformed = ThingTemplate::new();
    malformed.add_client_update_module_info(
        "LaserUpdate".into(),
        "BadLaser".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(W3DLaserDrawModuleData::default()),
        ModuleInterfaceType::CLIENT_UPDATE,
    );
    let counter = client.get_drawable_id_counter();
    assert!(
        client
            .create_drawable_from_template(&malformed)
            .unwrap_err()
            .to_string()
            .contains("LaserUpdate module data type mismatch")
    );
    assert_eq!(client.get_drawable_id_counter(), counter);
    assert!(client.drawables.drawable_map.is_empty());
    assert!(client.drawables.owned_laser_order.is_empty());
    assert_eq!(client.drawables.ray_effects.iter().count(), 0);
}

#[test]
fn supplied_native_reset_marks_real_laser_particles_and_preserves_other_drawables() {
    crate::test_support::ensure_ambient_host();
    let mut template = template();
    // Replace the template's single client bucket with an authored particle-bearing definition.
    let mut authored = ThingTemplate::new();
    for entry in template.get_draw_module_info().iter() {
        authored.add_draw_module_info(
            entry.name.clone(),
            entry.module_tag.clone(),
            entry.data.clone(),
            ModuleInterfaceType::DRAW,
        );
    }
    authored.add_client_update_module_info(
        "LaserUpdate".into(),
        "Laser".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(LaserUpdateModuleData {
            particle_system_name: "Lens".into(),
            target_particle_system_name: "Target".into(),
            ..LaserUpdateModuleData::default()
        }),
        ModuleInterfaceType::CLIENT_UPDATE,
    );
    let mut client = GameClient::new().unwrap();
    let first = client.create_drawable_from_template(&authored).unwrap();
    let second = client.create_drawable_from_template(&authored).unwrap();
    let other = client
        .register_drawable_with_template(
            Box::new(BasicDrawable::new(DrawableId::INVALID)),
            Some("Other".into()),
        )
        .unwrap();
    let mut particles = crate::effects::particle_manager::ParticleSystemManager::new();
    particles.new_template("Lens".into());
    particles.new_template("Target".into());
    let mut random = RandomState::default();
    let mut services = ClientLaserServices {
        frame: 17,
        particles: &mut particles,
        random: &mut random,
        effectively_dead: &|_| Ok(false),
    };
    for id in [first, second] {
        client
            .initialize_owned_laser(
                id,
                None,
                None,
                Some(Coord3D::ZERO),
                Some(Coord3D::new(30.0, 0.0, 0.0)),
                "",
                0,
                &mut services,
            )
            .unwrap();
    }
    assert_eq!(services.particles.active_system_count(), 4);
    client.reset_owned_lasers(&mut services).unwrap();
    assert!(client.find_drawable_by_id(first).is_none());
    assert!(client.find_drawable_by_id(second).is_none());
    assert!(client.find_drawable_by_id(other).is_some());
    assert!(client.drawables.owned_laser_order.is_empty());
    assert_eq!(client.drawables.ray_effects.iter().count(), 0);
    assert!(
        services
            .particles
            .all_particle_systems()
            .all(|system| system.is_destroyed())
    );
    services.particles.update(0, 18);
    assert_eq!(services.particles.active_system_count(), 0);
}

mod inert_access_tests {
    include!("owned_laser_inert_access_tests.rs");
}
