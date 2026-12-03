//! Actual authored RadarUpdate factory + driving scheduler owner contracts.
//! RadarUpdate.cpp:57–111 preserves drawable-before-extension, strict deadline,
//! complete-before-draw, zero sentinel and repeated-extension continuation.
use super::*;
use crate::common::{ModelConditionFlags, ObjectStatusMaskType, Thing, UpgradeMaskType};
use crate::helpers::TheThingFactory;
use crate::object::behavior::radar_update::RadarUpdateModule;
use crate::object::drawable::{Drawable, DrawableType};
use crate::system::game_logic::GameLogic;
use game_engine::common::system::xfer_load::XferLoad;
use game_engine::common::system::xfer_save::XferSave;
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::thing_factory::{ensure_thing_factory_exists, get_thing_factory};
use std::io::Cursor;

/// Upgrade and Object definitions live in each engine's own UpgradeCenter and
/// ThingFactory (C++ INI load into TheUpgradeCenter / TheThingFactory per
/// GameEngine), so every published world authors them for itself.
fn authored_definitions() -> (
    Arc<dyn crate::common::ThingTemplate>,
    Arc<crate::upgrade::UpgradeTemplate>,
) {
    authored_definitions_for("OwnedRadarScheduledFixture", "INERT")
}

fn authored_definitions_for(
    name: &str,
    kind_of: &str,
) -> (Arc<dyn crate::common::ThingTemplate>, Arc<crate::upgrade::UpgradeTemplate>) {
    assert!(ensure_thing_factory_exists());
    crate::upgrade::center::with_upgrade_center_mut(|center| {
        if center.find_upgrade("Upgrade_OwnedRadarTrigger").is_none() {
            center.new_upgrade(AsciiString::from("Upgrade_OwnedRadarTrigger"));
        }
    });
    if game_engine::common::thing::module_factory::get_module_factory()
        .unwrap()
        .is_none()
    {
        game_engine::common::thing::module_factory::init_module_factory().unwrap();
    }
    crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();
    if TheThingFactory::find_template(name).is_none() {
        let source = format!(
            "Object {name}\n KindOf = {kind_of}\n Behavior = RadarUpdate OwnedRadar\n RadarExtendTime = 1s\n End\n Behavior = ProductionUpdate OwnedProduction\n End\n Behavior = RadarUpgrade OwnedRadarGrant\n TriggeredBy = Upgrade_OwnedRadarTrigger\n DisableProof = Yes\n End\nEnd\n"
        );
        assert_eq!(get_thing_factory().unwrap().as_mut().unwrap().load_ini_text(&source), 1);
    }
    let template = TheThingFactory::find_template(name).unwrap();
    let upgrade = crate::upgrade::center::with_upgrade_center(|center| center.find_upgrade("Upgrade_OwnedRadarTrigger").unwrap());
    (template, upgrade)
}

fn authored_owner() -> (Arc<RwLock<Object>>, Arc<crate::object::ModuleEntry>) {
    authored_owner_from(authored_definitions().0)
}

fn authored_owner_from(
    template: Arc<dyn crate::common::ThingTemplate>,
) -> (Arc<RwLock<Object>>, Arc<crate::object::ModuleEntry>) {
    let mut team = crate::team::Team::new(AsciiString::from("OwnedRadarTeam"), 0x7A3F_2001);
    team.set_controlling_player_id(Some(7));
    let owned_team = Arc::new(RwLock::new(team));
    let owner = Arc::new(RwLock::new(Object::new_raw(
        template.clone(),
        0x7A3F_0001,
        ObjectStatusMaskType::NONE,
        Some(Arc::clone(&owned_team)),
    )));
    {
        let object = owner.read().unwrap();
        assert!(Arc::ptr_eq(&object.get_team().unwrap(), &owned_team));
        assert_eq!(object.get_controlling_player_id(), Some(7));
    }
    Object::init_modules_with_harness_catalog_for_test(&owner, template.as_ref()).unwrap();
    owner
        .write()
        .unwrap()
        .set_drawable(Some(Arc::new(RwLock::new(Drawable::new(
            0x7A3F_1001,
            0x7A3F_0001,
            String::new(),
            DrawableType::Static,
        )))));
    let entry = owner
        .read()
        .unwrap()
        .find_module_by_name("RadarUpdate")
        .unwrap();
    entry.with_module(|module| {
        assert!(
            module.as_any().is::<RadarUpdateModule>(),
            "actual factory must install live inert radar state without registry admission"
        );
    });
    (owner, entry)
}

