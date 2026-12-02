use super::*;
use game_engine::common::game_engine::init_game_engine;
use game_engine::common::system::radar::{Coord3D as RadarCoord3D, RadarEventType, RadarSystem};
use game_engine::common::ascii_string::AsciiString;
use gamelogic::common::GeometryInfo;
use generals_game_domain::primitives::Real;
use generals_sim::object::ObjectStatusTypes;
use gamelogic::player::{Player, PlayerType, player_list};
use crate::test_support::with_receiving_ui;
use generals_game_domain::primitives::{GAME_LAN, GAME_NONE, GAME_REPLAY, GAME_SINGLE_PLAYER};
use gamelogic::system::game_logic::get_game_logic;
use gamelogic::team::Team;
use gamelogic::thing_template::ThingTemplate;
use gamelogic::weapon::{WeaponTemplate, WeaponTemplateSet};
use generals_sim::weapon::{
    WeaponSetFlags as LogicWeaponSetFlags, WeaponSetType as LogicWeaponSetType,
};
use std::sync::{Mutex, MutexGuard, OnceLock};

fn test_state_lock() -> MutexGuard<'static, ()> {
    static TEST_STATE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    TEST_STATE_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn noop_window_query(
    _x: i32,
    _y: i32,
    _ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> bool {
    false
}

fn active_selection_port_for_test() -> gamelogic::helpers::ClientSelectionPort {
    gamelogic::helpers::ClientVisualHandle::new(
        gamelogic::system::engine_stores::active_services(),
    )
    .selection_port()
}

fn exact_actions_for_test<'a>(
    local_player: Option<u32>,
    selection: &'a HashSet<ObjectID>,
) -> SelectionActionEvaluator<'a> {
    SelectionActionEvaluator::new(
        local_player,
        selection,
        Some(active_selection_port_for_test()),
    )
}

#[derive(Debug)]
struct TestThingTemplate {
    name: AsciiString,
    geometry: GeometryInfo,
    kinds: Vec<KindOf>,
    build_cost: i32,
}

impl TestThingTemplate {
    fn new(name: &str, kinds: Vec<KindOf>) -> Self {
        Self::new_with_cost(name, kinds, 0)
    }

    fn new_with_cost(name: &str, kinds: Vec<KindOf>, build_cost: i32) -> Self {
        Self {
            name: AsciiString::from(name),
            geometry: GeometryInfo::default(),
            kinds,
            build_cost,
        }
    }
}

impl ThingTemplate for TestThingTemplate {
    fn get_name(&self) -> &AsciiString {
        &self.name
    }

    fn get_template_geometry_info(&self) -> GeometryInfo {
        self.geometry.clone()
    }

    fn calc_vision_range(&self) -> Real {
        100.0
    }

    fn calc_shroud_clearing_range(&self) -> Real {
        100.0
    }

    fn is_kind_of(&self, kind: KindOf) -> bool {
        self.kinds.contains(&kind)
    }

    fn get_build_cost(&self) -> i32 {
        self.build_cost
    }
}

fn setup_local_player_team() -> Arc<RwLock<Team>> {
    {
        let list = player_list();
        let mut guard = list.write().unwrap();
        guard.clear();
        guard.add_player(Arc::new(RwLock::new(Player::new(0))));
        guard.set_local_player_index(0);
    }

    let team = Arc::new(RwLock::new(Team::new(AsciiString::from("teamLocal"), 1)));
    team.write().unwrap().set_controlling_player_id(Some(0));
    team
}

fn register_test_object(
    id: ObjectID,
    kinds: Vec<KindOf>,
    team: Arc<RwLock<Team>>,
) -> Arc<RwLock<gamelogic::object::Object>> {
    register_test_object_with_cost(id, kinds, team, 0)
}

fn register_test_object_with_cost(
    id: ObjectID,
    kinds: Vec<KindOf>,
    team: Arc<RwLock<Team>>,
    build_cost: i32,
) -> Arc<RwLock<gamelogic::object::Object>> {
    register_test_object_with_name_and_cost(id, &format!("Object{id}"), kinds, team, build_cost)
}

fn register_test_object_with_name(
    id: ObjectID,
    name: &str,
    kinds: Vec<KindOf>,
    team: Arc<RwLock<Team>>,
) -> Arc<RwLock<gamelogic::object::Object>> {
    register_test_object_with_name_and_cost(id, name, kinds, team, 0)
}

fn register_test_object_with_name_and_cost(
    id: ObjectID,
    name: &str,
    kinds: Vec<KindOf>,
    team: Arc<RwLock<Team>>,
    build_cost: i32,
) -> Arc<RwLock<gamelogic::object::Object>> {
    let template: Arc<dyn ThingTemplate> =
        Arc::new(TestThingTemplate::new_with_cost(name, kinds, build_cost));
    let object = Arc::new(RwLock::new(gamelogic::object::Object::new_raw(
        template,
        id,
        LogicObjectStatusMaskType::none(),
        Some(team),
    )));
    object.write().unwrap().set_selectable(true);
    OBJECT_REGISTRY.register_object(id, &object);
    object
}

fn set_test_object_position(
    object: &Arc<RwLock<gamelogic::object::Object>>,
    x: Real,
    y: Real,
    z: Real,
) {
    // C++ Object::setGeometryInfo keeps pose from the transform; tests must
    // set world position via Object::set_position (Thing pose), not geometry.
    object
        .write()
        .unwrap()
        .set_position(&LogicCoord3D::new(x, y, z))
        .expect("test object position");
}

