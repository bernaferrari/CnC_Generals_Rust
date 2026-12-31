//! GameLogic.cpp:2959–3019, 3699–3740, 3872–3904.
use super::GameLogic;
use crate::object::Object;
use game_engine::common::thing::update_module::{
    DisabledMaskType, DisabledType, SleepyUpdatePhase as Phase, UpdateModuleInterface,
    UpdateModulePtr, UpdateScheduleContext, UpdateSleepTime as Sleep,
};
use std::sync::{Arc, Mutex, RwLock};

type Calls = Arc<Mutex<Vec<(u32, Phase)>>>;

struct Probe {
    calls: Calls,
    phase: Phase,
    sleep: Sleep,
    wake: Option<UpdateModulePtr>,
    remove: Option<UpdateModulePtr>,
}

impl UpdateModuleInterface for Probe {
    fn get_update_phase(&self) -> Phase {
        self.phase
    }

    fn get_disabled_types_to_process(&self) -> DisabledMaskType {
        if self.phase == Phase::Physics {
            DisabledMaskType::HELD
        } else {
            DisabledMaskType::empty()
        }
    }

    fn update_scheduled(
        &mut self,
        context: &mut dyn UpdateScheduleContext,
    ) -> Result<Sleep, Box<dyn std::error::Error + Send + Sync>> {
        self.calls
            .lock()
            .unwrap()
            .push((context.frame(), self.phase));
        if let Some(module) = self.wake.take() {
            context.awaken(&module, context.frame());
        }
        if let Some(module) = self.remove.take() {
            context.unregister(&module);
        }
        Ok(self.sleep)
    }
}

fn module(calls: &Calls, phase: Phase, sleep: Sleep) -> UpdateModulePtr {
    Arc::new(RwLock::new(Probe {
        calls: Arc::clone(calls),
        phase,
        sleep,
        wake: None,
        remove: None,
    }))
}

fn setup() -> GameLogic {
    let mut logic = GameLogic::new();
    logic
        .register_object(Arc::new(RwLock::new(Object::new_test(7, 100.0))))
        .unwrap();
    logic
}

#[test]
fn sleepy_deadlines_order_phases_without_postponing_an_already_due_module() {
    let mut logic = setup();
    let calls = Calls::default();
    let late = module(&calls, Phase::Final, Sleep::Frames(2));
    let early = module(&calls, Phase::Initial, Sleep::Forever);
    logic.register_sleepy_update_module(7, late.clone(), 0);
    logic.register_sleepy_update_module(7, early.clone(), 0);
    logic.register_sleepy_update_module(7, early.clone(), 0);
    assert_eq!(logic.get_number_sleepy_updates(), 2);
    logic.update(1, || None).unwrap();
    assert!(calls.lock().unwrap().is_empty());
    logic.friend_awaken_update_module(&early, 2);
    logic.update(2, || None).unwrap();
    logic.update(3, || None).unwrap();
    logic.update(4, || None).unwrap();
    assert_eq!(
        *calls.lock().unwrap(),
        [(1, Phase::Initial), (1, Phase::Final), (3, Phase::Final)]
    );
    logic.unregister_update_module(8, early.clone());
    assert_eq!(logic.get_number_sleepy_updates(), 2);
    logic.unregister_update_module(7, early);
    assert_eq!(logic.get_number_sleepy_updates(), 1);
    logic.reset();
    assert_eq!(logic.get_number_sleepy_updates(), 0);
}

#[test]
fn callbacks_can_wake_and_remove_siblings_in_the_receiving_world() {
    let mut logic = setup();
    let mut peer = setup();
    let calls = Calls::default();
    let sleeping = module(&calls, Phase::Normal, Sleep::Forever);
    let removed = module(&calls, Phase::Final, Sleep::None);
    let driver = Arc::new(RwLock::new(Probe {
        calls: Arc::clone(&calls),
        phase: Phase::Initial,
        sleep: Sleep::Forever,
        wake: Some(sleeping.clone()),
        remove: Some(removed.clone()),
    }));
    logic.register_sleepy_update_module(7, sleeping, u32::MAX);
    logic.register_sleepy_update_module(7, removed, 1);
    logic.register_sleepy_update_module(7, driver, 1);
    peer.register_sleepy_update_module(7, module(&calls, Phase::Physics, Sleep::None), 1);
    logic.set_current_frame(1);
    logic.set_game_paused(true, false);
    logic.update(2, || None).unwrap();
    assert!(calls.lock().unwrap().is_empty());
    logic.set_game_paused(false, false);
    logic.update(2, || None).unwrap();
    assert_eq!(
        *calls.lock().unwrap(),
        [(1, Phase::Initial), (1, Phase::Normal)]
    );
    assert_eq!(logic.get_number_sleepy_updates(), 2);
    assert_eq!(peer.get_number_sleepy_updates(), 1);
    logic.destroy_object(7);
    logic.process_destroy_list().unwrap();
    assert_eq!(logic.get_number_sleepy_updates(), 0);
}