fn bytes(entry: &crate::object::ModuleEntry) -> Vec<u8> {
    let mut bytes = Vec::new();
    entry.with_module(|module| {
        module
            .xfer(&mut XferSave::new(Cursor::new(&mut bytes), 1))
            .unwrap()
    });
    bytes
}

#[test]
fn authored_radar_scheduler_completes_only_the_driving_same_id_owner() {
    let (a, entry_a) = authored_owner();
    let (b, entry_b) = authored_owner();
    let mut world_a = GameLogic::new();
    let mut world_b = GameLogic::new();
    world_a.admit_radar_owner_for_test(&a);
    world_b.admit_radar_owner_for_test(&b);
    a.write().unwrap().extend_radar_at(20);
    b.write().unwrap().extend_radar_at(50);
    let untouched_b = bytes(&entry_b);
    world_a.run_normal_updates_for_test(50);
    assert!(
        a.read()
            .unwrap()
            .get_drawable()
            .unwrap()
            .read()
            .unwrap()
            .get_model_conditions()
            .contains(ModelConditionFlags::RADAR_EXTENDING)
    );
    world_a.run_normal_updates_for_test(51);
    let flags = a
        .read()
        .unwrap()
        .get_drawable()
        .unwrap()
        .read()
        .unwrap()
        .get_model_conditions();
    assert!(!flags.contains(ModelConditionFlags::RADAR_EXTENDING));
    assert!(flags.contains(ModelConditionFlags::RADAR_UPGRADED));
    assert_eq!(bytes(&entry_b), untouched_b);
    assert!(
        b.read()
            .unwrap()
            .get_drawable()
            .unwrap()
            .read()
            .unwrap()
            .get_model_conditions()
            .contains(ModelConditionFlags::RADAR_EXTENDING)
    );
    let saved = bytes(&entry_a);
    assert_eq!(
        saved.len(),
        15,
        "C++ concrete + update/behavior/module versions and fields"
    );
    entry_b.with_module(|module| {
        module
            .xfer(&mut XferLoad::new(Cursor::new(saved), 1))
            .unwrap()
    });
    b.write().unwrap().extend_radar_at(80);
    world_b.run_normal_updates_for_test(200);
    assert!(
        b.read()
            .unwrap()
            .get_drawable()
            .unwrap()
            .read()
            .unwrap()
            .get_model_conditions()
            .contains(ModelConditionFlags::RADAR_EXTENDING),
        "repeated extension retains restored extendComplete"
    );
}

#[derive(Default)]
struct EdgeServices {
    quiet: bool,
    defeated: bool,
    in_logic: bool,
    frame: u32,
    events: Vec<(i32, bool)>,
}
impl crate::player::RadarEdgeServices for EdgeServices {
    fn has_single_player_been_defeated(&self, _: &Player) -> bool {
        self.defeated
    }
    fn client_quiet(&self) -> bool {
        self.quiet
    }
    fn in_logic_update(&self) -> bool {
        self.in_logic
    }
    fn frame(&self) -> u32 {
        self.frame
    }
    fn play_radar_edge(&mut self, index: i32, online: bool) {
        self.events.push((index, online));
    }
}

#[test]
fn authored_radar_grant_releases_entry_and_uses_explicit_same_index_player_and_clock() {
    let (a, radar_a) = authored_owner();
    let (b, radar_b) = authored_owner();
    let upgrade_a = a
        .read()
        .unwrap()
        .find_module_by_name("RadarUpgrade")
        .unwrap();
    let mask = UpgradeMaskType::from_bits_retain(authored_definitions().1.mask().bits());
    let mut player_a = Player::new(7);
    let player_b = Player::new(7);
    let mut services = EdgeServices {
        in_logic: true,
        frame: 20,
        ..Default::default()
    };
    let unchanged_b = bytes(&radar_b);
    a.write()
        .unwrap()
        .apply_upgrade_modules_with_radar(mask, &mut |owner, proof| {
            assert!(
                upgrade_a.module.try_lock().is_ok(),
                "grant releases exact upgrade entry before owner effects"
            );
            upgrade_a.with_module(|module| {
                assert!(
                    !module
                        .as_any()
                        .downcast_ref::<crate::object::upgrade::radar_upgrade::RadarUpgrade>()
                        .unwrap()
                        .is_applied()
                )
            });
            player_a.add_radar_owned(proof, &mut services);
            owner.extend_radar_at(services.frame);
        });
    assert_eq!(player_a.get_radar_count(), 1);
    assert_eq!(player_a.get_disable_proof_radar_count(), 1);
    assert_eq!(player_b.get_radar_count(), 0);
    assert_eq!(services.events, [(7, true)]);
    assert_eq!(bytes(&radar_b), unchanged_b);
    assert!(
        !b.read()
            .unwrap()
            .get_drawable()
            .unwrap()
            .read()
            .unwrap()
            .get_model_conditions()
            .contains(ModelConditionFlags::RADAR_EXTENDING)
    );
    let saved = bytes(&radar_a);
    assert_eq!(u32::from_le_bytes(saved[9..13].try_into().unwrap()), 50);
    a.write()
        .unwrap()
        .apply_upgrade_modules_with_radar(mask, &mut |_, _| {
            panic!("applied grant must not execute twice")
        });
}

