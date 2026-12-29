//! Host GameLogic tests — named weapon skip residuals.
#![allow(unused_imports, non_snake_case, unused_variables)]
use super::*;

/// Spawn `template` as Infantry authoring HumveeGun PRIMARY and let it fire at
/// a TestTank for a few frames (object_hit residual gate fixtures).
fn fire_named_template_with_humvee_gun(template: &str, team: Team) -> GameLogic {
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    let mut tpl = crate::game_logic::ThingTemplate::new(template);
    tpl.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1000.0)
        .set_primary_weapon_name("HumveeGun");
    game_logic.definitions.templates.insert(template.to_string(), tpl);
    let id = game_logic
        .create_object(template, team, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker");
    let enemy = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .expect("enemy");
    {
        let (t, attack_events) = game_logic.host_object_and_attack_events_mut(id).unwrap();
        t.attack_target(
            enemy,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        if let Some(w) = t.armament.weapon.as_mut() {
            w.last_fire_time = -20.0;
            w.reload_time = 0.1;
        }
    }
    for f in 50..60 {
        game_logic.set_current_frame(f);
        let _ = game_logic.update_combat(&[id, enemy], LOGIC_FRAME_TIMESTEP);
    }
    game_logic
}

/// Helix-named template authoring a non-minigun PRIMARY
/// must not route through the Helix minigun residual on object hit.
#[test]
fn helix_named_non_minigun_weapon_skips_helix_object_hit() {
    let gl = fire_named_template_with_humvee_gun("ChinaVehicleHelix", Team::USA);
    assert_eq!(
        gl.helix_minigun_fires(),
        0,
        "Helix residual chosen by template-name peel"
    );
}

/// Troop Crawler-named transport authoring a non-assault PRIMARY
/// must not route through the TroopCrawlerAssault DEPLOY residual on object hit.
#[test]
fn troop_crawler_named_non_assault_weapon_skips_assault_deploy_object_hit() {
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    let mut tpl = crate::game_logic::ThingTemplate::new("ChinaVehicleTroopCrawler");
    tpl.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1000.0)
        .set_primary_weapon_name("HumveeGun");
    game_logic
        .definitions.templates
        .insert("ChinaVehicleTroopCrawler".to_string(), tpl);
    let id = game_logic
        .create_object(
            "ChinaVehicleTroopCrawler",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("crawler");
    let enemy = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .expect("enemy");
    {
        let (c, attack_events) = game_logic.host_object_and_attack_events_mut(id).unwrap();
        c.transit.passengers.is_troop_crawler_transport = true;
        c.attack_target(
            enemy,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        if let Some(w) = c.armament.weapon.as_mut() {
            w.last_fire_time = -20.0;
            w.reload_time = 0.1;
        }
    }
    for f in 50..60 {
        game_logic.set_current_frame(f);
        let _ = game_logic.update_combat(&[id, enemy], LOGIC_FRAME_TIMESTEP);
    }
    assert_eq!(
        game_logic.troop_crawler_assault_deploys(),
        0,
        "Troop Crawler DEPLOY residual chosen by template-name peel"
    );
}
