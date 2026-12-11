//! Read-only inputs for host strategic AI decisions.
//!
//! `AiWorldView` borrows live player, object, template and partition state so decisions see
//! synchronous command effects in the same phase. `AiDataView` shares immutable
//! definition values captured once before an AI manager pass; its store guards do not cross
//! player callbacks. Mutable command execution remains in the host world adapters. Per-unit
//! AI executes on Main objects; this module only provides strategic read inputs.

use crate::game_logic::{
    GameLogic, HostObjectRead, Object, ObjectId, Player, PlayerTemplateIdentity, Team,
    ThingTemplate,
};
use glam::Vec3;
use std::collections::HashMap;

/// Immutable definitions captured once at the start of a synchronous AI manager
/// update. This shares an immutable snapshot while callbacks mutate the
/// driving GameLogic.
pub(super) struct AiDataView {
    definitions: std::sync::Arc<game_engine::common::ini::AIData>,
    sciences: Option<std::sync::Arc<game_engine::common::rts::science::ScienceNameFacts>>,
}

impl AiDataView {
    pub(super) fn from_world(world: &GameLogic) -> Self {
        Self {
            definitions: world.ai_definitions.snapshot(),
            sciences: world
                .receiving_module_content
                .as_ref()
                .map(|content| content.science_facts()),
        }
    }
    pub(super) fn from_source(source: &(impl AiReadSource + ?Sized)) -> Self {
        Self::from_world(source.ai_view().world)
    }
    pub(super) fn catalog(&self) -> Option<&game_engine::common::ini::AIData> {
        Some(&self.definitions)
    }

    pub(super) fn science_name(&self, id: i32) -> Option<&str> {
        self.sciences.as_ref()?.name(id)
    }
}

#[derive(Clone, Copy)]
pub(super) struct AiWorldView<'a> {
    world: &'a GameLogic,
}

/// Instance-bound script/player services for simulation-owned team production
/// conditions. This preserves the existing legacy ScriptEngine behavior while
/// making the owning Main world explicit at the sim boundary.
pub(super) struct MainTeamProductionConditionHost<'a> {
    world: &'a GameLogic,
}

impl generals_sim::team::TeamProductionConditionHost for MainTeamProductionConditionHost<'_> {
    fn find_script_clone_by_name(&mut self, name: &str) -> Option<generals_sim::scripting::program::Script> {
        let engine_handle = self.world.world_services.scripts().engine();
        let Ok(mut guard) = engine_handle.write() else { return None; };
        guard.as_mut().and_then(|engine| engine.find_script_clone_by_name(name))
    }

    fn evaluate_conditions(&mut self, script: &mut generals_sim::scripting::program::Script, player_name: Option<&str>, current_frame: u32) -> bool {
        let engine_handle = self.world.world_services.scripts().engine();
        let Ok(mut guard) = engine_handle.write() else { return false; };
        let Some(engine) = guard.as_mut() else { return false; };
        engine.evaluate_conditions(script, None, player_name, current_frame)
    }

    fn controlling_player_difficulty(&mut self, player_name: Option<&str>) -> generals_sim::player_init::Difficulty {
        use generals_sim::player_init::Difficulty;
        let Some(owner) = player_name else { return Difficulty::Normal; };
        let difficulty = self.world.world_services.players().read().ok()
            .and_then(|players| players.find_player_by_name(owner))
            .and_then(|player| player.read().ok().map(|player| player.get_player_difficulty()));
        match difficulty.unwrap_or(gamelogic::player::GameDifficulty::Normal) {
            gamelogic::player::GameDifficulty::Easy => Difficulty::Easy,
            gamelogic::player::GameDifficulty::Normal => Difficulty::Normal,
            gamelogic::player::GameDifficulty::Hard => Difficulty::Hard,
        }
    }
}

/// Allows recursive decisions to reuse a view and execution adapters to borrow a world.
/// There is no operation that recovers a mutable world from this interface.
pub(super) trait AiReadSource {
    fn ai_view(&self) -> AiWorldView<'_>;

    /// Logic frame observed from this exact simulation owner. Condition
    /// evaluation must receive it as data rather than resolving TheGameLogic.
    fn logic_frame(&self) -> u32 {
        self.ai_view().world.frame
    }

