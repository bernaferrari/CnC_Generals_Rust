//! Regression coverage for world-pinned object resolution in the legacy
//! FXList ID-entry compatibility path.

use super::*;
use gamelogic::common::DefaultThingTemplate;
use generals_presentation::fx::HostFxObjectPose;
use generals_sim::object::ObjectStatusMaskType;
use std::sync::mpsc;

#[test]
fn bound_object_sound_keeps_the_callers_published_common_owner() {
    use game_engine::common::audio::audio_event_rts::{
        AudioEventInfo, Coord3D as AudioCoord3D, ST_PLAYER, ST_SHROUDED, ST_WORLD,
    };
    use game_engine::common::audio::game_audio::{
        AudioLocalityRelationship, AudioLocalityResolver, AudioManager,
    };
    use game_engine::common::audio::game_sounds::AudioShroudResolver;
    use game_engine::common::common_services::{CommonServices, common_services};
    use gamelogic::system::engine_stores::{new_world_services, with_world_services};

    struct ObserveLocality {
        seen: mpsc::Sender<Arc<CommonServices>>,
    }
    impl AudioLocalityResolver for ObserveLocality {
        fn get_local_player_index(&self) -> Option<i32> {
            self.seen.send(common_services()).unwrap();
            Some(1)
        }
        fn is_player_active(&self, _: i32) -> bool {
            true
        }
        fn player_exists(&self, _: i32) -> bool {
            true
        }
        fn has_default_team(&self, _: i32) -> bool {
            true
        }
        fn get_relationship_to_local_team(&self, _: i32, _: i32) -> AudioLocalityRelationship {
            AudioLocalityRelationship::Allies
        }
    }

    struct ObserveShroud {
        checked: mpsc::Sender<(Arc<CommonServices>, AudioCoord3D)>,
    }
    impl AudioShroudResolver for ObserveShroud {
        fn is_position_visible_to_local_player(&self, position: &AudioCoord3D) -> bool {
            self.checked.send((common_services(), *position)).unwrap();
            true
        }
    }

    const SOUND: &str = "BoundObjectSound";
    let owner = new_world_services();
    let peer = new_world_services();
    let (seen, observations) = mpsc::channel();
    let (checked, shroud_checks) = mpsc::channel();
    *owner.common().system.audio_shroud_resolver.lock().unwrap() =
        Some(Arc::new(ObserveShroud { checked }));
    *owner
        .common()
        .system
        .audio_locality_resolver
        .lock()
        .unwrap() = Some(Arc::new(ObserveLocality { seen }));
    let audio = with_world_services(&owner, || {
        let mut audio = AudioManager::new();
        audio.init();
        audio.register_audio_event_info(AudioEventInfo {
            audio_name: SOUND.into(),
            sounds: vec!["bound_object_sound".into()],
            type_field: ST_PLAYER | ST_SHROUDED | ST_WORLD,
            max_distance: 50.,
            ..Default::default()
        });
        Arc::new(Mutex::new(audio))
    });
    *owner.common().system.the_audio.lock().unwrap() = Some(audio.clone());

    let mut list = FXList::new();
    list.add_fx_nugget(Box::new(SoundFXNugget {
        sound_name: SOUND.into(),
    }));
    let position = Coord3D::new(4., 6., 12.);
    let pose = HostFxObjectPose {
        id: 1,
        position,
        transform: Matrix3D::from_translation(position),
        player_index: 1,
        bounding_circle_radius: 5.,
        is_shrouded: false,
    };
    with_world_services(&peer, || {
        list.do_fx_obj_host_in_world(&pose, None, Some(&owner))
    });
    let observed = observations
        .try_recv()
        .expect("owner's locality resolver ran");
    assert!(Arc::ptr_eq(&observed, peer.common()));
    let (observed, shroud_position) = shroud_checks
        .try_recv()
        .expect("owner's shroud resolver ran");
    assert!(Arc::ptr_eq(&observed, peer.common()));
    let expected = AudioCoord3D::new(position.x, position.y, position.z);
    assert_eq!(shroud_position, expected);
    let audio = audio.lock().unwrap();
    let event = audio
        .pending_play_events()
        .next()
        .expect("sound on the receiving manager");
    assert_eq!(event.get_event_name(), SOUND);
    assert_eq!(event.get_player_index(), 1);
    assert_eq!(event.get_position(), Some(&expected));
    assert!(peer.common().system.the_audio.lock().unwrap().is_none());
}

