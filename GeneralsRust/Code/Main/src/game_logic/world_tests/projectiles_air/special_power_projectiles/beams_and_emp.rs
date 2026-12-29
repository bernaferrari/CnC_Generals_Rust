use super::*;

#[test]
fn point_defense_intercept_spawns_laser_beam_object() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_point_defense::{
        PDL_LASER_BEAM_DEFAULT, PDL_LASER_BEAM_LIFETIME_FRAMES,
    };
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut paladin = crate::game_logic::ThingTemplate::new("AmericaTankPaladin");
    paladin.add_kind_of(KindOf::Vehicle).set_health(400.0);
    logic.definitions.templates.insert("AmericaTankPaladin".into(), paladin);
    let mut missile = crate::game_logic::ThingTemplate::new("ScudStormMissile");
    missile.add_kind_of(KindOf::Projectile).set_health(50.0);
    logic.definitions.templates.insert("ScudStormMissile".into(), missile);
    let carrier = logic
        .create_object("AmericaTankPaladin", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    author_test_point_defense(&mut logic, carrier, 1, 65, 1000, true, PDL_LASER_BEAM_DEFAULT);
    let threat = logic
        .create_object("ScudStormMissile", Team::GLA, Vec3::new(30.0, 20.0, 0.0))
        .unwrap();
    logic.timing.frame = 1;
    step_test_point_defense(&mut logic);
    assert!(
        logic.observations.combat.point_defense_intercepts >= 1,
        "PDL must intercept residual missile"
    );
    assert!(logic.observations.combat.weapon_laser_beams_spawned >= 1);
    let beam = logic
        .objects
        .laser_beams()
        .find(|(_, _, lifetime)| lifetime.kind == generals_sim::combat::laser_beam::LaserBeamKind::Weapon)
        .map(|(_, beam, _)| beam)
        .expect("PDL beam object");
    assert_eq!(beam.identity.template_name, PDL_LASER_BEAM_DEFAULT);
    let bid = beam.id;
    assert!(logic.observations.combat.weapon_laser_beams_spawned >= 1);
    logic.timing.frame = logic
        .timing.frame
        .saturating_add(PDL_LASER_BEAM_LIFETIME_FRAMES + 2);
    logic.update_weapon_laser_beam_objects();
    assert!(
        logic
            .host_object(bid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

#[test]
fn particle_cannon_spawns_connector_laser_objects() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::{
        PARTICLE_CONNECTOR_INTENSE_LASER, PARTICLE_CONNECTOR_MEDIUM_LASER,
    };
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut puc = crate::game_logic::ThingTemplate::new("AmericaParticleUplinkCannon");
    puc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("AmericaParticleUplinkCannon".into(), puc);
    let caster = logic
        .create_object(
            "AmericaParticleUplinkCannon",
            Team::USA,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .unwrap();
    let bid = logic.special_ops.special_power_strikes.spawn_beam_field(
        caster,
        Team::USA,
        Vec3::new(400.0, 0.0, 400.0),
        logic.timing.frame,
        1,
    );
    logic.spawn_particle_connector_laser_objects_for_new_beams();
    assert!(logic.special_ops.special_power_strikes.connector_objects_spawned() >= 2);
    let names: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.effects.area_effect.particle_connector_laser)
        .map(|o| o.identity.template_name.clone())
        .collect();
    assert!(names.iter().any(|n| n == PARTICLE_CONNECTOR_MEDIUM_LASER));
    assert!(names.iter().any(|n| n == PARTICLE_CONNECTOR_INTENSE_LASER));
    let field = logic
        .special_ops.special_power_strikes
        .beam_fields()
        .iter()
        .find(|f| f.id == bid)
        .expect("beam");
    assert_eq!(field.connector_object_ids.len(), 2);
    let ids = field.connector_object_ids.clone();
    let exp = field.expires_frame;
    logic.timing.frame = exp + 2;
    let _ = logic.update_particle_connector_laser_objects();
    for id in ids {
        assert!(
            logic
                .host_object(id)
                .map(|o| !o.is_alive() || o.status.destroyed)
                .unwrap_or(true)
        );
    }
}

#[test]
fn particle_cannon_spawns_orbital_laser_object() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::PARTICLE_ORBITAL_LASER_NAME;
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut puc = crate::game_logic::ThingTemplate::new("AmericaParticleUplinkCannon");
    puc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("AmericaParticleUplinkCannon".into(), puc);
    let caster = logic
        .create_object(
            "AmericaParticleUplinkCannon",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    let bid = logic.special_ops.special_power_strikes.spawn_beam_field(
        caster,
        Team::USA,
        Vec3::new(300.0, 0.0, 300.0),
        logic.timing.frame,
        1,
    );
    logic.spawn_particle_orbital_laser_objects_for_new_beams();
    assert!(logic.special_ops.special_power_strikes.beam_objects_spawned() >= 1);
    let laser = logic
        .host_objects()
        .registered_values()
        .find(|o| o.effects.area_effect.particle_orbital_laser)
        .expect("OrbitalLaser");
    assert_eq!(laser.identity.template_name, PARTICLE_ORBITAL_LASER_NAME);
    assert!((laser.get_position().y - 500.0).abs() < 0.01);
    let lid = laser.id;
    let bound = logic
        .special_ops.special_power_strikes
        .beam_fields()
        .iter()
        .find(|f| f.id == bid)
        .and_then(|f| f.object_id);
    assert_eq!(bound, Some(lid));
    let exp = logic
        .special_ops.special_power_strikes
        .beam_fields()
        .iter()
        .find(|f| f.id == bid)
        .map(|f| f.expires_frame)
        .unwrap();
    logic.timing.frame = exp + 2;
    let _ = logic.update_particle_orbital_laser_objects();
    assert!(
        logic
            .host_object(lid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

#[test]
fn particle_uplink_spawns_trail_remnant_objects() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::{
        PARTICLE_REMNANT_DURATION_FRAMES, PARTICLE_REMNANT_OBJECT_NAME,
    };
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut puc = crate::game_logic::ThingTemplate::new("AmericaParticleUplinkCannon");
    puc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("AmericaParticleUplinkCannon".into(), puc);
    let caster = logic
        .create_object(
            "AmericaParticleUplinkCannon",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    // Spawn remnant field residual directly via strike registry.
    let rid = logic.special_ops.special_power_strikes.spawn_remnant_field(
        caster,
        Team::USA,
        Vec3::new(50.0, 0.0, 50.0),
        logic.timing.frame,
        1,
        1,
    );
    // Manually mark as spawned this frame (spawn_remnant_field already pushes).
    logic.spawn_particle_trail_remnant_objects_for_new_fields();
    assert!(logic.special_ops.special_power_strikes.remnant_objects_spawned() >= 1);
    let obj = logic
        .host_objects()
        .registered_values()
        .find(|o| o.effects.area_effect.particle_trail_remnant)
        .expect("trail remnant object");
    assert_eq!(obj.identity.template_name, PARTICLE_REMNANT_OBJECT_NAME);
    let oid = obj.id;
    let bound = logic
        .special_ops.special_power_strikes
        .remnant_fields()
        .iter()
        .find(|f| f.id == rid)
        .and_then(|f| f.object_id);
    assert_eq!(bound, Some(oid));
    logic.timing.frame = PARTICLE_REMNANT_DURATION_FRAMES + 5;
    let _ = logic.update_particle_trail_remnant_objects();
    assert!(
        logic
            .host_object(oid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

#[test]
fn particle_cannon_emp_mid_beam_abort_keeps_pulses_through_decay_tail() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::{
        PARTICLE_BEAM_DURATION_FRAMES, PARTICLE_BEAM_TOTAL_PULSES, PARTICLE_BEAM_TRAVEL_FRAMES,
        PARTICLE_WIDTH_GROW_FRAMES,
    };
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut puc = crate::game_logic::ThingTemplate::new("AmericaParticleUplinkCannon");
    puc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("AmericaParticleUplinkCannon".into(), puc);
    let caster = logic
        .create_object(
            "AmericaParticleUplinkCannon",
            Team::USA,
            Vec3::new(-400.0, 0.0, 0.0),
        )
        .unwrap();
    let victim = logic
        .create_object("TestTank", Team::GLA, Vec3::ZERO)
        .unwrap();
    let spawn = logic.timing.frame;
    let bid = logic
        .special_ops.special_power_strikes
        .spawn_beam_field(caster, Team::USA, Vec3::ZERO, spawn, 1);

    let mut hit = false;
    for _ in 0..PARTICLE_BEAM_DURATION_FRAMES {
        let _ = logic.update_particle_beam_fields();
        let health = logic
            .host_object(victim)
            .map(|o| o.active_body_ledger.health.current)
            .unwrap_or(0.0);
        if health < 250.0 {
            hit = true;
            break;
        }
        logic.timing.frame = logic.timing.frame.saturating_add(1);
    }
    assert!(hit, "beam must start damaging the tank before EMP");
    let health_at_emp = logic
        .host_object(victim)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(health_at_emp > 0.0, "tank must still be alive at EMP");
    let pulses_at_emp = logic
        .special_ops.special_power_strikes
        .beam_fields()
        .iter()
        .find(|f| f.id == bid)
        .map(|f| f.pulse.pulses_made)
        .unwrap_or(0);
    assert!(pulses_at_emp < PARTICLE_BEAM_TOTAL_PULSES);

    let abort_frame = logic.timing.frame;
    if let Some(puc_obj) = logic.objects.get_mut(&caster) {
        puc_obj.apply_disabled_emp(
            abort_frame.saturating_add(300),
            &mut logic.feedback.health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    for _ in 0..PARTICLE_BEAM_DURATION_FRAMES {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_particle_beam_fields();
    }

    let field = logic
        .special_ops.special_power_strikes
        .beam_fields()
        .iter()
        .find(|f| f.id == bid);
    if let Some(f) = field {
        // C++ ParticleUplinkCannonUpdate.cpp:413-419: m_startDecayFrame = now
        // on the attack clock → orbitalDecayStart = now + beamTravelFrames,
        // orbitalDeathFrame = orbitalDecayStart + widthGrowFrames.
        // The owner-disable scan detects the EMP on the next beam update,
        // so the abort `now` is abort_frame or the frame right after it.
        let decay_lag = f.cycle.start_decay_frame.saturating_sub(abort_frame);
        assert!(
            decay_lag == PARTICLE_BEAM_TRAVEL_FRAMES
                || decay_lag == PARTICLE_BEAM_TRAVEL_FRAMES + 1,
            "C++ orbitalDecayStart = now + beamTravelFrames on EMP: lag {}",
            decay_lag
        );
        assert_eq!(
            f.expires_frame,
            f.cycle.start_decay_frame.saturating_add(PARTICLE_WIDTH_GROW_FRAMES),
            "C++ orbitalDeathFrame = orbitalDecayStart + widthGrowFrames"
        );
        // C++:477/622-667 gates pulses only on now <= orbitalDeathFrame —
        // the abort re-times them against the shortened death frame but
        // never suppresses them.
        assert!(
            f.pulse.pulses_made > pulses_at_emp,
            "EMP abort must keep emitting pulses through the decay tail, had {} then {}",
            pulses_at_emp,
            f.pulse.pulses_made
        );
    } else {
        assert!(
            logic.timing.frame
                >= abort_frame
                    .saturating_add(PARTICLE_BEAM_TRAVEL_FRAMES)
                    .saturating_add(PARTICLE_WIDTH_GROW_FRAMES),
            "pruned beam must have finished abort decay"
        );
    }
    let post_emp_health = logic
        .host_object(victim)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let victim_dead = logic
        .host_object(victim)
        .map(|o| !o.is_alive() || o.status.destroyed)
        .unwrap_or(true);
    assert!(
        victim_dead || post_emp_health < health_at_emp - 0.01,
        "C++ keeps the orbital laser damaging through the abort tail: health {} -> {}",
        health_at_emp,
        post_emp_health
    );
}

#[test]
fn emp_pulse_spawns_effect_spheroid() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_emp_pulse::{
        EMP_PULSE_EFFECT_SPHEROID, EMP_SPHEROID_LIFETIME_FRAMES,
    };
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("ChinaCommandCenter".into(), cc);
    let caster = logic
        .create_object("ChinaCommandCenter", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let mut authored_spheroid = crate::game_logic::ThingTemplate::new(EMP_PULSE_EFFECT_SPHEROID);
    authored_spheroid
        .add_kind_of(KindOf::Immobile)
        .set_asset_scale(2.0);
    authored_spheroid.geometry.geometry_info.authored = true;
    authored_spheroid.geometry.geometry_info.major_radius = 30.0;
    logic
        .definitions.templates
        .insert(EMP_PULSE_EFFECT_SPHEROID.into(), authored_spheroid);
    assert!(logic.apply_emp_pulse_at(0, Vec3::new(100.0, 0.0, 100.0), Some(caster)));
    assert!(logic.emp_pulses().spheroids_spawned >= 1);
    let sph = logic
        .host_objects()
        .registered_values()
        .find(|o| o.effects.area_effect.emp_pulse_spheroid)
        .expect("spheroid");
    assert_eq!(sph.identity.template_name, EMP_PULSE_EFFECT_SPHEROID);
    let sid = sph.id;
    let expected_radius = sph.get_template().geometry.geometry_info.to_host_geometry().radius;
    assert_eq!(
        sph.thing().geometry.radius.to_bits(),
        expected_radius.to_bits(),
        "EMP construction must not replace the authored physical radius"
    );
    assert_eq!(
        sph.display.appearance.drawable_instance_scale.to_bits(),
        2.0_f32.to_bits(),
        "EMP constructor stores StartScale in its update module, not the Drawable"
    );
    let physical = serde_json::to_value(&sph.thing().geometry).unwrap();
    let selection = sph.display.selection_radius;
    let initial = logic.emp_pulses().spheroid(sid).unwrap().current_scale;
    let target = logic.emp_pulses().spheroid(sid).unwrap().target_scale;
    logic.timing.frame = 1;
    let _ = logic.update_emp_pulse_spheroids();
    let expected_scale = initial + (target - initial) * 0.05;
    let sph = logic.host_object(sid).unwrap();
    assert_eq!(
        sph.display.appearance.drawable_instance_scale.to_bits(),
        expected_scale.to_bits(),
        "EMPUpdate must publish its updated scale to the receiving Drawable"
    );
    assert_eq!(
        serde_json::to_value(&sph.thing().geometry).unwrap(),
        physical,
        "visual growth must not change physical collision geometry"
    );
    assert_eq!(
        sph.display.selection_radius.to_bits(),
        selection.to_bits(),
        "visual growth must not change gameplay selection radius"
    );
    let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let presented = frame
        .objects
        .iter()
        .find(|object| object.id == sid)
        .expect("presented spheroid");
    assert_eq!(
        presented.mesh_scale.to_bits(),
        expected_scale.to_bits(),
        "receiving presentation must consume Drawable instance scale"
    );

    // This exercises the existing encoded v18 Drawable-scale leaf, not a claim
    // that EMP module lifetime/target-scale continuation is fully saved.
    let saved = crate::save_load::snapshot::world_runtime_persist::capture_world_runtime(&logic);
    let encoded = generals_save::codec::encode(&saved).unwrap();
    let decoded = generals_save::codec::decode_exact(&encoded).unwrap();
    logic.host_object_mut(sid).unwrap().display.appearance.drawable_instance_scale = 7.0;
    crate::save_load::snapshot::world_runtime_persist::restore_world_runtime(&decoded, &mut logic).unwrap();
    let restored = logic.host_object(sid).unwrap();
    assert_eq!(
        restored.display.appearance.drawable_instance_scale.to_bits(),
        expected_scale.to_bits(),
        "encoded v18 Drawable instance scale must survive restoration"
    );
    assert_eq!(
        serde_json::to_value(&restored.thing().geometry).unwrap(),
        physical
    );
    assert_eq!(restored.display.selection_radius.to_bits(), selection.to_bits());
    logic.timing.frame = EMP_SPHEROID_LIFETIME_FRAMES + 5;
    let _ = logic.update_emp_pulse_spheroids();
    assert!(
        logic
            .host_object(sid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

#[test]
fn emp_pulse_disables_vehicles_in_radius() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_emp_pulse::{
        EMP_PULSE_DISABLED_DURATION_FRAMES, HOST_EMP_PULSE_RADIUS,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_barracks_template(&mut game_logic);

    // C++ refuses an any-unit cast without the authored SpecialPowerModule
    // (SpecialPower.cpp:308 canUseSpecialPower) — author the retail
    // SuperweaponEMPPulse module block on the caster template.
    author_superweapon_special_power_module(
        &mut game_logic,
        "TestTank",
        SpecialPowerType::EmpPulse,
        "SuperweaponEMPPulse",
        450,
    );
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    if let Some(p) = game_logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_EMPPulse");
    }
    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(500.0, 0.0, 500.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        // The authored module armed its ReloadTime at creation (C++
        // SpecialPowerModule ctor: m_availableOnFrame = now + ReloadTime);
        // mark that per-module timer elapsed (setReadyFrame(0) residual).
        caster.set_special_power_ready_seconds(&SpecialPowerType::EmpPulse, 0.0);
    }

    let vehicle_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("vehicle");
    let far_vehicle_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(400.0, 0.0, 0.0))
        .expect("far vehicle");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(15.0, 0.0, 0.0))
        .expect("infantry");
    let barracks_id = game_logic
        .create_object("TestBarracks", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .expect("barracks");

    // Give vehicle a weapon so can_attack residual is meaningful.
    for id in [vehicle_id, far_vehicle_id] {
        let unit = game_logic.host_object_mut(id).expect("unit");
        crate::fixture_content::arm_with_stats(
            unit,
            crate::game_logic::Weapon {
                damage: 25.0,
                range: 150.0,
                reload_time: 0.1,
                ..Default::default()
            },
        );
        unit.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    let vehicle_hp = game_logic
        .host_object(vehicle_id)
        .expect("vehicle")
        .active_body_ledger.health
        .current;

    assert_eq!(game_logic.emp_pulses().activation_count(), 0);
    assert_eq!(game_logic.emp_pulses().disable_count(), 0);

    let impact = Vec3::new(0.0, 0.0, 0.0);
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::EmpPulse,
            target: PowerTarget::Location(impact),
        },
        player_id: 0,
        command_id: 77,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // DeliverPayload residual: cargo plane + bomb before EMPUpdate disable.
    for f in 0..400 {
        game_logic.timing.frame = f;
        let _ = game_logic.update_emp_pulse_flights();
        if game_logic.emp_pulses().disable_count() > 0 {
            break;
        }
    }

    assert!(
        game_logic.emp_pulses().disable_count() > 0,
        "EmpPulse residual must apply at least one DISABLED_EMP"
    );
    assert_eq!(game_logic.emp_pulses().activation_count(), 1);
    assert!(
        (game_logic.emp_pulses().activations()[0].radius - HOST_EMP_PULSE_RADIUS).abs() < 0.01,
        "retail residual radius 200"
    );

    // In-radius vehicle: DISABLED_EMP, cannot move/attack, no HP damage.
    let vehicle = game_logic.host_object(vehicle_id).expect("vehicle");
    assert!(
        vehicle.is_emp_disabled(),
        "in-radius vehicle must be DISABLED_EMP"
    );
    assert!(vehicle.is_disabled());
    assert!(!vehicle.can_move(), "EMP vehicle cannot move");
    assert!(!vehicle.can_attack(), "EMP vehicle cannot attack");
    assert_eq!(
        vehicle.active_body_ledger.health.current, vehicle_hp,
        "EMP residual must not damage vehicle HP"
    );
    assert_eq!(
        vehicle.status.disabled_emp_until_frame,
        game_logic.timing.frame + EMP_PULSE_DISABLED_DURATION_FRAMES
    );

    // Out-of-radius vehicle: unaffected.
    let far = game_logic.host_object(far_vehicle_id).expect("far");
    assert!(
        !far.is_emp_disabled(),
        "out-of-radius vehicle must not be EMP'd"
    );
    assert!(far.can_move());
    assert!(far.can_attack());

    // Infantry residual: not disabled (EMPUpdate skips non-vehicle/structure).
    let infantry = game_logic.host_object(infantry_id).expect("infantry");
    assert!(
        !infantry.is_emp_disabled(),
        "infantry must not receive DISABLED_EMP residual"
    );

    // Faction structure: disabled.
    let barracks = game_logic.host_object(barracks_id).expect("barracks");
    assert!(
        barracks.is_emp_disabled(),
        "faction barracks must be DISABLED_EMP"
    );

    // Combat path: EMP'd vehicle must not fire.
    {
        let ai_entry_frame = game_logic.timing.frame;
        let vehicle = game_logic.host_object_mut(vehicle_id).expect("vehicle");
        vehicle.targeting.target = Some(far_vehicle_id);
        vehicle.set_ai_state(
            AIState::Attacking,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        vehicle.set_status_attacking(true);
    }
    let far_hp_before = game_logic
        .host_object(far_vehicle_id)
        .expect("far")
        .active_body_ledger.health
        .current;
    let _ = game_logic.update_combat(&[vehicle_id, far_vehicle_id], 1.0 / 30.0);
    let far_hp_after = game_logic
        .host_object(far_vehicle_id)
        .expect("far")
        .active_body_ledger.health
        .current;
    assert_eq!(
        far_hp_before, far_hp_after,
        "EMP'd vehicle must not damage via combat residual"
    );

    // Expire residual timer → vehicle recovers.
    let until = game_logic
        .host_object(vehicle_id)
        .expect("vehicle")
        .status
        .disabled_emp_until_frame;
    assert!(until > game_logic.timing.frame);
    // Object.cpp:2317-2335 is called by GameLogic's end-of-frame status
    // phase, not AIUpdate. Execute that phase for both affected objects.
    game_logic.timing.frame = until;
    game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    assert_eq!(game_logic.timing.frame, until + 1);
    let recovered = game_logic.host_object(vehicle_id).expect("vehicle");
    assert!(
        !recovered.is_emp_disabled(),
        "DISABLED_EMP must clear after DisabledDuration"
    );
    assert!(recovered.can_move(), "recovered vehicle can move again");
    assert!(recovered.can_attack(), "recovered vehicle can attack again");
    let barracks_recovered = game_logic.host_object(barracks_id).expect("barracks");
    assert!(
        !barracks_recovered.is_emp_disabled(),
        "structure EMP must clear after duration"
    );
}

#[test]
fn emp_pulse_does_not_queue_superweapon_strike() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    // C++ SpecialPower.cpp:308: the authored SpecialPowerModule is the cast
    // authority; activation then starts per-module recharge (ready flag
    // clears via startPowerRecharge).
    author_superweapon_special_power_module(
        &mut game_logic,
        "TestTank",
        SpecialPowerType::EmpPulse,
        "SuperweaponEMPPulse",
        450,
    );
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    if let Some(p) = game_logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_EMPPulse");
    }

    // player_id 0 → Team::USA residual ownership.
    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        // Creation-armed per-module ReloadTime marked elapsed (setReadyFrame(0)).
        caster.set_special_power_ready_seconds(&SpecialPowerType::EmpPulse, 0.0);
    }
    // Place a target so disable honesty can trip (caster is skipped as self).
    let _target = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("target");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::EmpPulse,
            target: PowerTarget::Location(Vec3::new(0.0, 0.0, 0.0)),
        },
        player_id: 0,
        command_id: 8,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert_eq!(
        game_logic.special_power_strikes().strike_count(),
        0,
        "EmpPulse must not enqueue superweapon residual strikes"
    );
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .abilities.powers.special_power_ready
    );
    // DeliverPayload residual may delay EMPUpdate honesty until bomb impact.
    for f in 0..400 {
        game_logic.timing.frame = f;
        let _ = game_logic.update_emp_pulse_flights();
        if game_logic.emp_pulses().activation_count() > 0 {
            break;
        }
    }
    assert!(
        game_logic.emp_pulses().activation_count() >= 1
            || game_logic.special_ops.deliveries.emp_pulse.transports_spawned >= 1,
        "EmpPulse activation counter or cargo residual"
    );
}
