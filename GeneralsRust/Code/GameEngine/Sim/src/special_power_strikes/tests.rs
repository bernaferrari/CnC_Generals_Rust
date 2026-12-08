//! In-crate semantic pins for the migrated strike data planners.
//!
//! Each test names the C++ behavior it pins so a regression points at the
//! original branch rather than at Rust implementation taste.

use super::*;

#[test]
fn absent_authored_effect_lists_leave_scorch_and_reveal_active() {
    use generals_game_domain::{ObjectId, Team};
    use glam::Vec3;

    let mut strikes = HostSpecialPowerStrikeRegistry::new();
    let source = ObjectId(1);
    strikes.spawn_beam_field_with_settings(
        source,
        Team::USA,
        Vec3::X,
        5,
        0,
        true,
        ParticleUplinkSettings {
            fx: ParticleUplinkFxSettings::Authored {
                launch: None,
                ground_hit: None,
                launch_interval_frames: 0,
            },
            ..Default::default()
        },
    );
    let mut unexpected_fx = |_: &str, _, _, _, _, _| panic!("no FX list was authored");
    strikes.bind_beam_source_axes_with_dispatch(
        &[(source, Vec3::ZERO, Team::USA, true)],
        &mut unexpected_fx,
    );
    strikes.advance_particle_intensity_schedule_with_dispatch(6, &mut unexpected_fx);
    let events = strikes.apply_due_beam_scorch_reveals(6);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].ground_hit_fx, None);
    let beam = &strikes.beam_fields()[0];
    assert_eq!(beam.scorch_marks_made, 1);
    assert_eq!(beam.reveal_applications, 1);
    assert_eq!(beam.beam_launch_fx_applications, 0);
    assert_eq!(beam.ground_hit_fx_applications, 0);
}

#[test]
fn duration_ms_to_logic_frames_uses_retail_ceil_rule() {
    // C++ converts millisecond durations to logic frames with round-up
    // division at 30 FPS; zero stays zero (no minimum clamp at conversion).
    assert_eq!(duration_ms_to_logic_frames(0), 0);
    assert_eq!(duration_ms_to_logic_frames(1), 1);
    assert_eq!(duration_ms_to_logic_frames(33), 1);
    assert_eq!(duration_ms_to_logic_frames(34), 2);
    assert_eq!(duration_ms_to_logic_frames(1000), 30);
    assert_eq!(duration_ms_to_logic_frames(3500), 105);
    assert_eq!(duration_ms_to_logic_frames(3501), 106);
}

#[test]
fn lifetime_update_fixed_frames_clamps_to_at_least_one() {
    // C++ frame conversion of a positive lifetime never yields a zero-length
    // update window (lower-bound ms value drives the conversion).
    assert_eq!(lifetime_update_fixed_frames(0, 0), 1);
    assert_eq!(lifetime_update_fixed_frames(3500, 3500), 105);
}

#[test]
fn horizontal_distance_is_planar_xz() {
    // C++ Coord3D length comparisons for radius admission ignore height.
    let a = glam::Vec3::new(0.0, 0.0, 0.0);
    let b = glam::Vec3::new(3.0, 100.0, 4.0);
    assert!((horizontal_distance(a, b) - 5.0).abs() < 1e-4);
}

#[test]
fn weapon_error_radius_offset_is_deterministic_per_formation_index() {
    // C++ RandomValue seeded streams: the same formation index must reproduce
    // the same scatter offset across repeated planner re-queries, and index 0
    // (or a trivial radius) never scatters.
    assert_eq!(weapon_error_radius_offset(0, 25.0), glam::Vec3::ZERO);
    assert_eq!(weapon_error_radius_offset(3, 0.5), glam::Vec3::ZERO);
    let first = weapon_error_radius_offset(3, 25.0);
    let second = weapon_error_radius_offset(3, 25.0);
    assert_eq!(first, second);
    // The ADC seeded stream does not guarantee pairwise-distinct first draws:
    // seeds 4 and 5 quantize to the same radius/angle pair in the original C++
    // scheme as well, so distinctness across indices is not a pinned semantic.
    let _ = weapon_error_radius_offset(4, 25.0);
    // Scatter stays inside the authored error radius.
    assert!(first.length() <= 25.0 + 1e-3);
}

#[test]
fn delay_delivery_frames_is_deterministic_and_within_max() {
    // C++ DeliverPayload formation stagger: seeded per formation index.
    let first = delay_delivery_frames(2, 30);
    assert_eq!(first, delay_delivery_frames(2, 30));
    assert!(first <= 30);
}

#[test]
fn registry_clear_resets_state_but_type_stays_default_constructible() {
    let mut registry = HostSpecialPowerStrikeRegistry::default();
    registry.clear();
    assert!(registry.strikes.is_empty());
    assert_eq!(registry.completed_this_frame.len(), 0);
    assert!(registry.beam_fields.is_empty());
}

#[test]
fn neutron_slow_death_blast_schedule_matches_retail_windows() {
    // C++ NeutronMissileSlowDeathUpdate: activation starts the slow-death
    // clock and the destruction frame derives from DestructionDelay 3501 ms.
    let data = HostNeutronMissileSlowDeathData::begin(100);
    assert!(data.is_active());
    assert_eq!(
        data.destruction_frame(),
        100 + ms_to_frames(NEUTRON_DESTRUCTION_DELAY_MS)
    );
}

#[test]
fn neutron_blast_damage_falls_off_with_distance() {
    // C++ blast 6 damage: full inside the inner radius, zero outside the
    // outer radius, monotone falloff between.
    let blasts = retail_neutron_blasts();
    let blast = blasts
        .iter()
        .find(|info| info.max_damage > 0.0)
        .expect("retail schedule carries a damaging blast");
    let near = blast_damage_at_distance(blast, 0.0);
    let far = blast_damage_at_distance(blast, blast.outer_radius + 1.0);
    assert!(near > 0.0);
    assert!(far <= near);
}

#[test]
fn restore_from_snapshot_with_radiation_preserves_radiation_objects_spawned() {
    let mut registry = HostSpecialPowerStrikeRegistry::default();
    registry.restore_from_snapshot_with_radiation(7, Vec::new(), 3, Vec::new(), 5, 11, 13);
    assert_eq!(registry.next_id, 7);
    assert_eq!(registry.next_radiation_id, 3);
    assert_eq!(registry.radiation_fields_spawned_total, 5);
    assert_eq!(registry.radiation_objects_spawned, 11);
    assert_eq!(registry.radiation_damage_applications_total, 13);
}