#[test]
fn disabled_modules_retry_next_frame_and_zero_sleep_cannot_spin() {
    let mut logic = setup();
    let actor = logic.find_object_by_id(7).unwrap();
    actor.write().unwrap().set_disabled(DisabledType::Held);
    let calls = Calls::default();
    for phase in [Phase::Normal, Phase::Physics] {
        logic.register_sleepy_update_module(7, module(&calls, phase, Sleep::Frames(0)), 1);
    }
    logic.set_current_frame(1);
    logic.update(2, || None).unwrap();
    assert_eq!(*calls.lock().unwrap(), [(1, Phase::Physics)]);
    actor.write().unwrap().clear_disabled(DisabledType::Held);
    logic.update(3, || None).unwrap();
    assert_eq!(
        *calls.lock().unwrap(),
        [(1, Phase::Physics), (2, Phase::Physics), (2, Phase::Normal)]
    );
}

#[test]
fn a_replacement_never_inherits_the_previous_actors_update() {
    let mut logic = setup();
    let calls = Calls::default();
    logic.register_sleepy_update_module(7, module(&calls, Phase::Initial, Sleep::None), 1);
    let old = logic.find_object_by_id(7).unwrap();
    logic.destroy_object(7);
    let replacement = Arc::new(RwLock::new(Object::new_test(7, 100.0)));
    logic.objects.register_object(7, &replacement);
    logic.register_sleepy_update_module(7, module(&calls, Phase::Final, Sleep::None), 1);
    logic.process_destroy_list().unwrap();
    assert!(old.read().unwrap().is_destroyed());
    assert_eq!(logic.get_number_sleepy_updates(), 1);
    logic.set_current_frame(1);
    logic.update(2, || None).unwrap();
    assert_eq!(*calls.lock().unwrap(), [(1, Phase::Final)]);
}

#[test]
fn failed_callback_can_be_rescheduled_without_advancing_the_world() {
    struct FailsOnce(bool);
    impl UpdateModuleInterface for FailsOnce {
        fn update_scheduled(
            &mut self,
            ctx: &mut dyn UpdateScheduleContext,
        ) -> Result<Sleep, Box<dyn std::error::Error + Send + Sync>> {
            if !std::mem::replace(&mut self.0, true) {
                return Err("intentional update failure".into());
            }
            ctx.stage_owner_destruction();
            Ok(Sleep::Forever)
        }
    }
    let mut logic = setup();
    let failing: UpdateModulePtr = Arc::new(RwLock::new(FailsOnce(false)));
    logic.register_sleepy_update_module(7, failing.clone(), 1);
    logic.set_current_frame(1);
    assert!(
        logic
            .update(2, || None)
            .unwrap_err()
            .to_string()
            .contains("intentional update failure")
    );
    assert_eq!(logic.get_frame(), 1);
    logic.friend_awaken_update_module(&failing, 3);
    logic.update(2, || None).unwrap();
    logic.update(3, || None).unwrap();
    assert!(logic.find_object_by_id(7).is_some());
    logic.update(4, || None).unwrap();
    assert!(logic.find_object_by_id(7).is_none());
    assert_eq!(logic.get_number_sleepy_updates(), 0);
}

#[test]
fn callback_can_query_its_world_and_retire_its_owner_under_the_driver_lock() {
    use crate::helpers::ClientMetaEventPort;
    use crate::system::engine_stores::{WorldServices, new_world_services, with_world_services};

    struct Retire(std::sync::Weak<WorldServices>);
    impl UpdateModuleInterface for Retire {
        fn update_scheduled(
            &mut self,
            context: &mut dyn UpdateScheduleContext,
        ) -> Result<Sleep, Box<dyn std::error::Error + Send + Sync>> {
            let world = self.0.upgrade().unwrap();
            assert_eq!(ClientMetaEventPort::new(&world).number_sleepy_updates(), 1);
            context.stage_owner_destruction();
            Ok(Sleep::None)
        }
    }

    let world = new_world_services();
    let peer = new_world_services();
    for instance in [&world, &peer] {
        let driver = instance.game_logic_mutex();
        let mut logic = driver.lock().unwrap();
        logic
            .register_object(Arc::new(RwLock::new(Object::new_test(7, 100.0))))
            .unwrap();
        logic.register_sleepy_update_module(
            7,
            Arc::new(RwLock::new(Retire(Arc::downgrade(instance)))),
            1,
        );
    }
    with_world_services(&peer, || {
        let driver = world.game_logic_mutex();
        let mut logic = driver.lock().unwrap();
        logic.set_current_frame(1);
        logic.update(2, || None).unwrap();
        assert!(logic.find_object_by_id(7).is_none());
        assert_eq!(logic.get_number_sleepy_updates(), 0);
        assert_eq!(ClientMetaEventPort::new(&peer).number_sleepy_updates(), 1);
        assert!(peer.object_registry().contains(7));
    });
}
