use super::*;
use crate::game_logic::combat::{DamageEvent, DamageType};
use crate::game_logic::host_usa_pilot::HostDeathType;
use glam::Vec3;

const VICTIM: ObjectId = ObjectId(901);
const SOURCE: ObjectId = ObjectId(902);

fn world(offset: Vec3) -> GameLogic {
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("OwnedShockVictim");
    template.add_kind_of(KindOf::Vehicle).set_health(100.0);
    let mut victim = Object::new(template, VICTIM, Team::USA);
    victim.set_position(offset);
    victim.motion.physics.physics_mass = 1.0;
    world.objects.insert(VICTIM, victim);
    let mut source = Object::new(ThingTemplate::new("OwnedShockSource"), SOURCE, Team::China);
    source.set_position(Vec3::ZERO);
    world.objects.insert(SOURCE, source);
    world
}

fn blast_event() -> DamageEvent {
    DamageEvent::Area {
        position: Vec3::ZERO,
        damage: 10.0,
        damage_type: DamageType::Explosive,
        death_type: HostDeathType::Normal,
        radius: 2.0,
        shooter_id: SOURCE,
        secondary_damage: 0.0,
        secondary_radius: 0.0,
        shock_wave_amount: 40.0,
        shock_wave_radius: 2.0,
        shock_wave_taper_off: 0.5,
        radius_damage_affects: 0,
        shooter_team: Team::China,
        radius_source_present: true,
        radius_source_id: SOURCE,
        radius_source_producer: None,
        radius_source_team_id: None,
        radius_source_pose: None,
        shooter_owner_player_id: None,
        shooter_team_instance_name: String::new(),
        shooter_template: String::new(),
        primary_victim: Some(VICTIM),
        radius_damage_angle: std::f32::consts::PI,
        damage_at_self: false,
        damage_status_type: None,
    }
}

fn blast(world: &mut GameLogic) {
    let _ = world.apply_owned_combat_damage_with_effects(
        &blast_event(),
        &mut crate::game_logic::ScriptPresentationEffects::default(),
    );
}

