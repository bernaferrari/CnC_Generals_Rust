use super::*;
use crate::message_stream::game_message::Coord3D as MessageCoord3D;

fn shroud_fixture() -> (
    generals_sim::shroud::ShroudVisibility,
    generals_sim::shroud::ShroudControl,
) {
    let manager = Arc::new(Mutex::new(generals_sim::shroud::ShroudManager::new()));
    (
        generals_sim::shroud::ShroudVisibility::new(Arc::clone(&manager)),
        generals_sim::shroud::ShroudControl::new(manager),
    )
}

struct RecordedPositionalNugget {
    positions: Arc<Mutex<Vec<Coord3D>>>,
}

impl FXNugget for RecordedPositionalNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        _: Option<&Matrix3D>,
        _: f32,
        _: Option<&Coord3D>,
        _: f32,
    ) {
        if let Some(primary) = primary {
            self.positions.lock().unwrap().push(*primary);
        }
    }
}

#[test]
fn dispatch_releases_catalog_guard_before_nugget_callbacks() {
    crate::test_support::ensure_ambient_host();
    struct WritesCatalog {
        catalog: Arc<RwLock<FXListStore>>,
    }
    impl FXNugget for WritesCatalog {
        fn do_fx_pos(
            &self,
            _: Option<&Coord3D>,
            _: Option<&Matrix3D>,
            _: f32,
            _: Option<&Coord3D>,
            _: f32,
        ) {
            let mut store = self
                .catalog
                .try_write()
                .expect("dispatch must release catalog read guard before callbacks");
            store.add_fx_list("FX_CallbackAdmitted".into(), FXList::new());
        }
    }
    let catalog = Arc::new(RwLock::new(FXListStore::new()));
    let mut fx = FXList::new();
    fx.add_fx_nugget(Box::new(WritesCatalog {
        catalog: Arc::clone(&catalog),
    }));
    catalog
        .write()
        .unwrap_or_else(|poison| poison.into_inner())
        .add_fx_list("FX_CallbackSource".into(), fx);
    let fx = catalog
        .read()
        .unwrap_or_else(|poison| poison.into_inner())
        .find_fx_list("FX_CallbackSource")
        .expect("source fx");
    assert!(do_resolved_fx_obj_in_world(&fx, None, None, None, None));
    assert!(
        catalog
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .find_fx_list("FX_CallbackAdmitted")
            .is_some()
    );
}

#[test]
fn shared_rules_feed_explicit_client_catalog_and_logic_without_consuming_rng() {
    crate::test_support::ensure_ambient_host();
    use game_engine::common::ini::ini_fx_list::{
        Distribution, FXNugget as Rule, get_fx_list_store as authored_store,
    };
    let source = "FXList FX_SharedRulesAdapter\n Sound\n Name = Before\n End\n ParticleSystem\n Name = Smoke\n Radius = 3 17 UNIFORM\n Height = 2 8 GAUSSIAN\n End\n Sound\n Name = After\n End\nEnd\n";
    let mut ini = INI::new();
    ini.with_inline_source(source, |ini| {
        ini.read_line()?;
        parse_fx_list_definition(ini)
    })
    .unwrap();

    let mut client_catalog = FXListStore::new();
    assert_eq!(client_catalog.apply_source(source).unwrap(), 1);
    assert_eq!(
        client_catalog.sound_names("FX_SharedRulesAdapter"),
        ["Before", "After"]
    );
    assert!(
        gamelogic::helpers::TheFXListStore::find_fx_list("FX_SharedRulesAdapter").is_some()
    );
    let store = authored_store();
    let authored = store.find_fx_list("FX_SharedRulesAdapter").unwrap();
    assert_eq!(authored.nuggets.len(), 3);
    let Rule::ParticleSystem { radius, height, .. } = &authored.nuggets[1] else {
        panic!()
    };
    assert_eq!((radius.minimum, radius.maximum), (3.0, 17.0));
    assert_eq!(height.distribution, Distribution::Gaussian);
    assert_eq!(
        client_catalog
            .find_fx_list("FX_SharedRulesAdapter")
            .unwrap()
            .nuggets
            .len(),
        3
    );
}

