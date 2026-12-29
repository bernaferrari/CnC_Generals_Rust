use super::*;

#[test]
fn science_purchase_expresses_shared_special_power_ready() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let pid = logic.get_player_by_team(Team::USA).map(|p| p.id).unwrap();
    // C++ SpecialPowerModule::onSpecialPowerCreation runs on each owned Object's
    // module that names the purchased science; the shared timer lives on the Player.
    for (name, template, power, science) in [
        (
            "TestA10Airfield",
            "SuperweaponA10ThunderboltMissileStrike1",
            SpecialPowerType::Airstrike,
            "SCIENCE_A10ThunderboltMissileStrike1",
        ),
        (
            "TestDaisyAirfield",
            "SuperweaponDaisyCutter",
            SpecialPowerType::DaisyCutter,
            "SCIENCE_DaisyCutter",
        ),
    ] {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure).set_health(1000.0);
        t.powers.special_power_modules.push(sw_module_fixture(
            "ModuleTag_SharedPower",
            template,
            power,
            1_800,
            Some(science),
            true,
        ));
        logic.definitions.templates.insert(name.into(), t);
        logic
            .create_object_for_player(name, pid, glam::Vec3::ZERO)
            .expect("owner of the shared power module");
    }
    {
        let p = logic.get_player_mut(pid).unwrap();
        p.apply_faction_intrinsic_sciences();
        p.science_purchase_points = 5;
        // Simulate prior cooling for A10.
        p.authored_special_power_timers
            .insert("superweapona10thunderboltmissilestrike1".into(), 999.0);
    }
    assert!(logic.unlock_team_science(Team::USA, "SCIENCE_A10ThunderboltMissileStrike1"));
    let p = logic.get_player(pid).unwrap();
    assert!(p.has_unlocked_science("SCIENCE_A10ThunderboltMissileStrike1"));
    // C++ onSpecialPowerCreation: sharedNSync expressed ready-now.
    assert_eq!(
        p.authored_special_power_timers
            .get("superweapona10thunderboltmissilestrike1")
            .copied(),
        Some(0.0),
        "A10 must be ready-now after science creation"
    );
    assert!(logic.unlock_team_science(Team::USA, "SCIENCE_DaisyCutter"));
    let p = logic.get_player(pid).unwrap();
    assert_eq!(
        p.authored_special_power_timers
            .get("superweapondaisycutter")
            .copied(),
        Some(0.0)
    );
}

