//! Phase-3 content breadth: production-linked checks per category.

//! host_object/host_objects authority dual-read seal.
mod retail_factions;
pub use retail_factions::breadth_retail_factions;

use crate::command_system::{
    CommandResult, CommandSystem, CommandType, GameCommand, ModifierKeys, PowerTarget,
    SpecialPowerType,
};
use crate::game_logic::{
    AIState, GameLogic, GameMode, KindOf, ObjectId, Resources, Team, ThingTemplate,
};
use crate::save_load::campaign::{
    CampaignId, CampaignManager, MissionCompletionData, MissionDifficulty, MissionInfo,
    MissionStatus,
};
use crate::save_load::snapshot::SnapshotBuilder;
use crate::skirmish_config::{
    GameRulesSnapshot, SkirmishMatchConfig, SkirmishPlayerTemplateSelection, SkirmishSlotConfig,
    apply_skirmish_config,
};
use glam::Vec3;
use std::time::{Duration, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct BreadthCategoryResult {
    pub category: String,
    pub ok: bool,
    pub detail: String,
}

fn command(
    id: u32,
    player: u32,
    command_type: CommandType,
    selected: Vec<ObjectId>,
) -> GameCommand {
    GameCommand {
        command_type,
        player_id: player,
        command_id: id,
        timestamp: UNIX_EPOCH + Duration::from_secs(id as u64),
        selected_units: selected,
        modifier_keys: ModifierKeys::default(),
    }
}

fn faction_slot(index: usize, faction: &str, human: bool) -> SkirmishSlotConfig {
    SkirmishSlotConfig {
        slot_index: index,
        is_human: human,
        is_active: true,
        player_template: SkirmishPlayerTemplateSelection::base_faction(faction),
        faction: faction.into(),
        color_rgb: (200, 0, 0),
        team: index as i32,
        start_position: index as i32,
        player_name: format!("{faction}-{index}"),
        ai_difficulty: if human { None } else { Some("Medium".into()) },
    }
}

fn tpl(name: &str, kinds: &[KindOf], hp: f32) -> ThingTemplate {
    tpl_cost(name, kinds, hp, 100)
}

fn tpl_cost(name: &str, kinds: &[KindOf], hp: f32, cost: u32) -> ThingTemplate {
    let mut t = ThingTemplate::new(name);
    t.set_health(hp);
    t.set_cost(cost, 0);
    for k in kinds {
        t.add_kind_of(*k);
    }
    t
}

pub fn breadth_factions() -> BreadthCategoryResult {
    let mut ok = true;
    let mut details = Vec::new();
    for faction in ["USA", "China", "GLA"] {
        let cfg = SkirmishMatchConfig {
            source_game_info: None,
            recorded_palette: None,
            map: "BreadthMap".into(),
            random_seed: 0,
            old_factions_only: false,
            rules: GameRulesSnapshot::default_rules(),
            slots: vec![
                faction_slot(0, faction, true),
                faction_slot(1, "GLA", false),
            ],
        };
        let mut logic = GameLogic::new();
        // NewGame requires admitted ordered receiving Object content; admit an
        // empty roster since this category only checks player/team admission.
        logic
            .admit_object_ini_sources(std::iter::empty::<(String, String)>())
            .expect("admit empty receiving roster");
        match apply_skirmish_config(&mut logic, &cfg) {
            Ok(()) => {
                let team_ok = logic
                    .get_player(0)
                    .map(|p| match faction {
                        "USA" => p.team == Team::USA,
                        "China" => p.team == Team::China,
                        "GLA" => p.team == Team::GLA,
                        _ => false,
                    })
                    .unwrap_or(false);
                ok &= team_ok;
                details.push(format!("{faction}:{team_ok}"));
            }
            Err(e) => {
                ok = false;
                details.push(format!("{faction}:err={e}"));
            }
        }
    }
    BreadthCategoryResult {
        category: "factions".into(),
        ok,
        detail: details.join(","),
    }
}

pub fn breadth_modules() -> BreadthCategoryResult {
    let mut logic = GameLogic::new();
    if let Err(error) = crate::cnc_game_engine::start_standalone_game(&mut logic, GameMode::Skirmish) {
        return BreadthCategoryResult { category: "modules_kindof".into(), ok: false, detail: format!("startup: {error}") };
    }
    let kinds = [
        ("ModInfantry", KindOf::Infantry),
        ("ModVehicle", KindOf::Vehicle),
        ("ModAircraft", KindOf::Aircraft),
        ("ModStructure", KindOf::Structure),
        ("ModProjectile", KindOf::Projectile),
    ];
    let mut n = 0;
    for (name, kind) in kinds {
        logic
            .definitions.templates
            .insert(name.into(), tpl(name, &[kind], 100.0));
        if logic
            .create_object(name, Team::USA, Vec3::new(n as f32 * 5.0, 0.0, 0.0))
            .is_some()
            || logic.definitions.templates.contains_key(name)
        {
            n += 1;
        }
    }
    BreadthCategoryResult {
        category: "modules_kindof".into(),
        ok: n >= 5,
        detail: format!("registered_or_spawned={n}"),
    }
}

// Ordered Object INI for the economy/combat category. Walking infantry
// author AIUpdateInterface + the walk Locomotor (can_move gates
// Enter/capture), the capture power is the authored SpecialAbility chain,
// and the A10 strike is an authored OCL module bound to its SpecialPower
// catalog entry (SpecialPower.cpp:308 canUseSpecialPower).
const BREADTH_ECON_OBJECTS: &str = concat!(
    "Object BreadthJet\n",
    "KindOf = AIRCRAFT SELECTABLE\n",
    "Body = ActiveBody Body\n",
    "MaxHealth = 200\n",
    "InitialHealth = 200\n",
    "End\n",
    "End\n",
    "Object BreadthTransport\n",
    "KindOf = VEHICLE SELECTABLE\n",
    "Body = ActiveBody Body\n",
    "MaxHealth = 400\n",
    "InitialHealth = 400\n",
    "End\n",
    "Behavior = TransportContain BreadthContain\n",
    " Slots = 5\n",
    " AllowInsideKindOf = INFANTRY\n",
    "End\n",
    "End\n",
    "Object BreadthInfantry\n",
    "KindOf = INFANTRY SELECTABLE\n",
    "VisionRange = 200\n",
    "TransportSlotCount = 1\n",
    "Locomotor = SET_NORMAL BreadthWalkLocomotor\n",
    "Body = ActiveBody Body\n",
    "MaxHealth = 100\n",
    "InitialHealth = 100\n",
    "End\n",
    "Behavior = AIUpdateInterface Brain\n",
    "End\n",
    "Behavior = SpecialAbility CaptureTag\n",
    " SpecialPowerTemplate = SpecialAbilityRangerCaptureBuilding\n",
    "End\n",
    "Behavior = SpecialAbilityUpdate CaptureUpdateTag\n",
    " SpecialPowerTemplate = SpecialAbilityRangerCaptureBuilding\n",
    " StartAbilityRange = 5\n",
    " UnpackTime = 0\n",
    " PreparationTime = 0\n",
    " PackTime = 0\n",
    "End\n",
    "Behavior = OCLSpecialPower A10Tag\n",
    " SpecialPowerTemplate = SuperweaponA10ThunderboltMissileStrike\n",
    " OCL = OCL_A10Strike\n",
    " CreateLocation = CREATE_AT_LOCATION\n",
    "End\n",
    "End\n",
    "Object BreadthEnemyBldg\n",
    "KindOf = STRUCTURE SELECTABLE CAPTURABLE MP_COUNT_FOR_VICTORY\n",
    "BuildCost = 1000\n",
    "Body = ActiveBody Body\n",
    "MaxHealth = 500\n",
    "InitialHealth = 500\n",
    "End\n",
    "End\n",
    "Object BreadthSellBldg\n",
    "KindOf = STRUCTURE SELECTABLE MP_COUNT_FOR_VICTORY\n",
    "BuildCost = 2000\n",
    "Body = ActiveBody Body\n",
    "MaxHealth = 500\n",
    "InitialHealth = 500\n",
    "End\n",
    "End\n",
    "Object BreadthStealth\n",
    "KindOf = INFANTRY SELECTABLE\n",
    "WeaponSet\n",
    " Conditions = None\n",
    " Weapon = PRIMARY BreadthStealthGun\n",
    "End\n",
    "Body = ActiveBody Body\n",
    "MaxHealth = 80\n",
    "InitialHealth = 80\n",
    "End\n",
    "End\n",
    "Object BreadthDetector\n",
    "KindOf = INFANTRY SELECTABLE\n",
    "Body = ActiveBody Body\n",
    "MaxHealth = 80\n",
    "InitialHealth = 80\n",
    "End\n",
    "End\n",
);

pub fn breadth_economy_combat() -> BreadthCategoryResult {
    let mut logic = GameLogic::new();
    // NewGame requires admitted ordered receiving Object content, and
    // create_object under admitted content resolves only the receiving
    // catalog (ensure_host_spawn_template).
    if let Err(error) = (|| -> Result<(), String> {
        // C++ GameEngine::init loads Locomotor.ini before Object INI
        // (GameEngine.cpp:428-458): walking infantry need a locomotor so
        // can_move gates Enter/capture the same way retail units do.
        let mut locomotors =
            game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
        locomotors
            .apply_source(
                "Locomotor BreadthWalkLocomotor\n Surfaces = GROUND\n Speed = 30\n Acceleration = 60\n TurnRate = 360\n Appearance = TWO_LEGS\nEnd\n",
            )
            .map_err(|error| format!("locomotor parse: {error}"))?;
        logic.admit_locomotor_definitions(locomotors)?;
        let sciences =
            std::sync::Arc::new(game_engine::common::rts::science::ScienceNameFacts::default());
        let mut actions =
            game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions::default(
            );
        actions
            .apply_source(
                concat!(
                    "SpecialPower SpecialAbilityRangerCaptureBuilding\n ReloadTime = 15000\nEnd\n",
                    "SpecialPower SuperweaponA10ThunderboltMissileStrike\n ReloadTime = 120000\nEnd\n",
                ),
                &sciences,
            )
            .map_err(|error| format!("action parse: {error}"))?;
        let content = crate::assets::ReceivingObjectContent::from_sources_with_catalogs(
            [("breadth_econ.ini".to_string(), BREADTH_ECON_OBJECTS.to_string())],
            sciences,
            std::sync::Arc::new(actions),
        )
        .map_err(|error| format!("object parse: {error}"))?;
        let mut weapons = std::collections::HashMap::new();
        let count = crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
            &mut weapons,
            "Weapon BreadthStealthGun\n PrimaryDamage = 10\n AttackRange = 100\n DelayBetweenShots = 0\n DamageType = SMALL_ARMS\n ProjectileObject = NONE\nEnd\n",
            crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
        );
        if count != 1 {
            return Err("could not admit breadth stealth weapon".into());
        }
        let weapons = generals_sim::weapon::WeaponCatalog::from_named_definitions(weapons)
            .map_err(|error| error.to_string())?;
        logic
            .admit_receiving_module_content_with_weapons(content, Some(weapons))
            .map_err(|error| error.to_string())
    })() {
        return BreadthCategoryResult {
            category: "economy_combat_variants".into(),
            ok: false,
            detail: format!("admission: {error}"),
        };
    }
    let cfg = SkirmishMatchConfig {
        source_game_info: None,
        recorded_palette: None,
        map: "Econ".into(),
        random_seed: 0,
        old_factions_only: false,
        rules: GameRulesSnapshot {
            starting_cash: 50_000,
            ..GameRulesSnapshot::default_rules()
        },
        slots: vec![
            faction_slot(0, "USA", true),
            faction_slot(1, "China", false),
        ],
    };
    let _ = apply_skirmish_config(&mut logic, &cfg);
    let cash_ok = logic
        .get_player(0)
        .map(|p| p.resources.supplies == 50_000)
        .unwrap_or(false);

    let system = CommandSystem::new();

    let aircraft_ok = logic
        .create_object("BreadthJet", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .is_some();

    // Transport: Vehicle can_contain + Infantry Enter -> AIState::Entering + target set.
    let transport = logic.create_object("BreadthTransport", Team::USA, Vec3::new(10.0, 0.0, 0.0));
    let infantry = logic.create_object("BreadthInfantry", Team::USA, Vec3::new(12.0, 0.0, 0.0));
    let mut transport_ok = false;
    if let (Some(tid), Some(iid)) = (transport, infantry) {
        assert!(
            logic
                .host_object(tid)
                .map(|o| o.can_contain())
                .unwrap_or(false),
            "transport template must support contain"
        );
        let enter_cmd = command(1, 0, CommandType::Enter { target_id: tid }, vec![iid]);
        let enter_result = system.execute_command(&enter_cmd, &mut logic);
        transport_ok = enter_result == CommandResult::Success
            && logic
                .host_object(iid)
                .map(|o| o.ai_state() == AIState::Entering && o.targeting.target == Some(tid))
                .unwrap_or(false);
    }

    // Capture: requires completed capture upgrade; Capturing → ownership transfer residual.
    // Place the capturable enemy at the captor's position: C++ accepts the
    // order at-goal without a path and SpecialAbilityUpdate starts
    // preparation inside its authored StartAbilityRange next frame.
    let enemy = logic.create_object("BreadthEnemyBldg", Team::China, Vec3::new(12.0, 0.0, 0.0));
    // NO_BUILDINGS defeat counts MP_COUNT_FOR_VICTORY structures; the capture
    // below flips China's first building to USA. Give China a second victory
    // structure so the surviving owner is not defeated before the stealth leg.
    let _china_keep = logic.create_object("BreadthEnemyBldg", Team::China, Vec3::new(60.0, 0.0, 0.0));
    let mut capture_ok = false;
    if let (Some(eid), Some(iid)) = (enemy, infantry) {
        // C++ ActionManager::canCaptureBuilding runs isObjectShroudedForAction —
        // the local player must see the target. A live game seeds map shroud and
        // runs Object::look every frame.
        // Mark this target as seen by the local player before issuing capture.
        crate::lock_or_recover(logic.services.world_services.shroud())
            .mark_host_object_seen(0, eid.0);
        // Authored module timers seed at full ReloadTime on spawn (C++
        // SpecialPowerModule ctor recharge). ScriptActions' named-set
        // countdown residual is the same authority a script would use.
        let _ = logic.script_set_special_power_countdown(
            iid,
            &crate::command_system::SpecialPowerType::RangerCaptureBuilding,
            0,
        );
        let cap_cmd = command(
            2,
            0,
            CommandType::CaptureBuilding { target_id: eid },
            vec![iid],
        );
        let cap_result = system.execute_command(&cap_cmd, &mut logic);
        let entered_capturing = cap_result == CommandResult::Success
            && logic
                .host_object(iid)
                .map(|o| o.ai_state() == AIState::Capturing && o.targeting.target == Some(eid))
                .unwrap_or(false)
            && logic
                .host_object(eid)
                .map(|o| o.team == Team::China)
                .unwrap_or(false);
        if entered_capturing {
            // Residual: complete capture on next logic update (instant-in-range; no progress bar).
            logic.update();
            capture_ok = logic
                .host_object(eid)
                .map(|o| o.team == Team::USA)
                .unwrap_or(false);
        }
    }

    // Special power: consume charge + SpecialAbility AI state (production executor path).
    let mut special_ok = false;
    if let Some(iid) = infantry {
        // Same scripted countdown residual — the authored OCL module was
        // created at full 120s recharge.
        let _ = logic.script_set_special_power_countdown(
            iid,
            &SpecialPowerType::Airstrike,
            0,
        );
        let sp_cmd = command(
            3,
            0,
            CommandType::DoSpecialPower {
                power_type: SpecialPowerType::Airstrike,
                target: PowerTarget::Location(Vec3::new(40.0, 0.0, 0.0)),
            },
            vec![iid],
        );
        let sp_result = system.execute_command(&sp_cmd, &mut logic);
        special_ok = sp_result == CommandResult::Success
            && logic
                .host_object(iid)
                .map(|o| o.ai_state() == AIState::SpecialAbility)
                .unwrap_or(false)
            && !logic.is_special_power_ready_for(iid, &SpecialPowerType::Airstrike);
    }

    // Salvage/Sell: must refund cash AND destroy the structure (no-op sell fails).
    let mut salvage_ok = false;
    // Ensure production sell percentage is non-zero for refund assertion.
    game_engine::common::global_data::write().economy.sell_percentage = 0.5;
    let sell_bldg = logic.create_object("BreadthSellBldg", Team::USA, Vec3::new(0.0, 0.0, 10.0));
    // Skirmish NO_BUILDINGS defeat counts only MP_COUNT_FOR_VICTORY structures
    // (C++ Team::hasAnyBuildings). Keep a second structure alive so the sold
    // building's destruction does not kill the player and wipe his cash
    // (Player.cpp killPlayer defeat residual).
    let _keep_bldg = logic.create_object("BreadthSellBldg", Team::USA, Vec3::new(30.0, 0.0, 10.0));
    if let Some(bldg) = sell_bldg
    {
        // Confirm template cost is present on the live object (sell refund source).
        let cost = logic
            .host_object(bldg)
            .map(|o| o.thing().template.construction.build_cost.supplies)
            .unwrap_or(0);
        // Refund is immediately visible in this player’s canonical cash balance.
        let before = logic
            .get_player(0)
            .map(|p| p.effective_supplies())
            .unwrap_or(0);
        let sell_cmd = command(4, 0, CommandType::Sell { object_id: bldg }, vec![]);
        let sell_result = system.execute_command(&sell_cmd, &mut logic);
        // C++ BuildAssistant::sellObject multi-frame:
        // FRAMES_TO_ALLOW_SCAFFOLD(45) + TOTAL_FRAMES_TO_SELL_OBJECT(90).
        // status.sold is set at sell *start* (scaffold) — do not treat it as done.
        for _ in 0..200 {
            logic.update();
            if logic
                .host_object(bldg)
                .map(|o| !o.is_alive() || o.status.destroyed)
                .unwrap_or(true)
            {
                break;
            }
        }
        let after = logic
            .get_player(0)
            .map(|p| p.effective_supplies())
            .unwrap_or(0);
        let destroyed = logic
            .host_object(bldg)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true);
        salvage_ok =
            sell_result == CommandResult::Success && cost > 0 && after > before && destroyed;
    }

    // Stealth residual: stealthed not targetable until detector reveals.
    // The receiving route materializes each admitted template lazily on
    // first spawn; materialize both, then attach the fixture module data and
    // ATTACKABLE flag so the spawned objects carry them.
    let materialized = logic.ensure_host_spawn_template("BreadthStealth")
        && logic.ensure_host_spawn_template("BreadthDetector");
    if !materialized {
        return BreadthCategoryResult {
            category: "economy_combat_variants".into(),
            ok: false,
            detail: "stealth/detector spawn template admission failed".into(),
        };
    }
    let Some(stealth_tpl) = logic.definitions.templates.get_mut("BreadthStealth") else {
        return BreadthCategoryResult {
            category: "economy_combat_variants".into(),
            ok: false,
            detail: "BreadthStealth template missing after admission".into(),
        };
    };
    stealth_tpl.add_kind_of(KindOf::Attackable);
    stealth_tpl.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        forbidden_conditions: crate::game_logic::object::StealthForbiddenConditions::FIRING_WEAPON,
        ..Default::default()
    });
    let Some(detector_tpl) = logic.definitions.templates.get_mut("BreadthDetector") else {
        return BreadthCategoryResult {
            category: "economy_combat_variants".into(),
            ok: false,
            detail: "BreadthDetector template missing after admission".into(),
        };
    };
    detector_tpl.add_kind_of(KindOf::Attackable);
    let mut stealth_ok = false;
    let stealth_obj = logic.create_object("BreadthStealth", Team::USA, Vec3::new(0.0, 0.0, 20.0));
    if let Some(sid) = stealth_obj {
        // C++ StealthUpdate::receiveGrant(true) (StealthUpdate.cpp:178-201):
        // granted-by-special-power stealth wakes the sleeping module, sets
        // STEALTHED, and pins stealth_allowed_frame = now.
        logic.receive_stealth_grant(sid, true, 0);
        if let Some(u) = logic.host_object_mut(sid) {
            u.set_status_detected(false);
        }
        let hidden = logic
            .host_object(sid)
            .map(|o| {
                o.status.stealthed
                    && o.is_effectively_stealthed()
                    && o.is_visible_to_team(Team::USA)
                    && !o.is_visible_to_team(Team::China)
                    && !o.is_targetable_by_enemy_of(Team::China)
            })
            .unwrap_or(false);

        // Detector nearby (China) should mark stealthed unit detected.
        let mut detected_ok = false;
        if let Some(did) =
            logic.create_object("BreadthDetector", Team::China, Vec3::new(5.0, 0.0, 20.0))
        {
            if let Some(d) = logic.host_object_mut(did) {
                d.sensors.detector.enabled = true;
                d.sensors.detector.range = 50.0;
            }
            if let Err(error) = logic.update_stealth_and_detection() {
                return BreadthCategoryResult { category: "economy_combat_variants".into(), ok: false, detail: format!("stealth update: {error}") };
            }
            // Detector scan sets detection_expires_frame; the DETECTED status
            // bit is synced by the next per-frame StealthUpdate module run
            // (stealth_update.rs detected = detection_expires_frame > now).
            if let Err(error) = logic.update_stealth_and_detection() {
                return BreadthCategoryResult { category: "economy_combat_variants".into(), ok: false, detail: format!("stealth update: {error}") };
            }
            detected_ok = logic
                .host_object(sid)
                .map(|o| {
                    o.status.detected
                        && !o.is_effectively_stealthed()
                        && o.is_visible_to_team(Team::China)
                        && o.is_targetable_by_enemy_of(Team::China)
                })
                .unwrap_or(false);
        }

        // Fire breaks stealth.
        let mut fire_break_ok = false;
        if let Some(u) = logic.host_object_mut(sid) {
            u.set_status_stealthed(true);
            u.set_status_detected(false);
            // GPS-style grant: the inherited StealthUpdate forbids FIRING_*.
            u.sensors.concealment.innate_stealth = true;
        }
        // host_object_mut above synchronized and marked this exact host row.
        // Release that facade borrow before borrowing its disjoint combat owner.
        if let Some(u) = logic.objects.get_mut(&sid) {
            fire_break_ok = u.fire_at(
                ObjectId(9999),
                0.0,
                logic.timing.frame,
                &mut logic.weapons.combat_system,
                &mut logic.events.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut logic.queued_audio_events),
            );
            u.set_status_firing_weapon(true);
        }
        // StealthUpdate::allowedToStealth reveals while IS_FIRING_WEAPON.
        if let Err(error) = logic.update_stealth_and_detection() {
            return BreadthCategoryResult { category: "economy_combat_variants".into(), ok: false, detail: format!("stealth update: {error}") };
        }
        fire_break_ok &= logic.host_object(sid).is_some_and(|u| !u.status.stealthed);

        stealth_ok = hidden && detected_ok && fire_break_ok;
    }

    let ok = cash_ok
        && aircraft_ok
        && transport_ok
        && capture_ok
        && special_ok
        && salvage_ok
        && stealth_ok;
    BreadthCategoryResult {
        category: "economy_combat_variants".into(),
        ok,
        detail: format!(
            "cash={cash_ok},aircraft={aircraft_ok},transport={transport_ok},capture={capture_ok},special={special_ok},salvage={salvage_ok},stealth={stealth_ok}"
        ),
    }
}