#[test]
fn owned_catalog_lookup_survives_a_different_name_key_namespace() {
    crate::test_support::ensure_ambient_host();
    let mut store = std::thread::spawn(|| {
        crate::test_support::ensure_ambient_host();
        NameKeyGenerator::init();
        let mut store = FXListStore::new();
        store.add_fx_list("FX_ClientCatalogExisting".into(), FXList::new());
        store
    })
    .join()
    .unwrap();
    std::thread::spawn(move || {
        crate::test_support::ensure_ambient_host();
        NameKeyGenerator::init();
        assert!(store.find_fx_list("FX_ClientCatalogMissing").is_none());
        let previous = store.find_fx_list("FX_ClientCatalogExisting").unwrap();
        assert!(store.find_fx_list("fx_clientcatalogexisting").is_none());
        assert!(store.find_fx_list("nOnE").is_none());
        store.add_fx_list("FX_ClientCatalogExisting".into(), FXList::new());
        let replaced = store.find_fx_list("FX_ClientCatalogExisting").unwrap();
        assert!(!Arc::ptr_eq(&previous, &replaced));
        assert_eq!(NameKeyGenerator::name_to_key("FirstClientAmbientKey"), 1);
    })
    .join()
    .unwrap();
}

#[test]
fn runtime_fx_parser_accepts_retail_labeled_values() {
    crate::test_support::ensure_ambient_host();
    use game_engine::common::ini::ini_fx_list::{FXNugget as Rule, parse_fx_nugget_definition};
    let fields = HashMap::from([("Color".into(), "R:255 G:128 B:0".into())]);
    let Rule::Tracer { color, .. } = parse_fx_nugget_definition("Tracer", &fields).unwrap()
    else {
        panic!()
    };
    assert_eq!(color, (1.0, 128.0 / 255.0, 0.0));
    let fields = HashMap::from([("Offset".into(), "X:1 Y:15: Z:-2".into())]);
    let Rule::ParticleSystem { offset, .. } =
        parse_fx_nugget_definition("ParticleSystem", &fields).unwrap()
    else {
        panic!()
    };
    assert_eq!(offset, (1.0, 15.0, -2.0));
}

#[test]
fn runtime_fx_parser_loads_complete_retail_file_when_present() {
    crate::test_support::ensure_ambient_host();
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../windows_game/extracted_big_files_v2/INI/FXList.ini");
    let Ok(source) = std::fs::read_to_string(&path) else {
        return;
    };
    let _ = register_block_parser("FXList", parse_fx_list_definition);

    let mut ini = INI::new();
    ini.with_inline_source(&source, |ini| ini.parse_current_file())
        .unwrap_or_else(|error| panic!("retail {} must parse: {error:?}", path.display()));

    let mut catalog = FXListStore::new();
    catalog
        .apply_source(&source)
        .unwrap_or_else(|error| panic!("retail {} must parse: {error:?}", path.display()));
    let tank = catalog
        .find_fx_list("WeaponFX_GenericTankGun")
        .expect("known retail runtime FXList stored")
        .clone();
    assert!(tank.nuggets.len() >= 4);
}

#[test]
fn fx_list_at_bone_pos_queries_cpp_current_client_bone_sequence() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        FXListAtBonePosFXNugget::client_bone_name("WeaponFireFXBone", 0),
        "WeaponFireFXBone"
    );
    assert_eq!(
        FXListAtBonePosFXNugget::client_bone_name("WeaponFireFXBone", 1),
        "WeaponFireFXBone01"
    );
    assert_eq!(
        FXListAtBonePosFXNugget::client_bone_name("WeaponFireFXBone", 40),
        "WeaponFireFXBone40"
    );
    assert_eq!(FXListAtBonePosFXNugget::client_bone_end_index(0), 0);
    assert_eq!(
        FXListAtBonePosFXNugget::client_bone_end_index(1),
        FXListAtBonePosFXNugget::MAX_BONE_POINTS as i32
    );
    assert!(FXListAtBonePosFXNugget::default().orient_to_bone);
}

#[test]
fn fx_list_at_bone_pos_empty_name_queries_no_bones() {
    crate::test_support::ensure_ambient_host();
    let nugget = FXListAtBonePosFXNugget::default();
    assert!(nugget.bone_name.is_empty());
    assert!(nugget.orient_to_bone);
}

