use super::*;

#[test]
fn archive_round_trip_preserves_object_weapon_sets() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "ArchiveWeaponTechnical".to_string(),
        ThingTemplate::new("ArchiveWeaponTechnical"),
    );
    source.add_player(Player::new(0, Team::GLA, "GLA", true));
    let technical_id = source
        .create_object(
            "ArchiveWeaponTechnical",
            Team::GLA,
            Vec3::new(12.0, 0.0, 8.0),
        )
        .expect("technical");
    {
        let technical = source.host_object_mut(technical_id).expect("technical");
        technical.restore_weapon_condition_flags(0x9e9);
        technical.model_condition_bits = 0x1234;
        technical.armament.upgrades.armor_crate_upgrade = 1;
        technical.set_armor_set_player_upgrade(true);
        technical.armament.upgrades.weapon_bonus_veteran = true;
        technical.armament.upgrades.weapon_bonus_elite = false;
        technical.armament.upgrades.weapon_bonus_hero = true;
        technical.armament.upgrades.weapon_bonus_player_upgrade = true;
        technical.rider_change.weapon_set = Some("WEAPON_RIDER2".into());
        technical.rider_change.active_slot = Some(2);
        technical.rider_change.model_condition_mask = 0x77;
        technical.rider_change.object_status_mask = 0x55;
        technical.rider_change.locomotor_set = Some("RiderLocomotorSet".into());
        technical.rider_change.locomotor_name = Some("RiderLocomotor".into());
        technical.transit.passengers.combat_cycle_rider = 2;
        technical.rider_change.mark_scuttled(33);
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let row = &snapshot.objects[&technical_id].lifecycle.weapon_set;
    assert_eq!(row.weapon_condition_flags, 0x9e9);
    assert_eq!(row.drawable_model_conditions, 0x1234);
    assert_eq!(row.armor_crate_upgrade, 1);
    assert!(row.armor_set_player_upgrade);
    assert!(row.weapon_bonus_veteran);
    assert!(!row.weapon_bonus_elite);
    assert!(row.weapon_bonus_hero);
    assert!(row.weapon_bonus_player_upgrade);
    assert_eq!(row.rider_change.weapon_set.as_deref(), Some("WEAPON_RIDER2"));
    assert_eq!(row.rider_change.active_slot, Some(2));
    assert_eq!(row.rider_change.model_condition_mask, 0x77);
    assert_eq!(row.rider_change.object_status_mask, 0x55);
    assert_eq!(
        row.rider_change.locomotor_set.as_deref(),
        Some("RiderLocomotorSet")
    );
    assert_eq!(
        row.rider_change.locomotor_name.as_deref(),
        Some("RiderLocomotor")
    );
    assert_eq!(row.combat_cycle_rider, 2);

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        &decoded.snapshot.objects[&technical_id].lifecycle.weapon_set,
        row
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after object weapon-set decode"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::GLA, "GLA", true));
    receiving.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let restored = receiving
        .host_object(technical_id)
        .expect("restored technical");
    assert_eq!(restored.weapon_condition_flags(), 0x9e9);
    assert_eq!(restored.model_condition_bits, 0x1234);
    assert_eq!(restored.armament.upgrades.armor_crate_upgrade, 1);
    assert!(restored.armament.upgrades.armor_set_player_upgrade);
    assert!(restored.armament.upgrades.weapon_bonus_veteran);
    assert!(!restored.armament.upgrades.weapon_bonus_elite);
    assert!(restored.armament.upgrades.weapon_bonus_hero);
    assert!(restored.armament.upgrades.weapon_bonus_player_upgrade);
    assert_eq!(
        restored.rider_change.weapon_set.as_deref(),
        Some("WEAPON_RIDER2")
    );
    assert_eq!(restored.rider_change.active_slot, Some(2));
    assert_eq!(restored.rider_change.model_condition_mask, 0x77);
    assert_eq!(restored.rider_change.object_status_mask, 0x55);
    assert_eq!(
        restored.rider_change.locomotor_set.as_deref(),
        Some("RiderLocomotorSet")
    );
    assert_eq!(
        restored.rider_change.locomotor_name.as_deref(),
        Some("RiderLocomotor")
    );
    assert_eq!(restored.transit.passengers.combat_cycle_rider, 2);
    assert!(!restored.rider_change.is_scuttled());
    assert!(
        restored
            .armament.upgrades.applied_upgrades
            .contains("ARMORSET_CRATEUPGRADE_ONE")
    );

    let mut invalid = decoded.snapshot;
    invalid.objects.get_mut(&technical_id).unwrap().lifecycle.weapon_set.armor_crate_upgrade = 3;
    receiving.set_current_frame(77);
    assert!(builder.restore_from_snapshot(&invalid, &mut receiving).is_err());
    assert_eq!(receiving.get_current_frame(), 77);
    assert_eq!(receiving.host_object(technical_id).unwrap().armament.upgrades.armor_crate_upgrade, 1);

}