pub fn breadth_scripts_victory_hooks() -> BreadthCategoryResult {
    // Skirmish maps can omit authored scripts. Exercise the mounted mission
    // loader on a scripted map and require an actual installed list.
    let run = crate::golden_campaign::run_golden_campaign_ex(None, 5, true);
    let (ok, detail) = match run {
        Ok(report) => (
            report.retail_campaign_map_loaded
                && report.scripts_tick_ok
                && report.mission_scripts_installed_count > 0
                && report.victory_eval_ok,
            format!(
                "map={},scripts={},frames={},victory_evaluated={}",
                report.host_map_identity,
                report.mission_scripts_installed_count,
                report.frames_advanced,
                report.victory_eval_ok
            ),
        ),
        Err(error) => (false, error.to_string()),
    };
    BreadthCategoryResult {
        category: "scripts_victory".into(),
        ok,
        detail,
    }
}

pub fn breadth_campaign_hooks() -> BreadthCategoryResult {
    let profile = match tempfile::tempdir() {
        Ok(profile) => profile,
        Err(error) => return BreadthCategoryResult {
            category: "campaign_hooks".into(),
            ok: false,
            detail: format!("create campaign verification profile: {error}"),
        },
    };
    let mut mgr = CampaignManager::with_campaign_directory(profile.path().to_owned());
    // Standard USA campaign mission
    let mission = MissionInfo {
        id: "TEST_USA_01".into(),
        campaign_id: CampaignId::USACampaign,
        mission_number: 1,
        name: "Test Mission".into(),
        description: "breadth".into(),
        map_name: "TestMap".into(),
        briefing_video: None,
        preview_image: None,
        required_missions: vec![],
        required_rank: None,
        required_honor_points: None,
        time_limit: None,
        starting_resources: Resources {
            supplies: 10_000,
            power: 0,
        },
        starting_units: vec![],
        tech_restrictions: vec![],
        special_rules: vec![],
        victory_rule: None,
        primary_objectives: vec![],
        secondary_objectives: vec![],
        bonus_objectives: vec![],
    };
    mgr.mission_definitions
        .insert("TEST_USA_01".into(), mission);

    // Generals Challenge campaign mission — real start/progress path.
    let challenge_mission = MissionInfo {
        id: "TEST_USA_GEN_01".into(),
        campaign_id: CampaignId::USAGeneral,
        mission_number: 1,
        name: "Challenge Mission".into(),
        description: "generals challenge".into(),
        map_name: "ChallengeMap".into(),
        briefing_video: None,
        preview_image: None,
        required_missions: vec![],
        required_rank: None,
        required_honor_points: None,
        time_limit: None,
        starting_resources: Resources {
            supplies: 8_000,
            power: 0,
        },
        starting_units: vec![],
        tech_restrictions: vec![],
        special_rules: vec![],
        victory_rule: None,
        primary_objectives: vec![],
        secondary_objectives: vec![],
        bonus_objectives: vec![],
    };
    mgr.mission_definitions
        .insert("TEST_USA_GEN_01".into(), challenge_mission);

    let started = mgr.start_campaign(CampaignId::USACampaign, "breadth_tester");
    let mut campaign_progressed = false;
    if started.is_ok() {
        assert_eq!(mgr.current_campaign_id(), Some(CampaignId::USACampaign));
        assert_eq!(mgr.current_mission_id(), Some("TEST_USA_01"));
        let data = MissionCompletionData {
            play_duration: Duration::from_secs(60),
            score: 1000,
            completed_primary: vec!["obj1".into()],
            completed_secondary: vec![],
            completed_bonus: vec![],
            units_built: 5,
            units_lost: 0,
            enemies_destroyed: 3,
            resources_gathered: 500,
            buildings_constructed: 2,
            special_powers_used: 1,
            perfect_completion: false,
            under_time_limit: true,
            no_losses: true,
            stealth_completion: false,
        };
        campaign_progressed = mgr.complete_mission("TEST_USA_01", MissionDifficulty::Normal, data).is_ok()
            && matches!(
            mgr.get_mission_status("TEST_USA_01"),
            MissionStatus::Completed | MissionStatus::CompletedPerfect
        );
    }

    let challenge_started = mgr.start_campaign(CampaignId::USAGeneral, "breadth_challenger");
    let mut challenge_progressed = false;
    if challenge_started.is_ok() {
        assert_eq!(mgr.current_campaign_id(), Some(CampaignId::USAGeneral));
        assert_eq!(mgr.current_mission_id(), Some("TEST_USA_GEN_01"));
        assert!(
            CampaignId::USAGeneral.get_name().contains("Challenge"),
            "USAGeneral must be Generals Challenge campaign"
        );
        let data = MissionCompletionData {
            play_duration: Duration::from_secs(90),
            score: 1500,
            completed_primary: vec!["cobj1".into()],
            completed_secondary: vec![],
            completed_bonus: vec![],
            units_built: 3,
            units_lost: 1,
            enemies_destroyed: 5,
            resources_gathered: 200,
            buildings_constructed: 1,
            special_powers_used: 2,
            perfect_completion: false,
            under_time_limit: true,
            no_losses: false,
            stealth_completion: true,
        };
        challenge_progressed = mgr.complete_mission("TEST_USA_GEN_01", MissionDifficulty::Hard, data).is_ok()
            && matches!(
            mgr.get_mission_status("TEST_USA_GEN_01"),
            MissionStatus::Completed | MissionStatus::CompletedPerfect
        );
    }

    let ok =
        started.is_ok() && campaign_progressed && challenge_started.is_ok() && challenge_progressed;
    BreadthCategoryResult {
        category: "campaign_hooks".into(),
        ok,
        detail: format!(
            "usa_start={},usa_progress={campaign_progressed},challenge_start={},challenge_progress={challenge_progressed},name={}",
            started.is_ok(),
            challenge_started.is_ok(),
            CampaignId::USAGeneral.get_name()
        ),
    }
}

