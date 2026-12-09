//! Actual authored RadarUpdate factory + driving scheduler owner contracts.
//! RadarUpdate.cpp:57–111 preserves drawable-before-extension, strict deadline,
//! complete-before-draw, zero sentinel and repeated-extension continuation.
use super::*;
use crate::common::{ModelConditionFlags, ObjectStatusMaskType, Thing, UpgradeMaskType};
use crate::helpers::TheThingFactory;
use crate::object::behavior::radar_update::RadarUpdateModule;
use crate::object::drawable::{Drawable, DrawableType};
use crate::system::game_logic::GameLogic;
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




