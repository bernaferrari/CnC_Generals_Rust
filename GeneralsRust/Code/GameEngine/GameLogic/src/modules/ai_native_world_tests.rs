//! Exercise the installed Core Enter machine against actual borrowed owners.
//! C++ AIStates.cpp Enter and OpenContain.cpp boarding are the behavior oracle.
use super::ai_native_world::{AiNativeServices, BorrowedAiWorld};
use crate::ai::{AiCommandParams, AiCommandType, CommandSourceType};
use crate::common::{Coord3D, DefaultThingTemplate, KindOf, TemplateModuleInfo, ThingTemplate};
use crate::modules::ai_world::AiWorld;
use crate::object::Object;
use crate::object::object_factory::{ObjectCreationFlags, ObjectFactory};
use crate::player::{Player, PlayerList};
use game_engine::common::audio::{AudioLocalityRelationship, AudioLocalityResolver, AudioManager};
use game_engine::common::thing::module::ModuleInterfaceType;
use std::sync::{Arc, RwLock};

struct EntryTemplate {
    base: DefaultThingTemplate,
    modules: Vec<TemplateModuleInfo>,
}
impl std::fmt::Debug for EntryTemplate {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EntryTemplate")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}
impl ThingTemplate for EntryTemplate {
    fn get_name(&self) -> &crate::common::AsciiString {
        self.base.get_name()
    }
    fn get_template_geometry_info(&self) -> crate::common::GeometryInfo {
        let radius = if self.base.is_kind_of(KindOf::Structure) {
            10.0
        } else {
            1.0
        };
        let mut geometry = self.base.get_template_geometry_info();
        geometry.set_bounds(crate::common::AABox {
            min: Coord3D::new(-radius, -radius, 0.0),
            max: Coord3D::new(radius, radius, 2.0),
        });
        geometry
    }
    fn get_template_geometry_type(&self) -> Option<game_engine::common::system::GeometryType> {
        Some(game_engine::common::system::GeometryType::Box)
    }
    fn calc_vision_range(&self) -> f32 {
        self.base.calc_vision_range()
    }
    fn calc_shroud_clearing_range(&self) -> f32 {
        self.base.calc_shroud_clearing_range()
    }
    fn is_kind_of(&self, kind: KindOf) -> bool {
        self.base.is_kind_of(kind)
    }
    fn get_build_time(&self) -> f32 {
        self.base.get_build_time()
    }
    fn get_energy_production(&self) -> crate::common::Int {
        self.base.get_energy_production()
    }
    fn get_energy_bonus(&self) -> crate::common::Int {
        self.base.get_energy_bonus()
    }
    fn get_raw_transport_slot_count(&self) -> u8 {
        1
    }
    fn get_behavior_module_info(&self) -> &[TemplateModuleInfo] {
        &self.modules
    }
    fn get_sound_move_loop(&self) -> game_engine::common::audio::AudioEventRts {
        self.base.get_sound_move_loop()
    }
}
fn infantry_template() -> Arc<dyn ThingTemplate> {
    let mut base = DefaultThingTemplate::new("NativeEnterInfantry".into());
    base.add_kind_of(KindOf::Infantry);
    let mut loco = crate::locomotor::LocomotorTemplate::new("NativeEnterGround".into());
    loco.surfaces = crate::locomotor::SURFACE_GROUND;
    loco.max_speed = 3.0;
    loco.acceleration = 0.1;
    crate::system::engine_stores::active_services().locomotor_store().register_template(loco);
    let mut data = crate::object::update::AIUpdateModuleData::default();
    data.set_locomotor_set_entries(
        crate::common::LocomotorSetType::Normal,
        vec!["NativeEnterGround".into()],
    );
    Arc::new(EntryTemplate {
        base,
        modules: vec![TemplateModuleInfo {
            name: "AIUpdateInterface".into(),
            module_tag: "NativeEnterAI".into(),
            data: game_engine::common::thing::module::ModuleDataHandle::new(data),
            interface_mask: ModuleInterfaceType::UPDATE,
        }],
    })
}
fn container_template() -> Arc<dyn ThingTemplate> {
    container_template_with_body(false)
}
fn container_template_with_body(with_body: bool) -> Arc<dyn ThingTemplate> {
    container_template_with_admission(with_body, true)
}
fn container_template_with_admission(
    with_body: bool,
    allow_enemies_inside: bool,
) -> Arc<dyn ThingTemplate> {
    let mut base = DefaultThingTemplate::new("NativeEnterOpen".into());
    base.add_kind_of(KindOf::Structure);
    let data = crate::object::contain::open_contain::OpenContainModuleData {
        contain_max: 2,
        number_of_exit_paths: 0,
        allow_inside_kind_of: KindOf::Infantry.cpp_mask(),
        allow_enemies_inside,
        ..Default::default()
    };
    let mut modules = vec![TemplateModuleInfo {
        name: "OpenContain".into(),
        module_tag: "NativeEnterCargo".into(),
        data: game_engine::common::thing::module::ModuleDataHandle::new(crate::contain_module_overrides::ContainModuleDataAdapter::new(data)),
        interface_mask: ModuleInterfaceType::CONTAIN,
    }];
    if with_body {
        let mut body = crate::object::body::active_body::ActiveBodyModuleData::default();
        body.max_health = 100.0;
        body.initial_health = 100.0;
        modules.push(TemplateModuleInfo {
            name: "ActiveBody".into(),
            module_tag: "NativeEnterTargetBody".into(),
            data: game_engine::common::thing::module::ModuleDataHandle::new(body),
            interface_mask: ModuleInterfaceType::BODY,
        });
    }
    Arc::new(EntryTemplate { base, modules })
}
fn transport_template() -> Arc<dyn ThingTemplate> {
    let mut base = DefaultThingTemplate::new("NativeEnterTransport".into());
    base.add_kind_of(KindOf::Structure);
    let data = crate::object::contain::transport_contain::TransportContainModuleData {
        slot_capacity: 2,
        base: crate::object::contain::open_contain::OpenContainModuleData {
            contain_max: 2,
            number_of_exit_paths: 0,
            allow_inside_kind_of: KindOf::Infantry.cpp_mask(),
            ..Default::default()
        },
        ..Default::default()
    };
    Arc::new(EntryTemplate {
        base,
        modules: vec![TemplateModuleInfo {
            name: "TransportContain".into(),
            module_tag: "NativeEnterTransportCargo".into(),
            data: game_engine::common::thing::module::ModuleDataHandle::new(crate::contain_module_overrides::ContainModuleDataAdapter::new(data)),
            interface_mask: ModuleInterfaceType::CONTAIN,
        }],
    })
}

fn garrison_template() -> Arc<dyn ThingTemplate> {
    crate::contain_module_overrides::ensure_module_overrides_installed()
        .expect("install module overrides");
    let mut base = DefaultThingTemplate::new("NativeEnterGarrison".into());
    base.add_kind_of(KindOf::Structure);
    let mut body = crate::object::body::active_body::ActiveBodyModuleData::default();
    body.max_health = 100.0;
    body.initial_health = 100.0;
    let mut garrison =
        crate::object::contain::garrison_contain::GarrisonContainModuleData::default();
    garrison.base.contain_max = 2;
    garrison.base.allow_allies_inside = true;
    garrison.base.allow_enemies_inside = false;
    garrison.base.allow_neutral_inside = false;
    Arc::new(EntryTemplate {
        base,
        modules: vec![
            TemplateModuleInfo {
                name: "ActiveBody".into(),
                module_tag: "NativeEnterGarrisonBody".into(),
                data: game_engine::common::thing::module::ModuleDataHandle::new(body),
                interface_mask: ModuleInterfaceType::BODY,
            },
            TemplateModuleInfo {
                name: "GarrisonContain".into(),
                module_tag: "NativeEnterGarrisonContain".into(),
                data: game_engine::common::thing::module::ModuleDataHandle::new(
                    crate::contain_module_overrides::ContainModuleDataAdapter::new(garrison),
                ),
                interface_mask: ModuleInterfaceType::CONTAIN,
            },
        ],
    })
}

/// Audio delivery reads this fixture's actual player list, never a singleton.
struct LocalPlayers<'a>(&'a PlayerList);
impl AudioLocalityResolver for LocalPlayers<'_> {
    fn get_local_player_index(&self) -> Option<i32> {
        Some(self.0.get_local_player_index())
    }
    fn is_player_active(&self, index: i32) -> bool {
        self.0
            .get_player(index)
            .is_some_and(|p| p.read().expect("player read lock").is_player_active())
    }
    fn player_exists(&self, index: i32) -> bool {
        self.0.get_player(index).is_some()
    }
    fn has_default_team(&self, index: i32) -> bool {
        self.0
            .get_player(index)
            .is_some_and(|p| p.read().expect("player read lock").get_default_team().is_some())
    }
    fn get_relationship_to_local_team(&self, source: i32, local: i32) -> AudioLocalityRelationship {
        if source == local {
            AudioLocalityRelationship::Allies
        } else {
            AudioLocalityRelationship::Neutral
        }
    }
}
struct PowerRadarTrace<'a> {
    frame: u32,
    edges: &'a mut Vec<(i32, bool, u32)>,
}

