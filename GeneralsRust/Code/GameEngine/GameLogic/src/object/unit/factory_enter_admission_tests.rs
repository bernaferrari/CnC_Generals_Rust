//! OpenContain.cpp:856-904 and AIStates.cpp:6260-6288: admission uses the
//! container Object already borrowed by the real Enter callback.

use super::*;
use crate::action_manager::{CanEnterType, TheActionManager};
use crate::ai::states::AIStateType;
use crate::ai::{AiCommandParams, AiCommandType, CommandSourceType};
use crate::locomotor::{LocomotorTemplate, SURFACE_GROUND};
use crate::modules::ContainModuleInterface;
use crate::player::{Player, ThePlayerList};
use crate::team::Team;

fn definitions() {
    if get_thing_factory().unwrap().is_none() {
        init_thing_factory().unwrap();
    }
    if get_module_factory().unwrap().is_none() {
        init_module_factory().unwrap();
    }
    crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();
    let mut locomotor = LocomotorTemplate::new("BorrowedEnterGround".into());
    locomotor.surfaces = SURFACE_GROUND;
    locomotor.max_speed = 3.0;
    locomotor.acceleration = 0.1;
    crate::system::engine_stores::active_services().locomotor_store().register_template(locomotor);
    assert_eq!(get_thing_factory().unwrap().as_mut().unwrap().load_ini_text(
        "Object BorrowedEnterInfantry\n KindOf = INFANTRY\n Behavior = AIUpdateInterface EntryAI\n End\n Locomotor = SET_NORMAL BorrowedEnterGround\n TransportSlotCount = 1\nEnd\nObject BorrowedOpenAllowed\n KindOf = STRUCTURE\n Behavior = OpenContain Cargo\n ContainMax = 1\n AllowInsideKindOf = INFANTRY\n AllowEnemiesInside = Yes\n NumberOfExitPaths = 0\n End\nEnd\nObject BorrowedOpenDenied\n KindOf = STRUCTURE\n Behavior = OpenContain Cargo\n ContainMax = 1\n AllowInsideKindOf = INFANTRY\n AllowEnemiesInside = No\n NumberOfExitPaths = 0\n End\nEnd\n"
    ), 3);
    let __player_list_arc = ThePlayerList();
        let mut players = __player_list_arc.write().unwrap();
    players.clear();
    for id in [0, 1] {
        let mut player = Player::new(id);
        player.set_player_relationship_by_index(1 - id, crate::common::Relationship::Enemies);
        players.add_player(Arc::new(RwLock::new(player)));
    }
}

fn team(id: u32, player: u32) -> Arc<RwLock<Team>> {
    let team = Arc::new(RwLock::new(Team::new(
        format!("BorrowedEnter{id}").into(),
        id,
    )));
    team.write()
        .unwrap()
        .set_controlling_player_id(Some(player));
    team
}

struct EntryRuntime {
    _factory: ObjectFactory,
    _logic: Option<GameLogic>,
    owner: Arc<RwLock<Object>>,
    target: Arc<RwLock<Object>>,
    ai: Arc<Mutex<dyn AIUpdateInterface>>,
    target_id: ObjectID,
}

impl EntryRuntime {
    fn new(target_template: &str) -> Self {
        Self::with_logic(target_template, None)
    }
    fn new_owned(target_template: &str) -> Self {
        Self::with_logic(target_template, Some(GameLogic::new()))
    }
    fn with_logic(target_template: &str, mut logic: Option<GameLogic>) -> Self {
        let mut factory = ObjectFactory::new();
        let id = create_fixture_actor(
            &mut factory,
            &mut logic,
            "BorrowedEnterInfantry",
            Coord3D::ZERO,
            Some(team(9401, 0)),
            ObjectCreationFlags::empty(),
        )
        .unwrap();
        let target_id = create_fixture_actor(
            &mut factory,
            &mut logic,
            target_template,
            Coord3D::new(250.0, 0.0, 0.0),
            Some(team(9402, 1)),
            ObjectCreationFlags::NO_AI,
        )
        .unwrap();
        let unit = factory.get_object(id).unwrap();
        assert!(unit.is_unit());
        let owner = unit.get_base_object().unwrap();
        assert!(Arc::ptr_eq(&owner, &fixture_actor(&logic, id)));
        assert!(super::super::registry::get_unit_arc(id).is_none());
        let ai = owner.read().unwrap().get_ai_update_interface().unwrap();
        let target = factory
            .get_object(target_id)
            .unwrap()
            .get_base_object()
            .unwrap();
        Self {
            _factory: factory,
            _logic: logic,
            owner,
            target,
            ai,
            target_id,
        }
    }

    fn contain(&self) -> Arc<Mutex<dyn ContainModuleInterface>> {
        self.target.read().unwrap().get_contain().unwrap()
    }
}


#[test]
fn factory_enter_admission_enters_installed_machine_with_empty_hostile_container() {
    if !child(concat!(
        module_path!(),
        "::factory_enter_admission_enters_installed_machine_with_empty_hostile_container"
    )) {
        return;
    }
    let _serial = crate::test_sync::lock();
    definitions();
    let _frame = RestoreAmbientFrame::set(17);
    let actual = EntryRuntime::new("BorrowedOpenAllowed");
    assert!(TheActionManager::can_enter_object(
        &actual.owner.read().unwrap(),
        &actual.target.read().unwrap(),
        CommandSourceType::FromPlayer,
        CanEnterType::CheckCapacity,
    ));
    let mut command = AiCommandParams::new(AiCommandType::Enter, CommandSourceType::FromPlayer);
    command.obj = Some(actual.target_id);
    let mut ai = actual.ai.lock().unwrap();
    let set = ai
        .get_locomotor_set_clone()
        .expect("authored Normal locomotor");
    assert_eq!(set.active_name(), Some("BorrowedEnterGround"));
    assert_ne!(set.get_active().unwrap().get_legal_surfaces(), 0);
    ai.execute_command(&command).unwrap();
    let state = ai.get_current_state_id();
    let goal = ai.get_goal_object_id();
    drop(ai);
    assert_eq!(state, Some(AIStateType::Enter as u32));
    assert_eq!(goal, actual.target_id);
    assert!(Arc::ptr_eq(
        &actual.ai,
        &actual
            .owner
            .read()
            .unwrap()
            .get_ai_update_interface()
            .unwrap()
    ));
}


