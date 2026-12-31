use super::*;
use crate::game_logic::{Object, Player, ThingTemplate, WeaponFireStatus};

fn receiving_world(case: u8) -> GameLogic {
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content("Object CameraSubject\n Draw = W3DModelDraw ModuleTag_Draw\n DefaultConditionState\n Model = SubjectModel\n End\n ConditionState = DAMAGED\n Model = DamagedModel\n End\n End\nEnd\n", "live_camera_source.ini").unwrap();
    let definition = parser.get_definition("CameraSubject").unwrap();
    let mut template = ThingTemplate::new("CameraSubject");
    template.set_authored_draw_models(definition.model_name.as_deref(), &definition.draw_modules);
    template.set_health(100.0);
    template.add_kind_of(KindOf::Structure);
    let mut obj = Object::new(template, ObjectId(42), Team::China);
    match case {
        0 => {}
        1 => {
            obj.status.moving = true;
            obj.status.attacking = true;
            obj.orders.is_panicking = true;
            obj.armament.firing.active_weapon_slot = 2;
            obj.armament.firing.weapon_fire_status = WeaponFireStatus::ReloadingClip;
            obj.armament.discharge.continuous_fire_coast_until_frame = 100;
        }
        2 => {
            obj.status.under_construction = true;
            obj.work.construction.percent = 0.375;
            obj.work.production.production_doors.phases[0] = 2;
            obj.active_body_ledger.health.current = 40.0;
        }
        3 => {
            obj.owner_player_id = Some(1);
            obj.transit.passengers.passengers_allowed_to_fire = true;
            obj.work.stored_resources.supplies = 12;
            obj.transit.passengers.combat_cycle_rider = 2;
            let mut building =
                crate::game_logic::BuildingData::new(crate::game_logic::BuildingType::Bunker);
            building.hide_garrisoned_state = true;
            obj.work.building_data = Some(Box::new(building));
            assert!(
                obj.add_occupant(ObjectId(43)),
                "admit the actual garrison roster"
            );
        }
        4 => {
            obj.status.destroyed = true;
            obj.active_body_ledger.health.current = 0.0;
            obj.active_body_ledger.front_crushed = true;
            obj.active_body_ledger.back_crushed = true;
            obj.armament.upgrades.armor_set_second_life = true;
        }
        5 => {
            obj.status.airborne_target = true;
            obj.motion.surface.cell_is_cliff = true;
            obj.motion.surface.cell_is_underwater = true;
            obj.motion.surface.over_water = true;
            obj.set_weapon_condition_at_frame(3, true, 0);
            obj.set_weapon_condition_at_frame(5, true, 0);
            obj.armament.upgrades.armor_crate_upgrade = 1;
            obj.orders.is_surrendered = true;
        }
        _ => unreachable!(),
    }
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Receiving", true));
    world.add_player(Player::new(1, Team::China, "ApparentController", false));
    world.add_object(obj);
    if case == 3 {
        let mut occupant = Object::new(ThingTemplate::new("Passenger"), ObjectId(43), Team::China);
        occupant.transit.contained_by = Some(ObjectId(42));
        world.add_object(occupant);
    }
    world
}

