use super::*;
use crate::common::{DefaultThingTemplate, WeaponBonusConditionFlags};
use crate::object::ModuleEntry;
use crate::object::registry::{OBJECT_REGISTRY, test_isolation_lock};
use crate::player::{Player, PlayerList, player_list};
use crate::team::Team;
use game_engine::common::thing::module::ModuleInterfaceType;
use std::io::Cursor;

pub(super) struct PlayerListRestore(Option<PlayerList>);

impl PlayerListRestore {
    pub(super) fn new() -> Self {
        Self(Some(std::mem::replace(
            &mut *player_list().write().unwrap(),
            PlayerList::new(),
        )))
    }
}

impl Drop for PlayerListRestore {
    fn drop(&mut self) {
        *player_list().write().unwrap() = self.0.take().unwrap();
    }
}

struct Army {
    owner: Arc<RwLock<GameObject>>,
    member: Arc<RwLock<GameObject>>,
    excluded: Arc<RwLock<GameObject>>,
    enemy: Arc<RwLock<GameObject>>,
    player: Arc<RwLock<Player>>,
    enemy_player: Arc<RwLock<Player>>,
    _players: PlayerListRestore,
}

impl Army {
    fn new() -> Self {
        let players = PlayerListRestore::new();
        let player = Arc::new(RwLock::new(Player::new(0)));
        let enemy_player = Arc::new(RwLock::new(Player::new(1)));
        {
            let __player_list_arc = player_list();
        let mut list = __player_list_arc.write().unwrap();
            list.add_player(player.clone());
            list.add_player(enemy_player.clone());
        }
        let object = |id, kind, player_id| {
            let mut object = GameObject::new_test(id, 100.0);
            let mut template = DefaultThingTemplate::new("BattlePlanMember".into());
            template.add_kind_of(kind);
            object.thing_template = Arc::new(template);
            object.set_vision_range(80.0);
            object.set_shroud_clearing_range(60.0);
            let team = Arc::new(RwLock::new(Team::new("BattlePlanArmy".into(), id + 10)));
            team.write()
                .unwrap()
                .set_controlling_player_id(Some(player_id));
            let object = Arc::new(RwLock::new(object));
            OBJECT_REGISTRY.register_object(id, &object);
            object.write().unwrap().set_team(Some(team)).unwrap();
            object
        };
        let owner = object(0x00B0_7201, KindOf::Vehicle, 0);
        let member = object(0x00B0_7202, KindOf::Vehicle, 0);
        let excluded = object(0x00B0_7203, KindOf::Structure, 0);
        let enemy = object(0x00B0_7204, KindOf::Vehicle, 1);
        // BattlePlanUpdate's callback is Player::iterateObjects in C++; seed
        // that recipient list explicitly for these raw-object fixtures.
        for object in [&owner, &member, &excluded] {
            player
                .write()
                .unwrap()
                .add_owned_object(object.read().unwrap().get_id());
        }
        enemy_player
            .write()
            .unwrap()
            .add_owned_object(enemy.read().unwrap().get_id());
        Self {
            owner,
            member,
            excluded,
            enemy,
            player,
            enemy_player,
            _players: players,
        }
    }

    fn assert_player_object_owners(&self) {
        assert_eq!(
            self.player.read().unwrap().get_all_objects(),
            vec![0x00B0_7201, 0x00B0_7202, 0x00B0_7203],
            "CPP Player::iterateObjects must visit the receiving Player's owned IDs"
        );
        assert_eq!(
            self.enemy_player.read().unwrap().get_all_objects(),
            vec![0x00B0_7204],
            "the enemy object belongs only to its actual receiving Player"
        );
    }

    fn assert_bonus(&self, scalar: f32, sight_scalar: f32, flag: WeaponBonusConditionFlags) {
        for object in [&self.owner, &self.member] {
            let object = object.read().unwrap();
            assert_eq!(
                object
                    .get_body_module()
                    .unwrap()
                    .lock()
                    .unwrap()
                    .get_damage_scalar(),
                scalar
            );
            assert_eq!(object.get_vision_range(), 80.0 * sight_scalar);
            assert_eq!(object.get_shroud_clearing_range(), 60.0 * sight_scalar);
            assert_eq!(object.get_weapon_bonus_condition(), flag);
        }
        for object in [&self.excluded, &self.enemy] {
            let object = object.read().unwrap();
            assert_eq!(
                object
                    .get_body_module()
                    .unwrap()
                    .lock()
                    .unwrap()
                    .get_damage_scalar(),
                1.0
            );
            assert_eq!(object.get_vision_range(), 80.0);
            assert_eq!(object.get_shroud_clearing_range(), 60.0);
            assert!(object.get_weapon_bonus_condition().is_empty());
        }
    }
}