#[derive(Debug, PartialEq)]
enum ResolutionObservation {
    Live {
        primary_template: String,
        primary_pos: Coord3D,
        secondary_template: String,
        secondary_pos: Coord3D,
    },
    Host {
        primary_pos: Coord3D,
        secondary_pos: Option<Coord3D>,
    },
}

struct ResolutionNugget(mpsc::Sender<ResolutionObservation>);

impl FXNugget for ResolutionNugget {
    fn do_fx_pos(
        &self,
        _: Option<&Coord3D>,
        _: Option<&Matrix3D>,
        _: f32,
        _: Option<&Coord3D>,
        _: f32,
    ) {
        panic!("object-resolution regression must retain the object route");
    }

    fn do_fx_obj(&self, primary: Option<&Object>, secondary: Option<&Object>) {
        let primary = primary.expect("live primary object");
        let secondary = secondary.expect("live secondary object");
        self.0
            .send(ResolutionObservation::Live {
                primary_template: primary.get_template().get_name().as_str().to_owned(),
                primary_pos: *primary.get_position(),
                secondary_template: secondary.get_template().get_name().as_str().to_owned(),
                secondary_pos: *secondary.get_position(),
            })
            .unwrap();
    }

    fn do_fx_obj_host(
        &self,
        primary: &HostFxObjectPose,
        secondary: Option<&HostFxObjectPose>,
    ) {
        self.0
            .send(ResolutionObservation::Host {
                primary_pos: primary.position,
                secondary_pos: secondary.map(|pose| pose.position),
            })
            .unwrap();
    }
}

fn install_resolution_fx(
    name: &str,
) -> (Arc<RwLock<FXListStore>>, mpsc::Receiver<ResolutionObservation>) {
    let (sender, receiver) = mpsc::channel();
    let mut fx = FXList::new();
    fx.add_fx_nugget(Box::new(ResolutionNugget(sender)));
    let catalog = Arc::new(RwLock::new(FXListStore::new()));
    catalog
        .write()
        .unwrap_or_else(|poison| poison.into_inner())
        .add_fx_list(name.into(), fx);
    (catalog, receiver)
}

fn live_object(id: u32, template: &str, position: Coord3D) -> Arc<RwLock<Object>> {
    let mut template_data = DefaultThingTemplate::new(template.into());
    // Visibility is intentionally neutralized: this regression isolates object
    // identity resolution, while partition/shroud behavior is covered elsewhere.
    template_data.add_kind_of(generals_sim::kind_of::classic::KindOf::AlwaysVisible);
    let object = Arc::new(RwLock::new(Object::new_raw(
        Arc::new(template_data),
        id,
        ObjectStatusMaskType::none(),
        None,
    )));
    object.write().unwrap().set_position(&position).unwrap();
    object
}

fn admit_object(world: &Arc<WorldServices>, object: &Arc<RwLock<Object>>) {
    gamelogic::system::engine_stores::with_world_services(world, || {
        gamelogic::helpers::TheGameLogic::register_object(Arc::clone(object)).unwrap();
    });
}