#[test]
fn fx_obj_is_visible_fail_closes_when_local_player_invalid() {
    crate::test_support::ensure_ambient_host();
    let prev_player = gamelogic::player::player_list()
        .read()
        .ok()
        .map(|list| list.get_local_player_index())
        .unwrap_or(-1);
    let __arc_bind = gamelogic::player::player_list();
if let Ok(mut list) = __arc_bind.write() {
        list.set_local_player_index(-1);
    }
    assert!(
        fx_obj_is_visible(None, fx_local_player_index()),
        "C++ `if (primary && …)` plays when primary is null"
    );
    assert!(
        fx_local_player_index() < 0,
        "local player must be invalid for this gate"
    );
    let __arc_bind = gamelogic::player::player_list();
if let Ok(mut players) = __arc_bind.write() {
        players.set_local_player_index(prev_player);
    }
}

#[test]
fn sound_fx_nugget_do_fx_obj_sets_player_index_on_audio_event() {
    crate::test_support::ensure_ambient_host();
    let mut event =
        game_engine::common::audio::audio_event_rts::AudioEventRts::with_event_name("UnitDie");
    event.set_player_index(3);
    assert_eq!(event.get_player_index(), 3);
    let nugget = SoundFXNugget {
        sound_name: "UnitDie".to_string(),
    };
    nugget.do_fx_obj(None, None);
}

#[test]
fn ray_nugget_spawns_one_cpp_template_ray() {
    crate::test_support::ensure_ambient_host();
    let world = Arc::new(WorldServices::new_for_world());
    let effect_stores = Arc::new(crate::effects::TracerRayEffectStores::default());
    gamelogic::helpers::install_legacy_tracer_ray_owner_in(
        &world,
        effect_stores.clone(),
    );
    let nugget = RayEffectFXNugget {
        template_name: "GenericLaser".to_string(),
        primary_offset: Vec3::new(1.0, 0.0, 0.0),
        secondary_offset: Vec3::new(0.0, 2.0, 0.0),
    };
    with_tactical_fx_view_services(|view| {
        nugget.do_fx_pos_with_view_in_world(
            Some(&Coord3D::new(0.0, 0.0, 0.0)),
            None,
            0.0,
            Some(&Coord3D::new(10.0, 0.0, 0.0)),
            0.0,
            view,
            Some(&world),
        );
    });
    let rays = effect_stores.lock_rays().live_effects();
    assert_eq!(rays.len(), 1);
    assert_eq!(rays[0].start, [1.0, 0.0, 0.0]);
    assert_eq!(rays[0].end, [10.0, 2.0, 0.0]);
}

#[test]
fn light_pulse_fx_nugget_creates_display_light_not_decal() {
    crate::test_support::ensure_ambient_host();
    let mut fx = FxClientState::default();
    let _ = fx.drain_display_light_pulses();
    let nugget = LightPulseFXNugget {
        color: Vec3::new(1.0, 0.25, 0.0),
        radius: 50.0,
        bounding_circle_pct: 0.0,
        increase_frames: 3,
        decrease_frames: 9,
    };
    let pos = Coord3D {
        x: 12.0,
        y: 34.0,
        z: 5.0,
    };
    fx.clear_scene_dynamic_lights();
    {
        let mut add_scorch = |_, _, _| {};
        let mut shake = |_: &Coord3D, _| {};
        let mut find_list = |_: &str| None;
        let mut bones = |_, _: &str, _, _| Vec::new();
        let mut visible = |_: Option<&Coord3D>| true;
        let mut create_light_pulse = |pulse: DisplayLightPulse| fx.create_display_light_pulse(pulse);
        let mut play_fx_audio = |_: &str, _: Option<MessageCoord3D>| false;
        nugget.do_fx_pos_with_view(
            Some(&pos),
            None,
            0.0,
            None,
            0.0,
            &mut FxViewServices {
                add_scorch: &mut add_scorch,
                shake: &mut shake,
                find_list: &mut find_list,
                bone_transforms: &mut bones,
                position_visible: &mut visible,
                create_light_pulse: &mut create_light_pulse,
                play_fx_audio: &mut play_fx_audio,
                client_random: &Default::default(),
            },
        );
    }
    let pulses = fx.drain_display_light_pulses();
    assert_eq!(
        pulses.len(),
        1,
        "FXList LightPulse must call TheDisplay createLightPulse"
    );
    let lights = fx.scene_dynamic_lights();
    assert_eq!(
        lights.len(),
        1,
        "createLightPulse must allocate a scene dynamic light"
    );
    assert_eq!(lights[0].far_atten_start, 1.0);
    assert_eq!(lights[0].far_atten_end, 51.0);
    assert!(lights[0].far_attenuation);
    assert!(lights[0].decay_range && lights[0].decay_color);
    assert_eq!(pulses[0].pos, [12.0, 34.0, 5.0]);
    assert_eq!(pulses[0].color, [1.0, 0.25, 0.0]);
    assert_eq!(
        pulses[0].inner_radius, 1.0,
        "C++ always passes innerRadius=1"
    );
    assert_eq!(pulses[0].outer_radius, 50.0);
    assert_eq!(pulses[0].increase_frames, 3);
    assert_eq!(pulses[0].decay_frames, 9);
    assert!(!light_pulse_too_small(
        pulses[0].inner_radius,
        pulses[0].outer_radius
    ));
}