#[test]
fn archive_round_trip_preserves_object_ability_and_hijacker_state() {
    use crate::game_logic::host_hero_abilities::{
        SpecialAbilityChannel, SpecialAbilityKind, SpecialAbilityPhase,
    };
    use crate::game_logic::{CaptureChannelPhase, CaptureChannelState};

    let fixtures = [
        crate::fixture_content::FixtureObject::new("USARanger")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0)
            .walker(),
        crate::fixture_content::FixtureObject::new("AmericaColonelBurton")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0)
            .walker(),
        crate::fixture_content::FixtureObject::new("AmericaBarracks")
            .kind_of("STRUCTURE")
            .health(1000.0),
        crate::fixture_content::FixtureObject::new("ArchiveDemoCharge")
            .kind_of("PROJECTILE MINE NO_COLLIDE")
            .health(1.0),
        crate::fixture_content::FixtureObject::new("ArchiveHijacker")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0),
        crate::fixture_content::FixtureObject::new("ArchiveTank")
            .kind_of("VEHICLE SELECTABLE")
            .health(100.0),
    ];
    let mut source = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(&mut source, &fixtures);
    source.add_player(Player::new(0, Team::USA, "USA", true));

    let ranger_id = source
        .create_object("USARanger", Team::USA, Vec3::new(10.0, 0.0, 8.0))
        .expect("ranger");
    let burton_id = source
        .create_object("AmericaColonelBurton", Team::USA, Vec3::new(14.0, 0.0, 8.0))
        .expect("burton");
    let barracks_id = source
        .create_object("AmericaBarracks", Team::USA, Vec3::new(40.0, 0.0, 8.0))
        .expect("barracks");
    let charge_id = source
        .create_object("ArchiveDemoCharge", Team::USA, Vec3::new(41.0, 0.0, 8.0))
        .expect("demo charge");
    let hijacker_id = source
        .create_object("ArchiveHijacker", Team::USA, Vec3::new(4.0, 0.0, 6.0))
        .expect("hijacker");
    let vehicle_id = source
        .create_object("ArchiveTank", Team::USA, Vec3::new(8.0, 0.0, 6.0))
        .expect("tank");

    {
        let frame = source.timing.frame;
        let (ranger, audio) = source
            .host_object_and_audio_events_mut(ranger_id)
            .expect("ranger");
        ranger.abilities.interactions.capture_channel = Some(CaptureChannelState {
            phase: CaptureChannelPhase::Preparing,
            remaining_seconds: f32::MIN_POSITIVE,
        });
        ranger.abilities.interactions.capture_flash_phase = -0.0;
        ranger.set_ai_state(
            crate::game_logic::AIState::Capturing,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio),
        );
        ranger.set_status_using_ability(true);
        ranger.targeting.target = Some(barracks_id);
    }
    {
        let frame = source.timing.frame;
        let (burton, audio) = source
            .host_object_and_audio_events_mut(burton_id)
            .expect("burton");
        burton.abilities.interactions.charge_plant_unpack_remaining_seconds = Some(1.0e-42f32);
        burton.set_ai_state(
            crate::game_logic::AIState::SpecialAbility,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio),
        );
        burton.set_status_using_ability(true);
        burton.targeting.target = Some(barracks_id);
    }
    source.queue_pending_special_ability(
        burton_id,
        crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge {
            target_id: barracks_id,
        },
    );
    source.hero_abilities_mut().set_ability_channel(
        burton_id,
        SpecialAbilityChannel {
            target_id: barracks_id,
            kind: SpecialAbilityKind::PlantTimed,
            phase: SpecialAbilityPhase::Unpacking,
            remaining_seconds: 2.5,
            unstealthed: true,
            special_object_id: Some(charge_id),
            do_disable_fx_particles: true,
        },
    );

    let frame = source.timing.frame;
    {
        let (tank, _, audio, partition) = source
            .host_object_attack_audio_partition_mut(vehicle_id)
            .expect("tank");
        tank.apply_hijacked_from_with_partition_owner(
            None,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio),
            partition,
        );
    }
    {
        let (hijacker, _, audio, partition) = source
            .host_object_attack_audio_partition_mut(hijacker_id)
            .expect("hijacker");
        hijacker.begin_hijacker_in_vehicle_with_partition_owner(
            vehicle_id,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio),
            partition,
        );
    }
    {
        let hijacker = source.host_object_mut(hijacker_id).expect("hijacker");
        hijacker.abilities.interactions.hijacker.was_airborne = true;
        hijacker.abilities.interactions.hijacker.eject_pos = Some([-0.0, f32::MIN_POSITIVE, 6.0]);
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let ranger_row = &snapshot.objects[&ranger_id].lifecycle;
    let ranger_ability = ranger_row.special_ability.expect("ranger ability");
    assert_eq!(
        ranger_row.behaviors.capture_channel.unwrap().remaining_seconds.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(ranger_ability.capture_flash_phase.to_bits(), (-0.0f32).to_bits());
    assert!(ranger_ability.using_ability);
    let burton_ability = snapshot.objects[&burton_id].lifecycle.special_ability.unwrap();
    assert_eq!(
        burton_ability.charge_plant_unpack.map(f32::to_bits),
        Some(1.0e-42f32.to_bits())
    );
    assert_eq!(
        burton_ability.pending_plant,
        Some(crate::save_load::snapshot::object_ability::PendingPlant::Timed(barracks_id)),
    );
    let leftover = burton_ability.plant_channel.expect("leftover plant channel");
    assert_eq!(leftover.target_id, barracks_id);
    assert_eq!(leftover.kind, SpecialAbilityKind::PlantTimed);
    assert_eq!(leftover.phase, SpecialAbilityPhase::Unpacking);
    assert_eq!(leftover.remaining_seconds.to_bits(), 2.5f32.to_bits());
    assert!(leftover.unstealthed);
    assert_eq!(leftover.special_object_id, Some(charge_id));
    assert!(leftover.do_disable_fx_particles);
    let hijack = snapshot.objects[&hijacker_id].lifecycle.hijacker.unwrap();
    assert_eq!(hijack.vehicle_id, Some(vehicle_id));
    assert!(hijack.in_vehicle);
    assert!(hijack.update_active);
    assert!(hijack.was_airborne);
    assert_eq!(
        hijack.eject_pos.map(|pos| pos.map(f32::to_bits)),
        Some([(-0.0f32).to_bits(), f32::MIN_POSITIVE.to_bits(), 6.0f32.to_bits()]),
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.objects[&burton_id].lifecycle.special_ability,
        Some(burton_ability)
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must preserve exact ability state"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    crate::fixture_content::admit_fixture_objects(&mut receiving, &fixtures);
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let ranger = receiving.host_object(ranger_id).expect("restored ranger");
    let capture = ranger.abilities.interactions.capture_channel.expect("restored capture channel");
    assert_eq!(capture.phase, CaptureChannelPhase::Preparing);
    assert_eq!(
        capture.remaining_seconds.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(ranger.abilities.interactions.capture_flash_phase.to_bits(), (-0.0f32).to_bits());
    assert!(ranger.status.using_ability);
    let burton = receiving.host_object(burton_id).expect("restored burton");
    assert_eq!(
        burton
            .abilities.interactions.charge_plant_unpack_remaining_seconds
            .map(f32::to_bits),
        Some(1.0e-42f32.to_bits())
    );
    assert_eq!(
        receiving.pending_special_ability(burton_id),
        Some(crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge {
            target_id: barracks_id,
        })
    );
    let leftover = receiving
        .hero_abilities()
        .ability_channel(burton_id)
        .copied()
        .expect("restored leftover channel");
    assert_eq!(leftover.target_id, barracks_id);
    assert_eq!(leftover.kind, SpecialAbilityKind::PlantTimed);
    assert_eq!(leftover.phase, SpecialAbilityPhase::Unpacking);
    assert_eq!(leftover.remaining_seconds.to_bits(), 2.5f32.to_bits());
    assert!(leftover.unstealthed);
    assert_eq!(leftover.special_object_id, Some(charge_id));
    assert!(leftover.do_disable_fx_particles);

    let hijacker = receiving
        .host_object(hijacker_id)
        .expect("restored hijacker");
    assert_eq!(hijacker.abilities.interactions.hijacker.vehicle_id, Some(vehicle_id));
    assert!(hijacker.abilities.interactions.hijacker.in_vehicle);
    assert!(hijacker.abilities.interactions.hijacker.update_active);
    assert!(hijacker.abilities.interactions.hijacker.was_airborne);
    let eject = hijacker.abilities.interactions.hijacker.eject_pos.expect("restored eject position");
    assert_eq!(eject[0].to_bits(), (-0.0f32).to_bits());
    assert_eq!(eject[1].to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(eject[2].to_bits(), 6.0f32.to_bits());
    assert!(hijacker.status.masked && hijacker.display.appearance.drawable_hidden);
    assert!(
        receiving
            .host_object(vehicle_id)
            .expect("restored tank")
            .status
            .hijacked
    );

    let mut invalid = decoded.snapshot;
    invalid.objects.get_mut(&ranger_id).unwrap().lifecycle.special_ability
        .as_mut().unwrap().capture_flash_phase = f32::NAN;
    receiving.set_current_frame(77);
    assert!(builder.restore_from_snapshot(&invalid, &mut receiving).is_err());
    assert_eq!(receiving.get_current_frame(), 77);
    assert!(receiving.host_object(hijacker_id).unwrap().abilities.interactions.hijacker.in_vehicle);

}

#[test]
fn dpls_archive_round_trip_uses_typed_record_without_legacy_frame() {
    use crate::game_logic::host_leaflet_drop::HostLeafletDropKind;
    use crate::game_logic::host_paradrop::{HostParadropKind, PARADROP_TEMPLATE};
    use generals_sim::sneak_attack::{
        GLA_SNEAK_TUNNEL_TEMPLATE, HostSneakAttackKind, PendingSneakShockwave,
    };

    let mut source = GameLogic::new();
    let paradrop_id = source.special_ops.deployments.host_paradrops.queue(
        HostParadropKind::AmericaParadrop,
        ObjectId(9),
        Team::USA,
        Vec3::new(-0.0, f32::MIN_POSITIVE, 1.0e-42f32),
        10,
        PARADROP_TEMPLATE,
    );
    source.special_ops.deployments.host_paradrops.transports_spawned = 1;
    let leaflet_id = source.special_ops.deployments.host_leaflet_drops.queue(
        HostLeafletDropKind::UsaLeafletDrop,
        ObjectId(8),
        Team::USA,
        Vec3::new(1.0e-42f32, -0.0, f32::MIN_POSITIVE),
        20,
    );
    source.special_ops.deployments.host_leaflet_drops.transports_spawned = 1;
    let sneak_id = source.special_ops.deployments.host_sneak_attacks.queue(
        HostSneakAttackKind::GLASneakAttack,
        ObjectId(7),
        Team::GLA,
        Vec3::new(f32::MIN_POSITIVE, 1.0e-42f32, -0.0),
        30,
        GLA_SNEAK_TUNNEL_TEMPLATE,
    );
    {
        let sneak = source
            .special_ops.deployments.host_sneak_attacks
            .get_mut(sneak_id)
            .expect("seeded sneak mission");
        sneak.placement_angle = -0.0;
        sneak.shockwave_damage_total = f32::MIN_POSITIVE;
    }
    source
        .special_ops.deployments.host_sneak_attacks
        .pending_shockwaves
        .push(PendingSneakShockwave {
            mission_id: sneak_id,
            source_object: ObjectId(7),
            source_team: Team::GLA,
            source_owner_player_id: None,
            target_position: Vec3::new(-0.0, 1.0e-42f32, f32::MIN_POSITIVE),
            apply_frame: 31,
            damage: f32::MIN_POSITIVE,
            radius: 1.0e-42f32,
            weapon_name: "SneakAttackShockwaveWeaponSmall".to_string(),
            pulse_index: 0,
        });

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .deliver_payloads
        .clone()
        .expect("typed DPLS record");
    let dpls = &typed;
    assert_eq!(dpls.paradrop_missions.len(), 1);
    assert_eq!(dpls.paradrop_missions[0].id, paradrop_id);
    assert_eq!(
        dpls.paradrop_missions[0].target_position.to_array().map(f32::to_bits),
        [
            (-0.0f32).to_bits(),
            f32::MIN_POSITIVE.to_bits(),
            1.0e-42f32.to_bits(),
        ]
    );
    assert_eq!(dpls.leaflet_missions.len(), 1);
    assert_eq!(dpls.leaflet_missions[0].id, leaflet_id);
    assert_eq!(
        dpls.leaflet_missions[0].target_position.to_array().map(f32::to_bits),
        [
            1.0e-42f32.to_bits(),
            (-0.0f32).to_bits(),
            f32::MIN_POSITIVE.to_bits(),
        ]
    );
    assert_eq!(dpls.sneak_missions.len(), 1);
    assert_eq!(dpls.sneak_missions[0].id, sneak_id);
    assert_eq!(
        dpls.sneak_missions[0].target_position.to_array().map(f32::to_bits),
        [
            f32::MIN_POSITIVE.to_bits(),
            1.0e-42f32.to_bits(),
            (-0.0f32).to_bits(),
        ]
    );
    assert_eq!(
        dpls.sneak_missions[0].placement_angle.to_bits(),
        (-0.0f32).to_bits()
    );
    assert_eq!(
        dpls.sneak_missions[0].shockwave_damage_total.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(dpls.sneak_pending_shockwaves.len(), 1);
    assert_eq!(
        dpls.sneak_pending_shockwaves[0].target_position.to_array().map(f32::to_bits),
        [
            (-0.0f32).to_bits(),
            1.0e-42f32.to_bits(),
            f32::MIN_POSITIVE.to_bits(),
        ]
    );
    assert_eq!(
        dpls.sneak_pending_shockwaves[0].damage.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(
        dpls.sneak_pending_shockwaves[0].radius.to_bits(),
        1.0e-42f32.to_bits()
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.deliver_payloads,
        snapshot.lifecycle_records.deliver_payloads
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed DPLS decode"
    );

    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(receiving.special_ops.deployments.host_paradrops.pending_count(), 1);
    let paradrop = receiving
        .special_ops.deployments.host_paradrops
        .get(paradrop_id)
        .expect("restored paradrop");
    assert_eq!(paradrop.target_position.x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        paradrop.target_position.y.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(
        paradrop.target_position.z.to_bits(),
        1.0e-42f32.to_bits()
    );
    assert_eq!(receiving.special_ops.deployments.host_paradrops.transports_spawned, 1);
    assert_eq!(receiving.special_ops.deployments.host_leaflet_drops.pending_count(), 1);
    let leaflet = receiving
        .special_ops.deployments.host_leaflet_drops
        .get(leaflet_id)
        .expect("restored leaflet");
    assert_eq!(
        leaflet.target_position.x.to_bits(),
        1.0e-42f32.to_bits()
    );
    assert_eq!(leaflet.target_position.y.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        leaflet.target_position.z.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(receiving.special_ops.deployments.host_sneak_attacks.pending_count(), 1);
    let sneak = receiving
        .special_ops.deployments.host_sneak_attacks
        .get(sneak_id)
        .expect("restored sneak");
    assert_eq!(sneak.placement_angle.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        sneak.shockwave_damage_total.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    let pending = &receiving.special_ops.deployments.host_sneak_attacks.pending_shockwaves;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].damage.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(pending[0].radius.to_bits(), 1.0e-42f32.to_bits());
}
