use super::*;
use crate::command_button::CommandButton;
use crate::common::Coord3D;
use crate::modules::{
    BehaviorModuleInterface, SpecialPowerCommandOptions, SpecialPowerUpdateInterface,
};
use crate::object::SpecialPowerTemplate;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::special_power_module::Waypoint;
use crate::player::{Player, player_list};
use crate::system::shroud_manager::get_shroud_manager;
use crate::team::Team;
use std::sync::Mutex;

fn test_state_lock() -> parking_lot::MutexGuard<'static, ()> {
    static LOCK: parking_lot::Mutex<()> = parking_lot::const_mutex(());
    LOCK.lock()
}

struct OverridableSpecialPowerUpdate {
    active: bool,
}

impl SpecialPowerUpdateInterface for OverridableSpecialPowerUpdate {
    fn initiate_intent_to_do_special_power(
        &mut self,
        _special_power_template: &SpecialPowerTemplate,
        _target_obj: Option<ObjectID>,
        _target_pos: Option<&Coord3D>,
        _waypoint: Option<&Waypoint>,
        _command_options: SpecialPowerCommandOptions,
    ) -> bool {
        false
    }

    fn is_special_ability(&self) -> bool {
        false
    }

    fn is_special_power(&self) -> bool {
        true
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn get_command_option(&self) -> SpecialPowerCommandOptions {
        SpecialPowerCommandOptions::NONE
    }

    fn does_special_power_have_overridable_destination_active(&self) -> bool {
        self.active
    }

    fn does_special_power_have_overridable_destination(&self) -> bool {
        true
    }

    fn set_special_power_overridable_destination(&mut self, _location: &Coord3D) {}

    fn is_power_currently_in_use(&self, _command: Option<&CommandButton>) -> bool {
        self.active
    }
}

struct OverridableSpecialPowerBehavior {
    update: OverridableSpecialPowerUpdate,
}

impl BehaviorModuleInterface for OverridableSpecialPowerBehavior {
    fn get_special_power_update_interface(
        &mut self,
    ) -> Option<&mut dyn SpecialPowerUpdateInterface> {
        Some(&mut self.update)
    }
}

fn attach_overridable_special_power(obj: &mut Object, active: bool) {
    let behavior: Arc<Mutex<dyn BehaviorModuleInterface>> =
        Arc::new(Mutex::new(OverridableSpecialPowerBehavior {
            update: OverridableSpecialPowerUpdate { active },
        }));
    obj.push_behavior_module_for_test(behavior);
}

#[test]
fn can_bribe_unit_always_returns_false() {
    let obj = Object::new_test(8801, 100.0);
    let target = Object::new_test(8802, 100.0);
    assert!(!TheActionManager::can_bribe_unit(
        &obj,
        &target,
        CommandSourceType::FromPlayer
    ));
    assert!(!TheActionManager::can_bribe_unit(
        &obj,
        &target,
        CommandSourceType::FromScript
    ));
}

#[test]
fn can_cut_building_power_always_returns_false() {
    let obj = Object::new_test(8803, 100.0);
    let building = Object::new_test(8804, 100.0);
    assert!(!TheActionManager::can_cut_building_power(
        &obj,
        &building,
        CommandSourceType::FromPlayer
    ));
    assert!(!TheActionManager::can_cut_building_power(
        &obj,
        &building,
        CommandSourceType::FromAi
    ));
}

#[test]
fn can_override_special_power_destination_false_without_interface() {
    let obj = Object::new_test(8805, 100.0);
    let loc = Coord3D::new(100.0, 100.0, 0.0);
    assert!(!TheActionManager::can_override_special_power_destination(
        &obj,
        &loc,
        SpecialPowerType::SpectreGunship,
        CommandSourceType::FromPlayer,
    ));
}

#[test]
fn can_override_special_power_destination_false_when_inactive() {
    let mut obj = Object::new_test(8806, 100.0);
    attach_overridable_special_power(&mut obj, false);
    let loc = Coord3D::new(100.0, 100.0, 0.0);
    assert!(!TheActionManager::can_override_special_power_destination(
        &obj,
        &loc,
        SpecialPowerType::SpectreGunship,
        CommandSourceType::FromPlayer,
    ));
}

#[test]
fn can_override_special_power_destination_false_when_shrouded() {
    let _guard = test_state_lock();
    if let Ok(mut shroud) = get_shroud_manager().lock() {
        shroud.clear_all();
    }

    let mut obj = Object::new_test(8807, 100.0);
    attach_overridable_special_power(&mut obj, true);
    let loc = Coord3D::new(100.0, 100.0, 0.0);

    // No controlling player → invalid player index → CELLSHROUD_SHROUDED.
    assert!(!TheActionManager::can_override_special_power_destination(
        &obj,
        &loc,
        SpecialPowerType::SpectreGunship,
        CommandSourceType::FromPlayer,
    ));
}

#[test]
fn can_override_special_power_destination_true_when_active_and_unshrouded() {
    let _guard = test_state_lock();
    player_list().write().unwrap().clear();
    if let Ok(mut shroud) = get_shroud_manager().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1000.0, 1000.0);
        shroud
            .reveal_map_for_player(0)
            .expect("reveal map for player 0");
    }

    // Team::set_controlling_player_id no-ops when the dual-world registry is empty.
    let dummy_id = 0x00A0_7109;
    let dummy = Arc::new(RwLock::new(Object::new_test(dummy_id, 1.0)));
    OBJECT_REGISTRY.register_object(dummy_id, &dummy);

    let player = Arc::new(RwLock::new(Player::new(0)));
    player_list().write().unwrap().add_player(player);

    let team = Arc::new(RwLock::new(Team::new("OverrideTeam".into(), 0x00A0_7108)));
    team.write().unwrap().set_controlling_player_id(Some(0));

    let mut obj = Object::new_test(8808, 100.0);
    obj.set_team(Some(team)).unwrap();
    attach_overridable_special_power(&mut obj, true);

    assert!(
        obj.get_controlling_player_id().is_some(),
        "test object must have a controlling player index"
    );
    assert!(
        obj.find_special_power_with_overridable_destination_active(
            SpecialPowerType::SpectreGunship
        )
        .is_some(),
        "test object must expose an active overridable special power"
    );

    let loc = Coord3D::new(100.0, 100.0, 0.0);
    let partition = ThePartitionManager::get().expect("partition manager");
    assert_ne!(
        partition.get_shroud_status_for_player(0, &loc),
        game_engine::common::system::radar::CellShroudStatus::Shrouded
    );

    assert!(TheActionManager::can_override_special_power_destination(
        &obj,
        &loc,
        SpecialPowerType::SpectreGunship,
        CommandSourceType::FromPlayer,
    ));

    player_list().write().unwrap().clear();
    OBJECT_REGISTRY.unregister_object(dummy_id);
    if let Ok(mut shroud) = get_shroud_manager().lock() {
        shroud.clear_all();
    }
}

