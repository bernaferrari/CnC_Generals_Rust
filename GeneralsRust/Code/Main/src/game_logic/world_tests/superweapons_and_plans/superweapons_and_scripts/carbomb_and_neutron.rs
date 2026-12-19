use super::*;

#[test]
fn carbomb_command_converts_vehicle_after_reach() {
    let mut game_logic = GameLogic::new();
    game_logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "carbomb-command.ini".into(),
                r#"
Object GLAInfantryTerrorist
KindOf = INFANTRY SELECTABLE
Body = ActiveBody BomberBody
MaxHealth = 100
InitialHealth = 100
End
Behavior = AIUpdateInterface BomberAI
End
End
Object CivilianCar
KindOf = VEHICLE
Body = ActiveBody CarBody
MaxHealth = 80
InitialHealth = 80
End
WeaponSet
Conditions = CARBOMB
End
End
"#
                .into(),
            )])
            .unwrap(),
        )
        .unwrap();
    ensure_test_tank_template(&mut game_logic);

    // C++ ConvertToCarBombCrateCollide: only a GLA Terrorist may convert a
    // vehicle; author the retail bomber template (JBA_ name residual).
    if !game_logic.templates.contains_key("GLAInfantryTerrorist") {
        let mut terrorist = ThingTemplate::new("GLAInfantryTerrorist");
        terrorist
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        game_logic
            .templates
            .insert("GLAInfantryTerrorist".into(), terrorist);
    }
    let bomber_id = game_logic
        .create_object(
            "GLAInfantryTerrorist",
            Team::USA,
            Vec3::new(170.0, 0.0, 0.0),
        )
        .expect("bomber should be created");
    // C++ ConvertToCarBombCrateCollide targets a vehicle authoring
    // WEAPONSET_CARBOMB (retail CivilianCar), not any vehicle.
    let target_id = game_logic
        .create_object("CivilianCar", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target should be created");

    let initial_health = game_logic
        .host_object(target_id)
        .expect("target should exist")
        .health
        .current;

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::ConvertToCarbomb { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![bomber_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let target_after_command = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after_command.health.current, initial_health,
        "carbomb should not apply immediately on command issue"
    );
    assert!(!target_after_command.status.is_carbomb);
    assert_eq!(target_after_command.team, Team::GLA);

    game_logic
        .update_ai(&[bomber_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    let target_after_far_update = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after_far_update.health.current, initial_health,
        "carbomb should be pending while bomber is out of range"
    );
    assert!(!target_after_far_update.status.is_carbomb);

    {
        let (bomber, fixture_partition_bomber) = game_logic
            .host_object_and_partition_mut(bomber_id)
            .expect("bomber should exist");
        bomber.set_position_with_partition_owner(
            Vec3::new(2.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_bomber,
        );
        bomber.set_ai_state(
            AIState::SpecialAbility,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        bomber.target = Some(target_id);
    }
    game_logic
        .update_ai(&[bomber_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let target_after_contact = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after_contact.health.current, initial_health,
        "ConvertToCarBomb must not damage vehicle HP on conversion"
    );
    assert!(
        target_after_contact.status.is_carbomb,
        "vehicle must gain IS_CARBOMB"
    );
    assert_eq!(
        target_after_contact.team,
        Team::USA,
        "converted car bomb defects to converter team"
    );
    assert!(
        target_after_contact.weapon.is_some(),
        "car bomb residual binds SuicideCarBomb weapon"
    );
    assert!(
        game_logic.car_bomb_residual().conversions >= 1,
        "carbomb convert counter"
    );

    let bomber = game_logic
        .host_object(bomber_id)
        .expect("bomber should exist");
    assert!(
        bomber.status.destroyed,
        "converter infantry is consumed on conversion"
    );
    assert!(
        !game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "MakeCarBombSuccess"),
        "convert must not play the FXList name as audio"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "TerroristCarBomb")
            || crate::game_logic::dispatch_fx_list_at_object(
                crate::game_logic::host_car_bomb::CAR_BOMB_CONVERT_FX_LIST,
                target_id.0,
                None
            ),
        "convert must dispatch FX_MakeCarBombSuccess or its TerroristCarBomb sound"
    );
}

#[test]
fn carbomb_command_allows_neutral_targets() {
    let mut game_logic = GameLogic::new();
    game_logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "carbomb-command.ini".into(),
                r#"
Object GLAInfantryTerrorist
KindOf = INFANTRY SELECTABLE
Body = ActiveBody BomberBody
MaxHealth = 100
InitialHealth = 100
End
Behavior = AIUpdateInterface BomberAI
End
End
Object CivilianCar
KindOf = VEHICLE
Body = ActiveBody CarBody
MaxHealth = 80
InitialHealth = 80
End
WeaponSet
Conditions = CARBOMB
End
End
"#
                .into(),
            )])
            .unwrap(),
        )
        .unwrap();
    ensure_test_tank_template(&mut game_logic);

    // C++ ConvertToCarBombCrateCollide: only a GLA Terrorist may convert a
    // vehicle; author the retail bomber template (JBA_ name residual).
    if !game_logic.templates.contains_key("GLAInfantryTerrorist") {
        let mut terrorist = ThingTemplate::new("GLAInfantryTerrorist");
        terrorist
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        game_logic
            .templates
            .insert("GLAInfantryTerrorist".into(), terrorist);
    }
    let bomber_id = game_logic
        .create_object(
            "GLAInfantryTerrorist",
            Team::USA,
            Vec3::new(150.0, 0.0, 0.0),
        )
        .expect("bomber should be created");
    // C++ ConvertToCarBombCrateCollide targets a vehicle authoring
    // WEAPONSET_CARBOMB (retail CivilianCar), not any vehicle.
    let target_id = game_logic
        .create_object("CivilianCar", Team::Neutral, Vec3::new(0.0, 0.0, 0.0))
        .expect("neutral target should be created");

    let initial_health = game_logic
        .host_object(target_id)
        .expect("target should exist")
        .health
        .current;

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::ConvertToCarbomb { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![bomber_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    {
        let bomber = game_logic
            .host_object(bomber_id)
            .expect("bomber should exist");
        assert_eq!(bomber.ai_state(), AIState::SpecialAbility);
        assert_eq!(bomber.target, Some(target_id));
    }

    {
        let (bomber, fixture_partition_bomber) = game_logic
            .host_object_and_partition_mut(bomber_id)
            .expect("bomber should exist");
        bomber.set_position_with_partition_owner(
            Vec3::new(2.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_bomber,
        );
        bomber.set_ai_state(
            AIState::SpecialAbility,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        bomber.target = Some(target_id);
    }
    game_logic
        .update_ai(&[bomber_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let target_after_contact = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after_contact.health.current, initial_health,
        "neutral convert must not damage vehicle"
    );
    assert!(
        target_after_contact.status.is_carbomb,
        "neutral vehicle becomes car bomb"
    );
    assert_eq!(target_after_contact.team, Team::USA);

    let bomber = game_logic
        .host_object(bomber_id)
        .expect("bomber should exist");
    assert!(bomber.status.destroyed);
}

#[test]
fn carbomb_attack_structure_detonates_with_observable_damage() {
    fn fixture(primary_damage: u32) -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        world.admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "carbomb-attack.ini".into(),
                r#"
Object BombCar
  KindOf = VEHICLE SELECTABLE CAN_ATTACK
  WeaponSet
    Conditions = None
  End
  WeaponSet
    Conditions = CARBOMB
    Weapon = PRIMARY SuicideCarBomb
  End
  Body = ActiveBody BodyTag
    MaxHealth = 250
    InitialHealth = 250
  End
End
Object BombTarget
  KindOf = STRUCTURE SELECTABLE
  Body = ActiveBody BodyTag
    MaxHealth = 1200
    InitialHealth = 1200
  End
End
"#.into(),
            )]).unwrap(),
        ).unwrap();
        // Retail Weapon.ini values in the first world; vary the second world's
        // admitted definition to prove the shot uses its owning catalog.
        let mut weapons = std::collections::HashMap::new();
        crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
            &mut weapons,
            &format!(r#"
Weapon SuicideCarBomb
  PrimaryDamage = {primary_damage}
  PrimaryDamageRadius = 20
  SecondaryDamage = 100
  SecondaryDamageRadius = 50
  AttackRange = 5
  DamageType = EXPLOSION
  DeathType = SUICIDED
  WeaponSpeed = 99999
  ProjectileObject = NONE
  DamageDealtAtSelfPosition = Yes
  RadiusDamageAffects = SELF SUICIDE ALLIES ENEMIES NEUTRALS NOT_SIMILAR
  DelayBetweenShots = 0
  ClipSize = 1
  ClipReloadTime = 0
  AutoReloadsClip = No
End
"#),
            crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
        );
        world.admit_receiving_weapon_snapshot(weapons.into_iter().collect()).unwrap();
        let car = world.create_object("BombCar", Team::GLA, Vec3::ZERO).unwrap();
        let target = world.create_object("BombTarget", Team::USA, Vec3::new(3.0, 0.0, 0.0)).unwrap();
        world.with_object_veterancy_feedback_and_partition(car, |car, audio, feedback, partition| {
            car.apply_convert_to_car_bomb_from_with_partition_owner(
                None, audio, feedback, partition, 0,
            );
        }).unwrap();
        (world, car, target)
    }

    let (mut game_logic, car_id, structure_id) = fixture(700);
    let (mut peer, peer_car_id, peer_structure_id) = fixture(200);
    assert_eq!((car_id, structure_id), (peer_car_id, peer_structure_id));
    {
        let car = game_logic
            .objects
            .get_mut(&car_id)
            .expect("car should exist");
        let attack_events = &mut game_logic.attack_events;
        assert!(car.weapon.is_some(), "CARBOMB weapon set must bind its authored weapon");
        car.attack_target(
            structure_id,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let structure_hp_before = game_logic
        .host_object(structure_id)
        .expect("structure should exist")
        .health
        .current;
    assert!(structure_hp_before > 0.0);

    // C++ Weapon.cpp:2190-2217 requires actual shape contact for a
    // contact weapon against a Structure, even inside numeric AttackRange5.
    // These default radius1 shapes at center distance3 do not touch.
    game_logic.frame = 29;
    let _ = game_logic.update_combat(&[car_id, structure_id], 1.0 / 30.0);
    assert_eq!(
        game_logic.host_object(structure_id).unwrap().health.current,
        structure_hp_before,
        "numeric contact-weapon range must not bypass structure collision"
    );
    assert!(
        game_logic.host_object(car_id).unwrap().is_alive(),
        "car bomb must survive before physical contact"
    );
    // Move inside, rather than onto, the collision boundary. Only the fixture
    // pose changes; the subsequent combat update performs the actual shot.
    game_logic.set_fixture_object_position(car_id, Vec3::new(1.5, 0.0, 0.0));
    game_logic.frame = 30;
    let _ = game_logic.update_combat(&[car_id, structure_id], 1.0 / 30.0);
    game_logic.apply_owned_projectileless_delayed_damage().unwrap();

    let structure_after = game_logic
        .host_object(structure_id)
        .expect("structure should exist");
    assert!(
        structure_after.health.current < structure_hp_before
            || structure_after.status.destroyed
            || !structure_after.is_alive(),
        "car bomb detonation must damage structure (before={structure_hp_before}, after={})",
        structure_after.health.current
    );
    assert_eq!(peer.host_object(peer_structure_id).unwrap().health.current, structure_hp_before);
    assert!(peer.host_object(peer_car_id).unwrap().is_alive());

    let car = game_logic.host_object(car_id).expect("car should exist");
    assert!(
        car.status.destroyed || !car.is_alive(),
        "car bomb destroys itself on detonation"
    );

    // Identical IDs in the peer world perform their own attack independently.
    let owner_hp = game_logic.host_object(structure_id).unwrap().health.current;
    {
        let (car, events) = peer.host_object_and_attack_events_mut(peer_car_id).unwrap();
        car.attack_target(
            peer_structure_id,
            0,
            events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    peer.set_fixture_object_position(peer_car_id, Vec3::new(1.5, 0.0, 0.0));
    peer.frame = 30;
    let _ = peer.update_combat(&[peer_car_id, peer_structure_id], 1.0 / 30.0);
    peer.apply_owned_projectileless_delayed_damage().unwrap();
    let peer_hp = peer.host_object(peer_structure_id).unwrap().health.current;
    assert!(peer_hp < structure_hp_before);
    assert!(peer_hp > owner_hp, "each world must use its own weapon damage");
    assert!(!peer.host_object(peer_car_id).unwrap().is_alive());
    assert_eq!(game_logic.host_object(structure_id).unwrap().health.current, owner_hp);

    // Neither DAMAGE_KILLPILOT nor NeutronBlastBehavior fires the selected
    // weapon: each enters DISABLED_UNMANNED, whose dead-man branch calls kill.
    // With no death weapon there must be no invented splash.
    let (mut sniped, sniped_car, nearby) = fixture(700);
    let nearby_hp = sniped.host_object(nearby).unwrap().health.current;
    sniped.apply_owned_damage(
        sniped_car, 1.0, Some(nearby),
        crate::game_logic::combat::DamageType::KillPilot,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        None,
        &crate::game_logic::object::DamageHitContext::default(),
    ).unwrap();
    let car = sniped.host_object(sniped_car).unwrap();
    assert!(!car.is_alive());
    assert!(car.status.disabled_unmanned);
    assert_eq!(car.team, Team::Neutral);
    assert_eq!(sniped.host_object(nearby).unwrap().health.current, nearby_hp);

    let (mut neutron, neutron_car, neutron_nearby) = fixture(700);
    let nearby_hp = neutron.host_object(neutron_nearby).unwrap().health.current;
    neutron.apply_neutron_blast_at(Vec3::ZERO, Team::USA, None, false).unwrap();
    let car = neutron.host_object(neutron_car).unwrap();
    assert!(!car.is_alive());
    assert!(car.status.disabled_unmanned);
    assert_eq!(car.team, Team::Neutral);
    assert_eq!(neutron.host_object(neutron_nearby).unwrap().health.current, nearby_hp);

    // The dead-man check is a template WeaponSet query even before a car is
    // converted. Its non-drone disabled edge must not undo XP or AutoHeal.
    let (mut unconverted, _, _) = fixture(700);
    let id = unconverted.create_object("BombCar", Team::GLA, Vec3::new(20.0, 0.0, 0.0)).unwrap();
    {
        let car = unconverted.host_object_mut(id).unwrap();
        assert!(!car.status.is_carbomb);
        car.experience.level = crate::game_logic::VeterancyLevel::Elite;
        car.experience.current = 200.0;
        // Elite rank implies the veterancy upgrade already activated the module.
        car.default_auto_heal = Some(crate::game_logic::host_heal::HostDefaultAutoHealData {
            upgrade_active: true,
            ..crate::game_logic::host_heal::HostDefaultAutoHealData::new()
        });
    }
    unconverted.apply_neutron_blast_at(Vec3::new(20.0, 0.0, 0.0), Team::USA, None, false).unwrap();
    let car = unconverted.host_object(id).unwrap();
    assert!(!car.is_alive());
    assert!(car.status.disabled_unmanned);
    assert_eq!(car.experience.level, crate::game_logic::VeterancyLevel::Elite);
    assert_eq!(car.experience.current, 200.0);
    assert!(car.default_auto_heal.as_ref().is_some_and(|heal| heal.upgrade_active));
}

#[test]
fn kill_pilot_and_neutron_preserve_other_disables_until_their_deadlines() {
    fn fixture() -> (GameLogic, ObjectId) {
        let mut world = GameLogic::new();
        ensure_test_tank_template(&mut world);
        let id = world.create_object("TestTank", Team::GLA, Vec3::ZERO).unwrap();
        world.frame = 10;
        let vehicle = world.host_object_mut(id).unwrap();
        vehicle.set_status_disabled_hacked(true);
        vehicle.set_status_disabled_emp(true);
        vehicle.set_status_disabled_paralyzed(true);
        vehicle.status.disabled_hacked_until_frame = 50;
        vehicle.status.disabled_emp_until_frame = 60;
        vehicle.status.disabled_paralyzed_until_frame = 70;
        (world, id)
    }

    for neutron in [false, true] {
        let (mut owner, id) = fixture();
        let (peer, peer_id) = fixture();
        assert_eq!(id, peer_id);
        if neutron {
            owner.apply_neutron_blast_at(Vec3::ZERO, Team::USA, None, false).unwrap();
        } else {
            owner.apply_owned_damage(
                id, 1.0, None,
                crate::game_logic::combat::DamageType::KillPilot,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            ).unwrap();
        }
        let target = owner.host_object(id).unwrap();
        assert!(target.is_alive());
        assert!(target.status.disabled_unmanned);
        assert!(target.status.disabled_hacked && target.status.disabled_emp && target.status.disabled_paralyzed);
        assert_eq!(
            (target.status.disabled_hacked_until_frame, target.status.disabled_emp_until_frame, target.status.disabled_paralyzed_until_frame),
            (50, 60, 70),
        );
        let untouched = peer.host_object(peer_id).unwrap();
        assert!(!untouched.status.disabled_unmanned);
        assert!(untouched.status.disabled_hacked && untouched.status.disabled_emp && untouched.status.disabled_paralyzed);

        owner.frame = 50;
        owner.expire_owned_disabled_statuses();
        let target = owner.host_object(id).unwrap();
        assert!(!target.status.disabled_hacked);
        assert!(target.status.disabled_emp && target.status.disabled_paralyzed && target.status.disabled_unmanned);
        owner.frame = 60;
        owner.expire_owned_disabled_statuses();
        let target = owner.host_object(id).unwrap();
        assert!(!target.status.disabled_emp);
        assert!(target.status.disabled_paralyzed && target.status.disabled_unmanned);
        owner.frame = 70;
        owner.expire_owned_disabled_statuses();
        let target = owner.host_object(id).unwrap();
        assert!(!target.status.disabled_paralyzed);
        assert!(target.status.disabled_unmanned);
        assert!(peer.host_object(peer_id).unwrap().status.disabled_hacked);
    }
}

fn neutron_husk_world(kinds: &str) -> (GameLogic, ObjectId, u32) {
    use crate::fixture_content::{FixtureObject, admit_fixture_content};
    use crate::game_logic::game_logic::PlayerSideRole;
    let mut world = GameLogic::new();
    admit_fixture_content(
        &mut world,
        &[FixtureObject::new("NeutronPowerChassis")
            .kind_of(kinds)
            .health(100.0)
            .energy(20)],
        &[],
    );
    world.add_player(Player::new(1, Team::GLA, "Vehicle owner", true));
    let mut neutral = Player::new(9, Team::Neutral, "Neutral", false);
    neutral.map_side.role = PlayerSideRole::Neutral;
    world.add_player(neutral);
    let neutral_team = world.host_default_team_id(9).expect("registered neutral default Team");
    let id = world
        .create_object_for_player("NeutronPowerChassis", 1, Vec3::ZERO)
        .unwrap();
    (world, id, neutral_team)
}

#[test]
fn neutron_blast_debits_power_before_capturing_the_husk() {
    let (mut owner, target, neutral_team) = neutron_husk_world("VEHICLE SELECTABLE");
    let (peer, peer_target, _) = neutron_husk_world("VEHICLE SELECTABLE");
    assert_eq!(target, peer_target);
    assert_eq!(owner.get_player(1).unwrap().power_produced, 20);
    assert_eq!(
        owner.apply_neutron_blast_at(Vec3::ZERO, Team::USA, None, false).unwrap(),
        (0, 1, 0)
    );
    let husk = owner.host_object(target).unwrap();
    assert!(husk.is_alive() && husk.is_unmanned());
    assert_eq!(owner.get_player(1).unwrap().power_produced, 0);
    assert_eq!(husk.owner_player_id, Some(9));
    assert_eq!(husk.team_instance_id, Some(neutral_team));
    assert_eq!(owner.get_player(9).unwrap().power_produced, 0);
    assert_eq!(peer.get_player(1).unwrap().power_produced, 20);
    assert!(!peer.host_object(peer_target).unwrap().is_unmanned());
}

#[test]
fn neutron_blast_kills_an_authored_cliff_jumper_regardless_of_template_name() {
    let (mut owner, target, _) = neutron_husk_world("VEHICLE SELECTABLE CLIFF_JUMPER");
    assert_eq!(
        owner.apply_neutron_blast_at(Vec3::ZERO, Team::USA, None, false).unwrap(),
        (0, 0, 1)
    );
    assert!(owner.host_object(target).is_none_or(|object| !object.is_alive()));
}

#[test]
fn neutron_blast_kills_transport_passengers_before_unmanning_the_hull() {
    use crate::fixture_content::{FixtureObject, admit_fixture_content};
    let mut world = GameLogic::new();
    admit_fixture_content(
        &mut world,
        &[
            FixtureObject::new("NeutronCrew")
                .kind_of("INFANTRY SELECTABLE")
                .health(100.0)
                .energy(7)
                .field("TransportSlotCount = 1")
                .walker(),
            FixtureObject::new("NeutronCarrier")
                .kind_of("VEHICLE SELECTABLE")
                .health(100.0)
                .energy(20)
                .module("Behavior = TransportContain Carrier\nSlots = 2\nAllowInsideKindOf = INFANTRY\nEnd"),
        ],
        &[],
    );
    world.add_player(Player::new(1, Team::GLA, "Vehicle owner", true));
    // The crew is registered first. Its partition entry disappears on boarding.
    let crew = world.create_object_for_player("NeutronCrew", 1, Vec3::ZERO).unwrap();
    let hull = world.create_object_for_player("NeutronCarrier", 1, Vec3::ZERO).unwrap();
    assert!(world.unit_command_order_enter(crew, hull));
    world.update_support_states(&[crew], 1.0 / 30.0).unwrap();
    assert_eq!(world.host_object(crew).unwrap().contained_by, Some(hull));
    assert_eq!(world.get_player(1).unwrap().power_produced, 20);
    assert!(!world.partition_manager.is_registered(crew.0));
    world.economy_events.clear();

    assert_eq!(
        world.apply_neutron_blast_at(Vec3::ZERO, Team::USA, None, false).unwrap(),
        (1, 1, 0)
    );

    world.economy_events.complete_boundary();
    let power: Vec<_> = world.economy_events.take_completed().into_iter()
        .filter(|event| event.player_id == 1)
        .map(|event| event.power_available)
        .collect();
    assert_eq!(power.first(), Some(&27), "crew HELD clears while the hull supplies power");
    assert!(power.contains(&7), "the hull's UNMANNED edge removes its 20 power");
    assert!(world.host_object(hull).unwrap().contained_unit_ids().is_empty());
    assert!(world.host_object(crew).is_none_or(|object| !object.is_alive() && object.contained_by.is_none()));
}
