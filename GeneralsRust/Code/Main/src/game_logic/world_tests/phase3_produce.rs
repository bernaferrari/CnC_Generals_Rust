//! Phase 3 host produce / AI / path tests — drive shipped GameLogic functions.
#![allow(unused_imports, non_snake_case, unused_variables)]
use super::super::*;
use super::helpers::*;

#[test]
fn barracks_command_set_allows_ranger_rejects_crusader() {
    use crate::game_logic::host_production_buildable_command_residual::{
        CANMAKE_NO_PREREQ, CANMAKE_OK, command_set_allows_unit,
    };
    assert_eq!(
        command_set_allows_unit("AmericaBarracks", "AmericaInfantryRanger"),
        Some(true)
    );
    assert_eq!(
        command_set_allows_unit("AmericaBarracks", "AmericaTankCrusader"),
        Some(false)
    );
    assert_eq!(
        command_set_allows_unit("TestBarracks", "TestInfantry"),
        None
    );
    assert_eq!(
        command_set_allows_unit("Nuke_AmericaBarracks", "AmericaInfantryRanger"),
        None,
        "fallback must not authorize a general variant through a suffix match"
    );
    assert_eq!(
        command_set_allows_unit("AmericaBarracks", "americainfantryranger"),
        Some(false),
        "fallback target identities stay exact as well"
    );

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut barracks = ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0)
        .set_cost(600, -1);
    logic.definitions.templates.insert("AmericaBarracks".into(), barracks);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .set_health(100.0)
        .set_cost(150, 0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut tank = ThingTemplate::new("AmericaTankCrusader");
    tank.add_kind_of(KindOf::Vehicle)
        .set_health(400.0)
        .set_cost(900, 0);
    logic.definitions.templates.insert("AmericaTankCrusader".into(), tank);

    let bid = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    if let Some(o) = logic.host_object_mut(bid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    assert_eq!(
        logic.can_make_unit(bid, "AmericaInfantryRanger"),
        CANMAKE_OK
    );
    assert_eq!(
        logic.can_make_unit(bid, "AmericaTankCrusader"),
        CANMAKE_NO_PREREQ
    );
    assert!(logic.enqueue_production(bid, "AmericaInfantryRanger".into()));
    assert!(!logic.enqueue_production(bid, "AmericaTankCrusader".into()));
}

#[test]
fn china_and_gla_barracks_command_sets_allow_retail_infantry() {
    use crate::game_logic::host_production_buildable_command_residual::{
        CANMAKE_NO_PREREQ, CANMAKE_OK, command_set_allows_unit,
    };
    assert_eq!(
        command_set_allows_unit("ChinaBarracks", "ChinaInfantryRedguard"),
        Some(true)
    );
    assert_eq!(
        command_set_allows_unit("ChinaBarracks", "AmericaInfantryRanger"),
        Some(false)
    );
    assert_eq!(
        command_set_allows_unit("GLABarracks", "GLAInfantryRebel"),
        Some(true)
    );
    assert_eq!(
        command_set_allows_unit("GLABarracks", "AmericaInfantryRanger"),
        Some(false)
    );
    assert_eq!(
        command_set_allows_unit("ChinaWarFactory", "ChinaTankBattleMaster"),
        Some(true)
    );
    assert_eq!(
        command_set_allows_unit("GLAArmsDealer", "GLAVehicleTechnical"),
        Some(true)
    );

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    ensure_test_player_for_team(&mut logic, Team::GLA);

    let mut china_brx = ThingTemplate::new("ChinaBarracks");
    china_brx
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0)
        .set_cost(500, -1);
    logic.definitions.templates.insert("ChinaBarracks".into(), china_brx);
    let mut redguard = ThingTemplate::new("ChinaInfantryRedguard");
    redguard
        .add_kind_of(KindOf::Infantry)
        .set_health(100.0)
        .set_cost(80, 0);
    logic
        .definitions.templates
        .insert("ChinaInfantryRedguard".into(), redguard);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .set_health(100.0)
        .set_cost(150, 0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);

    let mut gla_brx = ThingTemplate::new("GLABarracks");
    gla_brx
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(900.0)
        .set_cost(200, -1);
    logic.definitions.templates.insert("GLABarracks".into(), gla_brx);
    let mut rebel = ThingTemplate::new("GLAInfantryRebel");
    rebel
        .add_kind_of(KindOf::Infantry)
        .set_health(100.0)
        .set_cost(80, 0);
    logic.definitions.templates.insert("GLAInfantryRebel".into(), rebel);

    let china_id = logic
        .create_object("ChinaBarracks", Team::China, glam::Vec3::ZERO)
        .expect("china barracks");
    if let Some(o) = logic.host_object_mut(china_id) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    assert_eq!(
        logic.can_make_unit(china_id, "ChinaInfantryRedguard"),
        CANMAKE_OK
    );
    assert_eq!(
        logic.can_make_unit(china_id, "AmericaInfantryRanger"),
        CANMAKE_NO_PREREQ
    );
    assert!(logic.enqueue_production(china_id, "ChinaInfantryRedguard".into()));
    assert!(!logic.enqueue_production(china_id, "AmericaInfantryRanger".into()));

    let gla_id = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(80.0, 0.0, 0.0))
        .expect("gla barracks");
    if let Some(o) = logic.host_object_mut(gla_id) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    assert_eq!(logic.can_make_unit(gla_id, "GLAInfantryRebel"), CANMAKE_OK);
    assert_eq!(
        logic.can_make_unit(gla_id, "AmericaInfantryRanger"),
        CANMAKE_NO_PREREQ
    );
    assert!(logic.enqueue_production(gla_id, "GLAInfantryRebel".into()));
    assert!(!logic.enqueue_production(gla_id, "AmericaInfantryRanger".into()));
}

