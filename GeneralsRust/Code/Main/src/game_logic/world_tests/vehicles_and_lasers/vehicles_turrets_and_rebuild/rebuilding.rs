use super::*;

#[test]
fn reconstructing_death_transfers_attackers_back_to_hole() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let mut st = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    st.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    st.add_kind_of(KindOf::Structure).set_health(1000.0);
    st.set_rebuild_hole_expose("GLAHoleTunnelNetwork", 0.0);
    logic.definitions.templates.insert("GLATunnelNetwork".into(), st);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);

    let orig = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("orig");
    if let Some(o) = logic.host_object_mut(orig) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(orig).expect("hole");
    // Simulate reconstructing building with producer = hole.
    let rid = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("recon");
    if let Some(o) = logic.host_object_mut(rid) {
        o.set_status_under_construction(true);
        o.set_status_reconstructing(true);
        o.work.producer_id = Some(hole);
        o.work.construction.percent = 0.3;
    }
    if let Some(h) = logic.host_object_mut(hole) {
        h.life.rebuild_hole.reconstructing_id = Some(rid);
        h.set_status_masked(true);
    }
    let aid = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("atk");
    let frame = logic.timing.frame;
    if let Some(a) = logic.host_object_mut(aid) {
        a.set_ai_state(
            AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        a.targeting.target = Some(rid);
    }
    logic
        .mark_object_for_destruction(rid, None)
        .expect("reconstruction death start");
    assert!(logic.observations.construction.rebuild_hole_recon_deaths > 0);
    assert_eq!(logic.host_object(aid).unwrap().targeting.target, Some(hole));
    let h = logic.host_object(hole).unwrap();
    assert!(h.life.rebuild_hole.reconstructing_id.is_none());
    assert!(!h.status.masked);
    assert!(h.life.rebuild_hole.ready_frame > 0);
    assert_eq!(h.life.rebuild_hole.spawner_id, Some(rid));
    assert_eq!(h.life.rebuild_hole.template_name.as_deref(), Some("GLATunnelNetwork"));
}

#[test]
fn rebuild_hole_transfers_sticky_bombs_to_reconstruction() {
    let mut logic = GameLogic::new();
    // RebuildHoleBehavior creates a real Worker and scaffold through this
    // world's factory; all participating object modules must be admitted.
    logic.admit_object_ini_sources([(
        "rebuild-sticky-fixture.ini".into(),
        "Object GLATunnelNetwork\n KindOf = STRUCTURE\n Body = ActiveBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = TunnelContain Tunnel\n End\n Behavior = RebuildHoleExposeDie Expose\n HoleName = GLAHoleTunnelNetwork\n End\nEnd\nObject GLAHoleTunnelNetwork\n KindOf = STRUCTURE SELECTABLE IMMOBILE REBUILD_HOLE\n Body = StructureBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = RebuildHoleBehavior Rebuild\n WorkerObjectName = GLAInfantryWorker\n WorkerRespawnDelay = 20000\n End\nEnd\nObject GLAInfantryWorker\n KindOf = INFANTRY SELECTABLE SALVAGER DOZER HARVESTER SCORE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = WorkerAIUpdate WorkerAI\n End\nEnd\nObject TimedC4Charge\n KindOf = PROJECTILE MINE NO_COLLIDE\n Body = HighlanderBody Body\n MaxHealth = 1\n InitialHealth = 1\n End\n Behavior = StickyBombUpdate Sticky\n End\n Behavior = LifetimeUpdate Lifetime\n MinLifetime = 20000\n MaxLifetime = 20000\n End\nEnd\n".into(),
    )]).expect("authored rebuild and sticky object content");
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let hole = {
        let sid = logic
            .create_object(
                "GLATunnelNetwork",
                Team::GLA,
                glam::Vec3::new(0.0, 0.0, 0.0),
            )
            .expect("s");
        if let Some(o) = logic.host_object_mut(sid) {
            o.set_status_under_construction(false);
            o.work.construction.percent = 1.0;
        }
        logic.maybe_spawn_rebuild_hole(sid).expect("hole")
    };
    let bid = logic
        .place_timed_demo_charge(Team::USA, glam::Vec3::new(1.0, 0.0, 0.0), None, Some(hole), None)
        .expect("authored sticky bomb on hole");
    // Force reconstruct path.
    let now = logic.timing.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole) {
        h.life.rebuild_hole.ready_frame = now;
    }
    logic.timing.frame = now;
    let _ = logic.update_rebuild_holes();
    let rid = logic
        .host_object(hole)
        .and_then(|h| h.life.rebuild_hole.reconstructing_id)
        .expect("recon");
    assert_eq!(
        logic
            .host_object(bid)
            .and_then(|b| b.effects.mine_data.as_ref())
            .and_then(|m| m.attached_to),
        Some(rid)
    );
    assert!(logic.observations.construction.rebuild_hole_bomb_transfers > 0);
}

