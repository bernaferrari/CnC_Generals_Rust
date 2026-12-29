//! Witness tests for projectile GarrisonHitKill clearing parity.
//!
//! C++ DumbProjectileBehavior.cpp:443-506 and MissileAIUpdate.cpp:300-360 share
//! victim selection and the owned kill form, but only the dumb flavor records
//! the cleared-garrison academy stat (line 488). These tests run the owned
//! production path (`update_owned_projectile_impacts`) so victims enter the
//! real Object::kill pipeline with launcher scoreTheKill in front.
use super::*;
use crate::game_logic::weapon_bootstrap::{
    HostDumbProjectileFlight, HostMissileFlight, HostProjectileFlight,
};
use crate::game_logic::{ContainAdmission, ContainModuleKind, ContainModuleMetadata};

fn world() -> GameLogic {
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::Neutral, "Neutral", false));
    let mut attacker = Player::new(1, Team::USA, "Attacker", true);
    attacker.alliance_team = 1;
    world.add_player(attacker);
    let mut defender = Player::new(2, Team::China, "Defender", false);
    defender.alliance_team = 2;
    world.add_player(defender);
    world
}

fn install_templates(world: &mut GameLogic, immune: bool) {
    let mut bunker = ThingTemplate::new("CivBunker");
    bunker
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1000.0);
    bunker.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(5),
        admission: ContainAdmission::InfantryOnly,
        immune_to_clear_building_attacks: immune,
        is_enclosing_container: true,
        ..ContainModuleMetadata::default()
    };
    world.definitions.templates.insert("CivBunker".into(), bunker);

    let mut ranger = ThingTemplate::new("AmericaRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Score)
        .set_health(120.0);
    world.definitions.templates.insert("AmericaRanger".into(), ranger);

    // Garrisoned in the fixture roster but lacking the required kindof.
    let mut nurse = ThingTemplate::new("CivWorker");
    nurse
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Score)
        .set_health(120.0);
    world.definitions.templates.insert("CivWorker".into(), nurse);

    let mut launcher = ThingTemplate::new("FlashbangLauncher");
    launcher
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0);
    world
        .definitions.templates
        .insert("FlashbangLauncher".into(), launcher);
}

const POS: Vec3 = Vec3::new(1000.0, 0.0, 1000.0);

fn garrison_fixture(world: &mut GameLogic, occupant_templates: &[&str]) -> (ObjectId, Vec<ObjectId>) {
    let building = world
        .create_object_for_player("CivBunker", 2, POS)
        .expect("bunker");
    let mut occupants = Vec::new();
    for (index, template) in occupant_templates.iter().enumerate() {
        let id = world
            .create_object_for_player(template, 2, POS + Vec3::new(5.0 + index as f32, 0.0, 0.0))
            .expect("occupant");
        assert!(world.host_object_mut(building).unwrap().add_occupant(id));
        if let Some((object, partition)) = world.host_object_and_partition_mut(id) {
            object.set_contained_by_with_partition_owner(Some(building), true, partition);
        }
        occupants.push(id);
    }
    (building, occupants)
}

fn launcher(world: &mut GameLogic) -> ObjectId {
    world
        .create_object_for_player("FlashbangLauncher", 1, Vec3::new(900.0, 0.0, 1000.0))
        .expect("launcher")
}

fn insert_projectile(
    world: &mut GameLogic,
    projectile: ObjectId,
    launcher_id: ObjectId,
    flight: HostProjectileFlight,
) {
    let mut shot = Projectile::new(
        projectile,
        Vec3::ZERO,
        POS,
        1.0,
        DamageType::Unresistable,
        launcher_id,
        None,
    );
    shot.speed = 0.0;
    // The normal warhead must stay observable: when clearing does not apply,
    // the radius splash damages the bunker instead.
    shot.explosion_radius = 1.0;
    shot.projectile_collides =
        crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_STRUCTURES
            | crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_CONTROLLED_STRUCTURES;
    shot.source_owner_player_id = Some(1);
    // MissileAIUpdate only detonates an armed warhead; the fixture bypasses
    // ignition flight time the same way a post-ignition save restore would.
    if matches!(flight, HostProjectileFlight::Missile(_)) {
        shot.flight_runtime.missile_armed = true;
    }
    shot.flight = Some(flight);
    world.weapons.combat_system.projectiles.insert_fixture(projectile, shot);
}