#[test]
fn radar_owned_audio_edges_apply_all_cpp_gates_without_test_locks() {
    for gate in 0..5 {
        let mut player = Player::new(7);
        let mut services = EdgeServices {
            in_logic: true,
            frame: 1,
            ..Default::default()
        };
        match gate {
            0 => services.defeated = true,
            1 => player.set_player_dead(true),
            2 => services.quiet = true,
            3 => services.in_logic = false,
            _ => services.frame = 0,
        }
        player.add_radar_owned(false, &mut services);
        player.disable_radar_owned(&mut services);
        player.enable_radar_owned(&mut services);
        player.remove_radar_owned(false, &mut services);
        assert!(services.events.is_empty(), "gate {gate}");
    }
    let mut player = Player::new(7);
    let mut services = EdgeServices {
        in_logic: true,
        frame: 1,
        ..Default::default()
    };
    player.add_radar_owned(false, &mut services);
    player.add_radar_owned(true, &mut services);
    player.disable_radar_owned(&mut services); // DisableProof keeps availability.
    player.remove_radar_owned(true, &mut services);
    player.enable_radar_owned(&mut services);
    player.remove_radar_owned(false, &mut services);
    assert_eq!(
        services.events,
        [(7, true), (7, false), (7, true), (7, false)]
    );
}

#[test]
fn production_radar_upgrade_executor_uses_the_driving_store_and_preserves_grant_guards() {
        let _serial_test_lock = crate::test_sync::lock();
    let (a, radar_a) = authored_owner();
    let (b, radar_b) = authored_owner();
    let mut world_a = GameLogic::new();
    let mut world_b = GameLogic::new();
    world_a.admit_radar_owner_for_test(&a);
    world_b.admit_radar_owner_for_test(&b);
    world_a.run_normal_updates_for_test(20);
    let mut upgrade = authored_definitions().1.as_ref().clone();
    upgrade.set_upgrade_type(crate::upgrade::UpgradeType::Object);
    let mut player_a = Player::new(7);
    let mut wrong_player = Player::new(8);
    let player_b = Player::new(7);
    let mut services = EdgeServices {
        in_logic: true,
        frame: 20,
        ..Default::default()
    };
    let id = a.read().unwrap().get_id();
    let before_b = bytes(&radar_b);
    assert!(!world_a.complete_object_upgrade_owned(id, &upgrade, &mut wrong_player, &mut services));
    assert_eq!(
        a.read().unwrap().completed_upgrades(),
        UpgradeMaskType::empty()
    );
    a.write()
        .unwrap()
        .set_status(ObjectStatusMaskType::UNDER_CONSTRUCTION, true);
    assert!(world_a.complete_object_upgrade_owned(id, &upgrade, &mut player_a, &mut services));
    assert_eq!(
        player_a.get_radar_count(),
        0,
        "construction admits bit but blocks execution"
    );
    a.write()
        .unwrap()
        .clear_status(ObjectStatusMaskType::UNDER_CONSTRUCTION);
    assert!(world_a.complete_object_upgrade_owned(id, &upgrade, &mut player_a, &mut services));
    assert_eq!(player_a.get_radar_count(), 1);
    assert_eq!(player_b.get_radar_count(), 0);
    assert_eq!(bytes(&radar_b), before_b);
    assert_eq!(services.events, [(7, true)]);
    assert_eq!(
        u32::from_le_bytes(bytes(&radar_a)[9..13].try_into().unwrap()),
        50
    );
    assert!(world_a.complete_object_upgrade_owned(id, &upgrade, &mut player_a, &mut services));
    assert_eq!(
        player_a.get_radar_count(),
        1,
        "repeat production grant checks without adding twice"
    );
}