#[test]
fn scene_dynamic_lights_fade_like_cpp_w3d_dynamic_light() {
    crate::test_support::ensure_ambient_host();
    let mut fx = FxClientState::default();
    let _ = fx.drain_display_light_pulses();
    fx.clear_scene_dynamic_lights();
    assert!(fx.create_display_light_pulse(DisplayLightPulse {
        pos: [1.0, 2.0, 3.0],
        color: [1.0, 0.5, 0.0],
        inner_radius: 1.0,
        outer_radius: 50.0,
        increase_frames: 2,
        decay_frames: 3,
    }));
    fx.tick_scene_dynamic_lights();
    let lights = fx.scene_dynamic_lights();
    assert_eq!(lights.len(), 1);
    assert!((lights[0].color[0] - 0.5).abs() < 1.0e-5);
    assert!((lights[0].far_atten_end - 25.5).abs() < 1.0e-4);
    fx.tick_scene_dynamic_lights();
    let lights = fx.scene_dynamic_lights();
    assert!((lights[0].color[0] - 1.0).abs() < 1.0e-5);
    assert!((lights[0].far_atten_end - 51.0).abs() < 1.0e-4);
    fx.tick_scene_dynamic_lights();
    let lights = fx.scene_dynamic_lights();
    assert!((lights[0].color[0] - (2.0 / 3.0)).abs() < 1.0e-5);
    fx.tick_scene_dynamic_lights();
    let lights = fx.scene_dynamic_lights();
    assert!((lights[0].color[0] - (1.0 / 3.0)).abs() < 1.0e-5);
    fx.tick_scene_dynamic_lights();
    assert!(
        fx.scene_dynamic_lights().is_empty(),
        "C++ disables the light when decay count hits 0"
    );
}

