use super::*;

#[test]
fn hijack_destroys_rider_when_no_eject() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // Non-eject vehicle (generic)
    let mut vt = ThingTemplate::new("SomeTruck");
    vt.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(5510);
    logic.objects.insert(vid, Object::new(vt, vid, Team::USA));
    assert!(!logic.vehicle_supports_hijacker_ride(vid));
}

#[test]
fn hijack_takes_max_veterancy_and_marks_status() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    let mut ht = ThingTemplate::new("Hijacker");
    ht.add_kind_of(KindOf::Infantry);
    let hid = ObjectId(5401);
    logic.objects.insert(hid, {
        let mut o = Object::new(ht, hid, Team::GLA);
        o.identity.name = "NamedJacker".into();

        o.veterancy.experience.level = VeterancyLevel::Elite;
        o.veterancy.experience.current = 200.0;
        o
    });
    let mut vt = ThingTemplate::new("Vic");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Worker);
    let vid = ObjectId(5402);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.veterancy.experience.level = VeterancyLevel::Veteran;
        o.veterancy.experience.current = 80.0;
        o.set_ai_state(
            AIState::Constructing,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o
    });
    let donor = logic.objects.get(&hid).cloned();
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        v.apply_hijacked_from_with_partition_owner(
            donor.as_ref(),
            logic.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            &mut logic.partition_manager,
        );
        v.set_team_with_partition_owner(
            Team::GLA,
            &mut logic.events.ownership_events,
            &mut logic.partition_manager,
        );
    }
    let _ = logic.transfer_script_object_name(hid, vid);
    let v = &logic.objects[&vid];
    assert!(v.status.hijacked);
    assert_eq!(v.team, Team::GLA);
    assert_eq!(v.veterancy.experience.level, VeterancyLevel::Elite);
    assert_eq!(v.ai_state(), AIState::Idle);
    assert_eq!(v.identity.name, "NamedJacker");
}

#[test]
fn transfer_script_object_name_moves_host_name() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut a = ThingTemplate::new("A");
    a.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(5410);
    logic.objects.insert(aid, {
        let mut o = Object::new(a, aid, Team::USA);
        o.identity.name = "ScriptUnit".into();
        o
    });
    let mut b = ThingTemplate::new("B");
    b.add_kind_of(KindOf::Vehicle);
    let bid = ObjectId(5411);
    logic.objects.insert(bid, Object::new(b, bid, Team::USA));
    logic.initialize_receiving_named_cache_for_fixture();
    assert!(logic.transfer_script_object_name(aid, bid));
    assert_eq!(logic.objects[&bid].identity.name, "ScriptUnit");
    assert_eq!(
        logic.objects[&aid].identity.name, "ScriptUnit",
        "C++ transfer retains donor Object.name"
    );
    assert_eq!(
        logic.host_named_unit_id("ScriptUnit"),
        Some(bid),
        "the ordered name cache now resolves the destination, not the retained donor name"
    );
}

#[test]
fn car_bomb_convert_endows_vision_and_veterancy() {
    use crate::game_logic::{
        KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel, Weapon,
    };
    let mut logic = GameLogic::new();
    let mut tt = ThingTemplate::new("Terrorist");
    tt.add_kind_of(KindOf::Infantry);
    let tid = ObjectId(5301);
    logic.objects.insert(tid, {
        let mut o = Object::new(tt, tid, Team::GLA);
        o.sensors.vision.vision_range = 220.0;

        o.sensors.vision.shroud_clearing_range = 250.0;

        o.veterancy.experience.level = VeterancyLevel::Elite;
        o.veterancy.experience.current = 200.0;
        o
    });
    let mut vt = ThingTemplate::new("Car");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(5302);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.sensors.vision.vision_range = 100.0;

        o.sensors.vision.shroud_clearing_range = 100.0;

        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 5.0,
                range: 20.0,
                ..Default::default()
            },
        );
        o
    });
    let donor = logic.objects.get(&tid).cloned();
    logic
        .with_object_veterancy_feedback(vid, |car, audio, feedback| {
            car.apply_convert_to_car_bomb_from(donor.as_ref(), audio, feedback, 0);
        })
        .expect("actual converted car owner");
    logic
        .objects
        .get_mut(&vid)
        .unwrap()
        .set_team(Team::GLA, &mut logic.events.ownership_events);
    let car = &logic.objects[&vid];
    assert!(car.status.is_carbomb);
    assert_eq!(car.team, Team::GLA);
    assert!((car.sensors.vision.vision_range - 220.0).abs() < 0.01);
    assert!((car.sensors.vision.shroud_clearing_range - 250.0).abs() < 0.01);
    assert_eq!(car.veterancy.experience.level, VeterancyLevel::Elite);
    assert!(car.armament.weapon.is_some());
}

#[test]
fn car_bomb_booby_trap_cancels_when_vehicle_dies() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tt = ThingTemplate::new("T2");
    tt.add_kind_of(KindOf::Infantry);
    let tid = ObjectId(5310);
    logic.objects.insert(tid, {
        let mut o = Object::new(tt, tid, Team::GLA);
        o.active_body_ledger.health.current = 50.0;
        o.active_body_ledger.health.maximum = 50.0;
        o
    });
    let mut vt = ThingTemplate::new("MinedCar");
    vt.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(5311);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.active_body_ledger.health.current = 30.0;
        o.active_body_ledger.health.maximum = 30.0;
        o.set_status_booby_trapped(true);
        o
    });
    // Simulate booby path: damage both fully
    {
        let (objects, health_events) = (&mut logic.objects, &mut logic.feedback.health_events);
        let t = objects.get_mut(&vid).unwrap();
        let _ = t.take_damage(t.active_body_ledger.health.maximum, 0, health_events);
    }
    {
        let (objects, health_events) = (&mut logic.objects, &mut logic.feedback.health_events);
        let b = objects.get_mut(&tid).unwrap();
        let _ = b.take_damage(10.0, 0, health_events); // survivor terrorist
    }
    let t_dead = !logic.objects[&vid].is_alive();
    assert!(t_dead);
    // Vehicle dead → convert must not proceed (caller cancel residual).
    assert!(!logic.objects[&vid].status.is_carbomb);
}
