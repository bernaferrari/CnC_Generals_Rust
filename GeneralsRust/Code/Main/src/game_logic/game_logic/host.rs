//! World identity, live systems and the owners of a single match.
#![allow(non_snake_case, unused_imports, dead_code)]
use super::authority::*;
use super::construct::*;
use super::crate_tick::*;
use super::player::*;
use super::prelude::*;
use super::script_camera::*;
use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CampaignSessionKind {
    #[default]
    None,
    Campaign,
    Challenge,
}

/// Accepted immutable host template baseline restored before map overrides.
/// Uses lazy copy-on-write (`MatchesLive`) so worlds without Map.ini overrides
/// never hold a duplicate 2,115-entry `HashMap<String, ThingTemplate>` in RAM.
#[derive(Clone)]
pub(crate) enum ReceivingTemplateBaseline {
    MatchesLive,
    Snapshot(std::sync::Arc<HashMap<String, ThingTemplate>>),
}

/// Diagnostic counters only. Never serialized or consulted by simulation.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub(crate) struct TickWork {
    pub movement_us: u64,
    pub combat_us: u64,
    pub impacts_us: u64,
    pub partition_us: u64,
    pub vision_us: u64,
    pub scans: usize,
    pub contacts: usize,
    pub heat_rays: usize,
    pub air_merges: usize,
    pub busiest_contact: Option<(u32, usize)>,
}

/// Changes relative to the host's last complete draw. A stopped actor
/// still needs its final transform until that collection is replaced.
#[cfg(feature = "game_client")]
#[derive(Default)]
pub(crate) struct WorkerPoseChanges {
    pub(crate) retired: Vec<ObjectId>,
    pub(crate) settled: std::collections::BTreeSet<ObjectId>,
}

/// Reservations, movement and repair rosters share the match lifetime.
/// Each retains its own ordered save records and C++ release policy.
#[derive(Default)]
pub(in crate::game_logic) struct Airfields {
    /// C++ ParkingPlaceBehavior `m_spaces`: exact per-airfield reservation
    /// records, sized from authored NumRows × NumCols rather than a generic
    /// container roster or retail-name capacity.
    pub(super) parking: generals_sim::airfield_parking::AirfieldParking,
    /// C++ ParkingPlaceBehavior runway in-use (airfield → runway slots → jet).
    pub(super) runways: generals_sim::airfield_runways::AirfieldRunways,
    /// C++ `HeliTakeoffOrLandingState` two-point climb/descent (NeedsRunway=No).
    pub(super) helipad_motion: generals_sim::helipad_motion::HelipadMotions,
    /// C++ ParkingPlaceBehavior ordered healees and pulse deadline.
    pub(super) healing: generals_sim::airfield_healing::AirfieldHealingRoster,

    /// C++ FlightDeckBehavior runtime stalls / launch-wave / designated orders.
    pub(in crate::game_logic) flight_decks: std::collections::HashMap<
        ObjectId,
        crate::game_logic::host_flight_deck::HostFlightDeckState,
    >,
}

impl Airfields {
    pub(super) fn clear(&mut self) {
        self.parking.clear();
        self.runways.clear();
        self.helipad_motion.clear();
        self.healing.clear();
        self.flight_decks.clear();
    }
}

/// In-flight DeliverPayload missions. Reset in the original callback order.
#[derive(Default)]
pub(crate) struct PayloadFlights {
    pub(crate) carpet_bomb:
        crate::game_logic::host_carpet_bomb_flight::HostCarpetBombFlightRegistry,
    pub(crate) artillery_barrage:
        crate::game_logic::host_artillery_barrage_flight::HostArtilleryBarrageFlightRegistry,
    pub(crate) a10_strike: generals_sim::a10_delivery::A10DeliveryRegistry,
    pub(crate) daisy_cutter:
        crate::game_logic::host_daisy_cutter_flight::HostDaisyCutterFlightRegistry,
    pub(crate) anthrax_bomb:
        crate::game_logic::host_anthrax_bomb_flight::HostAnthraxBombFlightRegistry,
    pub(crate) cluster_mines: generals_sim::delivery_flight::ClusterMinesFlightRegistry,
    pub(crate) emp_pulse: crate::game_logic::host_emp_pulse_flight::HostEmpPulseFlightRegistry,
}