fn host_pose(id: u32, position: Coord3D) -> HostFxObjectPose {
    HostFxObjectPose {
        id,
        position,
        transform: Matrix3D::IDENTITY,
        player_index: 0,
        bounding_circle_radius: 10.0,
        is_shrouded: false,
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn receiving_world_resolves_live_objects_instead_of_foreign_active_world() {
    crate::test_support::ensure_ambient_host();
    const MARKER: &str = "GENERALS_FX_OBJECT_RESOLUTION_OWNER_CHILD";
    const TEST: &str = "fx_list::object_resolution_owner_tests::receiving_world_resolves_live_objects_instead_of_foreign_active_world";
    if std::env::var_os(MARKER).is_none() {
        super::borrowed_owner_tests::run_child(TEST, MARKER);
        return;
    }

    const PRIMARY_ID: u32 = 0x00F8_0B20;
    const SECONDARY_ID: u32 = 0x00F8_0B21;
    const FX: &str = "FX_ReceivingWorldLiveObjectResolution";
    let owner = gamelogic::system::engine_stores::new_world_services();
    owner.players().write().unwrap().set_local_player_index(0);
    let foreign = gamelogic::system::engine_stores::new_world_services();
    let owner_primary_pos = Coord3D::new(10.0, 20.0, 0.0);
    let owner_secondary_pos = Coord3D::new(30.0, 40.0, 0.0);
    let foreign_primary_pos = Coord3D::new(-10.0, -20.0, 0.0);
    let foreign_secondary_pos = Coord3D::new(-30.0, -40.0, 0.0);

    admit_object(
        &owner,
        &live_object(PRIMARY_ID, "FX_OwnerPrimary", owner_primary_pos),
    );
    admit_object(
        &owner,
        &live_object(SECONDARY_ID, "FX_OwnerSecondary", owner_secondary_pos),
    );
    admit_object(
        &foreign,
        &live_object(PRIMARY_ID, "FX_ForeignPrimary", foreign_primary_pos),
    );
    admit_object(
        &foreign,
        &live_object(SECONDARY_ID, "FX_ForeignSecondary", foreign_secondary_pos),
    );

    let (catalog, observations) = install_resolution_fx(FX);
    let manager = FXListManagerBridge::new_fixture(Some(&owner), owner.shroud_visibility(), catalog);
    let key = NameKeyGenerator::name_to_key_on(owner.common(), FX);
    // Neither the FX key nor the object IDs should resolve through the peer.
    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        assert!(NameKeyGenerator::key_to_name_on(foreign.common(), key).is_none());
        manager.do_fx_obj_with_source(key, PRIMARY_ID, Some(SECONDARY_ID));
    });

    let events: Vec<_> = observations.try_iter().collect();
    assert_eq!(
        events,
        vec![ResolutionObservation::Live {
            primary_template: "FX_OwnerPrimary".into(),
            primary_pos: owner_primary_pos,
            secondary_template: "FX_OwnerSecondary".into(),
            secondary_pos: owner_secondary_pos,
        }],
        "both primary and secondary live-object resolution must use the receiving world"
    );
}


struct PositionalNugget(mpsc::Sender<()>);

impl FXNugget for PositionalNugget {
    fn do_fx_pos(
        &self,
        _: Option<&Coord3D>,
        _: Option<&Matrix3D>,
        _: f32,
        _: Option<&Coord3D>,
        _: f32,
    ) {
        self.0.send(()).unwrap();
    }
}

fn install_positional_fx(name: &str) -> (Arc<RwLock<FXListStore>>, mpsc::Receiver<()>) {
    let (sender, receiver) = mpsc::channel();
    let mut fx = FXList::new();
    fx.add_fx_nugget(Box::new(PositionalNugget(sender)));
    let catalog = Arc::new(RwLock::new(FXListStore::new()));
    catalog
        .write()
        .unwrap_or_else(|poison| poison.into_inner())
        .add_fx_list(name.into(), fx);
    (catalog, receiver)
}

fn shrouded_positional_world(local_index: i32, reveal_mask: u32, pos: Coord3D) -> Arc<WorldServices> {
    let world = gamelogic::system::engine_stores::new_world_services();
    world
        .players()
        .write()
        .unwrap()
        .set_local_player_index(local_index);
    let shroud = world.shroud_control();
    shroud.init_grid(500.0, 500.0).expect("shroud grid");
    shroud.reveal(&pos, 75.0, reveal_mask).expect("shroud reveal");
    world
}

fn run_positional_fx_in_owner(
    catalog: &Arc<RwLock<FXListStore>>,
    fx_name: &str,
    owner: &Arc<WorldServices>,
    pos: &Coord3D,
) {
    let fx = catalog
        .read()
        .unwrap_or_else(|poison| poison.into_inner())
        .find_fx_list(fx_name)
        .expect("positional fx");
    fx.do_fx_pos_with_visibility_in_world(
        Some(pos),
        None,
        0.0,
        None,
        0.0,
        &owner.shroud_visibility(),
        Some(owner),
    );
}

#[test]
fn fx_visibility_exact_world_uses_owner_local_player_with_foreign_active() {
    const FX: &str = "FX_OwnerLocalPlayerVisibility";
    let pos = Coord3D::new(100.0, 100.0, 0.0);
    // Owner viewer is player 1 (mask bit 1); the foreign active viewer is
    // player 0 and cannot see this cell. The legacy process-active read would
    // incorrectly suppress the owner-world FX.
    let owner = shrouded_positional_world(1, 0b10, pos);
    let foreign = shrouded_positional_world(0, 0b01, pos);
    let (catalog, observations) = install_positional_fx(FX);

    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        run_positional_fx_in_owner(&catalog, FX, &owner, &pos);
    });

    assert_eq!(
        observations.try_iter().count(),
        1,
        "world-bound positional FX must use the owner world's local-player index"
    );
}