fn dumb_flight(count: i32) -> HostProjectileFlight {
    HostProjectileFlight::Dumb(HostDumbProjectileFlight {
        garrison_hit_kill_count: count,
        garrison_required: vec![KindOf::Infantry],
        garrison_hit_kill_fx: "FX_FlashBang".into(),
        ..Default::default()
    })
}

fn insert_missile_projectile(
    world: &mut GameLogic,
    projectile: ObjectId,
    launcher_id: ObjectId,
    building: ObjectId,
    count: i32,
) {
    // MissileAIUpdate kinematics: a homing shot fired at the building itself.
    // The warhead is armed post-ignition, exactly as a save restore of an
    // in-flight missile would capture it.
    let start = POS + Vec3::new(-20.0, 0.0, 0.0);
    let mut shot = Projectile::new(
        projectile,
        start,
        POS,
        1.0,
        DamageType::Unresistable,
        launcher_id,
        Some(building),
    );
    shot.speed = 30.0;
    shot.velocity = Vec3::new(30.0, 0.0, 0.0);
    shot.explosion_radius = 1.0;
    shot.projectile_collides =
        crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_STRUCTURES
            | crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_CONTROLLED_STRUCTURES;
    shot.source_owner_player_id = Some(1);
    shot.flight = Some(missile_flight(count));
    shot.bind_authored_flight(shot.position, shot.target_position, shot.speed, |_, _| None);
    shot.flight_runtime.missile_armed = true;
    world.weapons.combat_system.projectiles.insert_fixture(projectile, shot);
}

fn missile_flight(count: i32) -> HostProjectileFlight {
    HostProjectileFlight::Missile(HostMissileFlight {
        garrison_hit_kill_count: count,
        garrison_required: vec![KindOf::Infantry],
        garrison_hit_kill_fx: "FX_FlashBang".into(),
        ..Default::default()
    })
}

fn academy_bytes(world: &GameLogic, player: u32) -> Vec<u8> {
    world.get_player(player).unwrap().academy_stats.serialize()
}

/// C++ DumbProjectileBehavior.cpp:469-479: victims die in ContainedItemsList
/// order, at most m_garrisonHitKillCount of them, each through victim->kill()
/// (Object.cpp:1930-1944 — UNRESISTABLE/NORMAL, max-health amount) with
/// launcher scoreTheKill immediately before.
#[test]
fn flashbang_kills_exact_count_in_containment_order_through_owned_kill() {
    let mut owner = world();
    install_templates(&mut owner, false);
    let (building, occupants) =
        garrison_fixture(&mut owner, &["AmericaRanger", "AmericaRanger", "AmericaRanger"]);
    let [a, b, c]: [ObjectId; 3] = occupants.try_into().unwrap();
    let launcher = launcher(&mut owner);
    let bunker_health = owner.objects[&building].active_body_ledger.health.current;
    let academy_before = academy_bytes(&owner, 1);
    let projectile = ObjectId(9001);
    insert_projectile(&mut owner, projectile, launcher, dumb_flight(2));

    let retired = owner.update_owned_projectile_impacts(1.0 / 30.0).unwrap();
    assert_eq!(retired, vec![projectile], "clearing consumes the projectile");

    for victim in [a, b] {
        let object = &owner.objects[&victim];
        assert!(!object.is_alive(), "victim must die");
        assert!(object.active_body_ledger.health.current <= 0.0);
        // The owned Object::kill pipeline stamps the death type; the replaced
        // implementation only zeroed health and set flags directly.
        assert_eq!(
            object.status.death_type,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        );
    }
    assert!(owner.objects[&c].is_alive(), "third occupant exceeds the count");
    assert_eq!(
        owner.objects[&building].active_body_ledger.health.current,
        bunker_health,
        "clearing subverts the normal detonation damage",
    );
    assert_eq!(
        owner.get_player(1).unwrap().statistics.units_destroyed(),
        2,
        "launcher player receives kill credit for both victims",
    );
    assert_eq!(
        owner.get_player(2).unwrap().statistics.units_lost(),
        2,
        "victim owner records both losses",
    );
    assert_ne!(
        academy_bytes(&owner, 1),
        academy_before,
        "DumbProjectileBehavior.cpp:488 records the academy stat for the projectile's controlling player",
    );
}

