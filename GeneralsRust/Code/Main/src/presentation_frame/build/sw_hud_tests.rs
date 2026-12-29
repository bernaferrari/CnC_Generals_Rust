use super::*;
use crate::command_system::SpecialPowerType;
use crate::game_logic::{
    GameLogic, KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team,
    ThingTemplate,
};
fn sw_module(template: &str, power: SpecialPowerType, shared: bool) -> SpecialPowerModuleMetadata {
    SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_SpecialPower".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: template.into(),
        special_power_template_id: 1,
        command_power: Some(power),
        reload_time_frames: 9000,
        required_science: None,
        public_timer: true,
        shared_n_sync: shared,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
    }
}

#[test]
fn science_grant_registers_paused_shared_timer_only_once() {
    fn world() -> (GameLogic, crate::game_logic::ObjectId) {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Owner", true));
        let mut template = ThingTemplate::new("ScienceTimerStructure");
        template.add_kind_of(KindOf::Structure).set_health(4000.0);
        let mut module = sw_module("ScienceTimer", SpecialPowerType::ScudStorm, true);
        module.required_science = Some("SCIENCE_TestTimer".into());
        module.starts_paused = true;
        template.powers.special_power_modules.push(module);
        world.definitions.templates.insert(template.name.clone(), template);
        let id = world
            .create_object_for_player("ScienceTimerStructure", 0, glam::Vec3::ZERO)
            .unwrap();
        (world, id)
    }
    let (mut first, id) = world();
    let (mut second, peer_id) = world();
    assert_eq!(id, peer_id);
    assert!(
        PresentationFrame::try_build_from_logic(&mut first, 0)
            .unwrap()
            .superweapon_timers()
            .is_empty()
    );
    assert!(first.unlock_team_science(Team::USA, "SCIENCE_TestTimer"));
    assert_eq!(
        first.host_object(id).unwrap().abilities.special_powers.authored_special_power_timers[&0].1,
        2
    );
    let frame = PresentationFrame::try_build_from_logic(&mut first, 0).unwrap();
    assert!(
        frame
            .superweapon_timers()
            .iter()
            .any(|row| row.template_name == "ScienceTimer" && row.ready)
    );
    first.script_pause_special_power_countdown(id, &SpecialPowerType::ScudStorm, false);
    first.script_pause_special_power_countdown(id, &SpecialPowerType::ScudStorm, false);
    assert!(first.consume_special_power_charge_for(id, &SpecialPowerType::ScudStorm));
    first.script_pause_special_power_countdown(id, &SpecialPowerType::ScudStorm, true);
    assert!(!first.unlock_team_science(Team::USA, "SCIENCE_TestTimer"));
    assert!(first.script_add_special_power_countdown(id, &SpecialPowerType::ScudStorm, 10));
    assert_eq!(
        first
            .host_object(id)
            .unwrap()
            .special_power_countdown_seconds(&SpecialPowerType::ScudStorm),
        310.0
    );
    assert_eq!(
        first.host_object(id).unwrap().abilities.special_powers.authored_special_power_timers[&0].1,
        1
    );
    let frame = PresentationFrame::try_build_from_logic(&mut first, 0).unwrap();
    assert_eq!(
        frame
            .superweapon_timers()
            .iter()
            .find(|row| row.template_name == "ScienceTimer")
            .unwrap()
            .remaining,
        300.0
    );
    assert!(
        PresentationFrame::try_build_from_logic(&mut second, 0)
            .unwrap()
            .superweapon_timers()
            .is_empty()
    );
}

fn spawn_sw(
    logic: &mut GameLogic,
    name: &str,
    owner: u32,
    power: SpecialPowerType,
    shared: bool,
    object_remaining: f32,
) -> crate::game_logic::ObjectId {
    let mut tpl = ThingTemplate::new(name);
    tpl.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .set_health(4000.0);
    let generated_name;
    let template_name = if shared {
        "SuperweaponSharedParticle"
    } else {
        generated_name = format!("Superweapon{name}");
        &generated_name
    };
    tpl.powers.special_power_modules
        .push(sw_module(template_name, power.clone(), shared));
    logic.definitions.templates.insert(name.into(), tpl);
    let id = logic
        .create_object_for_player(name, owner, glam::Vec3::ZERO)
        .expect("sw");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
        o.abilities.special_powers.authored_special_power_timers.entry(0).or_default().0 = object_remaining;
        o.abilities.special_powers.authored_public_timer_registered.insert(0);
        o.abilities.powers.special_power_cooldown_remaining = object_remaining;
        o.abilities.powers.special_power_ready = object_remaining <= 0.0;
    }
    id
}