impl PayloadFlights {
    pub(super) fn clear(&mut self) {
        self.carpet_bomb.clear();
        self.artillery_barrage.clear();
        self.a10_strike.clear();
        self.daisy_cutter.clear();
        self.anthrax_bomb.clear();
        self.cluster_mines.clear();
        self.emp_pulse.clear();
    }
}

include!("host/admission.rs");
include!("host/presentation.rs");
include!("host/tick.rs");
include!("host/weapons.rs");
include!("host/units.rs");
include!("host/powers.rs");
include!("host/script.rs");

include!("host_parts.rs");

pub struct GameLogic {
    pub(crate) work: SimulationWork,
    pub(crate) view: WorldView,
    pub rules: SimulationRules,
    pub definitions: Box<WorldDefinitions>,
    pub(crate) battle: Battlefield,
    pub(crate) feedback: MatchFeedback,
    pub scenario: Box<ScenarioState>,
    pub(crate) services: Box<WorldDependencies>,
    /// Trigger membership for this host world. Objects keep only a weak
    /// handle so pose changes update this owner's slots without selecting an
    /// ambient game instance.
    pub(crate) host_trigger_world:
        std::sync::Arc<std::sync::Mutex<crate::game_logic::ScriptTriggerWorld>>,
    /// Team prototypes, instances, ID counters, and deletion notifications for
    /// this match. C++ exposes this through `TheTeamFactory`; Rust keeps the
    /// mutable simulation data on the owning host world.
    pub(crate) team_factory: gamelogic::team::TeamFactoryHandle,
    /// Canonical mutable Object values for this match. Ordinary reads, scripts,
    /// commands and save snapshots all borrow these same admitted objects.
    pub(crate) objects: HostObjectStore,
    pub(crate) roster: MatchRoster,
    pub(crate) economy: WorldEconomy,
    pub(crate) timing: MatchTiming,
    pub(crate) logistics: TransportOperations,
    pub(crate) weapons: WeaponSystems,
    /// Objects to destroy at end of frame
    pub(super) objects_to_destroy: VecDeque<DestructionEvent>,
    pub(crate) special_ops: Box<SpecialOperations>,
    #[cfg(test)]
    pub(super) observations: super::observations::TestObservations,
    pub(crate) behavior: UnitBehaviors,
    pub(crate) events: SimulationEvents,
    /// Pathfinding system for parallel path computation
    pub(crate) pathfinding_system: PathfindingSystem,
    /// Audio events queued this frame (mirrors C++ TheAudio pattern)
    /// In production, these would be sent to the audio engine
    pub queued_audio_events: crate::game_logic::SessionAudio,
    /// Presentation retry deadlines belong to this world, not ObjectId alone.
    pub(super) ambient_sound_retries: AmbientSoundRetries,
    /// Command queue for UI-generated commands
    pub command_queue: VecDeque<crate::command_system::GameCommand>,
    pub selection: WorldSelection,
    pub(in crate::game_logic) partition_manager: PartitionManager,
    pub(crate) mission: Box<MissionPresentation>,
}

impl GameLogic {
    /// Fixed-step leftover normalized to [0,1]: how far this world is through
    /// the current 30 Hz logic frame. Read by opt-in render interpolation;
    /// callers gate pause/freeze before using it.
    pub(crate) fn logic_interpolation_alpha(&self) -> f32 {
        (self.timing.simulation_clock.carried_seconds() / LOGIC_FRAME_TIMESTEP).clamp(0.0, 1.0)
    }