#[test]
fn construction_percent_cpp_scale_and_exclusive_dozer() {
    use crate::game_logic::host_production_buildable_command_residual::{
        CONSTRUCTION_COMPLETE_PERCENT, CONSTRUCTION_SELL_PERCENT,
        cpp_construction_percent_to_host_fraction, host_fraction_to_cpp_construction_percent,
    };
    assert_eq!(
        host_fraction_to_cpp_construction_percent(1.0, false, false),
        CONSTRUCTION_COMPLETE_PERCENT
    );
    assert_eq!(
        host_fraction_to_cpp_construction_percent(0.5, true, false),
        50
    );
    assert_eq!(
        host_fraction_to_cpp_construction_percent(0.4, true, true),
        CONSTRUCTION_SELL_PERCENT
    );
    assert!((cpp_construction_percent_to_host_fraction(-1) - 1.0).abs() < 1e-6);
    assert!((cpp_construction_percent_to_host_fraction(25) - 0.25).abs() < 1e-6);

    // Authored DozerAIUpdate builder: only an INI-admitted Dozer machine owns
    // the BUILD task (a programmatic template carries no DozerAIUpdate).
    let mut logic = admitted_dozer_world();
    admit_retail_production_energy_rules(&mut logic);
    let sid = logic
        .create_object("TestBuilding", Team::USA, glam::Vec3::ZERO)
        .expect("bldg");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(true);
        o.work.construction.percent = 0.1;
        o.template_mut().construction.build_time = 10.0;
    }
    let before = logic
        .host_object(sid)
        .map(|o| o.work.construction.percent)
        .unwrap_or(0.0);
    let _ = logic.update_with_dt(1.0);
    let after_idle = logic
        .host_object(sid)
        .map(|o| o.work.construction.percent)
        .unwrap_or(0.0);
    assert!(
        (after_idle - before).abs() < 1e-5,
        "zero assigned dozers must not ghost-progress (before={before} after={after_idle})"
    );

    let did = logic
        .create_object("TestDozer", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("dozer");
    // C++ DozerAIUpdate::resumeConstruction assigns the builder (aiResumeConstruction).
    assert!(logic.resume_construction(&[did], sid).expect("result"));
    // Construction contributions belong to the Dozer machine's own frames.
    // The builder walks to its dock, then contributes each frame.
    advance_logic_frames(&mut logic, 120);
    let after_dock = logic
        .host_object(sid)
        .map(|o| o.work.construction.percent)
        .unwrap_or(0.0);
    assert!(
        after_dock > after_idle,
        "exclusive docked dozer must advance construction ({after_idle} -> {after_dock})"
    );
    let cpp = logic
        .host_authoritative_construction_cpp(sid)
        .expect("cpp pct");
    assert!(cpp.1, "still under construction");
    assert!(
        cpp.0 >= 0 && cpp.0 < 100,
        "cpp percent 0-100, got {}",
        cpp.0
    );
}