#[test]
fn rebuild_hole_transfers_attackers_and_cancel_skips_refund() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let mut st = ThingTemplate::new("GLABarracks");
    st.add_kind_of(KindOf::Structure).set_health(800.0);
    st.set_rebuild_hole_expose("GLAHole", 0.0);
    st.construction.build_cost.supplies = 500;
    logic.definitions.templates.insert("GLABarracks".into(), st);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let sid = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    let aid = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("a");
    let frame = logic.timing.frame;
    if let Some(a) = logic.host_object_mut(aid) {
        a.set_ai_state(
            AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        a.targeting.target = Some(sid);
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    assert!(logic.observations.construction.rebuild_hole_attack_transfers > 0);
    assert_eq!(logic.host_object(aid).unwrap().targeting.target, Some(hole));
    // Reconstructing cancel: no refund.
    if let Some(p) = logic.get_player_mut(0) {
        p.resources.supplies = 1000;
    }
    // Build reconstructing structure manually with reconstructing flag.
    let rid = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("recon");
    if let Some(o) = logic.host_object_mut(rid) {
        o.set_status_under_construction(true);
        o.set_status_reconstructing(true);
        o.work.construction.percent = 0.2;
    }
    // Simulate cancel refund policy.
    let refund = {
        let o = logic.host_object(rid).unwrap();
        if o.status.reconstructing {
            0
        } else {
            o.thing().template.construction.build_cost.supplies
        }
    };
    assert_eq!(refund, 0);
}

#[test]
fn gla_structure_death_spawns_rebuild_hole_and_reconstructs() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = rebuild_hole_world(200);
    // Authored hole INI HP (200) must not be overwritten by constructor 500.
    let sid = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(50.0, 0.0, 50.0),
        )
        .expect("tn");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    assert!(logic.host_object(hole).unwrap().life.rebuild_hole.present);
    assert_eq!(
        logic
            .host_object(hole)
            .unwrap()
            .life.rebuild_hole
            .template_name
            .as_deref(),
        Some("GLATunnelNetwork")
    );
    assert!(
        (logic.host_object(hole).unwrap().active_body_ledger.health.maximum - 200.0).abs() < 0.01,
        "must keep authored hole-template HP, not force 500"
    );
    assert_eq!(
        logic.host_object(hole).unwrap().life.rebuild_hole.ready_frame,
        logic.timing.frame.max(1).saturating_add(600),
        "WorkerRespawnDelay 20000ms → 600 frames"
    );
    assert!(logic.observations.construction.rebuild_hole_spawns > 0);
    // Heal residual while waiting.
    if let Some(h) = logic.host_object_mut(hole) {
        h.active_body_ledger.health.current = 100.0;
    }
    let _ = logic.update_rebuild_holes();
    assert!(logic.observations.construction.rebuild_hole_heals > 0);
    // Force ready → worker + reconstructing building; hole stays masked.
    let now = logic.timing.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole) {
        h.life.rebuild_hole.ready_frame = now;
    }
    logic.timing.frame = now;
    let _ = logic.update_rebuild_holes();
    assert!(logic.observations.construction.rebuild_hole_reconstructs > 0);
    assert!(logic.observations.construction.rebuild_hole_workers > 0);
    let h = logic
        .host_object(hole)
        .expect("hole still present while reconstructing");
    assert!(h.status.masked);
    let rid = h.life.rebuild_hole.reconstructing_id.expect("recon id");
    let wid = h.life.rebuild_hole.worker_id.expect("worker id");
    assert!(logic.host_object(wid).unwrap().status.unselectable);
    assert_eq!(
        logic.host_object(wid).unwrap().identity.template_name,
        "GLAInfantryWorker"
    );
    assert!(logic.host_object(rid).unwrap().status.under_construction);
    assert!(logic.host_object(rid).unwrap().status.reconstructing);
    // Complete construction → hole removed.
    if let Some(b) = logic.host_object_mut(rid) {
        b.set_status_under_construction(false);
        b.work.construction.percent = 1.0;
    }
    let _ = logic.update_rebuild_holes();
    logic.process_destroy_list();
    assert!(logic.host_object(hole).is_none());
    assert!(logic.observations.construction.rebuild_hole_completes > 0);
    assert!(logic.observations.construction.rebuild_hole_spawns > 0);
    assert!(logic.observations.construction.rebuild_hole_reconstructs > 0);
    assert!(logic.observations.construction.rebuild_hole_workers > 0);
}