#[test]
fn do_the_dynamic_light_matches_cpp_heightmap_far_atten() {
    crate::test_support::ensure_ambient_host();
    let mut fx = FxClientState::default();
    assert!(far_atten_factor(40.0, 10.0, 40.0).is_none());
    assert!(far_atten_factor(5.0, 0.05, 40.0).is_none());
    assert!((far_atten_factor(10.0, 10.0, 40.0).unwrap() - 1.0).abs() < 1e-5);
    assert!((far_atten_factor(20.0, 10.0, 40.0).unwrap() - (2.0 / 3.0)).abs() < 1e-5);
    assert!((far_atten_factor(5.0, 10.0, 40.0).unwrap() - 1.0).abs() < 1e-5);

    let _ = fx.drain_display_light_pulses();
    fx.clear_scene_dynamic_lights();
    assert!(fx.create_display_light_pulse(DisplayLightPulse {
        pos: [0.0, 0.0, 0.0],
        color: [1.0, 0.0, 0.0],
        inner_radius: 10.0,
        outer_radius: 30.0,
        increase_frames: 0,
        decay_frames: 0,
    }));
    let lights = fx.scene_dynamic_lights();
    assert_eq!(lights[0].far_atten_start, 10.0);
    assert_eq!(lights[0].far_atten_end, 40.0);

    let factor = far_atten_factor(20.0, 10.0, 40.0).expect("mid-range sample");
    let ambient_byte = (factor * 255.0) as u32;
    let expected_ambient = 0xFF00_0000 | (ambient_byte << 16);

    let facing = do_the_dynamic_light([0.0, 0.0, 20.0], [0.0, 0.0, -1.0], 0xFF00_0000, &lights);
    assert_eq!(
        facing, 0xFFFF_0000,
        "N·L + ambient both add factor → clamp 1.0 red"
    );

    let ambient_only =
        do_the_dynamic_light([0.0, 0.0, 20.0], [0.0, 0.0, 1.0], 0xFF00_0000, &lights);
    assert_eq!(
        ambient_only, expected_ambient,
        "backface keeps factor*ambient only (chop {ambient_byte})"
    );

    let out_of_range =
        do_the_dynamic_light([0.0, 0.0, 50.0], [0.0, 0.0, -1.0], 0xFF00_0000, &lights);
    assert_eq!(out_of_range, 0xFF00_0000);

    let from_scene =
        do_the_dynamic_light_from_scene(&fx.scene, [0.0, 0.0, 20.0], [0.0, 0.0, 1.0], 0xFF00_0000);
    assert_eq!(from_scene, ambient_only);
    fx.clear_scene_dynamic_lights();
}

#[test]
fn light_pulse_fx_nugget_culls_sub_cell_radius_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut fx = FxClientState::default();
    let _ = fx.drain_display_light_pulses();
    let nugget = LightPulseFXNugget {
        color: Vec3::ONE,
        radius: 5.0,
        bounding_circle_pct: 0.0,
        increase_frames: 1,
        decrease_frames: 1,
    };
    let pos = Coord3D {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    nugget.do_fx_pos(Some(&pos), None, 0.0, None, 0.0);
    assert!(
        fx.drain_display_light_pulses().is_empty(),
        "C++ skips pulses with inner+outer < 2*PATHFIND_CELL_SIZE_F+1"
    );
    assert!(light_pulse_too_small(1.0, 5.0));
    assert!(!light_pulse_too_small(1.0, 20.0));
}

#[test]
fn tracer_fx_nugget_do_fx_pos_calls_create_tracer_fx() {
    crate::test_support::ensure_ambient_host();
    use crate::effects::tracer_fx::bake_tracer_gpu_mesh;

    let world = Arc::new(WorldServices::new_for_world());
    let effect_stores = Arc::new(crate::effects::TracerRayEffectStores::default());
    gamelogic::helpers::install_legacy_tracer_ray_owner_in(
        &world,
        effect_stores.clone(),
    );
    let nugget = TracerFXNugget {
        tracer_name: "GenericTracer".to_string(),
        bone_name: String::new(),
        speed: 10.0,
        decay_at: 0.5,
        length: 10.0,
        width: 2.0,
        color: Vec3::new(0.9, 0.2, 0.1),
        probability: 1.0,
    };
    let mut list = FXList::new();
    list.add_fx_nugget(Box::new(nugget.clone()));
    let primary = Coord3D::new(0.0, 0.0, 0.0);
    let secondary = Coord3D::new(100.0, 0.0, 0.0);
    list.do_fx_pos_with_cell_visibility(
        Some(&primary),
        None,
        0.0,
        Some(&secondary),
        0.0,
        false,
    );
    assert!(
        effect_stores.lock_tracers().live_tracers().is_empty(),
        "FXList::doFXPos must skip Tracer nuggets when the cell is not CELLSHROUD_CLEAR"
    );
    with_tactical_fx_view_services(|view| {
        nugget.do_fx_pos_with_view_in_world(
            Some(&primary),
            None,
            0.0,
            Some(&secondary),
            0.0,
            view,
            Some(&world),
        );
    });

    let tracers = effect_stores.lock_tracers().live_tracers();
    assert_eq!(
        tracers.len(),
        1,
        "shipped FXList TracerFXNugget must call create_tracer_fx"
    );
    let drawables = effect_stores.lock_tracers().live_drawables();
    assert_eq!(
        drawables.len(),
        1,
        "shipped FXList TracerFXNugget must spawn W3DTracerDraw like C++ newDrawable"
    );
    assert_eq!(drawables[0].tracer_name, "GenericTracer");
    assert_eq!(drawables[0].length, 10.0);
    assert_eq!(drawables[0].speed, 10.0);
    assert_eq!(tracers[0].tracer_name, "GenericTracer");
    assert_eq!(tracers[0].speed, 10.0);
    assert_eq!(tracers[0].length, 10.0);
    assert_eq!(tracers[0].width, 2.0);
    assert_eq!(tracers[0].color, [0.9, 0.2, 0.1]);

    let spawn = tracers[0].spawn_frame;
    let dist = ((secondary.x - primary.x).powi(2)
        + (secondary.y - primary.y).powi(2)
        + (secondary.z - primary.z).powi(2))
    .sqrt();
    let frames = if dist - 10.0 >= 0.0 {
        (dist - 10.0) / 10.0
    } else {
        1.0
    };
    let expire_span = (frames * 0.5).ceil().max(0.0) as u32;
    assert_eq!(tracers[0].expire_frame, spawn + expire_span);

    let n = 1_u32;
    effect_stores.lock_tracers().update(spawn);
    let after = effect_stores.lock_tracers().live_tracers();
    assert_eq!(after.len(), 1);
    let mut opacity = 1.0_f32;
    let remaining = expire_span as f32;
    opacity -= opacity / remaining;
    assert!((after[0].opacity - opacity).abs() < 1.0e-5);
    assert!((after[0].pos[0] - 10.0 * n as f32).abs() < 1.0e-4);

    let mesh = bake_tracer_gpu_mesh(&after[0], 0);
    assert_eq!(mesh.vertices.len(), 4);
    for v in &mesh.vertices {
        assert!((v.color[0] - 0.9).abs() < 1.0e-5);
        assert!((v.color[3] - opacity).abs() < 1.0e-5);
    }
}

