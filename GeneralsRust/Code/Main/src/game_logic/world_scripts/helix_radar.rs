//! Host scripts `impl GameLogic` — `helix_radar`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! nuclear tanks / booby trap / helix napalm / steal cash / radar / spy
#![allow(unused_imports, non_snake_case)]
use super::super::*;

#[derive(Clone, Copy, Debug)]
pub(crate) enum StickyBombInitPosition {
    Target,
    Specific(glam::Vec3),
    ScriptPerimeter,
}

/// C++ `ActionManager.cpp:1652-1672` `SPECIAL_CASH_HACK`.
fn is_legal_superweapon_cash_hack_victim(victim: &Object, caster_team: Option<Team>) -> bool {
    use crate::game_logic::host_hero_abilities::is_cash_hack_target;
    if !victim.is_alive() {
        return false;
    }
    if !victim.is_kind_of(KindOf::Structure) {
        return false;
    }
    let Some(caster_team) = caster_team else {
        return false;
    };
    // C++ relationship ENEMIES — same-team / Neutral are not enemies.
    if victim.team == caster_team || victim.team == Team::Neutral || caster_team == Team::Neutral {
        return false;
    }
    if !victim.thing().template.capturable || victim.thing().template.immune_to_capture {
        return false;
    }
    if victim.rebuild_hole.present {
        return false;
    }
    if victim.status.under_construction
        || victim.construction_percent + 0.001 < 1.0
        || victim.status.sold
    {
        return false;
    }
    is_cash_hack_target(
        &victim.template_name,
        victim.is_kind_of(KindOf::SupplyCenter),
        victim.is_kind_of(KindOf::FSSupplyCenter),
        victim.is_kind_of(KindOf::FSBlackMarket),
        victim.is_kind_of(KindOf::FSSupplyDropzone),
    )
}

/// C++ `Object::look` lookingMask: controller `getRelationship(current->defaultTeam) == ALLIES`.
/// FFA same-faction enemies do not share RadarVanScan / SpySat ping disks.
fn looker_mask_for_controller(
    players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
    controller_id: u32,
) -> u32 {
    use game_engine::common::game_common::Relationship;
    let mut mask = 0u32;
    for &pid in players.keys() {
        if GameLogic::player_relationship_from_map(players, controller_id, pid)
            == Relationship::Allies
        {
            mask |= 1u32 << pid.min(31);
        }
    }
    if mask == 0 {
        mask = 1u32 << controller_id.min(31);
    }
    mask
}

include!("helix_radar/nuclear_tanks.rs");
include!("helix_radar/booby_trap.rs");
include!("helix_radar/helix_napalm.rs");
include!("helix_radar/crate_and_cash_hack.rs");
include!("helix_radar/radar_and_spy.rs");
include!("helix_radar/countermeasures.rs");
include!("helix_radar/tests.rs");

#[cfg(all(test, feature = "game_client"))]
#[path = "radar_grid_owner_tests.rs"]
mod radar_grid_owner_tests;

#[cfg(all(test, feature = "game_client"))]
#[path = "helix_firestorm_owner_tests.rs"]
mod helix_firestorm_owner_tests;