#[test]
fn live_camera_conditions_match_actual_frozen_draw_route_without_consuming_audio() {
    use crate::game_logic::host_economy_log::HostMoneyAudio;
    for case in 0..6 {
        let mut world = receiving_world(case);
        let mut peer = receiving_world((case + 1) % 6);
        world
            .events.economy_events
            .record_money_audio(0, HostMoneyAudio::Deposit);
        peer.events.economy_events
            .record_money_audio(0, HostMoneyAudio::Withdraw);
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        let peer_live = peer.current_native_slave_source(ObjectId(42), 0).unwrap();
        let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let frozen = frame
            .native_resident_drawable_inputs()
            .into_iter()
            .find(|i| i.id == ObjectId(42))
            .unwrap();
        assert_eq!(
            live.condition_bits,
            frozen.model_condition_bits_with_combat_flags(),
            "case {case}"
        );
        assert_eq!(live.template_name, frozen.template_name);
        assert_eq!(live.mesh_scale, frozen.mesh_scale);
        assert_eq!(live.under_construction, frozen.conditions.under_construction);
        assert_eq!(live.construction_percent, frozen.conditions.construction_percent);
        assert_eq!(
            live.receiving_draw_models
                .first_object_draw(live.condition_bits),
            frozen.first_object_draw()
        );
        // Only the actual frame admission drains these completed receipts.
        assert_eq!(
            frame.audio.money_audio_receipts.len(),
            1,
            "live query drained money audio case {case}"
        );
        assert_eq!(frame.audio.money_audio_receipts[0].kind, HostMoneyAudio::Deposit);
        assert_eq!(
            peer.events.economy_events.take_money_audio()[0].kind,
            HostMoneyAudio::Withdraw
        );
        assert_eq!(
            peer_live.condition_bits,
            peer.current_native_slave_source(ObjectId(42), 0)
                .unwrap()
                .condition_bits
        );
    }
}

#[test]
fn live_and_frozen_draw_preserve_overlapping_weapon_conditions() {
    use crate::game_logic::host_enum_table_residual::{
        weaponset_crateupgrade_one_model_bit, weaponset_crateupgrade_two_model_bit,
        weaponset_elite_model_bit, weaponset_veteran_model_bit,
    };

    let mut world = receiving_world(0);
    let object = world.host_object_mut(ObjectId(42)).unwrap();
    for bit in [0, 1, 4, 5] {
        object.set_weapon_condition_at_frame(bit, true, 0);
    }
    let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let frozen = frame.native_resident_drawable_inputs().into_iter()
        .find(|input| input.id == ObjectId(42)).unwrap();
    for bit in [
        weaponset_veteran_model_bit(), weaponset_elite_model_bit(),
        weaponset_crateupgrade_one_model_bit(), weaponset_crateupgrade_two_model_bit(),
    ] {
        assert_ne!(live.condition_bits & (1u128 << bit), 0);
        assert_ne!(frozen.model_condition_bits_with_combat_flags() & (1u128 << bit), 0);
    }
}

#[test]
fn current_slave_source_reports_missing_metadata_without_template_or_frame_fallback() {
    let mut world = GameLogic::new();
    world.add_object(Object::new(
        ThingTemplate::new("NoReceivingDefinitions"),
        ObjectId(42),
        Team::USA,
    ));
    assert!(world.current_native_slave_source(ObjectId(42), 0).is_err());
    assert!(world.current_native_slave_source(ObjectId(999), 0).is_err());
}

#[test]
fn live_camera_conditions_use_explicit_receiving_viewer_for_hidden_garrison() {
    let mut world = receiving_world(3);
    world.get_player_mut(1).unwrap().alliance_team = 7;
    let mut cross_faction_ally = Player::new(2, Team::GLA, "CrossFactionAlly", false);
    cross_faction_ally.alliance_team = 7;
    world.add_player(cross_faction_ally);
    assert_eq!(
        world.host_object(ObjectId(42)).unwrap().contained_units(),
        vec![ObjectId(43)]
    );
    assert_eq!(
        world.host_authoritative_occupant_count(ObjectId(42)),
        Some(1)
    );
    assert!(!world.host_object(ObjectId(43)).unwrap().status.detected);
    let hidden = world.current_native_slave_source(ObjectId(42), 0).unwrap();
    let apparent = world.current_native_slave_source(ObjectId(42), 1).unwrap();
    let allied = world.current_native_slave_source(ObjectId(42), 2).unwrap();
    let garrisoned = 1u128 << crate::game_logic::host_enum_table_residual::garrisoned_model_bit();
    assert_eq!(hidden.condition_bits & garrisoned, 0);
    assert_ne!(apparent.condition_bits & garrisoned, 0);
    assert_ne!(allied.condition_bits & garrisoned, 0);
    for (viewer, live) in [(0, hidden), (1, apparent), (2, allied)] {
        let frame = PresentationFrame::try_build_from_logic(&mut world, viewer).unwrap();
        let input = frame
            .native_resident_drawable_inputs()
            .into_iter()
            .find(|i| i.id == ObjectId(42))
            .unwrap();
        assert_eq!(
            live.condition_bits,
            input.model_condition_bits_with_combat_flags()
        );
    }
}