fn assert_shock_acceleration(world: &GameLogic, expected: Vec3) {
    // PhysicsUpdate.cpp:342-349 admits shock as a force. The observable at
    // damage admission is pending acceleration; velocity changes only in the
    // next Physics Euler phase.
    let actual = world.objects[&VICTIM].motion.physics.pending_velocity_change / generals_sim::time::LOGIC_FRAMES_PER_SECOND;
    assert!(
        (actual - expected).length() < 0.001,
        "expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn coincident_owned_area_tapers_unit_up_and_leaves_peer_world_untouched() {
    let mut owner = world(Vec3::ZERO);
    let peer = world(Vec3::ZERO);
    blast(&mut owner);
    assert_shock_acceleration(&owner, Vec3::new(0.0, 30.0, 0.0));
    assert_shock_acceleration(&peer, Vec3::ZERO);
    assert_eq!(peer.objects[&VICTIM].active_body_ledger.health.current, 100.0);
    assert!(owner.objects[&VICTIM].active_body_ledger.health.current < 100.0);
}

#[test]
fn owned_area_uses_strict_componentwise_epsilon_for_shock_direction() {
    // All components are below epsilon, although their combined length exceeds it.
    let mut inside = world(Vec3::splat(0.00009));
    blast(&mut inside);
    assert_shock_acceleration(&inside, Vec3::new(0.0027, 30.0, 0.0027));

    // Equality on either horizontal component is outside the guard; test both signs.
    for (offset, expected) in [
        (Vec3::new(0.0001, 0.0, 0.0), Vec3::new(39.999, 39.999, 0.0)),
        (
            Vec3::new(0.0, 0.0, -0.0001),
            Vec3::new(0.0, 39.999, -39.999),
        ),
        (Vec3::new(0.0, -0.0001, 0.0), Vec3::new(0.0, 39.999, 0.0)),
    ] {
        let mut owner = world(offset);
        blast(&mut owner);
        assert_shock_acceleration(&owner, expected);
    }
}

#[test]
fn battle_bus_second_life_consumes_one_logic_rng_draw_like_cpp() {
    let mut world = GameLogic::new();
    let mut tmpl = ThingTemplate::new("GLAVehicleBattleBus");
    tmpl.add_kind_of(KindOf::Vehicle).set_health(50.0);
    let mut bus = Object::new(tmpl, VICTIM, Team::GLA);
    bus.install_battle_bus_transport();
    bus.active_body_ledger.health.maximum = 50.0;
    bus.active_body_ledger.health.current = 50.0;
    world.objects.insert(VICTIM, bus);

    // Drop into ReallyDamaged first so the subsequent lethal hit triggers only
    // UndeadBody::startSecondLife without an intervening VoiceFear state roll.
    let ctx = DamageHitContext::new(None, None, DamageType::Explosive);
    let _ = world
        .apply_owned_damage(
            VICTIM,
            45.0,
            None,
            DamageType::Explosive,
            HostDeathType::Normal,
            None,
            &ctx,
        )
        .unwrap()
        .unwrap();

    let before_seed = world.timing.logic_random.snapshot().seed_words();
    let expected_rng =
        game_engine::common::random_value::SessionRandom::from_state(world.timing.logic_random.snapshot());
    let _ = expected_rng.next_int(1, 1);
    let expected_seed = expected_rng.snapshot().seed_words();

    let res = world
        .apply_owned_damage(
            VICTIM,
            200.0,
            None,
            DamageType::Explosive,
            HostDeathType::Normal,
            None,
            &ctx,
        )
        .unwrap()
        .unwrap();
    assert!(!res.destroyed);
    assert!(world.objects[&VICTIM].armament.upgrades.armor_set_second_life);
    let after_seed = world.timing.logic_random.snapshot().seed_words();
    assert_ne!(
        after_seed, before_seed,
        "UndeadBody::startSecondLife must advance logic_random"
    );
    assert_eq!(
        after_seed, expected_seed,
        "must consume exactly one GameLogicRandomValue(1, total) draw"
    );
}

#[test]
fn stationary_rider_change_kill_pilot_evacuates_scuttles_and_kills_rider() {
    let mut world = GameLogic::new();
    let mut sniper_tmpl = ThingTemplate::new("USASniper");
    sniper_tmpl.add_kind_of(KindOf::Infantry).set_health(100.0);
    let sniper = Object::new(sniper_tmpl, SOURCE, Team::USA);
    world.objects.insert(SOURCE, sniper);

    let mut bike_tmpl = ThingTemplate::new("GLAVehicleCombatBike");
    bike_tmpl.add_kind_of(KindOf::Vehicle).set_health(150.0);
    let mut bike = Object::new(bike_tmpl, VICTIM, Team::GLA);
    bike.transit.passengers.is_combat_cycle_transport = true;
    bike.status.moving = false;
    let rider_id = ObjectId(903);
    let mut rider_tmpl = ThingTemplate::new("GLAInfantryRebel");
    rider_tmpl.add_kind_of(KindOf::Infantry).set_health(100.0);
    let mut rider = Object::new(rider_tmpl, rider_id, Team::GLA);
    rider.transit.contained_by = Some(VICTIM);
    bike.transit.occupants.push(rider_id);
    world.objects.insert(VICTIM, bike);
    world.objects.insert(rider_id, rider);

    let ctx = DamageHitContext::new(world.objects.get(&SOURCE), None, DamageType::KillPilot);
    let res = world
        .apply_owned_damage(
            VICTIM,
            50.0,
            Some(SOURCE),
            DamageType::KillPilot,
            HostDeathType::Normal,
            None,
            &ctx,
        )
        .unwrap()
        .unwrap();
    assert!(
        !res.destroyed,
        "stationary bike is scuttled, not immediately destroyed"
    );
    assert!(world.objects[&VICTIM].rider_change.is_scuttled());
    assert!(world.objects[&VICTIM].transit.occupants.is_empty());
    assert!(
        world
            .objects
            .get(&rider_id)
            .is_none_or(|r| r.status.effectively_dead || r.status.destroyed),
        "evacuated rider must be killed by KillPilot"
    );
    assert!(res.actual_damage_dealt > 0.0);
}

#[test]
fn special_non_hp_damage_types_queue_under_attack_like_cpp() {
    for damage_type in [
        DamageType::KillPilot,
        DamageType::SubdualVehicle,
        DamageType::Status,
    ] {
        let mut world = world(Vec3::ZERO);
        if damage_type.is_subdual() {
            world.objects.get_mut(&VICTIM).unwrap().active_body_ledger.subdual_damage_cap = 200.0;
        }
        let event = DamageEvent::Direct {
            target_id: VICTIM,
            position: Vec3::ZERO,
            damage: 25.0,
            damage_type,
            death_type: HostDeathType::Normal,
            shooter_id: SOURCE,
            damage_status_type: None,
        };
        world
            .apply_owned_combat_damage_with_effects(
                &event,
                &mut crate::game_logic::ScriptPresentationEffects::default(),
            )
            .unwrap();
        let queued = world.weapons.combat_system.take_pending_under_attack();
        assert_eq!(
            queued,
            vec![VICTIM],
            "C++ Object.cpp:1847-1854 queues under-attack on actual_damage_dealt > 0 for {damage_type:?}"
        );
    }
}

#[test]
fn highlander_pre_damage_clamp_applies_to_special_branches() {
    let mut world = GameLogic::new();
    let mut tmpl = ThingTemplate::new("HighlanderTarget");
    tmpl.add_kind_of(KindOf::Vehicle).set_health(10.0);
    tmpl.body.highlander_body = true;
    let mut target = Object::new(tmpl, VICTIM, Team::USA);
    target.install_highlander_body();
    target.active_body_ledger.subdual_damage_cap = 100.0;
    target.active_body_ledger.health.current = 10.0;
    target.active_body_ledger.health.maximum = 10.0;
    world.objects.insert(VICTIM, target);

    // Subdual damage of 50 must be clamped to health - 1 = 9 before ActiveBody applies it.
    let ctx = DamageHitContext::new(None, None, DamageType::SubdualVehicle);
    let res = world
        .apply_owned_damage(
            VICTIM,
            50.0,
            None,
            DamageType::SubdualVehicle,
            HostDeathType::Normal,
            None,
            &ctx,
        )
        .unwrap()
        .unwrap();
    assert!((res.actual_damage_dealt - 9.0).abs() < 1e-3);
    assert!((world.objects[&VICTIM].active_body_ledger.subdual_damage - 9.0).abs() < 1e-3);
}

#[test]
fn near_misses_follow_the_detonation_instead_of_the_aim_point() {
    let mut world = world(Vec3::X * 500.);
    world.rules.motion_rules = MotionRules::Enhanced;
    let mut template = ThingTemplate::new("Rifleman");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    let origin = Vec3::X * 80.;
    for (id, at) in [(903, Vec3::X * 3.), (904, origin - Vec3::X * 3.)] {
        let mut soldier = Object::new(template.clone(), ObjectId(id), Team::USA);
        soldier.set_position(at);
        soldier.motion.physics.physics_mass = 1.;
        world.objects.insert(ObjectId(id), soldier);
    }
    let mut event = blast_event();
    if let DamageEvent::Area { damage_at_self, radius_source_pose, .. } = &mut event {
        *damage_at_self = true;
        *radius_source_pose = Some((origin, (1., 0.)));
    }
    world.apply_owned_combat_damage_with_effects(&event, &mut Default::default()).unwrap();
    assert_eq!(world.objects[&ObjectId(903)].motion.physics.pending_velocity_change, Vec3::ZERO);
    let shaken = &world.objects[&ObjectId(904)];
    assert_eq!(shaken.active_body_ledger.health.current, 100.);
    assert!(shaken.motion.physics.pending_velocity_change.x < 0. && shaken.motion.physics.pending_velocity_change.y > 0.);
}

#[test]
fn enhanced_near_miss_shakes_infantry_without_damage_and_classic_ignores_it() {
    use generals_sim::world_rules::MotionRules;
    let shaken = |rules: MotionRules, kind: KindOf| {
        let mut world = world(Vec3::new(500., 0., 0.));
        world.rules.motion_rules = rules;
        let mut template = ThingTemplate::new("NearMissRifleman");
        template.add_kind_of(kind).set_health(100.0);
        let mut soldier = Object::new(template, ObjectId(903), Team::USA);
        soldier.set_position(Vec3::new(3.0, 0.0, 0.0));
        soldier.motion.physics.physics_mass = 1.0;
        world.objects.insert(ObjectId(903), soldier);
        blast(&mut world);
        let soldier = &world.objects[&ObjectId(903)];
        assert_eq!(soldier.active_body_ledger.health.current, 100.0, "a near miss never damages");
        soldier.motion.physics.pending_velocity_change / generals_sim::time::LOGIC_FRAMES_PER_SECOND
    };
    let push = shaken(MotionRules::Enhanced, KindOf::Infantry);
    assert!(
        push.x > 0. && push.y > 0. && push.z == 0.,
        "outward and up: {push:?}"
    );
    assert!(push.length() < 40., "weaker than a direct shock");
    assert_eq!(shaken(MotionRules::Classic, KindOf::Infantry), Vec3::ZERO);
    assert_eq!(shaken(MotionRules::Enhanced, KindOf::Vehicle), Vec3::ZERO);
}

use crate::game_logic::physical_consequences::tests::{
    CENTER, health, spawn, world as consequence_world,
};
use generals_sim::world_rules::MotionRules;

fn shelter_blast(world: &mut GameLogic, shooter: ObjectId) {
    let event = shelter_event(shooter);
    world
        .apply_owned_combat_damage_with_effects(&event, &mut Default::default())
        .unwrap();
}

fn shelter_event(shooter: ObjectId) -> DamageEvent {
    DamageEvent::Area {
        position: CENTER,
        damage: 100.0,
        damage_type: DamageType::Explosive,
        death_type: HostDeathType::Normal,
        radius: 12.0,
        shooter_id: shooter,
        secondary_damage: 0.0,
        secondary_radius: 0.0,
        shock_wave_amount: 0.0,
        shock_wave_radius: 0.0,
        shock_wave_taper_off: 0.0,
        radius_damage_affects: 0,
        shooter_team: Team::China,
        radius_source_present: false,
        radius_source_id: shooter,
        radius_source_producer: None,
        radius_source_team_id: None,
        radius_source_pose: None,
        shooter_owner_player_id: None,
        shooter_team_instance_name: String::new(),
        shooter_template: String::new(),
        primary_victim: None,
        radius_damage_angle: std::f32::consts::PI,
        damage_at_self: false,
        damage_status_type: None,
    }
}

#[test]
fn enhanced_buildings_shelter_bodies_behind_them_and_classic_keeps_open_blasts() {
    let mut taken = Vec::new();
    for rules in [MotionRules::Classic, MotionRules::Enhanced] {
        let mut world = consequence_world(rules);
        let shooter = spawn(&mut world, "Rifleman", Vec3::new(0., 0., 40.));
        let open = spawn(&mut world, "Tank", Vec3::new(8., 0., 0.));
        let hidden = spawn(&mut world, "Tank", Vec3::new(-8., 0., 0.));
        spawn(&mut world, "Shelter", Vec3::new(-4., 0., 0.));
        world
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        shelter_blast(&mut world, shooter);
        taken.push((400. - health(&world, open), 400. - health(&world, hidden)));
    }
    let [(classic_open, classic_hidden), (open, hidden)] = taken[..] else {
        unreachable!()
    };
    assert!(
        classic_open > 0. && classic_open == classic_hidden,
        "Classic ignores cover: {taken:?}"
    );
    assert_eq!(open, classic_open, "an exposed body takes the full blast");
    assert!(
        hidden > 0. && hidden < 0.5 * open,
        "cover soaks most of it: {taken:?}"
    );
}

#[test]
fn combined_field_breaks_support_toward_the_epicenter_before_instant_release() {
    let mut world = consequence_world(MotionRules::Enhanced);
    let launcher = spawn(&mut world, "Rifleman", Vec3::Z * 40.);
    let wall = spawn(&mut world, "Shelter", Vec3::ZERO);
    let origin = CENTER - Vec3::X * 10.;
    let context = crate::game_logic::object::DamageHitContext::combined_blast(origin);
    world
        .apply_owned_damage_with_effects(
            wall,
            2000.,
            Some(launcher),
            DamageType::Explosive,
            HostDeathType::Exploded,
            None,
            &context,
            &mut Default::default(),
        )
        .unwrap();
    let pieces = world.battle.environment.landscape.transport.patches();
    assert_eq!(pieces.len(), 6);
    assert!(
        pieces
            .iter()
            .all(|p| p.at.x < CENTER.x && p.velocity.x < 0.)
    );
}

#[test]
fn facade_sheds_once_per_damage_band_and_balanced_support_settles_vertically() {
    use crate::game_logic::physical_consequences::weakened_side;
    let mut world = consequence_world(MotionRules::Enhanced);
    let shooter = spawn(&mut world, "Rifleman", Vec3::Z * 40.);
    let shelter = spawn(&mut world, "Shelter", -Vec3::X * 4.);
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    for _ in 0..3 {
        shelter_blast(&mut world, shooter);
    }
    let wall = world.host_object(shelter).unwrap();
    assert_eq!(
        wall.condition.damage.section_damage[0],
        wall.active_body_ledger.health.maximum - wall.active_body_ledger.health.current
    );
    let pieces = world.battle.environment.landscape.transport.patches();
    assert_eq!(pieces.len(), 1);
    // Shelter is 0.6 units wide along X and 6 along Z.
    let reach = pieces[0].at.x - wall.get_position().x;
    assert!(
        (reach - 1.1).abs() < 0.01 && pieces[0].velocity.x > 0.,
        "{reach}"
    );
    let wall = world.objects.get_mut(&shelter).unwrap();
    wall.active_body_ledger.health.current = wall.active_body_ledger.health.maximum * 0.4;
    let [lean, lateral] = wall.presentation_collapse_lean();
    assert!(lean > 0. && lateral.abs() < 0.0001);
    wall.active_body_ledger.health.current = wall.active_body_ledger.health.maximum;
    assert_eq!(wall.presentation_collapse_lean(), [0., 0.]);
    assert_eq!(weakened_side(&[5., 5., 0., 0.]), None);
    let diagonal = weakened_side(&[4., 0., 4., 0.]).unwrap();
    assert!(diagonal[0] > 0.7 && diagonal[1] > 0.7);
}

#[test]
fn enhanced_structures_remember_which_side_a_blast_broke() {
    use crate::game_logic::physical_consequences::weakened_side;
    for rules in [MotionRules::Classic, MotionRules::Enhanced] {
        let mut world = consequence_world(rules);
        let shooter = spawn(&mut world, "Rifleman", Vec3::new(0., 0., 40.));
        // The blast lands on the shelter's +X side.
        let shelter = spawn(&mut world, "Shelter", Vec3::new(-4., 0., 0.));
        world
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        shelter_blast(&mut world, shooter);
        let sections = world.host_object(shelter).unwrap().condition.damage.section_damage;
        if rules.enhanced() {
            assert!(sections[0] > 0. && sections[1..] == [0.; 3], "{sections:?}");
            assert_eq!(weakened_side(&sections), Some([1., 0.]));
        } else {
            assert_eq!(sections, [0.; 4], "Classic keeps no sections");
        }
    }
    assert_eq!(weakened_side(&[0.; 4]), None);
    assert_eq!(
        weakened_side(&[3., 3., 2., 2.]),
        None,
        "evenly battered walls set no side"
    );
}

#[test]
fn blast_load_fells_exposed_trees_outward_and_spares_sheltered_or_distant_trees() {
    use crate::game_logic::host_topple::HostToppleState;

    let mut world = consequence_world(MotionRules::Enhanced);
    let shooter = spawn(&mut world, "Rifleman", Vec3::new(0., 0., 40.));
    let open = spawn(&mut world, "Tree", Vec3::X * 8.);
    let near = spawn(&mut world, "Tree", -Vec3::Z * 3.);
    let hidden = spawn(&mut world, "Tree", -Vec3::X * 8.);
    let far = spawn(&mut world, "Tree", Vec3::Z * 16.);
    spawn(&mut world, "Shelter", -Vec3::X * 4.);
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    shelter_blast(&mut world, shooter);
    let fall = |id| world.objects[&id].display.collapse.topple_data.as_ref().unwrap();
    assert_eq!(fall(open).state, HostToppleState::Falling);
    assert!(fall(open).dir_x > 0.99 && fall(near).dir_y < -0.99);
    assert!(fall(near).angular_velocity > fall(open).angular_velocity);
    for id in [hidden, far] {
        assert!(
            world.objects[&id]
                .display.collapse.topple_data
                .as_ref()
                .is_none_or(|t| t.is_able_to_be_toppled())
        );
        assert_eq!(health(&world, id), 50.);
    }
    for _ in 0..90 {
        world.timing.frame += 1;
        world.update_ai(&[open, near], 1. / 30.).unwrap();
    }
    shelter_blast(&mut world, shooter);
    for id in [open, near] {
        let tree = &world.objects[&id];
        assert!(tree.is_alive());
        assert_eq!(
            tree.display.collapse.topple_data.as_ref().unwrap().state,
            HostToppleState::Down
        );
    }
}

#[cfg(feature = "game_client")]
#[test]
fn optimized_tree_blast_uses_world_cover_and_vertical_distance() {
    use game_client::terrain::{TreeModuleData, TreeRegion2D, TreeSphere, W3DToppleState};

    let mut world = consequence_world(MotionRules::Enhanced);
    let shooter = spawn(&mut world, "Rifleman", Vec3::Z * 40.);
    spawn(&mut world, "Shelter", -Vec3::X * 4.);
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    let mut visual = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
    let trees = visual.tree_buffer_mut();
    trees.set_bounds(TreeRegion2D::new(glam::Vec2::ZERO, glam::Vec2::splat(500.)));
    let center = Vec3::new(CENTER.x, CENTER.z, CENTER.y);
    for (id, offset) in [
        (1, Vec3::Y * 6.),
        (2, -Vec3::X * 8.),
        (3, Vec3::Z * 30.),
        (4, Vec3::X * 14.),
    ] {
        trees
            .add_tree(
                id,
                center + offset,
                1.,
                0.,
                0.,
                TreeModuleData {
                    model_name: "Fir".into(),
                    texture_name: "FirT".into(),
                    do_topple: true,
                    ..Default::default()
                },
                TreeSphere {
                    center: Vec3::ZERO,
                    radius: 3.,
                },
            )
            .unwrap();
    }
    let mut event = shelter_event(shooter);
    let hit = |world: &mut GameLogic,
               visual: &mut game_client::terrain::terrain_visual::TerrainVisualImpl,
               event: &DamageEvent| {
        world
            .apply_owned_combat_damage_with_effects(
                event,
                &mut crate::game_logic::ScriptPresentationEffects {
                    terrain: Some(visual),
                    ..Default::default()
                },
            )
            .unwrap();
    };
    if let DamageEvent::Area { damage_type, .. } = &mut event {
        *damage_type = DamageType::Toxin;
    }
    hit(&mut world, &mut visual, &event);
    assert!(
        visual
            .tree_buffer_mut()
            .trees()
            .iter()
            .all(|t| t.topple_state == W3DToppleState::Upright)
    );
    hit(&mut world, &mut visual, &shelter_event(shooter));
    let entries = visual.tree_buffer_mut().trees();
    assert_eq!(entries[0].topple_state, W3DToppleState::Falling);
    assert_eq!(entries[0].topple_direction, Vec3::Y);
    assert!(
        entries[1..]
            .iter()
            .all(|t| t.topple_state == W3DToppleState::Upright)
    );
}

#[test]
fn aurora_dive_and_delayed_fuel_air_use_the_same_cover_and_pressure() {
    use crate::game_logic::host_aurora_bomb::HostAuroraBombKind;
    for dive in [true, false] {
        let mut world = consequence_world(MotionRules::Enhanced);
        let launcher = spawn(&mut world, "Copter", Vec3::Y * 100. + Vec3::Z * 50.);
        let open = spawn(&mut world, "Shelter", Vec3::X * 14.);
        let wall = spawn(&mut world, "Shelter", -Vec3::X * 7.);
        let hidden = spawn(&mut world, "Shelter", -Vec3::X * 14.);
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        let bomb = HostAuroraBombKind::Standard;
        if dive {
            world.weapons.bombs.aurora_bombs.queue(bomb, launcher, Team::USA, CENTER, 0);
            world.timing.frame = bomb.impact_delay_frames() - 1;
            world.update_aurora_bombs().unwrap();
            assert!(world.battle.environment.atmosphere.fronts().is_empty());
            world.timing.frame += 1;
            world.update_aurora_bombs().unwrap();
        } else {
            world.apply_fuel_air_radius_damage(
                launcher, None, Team::USA, CENTER, bomb.damage(), bomb.radius(), DamageType::Explosive,
            ).unwrap();
        }
        let exposed = 1000. - health(&world, open);
        let sheltered = 1000. - health(&world, hidden);
        assert!(exposed > 0. && (health(&world, open) - health(&world, wall)).abs() < 0.01);
        assert!((sheltered - exposed * GameLogic::wall_transmission(bomb.radius(), 1)).abs() < 0.01,
            "dive={dive}, exposed={exposed}, sheltered={sheltered}");
        assert_eq!(world.battle.environment.atmosphere.fronts().len(), 1);
    }
}

#[test]
fn empty_river_accepts_missile_toxin_and_transports_it_beyond_the_blast() {
    use glam::Vec3Swizzles;
    use generals_sim::environment::landscape::SPAN;
    let mut world = consequence_world(MotionRules::Enhanced);
    crate::game_logic::atmosphere::river(&mut world);
    let at = CENTER.with_y(20.);
    let (_, hits, _) = world.apply_fuel_air_radius_damage(
        SOURCE, None, Team::GLA, at, 80., 8., DamageType::Toxin,
    ).unwrap();
    assert_eq!(hits, 0);
    let cell = world.battle.environment.landscape.ground.sample(at.xz());
    assert_eq!((cell.gas, cell.dissolved), (0., 1.));
    assert!(world.battle.environment.atmosphere.fronts().is_empty());
    let next = at + Vec3::X * SPAN;
    assert_eq!(world.battle.environment.landscape.ground.sample(next.xz()).dissolved, 0.);
    world.advance_landscape(3, 0.);
    assert!(world.battle.environment.landscape.ground.sample(next.xz()).dissolved > 0.);
    world.surface_impact(next, 4., DamageType::HazardCleanup, 0., false, Default::default());
    assert_eq!(world.battle.environment.landscape.ground.sample(next.xz()).dissolved, 0.);
    assert!(world.battle.environment.landscape.ground.sample(at.xz()).dissolved > 0.);
}

#[test]
fn scud_field_seeds_river_once_without_a_target_or_field_template() {
    use glam::Vec3Swizzles;
    let mut world = consequence_world(MotionRules::Enhanced);
    crate::game_logic::atmosphere::river(&mut world);
    let at = CENTER.with_y(20.);
    let field = world.special_ops.special_power_strikes.spawn_scud_poison_field(
        SOURCE, Team::GLA, at, 0, 0,
    );
    world.spawn_anthrax_toxin_field_objects_for_new_fields();
    assert!(world.special_ops.special_power_strikes.toxin_fields().iter()
        .any(|f| f.id == field && f.object_id.is_none()));
    assert!(world.special_ops.special_power_strikes.toxin_spawned_this_frame().is_empty());
    let once = world.battle.environment.landscape.spreads.clone();
    assert_eq!(once.len(), 1);
    world.spawn_anthrax_toxin_field_objects_for_new_fields();
    assert_eq!(world.battle.environment.landscape.spreads, once, "a field is laid once");
    // It creeps outward from where the missile came down.
    for frame in 1..30 { world.timing.frame = frame; world.advance_landscape(frame, 0.); }
    let cell = world.battle.environment.landscape.ground.sample(at.xz());
    assert!(cell.dissolved > 0. && cell.gas == 0.);
}