fn object_with_kinds(id: ObjectID, health: f32, kinds: &[KindOf]) -> Object {
    let mut template = crate::common::types::DefaultThingTemplate::new(format!("Test{id}"));
    for kind in kinds {
        template.add_kind_of(*kind);
    }
    let mut obj = Object::new_test(id, health);
    obj.set_template_for_test(Arc::new(template));
    obj
}

struct ReadySpecialPowerModule {
    power_type: SpecialPowerType,
    percent_ready: f32,
    template: SpecialPowerTemplate,
}

impl SpecialPowerModuleInterface for ReadySpecialPowerModule {
    fn activate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn can_activate(&self) -> bool {
        self.percent_ready >= 1.0
    }
    fn get_power_type(&self) -> u32 {
        self.power_type as u32
    }
    fn get_ready_frame(&self) -> u32 {
        0
    }
    fn is_ready(&self) -> bool {
        self.percent_ready >= 1.0
    }
    fn get_special_power_template(&self) -> Option<Arc<dyn std::any::Any>> {
        None
    }
    fn is_module_for_power(&self, template: &SpecialPowerTemplate) -> bool {
        template.get_special_power_type() == self.power_type
    }
    fn get_power_name(&self) -> String {
        self.template.get_name().to_string()
    }
    fn get_percent_ready(&self) -> f32 {
        self.percent_ready
    }
    fn pause_countdown(&mut self, _pause: bool) {}
    fn mark_special_power_triggered(&mut self, _location: Option<&Coord3D>) {}
}

struct ReadySpecialPowerBehavior {
    module: ReadySpecialPowerModule,
}

