//! Bridge Common ThingFactory creation into GameLogic/GameClient systems.

use crate::common::{Coord3D, ObjectStatusMaskType as GameLogicStatusMask};
use crate::helpers::{TheGameClient, TheThingFactory};
use crate::object::Object as GameLogicObject;
use crate::object_manager::{ObjectCreationFlags, ObjectManager, get_object_manager};
use crate::team::get_team_factory;
use generals_sim::team_instance::{TeamInstanceLookupHost, resolve_object_creation_team};
use game_engine::common::thing::module as engine_module;
use game_engine::common::thing::thing_factory::{
    DrawableCreator, DrawableStatus, ObjectCreator, ObjectStatusMaskType, Team as EngineTeam,
    ThingCreationError, set_drawable_creator, set_object_creator,
};
use game_engine::common::thing::thing_template::ThingTemplate;
use std::sync::{Arc, RwLock};

#[derive(Debug)]
struct CommonObjectHandle {
    object: Arc<RwLock<GameLogicObject>>,
}

impl engine_module::Object for CommonObjectHandle {
    fn get_object_id(&self) -> game_engine::common::system::build_assistant::ObjectID {
        self.object
            .read()
            .map(|guard| guard.get_id())
            .unwrap_or(game_engine::common::system::build_assistant::INVALID_ID)
    }

    fn get_behavior_modules(&self) -> Vec<Arc<dyn engine_module::Module>> {
        self.object
            .read()
            .map(|guard| engine_module::Object::get_behavior_modules(&*guard))
            .unwrap_or_default()
    }

    fn upgrade_handle(&self) -> Option<Arc<RwLock<dyn engine_module::Object>>> {
        let arc: Arc<RwLock<dyn engine_module::Object>> = self.object.clone();
        Some(arc)
    }

    fn remove_upgrade(
        &self,
        upgrade_template: Option<&game_engine::common::system::upgrade::UpgradeTemplate>,
    ) {
        let Some(template) = upgrade_template else {
            return;
        };
        // C++ Object::removeUpgrade clears the template's own mask bit.
        let mask_bits =
            crate::common::UpgradeMaskType::from_bits_retain(template.get_mask().bits());
        if mask_bits.is_empty() {
            return;
        }

        if let Ok(mut guard) = self.object.write() {
            guard.remove_upgrade_mask(mask_bits);
        }
    }
}

#[derive(Debug)]
struct CommonDrawableHandle {
    _id: u32,
}

impl engine_module::Drawable for CommonDrawableHandle {}

#[derive(Debug)]
enum GameLogicTeamLookup {
    Compatibility,
    World(crate::team::TeamFactoryHandle),
}

impl TeamInstanceLookupHost for GameLogicTeamLookup {
    type LiveTeam = Arc<RwLock<crate::team::Team>>;

    fn find_live_team_by_id(&self, team_id: u32) -> Option<Self::LiveTeam> {
        match self {
            Self::Compatibility => get_team_factory()
                .lock()
                .ok()
                .and_then(|factory| factory.find_team_by_id(team_id)),
            Self::World(factory) => factory
                .lock()
                .ok()
                .and_then(|factory| factory.find_team_by_id(team_id)),
        }
    }
}

#[derive(Debug)]
enum GameLogicObjectManagerOwner {
    Compatibility,
    World(Arc<RwLock<ObjectManager>>),
}

impl GameLogicObjectManagerOwner {
    fn object_manager(&self) -> Arc<RwLock<ObjectManager>> {
        match self {
            Self::Compatibility => get_object_manager(),
            Self::World(objects) => Arc::clone(objects),
        }
    }
}

#[derive(Debug)]
struct GameLogicObjectCreator {
    team_lookup: GameLogicTeamLookup,
    objects: GameLogicObjectManagerOwner,
}

impl GameLogicObjectCreator {
    fn compatibility() -> Self {
        Self {
            team_lookup: GameLogicTeamLookup::Compatibility,
            objects: GameLogicObjectManagerOwner::Compatibility,
        }
    }

    fn for_world(world: &Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self {
            team_lookup: GameLogicTeamLookup::World(world.team_factory().clone()),
            objects: GameLogicObjectManagerOwner::World(Arc::clone(world.objects())),
        }
    }

    fn resolve_team(
        &self,
        team: Option<Arc<dyn EngineTeam>>,
    ) -> Option<Arc<RwLock<crate::team::Team>>> {
        resolve_object_creation_team(team, &self.team_lookup)
    }
}

