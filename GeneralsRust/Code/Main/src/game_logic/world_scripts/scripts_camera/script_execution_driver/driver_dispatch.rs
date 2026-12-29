//! `ScriptExecutionDriver` trait dispatch delegating domain operations to cohesive submodules.
use super::*;
use game_engine::common::system::{kind_of::KindOfMask, radar::RadarEventType};
use generals_game_domain::primitives::ObjectID;
use generals_sim::GameLogicResult;
use generals_sim::object::ObjectShroudStatus;
use generals_sim::science::ScienceAvailabilityType;
use generals_sim::scripting::{
    command_button_actions::CommandButtonAction,
    lifecycle_actions::LifecycleAction,
    map_reveals::{NamedReveal, NamedRevealOperation, WaypointVisibility},
    mission_actions::ScriptMissionWorld,
    navigation_actions::TeamFaceTarget,
    object_appearance_actions::ObjectAppearanceAction,
    object_control_actions::{ForceSelection, NamedSpecialPower},
    object_status_actions::ObjectStatusAction,
    presentation_actions::ScriptPresentationWorld,
    program::ComparisonType,
    program_execution::ScriptDifficulty,
    radar::RadarEventTarget,
    special_power_actions::NamedSpecialPowerCountdown,
    world::{
        HostScriptGarrisonEnterExitRequest, HostScriptMoneyRequest, HostScriptObjectSoundRequest,
        HostScriptPlayerCensus, HostScriptQueryObject, ScriptAudioRequest,
        ScriptContainmentStatus, ScriptMapVisibilityOperation, ScriptNamedLifecycle,
        ScriptNamedRuntimeRequest, ScriptNearestObjectRequest, ScriptObjectCreation,
        ScriptPlayerAreaCensus, ScriptPlayerCensusScope, ScriptPlayerTeamRelationship,
        ScriptRenderPolicy, ScriptSelectionStatus, ScriptTeamAreaMembership,
        ScriptTeamAreaTransition, ScriptTeamRelationship, ScriptWorldRequest, TeamPolicyChange,
    },
};
use generals_sim::team::TeamID;
use glam::Vec3;

macro_rules! forward_ref {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty => $target:ident;)*) => {
        $(fn $name(&self $(, $arg: $ty)*) -> $ret { self.$target($($arg),*) })*
    };
}

macro_rules! forward_mut {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty => $target:ident;)*) => {
        $(fn $name(&mut self $(, $arg: $ty)*) -> $ret { self.$target($($arg),*) })*
    };
}

macro_rules! forward_mut_some {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty => $target:ident;)*) => {
        $(fn $name(&mut self $(, $arg: $ty)*) -> $ret { Some(self.$target($($arg),*)) })*
    };
}