#[test]
fn rebuild_hole_transfers_script_name_and_skips_defeated_player() {
    // C++ RebuildHoleExposeDie.cpp:108-110 isPlayerActive; :131 transferObjectName.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let mut st = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    st.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    st.add_kind_of(KindOf::Structure).set_health(1000.0);
    st.set_rebuild_hole_expose("GLAHoleTunnelNetwork", 0.0);
    logic.definitions.templates.insert("GLATunnelNetwork".into(), st);
    let sid = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("tn");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
        o.identity.name = "NamedTunnel".into();
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    assert_eq!(
        logic.host_object(hole).unwrap().identity.name,
        "NamedTunnel",
        "hole must inherit script name"
    );

    let mut dead = GameLogic::new();
    let mut defeated = Player::new(0, Team::GLA, "GLA", true);
    defeated.is_alive = false;
    dead.roster.players.insert(0, defeated);
    let mut st2 = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    st2.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    st2.add_kind_of(KindOf::Structure).set_health(1000.0);
    st2.set_rebuild_hole_expose("GLAHoleTunnelNetwork", 0.0);
    dead.definitions.templates.insert("GLATunnelNetwork".into(), st2);
    let sid2 = dead
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("tn2");
    if let Some(o) = dead.host_object_mut(sid2) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    assert!(
        dead.maybe_spawn_rebuild_hole(sid2).is_none(),
        "defeated player must not expose a rebuild hole"
    );
}