#[test]
fn draw_conditions_preserve_host_bits_and_match_cpp_model_condition_parity() {
    use crate::game_logic::AIState;
    use crate::game_logic::host_enum_table_residual::{
        armed_model_bit, climbing_model_bit, docking_active_model_bit,
        docking_beginning_model_bit, docking_ending_model_bit, docking_model_bit,
        flooded_model_bit, night_model_bit, raising_flag_model_bit, rappelling_model_bit,
        special_damaged_model_bit, using_weapon_a_model_bit,
    };
    use crate::game_logic::object::WeaponFireStatus;
    use generals_sim::object::BodyDamageType;

    // 1. cnc-9leo: RAISING_FLAG preserved when not surrendered; surrendered alone does not stamp it.
    {
        let mut world = receiving_world(0);
        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.orders.is_surrendered = false;
        obj.model_condition_bits |= 1u128 << raising_flag_model_bit();
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_ne!(live.condition_bits & (1u128 << raising_flag_model_bit()), 0);

        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.model_condition_bits &= !(1u128 << raising_flag_model_bit());
        obj.orders.is_surrendered = true;
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_eq!(live.condition_bits & (1u128 << raising_flag_model_bit()), 0);
    }

    // 2. cnc-mijr: FLOODED is not derived from cell_is_underwater; WaveGuide FLOODED persists and disables shadows.
    {
        let mut world = receiving_world(0);
        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.motion.surface.cell_is_underwater = true;
        obj.model_condition_bits &= !(1u128 << flooded_model_bit());
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_eq!(live.condition_bits & (1u128 << flooded_model_bit()), 0);

        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.motion.surface.cell_is_underwater = false;
        obj.model_condition_bits |= 1u128 << flooded_model_bit();
        assert!(!obj.presentation_shadows_enabled_for(1));
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_ne!(live.condition_bits & (1u128 << flooded_model_bit()), 0);
    }

    // 3. cnc-2t32: DOCKING_* bits pass through from DockUpdate rather than AIState.
    {
        let mut world = receiving_world(0);
        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.model_condition_bits |= 1u128 << docking_ending_model_bit();
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_ne!(live.condition_bits & (1u128 << docking_ending_model_bit()), 0);
        assert_eq!(live.condition_bits & (1u128 << docking_beginning_model_bit()), 0);
        assert_eq!(live.condition_bits & (1u128 << docking_active_model_bit()), 0);
        assert_eq!(live.condition_bits & (1u128 << docking_model_bit()), 0);
    }

    // 4. cnc-emwq: USING_WEAPON_A is NOT set during pursuit (attacking + ReadyToFire + !aiming/!firing),
    //    and IS set when aiming or firing or BetweenFiringShots/ReloadingClip/PreAttack.
    {
        let mut world = receiving_world(0);
        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.status.attacking = true;
        obj.status.weapon.firing = false;
        obj.status.weapon.aiming = false;
        obj.armament.firing.weapon_fire_status = WeaponFireStatus::ReadyToFire;
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_eq!(
            live.condition_bits & (1u128 << using_weapon_a_model_bit()),
            0,
            "pursuit at ReadyToFire must not set USING_WEAPON_A"
        );

        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.status.weapon.aiming = true;
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_ne!(
            live.condition_bits & (1u128 << using_weapon_a_model_bit()),
            0,
            "aiming at ReadyToFire must set USING_WEAPON_A"
        );
    }

    // 5. cnc-jkal: SPECIAL_DAMAGED is not invented for really-damaged structures and is preserved on non-structures.
    {
        let mut world = receiving_world(0);
        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.active_body_ledger.body_damage_state = BodyDamageType::ReallyDamaged;
        obj.model_condition_bits &= !(1u128 << special_damaged_model_bit());
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_eq!(
            live.condition_bits & (1u128 << special_damaged_model_bit()),
            0,
            "really-damaged structure must not invent SPECIAL_DAMAGED"
        );

        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.active_body_ledger.body_damage_state = BodyDamageType::Pristine;
        obj.model_condition_bits |= 1u128 << special_damaged_model_bit();
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_ne!(
            live.condition_bits & (1u128 << special_damaged_model_bit()),
            0,
            "host-stamped SPECIAL_DAMAGED (e.g. helicopter crash) must be preserved"
        );
    }

    // 6. cnc-fn37: CLIMBING/RAPPELLING are not derived from standing/parachuting on a cliff cell.
    {
        let mut world = receiving_world(0);
        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.motion.surface.cell_is_cliff = true;
        obj.status.airborne_target = true;
        obj.model_condition_bits &=
            !((1u128 << climbing_model_bit()) | (1u128 << rappelling_model_bit()));
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_eq!(live.condition_bits & (1u128 << climbing_model_bit()), 0);
        assert_eq!(live.condition_bits & (1u128 << rappelling_model_bit()), 0);
    }

    // 7. cnc-o9fq: ARMED is never automatically set for armed-rider transports.
    {
        let mut world = receiving_world(0);
        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.transit.passengers.armed_riders_upgrade_weapon_set = true;
        obj.model_condition_bits &= !(1u128 << armed_model_bit());
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_eq!(live.condition_bits & (1u128 << armed_model_bit()), 0);
    }

    // 8. cnc-undw: per-object object_time overrides world_is_night (1=day, 2=night, 0=follow).
    {
        let mut world = receiving_world(0);
        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.display.appearance.object_time = 2; // force NIGHT even on daytime map
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let input = frame
            .native_resident_drawable_inputs()
            .into_iter()
            .find(|i| i.id == ObjectId(42))
            .unwrap();
        assert_ne!(live.condition_bits & (1u128 << night_model_bit()), 0);
        assert_ne!(
            input.model_condition_bits_with_combat_flags() & (1u128 << night_model_bit()),
            0
        );

        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.display.appearance.object_time = 1; // force DAY
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_eq!(live.condition_bits & (1u128 << night_model_bit()), 0);
        let _ = AIState::Idle;
    }
}