#[test]
fn exclusive_dozer_does_not_stack_build_rate() {
    // C++ DozerAIUpdate.cpp:305 — getBuilderID() != dozer refuses a second builder.
    // Authored DozerAIUpdate dozer: only an installed Dozer machine owns the
    // BUILD task whose builder id the second dozer is refused against.
    let mut logic = admitted_dozer_world();
    admit_retail_production_energy_rules(&mut logic);
    // C++ ThingTemplate::calcTimeToBuild (ThingTemplate.cpp:1541-1558): a
    // 0/0 energy grid returns supply ratio 0 → build time ×2 (min 0.5
    // speed). The exclusivity contract asserts the 1× rate, so satisfy the
    // grid instead of eating the low-power penalty.
    logic.roster.players.get_mut(&0).expect("player").power_produced = 10;
    let sid = logic
        .create_object_under_construction("TestBuilding", Team::USA, glam::Vec3::ZERO)
        .expect("scaffold").expect("ObjectId");
    if let Some(o) = logic.host_object_mut(sid) {
        o.template_mut().construction.build_time = 10.0;
        o.work.construction.percent = 0.0;
    }
    let d1 = logic
        .create_object("TestDozer", Team::USA, glam::Vec3::new(2.0, 0.0, 0.0))
        .expect("dozer1");
    let d2 = logic
        .create_object("TestDozer", Team::USA, glam::Vec3::new(3.0, 0.0, 0.0))
        .expect("dozer2");
    assert_eq!(logic.resume_construction(&[d1], sid).expect("result"), true);
    // ActionManager.cpp:458-485 refuses only while the recorded builder is in
    // DOZER_TASK_BUILD on this structure: let d1's machine enter that task.
    for _ in 0..3 {
        drive_dozer_frame(&mut logic, &[d1]);
    }
    let frame = logic.timing.frame;
    if let Some((d, attack_events)) = logic.host_object_and_attack_events_mut(d2) {
        d.set_target(
            Some(sid),
            frame,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        d.set_ai_state(
            AIState::Constructing,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert_eq!(
        logic.host_object(sid).and_then(|o| o.work.construction.builder_id),
        Some(d1),
        "structure must keep the first exclusive builder"
    );
    assert!(!logic.can_resume_construction_of(d2, sid));
    // d1 walks to its dock; once it contributes, measure a fixed window.
    let mut walked = 0;
    while logic
        .host_object(sid)
        .map(|o| o.work.construction.percent)
        .unwrap_or(0.0)
        <= 0.0
        && walked < 300
    {
        advance_logic_frames(&mut logic, 1);
        walked += 1;
    }
    let start = logic
        .host_object(sid)
        .map(|o| o.work.construction.percent)
        .unwrap_or(0.0);
    assert!(start > 0.0, "the first builder must reach its dock");
    // One building frame advances the site by 1/frames (energy-scaled); the second
    // targeting dozer must add nothing to that rate.
    advance_logic_frames(&mut logic, 1);
    let per_frame = logic
        .host_object(sid)
        .map(|o| o.work.construction.percent)
        .unwrap_or(0.0)
        - start;
    assert!(per_frame > 0.0, "the first builder keeps building");
    let mid = start + per_frame;
    advance_logic_frames(&mut logic, 30);
    let after = logic
        .host_object(sid)
        .map(|o| o.work.construction.percent)
        .unwrap_or(0.0)
        - mid;
    assert!(
        (after - 30.0 * per_frame).abs() < per_frame * 0.5,
        "two targeting dozers must not stack; expected {} (30 frames), got {after}",
        30.0 * per_frame
    );
}

#[test]
fn under_construction_starts_at_one_hp_and_gains_linearly() {
    // C++ DozerAIUpdate.cpp:1708 start 1 HP; :526 +maxHealth/framesToBuild per frame.
    // Authored DozerAIUpdate builder: only an INI-admitted Dozer machine owns
    // the BUILD task (a programmatic template carries no DozerAIUpdate).
    let mut logic = admitted_dozer_world();
    admit_retail_production_energy_rules(&mut logic);
    // C++ Energy::getEnergySupplyRatio uses production/consumption, not the
    // compatibility power_available/resources fields authored by the helper.
    logic.get_player_mut(0).unwrap().power_produced = 100;
    let sid = logic
        .create_object_under_construction("TestBuilding", Team::USA, glam::Vec3::ZERO)
        .expect("scaffold").expect("ObjectId");
    let max_hp = logic
        .host_object(sid)
        .map(|o| o.active_body_ledger.health.maximum)
        .unwrap_or(0.0);
    let start_hp = logic
        .host_object(sid)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        (start_hp - 1.0).abs() < 1e-4,
        "under-construction HP must start at 1, got {start_hp} (max={max_hp})"
    );
    assert!(
        (start_hp - max_hp * 0.1).abs() > 1.0,
        "must not start at 10% max ({})",
        max_hp * 0.1
    );
    if let Some(o) = logic.host_object_mut(sid) {
        o.template_mut().construction.build_time = 10.0; // 300 frames
    }
    let did = logic
        .create_object("TestDozer", Team::USA, glam::Vec3::new(2.0, 0.0, 0.0))
        .expect("dozer");
    assert_eq!(logic.resume_construction(&[did], sid).expect("result"), true);
    // Construction contributions belong to the Dozer machine's own frames. The builder walks to its dock first; every building frame then adds
    // max/frames HP together with 1/frames percent.
    let mut walked = 0;
    while logic
        .host_object(sid)
        .map(|o| o.work.construction.percent)
        .unwrap_or(0.0)
        <= 0.0
        && walked < 300
    {
        advance_logic_frames(&mut logic, 1);
        walked += 1;
    }
    advance_logic_frames(&mut logic, 30);
    let percent = logic
        .host_object(sid)
        .map(|o| o.work.construction.percent)
        .unwrap_or(0.0);
    let after = logic
        .host_object(sid)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(percent > 0.0, "the builder must reach its dock and build");
    let expected = 1.0 + max_hp * percent;
    assert!(
        (after - expected).abs() < 0.05,
        "linear per-frame HP gain expected ~{expected}, got {after}"
    );
}

#[test]
fn factory_door_phases_use_ini_door_times() {
    // C++ ProductionUpdate.cpp:113-115 DoorOpeningTime/DoorWaitOpenTime/DoorCloseTime.
    use crate::game_logic::host_production_buildable_command_residual::{
        producer_door_phase_duration, producer_door_phase_frames,
    };
    use crate::game_logic::host_structure_economy::structure_economy_ms_to_frames;
    assert_eq!(
        producer_door_phase_frames("AmericaWarFactory"),
        (
            structure_economy_ms_to_frames(3250),
            structure_economy_ms_to_frames(3000),
            structure_economy_ms_to_frames(4000),
        )
    );
    assert_eq!(
        producer_door_phase_duration("AmericaWarFactory", 1),
        structure_economy_ms_to_frames(3250)
    );
    assert_eq!(
        producer_door_phase_duration("AmericaCommandCenter", 1),
        crate::game_logic::host_structure_economy::USA_CC_DOOR_OPENING_FRAMES
    );
    assert_eq!(producer_door_phase_frames("TestBarracks"), (0, 0, 0));

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut wf = ThingTemplate::new("AmericaWarFactory");
    wf.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSWarFactory)
        .set_health(1500.0)
        .set_cost(2000, -1);
    logic.definitions.templates.insert("AmericaWarFactory".into(), wf);
    let id = logic
        .create_object("AmericaWarFactory", Team::USA, glam::Vec3::ZERO)
        .expect("wf");
    if let Some(o) = logic.host_object_mut(id) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
        o.start_production_door_cycle(0);
        assert_eq!(o.work.production.production_doors.phases[0], 1);
        assert_eq!(
            o.work.production.production_doors.phase_end_frames[0],
            structure_economy_ms_to_frames(3250)
        );
        assert_ne!(
            o.work.production.production_doors.phase_end_frames[0], 15,
            "must not use hardcoded 15f opening"
        );
    }
}

