//! Behavior tests extracted from the original hero/weapons/airfields suite.
use super::*;

// Both LOS fixtures require a real current ground locomotor: CPP
// AIUpdate.cpp:2353–2356 returns false when there is no current locomotor.
// The fixture authors it into the receiving world's own catalog.
fn authored_ground_los_locomotor(logic: &mut GameLogic) -> &'static str {
    const NAME: &str = "LosGroundFixtureLocomotor";
    assert_eq!(
        crate::fixture_content::author_locomotors(
            logic,
            r#"
Locomotor LosGroundFixtureLocomotor
  Surfaces = GROUND
  Speed = 20
  SpeedDamaged = 20
  TurnRate = 180
  Acceleration = 100
  AccelerationDamaged = 100
  Braking = 100
  Appearance = TWO_LEGS
End
"#,
        ),
        1,
    );
    NAME
}

fn authored_los_attacker(name: &str, health: f32, locomotor: &str) -> (ThingTemplate, String) {
    let mut parser = crate::assets::IniParser::new();
    let ini = format!(
        "Object {name}\n  KindOf = INFANTRY ATTACK_NEEDS_LINE_OF_SIGHT\n  Body = ActiveBody ModuleTag_Body\n    MaxHealth = {health}\n    InitialHealth = {health}\n  End\n  Behavior = AIUpdateInterface ModuleTag_AI\n  End\n  Locomotor = SET_NORMAL {locomotor}\nEnd\n"
    );
    assert_eq!(
        parser
            .parse_ini_content(&ini, "los_ground_fixture.ini")
            .unwrap(),
        1
    );
    let definition = parser.get_definition(name).expect("authored LOS attacker");
    assert!(
        definition
            .behavior_modules
            .iter()
            .any(|m| m.class_name == "AIUpdateInterface")
    );
    let template = GameLogic::build_template_from_object_definition(name, definition, None);
    assert!(template.is_kind_of(KindOf::Infantry));
    (template, ini)
}

fn admit_los_fixture_content(logic: &mut GameLogic, prefix: &str, health: f32, locomotor: &str) {
    let (_, attacker) = authored_los_attacker(&format!("{prefix}Atk"), health, locomotor);
    let companions = format!(
        "Object {prefix}Tgt\nKindOf = INFANTRY\nBody = ActiveBody TargetBody\nMaxHealth = {health}\nInitialHealth = {health}\nEnd\nEnd\nObject {prefix}Wall\nKindOf = STRUCTURE\nBody = ActiveBody WallBody\nMaxHealth = {health}\nInitialHealth = {health}\nEnd\nEnd\n"
    );
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([
                ("los-attacker.ini".into(), attacker),
                ("los-companions.ini".into(), companions),
            ])
            .unwrap(),
        )
        .unwrap();
}