impl BehaviorModuleInterface for ReadySpecialPowerBehavior {
    fn get_special_power(&mut self) -> Option<&mut dyn SpecialPowerModuleInterface> {
        Some(&mut self.module)
    }
    fn get_special_power_module_interface(
        &mut self,
    ) -> Option<&mut dyn SpecialPowerModuleInterface> {
        Some(&mut self.module)
    }
    fn get_special_power_module_interface_const(
        &self,
    ) -> Option<&dyn SpecialPowerModuleInterface> {
        Some(&self.module)
    }
}

fn attach_ready_special_power(
    obj: &mut Object,
    power_type: SpecialPowerType,
    percent_ready: f32,
) -> SpecialPowerTemplate {
    obj.set_special_power_available(power_type, true);
    let template = SpecialPowerTemplate::new(format!("TestPower{power_type:?}"), 9000)
        .with_power_type(power_type);
    let behavior: Arc<Mutex<dyn BehaviorModuleInterface>> =
        Arc::new(Mutex::new(ReadySpecialPowerBehavior {
            module: ReadySpecialPowerModule {
                power_type,
                percent_ready,
                template: template.clone(),
            },
        }));
    obj.push_behavior_module_for_test(behavior);
    template
}

#[derive(Debug)]
struct TestContain {
    ids: Vec<ObjectID>,
    garrisonable: bool,
    max: usize,
}

impl crate::modules::ContainModuleInterface for TestContain {
    fn can_contain(&self, _object_id: ObjectID) -> bool {
        self.ids.len() < self.max
    }
    fn contain_object(&mut self, object_id: ObjectID) -> Result<(), String> {
        self.ids.push(object_id);
        Ok(())
    }
    fn release_object(&mut self, object_id: ObjectID) -> Result<(), String> {
        self.ids.retain(|id| *id != object_id);
        Ok(())
    }
    fn get_contained_objects(&self) -> std::borrow::Cow<'_, [ObjectID]> {
        std::borrow::Cow::Borrowed(&self.ids)
    }
    fn get_contained_count(&self) -> usize {
        self.ids.len()
    }
    fn get_max_capacity(&self) -> usize {
        self.max
    }
    fn is_garrisonable(&self) -> bool {
        self.garrisonable
    }
}

#[test]
fn can_do_special_power_false_without_module() {
    let mut obj = Object::new_test(8901, 100.0);
    obj.set_special_power_available(SpecialPowerType::DetonateDirtyNuke, true);
    let template = SpecialPowerTemplate::new("DirtyNuke".into(), 1)
        .with_power_type(SpecialPowerType::DetonateDirtyNuke);
    assert!(!TheActionManager::can_do_special_power(
        &obj,
        &template,
        CommandSourceType::FromPlayer,
        0,
        true,
    ));
}

#[test]
fn can_do_special_power_true_for_no_target_ready_power() {
    let mut obj = Object::new_test(8902, 100.0);
    let template =
        attach_ready_special_power(&mut obj, SpecialPowerType::DetonateDirtyNuke, 1.0);
    assert!(TheActionManager::can_do_special_power(
        &obj,
        &template,
        CommandSourceType::FromPlayer,
        0,
        true,
    ));
}

#[test]
fn can_do_special_power_false_when_not_ready() {
    let mut obj = Object::new_test(8903, 100.0);
    let template =
        attach_ready_special_power(&mut obj, SpecialPowerType::DetonateDirtyNuke, 0.5);
    assert!(!TheActionManager::can_do_special_power(
        &obj,
        &template,
        CommandSourceType::FromPlayer,
        0,
        true,
    ));
}

#[test]
fn can_do_special_power_false_for_location_or_object_powers() {
    let mut obj = Object::new_test(8904, 100.0);
    let daisy = attach_ready_special_power(&mut obj, SpecialPowerType::DaisyCutter, 1.0);
    assert!(!TheActionManager::can_do_special_power(
        &obj,
        &daisy,
        CommandSourceType::FromPlayer,
        0,
        true,
    ));
    let mut obj2 = Object::new_test(8905, 100.0);
    let emp = attach_ready_special_power(&mut obj2, SpecialPowerType::EmpPulse, 1.0);
    assert!(!TheActionManager::can_do_special_power(
        &obj2,
        &emp,
        CommandSourceType::FromPlayer,
        0,
        true,
    ));
    let mut obj3 = Object::new_test(8906, 100.0);
    let cash = attach_ready_special_power(&mut obj3, SpecialPowerType::CashHack, 1.0);
    assert!(!TheActionManager::can_do_special_power(
        &obj3,
        &cash,
        CommandSourceType::FromPlayer,
        0,
        true,
    ));
}