fn give_test_damage_weapon(object: &Arc<RwLock<gamelogic::object::Object>>, range: Real) {
    // Match GameLogic factory attack fixtures: default (unflagged) weapon set,
    // unlimited clip, then reload so estimate_weapon_damage is non-zero.
    // clip_size=1 without reload leaves OutOfAmmo → InvalidShot.
    let mut template = WeaponTemplate::new("ContextAttackTestWeapon".to_string());
    template.primary_damage = 10.0;
    template.attack_range = range;
    template.damage_type = DamageType::Unresistable;

    let mut set = WeaponTemplateSet::new();
    set.set_weapon_template(WeaponSlotType::Primary, Arc::new(template));

    let mut guard = object.write().unwrap();
    guard.weapon_set.add_weapon_template_set(set);
    guard.refresh_weapon_set().unwrap();
    guard.reload_all_ammo(true).unwrap();
}

fn exact_context_test_object(
    id: ObjectID,
    name: &str,
    kinds: Vec<KindOf>,
    controller: u32,
    position: Coord3D,
) -> Arc<RwLock<gamelogic::object::Object>> {
    let template: Arc<dyn ThingTemplate> = Arc::new(TestThingTemplate::new(name, kinds));
    let object = Arc::new(RwLock::new(gamelogic::object::Object::new_raw(
        template,
        id,
        LogicObjectStatusMaskType::none(),
        None,
    )));
    let team_name = format!("ExactContextTeam{id}");
    let team = Arc::new(RwLock::new(Team::new(
        AsciiString::from(team_name.as_str()),
        id.wrapping_add(1),
    )));
    team.write().unwrap().set_controlling_player_id(Some(controller));
    let mut guard = object.write().unwrap();
    guard.set_team(Some(team)).unwrap();
    guard
        .set_position(&LogicCoord3D::new(position.x, position.y, position.z))
        .expect("exact context object position");
    guard.set_selectable(true);
    drop(guard);
    object
}

fn admit_exact_context_object(
    world: &Arc<gamelogic::system::engine_stores::WorldServices>,
    object: &Arc<RwLock<gamelogic::object::Object>>,
) {
    gamelogic::system::engine_stores::with_world_services(world, || {
        TheGameLogic::register_object(Arc::clone(object)).unwrap();
    });
}

#[test]
fn context_action_pickup_uses_receiving_world_with_same_id_foreign_active() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    const SOURCE_ID: ObjectID = 78_500;
    const TARGET_ID: ObjectID = 78_501;
    let owner_pos = Coord3D::new(31.0, 32.0, 3.0);
    let foreign_pos = Coord3D::new(131.0, 132.0, 13.0);
    let owner = gamelogic::system::engine_stores::new_world_services();
    let foreign = gamelogic::system::engine_stores::new_world_services();

    for (world, pos, suffix) in [(&owner, owner_pos, "Owner"), (&foreign, foreign_pos, "Foreign")] {
        admit_exact_context_object(
            world,
            &exact_context_test_object(
                SOURCE_ID,
                &format!("ExactSource{suffix}"),
                vec![KindOf::Selectable, KindOf::Infantry],
                0,
                Coord3D::new(10.0, 10.0, 0.0),
            ),
        );
        admit_exact_context_object(
            world,
            &exact_context_test_object(
                TARGET_ID,
                &format!("ExactCrate{suffix}"),
                vec![KindOf::Crate],
                0,
                pos,
            ),
        );
    }

    let evaluate_for_world = |
        world: &Arc<gamelogic::system::engine_stores::WorldServices>,
        active: &Arc<gamelogic::system::engine_stores::WorldServices>,
    | {
        let mut translator = CommandTranslator::new();
        translator.current_selection.insert(SOURCE_ID);
        let mut client = crate::core::subsystems::InGameUISubsystem::default();
        client.bind_logic_world(world);
        client.set_local_player_id(0);
        gamelogic::system::engine_stores::with_world_services(active, || {
            let mut ui = crate::message_stream::ReceivingUi::new(&mut client, 0, 0);
            translator.evaluate_context_action(
                0,
                Some(0),
                TARGET_ID,
                Coord3D::new(0.0, 0.0, 0.0),
                &mut ui,
            )
        })
    };

    assert_eq!(
        evaluate_for_world(&owner, &foreign),
        Some(GameMessageType::DoMoveTo(owner_pos))
    );
    assert_eq!(
        evaluate_for_world(&foreign, &owner),
        Some(GameMessageType::DoMoveTo(foreign_pos))
    );
}

#[test]
fn test_command_translator() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let mut translator = CommandTranslator::new();

    // Test mouse button down
    let down_msg = GameMessage::new(GameMessageType::RawMouseLeftButtonDown(
        ICoord2D { x: 100, y: 50 },
        0,
        1000,
    ));

    let result = translator.translate_game_message(&down_msg);
    assert_eq!(result, GameMessageDisposition::KeepMessage);

    // Test keyboard input
    let key_msg = GameMessage::new(GameMessageType::RawKeyDown(0x53)); // 'S' key
    let result = translator.translate_game_message(&key_msg);
    assert_eq!(result, GameMessageDisposition::KeepMessage);
}

#[test]
fn command_translator_selection_limit_disabled_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();

    assert!(!CommandTranslator::selection_count_limit_reached_for(0, 45));
    assert!(!CommandTranslator::selection_count_limit_reached_for(
        -1, 45
    ));
}

#[test]
fn command_translator_selection_limit_positive_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();

    assert!(!CommandTranslator::selection_count_limit_reached_for(
        40, 39
    ));
    assert!(CommandTranslator::selection_count_limit_reached_for(40, 40));
}

#[test]
fn command_pick_profile_accepts_registered_selectable_objects_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let team = setup_local_player_team();
    let object = register_test_object(78_001, vec![KindOf::Selectable, KindOf::Infantry], team);

    let guard = object.read().unwrap();
    assert!(object_matches_context_pick_profile(
        &guard,
        ContextPickProfile::default()
    ));
    drop(guard);

    OBJECT_REGISTRY.unregister_object(78_001);
}