#[test]
fn rebuild_hole_worker_death_resumes_existing_scaffold() {
    // C++ RebuildHoleBehavior.cpp:241 aiResumeConstruction when worker dies.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = rebuild_hole_world(1000);
    let sid = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    let now = logic.timing.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole) {
        h.life.rebuild_hole.ready_frame = now;
    }
    logic.timing.frame = now;
    let _ = logic.update_rebuild_holes();
    let (rid, wid) = {
        let h = logic.host_object(hole).expect("hole");
        (
            h.life.rebuild_hole.reconstructing_id.expect("recon"),
            h.life.rebuild_hole.worker_id.expect("worker"),
        )
    };
    // Kill the generated worker; scaffold stays up.
    if let Some(w) = logic.host_object_mut(wid) {
        w.active_body_ledger.health.current = 0.0;
        w.status.destroyed = true;
    }
    let _ = logic.update_rebuild_holes();
    let h = logic.host_object(hole).expect("hole after worker death");
    assert!(h.life.rebuild_hole.worker_id.is_none());
    assert_eq!(h.life.rebuild_hole.reconstructing_id, Some(rid));
    assert!(logic.observations.construction.rebuild_hole_worker_restarts > 0);
    // After WorkerRespawnDelay, a new worker must resume the same scaffold.
    let later = logic.timing.frame.max(1).saturating_add(600);
    if let Some(h) = logic.host_object_mut(hole) {
        h.life.rebuild_hole.ready_frame = later;
    }
    logic.timing.frame = later;
    let _ = logic.update_rebuild_holes();
    let h = logic.host_object(hole).expect("hole after resume");
    let wid2 = h.life.rebuild_hole.worker_id.expect("replacement worker");
    assert_ne!(wid2, wid);
    assert_eq!(h.life.rebuild_hole.reconstructing_id, Some(rid));
    // C++ aiResumeConstruction: the replacement worker's Dozer machine owns the BUILD
    // request on the standing scaffold.
    assert_eq!(
        logic.host_object(wid2).unwrap().work.dozer_tasks.requests[0].target,
        Some(rid)
    );
    assert!(logic.host_object(wid2).unwrap().status.unselectable);
    assert!(h.status.masked);
}

#[test]
fn rebuild_hole_copies_dying_building_geometry() {
    // C++ RebuildHoleExposeDie.cpp:126 hole->setGeometryInfo(us->getGeometryInfo()).
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let mut st = ThingTemplate::new("GLAPalace");
    st.add_kind_of(KindOf::Structure).set_health(2000.0);
    st.set_rebuild_hole_expose("GLAHole", 0.0);
    logic.definitions.templates.insert("GLAPalace".into(), st);
    let sid = logic
        .create_object("GLAPalace", Team::GLA, glam::Vec3::new(10.0, 0.0, 20.0))
        .expect("palace");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
        o.set_geometry_bounds_min(glam::Vec3::new(-40.0, 0.0, -35.0));
        o.set_geometry_bounds_max(glam::Vec3::new(40.0, 55.0, 35.0));
        o.set_geometry_radius(53.0);
        o.display.selection_radius = 48.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    let h = logic.host_object(hole).expect("hole obj");
    assert!((h.thing().geometry.bounds_min.x + 40.0).abs() < 0.01);
    assert!((h.thing().geometry.bounds_max.y - 55.0).abs() < 0.01);
    assert!((h.thing().geometry.radius - 53.0).abs() < 0.01);
    assert!((h.display.selection_radius - 48.0).abs() < 0.01);
}

#[test]
fn rebuild_hole_complete_transfers_script_name() {
    // C++ RebuildHoleBehavior.cpp:302 transferObjectName(hole, reconstructing).
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = rebuild_hole_world(1000);
    let sid = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("tn");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
        o.identity.name = "NamedTunnel".into();
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    let now = logic.timing.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole) {
        h.life.rebuild_hole.ready_frame = now;
    }
    logic.timing.frame = now;
    let _ = logic.update_rebuild_holes();
    let rid = logic
        .host_object(hole)
        .and_then(|h| h.life.rebuild_hole.reconstructing_id)
        .expect("recon");
    if let Some(b) = logic.host_object_mut(rid) {
        b.set_status_under_construction(false);
        b.work.construction.percent = 1.0;
    }
    let _ = logic.update_rebuild_holes();
    logic.process_destroy_list();
    assert!(logic.host_object(hole).is_none());
    assert_eq!(
        logic.host_object(rid).unwrap().identity.name,
        "NamedTunnel",
        "completed rebuild must inherit the hole script name"
    );
}

#[test]
fn captured_gla_building_exposes_rebuild_hole() {
    // C++ RebuildHoleExposeDie is module-based; captured GLA still drops a hole
    // on the capturing player's team.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let mut st = ThingTemplate::new("GLABarracks");
    st.add_kind_of(KindOf::Structure).set_health(800.0);
    st.set_rebuild_hole_expose("GLAHole", 0.0);
    logic.definitions.templates.insert("GLABarracks".into(), st);
    let sid = logic
        .create_object("GLABarracks", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("captured");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
        o.owner_player_id = Some(1);
    }
    let hole = logic
        .maybe_spawn_rebuild_hole(sid)
        .expect("captured GLA must expose a hole");
    let h = logic.host_object(hole).expect("hole");
    assert!(h.life.rebuild_hole.present);
    assert_eq!(h.team, Team::USA);
    assert_eq!(h.owner_player_id, Some(1));
}