impl crate::player::RadarEdgeServices for PowerRadarTrace<'_> {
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
        self.frame
    }
    fn play_radar_edge(&mut self, player: i32, online: bool) {
        self.edges.push((player, online, self.frame));
    }
}

struct NativeMatch {
    weapon_store: crate::weapon::WeaponStore,
    historic_damage_limit: u32,
    physics_rules: crate::object::behavior::physics_update::PhysicsRules,
    radar: game_engine::common::system::radar::RadarSystem,
    power_radar_edges: Vec<(i32, bool, u32)>,
    death_notifications: Vec<super::ai_native_world::NativeDeathNotification>,
    ranks: crate::system::rank_info::RankInfoStore,
    deposit_sound: game_engine::common::audio::AudioEventRts,
    kill_awards: Vec<super::ai_native_world::NativeKillAwardEvent>,
    groups: Vec<Arc<RwLock<crate::ai::AiGroup>>>,
    scheduler: crate::system::game_logic::GameLogic,
    disposal: super::ai_native_world::owned_disposal::NativeDisposalState,
    teams: crate::team::TeamFactory,
    client_random: game_engine::common::random_value::RandomState,
    dirty_ui: Vec<u32>,
    idle_workers: crate::helpers::IdleWorkerEvents,
    factory: ObjectFactory,
    players: PlayerList,
    terrain: crate::terrain::TerrainLogic,
    pathfinder: crate::ai::Pathfinder,
    collision: crate::object::collide::collision_system::CollisionSystem,
    shroud: crate::system::shroud_manager::ShroudManager,
    spatial: crate::object_manager::ObjectManager,
    audio: AudioManager,
    random: Box<dyn game_engine::common::common_services::LogicRandom>,
    rules: crate::ai::AiData,
    bonuses: crate::weapon::WeaponBonusSet,
    triggers: Vec<u32>,
    terrain_moves: Vec<u32>,
    source: Arc<RwLock<Object>>,
    target: Arc<RwLock<Object>>,
}
impl NativeMatch {
    fn new(target_x: f32) -> Self {
        Self::with_container(target_x, container_template())
    }
    fn with_container(target_x: f32, template: Arc<dyn ThingTemplate>) -> Self {
        Self::with_target_owner(target_x, template, false)
    }
    fn with_target_owner(target_x: f32, template: Arc<dyn ThingTemplate>, hostile: bool) -> Self {
        Self::with_source_template(target_x, template, hostile, infantry_template())
    }
    fn with_source_template(
        target_x: f32,
        template: Arc<dyn ThingTemplate>,
        hostile: bool,
        source_template: Arc<dyn ThingTemplate>,
    ) -> Self {
        Self::with_source_at(
            Coord3D::new(target_x, 50.0, 0.0),
            template,
            hostile,
            source_template,
        )
    }
    fn with_source_at(
        target_position: Coord3D,
        template: Arc<dyn ThingTemplate>,
        hostile: bool,
        source_template: Arc<dyn ThingTemplate>,
    ) -> Self {
        let mut factory = ObjectFactory::new();
        let mut scheduler = crate::system::game_logic::GameLogic::new();
        let mut players = PlayerList::new();
        players.add_player(Arc::new(RwLock::new(Player::new(0))));
        players.set_local_player_index(0);
        let mut teams = crate::team::TeamFactory::new();
        let prototype = teams
            .init_team_owned(
                "NativeEnterTeam".into(),
                "Player0".into(),
                false,
                None,
                Some(0),
            )
            .expect("init native enter team");
        let team = teams
            .create_team_on_prototype_with_id(&prototype, 1)
            .expect("create native enter team");
        players
            .get_player(0)
            .expect("player 0 exists")
            .write()
            .expect("player 0 write lock")
            .set_default_team(Some(team.clone()));
        let target_team = if hostile {
            let enemy = Arc::new(RwLock::new(Player::new(1)));
            enemy
                .write()
                .expect("enemy player write lock")
                .set_player_relationship_by_index(0, crate::common::Relationship::Enemies);
            players
                .get_player(0)
                .expect("player 0 exists")
                .write()
                .expect("player 0 write lock")
                .set_player_relationship_by_index(1, crate::common::Relationship::Enemies);
            let prototype = teams
                .init_team_owned(
                    "NativeEnemyTeam".into(),
                    "Player1".into(),
                    false,
                    None,
                    Some(1),
                )
                .expect("init native enemy team");
            let enemy_team = teams
                .create_team_on_prototype_with_id(&prototype, 2)
                .expect("create native enemy team");
            enemy
                .write()
                .expect("enemy player write lock")
                .set_default_team(Some(enemy_team.clone()));
            players.add_player(enemy);
            enemy_team
        } else {
            team.clone()
        };
        // hq-2qedt.68: owned construction so bodies carry a BodyDefinitionCatalog
        // (C++ ActiveBody reads its module data at birth) and owned damage admits.
        let mut module_catalog = game_engine::common::thing::module_factory::ModuleFactory::new();
        crate::contain_module_overrides::register_native_module_overrides(&mut module_catalog)
            .expect("register native module overrides");
        for owner in [&source_template, &template] {
            for entry in owner.get_behavior_module_info() {
                module_catalog.add_module_internal(
                    None,
                    None,
                    game_engine::common::thing::module::ModuleType::Behavior,
                    &entry.name,
                    entry.interface_flags(),
                );
            }
        }
        let bodies = Arc::new(
            crate::object::body::active_body::BodyDefinitionCatalog::new(
                Some(&game_engine::common::global_data::GlobalData::default()),
                std::collections::HashMap::new(),
                std::collections::HashMap::new(),
            )
            .expect("build body definition catalog"),
        );
        let mut lookup =
            |name: &str| Ok(crate::system::engine_stores::active_services().locomotor_store().get_template(name));
        let source_id = factory
            .prepare_object_owned(
                &mut scheduler,
                source_template,
                Coord3D::new(50.0, 50.0, 0.0),
                Some(team.clone()),
                ObjectCreationFlags::empty(),
                &mut lookup,
                bodies.clone(),
                &module_catalog,
                Some(false),
            )
            .expect("prepare source object");
        let expects_containment = template
            .get_behavior_module_info()
            .iter()
            .any(|entry| entry.interface_mask.0 & ModuleInterfaceType::CONTAIN.0 != 0);
        let target_flags = if template
            .get_behavior_module_info()
            .iter()
            .any(|entry| entry.name.as_str() == "AIUpdateInterface")
        {
            ObjectCreationFlags::empty()
        } else {
            ObjectCreationFlags::NO_AI
        };
        let target_id = factory
            .prepare_object_owned(
                &mut scheduler,
                template,
                target_position,
                Some(Arc::clone(&target_team)),
                target_flags,
                &mut lookup,
                bodies,
                &module_catalog,
                Some(false),
            )
            .expect("prepare target object");
        team.write().expect("team write lock").add_member(source_id);
        target_team
            .write()
            .expect("target team write lock")
            .add_member(target_id);
        let source = factory
            .get_object(source_id)
            .expect("source object exists")
            .get_base_object()
            .expect("source base object exists");
        let target = factory
            .get_object(target_id)
            .expect("target object exists")
            .get_base_object()
            .expect("target base object exists");
        assert_eq!(
            source
                .read()
                .expect("source read lock")
                .controlling_player_id_from_pin()
                .expect("source controlling player pin"),
            Some(0)
        );
        assert_eq!(
            target
                .read()
                .expect("target read lock")
                .controlling_player_id_from_pin()
                .expect("target controlling player pin"),
            Some(if hostile { 1 } else { 0 })
        );
        assert!(
            source
                .read()
                .expect("source read lock")
                .get_ai_update_interface()
                .is_some()
        );
        assert_eq!(
            target
                .read()
                .expect("target read lock")
                .get_contain()
                .is_some(),
            expects_containment,
            "receiving target must install its actual authored containment interface"
        );
        // Preparation installs inert proxies. Admit their actual descriptors
        // and saved clocks, including derived AI classes, at this birth boundary.
        for owner in [&source, &target] {
            Object::admit_update_schedule_from_handle(owner, &mut scheduler)
                .expect("admit update schedule");
        }

        let mut terrain = crate::terrain::TerrainLogic::new();
        let mut map = crate::system::map_loader::MapData::new();
        map.width = 32;
        map.height = 32;
        // Parsed C++ HeightMapData supplies playable boundaries separately
        // from sample dimensions; Pathfinder sizes itself from that boundary.
        map.boundaries = vec![crate::common::ICoord2D::new(32, 32)];
        map.heightmap = vec![0; 32 * 32];
        assert!(terrain.load_map_geometry(map).is_empty());
        let mut pathfinder = crate::ai::Pathfinder::new();
        pathfinder.rebuild_from_terrain(&terrain);
        let mut shroud = crate::system::shroud_manager::ShroudManager::new();
        shroud.init_shroud_grid(320.0, 320.0);
        let mut collision = crate::object::collide::collision_system::CollisionSystem::new();
        collision
            .register_object(
                source_id,
                crate::object::collide::Coord3D::new(50.0, 50.0, 0.0),
                crate::object::collide::collision_geometry::GeometryInfo::new_sphere(1.0, true),
                None,
            )
            .expect("register source collision");
        Self {
            weapon_store: crate::weapon::WeaponStore::new(),
            historic_damage_limit: game_engine::common::global_data::GlobalData::default()
                .historic_damage_limit,
            physics_rules: crate::object::behavior::physics_update::PhysicsRules::from_global_data(
                &game_engine::common::global_data::GlobalData::default(),
            ),
            ranks: Default::default(),
            deposit_sound: Default::default(),
            kill_awards: Vec::new(),
            radar: Default::default(),
            power_radar_edges: Vec::new(),
            death_notifications: Vec::new(),
            groups: Vec::new(),
            scheduler,
            disposal: super::ai_native_world::owned_disposal::NativeDisposalState::new()
                .expect("create native disposal state"),
            teams,
            client_random: Default::default(),
            dirty_ui: Vec::new(),
            idle_workers: Default::default(),
            factory,
            players,
            terrain,
            pathfinder,
            collision,
            shroud,
            spatial: crate::object_manager::ObjectManager::new(),
            audio: AudioManager::new(),
            random: Box::new(game_engine::common::random_value::RandomState::default()),
            rules: Default::default(),
            bonuses: Default::default(),
            triggers: Vec::new(),
            terrain_moves: Vec::new(),
            source,
            target,
        }
    }
    fn operate<R>(&mut self, frame: u32, f: impl FnOnce(&mut BorrowedAiWorld<'_>) -> R) -> R {
        self.operate_with_current(frame, None, f)
    }
    fn operate_with_current<R>(
        &mut self,
        frame: u32,
        current_update: Option<game_engine::common::thing::update_module::UpdateModulePtr>,
        f: impl FnOnce(&mut BorrowedAiWorld<'_>) -> R,
    ) -> R {
        self.with_native_services(frame, |factory, players, services, scheduler| {
            f(&mut BorrowedAiWorld::new(factory, players, services, scheduler, current_update)
                .expect("construct borrowed AI world"))
        })
    }

    fn dispose_destroyed(&mut self, frame: u32) -> Result<usize, String> {
        self.with_native_services(frame, |factory, players, services, scheduler| {
            super::ai_native_world::owned_disposal::finish_native_destroyed_objects(
                factory, players, services, scheduler,
            )
        })
    }

    fn with_native_services<R>(
        &mut self,
        frame: u32,
        f: impl for<'a> FnOnce(
            &'a mut ObjectFactory,
            &'a crate::player::PlayerList,
            AiNativeServices<'a>,
            &'a mut crate::system::game_logic::GameLogic,
        ) -> R,
    ) -> R {
        let locality = LocalPlayers(&self.players);
        let mut radar_edges = PowerRadarTrace {
            frame,
            edges: &mut self.power_radar_edges,
        };
        let services = AiNativeServices {
            weapon_store: &mut self.weapon_store,
            historic_damage_limit: self.historic_damage_limit,
            physics_rules: self.physics_rules,
            radar: &mut self.radar,
            power: Some(super::ai_native_world::NativePowerServices {
                radar_edges: &mut radar_edges,
                misc_audio: None,
                special_power_uses_delay: true,
            }),
            death_notifications: &mut self.death_notifications,
            rank_info: &self.ranks,
            rank_level_limit: i32::MAX,
            money_deposit_sound: &self.deposit_sound,
            kill_award_events: &mut self.kill_awards,
            groups: &mut self.groups,
            disposal: Some(&mut self.disposal),
            teams: &self.teams,
            client_random: &mut self.client_random,
            dirty_ui_objects: &mut self.dirty_ui,
            idle_worker_events: &mut self.idle_workers,
            terrain: &self.terrain,
            pathfinder: &mut self.pathfinder,
            collision: &mut self.collision,
            shroud: &mut self.shroud,
            spatial_objects: &mut self.spatial,
            audio: &mut self.audio,
            audio_locality: &locality,
            random: &mut *self.random,
            rules: &self.rules,
            weapon_bonuses: &self.bonuses,
            changed_trigger_objects: &mut self.triggers,
            terrain_moved_objects: &mut self.terrain_moves,
            frame,
            unlook_persist_frames: 0,
            slow_death_scale: 1.0,
            gravity: crate::physics::GRAVITY,
            movement_penalty: crate::locomotor::BodyDamageType::ReallyDamaged,
        };
        f(&mut self.factory, &self.players, services, &mut self.scheduler)
    }
    fn issue_enter(&mut self, frame: u32) {
        let ai = self
            .source
            .read()
            .expect("source read lock")
            .get_ai_update_interface()
            .expect("source AI update interface");
        let target_id = self.target.read().expect("target read lock").get_id();
        let mut command = AiCommandParams::new(AiCommandType::Enter, CommandSourceType::FromAI);
        command.obj = Some(target_id);
        self.operate(frame, |world| {
            let mut ai = ai.lock().expect("AI mutex lock");
            if ai.get_current_state_id().is_none() {
                ai.execute_command_with_world(
                    &AiCommandParams::new(AiCommandType::Idle, CommandSourceType::FromAI),
                    world,
                )
                .expect("execute idle command");
            }
            ai.execute_command_with_world(&command, world)
                .expect("execute enter command")
        });
    }
}

#[test]
fn cave_admission_reads_the_driving_factory_world_not_the_retained_or_active_world() {
    use crate::object::contain::{CaveContain, CaveContainModuleData};
    use crate::system::engine_stores::{EngineStores, with_active_stores};
    use std::sync::Mutex;

    let first_stores = Arc::new(EngineStores::new_for_world());
    let peer_stores = Arc::new(EngineStores::new_for_world());
    for (stores, capacity) in [(&first_stores, 1), (&peer_stores, 0)] {
        let mut data = game_engine::common::ini::ini_game_data::GlobalData::new();
        data.max_tunnel_capacity = capacity;
        *stores
            .services()
            .common()
            .system
            .global_data
            .lock()
            .expect("global_data mutex lock") = Some(Arc::new(parking_lot::RwLock::new(data)));
    }

    let mut first = NativeMatch::new(50.0);
    let mut peer = NativeMatch::new(50.0);
    assert_eq!(
        first.target.read().expect("first target read lock").get_id(),
        peer.target.read().expect("peer target read lock").get_id()
    );
    first.scheduler = crate::system::game_logic::GameLogic::new_with_engine_stores(Arc::clone(&first_stores));
    peer.scheduler = crate::system::game_logic::GameLogic::new_with_engine_stores(Arc::clone(&peer_stores));
    first
        .scheduler
        .cave_system_mut()
        .register_new_cave(0)
        .expect("register first cave");
    peer.scheduler
        .cave_system_mut()
        .register_new_cave(0)
        .expect("register peer cave");
    for game in [&mut first, &mut peer] {
        let cave = CaveContain::new(
            Arc::downgrade(&game.target),
            game_engine::common::thing::module::ModuleDataHandle::new(
                crate::contain_module_overrides::ContainModuleDataAdapter::new(CaveContainModuleData::default()),
            ),
            // Deliberately bind the wrong services: admission below must use the
            // driving scheduler world, never this construction-time compatibility binding.
            crate::object::ObjectWorld::of(first_stores.services()),
        )
        .expect("construct cave contain");
        game.target
            .write()
            .expect("target write lock")
            .set_contain(Some(Arc::new(Mutex::new(cave))));
    }

    let query = |game: &mut NativeMatch| {
        let source = Arc::clone(&game.source);
        let target = Arc::clone(&game.target);
        game.operate(1, |world| {
            world.can_enter(
                &source.read().expect("source read lock"),
                &target.read().expect("target read lock"),
                CommandSourceType::FromAI,
                crate::action_manager::CanEnterType::CheckCapacity,
            )
        })
    };
    with_active_stores(&peer_stores, || assert!(query(&mut first)));
    with_active_stores(&first_stores, || assert!(!query(&mut peer)));
}

#[test]
fn native_ai_random_uses_receiving_session_and_restores_its_continuation() {
    use crate::system::engine_stores::{EngineStores, with_active_stores};
    use game_engine::common::random_value::{RandomState, SessionRandom};

    let first_stores = Arc::new(EngineStores::new_for_world());
    let peer_stores = Arc::new(EngineStores::new_for_world());
    let first_random = SessionRandom::default();
    let peer_random = SessionRandom::default();
    first_random.seed_random(0x1357);
    peer_random.seed_random(0x2468);
    let mut first_reference = RandomState::default();
    let mut peer_reference = RandomState::default();
    first_reference.seed_random(0x1357);
    peer_reference.seed_random(0x2468);

    let mut first = NativeMatch::new(50.0);
    let mut peer = NativeMatch::new(150.0);
    assert_eq!(
        first.source.read().expect("first source read lock").get_id(),
        peer.source.read().expect("peer source read lock").get_id()
    );
    first.random = Box::new(first_random.clone());
    peer.random = Box::new(peer_random.clone());

    let peer_before = peer_random.seed_words();
    let first_draw = with_active_stores(&peer_stores, || {
        first.operate(1, |world| {
            world
                .random_waypoint_link(6)
                .expect("draw first waypoint link")
        })
    });
    assert_eq!(first_draw, (first_reference.next_u32() % 7) as usize);
    assert_eq!(peer_random.seed_words(), peer_before);

    let peer_draw = with_active_stores(&first_stores, || {
        peer.operate(1, |world| {
            world
                .random_waypoint_link(6)
                .expect("draw peer waypoint link")
        })
    });
    assert_eq!(peer_draw, (peer_reference.next_u32() % 7) as usize);
    let saved = first_random.seed_words();
    let continuation = first.operate(2, |world| {
        world
            .random_waypoint_link(6)
            .expect("draw continuation waypoint link")
    });
    first_random.set_seed_words(saved);
    assert_eq!(
        first.operate(2, |world| {
            world
                .random_waypoint_link(6)
                .expect("draw replayed waypoint link")
        }),
        continuation
    );
    assert_eq!(peer_random.seed_words(), peer_reference.seed_words());
}

#[test]
fn cached_native_enter_boards_only_its_factory_target() {
    let mut first = NativeMatch::new(50.0);
    let peer = NativeMatch::new(150.0);
    assert_eq!(
        first.source.read().expect("first source read lock").get_id(),
        peer.source.read().expect("peer source read lock").get_id()
    );
    assert_eq!(
        first.target.read().expect("first target read lock").get_id(),
        peer.target.read().expect("peer target read lock").get_id()
    );
    let _peer_source = peer.source.write().expect("peer source write lock");
    let _peer_target = peer.target.write().expect("peer target write lock");
    first.issue_enter(17);
    let ai = first
        .source
        .read()
        .expect("first source read lock")
        .get_ai_update_interface()
        .expect("first source AI update interface");
    for frame in 17..21 {
        first.operate(frame, |world| {
            world
                .process_enter_path_queue(8)
                .expect("process enter path queue");
            if ai.lock().expect("AI mutex lock").get_current_state_id()
                == Some(crate::ai::states::AIStateType::Enter as u32)
            {
                ai.lock()
                    .expect("AI mutex lock")
                    .update_enter_phase_with_world(world)
                    .expect("update enter phase");
            }
        });
        if first
            .source
            .read()
            .expect("first source read lock")
            .get_contained_by()
            .is_some()
        {
            break;
        }
    }
    let source = first.source.read().expect("first source read lock");
    let target = first.target.read().expect("first target read lock");
    assert_eq!(source.get_contained_by(), Some(target.get_id()));
    let contain = target.get_contain().expect("target contain module");
    assert_eq!(
        contain
            .lock()
            .expect("contain mutex lock")
            .get_contained_objects()
            .as_ref(),
        &[source.get_id()]
    );
    assert_eq!(*source.get_position(), *target.get_position());
    assert!(
        first
            .collision
            .partition_manager()
            .get_object_info(source.get_id())
            .is_none(),
        "enclosed boarding removes the passenger from this collision owner"
    );
    assert!(
        !source.is_disabled_by_type(crate::common::DisabledType::Held),
        "OpenContain has no TransportContain onContaining HELD effect"
    );
}

#[test]
fn cached_native_garrison_admission_uses_each_same_id_world_owner() {
    let template = garrison_template();
    let mut allied = NativeMatch::with_target_owner(50.0, template.clone(), false);
    let mut enemy = NativeMatch::with_target_owner(50.0, template, true);
    assert_eq!(
        allied.source.read().expect("allied source read lock").get_id(),
        enemy.source.read().expect("enemy source read lock").get_id()
    );
    assert_eq!(
        allied.target.read().expect("allied target read lock").get_id(),
        enemy.target.read().expect("enemy target read lock").get_id()
    );
    let source = allied.source.clone();
    let target = allied.target.clone();
    let allied_admitted = allied.operate(33, |world| {
        let source = source.read().expect("allied source read lock");
        let target = target.read().expect("allied target read lock");
        world.can_enter(
            &source,
            &target,
            CommandSourceType::FromAI,
            crate::action_manager::CanEnterType::CheckCapacity,
        )
    });
    assert!(
        allied_admitted,
        "allied admission uses this factory's owner"
    );

    // The hostile world has the same object IDs but a different owning Team
    // relation. It must reject against its own borrowed owner through the
    // production AI Enter admission path.
    let source = enemy.source.clone();
    let target = enemy.target.clone();
    let enemy_admitted = enemy.operate(33, |world| {
        let source = source.read().expect("enemy source read lock");
        let target = target.read().expect("enemy target read lock");
        world.can_enter(
            &source,
            &target,
            CommandSourceType::FromAI,
            crate::action_manager::CanEnterType::CheckCapacity,
        )
    });
    assert!(
        !enemy_admitted,
        "enemy admission uses this factory's relationship and remains outside"
    );
}

#[test]
fn cached_native_transport_enter_applies_original_held_and_roster_effects() {
    let mut game = NativeMatch::with_container(50.0, transport_template());
    game.issue_enter(27);
    let ai = game
        .source
        .read()
        .expect("source read lock")
        .get_ai_update_interface()
        .expect("source AI update interface");
    for frame in 27..31 {
        game.operate(frame, |world| {
            world
                .process_enter_path_queue(8)
                .expect("process enter path queue");
            if ai.lock().expect("AI mutex lock").get_current_state_id()
                == Some(crate::ai::states::AIStateType::Enter as u32)
            {
                ai.lock()
                    .expect("AI mutex lock")
                    .update_enter_phase_with_world(world)
                    .expect("update enter phase");
            }
        });
        if game
            .source
            .read()
            .expect("source read lock")
            .get_contained_by()
            .is_some()
        {
            break;
        }
    }
    let source = game.source.read().expect("source read lock");
    let target = game.target.read().expect("target read lock");
    assert_eq!(source.get_contained_by(), Some(target.get_id()));
    assert!(source.is_disabled_by_type(crate::common::DisabledType::Held));
    let contain = target.get_contain().expect("target contain module");
    assert_eq!(
        contain
            .lock()
            .expect("contain mutex lock")
            .get_contained_objects()
            .as_ref(),
        &[source.get_id()]
    );
}

#[test]
fn cached_native_enter_rejects_foreign_owner_before_mutation() {
    let mut first = NativeMatch::new(50.0);
    let peer = NativeMatch::new(50.0);
    let ai = peer
        .source
        .read()
        .expect("peer source read lock")
        .get_ai_update_interface()
        .expect("peer source AI update interface");
    let before = ai.lock().expect("peer AI mutex lock").get_current_state_id();
    let mut command = AiCommandParams::new(AiCommandType::Enter, CommandSourceType::FromAI);
    command.obj = Some(first.target.read().expect("first target read lock").get_id());
    first.operate(91, |world| {
        assert!(
            ai.lock()
                .expect("peer AI mutex lock")
                .execute_command_with_world(&command, world)
                .is_err()
        )
    });
    assert_eq!(
        ai.lock().expect("peer AI mutex lock").get_current_state_id(),
        before
    );
    assert!(
        peer.source
            .read()
            .expect("peer source read lock")
            .get_contained_by()
            .is_none()
    );
    assert!(
        first
            .source
            .read()
            .expect("first source read lock")
            .get_contained_by()
            .is_none()
    );
}

fn drive_enter_queue(game: &mut NativeMatch, frame: u32) {
    let ai = game
        .source
        .read()
        .expect("source read lock")
        .get_ai_update_interface()
        .expect("source AI update interface");
    game.operate(frame, |world| {
        if ai.lock().expect("AI mutex lock").get_current_state_id()
            == Some(crate::ai::states::AIStateType::Enter as u32)
        {
            ai.lock()
                .expect("AI mutex lock")
                .update_enter_phase_with_world(world)
                .expect("update enter phase");
        }
        world
            .process_enter_path_queue(8)
            .expect("process enter path queue");
    });
}

fn installed_path_observation(
    game: &NativeMatch,
) -> (
    Option<u32>,
    bool,
    Option<Coord3D>,
    Option<Coord3D>,
    Option<u8>,
) {
    let ai = game
        .source
        .read()
        .expect("source read lock")
        .get_ai_update_interface()
        .expect("source AI update interface");
    let ai = ai.lock().expect("AI mutex lock");
    (
        ai.get_current_state_id(),
        ai.has_nonempty_path(),
        ai.get_path_last_node(),
        ai.peek_cached_point_on_path(),
        ai.installed_path_last_layer(),
    )
}

fn teleport_and_finish_enter(game: &mut NativeMatch, frame: u32) {
    use super::ai_world::AiWorld;
    let ai = game
        .source
        .read()
        .expect("source read lock")
        .get_ai_update_interface()
        .expect("source AI update interface");
    let source = game.source.clone();
    let destination = *game.target.read().expect("target read lock").get_position();
    game.operate(frame, |world| {
        world
            .set_object_position(&mut source.write().expect("source write lock"), &destination)
            .expect("set source position");
        if ai.lock().expect("AI mutex lock").get_current_state_id()
            == Some(crate::ai::states::AIStateType::Enter as u32)
        {
            ai.lock()
                .expect("AI mutex lock")
                .update_enter_phase_with_world(world)
                .expect("update enter phase");
        }
    });
}


#[test]
fn cached_native_enter_queued_path_routes_around_actual_wall_through_gap() {
    use generals_sim::pathfinding::{GridCoord, PathfindCellType};
    // Actual BasicHumanLocomotor INI: TWO_LEGS, 500 degrees/sec turns,
    // 20 units/sec, 100 units/sec² acceleration/braking. The inert template
    // defaults OTHER/zero turn rate cannot execute a bent ground route.
    let fps = 30.0;
    let mut human = crate::locomotor::LocomotorTemplate::new("OwnedContainGround".into());
    human.surfaces = crate::locomotor::SURFACE_GROUND | crate::locomotor::SURFACE_RUBBLE;
    human.appearance = crate::locomotor::LocomotorAppearance::LegsTwo;
    human.max_speed = 20.0 / fps;
    human.max_speed_damaged = 10.0 / fps;
    human.max_turn_rate = 500.0_f32.to_radians() / fps;
    human.max_turn_rate_damaged = human.max_turn_rate;
    human.acceleration = 100.0 / (fps * fps);
    human.acceleration_damaged = 50.0 / (fps * fps);
    human.braking = 100.0 / (fps * fps);
    human.stick_to_ground = true;
    human.move_priority = crate::locomotor::LocomotorPriority::Front;
    let mut game = containment_lifecycle::lifecycle_world_with_locomotor(human);
    let actor = Arc::clone(&game.source);
    let target = Arc::clone(&game.target);
    // This is an AI-issued order by a human controller: C++ still rejects
    // unseen receivers. Author the rider's real sight before pose maintenance.
    actor
        .write()
        .expect("actor write lock")
        .set_shroud_clearing_range(200.0);
    game.operate(60, |world| {
        world
            .remove_contained(1, 2, false)
            .expect("remove initial contained actor");
        world
            .set_object_position_handle(&actor, &Coord3D::new(50.0, 50.0, 0.0))
            .expect("set actor position");
        // The synthetic one-unit box sits at its actual C++ path-cell centre.
        // Its strict force-entry border cannot enclose a diagonal five-unit
        // snapped offset; the original border predicate remains unchanged.
        world
            .set_object_position_handle(&target, &Coord3D::new(155.0, 55.0, 0.0))
            .expect("set target position");
    });
    let source_pos = *game.source.read().expect("source read lock").get_position();
    let target_pos = *game.target.read().expect("target read lock").get_position();
    let wall_x = 10;
    {
        let grid = game.pathfinder.pathfinding_system_mut();
        for y in 0..32 {
            if y != 15 {
                grid.pathfinder
                    .set_cell_type(GridCoord::new(wall_x, y), PathfindCellType::Impassable);
            }
        }
        grid.new_map_from_classified_cells();
        assert!(
            !grid.is_line_clear_between(&source_pos, &target_pos),
            "direct native path crosses actual impassable cells"
        );
    }
    game.operate(61, |world| {
        let source = actor.read().expect("actor read lock");
        let receiver = target.read().expect("target read lock");
        assert!(world.can_enter(&source, &receiver, CommandSourceType::FromAI,
            crate::action_manager::CanEnterType::CheckCapacity),
            "actual receiving admission must accept source {:?} -> target {:?}; held={}, target dead={}",
            source.get_contained_by(), receiver.get_contained_by(),
            source.is_disabled_by_type(crate::common::DisabledType::Held), receiver.is_effectively_dead());
    });
    let surfaces = actor
        .read()
        .expect("actor read lock")
        .get_ai_update_interface()
        .expect("actor AI update interface")
        .lock()
        .expect("AI mutex lock")
        .get_locomotor_set_clone()
        .expect("actor locomotor set")
        .get_valid_surfaces();
    let mut queue_observations = crate::ai::pathfind_complete::QueuedPathObservations::new(
        &game.factory,
        &game.players,
        &game.terrain,
        &game.rules,
    );
    let observations = queue_observations
        .admit()
        .expect("admit queued path observations");
    let grid = game.pathfinder.pathfinding_system_mut();
    let valid = grid.valid_movement_position(surfaces, false, &target_pos, Some(2));
    let quick = grid.client_safe_quick_does_path_exist_ignoring(
        surfaces,
        &source_pos,
        &target_pos,
        Some(2),
    );
    let mut request =
        crate::ai::pathfind_complete::PathRequest::new(source_pos, target_pos, surfaces);
    request.object_id = 1;
    request.unit_radius = actor
        .read()
        .expect("actor read lock")
        .get_geometry_info()
        .get_major_radius();
    request.ignore_obstacle_id = Some(2);
    let raw = grid
        .find_path_internal_with_observations(request, Some(false), Some(observations))
        .expect("find path with observations");
    assert!(
        valid && quick && raw.success,
        "actual receiver path prerequisites: valid={valid}, quick={quick}, raw={raw:?}, start={source_pos:?}, goal={target_pos:?}, surfaces={surfaces}, radius={}, starttype={:?}, goaltype={:?}, grid={}x{}, rawzones={:?}, effectivezones={:?}",
        actor
            .read()
            .expect("actor read lock")
            .get_geometry_info()
            .get_major_radius(),
        grid.get_cell_type(&source_pos),
        grid.get_cell_type(&target_pos),
        grid.width,
        grid.height,
        (
            grid.zones.zone_at(GridCoord::from_world(&source_pos)),
            grid.zones.zone_at(GridCoord::from_world(&target_pos))
        ),
        (
            grid.zones.get_effective_zone(
                surfaces,
                false,
                grid.zones.zone_at(GridCoord::from_world(&source_pos))
            ),
            grid.zones.get_effective_zone(
                surfaces,
                false,
                grid.zones.zone_at(GridCoord::from_world(&target_pos))
            )
        )
    );
    assert!(
        raw.waypoints.iter().any(|position| position.y >= 140.0),
        "the real optimized A* route must reach the authored gap: {raw:?}"
    );
    game.issue_enter(61);
    let admitted = installed_path_observation(&game);
    let mut phases = Vec::new();
    for frame in 61..65 {
        drive_enter_queue(&mut game, frame);
        phases.push((frame, installed_path_observation(&game)));
        if installed_path_observation(&game).1 {
            break;
        }
    }
    assert!(
        installed_path_observation(&game).1,
        "actual queued search must find the distant wall gap: admitted={admitted:?}, phases={phases:?}, final={:?}",
        installed_path_observation(&game)
    );
    let installed = actor
        .read()
        .expect("actor read lock")
        .get_ai_update_interface()
        .expect("actor AI update interface")
        .lock()
        .expect("AI mutex lock")
        .unit_ai_for_test()
        .expect("unit AI state")
        .native_waypoint_observation_for_test();
    assert!(
        installed
            .path_points
            .iter()
            .any(|position| position.y >= 140.0),
        "queued install must preserve actual detour: {installed:?}; raw={raw:?}"
    );
    assert!(
        game.source
            .read()
            .expect("source read lock")
            .get_contained_by()
            .is_none()
    );
    let ai = actor
        .read()
        .expect("actor read lock")
        .get_ai_update_interface()
        .expect("actor AI update interface");
    let mut crossed_actual_gap = false;
    let mut maximum_y = source_pos.y;
    let mut route_phases = Vec::new();
    let mut crossing_observations = Vec::new();
    let mut boarding_frame = None;
    for frame in 65..1065 {
        let ai_proxy = actor
            .read()
            .expect("actor read lock")
            .named_update_registrations("AIUpdateInterface")
            .pop()
            .expect("AI update registration");
        game.operate_with_current(frame, Some(ai_proxy), |world| {
            world
                .process_enter_path_queue(8)
                .expect("process enter path queue");
            ai.lock()
                .expect("AI mutex lock")
                .update_scheduled_tick_with_world(world)
                .expect("update scheduled AI tick");
        });
        if frame <= 68 {
            route_phases.push((
                frame,
                ai.lock()
                    .expect("AI mutex lock")
                    .unit_ai_for_test()
                    .expect("unit AI state")
                    .native_waypoint_observation_for_test(),
            ));
        }
        if actor
            .read()
            .expect("actor read lock")
            .get_contained_by()
            .is_some()
        {
            boarding_frame = Some(frame);
            break;
        }
        let physics_proxy = actor
            .read()
            .expect("actor read lock")
            .named_update_registrations("PhysicsBehavior")
            .pop()
            .expect("physics update registration");
        game.operate_with_current(frame, Some(physics_proxy), |world| {
            world
                .update_physics_phase(&actor)
                .expect("update actor physics phase");
        });
        let position = *actor.read().expect("actor read lock").get_position();
        maximum_y = maximum_y.max(position.y);
        if position.x >= 90.0 && position.x <= 120.0 {
            crossing_observations.push((
                frame,
                position,
                game.pathfinder
                    .pathfinding_system_mut()
                    .get_cell_type(&Coord3D::new(105.0, 55.0, 0.0)),
            ));
        }
        if position.x >= 90.0 && position.x <= 120.0 && position.y >= 140.0 {
            crossed_actual_gap = true;
        }
    }
    // Drive the actual next Enter tick after boarding, including terminal Idle
    // and its contained maintenance. No duplicated entry or rider motion occurs.
    let boarded_pose = *actor.read().expect("actor read lock").get_position();
    let roster = game
        .target
        .read()
        .expect("target read lock")
        .get_contain()
        .expect("target contain module")
        .lock()
        .expect("contain mutex lock")
        .get_contained_objects()
        .into_owned();
    let next_frame = boarding_frame.expect("actual route must board within original budget") + 1;
    let ai_proxy = actor
        .read()
        .expect("actor read lock")
        .named_update_registrations("AIUpdateInterface")
        .pop()
        .expect("AI update registration");
    game.operate_with_current(next_frame, Some(ai_proxy), |world| {
        ai.lock()
            .expect("AI mutex lock")
            .update_scheduled_tick_with_world(world)
            .expect("update scheduled AI tick");
    });
    assert_eq!(
        *actor.read().expect("actor read lock").get_position(),
        boarded_pose
    );
    assert_eq!(
        game.target
            .read()
            .expect("target read lock")
            .get_contain()
            .expect("target contain module")
            .lock()
            .expect("contain mutex lock")
            .get_contained_objects()
            .as_ref(),
        roster.as_slice()
    );
    assert_eq!(
        ai.lock().expect("AI mutex lock").get_current_state_id(),
        Some(crate::ai::states::AIStateType::Idle as u32)
    );
    assert!(
        crossed_actual_gap,
        "actual Physics must cross the wall through its gap; maxY={maximum_y}, crossings={crossing_observations:?}, phases={route_phases:?}, original route={raw:?}; final pose {:?}, path {:?}",
        actor.read().expect("actor read lock").get_position(),
        installed_path_observation(&game)
    );
    assert_eq!(
        game.source
            .read()
            .expect("source read lock")
            .get_contained_by(),
        Some(game.target.read().expect("target read lock").get_id()),
        "actual entry must board after the detour; source {:?}, controller {:?}",
        game.source.read().expect("source read lock").get_position(),
        ai.lock()
            .expect("AI mutex lock")
            .unit_ai_for_test()
            .expect("unit AI state")
            .native_waypoint_observation_for_test()
    );
}

/// CPP AIStates.cpp:6288-6309: failed hostile admission enters Attack immediately.
#[test]
fn native_hostile_enter_uses_owned_weapon_selector_and_immediate_attack() {
    use crate::modules::ai_world::AiWorld;
    use crate::weapon::{WeaponSlotType, WeaponTemplate, WeaponTemplateSet};
    let mut first =
        NativeMatch::with_target_owner(58.0, container_template_with_admission(true, false), true);
    let peer =
        NativeMatch::with_target_owner(190.0, container_template_with_admission(true, false), true);
    assert_eq!(
        first.source.read().expect("first source read lock").get_id(),
        peer.source.read().expect("peer source read lock").get_id()
    );
    let frame = 67;
    {
        let mut source = first.source.write().expect("first source write lock");
        let id = source.get_id();
        let mut definitions = WeaponTemplateSet::new();
        for slot in [
            WeaponSlotType::Primary,
            WeaponSlotType::Secondary,
            WeaponSlotType::Tertiary,
        ] {
            let mut weapon = WeaponTemplate::new(format!("NativeHostile{slot:?}").into());
            weapon.attack_range = 300.0;
            weapon.primary_damage = 10.0;
            weapon.damage_type = crate::damage::DamageType::Explosion;
            definitions.set_weapon_template(slot, Arc::new(weapon));
        }
        source.weapon_set.add_weapon_template_set(definitions);
        source
            .weapon_set
            .update_weapon_set_with_services(
                id,
                &Default::default(),
                Default::default(),
                frame,
                &first.bonuses,
            )
            .expect("update weapon set");
        assert_eq!(
            source
                .get_current_weapon()
                .expect("source current weapon")
                .0
                .get_status_at(frame),
            crate::weapon::WeaponStatus::ReadyToFire
        );
    }
    let ai = first
        .source
        .read()
        .expect("first source read lock")
        .get_ai_update_interface()
        .expect("first source AI update interface");
    let peer_initial_state = peer
        .source
        .read()
        .expect("peer source read lock")
        .get_ai_update_interface()
        .expect("peer source AI update interface")
        .lock()
        .expect("peer AI mutex lock")
        .get_current_state_id();
    let goal = first.target.read().expect("first target read lock").get_id();
    let mut enter = AiCommandParams::new(AiCommandType::Enter, CommandSourceType::FromScript);
    enter.obj = Some(goal);
    first
        .players
        .get_player(0)
        .expect("player 0 exists")
        .write()
        .expect("player 0 write lock")
        .set_player_relationship_by_index(1, crate::common::Relationship::Allies);
    first.operate(frame, |world| {
        let mut ai = ai.lock().expect("AI mutex lock");
        ai.execute_command_with_world(
            &AiCommandParams::new(AiCommandType::Idle, CommandSourceType::FromScript),
            world,
        )
        .expect("execute idle command");
        ai.execute_command_with_world(&enter, world)
            .expect("execute enter command");
        assert_eq!(
            ai.get_current_state_id(),
            Some(crate::ai::states::AIStateType::Enter as u32)
        );
    });
    // CPP OpenContain.cpp:882 honors authored AllowEnemiesInside=false.
    // AIStates.cpp:6288 rechecks this admission when the relationship changes.
    first
        .players
        .get_player(0)
        .expect("player 0 exists")
        .write()
        .expect("player 0 write lock")
        .set_player_relationship_by_index(1, crate::common::Relationship::Enemies);
    first.operate(frame + 1, |world| {
        let mut ai = ai.lock().expect("AI mutex lock");
        ai.update_enter_phase_with_world(world)
            .expect("update enter phase");
        assert_eq!(
            ai.get_current_state_id(),
            Some(crate::ai::states::AIStateType::AttackObject as u32)
        );
        assert_eq!(ai.get_last_command_source(), CommandSourceType::FromScript);
        assert!(world.object(goal).is_some());
    });
    let source = first.source.read().expect("first source read lock");
    assert_eq!(
        source.weapon_set.get_current_weapon_slot(),
        WeaponSlotType::Primary,
        "CPP reverse iteration leaves Primary winning equal-damage ties"
    );
    assert_eq!(source.get_contained_by(), None);
    assert_eq!(
        first
            .target
            .read()
            .expect("first target read lock")
            .get_contain()
            .expect("first target contain module")
            .lock()
            .expect("contain mutex lock")
            .get_contain_count(),
        0
    );
    assert_eq!(
        peer.source
            .read()
            .expect("peer source read lock")
            .get_contained_by(),
        None
    );
    assert_eq!(
        peer.source
            .read()
            .expect("peer source read lock")
            .get_ai_update_interface()
            .expect("peer source AI update interface")
            .lock()
            .expect("peer AI mutex lock")
            .get_current_state_id(),
        peer_initial_state,
        "the peer fixture must remain at its own birth state"
    );
    assert_eq!(
        peer.target
            .read()
            .expect("peer target read lock")
            .get_position()
            .x,
        190.0
    );
}

#[path = "ai_native_world_tests/armed_transport.rs"]
mod armed_transport_tests;

#[path = "ai_native_world_tests/rider_change_enter.rs"]
mod rider_change_enter;
#[path = "ai_native_world_tests/hive_body.rs"]
mod hive_body;

#[path = "ai_native_world_tests/salvager_bike.rs"]
mod salvager_bike_tests;

#[path = "ai_native_world_tests/transport_remove.rs"]
mod transport_remove_tests;

#[path = "ai_native_world_tests/stealth_remove.rs"]
mod stealth_remove_tests;

#[path = "ai_native_world_tests/exit_phase.rs"]
mod exit_phase_tests;

#[path = "ai_native_world_tests/power_cancel.rs"]
mod power_cancel_tests;

#[path = "ai_native_world_tests/ai_restore.rs"]
mod ai_restore_tests;

#[path = "ai_native_world_tests/ordinary_damage.rs"]
mod ordinary_damage;

#[path = "ai_native_world_tests/spy_power.rs"]
mod spy_power_tests;

#[path = "ai_native_world_tests/lethal_damage.rs"]
mod lethal_damage;

#[path = "ai_native_world_tests/disposal.rs"]
mod disposal;

#[path = "ai_native_world_tests/locomotion.rs"]
mod locomotion;

#[path = "ai_native_world_tests/waypoint_motion.rs"]
mod waypoint_motion;

pub(crate) use waypoint_motion::other_turn_is_not_repeated_by_actual_physics_integration as owned_native_turn_control;

pub(crate) use locomotion::explicit_goal_moves_canonical_owner_without_path_or_foreign_writes as owned_native_explicit_goal_control;

#[path = "ai_native_world_tests/kill_awards.rs"]
mod kill_awards;

#[path = "ai_native_world_tests/physics_landing.rs"]
mod physics_landing;

#[path = "ai_native_world_tests/containment_lifecycle.rs"]
mod containment_lifecycle;

#[path = "ai_native_world_tests/idle.rs"]
mod idle;

#[test]
fn held_enter_completion_rejects_wrong_container_missing_roster_and_non_held() {
    use crate::modules::ai_world::AiWorld;
    let mut game = containment_lifecycle::lifecycle_world(0.0, false);
    let actor = Arc::clone(&game.source);
    game.operate(61, |world| {
        world
            .remove_contained(1, 2, false)
            .expect("remove initial contained actor");
    });
    game.issue_enter(62);
    let ai = actor
        .read()
        .expect("actor read lock")
        .get_ai_update_interface()
        .expect("actor AI update interface");
    // Corrupted saved references must never turn HELD into generic admission.
    actor
        .write()
        .expect("actor write lock")
        .admit_contained_by_at(99, true, 62);
    actor
        .write()
        .expect("actor write lock")
        .set_held_for_owned_leaf();
    game.operate(63, |world| {
        let error = ai
            .lock()
            .expect("AI mutex lock")
            .unit_ai_for_test()
            .expect("unit AI state")
            .validate_enter_completion_for_test(world)
            .expect_err("expected wrong-container rejection")
            .to_string();
        assert!(error.contains("another container"), "{error}");
    });
    actor
        .write()
        .expect("actor write lock")
        .admit_contained_by_at(2, true, 62);
    game.operate(63, |world| {
        let error = ai
            .lock()
            .expect("AI mutex lock")
            .unit_ai_for_test()
            .expect("unit AI state")
            .validate_enter_completion_for_test(world)
            .expect_err("expected missing-roster rejection")
            .to_string();
        assert!(error.contains("actual container roster"), "{error}");
    });
    actor
        .write()
        .expect("actor write lock")
        .clear_held_for_owned_leaf();
    game.operate(63, |world| {
        let error = ai
            .lock()
            .expect("AI mutex lock")
            .unit_ai_for_test()
            .expect("unit AI state")
            .validate_enter_completion_for_test(world)
            .expect_err("expected non-held rejection")
            .to_string();
        assert!(error.contains("another container"), "{error}");
    });
    assert!(
        game.target
            .read()
            .expect("target read lock")
            .get_contain()
            .expect("target contain module")
            .lock()
            .expect("contain mutex lock")
            .get_contained_objects()
            .is_empty()
    );
}

#[path = "ai_native_world_tests/airborne_locomotor.rs"]
mod airborne_locomotor;

#[path = "ai_native_world_tests/queue_wake.rs"]
mod queue_wake;

#[path = "ai_native_world_tests/dozer_clock.rs"]
mod dozer_clock;
#[path = "ai_native_world_tests/dozer_position.rs"]
mod dozer_position;

#[path = "ai_native_world_tests/dozer_fortify.rs"]
mod dozer_fortify;

#[test]
fn native_snap_uses_own_world_without_reborrowing_source() {
    use generals_sim::pathfinding::{GridCoord, PathfindLayerEnum};
    let mut ally = NativeMatch::new(155.0);
    let mut enemy = NativeMatch::with_target_owner(155.0, container_template(), true);
    let ally_target = ally.target.read().expect("ally target read lock").get_id();
    let enemy_target = enemy.target.read().expect("enemy target read lock").get_id();
    assert_eq!(ally_target, enemy_target);
    let cell = GridCoord::new(4, 4);
    ally.pathfinder
        .update_goal_cells(cell, ally_target, PathfindLayerEnum::Ground, 0, true, false);
    enemy.pathfinder.update_goal_cells(
        cell,
        enemy_target,
        PathfindLayerEnum::Ground,
        0,
        true,
        false,
    );
    let snap = |game: &mut NativeMatch| {
        let source = Arc::clone(&game.source);
        let source_guard = source.write().expect("source write lock");
        let mut goal = Coord3D::new(45.0, 45.0, 0.0);
        let locomotors =
            crate::locomotor::LocomotorSet::from_surfaces(crate::locomotor::SURFACE_GROUND);
        game.operate(10, |world| {
            world
                .snap_closest_goal_position(
                    &source_guard,
                    &locomotors,
                    &mut goal,
                    crate::common::INVALID_ID,
                    false,
                )
                .expect("snap closest goal position")
        });
        GridCoord::from_world(&goal)
    };
    assert_ne!(
        snap(&mut ally),
        cell,
        "the allied reservation must redirect the snap"
    );
    assert_eq!(
        snap(&mut enemy),
        cell,
        "the peer's enemy reservation is available"
    );
    ally.pathfinder
        .pathfinding_system_mut()
        .pathfinder
        .set_cell_obstacle_id(cell, 777, false, false);
    let source = Arc::clone(&ally.source);
    let source_guard = source.write().expect("ally source write lock");
    let mut goal = Coord3D::new(45.0, 45.0, 0.0);
    let locomotors =
        crate::locomotor::LocomotorSet::from_surfaces(crate::locomotor::SURFACE_GROUND);
    ally.operate(11, |world| {
        world
            .snap_closest_goal_position(&source_guard, &locomotors, &mut goal, 777, false)
            .expect("snap closest goal position ignoring obstacle")
    });
    assert_eq!(GridCoord::from_world(&goal), cell);
}

#[test]
fn native_adjust_destination_respects_owned_goal_reservations() {
    use generals_sim::pathfinding::{GridCoord, PathfindLayerEnum};
    let mut ally = NativeMatch::new(155.0);
    let mut enemy = NativeMatch::with_target_owner(155.0, container_template(), true);
    let cell = GridCoord::new(4, 4);
    let ally_target = ally.target.read().expect("ally target read lock").get_id();
    let enemy_target = enemy.target.read().expect("enemy target read lock").get_id();
    assert_eq!(ally_target, enemy_target);
    assert_eq!(
        ally.source.read().expect("ally source read lock").get_id(),
        enemy.source.read().expect("enemy source read lock").get_id()
    );
    ally.pathfinder
        .update_goal_cells(cell, ally_target, PathfindLayerEnum::Ground, 0, true, false);
    enemy.pathfinder.update_goal_cells(
        cell,
        enemy_target,
        PathfindLayerEnum::Ground,
        0,
        true,
        false,
    );
    let adjust = |game: &mut NativeMatch| {
        let source = Arc::clone(&game.source);
        let owner = source.write().expect("source write lock");
        let mut goal = Coord3D::new(45.0, 45.0, 0.0);
        let locomotors =
            crate::locomotor::LocomotorSet::from_surfaces(crate::locomotor::SURFACE_GROUND);
        game.operate(10, |world| {
            assert!(
                world
                    .adjust_destination(
                        &owner,
                        &locomotors,
                        &mut goal,
                        crate::common::INVALID_ID,
                        false
                    )
                    .expect("adjust destination")
            )
        });
        GridCoord::from_world(&goal)
    };
    assert_eq!(
        adjust(&mut ally),
        GridCoord::new(5, 4),
        "C++ searches right first when an ally owns the goal"
    );
    assert_eq!(
        adjust(&mut enemy),
        cell,
        "a nonfixed enemy goal does not block adjustment"
    );
    ally.pathfinder
        .pathfinding_system_mut()
        .pathfinder
        .set_cell_obstacle_id(cell, 777, false, false);
    let source = Arc::clone(&ally.source);
    let owner = source.write().expect("ally source write lock");
    let mut goal = Coord3D::new(45.0, 45.0, 0.0);
    let locomotors =
        crate::locomotor::LocomotorSet::from_surfaces(crate::locomotor::SURFACE_GROUND);
    ally.operate(11, |world| {
        assert!(
            world
                .adjust_destination(&owner, &locomotors, &mut goal, 777, false)
                .expect("adjust destination with AI ignore")
        );
    });
    assert_ne!(
        GridCoord::from_world(&goal),
        cell,
        "the AI ignore does not change the pathfinder's quick-path ignore"
    );
    ally.pathfinder
        .pathfinding_system_mut()
        .set_ignore_obstacle_id(777);
    goal = Coord3D::new(45.0, 45.0, 0.0);
    ally.operate(12, |world| {
        assert!(
            world
                .adjust_destination(&owner, &locomotors, &mut goal, 777, false)
                .expect("adjust destination with pathfinder ignore")
        );
    });
    assert_eq!(GridCoord::from_world(&goal), cell);
}

#[test]
fn native_adjust_uses_bridge_layer_for_quick_path_gate() {
    use generals_sim::pathfinding::{GridCoord, PathfindCellType};
    let mut game = NativeMatch::new(155.0);
    let bridge_center = Coord3D::new(45.0, 45.0, 20.0);
    let bounds = (GridCoord::new(2, 2), GridCoord::new(6, 6));
    let layer = game.pathfinder.add_bridge(bounds);
    assert_ne!(layer, crate::path::PathfindLayerEnum::Ground);
    let info = generals_sim::terrain::BridgeInfo::from_landmark(
        bridge_center,
        0.0,
        25.0,
        25.0,
        crate::common::INVALID_ID,
    );
    game.terrain
        .prepend_bridge_on_layer(info, "OwnedBridge".into(), layer);
    game.pathfinder
        .pathfinding_system_mut()
        .set_cell_type(&bridge_center, PathfindCellType::Water);
    assert_eq!(
        game.terrain.get_layer_for_destination(&bridge_center) as u32,
        layer as u32
    );
    game.source
        .write()
        .expect("source write lock")
        .set_position(&bridge_center)
        .expect("set source bridge position");
    let source = Arc::clone(&game.source);
    let owner = source.write().expect("source write lock");
    let locomotors =
        crate::locomotor::LocomotorSet::from_surfaces(crate::locomotor::SURFACE_GROUND);
    let mut goal = bridge_center;
    game.operate(10, |world| {
        assert!(
            world
                .adjust_destination(
                    &owner,
                    &locomotors,
                    &mut goal,
                    crate::common::INVALID_ID,
                    false
                )
                .expect("adjust bridge destination")
        )
    });
    assert_eq!(
        GridCoord::from_world(&goal),
        GridCoord::new(4, 4),
        "the passable bridge cell must not be rejected as ground water"
    );
    assert_eq!(goal.z, bridge_center.z);
    let observations = crate::ai::pathfind_complete::PathfindObservations {
        factory: &game.factory,
        players: &game.players,
        terrain: &game.terrain,
        wall_height: game.rules.wall_height,
    };
    let grid = game.pathfinder.pathfinding_system_mut();
    assert!(grid.client_safe_quick_does_path_exist_with_observations(
        crate::locomotor::SURFACE_GROUND,
        &bridge_center,
        &bridge_center,
        None,
        Some(&observations),
    ));
    assert!(!grid.client_safe_quick_does_path_exist_with_observations(
        crate::locomotor::SURFACE_GROUND,
        &bridge_center,
        &Coord3D::new(45.0, 45.0, 0.0),
        None,
        Some(&observations),
    ));

    let mut peer = NativeMatch::new(155.0);
    assert_eq!(
        owner.get_id(),
        peer.source.read().expect("peer source read lock").get_id()
    );
    peer.pathfinder
        .pathfinding_system_mut()
        .set_cell_type(&bridge_center, PathfindCellType::Water);
    peer.source
        .write()
        .expect("peer source write lock")
        .set_position(&bridge_center)
        .expect("set peer source bridge position");
    let peer_source = Arc::clone(&peer.source);
    let peer_owner = peer_source.write().expect("peer source write lock");
    let mut peer_goal = bridge_center;
    let accepted = peer.operate(10, |world| {
        world
            .adjust_destination(
                &peer_owner,
                &locomotors,
                &mut peer_goal,
                crate::common::INVALID_ID,
                false,
            )
            .expect("adjust peer destination")
    });
    assert!(!accepted || GridCoord::from_world(&peer_goal) != GridCoord::new(4, 4));
}

#[path = "ai_native_world_tests/construction_wall.rs"]
mod construction_wall;