#[test]
fn command_pick_profile_respects_force_attackable_option_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let team = setup_local_player_team();
    let object = register_test_object(78_002, vec![KindOf::ForceAttackable], team);

    let guard = object.read().unwrap();
    assert!(!object_matches_context_pick_profile(
        &guard,
        ContextPickProfile::default()
    ));
    assert!(object_matches_context_pick_profile(
        &guard,
        ContextPickProfile {
            include_selectable: false,
            include_force_attackable: true,
            include_mines: false,
            include_shrubbery: false,
        }
    ));
    drop(guard);

    OBJECT_REGISTRY.unregister_object(78_002);
}

#[test]
fn command_object_pick_distance_matches_point_radius_and_region_bounds() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let pos = Coord3D::new(10.0, 10.0, 0.0);
    let point_region = IRegion2D {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };
    let point_world = Coord3D::new(13.0, 14.0, 0.0);

    assert_eq!(
        object_pick_distance(&pos, &point_region, true, Some(&point_world), 5.0),
        Some(25.0)
    );
    assert_eq!(
        object_pick_distance(&pos, &point_region, true, Some(&point_world), 4.0),
        None
    );
}

#[test]
fn command_context_attack_accepts_after_moving_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let exact_port = active_selection_port_for_test();
    let team = setup_local_player_team();
    // C++ WeaponSet attack legality: NewTarget FROM_PLAYER requires ENEMIES
    // (or SCRIPT_TARGETABLE non-ally). Same-team fixtures always NotPossible.
    let enemy_team = Arc::new(RwLock::new(Team::new(AsciiString::from("teamEnemy"), 2)));
    enemy_team
        .write()
        .unwrap()
        .set_controlling_player_id(Some(1));
    {
        let list = player_list();
        let mut guard = list.write().unwrap();
        guard.add_player(Arc::new(RwLock::new(Player::new(1))));
        // C++ default player map is Neutral; NewTarget FROM_PLAYER needs Enemies.
        if let Some(p0) = guard.get_player(0).cloned() {
            p0.write()
                .unwrap()
                .set_player_relationship_by_index(1, Relationship::Enemies);
        }
    }
    // C++ Object::isAbleToAttack: CanAttack kind (or AI+weapon). Test
    // objects have no AI, so mark CanAttack like combat infantry templates.
    let attacker = register_test_object(
        78_010,
        vec![KindOf::Selectable, KindOf::Infantry, KindOf::CanAttack],
        team,
    );
    let far_target = register_test_object(78_012, vec![KindOf::Selectable], enemy_team);

    give_test_damage_weapon(&attacker, 25.0);
    set_test_object_position(&attacker, 0.0, 0.0, 0.0);
    set_test_object_position(&far_target, 100.0, 0.0, 0.0);

    let selection = HashSet::from([78_010]);

    assert_eq!(
        selection_attack_result(Some(0), &selection, 78_012, Some(&exact_port)),
        CanAttackResult::PossibleAfterMoving
    );
    assert!(selection_can_attack_target(Some(0), &selection, 78_012, Some(&exact_port)));

    OBJECT_REGISTRY.unregister_object(78_010);
    OBJECT_REGISTRY.unregister_object(78_012);
}

#[test]
fn command_context_attack_rejects_not_possible_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let exact_port = active_selection_port_for_test();
    let local_team = setup_local_player_team();
    let other_team = Arc::new(RwLock::new(Team::new(AsciiString::from("teamOther"), 2)));
    other_team
        .write()
        .unwrap()
        .set_controlling_player_id(Some(1));

    let unarmed = register_test_object(
        78_020,
        vec![KindOf::Selectable, KindOf::Infantry],
        local_team,
    );
    let target = register_test_object(
        78_021,
        vec![KindOf::Selectable, KindOf::Vehicle],
        other_team,
    );

    let selection = HashSet::from([78_020]);

    assert_eq!(
        selection_attack_result(Some(0), &selection, 78_021, Some(&exact_port)),
        CanAttackResult::NotPossible
    );
    assert!(!selection_can_attack_target(Some(0), &selection, 78_021, Some(&exact_port)));

    give_test_damage_weapon(&unarmed, 25.0);
    assert!(!selection_can_attack_target(Some(1), &selection, 78_021, Some(&exact_port)));

    drop(target);
    drop(unarmed);
    OBJECT_REGISTRY.unregister_object(78_020);
    OBJECT_REGISTRY.unregister_object(78_021);
}

#[test]
fn command_context_enter_accepts_local_infantry_into_unmanned_vehicle_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let team = setup_local_player_team();
    {
        let player = player_list()
            .read()
            .unwrap()
            .get_player(0)
            .cloned()
            .unwrap();
        player
            .write()
            .unwrap()
            .set_player_type(PlayerType::Computer, false);
    }
    let infantry = register_test_object(
        78_030,
        vec![KindOf::Selectable, KindOf::Infantry],
        team.clone(),
    );
    let vehicle = register_test_object(78_031, vec![KindOf::Selectable, KindOf::Vehicle], team);
    vehicle.write().unwrap().set_disabled_unmanned();

    let selection = HashSet::from([78_030]);

    assert!(exact_actions_for_test(Some(0), &selection).can_enter_target(78_031));
    assert!(!exact_actions_for_test(Some(1), &selection).can_enter_target(78_031));

    drop(vehicle);
    drop(infantry);
    OBJECT_REGISTRY.unregister_object(78_030);
    OBJECT_REGISTRY.unregister_object(78_031);
}

#[test]
fn command_context_repair_rejects_unrepairable_targets_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let team = setup_local_player_team();
    let dozer = register_test_object(78_040, vec![KindOf::Selectable, KindOf::Dozer], team);
    let target = register_test_object(
        78_041,
        vec![KindOf::Selectable, KindOf::Structure],
        Arc::new(RwLock::new(Team::new(AsciiString::from("teamNeutral"), 3))),
    );

    let selection = HashSet::from([78_040]);

    assert!(!exact_actions_for_test(Some(0), &selection).can_repair_target(78_041));
    assert!(!exact_actions_for_test(Some(1), &selection).can_repair_target(78_041));

    drop(target);
    drop(dozer);
    OBJECT_REGISTRY.unregister_object(78_040);
    OBJECT_REGISTRY.unregister_object(78_041);
}