#[test]
fn shared_timer_ready_fires_eva_superweapon_ready() {
    // Structure PublicTimer SWs (PUC/Nuke/Scud) are not SharedNSync — ready EVA
    // fires from Object::tick_timers edge (below). Shared+PublicTimer science
    // powers do not map to SuperweaponReady EVA residual families.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    assert_eq!(logic.local_player_id(), Some(0));
    let mut t = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .add_kind_of(KindOf::Powered)
        .set_health(4000.0);
    logic
        .definitions.templates
        .insert(AMERICA_PARTICLE_CANNON_UPLINK.into(), t);
    // Fully built PUC without start_power_recharge path: create then set near-ready.
    // Use create_object (map-placed) which starts full recharge — then force remaining.
    let id = logic
        .create_object(AMERICA_PARTICLE_CANNON_UPLINK, Team::USA, glam::Vec3::ZERO)
        .expect("puc");
    // Power plant so underpowered does not freeze countdown residual.
    let mut plant = ThingTemplate::new("AmericaColdFusionReactor");
    plant
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Powered);
    logic
        .definitions.templates
        .insert("AmericaColdFusionReactor".into(), plant);
    let pid = logic
        .create_object(
            "AmericaColdFusionReactor",
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("plant");
    if let Some(o) = logic.host_object_mut(pid) {
        o.work.production.power_provided = 20;
        o.work.production.power_consumed = 0;
    }
    if let Some(o) = logic.host_object_mut(id) {
        o.set_status_disabled_underpowered(false);
        o.abilities.special_powers.cooldowns
            .insert(SpecialPowerType::ParticleCannon, 0.05);
        o.abilities.powers.special_power_cooldown_remaining = 0.05;
        o.set_special_power_ready(false);
    }
    assert!(logic.observations.announcements.eva_superweapon_ready == 0);
    // Object tick_timers edge → try_eva_superweapon_ready residual.
    if let Some(o) = logic.host_object_mut(id) {
        let became = o.tick_timers(
            0.1,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        assert!(became, "PUC must become ready");
    }
    // GameLogic update path also calls try_eva on became_ready — call residual directly.
    logic.try_eva_superweapon_ready(id, Team::USA, AMERICA_PARTICLE_CANNON_UPLINK);
    assert!(
        logic.observations.announcements.eva_superweapon_ready > 0,
        "structure SW ready edge must fire EVA SuperweaponReady residual"
    );
    assert!(
        !crate::game_logic::host_special_power_enum::special_power_uses_shared_synced_timer(
            &SpecialPowerType::ParticleCannon
        ),
        "PUC is structure-bound, not SharedNSync"
    );
    assert!(
        crate::game_logic::host_special_power_enum::special_power_is_structure_bound_public_timer(
            &SpecialPowerType::ParticleCannon
        )
    );
}

#[test]
fn presentation_structure_sw_timer_uses_object_cooldown() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    assert_eq!(logic.local_player_id(), Some(0));
    let mut t = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .add_kind_of(KindOf::Powered)
        .set_health(4000.0);
    // C++ InGameUI SuperweaponInfo rows come from authored SpecialPowerModule
    // records (structure-bound PublicTimer); a bare template owns no row.
    t.powers.special_power_modules.push(sw_module_fixture(
        "ModuleTag_ParticleUplinkCannonSpecialPower",
        "SpecialPowerParticleUplinkCannon",
        SpecialPowerType::ParticleCannon,
        1_800,
        None,
        false,
    ));
    t.modules.has_special_power_create = true;
    logic
        .definitions.templates
        .insert(AMERICA_PARTICLE_CANNON_UPLINK.into(), t);
    let id = logic
        .create_object_for_player(AMERICA_PARTICLE_CANNON_UPLINK, 0, glam::Vec3::ZERO)
        .expect("puc");
    // SpecialPowerCreate::onBuildComplete registers the structure's PublicTimer row.
    logic.on_structure_superweapon_creation(id);
    if let Some(o) = logic.host_object_mut(id) {
        // The structure's own authored SpecialPowerModule timer (C++
        // SpecialPowerModule::m_availableOnFrame) drives the HUD row.
        o.set_special_power_ready_seconds(&SpecialPowerType::ParticleCannon, 123.0);
    }
    // Player shared map must NOT drive structure SW HUD residual.
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.authored_special_power_timers
            .insert("specialpowerparticleuplinkcannon".into(), 1.0);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let row = frame
        .superweapon_timers()
        .iter()
        .find(|t| t.name.contains("Particle") || t.template_name.contains("Particle"))
        .expect("PUC timer row");
    assert!(row.unlocked);
    assert!(
        (row.remaining - 123.0).abs() < 0.01,
        "remaining {} must come from structure module not player shared 1.0",
        row.remaining
    );
    assert!(!row.ready);
    // Destroy structure → removeSuperweapon residual (row gone). A killer-less
    // destroy_object is the C++ GameLogic::destroyObject → DestroyDie /
    // InstantDeath immediate-removal path (no death-animation deferral).
    logic.destroy_object(id).unwrap();
    logic.process_destroy_list();
    let frame2 = PresentationFrame::try_build_from_logic(&mut logic, 1).unwrap();
    assert!(
        frame2
            .superweapon_timers()
            .iter()
            .all(|t| !t.template_name.contains("Particle") && !t.name.contains("Particle")),
        "destroyed PUC removes PublicTimer row residual"
    );
}