#[test]
fn authored_radar_load_restores_concrete_phase_and_keeps_wake_bits_and_wire() {
    let (_, entry) = authored_owner();
    let mut old = bytes(&entry);
    assert_eq!(old.len(), 15);
    let old_packed = (0x12345_u32 << 2) | 1;
    old[5..9].copy_from_slice(&old_packed.to_le_bytes());
    entry.with_module(|module| {
        module
            .xfer(&mut XferLoad::new(Cursor::new(old.clone()), 1))
            .unwrap()
    });
    let new = bytes(&entry);
    assert_eq!(new.len(), 15);
    assert_eq!(&new[..5], &old[..5]);
    assert_eq!(&new[9..], &old[9..]);
    assert_eq!(
        u32::from_le_bytes(new[5..9].try_into().unwrap()),
        (old_packed & !3) | 2
    );
    let mut crc = Vec::new();
    entry.with_module(|module| {
        module
            .crc(&mut XferSave::new(Cursor::new(&mut crc), 1))
            .unwrap()
    });
    assert!(
        crc.is_empty(),
        "RadarUpdate inherits empty CPP UpdateModule CRC"
    );
}

#[test]
fn installed_max_health_production_reacts_on_the_borrowed_loading_world() {
    #[cfg(not(target_arch = "wasm32"))]
    if !matches!(
        crate::test_process::run_bounded(
            concat!(
                module_path!(),
                "::installed_max_health_production_reacts_on_the_borrowed_loading_world"
            )
            .strip_prefix("gamelogic::")
            .unwrap(),
            "GENERALS_MAX_HEALTH_PRODUCTION_LOADING_CHILD",
        ),
        crate::test_process::TestProcess::Child,
    ) {
        return;
    }
    let _serial = crate::test_sync::lock();
    use crate::common::audio::TimeOfDay;
    use crate::system::engine_stores::{new_for_world, with_active_stores};
    use crate::system::game_logic::{OwnedUpgradeCompletionServices, get_game_logic};
    use game_engine::common::audio::game_audio::get_global_audio_manager;
    use game_engine::common::audio::{AudioEventInfo, AudioType, ST_PLAYER};
    use game_engine::common::thing::module_factory::{get_module_factory, init_module_factory};

    const UPGRADE: &str = "Upgrade_ProductionLoadingBody";
    const AMBIENT: &str = "ProductionHealthAmbient";
    let pending_ambient = || {
        get_global_audio_manager()
            .unwrap()
            .lock()
            .unwrap()
            .pending_play_request_count_for(AMBIENT)
    };
    let admit = || {
        assert!(ensure_thing_factory_exists());
        if get_module_factory().unwrap().is_none() {
            init_module_factory().unwrap();
        }
        crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();
        let mut ini = game_engine::common::ini::INI::new();
        crate::upgrade::center::with_upgrade_center_mut(|center| {
            ini.with_inline_source(
                "Upgrade Upgrade_ProductionLoadingBody\n Type = OBJECT\nEnd",
                |ini| {
                    ini.read_line()?;
                    center.parse_upgrade_definition(ini)
                },
            )
            .unwrap();
        });
        let source = "
            Object ProductionLoadingBody
                KindOf = STRUCTURE IMMOBILE
                Body = ActiveBody Health
                    MaxHealth = 100
                    InitialHealth = 100
                End
                Behavior = ProductionUpdate Producer
                End
                Behavior = MaxHealthUpgrade RaiseHealth
                    TriggeredBy = Upgrade_ProductionLoadingBody
                    AddMaxHealth = 50
                    ChangeType = FULLY_HEAL
                End
            End
        ";
        assert_eq!(
            get_thing_factory().unwrap().as_mut().unwrap().load_ini_text(source),
            1
        );
        let team = Arc::new(RwLock::new(crate::team::Team::new("BodyTeam".into(), 71)));
        team.write().unwrap().set_controlling_player_id(Some(0));
        let mut player = Player::new(0);
        player.set_default_team(Some(Arc::clone(&team)));
        player.add_power_production(1);
        let player = Arc::new(RwLock::new(player));
        let services = crate::system::engine_stores::active_services();
        {
            let mut players = services.players().write().unwrap();
            players.add_player(Arc::clone(&player));
            players.set_local_player_index(0);
        }
        crate::helpers::TheAudio::of(&services).install_resolvers();
        let ambient = AudioEventInfo {
            audio_name: AMBIENT.into(),
            sound_type: AudioType::SoundEffect,
            sound_type_field: AudioType::SoundEffect,
            type_field: ST_PLAYER,
            sounds: vec!["ProductionHealthAmbient.wav".into()],
            volume: 1.0,
            pitch_shift_min: 1.0,
            pitch_shift_max: 1.0,
            loop_count: 1,
            ..Default::default()
        };
        {
            let audio = get_global_audio_manager().unwrap();
            let mut audio = audio.lock().unwrap();
            audio.init();
            audio.register_audio_event_info(ambient.clone());
        }
        let template = TheThingFactory::find_template("ProductionLoadingBody").unwrap();
        let owner = TheThingFactory::get()
            .unwrap()
            .new_object_with_team_handle(template, team)
            .unwrap();
        let id = owner.read().unwrap().get_id();
        let drawable = Arc::new(RwLock::new(Drawable::new(
            210, id, String::new(), DrawableType::Static,
        )));
        owner.write().unwrap().set_drawable(Some(Arc::clone(&drawable)));
        let body = owner.read().unwrap().get_body_module().unwrap();
        body.lock().unwrap().set_initial_health(25).unwrap();
        assert_eq!(body.lock().unwrap().get_health(), 25.0);
        assert!(drawable.read().unwrap().get_model_conditions().intersects(
            ModelConditionFlags::DAMAGED | ModelConditionFlags::REALLYDAMAGED
        ));
        assert!(Arc::ptr_eq(
            &owner.read().unwrap().get_controlling_player().unwrap(),
            &player,
        ));
        {
            let owner = owner.read().unwrap();
            let mut drawable = drawable.write().unwrap();
            drawable.set_custom_sound_ambient_info(Arc::new(ambient));
            drawable.start_ambient_sound(&owner, TimeOfDay::Day);
        }
        assert!(pending_ambient() > 0);
        get_global_audio_manager()
            .unwrap()
            .lock()
            .unwrap()
            .remove_all_audio_requests();
        (owner, drawable, player)
    };

    let receiving_world = new_for_world();
    let peer_world = new_for_world();
    let (receiving, drawable, player) = with_active_stores(&receiving_world, admit);
    let (peer, peer_drawable, peer_player) = with_active_stores(&peer_world, admit);
    let id = receiving.read().unwrap().get_id();
    assert_eq!(peer.read().unwrap().get_id(), id);
    let peer_flags = peer_drawable.read().unwrap().get_model_conditions();
    let complete_upgrade = |player, loading_map| {
        let center = crate::upgrade::center::with_upgrade_center(Clone::clone);
        let mut scripts = crate::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
        let mut radar = EdgeServices::default();
        let mut players = crate::player::PlayerList::new();
        players.add_player(player);
        let mut services = OwnedUpgradeCompletionServices {
            players: &players,
            upgrades: &center,
            scripts: &mut scripts,
            radar: &mut radar,
            audio: &mut |_| {},
        };
        let logic = get_game_logic();
        let mut logic = logic.lock().unwrap();
        logic.set_loading_map(loading_map);
        logic
            .queue_object_upgrade_owned(id, UPGRADE.into(), 10, 1, 0)
            .unwrap();
        logic
            .update_with_upgrade_services(20, &mut services, || None)
            .unwrap();
        assert!(scripts.is_upgrade_complete(0, UPGRADE, false, id));
    };
    with_active_stores(&receiving_world, || {
        complete_upgrade(player, true);
        assert_eq!(pending_ambient(), 0);
    });
    assert_eq!(receiving.read().unwrap().get_health(), 150.0);
    assert_eq!(receiving.read().unwrap().get_max_health(), 150.0);
    assert!(!drawable.read().unwrap().get_model_conditions().intersects(
        ModelConditionFlags::DAMAGED | ModelConditionFlags::REALLYDAMAGED
    ));
    assert_eq!(peer.read().unwrap().get_health(), 25.0);
    assert_eq!(peer.read().unwrap().get_max_health(), 100.0);
    assert_eq!(peer_drawable.read().unwrap().get_model_conditions(), peer_flags);
    with_active_stores(&peer_world, || {
        assert_eq!(pending_ambient(), 0);
        complete_upgrade(peer_player, false);
        assert_eq!(pending_ambient(), 1);
    });
    assert_eq!(peer.read().unwrap().get_health(), 150.0);
    assert!(!peer_drawable.read().unwrap().get_model_conditions().intersects(
        ModelConditionFlags::DAMAGED | ModelConditionFlags::REALLYDAMAGED
    ));
}

