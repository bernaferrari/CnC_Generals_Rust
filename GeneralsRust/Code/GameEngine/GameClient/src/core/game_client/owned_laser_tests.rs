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

mod inert_access_tests {
    include!("owned_laser_inert_access_tests.rs");
}
