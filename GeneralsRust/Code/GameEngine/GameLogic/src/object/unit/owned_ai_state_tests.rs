//! CPP AIUpdate.cpp:197/238 owns victim and mood fields; 5012/5160 transfers
//! their raw state. These fixtures prove that bounded ownership boundary,
//! not complete inherited AI wire compatibility or whole-world isolation.

use super::UnitAIUpdate;
use crate::common::{Coord3D, ObjectID};
use crate::helpers::{TheGameLogic, TheThingFactory};
use crate::modules::AIUpdateInterface;
use crate::object::Object;
use crate::object::object_factory::{ObjectCreationFlags, ObjectFactory};
use crate::system::game_logic::GameLogic;
use game_engine::common::thing::module_factory::{get_module_factory, init_module_factory};
use game_engine::common::thing::thing_factory::{get_thing_factory, init_thing_factory};
use std::io::Cursor;
use std::sync::{Arc, Mutex, RwLock};

#[path = "owned_ai_reset_tests.rs"]
mod reset_tests;

#[path = "factory_command_owner_tests.rs"]
mod factory_command_owner_tests;

#[path = "expired_command_owner_tests.rs"]
mod expired_command_owner_tests;

#[path = "contact_attack_owner_tests.rs"]
mod contact_attack_owner_tests;

#[path = "factory_busy_classification_tests.rs"]
mod factory_busy_classification_tests;

#[path = "busy_update_tests.rs"]
mod busy_update_tests;

#[path = "factory_update_owner_tests.rs"]
mod factory_update_owner_tests;

#[path = "native_fsm_step_tests.rs"]
mod native_fsm_step_tests;

#[path = "factory_enter_admission_tests.rs"]
mod factory_enter_admission_tests;

#[path = "factory_attack_query_tests.rs"]
mod factory_attack_query_tests;

#[path = "factory_attack_mask_tests.rs"]
mod factory_attack_mask_tests;

#[path = "factory_worker_owner_tests.rs"]
mod factory_worker_owner_tests;

#[path = "factory_enter_command_tests.rs"]
mod factory_enter_command_tests;
fn child(name: &str) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        matches!(
            crate::test_process::run_bounded(
                name.strip_prefix("gamelogic::").unwrap_or(name),
                "GENERALS_OWNED_AI_STATE_CHILD",
            ),
            crate::test_process::TestProcess::Child
        )
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = name;
        true
    }
}

fn definitions() {
    if get_thing_factory().unwrap().is_none() {
        init_thing_factory().unwrap();
    }
    if get_module_factory().unwrap().is_none() {
        init_module_factory().unwrap();
    }
    crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();
    assert_eq!(
        get_thing_factory().unwrap().as_mut().unwrap().load_ini_text(
            "Object OwnedAiFieldUnit\n KindOf = VEHICLE\n Behavior = AIUpdateInterface OwnedAiFields\n End\nEnd\n"
        ),
        1
    );
}

// Only compatibility fixtures allocate through the singleton. Native peers
// retain the actual driving GameLogic and the authored definition they pass.
fn create_fixture_actor(
    factory: &mut ObjectFactory,
    logic: &mut Option<GameLogic>,
    name: &str,
    position: Coord3D,
    team: Option<Arc<RwLock<crate::team::Team>>>,
    flags: ObjectCreationFlags,
) -> Result<ObjectID, Box<dyn std::error::Error + Send + Sync>> {
    if let Some(logic) = logic {
        let definition =
            TheThingFactory::find_template(name).ok_or("authored fixture definition absent")?;
        factory.prepare_object(logic, definition, position, team, flags)
    } else {
        factory.create_object(name, position, team, flags)
    }
}

fn fixture_actor(logic: &Option<GameLogic>, id: ObjectID) -> Arc<RwLock<Object>> {
    match logic {
        Some(logic) => logic.find_object_by_id(id),
        None => TheGameLogic::find_object_by_id(id),
    }
    .expect("actual driving GameLogic owns fixture actor")
}

struct FactoryRuntime {
    // A fresh bounded child retains the genuinely classified factory Unit.
    // No UNIT_REGISTRY entry, fake machine or substitute cached AI is added.
    _factory: ObjectFactory,
    _logic: Option<GameLogic>,
    owner: Arc<RwLock<Object>>,
    ai: Arc<Mutex<dyn AIUpdateInterface>>,
    id: ObjectID,
}

impl FactoryRuntime {
    fn new() -> Self {
        Self::with_logic(None)
    }
    fn new_owned() -> Self {
        Self::with_logic(Some(GameLogic::new()))
    }
    fn with_logic(mut logic: Option<GameLogic>) -> Self {
        let mut factory = ObjectFactory::new();
        let id = create_fixture_actor(
            &mut factory,
            &mut logic,
            "OwnedAiFieldUnit",
            Coord3D::new(20.0, 30.0, 0.0),
            None,
            ObjectCreationFlags::empty(),
        )
        .unwrap();
        let unit = factory.get_object(id).unwrap();
        assert!(unit.is_unit());
        let owner = unit.get_base_object().unwrap();
        assert!(Arc::ptr_eq(&owner, &fixture_actor(&logic, id)));
        assert!(super::registry::get_unit_arc(id).is_none());
        let ai = owner.read().unwrap().get_ai_update_interface().unwrap();
        Self {
            _factory: factory,
            _logic: logic,
            owner,
            ai,
            id,
        }
    }
}