#[test]
fn command_context_resume_construction_accepts_local_dozer_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let team = setup_local_player_team();
    {
        let player = player_list()
            .read()
            .unwrap()
            .get_player(0)
            .cloned()
            .unwrap();
        player
            .write()
            .unwrap()
            .set_player_type(PlayerType::Computer, false);
    }

    let dozer = register_test_object(
        78_050,
        vec![KindOf::Selectable, KindOf::Dozer],
        team.clone(),
    );
    let target = register_test_object(78_051, vec![KindOf::Selectable, KindOf::Structure], team);
    target.write().unwrap().set_status(
        LogicObjectStatusMaskType::from_status(ObjectStatusTypes::UnderConstruction),
        true,
    );

    let selection = HashSet::from([78_050]);

    assert!(exact_actions_for_test(Some(0), &selection).can_resume_construction_target(78_051));
    assert!(!exact_actions_for_test(Some(1), &selection).can_resume_construction_target(78_051));

    drop(target);
    drop(dozer);
    OBJECT_REGISTRY.unregister_object(78_050);
    OBJECT_REGISTRY.unregister_object(78_051);
}

#[test]
fn command_context_pickup_crate_returns_target_position_for_local_mobile_selection() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let team = setup_local_player_team();
    let unit = register_test_object(
        78_060,
        vec![KindOf::Selectable, KindOf::Infantry],
        team.clone(),
    );
    let crate_obj = register_test_object(78_061, vec![KindOf::Crate], team);
    set_test_object_position(&crate_obj, 11.0, 22.0, 3.0);

    let selection = HashSet::from([78_060]);
    let dest = exact_actions_for_test(Some(0), &selection).pickup_crate_target(78_061)
        .expect("local mobile infantry should move to ordinary crate");

    assert_eq!(dest, Coord3D::new(11.0, 22.0, 3.0));
    assert!(exact_actions_for_test(Some(1), &selection).pickup_crate_target(78_061).is_none());

    drop(crate_obj);
    drop(unit);
    OBJECT_REGISTRY.unregister_object(78_060);
    OBJECT_REGISTRY.unregister_object(78_061);
}

#[test]
fn command_context_salvage_rejects_non_salvage_crates_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let team = setup_local_player_team();
    let salvager = register_test_object(
        78_070,
        vec![KindOf::Selectable, KindOf::Salvager],
        team.clone(),
    );
    let ordinary_crate = register_test_object(78_071, vec![KindOf::Crate], team);

    let selection = HashSet::from([78_070]);

    assert!(exact_actions_for_test(Some(0), &selection).salvage_target(78_071).is_none());

    drop(ordinary_crate);
    drop(salvager);
    OBJECT_REGISTRY.unregister_object(78_070);
    OBJECT_REGISTRY.unregister_object(78_071);
}

#[test]
fn test_meta_stop_enqueues_do_stop_command() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    get_command_list().write().unwrap().clear_all_commands();

    let mut translator = CommandTranslator::new();
    let disposition =
        translator.translate_game_message(&GameMessage::new(GameMessageType::MetaStop));

    assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
    let messages = get_command_list().read().unwrap().snapshot_messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].get_type(), &GameMessageType::DoStop);

    get_command_list().write().unwrap().clear_all_commands();
}

#[test]
fn test_meta_scatter_enqueues_do_scatter_command() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    get_command_list().write().unwrap().clear_all_commands();

    let mut translator = CommandTranslator::new();
    let disposition =
        translator.translate_game_message(&GameMessage::new(GameMessageType::MetaScatter));

    assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
    let messages = get_command_list().read().unwrap().snapshot_messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].get_type(), &GameMessageType::DoScatter);

    get_command_list().write().unwrap().clear_all_commands();
}

#[test]
fn test_meta_create_formation_enqueues_create_formation_command() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    get_command_list().write().unwrap().clear_all_commands();

    let mut translator = CommandTranslator::new();
    let disposition =
        translator.translate_game_message(&GameMessage::new(GameMessageType::MetaCreateFormation));

    assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
    let messages = get_command_list().read().unwrap().snapshot_messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(
        messages[0].get_type(),
        &GameMessageType::CreateFormation(Vec::new())
    );

    get_command_list().write().unwrap().clear_all_commands();
}

#[test]
fn test_meta_path_build_commands_are_enqueued() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();

    for message_type in [
        GameMessageType::MetaBeginPathBuild,
        GameMessageType::MetaEndPathBuild,
    ] {
        get_command_list().write().unwrap().clear_all_commands();
        let mut translator = CommandTranslator::new();

        let disposition =
            translator.translate_game_message(&GameMessage::new(message_type.clone()));

        assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
        let messages = get_command_list().read().unwrap().snapshot_messages();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].get_type(), &message_type);
    }

    get_command_list().write().unwrap().clear_all_commands();
}