#[test]
fn queue_head_allowed_to_build_recheck_cancels_script_disallowed_unit() {
    // C++ ProductionUpdate.cpp:671-682: allowedToBuild re-check; dozers stay.
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_barracks_template(&mut logic);
    ensure_test_infantry_template(&mut logic);
    ensure_test_dozer_template(&mut logic);
    let bid = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("brx");
    if let Some(o) = logic.host_object_mut(bid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    assert!(logic.enqueue_production(bid, "TestInfantry".into()));
    if let Some(p) = logic.get_player_mut(0) {
        p.set_can_build_units(false);
    }
    logic.update_production(1.0 / 30.0);
    let qlen = logic
        .host_object(bid)
        .and_then(|o| o.work.building_data.as_ref())
        .map(|b| b.production_queue.len())
        .unwrap_or(99);
    assert_eq!(qlen, 0, "script-disallowed unit head must cancel");

    if let Some(p) = logic.get_player_mut(0) {
        p.set_can_build_units(true);
    }
    ensure_test_command_center_template(&mut logic);
    let cc = logic
        .create_object(
            "TestCommandCenter",
            Team::USA,
            glam::Vec3::new(40.0, 0.0, 0.0),
        )
        .expect("cc");
    if let Some(o) = logic.host_object_mut(cc) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    assert!(logic.enqueue_production(cc, "TestDozer".into()));
    if let Some(p) = logic.get_player_mut(0) {
        p.set_can_build_units(false);
    }
    logic.update_production(1.0 / 30.0);
    let qlen = logic
        .host_object(cc)
        .and_then(|o| o.work.building_data.as_ref())
        .map(|b| b.production_queue.len())
        .unwrap_or(0);
    assert_eq!(
        qlen, 1,
        "dozer queue head must survive allowedToBuild false"
    );
}

#[test]
fn completed_ranger_leaves_barracks_without_a_door_cycle() {
    use crate::game_logic::host_production_buildable_command_residual::{
        producer_num_door_animations, production_door_allows_spawn,
    };
    assert_eq!(producer_num_door_animations("AmericaBarracks"), 0);
    assert_eq!(producer_num_door_animations("AmericaAirfield"), 4);
    assert_eq!(producer_num_door_animations("TestBarracks"), 0);
    assert!(!production_door_allows_spawn(1, 0));
    assert!(!production_door_allows_spawn(1, 1));
    assert!(production_door_allows_spawn(1, 2));
    assert!(production_door_allows_spawn(0, 0));

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut barracks = ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0)
        .set_cost(600, -1);
    logic.definitions.templates.insert("AmericaBarracks".into(), barracks);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .set_health(100.0)
        .set_cost(0, 0);
    ranger.construction.build_time = 0.01;
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let bid = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("brx");
    if let Some(o) = logic.host_object_mut(bid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    assert!(logic.enqueue_production(bid, "AmericaInfantryRanger".into()));
    // Fast-forward queue head to complete without opening the door.
    if let Some(o) = logic.host_object_mut(bid) {
        if let Some(b) = o.work.building_data.as_mut() {
            if let Some(item) = b.production_queue.first_mut() {
                item.progress = item.total_time;
                item.construction_frames = 10_000;
            }
        }
        o.work.production.production_doors.phases[0] = 0;
    }
    let before_units = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.identity.template_name == "AmericaInfantryRanger")
        .count();
    let _ = logic.update_with_dt(1.0 / 30.0);
    let after_units = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.identity.template_name == "AmericaInfantryRanger")
        .count();
    assert_eq!(
        after_units,
        before_units + 1,
        "the completed ranger should leave on the first production tick"
    );
    assert_eq!(logic.host_object(bid).unwrap().work.production.production_doors.phases[0], 0);
}

#[test]
fn start_production_door_cycle_preserves_opening_deadline() {
    // C++ ProductionUpdate.cpp:746-773: already-OPENING does not rewrite
    // DoorOpeningTime. A second start must not push the deadline out.
    use crate::game_logic::host_production_buildable_command_residual::producer_door_phase_duration;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut wf = ThingTemplate::new("AmericaWarFactory");
    wf.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSWarFactory)
        .set_health(1500.0)
        .set_cost(2000, -1);
    logic.definitions.templates.insert("AmericaWarFactory".into(), wf);
    let id = logic
        .create_object("AmericaWarFactory", Team::USA, glam::Vec3::ZERO)
        .expect("wf");
    let open = producer_door_phase_duration("AmericaWarFactory", 1);
    assert!(open > 1, "fixture must use a multi-frame DoorOpeningTime");
    if let Some(o) = logic.host_object_mut(id) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
        o.start_production_door_cycle(10);
        assert_eq!(o.work.production.production_doors.phases[0], 1);
        assert_eq!(o.work.production.production_doors.phase_end_frames[0], 10 + open);
        o.start_production_door_cycle(11);
        assert_eq!(o.work.production.production_doors.phases[0], 1);
        assert_eq!(
            o.work.production.production_doors.phase_end_frames[0],
            10 + open,
            "already-OPENING must preserve DoorOpeningTime"
        );
        assert!(!o.tick_production_door(10 + open));
        assert_eq!(
            o.work.production.production_doors.phases[0], 1,
            "C++ keeps OPENING at the exact deadline"
        );
        assert!(!o.tick_production_door(10 + open + 1));
        assert_eq!(o.work.production.production_doors.phases[0], 2, "door must reach WAITING_OPEN");
    }
}

