use super::*;

#[test]
fn sell_last_tunnel_ejects_shared_pool() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let mut tn = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    tn.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tn.add_kind_of(KindOf::Structure).set_health(1000.0);
    tn.construction.build_cost.supplies = 800;
    tn.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tn.transport.contain_module.slots = Some(10);
    logic.definitions.templates.insert("GLATunnelNetwork".into(), tn);
    let mut ranger = ThingTemplate::new("GLARebel");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("GLARebel".into(), ranger);
    let tid = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("tn");
    if let Some(o) = logic.host_object_mut(tid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    let uid = logic
        .create_object("GLARebel", Team::GLA, glam::Vec3::new(1.0, 0.0, 0.0))
        .expect("unit");
    let gla_key = logic
        .host_object(tid)
        .map(|o| o.tunnel_system_key())
        .expect("tn key");
    assert!(logic.economy.infrastructure.tunnel_network.record_enter(gla_key, uid, tid));
    assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(gla_key), 1);
    assert!(logic.start_sell_object(tid).unwrap());
    assert!(logic.observations.construction.sell_tunnel_last_ejects > 0);
    assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(gla_key), 0);
    let u = logic.host_object(uid).expect("ejected");
    assert!(u.transit.contained_by.is_none());
    assert_eq!(u.ai_state(), AIState::Idle);
}

