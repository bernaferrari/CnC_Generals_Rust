use super::types::*;
use super::*;
use crate::command_system::SpecialPowerType;
use crate::game_logic::{ObjectId, Team};
use glam::Vec3;

// Registry fixtures admit a real common positioning phase with a local terrain
// and a cannon exactly100 units west of the authored click. At birth the
// original local X is zero, so radius/cadence fixtures begin at that cannon.
// Native GameLogic regressions separately cover real source-object positions.
pub(super) fn position_particle_fixture(reg: &mut HostSpecialPowerStrikeRegistry, frame: u32) {
    for field in &mut reg.beam_fields {
        if !field.source_axis_set {
            field.bind_source_axis(field.position - Vec3::X * 100.0);
        }
    }
    let terrain = generals_sim::terrain::TerrainMap::default();
    let random = game_engine::common::random_value::SessionRandom::default();
    reg.advance_beam_targets(frame, &terrain, &random);
}
pub(super) fn hold_particle_fixture(reg: &mut HostSpecialPowerStrikeRegistry, frame: u32) {
    position_particle_fixture(reg, frame);
    let targets: Vec<_> = reg
        .beam_fields
        .iter()
        .map(|f| (f.id, f.drive.current_target_position))
        .collect();
    for (id, position) in targets {
        assert!(reg.set_beam_override_destination(id, position, frame));
    }
}
pub(super) fn fixture_beam_ticks(
    reg: &mut HostSpecialPowerStrikeRegistry,
    frame: u32,
    objects: &[(ObjectId, Vec3, Team, bool)],
) -> Vec<HostParticleBeamTickPlan> {
    position_particle_fixture(reg, frame);
    reg.plan_due_beam_ticks(frame, objects)
}
pub(super) fn fixture_beam_complete(
    reg: &mut HostSpecialPowerStrikeRegistry,
    id: u32,
    damage: f32,
    applications: u32,
    destroyed: u32,
    frame: u32,
) {
    position_particle_fixture(reg, frame);
    reg.record_beam_tick_complete(id, damage, applications, destroyed, frame);
}
pub(super) fn fixture_beam_scorches(
    reg: &mut HostSpecialPowerStrikeRegistry,
    frame: u32,
) -> Vec<HostParticleScorchRevealEvent> {
    position_particle_fixture(reg, frame);
    reg.apply_due_beam_scorch_reveals(frame)
}

mod beam_lifecycle;
mod delivery;
mod blast_and_fields;
mod gunship_and_continuation;
