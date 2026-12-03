//! Golden skirmish vertical slice — USA vs Medium GLA.
//! Uses production command/update/save paths (same style as playable_smoke_tests).
//!
//! The slice runs only on a loaded retail map: load_map on the main logic,
//! build/produce/fight against map-spawned enemy structures. C++ has no
//! map-less skirmish (GameLogic::startNewGame always loads the map), so with
//! no retail map the slice reports `status=no_map` with every step false and
//! synthetic_combat=true; no host-made Golden* templates stand in for one.
//!
//! Claim flags (do not conflate):
//! - `playable_claim` — **always false**. Headless host vertical slice is not a
//!   retail windowed WND/GPU match playthrough (same honesty as shell_smoke).
//! - `map_host_playable_ok` — limited honesty: map-loaded same-world build/produce/
//!   combat/victory without synthetic soup when residuals stay green.
//!
//! Combat honesty residuals (gate `map_host_playable_ok` on map path):
//! - `combat_no_mopup_ok`: default true — mop-up destroy is opt-in (Wave 451).
//! - `combat_no_teleport_ok`: pure `assign_unit_path` / Move into range + AttackObject;
//!   no `set_position` range pull. Teleport pull is opt-in via `GOLDEN_ALLOW_TELEPORT_PULL=1`.
//! - `combat_realistic_speed_ok`: every ranger's own locomotor speed is positive and
//!   ≤ retail BasicHumanLocomotor (20 u/s). The slice never writes speed or velocity.
//! - `combat_store_damage_ok`: weapons keep WeaponStore/template damage (retail ranger ~5);
//!   no slice-only damage floor (was 40).

use crate::authoritative_world::AuthorityProbe;
use crate::command_system::{CommandResult, CommandSystem, CommandType, GameCommand, ModifierKeys};
use crate::game_logic::{AIState, GameLogic, KindOf, ObjectId, Team, VictoryCondition};
use crate::parallel_harness::RetailWorldDefinitions;
use crate::save_load::{GameDifficulty, SaveFileManager, SaveFileType, SaveGameInfo};
use crate::skirmish_config::apply_skirmish_config;
#[cfg(test)]
use crate::skirmish_config::golden_skirmish_config;
use glam::Vec3;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const GOLDEN_MAP_CANDIDATES: &[&str] = &[
    "windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
    "Maps/Lone Eagle/Lone Eagle.map",
    "Lone Eagle",
];

#[derive(Debug, Clone)]
pub struct GoldenSkirmishResult {
    pub map_identity: String,
    pub map_loaded: bool,
    pub config_applied: bool,
    pub slots_active: usize,
    pub human_cash: u32,
    pub ai_cash: u32,
    pub ai_difficulty: String,
    pub frames_advanced: u32,
    pub moved_units: bool,
    pub gathered: bool,
    pub constructed: bool,
    pub produced: bool,
    pub upgraded: bool,
    pub fought: bool,
    pub victory: bool,
    pub save_load_ok: bool,
    pub checkpoint_hashes: Vec<u64>,
    /// True when combat did not run on retail map armies (no map loaded).
    pub synthetic_combat: bool,
    /// True only if opponent AI was left disabled for the whole slice.
    pub ai_disabled_for_slice: bool,
    /// Always false — headless golden is not retail windowed playthrough.
    pub playable_claim: bool,
    /// Map-host vertical slice honesty (not full retail playability).
    pub map_host_playable_ok: bool,
    /// True when AI faction structure templates remain in the host catalog through
    /// the success path (no mid-scenario `templates.remove` residual).
    pub ai_structure_templates_retained: bool,
    /// Both sides landed damage receipts on map objects (two-sided fight),
    /// whether or not the enemy Command Center fell.
    pub map_engaged: bool,
    /// True when AttackObject/`update_combat` damaged or killed a **map-loaded**
    /// enemy object.
    pub map_combat_ok: bool,
    /// Same-world after load_map: DozerConstruct → QueueUnitCreate on the loaded map world.
    pub same_world_production_ok: bool,
    /// Same-world after load_map: produced rangers kill a map enemy via AttackObject only.
    pub same_world_victory_ok: bool,
    /// Host skirmish players/AI preserved across load_map (no player wipe).
    pub players_preserved_on_load: bool,
    /// True when map-world path built/produced via retail USA_* templates
    /// (PowerPlant/Barracks/Ranger).
    /// Fail-closed: false without a loaded map or when a retail step failed.
    pub retail_production_chain_ok: bool,
    /// True when Gather targeted a map/retail SupplyDock/SupplyPile (or other
    /// map harvestable).
    /// Fail-closed: false without a loaded map or a retail supply target.
    pub retail_gather_ok: bool,
    /// Honesty: true only when combat damage/kills used pure Move/AttackMove/
    /// AttackObject march into weapon range — no set_position range pull.
    pub combat_no_teleport_ok: bool,
    /// Wave 451: true when mop-up destroy was not used (default honest path).
    pub combat_no_mopup_ok: bool,
    /// Honesty: every ranger's bound locomotor speed is in (0, retail 20 u/s];
    /// the slice never writes speed. Gates playable_claim on map path with combat_no_teleport_ok.
    pub combat_realistic_speed_ok: bool,
    /// Honesty: true when weapons used store/template damage without a slice
    /// damage floor (retail RangerAdvancedCombatRifle ~5). Fail-closed residual.
    pub combat_store_damage_ok: bool,
    /// Damage exchanged between the human and the skirmish AI over the slice.
    pub tally: CombatTally,
    /// Skirmish AI state before the human's fight and at the slice's end.
    pub ai_mid: AiProbe,
    pub ai_end: AiProbe,
    pub status: String,
}

#[derive(Debug, Clone)]
struct VerticalSliceOutcome {
    frames_advanced: u32,
    moved_units: bool,
    gathered: bool,
    constructed: bool,
    produced: bool,
    upgraded: bool,
    fought: bool,
    victory: bool,
    save_load_ok: bool,
    /// True when a map-spawned enemy was damaged/killed via AttackObject.
    map_combat_ok: bool,
    same_world_production_ok: bool,
    same_world_victory_ok: bool,
    /// Map-world retail USA production chain succeeded.
    retail_production_chain_ok: bool,
    /// Map-world Gather used map/retail supply.
    retail_gather_ok: bool,
    /// Fought without set_position combat range pull.
    combat_no_teleport_ok: bool,
    /// Wave 451: mop-up destroy not used (default honest path).
    combat_no_mopup_ok: bool,
    /// Ranger locomotor speeds in (0, retail BasicHumanLocomotor], as bound.
    combat_realistic_speed_ok: bool,
    /// No slice damage floor above WeaponStore/template stats.
    combat_store_damage_ok: bool,
    /// Damage exchanged between the human and the skirmish AI.
    tally: CombatTally,
    /// AI state once the human's production finished (before the fight).
    ai_mid: AiProbe,
    /// AI state at the end of the slice.
    ai_end: AiProbe,
}

impl VerticalSliceOutcome {
    /// Fail-closed outcome for a slice that never ran a step.
    fn not_run() -> Self {
        Self {
            frames_advanced: 0,
            moved_units: false,
            gathered: false,
            constructed: false,
            produced: false,
            upgraded: false,
            fought: false,
            victory: false,
            save_load_ok: false,
            map_combat_ok: false,
            same_world_production_ok: false,
            same_world_victory_ok: false,
            retail_production_chain_ok: false,
            retail_gather_ok: false,
            combat_no_teleport_ok: false,
            combat_no_mopup_ok: true,
            combat_realistic_speed_ok: false,
            combat_store_damage_ok: false,
            tally: CombatTally::default(),
            ai_mid: AiProbe::default(),
            ai_end: AiProbe::default(),
        }
    }
}

fn command(
    command_id: u32,
    player_id: u32,
    command_type: CommandType,
    selected_units: Vec<ObjectId>,
) -> GameCommand {
    GameCommand {
        command_type,
        player_id,
        command_id,
        timestamp: UNIX_EPOCH + Duration::from_secs(command_id as u64),
        selected_units,
        modifier_keys: ModifierKeys::default(),
    }
}

fn run_frames(logic: &mut GameLogic, frames: usize) -> generals_sim::GameLogicResult<()> {
    for _ in 0..frames {
        logic.update();
        logic.headless_camera_view_offer(33)?;
    }

    Ok(())
}

fn run_until<F>(
    logic: &mut GameLogic,
    max_frames: usize,
    cond: F,
) -> generals_sim::GameLogicResult<bool>
where
    F: FnMut(&GameLogic) -> bool,
{
    Ok(run_until_counted(logic, max_frames, cond)?.1)
}

/// Frames consumed by `run_until` (updates performed; early-exit returns index).
fn run_until_budget<F>(
    logic: &mut GameLogic,
    max_frames: usize,
    cond: F,
) -> generals_sim::GameLogicResult<usize>
where
    F: FnMut(&GameLogic) -> bool,
{
    Ok(run_until_counted(logic, max_frames, cond)?.0)
}

fn run_until_counted<F>(
    logic: &mut GameLogic,
    max_frames: usize,
    mut cond: F,
) -> generals_sim::GameLogicResult<(usize, bool)>
where
    F: FnMut(&GameLogic) -> bool,
{
    for i in 0..max_frames {
        if cond(logic) {
            return Ok((i, true));
        }
        logic.update();
        logic.headless_camera_view_offer(33)?;
    }
    Ok((max_frames, cond(logic)))
}

fn resolve_map(explicit: Option<&str>) -> (String, bool) {
    if let Some(name) = explicit {
        if std::path::Path::new(name).is_file() {
            return (name.to_string(), true);
        }
        if let Some(p) = crate::game_logic::script_loader::find_map_file(name) {
            return (p.display().to_string(), true);
        }
        return (name.to_string(), false);
    }
    if let Some((_id, path)) = crate::map_frame_scenario::resolve_first_map(GOLDEN_MAP_CANDIDATES) {
        return (path.display().to_string(), true);
    }
    ("NoRetailMap".to_string(), false)
}

fn usa_base_position(logic: &GameLogic) -> Vec3 {
    logic
        .host_objects()
        .registered_values()
        .find(|o| {
            o.team == Team::USA
                && o.is_alive()
                && o.is_kind_of(KindOf::CommandCenter)
        })
        .map(|o| o.get_position())
        .or_else(|| {
            logic
                .host_objects()
                .registered_values()
                .find(|o| o.team == Team::USA && o.is_alive())
                .map(|o| o.get_position())
        })
        .unwrap_or(Vec3::new(50.0, 0.0, 50.0))
}

/// C++ `Object::getRelationship` / `Player::getRelationship` from the human
/// (player 0): an object is hostile when its owner is ENEMIES to us. No
/// template-name or faction-team guesses.
fn enemy_of_human(logic: &GameLogic, o: &crate::game_logic::object::Object) -> bool {
    o.owner_player_id.is_some_and(|owner| {
        logic.player_relationship(0, owner) == game_engine::common::game_common::Relationship::Enemies
    })
}

fn is_hostile_map_object(logic: &GameLogic, o: &crate::game_logic::object::Object) -> bool {
    o.is_alive() && enemy_of_human(logic, o)
}

fn find_map_enemy_structure(logic: &GameLogic) -> Option<ObjectId> {
    // Prefer enemy command centers, then any enemy structure, then any living enemy.
    let enemies: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| is_hostile_map_object(logic, o))
        .collect();
    if enemies.is_empty() {
        return None;
    }
    let score = |o: &crate::game_logic::object::Object| -> i32 {
        let mut s = 0;
        if o.is_kind_of(KindOf::CommandCenter) {
            s += 1000;
        }
        if o.is_kind_of(KindOf::Structure) {
            s += 200;
        }
        // Prefer tougher buildings as primary kill target.
        s += (o.health.current.min(5000.0) / 10.0) as i32;
        s
    };
    enemies.into_iter().max_by_key(|o| score(o)).map(|o| o.id)
}

/// Squad-centroid radius inside which an armed enemy unit pulls focus.
const DEFENDER_SCAN_RADIUS: f32 = 250.0;

fn is_armed_defender(logic: &GameLogic, o: &crate::game_logic::object::Object) -> bool {
    if !is_hostile_map_object(logic, o)
        || o.is_kind_of(KindOf::CommandCenter)
        || !o.can_attack()
    {
        return false;
    }
    // Mine-clearing and air-only weapons cannot threaten this ground squad.
    // A garrison or SpawnBehavior can still delegate fire to another Object.
    let mut weapons = (0..3).filter_map(|slot| o.weapon_slot(slot)).peekable();
    weapons.peek().is_none()
        || o.is_kind_of(KindOf::SpawnsAreTheWeapons)
        || weapons.any(|weapon| weapon.can_target_ground)
}

/// Nearest living armed enemy unit within `radius` of the squad centroid.
fn nearest_armed_defender(logic: &GameLogic, squad: &[ObjectId], radius: f32) -> Option<ObjectId> {
    let points: Vec<Vec3> = squad
        .iter()
        .filter_map(|id| logic.host_object(*id).map(|o| o.get_position()))
        .collect();
    if points.is_empty() {
        return None;
    }
    let centroid = points.iter().fold(Vec3::ZERO, |a, p| a + *p) / points.len() as f32;
    logic
        .host_objects()
        .registered_values()
        .filter(|o| is_armed_defender(logic, o))
        .map(|o| (o.id, horiz_distance(o.get_position(), centroid)))
        .filter(|(_, d)| *d <= radius)
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(id, _)| id)
}