#[test]
fn host_attack_los_gates_fire_through_building() {
    crate::game_logic::game_logic::world_tick::heli_motion_tests::isolated_at(
        module_path!(),
        "host_attack_los_gates_fire_through_building",
        || {
            use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
            let mut logic = GameLogic::new();
            let locomotor = authored_ground_los_locomotor(&mut logic);
            admit_los_fixture_content(&mut logic, "Los", 200., locomotor);
            for (name, kinds) in [
                (
                    "LosAtk",
                    vec![
                        KindOf::Infantry,
                        KindOf::Attackable,
                        KindOf::AttackNeedsLineOfSight,
                    ],
                ),
                ("LosTgt", vec![KindOf::Infantry, KindOf::Attackable]),
                ("LosWall", vec![KindOf::Structure]),
            ] {
                if !logic.definitions.templates.contains_key(name) {
                    let mut tmpl = if name == "LosAtk" {
                        authored_los_attacker(name, 200.0, locomotor).0
                    } else {
                        ThingTemplate::new(name)
                    };
                    tmpl.set_health(200.0);
                    if name == "LosAtk" {
                        tmpl.set_locomotor_name(locomotor);
                        tmpl.set_locomotor_set_names(&[locomotor.to_string()]);
                    }
                    for k in kinds {
                        tmpl.add_kind_of(k);
                    }
                    logic.definitions.templates.insert(name.into(), tmpl);
                }
            }
            let atk = logic
                .create_object("LosAtk", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
                .expect("atk");
            let wall = logic
                .create_object("LosWall", Team::Neutral, glam::Vec3::new(40.0, 0.0, 0.0))
                .expect("wall");
            let tgt = logic
                .create_object("LosTgt", Team::GLA, glam::Vec3::new(80.0, 0.0, 0.0))
                .expect("tgt");
            // Block every cell on the Bresenham line between attacker and target.
            let from = glam::Vec3::new(0.0, 0.0, 0.0);
            let to = glam::Vec3::new(80.0, 0.0, 0.0);
            let start = logic.pathfinding_system.grid.world_to_grid(from);
            let goal = logic.pathfinding_system.grid.world_to_grid(to);
            let mut x0 = start.x;
            let mut y0 = start.y;
            let x1 = goal.x;
            let y1 = goal.y;
            let dx = (x1 - x0).abs();
            let sx = if x0 < x1 { 1 } else { -1 };
            let dy = -(y1 - y0).abs();
            let sy = if y0 < y1 { 1 } else { -1 };
            let mut err = dx + dy;
            // Skip start; block intermediate cells only.
            loop {
                let e2 = 2 * err;
                if e2 >= dy {
                    if x0 == x1 {
                        break;
                    }
                    err += dy;
                    x0 += sx;
                }
                if e2 <= dx {
                    if y0 == y1 {
                        break;
                    }
                    err += dx;
                    y0 += sy;
                }
                if x0 == x1 && y0 == y1 {
                    break;
                }
                logic.set_pathfinding_static_block(x0, y0, true);
            }
            assert!(
                ({
                    let ground_owner = logic.services.world_services.terrain();
                    let ground_loan = crate::read_or_recover(ground_owner);
                    let ground_source =
                        crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                            ground_loan.geometry(),
                            logic.scenario.map_load.map_loaded,
                            logic.battle.terrain.as_ref(),
                            &logic.pathfinding_system.grid,
                        );
                    logic
                        .pathfinding_system
                        .is_attack_view_blocked(from, to, &ground_source)
                }),
                "static wall must block attack view start={start:?} goal={goal:?}"
            );
            if let Some(o) = logic.objects.get_mut(&atk) {
                crate::fixture_content::arm_with_stats(
                    o,
                    crate::game_logic::Weapon {
                        damage: 25.0,
                        range: 200.0,
                        reload_time: 0.0,
                        ..Default::default()
                    },
                );
                o.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
                o.targeting.target = Some(tgt);
                o.set_ai_state(
                    AIState::Attacking,
                    logic.timing.frame,
                    &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                );
                o.set_status_attacking(true);
            }
            let attacker = logic
                .host_object(atk)
                .expect("actual admitted LOS attacker");
            assert_eq!(attacker.motion.locomotor.cur_locomotor_name.as_deref(), Some(locomotor));
            assert!(
                crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(attacker),
                "the actual AI ground predicate must reach the LOS check"
            );
            assert!(
                !logic
                    .host_object(tgt)
                    .unwrap()
                    .is_significantly_above_terrain()
            );
            assert!(
                logic.out_of_weapon_range_object(atk, tgt),
                "the current weapon attack-state predicate must reject the blocked line"
            );
            let hp_before = logic
                .objects
                .get(&tgt)
                .map(|o| o.active_body_ledger.health.current)
                .unwrap_or(0.0);
            let _ = logic.update_combat(&[atk, tgt, wall], 1.0 / 30.0);
            let hp_after = logic
                .objects
                .get(&tgt)
                .map(|o| o.active_body_ledger.health.current)
                .unwrap_or(0.0);
            assert!(
                (hp_after - hp_before).abs() < 0.01,
                "LOS-blocked attacker must not damage target through static obstacle (hp {hp_before} -> {hp_after})"
            );
            let _ = wall;
        },
    );
}