#[test]
fn active_slot_shot_pose_overrides_reload_then_holds_through_ready_tick() {
    use crate::game_logic::host_enum_table_residual::{
        MC_BIT_BETWEEN_FIRING_SHOTS_B, MC_BIT_FIRING_B, MC_BIT_RELOADING_B,
    };
    let mut world = receiving_world(0);
    let obj = world.host_object_mut(ObjectId(42)).unwrap();
    obj.armament.firing.active_weapon_slot = 1;
    obj.armament.secondary_weapon = Some(Box::new(crate::game_logic::Weapon {
        last_fire_frame: 15,
        ..Default::default()
    }));
    obj.status.attacking = true;
    obj.status.weapon.aiming = true;
    obj.status.weapon.firing = true;
    let fire = 1u128 << MC_BIT_FIRING_B;
    let reload = 1u128 << MC_BIT_RELOADING_B;
    let between = 1u128 << MC_BIT_BETWEEN_FIRING_SHOTS_B;
    let phases = fire | reload | between;
    for (frame, status, expected) in [
        (15, WeaponFireStatus::ReloadingClip, fire),
        (16, WeaponFireStatus::ReloadingClip, reload),
        (17, WeaponFireStatus::ReadyToFire, between),
    ] {
        world.timing.frame = frame;
        let obj = world.host_object_mut(ObjectId(42)).unwrap();
        obj.armament.firing.weapon_fire_status = status;
        obj.sync_weapon_model_conditions_from_status();
        let live = world.current_native_slave_source(ObjectId(42), 0).unwrap();
        assert_eq!(live.condition_bits & phases, expected, "live frame {frame}");
        let snapshot = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let frozen = snapshot
            .native_resident_drawable_inputs()
            .into_iter()
            .find(|input| input.id == ObjectId(42))
            .unwrap();
        assert_eq!(
            frozen.model_condition_bits_with_combat_flags() & phases,
            expected,
            "frozen frame {frame}"
        );
    }
}

