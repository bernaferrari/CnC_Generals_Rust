//! Owned fixtures and actual script walks shared by named command regressions.
use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use gamelogic::scripting::engine::ScriptEngine;

use crate::fixture_content::{FixtureObject, FixtureWeapon};

/// The shared rifle every named infantry fixture's WeaponSet names.
pub(super) const NAMED_RIFLE: &str = "OwnedNamedRifle";

/// Infantry authored like retail: an AIUpdateInterface (the source of the
/// saved BaseAI continuation, AIUpdateInterface::xfer), a WeaponSet naming
/// [`NAMED_RIFLE`] and Normal/Panic LocomotorSets.
pub(super) fn named_infantry(name: &str) -> FixtureObject {
    FixtureObject::new(name)
        .kind_of("INFANTRY CAN_ATTACK")
        .health(100.0)
        .armed(NAMED_RIFLE)
        .field("TransportSlotCount = 1")
        .field("Locomotor = SET_NORMAL BasicHumanLocomotor")
        .field("Locomotor = SET_PANIC RedguardLocomotor")
        .module("Behavior = AIUpdateInterface ModuleTag_AI\nEnd")
}

pub(super) fn world() -> (GameLogic, ObjectId, ObjectId) {
    world_with(&[], &[], "")
}

/// [`world`] whose startup content also authors a test's extra Objects,
/// Weapons and CommandButton/SpecialPower blocks. C++ builds every
/// ThingTemplate from INI before NewGame; nothing is added afterwards.
pub(super) fn world_with(
    objects: &[FixtureObject],
    weapons: &[FixtureWeapon],
    actions: &str,
) -> (GameLogic, ObjectId, ObjectId) {
    let mut world = GameLogic::new();
    world.battle.bounds.world_min = Vec3::ZERO;
    world.battle.bounds.world_max = Vec3::splat(1000.0);
    world
        .admit_locomotor_definitions(
            crate::game_logic::locomotor_bootstrap::default_host_locomotor_store(),
        )
        .expect("owned locomotor baseline");
    world.add_player(
        Player::new(1, Team::USA, "NamedOwner", true).with_script_identity("NamedOwner"),
    );
    world.add_player(
        Player::new(2, Team::China, "NamedVictim", false).with_script_identity("NamedVictim"),
    );
    let objects: Vec<_> = std::iter::once(named_infantry("OwnedNamedInfantry"))
        .chain(objects.iter().cloned())
        .collect();
    let weapons: Vec<_> = std::iter::once(FixtureWeapon::from_stats(NAMED_RIFLE, &Weapon::default()))
        .chain(weapons.iter().cloned())
        .collect();
    crate::fixture_content::admit_fixture_content_with_actions(
        &mut world, &objects, &weapons, actions,
    );
    let unit = world
        .create_object_for_player("OwnedNamedInfantry", 1, Vec3::new(50.0, 0.0, 50.0))
        .expect("create named unit object");
    let target = world
        .create_object_for_player("OwnedNamedInfantry", 2, Vec3::new(70.0, 0.0, 70.0))
        .expect("create named target object");
    world
        .host_object_mut(unit)
        .expect("named unit object must exist in world")
        .identity.name = "NamedUnit".into();
    world
        .host_object_mut(target)
        .expect("named target object must exist in world")
        .identity.name = "NamedTarget".into();
    let object = world
        .host_object_mut(unit)
        .expect("named unit object must exist for setup");
    object.set_formation(19, glam::Vec2::new(4.0, 6.0));
    object.armament.firing.max_shots_to_fire = 3;
    assert!(world.apply_unit_locomotor_set(unit, "panic"));
    assert_eq!(
        world
            .host_object(unit)
            .expect("named unit object must exist to check locomotor name")
            .motion.locomotor.cur_locomotor_name
            .as_deref(),
        Some("RedguardLocomotor")
    );
    assert_eq!(
        world
            .host_object(unit)
            .expect("named unit object must exist to check locomotor set")
            .motion.locomotor.cur_locomotor_set
            .as_deref(),
        Some("SET_PANIC")
    );
    world.initialize_receiving_named_cache_for_fixture();
    (world, unit, target)
}

pub(super) fn execute(world: &mut GameLogic, actions: &[(ScriptActionType, &str, &str)]) -> i32 {
    let mut next = None;
    for (kind, unit, target) in actions.iter().rev() {
        let mut action = ScriptAction::new(*kind);
        for name in [unit, target] {
            action
                .add_parameter(Parameter::with_string(ParameterType::Unit, (*name).into()))
                .expect("add unit parameter to script action");
        }
        action.next_action = next;
        next = Some(Box::new(action));
    }
    // A real counter after the commands calibrates the production action walk.
    let mut counter = ScriptAction::new(ScriptActionType::IncrementCounter);
    counter
        .add_parameter(Parameter::with_int(ParameterType::Int, 1))
        .expect("add increment amount parameter to counter action");
    counter
        .add_parameter(Parameter::with_string(
            ParameterType::Counter,
            "NamedObserved".into(),
        ))
        .expect("add counter name parameter to counter action");
    if let Some(head) = next.as_mut() {
        let mut tail = head.as_mut();
        while let Some(ref mut following) = tail.next_action {
            tail = following.as_mut();
        }
        tail.next_action = Some(Box::new(counter));
    } else {
        next = Some(Box::new(counter));
    }
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "OwnedNamedCommand".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(branch));
    script.action = next;
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let mut engine = ScriptEngine::new_in_published_world()
        .expect("create script engine in published world");
    engine
        .set_counter("NamedObserved", 0)
        .expect("initialize NamedObserved counter");
    engine
        .set_script_list_for_player(0, Some(Box::new(list)))
        .expect("install script list for player 0");
    let services = world.services.world_services.clone();
    gamelogic::system::engine_stores::with_world_services(&services, || {
        engine
            .update_with_driver(
                generals_sim::scripting::context::ScriptContext::at_frame(world.timing.frame),
                &mut HostScriptExecutionDriver::with_interpreter(world, &engine),
            )
            .expect("execute named command script list");
    });
    engine
        .get_counter("NamedObserved")
        .expect("read NamedObserved counter")
        .value
}
