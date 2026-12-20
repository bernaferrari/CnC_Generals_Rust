//! VeterancyGainCreate module - Grants initial veterancy level on creation
//!
//! C++ Source: GameLogic/Object/Create/VeterancyGainCreate.cpp

use std::sync::Arc;

use crate::helpers::TheGameLogic;
use crate::object::create::CreateModule;
use game_engine::common::rts::SCIENCE_INVALID;
use game_engine::common::thing::module::{CreateInterface, Thing as ThingTrait};

pub use generals_sim::object::create_module_data::VeterancyGainCreateModuleData;


/// VeterancyGainCreate module implementation
#[derive(Debug)]
pub struct VeterancyGainCreate {
    base: CreateModule,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl VeterancyGainCreate {
    pub fn new(
        thing: Arc<dyn ThingTrait>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        Self {
            base: CreateModule::new(thing),
            module_data,
        }
    }

    /// VeterancyGainCreate.cpp:56–75 uses the live actor and its controller.
    fn apply_starting_veterancy(&self, object: &mut crate::object::Object) {
        let (science_required, starting_level) = {
            let data = self.module_data.read();
            let data = data
                .as_any()
                .downcast_ref::<VeterancyGainCreateModuleData>()
                .expect("VeterancyGainCreate data type");
            (data.science_required, data.starting_level)
        };
        let science_ok = object.with_controlling_player(|player| {
            science_required == SCIENCE_INVALID || player.has_science(science_required)
        });
        if science_ok != Some(true) {
            return;
        }

        // C++ ExperienceTracker.cpp:75 seeds XP from the owner template's
        // ExperienceRequired, not a global default table. Read the table off
        // the already-borrowed object (the tracker's ambient owner lookup
        // would re-lock this object while we hold its write lock).
        let required: [i32; 4] =
            std::array::from_fn(|level| object.get_template().get_experience_required(level));
        let promotion = object
            .with_experience_tracker_mut(|tracker| {
                if !tracker.is_trainable() {
                    return None;
                }
                tracker
                    .set_min_veterancy_level(starting_level, &required)
                    .map(|old_level| (old_level, tracker.get_veterancy_level()))
            })
            .flatten();

        if let Some((old_level, new_level)) = promotion {
            object.on_veterancy_level_changed(old_level, new_level, true);
        }
    }
}
impl CreateInterface for VeterancyGainCreate {
    fn on_create(&self) {
        let object_id = self
            .base
            .get_thing()
            .as_object()
            .map(|obj| obj.get_object_id())
            .unwrap_or_default();
        if object_id == 0 {
            return;
        }

        let Some(object_arc) = TheGameLogic::find_object_by_id(object_id) else {
            return;
        };

        if let Ok(mut object) = object_arc.write() {
            self.apply_starting_veterancy(&mut object);
        }
    }

    fn on_create_with_owner(&self, owner: &mut dyn std::any::Any) {
        if let Some(object) = owner.downcast_mut::<crate::object::Object>() {
            self.apply_starting_veterancy(object);
        }
    }

    fn on_build_complete(&self) {
        self.base.on_build_complete();
    }

    fn should_do_on_build_complete(&self) -> bool {
        self.base.should_do_on_build_complete()
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::VeterancyLevel;
    use crate::object::ObjectThingHandle;
    use crate::object::update::ai_update::dozer_ai_update::construction_callback_tests::CompletionFixture;

    #[test]
    fn veterancy_create_promotes_the_already_borrowed_actor() {
        #[cfg(not(target_arch = "wasm32"))]
        if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
            concat!(
                module_path!(),
                "::veterancy_create_promotes_the_already_borrowed_actor"
            )
            .strip_prefix("gamelogic::")
            .unwrap(),
            "GENERALS_BORROWED_VETERANCY_CREATE_CHILD",
        ) {
            return;
        }

        let _isolation = crate::object::registry::test_isolation_lock()
            .lock()
            .unwrap();
        let fixture = CompletionFixture::new(0);
        let thing = Arc::new(ObjectThingHandle::new(&fixture.structure));
        let mut data = VeterancyGainCreateModuleData::default();
        data.starting_level = VeterancyLevel::Elite;
        let create = VeterancyGainCreate::new(
            thing,
            game_engine::common::thing::module::ModuleDataHandle::new(data),
        );
        let mut actor = fixture.structure.write().unwrap();
        actor.attach_experience_tracker_for_test(true);
        assert_eq!(actor.get_veterancy_level(), VeterancyLevel::Regular);
        assert!(actor.get_controlling_player().is_some());
        create.on_create_with_owner(&mut *actor);
        assert_eq!(actor.get_veterancy_level(), VeterancyLevel::Elite);
        // C++ ExperienceTracker.cpp:75: XP is seeded from the template's
        // ExperienceRequired (fixture Elite threshold 600), never the
        // hardcoded DEFAULT_EXPERIENCE_REQUIRED fallback table (300).
        let seeded = actor.with_experience_tracker(|tracker| tracker.get_current_experience());
        assert_eq!(seeded, Some(600));
    }
}