#[test]
fn infantry_crowd_shot_interrupts_stride_for_one_frame() {
    use crate::game_logic::host_enum_table_residual::*;
    let mut template = ThingTemplate::new("InfantryShotInterrupt");
    template.set_health(100.);
    template.add_kind_of(KindOf::Infantry);
    let mut soldier = Object::new(template, ObjectId(42), Team::USA);
    soldier.identity.object_type = crate::game_logic::ObjectType::Infantry;
    soldier.status.moving = true;
    soldier.status.attacking = true;
    soldier.armament.weapon = Some(crate::game_logic::Weapon {
        last_fire_frame: 15,
        ..Default::default()
    });
    soldier.armament.firing.active_weapon_slot = 0;
    let stale = (1u128 << MC_BIT_RELOADING_A)
        | (1u128 << MC_BIT_BETWEEN_FIRING_SHOTS_B)
        | (1u128 << using_weapon_b_model_bit());
    soldier.model_condition_bits = stale;
    let original = soldier.model_condition_bits;
    let moving = 1u128 << MC_BIT_MOVING;
    let firing = 1u128 << MC_BIT_FIRING_A;
    let using = 1u128 << using_weapon_a_model_bit();

    let facts = super::live_draw_source::object_condition_facts(&soldier, 15, (false, false), false, 0);
    for bits in [facts.model_condition_bits, facts.bits()] {
        assert_ne!(bits & firing, 0, "frame 15 must use the one-frame firing pose");
        assert_ne!(bits & using, 0, "frame 15 must use USING_WEAPON_A with FIRING_A");
        assert_eq!(bits & moving, 0, "frame 15 firing must interrupt MOVING: {bits:x}");
        assert_eq!(bits & stale, 0, "frame 15 stale weapon pose must clear: {bits:x}");
    }
    let facts = super::live_draw_source::object_condition_facts(&soldier, 16, (false, false), false, 0);
    for bits in [facts.model_condition_bits, facts.bits()] {
        assert_ne!(bits & moving, 0, "frame 16 must resume MOVING");
        assert_eq!(bits & (stale | firing | using), 0, "frame 16 firing/stale pose must clear: {bits:x}");
    }
    assert_eq!(soldier.model_condition_bits, original);
}

#[test]
fn infantry_discharge_marker_interrupts_stride_on_the_following_frame() {
    use crate::game_logic::host_enum_table_residual::*;
    for (discharge_frame, shot_frame, resume_frame) in [(15, 16, 17), (0, 1, 2)] {
        let mut template = ThingTemplate::new("InfantryDischargeInterrupt");
        template.set_health(100.);
        template.add_kind_of(KindOf::Infantry);
        let mut soldier = Object::new(template, ObjectId(42), Team::USA);
        soldier.identity.object_type = crate::game_logic::ObjectType::Infantry;
        soldier.status.moving = true;
        soldier.status.attacking = true;
        soldier.armament.weapon = Some(crate::game_logic::Weapon {
            last_fire_frame: 15,
            ..Default::default()
        });
        soldier.armament.firing.active_weapon_slot = 0;
        soldier.armament.discharge.last_weapon_discharge_sequence = 1;
        soldier.armament.discharge.last_weapon_discharge_slot = 0;
        soldier.armament.discharge.last_weapon_discharge_frame = discharge_frame;
        let moving = 1u128 << MC_BIT_MOVING;
        let firing = 1u128 << MC_BIT_FIRING_A;
        let using = 1u128 << using_weapon_a_model_bit();

        let facts = super::live_draw_source::object_condition_facts(
            &soldier,
            shot_frame,
            (false, false),
            false,
            0,
        );
        for bits in [facts.model_condition_bits, facts.bits()] {
            assert_ne!(bits & firing, 0, "discharge {discharge_frame} must fire at frame {shot_frame}");
            assert_ne!(bits & using, 0, "discharge {discharge_frame} must use the weapon at frame {shot_frame}");
            assert_eq!(bits & moving, 0, "frame {shot_frame} firing must interrupt MOVING: {bits:x}");
        }
        let facts = super::live_draw_source::object_condition_facts(
            &soldier,
            resume_frame,
            (false, false),
            false,
            0,
        );
        for bits in [facts.model_condition_bits, facts.bits()] {
            assert_ne!(bits & moving, 0, "frame {resume_frame} must resume MOVING");
            assert_eq!(bits & (firing | using), 0, "frame {resume_frame} firing pose must clear: {bits:x}");
        }
    }
}