#[test]
fn installed_production_completion_owns_grant_clock_notification_and_continuation() {
        let _serial_test_lock = crate::test_sync::lock();
    use crate::system::game_logic::OwnedUpgradeCompletionServices;
    let (a, radar_a) = authored_owner();
    let (b, radar_b) = authored_owner();
    let mut world_a = GameLogic::new();
    let mut world_b = GameLogic::new();
    world_a.admit_radar_owner_for_test(&a);
    world_b.admit_radar_owner_for_test(&b);
    let id = a.read().unwrap().get_id();
    let production = a
        .read()
        .unwrap()
        .find_module_by_name("ProductionUpdate")
        .unwrap();
    let untouched_b = bytes(&radar_b);
    let player_a = Arc::new(RwLock::new(Player::new(7)));
    // Energy.cpp:64 returns production when consumption is zero: a powered
    // facility is required for the one-frame production fixture.
    player_a.write().unwrap().add_power_production(1);
    let player_b = Player::new(7);
    let mut players = crate::player::PlayerList::new();
    players.add_player(Arc::clone(&player_a));
    let mut center = crate::upgrade::center::with_upgrade_center(Clone::clone);
    let mut ini = game_engine::common::ini::INI::new();
    ini.with_inline_source("Upgrade Upgrade_OwnedRadarTrigger\n Type = OBJECT\n ResearchSound = OwnedResearch\n UnitSpecificSound = OwnedUnitResearch\nEnd", |ini| {
        ini.read_line()?;
        center.parse_upgrade_definition(ini)
    }).unwrap();
    let mut scripts = crate::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    let mut edges = EdgeServices {
        in_logic: true,
        frame: 20,
        ..Default::default()
    };
    let mut sounds = Vec::new();
    let mut audio = |event: &crate::common::audio::AudioEventRts| {
        assert!(
            production.module.try_lock().is_ok(),
            "completion releases installed producer before audio"
        );
        sounds.push(event.get_event_name().to_string());
    };
    world_a
        .queue_object_upgrade_owned(id, "Upgrade_OwnedRadarTrigger".into(), 10, 1, 7)
        .unwrap();
    assert!(
        world_a
            .queue_object_upgrade_owned(id, "Upgrade_OwnedRadarTrigger".into(), 10, 1, 8)
            .is_err()
    );
    {
        let mut services = OwnedUpgradeCompletionServices {
            players: &players,
            upgrades: &center,
            scripts: &mut scripts,
            radar: &mut edges,
            audio: &mut audio,
        };
        world_a.run_owned_production_updates_for_test(20, &mut services);
    }
    assert_eq!(player_a.read().unwrap().get_radar_count(), 1);
    assert_eq!(player_b.get_radar_count(), 0);
    assert_eq!(bytes(&radar_b), untouched_b);
    assert_eq!(edges.events, [(7, true)]);
    assert!(scripts.is_upgrade_complete(7, "Upgrade_OwnedRadarTrigger", false, id));
    assert_eq!(sounds, ["OwnedResearch", "OwnedUnitResearch"]);
    assert_eq!(
        u32::from_le_bytes(bytes(&radar_a)[9..13].try_into().unwrap()),
        50
    );
    production.with_module(|module| {
        let production = module.as_any_mut().downcast_mut::<crate::object::production::production_update_complete::ProductionUpdateCompleteModule>().unwrap();
        assert!(production.behavior().current_production_name().is_none());
    });
    assert!(
        !a.read()
            .unwrap()
            .get_drawable()
            .unwrap()
            .read()
            .unwrap()
            .get_model_conditions()
            .contains(ModelConditionFlags::ACTIVELY_CONSTRUCTING)
    );
}

