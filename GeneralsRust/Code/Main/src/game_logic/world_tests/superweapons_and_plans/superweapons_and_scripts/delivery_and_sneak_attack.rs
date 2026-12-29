use super::*;

#[test]
fn anthrax_bomb_exits_plane_at_delivery_distance_not_over_click() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_anthrax_bomb_flight::ANTHRAX_DELIVERY_DISTANCE;
    let mut logic = GameLogic::new();
    logic.override_world_size(2000.0, 2000.0);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut cc = crate::game_logic::ThingTemplate::new("GLACommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLACommandCenter".into(), cc);
    let cc_id = logic
        .create_object("GLACommandCenter", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let target = Vec3::new(400.0, 0.0, 0.0);
    let jet = logic
        .spawn_anthrax_bomb_flight(cc_id, target)
        .expect("cargo");
    let mut bomb_pos = None;
    let mut plane_at_drop = None;
    for f in 0..400 {
        logic.timing.frame = f;
        let plane_before = logic.host_object(jet).map(|o| o.get_position());
        let _ = logic.update_anthrax_bomb_flights();
        if logic.special_ops.deliveries.anthrax_bomb.bombs_dropped >= 1 {
            plane_at_drop = plane_before;
            bomb_pos = logic
                .host_objects()
                .registered_values()
                .find(|o| o.effects.payload.anthrax_bomb_payload)
                .map(|o| o.get_position());
            break;
        }
    }
    let bomb = bomb_pos.expect("bomb must leave the plane");
    let plane = plane_at_drop.expect("plane pose at drop");
    let dx_click = bomb.x - target.x;
    let dz_click = bomb.z - target.z;
    let dist_click = (dx_click * dx_click + dz_click * dz_click).sqrt();
    assert!(
        dist_click > 50.0,
        "bomb must not teleport over the click, dist={dist_click} bomb={bomb:?}"
    );
    let dx_plane = bomb.x - plane.x;
    let dz_plane = bomb.z - plane.z;
    let dist_plane = (dx_plane * dx_plane + dz_plane * dz_plane).sqrt();
    assert!(
        dist_plane < 25.0,
        "bomb must exit at the plane pose, dist={dist_plane} bomb={bomb:?} plane={plane:?}"
    );
    let dx_tgt = plane.x - target.x;
    let dz_tgt = plane.z - target.z;
    let plane_to_tgt = (dx_tgt * dx_tgt + dz_tgt * dz_tgt).sqrt();
    assert!(
        plane_to_tgt <= ANTHRAX_DELIVERY_DISTANCE + 20.0,
        "plane must drop at DeliveryDistance 140, not 70, dist={plane_to_tgt}"
    );
    assert!(
        plane_to_tgt > 70.0,
        "must not wait until the old 70wu half-band, dist={plane_to_tgt}"
    );
}

#[test]
fn anthrax_gamma_science_drops_gamma_bomb_and_field() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_anthrax_bomb_flight::AnthraxBombPayloadTier;
    use crate::game_logic::host_upgrades::UPGRADE_CHEM_ANTHRAX_GAMMA;
    use crate::game_logic::special_power_strikes::ANTHRAX_TOXIN_OBJECT_NAME_GAMMA;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    if let Some(p) = logic.get_player_mut(2) {
        p.add_completed_upgrade(UPGRADE_CHEM_ANTHRAX_GAMMA);
    }
    let mut cc = crate::game_logic::ThingTemplate::new("GLACommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLACommandCenter".into(), cc);
    let cc_id = logic
        .create_object("GLACommandCenter", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let jet = logic
        .spawn_anthrax_bomb_flight(cc_id, Vec3::new(150.0, 0.0, 0.0))
        .expect("cargo");
    let Some(crate::game_logic::host_deliver_payload::CargoPayload::Anthrax(tier)) =
        logic.host_object(jet).unwrap().cargo_payload()
    else {
        panic!("anthrax tier");
    };
    assert_eq!(tier, AnthraxBombPayloadTier::Gamma);
    for f in 0..400 {
        logic.timing.frame = f;
        let _ = logic.update_anthrax_bomb_flights();
        if logic.special_ops.deliveries.anthrax_bomb.toxin_fields_spawned >= 1 {
            break;
        }
    }
    assert!(logic.special_ops.deliveries.anthrax_bomb.bombs_dropped >= 1);
    assert!(logic.special_ops.deliveries.anthrax_bomb.toxin_fields_spawned >= 1);
    let field = logic
        .special_ops.special_power_strikes
        .toxin_fields()
        .iter()
        .find(|f| f.object_template == ANTHRAX_TOXIN_OBJECT_NAME_GAMMA);
    assert!(
        field.is_some(),
        "gamma science must spawn PoisonFieldAnthraxGammaBomb / POISONED_GAMMA"
    );
}