#[test]
fn test_meta_view_last_radar_event_centers_tactical_view() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {
    let _guard = test_state_lock();
    let mut radar = RadarSystem::new();

    let event_pos = RadarCoord3D::new(420.0, 315.0, 0.0);
    radar.create_event(&event_pos, RadarEventType::Information, 1.0);
    ui.set_radar_presentation(Arc::new(radar.presentation()));
    let observed = ui.radar_presentation()
        .unwrap()
        .get_last_event_loc()
        .unwrap();
    assert_eq!(
        (observed.x, observed.y, observed.z),
        (event_pos.x, event_pos.y, event_pos.z)
    );
    assert!(
        ui.get_input_enabled(),
        "camera command fixture requires enabled input"
    );

    with_tactical_view(|view| {
        view.set_position(&Point3::new(0.0, 0.0, 0.0));
    });

    let mut translator = CommandTranslator::new();
    let disposition = translator.translate_with_window_query(
        &GameMessage::new(GameMessageType::MetaViewLastRadarEvent),
        &mut noop_window_query,
        ui,
    );

    assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
    with_tactical_view_ref(|view| {
        // W3DView.cpp:2304-2351 explicitly skips View::lookAt's 2D
        // half-window coordinate adjustment and stores the look-at point.
        // A ground-level event isolates the position handoff from elevated-target ray casting.
        assert!((view.position().x - event_pos.x).abs() < 0.001);
        assert!((view.position().y - event_pos.y).abs() < 0.001);
        assert_eq!(view.position().z, 0.0);
    });
    });
}

#[test]
fn test_meta_all_cheer_only_enqueues_in_multiplayer() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    get_command_list().write().unwrap().clear_all_commands();

    get_game_logic()
        .lock()
        .unwrap()
        .set_game_mode(GAME_SINGLE_PLAYER);
    let mut translator = CommandTranslator::new();
    let disposition =
        translator.translate_game_message(&GameMessage::new(GameMessageType::MetaAllCheer));

    assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
    assert!(
        get_command_list()
            .read()
            .unwrap()
            .snapshot_messages()
            .is_empty()
    );

    get_game_logic().lock().unwrap().set_game_mode(GAME_LAN);
    let mut translator = CommandTranslator::new();
    let disposition =
        translator.translate_game_message(&GameMessage::new(GameMessageType::MetaAllCheer));

    assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
    let messages = get_command_list().read().unwrap().snapshot_messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].get_type(), &GameMessageType::DoCheer);

    get_game_logic()
        .lock()
        .unwrap()
        .set_game_mode(GAME_SINGLE_PLAYER);
    get_command_list().write().unwrap().clear_all_commands();
}

#[test]
fn test_meta_toggle_fast_forward_replay_only_toggles_in_replay() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    game_engine::common::ini::ini_game_data::init_global_data();
    let global_data = get_global_data().expect("global data initialized");
    global_data.write().tivo_fast_mode = false;

    get_game_logic()
        .lock()
        .unwrap()
        .set_game_mode(GAME_SINGLE_PLAYER);
    let mut translator = CommandTranslator::new();
    let disposition = translator.translate_game_message(&GameMessage::new(
        GameMessageType::MetaToggleFastForwardReplay,
    ));

    assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
    assert!(!global_data.read().tivo_fast_mode);

    get_game_logic().lock().unwrap().set_game_mode(GAME_REPLAY);
    let mut translator = CommandTranslator::new();
    let disposition = translator.translate_game_message(&GameMessage::new(
        GameMessageType::MetaToggleFastForwardReplay,
    ));

    assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
    assert!(global_data.read().tivo_fast_mode);

    let mut translator = CommandTranslator::new();
    translator.translate_game_message(&GameMessage::new(
        GameMessageType::MetaToggleFastForwardReplay,
    ));
    assert!(!global_data.read().tivo_fast_mode);

    get_game_logic()
        .lock()
        .unwrap()
        .set_game_mode(GAME_SINGLE_PLAYER);
}

#[test]
fn test_meta_demo_instant_quit_sets_engine_quitting_and_clears_game() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let engine = init_game_engine();
    engine.lock().set_quitting(false);
    get_game_logic()
        .lock()
        .unwrap()
        .set_game_mode(GAME_SINGLE_PLAYER);

    let mut translator = CommandTranslator::new();
    let disposition =
        translator.translate_game_message(&GameMessage::new(GameMessageType::MetaDemoInstantQuit));

    assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
    assert!(engine.lock().get_quitting());
    assert_eq!(get_game_logic().lock().unwrap().get_game_mode(), GAME_NONE);

    engine.lock().set_quitting(false);
    get_game_logic()
        .lock()
        .unwrap()
        .set_game_mode(GAME_SINGLE_PLAYER);
}

#[test]
fn test_unimplemented_cpp_meta_commands_are_consumed_without_commands() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();

    for message_type in [
        GameMessageType::MetaDeploy,
        GameMessageType::MetaFollow,
        GameMessageType::MetaChatPlayers,
        GameMessageType::MetaChatAllies,
        GameMessageType::MetaChatEveryone,
    ] {
        get_command_list().write().unwrap().clear_all_commands();
        let mut translator = CommandTranslator::new();

        let disposition = translator.translate_game_message(&GameMessage::new(message_type));

        assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
        assert!(
            get_command_list()
                .read()
                .unwrap()
                .snapshot_messages()
                .is_empty()
        );
    }
}

#[test]
fn test_pending_command_for_beacon_position() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {
    let _guard = test_state_lock();
    let position = Coord3D::new(123.0, 456.0, 7.0);
    let place = PendingCommand {
        command_type: CommandType::PlaceBeacon,
        options: 0x20,
        source_object_id: 0,
        cursor_name: String::new(),
        invalid_cursor_name: String::new(),
        radius_cursor_type: String::new(),
    };
    let remove = PendingCommand {
        command_type: CommandType::RemoveBeacon,
        options: 0x20,
        source_object_id: 0,
        cursor_name: String::new(),
        invalid_cursor_name: String::new(),
        radius_cursor_type: String::new(),
    };

    assert!(matches!(
        pending_command_for_position(&place, position.clone(), None, ui),
        Some(GameMessageType::PlaceBeacon(_))
    ));
    assert!(matches!(
        pending_command_for_position(&remove, position, None, ui),
        Some(GameMessageType::RemoveBeacon(_))
    ));
    });
}