#[test]
fn installed_radar_capture_and_delete_use_exact_lifecycle_players_and_edge_order() {
        let _serial_test_lock = crate::test_sync::lock();
    let (a, _) = authored_owner();
    let (b, _) = authored_owner();
    let mut world = GameLogic::new();
    world.admit_radar_owner_for_test(&a);
    world.run_normal_updates_for_test(20);
    let id = a.read().unwrap().get_id();
    let upgrade_entry = a
        .read()
        .unwrap()
        .find_module_by_name("RadarUpgrade")
        .unwrap();
    let untouched_peer = b
        .read()
        .unwrap()
        .find_module_by_name("RadarUpgrade")
        .unwrap();
    let before_peer = bytes(&untouched_peer);
    let old = Arc::new(RwLock::new(Player::new(7)));
    let new = Arc::new(RwLock::new(Player::new(8)));
    let peer_old = Player::new(7);
    let peer_new = Player::new(8);
    let mut players = crate::player::PlayerList::new();
    players.add_player(Arc::clone(&old));
    players.add_player(Arc::clone(&new));
    struct LifecycleEdges {
        entry: Arc<crate::object::ModuleEntry>,
        events: Vec<(i32, bool)>,
    }
    impl crate::player::RadarEdgeServices for LifecycleEdges {
        fn has_single_player_been_defeated(&self, _: &Player) -> bool {
            false
        }
        fn client_quiet(&self) -> bool {
            false
        }
        fn in_logic_update(&self) -> bool {
            true
        }
        fn frame(&self) -> u32 {
            20
        }
        fn play_radar_edge(&mut self, index: i32, online: bool) {
            assert!(
                self.entry.module.try_lock().is_ok(),
                "lifecycle audio releases installed RadarUpgrade entry"
            );
            self.events.push((index, online));
        }
    }
    let mut edges = LifecycleEdges {
        entry: Arc::clone(&upgrade_entry),
        events: Vec::new(),
    };
    let mut upgrade = authored_definitions().1.as_ref().clone();
    upgrade.set_upgrade_type(crate::upgrade::UpgradeType::Object);
    assert!(world.complete_object_upgrade_owned(
        id,
        &upgrade,
        &mut old.write().unwrap(),
        &mut edges
    ));
    edges.events.clear();
    let mut destination = crate::team::Team::new("CapturedRadarTeam".into(), 0x7A3F_2002);
    destination.set_controlling_player_id(Some(8));
    let destination = Arc::new(RwLock::new(destination));
    world
        .capture_object_with_radar_services(
            id,
            Some(Arc::clone(&destination)),
            &players,
            &mut edges,
        )
        .unwrap();
    assert!(Arc::ptr_eq(
        &a.read().unwrap().get_team().unwrap(),
        &destination
    ));
    assert_eq!(old.read().unwrap().get_radar_count(), 0);
    assert_eq!(new.read().unwrap().get_radar_count(), 1);
    assert_eq!(edges.events, [(7, false), (8, true)]);
    assert_eq!(peer_old.get_radar_count(), 0);
    assert_eq!(peer_new.get_radar_count(), 0);
    assert_eq!(bytes(&untouched_peer), before_peer);
    upgrade_entry.with_module(|module| {
        assert!(
            module
                .as_any()
                .downcast_ref::<crate::object::upgrade::radar_upgrade::RadarUpgrade>()
                .unwrap()
                .is_applied()
        )
    });
    let saved_applied = bytes(&upgrade_entry);
    world.destroy_object_with_radar_services(id, &players, &mut edges);
    assert_eq!(new.read().unwrap().get_radar_count(), 0);
    assert_eq!(edges.events, [(7, false), (8, true), (8, false)]);
    upgrade_entry.with_module(|module| {
        assert!(
            !module
                .as_any()
                .downcast_ref::<crate::object::upgrade::radar_upgrade::RadarUpgrade>()
                .unwrap()
                .is_applied()
        )
    });
    assert_ne!(bytes(&upgrade_entry), saved_applied);
    assert!(a.read().unwrap().is_destroyed());
    assert!(!b.read().unwrap().is_destroyed());
    world.destroy_object_with_radar_services(id, &players, &mut edges);
    assert_eq!(
        edges.events.len(),
        3,
        "repeat destroy cannot remove radar twice"
    );
}