#[test]
fn superweapon_strip_iterates_all_players_with_enemy_color() {
    // C++ InGameUI.cpp:3503 iterates MAX_PLAYER_COUNT so enemy rows
    // draw in SuperweaponInfo.m_color (player color).
    let mut logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "USA", true);
    local.alliance_team = 0;
    local.color_rgb = (0x22, 0x44, 0xCC);
    local.apply_faction_intrinsic_sciences();
    logic.add_player(local);
    let mut enemy = Player::new(1, Team::China, "China", false);
    enemy.alliance_team = 1;
    enemy.color_rgb = (0xCC, 0x22, 0x22);
    enemy.apply_faction_intrinsic_sciences();
    logic.add_player(enemy);

    spawn_sw(
        &mut logic,
        "LocalPuc",
        0,
        SpecialPowerType::ParticleCannon,
        false,
        30.0,
    );
    spawn_sw(
        &mut logic,
        "EnemyNuke",
        1,
        SpecialPowerType::NuclearMissile,
        false,
        90.0,
    );

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let local_row = frame
        .indicators.superweapon_timers
        .iter()
        .find(|t| t.template_name == "SuperweaponLocalPuc")
        .expect("local PUC row");
    assert!(
        !local_row.name.contains("Enemy"),
        "local row must stay unadorned: {}",
        local_row.name
    );
    // Select the enemy nuke row by its player-specific power key.
    let enemy_row = frame
        .indicators.superweapon_timers
        .iter()
        .find(|t| t.power_key == "NuclearMissile#1")
        .expect("enemy nuke row");
    assert!(
        enemy_row.name.contains("Enemy"),
        "enemy row {}",
        enemy_row.name
    );
    assert!(
        enemy_row.name.contains("#CC2222"),
        "player color on enemy row {}",
        enemy_row.name
    );
    assert_eq!(enemy_row.power_key, "NuclearMissile#1");
    assert!(
        (enemy_row.remaining - 90.0).abs() < 0.5,
        "enemy remaining {}",
        enemy_row.remaining
    );
}

#[test]
fn shared_nsync_rows_use_each_owning_players_ready_frame() {
    // C++ SpecialPowerModule.cpp:756-765: a SharedNSync row's remaining
    // time is its owning player's ready frame, not the local player's.
    let mut logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "USA", true);
    local.alliance_team = 0;
    local.apply_faction_intrinsic_sciences();
    local
        .authored_special_power_timers
        .insert("superweaponsharedparticle".into(), 11.0);
    logic.add_player(local);
    let mut enemy = Player::new(1, Team::USA, "Enemy", false);
    enemy.alliance_team = 1;
    enemy.apply_faction_intrinsic_sciences();
    enemy
        .authored_special_power_timers
        .insert("superweaponsharedparticle".into(), 77.0);
    logic.add_player(enemy);
    spawn_sw(
        &mut logic,
        "LocalPuc",
        0,
        SpecialPowerType::ParticleCannon,
        true,
        1.0,
    );
    spawn_sw(
        &mut logic,
        "EnemyPuc",
        1,
        SpecialPowerType::ParticleCannon,
        true,
        1.0,
    );

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let remaining = |key: &str| {
        frame
            .indicators.superweapon_timers
            .iter()
            .find(|t| t.power_key == key)
            .unwrap_or_else(|| panic!("{key} row"))
            .remaining
    };
    assert!((remaining("ParticleCannon") - 11.0).abs() < 1e-5);
    assert!(
        (remaining("ParticleCannon#1") - 77.0).abs() < 1e-5,
        "enemy remaining must come from player 1's shared frame"
    );
}

#[test]
fn ownerless_public_timer_uses_only_the_unique_living_faction_player() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.add_player(Player::new(1, Team::USA, "Same faction", false));
    let ownerless = spawn_sw(
        &mut logic,
        "LegacyTimer",
        0,
        SpecialPowerType::ParticleCannon,
        false,
        17.0,
    );
    logic.host_object_mut(ownerless).unwrap().owner_player_id = None;
    spawn_sw(
        &mut logic,
        "OwnedTimer",
        1,
        SpecialPowerType::ParticleCannon,
        false,
        29.0,
    );

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.indicators.superweapon_timers.len(), 1);
    assert_eq!(
        frame.indicators.superweapon_timers[0].template_name,
        "SuperweaponOwnedTimer"
    );
    assert_eq!(frame.indicators.superweapon_timers[0].remaining, 29.0);

    logic.get_player_mut(1).unwrap().is_alive = false;
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.indicators.superweapon_timers.len(), 2);
    let legacy = frame
        .indicators.superweapon_timers
        .iter()
        .find(|timer| timer.template_name == "SuperweaponLegacyTimer")
        .unwrap();
    assert_eq!(legacy.power_key, "ParticleCannon");
    assert_eq!(legacy.remaining, 17.0);
}

