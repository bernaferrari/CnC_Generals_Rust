//! Instance-owned matches. Definition sources are shared, while startup,
//! commands and simulation updates belong to the receiving world.
//! The scoped service adapters do not guarantee complete ambient isolation.

mod ai_match;
mod observations;
pub use observations::{PreviewDefense, PreviewScene, SceneryPlacement};

mod retail;

use crate::game_logic::GameLogic;
pub use retail::{HARNESS_MAP, HarnessAssetError, RetailWorldDefinitions, SharedSkirmishAssets};
pub(crate) use retail::{explicit_retail_install, explicit_retail_map};

/// A bounded observation of one world, not a complete simulation snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkirmishObservation {
    pub frame: u32,
    pub logic_crc: u32,
    pub object_count: usize,
    pub players: Vec<(u32, u32, usize)>,
    /// Match seed and the logic stream's current C++ ADC state words.
    pub base_seed: u32,
    pub random_state: [u32; 6],
    /// FNV-1a over every registered object's id, template, owner, quantized
    /// position and health: catches gameplay divergence the CRC does not cover.
    pub world_digest: u64,
}

/// A headless game instance with its own `GameLogic`.
pub struct HeadlessSkirmish {
    logic: GameLogic,
}

impl HeadlessSkirmish {
    /// Admit the shared content into a fresh world and start the skirmish.
    /// Must run on the thread that will drive the instance.
    pub fn start(assets: &SharedSkirmishAssets, seed: u32) -> Result<Self, String> {
        Ok(Self::from_prepared(assets.prepare_skirmish(seed)?))
    }

    /// Pin movement and combat timing for a reference run before the first
    /// logic tick. Ordinary runs use the build's configured rules.
    pub fn start_with_motion_rules(
        assets: &SharedSkirmishAssets,
        seed: u32,
        rules: generals_sim::world_rules::MotionRules,
    ) -> Result<Self, String> {
        let mut logic = assets.prepare_skirmish(seed)?;
        logic.apply_motion_rules(rules);
        Ok(Self::from_prepared(logic))
    }

    fn from_prepared(logic: GameLogic) -> Self {
        let mut game = Self { logic };
        // Hand out the world after its first logic frame, when a player first
        // has control: C++ DozerAIUpdate::getMostRecentCommand only selects a
        // task whose m_taskOrderFrame is above 0, so a frame-0 order is inert.
        game.advance();
        game
    }

    /// The instance's world, for read-only observation between frames.
    pub fn logic(&self) -> &GameLogic {
        &self.logic
    }

    /// Full authority for scenario authors and integration fixtures only.
    #[cfg(feature = "scenario-authoring")]
    pub fn scenario_logic_mut(&mut self) -> &mut GameLogic {
        &mut self.logic
    }

    /// Capture a local command panel and its visible combat observations together.
    /// Clients that only need input validation can still use `preview_commands`.
    pub fn capture_scene(
        &mut self,
        player: u32,
        selected: Vec<crate::game_logic::ObjectId>,
    ) -> Result<crate::presentation_frame::SceneCapture, String> {
        crate::presentation_frame::SceneCapture::capture(&mut self.logic, player, selected)
    }

    /// Capture offers against the same world that will receive the commands.
    pub fn build_command_frame(
        &mut self,
        player: u32,
        selected: Vec<crate::game_logic::ObjectId>,
    ) -> Result<crate::presentation_frame::CommandFrame, String> {
        crate::presentation_frame::CommandFrame::capture(&mut self.logic, player, selected)
    }

    /// Revalidate local input without claiming the next frame's presentation events.
    pub fn preview_commands(
        &mut self,
        player: u32,
        selected: Vec<crate::game_logic::ObjectId>,
    ) -> Result<crate::presentation_frame::CommandFrame, String> {
        crate::presentation_frame::CommandFrame::preview(&mut self.logic, player, selected)
    }