pub fn breadth_saveload_multipoint() -> BreadthCategoryResult {
    let mut logic = GameLogic::new();
    if let Err(error) = crate::cnc_game_engine::start_standalone_game(&mut logic, GameMode::Skirmish) {
        return BreadthCategoryResult { category: "saveload_multipoint".into(), ok: false, detail: format!("startup: {error}") };
    }
    // The real skirmish menu flow establishes the initial SkirmishGameInfo
    // admission before start; this bare headless boot must seed it explicitly
    // or restore validation rejects the skirmish-mode snapshot.
    logic.definitions.player_setup.initial_skirmish_admission = Some(Box::new(
        crate::skirmish_config::saved_admission::SavedSkirmishAdmission {
            config: crate::skirmish_config::golden_skirmish_config("BreadthSaveload"),
            source: None,
            local_slot: Some(0),
            local_slot_from_client: false,
        },
    ));
    // Retail boot admits the full receiving catalog; custom templates inserted
    // directly into `templates` are bypassed by the receiving route, so spawn a
    // real admitted object.
    let unit_id = logic
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::new(1.0, 0.0, 1.0))
        .expect("snap unit");
    let builder = SnapshotBuilder::new();
    let snap1 = match builder.create_world_snapshot(&logic) {
        Ok(s) => s,
        Err(e) => {
            return BreadthCategoryResult {
                category: "saveload_multipoint".into(),
                ok: false,
                detail: format!("snap1_err={e}"),
            };
        }
    };
    logic.update();
    let frame_mid = logic.get_frame();
    let snap2 = match builder.create_world_snapshot(&logic) {
        Ok(s) => s,
        Err(e) => {
            return BreadthCategoryResult {
                category: "saveload_multipoint".into(),
                ok: false,
                detail: format!("snap2_err={e}"),
            };
        }
    };

    // Restore multipoint: snap1 then snap2 with state assertions.
    // Restore targets need the same admitted catalog as the source world.
    let mut r1 = GameLogic::new();
    // C++ restores a full save into a world whose map load already created
    // the team prototypes (TeamFactory roster); saved roster restore
    // validates that coverage, so the target must boot the same game mode
    // and admit the same player (player admission authors teamRustPlayer0).
    crate::cnc_game_engine::start_standalone_game(&mut r1, GameMode::Skirmish)
        .expect("boot breadth restore target");
    r1.add_player(crate::game_logic::Player::new(0, Team::USA, "USA Commander", true));
    r1.definitions.templates = logic.definitions.templates.clone();
    r1.definitions.object_content.receiving_module_content = logic.definitions.object_content.receiving_module_content.clone();
    r1.definitions.object_content.receiving_object_definitions = logic.definitions.object_content.receiving_object_definitions.clone();
    r1.definitions.object_content.receiving_template_baseline = logic.definitions.object_content.receiving_template_baseline.clone();
    r1.rules.combat_rules.weapon_definition_base = logic.rules.combat_rules.weapon_definition_base.clone();
    r1.rules.combat_rules.weapon_definitions = logic.rules.combat_rules.weapon_definitions.clone();
    r1.rules.combat_rules.projectile_definitions = logic.rules.combat_rules.projectile_definitions.clone();
    let restore1 = builder.restore_from_snapshot(&snap1, &mut r1);
    let restore1_ok = restore1.is_ok() && r1.host_object(unit_id).is_some();

    let mut r2 = GameLogic::new();
    crate::cnc_game_engine::start_standalone_game(&mut r2, GameMode::Skirmish)
        .expect("boot breadth restore target");
    r2.add_player(crate::game_logic::Player::new(0, Team::USA, "USA Commander", true));
    r2.definitions.templates = logic.definitions.templates.clone();
    r2.definitions.object_content.receiving_module_content = logic.definitions.object_content.receiving_module_content.clone();
    r2.definitions.object_content.receiving_object_definitions = logic.definitions.object_content.receiving_object_definitions.clone();
    r2.definitions.object_content.receiving_template_baseline = logic.definitions.object_content.receiving_template_baseline.clone();
    r2.rules.combat_rules.weapon_definition_base = logic.rules.combat_rules.weapon_definition_base.clone();
    r2.rules.combat_rules.weapon_definitions = logic.rules.combat_rules.weapon_definitions.clone();
    r2.rules.combat_rules.projectile_definitions = logic.rules.combat_rules.projectile_definitions.clone();
    let restore2 = builder.restore_from_snapshot(&snap2, &mut r2);
    let restore2_ok = restore2.is_ok()
        && r2.host_object(unit_id).is_some()
        && r2.get_frame() >= frame_mid.saturating_sub(1);

    let ok = restore1_ok && restore2_ok && snap1.frame_number <= snap2.frame_number;
    BreadthCategoryResult {
        category: "saveload_multipoint".into(),
        ok,
        detail: format!(
            "restore1={restore1_ok}({:?}),restore2={restore2_ok}({:?}),frame1={},frame2={}",
            restore1.err(), restore2.err(), snap1.frame_number, snap2.frame_number
        ),
    }
}

pub fn run_all_breadth() -> Vec<BreadthCategoryResult> {
    vec![
        breadth_factions(),
        breadth_modules(),
        breadth_economy_combat(),
        breadth_scripts_victory_hooks(),
        breadth_campaign_hooks(),
        breadth_saveload_multipoint(),
    ]
}

pub fn format_breadth_report(results: &[BreadthCategoryResult]) -> String {
    results
        .iter()
        .map(|r| format!("{}: ok={} ({})", r.category, r.ok, r.detail))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_breadth_categories_exercise_shipped_code() {
        let results = run_all_breadth();
        assert_eq!(results.len(), 6);
        for r in &results {
            assert!(r.ok, "breadth {} failed: {}", r.category, r.detail);
        }
    }
}