#[test]
fn shared_nsync_uses_player_shared_ready_frame_not_object_min() {
    // C++ SpecialPowerModule::getReadyFrame (SpecialPowerModule.cpp:756-765)
    // returns Player::getOrStartSpecialPowerReadyFrame when SharedNSync.
    // Two CCs with 10s/90s object timers must not min() to 10s.
    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "USA", true);
    p.apply_faction_intrinsic_sciences();
    p.authored_special_power_timers
        .insert("superweaponsharedparticle".into(), 45.0);
    logic.add_player(p);

    spawn_sw(
        &mut logic,
        "PucA",
        0,
        SpecialPowerType::ParticleCannon,
        true,
        10.0,
    );
    spawn_sw(
        &mut logic,
        "PucB",
        0,
        SpecialPowerType::ParticleCannon,
        true,
        90.0,
    );

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let rows: Vec<_> = frame
        .indicators.superweapon_timers
        .iter()
        .filter(|t| t.template_name == "SuperweaponSharedParticle")
        .collect();
    assert_eq!(
        rows.len(),
        1,
        "SharedNSync is one row per player (InGameUI.cpp:3684): {:?}",
        rows.iter().map(|t| &t.name).collect::<Vec<_>>()
    );
    assert!(
        (rows[0].remaining - 45.0).abs() < 0.01,
        "shared ready frame 45, not object min 10: {}",
        rows[0].remaining
    );
    assert!(!rows[0].ready);
}

#[test]
fn two_nonshared_pucs_emit_two_rows_not_min_merge() {
    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "USA", true);
    p.apply_faction_intrinsic_sciences();
    logic.add_player(p);
    spawn_sw(
        &mut logic,
        "PucA",
        0,
        SpecialPowerType::ParticleCannon,
        false,
        10.0,
    );
    spawn_sw(
        &mut logic,
        "PucB",
        0,
        SpecialPowerType::ParticleCannon,
        false,
        90.0,
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut rem: Vec<f32> = frame
        .indicators.superweapon_timers
        .iter()
        .filter(|t| t.template_name.starts_with("SuperweaponPuc"))
        .map(|t| t.remaining)
        .collect();
    rem.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(rem.len(), 2, "C++ SuperweaponInfo is per-object");
    assert!((rem[0] - 10.0).abs() < 0.01, "{rem:?}");
    assert!((rem[1] - 90.0).abs() < 0.01, "{rem:?}");
}

#[test]
fn script_hide_and_uc_skip_sold_keeps_row() {
    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "USA", true);
    p.apply_faction_intrinsic_sciences();
    logic.add_player(p);
    let ready = spawn_sw(
        &mut logic,
        "PucReady",
        0,
        SpecialPowerType::ParticleCannon,
        false,
        0.0,
    );
    let hidden = spawn_sw(
        &mut logic,
        "PucHidden",
        0,
        SpecialPowerType::ParticleCannon,
        false,
        20.0,
    );
    let uc = spawn_sw(
        &mut logic,
        "PucUc",
        0,
        SpecialPowerType::ParticleCannon,
        false,
        0.0,
    );
    if let Some(o) = logic.host_object_mut(uc) {
        o.status.under_construction = true;
        o.work.construction.percent = 0.4;
    }
    if let Some(o) = logic.host_object_mut(ready) {
        o.status.sold = true;
        o.work.construction.percent = 0.999;
        o.status.under_construction = false;
    }
    logic.hide_script_superweapon_object_for_test(hidden);

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let rows: Vec<_> = frame
        .indicators.superweapon_timers
        .iter()
        .filter(|t| t.template_name.starts_with("SuperweaponPuc"))
        .collect();
    assert_eq!(
        rows.len(),
        1,
        "UC skipped, hidden skipped, sold kept: {:?}",
        rows.iter().map(|t| t.remaining).collect::<Vec<_>>()
    );
    assert!(
        (rows[0].remaining - 0.0).abs() < 0.01,
        "sold ready PUC stays until destroy"
    );
    assert!(
        rows[0].ready,
        "C++ HUD keeps sold SuperweaponInfo; Player sold skip is fire only"
    );

    logic.set_script_superweapon_display_enabled_for_test(false);
    let hidden_frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        hidden_frame.indicators.superweapon_timers.is_empty(),
        "HideSuperweaponDisplay emits no strip"
    );
}

#[test]
fn disabled_ready_puc_is_not_bold() {
    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "USA", true);
    p.apply_faction_intrinsic_sciences();
    logic.add_player(p);
    let id = spawn_sw(
        &mut logic,
        "PucBrownout",
        0,
        SpecialPowerType::ParticleCannon,
        false,
        0.0,
    );
    if let Some(o) = logic.host_object_mut(id) {
        o.status.disabled.underpowered = true;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let row = frame
        .indicators.superweapon_timers
        .iter()
        .find(|t| t.template_name == "SuperweaponPucBrownout")
        .expect("row");
    assert!(row.remaining <= 0.0);
    assert!(!row.ready, "brownout ready PUC is 0:00 not bold");
}