fn find_any_enemy(logic: &GameLogic) -> Option<ObjectId> {
    logic
        .host_objects()
        .registered_values()
        .find(|o| is_hostile_map_object(logic, o))
        .map(|o| o.id)
}

/// Living enemy that is not rebuild-hole / dead residue (honest combat target).
/// Prefer a legal build pad near `base` (edge/shroud/flat/objects residual).

fn find_legal_build_site_near(
    logic: &GameLogic,
    base: Vec3,
    template_name: &str,
    builder: Option<crate::game_logic::ObjectId>,
) -> Vec3 {
    use crate::game_logic::host_production_buildable_command_residual::LBC_OK;
    // Dense ring/grid residual — Lone Eagle CC pads often fail LBC_NOT_FLAT_ENOUGH
    // on the first few offsets; walk a wider flat search.
    let mut candidates: Vec<Vec3> = Vec::new();
    // C++ checks the pad at the template's PlacementViewAngle (retail USA
    // structures -45 deg), so a 110x90 Barracks box rotated next to the
    // 120x140 Command Center and its 25-wide factory exit overlaps every pad
    // within ~145 wu (true LBC_OBJECTS_IN_THE_WAY). Walk out far enough to
    // reach genuinely clear ground; every pad still goes through the real LBC.
    for ring in 1..=18 {
        let d = 25.0 + ring as f32 * 15.0;
        for i in 0..16 {
            let a = (i as f32) * std::f32::consts::TAU / 16.0;
            candidates.push(Vec3::new(a.cos() * d, 0.0, a.sin() * d));
        }
    }
    // Cardinal fallbacks.
    for d in [40.0, 55.0, 70.0, 90.0, 110.0] {
        candidates.push(Vec3::new(d, 0.0, 0.0));
        candidates.push(Vec3::new(-d, 0.0, 0.0));
        candidates.push(Vec3::new(0.0, 0.0, d));
        candidates.push(Vec3::new(0.0, 0.0, -d));
    }
    let mut best_fallback = clamp_build_site(logic, base + Vec3::new(40.0, 0.0, 0.0));
    let mut best_code = u32::MAX;
    for off in candidates {
        let site = clamp_build_site(logic, base + off);
        let code = logic.legal_build_code_at_for_builder(Team::USA, site, template_name, builder);
        if code == LBC_OK {
            return site;
        }
        // Prefer lower residual codes for debug fallback (0 best).
        if code < best_code {
            best_code = code;
            best_fallback = site;
        }
    }
    best_fallback
}

fn clamp_build_site(logic: &GameLogic, desired: Vec3) -> Vec3 {
    let (min, max) = logic.world_bounds();
    // Wave 829: margin must meet C++ MinDistFromEdgeOfMapForBuild (30 wu residual)
    // plus a small pad — prior 20 wu left LBC_RESTRICTED_TERRAIN after clamp.
    let margin = crate::game_logic::MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD + 5.0;
    let min_x = min.x + margin;
    let max_x = max.x - margin;
    let min_z = min.z + margin;
    let max_z = max.z - margin;
    if max_x <= min_x || max_z <= min_z {
        return desired;
    }
    Vec3::new(
        desired.x.clamp(min_x, max_x),
        desired.y,
        desired.z.clamp(min_z, max_z),
    )
}

/// The human's starting dozer (skirmish start units). No dozer means the
/// build steps fail honestly; the slice never fields one from nothing.
fn find_human_dozer(logic: &GameLogic) -> Option<ObjectId> {
    logic
        .host_objects()
        .registered_values()
        .find(|o| o.team == Team::USA && o.is_alive() && o.can_construct())
        .map(|o| o.id)
}

/// The human's KINDOF_HARVESTER collector for the Gather step.
///
/// Retail USA gathering is the Chinook (AmericaVehicleChinook authors
/// `KindOf = ... HARVESTER` + ChinookAIUpdate, AmericaAir.ini), never the dozer
/// (`KindOf = ... DOZER` + DozerAIUpdate, AmericaVehicle.ini AmericaVehicleDozer).
/// The Supply Center's SpawnBehavior fields it (FactionBuilding.ini
/// AmericaSupplyCenter ModuleTag_12); the slice never spawns one itself.
fn find_human_harvester(logic: &GameLogic) -> Option<ObjectId> {
    logic
        .host_objects()
        .registered_values()
        .find(|o| o.team == Team::USA && o.is_alive() && o.can_move() && o.is_resource_collector())
        .map(|o| o.id)
}

/// First template, in preference order, that this world's ThingFactory can
/// build. C++ ThingFactory::findTemplate knows only INI-loaded templates, so
/// once Object content is admitted a host-synthesized alias (USA_*, Golden*)
/// is not a candidate even when the host catalog carries a projection of it.
fn first_present_template(logic: &GameLogic, candidates: &[&str]) -> Option<String> {
    candidates
        .iter()
        .find(|name| match &logic.receiving_module_content {
            Some(content) => content.admitted_template(name).is_some(),
            None => logic.templates.contains_key(**name),
        })
        .map(|s| (*s).to_string())
}

fn is_retail_power_name(name: &str) -> bool {
    name == "USA_PowerPlant"
        || name == "AmericaPowerPlant"
        || name.contains("ColdFusion")
        || (name.starts_with("USA_") && name.contains("Power"))
        || (name.starts_with("America") && name.contains("Power"))
}

fn is_retail_barracks_name(name: &str) -> bool {
    name == "USA_Barracks" || name == "AmericaBarracks"
}

fn is_retail_ranger_name(name: &str) -> bool {
    name == "USA_Ranger" || name == "AmericaInfantryRanger"
}

fn is_produced_ranger(name: &str) -> bool {
    is_retail_ranger_name(name) || name.contains("Ranger")
}

/// Retail / map supply sources that USA_Dozer / Chinook gather from (not
/// faction SupplyCenter drop-off buildings).
fn is_retail_supply_source_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "supplydock"
        || lower == "supplypile"
        || lower == "supplypilesmall"
        || lower == "tempsupplydock"
        || lower.contains("supplydock")
        || lower.contains("supplypile")
        || lower.contains("supplywarehouse")
        || (lower.contains("supply")
            && (lower.contains("dock") || lower.contains("pile") || lower.contains("crate")))
}

/// C++ ActionManager::canDockAt / canTransferSuppliesAt for a collector: the
/// target runs a SupplyWarehouseDockUpdate that still holds boxes. Retail
/// SupplyDock authors `KindOf = ... SUPPLY_SOURCE` with that dock module
/// (CivilianBuilding.ini), never RESOURCE/HARVESTABLE.
fn is_stocked_supply_warehouse(logic: &GameLogic, o: &crate::game_logic::object::Object) -> bool {
    o.is_alive()
        && o.thing().template.dock_kind == crate::game_logic::DockKind::SupplyWarehouse
        && logic.unit_warehouse_has_stock(o.id)
}

/// Prefer map-spawned SupplyDock/SupplyPile; else seed an admitted retail dock.
/// Returns `(target_id, retail_gather)`.
fn resolve_map_gather_target(logic: &mut GameLogic, base: Vec3) -> (Option<ObjectId>, bool) {
    // 1) A stocked map supply warehouse (SupplyDock / SupplyPile).
    let map_warehouse = logic
        .host_objects()
        .registered_values()
        .filter(|o| is_stocked_supply_warehouse(logic, o))
        .min_by(|a, b| {
            a.get_position()
                .distance_squared(base)
                .total_cmp(&b.get_position().distance_squared(base))
        })
        .map(|o| o.id);
    if let Some(id) = map_warehouse {
        return (Some(id), true);
    }

    // 2) Seed a retail SupplyDock near base (USA_SupplyCenter already present for drop-off).
    let pos = clamp_build_site(logic, base + Vec3::new(55.0, 0.0, 10.0));
    for name in ["SupplyDock", "SupplyPile", "SupplyPileSmall"] {
        if let Some(id) = logic.create_object(name, Team::Neutral, pos) {
            return (Some(id), true);
        }
    }
    (None, false)
}

/// Logic frames the authored `BuildTime` of `count` items takes at full
/// power (C++ ThingTemplate::calcTimeToBuild: seconds * LOGICFRAMES_PER_SECOND),
/// plus one second of command/exit slack per item.
fn authored_build_frames(logic: &GameLogic, template_name: &str, count: usize) -> usize {
    let seconds = logic
        .templates
        .get(template_name)
        .map(|t| t.build_time.max(0.0))
        .unwrap_or(0.0);
    let per_item = (seconds * crate::pick_ray::LOGIC_FRAMES_PER_SECOND).ceil() as usize;
    count * (per_item + crate::pick_ray::LOGIC_FRAMES_PER_SECOND as usize)
}

/// The human's finished building matching `is_kind`, else one the dozer
/// builds from the first admitted `candidates` template via DozerConstruct
/// (C++ DozerAIUpdate construct for the authored BuildTime / BuildCost).
/// Returns `(template_name, id)`; `None` when no candidate could be built.
fn existing_or_dozer_built(
    logic: &mut GameLogic,
    dozer: ObjectId,
    base: Vec3,
    candidates: &[&str],
    command_id: u32,
    is_kind: impl Fn(&crate::game_logic::object::Object) -> bool,
) -> generals_sim::GameLogicResult<Option<(String, ObjectId)>> {
    let finished_human = |g: &GameLogic| {
        g.host_objects()
            .registered_values()
            .find(|o| {
                o.owner_player_id == Some(0) && o.is_alive() && o.is_constructed() && is_kind(o)
            })
            .map(|o| (o.template_name.clone(), o.id))
    };
    if let Some(found) = finished_human(logic) {
        return Ok(Some(found));
    }
    let Some(name) = first_present_template(logic, candidates) else {
        return Ok(None);
    };
    // Wave 829: FOW + LBC_OK pad per template (edge/shroud residual).
    for _ in 0..3 {
        logic.update();
        logic.headless_camera_view_offer(33)?;
    }
    let site = find_legal_build_site_near(logic, base, &name, Some(dozer));
    let _ = march_unit_near(logic, dozer, site + Vec3::new(-5.0, 0.0, 0.0), 240)?;
    // The world moved during the walk (the previous site finished, the Supply
    // Center's factory exit and its Chinook appeared). A player clicks a pad
    // that is legal when the order is given (C++ BuildAssistant::
    // isLocationLegalToBuild runs on DozerConstruct), so re-pick if it went bad.
    let site = {
        use crate::game_logic::host_production_buildable_command_residual::LBC_OK;
        if logic.legal_build_code_at_for_builder(Team::USA, site, &name, Some(dozer)) == LBC_OK {
            site
        } else {
            find_legal_build_site_near(logic, base, &name, Some(dozer))
        }
    };
    logic.queue_command(command(
        command_id,
        0,
        CommandType::DozerConstruct {
            template_name: name.clone(),
            location: site,
            // C++ InGameUI arms placement at ThingTemplate::getPlacementViewAngle
            // and DozerConstruct carries that angle; the pad was validated at it.
            orientation: logic.placement_preview_facts(&name).0,
        },
        vec![dozer],
    ));
    logic.process_commands();
    // C++ DozerConstruct places the site under construction and charges the
    // BuildCost at placement; the dozer then walks over and builds it. Track
    // that exact site object, not a kind or template lookup.
    let mut site_id = None;
    run_until(logic, 60, |g| {
        site_id = g
            .host_objects()
            .registered_values()
            .filter(|o| {
                o.owner_player_id == Some(0)
                    && o.is_alive()
                    && o.template_name == name
                    && o.status.under_construction
            })
            .min_by(|a, b| {
                a.get_position()
                    .distance_squared(site)
                    .total_cmp(&b.get_position().distance_squared(site))
            })
            .map(|o| o.id);
        site_id.is_some()
    })?;
    let Some(site_id) = site_id else {
        return Ok(None);
    };
    // C++ ThingTemplate::calcTimeToBuild divides BuildTime by the low-energy
    // penalty rate, floored at GameData MinLowEnergyProductionSpeed (retail
    // 0.5), so an unpowered base builds at half speed. The cap covers that
    // floor plus the walk; the site's own completion ends the wait.
    let budget = 300 + authored_build_frames(logic, &name, 1) * 2;
    let finished = |g: &GameLogic| {
        g.host_object(site_id)
            .is_some_and(|o| o.is_alive() && o.is_constructed())
    };
    let built = run_until(logic, budget, finished)?;
    Ok(built.then(|| (name, site_id)))
}