impl ScriptExecutionDriver for HostScriptExecutionDriver<'_> {
    fn uses_receiving_script_bindings(&self) -> bool { true }
    fn presentation_world(&mut self) -> Option<&mut dyn ScriptPresentationWorld> { Some(self) }
    fn logic_random(&self) -> Option<&SessionRandom> { Some(&self.world.timing.logic_random) }
    fn speech_play(&mut self, name: &str, allow_overlap: bool) -> Option<GameLogicResult<()>> {
        Some(self.play_script_speech(name, allow_overlap))
    }
    fn audio(&mut self, request: ScriptAudioRequest<'_>) -> Option<GameLogicResult<()>> { Some(self.apply_script_audio(request)) }
    fn set_campaign_victorious(&mut self, victorious: bool) -> Option<GameLogicResult<()>> {
        Some(ScriptMissionWorld::set_campaign_victorious(self, victorious))
    }
    fn create_win_lose_window(&mut self, layout_filename: &str) -> Option<GameLogicResult<()>> {
        Some(ScriptMissionWorld::create_win_lose_window(self, layout_filename))
    }
    fn destroy_win_lose_window(&mut self) -> Option<GameLogicResult<()>> {
        Some(ScriptMissionWorld::destroy_win_lose_window(self))
    }
    fn close_game_windows(&mut self) -> Option<GameLogicResult<()>> { Some(ScriptMissionWorld::close_game_windows(self)) }
    fn enqueue_clear_game_data(&mut self) -> Option<()> { self.world.timing.replay_pending.enqueue_script_clear_game_data(); Some(()) }
    fn initialize_named_cache(&mut self) -> Option<()> { self.world.initialize_receiving_named_script_cache(); Some(()) }
    fn set_buildable_status_override(&mut self, template: &str, status: i32) -> Option<GameLogicResult<()>> {
        self.world.script_set_buildable_override(template, status); Some(Ok(()))
    }
    fn command_bar_override(&mut self, button: &str, template: &str, slot: Option<i32>) -> Option<GameLogicResult<()>> {
        self.world.script_command_bar_override(button, template, slot); Some(Ok(()))
    }
    fn set_draw_icon_ui(&mut self, enabled: bool) -> Option<GameLogicResult<()>> {
        self.world.set_draw_icon_ui(enabled); Some(Ok(()))
    }
    fn set_show_behind_building_markers(&mut self, enabled: bool) -> Option<GameLogicResult<()>> {
        self.world.set_show_behind_building_markers(enabled); Some(Ok(()))
    }
    fn set_render_policy(&mut self, policy: ScriptRenderPolicy) -> Option<GameLogicResult<()>> {
        self.world.apply_script_render_policy(policy); Some(Ok(()))
    }
    fn override_hulk_lifetime(&mut self, frames: i32) -> Option<GameLogicResult<()>> {
        self.world.view.draw_effects.native_hulk_max_lifetime_override = frames; Some(Ok(()))
    }
    fn object_sound(
        &mut self,
        request: &HostScriptObjectSoundRequest,
        this_object: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.apply_script_object_sound(request, this_object))
    }
    fn radar_event(
        &mut self,
        target: RadarEventTarget<'_>,
        kind: RadarEventType,
        this_object: Option<u32>,
        calling_team: Option<u32>,
        condition_team: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.apply_radar_event(target, kind, this_object, calling_team, condition_team))
    }
    fn local_player_observer(&self) -> ScriptOwnerQuery<bool> {
        ScriptOwnerQuery::Present(ScriptMissionWorld::local_player_is_observer(self))
    }
    fn named_object_id(&self, name: &str, this_object: Option<u32>) -> ScriptOwnerQuery<u32> {
        self.world.owned_named_script_object(name, this_object.map(ObjectId)).map_or(ScriptOwnerQuery::Missing, |id| { ScriptOwnerQuery::Present(id.0) })
    }
    fn team_guard_position(
        &mut self,
        team: &str,
        waypoint: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_guard_position(team, waypoint, calling, condition))
    }
    fn team_guard_object(
        &mut self,
        team: &str,
        target: &str,
        this_object: Option<u32>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_guard_object(team, target, this_object.map(ObjectId), calling, condition))
    }
    fn named_waypoint(
        &mut self,
        unit: &str,
        waypoint: &str,
        follow: Option<bool>,
        this_object: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        self.world.apply_owned_named_waypoint(unit, waypoint, follow, this_object.map(ObjectId)); Some(Ok(()))
    }
    fn team_hunt_button(
        &mut self,
        team: &str,
        button: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_hunt_button(team, button, calling, condition))
    }
    fn team_hunt(&mut self, team: &str, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_hunt(team, calling, condition))
    }
    fn team_load_transports(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_load_transports(team, calling, condition))
    }
    fn team_relationship_override(
        &mut self,
        action: ScriptTeamRelationship<'_>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_relationship_override(action, calling, condition))
    }
    fn player_team_relationship_override(
        &mut self,
        action: ScriptPlayerTeamRelationship<'_>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_player_team_relationship_override(action, calling, condition))
    }
    fn team_waypoint_path(
        &mut self,
        team: &str,
        path: &str,
        as_team: bool,
        exact: bool,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_waypoint_path(team, path, as_team, exact, calling, condition))
    }
    fn team_nearest_button(
        &mut self,
        request: &CommandButtonAction<'_>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_nearest_button(request, calling, condition))
    }
    fn team_partial_button(
        &mut self,
        team: &str,
        button: &str,
        percentage: f32,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_partial_button(team, button, percentage, calling, condition))
    }
    fn team_panic(
        &mut self,
        team: &str,
        path: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_panic(team, path, calling, condition))
    }
    fn team_policy(
        &mut self,
        team: &str,
        change: TeamPolicyChange<'_>,
        interpreter: &ScriptInterpreter,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_script_team_policy(team, change, interpreter))
    }
    fn team_wander(
        &mut self,
        team: &str,
        path: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_wander(team, path, calling, condition))
    }
    fn scoring_enabled(&mut self, enabled: bool) -> ScriptOwnerQuery<()> {
        self.world.set_scoring_enabled(enabled); ScriptOwnerQuery::Present(())
    }
    fn eva_enabled(&mut self, enabled: bool) -> ScriptOwnerQuery<()> {
        self.world.set_eva_enabled(enabled); ScriptOwnerQuery::Present(())
    }
    fn team_guard(
        &mut self,
        team: &str,
        calling_team: Option<u32>,
        condition_team: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_guard(team, calling_team, condition_team))
    }
    fn team_idle(&mut self, team: &str, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<bool>> {
        Some(self.world.apply_owned_team_idle(team, calling, condition, &mut self.ui))
    }
    fn team_guard_supply_center(
        &mut self,
        team: &str,
        supplies: i32,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_guard_supply_center(team, supplies, calling, condition))
    }
    fn team_guard_tunnel(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_guard_tunnel(team, calling, condition))
    }
    fn player_units_idle(&mut self, idle: bool) -> Option<GameLogicResult<()>> {
        self.world.apply_owned_player_units_idle(idle); Some(Ok(()))
    }
    fn team_stop(
        &mut self,
        team: &str,
        calling: Option<TeamID>,
        condition: Option<TeamID>,
        disband: bool,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_stop_with_effects(team, calling, condition, disband, &mut self.ui))
    }
    fn team_attitude(
        &mut self,
        team: &str,
        calling_team: Option<u32>,
        condition_team: Option<u32>,
        mood: i32,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_team_attitude(team, calling_team, condition_team, mood))
    }
    fn nearest_object_move(&mut self, request: ScriptNearestObjectRequest<'_>) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_nearest_object_move(request))
    }
    fn named_attitude(&mut self, unit: &str, this_object: Option<ObjectID>, mood: i32) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_named_attitude(unit, this_object.map(ObjectId), mood))
    }
    fn team_exit_all(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_receiving_team_exit_all(team, calling, condition, &mut self.ui))
    }
    fn named_command(
        &mut self,
        request: ScriptNamedCommand<'_>,
        this_object: Option<ObjectID>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_named_script_command(request, this_object.map(ObjectId), &mut self.ui))
    }
    fn player_start_index(&self, player: u32) -> Option<i32> { self.world.get_player(player).map(|player| player.start_position) }
    fn script_area_exists(&mut self, area: &str, current_player: Option<&str>) -> Option<bool> {
        Some(self.world.qualified_script_area(area, current_player).is_some_and(|name| self.world.has_qualified_script_area(&name)))
    }
    fn water(&mut self, request: ScriptWaterRequest<'_>) -> Option<GameLogicResult<()>> {
        Some(self.world.apply_owned_script_water_with_effects(request, &mut self.ui))
    }
    fn radar_visibility(&mut self, enabled: bool) -> Option<GameLogicResult<()>> {
        Some(self.apply_script_radar_visibility(enabled))
    }
    fn waypoint_visibility(
        &mut self,
        operation: WaypointVisibility,
        waypoint: &str,
        radius: f32,
        player: &str,
        current_player: Option<&str>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.apply_receiving_waypoint_visibility(operation, waypoint, radius, player, current_player))
    }
    fn named_map_visibility(
        &mut self,
        operation: NamedRevealOperation,
        reveal: &NamedReveal,
        current_player: Option<&str>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.apply_receiving_named_reveal(operation, reveal, current_player))
    }
    fn map_visibility_all(
        &mut self,
        operation: ScriptMapVisibilityOperation,
        player_name: &str,
        current_player: Option<&str>,
    ) -> Option<GameLogicResult<()>> {
        Some(self.apply_script_map_visibility(operation, player_name, current_player))
    }
    fn script_waypoint_position(&mut self, name: &str) -> Option<GameLogicResult<Option<Vec3>>> {
        Some(self.receiving_map_waypoint(name))
    }
    fn camera_movement_finished(&mut self) -> Option<bool> { Some(self.world.camera_movement_finished()) }
    fn camera(&mut self, request: ScriptCameraRequest<'_>) -> Option<GameLogicResult<()>> {
        Some(self.apply_script_camera(request))
    }
    fn display(&mut self, request: ScriptDisplayRequest<'_>) -> Option<GameLogicResult<()>> {
        Some(self.apply_script_display(request))
    }
    fn player_count_active(&self, player: i32) -> bool { self.world.roster.players.get(&(player as u32)).is_some_and(Player::is_active) }
    fn script_command_button(&self, name: &str) -> ScriptOwnerQuery<ScriptCommandButton> {
        self.world.script_command_button_definition(name)
    }
    fn script_command_button_power(&self, member: u32, power: &str) -> Option<bool> {
        self.world.script_command_button_power(ObjectId(member), power)
    }
    fn script_command_button_upgrade(&self, member: u32, upgrade: &str) -> bool {
        self.world.script_command_button_upgrade(ObjectId(member), upgrade)
    }

    fn skirmish_approach_path(
        &mut self,
        team: &str,
        path: &str,
        as_team: bool,
        follow: bool,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let player = current_player.and_then(|name| self.world.authored_script_player_id(name));
        Some(self.world.apply_owned_skirmish_approach_path(
            team, path, as_team, follow, player, calling, condition,
        ))
    }

    fn team_area_transition(
        &mut self,
        transition: ScriptTeamAreaTransition,
        team: &str,
        area: &str,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
        surfaces_allowed: u32,
    ) -> ScriptOwnerQuery<bool> {
        let members = self.world.read_owned_script_team(
            team,
            calling,
            condition,
            // C++ Team::m_enteredOrExited gates this query until update_team_states.
            |team| team.did_enter_or_exit().then(|| team.get_members().to_vec()),
        );
        Self::evaluate_team_query(team, members, |members| {
            let Some(name) = self.world.qualified_script_area(area, current_player) else {
                return ScriptOwnerQuery::Missing;
            };
            let Some(members) = members else {
                return ScriptOwnerQuery::Present(false);
            };
            self.with_team_trigger(&name, |trigger, frame, host| {
                evaluate_team_area_transition(
                    transition,
                    true,
                    &members,
                    surfaces_allowed,
                    trigger,
                    frame,
                    host,
                )
            })
        })
    }

    forward_ref! {
        script_audio_duration_ms(name: &str) -> Option<f32> => drive_script_audio_duration_ms;
        side_script_current_player(side_index: usize) -> ScriptOwnerQuery<Option<String>> => drive_side_script_current_player;
        current_player_ai_difficulty(player: &str) -> ScriptOwnerQuery<ScriptDifficulty> => drive_current_player_ai_difficulty;
        local_victory_state() -> ScriptOwnerQuery<(bool, bool, bool)> => drive_local_victory_state;
        named_containment(unit: &str, this_object: Option<u32>) -> ScriptOwnerQuery<ScriptContainmentStatus> => drive_named_containment;
        named_owned_by_player(unit: &str, player: &str, current_player: Option<&str>, this_object: Option<u32>) -> ScriptOwnerQuery<bool> => drive_named_owned_by_player;
        named_lifecycle(name: &str, this_object: Option<u32>) -> ScriptOwnerQuery<ScriptNamedLifecycle> => drive_named_lifecycle;
        named_waypoint_complete(unit: &str, path: &str, this_object: Option<u32>) -> ScriptOwnerQuery<bool> => drive_named_waypoint_complete;
        team_waypoint_complete(team: &str, path: &str, calling: Option<u32>, condition: Option<u32>) -> ScriptOwnerQuery<bool> => drive_team_waypoint_complete;
        skirmish_special_power_exists(power_name: &str) -> ScriptOwnerQuery<bool> => drive_skirmish_special_power_exists;
        skirmish_special_power_readiness(owner: u32, power_name: &str) -> ScriptOwnerQuery<ScriptSpecialPowerReadiness> => drive_skirmish_special_power_readiness;
        skirmish_census(query: ScriptSkirmishCensus) -> ScriptOwnerQuery<i32> => drive_skirmish_census;
        player_discovered_by(owner: u32, viewer: u32) -> ScriptOwnerQuery<bool> => drive_player_discovered_by;
        player_was_attacked(player: u32, attacker: u32) -> bool => drive_player_was_attacked;
        named_query_fact(name: &str, this_object: Option<u32>) -> ScriptOwnerQuery<(u32, HostScriptQueryObject)> => drive_named_query_fact;
        receiving_player_query_name(name: &str, current: Option<&str>) -> ScriptOwnerQuery<String> => drive_receiving_player_query_name;
        named_selection(literal_name: &str, _this_object: Option<u32>) -> ScriptOwnerQuery<ScriptSelectionStatus> => drive_named_selection;
        building_entered_by_player(player: &str, building: &str, current_player: Option<&str>, this_object: Option<ObjectID>) -> ScriptOwnerQuery<bool> => drive_building_entered_by_player;
        sighting_observer(unit: &str, this_object: Option<ObjectID>) -> ScriptOwnerQuery<u32> => drive_sighting_observer;
        any_sighted_object(observer: u32, player: u32, filter: ScriptSightingFilter<'_>) -> bool => drive_any_sighted_object;
        player_can_purchase_science(player: u32, science: &str) -> ScriptOwnerQuery<bool> => drive_player_can_purchase_science;
        player_faction(player_id: u32) -> Option<&str> => drive_player_faction;
        literal_template_exists(name: &str) -> ScriptOwnerQuery<bool> => drive_literal_template_exists;
        priority_templates_with_kind(kind: KindOfMask) -> ScriptOwnerQuery<Vec<String>> => drive_priority_templates_with_kind;
        unit_health_percent(name: &str, this_object: Option<u32>) -> ScriptOwnerQuery<i32> => drive_unit_health_percent;
        player_template_count(player: i32, templates: &[String], ignore_dead: bool) -> ScriptOwnerQuery<Option<i32>> => drive_player_template_count;
        player_has_any_objects(player: &str, current_player: Option<&str>) -> ScriptOwnerQuery<bool> => drive_player_has_any_objects;
        object_status(id: u32) -> ScriptOwnerQuery<ScriptObjectStatus> => drive_object_status;
        condition_team_roster(name: &str, calling: Option<u32>, contextual: Option<u32>) -> GameLogicResult<ScriptOwnerQuery<ScriptConditionTeam>> => drive_condition_team_roster;
        script_team_id(name: &str, calling: Option<u32>, context: Option<u32>) -> GameLogicResult<ScriptOwnerQuery<u32>> => drive_script_team_id;
        script_last_damage_source(member: u32) -> Option<ScriptDamageSource<'_>> => drive_script_last_damage_source;
        script_object_status_bits(member: u32) -> Option<u64> => drive_script_object_status_bits;
        script_discovery_candidate(member: u32) -> bool => drive_script_discovery_candidate;
        script_object_shroud(member: u32, viewer: u32) -> Option<ObjectShroudStatus> => drive_script_object_shroud;
        team_instances(name: &str) -> ScriptOwnerQuery<Vec<u32>> => drive_team_instances;
        team_name(id: u32) -> ScriptOwnerQuery<String> => drive_team_name;
        team_state(name: &str, calling: Option<u32>, condition: Option<u32>) -> ScriptOwnerQuery<String> => drive_team_state;
        condition_team_after(name: &str, after: Option<u32>) -> ScriptOwnerQuery<Option<u32>> => drive_condition_team_after;
        team_current_player(id: u32) -> ScriptOwnerQuery<Option<String>> => drive_team_current_player;
        team_contained(name: &str, calling: Option<u32>, condition: Option<u32>, all: bool) -> ScriptOwnerQuery<bool> => drive_team_contained;
        team_presence(name: &str, calling: Option<u32>, condition: Option<u32>) -> ScriptOwnerQuery<ScriptTeamPresence> => drive_team_presence;
        team_has_units(name: &str, calling: Option<u32>, condition: Option<u32>) -> ScriptOwnerQuery<bool> => drive_team_has_units;
        team_status(id: u32) -> ScriptOwnerQuery<ScriptTeamStatus> => drive_team_status;
        bridge_damage_states_changed() -> Option<bool> => drive_bridge_damage_states_changed;
        bridge_status(name: &str, this_object: Option<u32>) -> Option<ScriptBridgeStatus> => drive_bridge_status;
        sequential_current_player(object_id: u32, team_id: Option<u32>) -> ScriptOwnerQuery<Option<String>> => drive_sequential_current_player;
    }

    forward_mut! {
        script_player_name_token(raw: &str, current_player: Option<&str>) -> ScriptOwnerQuery<Option<String>> => drive_script_player_name_token;
        music_track_completed(track: &str, number_of_times: i32) -> Option<GameLogicResult<bool>> => drive_music_track_completed;
        object_lifecycle(request: &LifecycleAction, this_object: Option<u32>, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_object_lifecycle;
        player_relates(source: &str, destination: &str, relationship: Relationship, current: Option<&str>) -> Option<GameLogicResult<()>> => drive_player_relates;
        prioritize_skirmish_building(template: &str, current_player: Option<&str>) -> Option<GameLogicResult<()>> => drive_prioritize_skirmish_building;
        player_hunt(player: &str, current: Option<&str>) -> Option<GameLogicResult<()>> => drive_player_hunt;
        exclude_player_from_score(player: &str, current: Option<&str>) -> Option<GameLogicResult<()>> => drive_exclude_player_from_score;
        kill_player(player: &str, current: Option<&str>) -> Option<GameLogicResult<()>> => drive_kill_player;
        named_frame_command(request: ScriptNamedCommand<'_>, this_object: Option<u32>) -> ScriptOwnerQuery<()> => drive_named_frame_command;
        money(request: &HostScriptMoneyRequest, current_player: Option<&str>) -> Option<GameLogicResult<()>> => drive_money;
        object_status_action(action: &ObjectStatusAction, this_object: Option<u32>, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_object_status_action;
        set_object_difficulty_bonus(enable: bool) -> Option<()> => drive_set_object_difficulty_bonus;
        update_team_states(runtime: &ScriptInterpreter) -> Option<GameLogicResult<()>> => drive_update_team_states;
        create_named_object(name: &str, request: ScriptObjectCreation<'_>, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => receive_create_named_object;
        create_named_object_at_waypoint(name: Option<&str>, template: &str, team: &str, waypoint: &str, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => receive_create_named_object_at_waypoint;
        create_object(request: ScriptObjectCreation<'_>, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_create_object;
        object_appearance(action: &ObjectAppearanceAction, this_object: Option<u32>, calling_team: Option<u32>, condition_team: Option<u32>) -> Option<GameLogicResult<()>> => drive_object_appearance;
        team_attack_named(team: &str, target: &str, this_object: Option<ObjectID>, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_team_attack_named;
        named_superweapon_display(name: &str, show: bool, this_object: Option<u32>) -> Option<GameLogicResult<()>> => drive_named_superweapon_display;
        team_guard_area(team: &str, area: &str, current_player: Option<&str>, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_team_guard_area;
        team_attack_team(source: &str, target: &str, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_team_attack_team;
        team_attack_area(team: &str, area: &str, current_player: Option<&str>, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_team_attack_area;
        named_fire_weapon_following_waypoint_path(unit: &str, waypoint_path: &str) -> Option<GameLogicResult<()>> => drive_named_fire_weapon_following_waypoint_path;
        team_capture_nearest_unowned_faction_unit(team: &str, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_team_capture_nearest_unowned_faction_unit;
        team_transfer(team: &str, player: &str, current_player: Option<&str>, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_team_transfer;
        transfer_player_assets(source: &str, destination: &str, current_player: Option<&str>) -> Option<GameLogicResult<()>> => drive_transfer_player_assets;
        sell_everything(player: &str, current_player: Option<&str>) -> Option<GameLogicResult<()>> => drive_sell_everything;
        team_move_to_waypoint(team: &str, waypoint: &str, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_team_move_to_waypoint;
        named_attack_area(unit: &str, area: &str, current_player: Option<&str>, this_object: Option<ObjectID>) -> Option<GameLogicResult<()>> => drive_named_attack_area;
        named_attack_team(unit: &str, team: &str, this_object: Option<ObjectID>, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_named_attack_team;
        skirmish_attack_nearest_group(team: &str, comparison: Option<ComparisonType>, value: i32, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_skirmish_attack_nearest_group;
        skirmish_button_on_most_valuable(team: &str, button: &str, range: f32, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_skirmish_button_on_most_valuable;
        team_area_membership(team: &str, area: &str, current_player: Option<&str>, calling: Option<u32>, condition: Option<u32>, which_to_consider: u32) -> ScriptOwnerQuery<ScriptTeamAreaMembership> => drive_team_area_membership;
        player_outside_area_preflight(player: &str, player_mask: u32, area: &str, current_player: Option<&str>) -> ScriptOwnerQuery<(u32, bool)> => drive_player_outside_area_preflight;
        player_area_value(player: &str, player_mask: u32, area: &str, current_player: Option<&str>, query: ScriptPlayerAreaQuery<'_>) -> ScriptOwnerQuery<ScriptPlayerAreaCensus> => drive_player_area_value;
        named_inside_area(unit: &str, area: &str, current_player: Option<&str>, this_object: Option<ObjectID>) -> ScriptOwnerQuery<bool> => drive_named_inside_area;
        named_entered_area(unit: &str, area: &str, current_player: Option<&str>, this_object: Option<ObjectID>) -> ScriptOwnerQuery<bool> => drive_named_entered_area;
        named_exited_area(unit: &str, area: &str, current_player: Option<&str>, this_object: Option<ObjectID>) -> ScriptOwnerQuery<bool> => drive_named_exited_area;
        skirmish_player_can_build_any(player: &str, mask: u32, object_types: &[String], current_player: Option<&str>) -> ScriptOwnerQuery<(u32, bool)> => drive_skirmish_player_can_build_any;
        player_construction(request: &ScriptPlayerConstructionRequest, current_player: Option<&str>) -> Option<GameLogicResult<()>> => drive_player_construction;
        player_acquired_science_source(player: &str, player_mask: u32, science: &str, current_player: Option<&str>) -> ScriptOwnerQuery<(usize, Option<ScienceType>)> => drive_player_acquired_science_source;
        player_science_action(player: &str, science: &str, grant: bool, current_player: Option<&str>) -> Option<GameLogicResult<()>> => drive_player_science_action;
        player_science_availability(player: &str, science: &str, availability: ScienceAvailabilityType, current_player: Option<&str>) -> ScriptOwnerQuery<()> => drive_player_science_availability;
        player_rank(request: &ScriptPlayerRankRequest, current_player: Option<&str>) -> Option<GameLogicResult<()>> => drive_player_rank;
        script_event_player_slot(player: &str, mask: u32, current_player: Option<&str>) -> ScriptOwnerQuery<usize> => drive_script_event_player_slot;
        team_for_sequence(team: &str, calling: Option<u32>, condition: Option<u32>, starting: bool) -> Option<GameLogicResult<Option<u32>>> => drive_team_for_sequence;
        named_attack_priority(name: &str, set: &str, this_object: Option<u32>) -> Option<GameLogicResult<()>> => receive_named_attack_priority;
        named_evac_disposition(name: &str, disposition: i32, this_object: Option<u32>) -> Option<GameLogicResult<()>> => receive_named_evac_disposition;
        named_panel_flag(name: &str, flag: ObjectPanelFlag, enabled: bool, this_object: Option<u32>) -> Option<GameLogicResult<()>> => receive_named_panel_flag;
        named_warehouse_value(name: &str, cash: i32, this_object: Option<u32>) -> Option<GameLogicResult<()>> => receive_named_warehouse_value;
        named_runtime(request: ScriptNamedRuntimeRequest<'_>, this_object: Option<u32>) -> Option<GameLogicResult<()>> => receive_named_runtime;
        garrison_request(request: HostScriptGarrisonEnterExitRequest, this_object: Option<u32>, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => receive_garrison_request;
        named_special_power(request: &NamedSpecialPower<'_>, this_object: Option<u32>) -> Option<GameLogicResult<()>> => receive_named_special_power;
        command_button_request(request: &CommandButtonAction<'_>, this_object: Option<u32>, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => receive_command_button_request;
        condition_player_id(player: &str, mask: u32, current_player: Option<&str>) -> ScriptOwnerQuery<u32> => drive_condition_player_id;
        supplies_value_in_perimeter(owner: u32, distance: f32, area: &str, current_player: Option<&str>) -> ScriptOwnerQuery<f32> => drive_supplies_value_in_perimeter;
        tech_building_within_distance(player_id: u32, distance: f32, area: &str, current_player: Option<&str>) -> ScriptOwnerQuery<bool> => drive_tech_building_within_distance;
        named_upgrade(name: &str, upgrade: &str, this_object: Option<u32>) -> Option<GameLogicResult<()>> => drive_named_upgrade;
        named_special_power_countdown(request: NamedSpecialPowerCountdown<'_>, this_object: Option<u32>) -> Option<GameLogicResult<()>> => drive_named_special_power_countdown;
        ai_player(request: ScriptAiPlayerRequest<'_>) -> Option<GameLogicResult<()>> => drive_ai_player;
        world(request: ScriptWorldRequest<'_>) -> Option<GameLogicResult<()>> => drive_world;
        create_reinforcements(team: &str, waypoint: &str) -> Option<GameLogicResult<()>> => drive_create_reinforcements;
        merge_team(source: &str, destination: &str, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_merge_team;
        after_action() -> GameLogicResult<()> => drive_after_action;
        player_census(player: &str, player_mask: u32, current_player: Option<&str>, scope: ScriptPlayerCensusScope) -> ScriptOwnerQuery<(i32, HostScriptPlayerCensus)> => drive_player_census;
        player_supply_source(token: &str, player_mask: u32, current_player: Option<&str>, query: ScriptSupplyQuery) -> ScriptOwnerQuery<(u32, bool)> => drive_player_supply_source;
        set_team_state(name: &str, state: &str, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => drive_set_team_state;
        set_named_train_held(name: &str, held: bool, this_object: Option<u32>) -> Option<()> => drive_set_named_train_held;
        set_named_cave_index(name: &str, index: i32, this_object: Option<u32>) -> Option<()> => drive_set_named_cave_index;
    }

    forward_mut_some! {
        force_select_object(request: &ForceSelection<'_>, calling_team: Option<u32>, condition_team: Option<u32>) -> Option<GameLogicResult<()>> => receive_force_selection;
        team_panel_flag(team: &str, flag: ObjectPanelFlag, enabled: bool, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => receive_team_panel_flag;
        team_face(team: &str, target: TeamFaceTarget<'_>, this_object: Option<u32>, calling: Option<u32>, condition: Option<u32>) -> Option<GameLogicResult<()>> => receive_team_face;
    }
}