struct RestoreAmbientFrame(u64);
impl RestoreAmbientFrame {
    fn set(frame: u64) -> Self {
        let mut logic = crate::system::game_logic::get_game_logic().lock().unwrap();
        let previous = logic.get_current_frame();
        logic.set_current_frame(frame);
        Self(previous)
    }
}
impl Drop for RestoreAmbientFrame {
    fn drop(&mut self) {
        crate::system::game_logic::get_game_logic()
            .lock()
            .unwrap()
            .set_current_frame(self.0);
    }
}

fn runtime(id: ObjectID) -> UnitAIUpdate {
    UnitAIUpdate::new(
        id,
        None,
        None,
        None,
        None,
        None,
        #[cfg(feature = "allow_surrender")]
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    )
}

#[test]
fn factory_ai_field_defaults_are_inert_and_ignore_ambient_clock() {
    if !child(concat!(
        module_path!(),
        "::factory_ai_field_defaults_are_inert_and_ignore_ambient_clock"
    )) {
        return;
    }
    let _serial = crate::test_sync::lock();
    definitions();
    let _frame = RestoreAmbientFrame::set(83);
    let first = FactoryRuntime::new();
    let ai = first.ai.lock().unwrap();
    assert_eq!(ai.get_current_victim(), None);
    assert_eq!(
        ai.get_next_mood_check_time(),
        0,
        "CPP ctor initializes zero"
    );
}

#[test]
fn retained_factory_same_id_ai_fields_and_query_clones_are_independent() {
    if !child(concat!(
        module_path!(),
        "::retained_factory_same_id_ai_fields_and_query_clones_are_independent"
    )) {
        return;
    }
    definitions();
    let first = FactoryRuntime::new_owned();
    let second = FactoryRuntime::new_owned();
    assert_eq!(
        first.id, second.id,
        "independent driving GameLogic owners allocate the same ID"
    );
    assert!(!Arc::ptr_eq(&first.owner, &second.owner));
    assert!(!Arc::ptr_eq(&first.ai, &second.ai));
    let queried = first
        .owner
        .read()
        .unwrap()
        .get_ai_update_interface()
        .unwrap();
    assert!(Arc::ptr_eq(&queried, &first.ai));
    {
        let mut ai = first.ai.lock().unwrap();
        ai.set_current_victim(Some(401));
        ai.set_next_mood_check_time(61);
    }
    {
        let mut ai = second.ai.lock().unwrap();
        ai.set_current_victim(Some(902));
        ai.set_next_mood_check_time(137);
    }
    assert_eq!(queried.lock().unwrap().get_current_victim(), Some(401));
    assert_eq!(queried.lock().unwrap().get_next_mood_check_time(), 61);
    assert_eq!(second.ai.lock().unwrap().get_current_victim(), Some(902));
    assert_eq!(second.ai.lock().unwrap().get_next_mood_check_time(), 137);
    {
        let mut ai = queried.lock().unwrap();
        // CPP transferAttack changes the raw victim without calling the
        // targeter setter; notifying attack goals does not change that field.
        ai.transfer_attack(401, 503);
        assert_eq!(ai.get_current_victim(), Some(503));
        ai.notify_new_victim_chosen(701);
        assert_eq!(ai.get_current_victim(), Some(503));
    }
    queried.lock().unwrap().set_current_victim(None);
    assert_eq!(first.ai.lock().unwrap().get_current_victim(), None);
    assert_eq!(second.ai.lock().unwrap().get_current_victim(), Some(902));
}



#[test]
fn cached_factory_ai_self_victim_clear_does_not_relock_own_interface() {
    if !child(concat!(
        module_path!(),
        "::cached_factory_ai_self_victim_clear_does_not_relock_own_interface"
    )) {
        return;
    }
    let _serial = crate::test_sync::lock();
    definitions();
    let actual = FactoryRuntime::new();
    let mut ai = actual.ai.lock().unwrap();
    ai.set_current_victim(Some(actual.id));
    assert_eq!(ai.get_current_victim(), Some(actual.id));
    // CPP AIUpdate.cpp:4173–4190 notifies the old target before clearing.
    // When the target is this exact runtime, notification must be local:
    // looking up and locking its cached AI again would deadlock this guard.
    ai.set_current_victim(None);
    assert_eq!(ai.get_current_victim(), None);
}


#[test]
fn factory_cpp_blocked_speed_default_precedes_first_admitted_tick() {
    if !child(concat!(
        module_path!(),
        "::factory_cpp_blocked_speed_default_precedes_first_admitted_tick"
    )) {
        return;
    }
    let _serial = crate::test_sync::lock();
    definitions();
    let _frame = RestoreAmbientFrame::set(83);
    let actual = FactoryRuntime::new();
    let ai = actual.ai.lock().unwrap();
    // AIUpdate.cpp:219: admission and Idle entry do not reset the movement cap.
    assert_eq!(ai.get_cur_max_blocked_speed(), 0.0);
    assert!(Arc::ptr_eq(
        &actual.ai,
        &actual
            .owner
            .read()
            .unwrap()
            .get_ai_update_interface()
            .unwrap()
    ));
    assert!(super::registry::get_unit_arc(actual.id).is_none());
}