#[test]
fn installed_radar_disabled_lifecycle_keeps_cpp_executed_and_counts() {
        let _serial_test_lock = crate::test_sync::lock();
    let (owner, _) = authored_owner();
    let mut world = GameLogic::new();
    world.admit_radar_owner_for_test(&owner);
    let id = owner.read().unwrap().get_id();
    let old = Arc::new(RwLock::new(Player::new(7)));
    let new = Arc::new(RwLock::new(Player::new(8)));
    let mut players = crate::player::PlayerList::new();
    players.add_player(Arc::clone(&old));
    players.add_player(Arc::clone(&new));
    let mut edges = EdgeServices {
        in_logic: true,
        frame: 20,
        ..Default::default()
    };
    let mut upgrade = authored_definitions().1.as_ref().clone();
    upgrade.set_upgrade_type(crate::upgrade::UpgradeType::Object);
    world.complete_object_upgrade_owned(id, &upgrade, &mut old.write().unwrap(), &mut edges);
    edges.events.clear();
    owner
        .write()
        .unwrap()
        .disabled_mask
        .set_disabled(crate::common::DisabledType::DisabledScriptDisabled);
    let entry = owner
        .read()
        .unwrap()
        .find_module_by_name("RadarUpgrade")
        .unwrap();
    let before = bytes(&entry);
    let mut team = crate::team::Team::new("DisabledRadarDestination".into(), 0x7A3F_2003);
    team.set_controlling_player_id(Some(8));
    world
        .capture_object_with_radar_services(
            id,
            Some(Arc::new(RwLock::new(team))),
            &players,
            &mut edges,
        )
        .unwrap();
    world.destroy_object_with_radar_services(id, &players, &mut edges);
    assert_eq!(old.read().unwrap().get_radar_count(), 1);
    assert_eq!(new.read().unwrap().get_radar_count(), 0);
    assert_eq!(
        bytes(&entry),
        before,
        "CPP disabled onCapture/onDelete does not change executed"
    );
    assert!(edges.events.is_empty());
}