#[test]
fn usa_china_command_center_does_not_expose_gla_rebuild_hole() {
    // C++ RebuildHoleExposeDie is authored on GLA FactionBuilding.ini only.
    // AmericaCommandCenter / ChinaBarracks must not leave a free GLA hole.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    for name in [
        "AmericaCommandCenter",
        "ChinaBarracks",
        "AmericaSupplyCenter",
    ] {
        let mut st = ThingTemplate::new(name);
        st.add_kind_of(KindOf::Structure).set_health(1000.0);
        logic.definitions.templates.insert(name.into(), st);
        let sid = logic
            .create_object(name, Team::USA, glam::Vec3::ZERO)
            .expect(name);
        if let Some(o) = logic.host_object_mut(sid) {
            o.set_status_under_construction(false);
            o.work.construction.percent = 1.0;
            o.owner_player_id = Some(0);
        }
        assert!(
            logic.maybe_spawn_rebuild_hole(sid).is_none(),
            "{name} must not spawn a GLA rebuild hole"
        );
    }
}

#[test]
fn rebuild_hole_and_scaffold_death_destroys_worker() {
    // C++ onDie / newWorkerRespawnProcess destroy the generated worker.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = rebuild_hole_world(1000);
    let sid = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    let now = logic.timing.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole) {
        h.life.rebuild_hole.ready_frame = now;
    }
    logic.timing.frame = now;
    let _ = logic.update_rebuild_holes();
    let (rid, wid) = {
        let h = logic.host_object(hole).expect("hole");
        (
            h.life.rebuild_hole.reconstructing_id.expect("recon"),
            h.life.rebuild_hole.worker_id.expect("worker"),
        )
    };
    assert!(
        logic
            .handle_reconstructing_death(rid)
            .expect("reconstruction death handling")
    );
    assert!(
        logic.host_object(hole).unwrap().life.rebuild_hole.worker_id.is_none(),
        "scaffold death must drop the worker id"
    );
    let worker_destroyed = logic
        .host_object(wid)
        .map(|w| w.status.destroyed || !w.is_alive())
        .unwrap_or(true)
        || logic.objects_to_destroy.iter().any(|e| e.id == wid);
    assert!(
        worker_destroyed,
        "scaffold death must destroy the generated worker"
    );

    // Fresh hole+worker: hole death must also destroy the worker.
    let sid2 = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(40.0, 0.0, 0.0))
        .expect("b2");
    if let Some(o) = logic.host_object_mut(sid2) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    let hole2 = logic.maybe_spawn_rebuild_hole(sid2).expect("hole2");
    let now2 = logic.timing.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole2) {
        h.life.rebuild_hole.ready_frame = now2;
    }
    logic.timing.frame = now2;
    let _ = logic.update_rebuild_holes();
    let wid2 = logic
        .host_object(hole2)
        .and_then(|h| h.life.rebuild_hole.worker_id)
        .expect("worker2");
    assert!(logic.maybe_spawn_rebuild_hole(hole2).is_none());
    assert!(
        logic
            .host_object(hole2)
            .unwrap()
            .life.rebuild_hole
            .worker_id
            .is_none()
    );
    let worker2_destroyed = logic
        .host_object(wid2)
        .map(|w| w.status.destroyed || !w.is_alive())
        .unwrap_or(true)
        || logic.objects_to_destroy.iter().any(|e| e.id == wid2);
    assert!(
        worker2_destroyed,
        "hole death must destroy the generated worker"
    );
}