#[test]
fn door_animated_factory_releases_after_opening_time() {
    // C++ ProductionUpdate.cpp:746-773 + 795: spawn when WAITING_OPEN after
    // DoorOpeningTime. Host must not restart OPENING every blocked frame.
    use crate::game_logic::host_production_buildable_command_residual::producer_door_phase_duration;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut wf = ThingTemplate::new("AmericaWarFactory");
    wf.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSWarFactory)
        .set_health(1500.0)
        .set_cost(2000, -1);
    logic.definitions.templates.insert("AmericaWarFactory".into(), wf);
    let mut crusader = ThingTemplate::new("AmericaTankCrusader");
    crusader
        .add_kind_of(KindOf::Vehicle)
        .set_health(400.0)
        .set_cost(0, 0);
    crusader.construction.build_time = 0.01;
    logic
        .definitions.templates
        .insert("AmericaTankCrusader".into(), crusader);
    let bid = logic
        .create_object("AmericaWarFactory", Team::USA, glam::Vec3::ZERO)
        .expect("wf");
    if let Some(o) = logic.host_object_mut(bid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    assert!(logic.enqueue_production(bid, "AmericaTankCrusader".into()));
    if let Some(o) = logic.host_object_mut(bid) {
        if let Some(b) = o.work.building_data.as_mut() {
            if let Some(item) = b.production_queue.first_mut() {
                item.progress = item.total_time;
                item.construction_frames = 10_000;
            }
        }
    }
    let open = producer_door_phase_duration("AmericaWarFactory", 1);
    assert!(open > 1, "fixture must use a multi-frame DoorOpeningTime");
    let ids = [bid];
    logic.timing.frame = logic.timing.frame.max(1);
    let _ = logic.update_construction(&ids, 1.0 / 30.0);
    logic.update_production(1.0 / 30.0);
    let (phase0, end0) = {
        let o = logic.host_object(bid).expect("wf");
        (o.work.production.production_doors.phases[0], o.work.production.production_doors.phase_end_frames[0])
    };
    assert_eq!(phase0, 1, "closed door starts OPENING once");
    for _ in 0..3 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_construction(&ids, 1.0 / 30.0);
        logic.update_production(1.0 / 30.0);
    }
    let (phase1, end1, units_mid) = {
        let units = logic
            .host_objects()
            .registered_values()
            .filter(|o| o.identity.template_name == "AmericaTankCrusader")
            .count();
        let o = logic.host_object(bid).expect("wf");
        (
            o.work.production.production_doors.phases[0],
            o.work.production.production_doors.phase_end_frames[0],
            units,
        )
    };
    assert_eq!(phase1, 1);
    assert_eq!(end1, end0, "already-OPENING must preserve DoorOpeningTime");
    assert_eq!(units_mid, 0, "must not spawn before WAITING_OPEN");
    let remaining = end0.saturating_sub(logic.timing.frame);
    for _ in 0..=remaining {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_construction(&ids, 1.0 / 30.0);
        logic.update_production(1.0 / 30.0);
    }
    let phase2 = logic
        .host_object(bid)
        .map(|o| o.work.production.production_doors.phases[0])
        .unwrap_or(0);
    let units = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.identity.template_name == "AmericaTankCrusader")
        .count();
    assert_eq!(phase2, 2, "door must reach WAITING_OPEN");
    assert_eq!(
        units, 1,
        "factory must release the completed unit once WAITING_OPEN"
    );
}

#[test]
fn closing_factory_door_pops_waiting_open_for_next_unit() {
    // C++ ProductionUpdate.cpp:762-776 + 795: CLOSING (`m_doorClosedFrame != 0`)
    // pops to WAITING_OPEN and the completed unit exits this frame.
    use crate::game_logic::host_enum_table_residual::{
        door_1_waiting_open_model_bit, host_model_condition_has,
    };
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut wf = ThingTemplate::new("AmericaWarFactory");
    wf.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSWarFactory)
        .set_health(1500.0)
        .set_cost(2000, -1);
    logic.definitions.templates.insert("AmericaWarFactory".into(), wf);
    let mut crusader = ThingTemplate::new("AmericaTankCrusader");
    crusader
        .add_kind_of(KindOf::Vehicle)
        .set_health(400.0)
        .set_cost(0, 0);
    crusader.construction.build_time = 0.01;
    logic
        .definitions.templates
        .insert("AmericaTankCrusader".into(), crusader);
    let bid = logic
        .create_object("AmericaWarFactory", Team::USA, glam::Vec3::ZERO)
        .expect("wf");
    let door_end_frame = logic.timing.frame.saturating_add(90);
    if let Some(o) = logic.host_object_mut(bid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
        o.work.production.production_doors.phases[0] = 4;
        o.work.production.production_doors.active_index = 0;
        o.work.production.production_doors.phase_end_frames[0] = door_end_frame;
    }
    assert!(logic.enqueue_production(bid, "AmericaTankCrusader".into()));
    if let Some(o) = logic.host_object_mut(bid) {
        if let Some(b) = o.work.building_data.as_mut() {
            if let Some(item) = b.production_queue.first_mut() {
                item.progress = item.total_time;
                item.construction_frames = 10_000;
            }
        }
    }
    let ids = [bid];
    logic.timing.frame = logic.timing.frame.max(1);
    let _ = logic.update_construction(&ids, 1.0 / 30.0);
    logic.update_production(1.0 / 30.0);
    let phase = logic
        .host_object(bid)
        .map(|o| o.work.production.production_doors.phases[0])
        .unwrap_or(0);
    let waiting = logic.host_object(bid).is_some_and(|o| {
        host_model_condition_has(o.model_condition_bits, door_1_waiting_open_model_bit())
    });
    let units = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.identity.template_name == "AmericaTankCrusader")
        .count();
    assert_eq!(phase, 2, "CLOSING must pop to WAITING_OPEN, phase={phase}");
    assert!(waiting, "WAITING_OPEN model bit must be set");
    assert_eq!(
        units, 1,
        "next unit must exit this frame, not wait out DoorCloseTime"
    );
}