#[test]
fn fx_visibility_exact_world_empty_owner_roster_fails_closed() {
    const FX: &str = "FX_EmptyOwnerLocalPlayerVisibility";
    let pos = Coord3D::new(100.0, 100.0, 0.0);
    // The cell is clear for player 0 and the foreign active viewer is player 0,
    // but the authoritative owner roster has no valid local player. C++'s
    // invalid-viewer shroud result is fail-closed.
    let owner = shrouded_positional_world(-1, 0b01, pos);
    let foreign = shrouded_positional_world(0, 0b01, pos);
    let (catalog, observations) = install_positional_fx(FX);

    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        run_positional_fx_in_owner(&catalog, FX, &owner, &pos);
    });

    assert_eq!(
        observations.try_iter().count(),
        0,
        "an empty/invalid owner roster must not inherit the foreign active viewer"
    );
}

#[test]
fn receiving_world_resolves_host_poses_instead_of_foreign_active_world() {
    crate::test_support::ensure_ambient_host();
    const PRIMARY_ID: u32 = 0x00F8_0B22;
    const SECONDARY_ID: u32 = 0x00F8_0B23;
    const FX: &str = "FX_ReceivingWorldHostPoseResolution";

    let owner = gamelogic::system::engine_stores::new_world_services();
    let foreign = gamelogic::system::engine_stores::new_world_services();
    let owner_primary_pos = Coord3D::new(110.0, 120.0, 0.0);
    let owner_secondary_pos = Coord3D::new(130.0, 140.0, 0.0);
    let foreign_primary_pos = Coord3D::new(-110.0, -120.0, 0.0);
    let foreign_secondary_pos = Coord3D::new(-130.0, -140.0, 0.0);
    gamelogic::helpers::set_host_fx_object_pose_on(
        &owner,
        host_pose(PRIMARY_ID, owner_primary_pos),
    );
    gamelogic::helpers::set_host_fx_object_pose_on(
        &owner,
        host_pose(SECONDARY_ID, owner_secondary_pos),
    );
    gamelogic::helpers::set_host_fx_object_pose_on(
        &foreign,
        host_pose(PRIMARY_ID, foreign_primary_pos),
    );
    gamelogic::helpers::set_host_fx_object_pose_on(
        &foreign,
        host_pose(SECONDARY_ID, foreign_secondary_pos),
    );

    let (catalog, observations) = install_resolution_fx(FX);
    // No live objects are admitted for these IDs. The fallback host-pose
    // resolution must still read the receiving world's publication map rather
    // than the active foreign world's map.
    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        let fx = catalog
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .find_fx_list(FX)
            .unwrap();
        assert!(do_resolved_fx_obj_in_world(
            &fx,
            Some(PRIMARY_ID),
            Some(SECONDARY_ID),
            None,
            Some(&owner),
        ));
    });

    let events: Vec<_> = observations.try_iter().collect();
    assert_eq!(
        events,
        vec![ResolutionObservation::Host {
            primary_pos: owner_primary_pos,
            secondary_pos: Some(owner_secondary_pos),
        }],
        "both primary and secondary host-pose resolution must use the receiving world"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn world_registered_damage_fx_runtime_resolves_receiving_world_live_objects() {
    crate::test_support::ensure_ambient_host();
    const MARKER: &str = "GENERALS_FX_DAMAGE_RUNTIME_OWNER_CHILD";
    const TEST: &str = "fx_list::object_resolution_owner_tests::world_registered_damage_fx_runtime_resolves_receiving_world_live_objects";
    if std::env::var_os(MARKER).is_none() {
        super::borrowed_owner_tests::run_child(TEST, MARKER);
        return;
    }

    const PRIMARY_ID: u32 = 0x00F8_0B30;
    const SECONDARY_ID: u32 = 0x00F8_0B31;
    const FX: &str = "FX_WorldRegisteredDamageRuntimeResolution";
    let owner = gamelogic::system::engine_stores::new_world_services();
    let foreign = gamelogic::system::engine_stores::new_world_services();
    let owner_primary_pos = Coord3D::new(50.0, 60.0, 0.0);
    let owner_secondary_pos = Coord3D::new(70.0, 80.0, 0.0);
    let foreign_primary_pos = Coord3D::new(-50.0, -60.0, 0.0);
    let foreign_secondary_pos = Coord3D::new(-70.0, -80.0, 0.0);

    gamelogic::helpers::set_host_fx_object_pose_on(
        &owner,
        host_pose(PRIMARY_ID, owner_primary_pos),
    );
    gamelogic::helpers::set_host_fx_object_pose_on(
        &owner,
        host_pose(SECONDARY_ID, owner_secondary_pos),
    );
    gamelogic::helpers::set_host_fx_object_pose_on(
        &foreign,
        host_pose(PRIMARY_ID, foreign_primary_pos),
    );
    gamelogic::helpers::set_host_fx_object_pose_on(
        &foreign,
        host_pose(SECONDARY_ID, foreign_secondary_pos),
    );

    let (catalog, observations) = install_resolution_fx(FX);
    FXListManagerBridge::new_fixture(Some(&owner), owner.shroud_visibility(), catalog).install(&owner);
    let runtime = owner
        .common()
        .system
        .fx_list_obj_runtime
        .read()
        .unwrap()
        .clone()
        .expect("receiving world DamageFX runtime");
    // The foreign world is deliberately active when the owner's Common runtime
    // entry is invoked. The runtime object itself must carry the receiving
    // world instead of falling through to the process-active pose registry.
    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        assert!(game_engine::common::ini::FxListObjRuntime::do_fx_obj(
            runtime.as_ref(),
            FX,
            Some(PRIMARY_ID),
            Some(SECONDARY_ID),
        ));
    });

    let events: Vec<_> = observations.try_iter().collect();
    assert_eq!(
        events,
        vec![ResolutionObservation::Host {
            primary_pos: owner_primary_pos,
            secondary_pos: Some(owner_secondary_pos),
        }],
        "world-registered DamageFX runtime must resolve both poses in its receiving world"
    );
}