impl ObjectCreator for GameLogicObjectCreator {
    fn create_object(
        &self,
        template: &ThingTemplate,
        status_bits: ObjectStatusMaskType,
        team: Option<Arc<dyn EngineTeam>>,
    ) -> Result<Box<dyn engine_module::Object>, ThingCreationError> {
        let template_name = template.get_name().to_string();
        let team_arc = self.resolve_team(team);

        // C++ friend_createObject(tmplate, statusBits, team): status is on the
        // Object before onCreate. The GameLogic birth then runs onCreate,
        // partition registration and initObject (ThingFactory.cpp:303-319).
        let mut flags = ObjectCreationFlags::from_template();
        flags.status_mask = GameLogicStatusMask::from_bits_truncate(status_bits as u64);
        let object_id = self
            .objects
            .object_manager()
            .write()
            .map_err(|_| {
                ThingCreationError::CreationFailed("ObjectManager lock poisoned".to_string())
            })?
            .create_object(&template_name, Coord3D::new(0.0, 0.0, 0.0), team_arc, flags)
            .map_err(|e| ThingCreationError::CreationFailed(e.to_string()))?;

        let base = self
            .objects
            .object_manager()
            .read()
            .map_err(|_| {
                ThingCreationError::CreationFailed("ObjectManager lock poisoned".to_string())
            })?
            .with_object(object_id, |instance| instance.base())
            .ok_or_else(|| {
                ThingCreationError::CreationFailed("Created object not found".to_string())
            })?;

        Ok(Box::new(CommonObjectHandle { object: base }))
    }
}

struct GameLogicDrawableCreator;

impl DrawableCreator for GameLogicDrawableCreator {
    fn create_drawable(
        &self,
        template: &ThingTemplate,
        _status_bits: DrawableStatus,
    ) -> Result<Box<dyn engine_module::Drawable>, ThingCreationError> {
        let Some(client) = TheGameClient::get() else {
            return Err(ThingCreationError::CreationFailed(
                "TheGameClient unavailable".to_string(),
            ));
        };
        let adapter =
            TheThingFactory::find_template(template.get_name().as_str()).ok_or_else(|| {
                ThingCreationError::CreationFailed("Template adapter unavailable".to_string())
            })?;
        let drawable_id = client.create_drawable(adapter.as_ref());
        Ok(Box::new(CommonDrawableHandle { _id: drawable_id }))
    }
}

fn install_object_creator(creator: GameLogicObjectCreator) {
    set_object_creator(Some(Arc::new(creator)));
    set_drawable_creator(Some(Arc::new(GameLogicDrawableCreator)));
}

fn install_object_creator_in(
    world: &Arc<crate::system::engine_stores::WorldServices>,
    creator: GameLogicObjectCreator,
) {
    game_engine::common::common_services::with_common_services(world.common(), || {
        set_object_creator(Some(Arc::new(creator)));
        set_drawable_creator(Some(Arc::new(GameLogicDrawableCreator)));
    });
}

/// Install the compatibility Common ThingFactory -> GameLogic/GameClient bridge.
/// Ownerless legacy callers still resolve the published world at creation time.
pub fn install_thing_factory_bridge() {
    install_object_creator(GameLogicObjectCreator::compatibility());
}

/// Install the bridge for one owning world. Object creation and team identity
/// resolution use this world's explicit managers even if another world is
/// published when the factory is invoked.
pub fn install_thing_factory_bridge_for_world(
    world: &Arc<crate::system::engine_stores::WorldServices>,
) {
    install_object_creator_in(world, GameLogicObjectCreator::for_world(world));
}

#[cfg(test)]
mod tests {
    use super::{GameLogicObjectCreator, install_thing_factory_bridge};
    use crate::system::engine_stores::{WorldServices, with_world_services};
    use game_engine::common::thing::thing_factory::{Team as EngineTeam, ThingFactory};
    use game_engine::common::thing::thing_template::ThingTemplate;
    use std::any::Any;
    use std::sync::{Arc, RwLock};

    #[test]
    fn thing_factory_bridge_installs_dual_world_creators() {
        install_thing_factory_bridge();
        let factory = ThingFactory::new();
        let dummy = ThingTemplate::new();
        let err = factory
            .new_object(&dummy, None, 0)
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(
            !err.contains("Object creator not registered"),
            "dual-world ThingFactory must be wired to GameLogic, got {err}"
        );
    }

    const TEAM_ID: u32 = 77;

    struct WireTeam;

    impl EngineTeam for WireTeam {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn team_id(&self) -> Option<u32> {
            Some(TEAM_ID)
        }
    }

    fn admit_team(
        world: &Arc<WorldServices>,
        name: &str,
    ) -> Arc<RwLock<crate::team::Team>> {
        let mut factory = world.team_factory().lock().unwrap();
        let prototype = factory
            .init_team_owned(name.into(), "".into(), false, None, None)
            .unwrap();
        factory
            .create_team_on_prototype_with_id(&prototype, TEAM_ID)
            .unwrap()
    }

    #[test]
    fn object_creator_resolves_team_in_owning_world_not_published_world() {
        let foreign = Arc::new(WorldServices::new_for_world());
        let receiving = Arc::new(WorldServices::new_for_world());
        let foreign_team = admit_team(&foreign, "ForeignSameIdTeam");
        let receiving_team = admit_team(&receiving, "ReceivingSameIdTeam");
        assert_eq!(
            foreign_team.read().unwrap().get_id(),
            receiving_team.read().unwrap().get_id()
        );

        let creator = GameLogicObjectCreator::for_world(&receiving);
        with_world_services(&foreign, || {
            let resolved = creator
                .resolve_team(Some(Arc::new(WireTeam)))
                .expect("same serialized ID exists in both worlds");
            assert!(Arc::ptr_eq(&resolved, &receiving_team));
            assert!(!Arc::ptr_eq(&resolved, &foreign_team));
        });
    }
}