#[test]
fn dying_infantry_cannot_reenter_a_weapon_clip_during_reload_coast() {
    use crate::game_logic::host_enum_table_residual::*;
    let mut template = ThingTemplate::new("InfantryPose");
    template.set_health(100.);
    template.add_kind_of(KindOf::Infantry);
    let mut soldier = Object::new(template, ObjectId(42), Team::USA);
    soldier.identity.object_type = crate::game_logic::ObjectType::Infantry;
    soldier.active_body_ledger.health.current = 0.;
    soldier.status.attacking = true;
    soldier.status.moving = true;
    soldier.status.weapon.aiming = true;
    soldier.armament.firing.weapon_fire_status = WeaponFireStatus::ReloadingClip;
    soldier.armament.discharge.continuous_fire_coast_until_frame = 100;
    let stale = [MC_BIT_MOVING, MC_BIT_ATTACKING, MC_BIT_FIRING_A, MC_BIT_PREATTACK_B,
        MC_BIT_BETWEEN_FIRING_SHOTS_C, MC_BIT_RELOADING_A, using_weapon_a_model_bit(),
        using_weapon_b_model_bit(), using_weapon_c_model_bit()]
        .into_iter().fold(0u128, |bits, bit| bits | (1u128 << bit));
    soldier.model_condition_bits = stale | (1u128 << MC_BIT_SPLATTED);
    let facts = super::live_draw_source::object_condition_facts(&soldier, 1, (false, false), false, 0);
    for bits in [facts.model_condition_bits, facts.bits()] {
        assert_eq!(bits & stale, 0);
        assert_ne!(bits & (1u128 << MC_BIT_DYING), 0);
        assert_ne!(bits & (1u128 << MC_BIT_SPLATTED), 0);
    }
    assert_eq!(soldier.model_condition_bits & stale, stale);
}

#[test]
fn enhanced_structure_art_does_not_erase_live_damage_or_restore_rubble() {
    use generals_sim::object::{BodyDamageType, body::apply_body_damage_model_bits};
    let mut world = receiving_world(0);
    let obj = world.host_object_mut(ObjectId(42)).unwrap();
    obj.active_body_ledger.body_damage_state = BodyDamageType::ReallyDamaged;
    let pose = live_draw_source::observe_pose(obj, 10);
    let live = live_draw_source::object_condition_facts(obj, 10, (false, false), false, 0);
    assert_eq!(pose.mesh_bits(false), live.model_condition_bits);
    assert_ne!(pose.mesh_bits(true), live.model_condition_bits);
    assert_eq!(pose.mesh_bits(true), apply_body_damage_model_bits(live.model_condition_bits, BodyDamageType::Pristine));
    obj.active_body_ledger.health.current = 0.01;
    let rubble = live_draw_source::observe_pose(obj, 11);
    assert_eq!(rubble.mesh_bits(true), rubble.mesh_bits(false));
    assert_eq!(obj.active_body_ledger.body_damage_state, BodyDamageType::ReallyDamaged);
}