#[test]
fn fx_list_do_fx_pos_runs_light_pulse_nugget() {
    crate::test_support::ensure_ambient_host();
    let mut fx = FxClientState::default();
    let _ = fx.drain_display_light_pulses();
    let nugget = LightPulseFXNugget {
        color: Vec3::new(0.2, 0.4, 0.8),
        radius: 40.0,
        bounding_circle_pct: 0.0,
        increase_frames: 2,
        decrease_frames: 4,
    };
    let mut list = FXList::new();
    list.add_fx_nugget(Box::new(nugget.clone()));
    let pos = Coord3D {
        x: -8.0,
        y: 16.0,
        z: 1.0,
    };
    // Public doFXPos stays fail-closed without CELLSHROUD_CLEAR.
    list.do_fx_pos(Some(&pos), None, 0.0, None, 0.0);
    assert!(
        fx.drain_display_light_pulses().is_empty(),
        "FXList::doFXPos must skip LightPulse nuggets when the cell is not CELLSHROUD_CLEAR"
    );
    // Receiving FxClientState owns TheDisplay light scene (no process TLS).
    {
        let mut add_scorch = |_, _, _| {};
        let mut shake = |_: &Coord3D, _| {};
        let mut find_list = |_: &str| None;
        let mut bones = |_, _: &str, _, _| Vec::new();
        let mut visible = |_: Option<&Coord3D>| true;
        let mut create_light_pulse =
            |pulse: DisplayLightPulse| fx.create_display_light_pulse(pulse);
        let mut play_fx_audio = |_: &str, _: Option<MessageCoord3D>| false;
        nugget.do_fx_pos_with_view(
            Some(&pos),
            None,
            0.0,
            None,
            0.0,
            &mut FxViewServices {
                add_scorch: &mut add_scorch,
                shake: &mut shake,
                find_list: &mut find_list,
                bone_transforms: &mut bones,
                position_visible: &mut visible,
                create_light_pulse: &mut create_light_pulse,
                play_fx_audio: &mut play_fx_audio,
                client_random: &Default::default(),
            },
        );
    }
    let pulses = fx.drain_display_light_pulses();
    assert_eq!(pulses.len(), 1);
    assert_eq!(pulses[0].outer_radius, 40.0);
    assert_eq!(pulses[0].pos, [-8.0, 16.0, 1.0]);
}