#[test]
fn cluster_mines_bomb_exits_plane_not_over_click() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_mines::CLUSTER_MINES_DELIVERY_DISTANCE;
    let mut logic = GameLogic::new();
    logic.override_world_size(2000.0, 2000.0);
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("ChinaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("ChinaCommandCenter", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let target = Vec3::new(400.0, 0.0, 0.0);
    let jet = logic
        .spawn_cluster_mines_flight(cc_id, target)
        .expect("cargo");
    let mut bomb_pos = None;
    let mut plane_at_drop = None;
    for f in 0..400 {
        logic.timing.frame = f;
        let plane_before = logic.host_object(jet).map(|o| o.get_position());
        let _ = logic.update_cluster_mines_flights();
        if logic.special_ops.deliveries.cluster_mines.bombs_dropped >= 1 {
            plane_at_drop = plane_before;
            bomb_pos = logic
                .host_objects()
                .registered_values()
                .find(|o| o.effects.payload.cluster_mines_bomb)
                .map(|o| o.get_position());
            break;
        }
    }
    let bomb = bomb_pos.expect("cluster bomb must leave the plane");
    let plane = plane_at_drop.expect("plane pose at drop");
    let dx_click = bomb.x - target.x;
    let dz_click = bomb.z - target.z;
    let dist_click = (dx_click * dx_click + dz_click * dz_click).sqrt();
    assert!(
        dist_click > 50.0,
        "cluster bomb must not teleport over the click, dist={dist_click}"
    );
    let dx_plane = bomb.x - plane.x;
    let dz_plane = bomb.z - plane.z;
    let dist_plane = (dx_plane * dx_plane + dz_plane * dz_plane).sqrt();
    assert!(
        dist_plane < 25.0,
        "cluster bomb must exit at the plane, dist={dist_plane}"
    );
    let dx_tgt = plane.x - target.x;
    let dz_tgt = plane.z - target.z;
    let plane_to_tgt = (dx_tgt * dx_tgt + dz_tgt * dz_tgt).sqrt();
    assert!(plane_to_tgt <= CLUSTER_MINES_DELIVERY_DISTANCE + 20.0);
    assert!(
        plane_to_tgt > 70.0,
        "must drop at 140 not 70, dist={plane_to_tgt}"
    );
}