#[test]
fn kill_grants_player_skill_points() {
    use crate::game_logic::host_rank_ui::skill_points_for_kill;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    assert_eq!(skill_points_for_kill(false, false, false, 0), 20);
    assert_eq!(skill_points_for_kill(true, false, false, 0), 200);
    assert_eq!(skill_points_for_kill(false, true, false, 0), 50);

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    // Skirmish players sit on distinct C++ alliance teams, so USA/GLA are
    // ENEMIES for scoreTheKill (Player::getRelationship default).
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.alliance_team = 1;
    }
    if let Some(p) = logic.get_player_mut_by_team(Team::GLA) {
        p.alliance_team = 2;
    }
    // Fresh skirmish-like SPP.
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.apply_faction_intrinsic_sciences();
        p.skill_points = 0;
        p.rank_level = 1;
    }

    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut rebel = ThingTemplate::new("GLAInfantryRebel");
    rebel.add_kind_of(KindOf::Infantry).set_health(100.0);
    rebel.veterancy.experience_value = 20.0;
    rebel.veterancy.experience_values = [20.0, 20.0, 40.0, 60.0];
    logic.definitions.templates.insert("GLAInfantryRebel".into(), rebel);

    let killer = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("killer");
    let victim = logic
        .create_object(
            "GLAInfantryRebel",
            Team::GLA,
            glam::Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("victim");
    let skill_before = logic
        .get_player_by_team(Team::USA)
        .map(|p| p.skill_points)
        .unwrap_or(0);

    // C++ kill scoring runs through lethal Body damage, not direct destruction.
    logic.timing.frame = 1;
    assert!(
        logic
            .apply_owned_damage(
                victim,
                1000.0,
                Some(killer),
                crate::game_logic::combat::DamageType::Bullet,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .expect("lethal owned damage")
            .expect("receiving Body")
            .destroyed
    );
    logic.process_destroy_list();

    let p = logic.get_player_by_team(Team::USA).expect("usa");
    assert!(
        p.skill_points >= skill_before + 20,
        "skill_points {} expected >= {}",
        p.skill_points,
        skill_before + 20
    );
}

#[test]
fn combat_kill_rank_up_acquires_science_wakes_power_notifies_script_and_feedback() {
    use crate::assets::ReceivingObjectContent;
    use crate::game_logic::Team;
    use game_engine::common::rts::science::{ScienceNameFacts, ScienceStore};
    use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;
    use generals_sim::eva::EvaEvent;
    use std::sync::Arc;

    const SCIENCE: &str = "SCIENCE_KillRankPower";
    const POWER: &str = "SpecialPowerKillRankPower";
    let mut store = ScienceStore::new_owned();
    store
        .load_from_sources(&[(
            "fixture-science.ini",
            format!("Science {SCIENCE}\n IsGrantable = No\nEnd\n").as_bytes(),
            false,
        )])
        .unwrap();
    let facts = Arc::new(ScienceNameFacts::from_store(&store));
    let science_id = facts.science(SCIENCE).unwrap();

    let mut logic = GameLogic::new();
    let object_source = "Object AmericaInfantryRangerRankKill\n KindOf = INFANTRY SELECTABLE\n\
         Body = ActiveBody ModuleTag_Body\n MaxHealth = 100\n InitialHealth = 100\n End\n\
         Behavior = SpecialAbility ModuleTag_KillRankPower\n SpecialPowerTemplate = SpecialPowerKillRankPower\n End\nEnd\n\
         Object GLAInfantryRebelRankKill\n KindOf = INFANTRY SELECTABLE\n ExperienceValue = 200 200 200 200\n SkillPointValue = 200 200 200 200\n\
         Body = ActiveBody ModuleTag_Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n"
        .to_string();
    let mut actions = ReceivingActionDefinitions::default();
    actions
        .apply_source(
            &format!(
                "SpecialPower {POWER}\n Enum = SPECIAL_SPY_SATELLITE\n RequiredScience = {SCIENCE}\n SharedSyncedTimer = Yes\n ReloadTime = 300\nEnd\n"
            ),
            &facts,
        )
        .unwrap();
    logic
        .admit_receiving_module_content(
            ReceivingObjectContent::from_sources_with_catalogs(
                [("fixture-rank-objects.ini".to_string(), object_source)],
                facts,
                Arc::new(actions),
            )
            .unwrap(),
        )
        .unwrap();
    logic.install_owned_script_engine(
        gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap(),
    );
    {
        let mut gameplay = logic.services.world_services.common().ini.gameplay_defs.write();
        let ranks = &mut gameplay.rank;
        ranks.init();
        let mut rank1 = game_engine::common::ini::ini_rank::RankInfo::new();
        rank1.skill_points_needed = 0;
        ranks.add_rank(rank1).unwrap();
        let mut rank2 = game_engine::common::ini::ini_rank::RankInfo::new();
        rank2.skill_points_needed = 100;
        rank2.science_purchase_points_granted = 3;
        rank2.sciences_granted.push(science_id);
        ranks.add_rank(rank2).unwrap();
    }

    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    logic.get_player_mut(0).unwrap().alliance_team = 1;
    logic.get_player_mut(2).unwrap().alliance_team = 2;
    assert!(logic.select_local_player(Some(0)));
    logic
        .get_player_mut(0)
        .unwrap()
        .authored_special_power_timers
        .insert(POWER.to_ascii_lowercase(), 999.0);
    let killer = logic
        .create_object("AmericaInfantryRangerRankKill", Team::USA, glam::Vec3::ZERO)
        .expect("killer");
    let victim = logic
        .create_object("GLAInfantryRebelRankKill", Team::GLA, glam::Vec3::new(1.0, 0.0, 0.0))
        .expect("victim");

    logic.record_owned_score_the_kill(killer, victim);

    let player = logic.get_player(0).unwrap();
    assert_eq!(player.rank_level, 2);
    assert!(player.unlocked_sciences.contains(SCIENCE));
    assert!(player.science_purchase_points >= 3);
    assert_eq!(
        player
            .authored_special_power_timers
            .get(&POWER.to_ascii_lowercase())
            .copied(),
        Some(0.0),
        "addScience readies the shared special-power timer"
    );
    assert!(
        logic
            .script_interpreter()
            .unwrap()
            .events()
            .has_science(0, science_id, false),
        "rank-granted science must notify the receiving script interpreter"
    );
    assert!(logic.take_eva_requests().contains(&EvaEvent::GeneralLevelUp));
}

#[test]
fn civilian_and_ignored_in_gui_kills_grant_no_rank_points() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.skill_points = 0;
        p.rank_level = 1;
        p.alliance_team = 1;
    }
    if let Some(p) = logic.get_player_mut_by_team(Team::GLA) {
        p.alliance_team = 2;
    }
    let mut civ_player = Player::new(9, Team::Neutral, "Civilian", false);
    civ_player.is_alive = true;
    civ_player.alliance_team = 2;
    logic.roster.players.insert(9, civ_player);

    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut civ = ThingTemplate::new("Civilian");
    civ.add_kind_of(KindOf::Infantry).set_health(50.0);
    civ.veterancy.experience_value = 20.0;
    civ.veterancy.experience_values = [20.0, 20.0, 40.0, 60.0];
    logic.definitions.templates.insert("Civilian".into(), civ);
    let mut dummy = ThingTemplate::new("AngryMobNexus");
    dummy.add_kind_of(KindOf::Infantry);
    dummy.add_kind_of(KindOf::IgnoredInGui);
    dummy.set_health(50.0);
    dummy.veterancy.experience_value = 20.0;
    dummy.veterancy.experience_values = [20.0, 20.0, 40.0, 60.0];
    logic.definitions.templates.insert("AngryMobNexus".into(), dummy);

    let killer = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("killer");
    let civilian = logic
        .create_object("Civilian", Team::Neutral, glam::Vec3::new(10.0, 0.0, 0.0))
        .expect("civ");
    let ignored = logic
        .create_object("AngryMobNexus", Team::GLA, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("ignored");
    if let Some(v) = logic.host_object_mut(civilian) {
        v.condition.damage.last_damage_source = Some(killer);
        v.owner_player_id = Some(9);
    }
    if let Some(v) = logic.host_object_mut(ignored) {
        v.condition.damage.last_damage_source = Some(killer);
    }

    let _ = logic.mark_object_for_destruction(civilian, Some(Team::USA));
    logic.process_destroy_list();
    let _ = logic.mark_object_for_destruction(ignored, Some(Team::USA));
    logic.process_destroy_list();

    let p = logic.get_player_by_team(Team::USA).expect("usa");
    assert_eq!(
        p.skill_points, 0,
        "civilian and IGNORED_IN_GUI kills must not grant rank points"
    );
    let _ = killer;
}

