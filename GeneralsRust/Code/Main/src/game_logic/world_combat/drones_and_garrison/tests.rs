use super::super::super::*;
use super::firepoints::{HELIX_OCCUPANT_FIRE_HEIGHT, garrison_occupant_fire_point};
use crate::game_logic::{AIState, ContainModuleKind, GameLogic, KindOf, Player, Team, ThingTemplate};
use glam::Vec3;

fn garrison_template(name: &str, immune: bool, enclosing: bool) -> ThingTemplate {
    use crate::game_logic::{ContainAdmission, ContainModuleKind, ContainModuleMetadata};
    let mut t = ThingTemplate::new(name);
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1000.0);
    t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(5),
        admission: ContainAdmission::InfantryOnly,
        immune_to_clear_building_attacks: immune,
        is_enclosing_container: enclosing,
        ..ContainModuleMetadata::default()
    };
    t
}

fn infantry_template(name: &str) -> ThingTemplate {
    let mut t = ThingTemplate::new(name);
    t.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(120.0);
    t.transport.transport_slot_count = Some(1);
    t
}

mod transport_damage;
mod garrison_occupancy;
mod firing_positions;
mod entry_and_exit;
mod defection;
mod container_lifecycle;