#[test]
fn sneak_attack_spawns_tunnel_start() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::KindOf;
    use generals_sim::sneak_attack::SNEAK_ATTACK_TUNNEL_START_TEMPLATE;
    let prepared_world = || {
        let mut logic = GameLogic::new();
        logic.install_test_sneak_attack();
        ensure_test_player_for_team(&mut logic, Team::GLA);
        logic.get_player_mut(2).unwrap().unlock_science("SCIENCE_SneakAttack");
        let mut cc = crate::game_logic::ThingTemplate::new("GLACommandCenter");
        cc.add_kind_of(KindOf::Structure).set_health(5000.0);
        logic.definitions.templates.insert("GLACommandCenter".into(), cc);
        let id = logic
            .create_object("GLACommandCenter", Team::GLA, Vec3::ZERO)
            .unwrap();
        (logic, id)
    };
    let (mut logic, cc_id) = prepared_world();
    let (mut peer, peer_cc_id) = prepared_world();
    assert_eq!(cc_id, peer_cc_id);
    assert_eq!(peer.special_ops.deployments.host_sneak_attacks.pending_count(), 0);
    let id = logic
        .queue_deployment(
            &SpecialPowerType::SneakAttack,
            cc_id,
            Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("sneak");
    assert!(logic.special_ops.deployments.host_sneak_attacks.tunnel_starts_spawned >= 1);
    let start_id = logic
        .special_ops.deployments.host_sneak_attacks
        .get(id)
        .and_then(|m| m.tunnel_start_object)
        .expect("start id");
    assert_eq!(
        logic.host_object(start_id).unwrap().identity.template_name,
        SNEAK_ATTACK_TUNNEL_START_TEMPLATE
    );
    assert!(logic.host_object(start_id).unwrap().effects.area_effect.sneak_tunnel_start);
    let peer_target = Vec3::new(0.0, 0.0, 175.0);
    let peer_mission = peer
        .queue_deployment(&SpecialPowerType::SneakAttack, peer_cc_id, peer_target)
        .expect("peer sneak");
    assert_eq!(id, peer_mission);
    assert_eq!(
        peer.special_ops.deployments.host_sneak_attacks.get(peer_mission).unwrap().tunnel_start_object,
        Some(start_id)
    );
    // Advance to tunnel spawn; Start is destroyed and tunnel appears.
    for f in 0..=160 {
        logic.timing.frame = f;
        let _ = logic.update_sneak_attacks();
        peer.timing.frame = f / 2;
        let _ = peer.update_sneak_attacks();
    }
    assert!(logic.special_ops.deployments.host_sneak_attacks.tunnel_spawn_count >= 1);
    assert!(
        logic
            .host_object(start_id)
            .map(|o| !o.is_alive())
            .unwrap_or(true),
        "TunnelStart should die when real tunnel spawns"
    );
    assert_eq!(peer.special_ops.deployments.host_sneak_attacks.pending_count(), 1);
    assert_eq!(peer.special_ops.deployments.host_sneak_attacks.tunnel_spawn_count(), 0);
    assert_eq!(peer.host_object(start_id).unwrap().get_position(), peer_target);
    peer.reset();
    assert_eq!(peer.special_ops.deployments.host_sneak_attacks.mission_count(), 0);
    assert_eq!(logic.special_ops.deployments.host_sneak_attacks.tunnel_spawn_count(), 1);

}

#[test]
fn sneak_attack_applies_placement_facing() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    logic.install_test_sneak_attack();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    if let Some(p) = logic.get_player_mut(2) {
        p.unlock_science("SCIENCE_SneakAttack");
    }
    let mut cc = crate::game_logic::ThingTemplate::new("GLACommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLACommandCenter".into(), cc);
    let cc_id = logic
        .create_object("GLACommandCenter", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let angle = 1.25_f32;
    let plan = logic.prepare_power_deployment(&SpecialPowerType::SneakAttack, cc_id).unwrap();
    let id = logic
        .queue_power_deployment(plan, Vec3::new(80.0, 0.0, 40.0), angle, &mut Default::default())
        .expect("sneak");
    let start_id = logic
        .special_ops.deployments.host_sneak_attacks
        .get(id)
        .and_then(|m| m.tunnel_start_object)
        .expect("start id");
    assert!(
        (logic.host_object(start_id).unwrap().get_orientation() - angle).abs() < 1.0e-5,
        "TunnelStart must keep PlaceEvent facing"
    );
    for f in 0..=160 {
        logic.timing.frame = f;
        let _ = logic.update_sneak_attacks();
    }
    let tunnel_id = logic
        .special_ops.deployments.host_sneak_attacks
        .get(id)
        .and_then(|m| m.spawned_tunnel_id)
        .expect("tunnel id");
    assert!(
        (logic.host_object(tunnel_id).unwrap().get_orientation() - angle).abs() < 1.0e-5,
        "spawned tunnel must keep PlaceEvent facing"
    );
}