    /// Asset service bound to this world, not the thread's active service.
    pub(crate) fn application_assets(
        &self,
    ) -> Option<std::sync::Arc<std::sync::Mutex<crate::assets::AssetManager>>> {
        self.services.application_assets
            .clone()
            .or_else(|| self.services.main_services.asset_manager.lock().ok()?.clone())
    }
    /// Give a detached restore candidate access to mounted content while
    /// the current world retains the application's audio binding.
    pub(crate) fn lend_application_assets_for_restore(
        &mut self,
        assets: Arc<std::sync::Mutex<crate::assets::AssetManager>>,
    ) {
        self.services.application_assets = Some(assets);
    }

    pub(crate) fn bind_application_assets(
        &mut self,
        assets: std::sync::Arc<std::sync::Mutex<crate::assets::AssetManager>>,
    ) {
        // The native asset player belongs to this client. Headless matches
        // still use the world audio catalog for script and event semantics.
        #[cfg(feature = "game_client")]
        crate::lock_or_recover(&assets)
            .bind_engine_audio(gamelogic::helpers::TheAudio::of(&self.services.world_services));
        // C++ W3DProjectedShadow.cpp:1638-1649, :1828-1841 & W3DModelDraw.cpp:2825-2839:
        // wire live receiving AssetManager into W3DModelDraw's model-bounds and
        // sub-object name hooks so zero-sized decals/shadows and headlight hiding
        // query real W3D HLOD/mesh prototypes on this world without process globals.
        {
            let bounds_assets = std::sync::Arc::clone(&assets);
            gamelogic::object::draw::register_model_bounds_hook_in(
                &self.services.world_services,
                Some(std::sync::Arc::new(move |model_name: &str| {
                    let mut manager = bounds_assets.lock().ok()?;
                    let model = manager.load_w3d_model(model_name).ok()?;
                    if let Some(size) = model.constructor_projected_decal_size_xy(model_name, 1.0) {
                        return Some(([0.0, 0.0, 0.0], [size.x * 0.5, size.y * 0.5, 0.0]));
                    }
                    let min = model.bounding_box_min;
                    let max = model.bounding_box_max;
                    if min.is_finite() && max.is_finite() && max.cmpge(min).all() {
                        let center = (min + max) * 0.5;
                        let extent = (max - min) * 0.5;
                        Some((center.to_array(), extent.to_array()))
                    } else {
                        None
                    }
                })),
            );
            let subobj_assets = std::sync::Arc::clone(&assets);
            gamelogic::object::draw::register_sub_object_name_hook_in(
                &self.services.world_services,
                Some(std::sync::Arc::new(move |model_name: &str| {
                    let Ok(mut manager) = subobj_assets.lock() else {
                        return Vec::new();
                    };
                    let Ok(model) = manager.load_w3d_model(model_name) else {
                        return Vec::new();
                    };
                    let mut names = Vec::new();
                    for hlod in &model.hlods {
                        for lod in &hlod.lods {
                            for child in &lod.subobjects {
                                names.push(child.name.clone());
                            }
                        }
                        if let Some(agg) = &hlod.aggregates {
                            for child in &agg.subobjects {
                                names.push(child.name.clone());
                            }
                        }
                    }
                    names
                })),
            );
        }
        // Existing standalone and Win32 callbacks still use this world's
        // published adapter. Both paths share the same manager.
        *crate::lock_or_recover(&self.services.main_services.asset_manager) =
            Some(std::sync::Arc::clone(&assets));
        self.services.application_assets = Some(assets);
    }

    pub(crate) fn rank_points_to_add_at_game_start(&self) -> i32 {
        self.definitions.player_setup.rank_points_to_add_at_game_start
    }

    pub(crate) fn set_rank_points_to_add_at_game_start(&mut self, points: i32) {
        self.definitions.player_setup.rank_points_to_add_at_game_start = points;
    }
    /// Core player roster owned by this match, used by legacy Core callbacks.
    pub fn core_player_roster(
        &self,
    ) -> &std::sync::Arc<std::sync::RwLock<gamelogic::player::PlayerList>> {
        self.services.world_services.players()
    }
    /// Rank definitions used by this match's Core player callbacks.
    pub fn core_rank_info_store(
        &self,
    ) -> game_engine::common::owned_lock::ProjectedRwLock<
        gamelogic::system::engine_stores::WorldDefStores,
        gamelogic::system::rank_info::RankInfoStore,
    > {
        self.services.world_services.rank_info_store()
    }