#[test]
fn completed_production_preserves_factory_identity_exit_facing_and_rally() {
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_barracks_template(&mut logic);
    ensure_test_infantry_template(&mut logic);

    let producer_id = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("producer");
    let exit_facing = 1.25;
    let rally = glam::Vec3::new(48.0, 0.0, -36.0);
    {
        let (producer, fixture_partition_producer) = logic
            .host_object_and_partition_mut(producer_id)
            .expect("producer object");
        producer.set_status_under_construction(false);
        producer.work.construction.percent = 1.0;
        producer.set_orientation_with_partition_owner(exit_facing, fixture_partition_producer);
    }

    assert!(logic.enqueue_production(producer_id, "TestInfantry".into()));
    {
        let producer = logic.host_object_mut(producer_id).expect("queued producer");
        let building = producer.work.building_data.as_mut().expect("building data");
        building.rally_point = Some(rally);
        let head = building.production_queue.first_mut().expect("queued unit");
        head.progress = head.total_time;
        head.construction_frames = 10_000;
    }

    // This drives the accepted queue through completion, spawn, and the exit
    // rally handoff; production runs after movement, so its initial facing is
    // directly observable in this logic frame.
    let _ = logic.update_with_dt(1.0 / 30.0);

    let unit = logic
        .host_objects()
        .registered_values()
        .find(|object| object.identity.template_name == "TestInfantry")
        .expect("completed unit");
    assert_eq!(unit.work.producer_id, Some(producer_id));
    assert!(
        (unit.get_orientation() - exit_facing).abs() < 1e-6,
        "unit must inherit the producer exit facing"
    );
    assert!(unit.is_selectable(), "completed unit must be selectable");
    assert_eq!(unit.ai_state(), AIState::Moving);
    // C++ DefaultProductionExitUpdate.cpp:88-94 pushes the ADJUSTED custom
    // rally: Pathfinder::adjustDestination (AIPathfind.cpp:5331) spiral +
    // checkForAdjust → adjustCoordToCell (AIPathfind.cpp:8936-8948) snaps to
    // the pathfind cell. The destination is that snapped rally, never the
    // raw coordinate.
    // Main's target_position is the active locomotor path node, not C++'s
    // separate final state-machine goal. The exit traverses the natural point
    // before the terminal adjusted rally (DefaultProductionExitUpdate:80-94).
    assert_eq!(
        unit.movement.target_position,
        unit.movement
            .path
            .get(unit.movement.path.cursor_ordinal(&unit.movement.path_cursor))
            .copied(),
        "active exit target must remain the current path node"
    );
    assert!(
        unit.movement.path.len() > 1,
        "natural exit and rally must both be retained"
    );
    let dest = unit
        .movement
        .path
        .last()
        .copied()
        .expect("terminal rally destination installed");
    assert!(
        (dest - rally).length() < 10.0,
        "destination must be the cell-adjusted rally {rally}, got {dest}"
    );
    assert_eq!(unit.movement.path.last().copied(), Some(dest));
}

#[test]
fn assign_unit_path_fail_closed_and_retail_ai_names() {
    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    let id = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::ZERO)
        .expect("inf");
    // Same-cell / already-there is not a wall march.
    let _ = logic.assign_unit_path(id, glam::Vec3::ZERO, &[]);
}

#[test]
fn dozer_dock_plays_under_construction_loop_and_stops_on_complete() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "dozer_dock_plays_under_construction_loop_and_stops_on_complete",
        || {
            use crate::game_logic::audio_dispatch_impl::{
                clear_test_template_voices, set_test_per_unit_sound,
            };
            clear_test_template_voices();
            set_test_per_unit_sound(
                "TestBuilding",
                "UnderConstruction",
                "BuildingConstructionLoop",
            );
            let mut logic = admitted_dozer_world();
            admit_retail_production_energy_rules(&mut logic);
            let sid = logic
                .create_object_under_construction("TestBuilding", Team::USA, glam::Vec3::ZERO)
                .expect("scaffold").expect("ObjectId");
            if let Some(o) = logic.host_object_mut(sid) {
                o.template_mut().construction.build_time = 10.0;
                o.work.construction.percent = 0.0;
            }
            let did = logic
                .create_object("TestDozer", Team::USA, glam::Vec3::new(2.0, 0.0, 0.0))
                .expect("dozer");
            assert_eq!(logic.resume_construction(&[did], sid).expect("result"), true);
            logic.queued_audio_events.clear();
            // The builder walks to its dock; arriving starts the UnderConstruction loop.
            let did = dock_builder_for_site(&mut logic, sid);
            assert!(
                logic.queued_audio_events.iter().any(|e| {
                    e.event_type == "BuildingConstructionLoop"
                        && e.is_looping
                        && !e.stop
                        && e.object_id == Some(sid)
                }),
                "docked dozer must start UnderConstruction loop: {:?}",
                logic.queued_audio_events
            );
            logic.queued_audio_events.clear();
            drive_dozer_frame(&mut logic, &[did, sid]);
            assert!(
                !logic.queued_audio_events.iter().any(|e| {
                    e.event_type == "BuildingConstructionLoop" && e.is_looping && !e.stop
                }),
                "already-playing loop must not restart: {:?}",
                logic.queued_audio_events
            );
            if let Some(o) = logic.host_object_mut(sid) {
                o.work.construction.percent = 0.99;
            }
            logic.queued_audio_events.clear();
            for _ in 0..30 {
                drive_dozer_frame(&mut logic, &[did, sid]);
                if logic
                    .host_object(sid)
                    .is_some_and(|o| !o.status.under_construction)
                {
                    break;
                }
            }
            assert!(
                logic
                    .host_object(sid)
                    .is_some_and(|o| !o.status.under_construction),
                "scaffold must complete"
            );
            assert!(
                logic.queued_audio_events.iter().any(|e| {
                    e.event_type == "BuildingConstructionLoop" && e.stop && e.object_id == Some(sid)
                }),
                "complete must finishBuildingSound: {:?}",
                logic.queued_audio_events
            );
            clear_test_template_voices();
        },
    );
}