#[test]
fn can_do_special_power_at_location_false_without_module() {
    let obj = Object::new_test(8907, 100.0);
    let template = SpecialPowerTemplate::new("Daisy".into(), 2)
        .with_power_type(SpecialPowerType::DaisyCutter);
    let loc = Coord3D::new(100.0, 100.0, 0.0);
    assert!(!TheActionManager::can_do_special_power_at_location(
        &obj,
        &loc,
        CommandSourceType::FromPlayer,
        &template,
        None,
        0,
        true,
    ));
}

#[test]
fn can_do_special_power_at_location_false_when_shrouded() {
    let _guard = test_state_lock();
    if let Ok(mut shroud) = get_shroud_manager().lock() {
        shroud.clear_all();
    }
    let mut obj = Object::new_test(8908, 100.0);
    let template = attach_ready_special_power(&mut obj, SpecialPowerType::DaisyCutter, 1.0);
    let loc = Coord3D::new(100.0, 100.0, 0.0);
    assert!(!TheActionManager::can_do_special_power_at_location(
        &obj,
        &loc,
        CommandSourceType::FromPlayer,
        &template,
        None,
        0,
        true,
    ));
}

#[test]
fn location_target_only_matches_need_target_pos_action_manager() {
    assert!(generals_sim::special_power::is_location_target_only(
        SpecialPowerType::A10ThunderboltStrike
    ));
    assert!(generals_sim::special_power::is_location_target_only(
        SpecialPowerType::DaisyCutter
    ));
    assert!(generals_sim::special_power::is_location_target_only(
        SpecialPowerType::Frenzy
    ));
    assert!(generals_sim::special_power::is_location_target_only(
        SpecialPowerType::ParadropAmerica
    ));
    assert!(!generals_sim::special_power::is_location_target_only(
        SpecialPowerType::BattleshipBombardment
    ));
    assert!(!generals_sim::special_power::is_location_target_only(
        SpecialPowerType::MissileDefenderLaserGuidedMissiles
    ));
    assert!(!generals_sim::special_power::is_location_target_only(
        SpecialPowerType::LaunchBaikonurRocket
    ));
    assert!(!generals_sim::special_power::is_location_target_only(
        SpecialPowerType::InfantryCaptureBuilding
    ));
}

#[test]
fn no_target_matches_can_do_special_power_type_switch() {
    assert!(generals_sim::special_power::allows_no_target(
        SpecialPowerType::CiaIntelligence
    ));
    assert!(generals_sim::special_power::allows_no_target(
        SpecialPowerType::CommunicationsDownload
    ));
    assert!(generals_sim::special_power::allows_no_target(
        SpecialPowerType::DetonateDirtyNuke
    ));
    assert!(generals_sim::special_power::allows_no_target(
        SpecialPowerType::RemoteCharges
    ));
    assert!(generals_sim::special_power::allows_no_target(
        SpecialPowerType::ChangeBattlePlans
    ));
    assert!(generals_sim::special_power::allows_no_target(
        SpecialPowerType::LaunchBaikonurRocket
    ));
    assert!(!generals_sim::special_power::allows_no_target(
        SpecialPowerType::DaisyCutter
    ));
    assert!(!generals_sim::special_power::allows_no_target(
        SpecialPowerType::CashHack
    ));
    assert!(!generals_sim::special_power::allows_no_target(
        SpecialPowerType::SpySatellite
    ));
}