#[test]
fn sneak_attack_multi_pulse_shockwaves() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::KindOf;
    use generals_sim::sneak_attack::sneak_attack_shockwave_pulses;
    let mut logic = GameLogic::new();
    logic.install_test_sneak_attack();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    ensure_test_player_for_team(&mut logic, Team::USA);
    if let Some(p) = logic.get_player_mut(2) {
        p.unlock_science("SCIENCE_SneakAttack");
    }
    let mut cc = crate::game_logic::ThingTemplate::new("GLACommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLACommandCenter".into(), cc);
    let mut foe_t = crate::game_logic::ThingTemplate::new("AmericaTankCrusader");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(400.0);
    logic.definitions.templates.insert("AmericaTankCrusader".into(), foe_t);
    let cc_id = logic
        .create_object("GLACommandCenter", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let foe = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().active_body_ledger.health.current;
    let id = logic
        .queue_deployment(
            &SpecialPowerType::SneakAttack,
            cc_id,
            Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("sneak");
    assert!(id >= 1);
    assert_eq!(logic.special_ops.deployments.host_sneak_attacks.pending_shockwaves.len(), 3);
    assert_eq!(sneak_attack_shockwave_pulses().len(), 3);
    // Advance through all pulse frames (1, 30, 75) and tunnel spawn (150).
    for f in 0..=160 {
        logic.timing.frame = f;
        let _ = logic.update_sneak_attacks();
    }
    assert!(
        logic.special_ops.deployments.host_sneak_attacks.multi_pulse_applies >= 3,
        "expected 3 multi-pulse applies, got {}",
        logic.special_ops.deployments.host_sneak_attacks.multi_pulse_applies
    );
    assert!(logic.special_ops.deployments.host_sneak_attacks.tunnel_spawn_count >= 1);
    let hp1 = logic
        .host_object(foe)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        hp1 < hp0
            || logic
                .host_object(foe)
                .map(|o| !o.is_alive())
                .unwrap_or(true),
        "multi-pulse shockwaves should damage nearby units"
    );
}