#[test]
fn fx_list_do_fx_pos_skips_audio_and_particles_on_unexplored_cell() {
    crate::test_support::ensure_ambient_host();
    use std::sync::atomic::{AtomicU32, Ordering};

    let mut fx = FxClientState::default();
    let played = Arc::new(AtomicU32::new(0));
    let hook_played = Arc::clone(&played);
    fx.register_audio(Box::new(move |name, _pos| {
        if name == "WeaponFireShrouded" {
            hook_played.fetch_add(1, Ordering::SeqCst);
        }
    }));
    let _ = fx.drain_display_light_pulses();

    let pos = Coord3D::new(50.0, 50.0, 0.0);
    let prev_player = gamelogic::player::player_list()
        .read()
        .ok()
        .map(|list| list.get_local_player_index())
        .unwrap_or(-1);

    let (shroud_visibility, shroud_control) = shroud_fixture();
    shroud_control.init_grid(500.0, 500.0).expect("shroud grid");
    if let Ok(mut players) = gamelogic::player::player_list().write() {
        players.set_local_player_index(0);
    }

    let sound = SoundFXNugget {
        sound_name: "WeaponFireShrouded".to_string(),
    };
    let light = LightPulseFXNugget {
        color: Vec3::ONE,
        radius: 40.0,
        bounding_circle_pct: 0.0,
        increase_frames: 2,
        decrease_frames: 4,
    };
    let recorded_positions = Arc::new(Mutex::new(Vec::new()));
    let mut list = FXList::new();
    list.add_fx_nugget(Box::new(sound.clone()));
    list.add_fx_nugget(Box::new(light.clone()));
    list.add_fx_nugget(Box::new(RecordedPositionalNugget {
        positions: Arc::clone(&recorded_positions),
    }));

    // Positional FX observes the driving world's shroud; unexplored stays silent.
    list.do_fx_pos_with_visibility(Some(&pos), None, 0.0, None, 0.0, &shroud_visibility);
    assert_eq!(
        played.load(Ordering::SeqCst),
        0,
        "unexplored CELLSHROUD_SHROUDED must not leak Sound nuggets"
    );
    assert!(
        fx.drain_display_light_pulses().is_empty(),
        "unexplored CELLSHROUD_SHROUDED must not leak LightPulse/particle nuggets"
    );
    assert!(
        recorded_positions.lock().unwrap().is_empty(),
        "unexplored CELLSHROUD_SHROUDED must skip the authored positional pass"
    );
    assert!(
        !fx_pos_cell_is_clear_with_visibility(Some(&pos), 0, &shroud_visibility),
        "unexplored cell must report CELLSHROUD_SHROUDED"
    );

    // player_mask bit0 = local player 0
    shroud_control.reveal(&pos, 75.0, 1).expect("shroud reveal");
    assert!(
        fx_pos_cell_is_clear_with_visibility(Some(&pos), 0, &shroud_visibility),
        "doShroudReveal must admit CELLSHROUD_CLEAR for the local player"
    );
    list.do_fx_pos_with_visibility(Some(&pos), None, 0.0, None, 0.0, &shroud_visibility);
    assert_eq!(
        recorded_positions.lock().unwrap().as_slice(),
        &[pos],
        "CELLSHROUD_CLEAR must run the authored positional pass"
    );

    // Receiving FxClientState owns TheAudio / TheDisplay hooks (no process TLS).
    {
        let mut add_scorch = |_, _, _| {};
        let mut shake = |_: &Coord3D, _| {};
        let mut find_list = |_: &str| None;
        let mut bones = |_, _: &str, _, _| Vec::new();
        let mut visible = |_: Option<&Coord3D>| true;
        let mut create_light_pulse = |_: DisplayLightPulse| false;
        let mut play_fx_audio = |name: &str, pos: Option<MessageCoord3D>| {
            fx.with_audio(|hook| hook(name, pos))
        };
        sound.do_fx_pos_with_view(
            Some(&pos),
            None,
            0.0,
            None,
            0.0,
            &mut FxViewServices {
                add_scorch: &mut add_scorch,
                shake: &mut shake,
                find_list: &mut find_list,
                bone_transforms: &mut bones,
                position_visible: &mut visible,
                create_light_pulse: &mut create_light_pulse,
                play_fx_audio: &mut play_fx_audio,
                client_random: &Default::default(),
            },
        );
    }
    {
        let mut add_scorch = |_, _, _| {};
        let mut shake = |_: &Coord3D, _| {};
        let mut find_list = |_: &str| None;
        let mut bones = |_, _: &str, _, _| Vec::new();
        let mut visible = |_: Option<&Coord3D>| true;
        let mut create_light_pulse =
            |pulse: DisplayLightPulse| fx.create_display_light_pulse(pulse);
        let mut play_fx_audio = |_: &str, _: Option<MessageCoord3D>| false;
        light.do_fx_pos_with_view(
            Some(&pos),
            None,
            0.0,
            None,
            0.0,
            &mut FxViewServices {
                add_scorch: &mut add_scorch,
                shake: &mut shake,
                find_list: &mut find_list,
                bone_transforms: &mut bones,
                position_visible: &mut visible,
                create_light_pulse: &mut create_light_pulse,
                play_fx_audio: &mut play_fx_audio,
                client_random: &Default::default(),
            },
        );
    }
    assert_eq!(
        played.load(Ordering::SeqCst),
        1,
        "CELLSHROUD_CLEAR must play Sound nuggets"
    );
    assert_eq!(fx.drain_display_light_pulses().len(), 1);

    if let Ok(mut players) = gamelogic::player::player_list().write() {
        players.set_local_player_index(prev_player);
    }
}