#[test]
fn can_do_special_power_at_location_true_when_unshrouded() {
    let _guard = test_state_lock();
    player_list().write().unwrap().clear();
    if let Ok(mut shroud) = get_shroud_manager().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1000.0, 1000.0);
        shroud
            .reveal_map_for_player(0)
            .expect("reveal map for player 0");
    }
    let dummy_id = 0x00A0_8909;
    let dummy = Arc::new(RwLock::new(Object::new_test(dummy_id, 1.0)));
    OBJECT_REGISTRY.register_object(dummy_id, &dummy);
    let player = Arc::new(RwLock::new(Player::new(0)));
    player_list().write().unwrap().add_player(player);
    let team = Arc::new(RwLock::new(Team::new("LocTeam".into(), 0x00A0_8910)));
    team.write().unwrap().set_controlling_player_id(Some(0));

    let mut obj = Object::new_test(8911, 100.0);
    obj.set_team(Some(team)).unwrap();
    let template = attach_ready_special_power(&mut obj, SpecialPowerType::DaisyCutter, 1.0);
    let loc = Coord3D::new(100.0, 100.0, 0.0);
    assert!(TheActionManager::can_do_special_power_at_location(
        &obj,
        &loc,
        CommandSourceType::FromPlayer,
        &template,
        None,
        0,
        true,
    ));

    player_list().write().unwrap().clear();
    OBJECT_REGISTRY.unregister_object(dummy_id);
    if let Ok(mut shroud) = get_shroud_manager().lock() {
        shroud.clear_all();
    }
}

#[test]
fn can_do_special_power_at_location_false_for_object_target_powers() {
    let mut obj = Object::new_test(8912, 100.0);
    let template =
        attach_ready_special_power(&mut obj, SpecialPowerType::InfantryCaptureBuilding, 1.0);
    let loc = Coord3D::new(100.0, 100.0, 0.0);
    assert!(!TheActionManager::can_do_special_power_at_location(
        &obj,
        &loc,
        CommandSourceType::FromPlayer,
        &template,
        None,
        0,
        true,
    ));
}

#[test]
fn can_do_special_power_at_object_battleship_relationship() {
    let mut obj = Object::new_test(8913, 100.0);
    let template =
        attach_ready_special_power(&mut obj, SpecialPowerType::BattleshipBombardment, 1.0);

    // No teams → Neutral → C++ allows (relationship != ALLIES).
    let neutral = Object::new_test(8914, 100.0);
    // SpecialPowerMask now covers all 1..=66 SpecialPowerType powers including
    // BattleshipBombardment; isolate relationship with check_source_requirements=false
    // (C++ still requires a module, which we attach).
    assert!(TheActionManager::can_do_special_power_at_object(
        &obj,
        &neutral,
        CommandSourceType::FromPlayer,
        &template,
        0,
        false,
    ));

    // C++ teams in reach always have a controlling player (neutral or
    // otherwise); the ally lookup resolves through that player's seeded
    // self-ALLIES entry (PlayerList.cpp:197). Mirror the reachable state.
    let ship_player = Arc::new(RwLock::new(Player::new(0)));
    player_list().write().unwrap().add_player(ship_player);
    let team = Arc::new(RwLock::new(Team::new("ShipTeam".into(), 0x00A0_8915)));
    team.write().unwrap().set_controlling_player_id(Some(0));
    obj.set_team(Some(team.clone())).unwrap();
    let mut ally = Object::new_test(8916, 100.0);
    ally.set_team(Some(team)).unwrap();
    assert!(!TheActionManager::can_do_special_power_at_object(
        &obj,
        &ally,
        CommandSourceType::FromPlayer,
        &template,
        0,
        false,
    ));

    let enemy_team = Arc::new(RwLock::new(Team::new("EnemyShip".into(), 0x00A0_8917)));
    if let (Ok(mut mine), Ok(theirs)) = (obj.get_team().unwrap().write(), enemy_team.read()) {
        mine.set_override_team_relationship(theirs.get_id(), Relationship::Enemies);
    }
    let mut enemy = Object::new_test(8918, 100.0);
    enemy.set_team(Some(enemy_team)).unwrap();
    assert!(TheActionManager::can_do_special_power_at_object(
        &obj,
        &enemy,
        CommandSourceType::FromPlayer,
        &template,
        0,
        false,
    ));

    player_list().write().unwrap().clear();
}

#[test]
fn can_do_special_power_at_object_charges_fail_closed_without_ability_update() {
    let mut obj = object_with_kinds(8919, 100.0, &[]);
    let template = attach_ready_special_power(&mut obj, SpecialPowerType::RemoteCharges, 1.0);
    let target = object_with_kinds(8920, 100.0, &[KindOf::Structure]);
    assert!(!TheActionManager::can_do_special_power_at_object(
        &obj,
        &target,
        CommandSourceType::FromPlayer,
        &template,
        0,
        false,
    ));
}