#[test]
fn test_pending_command_for_evacuate_position_emits_location_payload() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {
    let _guard = test_state_lock();
    let target = Coord3D::new(11.0, 22.0, 0.0);
    let evac_need_pos = PendingCommand {
        command_type: CommandType::Evacuate,
        options: CMD_NEED_TARGET_POS,
        source_object_id: 0,
        cursor_name: String::new(),
        invalid_cursor_name: String::new(),
        radius_cursor_type: String::new(),
    };
    let evac_no_pos = PendingCommand {
        command_type: CommandType::Evacuate,
        options: 0,
        source_object_id: 0,
        cursor_name: String::new(),
        invalid_cursor_name: String::new(),
        radius_cursor_type: String::new(),
    };

    assert_eq!(
        pending_command_for_position(&evac_need_pos, target.clone(), None, ui),
        Some(GameMessageType::EvacuateAtLocation(target))
    );
    assert_eq!(
        pending_command_for_position(&evac_no_pos, Coord3D::new(1.0, 2.0, 0.0), None, ui),
        Some(GameMessageType::Evacuate)
    );
    });
}

#[test]
fn test_pending_command_maps_special_power_and_combatdrop_variants() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {
    let _guard = test_state_lock();
    let pos = Coord3D::new(50.0, 60.0, 0.0);
    let target = 222;

    ui.clear_pending_special_power();
    ui.set_pending_special_power(17, CMD_NEED_TARGET_POS, 88);

    let special_obj = PendingCommand {
        command_type: CommandType::DoSpecialPowerAtObject,
        options: CMD_NEED_TARGET_ENEMY_OBJECT,
        source_object_id: 0,
        cursor_name: String::new(),
        invalid_cursor_name: String::new(),
        radius_cursor_type: String::new(),
    };
    let special_pos = PendingCommand {
        command_type: CommandType::DoSpecialPowerAtLocation,
        options: CMD_NEED_TARGET_POS,
        source_object_id: 0,
        cursor_name: String::new(),
        invalid_cursor_name: String::new(),
        radius_cursor_type: String::new(),
    };
    let combat_obj = PendingCommand {
        command_type: CommandType::CombatDropAtObject,
        options: CMD_NEED_TARGET_ENEMY_OBJECT,
        source_object_id: 0,
        cursor_name: String::new(),
        invalid_cursor_name: String::new(),
        radius_cursor_type: String::new(),
    };
    let combat_pos = PendingCommand {
        command_type: CommandType::CombatDropAtLocation,
        options: CMD_NEED_TARGET_POS,
        source_object_id: 0,
        cursor_name: String::new(),
        invalid_cursor_name: String::new(),
        radius_cursor_type: String::new(),
    };
    let fire_obj = PendingCommand {
        command_type: CommandType::DoAttackObject,
        options: CMD_NEED_TARGET_ENEMY_OBJECT,
        source_object_id: 1,
        cursor_name: String::new(),
        invalid_cursor_name: String::new(),
        radius_cursor_type: String::new(),
    };
    let fire_pos = PendingCommand {
        command_type: CommandType::DoAttackObject,
        options: CMD_NEED_TARGET_ENEMY_OBJECT | CMD_ATTACK_OBJECTS_POSITION,
        source_object_id: 2,
        cursor_name: String::new(),
        invalid_cursor_name: String::new(),
        radius_cursor_type: String::new(),
    };

    assert_eq!(
        pending_command_for_object(&special_obj, target, ui),
        Some(GameMessageType::DoSpecialPowerAtObject(
            17,
            target,
            CMD_NEED_TARGET_POS,
            88
        ))
    );
    assert_eq!(
        pending_command_for_position(&special_pos, pos.clone(), None, ui),
        Some(GameMessageType::DoSpecialPowerAtLocation(
            17,
            pos.clone(),
            -1.0,
            generals_game_domain::primitives::INVALID_ID,
            CMD_NEED_TARGET_POS,
            88,
        ))
    );
    assert_eq!(
        pending_command_for_position(&special_pos, pos.clone(), Some(target), ui),
        Some(GameMessageType::DoSpecialPowerAtLocation(
            17,
            pos.clone(),
            -1.0,
            target,
            CMD_NEED_TARGET_POS,
            88,
        ))
    );
    assert_eq!(
        pending_command_for_object(&combat_obj, target, ui),
        Some(GameMessageType::CombatDropAtObject(target))
    );
    assert_eq!(
        pending_command_for_position(&combat_pos, pos.clone(), None, ui),
        Some(GameMessageType::CombatDropAtLocation(pos))
    );
    assert_eq!(
        pending_command_for_object(&fire_obj, target, ui),
        Some(GameMessageType::DoWeaponAtObject(1, target))
    );
    assert_eq!(pending_command_for_object(&fire_pos, target, ui), None);
    assert_eq!(
        pending_command_for_position(&fire_pos, Coord3D::new(7.0, 8.0, 0.0), Some(target), ui),
        Some(GameMessageType::DoWeaponAtLocation(
            2,
            Coord3D::new(7.0, 8.0, 0.0)
        ))
    );

    ui.clear_pending_special_power();
    });
}

#[test]
fn test_pending_special_power_hover_uses_valid_gui_hint() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {
    let _guard = test_state_lock();
    ui.clear_pending_command();
    ui.clear_pending_special_power();
    ui.set_pending_command(
        CommandType::DoSpecialPowerAtLocation,
        CMD_NEED_TARGET_POS,
        0,
    );
    ui.set_pending_special_power(42, CMD_NEED_TARGET_POS, 9);

    let mut translator = CommandTranslator::new();
    translator.current_selection.insert(1);
    let hints = translator.handle_mouseover_location_hint(&Coord3D::new(1.0, 2.0, 0.0), ui);
    assert_eq!(hints, vec![GameMessageType::ValidGUICommandHint]);

    ui.clear_pending_command();
    ui.clear_pending_special_power();
    });
}