    /// C++ GameLogic::m_rankLevelLimit of this match.
    pub fn rank_level_limit(&self) -> i32 {
        self.definitions.player_setup.rank_level_limit
    }

    /// This world's authored Rank.ini rows (C++ `TheRankInfoStore`), each
    /// granted science named through this world's receiving science catalog.
    pub fn authored_ranks(&self) -> crate::game_logic::AuthoredRanks {
        use crate::game_logic::{AuthoredRank, AuthoredRanks};
        let gameplay = self.services.world_services.common().ini.gameplay_defs.read();
        let ranks = &gameplay.rank;
        let facts = self
            .definitions.object_content
            .receiving_module_content
            .as_ref()
            .map(|content| content.science_facts());
        AuthoredRanks::from_rows(
            (1..=ranks.get_rank_level_count())
                .filter_map(|level| ranks.get_rank_info(level))
                .map(|rank| AuthoredRank {
                    skill_points_needed: rank.skill_points_needed,
                    science_purchase_points_granted: rank.science_purchase_points_granted as i32,
                    sciences_granted: rank
                        .sciences_granted
                        .iter()
                        .filter_map(|&science| facts.as_ref().and_then(|facts| facts.name(science)))
                        .map(str::to_owned)
                        .collect(),
                })
                .collect(),
        )
    }

    /// Retail ZH Rank.ini rows (SkillPointsNeeded, SciencePurchasePointsGranted)
    /// admitted into this world, for tests that do not parse Data/INI/Rank.ini.
    #[cfg(test)]
    pub(crate) fn admit_retail_rank_catalog_for_test(&self) {
        use crate::game_logic::host_science_rank::RETAIL_RANK_TABLE;
        let facts = self
            .definitions.object_content
            .receiving_module_content
            .as_ref()
            .map(|content| content.science_facts());
        let mut gameplay = self.services.world_services.common().ini.gameplay_defs.write();
        let ranks = &mut gameplay.rank;
        ranks.init();
        for row in &RETAIL_RANK_TABLE {
            let mut rank = game_engine::common::ini::ini_rank::RankInfo::new();
            rank.skill_points_needed = row.skill_points_needed;
            rank.science_purchase_points_granted = row.science_purchase_points_granted as u32;
            // SciencesGranted resolves through the world's admitted Science.ini.
            if let Some(facts) = facts.as_ref() {
                rank.sciences_granted = facts.science(row.science_granted).into_iter().collect();
            }
            ranks.add_rank(rank).unwrap();
        }
    }

    /// C++ GameLogic.h:206-209; changing the cap does not reset player ranks.
    pub fn set_rank_level_limit(&mut self, limit: i32) {
        self.definitions.player_setup.rank_level_limit = limit.max(1);
    }

    /// Freeze a Send-safe W3DModelDraw identity for one admitted object
    /// generation. Mutable playback remains owned by the RenderPipeline.
    pub(crate) fn live_draw_playback_identity(
        &self,
        object: &Object,
    ) -> crate::assets::LiveDrawPlaybackIdentity {
        Self::live_draw_playback_identity_in_world(
            &self.view.live_draw_playback_world,
            self.view.visual_world_epoch,
            object,
        )
    }