    /// Recheck a displayed offer against this match at dispatch. A stale
    /// quote cannot authorize spending or target another world's actor.
    pub fn resolve_command(
        &self,
        frame: &crate::presentation_frame::CommandFrame,
        source: crate::game_logic::ObjectId,
        name: &str,
        position: Option<glam::Vec3>,
        target: Option<crate::game_logic::ObjectId>,
    ) -> anyhow::Result<crate::command_system::CommandType> {
        frame.resolve(&self.logic, source, name, position, target)
    }

    pub fn destroy_object(
        &mut self,
        id: crate::game_logic::ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        self.logic.destroy_object(id)
    }

    /// Build a frozen presentation frame on this instance's own services scope.
    pub fn build_presentation_frame(
        &mut self,
        local_player_id: u32,
    ) -> Result<crate::presentation_frame::PresentationFrame, String> {
        self.logic.with_own_services_mut(|logic| {
            crate::presentation_frame::PresentationFrame::try_build_from_logic(
                logic,
                local_player_id,
            )
        })
    }

    /// Authored default build placement angle (radians) for a structure template.
    pub fn placement_orientation(&self, template_name: &str) -> f32 {
        self.logic.placement_preview_facts(template_name).0
    }

    /// Advance one logic frame.
    pub fn advance(&mut self) {
        self.logic.with_own_services_mut(GameLogic::update);
    }

    /// Partial Rust logic checksum (not the retail C++ checksum).
    pub fn logic_crc(&self) -> u32 {
        self.logic.logic_crc()
    }

    /// Advance one logic frame and return the logic CRC after it.
    pub fn step(&mut self) -> u32 {
        self.advance();
        self.logic_crc()
    }

    /// `(player id, supplies, live objects owned)` in player-id order.
    pub fn player_summary(&self) -> Vec<(u32, u32, usize)> {
        let mut players: Vec<_> = self.logic.get_players().values().collect();
        players.sort_unstable_by_key(|player| player.id);
        players
            .into_iter()
            .map(|player| {
                let owned = self
                    .logic
                    .host_objects()
                    .registered_values()
                    .filter(|object| object.owner_player_id == Some(player.id))
                    .count();
                (player.id, player.resources.supplies, owned)
            })
            .collect()
    }

    pub fn frame(&self) -> u32 {
        self.logic.get_frame()
    }

    pub fn object_count(&self) -> usize {
        self.logic.host_objects().registered_len()
    }

    /// Observe owned state without advancing the simulation. This intentionally
    /// covers only the listed fields and the partial Rust logic checksum.
    pub fn observe(&self) -> SkirmishObservation {
        SkirmishObservation {
            frame: self.frame(),
            logic_crc: self.logic_crc(),
            object_count: self.object_count(),
            players: self.player_summary(),
            base_seed: self.logic.timing.logic_base_seed,
            random_state: self.logic.timing.logic_random.seed_words(),
            world_digest: self.world_digest(),
        }
    }