fn construction_audio_fixture(logic: &mut GameLogic, pos: glam::Vec3) -> ObjectId {
    // A reset world re-admits the authored content; a world that already carries it
    // keeps its own admission.
    let _ = ensure_admitted_dozer_content(logic);
    // A reset world restarts at frame 0; a live session runs past it (the Dozer
    // machine picks its request on a later update).
    logic.timing.frame = logic.timing.frame.max(10);
    let site = logic
        .create_object_under_construction("TestBuilding", Team::USA, pos)
        .expect("construction site").expect("ObjectId");
    let object = logic.host_object_mut(site).unwrap();
    object.template_mut().construction.build_time = 10.0;
    object.work.construction.percent = 0.0;
    let dozer = logic
        .create_object("TestDozer", Team::USA, pos + glam::Vec3::new(2.0, 0.0, 0.0))
        .expect("builder");
    assert_eq!(logic.resume_construction(&[dozer], site).expect("result"), true);
    logic.queued_audio_events.clear();
    site
}

/// A construction site whose UnderConstruction sound comes from the per-test sound
/// override (programmatic template): for owner bookkeeping that never runs a builder.
fn construction_audio_site(logic: &mut GameLogic, pos: glam::Vec3) -> ObjectId {
    ensure_test_structure_template(logic);
    ensure_test_player_for_team(logic, Team::USA);
    let site = logic
        .create_object_under_construction("TestBuilding", Team::USA, pos)
        .expect("construction site")
        .expect("ObjectId");
    let object = logic.host_object_mut(site).unwrap();
    object.template_mut().construction.build_time = 10.0;
    object.work.construction.percent = 0.0;
    logic.queued_audio_events.clear();
    site
}

#[test]
fn construction_audio_same_id_completion_and_reset_are_owner_local() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "construction_audio_same_id_completion_and_reset_are_owner_local",
        || {
            use crate::game_logic::audio_dispatch_impl::{
                clear_test_template_voices, set_test_per_unit_sound,
            };
            clear_test_template_voices();
            set_test_per_unit_sound(
                "TestBuilding",
                "UnderConstruction",
                "BuildingConstructionLoop",
            );
            let mut a = admitted_dozer_world();
            let mut b = admitted_dozer_world();
            admit_retail_production_energy_rules(&mut a);
            admit_retail_production_energy_rules(&mut b);
            let a_site = construction_audio_fixture(&mut a, glam::Vec3::ZERO);
            let b_site = construction_audio_fixture(&mut b, glam::Vec3::ZERO);
            assert_eq!(a_site, b_site);
            let a_dozer = dock_builder_for_site(&mut a, a_site);
            let b_dozer = dock_builder_for_site(&mut b, b_site);
            for logic in [&a, &b] {
                assert!(
                    logic
                        .queued_audio_events
                        .iter()
                        .any(|event| event.event_type == "BuildingConstructionLoop"
                            && event.is_looping
                            && !event.stop
                            && event.object_id == Some(a_site)),
                    "each driving match must start its own same-ID loop"
                );
            }
            a.queued_audio_events.clear();
            b.queued_audio_events.clear();
            b.host_object_mut(b_site).unwrap().work.construction.percent = 0.99;
            for _ in 0..30 {
                drive_dozer_frame(&mut b, &[b_dozer, b_site]);
                if !b.host_object(b_site).unwrap().status.under_construction {
                    break;
                }
            }
            assert!(!b.host_object(b_site).unwrap().status.under_construction);
            assert!(
                b.objects.construction_audio_loop(b_site).is_none(),
                "completion detaches the site's sparse loop continuation"
            );
            assert!(
                b.queued_audio_events.iter().any(|event| event.stop
                    && event.event_type == "BuildingConstructionLoop"
                    && event.object_id == Some(b_site)),
                "completion must stop the loop: events={:?} loops={:?} percent={}",
                b.queued_audio_events
                    .iter()
                    .map(|event| (&event.event_type, event.stop, event.is_looping, event.object_id))
                    .collect::<Vec<_>>(),
                b.objects.construction_audio_loop(b_site),
                b.host_object(b_site).unwrap().work.construction.percent
            );
            drive_dozer_frame(&mut a, &[a_dozer, a_site]);
            assert!(
                !a.queued_audio_events
                    .iter()
                    .any(|event| event.event_type == "BuildingConstructionLoop"),
                "B completion must leave A playing"
            );
            b.reset();
            let b_site = construction_audio_fixture(&mut b, glam::Vec3::ZERO);
            assert_eq!(a_site, b_site);
            dock_builder_for_site(&mut b, b_site);
            assert!(b.queued_audio_events.iter().any(|event| event.is_looping
                && !event.stop
                && event.event_type == "BuildingConstructionLoop"));
            b.queued_audio_events.clear();
            b.reset();
            assert!(b.queued_audio_events.iter().any(|event| event.stop
                && event.event_type == "BuildingConstructionLoop"
                && event.object_id == Some(b_site)));
            let _candidate = GameLogic::new();
            a.queued_audio_events.clear();
            drive_dozer_frame(&mut a, &[a_dozer, a_site]);
            assert!(
                !a.queued_audio_events
                    .iter()
                    .any(|event| event.event_type == "BuildingConstructionLoop"),
                "B reset and candidate construction leave A playing"
            );
            clear_test_template_voices();
        },
    );
}