    pub(in crate::game_logic) fn live_draw_playback_identity_in_world(
        world: &Arc<()>,
        epoch: u64,
        object: &Object,
    ) -> crate::assets::LiveDrawPlaybackIdentity {
        crate::assets::LiveDrawPlaybackIdentity::new(
            Arc::clone(world),
            Arc::clone(&object.display.visual_draw_identity_token),
            epoch,
            object.id.0,
            object.display.visual_object_generation,
        )
        .with_native_pose(object.native_pose_revision(), object.get_transform_matrix())
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn matches_live_draw_playback_identity(
        &self,
        object: &Object,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
    ) -> bool {
        identity.matches_birth(
            &self.view.live_draw_playback_world,
            &object.display.visual_draw_identity_token,
            self.view.visual_world_epoch,
            crate::assets::NativeDrawOwnerId::Actor(object.id.0),
            object.display.visual_object_generation,
        )
    }

    /// Bind this instance's WorldServices (nested CommonServices), MainServices,
    /// and logic random stream for the duration of `f` only. Nested restore is
    /// stack-based; a peer instance left alive on the same thread cannot observe
    /// these binds after
    /// return. Prefer this over leaving services published until Drop.
    pub fn with_own_services<R>(&self, f: impl FnOnce() -> R) -> R {
        let world = std::sync::Arc::clone(&self.services.world_services);
        let main = std::sync::Arc::clone(&self.services.main_services);
        let logic_random = self.timing.logic_random.clone();
        crate::main_services::with_main_services(&main, || {
            gamelogic::system::engine_stores::with_world_services(&world, || {
                game_engine::common::random_value::with_session_random(&logic_random, f)
            })
        })
    }

    /// Mutable variant of [`Self::with_own_services`].
    /// Bind this world's services, as C++ does when it replaces the running game.
    pub(crate) fn publish_services(&self) {
        use gamelogic::system::engine_stores;

        let services = &self.services.world_services;
        if !engine_stores::is_services_active(services) {
            engine_stores::install_services(std::sync::Arc::clone(services));
        }
    }

    pub(crate) fn with_own_services_mut<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let world = std::sync::Arc::clone(&self.services.world_services);
        let main = std::sync::Arc::clone(&self.services.main_services);
        let logic_random = self.timing.logic_random.clone();
        crate::main_services::with_main_services(&main, || {
            gamelogic::system::engine_stores::with_world_services(&world, || {
                game_engine::common::random_value::with_session_random(&logic_random, || f(self))
            })
        })
    }

    #[cfg(test)]
    pub(crate) fn install_as_active_stores(&self) {
        // Transitional: publishes World + Main for nested free-function bridges
        // (active_services, localization, destroy log, …). Prefer with_own_services
        // for call-scoped publish; this leaves the bags bound until Drop/uninstall.
        let bundle = Arc::clone(&self.services.world_services);
        if !gamelogic::system::engine_stores::is_services_active(&bundle) {
            gamelogic::system::engine_stores::install_services(bundle);
        }
        let main = Arc::clone(&self.services.main_services);
        let already_main = crate::main_services::try_main_services()
            .is_some_and(|active| Arc::ptr_eq(&active, &main));
        if !already_main {
            crate::main_services::install_main_services(main);
        }
    }
}

impl Drop for GameLogic {
    fn drop(&mut self) {
        // Logical owner teardown clears this exact grid, including literal
        // direct-delete residuals. Drop never needs an Object operation loan.
        crate::lock_or_recover(self.services.world_services.shroud()).clear_host_scalar_grid();
        // C++ TheUpgradeCenter/TheAI live and die with the owning world.
        // A retired match can never be restored, even after repeated switches.
        gamelogic::system::engine_stores::retire_services(&self.services.world_services);
        crate::main_services::retire_main_services(&self.services.main_services);
    }
}

/// Ownership: the per-world weather state, its normalization rules, the
/// WorldInfo application logic, and the save/load serde shape live in
/// `generals_sim::weather`. This re-export keeps the legacy
/// `game_logic::game_logic::RuntimeWeatherState` path working unchanged.
pub use generals_sim::weather::RuntimeWeatherState;

impl GameLogic {
    pub(crate) fn set_script_input_enabled(&mut self, enabled: bool) {
        self.scenario.scripting.script_input_enabled = enabled;
    }

    pub(crate) fn script_input_enabled(&self) -> bool {
        self.scenario.scripting.script_input_enabled
    }
}