#[test]
fn can_fire_weapon_at_object_false_without_slot_weapon() {
    let obj = Object::new_test(8921, 100.0);
    let target = object_with_kinds(8922, 100.0, &[KindOf::Vehicle]);
    assert!(!TheActionManager::can_fire_weapon_at_object(
        &obj,
        &target,
        CommandSourceType::FromPlayer,
        WeaponSlotType::Primary,
    ));
    assert!(!TheActionManager::can_fire_weapon_at_object(
        &obj,
        &target,
        CommandSourceType::FromPlayer,
        WeaponSlotType::Secondary,
    ));
}

#[test]
fn can_fire_weapon_at_object_killpilot_rejects_non_vehicle() {
    let mut obj = Object::new_test(8923, 100.0);
    let mut template = crate::weapon::WeaponTemplate::new("KillPilot".into());
    template.damage_type = DamageType::KillPilot;
    template.primary_damage = 10.0;
    let mut set = crate::weapon::WeaponTemplateSet::new();
    set.set_weapon_template(WeaponSlotType::Primary, Arc::new(template));
    obj.weapon_set.add_weapon_template_set(set);
    obj.refresh_weapon_set().expect("install killpilot weapon");

    let infantry = object_with_kinds(8924, 100.0, &[KindOf::Infantry]);
    assert!(!TheActionManager::can_fire_weapon_at_object(
        &obj,
        &infantry,
        CommandSourceType::FromPlayer,
        WeaponSlotType::Primary,
    ));
}

#[test]
fn can_repair_object_requires_dozer_structure_and_not_rebuild_hole() {
    let dozer = object_with_kinds(8925, 100.0, &[KindOf::Dozer]);
    let full_building = object_with_kinds(8926, 100.0, &[KindOf::Structure]);
    assert!(!TheActionManager::can_repair_object(
        &dozer,
        &full_building,
        CommandSourceType::FromPlayer
    ));

    let mut damaged = object_with_kinds(8927, 100.0, &[KindOf::Structure]);
    if let Some(body) = damaged.get_body_module() {
        body.lock().unwrap().set_health(40.0).ok();
    }
    assert!(TheActionManager::can_repair_object(
        &dozer,
        &damaged,
        CommandSourceType::FromPlayer
    ));

    let mut hole = object_with_kinds(8928, 100.0, &[KindOf::Structure, KindOf::RebuildHole]);
    if let Some(body) = hole.get_body_module() {
        body.lock().unwrap().set_health(40.0).ok();
    }
    assert!(!TheActionManager::can_repair_object(
        &dozer,
        &hole,
        CommandSourceType::FromPlayer
    ));

    let infantry = object_with_kinds(8929, 100.0, &[KindOf::Infantry]);
    assert!(!TheActionManager::can_repair_object(
        &infantry,
        &damaged,
        CommandSourceType::FromPlayer
    ));
}

#[test]
fn can_garrison_kindof_relationship_and_capacity() {
    let vehicle = object_with_kinds(8930, 100.0, &[KindOf::Vehicle]);
    let building = object_with_kinds(8931, 100.0, &[KindOf::Structure]);
    assert!(!TheActionManager::can_garrison(
        &vehicle,
        &building,
        CommandSourceType::FromPlayer
    ));

    let no_garrison = object_with_kinds(8932, 100.0, &[KindOf::Infantry, KindOf::NoGarrison]);
    assert!(!TheActionManager::can_garrison(
        &no_garrison,
        &building,
        CommandSourceType::FromPlayer
    ));

    let mut infantry = object_with_kinds(8933, 100.0, &[KindOf::Infantry]);
    infantry.set_contain(Some(Arc::new(Mutex::new(TestContain {
        ids: Vec::new(),
        garrisonable: false,
        max: 1,
    }))));
    assert!(!TheActionManager::can_garrison(
        &infantry,
        &building,
        CommandSourceType::FromPlayer
    ));

    let mut garrisonable = object_with_kinds(8934, 100.0, &[KindOf::Structure]);
    garrisonable.set_contain(Some(Arc::new(Mutex::new(TestContain {
        ids: Vec::new(),
        garrisonable: true,
        max: 2,
    }))));
    assert!(TheActionManager::can_garrison(
        &infantry,
        &garrisonable,
        CommandSourceType::FromPlayer
    ));

    let mut full = object_with_kinds(8935, 100.0, &[KindOf::Structure]);
    full.set_contain(Some(Arc::new(Mutex::new(TestContain {
        ids: vec![1, 2],
        garrisonable: true,
        max: 2,
    }))));
    // Same missing player id on both → treated as same owner; capacity is
    // still checked via is_valid_container_for (default true). Kind-of and
    // garrisonable gates already passed above.
    assert!(TheActionManager::can_garrison(
        &infantry,
        &full,
        CommandSourceType::FromPlayer
    ));
}