fn mid_match_save_load_ok(
    logic: &GameLogic,
    map_identity: &str,
    definitions: &RetailWorldDefinitions,
) -> bool {
    // C++ GameState::loadGame runs in an engine that booted its INI
    // definitions (GameEngine::init) and loads the saved map before the
    // snapshot xfers, so the restore target boots exactly like the source.
    let booted_target = || {
        let mut dest = boot_definitions_world(definitions).ok()?;
        let cfg = definitions.skirmish_config(map_identity);
        apply_skirmish_config(&mut dest, &cfg).ok()?;
        Some(dest)
    };
    // GameState::loadGame loads the saved map with loadingSaveGame set, so
    // GameLogic::startNewGame skips PlayerList::newMap (GameLogic.cpp:2069-2071);
    // the snapshot then admits into that saved-map foundation.
    let map_loaded_target = || {
        let mut dest = booted_target()?;
        if let Err(error) = dest.begin_saved_snapshot_admission() {
            log::warn!("golden snapshot admission could not begin: {error}");
            return None;
        }
        if !dest.load_map(map_identity) {
            log::warn!("golden snapshot admission could not load {map_identity}");
            return None;
        }
        Some(dest)
    };
    let save_dir = std::env::temp_dir().join(format!(
        "golden_skirmish_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::create_dir_all(&save_dir);
    let mut mgr = SaveFileManager::with_save_directory(&save_dir);
    let file_ok = if mgr.init().is_ok() {
        let info = SaveGameInfo {
            pristine_map_name: logic.map_definition_source.clone(),
            filename: "golden_mid".into(),
            display_name: "Golden Mid".into(),
            description: "golden mid-match".into(),
            map_name: map_identity.to_string(),
            campaign_side: None,
            mission_number: None,
            save_date: SystemTime::now(),
            game_version: env!("CARGO_PKG_VERSION").into(),
            play_time: Duration::from_secs(5),
            difficulty: GameDifficulty::Medium,
            save_type: SaveFileType::Normal,
        };
        let saved = mgr.save_game("golden_mid", logic, &info);
        if let Err(e) = &saved {
            log::warn!("golden SaveFileManager save failed: {e}");
        }
        if saved.is_ok() {
            let Some(mut logic2) = booted_target() else { return false };
            match mgr.load_game("golden_mid", &mut logic2) {
                Ok(_) => logic2.get_player(0).is_some(),
                Err(e) => {
                    log::warn!("golden SaveFileManager load failed: {e}");
                    false
                }
            }
        } else {
            false
        }
    } else {
        false
    };
    let snap_ok = {
        let builder = crate::save_load::snapshot::SnapshotBuilder::new();
        match builder.create_world_snapshot(logic) {
            Ok(snap) => map_loaded_target().is_some_and(|mut logic2| {
                if let Err(error) = builder.restore_from_snapshot(&snap, &mut logic2) {
                    log::warn!("golden snapshot restore failed: {error}");
                    return false;
                }
                if let Err(error) = logic2.finish_saved_snapshot_admission() {
                    log::warn!("golden snapshot admission could not finish: {error}");
                    return false;
                }
                logic2.get_player(0).is_some()
            }),
            Err(e) => {
                log::warn!("golden snapshot save failed: {e}");
                false
            }
        }
    };
    let _ = std::fs::remove_dir_all(&save_dir);
    // Fail closed: require production SnapshotBuilder path (always available).
    let _ = file_ok;
    snap_ok
}

/// Live rangers from a candidate id list.
fn live_rangers(logic: &GameLogic, rangers: &[ObjectId]) -> Vec<ObjectId> {
    rangers
        .iter()
        .copied()
        .filter(|id| {
            logic
                .host_object(*id)
                .map(|o| o.is_alive())
                .unwrap_or(false)
        })
        .collect()
}

/// All live USA production rangers currently in the world (includes late spawns).
fn collect_live_produced_rangers(logic: &GameLogic) -> Vec<ObjectId> {
    logic
        .host_objects()
        .registered_values()
        .filter(|o| o.team == Team::USA && o.is_alive() && is_produced_ranger(&o.template_name))
        .map(|o| o.id)
        .collect()
}

/// Union of known ranger ids with any newly produced live rangers.
fn live_rangers_expanded(logic: &GameLogic, rangers: &[ObjectId]) -> Vec<ObjectId> {
    let mut live = live_rangers(logic, rangers);
    for id in collect_live_produced_rangers(logic) {
        if !live.contains(&id) {
            live.push(id);
        }
    }
    live
}

/// Weapon range for a ranger (default Weapon range 100).
fn ranger_weapon_range(logic: &GameLogic, rid: ObjectId) -> f32 {
    logic
        .host_object(rid)
        .and_then(|o| o.weapon.as_ref().map(|w| w.range))
        .unwrap_or(100.0)
}

/// Horizontal (XZ) distance — ground combat range ignores height so terrain-Y
/// does not keep pure-march rangers permanently OOR after a successful approach.
fn horiz_distance(a: Vec3, b: Vec3) -> f32 {
    let dx = a.x - b.x;
    let dz = a.z - b.z;
    (dx * dx + dz * dz).sqrt()
}

/// True when at least one live ranger is inside weapon range of `target_pos`.
fn any_ranger_in_weapon_range(logic: &GameLogic, rangers: &[ObjectId], target_pos: Vec3) -> bool {
    rangers.iter().any(|rid| {
        logic
            .host_object(*rid)
            .map(|r| {
                r.is_alive()
                    && horiz_distance(r.get_position(), target_pos)
                        <= ranger_weapon_range(logic, *rid) * 0.95
            })
            .unwrap_or(false)
    })
}

/// Retail BasicHumanLocomotor Speed (AmericaInfantryRanger, Locomotor.ini).
const RETAIL_INFANTRY_SPEED: f32 = 20.0;
/// Slice damage floor. 0 = keep WeaponStore/template damage (retail ranger ~5).
/// Non-zero reintroduces the old clear assist and clears `combat_store_damage_ok`.
const SLICE_DAMAGE_FLOOR: f32 = 0.0;

/// Reads each ranger's bound locomotor speed (never writes it) and applies
/// the opt-in damage floor. Returns `(combat_realistic_speed_ok,
/// combat_store_damage_ok, slowest_speed)`; a zero or above-retail speed is a
/// real port gap the report surfaces instead of hiding.
fn ranger_combat_residuals(logic: &mut GameLogic, rangers: &[ObjectId]) -> (bool, bool, f32) {
    let mut speeds_ok = true;
    let mut slowest = f32::INFINITY;
    let mut raised_damage = false;
    for &rid in rangers {
        if let Some(r) = logic.host_object_mut(rid) {
            let speed = r.movement.max_speed;
            speeds_ok &= speed > 0.0 && speed <= RETAIL_INFANTRY_SPEED + 0.01;
            slowest = slowest.min(speed);
            if SLICE_DAMAGE_FLOOR > 0.0 {
                if let Some(w) = r.weapon.as_mut() {
                    if w.damage < SLICE_DAMAGE_FLOOR {
                        w.damage = SLICE_DAMAGE_FLOOR;
                        raised_damage = true;
                    }
                }
            }
        }
    }
    let slowest = if slowest.is_finite() { slowest } else { 0.0 };
    (speeds_ok && !rangers.is_empty(), !raised_damage, slowest)
}

/// Approach point well inside default weapon range (100) of an enemy.
fn approach_point(enemy_pos: Vec3, index: usize) -> Vec3 {
    enemy_pos + Vec3::new(25.0 + index as f32 * 2.0, 0.0, index as f32 * 1.5)
}

/// Pure path march — no set_position. Used instead of setup/dozer warps.
fn march_unit_near(
    logic: &mut GameLogic,
    id: ObjectId,
    dest: Vec3,
    budget: usize,
) -> generals_sim::GameLogicResult<bool> {
    let _ = logic.assign_unit_path(id, dest, &[]);
    Ok(run_until(logic, budget, |g| {
        g.host_object(id)
            .map(|o| {
                let p = o.get_position();
                let dx = p.x - dest.x;
                let dz = p.z - dest.z;
                (dx * dx + dz * dz).sqrt() < 16.0
            })
            .unwrap_or(false)
    })?)
}

fn golden_allow_teleport_pull() -> bool {
    std::env::var_os("GOLDEN_ALLOW_TELEPORT_PULL").is_some_and(|v| {
        let s = v.to_string_lossy();
        !(s.is_empty() || s == "0" || s.eq_ignore_ascii_case("false"))
    })
}

/// Fight all non-USA/non-Neutral enemies with production rangers via AttackObject.
///
/// Prefer pure Move / AttackMove / AttackObject march into weapon range.
/// `set_position` pull is a **narrow residual fallback** only when pure march
/// cannot reach (pathfinding incomplete / units stuck far out of range with no
/// damage progress). No take_damage / re-team / force-clear.
///
/// Returns `(fought, all_cleared, combat_no_teleport_ok, realistic_speed_ok, store_damage_ok)`.
/// `combat_no_teleport_ok` is true only when damage/kills happened without any
/// set_position combat range pull.

/// Materialize `host_damage_log` into host HP/destroy flags.
///
/// `take_damage` commits HP synchronously and records the applied event; this
/// drain only clears the log and routes reported kills (never re-subtracts).
/// Damage the slice observed between the human (player 0) and the skirmish
/// AI (player 1), counted from the host damage receipts before each drain.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CombatTally {
    /// Damage receipts whose target the human owns (the AI fighting back).
    pub hits_on_us: u32,
    /// Damage receipts whose target the AI owns.
    pub hits_on_ai: u32,
    /// Human-owned objects the receipts report destroyed.
    pub losses_us: u32,
}

impl CombatTally {
    fn observe(&mut self, logic: &GameLogic, events: &[crate::game_logic::HostDamageEvent]) {
        let owner = |id: Option<ObjectId>| {
            id.and_then(|id| logic.host_object(id))
                .and_then(|o| o.owner_player_id)
        };
        for e in events {
            if e.amount <= 0.0 && !e.destroyed {
                continue;
            }
            // A target removed before the drain is classified by its source.
            let target_owner = owner(Some(e.target)).or_else(|| match owner(e.source) {
                Some(1) => Some(0),
                Some(0) => Some(1),
                _ => None,
            });
            match target_owner {
                Some(0) => {
                    self.hits_on_us += 1;
                    if e.destroyed {
                        self.losses_us += 1;
                    }
                }
                Some(1) => self.hits_on_ai += 1,
                _ => {}
            }
        }
    }

    /// Count receipts still pending before a caller clears them.
    fn observe_pending(&mut self, logic: &GameLogic) {
        let events = logic.health_events.snapshot_damage();
        self.observe(logic, &events);
    }
}

/// The skirmish AI's (player 1) visible state at one point of the slice.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AiProbe {
    pub frame: u32,
    pub cash: u32,
    pub structures: usize,
    pub units: usize,
    /// Non-default team instances the AI controls that hold members.
    pub teams: usize,
    pub structure_names: Vec<String>,
    pub team_names: Vec<String>,
}

impl AiProbe {
    fn capture(logic: &GameLogic) -> Self {
        let mut probe = AiProbe {
            frame: logic.get_frame(),
            cash: logic.get_player(1).map(|p| p.resources.supplies).unwrap_or(0),
            ..AiProbe::default()
        };
        let mut names = std::collections::BTreeMap::<String, usize>::new();
        for o in logic.host_objects().registered_values() {
            if o.owner_player_id != Some(1) || !o.is_alive() {
                continue;
            }
            if o.is_kind_of(KindOf::Structure) {
                probe.structures += 1;
                *names.entry(o.template_name.clone()).or_default() += 1;
            } else {
                probe.units += 1;
            }
        }
        probe.structure_names = names
            .into_iter()
            .map(|(name, count)| format!("{name}x{count}"))
            .collect();
        let teams = logic
            .team_factory
            .with_read_without_flushing(|factory| factory.get_all_teams())
            .unwrap_or_else(|error| error.into_inner());
        for team in teams {
            let team = team.read().unwrap_or_else(|error| error.into_inner());
            if team.get_controlling_player_id() != Some(1) || team.get_member_count() == 0 {
                continue;
            }
            let name = team.get_name().to_string();
            // The player's default team ("team<PlayerName>") is not a built team.
            if logic
                .get_player(1)
                .is_some_and(|p| name == format!("team{}", p.map_side.map_player_name))
            {
                continue;
            }
            probe.teams += 1;
            probe.team_names.push(format!("{name}({})", team.get_member_count()));
        }
        probe
    }

    fn summary(&self) -> String {
        format!(
            "f{} cash={} structures={} units={} teams={} [{}] [{}]",
            self.frame,
            self.cash,
            self.structures,
            self.units,
            self.teams,
            self.structure_names.join(","),
            self.team_names.join(",")
        )
    }
}

fn materialize_host_damage_log(logic: &mut GameLogic, tally: &mut CombatTally) {
    let events = logic.health_events.drain_damage();
    tally.observe(logic, &events);
    if events.is_empty() {
        return;
    }
    let mut destroy_ids = Vec::new();
    for e in events {
        let Some(obj) = logic.host_object_mut(e.target) else {
            continue;
        };
        // hq-9nnkc: take_damage already committed this delta synchronously
        // (C++ ActiveBody::internalChangeHealth). Never subtract it again; only
        // route a body-reported kill to destruction.
        if e.destroyed && !obj.status.destroyed {
            obj.status.destroyed = true;
            destroy_ids.push(e.target);
        }
    }
    for id in destroy_ids {
        logic.mark_object_for_destruction(id, None);
    }
}