#[test]
fn bound_fx_manager_uses_the_receiving_authored_catalog() {
    use game_engine::common::audio::gameplay_audio_dispatch::GameplayAudioDispatch;
    use game_engine::common::ini::ini_fx_list::{FXList as Definition, FXNugget as Rule};

    #[derive(Default)]
    struct Sounds(Mutex<Vec<(String, [f32; 3])>>);
    impl GameplayAudioDispatch for Sounds {
        fn play_positional_sound(&self, name: &str, x: f32, y: f32, z: f32) {
            self.0.lock().unwrap().push((name.into(), [x, y, z]));
        }
        fn play_2d_sound(&self, _: &str) {}
    }

    const NAME: &str = "FX_BoundCatalog";
    let position = Coord3D::new(100., 125., 17.);
    let owner = shrouded_positional_world(1, 0b10, position);
    let peer = shrouded_positional_world(1, 0b10, position);
    let owner_sounds = Arc::new(Sounds::default());
    let peer_sounds = Arc::new(Sounds::default());
    *owner.common().system.gameplay_audio_dispatch.lock().unwrap() = Some(owner_sounds.clone());
    *peer.common().system.gameplay_audio_dispatch.lock().unwrap() = Some(peer_sounds.clone());

    let install = |world: &WorldServices, sound: &str| {
        let mut definition = Definition::new(NAME.into());
        definition.add_nugget(Rule::Sound { name: sound.into() });
        world.common().ini.fx_list.write().add_fx_list(definition);
    };
    install(&owner, "FirstOwnerSound");
    install(&peer, "PeerSound");
    register_fx_list_manager_bridge_for_world(&owner);
    let manager = gamelogic::helpers::fx_list_manager_on(&owner).unwrap();
    let key = NameKeyGenerator::name_to_key_on(owner.common(), NAME);
    gamelogic::system::engine_stores::with_world_services(&peer, || {
        manager.do_fx_pos(key, &position, None);
        install(&owner, "ReplacementOwnerSound");
        manager.do_fx_pos(key, &position, None);
    });

    assert_eq!(
        *owner_sounds.0.lock().unwrap(),
        vec![
            ("FirstOwnerSound".into(), [100., 125., 17.]),
            ("ReplacementOwnerSound".into(), [100., 125., 17.]),
        ]
    );
    assert!(peer_sounds.0.lock().unwrap().is_empty());
}

#[test]
fn native_client_binding_leaves_the_fx_bridge_to_standalone_core() {
    let world = gamelogic::system::engine_stores::new_world_services();
    let handle = gamelogic::helpers::ClientVisualHandle::new(Arc::clone(&world));
    let mut client = crate::core::GameClient::new_with_input_authority(
        crate::core::game_client::ClientInputAuthority::NativeHosted,
    )
    .unwrap();
    client.bind_visual_world(handle);
    assert!(gamelogic::helpers::fx_list_manager_on(&world).is_none());
    assert!(world.common().system.fx_list_obj_runtime.read().unwrap().is_none());
}
