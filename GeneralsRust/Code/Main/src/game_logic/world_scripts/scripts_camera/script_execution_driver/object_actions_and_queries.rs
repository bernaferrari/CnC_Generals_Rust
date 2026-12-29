//! Named object, template, lifecycle, status, upgrade, shroud, and special-power script operations.
use super::*;

impl HostScriptExecutionDriver<'_> {
    pub(super) fn drive_object_lifecycle(
        &mut self,
        request: &generals_sim::scripting::lifecycle_actions::LifecycleAction,
        this_object: Option<u32>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_script_lifecycle_with_effects(
            request,
            this_object.map(ObjectId),
            calling,
            condition,
            self.interpreter,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_named_frame_command(
        &mut self,
        request: ScriptNamedCommand<'_>,
        this_object: Option<u32>,
    ) -> ScriptOwnerQuery<()> {
        let unit = match request {
            ScriptNamedCommand::Stop { unit } | ScriptNamedCommand::Guard { unit } => unit,
            _ => return ScriptOwnerQuery::Missing,
        };
        let Some(id) = self
            .world
            .owned_named_script_object(unit, this_object.map(ObjectId))
        else {
            return ScriptOwnerQuery::Missing;
        };
        if !self
            .world
            .host_object(id)
            .is_some_and(|object| object.has_ai_update_interface())
        {
            return ScriptOwnerQuery::Missing;
        }
        match request {
            ScriptNamedCommand::Stop { .. } => self.world.apply_owned_script_idle(id),
            ScriptNamedCommand::Guard { .. } => {
                // CPP4793 differs from NamedGuard: no leaveGroup.
                let Some(position) = self
                    .world
                    .host_object(id)
                    .map(|object| object.get_position())
                else {
                    return ScriptOwnerQuery::Missing;
                };
                self.world.apply_unit_locomotor_set(id, "normal");
                self.world.apply_owned_script_guard_position(id, position);
            }
            _ => unreachable!(),
        }
        ScriptOwnerQuery::Present(())
    }

    pub(super) fn drive_object_status_action(
        &mut self,
        action: &generals_sim::scripting::object_status_actions::ObjectStatusAction,
        this_object: Option<u32>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_script_object_status(
            action,
            this_object.map(ObjectId),
            calling,
            condition,
            self.interpreter,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_named_containment(
        &self,
        unit: &str,
        this_object: Option<u32>,
    ) -> ScriptOwnerQuery<generals_sim::scripting::world::ScriptContainmentStatus> {
        let Some(id) = self
            .world
            .owned_named_script_object(unit, this_object.map(ObjectId))
        else {
            return ScriptOwnerQuery::Missing;
        };
        self.world
            .owned_script_containment(id)
            .map(ScriptOwnerQuery::Present)
            .unwrap_or(ScriptOwnerQuery::Missing)
    }

    pub(super) fn drive_named_owned_by_player(
        &self,
        unit: &str,
        player: &str,
        current_player: Option<&str>,
        this_object: Option<u32>,
    ) -> ScriptOwnerQuery<bool> {
        let Some(player) = self.script_player_id(player, current_player) else {
            return ScriptOwnerQuery::Missing;
        };
        let Some(object) = self
            .world
            .owned_named_script_object(unit, this_object.map(ObjectId))
            .and_then(|id| self.world.host_object(id))
        else {
            return ScriptOwnerQuery::Missing;
        };
        ScriptOwnerQuery::Present(object.owner_player_id == Some(player))
    }

    pub(super) fn drive_named_lifecycle(
        &self,
        name: &str,
        this_object: Option<u32>,
    ) -> ScriptOwnerQuery<generals_sim::scripting::world::ScriptNamedLifecycle> {
        let object = self
            .world
            .owned_named_script_object(name, this_object.map(ObjectId))
            .and_then(|id| self.world.host_object(id));
        ScriptOwnerQuery::Present(generals_sim::scripting::world::ScriptNamedLifecycle {
            exists: object.is_some(),
            effectively_dead: object.is_some_and(|object| object.status.effectively_dead),
            ever_existed: self.world.scenario.scripting.named_script_cache.did_exist(name),
        })
    }

    pub(super) fn drive_set_object_difficulty_bonus(&mut self, enable: bool) -> Option<()> {
        self.world
            .apply_or_strip_difficulty_bonuses_for_all_objects(enable, &mut self.ui);
        Some(())
    }

    pub(super) fn drive_create_object(
        &mut self,
        request: generals_sim::scripting::world::ScriptObjectCreation<'_>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_script_create_object_with_effects(
            request,
            calling,
            condition,
            self.interpreter,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_object_appearance(
        &mut self,
        action: &generals_sim::scripting::object_appearance_actions::ObjectAppearanceAction,
        this_object: Option<u32>,
        calling_team: Option<u32>,
        condition_team: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_script_object_appearance(
            action,
            this_object.map(ObjectId),
            calling_team,
            condition_team,
        ))
    }

    pub(super) fn drive_named_superweapon_display(
        &mut self,
        name: &str,
        show: bool,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let Some(id) = self
            .world
            .owned_named_script_object(name, this_object.map(ObjectId))
        else {
            return Some(Ok(()));
        };
        let mutation = if show {
            crate::game_logic::mission_scripts::SuperweaponObjectDisplayMutation::Show {
                object_id: id.0,
            }
        } else {
            crate::game_logic::mission_scripts::SuperweaponObjectDisplayMutation::Hide {
                object_id: id.0,
            }
        };
        self.world
            .scenario.scripting.mission_scripts
            .push_superweapon_object_display_mutation(mutation);
        Some(Ok(()))
    }

    pub(super) fn drive_named_fire_weapon_following_waypoint_path(
        &mut self,
        unit: &str,
        waypoint_path: &str,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world
            .host_script_named_fire_weapon_following_path_with_effects(
                unit,
                waypoint_path,
                &mut self.ui,
            ))
    }

    pub(super) fn drive_named_attack_area(
        &mut self,
        unit: &str,
        area: &str,
        current_player: Option<&str>,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let Some(source) = self.world.owned_named_script_object(unit, this_object.map(ObjectId))
        else {
            return Some(Ok(()));
        };
        let Some(area) = self.world.qualified_script_area(area, current_player) else {
            return Some(Ok(()));
        };
        Some(self.world.apply_owned_named_attack_area_with_effects(
            source,
            &area,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_named_attack_team(
        &mut self,
        unit: &str,
        team: &str,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let force_normal = match self.choose_victim_uses_normal() {
            Ok(value) => value,
            Err(error) => return Some(Err(error)),
        };
        Some(self.world.apply_owned_named_attack_team(
            unit,
            team,
            this_object.map(ObjectId),
            calling,
            condition,
            force_normal,
            &mut self.ui,
        ))
    }

    // CPP ScriptConditions1301-1325: resolve actual named Object, require AI,
    // then compare the completed waypoint's labels exactly. No active goal or
    // motion destination can stand in for a completed waypoint.
    pub(super) fn drive_named_waypoint_complete(
        &self,
        unit: &str,
        path: &str,
        this_object: Option<u32>,
    ) -> ScriptOwnerQuery<bool> {
        let Some(object) = self
            .world
            .owned_named_script_object(unit, this_object.map(ObjectId))
            .and_then(|id| self.world.host_object(id))
        else {
            return ScriptOwnerQuery::Missing;
        };
        ScriptOwnerQuery::Present(
            object.has_ai_update_interface()
                && object
                    .motion.navigation.completed_waypoint_labels
                    .iter()
                    .any(|label| label == path),
        )
    }

    pub(super) fn drive_skirmish_special_power_exists(&self, power_name: &str) -> ScriptOwnerQuery<bool> {
        let template_exists = match self.world.definitions.object_content.receiving_module_content.as_ref() {
            Some(content) => content
                .action_definitions()
                .powers
                .find_template(power_name)
                .is_some(),
            None => self.world.definitions.templates.values().any(|template| {
                template.powers.special_power_modules.iter().any(|module| {
                    module
                        .special_power_template
                        .eq_ignore_ascii_case(power_name)
                })
            }),
        };
        ScriptOwnerQuery::Present(template_exists)
    }

    pub(super) fn drive_skirmish_special_power_readiness(
        &self,
        owner: u32,
        power_name: &str,
    ) -> ScriptOwnerQuery<ScriptSpecialPowerReadiness> {
        let Some(player) = self.world.get_player(owner) else {
            return ScriptOwnerQuery::Missing;
        };
        let mut earliest_ready_frame = None;
        for object in self
            .world
            .host_objects()
            .registered_values()
            .filter(|object| object.owner_player_id == Some(owner))
        {
            if object.status.under_construction || object.is_disabled() {
                continue;
            }
            if let Some(module) =
                object
                    .thing()
                    .template
                    .powers.special_power_modules
                    .iter()
                    .find(|module| {
                        module
                            .special_power_template
                            .eq_ignore_ascii_case(power_name)
                    })
            {
                if module.required_science.as_deref().is_some_and(|science| {
                    !player.has_unlocked_science(science)
                }) {
                    continue;
                }
                let state_for_module = object.abilities.special_powers.authored_special_power_timers.get(&module.source_index).copied().unwrap_or_default();
                let seconds = if module.shared_n_sync {
                    player.authored_special_power_timers
                        .get(&module.special_power_template.to_ascii_lowercase()).copied().unwrap_or(0.0)
                } else {
                    state_for_module.0
                };
                if seconds <= 0.0 && state_for_module.1 == 0 && !object.is_disabled() {
                    return ScriptOwnerQuery::Present(ScriptSpecialPowerReadiness::Ready);
                }
                let ready_frame = self
                    .world
                    .timing.frame
                    .wrapping_add((seconds.max(0.0) * 30.0) as u32);
                earliest_ready_frame = Some(earliest_ready_frame.map_or(ready_frame, |earliest: u32| earliest.min(ready_frame)));
            }
        }
        ScriptOwnerQuery::Present(ScriptSpecialPowerReadiness::NotReady { earliest_ready_frame })
    }

    pub(super) fn drive_skirmish_census(&self, query: ScriptSkirmishCensus) -> ScriptOwnerQuery<i32> {
        let owner = match query {
            ScriptSkirmishCensus::NeutralUnmanned => self.world.get_players().values()
                .find(|player| player.team == Team::Neutral)
                .map(|player| player.id),
            ScriptSkirmishCensus::Garrisoned(owner) | ScriptSkirmishCensus::Captured(owner) => Some(owner),
        };
        let Some(owner) = owner else {
            return ScriptOwnerQuery::Missing;
        };
        let count = self
            .world
            .host_objects()
            .registered_values()
            .filter(|object| {
                object.owner_player_id == Some(owner)
                    || (matches!(query, ScriptSkirmishCensus::NeutralUnmanned)
                        && object.owner_player_id.is_none()
                        && object.team == Team::Neutral)
            })
            .filter(|object| match query {
                ScriptSkirmishCensus::NeutralUnmanned => object.status.disabled.unmanned,
                ScriptSkirmishCensus::Garrisoned(_) => {
                    object.is_garrison_contain() && !object.contained_unit_ids().is_empty()
                }
                ScriptSkirmishCensus::Captured(_) => object.status.private_captured,
            })
            .count() as i32;
        ScriptOwnerQuery::Present(count)
    }

    pub(super) fn drive_named_query_fact(
        &self,
        name: &str,
        this_object: Option<u32>,
    ) -> ScriptOwnerQuery<(u32, generals_sim::scripting::world::HostScriptQueryObject)> {
        self.world
            .owned_named_script_object(name, this_object.map(ObjectId))
            .and_then(|id| {
                self.world.host_object(id).map(|object| {
                    (
                        self.world.timing.frame,
                        self.world.receiving_script_query_object(id, object),
                    )
                })
            })
            .map_or(ScriptOwnerQuery::Missing, ScriptOwnerQuery::Present)
    }

    pub(super) fn drive_named_selection(
        &self,
        literal_name: &str,
        _this_object: Option<u32>,
    ) -> ScriptOwnerQuery<generals_sim::scripting::world::ScriptSelectionStatus> {
        ScriptOwnerQuery::Present(generals_sim::scripting::world::ScriptSelectionStatus {
            multiplayer: self.world.isInMultiplayerGame(),
            changed_frame: self.world.selection.selection_changed_frame,
            selected: self.world.selection.selected_objects.iter().any(|id| {
                self.world.host_object(*id).is_some_and(|object| object.identity.name == literal_name)
            }),
        })
    }

    pub(super) fn drive_named_upgrade(
        &mut self,
        name: &str,
        upgrade: &str,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let Some(id) = self
            .world
            .owned_named_script_object(name, this_object.map(ObjectId))
        else {
            return Some(Ok(()));
        };
        // CPP ScriptActions5322: a missing template is an authoritative no-op.
        // Resolve only through this World's admitted UpgradeCenter; a peer or
        // standalone Core definition cannot authorize this action.
        let Some(definition) = self.world.upgrade_template(upgrade) else {
            return Some(Ok(()));
        };
        // The active action driver's interpreter remains retained throughout
        // this synchronous callback. Existing callback effects receive this
        // exact operation loan; no host queue/default effects or engine lookup.
        Some(self.world.apply_upgrade_to_object_with_interpreter_checked(
            id,
            definition.get_name().as_str(),
            self.interpreter,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_named_special_power_countdown(
        &mut self,
        request: generals_sim::scripting::special_power_actions::NamedSpecialPowerCountdown<'_>,
        this_object: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        if let Some(id) = self
            .world
            .owned_named_script_object(request.unit, this_object.map(ObjectId))
        {
            self.world
                .apply_script_special_power_countdown(id, request.power, request.change);
        }
        Some(Ok(()))
    }

    pub(super) fn drive_literal_template_exists(&self, name: &str) -> ScriptOwnerQuery<bool> {
        let templates = &self.world.definitions.templates;
        // Catalog keys normally match the authored name. Alias keys still
        // need the exact template-name comparison used by script conditions,
        // served from an instance-owned alias cache to avoid scanning all
        // 2,115 templates on every negative script probe.
        if templates
            .get(name)
            .is_some_and(|template| template.name == name)
        {
            return ScriptOwnerQuery::Present(true);
        }
        let len = templates.len();
        let mut cache = self.world.definitions.template_cache.template_alias_names_cache.borrow_mut();
        if let Some((cached_len, aliases)) = cache.as_ref()
            && *cached_len == len
        {
            return ScriptOwnerQuery::Present(aliases.contains(name));
        }
        let aliases = templates.iter()
            .filter(|(key, template)| *key != &template.name)
            .map(|(_, template)| template.name.clone())
            .collect::<std::collections::HashSet<_>>();
        let found = aliases.contains(name);
        *cache = Some((len, aliases));
        ScriptOwnerQuery::Present(found)
    }

    pub(super) fn drive_priority_templates_with_kind(
        &self,
        kind: game_engine::common::system::kind_of::KindOfMask,
    ) -> ScriptOwnerQuery<Vec<String>> {
        use crate::game_logic::host_radar_stealth_vision::kind_of_set_cpp_mask;

        ScriptOwnerQuery::Present(self.world.definitions.templates.values()
            .filter(|template| kind_of_set_cpp_mask(&template.kind_of) & kind.bits() != 0)
            .map(|template| template.name.clone())
            .collect())
    }

    pub(super) fn drive_unit_health_percent(&self, name: &str, this_object: Option<u32>) -> ScriptOwnerQuery<i32> {
        let Some(object) = self
            .world
            .owned_named_script_object(name, this_object.map(ObjectId))
            .and_then(|id| self.world.host_object(id))
        else {
            return ScriptOwnerQuery::Missing;
        };
        // Existing admitted body baseline; never rediscover a global template
        // or substitute current maximum for original InitialHealth.
        if object.active_body_ledger.initial_health <= 0.0 || !object.active_body_ledger.initial_health.is_finite() {
            return ScriptOwnerQuery::Missing;
        }
        ScriptOwnerQuery::Present(
            ((object.active_body_ledger.health.current * 100.0 + object.active_body_ledger.initial_health / 2.0) / object.active_body_ledger.initial_health)
                as i32,
        )
    }

    pub(super) fn drive_object_status(&self, id: u32) -> ScriptOwnerQuery<ScriptObjectStatus> {
        self.world
            .host_object(ObjectId(id))
            .map(Self::status)
            .map(ScriptOwnerQuery::Present)
            .unwrap_or(ScriptOwnerQuery::Missing)
    }

    pub(super) fn drive_script_last_damage_source(&self, member: u32) -> Option<ScriptDamageSource<'_>> {
        let object = self.world.host_object(ObjectId(member))?;
        let recorded = object.condition.damage.last_damage_source_template.as_str();
        let attacker = object
            .condition.damage.last_damage_source
            .and_then(|id| self.world.host_object(id));
        Some(ScriptDamageSource {
            recorded_template: (!recorded.is_empty()).then_some(recorded),
            live_attacker: attacker.map(|object| ScriptAttacker {
                template: &object.identity.template_name,
                controller: self.world.player_owner_for_host_object(object),
            }),
        })
    }

    pub(super) fn drive_script_object_status_bits(&self, member: u32) -> Option<u64> {
        self.world
            .host_object(ObjectId(member))
            .map(host_query_object_status_bits)
    }

    pub(super) fn drive_script_discovery_candidate(&self, member: u32) -> bool {
        self.world.host_object(ObjectId(member)).is_some_and(|object| {
            !object.status.disabled.held && !object.is_effectively_stealthed()
        })
    }

    pub(super) fn drive_script_object_shroud(
        &self,
        member: u32,
        viewer: u32,
    ) -> Option<generals_sim::object::ObjectShroudStatus> {
        use generals_sim::object::ObjectShroudStatus;

        let object = self.world.host_object(ObjectId(member))?;
        // Object.cpp:1778 bypasses the partition for these objects.
        if object.get_template().vision.always_visible || !self.is_in_script_partition(object) {
            return Some(ObjectShroudStatus::Clear);
        }
        let shroud = self.world.services.world_services.shroud().lock().ok()?;
        shroud.get_host_object_shroud_status(viewer, member).or_else(|| {
            (object.owner_player_id == Some(viewer)).then_some(ObjectShroudStatus::Clear)
        })
    }

    pub(super) fn drive_set_named_train_held(
        &mut self,
        name: &str,
        held: bool,
        this_object: Option<u32>,
    ) -> Option<()> {
        if let Some(id) = self.world.owned_named_script_object(name, this_object.map(ObjectId)) {
            self.world.set_railroad_held(id, held);
        }
        Some(())
    }

    pub(super) fn drive_set_named_cave_index(
        &mut self,
        name: &str,
        index: i32,
        this_object: Option<u32>,
    ) -> Option<()> {
        if let Some(id) = self.world.owned_named_script_object(name, this_object.map(ObjectId)) {
            self.world.try_set_cave_index(id, index);
        }
        Some(())
    }
}