    fn local_player_id(&self) -> Option<u32> {
        self.ai_view().world.local_player_id()
    }
}

impl AiReadSource for GameLogic {
    fn ai_view(&self) -> AiWorldView<'_> {
        AiWorldView { world: self }
    }
}
impl AiReadSource for AiWorldView<'_> {
    fn ai_view(&self) -> AiWorldView<'_> {
        *self
    }
}

impl<'a> AiWorldView<'a> {
    pub(super) fn new(source: &'a (impl AiReadSource + ?Sized)) -> Self {
        source.ai_view()
    }
    pub(super) fn team_production_condition_host(&self) -> MainTeamProductionConditionHost<'a> {
        MainTeamProductionConditionHost { world: self.world }
    }
    pub(super) fn script_interpreter(
        &self,
    ) -> Option<&'a generals_sim::scripting::interpreter::ScriptInterpreter> {
        self.world.script_interpreter()
    }
    pub(super) fn player_is_skirmish_ai(&self, id: u32) -> bool {
        self.world
            .get_player(id)
            .is_some_and(|player| player.map_side.is_skirmish_ai)
    }
    pub(super) fn upgrade_action_definitions(
        &self,
    ) -> Option<&'a game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions>
    {
        self.world
            .receiving_module_content
            .as_ref()
            .map(|content| content.action_definitions())
    }
    pub(super) fn control_bar_overrides(
        &self,
    ) -> &generals_sim::command::ControlBarOverrides {
        self.world.control_bar_overrides()
    }
    pub(super) fn supply_box_value(&self) -> i32 {
        self.world.supply_box_value()
    }

    pub(super) fn host_objects(&self) -> HostObjectRead<'a> {
        self.world.host_objects()
    }
    pub(super) fn host_object(&self, id: ObjectId) -> Option<&'a Object> {
        self.world.host_object(id)
    }
    pub(super) fn get_players(&self) -> &'a game_engine::common::fast_hash::FxHashMap<u32, Player> {
        self.world.get_players()
    }
    pub(super) fn get_player(&self, id: u32) -> Option<&'a Player> {
        self.world.get_player(id)
    }
    pub(super) fn object_owned_by_player(&self, object: &Object, player_id: u32) -> bool {
        self.world.object_owned_by_player(object, player_id)
    }
    pub(super) fn build_facility_template_names(&self) -> std::sync::Arc<std::collections::HashSet<String>> {
        self.world.build_facility_template_names()
    }
    /// True when this world owns the command-set/button catalog that
    /// BuildAssistant::isPossibleToMakeUnit consults.
    pub(super) fn has_build_eligibility_catalog(&self) -> bool {
        self.world.build_eligibility_action_definitions().is_some()
    }

    pub(super) fn has_admitted_map_build_list(&self) -> bool {
        self.world.map_definition_source.is_some()
            && (self.world.isInGame() || self.world.is_loading_map())
    }
    /// C++ BuildAssistant::isPossibleToMakeUnit(factory, thing).
    pub(super) fn is_possible_to_make_unit(&self, factory: ObjectId, unit: &str) -> bool {
        self.world.constructor_can_build_template(factory, unit)
    }
    pub(super) fn template(&self, name: &str) -> Option<&'a ThingTemplate> {
        self.world.templates.get(name)
    }
    /// C++ `ThingTemplate::calcCostToBuild(player)` including player cost modifiers & handicap.
    pub(super) fn calc_cost_to_build(&self, player_id: u32, name: &str) -> u32 {
        let Some(template) = self.world.templates.get(name) else {
            return 0;
        };
        self.world
            .modified_build_cost_supplies(player_id, name, template.build_cost.supplies)
    }
    pub(super) fn contains_template(&self, name: &str) -> bool {
        self.world.templates.contains_key(name)
    }
    pub(super) fn get_frame(&self) -> u32 {
        self.world.get_frame()
    }
    pub(super) fn world_bounds(&self) -> (Vec3, Vec3) {
        self.world.world_bounds()
    }
    pub(super) fn player_template_identity(&self, id: u32) -> Option<&'a PlayerTemplateIdentity> {
        self.world.player_template_identity(id)
    }
    pub(super) fn resolved_player_template(
        &self,
        id: u32,
    ) -> Option<game_engine::common::rts::player_template::PlayerTemplate> {
        self.world.resolved_player_template(id)
    }
    pub(super) fn owned_waypoint_hops(&self, start: u32) -> Vec<glam::Vec3> {
        let terrain = self
            .world
            .world_services
            .terrain()
            .read()
            .expect("owned AI waypoint chain");
        terrain
            .waypoints()
            .iter_from_id(start)
            .map(|waypoint| *waypoint.get_location())
            .collect()
    }
    /// Closest waypoint on an authored path, translated from terrain x/y/z
    /// into host x/z-horizontal, y-up coordinates.
    pub(super) fn closest_waypoint_on_path_host(&self, from: Vec3, path_label: &str) -> Option<Vec3> {
        let terrain = self
            .world
            .world_services
            .terrain()
            .read()
            .expect("owned AI waypoint path query");
        let terrain_pos = Vec3::new(from.x, from.z, from.y);
        terrain
            .waypoints()
            .closest_on_path(&terrain_pos, path_label)
            .map(|waypoint| {
                let location = waypoint.get_location();
                Vec3::new(location.x, location.z, location.y)
            })
    }

    /// Terrain height at a host x/z-horizontal position.
    pub(super) fn terrain_ground_height(&self, position: Vec3) -> f32 {
        let terrain = self
            .world
            .world_services
            .terrain()
            .read()
            .expect("owned AI terrain height query");
        terrain.get_ground_height(position.x, position.z, None)
    }

    /// Draw from this world's sole logic random stream.
    pub(super) fn logic_random_next_int(&self, lo: i32, hi: i32) -> i32 {
        self.world.logic_random.next_int(lo, hi)
    }
    pub(super) fn default_host_team_instance_name(&self, owner: Option<u32>, team: Team) -> String {
        self.world.default_host_team_instance_name(owner, team)
    }
    pub(super) fn is_location_legal_to_build(
        &self,
        player_id: u32,
        position: Vec3,
        template: &str,
    ) -> bool {
        self.world
            .is_location_legal_to_build_for_ai(player_id, position, template, None)
    }
    pub(super) fn modified_build_cost_supplies(
        &self,
        player: u32,
        template: &str,
        base: u32,
    ) -> u32 {
        self.world
            .modified_build_cost_supplies(player, template, base)
    }
    /// C++ `Player::getRelationship(otherPlayer->getDefaultTeam())`: a team
    /// override for the target's default team wins, then the player-index
    /// relation, else NEUTRAL (Player.cpp:542-572).
    pub(super) fn player_relationship_to_default_team(
        &self,
        source: u32,
        target: u32,
    ) -> game_engine::common::game_common::Relationship {
        let Some(target_player) = self.get_player(target) else {
            return game_engine::common::game_common::Relationship::Neutral;
        };
        let Some(target_team_id) = self.world.host_default_team_id(target) else {
            // Player::getRelationship(nullptr) returns NEUTRAL; selecting a
            // same-named sibling would observe a different Team's override.
            return game_engine::common::game_common::Relationship::Neutral;
        };
        let target_team = self.default_host_team_instance_name(Some(target), target_player.team);
        GameLogic::object_relationship_from_owner_to_team_identity(
            &self.world.team_factory,
            self.get_players(),
            Some(source),
            Some(target),
            Some(target_team_id),
            &target_team,
        )
    }
    pub(super) fn player_relationship(
        &self,
        source: u32,
        target: u32,
    ) -> game_engine::common::game_common::Relationship {
        self.world.player_relationship(source, target)
    }
    pub(super) fn can_make_unit(&self, producer: ObjectId, template: &str) -> u32 {
        self.world.can_make_unit(producer, template)
    }
    pub(super) fn quick_path_exists(
        &self,
        from: Vec3,
        to: Vec3,
        surfaces: u32,
    ) -> bool {
        self.world.quick_path_exists_in_world(from, to, surfaces)
    }
    pub(super) fn find_broken_bridge(&self, from: Vec3, to: Vec3) -> Option<ObjectId> {
        self.world.pathfinding_system.find_broken_bridge(from, to)
    }
}