    fn world_digest(&self) -> u64 {
        fn mix(hash: &mut u64, bytes: &[u8]) {
            for byte in bytes {
                *hash ^= u64::from(*byte);
                *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        let mut objects: Vec<_> = self.logic.host_objects().registered_values().collect();
        objects.sort_unstable_by_key(|object| object.id.0);
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for object in objects {
            let position = object.get_position();
            mix(&mut hash, &object.id.0.to_le_bytes());
            mix(&mut hash, object.get_template().name.as_bytes());
            mix(
                &mut hash,
                &object.owner_player_id.unwrap_or(u32::MAX).to_le_bytes(),
            );
            for axis in [position.x, position.y, position.z] {
                mix(&mut hash, &((axis * 16.0).round() as i64).to_le_bytes());
            }
            mix(
                &mut hash,
                &((object.health_fraction() * 1024.0).round() as i32).to_le_bytes(),
            );
        }
        hash
    }

    /// `true` when `point` (ground plane x/z) lies inside `id`'s footprint.
    pub fn footprint_contains(
        &self,
        id: crate::game_logic::ObjectId,
        point: glam::Vec3,
    ) -> Option<bool> {
        let object = self.logic.host_objects().lookup(&id)?;
        let center = object.get_position();
        let shape = object.geometry_info();
        let (dx, dz) = (point.x - center.x, point.z - center.z);
        Some(match shape.geom_type {
            crate::game_logic::HostGeometryType::Box => {
                let (sin, cos) = object.get_orientation().sin_cos();
                let along = dx * cos + dz * sin;
                let across = -dx * sin + dz * cos;
                along.abs() < shape.major_radius && across.abs() < shape.minor_radius
            }
            _ => dx * dx + dz * dz < shape.major_radius * shape.major_radius,
        })
    }

    /// `(id, under construction, construction fraction)` of `player`'s `name` objects.
    pub fn construction(
        &self,
        player: u32,
        name: &str,
    ) -> Vec<(crate::game_logic::ObjectId, bool, f32)> {
        let mut sites: Vec<_> = self
            .logic
            .host_objects()
            .registered_values()
            .filter(|object| object.owner_player_id == Some(player))
            .filter(|object| object.get_template().name.eq_ignore_ascii_case(name))
            .map(|object| {
                (
                    object.id,
                    object.status.under_construction,
                    object.work.construction.percent,
                )
            })
            .collect();
        sites.sort_unstable_by_key(|site| site.0.0);
        sites
    }

    /// Authored `BuildTime` seconds of the loaded `name` template.
    pub fn template_build_seconds(&self, name: &str) -> Option<f32> {
        self.logic
            .definitions
            .templates
            .get(name)
            .map(|template| template.construction.build_time)
    }

    /// GameData `(LowEnergyPenaltyModifier, MinLowEnergyProductionSpeed,
    /// MaxLowEnergyProductionSpeed)` admitted to this world.
    pub fn energy_rules(&self) -> (f32, f32, f32) {
        let rules = self.logic.production_energy_rules();
        (rules.penalty, rules.min_speed, rules.max_speed)
    }

    /// C++ `Energy::getEnergySupplyRatio` of `player` now.
    pub fn energy_supply_ratio(&self, player: u32) -> Option<f32> {
        let frame = self.frame();
        self.logic
            .get_players()
            .get(&player)
            .map(|p| p.energy_supply_ratio_at(frame))
    }

    /// Live objects of `player` whose template is `name`.
    pub fn owned_ids(&self, player: u32, name: &str) -> Vec<crate::game_logic::ObjectId> {
        let mut ids: Vec<_> = self
            .logic
            .host_objects()
            .registered_values()
            .filter(|object| object.owner_player_id == Some(player))
            .filter(|object| object.get_template().name.eq_ignore_ascii_case(name))
            .map(|object| object.id)
            .collect();
        ids.sort_unstable_by_key(|id| id.0);
        ids
    }

    /// Queue `command_type` for `player` from `selected` (deterministic id/time).
    pub fn issue(
        &mut self,
        player: u32,
        command_id: u32,
        selected: Vec<crate::game_logic::ObjectId>,
        command_type: crate::command_system::CommandType,
    ) {
        self.logic
            .queue_command(crate::command_system::GameCommand {
                command_type,
                player_id: player,
                command_id,
                timestamp: std::time::SystemTime::UNIX_EPOCH,
                selected_units: selected,
                modifier_keys: Default::default(),
            });
    }
}

#[cfg(test)]
mod command_frame_tests;
#[cfg(test)]
mod powered_save_tests;
#[cfg(test)]
mod terrain_frame_tests;

/// Initialize a standalone world with real application-selected definitions.
/// Like the application boot (C++ GameEngine::init loads GameData.ini before
/// any map), this admits the GameData baselines, PlayerTemplate, Locomotor,
/// Multiplayer, Armor, Terrain, Roads, OCL and Upgrade catalogs with the Object INI;
/// a world holding only Objects has PartitionCellSize 0 (GlobalData.cpp:679)
/// and cannot partition a retail map.
pub fn start_standalone_game(
    world: &mut crate::game_logic::GameLogic,
    mode: crate::game_logic::GameMode,
) -> Result<(), String> {
    let definitions = RetailWorldDefinitions::load().map_err(|error| error.to_string())?;
    world.with_own_services_mut(|world| definitions.admit(world))?;
    world.start_new_game(mode)
}