#[test]
fn sneak_attack_spawns_tunnel_and_shockwave() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use generals_sim::sneak_attack::{
        HostSneakAttackKind, HostSneakAttackPhase, GLA_SNEAK_TUNNEL_TEMPLATE,
        SNEAK_ATTACK_SHOCKWAVE_DAMAGE, SNEAK_ATTACK_SPAWN_DELAY_FRAMES,
    };

    let mut game_logic = GameLogic::new();
    game_logic.install_test_sneak_attack();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    if let Some(p) = game_logic.get_player_mut(2) {
        p.unlock_science("SCIENCE_SneakAttack");
    }
    // C++ SpecialPower.cpp:308 canUseSpecialPower requires an authored
    // SpecialPowerModule; author the retail module on the caster template.
    author_superweapon_special_power_module(
        &mut game_logic,
        "TestTank",
        SpecialPowerType::SneakAttack,
        "SpecialPowerSneakAttack",
        300,
    );

    let caster_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        caster.abilities.powers.special_power_cooldown = 10.0;
        // C++ SpecialPowerModule::setReadyFrame(0) — the authored ReloadTime
        // arms the timer at creation; make this caster instantly ready.
        caster.set_special_power_ready_seconds(&SpecialPowerType::SneakAttack, 0.0);
    }

    let target = Vec3::new(200.0, 0.0, 100.0);
    // Enemy near spawn for shockwave.
    let enemy_id = game_logic
        .create_object(
            "TestInfantry",
            Team::USA,
            Vec3::new(target.x + 10.0, 0.0, target.z),
        )
        .expect("enemy near tunnel");
    let far_enemy_id = game_logic
        .create_object(
            "TestInfantry",
            Team::USA,
            Vec3::new(target.x + 200.0, 0.0, target.z),
        )
        .expect("far enemy");

    let enemy_hp_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    let far_hp_before = game_logic.host_object(far_enemy_id).unwrap().active_body_ledger.health.current;
    let objects_before = game_logic.host_objects().registered_len();

    assert_eq!(game_logic.host_sneak_attacks().activation_count(), 0);
    assert_eq!(game_logic.host_sneak_attacks().tunnel_spawn_count(), 0);

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::SneakAttack,
            target: PowerTarget::Location(target),
        },
        player_id: 2, // Team::GLA residual ownership
        command_id: 82,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(
        game_logic.host_sneak_attacks().activation_count(),
        1,
        "SneakAttack residual must record activation"
    );
    assert_eq!(game_logic.host_sneak_attacks().pending_count(), 1);
    assert_eq!(game_logic.host_sneak_attacks().tunnel_spawn_count(), 0);
    let caster = game_logic.host_object(caster_id).expect("caster after cmd");
    assert!(!caster.abilities.powers.special_power_ready);
    assert!(caster.abilities.powers.special_power_cooldown_remaining > 0.0);
    assert_eq!(caster.ai_state(), AIState::SpecialAbility);
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SneakAttackActivated"),
        "activation must queue SneakAttackActivated audio"
    );
    // TunnelStart residual may spawn immediately; real tunnel must not yet exist.
    let real_tunnels = |gl: &GameLogic| {
        gl.host_objects()
            .registered_values()
            .filter(|o| {
                o.is_alive()
                    && o.is_kind_of(crate::game_logic::KindOf::Structure)
                    && o.identity.template_name == GLA_SNEAK_TUNNEL_TEMPLATE
            })
            .count()
    };
    assert_eq!(
        real_tunnels(&game_logic),
        0,
        "no real tunnel before Lifetime delay residual (objects={})",
        game_logic.host_objects().registered_len()
    );
    assert!(
        game_logic.special_ops.deployments.host_sneak_attacks.tunnel_starts_spawned >= 1,
        "TunnelStart residual should spawn on queue"
    );
    assert_eq!(
        game_logic.special_power_strikes().strike_count(),
        0,
        "SneakAttack must not enqueue superweapon residual strikes"
    );

    game_logic.timing.frame = SNEAK_ATTACK_SPAWN_DELAY_FRAMES - 1;
    let _ = game_logic.update_sneak_attacks();
    assert_eq!(
        real_tunnels(&game_logic),
        0,
        "still no real tunnel one frame before spawn"
    );

    game_logic.timing.frame = SNEAK_ATTACK_SPAWN_DELAY_FRAMES;
    let _ = game_logic.update_sneak_attacks();

    assert_eq!(real_tunnels(&game_logic), 1, "death and the mission must not both spawn a tunnel");
    assert_eq!(
        game_logic.host_sneak_attacks().tunnel_spawn_count(),
        1,
        "SneakAttack residual must spawn the tunnel"
    );
    assert_eq!(game_logic.host_sneak_attacks().activation_count(), 1);
    assert!(
        game_logic.host_sneak_attacks().shockwave_hit_count() >= 1,
        "SneakAttack residual shockwave must hit nearby units"
    );

    let completed = game_logic
        .host_sneak_attacks()
        .completed_of_kind(HostSneakAttackKind::GLASneakAttack);
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].phase, HostSneakAttackPhase::Completed);
    let tunnel_id = completed[0]
        .spawned_tunnel_id
        .expect("tunnel must be spawned");
    assert!(
        completed[0].shockwave_hits >= 1,
        "shockwave residual must hit nearby enemy"
    );

    let tunnel = game_logic.host_object(tunnel_id).expect("tunnel object");
    assert_eq!(tunnel.team, Team::GLA);
    assert!(
        tunnel.is_kind_of(KindOf::Structure),
        "spawned tunnel must be a structure residual"
    );
    assert_eq!(
        tunnel.thing().template.name,
        GLA_SNEAK_TUNNEL_TEMPLATE,
        "must spawn the tunnel selected when the power was queued"
    );
    let tpos = tunnel.get_position();
    assert!(
        (tpos.x - target.x).abs() < 0.5 && (tpos.z - target.z).abs() < 0.5,
        "tunnel must spawn at target location"
    );

    let enemy_hp_after = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    let far_hp_after = game_logic.host_object(far_enemy_id).unwrap().active_body_ledger.health.current;
    assert!(
        (enemy_hp_before - enemy_hp_after - SNEAK_ATTACK_SHOCKWAVE_DAMAGE).abs() < 0.01
            || enemy_hp_after < enemy_hp_before,
        "nearby enemy must take residual shockwave damage (before={enemy_hp_before}, after={enemy_hp_after})"
    );
    assert_eq!(
        far_hp_before, far_hp_after,
        "out-of-radius enemy must not take shockwave residual"
    );

    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SneakAttackTunnelSpawn"),
        "spawn must queue SneakAttackTunnelSpawn audio"
    );
    assert_eq!(
        real_tunnels(&game_logic),
        1,
        "exactly one real tunnel structure after Lifetime residual"
    );
    let _ = objects_before;
}