impl Drop for Army {
    fn drop(&mut self) {
        for object in [&self.owner, &self.member, &self.excluded, &self.enemy] {
            OBJECT_REGISTRY.unregister_object(object.read().unwrap().get_id());
        }
    }
}

#[test]
fn player_callback_releases_battle_plan_owner_before_mutation() {
    let _lock = test_isolation_lock().lock().unwrap();
    let army = Army::new();
    let module = super::tests::make_module(army.owner.clone(), Some(1));
    // This is the same callback boundary used by onDelete. Avoid a hanging
    // test by checking the required owner write borrow before mutating it.
    let can_borrow_owner = module
        .behavior
        .with_controlling_player_mut(|_| army.owner.try_write().is_ok());
    assert_eq!(can_borrow_owner, Some(true));
}






#[test]
fn battle_plan_applies_nearest_scalar_below_one_like_cpp() {
    let _lock = test_isolation_lock().lock().unwrap();
    let army = Army::new();
    army.assert_player_object_owners();
    let mut module = super::tests::make_module(army.owner.clone(), Some(1));
    // Player.cpp3524/3536 test scalar !=1.0f, not approximate equality.
    let scalar = f32::from_bits(1.0f32.to_bits() - 1);
    let bonus = &mut module.behavior.bonuses;
    bonus.armor_scalar = scalar;
    bonus.sight_range_scalar = scalar;
    bonus.valid_kind_of = KindOf::Vehicle.cpp_mask();
    bonus.invalid_kind_of = KindOf::Structure.cpp_mask();
    bonus.hold_the_line = 1;
    army.player
        .write()
        .unwrap()
        .change_battle_plan(BattlePlanType::HoldTheLine, 1, bonus);
    army.assert_bonus(
        scalar,
        scalar,
        WeaponBonusConditionFlags::BATTLEPLAN_HOLDTHELINE,
    );
}

fn battle_plan_world_with_vision(
    parent_id: ObjectID,
    vision_id: ObjectID,
) -> (
    crate::GameLogic,
    Arc<RwLock<GameObject>>,
    Arc<RwLock<GameObject>>,
) {
    let mut logic = crate::GameLogic::new();
    let parent = Arc::new(RwLock::new(GameObject::new_test(parent_id, 100.0)));
    let vision = Arc::new(RwLock::new(GameObject::new_test(vision_id, 100.0)));
    let mut module = super::tests::make_module(parent.clone(), Some(1));
    module.behavior.vision_object_id = Some(vision_id);
    let data = module.module_data.clone();
    parent.write().unwrap().modules.push(Arc::new(ModuleEntry::new(
        "BattlePlanUpdate".into(),
        "ModuleTag_Plan".into(),
        ModuleInterfaceType::UPDATE,
        data,
        Box::new(module),
    )));
    logic.register_object(vision.clone()).unwrap();
    logic.register_object(parent.clone()).unwrap();
    (logic, parent, vision)
}

#[test]
fn owner_destroy_destroys_vision_object_through_driving_world_only() {
    let _lock = test_isolation_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let stores = Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        crate::system::engine_stores::with_active_stores(&stores, || {
            vision_destroy_body();
        });
    });
}

fn vision_destroy_body() {
    let (mut world_a, parent_a, vision_a) = battle_plan_world_with_vision(0x00B0_7401, 0x00B0_7402);
    // A second world reuses the very same IDs and must stay untouched.
    let (_world_b, parent_b, vision_b) = battle_plan_world_with_vision(0x00B0_7401, 0x00B0_7402);

    world_a.destroy_object(0x00B0_7401);

    assert!(parent_a.read().unwrap().is_destroyed());
    assert!(
        vision_a.read().unwrap().is_destroyed(),
        "C++ onDelete destroys the vision object synchronously"
    );
    assert!(!parent_b.read().unwrap().is_destroyed());
    assert!(!vision_b.read().unwrap().is_destroyed());

    world_a.cleanup_dead_objects().unwrap();
    assert!(
        world_a.find_object_by_id(0x00B0_7401).is_none()
            && world_a.find_object_by_id(0x00B0_7402).is_none(),
        "both drain in one cleanup pass"
    );
    assert!(!vision_b.read().unwrap().is_destroyed());
}