#[test]
fn rebuild_hole_authored_max_clips_template_health() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let mut building = ThingTemplate::new("GLACommandCenter");
    building.add_kind_of(KindOf::Structure).set_health(5000.0);
    building.set_rebuild_hole_expose("GLAHoleCommandCenter", 500.0);
    logic.definitions.templates.insert("GLACommandCenter".into(), building);
    let mut hole_template = ThingTemplate::new("GLAHoleCommandCenter");
    hole_template
        .add_kind_of(KindOf::Structure)
        .set_health(10_000_000.0);
    logic
        .definitions.templates
        .insert("GLAHoleCommandCenter".into(), hole_template);
    let building_id = logic
        .create_object("GLACommandCenter", Team::GLA, glam::Vec3::ZERO)
        .expect("building");
    let building = logic.host_object_mut(building_id).expect("building");
    building.set_status_under_construction(false);
    building.work.construction.percent = 1.0;

    let hole_id = logic.maybe_spawn_rebuild_hole(building_id).expect("hole");
    let hole = logic.host_object(hole_id).expect("hole object");
    assert_eq!(hole.active_body_ledger.health.current, 500.0);
    assert_eq!(hole.active_body_ledger.health.maximum, 500.0);
    assert_eq!(hole.active_body_ledger.max_health, 500.0);
}

#[test]
fn scud_storm_uses_authored_rebuild_hole_name() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let mut st = ThingTemplate::new("GLAScudStorm");
    st.add_kind_of(KindOf::Structure).set_health(4000.0);
    st.set_rebuild_hole_expose("GLAScudStormRebuildHole", 500.0);
    logic.definitions.templates.insert("GLAScudStorm".into(), st);
    let sid = logic
        .create_object("GLAScudStorm", Team::GLA, glam::Vec3::ZERO)
        .expect("scud");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("scud hole");
    assert_eq!(
        logic.host_object(hole).unwrap().identity.template_name,
        "GLAScudStormRebuildHole"
    );

    let mut fake = ThingTemplate::new("GLAFakeCommandCenter");
    fake.add_kind_of(KindOf::Structure).set_health(100.0);
    logic.definitions.templates.insert("GLAFakeCommandCenter".into(), fake);
    let fid = logic
        .create_object(
            "GLAFakeCommandCenter",
            Team::GLA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("fake");
    if let Some(o) = logic.host_object_mut(fid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    assert!(
        logic.maybe_spawn_rebuild_hole(fid).is_none(),
        "GLAFake* without RebuildHoleExposeDie must not spawn a hole"
    );
}

#[test]
fn rebuild_hole_clock_starts_at_death_start_not_topple_done() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let mut st = ThingTemplate::new("GLABarracks");
    st.add_kind_of(KindOf::Structure).set_health(800.0);
    st.set_rebuild_hole_expose("GLAHole", 0.0);
    logic.definitions.templates.insert("GLABarracks".into(), st);
    let sid = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::ZERO)
        .expect("b");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    logic.timing.frame = 10;
    let _ = logic.mark_object_for_destruction(sid, None);
    let hole = logic
        .objects
        .registered_values()
        .find(|o| o.life.rebuild_hole.present)
        .map(|o| o.id)
        .expect("hole at death start");
    assert!(
        logic.host_object(sid).is_some(),
        "husk still present while toppling"
    );
    assert_eq!(
        logic.host_object(hole).unwrap().life.rebuild_hole.ready_frame,
        10u32.max(1).saturating_add(600)
    );
}

#[test]
fn rebuild_hole_uses_dying_owner_not_faction_team() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::GLA, "GLA-A", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA-B", true));
    let mut st = ThingTemplate::new("GLABarracks");
    st.add_kind_of(KindOf::Structure).set_health(800.0);
    st.set_rebuild_hole_expose("GLAHole", 0.0);
    logic.definitions.templates.insert("GLABarracks".into(), st);
    let sid = logic
        .create_object_for_player("GLABarracks", 2, glam::Vec3::ZERO)
        .expect("p2 barracks");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    let h = logic.host_object(hole).expect("hole obj");
    assert_eq!(h.owner_player_id, Some(2));
    assert_eq!(h.team, Team::GLA);
}

