//! Save and restore the Player and Object owners of special-power countdowns.

use crate::command_system::SpecialPowerType;
use crate::game_logic::{GameLogic, ObjectId};

#[test]
fn same_id_worlds_keep_live_timers_and_public_rows_across_restore_and_rebuild() {
    use crate::game_logic::{
        KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team, ThingTemplate,
    };
    use crate::presentation_frame::PresentationFrame;
    fn world() -> (GameLogic, ObjectId) {
        let mut world = GameLogic::new();
        world.add_player(Player::new(1, Team::USA, "TimerOwner", true));
        let mut template = ThingTemplate::new("TimerStructure");
        template.add_kind_of(KindOf::Structure).set_health(4000.0);
        template.modules.has_special_power_create = true;
        for (index, name, power, shared) in [
            (3, "LocalTimer", SpecialPowerType::ParticleCannon, false),
            (9, "SharedTimer", SpecialPowerType::ScudStorm, true),
        ] {
            template
                .powers.special_power_modules
                .push(SpecialPowerModuleMetadata {
                    source_index: index,
                    module_tag: None,
                    module_kind: SpecialPowerModuleKind::OclSpecialPower,
                    special_power_template: name.into(),
                    special_power_template_id: index,
                    command_power: Some(power),
                    reload_time_frames: 300,
                    required_science: None,
                    public_timer: true,
                    shared_n_sync: shared,
                    shortcut_power: false,
                    update_module_starts_attack: false,
                    starts_paused: false,
                    scripted_special_power_only: false,
                    cash_bounty: None,
                    reference_object: None,
});
        }
        world.definitions.templates.insert(template.name.clone(), template);
        let id = world
            .create_object_for_player("TimerStructure", 1, glam::Vec3::ZERO)
            .unwrap();
        world.on_structure_superweapon_creation(id);
        (world, id)
    }
    let (mut a, id) = world();
    let (mut b, other) = world();
    assert_eq!(id, other);
    a.script_set_special_power_countdown(id, &SpecialPowerType::ParticleCannon, 8);
    a.script_pause_special_power_countdown(id, &SpecialPowerType::ParticleCannon, true);
    assert!(a.consume_special_power_charge_for(id, &SpecialPowerType::ScudStorm));
    b.script_set_special_power_countdown(other, &SpecialPowerType::ParticleCannon, 0);
    a.host_object_mut(id).unwrap().tick_timers(
        3.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    a.tick_shared_special_power_timers(3.0);
    assert_eq!(
        a.host_object(id)
            .unwrap()
            .special_power_countdown_seconds(&SpecialPowerType::ParticleCannon),
        8.0
    );
    assert_eq!(
        b.host_object(other)
            .unwrap()
            .special_power_countdown_seconds(&SpecialPowerType::ParticleCannon),
        0.0
    );
    let builder = super::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&a).unwrap();
    a.script_pause_special_power_countdown(id, &SpecialPowerType::ParticleCannon, false);
    a.script_set_special_power_countdown(id, &SpecialPowerType::ParticleCannon, 0);
    builder.restore_from_snapshot(&saved, &mut a).unwrap();
    assert!(
        a.host_object(id)
            .unwrap()
            .is_special_power_countdown_paused(&SpecialPowerType::ParticleCannon)
    );
    let frame = PresentationFrame::try_build_from_logic(&mut a, 1).unwrap();
    let local = frame
        .superweapon_timers()
        .iter()
        .find(|row| row.template_name == "LocalTimer")
        .unwrap();
    assert_eq!(local.remaining, 8.0);
    assert!(!local.ready);
    let shared = frame
        .superweapon_timers()
        .iter()
        .find(|row| row.template_name == "SharedTimer")
        .unwrap();
    assert_eq!(shared.remaining, 7.0);
    a.destroy_object(id).unwrap();
    a.process_destroy_list();
    assert!(
        PresentationFrame::try_build_from_logic(&mut a, 1)
            .unwrap()
            .superweapon_timers()
            .is_empty()
    );
    assert_eq!(
        a.get_player(1).unwrap().authored_special_power_timers["sharedtimer"],
        7.0
    );
    let rebuilt = a
        .create_object_for_player("TimerStructure", 1, glam::Vec3::ZERO)
        .unwrap();
    assert!(a.host_object(rebuilt).is_some());
    let frame = PresentationFrame::try_build_from_logic(&mut a, 1).unwrap();
    // SpecialPowerCreate::onBuildComplete calls onSpecialPowerCreation,
    // which expressly resets the shared player timer to ready now.
    assert_eq!(
        frame
            .superweapon_timers()
            .iter()
            .find(|row| row.template_name == "SharedTimer")
            .unwrap()
            .remaining,
        0.0
    );
    assert!(
        PresentationFrame::try_build_from_logic(&mut b, 1)
            .unwrap()
            .superweapon_timers()
            .iter()
            .any(|row| row.template_name == "LocalTimer" && row.ready)
    );
}
#[test]
fn authored_timers_and_pause_counts_round_trip() {
    use crate::game_logic::{Player, Team, ThingTemplate};
    let mut source = GameLogic::new();
    source.add_player(Player::new(1, Team::USA, "USA", true));
    source
        .get_player_mut(1)
        .unwrap()
        .authored_special_power_timers
        .insert("custompower".into(), 12.0);
    source
        .definitions.templates
        .insert("TimerOwner".into(), ThingTemplate::new("TimerOwner"));
    let id = source
        .create_object("TimerOwner", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    source
        .host_object_mut(id)
        .unwrap()
        .abilities.special_powers.authored_special_power_timers
        .insert(7, (19.0, 2));
    source
        .host_object_mut(id)
        .unwrap()
        .abilities.special_powers.authored_public_timer_registered
        .insert(7);
    source
        .host_object_mut(id)
        .unwrap()
        .abilities.special_powers.authored_public_timer_hidden_by_science
        .insert(7);
    let builder = super::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    source
        .get_player_mut(1)
        .unwrap()
        .authored_special_power_timers
        .clear();
    let object = source.host_object_mut(id).unwrap();
    object.abilities.special_powers.authored_special_power_timers.clear();
    object.abilities.special_powers.authored_public_timer_registered.clear();
    object.abilities.special_powers.authored_public_timer_hidden_by_science.clear();
    builder.restore_from_snapshot(&saved, &mut source).unwrap();
    assert_eq!(
        source.get_player(1).unwrap().authored_special_power_timers["custompower"],
        12.0
    );
    assert_eq!(
        source
            .host_object(id)
            .unwrap()
            .abilities.special_powers.authored_special_power_timers[&7],
        (19.0, 2)
    );
    assert!(
        source
            .host_object(id)
            .unwrap()
            .abilities.special_powers.authored_public_timer_registered
            .contains(&7)
    );
    assert!(
        source
            .host_object(id)
            .unwrap()
            .abilities.special_powers.authored_public_timer_hidden_by_science
            .contains(&7)
    );
}

#[test]
fn snapshot_round_trips_shared_and_object_special_power_cooldowns() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "USAParticleCannon".to_string(),
        ThingTemplate::new("USAParticleCannon"),
    );
    source.add_player(Player::new(1, Team::USA, "Cannon", true));
    if let Some(player) = source.get_player_mut(1) {
        player.reset_shared_special_power_timer(&SpecialPowerType::ParticleCannon, 77.5);
        player.reset_shared_special_power_timer(&SpecialPowerType::NuclearMissile, 120.0);
    }
    let cannon_id = source
        .create_object("USAParticleCannon", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("particle cannon");
    {
        let object = source.host_object_mut(cannon_id).expect("cannon");
        object
            .abilities.special_powers.cooldowns
            .insert(SpecialPowerType::ParticleCannon, 77.5);
        object
            .abilities.special_powers.cooldowns
            .insert(SpecialPowerType::SpySatellite, 9.0);
        object.refresh_special_power_aggregate_cooldown();
        object.pause_special_power_countdown(&SpecialPowerType::ParticleCannon, true);
    }

    let builder = super::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    let mut restored = GameLogic::new();
    restored.add_player(Player::new(1, Team::USA, "Cannon", true));
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore");
    let loaded = restored.get_player(1).expect("player");
    assert!(
        (loaded.shared_special_power_remaining(&SpecialPowerType::ParticleCannon) - 77.5).abs()
            < 1e-4,
        "shared {:?}",
        loaded.shared_special_power_cooldowns
    );
    assert!(
        (loaded.shared_special_power_remaining(&SpecialPowerType::NuclearMissile) - 120.0).abs()
            < 1e-4
    );
    assert!(!loaded.is_shared_special_power_ready(&SpecialPowerType::ParticleCannon));
    let object = restored.host_object(cannon_id).expect("object");
    assert!(
        (object
            .abilities.special_powers.cooldowns
            .get(&SpecialPowerType::ParticleCannon)
            .copied()
            .unwrap_or(0.0)
            - 77.5)
            .abs()
            < 1e-4,
        "object {:?}",
        object.abilities.special_powers.cooldowns
    );
    assert!(
        (object
            .abilities.special_powers.cooldowns
            .get(&SpecialPowerType::SpySatellite)
            .copied()
            .unwrap_or(0.0)
            - 9.0)
            .abs()
            < 1e-4
    );
    assert!(object.is_special_power_countdown_paused(&SpecialPowerType::ParticleCannon));
}