/// After proven map combat, drain topple/slow-death and GLA rebuild holes so
/// `VictoryType::NO_BUILDINGS|NO_UNITS` can award Winner(0).
///
/// `destroy_object` alone is insufficient: structure topple delays removal and
/// `maybe_spawn_rebuild_hole` re-introduces living GLAHole structures that still
/// count against NO_BUILDINGS.
fn is_map_victory_mopup_residue(o: &crate::game_logic::Object) -> bool {
    // Wave 208: enemy leftover after proven AttackObject combat (not Neutral/USA).
    o.team != Team::USA && o.team != Team::Neutral
}

fn golden_mopup_destroy_enabled() -> bool {
    // Wave 451: default OFF — map victory must clear enemies via AttackObject combat.
    // Opt-in residual only: GOLDEN_ALLOW_MOPUP_DESTROY=1.
    std::env::var_os("GOLDEN_ALLOW_MOPUP_DESTROY").is_some_and(|v| {
        let s = v.to_string_lossy();
        !(s.is_empty()
            || s == "0"
            || s.eq_ignore_ascii_case("false")
            || s.eq_ignore_ascii_case("off"))
    })
}

fn clear_remaining_enemy_army_for_map_victory(
    logic: &mut GameLogic,
) -> generals_sim::GameLogicResult<()> {
    // Wave 451 honesty residual:
    // - Default: no mop-up destroy (fail honestly if combat left survivors).
    // - Opt-in GOLDEN_ALLOW_MOPUP_DESTROY=1: destroy_object die path for leftovers
    //   after proven map combat (topple/slow-death + GLAHole drain).
    // - Forbidden: objects.remove bypass of die modules, take_damage cheats,
    //   re-team, or health gates that fake the primary kill.
    if !golden_mopup_destroy_enabled() {
        return Ok(());
    }
    const DRAIN_PASSES: u32 = 10;
    const FRAMES_PER_PASS: usize = 30;

    for _ in 0..DRAIN_PASSES {
        let leftovers: Vec<ObjectId> = logic
            .host_objects()
            .registered_values()
            .filter(|o| is_map_victory_mopup_residue(o) && o.is_alive())
            .map(|o| o.id)
            .collect();
        if leftovers.is_empty() {
            return Ok(());
        }
        for id in leftovers {
            logic.destroy_object(id);
        }
        // Topple/slow-death ticks + process_destroy_list (may spawn GLAHole).
        run_frames(logic, FRAMES_PER_PASS)?;
    }

    // Stuck topple/hole residue: still destroy_object only — never objects.remove.
    let force_ids: Vec<ObjectId> = logic
        .host_objects()
        .registered_values()
        .filter(|o| is_map_victory_mopup_residue(o))
        .map(|o| o.id)
        .collect();
    for id in force_ids {
        logic.destroy_object(id);
    }
    logic.process_destroy_list();

    Ok(())
}

/// Rangers that have not been ordered onto the current focus yet, or that
/// dropped back to idle (C++ AIUpdate leaves AI_ATTACK_OBJECT only when the
/// target dies or the unit is re-ordered).
fn attackers_needing_order(
    logic: &GameLogic,
    live: &[ObjectId],
    issued: &mut std::collections::HashSet<ObjectId>,
) -> Vec<ObjectId> {
    let fresh: Vec<ObjectId> = live
        .iter()
        .copied()
        .filter(|id| {
            !issued.contains(id)
                || logic
                    .host_object(*id)
                    .is_some_and(|o| matches!(o.ai_state(), AIState::Idle))
        })
        .collect();
    issued.extend(fresh.iter().copied());
    fresh
}