// C++ ActionManager.cpp:755-771: SPAWNS_ARE_THE_WEAPONS evaluates only
// getClosestSlave(target pos); a farther slave able to attack must not
// authorize when the closest one cannot.
struct ClosestSlaveSpawn {
    closest: Arc<RwLock<Object>>,
}

type SpawnErr = Box<dyn std::error::Error + Send + Sync>;

impl crate::object::behavior::spawn_behavior::SpawnBehaviorInterface for ClosestSlaveSpawn {
    fn may_spawn_self_task_ai(&self, _r: f32) -> bool {
        false
    }
    fn on_spawn_death(
        &mut self,
        _d: ObjectID,
        _i: &mut crate::damage::DamageInfo,
    ) -> Result<(), SpawnErr> {
        Ok(())
    }
    fn get_closest_slave(&self, _pos: &Coord3D) -> Option<Arc<RwLock<Object>>> {
        Some(self.closest.clone())
    }
    fn order_slaves_to_attack_target(
        &mut self,
        _t: &Object,
        _m: i32,
        _c: CommandSourceType,
    ) -> Result<(), SpawnErr> {
        Ok(())
    }
    fn order_slaves_to_attack_position(
        &mut self,
        _p: &Coord3D,
        _m: i32,
        _c: CommandSourceType,
    ) -> Result<(), SpawnErr> {
        Ok(())
    }
    fn get_can_any_slaves_attack_specific_target(
        &self,
        _a: AbleToAttackType,
        _t: &Object,
        _c: CommandSourceType,
    ) -> CanAttackResult {
        // A farther slave could attack.
        CanAttackResult::Possible
    }
    fn get_can_any_slaves_use_weapon_against_target(
        &self,
        _a: AbleToAttackType,
        _v: &Object,
        _p: &Coord3D,
        _c: CommandSourceType,
    ) -> CanAttackResult {
        CanAttackResult::Possible
    }
    fn can_any_slaves_attack(&self) -> bool {
        true
    }
    fn order_slaves_to_go_idle(&mut self, _c: CommandSourceType) -> Result<(), SpawnErr> {
        Ok(())
    }
    fn order_slaves_disabled_until(
        &mut self,
        _d: DisabledType,
        _f: u32,
    ) -> Result<(), SpawnErr> {
        Ok(())
    }
    fn order_slaves_to_clear_disabled(&mut self, _d: DisabledType) -> Result<(), SpawnErr> {
        Ok(())
    }
    fn give_slaves_stealth_upgrade(&mut self, _g: bool) -> Result<(), SpawnErr> {
        Ok(())
    }
    fn are_all_slaves_stealthed(&self) -> bool {
        false
    }
    fn reveal_slaves(&mut self) -> Result<(), SpawnErr> {
        Ok(())
    }
    fn do_slaves_have_freedom(&self) -> bool {
        false
    }
}

struct ClosestSlaveSpawnBehavior {
    spawn: ClosestSlaveSpawn,
}

impl BehaviorModuleInterface for ClosestSlaveSpawnBehavior {
    fn get_spawn_behavior_full_interface(
        &mut self,
    ) -> Option<&mut dyn crate::object::behavior::spawn_behavior::SpawnBehaviorInterface> {
        Some(&mut self.spawn)
    }
}