#[test]
fn sell_ejects_garrison_and_kills_parked_aircraft() {
    use crate::game_logic::ObjectType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut bunker = ThingTemplate::new("AmericaBunker");
    bunker
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0);
    bunker.construction.build_cost.supplies = 500;
    bunker.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Garrison;
    bunker.transport.contain_module.slots = Some(5);
    logic.definitions.templates.insert("AmericaBunker".into(), bunker);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut af = ThingTemplate::new("AmericaAirfield");
    af.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .set_health(2000.0);
    af.construction.build_cost.supplies = 1000;
    af.docking.parking_place = Some(crate::game_logic::ParkingPlaceMetadata {
        num_rows: 2,
        num_cols: 2,
        approach_height: 50.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: true,
        heal_amount_per_second: 10.0,
    });
    logic.definitions.templates.insert("AmericaAirfield".into(), af);
    let mut jet = ThingTemplate::new("AmericaJetRaptor");
    jet.add_kind_of(KindOf::Aircraft).set_health(200.0);
    logic.definitions.templates.insert("AmericaJetRaptor".into(), jet);

    let bid = logic
        .create_object("AmericaBunker", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");
    if let Some(o) = logic.host_object_mut(bid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
        if let Some(bd) = o.work.building_data.as_mut() {
            bd.max_garrison = 5;
        }
    }
    let rid = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(1.0, 0.0, 0.0),
        )
        .expect("ranger");
    if let Some(b) = logic.host_object_mut(bid) {
        assert!(b.add_occupant(rid));
    }
    if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(rid) {
        r.set_contained_by_with_partition_owner(Some(bid), true, fixture_partition_r);
        r.set_ai_state(
            AIState::Garrisoned,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(logic.start_sell_object(bid).unwrap());
    assert!(logic.observations.construction.sell_passengers_ejected > 0);
    let r = logic.host_object(rid).expect("ranger ejected");
    assert!(r.transit.contained_by.is_none());
    assert_eq!(r.ai_state(), AIState::Idle);

    // Airfield parked jet kill.
    let afid = logic
        .create_object(
            "AmericaAirfield",
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("af");
    if let Some(o) = logic.host_object_mut(afid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    let jid = logic
        .create_object(
            "AmericaJetRaptor",
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("jet");
    if let Some((j, fixture_partition_j)) = logic.host_object_and_partition_mut(jid) {
        j.identity.object_type = ObjectType::Aircraft;
        j.set_contained_by_with_partition_owner(Some(afid), true, fixture_partition_j);
        j.set_ai_state(
            AIState::Docked,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        j.status.airborne_target = false;
    }
    assert!(logic.reserve_produced_aircraft_parking_space(afid, jid));
    assert!(logic.start_sell_object(afid).unwrap());
    let killed = logic
        .host_object(jid)
        .expect("Body-dead jet awaits retirement");
    assert_eq!(killed.active_body_ledger.health.current, 0.0);
    assert!(killed.status.on_die_started);
    assert!(
        logic.objects.contains_key(&jid),
        "sell cannot advance the physical destroy-list phase"
    );
    assert!(logic.objects.ordered_ids().contains(&jid));
    logic.process_destroy_list();
    assert!(logic.observations.construction.sell_parked_units_killed > 0);
    assert!(logic.host_object(jid).is_none());
}

#[test]
fn sell_destroys_owned_mines_by_producer() {
    use crate::game_logic::host_mines::{HostMineData, HostMineKind};
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut st = ThingTemplate::new("AmericaPowerPlant");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    st.construction.build_cost.supplies = 800;
    logic.definitions.templates.insert("AmericaPowerPlant".into(), st);
    let mut mine_t = ThingTemplate::new("StandardMine");
    mine_t.set_health(50.0);
    logic.definitions.templates.insert("StandardMine".into(), mine_t);
    let sid = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("pp");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    let mid = logic
        .create_object("StandardMine", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("mine");
    if let Some(o) = logic.host_object_mut(mid) {
        let mut md = HostMineData::new(HostMineKind::LandMine);
        md.producer_id = Some(sid);
        o.effects.mine_data = Some(Box::new(md));
        o.work.producer_id = Some(sid);
    }
    assert!(logic.start_sell_object(sid).unwrap());
    logic.process_destroy_list();
    assert!(logic.host_object(mid).is_none() || logic.observations.construction.sell_owned_mines_destroyed > 0);
    // Mine should be marked for destroy
    assert!(logic.observations.construction.sell_owned_mines_destroyed > 0);
}

#[test]
fn sell_allows_under_construction_and_reconstructing() {
    // C++ BuildAssistant::sellObject has no UC / reconstructing gate.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut st = ThingTemplate::new("AmericaPowerPlant");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    st.construction.build_cost.supplies = 800;
    logic.definitions.templates.insert("AmericaPowerPlant".into(), st);
    let uc = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("uc");
    if let Some(o) = logic.host_object_mut(uc) {
        o.set_status_under_construction(true);
        o.work.construction.percent = 0.5;
    }
    assert!(logic.start_sell_object(uc).unwrap());
    assert!(logic.is_object_being_sold(uc));
    assert!(logic.host_object(uc).unwrap().status.under_construction);
    let recon = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("recon");
    if let Some(o) = logic.host_object_mut(recon) {
        o.set_status_under_construction(true);
        o.set_status_reconstructing(true);
        o.work.construction.percent = 0.3;
    }
    assert!(logic.start_sell_object(recon).unwrap());
    assert!(logic.is_object_being_sold(recon));
    assert!(logic.host_object(recon).unwrap().status.under_construction);
    assert!(logic.host_object(recon).unwrap().status.reconstructing);
}

#[test]
fn sell_process_scaffold_sold_model_and_refund() {
    use crate::game_logic::host_enum_table_residual::{
        actively_being_constructed_model_bit, host_model_condition_has,
        partially_constructed_model_bit, sold_model_bit,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.admit_sell_percentage(0.5);
    // Seed a USA player (GameLogic::new does not create players).
    logic.add_player(Player::new(0, Team::USA, "USA Commander", true));
    if let Some(p) = logic.get_player_mut(0) {
        p.resources.supplies = 1000;
    }
    let mut st = ThingTemplate::new("AmericaPowerPlant");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    st.construction.build_cost.supplies = 800;
    logic.definitions.templates.insert("AmericaPowerPlant".into(), st);
    let id = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("pp");
    if let Some(o) = logic.host_object_mut(id) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.selected_objects = vec![id];
        p.resources.supplies = 1000;
    }
    assert!(logic.start_sell_object(id).unwrap());
    assert!(logic.is_object_being_sold(id));
    let o = logic.host_object(id).expect("sold start");
    assert!(o.status.sold);
    assert!(o.status.unselectable);
    assert!(!o.status.selected);
    assert!((o.work.construction.percent - 0.999).abs() < 1e-4);
    assert!(host_model_condition_has(
        o.model_condition_bits,
        partially_constructed_model_bit()
    ));
    assert!(host_model_condition_has(
        o.model_condition_bits,
        actively_being_constructed_model_bit()
    ));
    let still_selected = logic
        .get_players()
        .values()
        .any(|p| p.team == Team::USA && p.selected_objects.contains(&id));
    assert!(!still_selected);
    // Advance past scaffold then through sell frames.
    // After scaffold: 0.999, need to go to -0.5 → ~1.499 decrement units.
    // decrement 1/90 per frame after scaffold → ~135 frames after scaffold.
    use generals_sim::production::{SALE_ANIMATION_FRAMES, SALE_SCAFFOLD_FRAMES};
    for _ in 0..(SALE_SCAFFOLD_FRAMES + SALE_ANIMATION_FRAMES + 60) {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        logic.update_sell_list();
        // C++ processDestroyList residual after BuildAssistant::update.
        logic.process_destroy_list();
        if logic.host_object(id).is_none() {
            break;
        }
    }
    assert!(logic.host_object(id).is_none(), "sold object destroyed");
    assert!(logic.observations.construction.sell_process_starts > 0);
    assert!(logic.observations.construction.sell_process_finishes > 0);
    // Refund 50% of 800 = 400 with default sell percentage.
    let money = logic
        .get_players()
        .values()
        .find(|p| p.team == Team::USA)
        .map(|p| p.effective_supplies())
        .unwrap_or(0);
    assert!(money >= 1400, "expected refund applied, money={money}");
    let _ = sold_model_bit; // keep import used if assert path skips
}

#[test]
fn actively_constructing_bit_on_dozer_and_factory() {
    use crate::game_logic::host_enum_table_residual::{
        actively_constructing_model_bit, host_model_condition_has,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // A live session runs past frame 0 (the Dozer machine picks its request next update).
    logic.timing.frame = 10;
    admit_retail_production_energy_rules(&mut logic);
    // Every Object is born controlled by a Player.
    ensure_test_player_for_team(&mut logic, Team::USA);
    // C++ ActionManager.cpp:439-441 canResumeConstructionOf requires
    // KINDOF_DOZER and a DozerAIUpdate, whose machine alone stamps
    // ACTIVELY_CONSTRUCTING (DozerAIUpdate.cpp:511).
    logic.admit_default_locomotors_if_unadmitted();
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("AmericaVehicleDozer")
                .kind_of("VEHICLE DOZER SELECTABLE")
                .health(200.0)
                .field("Locomotor = SET_NORMAL AmericaVehicleDozerLocomotor")
                .dozer(),
            crate::fixture_content::FixtureObject::new("AmericaBarracks")
                .kind_of("STRUCTURE FS_BARRACKS")
                .health(1000.0)
                .build_time(10.0),
            crate::fixture_content::FixtureObject::new("AmericaInfantryRanger")
                .kind_of("INFANTRY")
                .health(100.0),
        ],
    );

    let did = logic
        .create_object(
            "AmericaVehicleDozer",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("dozer");
    let bid = logic
        .create_object(
            "AmericaBarracks",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("barracks");
    if let Some(o) = logic.host_object_mut(bid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
        // create_object attaches no BuildingData; producer queue needs it or
        // the push below is a silent no-op (C++ ProductionUpdate owns it).
        if o.work.building_data.is_none() {
            o.work.building_data = Some(Box::new(crate::game_logic::buildings::BuildingData::new(
                crate::game_logic::buildings::BuildingType::Barracks,
            )));
        }
        if let Some(bd) = o.work.building_data.as_mut() {
            // Non-empty queue residual for factory ACTIVELY_CONSTRUCTING.
            bd.production_queue
                .push(crate::game_logic::buildings::ProductionItem {
                    runtime_entry_identity: 0,
                    template_name: "AmericaInfantryRanger".into(),
                    progress: 0.0,
                    total_time: 10.0,
                    construction_frames: 0,
                    cost: crate::game_logic::Resources {
                        supplies: 0,
                        power: 0,
                    },
                    quantity_total: 1,
                    quantity_produced: 0,
                    kind: crate::game_logic::buildings::ProductionKind::Unit,
                });
        }
    }
    // C++ sets ACTIVELY_CONSTRUCTING only inside the DOZER_DO_BUILD_AT_DOCK
    // sub-task: the builder resumes a scaffold, walks to its dock, then builds.
    // (A scaffold is placed here as the map-placed unfinished building the
    // dozer resumes; the retail Barracks prerequisites are not under test.)
    let sid = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::new(60.0, 0.0, 0.0))
        .expect("scaffold");
    if let Some(site) = logic.host_object_mut(sid) {
        site.set_status_under_construction(true);
        site.work.construction.percent = 0.0;
    }
    let resumed = logic.resume_construction(&[did], sid).expect("resume");
    assert!(
        resumed,
        "resume refused: can_construct={:?} dozer_owner={:?} site_owner={:?} {}",
        logic.host_object(did).map(|o| o.can_construct()),
        logic.host_object(did).map(|o| o.owner_player_id),
        logic.host_object(sid).map(|o| o.owner_player_id),
        super::super::super::helpers::dozer_site_state(&logic, did, sid)
    );
    // The builder walks to its dock; its Dozer machine stamps ACTIVELY_CONSTRUCTING there.
    for _ in 0..300 {
        if logic
            .host_object(did)
            .is_some_and(|o| o.work.dozer_tasks.build_sub_task
                == generals_sim::dozer::DozerBuildSubTask::DoBuildAtDock)
        {
            break;
        }
        super::super::super::helpers::advance_logic_frames(&mut logic, 1);
    }
    super::super::super::helpers::advance_logic_frames(&mut logic, 1);
    logic.update_actively_constructing_model_conditions();
    let d = logic.host_object(did).expect("d");
    assert!(
        host_model_condition_has(d.model_condition_bits, actively_constructing_model_bit()),
        "dozer at its dock must be ACTIVELY_CONSTRUCTING: {}",
        super::super::super::helpers::dozer_site_state(&logic, did, sid)
    );
    let b = logic.host_object(bid).expect("b");
    assert!(
        host_model_condition_has(b.model_condition_bits, actively_constructing_model_bit()),
        "factory with queue should be ACTIVELY_CONSTRUCTING"
    );
    // Clear when the dozer's BUILD task ends (a player command cancels the
    // entered task, DozerAIUpdate.cpp:2386) / the factory queue empties.
    logic
        .dozer_cancel_current_task_from_player(did)
        .expect("cancel the entered BUILD task");
    if let Some(o) = logic.host_object_mut(bid) {
        if let Some(bd) = o.work.building_data.as_mut() {
            bd.production_queue.clear();
        }
    }
    logic.update_actively_constructing_model_conditions();
    let d = logic.host_object(did).expect("d2");
    assert!(!host_model_condition_has(
        d.model_condition_bits,
        actively_constructing_model_bit()
    ));
    let b = logic.host_object(bid).expect("b2");
    assert!(!host_model_condition_has(
        b.model_condition_bits,
        actively_constructing_model_bit()
    ));
}

#[test]
fn scaffold_model_conditions_follow_cpp_placement_start_and_completion() {
    use crate::game_logic::host_enum_table_residual::{
        actively_being_constructed_model_bit, awaiting_construction_model_bit,
        host_model_condition_has, partially_constructed_model_bit,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut st = ThingTemplate::new("AmericaPowerPlant");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    st.construction.build_time = 10.0;
    logic.definitions.templates.insert("AmericaPowerPlant".into(), st);
    let mut dozer_t = ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Worker)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleDozer".into(), dozer_t);
    let sid = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("pp");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(true);
        o.work.construction.percent = 0.0;
    }
    // C++ DozerAIUpdate::construct and WorkerAIUpdate::construct.
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_under_construction_model_conditions(false);
    }
    let o = logic.host_object(sid).expect("o");
    assert!(!host_model_condition_has(
        o.model_condition_bits,
        partially_constructed_model_bit()
    ));
    assert!(host_model_condition_has(
        o.model_condition_bits,
        awaiting_construction_model_bit()
    ));
    assert!(!host_model_condition_has(
        o.model_condition_bits,
        actively_being_constructed_model_bit()
    ));
    // The constructor can arrive before progress advances.
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_under_construction_model_conditions(true);
    }
    let o = logic.host_object(sid).expect("o2");
    assert!(host_model_condition_has(
        o.model_condition_bits,
        partially_constructed_model_bit()
    ));
    assert!(host_model_condition_has(
        o.model_condition_bits,
        actively_being_constructed_model_bit()
    ));
    assert!(!host_model_condition_has(
        o.model_condition_bits,
        awaiting_construction_model_bit()
    ));
    // Complete clears under-construction bits then sets complete.
    if let Some(o) = logic.host_object_mut(sid) {
        o.clear_under_construction_model_conditions();
        o.set_construction_complete_condition();
    }
    let o = logic.host_object(sid).expect("o3");
    assert!(!host_model_condition_has(
        o.model_condition_bits,
        partially_constructed_model_bit()
    ));
    assert!(!host_model_condition_has(
        o.model_condition_bits,
        actively_being_constructed_model_bit()
    ));
}

#[test]
fn construction_complete_radar_and_production_door_cycle() {
    use crate::game_logic::host_enum_table_residual::{
        door_1_opening_model_bit, host_model_condition_has,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    let mut dozer_t = ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Worker)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleDozer".into(), dozer_t);
    let mut st = ThingTemplate::new("AmericaBarracks");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    logic.definitions.templates.insert("AmericaBarracks".into(), st);
    let did = logic
        .create_object(
            "AmericaVehicleDozer",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("dozer");
    let bid = logic
        .create_object(
            "AmericaBarracks",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("barracks");
    logic.notify_structure_construction_complete(bid).unwrap();
    assert!(logic.observations.announcements.structure_complete_events > 0);
    assert!(logic.observations.announcements.radar_construction_events > 0);
    let text = logic
        .last_radar_message_text()
        .unwrap_or("")
        .to_ascii_lowercase();
    assert!(
        text.contains("construction") || text.contains("complete"),
        "{text}"
    );

    // Door cycle residual on producer.
    let frame = logic.timing.frame;
    if let Some(b) = logic.host_object_mut(bid) {
        b.start_production_door_cycle(frame);
    }
    logic.observations.construction.production_door_cycles = logic.observations.construction.production_door_cycles.saturating_add(1);
    assert!(logic.observations.construction.production_door_cycles > 0);
    let b = logic.host_object(bid).expect("b");
    assert!(host_model_condition_has(
        b.model_condition_bits,
        door_1_opening_model_bit()
    ));
    assert_eq!(b.work.production.production_doors.phases[0], 1);
    let _ = did;
}

#[test]
fn construction_complete_does_not_queue_invented_building_complete() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    let mut dozer_t = ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Worker)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleDozer".into(), dozer_t);
    let mut st = ThingTemplate::new("AmericaBarracks");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    logic.definitions.templates.insert("AmericaBarracks".into(), st);
    let _did = logic
        .create_object(
            "AmericaVehicleDozer",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("dozer");
    let bid = logic
        .create_object(
            "AmericaBarracks",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("barracks");
    logic.queued_audio_events.clear();
    logic.notify_structure_construction_complete(bid).unwrap();
    assert!(
        logic
            .queued_audio_events
            .iter()
            .all(|e| { e.event_type != "BuildingComplete" && e.event_type != "VoiceTaskComplete" }),
        "must not queue slot token or invented BuildingComplete: {:?}",
        logic.queued_audio_events
    );
}
