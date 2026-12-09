//! C++ ActionManager.cpp:721-742 checks any nonzero slot mask only for players.

use crate::action_manager::TheActionManager;
use crate::ai::CommandSourceType;
use crate::attack::{AbleToAttackType, CanAttackResult};
use crate::common::{Coord3D, KindOf, ObjectStatusTypes, Relationship};
use crate::damage::DamageType;
use crate::helpers::TheGameLogic;
use crate::locomotor::{LocomotorTemplate, SURFACE_GROUND};
use crate::modules::AIUpdateInterface;
use crate::object::Object;
use crate::object::object_factory::{ObjectCreationFlags, ObjectFactory};
use crate::player::{Player, ThePlayerList};
use crate::team::Team;
use crate::weapon::{WeaponSlotType, WeaponTemplate, WeaponTemplateSet};
use game_engine::common::thing::module_factory::{get_module_factory, init_module_factory};
use game_engine::common::thing::thing_factory::{get_thing_factory, init_thing_factory};
use std::io::Cursor;
use std::sync::{Arc, Mutex, RwLock};

const MASK_OBJECT_SOURCE: &str = "PlayerMaskAttackInfantry";
const MASK_OBJECT_TARGET: &str = "PlayerMaskAttackTarget";
const MASK_TEAM_SOURCE: u32 = 9601;
const MASK_TEAM_TARGET: u32 = 9602;
const MASK_PLAYER_SOURCE: u32 = 0;
const MASK_PLAYER_TARGET: u32 = 1;

fn mask_definitions() {
    if get_thing_factory().unwrap().is_none() {
        init_thing_factory().unwrap();
    }
    if get_module_factory().unwrap().is_none() {
        init_module_factory().unwrap();
    }
    crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();

    let mut locomotor = LocomotorTemplate::new("PlayerMaskAttackGround".into());
    locomotor.surfaces = SURFACE_GROUND;
    locomotor.max_speed = 3.0;
    locomotor.acceleration = 0.1;
    crate::system::engine_stores::active_services().locomotor_store().register_template(locomotor);

    assert_eq!(
        get_thing_factory()
            .unwrap()
            .as_mut()
            .unwrap()
            .load_ini_text(
                "Object PlayerMaskAttackInfantry\n KindOf = INFANTRY CAN_ATTACK\n Body = ActiveBody Health\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface PlayerMaskAttackAI\n End\n Locomotor = SET_NORMAL PlayerMaskAttackGround\nEnd\nObject PlayerMaskAttackTarget\n KindOf = STRUCTURE IMMOBILE\n Body = ActiveBody Health\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n"
            ),
        2
    );

    let __player_list_arc = ThePlayerList();
        let mut players = __player_list_arc.write().unwrap();
    players.clear();
    for id in [MASK_PLAYER_SOURCE, MASK_PLAYER_TARGET] {
        let player_index = i32::try_from(id).unwrap();
        let mut player = Player::new(player_index);
        player.set_player_relationship_by_index(1 - player_index, Relationship::Enemies);
        players.add_player(Arc::new(RwLock::new(player)));
    }
}

fn mask_team(id: u32, player_id: u32) -> Arc<RwLock<Team>> {
    let team = Arc::new(RwLock::new(Team::new(
        format!("PlayerMaskTeam{id}").into(),
        id,
    )));
    team.write()
        .unwrap()
        .set_controlling_player_id(Some(player_id));
    team
}

#[derive(Clone, Copy)]
enum MaskWeapon {
    Explosion,
    Hack,
}

struct MaskAttackRuntime {
    _factory: ObjectFactory,
    source: Arc<RwLock<Object>>,
    target: Arc<RwLock<Object>>,
    ai: Arc<Mutex<dyn AIUpdateInterface>>,
}

impl MaskAttackRuntime {
    fn new(weapon: Option<MaskWeapon>, masks: [u32; 3]) -> Self {
        let mut factory = ObjectFactory::new();
        let source_id = factory
            .create_object(
                MASK_OBJECT_SOURCE,
                Coord3D::ZERO,
                Some(mask_team(MASK_TEAM_SOURCE, MASK_PLAYER_SOURCE)),
                ObjectCreationFlags::empty(),
            )
            .unwrap();
        let target_id = factory
            .create_object(
                MASK_OBJECT_TARGET,
                Coord3D::new(250.0, 0.0, 0.0),
                Some(mask_team(MASK_TEAM_TARGET, MASK_PLAYER_TARGET)),
                ObjectCreationFlags::NO_AI,
            )
            .unwrap();

        let unit = factory.get_object(source_id).unwrap();
        assert!(unit.is_unit());
        let source = unit.get_base_object().unwrap();
        assert!(Arc::ptr_eq(
            &source,
            &TheGameLogic::find_object_by_id(source_id).unwrap()
        ));
        assert!(super::super::registry::get_unit_arc(source_id).is_none());
        let target = factory
            .get_object(target_id)
            .unwrap()
            .get_base_object()
            .unwrap();
        assert!(source.read().unwrap().is_kind_of(KindOf::Infantry));
        assert!(target.read().unwrap().is_kind_of(KindOf::Structure));
        assert!(
            target.read().unwrap().get_body().is_some(),
            "authored ActiveBody"
        );
        assert_eq!(
            target
                .read()
                .unwrap()
                .get_body()
                .unwrap()
                .lock()
                .unwrap()
                .get_health(),
            100.0
        );
        let ai = source.read().unwrap().get_ai_update_interface().unwrap();

        if let Some(kind) = weapon {
            let mut template = WeaponTemplate::new("PlayerMaskAttackWeapon".into());
            template.attack_range = 1000.0;
            template.primary_damage = 10.0;
            template.damage_type = match kind {
                MaskWeapon::Explosion => DamageType::Explosion,
                MaskWeapon::Hack => DamageType::Hack,
            };
            let mut set = WeaponTemplateSet::new();
            set.set_weapon_template(WeaponSlotType::Primary, Arc::new(template));
            set.auto_choose_mask = masks;

            let mut source_guard = source.write().unwrap();
            source_guard.weapon_set.add_weapon_template_set(set);
            source_guard.refresh_weapon_set().unwrap();
            source_guard.reload_all_ammo(true).unwrap();
            let (current, slot) = source_guard
                .get_current_weapon()
                .expect("installed primary weapon instance");
            assert_eq!(slot, WeaponSlotType::Primary);
            assert_eq!(current.get_weapon_slot(), WeaponSlotType::Primary);
            assert_eq!(
                current.get_status(),
                crate::weapon::WeaponStatus::ReadyToFire
            );
        }
        {
            let mut ai = ai.lock().unwrap();
            ai.execute_command(&crate::ai::AiCommandParams::new(
                crate::ai::AiCommandType::Idle,
                CommandSourceType::FromAI,
            ))
            .unwrap();
            assert_eq!(
                ai.get_current_state_id(),
                Some(crate::ai::states::AIStateType::Idle as u32)
            );
            assert_eq!(
                ai.get_current_command(),
                Some(crate::ai::AiCommandType::Idle)
            );
        }

        Self {
            _factory: factory,
            source,
            target,
            ai,
        }
    }


}

fn mask_lower(source: &Object, target: &Object, command: CommandSourceType) -> CanAttackResult {
    source.get_able_to_attack_specific_object_for_objects(
        AbleToAttackType::NewTarget,
        target,
        command,
    )
}

fn mask_action(source: &Object, target: &Object, command: CommandSourceType) -> CanAttackResult {
    TheActionManager::get_can_attack_object(source, target, command, AbleToAttackType::NewTarget)
}





