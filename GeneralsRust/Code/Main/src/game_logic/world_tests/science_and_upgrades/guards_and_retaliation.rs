//! Behavior suite extracted from `science_and_upgrades`.
use super::*;

// These authored guard participants have AIUpdate interfaces and the retail
// AIData modifiers whose behavior the existing assertions describe. Their
// controller identity is explicit even when the test inserts an object directly.
fn guard_test_world() -> GameLogic {
    let mut world = GameLogic::new();
    world.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_inner_modifier_human: 1.1,
        guard_outer_modifier_human: 1.333,
        guard_inner_modifier_ai: 1.8,
        guard_outer_modifier_ai: 2.2,
        alert_range_modifier: 1.1,
        aggressive_range_modifier: 1.5,
        ..Default::default()
    });
    world.add_player(Player::new(0, Team::USA, "GuardHuman", true));
    world.add_player(Player::new(1, Team::China, "GuardChinaAI", false));
    world.add_player(Player::new(2, Team::GLA, "GuardGlaAI", false));
    world
}

fn guard_test_object(mut template: ThingTemplate, id: ObjectId, team: Team) -> Object {
    template.set_authored_ai_update_interface(Some(true));
    if template.ai.hijack_guard {
        crate::fixture_content::attach_fixture_behavior_module(
            &mut template,
            "ConvertToHijackedVehicleCrateCollide",
        );
    }
    let mut object = Object::new(template, id, team);
    object.owner_player_id = match team {
        Team::USA => Some(0),
        Team::China => Some(1),
        Team::GLA => Some(2),
        Team::Neutral => None,
    };
    object
}

mod guard_acquisition;
mod retaliation_and_pursuit;
mod nemesis_and_named_guards;
