//! `ScriptExecutionDriver` trait dispatch delegating domain operations to cohesive submodules.
use super::*;

impl ScriptExecutionDriver for HostScriptExecutionDriver<'_> {
    fn uses_receiving_script_bindings(&self) -> bool {
        !self.world.uses_legacy_script_bindings()
    }

    fn presentation_world(
        &mut self,
    ) -> Option<&mut dyn generals_sim::scripting::presentation_actions::ScriptPresentationWorld> {
        Some(self)
    }

    fn logic_random(&self) -> Option<&SessionRandom> {
        Some(&self.world.logic_random)
    }

    fn script_audio_duration_ms(&self, name: &str) -> Option<f32> {
        self.drive_script_audio_duration_ms(name)
    }

    fn script_player_name_token(
        &mut self,
        raw: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<Option<String>> {
        self.drive_script_player_name_token(raw, current_player)
    }

    fn side_script_current_player(&self, side_index: usize) -> ScriptOwnerQuery<Option<String>> {
        self.drive_side_script_current_player(side_index)
    }

    fn current_player_ai_difficulty(
        &self,
        player: &str,
    ) -> ScriptOwnerQuery<generals_sim::scripting::program_execution::ScriptDifficulty> {
        self.drive_current_player_ai_difficulty(player)
    }

    fn music_track_completed(
        &mut self,
        track: &str,
        number_of_times: i32,
    ) -> Option<generals_sim::GameLogicResult<bool>> {
        self.drive_music_track_completed(track, number_of_times)
    }

    fn speech_play(
        &mut self,
        name: &str,
        allow_overlap: bool,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.play_script_speech(name, allow_overlap))
    }

    fn audio(
        &mut self,
        request: generals_sim::scripting::world::ScriptAudioRequest<'_>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.apply_script_audio(request))
    }

    fn set_campaign_victorious(
        &mut self,
        victorious: bool,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        use generals_sim::scripting::mission_actions::ScriptMissionWorld;
        Some(ScriptMissionWorld::set_campaign_victorious(self, victorious))
    }

    fn create_win_lose_window(
        &mut self,
        layout_filename: &str,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        use generals_sim::scripting::mission_actions::ScriptMissionWorld;
        Some(ScriptMissionWorld::create_win_lose_window(self, layout_filename))
    }

    fn destroy_win_lose_window(&mut self) -> Option<generals_sim::GameLogicResult<()>> {
        use generals_sim::scripting::mission_actions::ScriptMissionWorld;
        Some(ScriptMissionWorld::destroy_win_lose_window(self))
    }

    fn close_game_windows(&mut self) -> Option<generals_sim::GameLogicResult<()>> {
        use generals_sim::scripting::mission_actions::ScriptMissionWorld;
        Some(ScriptMissionWorld::close_game_windows(self))
    }

    fn enqueue_clear_game_data(&mut self) -> Option<()> {
        self.world.replay_pending.enqueue_script_clear_game_data();
        Some(())
    }

    fn initialize_named_cache(&mut self) -> Option<()> {
        self.world.initialize_receiving_named_script_cache();
        Some(())
    }

    fn set_buildable_status_override(
        &mut self,
        template: &str,
        status: i32,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.world.script_set_buildable_override(template, status);
        Some(Ok(()))
    }

    fn command_bar_override(
        &mut self,
        button: &str,
        template: &str,
        slot: Option<i32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.world
            .script_command_bar_override(button, template, slot);
        Some(Ok(()))
    }

    fn local_victory_state(
        &self,
    ) -> generals_sim::scripting::world::ScriptOwnerQuery<(bool, bool, bool)> {
        self.drive_local_victory_state()
    }

    fn set_draw_icon_ui(&mut self, enabled: bool) -> Option<generals_sim::GameLogicResult<()>> {
        self.world.set_draw_icon_ui(enabled);
        Some(Ok(()))
    }

    fn set_show_behind_building_markers(
        &mut self,
        enabled: bool,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.world.set_show_behind_building_markers(enabled);
        Some(Ok(()))
    }

    fn set_render_policy(
        &mut self,
        policy: generals_sim::scripting::world::ScriptRenderPolicy,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.world.apply_script_render_policy(policy);
        Some(Ok(()))
    }

    fn override_hulk_lifetime(&mut self, frames: i32) -> Option<generals_sim::GameLogicResult<()>> {
        self.world.native_hulk_max_lifetime_override = frames;
        Some(Ok(()))
    }

    fn object_lifecycle(
        &mut self,
        request: &generals_sim::scripting::lifecycle_actions::LifecycleAction,
        this_object: Option<u32>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_object_lifecycle(request, this_object, calling, condition)
    }

    fn player_relates(
        &mut self,
        source: &str,
        destination: &str,
        relationship: Relationship,
        current: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_player_relates(source, destination, relationship, current)
    }

    fn prioritize_skirmish_building(
        &mut self,
        template: &str,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_prioritize_skirmish_building(template, current_player)
    }

    fn player_hunt(
        &mut self,
        player: &str,
        current: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_player_hunt(player, current)
    }

    fn exclude_player_from_score(
        &mut self,
        player: &str,
        current: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_exclude_player_from_score(player, current)
    }

    fn kill_player(
        &mut self,
        player: &str,
        current: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_kill_player(player, current)
    }

    fn named_frame_command(
        &mut self,
        request: ScriptNamedCommand<'_>,
        this_object: Option<u32>,
    ) -> ScriptOwnerQuery<()> {
        self.drive_named_frame_command(request, this_object)
    }

    fn money(
        &mut self,
        request: &generals_sim::scripting::world::HostScriptMoneyRequest,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_money(request, current_player)
    }

    fn object_status_action(
        &mut self,
        action: &generals_sim::scripting::object_status_actions::ObjectStatusAction,
        this_object: Option<u32>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_object_status_action(action, this_object, calling, condition)
    }

    fn object_sound(
        &mut self,
        request: &generals_sim::scripting::world::HostScriptObjectSoundRequest,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.apply_script_object_sound(request, this_object))
    }

    fn radar_event(
        &mut self,
        target: generals_sim::scripting::radar::RadarEventTarget<'_>,
        kind: game_engine::common::system::radar::RadarEventType,
        this_object: Option<u32>,
        calling_team: Option<u32>,
        condition_team: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.apply_radar_event(target, kind, this_object, calling_team, condition_team))
    }

    fn named_containment(
        &self,
        unit: &str,
        this_object: Option<u32>,
    ) -> ScriptOwnerQuery<generals_sim::scripting::world::ScriptContainmentStatus> {
        self.drive_named_containment(unit, this_object)
    }

    fn named_owned_by_player(
        &self,
        unit: &str,
        player: &str,
        current_player: Option<&str>,
        this_object: Option<u32>,
    ) -> ScriptOwnerQuery<bool> {
        self.drive_named_owned_by_player(unit, player, current_player, this_object)
    }

    fn named_lifecycle(
        &self,
        name: &str,
        this_object: Option<u32>,
    ) -> ScriptOwnerQuery<generals_sim::scripting::world::ScriptNamedLifecycle> {
        self.drive_named_lifecycle(name, this_object)
    }

    fn set_object_difficulty_bonus(&mut self, enable: bool) -> Option<()> {
        self.drive_set_object_difficulty_bonus(enable)
    }

    fn update_team_states(
        &mut self,
        runtime: &generals_sim::scripting::interpreter::ScriptInterpreter,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_update_team_states(runtime)
    }

    fn local_player_observer(&self) -> ScriptOwnerQuery<bool> {
        use generals_sim::scripting::mission_actions::ScriptMissionWorld;
        ScriptOwnerQuery::Present(ScriptMissionWorld::local_player_is_observer(self))
    }

    fn create_named_object(
        &mut self,
        name: &str,
        request: generals_sim::scripting::world::ScriptObjectCreation<'_>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.receive_create_named_object(name, request, calling, condition)
    }

    fn create_named_object_at_waypoint(
        &mut self,
        name: Option<&str>,
        template: &str,
        team: &str,
        waypoint: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.receive_create_named_object_at_waypoint(
            name, template, team, waypoint, calling, condition,
        )
    }

    fn create_object(
        &mut self,
        request: generals_sim::scripting::world::ScriptObjectCreation<'_>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_create_object(request, calling, condition)
    }

    fn object_appearance(
        &mut self,
        action: &generals_sim::scripting::object_appearance_actions::ObjectAppearanceAction,
        this_object: Option<u32>,
        calling_team: Option<u32>,
        condition_team: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_object_appearance(action, this_object, calling_team, condition_team)
    }

    fn team_attack_named(
        &mut self,
        team: &str,
        target: &str,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_team_attack_named(team, target, this_object, calling, condition)
    }

    fn named_object_id(&self, name: &str, this_object: Option<u32>) -> ScriptOwnerQuery<u32> {
        self.world
            .owned_named_script_object(name, this_object.map(ObjectId))
            .map_or(ScriptOwnerQuery::Missing, |id| {
                ScriptOwnerQuery::Present(id.0)
            })
    }

    fn named_superweapon_display(
        &mut self,
        name: &str,
        show: bool,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_named_superweapon_display(name, show, this_object)
    }

    fn team_guard_position(
        &mut self,
        team: &str,
        waypoint: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_guard_position(team, waypoint, calling, condition),
        )
    }

    fn team_guard_area(
        &mut self,
        team: &str,
        area: &str,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_team_guard_area(team, area, current_player, calling, condition)
    }

    fn team_guard_object(
        &mut self,
        team: &str,
        target: &str,
        this_object: Option<u32>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_team_guard_object(
            team,
            target,
            this_object.map(ObjectId),
            calling,
            condition,
        ))
    }

    fn team_attack_team(
        &mut self,
        source: &str,
        target: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_team_attack_team(source, target, calling, condition)
    }

    fn team_attack_area(
        &mut self,
        team: &str,
        area: &str,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_team_attack_area(team, area, current_player, calling, condition)
    }

    fn named_waypoint(
        &mut self,
        unit: &str,
        waypoint: &str,
        follow: Option<bool>,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.world
            .apply_owned_named_waypoint(unit, waypoint, follow, this_object.map(ObjectId));
        Some(Ok(()))
    }

    fn named_fire_weapon_following_waypoint_path(
        &mut self,
        unit: &str,
        waypoint_path: &str,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_named_fire_weapon_following_waypoint_path(unit, waypoint_path)
    }

    fn team_hunt_button(
        &mut self,
        team: &str,
        button: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_hunt_button(team, button, calling, condition),
        )
    }

    fn team_hunt(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_team_hunt(team, calling, condition))
    }

    fn team_load_transports(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_load_transports(team, calling, condition),
        )
    }

    fn team_relationship_override(
        &mut self,
        action: generals_sim::scripting::world::ScriptTeamRelationship<'_>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_relationship_override(action, calling, condition),
        )
    }

    fn player_team_relationship_override(
        &mut self,
        action: generals_sim::scripting::world::ScriptPlayerTeamRelationship<'_>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_player_team_relationship_override(action, calling, condition),
        )
    }

    fn team_capture_nearest_unowned_faction_unit(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_team_capture_nearest_unowned_faction_unit(team, calling, condition)
    }

    fn team_transfer(
        &mut self,
        team: &str,
        player: &str,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_team_transfer(team, player, current_player, calling, condition)
    }

    fn transfer_player_assets(
        &mut self,
        source: &str,
        destination: &str,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_transfer_player_assets(source, destination, current_player)
    }

    fn sell_everything(
        &mut self,
        player: &str,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_sell_everything(player, current_player)
    }

    fn team_waypoint_path(
        &mut self,
        team: &str,
        path: &str,
        as_team: bool,
        exact: bool,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_waypoint_path(team, path, as_team, exact, calling, condition),
        )
    }

    fn team_move_to_waypoint(
        &mut self,
        team: &str,
        waypoint: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_team_move_to_waypoint(team, waypoint, calling, condition)
    }

    fn named_attack_area(
        &mut self,
        unit: &str,
        area: &str,
        current_player: Option<&str>,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_named_attack_area(unit, area, current_player, this_object)
    }

    fn named_attack_team(
        &mut self,
        unit: &str,
        team: &str,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_named_attack_team(unit, team, this_object, calling, condition)
    }

    fn team_nearest_button(
        &mut self,
        request: &generals_sim::scripting::command_button_actions::CommandButtonAction<'_>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_nearest_button(request, calling, condition),
        )
    }

    fn team_partial_button(
        &mut self,
        team: &str,
        button: &str,
        percentage: f32,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_partial_button(team, button, percentage, calling, condition),
        )
    }

    fn skirmish_attack_nearest_group(
        &mut self,
        team: &str,
        comparison: Option<generals_sim::scripting::program::ComparisonType>,
        value: i32,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_skirmish_attack_nearest_group(team, comparison, value, calling, condition)
    }

    fn skirmish_button_on_most_valuable(
        &mut self,
        team: &str,
        button: &str,
        range: f32,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_skirmish_button_on_most_valuable(team, button, range, calling, condition)
    }

    fn team_panic(
        &mut self,
        team: &str,
        path: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_panic(team, path, calling, condition),
        )
    }

    fn team_policy(
        &mut self,
        team: &str,
        change: generals_sim::scripting::world::TeamPolicyChange<'_>,
        interpreter: &generals_sim::scripting::interpreter::ScriptInterpreter,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_script_team_policy(team, change, interpreter))
    }

    fn team_wander(
        &mut self,
        team: &str,
        path: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_wander(team, path, calling, condition),
        )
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
        self.drive_skirmish_approach_path(team, path, as_team, follow, current_player, calling, condition)
    }

    fn named_waypoint_complete(
        &self,
        unit: &str,
        path: &str,
        this_object: Option<u32>,
    ) -> ScriptOwnerQuery<bool> {
        self.drive_named_waypoint_complete(unit, path, this_object)
    }

    fn team_waypoint_complete(
        &self,
        team: &str,
        path: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> ScriptOwnerQuery<bool> {
        self.drive_team_waypoint_complete(team, path, calling, condition)
    }

    fn team_area_membership(
        &mut self,
        team: &str,
        area: &str,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
        which_to_consider: u32,
    ) -> ScriptOwnerQuery<generals_sim::scripting::world::ScriptTeamAreaMembership> {
        self.drive_team_area_membership(team, area, current_player, calling, condition, which_to_consider)
    }

    fn skirmish_special_power_exists(&self, power_name: &str) -> ScriptOwnerQuery<bool> {
        self.drive_skirmish_special_power_exists(power_name)
    }

    fn skirmish_special_power_readiness(
        &self,
        owner: u32,
        power_name: &str,
    ) -> ScriptOwnerQuery<ScriptSpecialPowerReadiness> {
        self.drive_skirmish_special_power_readiness(owner, power_name)
    }

    fn skirmish_census(&self, query: ScriptSkirmishCensus) -> ScriptOwnerQuery<i32> {
        self.drive_skirmish_census(query)
    }

    fn player_discovered_by(&self, owner: u32, viewer: u32) -> ScriptOwnerQuery<bool> {
        self.drive_player_discovered_by(owner, viewer)
    }

    fn player_was_attacked(&self, player: u32, attacker: u32) -> bool {
        self.drive_player_was_attacked(player, attacker)
    }

    fn player_outside_area_preflight(
        &mut self,
        player: &str,
        player_mask: u32,
        area: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<(u32, bool)> {
        self.drive_player_outside_area_preflight(player, player_mask, area, current_player)
    }

    fn player_area_value(
        &mut self,
        player: &str,
        player_mask: u32,
        area: &str,
        current_player: Option<&str>,
        query: ScriptPlayerAreaQuery<'_>,
    ) -> ScriptOwnerQuery<generals_sim::scripting::world::ScriptPlayerAreaCensus> {
        self.drive_player_area_value(player, player_mask, area, current_player, query)
    }

    fn named_query_fact(
        &self,
        name: &str,
        this_object: Option<u32>,
    ) -> ScriptOwnerQuery<(u32, generals_sim::scripting::world::HostScriptQueryObject)> {
        self.drive_named_query_fact(name, this_object)
    }

    fn receiving_player_query_name(
        &self,
        name: &str,
        current: Option<&str>,
    ) -> ScriptOwnerQuery<String> {
        self.drive_receiving_player_query_name(name, current)
    }

    fn named_selection(
        &self,
        literal_name: &str,
        _this_object: Option<u32>,
    ) -> ScriptOwnerQuery<generals_sim::scripting::world::ScriptSelectionStatus> {
        self.drive_named_selection(literal_name, _this_object)
    }

    fn named_inside_area(
        &mut self,
        unit: &str,
        area: &str,
        current_player: Option<&str>,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> ScriptOwnerQuery<bool> {
        self.drive_named_inside_area(unit, area, current_player, this_object)
    }

    fn named_entered_area(
        &mut self,
        unit: &str,
        area: &str,
        current_player: Option<&str>,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> ScriptOwnerQuery<bool> {
        self.drive_named_entered_area(unit, area, current_player, this_object)
    }

    fn named_exited_area(
        &mut self,
        unit: &str,
        area: &str,
        current_player: Option<&str>,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> ScriptOwnerQuery<bool> {
        self.drive_named_exited_area(unit, area, current_player, this_object)
    }

    fn scoring_enabled(&mut self, enabled: bool) -> ScriptOwnerQuery<()> {
        self.world.set_scoring_enabled(enabled);
        ScriptOwnerQuery::Present(())
    }

    fn eva_enabled(&mut self, enabled: bool) -> ScriptOwnerQuery<()> {
        self.world.set_eva_enabled(enabled);
        ScriptOwnerQuery::Present(())
    }

    fn building_entered_by_player(
        &self,
        player: &str,
        building: &str,
        current_player: Option<&str>,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> ScriptOwnerQuery<bool> {
        self.drive_building_entered_by_player(player, building, current_player, this_object)
    }

    fn sighting_observer(
        &self,
        unit: &str,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> ScriptOwnerQuery<u32> {
        self.drive_sighting_observer(unit, this_object)
    }

    fn any_sighted_object(
        &self,
        observer: u32,
        player: u32,
        filter: ScriptSightingFilter<'_>,
    ) -> bool {
        self.drive_any_sighted_object(observer, player, filter)
    }

    fn skirmish_player_can_build_any(
        &mut self,
        player: &str,
        mask: u32,
        object_types: &[String],
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<(u32, bool)> {
        self.drive_skirmish_player_can_build_any(player, mask, object_types, current_player)
    }

    fn player_construction(
        &mut self,
        request: &ScriptPlayerConstructionRequest,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_player_construction(request, current_player)
    }

    fn player_acquired_science_source(
        &mut self,
        player: &str,
        player_mask: u32,
        science: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<(usize, Option<ScienceType>)> {
        self.drive_player_acquired_science_source(player, player_mask, science, current_player)
    }

    fn player_can_purchase_science(&self, player: u32, science: &str) -> ScriptOwnerQuery<bool> {
        self.drive_player_can_purchase_science(player, science)
    }

    fn player_science_action(
        &mut self,
        player: &str,
        science: &str,
        grant: bool,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_player_science_action(player, science, grant, current_player)
    }

    fn player_science_availability(
        &mut self,
        player: &str,
        science: &str,
        availability: generals_sim::science::ScienceAvailabilityType,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<()> {
        self.drive_player_science_availability(player, science, availability, current_player)
    }

    fn player_rank(
        &mut self,
        request: &ScriptPlayerRankRequest,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_player_rank(request, current_player)
    }

    fn script_event_player_slot(
        &mut self,
        player: &str,
        mask: u32,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<usize> {
        self.drive_script_event_player_slot(player, mask, current_player)
    }

    fn team_guard(
        &mut self,
        team: &str,
        calling_team: Option<u32>,
        condition_team: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_guard(team, calling_team, condition_team),
        )
    }

    fn team_idle(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<bool>> {
        Some(
            self.world
                .apply_owned_team_idle(team, calling, condition, &mut self.ui),
        )
    }

    fn team_guard_supply_center(
        &mut self,
        team: &str,
        supplies: i32,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_guard_supply_center(team, supplies, calling, condition),
        )
    }

    fn team_guard_tunnel(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_guard_tunnel(team, calling, condition),
        )
    }

    fn player_units_idle(&mut self, idle: bool) -> Option<generals_sim::GameLogicResult<()>> {
        self.world.apply_owned_player_units_idle(idle);
        Some(Ok(()))
    }

    fn team_stop(
        &mut self,
        team: &str,
        calling: Option<generals_sim::team::TeamID>,
        condition: Option<generals_sim::team::TeamID>,
        disband: bool,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_team_stop_with_effects(
            team,
            calling,
            condition,
            disband,
            &mut self.ui,
        ))
    }

    fn team_attitude(
        &mut self,
        team: &str,
        calling_team: Option<u32>,
        condition_team: Option<u32>,
        mood: i32,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_team_attitude(team, calling_team, condition_team, mood),
        )
    }

    fn team_for_sequence(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
        starting: bool,
    ) -> Option<generals_sim::GameLogicResult<Option<u32>>> {
        self.drive_team_for_sequence(team, calling, condition, starting)
    }

    fn nearest_object_move(
        &mut self,
        request: generals_sim::scripting::world::ScriptNearestObjectRequest<'_>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_nearest_object_move(request))
    }

    fn named_attitude(
        &mut self,
        unit: &str,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
        mood: i32,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_named_attitude(unit, this_object.map(ObjectId), mood))
    }

    fn force_select_object(
        &mut self,
        request: &generals_sim::scripting::object_control_actions::ForceSelection<'_>,
        calling_team: Option<u32>,
        condition_team: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.receive_force_selection(request, calling_team, condition_team))
    }

    fn named_attack_priority(
        &mut self,
        name: &str,
        set: &str,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.receive_named_attack_priority(name, set, this_object)
    }

    fn named_evac_disposition(
        &mut self,
        name: &str,
        disposition: i32,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.receive_named_evac_disposition(name, disposition, this_object)
    }

    fn named_panel_flag(
        &mut self,
        name: &str,
        flag: ObjectPanelFlag,
        enabled: bool,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.receive_named_panel_flag(name, flag, enabled, this_object)
    }

    fn team_panel_flag(
        &mut self,
        team: &str,
        flag: ObjectPanelFlag,
        enabled: bool,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.receive_team_panel_flag(team, flag, enabled, calling, condition))
    }

    fn named_warehouse_value(
        &mut self,
        name: &str,
        cash: i32,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.receive_named_warehouse_value(name, cash, this_object)
    }

    fn named_runtime(
        &mut self,
        request: generals_sim::scripting::world::ScriptNamedRuntimeRequest<'_>,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.receive_named_runtime(request, this_object)
    }

    fn garrison_request(
        &mut self,
        request: generals_sim::scripting::world::HostScriptGarrisonEnterExitRequest,
        this_object: Option<u32>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.receive_garrison_request(request, this_object, calling, condition)
    }

    fn team_exit_all(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_receiving_team_exit_all(team, calling, condition, &mut self.ui),
        )
    }

    fn named_special_power(
        &mut self,
        request: &generals_sim::scripting::object_control_actions::NamedSpecialPower<'_>,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.receive_named_special_power(request, this_object)
    }

    fn command_button_request(
        &mut self,
        request: &generals_sim::scripting::command_button_actions::CommandButtonAction<'_>,
        this_object: Option<u32>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.receive_command_button_request(request, this_object, calling, condition)
    }

    fn team_face(
        &mut self,
        team: &str,
        target: generals_sim::scripting::navigation_actions::TeamFaceTarget<'_>,
        this_object: Option<u32>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.receive_team_face(team, target, this_object, calling, condition))
    }

    fn named_command(
        &mut self,
        request: ScriptNamedCommand<'_>,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_named_script_command(
            request,
            this_object.map(ObjectId),
            &mut self.ui,
        ))
    }

    fn condition_player_id(
        &mut self,
        player: &str,
        mask: u32,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<u32> {
        self.drive_condition_player_id(player, mask, current_player)
    }

    fn player_faction(&self, player_id: u32) -> Option<&str> {
        self.drive_player_faction(player_id)
    }

    fn player_start_index(&self, player: u32) -> Option<i32> {
        self.world.get_player(player).map(|player| player.start_position)
    }

    fn script_area_exists(&mut self, area: &str, current_player: Option<&str>) -> Option<bool> {
        Some(
            self.world
                .qualified_script_area(area, current_player)
                .is_some_and(|name| self.world.has_qualified_script_area(&name)),
        )
    }

    fn supplies_value_in_perimeter(
        &mut self,
        owner: u32,
        distance: f32,
        area: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<f32> {
        self.drive_supplies_value_in_perimeter(owner, distance, area, current_player)
    }

    fn tech_building_within_distance(
        &mut self,
        player_id: u32,
        distance: f32,
        area: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<bool> {
        self.drive_tech_building_within_distance(player_id, distance, area, current_player)
    }

    fn named_upgrade(
        &mut self,
        name: &str,
        upgrade: &str,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_named_upgrade(name, upgrade, this_object)
    }

    fn named_special_power_countdown(
        &mut self,
        request: generals_sim::scripting::special_power_actions::NamedSpecialPowerCountdown<'_>,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_named_special_power_countdown(request, this_object)
    }

    fn water(
        &mut self,
        request: ScriptWaterRequest<'_>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(
            self.world
                .apply_owned_script_water_with_effects(request, &mut self.ui),
        )
    }

    fn radar_visibility(&mut self, enabled: bool) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.apply_script_radar_visibility(enabled))
    }

    fn waypoint_visibility(
        &mut self,
        operation: generals_sim::scripting::map_reveals::WaypointVisibility,
        waypoint: &str,
        radius: f32,
        player: &str,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.apply_receiving_waypoint_visibility(
            operation, waypoint, radius, player, current_player,
        ))
    }

    fn named_map_visibility(
        &mut self,
        operation: generals_sim::scripting::map_reveals::NamedRevealOperation,
        reveal: &generals_sim::scripting::map_reveals::NamedReveal,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.apply_receiving_named_reveal(operation, reveal, current_player))
    }

    fn map_visibility_all(
        &mut self,
        operation: generals_sim::scripting::world::ScriptMapVisibilityOperation,
        player_name: &str,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.apply_script_map_visibility(operation, player_name, current_player))
    }

    fn ai_player(
        &mut self,
        request: ScriptAiPlayerRequest<'_>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_ai_player(request)
    }

    fn script_waypoint_position(
        &mut self,
        name: &str,
    ) -> Option<generals_sim::GameLogicResult<Option<glam::Vec3>>> {
        Some(self.receiving_map_waypoint(name))
    }

    fn camera_movement_finished(&mut self) -> Option<bool> {
        Some(self.world.camera_movement_finished())
    }

    fn world(
        &mut self,
        request: generals_sim::scripting::world::ScriptWorldRequest<'_>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_world(request)
    }

    fn camera(
        &mut self,
        request: ScriptCameraRequest<'_>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.apply_script_camera(request))
    }

    fn display(
        &mut self,
        request: ScriptDisplayRequest<'_>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.apply_script_display(request))
    }

    fn create_reinforcements(
        &mut self,
        team: &str,
        waypoint: &str,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_create_reinforcements(team, waypoint)
    }

    fn merge_team(
        &mut self,
        source: &str,
        destination: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_merge_team(source, destination, calling, condition)
    }

    fn after_action(&mut self) -> generals_sim::GameLogicResult<()> {
        self.drive_after_action()
    }

    fn literal_template_exists(&self, name: &str) -> ScriptOwnerQuery<bool> {
        self.drive_literal_template_exists(name)
    }

    fn priority_templates_with_kind(
        &self,
        kind: game_engine::common::system::kind_of::KindOfMask,
    ) -> ScriptOwnerQuery<Vec<String>> {
        self.drive_priority_templates_with_kind(kind)
    }

    fn unit_health_percent(&self, name: &str, this_object: Option<u32>) -> ScriptOwnerQuery<i32> {
        self.drive_unit_health_percent(name, this_object)
    }

    fn player_census(
        &mut self,
        player: &str,
        player_mask: u32,
        current_player: Option<&str>,
        scope: generals_sim::scripting::world::ScriptPlayerCensusScope,
    ) -> ScriptOwnerQuery<(i32, generals_sim::scripting::world::HostScriptPlayerCensus)> {
        self.drive_player_census(player, player_mask, current_player, scope)
    }

    fn player_template_count(
        &self,
        player: i32,
        templates: &[String],
        ignore_dead: bool,
    ) -> ScriptOwnerQuery<Option<i32>> {
        self.drive_player_template_count(player, templates, ignore_dead)
    }

    fn player_count_active(&self, player: i32) -> bool {
        self.world.players.get(&(player as u32)).is_some_and(Player::is_active)
    }

    fn player_has_any_objects(
        &self,
        player: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<bool> {
        self.drive_player_has_any_objects(player, current_player)
    }

    fn player_supply_source(
        &mut self,
        token: &str,
        player_mask: u32,
        current_player: Option<&str>,
        query: ScriptSupplyQuery,
    ) -> ScriptOwnerQuery<(u32, bool)> {
        self.drive_player_supply_source(token, player_mask, current_player, query)
    }

    fn object_status(&self, id: u32) -> ScriptOwnerQuery<ScriptObjectStatus> {
        self.drive_object_status(id)
    }

    fn condition_team_roster(
        &self,
        name: &str,
        calling: Option<u32>,
        contextual: Option<u32>,
    ) -> generals_sim::GameLogicResult<ScriptOwnerQuery<ScriptConditionTeam>> {
        self.drive_condition_team_roster(name, calling, contextual)
    }

    fn script_team_id(
        &self,
        name: &str,
        calling: Option<u32>,
        context: Option<u32>,
    ) -> generals_sim::GameLogicResult<ScriptOwnerQuery<u32>> {
        self.drive_script_team_id(name, calling, context)
    }

    fn script_command_button(&self, name: &str) -> ScriptOwnerQuery<ScriptCommandButton> {
        self.world.script_command_button_definition(name)
    }

    fn script_command_button_power(&self, member: u32, power: &str) -> Option<bool> {
        self.world.script_command_button_power(ObjectId(member), power)
    }

    fn script_command_button_upgrade(&self, member: u32, upgrade: &str) -> bool {
        self.world.script_command_button_upgrade(ObjectId(member), upgrade)
    }

    fn script_last_damage_source(&self, member: u32) -> Option<ScriptDamageSource<'_>> {
        self.drive_script_last_damage_source(member)
    }

    fn script_object_status_bits(&self, member: u32) -> Option<u64> {
        self.drive_script_object_status_bits(member)
    }

    fn script_discovery_candidate(&self, member: u32) -> bool {
        self.drive_script_discovery_candidate(member)
    }

    fn script_object_shroud(
        &self,
        member: u32,
        viewer: u32,
    ) -> Option<generals_sim::object::ObjectShroudStatus> {
        self.drive_script_object_shroud(member, viewer)
    }

    fn team_instances(&self, name: &str) -> ScriptOwnerQuery<Vec<u32>> {
        self.drive_team_instances(name)
    }

    fn team_name(&self, id: u32) -> ScriptOwnerQuery<String> {
        self.drive_team_name(id)
    }

    fn team_state(
        &self,
        name: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> ScriptOwnerQuery<String> {
        self.drive_team_state(name, calling, condition)
    }

    fn set_team_state(
        &mut self,
        name: &str,
        state: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.drive_set_team_state(name, state, calling, condition)
    }

    fn condition_team_after(
        &self,
        name: &str,
        after: Option<u32>,
    ) -> ScriptOwnerQuery<Option<u32>> {
        self.drive_condition_team_after(name, after)
    }

    fn team_current_player(&self, id: u32) -> ScriptOwnerQuery<Option<String>> {
        self.drive_team_current_player(id)
    }

    fn team_contained(
        &self,
        name: &str,
        calling: Option<u32>,
        condition: Option<u32>,
        all: bool,
    ) -> ScriptOwnerQuery<bool> {
        self.drive_team_contained(name, calling, condition, all)
    }

    fn set_named_train_held(
        &mut self,
        name: &str,
        held: bool,
        this_object: Option<u32>,
    ) -> Option<()> {
        self.drive_set_named_train_held(name, held, this_object)
    }

    fn set_named_cave_index(
        &mut self,
        name: &str,
        index: i32,
        this_object: Option<u32>,
    ) -> Option<()> {
        self.drive_set_named_cave_index(name, index, this_object)
    }

    fn team_presence(
        &self,
        name: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> ScriptOwnerQuery<ScriptTeamPresence> {
        self.drive_team_presence(name, calling, condition)
    }

    fn team_has_units(
        &self,
        name: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> ScriptOwnerQuery<bool> {
        self.drive_team_has_units(name, calling, condition)
    }

    fn team_status(&self, id: u32) -> ScriptOwnerQuery<ScriptTeamStatus> {
        self.drive_team_status(id)
    }

    fn team_area_transition(
        &mut self,
        transition: generals_sim::scripting::world::ScriptTeamAreaTransition,
        team: &str,
        area: &str,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
        surfaces_allowed: u32,
    ) -> ScriptOwnerQuery<bool> {
        self.drive_team_area_transition(transition, team, area, current_player, calling, condition, surfaces_allowed)
    }

    fn bridge_damage_states_changed(&self) -> Option<bool> {
        self.drive_bridge_damage_states_changed()
    }

    fn bridge_status(
        &self,
        name: &str,
        this_object: Option<u32>,
    ) -> Option<ScriptBridgeStatus> {
        self.drive_bridge_status(name, this_object)
    }

    fn sequential_current_player(
        &self,
        object_id: u32,
        team_id: Option<u32>,
    ) -> ScriptOwnerQuery<Option<String>> {
        self.drive_sequential_current_player(object_id, team_id)
    }
}