#[test]
fn test_pending_command_helper_masks_and_object_mapping() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {
    let _guard = test_state_lock();
    assert!(pending_command_accepts_object(CMD_NEED_TARGET_ENEMY_OBJECT));
    assert!(pending_command_accepts_position(CMD_NEED_TARGET_POS));
    assert!(!pending_command_accepts_object(CMD_NEED_TARGET_POS));
    assert!(!pending_command_accepts_position(
        CMD_NEED_TARGET_ENEMY_OBJECT
    ));

    let pending = PendingCommand {
        command_type: CommandType::Dock,
        options: 0,
        source_object_id: 99,
        cursor_name: String::new(),
        invalid_cursor_name: String::new(),
        radius_cursor_type: String::new(),
    };
    assert!(matches!(
        pending_command_for_object(&pending, 321, ui),
        Some(GameMessageType::Dock(321))
    ));
    });
}

#[test]
fn test_pending_command_click_falls_back_to_invalid_gui_hint_when_unresolved() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {
    let _guard = test_state_lock();
    ui.clear_pending_command();
    ui.set_pending_command(CommandType::Enter, CMD_NEED_TARGET_ENEMY_OBJECT, 0);

    let mut translator = CommandTranslator::new();
    let result = translator.resolve_pending_command_click(
        0,
        Some(0),
        None,
        &Coord3D::new(0.0, 0.0, 0.0),
        ui,
    );

    assert_eq!(result, vec![GameMessageType::InvalidGUICommandHint]);

    ui.clear_pending_command();
    });
}

#[test]
fn test_pending_set_rally_point_fans_out_to_all_selected_sources() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let pending = PendingCommand {
        command_type: CommandType::SetRallyPoint,
        options: CMD_NEED_TARGET_POS,
        source_object_id: 0,
        cursor_name: String::new(),
        invalid_cursor_name: String::new(),
        radius_cursor_type: String::new(),
    };
    let mut selection = HashSet::new();
    selection.insert(7);
    selection.insert(3);
    let position = Coord3D::new(11.0, 22.0, 0.0);

    let messages =
        with_receiving_ui(|ui| pending_command_messages_for_position(&pending, position.clone(), &selection, None, ui));
    assert_eq!(
        messages,
        vec![
            GameMessageType::SetRallyPoint(3, position.clone()),
            GameMessageType::SetRallyPoint(7, position),
        ]
    );
}

#[test]
fn test_point_click_is_actionable_matches_cpp_gating() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    assert!(point_click_is_actionable(false, false, false));
    assert!(!point_click_is_actionable(false, true, false));
    assert!(point_click_is_actionable(false, true, true));
    assert!(!point_click_is_actionable(true, false, false));
    assert!(point_click_is_actionable(true, true, false));
    assert!(point_click_is_actionable(true, false, true));
}

#[test]
fn test_raw_right_button_up_does_not_issue_commands() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {
    let _guard = test_state_lock();
    let mut translator = CommandTranslator::new();
    translator.current_selection.insert(42);
    translator.force_attack_mode = true;

    ui.clear_pending_command();
    ui.set_pending_command(CommandType::Enter, CMD_NEED_TARGET_ENEMY_OBJECT, 0);
    let mut window_query = noop_window_query;
    let messages =
        translator.handle_mouse_button_up(&ICoord2D::new(50, 75), MouseButton::Right, 0, 2, &mut window_query, ui);
    assert!(messages.is_empty());
    assert!(ui.get_pending_command().is_some());
    ui.clear_pending_command();
    });
}

#[test]
fn test_raw_right_button_up_click_clears_pending_build_placement() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {
    let _guard = test_state_lock();
    let mut translator = CommandTranslator::new();

    ui.place_build_available(Some("TestStructure".to_string()), Some(77));
    assert_eq!(ui.get_pending_place_source_object_id(), 77);

    let down = GameMessage::new(GameMessageType::RawMouseRightButtonDown(
        ICoord2D::new(10, 20),
        0,
        100,
    ));
    let up = GameMessage::new(GameMessageType::RawMouseRightButtonUp(
        ICoord2D::new(10, 20),
        0,
        120,
    ));

    assert_eq!(
        translator.translate_with_window_query(&down, &mut noop_window_query, ui),
        GameMessageDisposition::KeepMessage
    );
    assert_eq!(
        translator.translate_with_window_query(&up, &mut noop_window_query, ui),
        GameMessageDisposition::KeepMessage
    );
    assert_eq!(ui.get_pending_place_source_object_id(), 0);
    assert!(ui.get_pending_place_template().is_none());
    });
}

#[test]
fn test_raw_right_button_up_regular_mouse_deselects_current_selection() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {
    let _guard = test_state_lock();
    game_engine::common::ini::ini_game_data::init_global_data();
    let previous_alt_mouse = get_global_data()
        .map(|data| data.read().use_alternate_mouse)
        .unwrap_or(false);
    if let Some(data) = get_global_data() {
        data.write().use_alternate_mouse = false;
    }

    let mut translator = CommandTranslator::new();
    translator.current_selection.insert(42);
    ui.clear_pending_command();
    ui.place_build_available(None, None);

    let down = GameMessage::new(GameMessageType::RawMouseRightButtonDown(
        ICoord2D::new(10, 20),
        0,
        100,
    ));
    let up = GameMessage::new(GameMessageType::RawMouseRightButtonUp(
        ICoord2D::new(10, 20),
        0,
        120,
    ));

    assert_eq!(
        translator.translate_game_message(&down),
        GameMessageDisposition::KeepMessage
    );
    assert_eq!(
        translator.translate_game_message(&up),
        GameMessageDisposition::KeepMessage
    );
    assert!(translator.current_selection.is_empty());

    if let Some(data) = get_global_data() {
        data.write().use_alternate_mouse = previous_alt_mouse;
    }
    });
}