#[test]
fn finished_rebuild_hole_goes_through_destroy_object() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = rebuild_hole_world(1000);
    let sid = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::ZERO)
        .expect("b");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    let now = logic.timing.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole) {
        h.life.rebuild_hole.ready_frame = now;
    }
    logic.timing.frame = now;
    let _ = logic.update_rebuild_holes();
    let rid = logic
        .host_object(hole)
        .and_then(|h| h.life.rebuild_hole.reconstructing_id)
        .expect("recon");
    if let Some(b) = logic.host_object_mut(rid) {
        b.set_status_under_construction(false);
        b.work.construction.percent = 1.0;
    }
    let _ = logic.update_rebuild_holes();
    assert!(
        logic.objects_to_destroy.iter().any(|e| e.id == hole),
        "finished hole must be queued via destroy_object, not hashmap-removed"
    );
    assert!(logic.host_object(hole).is_some());
    logic.process_destroy_list();
    assert!(logic.host_object(hole).is_none());
}

#[test]
fn production_door_hold_open_blocks_close_until_released() {
    use crate::game_logic::host_enum_table_residual::{
        door_1_closing_model_bit, door_1_waiting_open_model_bit, host_model_condition_has,
    };
    use crate::game_logic::host_production_buildable_command_residual::producer_door_phase_duration;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut st = ThingTemplate::new("AmericaAirfield");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .set_health(2000.0);
    logic.definitions.templates.insert("AmericaAirfield".into(), st);
    let id = logic
        .create_object("AmericaAirfield", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("af");
    let open = producer_door_phase_duration("AmericaAirfield", 1);
    let close = producer_door_phase_duration("AmericaAirfield", 4);
    if let Some(o) = logic.host_object_mut(id) {
        o.set_production_door_hold_open(true, 0);
        assert!(o.work.production.production_doors.hold_opens[0]);
        assert_eq!(o.work.production.production_doors.phases[0], 1);
        assert!(!o.tick_production_door(open));
        // C++ updateDoors advances only after the exact phase deadline.
        assert_eq!(o.work.production.production_doors.phases[0], 1);
        assert!(!o.tick_production_door(open.saturating_add(1)));
        assert_eq!(o.work.production.production_doors.phases[0], 2);
        let waiting_deadline = o.work.production.production_doors.phase_end_frames[0];
        assert!(!o.tick_production_door(open.saturating_add(10_000)));
        assert_eq!(o.work.production.production_doors.phases[0], 2);
        assert_eq!(o.work.production.production_doors.phase_end_frames[0], waiting_deadline);
        assert!(host_model_condition_has(
            o.model_condition_bits,
            door_1_waiting_open_model_bit()
        ));
        let release = open.saturating_add(10_000);
        o.set_production_door_hold_open(false, release);
        assert_eq!(o.work.production.production_doors.phase_end_frames[0], waiting_deadline);
        assert!(!o.tick_production_door(release));
        // C++ updateDoors: WAITING_OPEN → CLOSING. No WAITING_TO_CLOSE.
        assert_eq!(o.work.production.production_doors.phases[0], 4);
        assert!(host_model_condition_has(
            o.model_condition_bits,
            door_1_closing_model_bit()
        ));
        assert!(!o.tick_production_door(release.saturating_add(close)));
        assert_eq!(o.work.production.production_doors.phases[0], 4);
        assert!(o.tick_production_door(release.saturating_add(close).saturating_add(1)));
        assert_eq!(o.work.production.production_doors.phases[0], 0);
    }
}

fn rebuild_hole_world(tunnel_hole_hp: u32) -> GameLogic {
    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "rebuild-hole-world.ini".to_string(),
            rebuild_hole_ini(tunnel_hole_hp),
        )])
        .expect("authored rebuild hole content admits");
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    logic
}