#[test]
fn science_purchase_spends_points_not_supplies() {
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let pid = logic
        .get_player_by_team(Team::USA)
        .map(|p| p.id)
        .expect("usa");
    // Grant faction + rank residual prereqs and points.
    {
        let p = logic.get_player_mut(pid).unwrap();
        p.unlocked_sciences.insert("SCIENCE_AMERICA".into());
        p.unlocked_sciences.insert("SCIENCE_Rank1".into());
        p.science_purchase_points = 2;
        p.resources.supplies = 10_000;
    }
    let supplies_before = logic.get_player(pid).unwrap().resources.supplies;
    assert!(logic.player_can_purchase_science(pid, "SCIENCE_DaisyCutter"));
    assert!(logic.attempt_player_science_purchase(pid, "SCIENCE_DaisyCutter"));
    let p = logic.get_player(pid).unwrap();
    assert!(p.has_unlocked_science("SCIENCE_DaisyCutter"));
    assert_eq!(p.science_purchase_points, 1);
    assert_eq!(p.effective_supplies(), supplies_before);
    assert!(!logic.player_can_purchase_science(pid, "SCIENCE_MOAB"));
    logic.get_player_mut(pid).unwrap().science_purchase_points = 0;
    assert!(!logic.attempt_player_science_purchase(pid, "SCIENCE_PaladinTank"));

    // C++ addScience never sets bounty without the palace CashBountyPower module.
    let p = logic.get_player_mut(pid).unwrap();
    p.unlocked_sciences.insert("SCIENCE_GLA".into());
    p.unlocked_sciences.insert("SCIENCE_Rank3".into());
    p.science_purchase_points = 3;
    assert!(logic.attempt_player_science_purchase(pid, "SCIENCE_CashBounty1"));
    assert!(logic.attempt_player_science_purchase(pid, "SCIENCE_CashBounty2"));
    assert!((logic.get_player(pid).unwrap().cash_bounty_percent - 0.0).abs() < 1e-6);

}