#[test]
fn host_attack_los_allows_fire_in_open() {
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    // CPP AIUpdate.cpp:2353-2356: no current locomotor means no LOS answer.
    let locomotor = authored_ground_los_locomotor(&mut logic);
    for (name, kinds) in [
        (
            "LosAtk2",
            vec![
                KindOf::Infantry,
                KindOf::Attackable,
                KindOf::AttackNeedsLineOfSight,
            ],
        ),
        ("LosTgt2", vec![KindOf::Infantry, KindOf::Attackable]),
    ] {
        if !logic.definitions.templates.contains_key(name) {
            let mut tmpl = ThingTemplate::new(name);
            tmpl.set_health(200.0);
            if name == "LosAtk2" {
                tmpl.set_locomotor_name(locomotor);
                tmpl.set_locomotor_set_names(&[locomotor.to_string()]);
            }
            for k in kinds {
                tmpl.add_kind_of(k);
            }
            logic.definitions.templates.insert(name.into(), tmpl);
        }
    }
    let atk = logic
        .create_object("LosAtk2", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("atk");
    let tgt = logic
        .create_object("LosTgt2", Team::GLA, glam::Vec3::new(30.0, 0.0, 0.0))
        .expect("tgt");
    if let Some(o) = logic.objects.get_mut(&atk) {
        crate::fixture_content::arm_with_stats(
            o,
            crate::game_logic::Weapon {
                damage: 25.0,
                range: 200.0,
                reload_time: 0.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
        o.targeting.target = Some(tgt);
        o.set_ai_state(
            AIState::Attacking,
            logic.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
    }
    let hp_before = logic
        .objects
        .get(&tgt)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    // Authored WeaponSpeed schedules delayed damage: run combat frames and
    // drain the projectileless queue until it lands (C++ WeaponStore::update).
    for _ in 0..60 {
        logic.timing.frame += 1;
        let _ = logic.update_combat(&[atk, tgt], 1.0 / 30.0);
        logic.apply_owned_projectileless_delayed_damage().unwrap();
        let _ = logic.update_owned_projectile_impacts(1.0 / 30.0).unwrap();
        if logic
            .objects
            .get(&tgt)
            .map(|o| o.active_body_ledger.health.current)
            .unwrap_or(0.0)
            < hp_before - 1.0
        {
            break;
        }
    }
    let hp_after = logic
        .objects
        .get(&tgt)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        hp_after < hp_before - 1.0,
        "open-field LOS must still allow fire (hp {hp_before} -> {hp_after})"
    );
}

#[test]
fn generic_object_fire_uses_weapon_ini_damage_type() {
    // C++ Weapon.cpp:1378-1380 dealDamage copies WeaponTemplate::m_damageType
    // onto DamageInfo; Armor.cpp:43-50 ArmorTemplate::adjustDamage then
    // bypasses only DAMAGE_UNRESISTABLE. Pre-fix live update_combat fallback
    // called take_damage_from → Unresistable and ignored Weapon.ini.
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    let mut weapons = std::collections::HashMap::new();
    crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
        &mut weapons,
        "Weapon HqSzqaRifle\n PrimaryDamage = 100\n AttackRange = 300\n DamageType = SNIPER\nEnd\n",
        crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
    );
    let mut logic = GameLogic::new();
    logic.admit_weapon_content_snapshot(weapons.into_iter().collect(), &[])
        .expect("admit sniper weapon");
    let mut atk_tpl = ThingTemplate::new("HqSzqaRifleman");
    atk_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0)
        .set_primary_weapon_name("HqSzqaRifle");
    logic.definitions.templates.insert("HqSzqaRifleman".into(), atk_tpl);

    let mut tank_tpl = ThingTemplate::new("HqSzqaTank");
    tank_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(400.0);
    logic.definitions.templates.insert("HqSzqaTank".into(), tank_tpl);

    let atk = logic
        .create_object("HqSzqaRifleman", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("atk");
    assert_eq!(
        logic.host_object(atk).unwrap().selected_native_weapon_rule(0).unwrap().damage_type,
        generals_sim::damage::DamageType::Sniper,
    );
    let tgt = logic
        .create_object("HqSzqaTank", Team::GLA, glam::Vec3::new(30.0, 0.0, 0.0))
        .expect("tgt");
    if let Some(o) = logic.objects.get_mut(&atk) {
        o.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
        o.targeting.target = Some(tgt);
        o.set_ai_state(
            AIState::Attacking,
            logic.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
    }
    let hp_before = logic
        .objects
        .get(&tgt)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let _ = logic.update_combat(&[atk, tgt], 1.0 / 30.0);
    let hp_after = logic
        .objects
        .get(&tgt)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    // TankArmor SNIPER residual is 0% (Armor.ini). Unresistable would deal 100.
    assert!(
        (hp_after - hp_before).abs() < 0.01,
        "generic object-vs-object fire must use Weapon.ini SNIPER so TankArmor absorbs it (hp {hp_before} -> {hp_after})"
    );
}

#[test]
fn find_attack_path_picks_los_cell_not_target_footprint() {
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    for (name, kinds) in [
        (
            "FapAtk",
            vec![
                KindOf::Infantry,
                KindOf::Attackable,
                KindOf::AttackNeedsLineOfSight,
            ],
        ),
        ("FapTgt", vec![KindOf::Infantry, KindOf::Attackable]),
    ] {
        if !logic.definitions.templates.contains_key(name) {
            let mut tmpl = ThingTemplate::new(name);
            tmpl.set_health(200.0);
            for k in kinds {
                tmpl.add_kind_of(k);
            }
            logic.definitions.templates.insert(name.into(), tmpl);
        }
    }
    let atk = logic
        .create_object("FapAtk", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("atk");
    let tgt = logic
        .create_object("FapTgt", Team::GLA, glam::Vec3::new(80.0, 0.0, 0.0))
        .expect("tgt");
    // Wall between but leave a northern corridor open for flanking LOS.
    let from = glam::Vec3::new(0.0, 0.0, 0.0);
    let to = glam::Vec3::new(80.0, 0.0, 0.0);
    let start = logic.pathfinding_system.grid.world_to_grid(from);
    let goal = logic.pathfinding_system.grid.world_to_grid(to);
    let mut x0 = start.x;
    let mut y0 = start.y;
    let x1 = goal.x;
    let y1 = goal.y;
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        let e2 = 2 * err;
        if e2 >= dy {
            if x0 == x1 {
                break;
            }
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            if y0 == y1 {
                break;
            }
            err += dx;
            y0 += sy;
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        // Block center line only (y==start.y); leave y+2 open for flank.
        logic.set_pathfinding_static_block(x0, y0, true);
    }
    if let Some(o) = logic.objects.get_mut(&atk) {
        crate::fixture_content::arm_with_stats(
            o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 0.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
        o.targeting.target = Some(tgt);
        o.set_ai_state(
            AIState::Attacking,
            logic.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(
        logic.assign_unit_attack_path(atk, Some(tgt), to),
        "must find an attack path"
    );
    let unit = logic.objects.get(&atk).expect("atk after");
    let dest = unit
        .movement
        .path
        .last()
        .copied()
        .or(unit.movement.target_position)
        .expect("dest");
    // Final cell should not be the victim cell (findAttackPath goal is firing cell).
    let dest_cell = logic.pathfinding_system.grid.world_to_grid(dest);
    let victim_cell = logic.pathfinding_system.grid.world_to_grid(to);
    assert_ne!(
        dest_cell, victim_cell,
        "attack path should end on a firing cell, not victim footprint"
    );
    assert!(
        !({
            let ground_owner = logic.services.world_services.terrain();
            let ground_loan = crate::read_or_recover(ground_owner);
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                logic.scenario.map_load.map_loaded,
                logic.battle.terrain.as_ref(),
                &logic.pathfinding_system.grid,
            );
            logic
                .pathfinding_system
                .is_attack_view_blocked(dest, to, &ground_source)
        }),
        "firing cell must have clear LOS to victim"
    );
}

#[test]
fn structure_footprint_blocks_attack_los() {
    crate::game_logic::game_logic::world_tick::heli_motion_tests::isolated_at(
        module_path!(),
        "structure_footprint_blocks_attack_los",
        || {
            use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
            let mut logic = GameLogic::new();
            let locomotor = authored_ground_los_locomotor(&mut logic);
            admit_los_fixture_content(&mut logic, "Sf", 500., locomotor);
            for (name, kinds) in [
                (
                    "SfAtk",
                    vec![
                        KindOf::Infantry,
                        KindOf::Attackable,
                        KindOf::AttackNeedsLineOfSight,
                    ],
                ),
                ("SfTgt", vec![KindOf::Infantry, KindOf::Attackable]),
                ("SfWall", vec![KindOf::Structure]),
            ] {
                if !logic.definitions.templates.contains_key(name) {
                    let mut tmpl = if name == "SfAtk" {
                        authored_los_attacker(name, 500.0, locomotor).0
                    } else {
                        ThingTemplate::new(name)
                    };
                    tmpl.set_health(500.0);
                    if name == "SfAtk" {
                        tmpl.set_locomotor_name(locomotor);
                        tmpl.set_locomotor_set_names(&[locomotor.to_string()]);
                    }
                    for k in kinds {
                        tmpl.add_kind_of(k);
                    }
                    logic.definitions.templates.insert(name.into(), tmpl);
                }
            }
            let atk = logic
                .create_object("SfAtk", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
                .expect("atk");
            let wall = logic
                .create_object("SfWall", Team::Neutral, glam::Vec3::new(40.0, 0.0, 0.0))
                .expect("wall");
            if let Some(o) = logic.objects.get_mut(&wall) {
                o.display.selection_radius = 18.0;
            }
            // Re-block with larger footprint after radius bump.
            logic.sync_structure_path_blocks();
            let tgt = logic
                .create_object("SfTgt", Team::GLA, glam::Vec3::new(80.0, 0.0, 0.0))
                .expect("tgt");
            // Structure create must have static-blocked its footprint.
            assert!(
                logic.attack_view_blocked(atk, Some(tgt), glam::Vec3::new(80.0, 0.0, 0.0)),
                "structure between attacker and target must block attack LOS"
            );
            if let Some(o) = logic.objects.get_mut(&atk) {
                crate::fixture_content::arm_with_stats(
                    o,
                    crate::game_logic::Weapon {
                        damage: 25.0,
                        range: 200.0,
                        reload_time: 0.0,
                        ..Default::default()
                    },
                );
                o.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
                o.targeting.target = Some(tgt);
                o.set_ai_state(
                    AIState::Attacking,
                    logic.timing.frame,
                    &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                );
                o.set_status_attacking(true);
            }
            let attacker = logic
                .host_object(atk)
                .expect("actual admitted LOS attacker");
            assert_eq!(attacker.motion.locomotor.cur_locomotor_name.as_deref(), Some(locomotor));
            assert!(
                crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(attacker),
                "the actual AI ground predicate must reach the LOS check"
            );
            assert!(
                !logic
                    .host_object(tgt)
                    .unwrap()
                    .is_significantly_above_terrain()
            );
            assert!(
                logic.out_of_weapon_range_object(atk, tgt),
                "the current weapon attack-state predicate must reject the blocked line"
            );
            let hp_before = logic
                .objects
                .get(&tgt)
                .map(|o| o.active_body_ledger.health.current)
                .unwrap_or(0.0);
            let _ = logic.update_combat(&[atk, tgt, wall], 1.0 / 30.0);
            let hp_after = logic
                .objects
                .get(&tgt)
                .map(|o| o.active_body_ledger.health.current)
                .unwrap_or(0.0);
            assert!(
                (hp_after - hp_before).abs() < 0.01,
                "must not fire through live structure footprint (hp {hp_before}->{hp_after})"
            );
        },
    );
}

#[test]
fn terrain_los_blocks_ridge_between_units() {
    let mut logic = GameLogic::new();
    // Install coarse height cache: flat 0 with a tall ridge at mid X cells.
    let w = logic.pathfinding_system.grid.width().max(8) as u32;
    let h = logic.pathfinding_system.grid.height().max(8) as u32;
    let mut heights = vec![0.0f32; (w * h) as usize];
    let mid = w / 2;
    for y in 0..h {
        for x in mid.saturating_sub(1)..=(mid + 1).min(w - 1) {
            heights[(y * w + x) as usize] = 80.0;
        }
    }
    assert!(
        logic.restore_terrain_heights_from_grid(w, h, &heights),
        "height cache install"
    );
    let from = glam::Vec3::new(0.0, 10.0, 0.0);
    let to = glam::Vec3::new(80.0, 10.0, 0.0);
    assert!(
        !logic.is_clear_line_of_sight_terrain(from, to),
        "ridge must block eye-line between low endpoints"
    );
    // Open sky above ridge still clear.
    let high_from = glam::Vec3::new(0.0, 100.0, 0.0);
    let high_to = glam::Vec3::new(80.0, 100.0, 0.0);
    assert!(
        logic.is_clear_line_of_sight_terrain(high_from, high_to),
        "high eye-line over ridge must stay clear"
    );
}