#[test]
fn spawns_are_the_weapons_uses_only_closest_slave_not_any_slave() {
    let _serial = crate::test_sync::lock();
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let stores = crate::system::engine_stores::new_for_world();
        crate::system::engine_stores::with_active_stores(&stores, || {
            let closest = Arc::new(RwLock::new(Object::new_test(8951, 100.0)));
            let mut site = object_with_kinds(
                8950,
                500.0,
                &[
                    KindOf::Structure,
                    KindOf::CanAttack,
                    KindOf::SpawnsAreTheWeapons,
                ],
            );
            let behavior: Arc<Mutex<dyn BehaviorModuleInterface>> =
                Arc::new(Mutex::new(ClosestSlaveSpawnBehavior {
                    spawn: ClosestSlaveSpawn { closest },
                }));
            site.push_behavior_module_for_test(behavior);
            // Site's own WeaponSet returns NOT_POSSIBLE (masked victim), so the
            // SPAWNS_ARE_THE_WEAPONS branch decides via the closest slave only.
            let mut target = object_with_kinds(8952, 100.0, &[KindOf::Vehicle]);
            target.set_status(
                crate::MAKE_OBJECT_STATUS_MASK!(crate::common::OBJECT_STATUS_MASKED),
                true,
            );
            assert_eq!(
                TheActionManager::get_can_attack_object(
                    &site,
                    &target,
                    CommandSourceType::FromScript,
                    AbleToAttackType::NewTarget,
                ),
                ATTACKRESULT_NOT_POSSIBLE,
                "closest slave (unarmed) decides; farther armed slave must not authorize"
            );
        })
    })
}
// C++ ActionManager.cpp:772-785: a SPAWNS_ARE_THE_WEAPONS garrison
// (AmericaBuildingFirebase) with no spawn interface asks its closest rider.
// Stealthed target: the site cannot see it, the stealth-ignoring rider can,
// so only the closest-rider fallback can authorize.
#[test]
fn spawns_are_the_weapons_without_spawn_falls_back_to_closest_rider() {
    let _serial = crate::test_sync::lock();
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let stores = crate::system::engine_stores::new_for_world();
        crate::system::engine_stores::with_active_stores(&stores, || {
            let (near_id, far_id) = (0x00A0_8961, 0x00A0_8962);
            let mut near = Object::new_test(near_id, 100.0);
            near.set_position(&Coord3D::new(10.0, 0.0, 0.0)).unwrap();
            let weapon = crate::weapon::Weapon::new_at(
                Arc::new(crate::weapon::WeaponTemplate::new("RiderGun".to_string())),
                WeaponSlotType::Primary,
                0,
            );
            near.weapon_set
                .restore_weapon(WeaponSlotType::Primary, weapon);
            let mut far = Object::new_test(far_id, 100.0);
            far.set_position(&Coord3D::new(500.0, 0.0, 0.0)).unwrap();
            near.set_status(
                crate::MAKE_OBJECT_STATUS_MASK!(
                    crate::common::ObjectStatusTypes::IgnoringStealth
                ),
                true,
            );
            let near = Arc::new(RwLock::new(near));
            let far = Arc::new(RwLock::new(far));
            OBJECT_REGISTRY.register_object(far_id, &far);
            OBJECT_REGISTRY.register_object(near_id, &near);

            let mut firebase = object_with_kinds(
                8960,
                500.0,
                &[
                    KindOf::Structure,
                    KindOf::CanAttack,
                    KindOf::SpawnsAreTheWeapons,
                ],
            );
            firebase.set_contain(Some(Arc::new(Mutex::new(TestContain {
                ids: vec![far_id, near_id],
                garrisonable: true,
                max: 5,
            }))));
            let mut target = object_with_kinds(8963, 100.0, &[KindOf::Vehicle]);
            target.set_position(&Coord3D::new(0.0, 0.0, 0.0)).unwrap();
            target.set_status(
                crate::MAKE_OBJECT_STATUS_MASK!(crate::common::ObjectStatusTypes::Stealthed),
                true,
            );
            let rider_direct = near.read().unwrap().get_able_to_attack_specific_object(
                AbleToAttackType::NewTarget,
                &target,
                CommandSourceType::FromScript,
            );
            let result = TheActionManager::get_can_attack_object(
                &firebase,
                &target,
                CommandSourceType::FromScript,
                AbleToAttackType::NewTarget,
            );
            OBJECT_REGISTRY.unregister_object(near_id);
            OBJECT_REGISTRY.unregister_object(far_id);
            assert_ne!(
                rider_direct, ATTACKRESULT_NOT_POSSIBLE,
                "fixture: rider armed"
            );
            assert_eq!(
                result, rider_direct,
                "Firebase must defer to its closest rider"
            );
        })
    })
}