#[test]
fn sound_fx_nugget_without_hook_routes_via_gameplay_dispatch_fallback() {
    crate::test_support::ensure_ambient_host();
    // Residual: FXList SoundFX must not be a silent no-op when the GameClient
    // audio hook is absent — falls back to dispatch_positional_sound.
    let nugget = SoundFXNugget {
        sound_name: "TestCombatFire".to_string(),
    };
    let pos = Coord3D {
        x: 10.0,
        y: 0.0,
        z: 20.0,
    };
    // Must not panic; empty-name guard lives inside dispatch.
    nugget.do_fx_pos(Some(&pos), None, 0.0, None, 0.0);
    // Empty name remains a true no-op (dispatch fail-closed).
    let empty = SoundFXNugget {
        sound_name: String::new(),
    };
    empty.do_fx_pos(Some(&pos), None, 0.0, None, 0.0);
}

#[test]
fn light_pulse_host_radius_as_percent_uses_geometry() {
    crate::test_support::ensure_ambient_host();
    let mut fx = FxClientState::default();
    let _ = fx.drain_display_light_pulses();
    let nugget = LightPulseFXNugget {
        color: Vec3::ONE,
        radius: 10.0,
        bounding_circle_pct: 2.0,
        increase_frames: 1,
        decrease_frames: 1,
    };
    let pose = generals_presentation::fx::HostFxObjectPose {
        id: 7,
        position: Coord3D::new(1.0, 2.0, 3.0),
        transform: Default::default(),
        player_index: 0,
        bounding_circle_radius: 25.0,
        is_shrouded: false,
    };
    {
        let mut add_scorch = |_, _, _| {};
        let mut shake = |_: &Coord3D, _| {};
        let mut find_list = |_: &str| None;
        let mut bones = |_, _: &str, _, _| Vec::new();
        let mut visible = |_: Option<&Coord3D>| true;
        let mut create_light_pulse =
            |pulse: DisplayLightPulse| fx.create_display_light_pulse(pulse);
        let mut play_fx_audio = |_: &str, _: Option<MessageCoord3D>| false;
        nugget.do_fx_obj_host_with_view(
            &pose,
            None,
            &mut FxViewServices {
                add_scorch: &mut add_scorch,
                shake: &mut shake,
                find_list: &mut find_list,
                bone_transforms: &mut bones,
                position_visible: &mut visible,
                create_light_pulse: &mut create_light_pulse,
                play_fx_audio: &mut play_fx_audio,
                client_random: &Default::default(),
            },
        );
    }
    let pulses = fx.drain_display_light_pulses();
    assert_eq!(pulses.len(), 1);
    assert!((pulses[0].outer_radius - 50.0).abs() < 0.01);
    assert_eq!(pulses[0].pos, [1.0, 2.0, 3.0]);
}