#[test]
fn construction_audio_replacement_stops_before_start_and_missing_sound_keeps_loop() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "construction_audio_replacement_stops_before_start_and_missing_sound_keeps_loop",
        || {
            use crate::game_logic::audio_dispatch_impl::{
                clear_test_template_voices, set_test_per_unit_sound,
            };
            clear_test_template_voices();
            set_test_per_unit_sound(
                "TestBuilding",
                "UnderConstruction",
                "BuildingConstructionLoop",
            );
            let mut logic = GameLogic::new();
            let pos = glam::Vec3::new(10.0, 3.0, 20.0);
            let site = construction_audio_site(&mut logic, pos);
            logic.start_building_sound(site, "TestBuilding", pos);
            logic.queued_audio_events.clear();
            set_test_per_unit_sound(
                "TestBuilding",
                "UnderConstruction",
                "ReplacementConstructionLoop",
            );
            logic.start_building_sound(site, "TestBuilding", pos);
            assert_eq!(logic.queued_audio_events.len(), 2);
            let old = &logic.queued_audio_events[0];
            assert_eq!(old.event_type, "BuildingConstructionLoop");
            assert!(old.stop && !old.is_looping);
            assert_eq!(old.object_id, Some(site));
            assert_eq!(old.position, Some(pos));
            let new = &logic.queued_audio_events[1];
            assert_eq!(new.event_type, "ReplacementConstructionLoop");
            assert!(!new.stop && new.is_looping);
            assert_eq!(new.priority, 80);
            assert_eq!(new.object_id, Some(site));
            assert_eq!(new.position, Some(pos));
            logic.queued_audio_events.clear();
            logic.start_building_sound(site, "TestBuilding", pos);
            assert!(
                logic.queued_audio_events.is_empty(),
                "same owner/event is suppressed"
            );
            set_test_per_unit_sound("TestBuilding", "UnderConstruction", "");
            logic.start_building_sound(site, "TestBuilding", pos);
            assert!(
                logic.queued_audio_events.is_empty(),
                "missing definition preserves existing playback"
            );
            logic.finish_building_sound(site);
            assert_eq!(logic.queued_audio_events.len(), 1);
            assert_eq!(
                logic.queued_audio_events[0].event_type,
                "ReplacementConstructionLoop"
            );
            assert!(logic.queued_audio_events[0].stop);
            clear_test_template_voices();
        },
    );
}

#[test]
fn construction_audio_restore_and_direct_removal_stop_outgoing_owner_loop() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "construction_audio_restore_and_direct_removal_stop_outgoing_owner_loop",
        || {
            use crate::game_logic::audio_dispatch_impl::{
                clear_test_template_voices, set_test_per_unit_sound,
            };
            clear_test_template_voices();
            set_test_per_unit_sound(
                "TestBuilding",
                "UnderConstruction",
                "BuildingConstructionLoop",
            );
            let mut source = GameLogic::new();
            let site = construction_audio_site(&mut source, glam::Vec3::ZERO);
            source.start_building_sound(site, "TestBuilding", glam::Vec3::ZERO);
            let builder = crate::save_load::snapshot::SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            let mut destination = GameLogic::new();
            let old_pos = glam::Vec3::new(8.0, 0.0, 9.0);
            let old_site = construction_audio_site(&mut destination, old_pos);
            assert_eq!(old_site, site);
            destination.start_building_sound(old_site, "TestBuilding", old_pos);
            destination.queued_audio_events.clear();
            destination.queue_audio_event(crate::game_logic::AudioEventRequest::new(
                "SupersededOldWorldPendingAudio",
            ));
            builder
                .restore_from_snapshot(&snapshot, &mut destination)
                .unwrap();
            assert!(
                destination
                    .queued_audio_events
                    .iter()
                    .any(|event| event.stop
                        && event.object_id == Some(site)
                        && event.position == Some(old_pos)
                        && event.event_type == "BuildingConstructionLoop"),
                "restore stops outgoing playback before replacing its position"
            );
            assert!(
                destination
                    .queued_audio_events
                    .iter()
                    .all(|event| event.event_type != "SupersededOldWorldPendingAudio"),
                "discard pending old output without discarding retirement stops"
            );
            assert_eq!(
                destination.host_object(site).unwrap().get_position(),
                glam::Vec3::ZERO
            );
            assert!(
                destination.objects.construction_audio_loop(site).is_none(),
                "restore admits no transient loop continuation"
            );
            destination.queued_audio_events.clear();
            destination.start_building_sound(site, "TestBuilding", glam::Vec3::ZERO);
            assert_eq!(
                destination.queued_audio_events.len(),
                1,
                "restored ID starts transient playback afresh"
            );
            assert!(
                destination.queued_audio_events[0].is_looping
                    && !destination.queued_audio_events[0].stop
            );
            destination.queued_audio_events.clear();
            destination.destroy_object(site).unwrap();
            destination.process_destroy_list();
            assert!(destination.host_object(site).is_none());
            assert!(
                destination
                    .queued_audio_events
                    .iter()
                    .any(|event| event.stop
                        && event.object_id == Some(site)
                        && event.position == Some(glam::Vec3::ZERO)
                        && event.event_type == "BuildingConstructionLoop")
            );
            source.queued_audio_events.clear();
            source.start_building_sound(site, "TestBuilding", glam::Vec3::ZERO);
            assert!(
                source.queued_audio_events.is_empty(),
                "destination restore/removal does not stop source playback"
            );
            clear_test_template_voices();
        },
    );
}