#[test]
fn dozer_completion_extends_the_authored_radar_at_the_structures_own_frame() {
    use crate::object::update::ai_update::dozer_ai_update::construction_callback_tests::complete_dozer_for_test;
    use crate::system::engine_stores::{EngineStores, new_for_world, with_active_stores};

    fn admit(
        world: &Arc<EngineStores>,
        frame: u64,
    ) -> (Arc<RwLock<Object>>, Arc<ModuleEntry>, Arc<RwLock<Player>>) {
        with_active_stores(world, || {
            let (template, upgrade) =
                authored_definitions_for("OwnedConstructionRadarFixture", "STRUCTURE IMMOBILE");
            let (structure, radar) = authored_owner_from(template);
            let player = Arc::new(RwLock::new(Player::new(7)));
            world.services().players().write().unwrap().add_player(Arc::clone(&player));
            world.ai().read().unwrap().pathfinder().unwrap().write().unwrap()
                .reset_with_size(40, 40);
            {
                let mut object = structure.write().unwrap();
                object.set_position(&crate::common::Coord3D::new(105., 105., 0.)).unwrap();
                object.set_construction_percent(0.);
            }
            {
                let mut logic = world.game_logic_mutex().lock().unwrap();
                logic.set_current_frame(frame);
                logic.register_object(Arc::clone(&structure)).unwrap();
            }
            structure.write().unwrap().give_upgrade(&upgrade);
            assert_eq!(player.read().unwrap().get_radar_count(), 0);
            (structure, radar, player)
        })
    }

    let _isolation = crate::object::registry::test_isolation_lock().lock().unwrap();
    let driving = new_for_world();
    let peer = new_for_world();
    let (structure, radar, player) = admit(&driving, 37);
    let (peer_structure, peer_radar, peer_player) = admit(&peer, 251);
    let id = structure.read().unwrap().get_id();
    assert_eq!(peer_structure.read().unwrap().get_id(), id);
    let unchanged_peer = bytes(&peer_radar);

    let builder = Arc::new(RwLock::new(Object::new_test(0x7A3F_0020, 100.)));
    with_active_stores(&peer, || complete_dozer_for_test(&builder, &structure, false));

    let deadline = u32::from_le_bytes(bytes(&radar)[9..13].try_into().unwrap());
    assert!(!structure.read().unwrap().is_under_construction());
    assert_eq!(player.read().unwrap().get_radar_count(), 1);
    assert_eq!(peer_player.read().unwrap().get_radar_count(), 0);
    assert_eq!(bytes(&peer_radar), unchanged_peer);
    for world in [&driving, &peer] {
        with_active_stores(world, || {
            let mut logic = world.game_logic_mutex().lock().unwrap();
            logic.destroy_object(id);
            logic.cleanup_dead_objects().unwrap();
        });
    }
    assert_eq!(deadline, 67, "RadarUpdate.cpp:60 uses its own frame plus RadarExtendTime");
}