#[test]
fn test_command_translator_keeps_raw_right_down_up_for_cpp_forwarding_parity() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let mut translator = CommandTranslator::new();

    let down = GameMessage::new(GameMessageType::RawMouseRightButtonDown(
        ICoord2D::new(30, 40),
        0,
        10,
    ));
    let up = GameMessage::new(GameMessageType::RawMouseRightButtonUp(
        ICoord2D::new(30, 40),
        0,
        20,
    ));

    assert_eq!(
        translator.translate_game_message(&down),
        GameMessageDisposition::KeepMessage
    );
    assert_eq!(
        translator.translate_game_message(&up),
        GameMessageDisposition::KeepMessage
    );
}

#[test]
fn test_pending_object_command_hovering_location_returns_invalid_gui_hint() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {
    let _guard = test_state_lock();
    ui.clear_pending_command();
    ui.set_pending_command(CommandType::Enter, CMD_NEED_TARGET_ENEMY_OBJECT, 0);

    let mut translator = CommandTranslator::new();
    translator.current_selection.insert(1);
    let hints = translator.handle_mouseover_location_hint(&Coord3D::new(10.0, 20.0, 0.0), ui);
    assert_eq!(hints, vec![GameMessageType::InvalidGUICommandHint]);

    ui.clear_pending_command();
    });
}

#[test]
fn test_right_click_alt_mouse_does_not_execute_pending_position_command() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {
    let _guard = test_state_lock();
    game_engine::common::ini::ini_game_data::init_global_data();
    let previous_alt_mouse = get_global_data()
        .map(|data| data.read().use_alternate_mouse)
        .unwrap_or(false);
    if let Some(data) = get_global_data() {
        data.write().use_alternate_mouse = true;
    }

    ui.clear_pending_command();
    ui.set_pending_command(CommandType::DoAttackMoveTo, CMD_NEED_TARGET_POS, 0);

    let mut translator = CommandTranslator::new();
    let region = IRegion2D {
        x: 10,
        y: 20,
        width: 0,
        height: 0,
    };
    let mut window_query = noop_window_query;
    let messages = translator.handle_point_click(&region, true, &mut window_query, ui);
    assert!(messages.is_empty());
    assert!(ui.get_pending_command().is_some());

    if let Some(data) = get_global_data() {
        data.write().use_alternate_mouse = previous_alt_mouse;
    }
    ui.clear_pending_command();
    });
}

#[test]
fn test_double_click_guard_command_gated_by_mouse_mode() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    game_engine::common::ini::ini_game_data::init_global_data();
    let (previous_alt_mouse, previous_double_click_attack_move) = get_global_data()
        .map(|data| {
            let data = data.read();
            (data.use_alternate_mouse, data.double_click_attack_move)
        })
        .unwrap_or((false, false));

    if let Some(data) = get_global_data() {
        let mut data = data.write();
        data.use_alternate_mouse = true;
        data.double_click_attack_move = true;
    }

    let translator = CommandTranslator::new();
    let region = IRegion2D {
        x: 4,
        y: 6,
        width: 0,
        height: 0,
    };

    let right = with_receiving_ui(|ui| translator.try_double_click_guard_command(&region, true, ui));
    assert!(matches!(
        right,
        Some(GameMessageType::DoGuardPosition(_, 0))
    ));
    let left = with_receiving_ui(|ui| translator.try_double_click_guard_command(&region, false, ui));
    assert!(left.is_none());

    if let Some(data) = get_global_data() {
        let mut data = data.write();
        data.use_alternate_mouse = previous_alt_mouse;
        data.double_click_attack_move = previous_double_click_attack_move;
    }
}

#[test]
fn force_attack_object_without_receiving_world_fails_closed() {
    crate::test_support::ensure_ambient_host();
    let selection = HashSet::from([78_900]);
    assert_eq!(
        selection_force_attack_object_result_in_world(Some(0), &selection, 78_901, None),
        CanAttackResult::NotPossible
    );
}


#[test]
fn evaluate_context_action_checks_hijack_before_enter_and_attack() {
    crate::test_support::ensure_ambient_host();
    // C++ CommandXlat.cpp:1856-1962 — hijack/carbomb/sabotage before enter/attack.
    let src = include_str!("command_translator.rs");
    let start = src
        .find("fn evaluate_context_action")
        .expect("evaluate_context_action");
    let body = &src[start..start + 8000];
    let hijack = body.find("can_hijack_target").expect("hijack");
    let carbomb = body
        .find("can_convert_to_carbomb_target")
        .expect("carbomb");
    let sabotage = body
        .find("can_sabotage_target")
        .expect("sabotage");
    let enter = body.find("can_enter_target").expect("enter");
    let attack = body.find("attack_result").expect("attack");
    assert!(
        hijack < carbomb && carbomb < sabotage && sabotage < enter && enter < attack,
        "evaluateContextCommand order must be hijack, carbomb, sabotage, enter, attack"
    );
}

#[test]
fn select_next_worker_is_dozer_only_and_looks_at() {
    crate::test_support::ensure_ambient_host();
    // C++ CommandXlat.cpp:2573-2798 MSG_META_SELECT_NEXT/PREV_WORKER.
    let _guard = test_state_lock();
    let team = setup_local_player_team();
    let dozer = register_test_object(
        78_080,
        vec![KindOf::Selectable, KindOf::Dozer],
        team.clone(),
    );
    let _harvester =
        register_test_object(78_081, vec![KindOf::Selectable, KindOf::Harvester], team);
    set_test_object_position(&dozer, 40.0, 10.0, 0.0);

    let messages = handle_select_next_or_prev_worker(true, 0, None);
    assert_eq!(messages.len(), 1);
    match &messages[0] {
        GameMessageType::CreateSelectedGroup(true, ids) => {
            assert_eq!(ids.as_slice(), &[78_080]);
        }
        other => panic!("expected CreateSelectedGroup dozer, got {other:?}"),
    }

    OBJECT_REGISTRY.unregister_object(78_080);
    OBJECT_REGISTRY.unregister_object(78_081);
}

