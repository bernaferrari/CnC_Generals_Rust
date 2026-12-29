//! Shared attack trace for queued direct, area and moving projectile tests.
use generals_main::command_system::{CommandType, GameCommand, ModifierKeys};
use generals_main::game_logic::{GameLogic, ObjectId};
use std::time::{Duration, UNIX_EPOCH};

// Weapon INI delays are in milliseconds and round up to whole logic frames.
pub const WIND_UP_MS: u32 = 30;

pub fn queue_attack(world: &mut GameLogic, shooters: &[ObjectId], target_id: ObjectId) {
    world.queue_command(GameCommand {
        command_type: CommandType::AttackObject { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: UNIX_EPOCH + Duration::from_secs(1),
        selected_units: shooters.to_vec(),
        modifier_keys: ModifierKeys::default(),
    });
}

pub fn assert_first_volley(world: &mut GameLogic, shooters: &[ObjectId]) {
    assert_eq!(world.get_current_frame(), 99);
    world.update();
    for source in shooters {
        let shooter = &world.host_objects()[source];
        assert_eq!(shooter.armament.weapon.as_ref().unwrap().ammo, Some(8));
        assert_eq!(shooter.weapon_discharge_marker().sequence, 0);
    }

    world.update();
    assert_eq!(world.get_current_frame(), 101);
    let mut sequences = Vec::with_capacity(shooters.len());
    for source in shooters {
        let shooter = &world.host_objects()[source];
        assert_eq!(shooter.armament.weapon.as_ref().unwrap().ammo, Some(7));
        let shot = shooter.weapon_discharge_marker();
        assert_eq!(shot.logic_frame, 100);
        sequences.push(shot.sequence);
    }
    // Simultaneous sources share one world-owned discharge sequence.
    sequences.sort_unstable();
    for (expected, actual) in (1..).zip(sequences) {
        assert_eq!(actual, expected);
    }
}

pub fn total_xp(world: &GameLogic, shooters: &[ObjectId]) -> f32 {
    shooters
        .iter()
        .filter_map(|id| world.host_object(*id))
        .map(|object| object.veterancy.experience.current)
        .sum()
}