#[test]
fn sneak_shockwave_damages_under_construction_structures() {
    // C++ Object::attemptDamage (Object.cpp:1794-1798) has no under-
    // construction gate — radius damage hits structures still being built
    // (only kill XP is skipped for them). The Rust shockwave filter wrongly
    // exempted them, so a half-built structure survived the ambush shockwave.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::KindOf;

    let mut logic = GameLogic::new();
    logic.install_test_sneak_attack();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    logic.get_player_mut(2).unwrap().unlock_science("SCIENCE_SneakAttack");
    let mut cc = crate::game_logic::ThingTemplate::new("GLACommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLACommandCenter".into(), cc);
    let cc_id = logic
        .create_object("GLACommandCenter", Team::GLA, Vec3::new(-300.0, 0.0, -300.0))
        .unwrap();

    let mut victim_tpl = crate::game_logic::ThingTemplate::new("SneakVictimStructure");
    victim_tpl.add_kind_of(KindOf::Structure).set_health(500.0);
    logic
        .definitions.templates
        .insert("SneakVictimStructure".into(), victim_tpl);

    let target = Vec3::new(100.0, 0.0, 0.0);
    let building = logic
        .create_object("SneakVictimStructure", Team::GLA, Vec3::new(105.0, 0.0, 0.0))
        .unwrap();
    let finished = logic
        .create_object("SneakVictimStructure", Team::GLA, Vec3::new(95.0, 0.0, 0.0))
        .unwrap();
    {
        let obj = logic.objects.get_mut(&building).unwrap();
        obj.work.construction.percent = 0.5;
        obj.status.under_construction = true;
    }
    let hp_building0 = logic.host_object(building).unwrap().active_body_ledger.health.current;
    let hp_finished0 = logic.host_object(finished).unwrap().active_body_ledger.health.current;

    logic
        .queue_deployment(&SpecialPowerType::SneakAttack, cc_id, target)
        .expect("sneak");
    for f in 0..=160 {
        logic.timing.frame = f;
        let _ = logic.update_sneak_attacks();
    }

    let hp_building = logic.host_object(building).map(|o| o.active_body_ledger.health.current);
    let hp_finished = logic.host_object(finished).map(|o| o.active_body_ledger.health.current);
    assert!(
        hp_finished.is_some_and(|hp| hp < hp_finished0),
        "completed structure in radius must take shockwave damage: {hp_finished:?} vs {hp_finished0}"
    );
    assert!(
        hp_building.is_none() || hp_building.is_some_and(|hp| hp < hp_building0),
        "under-construction structure must take shockwave damage like C++: {hp_building:?} vs {hp_building0}"
    );
    assert_eq!(
        hp_building, hp_finished,
        "construction state must not change shockwave damage (C++ attemptDamage has no gate)"
    );
}