/// C++ line 472: `isKindOfMulti` admission is evaluated per victim in list
/// order; occupants missing the required kindof are skipped without consuming
/// the kill count.
#[test]
fn flashbang_skips_occupants_without_required_kindof_in_order() {
    let mut owner = world();
    install_templates(&mut owner, false);
    let (building, occupants) =
        garrison_fixture(&mut owner, &["CivWorker", "AmericaRanger", "AmericaRanger"]);
    let [worker, first, second]: [ObjectId; 3] = occupants.try_into().unwrap();
    let launcher = launcher(&mut owner);
    insert_projectile(&mut owner, ObjectId(9001), launcher, dumb_flight(1));

    owner.update_owned_projectile_impacts(1.0 / 30.0).unwrap();

    assert!(owner.objects[&worker].is_alive(), "no INFANTRY kindof");
    assert!(!owner.objects[&first].is_alive(), "first eligible in order dies");
    assert!(owner.objects[&second].is_alive(), "count already reached");
    assert_eq!(owner.get_player(1).unwrap().statistics.units_destroyed(), 1);
    let _ = building;
}

/// MissileAIUpdate.cpp:341-349 shares the victim loop but never calls
/// recordClearedGarrisonedBuilding. The asymmetry is retail behavior.
#[test]
fn missile_flavor_clears_without_academy_stat() {
    let mut owner = world();
    install_templates(&mut owner, false);
    let (_building, occupants) = garrison_fixture(&mut owner, &["AmericaRanger", "AmericaRanger"]);
    let [a, b]: [ObjectId; 2] = occupants.try_into().unwrap();
    let launcher = launcher(&mut owner);
    let academy_before = academy_bytes(&owner, 1);
    insert_missile_projectile(&mut owner, ObjectId(9001), launcher, _building, 2);

    for _ in 0..120 {
        owner.update_owned_projectile_impacts(1.0 / 30.0).unwrap();
        if !owner.weapons.combat_system.get_projectiles().contains_key(&ObjectId(9001)) {
            break;
        }
    }

    assert!(!owner.objects[&a].is_alive());
    assert!(!owner.objects[&b].is_alive());
    assert_eq!(
        owner.get_player(1).unwrap().statistics.units_destroyed(),
        2,
        "missile launcher still scores each kill",
    );
    assert_eq!(
        academy_bytes(&owner, 1),
        academy_before,
        "MissileAIUpdate.cpp:341-349 records no academy stat",
    );
}

/// C++ line 461/319 admission: `isImmuneToClearBuildingAttacks` containers and
/// non-garrison contains fall through to the normal detonation; occupants are
/// unaffected.
#[test]
fn immune_and_non_garrison_containers_are_unaffected() {
    for non_garrison in [false, true] {
        let mut owner = world();
        install_templates(&mut owner, !non_garrison);
        if non_garrison {
            // A transport-style vehicle is not a garrisonable contain at all.
            let mut truck = ThingTemplate::new("CivTruck");
            truck
                .add_kind_of(KindOf::Vehicle)
                .add_kind_of(KindOf::Selectable)
                .add_kind_of(KindOf::Attackable)
                .set_health(400.0);
            truck.transport.contain_module = ContainModuleMetadata {
                kind: ContainModuleKind::Transport,
                slots: Some(2),
                admission: ContainAdmission::InfantryOnly,
                ..ContainModuleMetadata::default()
            };
            owner.definitions.templates.insert("CivTruck".into(), truck);
        }
        let template = if non_garrison { "CivTruck" } else { "CivBunker" };
        let container = owner
            .create_object_for_player(template, 2, POS)
            .expect("container");
        let victim = owner
            .create_object_for_player("AmericaRanger", 2, POS + Vec3::new(5.0, 0.0, 0.0))
            .expect("occupant");
        assert!(owner.host_object_mut(container).unwrap().add_occupant(victim));
        if let Some((object, partition)) = owner.host_object_and_partition_mut(victim) {
            object.set_contained_by_with_partition_owner(Some(container), true, partition);
        }
        let launcher = launcher(&mut owner);
        let container_health = owner.objects[&container].active_body_ledger.health.current;
        insert_projectile(&mut owner, ObjectId(9001), launcher, dumb_flight(2));

        owner.update_owned_projectile_impacts(1.0 / 30.0).unwrap();

        assert!(
            owner.objects[&victim].is_alive(),
            "non_garrison={non_garrison}: occupant survives",
        );
        assert!(
            owner.objects[&container].active_body_ledger.health.current < container_health,
            "non_garrison={non_garrison}: normal detonation still fires",
        );
    }
}