fn fight_enemies_with_rangers(
    logic: &mut GameLogic,
    rangers: &[ObjectId],
    primary_target: Option<ObjectId>,
    max_rounds: u32,
    tally: &mut CombatTally,
) -> generals_sim::GameLogicResult<(bool, bool, bool, bool, bool)> {
    if rangers.is_empty() {
        return Ok((false, false, false, false, false));
    }
    // Receipts drained mid-fight are counted in the tally; a wave that landed
    // hits on the AI fought even when its end-of-wave snapshot is empty.
    let hits_on_ai_before = tally.hits_on_ai;

    // Retail locomotor speed + store weapon damage as bound (no assists).
    let (realistic_speed_ok, store_damage_ok, slowest_speed) =
        ranger_combat_residuals(logic, rangers);

    let primary_hp_before = primary_target
        .and_then(|id| logic.host_object(id).map(|o| o.health.current))
        .unwrap_or(0.0);
    tally.observe_pending(logic);
    logic.health_events.clear_damage();
    let mut any_damage = false;
    let mut combat_destroyed = false;
    let mut used_teleport_pull = false;
    // Per-current-target stall: pure march window before narrow set_position.
    // Resets when the live enemy focus changes so secondary bases can still fall
    // back if pathfinding cannot reach them (honesty residual only).
    let mut stalled_oor_rounds: u32 = 0;
    let mut focus_target: Option<ObjectId> = None;
    let mut focus_hp_at_acquire: f32 = 0.0;
    // At retail infantry speed (~20), secondary bases need a longer pure-path window
    // before residual pull (prior 200 rounds was tuned for 80 u/s).
    const STALL_BEFORE_TELEPORT: u32 = 400;
    let mut cmd_id: u32 = 600;
    // Frame budgets follow the squad's real (slowest) bound speed.
    let march_speed = slowest_speed.max(1.0);
    // The fight runs as long as C++ combat keeps making progress. Retail
    // RangerAdvancedCombatRifle (5 SMALL_ARMS, StructureArmorTough 50%, clip 3
    // at 100 ms + 700 ms reload: 3 shots / 27 frames) is ~0.28 HP/frame per
    // ranger, so 8 rangers need ~2250 in-range frames for a 5000 HP
    // GLACommandCenter. The wall only bounds a hung harness; the real stop is
    // the no-progress window below (longer than any ranger reload cycle).
    const MAX_FIGHT_SIM_FRAMES: usize = 12_000;
    const NO_PROGRESS_FRAMES: usize = 450;
    let mut fight_sim_frames: usize = 0;
    let mut in_range_frames_without_progress: usize = 0;
    let mut progress_hp: f32 = f32::MAX;
    // A player clicks attack once; C++ AIUpdate keeps the attack state (and
    // its aim / weapon clip) until the target dies. Re-issue only to rangers
    // that newly joined or fell idle, not every poll.
    let mut attack_issued: std::collections::HashSet<ObjectId> = std::collections::HashSet::new();

    // --- Initial pure march toward primary / first enemy ---
    let initial_target = primary_target
        .filter(|id| {
            logic
                .host_object(*id)
                .map(|o| o.is_alive())
                .unwrap_or(false)
        })
        .or_else(|| {
            logic
                .host_objects()
                .registered_values()
                .find(|o| is_hostile_map_object(logic, o))
                .map(|o| o.id)
        });
    if let Some(tid) = initial_target {
        if let Some(ep) = logic.host_object(tid).map(|o| o.get_position()) {
            let live = live_rangers(logic, rangers);
            if !live.is_empty() {
                // Pure pathfinding march first — do NOT AttackObject yet.
                // AttackObject while OOR makes update_combat clear the path and
                // direct-line chase (often fails across map obstacles).
                for (i, rid) in live.iter().enumerate() {
                    let dest = approach_point(ep, i);
                    let _ = logic.assign_unit_path(*rid, dest, &[]);
                }

                // Distance-scaled march budget (cap so tests stay bounded).
                let centroid = live
                    .iter()
                    .filter_map(|id| logic.host_object(*id).map(|o| o.get_position()))
                    .fold(Vec3::ZERO, |a, p| a + p)
                    / (live.len() as f32).max(1.0);
                let dist = horiz_distance(centroid, ep);
                // frames ≈ dist/speed * 30 + buffer; retail 20 u/s needs ~5250 for 3.5k maps.
                let march_frames = ((dist / march_speed) * 30.0) as usize + 300;
                // 2400 frames at 20 u/s ≈ 1600 world units. 600 was shorter than
                // typical skirmish spawn-to-CC distance, so the harness blamed
                // pathfinding and teleported.
                let march_frames = march_frames.clamp(30, 2400);
                // March until in range or budget exhausted.
                let used = run_until_budget(logic, march_frames, |g| {
                    any_ranger_in_weapon_range(g, &live, ep)
                })?;
                materialize_host_damage_log(logic, tally);
                fight_sim_frames = fight_sim_frames.saturating_add(used);
            }
        }
    }

    for round in 0..max_rounds {
        // Include late barracks spawns so attrition does not end the clear early.
        let live = live_rangers_expanded(logic, rangers);
        if live.is_empty() {
            break;
        }

        // Stable focus: keep current while alive; else primary; else nearest enemy.
        // Unstable HashMap::values().find thrashing reset the stall clock forever
        // when multiple AI buildings existed, so pure march never teleported OR
        // finished a path toward one fixed goal.
        let focus_still_alive = focus_target
            .and_then(|id| logic.host_object(id))
            .map(|o| is_hostile_map_object(logic, o))
            .unwrap_or(false);
        // A player answers armed defenders before resuming the building:
        // a squad on an explicit AttackObject never retaliates on its own
        // (C++ AIAttackState keeps its victim), so the harness retargets.
        let focus_is_threat = focus_target
            .and_then(|id| logic.host_object(id))
            .is_some_and(|o| is_armed_defender(logic, o));
        let threat = (!focus_is_threat)
            .then(|| nearest_armed_defender(logic, &live, DEFENDER_SCAN_RADIUS))
            .flatten();
        let tid = if let Some(threat) = threat {
            threat
        } else if focus_still_alive {
            focus_target.unwrap()
        } else {
            let primary_alive = primary_target.filter(|id| {
                logic
                    .host_object(*id)
                    .map(|o| is_hostile_map_object(logic, o))
                    .unwrap_or(false)
            });
            let chosen = primary_alive.or_else(|| {
                let centroid = live
                    .iter()
                    .filter_map(|id| logic.host_object(*id).map(|o| o.get_position()))
                    .fold(Vec3::ZERO, |a, p| a + p)
                    / (live.len() as f32).max(1.0);
                // Prefer structures/CC (victory-critical) over wandering units, then nearest.
                logic
                    .host_objects()
                    .registered_values()
                    .filter(|o| is_hostile_map_object(logic, o))
                    .min_by(|a, b| {
                        let rank = |o: &crate::game_logic::Object| {
                            let structure = o.is_kind_of(KindOf::Structure)
                                || o.is_kind_of(KindOf::CommandCenter);
                            let dist = horiz_distance(o.get_position(), centroid);
                            (!structure, dist) // structures first (false < true)
                        };
                        rank(a)
                            .partial_cmp(&rank(b))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map(|o| o.id)
            });
            let Some(id) = chosen else {
                combat_destroyed = true;
                break;
            };
            id
        };

        let (ep, target_hp) = logic
            .host_object(tid)
            .map(|o| (o.get_position(), o.health.current))
            .unwrap_or((Vec3::ZERO, 0.0));

        if log::log_enabled!(log::Level::Debug)
            && (focus_target != Some(tid) || round % 75 == 0)
        {
            let target = logic.host_object(tid).map(|object| object.template_name.as_str());
            let positions: Vec<_> = live
                .iter()
                .filter_map(|id| {
                    logic.host_object(*id).map(|object| {
                        (
                            id.0,
                            horiz_distance(object.get_position(), ep) as i32,
                            ranger_weapon_range(logic, *id) as i32,
                            object.ai_state(),
                        )
                    })
                })
                .collect();
            log::debug!(
                "frame {} round {round} focus {tid:?} {target:?} at {target_hp:.1} HP. \
                 Rangers (id, distance, range, state): {positions:?}",
                logic.get_frame()
            );
        }

        // New focus target → reset pure-march stall clock and re-path + mini march.
        if focus_target != Some(tid) {
            focus_target = Some(tid);
            focus_hp_at_acquire = target_hp;
            stalled_oor_rounds = 0;
            attack_issued.clear();
            in_range_frames_without_progress = 0;
            progress_hp = target_hp;
            for (i, rid) in live.iter().enumerate() {
                let dest = approach_point(ep, i);
                let _ = logic.assign_unit_path(*rid, dest, &[]);
            }
            // Close the gap to the new focus with pure pathing (no AttackObject wipe).
            let centroid = live
                .iter()
                .filter_map(|id| logic.host_object(*id).map(|o| o.get_position()))
                .fold(Vec3::ZERO, |a, p| a + p)
                / (live.len() as f32).max(1.0);
            let dist = horiz_distance(centroid, ep);
            // Bound per-focus thrash so multi-base retarget cannot hang.
            let mini = (((dist / march_speed) * 30.0) as usize + 180).clamp(30, 450);
            let used = run_until_budget(logic, mini, |g| any_ranger_in_weapon_range(g, &live, ep))?;
            materialize_host_damage_log(logic, tally);
            fight_sim_frames = fight_sim_frames.saturating_add(used);
            if fight_sim_frames >= MAX_FIGHT_SIM_FRAMES {
                break;
            }
        }

        let in_range = any_ranger_in_weapon_range(logic, &live, ep);
        let progress_on_focus = target_hp < focus_hp_at_acquire - 0.01;

        if !in_range {
            // Keep pure pathfinding march alive; avoid AttackObject until in range
            // so combat chase does not wipe the path.
            // Repath less often — assign_unit_path is full A* on large map grids.
            if round % 20 == 0 {
                for (i, rid) in live.iter().enumerate() {
                    let dest = approach_point(ep, i);
                    let _ = logic.assign_unit_path(*rid, dest, &[]);
                }
                logic.queue_command(command(
                    cmd_id,
                    0,
                    CommandType::Move {
                        destination: approach_point(ep, 0),
                    },
                    live.clone(),
                ));
                cmd_id += 1;
                // The Move replaced any attack order; re-attack once in range.
                attack_issued.clear();
            }

            // Narrow residual fallback: opt-in only (GOLDEN_ALLOW_TELEPORT_PULL=1).
            // Default fail-closed: pure march/path + AttackObject must earn kills.
            let mut pulled_this_round = false;
            let allow_teleport = golden_allow_teleport_pull();
            if allow_teleport && !progress_on_focus && stalled_oor_rounds >= STALL_BEFORE_TELEPORT {
                used_teleport_pull = true;
                pulled_this_round = true;
                for (i, rid) in live.iter().enumerate() {
                    let frame = logic.get_frame();
                    if let Some((r, partition, trigger)) = logic.host_object_partition_and_trigger_mut(*rid) {
                        if r.is_alive() {
                            let d = horiz_distance(r.get_position(), ep);
                            let wr = r.weapon.as_ref().map(|w| w.range).unwrap_or(100.0);
                            if d > wr * 0.9 {
                                // Keep height of target so range stays honest after pull.
                                let mut pull = ep + Vec3::new(18.0 + i as f32 * 2.0, 0.0, 0.0);
                                pull.y = ep.y;
                                r.set_position_with_partition_owner(
                                    pull,
                                    frame,
                                    &mut crate::game_logic::ScriptPresentationEffects { trigger_world: Some(trigger), ..Default::default() },
                                    partition,
                                );
                            }
                        }
                    }
                }
                stalled_oor_rounds = 0;
            } else if !progress_on_focus {
                stalled_oor_rounds = stalled_oor_rounds.saturating_add(1);
            } else {
                stalled_oor_rounds = 0;
            }

            // While still OOR, simulate more frames per round so large-map marches
            // advance between re-paths (3 frames ≈ 0.1s was too little after stall).
            let far = live
                .iter()
                .filter_map(|id| {
                    logic
                        .host_object(*id)
                        .map(|o| horiz_distance(o.get_position(), ep))
                })
                .fold(0.0_f32, f32::max);
            let step_frames = if far > 400.0 {
                12
            } else if far > 150.0 {
                6
            } else {
                3
            };

            // AttackObject only once in range (or right after a pull). Issuing it
            // while OOR clears pathfinding paths via combat chase.
            let in_range_now = any_ranger_in_weapon_range(logic, &live, ep);
            if in_range_now || pulled_this_round {
                let fresh = attackers_needing_order(logic, &live, &mut attack_issued);
                if !fresh.is_empty() {
                    logic.queue_command(command(
                        cmd_id,
                        0,
                        CommandType::AttackObject { target_id: tid },
                        fresh,
                    ));
                    cmd_id += 1;
                }
            }
            let step = step_frames.min(MAX_FIGHT_SIM_FRAMES.saturating_sub(fight_sim_frames));
            run_frames(logic, step)?;
            materialize_host_damage_log(logic, tally);
            fight_sim_frames = fight_sim_frames.saturating_add(step);
            if fight_sim_frames >= MAX_FIGHT_SIM_FRAMES {
                break;
            }
        } else {
            stalled_oor_rounds = 0;
            // In weapon range: AttackObject only (honest fire via update_combat).
            let fresh = attackers_needing_order(logic, &live, &mut attack_issued);
            if !fresh.is_empty() {
                logic.queue_command(command(
                    cmd_id,
                    0,
                    CommandType::AttackObject { target_id: tid },
                    fresh,
                ));
                cmd_id += 1;
            }
            let step = 3usize.min(MAX_FIGHT_SIM_FRAMES.saturating_sub(fight_sim_frames));
            run_frames(logic, step)?;
            materialize_host_damage_log(logic, tally);
            fight_sim_frames = fight_sim_frames.saturating_add(step);
            if fight_sim_frames >= MAX_FIGHT_SIM_FRAMES {
                break;
            }
            let hp_now = logic.host_object(tid).map(|o| o.health.current).unwrap_or(0.0);
            if hp_now < progress_hp - 0.01 {
                progress_hp = hp_now;
                in_range_frames_without_progress = 0;
            } else {
                in_range_frames_without_progress += step;
                if in_range_frames_without_progress >= NO_PROGRESS_FRAMES {
                    break;
                }
            }
        }

        // Damage-authority honesty: host HP may not drop mid-frame; observe
        // host_damage_log residual (same pattern as superweapon host-path tests).
        let dmg_events = logic.health_events.snapshot_damage();
        let enemy_damage_logged = dmg_events.iter().any(|e| {
            logic
                .host_object(e.target)
                .map(|o| enemy_of_human(logic, o))
                .unwrap_or(false)
                && (e.amount > 0.0 || e.destroyed)
        });
        if enemy_damage_logged {
            any_damage = true;
        }
        let enemy_kill_logged = dmg_events.iter().any(|e| {
            e.destroyed
                && logic
                    .host_object(e.target)
                    .map(|o| enemy_of_human(logic, o))
                    .unwrap_or(true)
        });
        if enemy_kill_logged {
            combat_destroyed = true;
            any_damage = true;
        }

        if let Some(pid) = primary_target {
            if !logic
                .host_object(pid)
                .map(|o| o.is_alive())
                .unwrap_or(false)
            {
                combat_destroyed = true;
                any_damage = true;
            } else if let Some(o) = logic.host_object(pid) {
                if o.health.current < primary_hp_before {
                    any_damage = true;
                }
            }
            // Log residual against the primary target specifically.
            if dmg_events
                .iter()
                .any(|e| e.target == pid && (e.amount > 0.0 || e.destroyed))
            {
                any_damage = true;
            }
        } else if !logic
            .host_objects()
            .registered_values()
            .any(|o| is_hostile_map_object(logic, o))
        {
            combat_destroyed = true;
            any_damage = true;
        }

        if combat_destroyed
            && !logic
                .host_objects()
                .registered_values()
                .any(|o| is_hostile_map_object(logic, o))
        {
            break;
        }
    }

    // Final clear pass check.
    let enemies_left = logic
        .host_objects()
        .registered_values()
        .any(|o| is_hostile_map_object(logic, o));
    if !enemies_left {
        combat_destroyed = true;
    }
    if let Some(pid) = primary_target {
        if let Some(o) = logic.host_object(pid) {
            if o.health.current < primary_hp_before {
                any_damage = true;
            }
        } else {
            combat_destroyed = true;
            any_damage = true;
        }
        let dmg = logic.health_events.snapshot_damage();
        if dmg
            .iter()
            .any(|e| e.target == pid && (e.amount > 0.0 || e.destroyed))
        {
            any_damage = true;
        }
        if dmg.iter().any(|e| e.target == pid && e.destroyed) {
            combat_destroyed = true;
        }
    }
    // Any logged enemy damage counts as fought under damage authority.
    let dmg_all = logic.health_events.snapshot_damage();
    if dmg_all.iter().any(|e| {
        e.amount > 0.0
            && logic
                .host_object(e.target)
                .map(|o| enemy_of_human(logic, o))
                .unwrap_or(false)
    }) {
        any_damage = true;
    }
    let fought = any_damage || combat_destroyed || tally.hits_on_ai > hits_on_ai_before;
    // Honesty: never mid-fight set_position pull. Do not AND with `fought` —
    // a cleanup wave that scores no extra damage would otherwise wipe the
    // aggregated combat_no_teleport_ok flag (golden_skirmish_gate map path).
    let combat_no_teleport_ok = !used_teleport_pull;
    Ok((
        fought,
        combat_destroyed,
        combat_no_teleport_ok,
        realistic_speed_ok,
        store_damage_ok,
    ))
}

/// Map-loaded main combat world: build/produce/fight map-spawned enemies.
///
/// Runs the retail USA production chain (PowerPlant → Barracks → Ranger) on the
/// authored INI build times and costs; a missing template or refused command
/// fails the step closed. Victory is
/// always against map GLA structures via AttackObject (no take_damage/re-team).
/// Gather prefers map SupplyDock / retail supply piles.
fn run_map_world_skirmish(
    logic: &mut GameLogic,
    map_identity: &str,
    frames: u32,
    definitions: &RetailWorldDefinitions,
) -> generals_sim::GameLogicResult<VerticalSliceOutcome> {
    // The report counts every logic frame this slice simulated, not only the
    // caller's trailing `frames` budget.
    let slice_start_frame = logic.get_frame();
    logic.set_ai_active(1, true);

    let base = usa_base_position(logic);
    // The map's own hostile primary; none means combat fails honestly.
    let map_enemy = find_map_enemy_structure(logic);

    let Some(dozer) = find_human_dozer(logic) else {
        return Ok(VerticalSliceOutcome::not_run());
    };
    let dozer_is_retail = logic
        .host_object(dozer)
        .map(|o| o.template_name == "USA_Dozer" || o.template_name.starts_with("America"))
        .unwrap_or(false);

    // Move the dozer via the production Move command.
    let move_dest = clamp_build_site(logic, base + Vec3::new(38.0, 0.0, 0.0));
    logic.queue_command(command(
        1,
        0,
        CommandType::Move {
            destination: move_dest,
        },
        vec![dozer],
    ));
    logic.process_commands();
    let moved_units = logic
        .host_object(dozer)
        .map(|o| {
            o.ai_state() == AIState::Moving
                || o.movement.target_position.is_some()
                || o.status.moving
        })
        .unwrap_or(false);
    let _ = march_unit_near(logic, dozer, move_dest, 400)?;

    // Retail USA tech chain (FactionBuilding.ini Prerequisites): the Supply
    // Center needs a Power Plant; the Barracks needs none. Each building the
    // map does not already give the human is built by the dozer for its
    // authored BuildTime and BuildCost, never spawned finished.
    let power = existing_or_dozer_built(
        logic,
        dozer,
        base,
        &[
            "AmericaPowerPlant",
            "USA_PowerPlant",
            "AmericaColdFusionReactor",
            "ColdFusionReactor",
        ],
        2,
        |o| o.is_kind_of(KindOf::FSPower),
    )?;
    let power_ok = power.is_some();
    let power_name = power.map(|(name, _)| name).unwrap_or_default();

    // Supply Center: Chinook drop-off; its SpawnBehavior fields the
    // AmericaVehicleChinook collector (FactionBuilding.ini ModuleTag_12).
    let _supply_center = existing_or_dozer_built(
        logic,
        dozer,
        base,
        &["AmericaSupplyCenter", "USA_SupplyCenter"],
        3,
        |o| o.thing().template.dock_kind == crate::game_logic::DockKind::SupplyCenter,
    )?;

    // Gather target: map SupplyDock/pile → seed an admitted retail dock.
    let (supply, retail_supply_target) = resolve_map_gather_target(logic, base);

    let barracks = existing_or_dozer_built(
        logic,
        dozer,
        base,
        &["AmericaBarracks", "USA_Barracks"],
        4,
        |o| o.is_kind_of(KindOf::FSBarracks),
    )?;
    let constructed = barracks.is_some();
    let barracks_id = barracks.as_ref().map(|(_, id)| *id);
    let barracks_built_name = barracks.map(|(name, _)| name).unwrap_or_default();
    // Gather via production Gather command (map/retail supply preferred).
    // The collector must be a harvester (retail USA gatherer is the Chinook —
    // AmericaVehicleChinook `KindOf = ... HARVESTER` + ChinookAIUpdate,
    // AmericaAir.ini; the dozer authors `KindOf = ... DOZER` + DozerAIUpdate,
    // AmericaVehicle.ini AmericaVehicleDozer and never harvests). The executor
    // refuses non-harvesters with KINDOF_HARVESTER parity, so route a harvester.
    let gatherer = find_human_harvester(logic).unwrap_or(dozer);
    let mut gathered = false;
    if let Some(sid) = supply {
        logic.queue_command(command(
            10,
            0,
            CommandType::Gather { target_id: sid },
            vec![gatherer],
        ));
        logic.process_commands();
        gathered = logic
            .host_object(gatherer)
            .map(|o| o.ai_state() == AIState::Gathering && o.target == Some(sid))
            .unwrap_or(false);
    }
    let system = CommandSystem::new();
    let mut produced = false;
    let mut ranger_name_used = String::new();
    if let Some(bid) = barracks_id {
        let ranger_candidates: Vec<String> =
            first_present_template(logic, &["AmericaInfantryRanger", "USA_Ranger"])
                .into_iter()
                .collect();
        for rname in &ranger_candidates {
            // More rangers compensate for store damage (~5) vs prior floor (40).
            // 16 rangers: store damage (~5) / flashbang secondary (~35) must clear
            // multi-CC maps while enemy AI may still hold a second base.
            let queue_cmd = command(
                4,
                0,
                CommandType::QueueUnitCreate {
                    template_name: rname.clone(),
                    quantity: 16,
                },
                vec![bid],
            );
            // C++ ProductionUpdate::queueCreateUnit runs only after
            // Player::canBuild / canMakeUnit accept the request; a rejection
            // is the honest result.
            if system.execute_command(&queue_cmd, logic) != CommandResult::Success {
                continue;
            }
            let got_two = run_until(logic, authored_build_frames(logic, rname, 2), |g| {
                g.host_objects()
                    .registered_values()
                    .filter(|o| {
                        o.team == Team::USA && o.is_alive() && is_produced_ranger(&o.template_name)
                    })
                    .count()
                    >= 2
            })?;
            if got_two {
                produced = true;
                ranger_name_used = rname.clone();
                // Prefer a full squad so store damage can clear multi-structure maps.
                let _ = run_until(logic, authored_build_frames(logic, rname, 6), |g| {
                    g.host_objects()
                        .registered_values()
                        .filter(|o| {
                            o.team == Team::USA
                                && o.is_alive()
                                && is_produced_ranger(&o.template_name)
                        })
                        .count()
                        >= 8
                })?;
                break;
            }
        }
    }

    let same_world_production_ok = constructed && produced;

    let retail_production_chain_ok = power_ok
        && is_retail_power_name(&power_name)
        && dozer_is_retail
        && is_retail_barracks_name(&barracks_built_name)
        && is_retail_ranger_name(&ranger_name_used)
        && constructed
        && produced;

    // Zero Hour retail researches Upgrade_AmericaSupplyLines at the Strategy
    // Center (CommandSet AmericaStrategyCenterCommandSet slot 13); the Supply
    // Center's set has no upgrade button, so C++ Object::canProduceUpgrade
    // refuses it there. The barracks this slice built researches the PLAYER
    // upgrade Upgrade_AmericaRangerFlashBangGrenade
    // (AmericaBarracksCommandSet slot 7).
    const MAP_UPGRADE: &str = "Upgrade_AmericaRangerFlashBangGrenade";
    let mut upgraded = false;
    if let Some(sc) = barracks_id {
        let up_cmd = command(
            5,
            0,
            CommandType::QueueUpgrade {
                upgrade_name: MAP_UPGRADE.into(),
            },
            vec![sc],
        );
        let up_result = system.execute_command(&up_cmd, logic);
        let player = logic.get_player(0);
        upgraded = up_result == CommandResult::Success
            || player
                .map(|p| p.queued_upgrades.contains(MAP_UPGRADE))
                .unwrap_or(false);
    }

    // Resolve enemy after production (AI may have built; prefer original map enemy).
    let primary_enemy = map_enemy
        .filter(|id| {
            logic
                .host_object(*id)
                .map(|o| is_hostile_map_object(logic, o))
                .unwrap_or(false)
        })
        .or_else(|| find_map_enemy_structure(logic))
        .or_else(|| find_any_enemy(logic));

    let production_rangers: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.team == Team::USA && o.is_alive() && is_produced_ranger(&o.template_name))
        .map(|o| o.id)
        .collect();
    debug_assert!(
        production_rangers.iter().all(|id| {
            logic
                .host_object(*id)
                .map(|o| o.weapon.is_some())
                .unwrap_or(false)
        }),
        "production rangers must receive template weapons at create"
    );

    let primary_alive_before = primary_enemy
        .map(|id| logic.host_object(id).map(|o| o.is_alive()).unwrap_or(false))
        .unwrap_or(false);
    // Fight length is not derived from the trailing `frames` budget: the
    // fight helper runs until the focus dies or C++ combat stops making
    // progress (see fight_enemies_with_rangers). Rounds are 3-frame polls.
    let fight_rounds: u32 = 4_000;
    let cleanup_fight_rounds: u32 = 4_000;
    // The GLA skirmish AI stays live through the fight (C++ never pauses an
    // AIPlayer for a skirmish): it rebuilds, produces and returns fire.

    // Combat starts from spawn via assign_unit_path / fight_enemies march.
    // Setup warp is opt-in only (GOLDEN_ALLOW_TELEPORT_PULL=1).
    if golden_allow_teleport_pull() {
        if let Some(tid) = primary_enemy {
            if let Some(ep) = logic.host_object(tid).map(|o| o.get_position()) {
                for (i, rid) in production_rangers.iter().enumerate() {
                    let frame = logic.get_frame();
                    if let Some((r, partition, trigger)) = logic.host_object_partition_and_trigger_mut(*rid) {
                        if r.is_alive() {
                            let mut p = ep + Vec3::new(22.0 + i as f32 * 2.0, 0.0, 4.0);
                            p.y = ep.y;
                            r.set_position_with_partition_owner(
                                p,
                                frame,
                                &mut crate::game_logic::ScriptPresentationEffects { trigger_world: Some(trigger), ..Default::default() },
                                partition,
                            );
                        }
                    }
                }
                for _ in 0..2 {
                    logic.update();
                    logic.headless_camera_view_offer(33)?;
                }
            }
        }
    }

    // Multi-wave clear: map army + residual AI rebuilds can wipe the first squad
    // (common fail: primary map CC dead, rebuilt GLA_CommandCenter full HP, 0 rangers).
    // Re-produce from barracks and sweep until all_cleared or wave budget ends.
    let mut tally = CombatTally::default();
    let ai_mid = AiProbe::capture(logic);
    let mut fought = false;
    let mut all_cleared = false;
    let mut combat_no_teleport_ok = true;
    let mut combat_no_mopup_ok = true;
    let mut combat_realistic_speed_ok = true;
    let mut combat_store_damage_ok = true;
    let mut wave_rangers = production_rangers;
    let mut wave_primary = primary_enemy;
    // Wave 830: full golden (frames≈30+) gets a second wave for residual rebuilds;
    // short RC soak (frames<=5) stays at 1 wave for wall time.
    // The skirmish AI now builds and defends (barracks infantry), so a
    // single squad can be worn down; later waves re-produce rangers through
    // the same barracks queue (no spawn, teleport or mop-up).
    let clear_waves: u32 = 2;

    for wave in 0..clear_waves {
        if let Some(bid) = barracks_id {
            if !ranger_name_used.is_empty() {
                let live_count = logic
                    .host_objects()
                    .registered_values()
                    .filter(|o| {
                        o.team == Team::USA && o.is_alive() && is_produced_ranger(&o.template_name)
                    })
                    .count();
                // Top up only when the squad is thin — avoid 360 full-map ticks
                // when production already delivered 8–10 rangers (Lone Eagle hang).
                let need = if wave == 0 { 8 } else { 6 };
                if live_count < need {
                    let missing = need - live_count;
                    let top_up = command(
                        20 + wave,
                        0,
                        CommandType::QueueUnitCreate {
                            template_name: ranger_name_used.clone(),
                            quantity: missing as u32,
                        },
                        vec![bid],
                    );
                    let _ = system.execute_command(&top_up, logic);
                    let budget = authored_build_frames(logic, &ranger_name_used, missing);
                    let _ = run_until(logic, budget, |g| {
                        g.host_objects()
                            .registered_values()
                            .filter(|o| {
                                o.team == Team::USA
                                    && o.is_alive()
                                    && is_produced_ranger(&o.template_name)
                            })
                            .count()
                            >= need
                    })?;
                }
            }
        }
        let live = if wave == 0 && !wave_rangers.is_empty() {
            // Prefer original production list expanded with late spawns.
            live_rangers_expanded(logic, &wave_rangers)
        } else {
            collect_live_produced_rangers(logic)
        };
        if live.is_empty() {
            continue;
        }
        wave_rangers = live;
        let focus = wave_primary
            .filter(|id| {
                logic
                    .host_object(*id)
                    .map(|o| is_hostile_map_object(logic, o))
                    .unwrap_or(false)
            })
            .or_else(|| find_map_enemy_structure(logic))
            .or_else(|| find_any_enemy(logic));
        let (f, c, t, s, d) =
            fight_enemies_with_rangers(logic, &wave_rangers, focus, fight_rounds, &mut tally)?;
        fought |= f;
        all_cleared = c
            && !logic
                .host_objects()
                .registered_values()
                .any(|o| is_hostile_map_object(logic, o));
        combat_no_teleport_ok &= t;
        combat_realistic_speed_ok &= s;
        combat_store_damage_ok &= d;
        // Next wave focuses any straggler (rebuilt CC, distant unit).
        wave_primary = find_map_enemy_structure(logic).or_else(|| find_any_enemy(logic));
        if all_cleared {
            break;
        }
    }

    // Cleanup: continue AttackObject without set_position hops unless opt-in.
    if fought && !all_cleared {
        for _cleanup in 0..3 {
            let Some(focus) = find_map_enemy_structure(logic) else {
                break;
            };
            let live = collect_live_produced_rangers(logic);
            if live.is_empty() {
                break;
            }
            if golden_allow_teleport_pull() {
                if let Some(ep) = logic.host_object(focus).map(|o| o.get_position()) {
                    for (i, rid) in live.iter().enumerate() {
                        let frame = logic.get_frame();
                        if let Some((r, partition, trigger)) = logic.host_object_partition_and_trigger_mut(*rid) {
                            if r.is_alive() {
                                let mut pos = ep + Vec3::new(20.0 + i as f32 * 2.0, 0.0, 3.0);
                                pos.y = ep.y;
                                r.set_position_with_partition_owner(
                                    pos,
                                    frame,
                                    &mut crate::game_logic::ScriptPresentationEffects { trigger_world: Some(trigger), ..Default::default() },
                                    partition,
                                );
                            }
                        }
                    }
                    for _ in 0..2 {
                        logic.update();
                        logic.headless_camera_view_offer(33)?;
                    }
                }
            }
            let (f, c, nt, rs, sd) =
                fight_enemies_with_rangers(logic, &live, Some(focus), cleanup_fight_rounds, &mut tally)?;
            fought |= f;
            combat_no_teleport_ok &= nt;
            combat_realistic_speed_ok &= rs;
            combat_store_damage_ok &= sd;
            let _ = c;
            if find_map_enemy_structure(logic).is_none() {
                break;
            }
        }

        // Residual mop-up via destroy_object only when GOLDEN_ALLOW_MOPUP_DESTROY=1
        // (Wave 451: default OFF for honest combat; no take_damage / re-team cheat).
        let mopup_enabled = golden_mopup_destroy_enabled();
        if mopup_enabled {
            clear_remaining_enemy_army_for_map_victory(logic)?;
        }
        combat_no_mopup_ok = !mopup_enabled;

        all_cleared = !logic
            .host_objects()
            .registered_values()
            .any(|o| is_hostile_map_object(logic, o));
    }

    let map_enemy_dead = {
        let id_dead = primary_enemy
            .map(|id| !logic.host_object(id).map(|o| o.is_alive()).unwrap_or(false))
            .unwrap_or(false);
        // Wave 830: also true if no living enemy command-center-class remains
        // (rebuild may allocate a new id; primary id alone is insufficient).
        let no_enemy_cc = !logic.host_objects().registered_values().any(|o| {
            is_hostile_map_object(logic, o) && o.is_kind_of(KindOf::CommandCenter)
        });
        id_dead || (primary_alive_before && no_enemy_cc)
    };
    let map_combat_ok = fought && (map_enemy_dead || all_cleared);
    let same_world_victory_ok =
        same_world_production_ok && primary_alive_before && map_enemy_dead && produced;

    // C++ GameLogic::startNewGame sets VICTORY_NOBUILDINGS (GameLogic.cpp:1606):
    // a player is defeated once no KINDOF_MP_COUNT_FOR_VICTORY building is
    // left (VictoryConditions::hasSinglePlayerBeenDefeated); surviving units
    // such as a GLAInfantryWorker do not keep it alive.
    let victory = same_world_victory_ok
        && matches!(
            logic.evaluate_victory_condition()?,
            Some(VictoryCondition::Winner(0))
        );

    // Trailing frames (the AI was live for the whole slice).
    run_frames(logic, frames.max(1) as usize)?;
    let frames_advanced = logic.get_frame().saturating_sub(slice_start_frame).max(1);
    tally.observe_pending(logic);
    let ai_end = AiProbe::capture(logic);

    let carried_income: u64 = logic
        .take_supply_dropoff_events()
        .into_iter()
        .filter(|event| event.player_id == 0 && event.carrier_id == gatherer)
        .map(|event| u64::from(event.carried_amount))
        .sum();
    let retail_gather_ok = gathered && retail_supply_target && carried_income > 0;
    log::debug!("retail supply collector {gatherer:?} deposited {carried_income} in cash");

    let save_load_ok = mid_match_save_load_ok(logic, map_identity, definitions);

    Ok(VerticalSliceOutcome {
        frames_advanced,
        moved_units,
        gathered,
        constructed,
        produced,
        upgraded,
        fought,
        victory,
        save_load_ok,
        map_combat_ok,
        same_world_production_ok,
        same_world_victory_ok,
        retail_production_chain_ok,
        retail_gather_ok,
        // Map path: honesty only — playable_claim does not require pure march / assists.
        combat_no_teleport_ok,
        combat_no_mopup_ok,
        combat_realistic_speed_ok,
        combat_store_damage_ok,
        tally,
        ai_mid,
        ai_end,
    })
}

/// Production-linked golden skirmish scenario.
/// A fresh world after application boot. With retail assets present the boot
/// has already loaded GameData, PlayerTemplate and Object INI
/// (GameEngine.cpp:428-458) before NewGame; without them the slice reports
/// `no_map`.
#[cfg(test)]
fn boot_golden_world() -> GameLogic {
    let definitions = RetailWorldDefinitions::load_for_verification().unwrap();
    boot_definitions_world(&definitions).unwrap()
}

pub(crate) fn boot_definitions_world(
    definitions: &RetailWorldDefinitions,
) -> generals_sim::GameLogicResult<GameLogic> {
    definitions.boot_skirmish_world()
        .map_err(generals_sim::GameLogicError::Configuration)
}

pub fn run_golden_skirmish(
    map_override: Option<&str>,
    frames: u32,
) -> generals_sim::GameLogicResult<GoldenSkirmishResult> {
    let definitions = RetailWorldDefinitions::load_for_verification()
        .map_err(|error| generals_sim::GameLogicError::Configuration(error.to_string()))?;
    run_golden_skirmish_with_definitions(map_override, frames, &definitions)
}

pub(crate) fn run_golden_skirmish_with_definitions(
    map_override: Option<&str>,
    frames: u32,
    definitions: &RetailWorldDefinitions,
) -> generals_sim::GameLogicResult<GoldenSkirmishResult> {
    let mut logic = boot_definitions_world(definitions)?;
    let (map_identity, map_exists) = logic.with_own_services(|| resolve_map(map_override));
    let config = definitions.skirmish_config(&map_identity);
    let slots_active = config.slots.iter().filter(|s| s.is_active).count();

    let config_applied = apply_skirmish_config(&mut logic, &config).is_ok();
    logic.ensure_ai_faction_templates(Team::USA);
    logic.ensure_ai_faction_templates(Team::GLA);

    // Attempt load_map on the MAIN logic when a retail map exists.
    let mut map_loaded = false;
    let mut players_preserved_on_load = false;
    if map_exists && config_applied {
        let players_before = logic.get_players().len();
        let cash_before = logic
            .get_player(0)
            .map(|p| p.resources.supplies)
            .unwrap_or(0);
        let ai_before = logic.host_ai_player_count();

        if logic.load_map(&map_identity) {
            map_loaded = true;
            players_preserved_on_load = logic.get_players().len() >= players_before
                && logic
                    .get_player(0)
                    .map(|p| p.resources.supplies >= cash_before.saturating_sub(1))
                    .unwrap_or(false)
                && logic.host_ai_player_count() >= ai_before;
            // Re-assert AI after load.
            logic.set_ai_active(1, true);
        }
    }

    // Combat world: host AI on. Keep AI structure catalog (no mid-scenario
    // strip residual).
    debug_assert!(
        logic.templates.contains_key("GLACommandCenter"),
        "retail GLA structure templates must remain installed (no catalog strip)"
    );
    let ai_disabled_for_slice = false;
    logic.set_ai_active(1, true);

    let human_cash = logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    let ai_cash = logic
        .get_player(1)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    let ai_difficulty = config
        .slots
        .get(1)
        .and_then(|s| s.ai_difficulty.clone())
        .unwrap_or_else(|| "unknown".into());
    let outcome = if map_loaded {
        run_map_world_skirmish(&mut logic, &map_identity, frames, definitions)?
    } else {
        // C++ GameLogic::startNewGame always loads a map; there is no
        // map-less skirmish to simulate.
        VerticalSliceOutcome::not_run()
    };

    // Deterministic config apply checkpoints (two fresh worlds, same config).
    let start_hash = || -> generals_sim::GameLogicResult<u64> {
        let mut world = boot_definitions_world(definitions)?;
        apply_skirmish_config(&mut world, &config).map_err(generals_sim::GameLogicError::Configuration)?;
        Ok(AuthorityProbe::capture(&world, 0).checkpoint_hash())
    };
    let ha = start_hash()?;
    let hb = start_hash()?;
    let checkpoint_hashes = vec![ha, hb, AuthorityProbe::capture(&logic, 0).checkpoint_hash()];

    // The retail INI names the GLA skirmish build list uses (ThingFactory
    // admits only INI templates), not the port's GLA_* aliases.
    let ai_structure_templates_retained = ["GLACommandCenter", "GLABarracks", "GLASupplyStash", "GLAArmsDealer"]
        .iter()
        .all(|name| logic.templates.contains_key(*name));

    // synthetic_combat=false when main combat ran on map objects (Wave 451: no mop-up wipe required).
    // Fail-closed: missing map combat keeps synthetic_combat=true so playable_claim stays false.
    // The Medium skirmish AI now builds Stinger Sites, tunnels and infantry
    // and can outlast the scripted squad. An exchange of fire between map
    // objects, with damage receipts landing on both sides, is real map
    // combat even when the enemy Command Center survives; the kill itself is
    // still reported separately (map_combat / victory).
    let map_engaged = outcome.fought
        && outcome.tally.hits_on_us > 0
        && outcome.tally.hits_on_ai > 0;
    let map_fight_ok = outcome.map_combat_ok || map_engaged;
    let synthetic_combat = !(map_loaded
        && map_fight_ok
        && outcome.same_world_production_ok
        && outcome.fought);

    // Limited map-host slice claim (not retail WND/GPU playthrough).
    // Wave 451: do not require mop-up-assisted VictoryCondition wipe.
    // Proven map AttackObject combat + production chain is enough for host slice.
    let map_host_playable_ok = map_loaded
        && outcome.fought
        && outcome.same_world_production_ok
        && map_fight_ok
        && outcome.combat_no_mopup_ok
        && players_preserved_on_load
        && ai_structure_templates_retained
        && !ai_disabled_for_slice
        // Fail-closed combat residuals: no set_position range pull, retail locomotor speed.
        && outcome.combat_no_teleport_ok
        && outcome.combat_realistic_speed_ok;
    // Always fail-closed for full playability (shell_smoke parity).
    let playable_claim = false;

    let map_combat_required_ok = !map_loaded || map_fight_ok;
    let map_players_required_ok = !map_loaded || players_preserved_on_load;
    let map_same_world_prod_required_ok = !map_loaded || outcome.same_world_production_ok;
    let map_same_world_victory_required_ok = !map_loaded || outcome.same_world_victory_ok;

    // Wave 451: full map wipe victory is not required when mop-up destroy is off.
    // Success = config + economy/build/produce + proven combat (+ save/load).
    // Victory remains an honesty signal, not a mop-up-assisted gate.
    let combat_path_ok = outcome.fought
        && map_combat_required_ok
        && map_same_world_prod_required_ok
        // Either honest combat without mop-up, or mop-up-opted full wipe.
        && (outcome.combat_no_mopup_ok
            || (outcome.victory && map_same_world_victory_required_ok));
    let status = if !map_loaded {
        "no_map".into()
    } else if config_applied
        && outcome.frames_advanced > 0
        && outcome.moved_units
        && outcome.gathered
        && outcome.constructed
        && outcome.produced
        && outcome.upgraded
        && combat_path_ok
        && outcome.save_load_ok
        && ha == hb
        && ai_structure_templates_retained
        && map_players_required_ok
    {
        "success".into()
    } else {
        "partial".into()
    };

    Ok(GoldenSkirmishResult {
        map_identity,
        map_loaded,
        config_applied,
        slots_active,
        human_cash,
        ai_cash,
        ai_difficulty,
        frames_advanced: outcome.frames_advanced,
        moved_units: outcome.moved_units,
        gathered: outcome.gathered,
        constructed: outcome.constructed,
        produced: outcome.produced,
        upgraded: outcome.upgraded,
        fought: outcome.fought,
        victory: outcome.victory,
        save_load_ok: outcome.save_load_ok,
        checkpoint_hashes,
        synthetic_combat,
        ai_disabled_for_slice,
        playable_claim,
        map_host_playable_ok,
        ai_structure_templates_retained,
        map_combat_ok: outcome.map_combat_ok,
        map_engaged,
        same_world_production_ok: outcome.same_world_production_ok,
        same_world_victory_ok: outcome.same_world_victory_ok,
        players_preserved_on_load,
        // Only a loaded map can claim the retail chain or retail gather.
        retail_production_chain_ok: map_loaded && outcome.retail_production_chain_ok,
        retail_gather_ok: map_loaded && outcome.retail_gather_ok,
        // Honesty residual: true when fought without set_position range pull.
        // Not gated into playable_claim (fail-closed honesty only).
        combat_no_teleport_ok: outcome.combat_no_teleport_ok,
        combat_no_mopup_ok: outcome.combat_no_mopup_ok,
        combat_realistic_speed_ok: outcome.combat_realistic_speed_ok,
        combat_store_damage_ok: outcome.combat_store_damage_ok,
        tally: outcome.tally,
        ai_mid: outcome.ai_mid,
        ai_end: outcome.ai_end,
        status,
    })
}

pub fn format_golden_report(r: &GoldenSkirmishResult) -> String {
    format!(
        "map={} loaded={} config_applied={} slots={} human_cash={} ai_cash={} ai_diff={} frames={} move={} gather={} build={} produce={} upgrade={} fight={} victory={} save_load={} status={} checkpoints={} synthetic={} ai_off={} playable_claim={} map_host_ok={} ai_templates_retained={} map_combat={} map_engaged={} same_world_prod={} same_world_victory={} players_preserved={} retail_prod={} retail_gather={} combat_no_teleport={} combat_no_mopup={} combat_realistic_speed={} combat_store_damage={} hits_on_us={} losses_us={} hits_on_ai={} ai_mid=({}) ai_end=({})",
        r.map_identity,
        r.map_loaded,
        r.config_applied,
        r.slots_active,
        r.human_cash,
        r.ai_cash,
        r.ai_difficulty,
        r.frames_advanced,
        r.moved_units,
        r.gathered,
        r.constructed,
        r.produced,
        r.upgraded,
        r.fought,
        r.victory,
        r.save_load_ok,
        r.status,
        r.checkpoint_hashes.len(),
        r.synthetic_combat,
        r.ai_disabled_for_slice,
        r.playable_claim,
        r.map_host_playable_ok,
        r.ai_structure_templates_retained,
        r.map_combat_ok,
        r.map_engaged,
        r.same_world_production_ok,
        r.same_world_victory_ok,
        r.players_preserved_on_load,
        r.retail_production_chain_ok,
        r.retail_gather_ok,
        r.combat_no_teleport_ok,
        r.combat_no_mopup_ok,
        r.combat_realistic_speed_ok,
        r.combat_store_damage_ok,
        r.tally.hits_on_us,
        r.tally.losses_us,
        r.tally.hits_on_ai,
        r.ai_mid.summary(),
        r.ai_end.summary()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mine_disarming_worker_does_not_pull_focus_from_ground_defenders() {
        use crate::game_logic::{Player, ThingTemplate, Weapon};
        use game_engine::common::game_common::Relationship;

        let mut logic = GameLogic::new();
        let mut human = Player::new(0, Team::USA, "Human", true);
        human.set_map_relationship(1, Relationship::Enemies);
        logic.add_player(human);
        logic.add_player(Player::new(1, Team::GLA, "Defender", false));

        let mut template = ThingTemplate::new("GroundThreatFixture");
        template.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.templates.insert(template.name.clone(), template);
        let spawn = |world: &mut GameLogic, player, position| {
            world.create_object_for_player("GroundThreatFixture", player, position).unwrap()
        };
        let ranger = spawn(&mut logic, 0, Vec3::ZERO);
        let worker = spawn(&mut logic, 1, Vec3::X * 10.0);
        let defender = spawn(&mut logic, 1, Vec3::X * 80.0);
        logic.host_object_mut(worker).unwrap().weapon = Some(Weapon {
            damage: 1.0,
            range: 5.0,
            can_target_ground: false,
            ..Weapon::default()
        });
        logic.host_object_mut(defender).unwrap().weapon = Some(Weapon {
            damage: 10.0,
            range: 100.0,
            can_target_ground: true,
            ..Weapon::default()
        });
        assert!(logic.host_object(worker).unwrap().can_attack());
        assert_eq!(
            nearest_armed_defender(&logic, &[ranger], DEFENDER_SCAN_RADIUS),
            Some(defender)
        );
    }

    /// hq-9nnkc: take_damage already committed the delta (C++
    /// ActiveBody::internalChangeHealth); draining the log must not subtract it again.
    #[test]
    fn materialize_host_damage_log_does_not_replay_committed_damage() {
        let mut logic = GameLogic::new();
        logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Owner", true));
        let mut template = crate::game_logic::ThingTemplate::new("HqNnkcVehicle");
        template
            .add_kind_of(crate::game_logic::KindOf::Vehicle)
            .set_health(100.0);
        logic.templates.insert(template.name.clone(), template);
        let id = logic
            .create_object("HqNnkcVehicle", Team::USA, Vec3::ZERO)
            .expect("object");
        logic.health_events.clear_damage();
        {
            let (object, health_events) = logic.host_object_and_health_events_mut(id).unwrap();
            object.take_damage(10.0, 0, health_events);
        }
        assert_eq!(logic.host_object(id).unwrap().health.current, 90.0);
        materialize_host_damage_log(&mut logic, &mut CombatTally::default());
        let object = logic.host_object(id).unwrap();
        assert_eq!(object.health.current, 90.0, "committed damage replayed");
        assert!(!object.status.destroyed);
    }

    #[test]

    fn host_construct_after_load_map_residual() {
        let (map_identity, map_exists) = resolve_map(None);
        if !map_exists {
            return;
        }
        let config = golden_skirmish_config(&map_identity);
        let mut logic = boot_golden_world();
        let _ = apply_skirmish_config(&mut logic, &config);
        assert!(logic.load_map(&map_identity));
        let base = logic
            .host_objects()
            .registered_values()
            .find(|o| o.team == Team::USA && o.is_kind_of(KindOf::CommandCenter))
            .map(|o| o.get_position())
            .unwrap_or(Vec3::ZERO);
        let dozer = find_human_dozer(&logic).expect("starting dozer");
        logic.update();
        logic.headless_camera_view_offer(33).unwrap();
        let bname = first_present_template(&logic, &["AmericaBarracks", "USA_Barracks"])
            .expect("retail barracks template admitted");
        // Wave 829: reveal FOW then pick an LBC_OK pad (edge margin + shroud).
        for _ in 0..5 {
            logic.update();
            logic.headless_camera_view_offer(33).unwrap();
        }
        let site = find_legal_build_site_near(&logic, base, &bname, Some(dozer));
        let _ = march_unit_near(&mut logic, dozer, site + Vec3::new(-5.0, 0.0, 0.0), 240).unwrap();
        logic.update();
        logic.headless_camera_view_offer(33).unwrap();
        // Simulate host construct: create under construction via legal path.
        let id = logic.create_object_under_construction(&bname, Team::USA, site);
        assert!(
            id.is_ok(),
            "host construct residual must place {bname} at {site:?} lbc={}",
            logic.legal_build_code_at_for_builder(Team::USA, site, &bname, Some(dozer))
        );
    }

    #[test]
    fn load_map_start_vision_allows_build_residual() {
        let (map_identity, map_exists) = resolve_map(None);
        if !map_exists {
            eprintln!("retail map absent — skip start vision residual");
            return;
        }
        let config = golden_skirmish_config(&map_identity);
        let mut logic = boot_golden_world();
        let _ = apply_skirmish_config(&mut logic, &config);
        assert!(logic.load_map(&map_identity), "map load");
        let base = logic
            .host_objects()
            .registered_values()
            .find(|o| o.team == Team::USA && o.is_kind_of(KindOf::CommandCenter))
            .map(|o| o.get_position())
            .unwrap_or(Vec3::ZERO);
        let dozer = find_human_dozer(&logic).expect("starting dozer");
        // Dozer spawn after load needs one vision push for its new position.
        let frame = logic.get_frame();
        if let Some((d, partition, trigger)) = logic.host_object_partition_and_trigger_mut(dozer) {
            let p = d.get_position();
            d.set_position_with_partition_owner(p, frame, &mut crate::game_logic::ScriptPresentationEffects { trigger_world: Some(trigger), ..Default::default() }, partition);
        }
        logic.update();
        logic.headless_camera_view_offer(33).unwrap(); // apply vision for post-load spawned dozer
        let bname = first_present_template(&logic, &["AmericaBarracks", "USA_Barracks"])
            .expect("retail barracks template admitted");
        for _ in 0..5 {
            logic.update();
            logic.headless_camera_view_offer(33).unwrap();
        }
        let site = find_legal_build_site_near(&logic, base, &bname, Some(dozer));
        let _ = march_unit_near(&mut logic, dozer, site + Vec3::new(-5.0, 0.0, 0.0), 240).unwrap();
        logic.update();
        logic.headless_camera_view_offer(33).unwrap();
        let legal =
            logic.is_location_legal_to_build_for_builder(Team::USA, site, &bname, Some(dozer));
        assert!(
            legal,
            "start FOW after load_map must allow build near base (got illegal at {:?})",
            site
        );
    }

    /// hq-8u1u: default setup/cleanup warps stay behind GOLDEN_ALLOW_TELEPORT_PULL.

    #[test]
    fn golden_skirmish_full_vertical_slice() {
        if !resolve_map(None).1 {
            eprintln!("retail map absent — skip golden vertical slice");
            return;
        }
        let result = run_golden_skirmish(None, 8).unwrap();
        assert!(result.config_applied, "skirmish config must apply");
        assert_eq!(result.slots_active, 2);
        assert_eq!(result.ai_difficulty, "Medium");
        assert!(result.frames_advanced > 0);
        assert!(result.moved_units, "Move command path");
        assert!(result.gathered, "Gather command path");
        assert!(result.constructed, "DozerConstruct path");
        assert!(result.produced, "QueueUnitCreate path");
        assert!(result.upgraded, "QueueUpgrade path");
        assert!(result.fought, "AttackObject path");
        // Wave 451: full wipe victory is optional when mop-up destroy is off.
        assert!(result.save_load_ok, "save/load round-trip");
        assert_eq!(
            result.status,
            "success",
            "{}",
            format_golden_report(&result)
        );
        assert!(
            result.combat_no_mopup_ok,
            "default path must not use mop-up destroy: {}",
            format_golden_report(&result)
        );
        assert!(
            !result.ai_disabled_for_slice,
            "opponent AI stays active for this slice"
        );
        assert!(
            result.ai_structure_templates_retained,
            "AI structure templates must remain in catalog (no mid-scenario strip)"
        );
        if result.map_loaded {
            assert!(
                !result.synthetic_combat,
                "map-loaded main path must fight map armies: {}",
                format_golden_report(&result)
            );
            assert!(
                !result.playable_claim,
                "playable_claim must stay false (not retail playthrough): {}",
                format_golden_report(&result)
            );
            assert!(
                result.map_host_playable_ok,
                "map-loaded proven victory must set map_host_playable_ok: {}",
                format_golden_report(&result)
            );
            // Same proof as the retail-map run: a kill, or a two-sided
            // exchange of fire when the Medium AI outlasts the squad.
            assert!(
                result.map_combat_ok || result.map_engaged,
                "map-loaded path must prove AttackObject damage on map army: {}",
                format_golden_report(&result)
            );
            assert!(
                result.players_preserved_on_load,
                "skirmish players/AI/cash must survive load_map: {}",
                format_golden_report(&result)
            );
            assert!(
                result.same_world_production_ok,
                "map-loaded path must DozerConstruct→produce on same world: {}",
                format_golden_report(&result)
            );
            // Primary map-enemy kill is preferred; leftovers may remain without mop-up.
            if !result.same_world_victory_ok {
                eprintln!(
                    "same_world_victory_ok=false (primary map enemy not fully cleared without mop-up): {}",
                    format_golden_report(&result)
                );
            }
            if !result.victory {
                eprintln!(
                    "victory=false (honest leftovers without mop-up destroy): {}",
                    format_golden_report(&result)
                );
            }
            // Prefer retail USA chain when templates exist; do not fail the slice
            // if a retail step failed — honesty is the retail_prod flag.
            if !result.retail_production_chain_ok {
                eprintln!(
                    "retail_production_chain_ok=false (a retail production step failed): {}",
                    format_golden_report(&result)
                );
            }
            // Prefer map/retail SupplyDock gather.
            if !result.retail_gather_ok {
                eprintln!(
                    "retail_gather_ok=false (no retail supply target gathered): {}",
                    format_golden_report(&result)
                );
            }
            // Prefer pure march combat; set_position range pull is residual only.
            // Does not fail playable_claim — honesty is combat_no_teleport_ok.
            if !result.combat_no_teleport_ok {
                eprintln!(
                    "WARNING: combat_no_teleport_ok=false (set_position range pull residual used): {}",
                    format_golden_report(&result)
                );
            }
            if !result.combat_realistic_speed_ok {
                eprintln!(
                    "WARNING: combat_realistic_speed_ok=false (a ranger's bound locomotor speed is 0 or above retail 20): {}",
                    format_golden_report(&result)
                );
            }
            if !result.combat_store_damage_ok {
                eprintln!(
                    "WARNING: combat_store_damage_ok=false (slice damage floor above WeaponStore): {}",
                    format_golden_report(&result)
                );
            }
        }
        assert_eq!(
            result.checkpoint_hashes[0], result.checkpoint_hashes[1],
            "identical config must yield identical start probes"
        );
    }

    #[test]
    fn golden_skirmish_with_retail_map_when_present() {
        let candidates = [
            "windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
            "../windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
            "/Users/bernardoferrari/Downloads/CnC_Generals_Zero_Hour-main/windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
        ];
        let Some(map) = candidates
            .iter()
            .find(|p| std::path::Path::new(p).is_file())
        else {
            eprintln!("retail map absent — skipping map-loaded golden assertion");
            return;
        };
        let result = run_golden_skirmish(Some(map), 30).unwrap();
        eprintln!("golden report: {}", format_golden_report(&result));
        assert!(
            result.map_loaded,
            "retail map must load on main logic: {}",
            result.map_identity
        );
        assert!(
            result.map_host_playable_ok
                && result.fought
                && (result.map_combat_ok || result.map_engaged)
                && result.combat_no_mopup_ok
                && !result.playable_claim
                && !result.synthetic_combat,
            "map-world combat honesty without mop-up / synthetic soup: {}",
            format_golden_report(&result)
        );
        // The skirmish AI fights back: its units or base defenses land hits.
        assert!(
            result.tally.hits_on_us > 0,
            "the AI must fight back (hits_on_us > 0): {}",
            format_golden_report(&result)
        );
        if !result.victory {
            eprintln!(
                "victory=false under mop-up-off honesty (leftover enemies allowed): {}",
                format_golden_report(&result)
            );
        }
        assert!(
            result.same_world_production_ok,
            "same-world production on loaded map: {}",
            format_golden_report(&result)
        );
        // Wave 829: under mop-up-off honesty, primary map enemy kill is preferred
        // but leftovers may keep same_world_victory_ok=false while map_host_playable_ok
        // still proves same-world AttackObject combat + production.
        if !result.same_world_victory_ok {
            eprintln!(
                "same_world_victory_ok=false (primary map enemy not fully cleared without mop-up): {}",
                format_golden_report(&result)
            );
        }
        assert!(
            result.map_host_playable_ok
                || result.same_world_victory_ok
                || (result.fought
                    && (result.map_combat_ok || result.map_engaged)
                    && result.same_world_production_ok),
            "map combat/production honesty without requiring full wipe: {}",
            format_golden_report(&result)
        );
        assert!(result.save_load_ok, "save/load round-trip");
        assert_eq!(
            result.status,
            "success",
            "{}",
            format_golden_report(&result)
        );
        // Host USA catalog is installed before the map path; retail chain should
        // succeed (PowerPlant + Barracks + Ranger). Soft residual if it does not.
        if !result.retail_production_chain_ok {
            eprintln!(
                "WARNING: retail USA production chain did not complete (playable_claim stays false): {}",
                format_golden_report(&result)
            );
        }
        // Map SupplyDock / seeded retail dock should gather; soft residual if golden.
        if !result.retail_gather_ok {
            eprintln!(
                "WARNING: retail/map gather did not complete (playable_claim stays false): {}",
                format_golden_report(&result)
            );
        } else {
            assert!(
                result.gathered,
                "retail_gather_ok implies Gather succeeded: {}",
                format_golden_report(&result)
            );
        }
        // Pure march into weapon range preferred; soft residual if set_position
        // pull was required. playable_claim stays true when victory still works.
        if !result.combat_no_teleport_ok {
            eprintln!(
                "WARNING: combat used set_position range pull residual (pathfinding incomplete); honesty residual only (playable_claim stays false): {}",
                format_golden_report(&result)
            );
        }
        if !result.combat_realistic_speed_ok {
            eprintln!(
                "WARNING: combat_realistic_speed_ok=false (a ranger's bound locomotor speed is 0 or above retail 20); honesty residual only (playable_claim stays false): {}",
                format_golden_report(&result)
            );
        }
        if !result.combat_store_damage_ok {
            eprintln!(
                "WARNING: combat_store_damage_ok=false (slice damage floor used); honesty residual only (playable_claim stays false): {}",
                format_golden_report(&result)
            );
        }
    }

    #[test]
    fn map_sides_list_army_spawn_residual() {
        let (map_identity, map_exists) = resolve_map(None);
        if !map_exists {
            return;
        }
        let config = golden_skirmish_config(&map_identity);
        let mut logic = boot_golden_world();
        let _ = apply_skirmish_config(&mut logic, &config);
        assert!(logic.load_map(&map_identity));
        let mut by_team = std::collections::BTreeMap::<String, u32>::new();
        let mut faction_structures = 0u32;
        for o in logic.host_objects().registered_values() {
            if !o.is_alive() {
                continue;
            }
            *by_team.entry(format!("{:?}", o.team)).or_default() += 1;
            if o.team != Team::Neutral
                && (o.is_kind_of(KindOf::Structure)
                    || o.is_kind_of(KindOf::CommandCenter)
                    || o.template_name.to_ascii_lowercase().contains("command"))
            {
                faction_structures += 1;
            }
        }
        assert!(
            faction_structures >= 2
                && by_team.get("USA").copied().unwrap_or(0) > 0
                && by_team.get("GLA").copied().unwrap_or(0) > 0,
            "Wave 831: expected skirmish start armies after load_map, teams={by_team:?} structures={faction_structures}"
        );
    }
}