impl HostObjectStore {
    fn projectile_birth(
        &self,
        id: ObjectId,
        template: &str,
        epoch: u64,
    ) -> Result<(u64, u64), String> {
        let actor = self
            .get(&id)
            .ok_or_else(|| format!("projectile {id:?} references missing world Object"))?;
        if template.is_empty() || !actor.identity.template_name.eq_ignore_ascii_case(template) {
            return Err(format!(
                "projectile {id:?} template differs from its factory Object"
            ));
        }
        Ok((actor.display.visual_object_generation, epoch))
    }
}

impl GameLogic {
    /// Rebind runtime-only projectile identities after restoring the object arena.
    pub(crate) fn rebind_projectile_actor_births(&mut self) -> Result<(), String> {
        let epoch = self.view.visual_world_epoch;
        for shot in self.weapons.combat_system.projectiles_mut() {
            if shot.owns_receiving_actor() {
                shot.projectile_actor_birth = Some(self.objects.projectile_birth(
                    shot.id,
                    &shot.projectile_object_name,
                    epoch,
                )?);
            }
        }
        Ok(())
    }

    /// Check the same ordered shots that will be serialized. A live actor
    /// with the right template but a newer birth cannot inherit the flight.
    pub(crate) fn checked_projectile_snapshot(
        &self,
    ) -> Result<crate::game_logic::combat::LiveProjectileArenaSnapshot, String> {
        let arena = self.weapons.combat_system.live_projectile_arena_snapshot();
        for shot in &arena.projectiles {
            if shot.owns_receiving_actor() {
                let birth = self.objects.projectile_birth(
                    shot.id,
                    &shot.projectile_object_name,
                    self.view.visual_world_epoch,
                )?;
                if Some(birth) != shot.projectile_actor_birth {
                    return Err(format!(
                        "projectile {:?} does not own its world Object birth",
                        shot.id
                    ));
                }
            }
        }
        Ok(arena)
    }
}

impl GameLogic {
    /// C++ GameLogicDispatch.cpp:1762-1787 (MSG_SELF_DESTRUCT): walk players in
    /// slot-index order and pick the first mutual ally for whom
    /// `TheVictoryConditions->hasSinglePlayerBeenDefeated(otherPlayer)` is false.
    pub(crate) fn living_mutual_ally_in_slot_order(&self, player_id: u32) -> Option<u32> {
        use game_engine::common::game_common::Relationship;
        for (&other, other_player) in &self.roster.players {
            if other == player_id {
                continue;
            }
            if self.player_relationship(player_id, other) == Relationship::Allies
                && self.player_relationship(other, player_id) == Relationship::Allies
            {
                if crate::game_logic::victory_conditions::host_has_single_player_been_defeated(
                    &self.scenario.victory.victory_conditions,
                    other_player,
                    &self.roster.players,
                    self.objects.read(),
                ) {
                    continue;
                }
                return Some(other);
            }
        }
        None
    }
}

impl WorldDefinitions {
    pub(crate) fn receiving_template_baseline_map(
        &self,
    ) -> Option<&HashMap<String, ThingTemplate>> {
        match self.object_content.receiving_template_baseline.as_ref()? {
            ReceivingTemplateBaseline::MatchesLive => Some(&self.templates),
            ReceivingTemplateBaseline::Snapshot(arc) => Some(arc.as_ref()),
        }
    }

    pub(crate) fn receiving_template_baseline_snapshot(&self) -> Option<ReceivingTemplateBaseline> {
        match self.object_content.receiving_template_baseline.as_ref()? {
            ReceivingTemplateBaseline::MatchesLive => Some(ReceivingTemplateBaseline::Snapshot(
                std::sync::Arc::new(self.templates.clone()),
            )),
            ReceivingTemplateBaseline::Snapshot(arc) => Some(ReceivingTemplateBaseline::Snapshot(
                std::sync::Arc::clone(arc),
            )),
        }
    }
}
