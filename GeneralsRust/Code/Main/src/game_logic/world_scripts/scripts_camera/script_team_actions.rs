//! Host script team, containment, trigger, and attack behavior.
#![allow(unused_imports, non_snake_case)]
use super::*;
use generals_game_domain::command_options::SpecialPowerCommandOption;

impl GameLogic {
    /// C++ `Object::getSpecialPowerModule(TheSpecialPowerStore->find…)`.
    pub(super) fn host_script_special_power_type_for(
        &self,
        id: ObjectId,
        power_name: &str,
    ) -> Option<crate::command_system::SpecialPowerType> {
        let obj = self.host_object(id)?;
        for module in &obj.thing().template.special_power_modules {
            if module
                .special_power_template
                .eq_ignore_ascii_case(power_name)
            {
                if let Some(power) = module.command_power.clone() {
                    return Some(power);
                }
                return crate::command_system::special_power_type_from_template_name(power_name);
            }
        }
        let power = crate::command_system::special_power_type_from_template_name(power_name)?;
        if obj
            .thing()
            .template
            .special_power_module_for_command(&power)
            .is_some()
            || obj.special_power_cooldowns.contains_key(&power)
        {
            Some(power)
        } else {
            None
        }
    }

    pub(super) fn fire_receiving_named_special_power(
        &mut self,
        id: ObjectId,
        power_name: &str,
        target: crate::command_system::PowerTarget,
        waypoint_id: Option<u32>,
        interpreter: crate::game_logic::ScriptExecution<'_>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(power) = self.host_script_special_power_type_for(id, power_name) else {
            return;
        };
        let player_id = {
            let Some(obj) = self.host_object(id) else {
                return;
            };
            if !obj.is_alive() || obj.status.destroyed || obj.status.sold || obj.is_disabled() {
                return;
            }
            if obj.is_special_power_countdown_paused(&power) {
                return;
            }
            obj.owner_player_id.unwrap_or(0)
        };
        // C++ script fire does not consult isReady; only paused/disabled.
        if !self.is_special_power_ready_for(id, &power) {
            let _ = self.script_set_special_power_countdown(id, &power, 0);
            let owner_and_template = self.host_object(id).and_then(|obj| {
                self.player_owner_for_host_object(obj).map(|pid| (
                    pid,
                    obj.thing().template.special_power_module_for_command(&power)
                        .map(|module| module.special_power_template.to_ascii_lowercase()),
                ))
            });
            if let Some((pid, template)) = owner_and_template {
                if let Some(player) = self.get_player_mut(pid) {
                    if let Some(template) = template {
                        player.authored_special_power_timers.insert(template, 0.0);
                    } else {
                        player.express_shared_special_power_ready_now(&power);
                    }
                }
            }
        }
        // C++ doSpecialPower* COMMAND_FIRED_BY_SCRIPT — location-only stays swath.
        self.special_power_strikes
            .note_script_fired_special_power(id);
        if let Some(wid) = waypoint_id {
            if crate::game_logic::special_power_strikes::HostSuperweaponKind::from_command_power(
                &power,
            ) == Some(
                crate::game_logic::special_power_strikes::HostSuperweaponKind::ParticleCannon,
            ) {
                self.special_power_strikes
                    .note_scripted_waypoint_special_power(id, wid);
            }
        }
        let command = crate::command_system::GameCommand {
            command_type: crate::command_system::CommandType::DoSpecialPower {
                power_type: power,
                target,
            },
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: vec![id],
            modifier_keys: crate::command_system::ModifierKeys::default(),
        };
        let _ = crate::command_executor::CommandExecutor::new_with_target_policy_and_effects(
            self,
            player_id,
            interpreter,
            effects.reborrow(),
        ).execute_command(command);
    }

    pub(super) fn host_script_unit_can_guard(&self, id: ObjectId) -> bool {
        // C++ doTeamGuard / leftover group_guard: AIUpdateInterface only.
        self.host_unit_can_guard(id)
    }

    /// ScriptActions.cpp:6234 walks the exact Team without forming an AIGroup.
    pub(super) fn apply_owned_team_guard_tunnel(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((_, members)) = self.resolve_owned_script_team(team, calling, condition)? else {
            return Ok(());
        };
        for id in members.into_iter().map(ObjectId) {
            if self.host_script_unit_can_guard(id)
                && let Some(tunnel) = self.host_script_nearest_tunnel(id)
            {
                self.unit_command_script_guard_object(id, tunnel);
            }
        }
        Ok(())
    }

    /// ScriptActions.cpp:6219 hands the actual Team to its controller's AI.
    pub(super) fn apply_owned_team_guard_supply_center(
        &mut self,
        team: &str,
        supplies: i32,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((team, members)) = self.resolve_owned_script_team(team, calling, condition)?
        else {
            return Ok(());
        };
        let player_id = {
            let factory = self
                .team_factory
                .lock()
                .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?;
            let Some(team) = factory.instances().find_by_id(team) else {
                return Ok(());
            };
            team.read()
                .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
                .get_controlling_player_id()
        };
        if let Some(player_id) = player_id {
            let mut ai = std::mem::take(&mut self.ai_manager);
            ai.guard_supply_center_for_team(self, player_id, &members, supplies);
            self.ai_manager = ai;
        }
        Ok(())
    }

    /// C++ AITNGuardMachine nearest entrance for `aiGuardTunnelNetwork`.
    pub(super) fn host_script_nearest_tunnel(&self, from: ObjectId) -> Option<ObjectId> {
        let obj = self.objects.get(&from)?;
        let origin = obj.get_position();
        let key = obj.tunnel_system_key();
        self.objects
            .registered()
            .filter(|(_, o)| {
                o.is_alive()
                    && !o.status.sold
                    && o.tunnel_system_key() == key
                    && (o.is_tunnel_network_style_container())
            })
            .min_by(|a, b| {
                origin
                    .distance(a.1.get_position())
                    .partial_cmp(&origin.distance(b.1.get_position()))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(id, _)| *id)
    }

    /// C++ ScriptActions.cpp:5335 resolves the calling Team and its controller.
    pub(super) fn apply_owned_skirmish_attack_nearest_group(
        &mut self,
        team: &str,
        comparison: Option<generals_sim::scripting::program::ComparisonType>,
        value: i32,
        calling: Option<u32>,
        condition: Option<u32>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use generals_sim::scripting::program::ComparisonType;

        let Some((team_id, members)) = self.resolve_owned_script_team(team, calling, condition)?
        else {
            return Ok(());
        };
        let Some(controller) = self.owned_script_team_controller(team_id)? else {
            return Ok(());
        };
        let Some(center) = self.owned_command_group_center(&members) else {
            return Ok(());
        };
        let origin = glam::Vec3::new(center.x, 0.0, center.z);
        let mut destination = origin;
        if matches!(
            comparison,
            Some(ComparisonType::GreaterEqual | ComparisonType::Greater)
        ) {
            if let Some(position) =
                self.host_script_nearest_enemy_group_with_value(controller, origin, value)
            {
                destination = position;
            }
        }
        for member in members {
            let _ = self.unit_command_attack_move_to_with_effects(
                ObjectId(member),
                destination,
                effects,
            );
        }
        Ok(())
    }

    /// C++ ScriptActions.cpp:5364 issues the selected button to the receiving Team.
    pub(super) fn apply_owned_skirmish_button_on_most_valuable(
        &mut self,
        team: &str,
        ability: &str,
        range: f32,
        calling: Option<u32>,
        condition: Option<u32>,
        interpreter: crate::game_logic::ScriptExecution<'_>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::command_executor::CommandExecutor;

        let Some((team_id, members)) = self.resolve_owned_script_team(team, calling, condition)?
        else {
            return Ok(());
        };
        let Some(controller) = self.owned_script_team_controller(team_id)? else {
            return Ok(());
        };
        if !self.leftover_skirmish_command_button_exists(ability) {
            return Ok(());
        }
        let Some(center) = self.owned_command_group_center(&members) else {
            return Ok(());
        };
        let members: Vec<_> = members.into_iter().map(ObjectId).collect();
        let range2 = range.max(0.0) * range.max(0.0);
        let team_set: std::collections::HashSet<_> = members.iter().copied().collect();
        let options = self.leftover_skirmish_command_button_options(ability);
        let requires_object_target = options.intersects(
            SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_NEUTRAL_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_PRISONER,
        );

        let mut best: Option<(i32, crate::game_logic::ObjectId)> = None;
        for obj in self.objects.registered_values() {
            if !obj.is_alive() || obj.status.destroyed || obj.status.effectively_dead {
                continue;
            }
            if obj.status.under_construction {
                continue;
            }
            if team_set.contains(&obj.id) {
                continue;
            }
            let p = obj.get_position();
            let dx = p.x - center.x;
            let dz = p.z - center.z;
            if dx * dx + dz * dz > range2 {
                continue;
            }
            let rel = self.host_script_relationship(controller, obj);
            let relationship_ok = if requires_object_target {
                (options.contains(SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT)
                    && rel == game_engine::common::game_common::Relationship::Enemies)
                    || (options.contains(SpecialPowerCommandOption::NEED_TARGET_NEUTRAL_OBJECT)
                        && rel == game_engine::common::game_common::Relationship::Neutral)
                    || (options.contains(SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT)
                        && rel == game_engine::common::game_common::Relationship::Allies)
                    || (!options.intersects(
                        SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT
                            | SpecialPowerCommandOption::NEED_TARGET_NEUTRAL_OBJECT
                            | SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT,
                    ) && rel == game_engine::common::game_common::Relationship::Enemies)
            } else {
                rel == game_engine::common::game_common::Relationship::Enemies
            };
            if !relationship_ok {
                continue;
            }
            let cost = obj.thing().template.build_cost.supplies as i32;
            if best.map(|(c, _)| cost > c).unwrap_or(true) {
                best = Some((cost, obj.id));
            }
        }
        let Some((_, tid)) = best else {
            return Ok(());
        };
        let _ = CommandExecutor::new_with_target_policy_and_effects(
            self,
            controller,
            interpreter,
            effects.reborrow(),
        )
        .execute_do_command_button(&members, ability, None, Some(tid));
        Ok(())
    }

    /// C++ `TheControlBar->findCommandButton` reads receiving button definitions.
    /// Admitted action definitions belong to this receiving GameLogic. Only
    /// fixtures without an admitted catalog read this world's own bridge and INI catalog.
    pub(super) fn leftover_skirmish_command_button_exists(&self, ability: &str) -> bool {
        use crate::command_system::command_type_from_button_name;
        if ability.trim().is_empty() {
            return false;
        }
        if let Some(actions) = self
            .receiving_module_content
            .as_ref()
            .map(|content| content.action_definitions())
        {
            return actions
                .buttons
                .find_command_button_resolved(ability)
                .is_some();
        }
        if let Some(bar) = self.control_bar_bridge() {
            if bar.find_command_button_by_name(ability).is_some() {
                return true;
            }
        }
        if let Some(bar) = self.world_ini_control_bar() {
            if bar.find_command_button_resolved(ability).is_some() {
                return true;
            }
            if !bar.get_button_names().is_empty() {
                return false;
            }
        }
        command_type_from_button_name(ability).is_some()
    }

    pub(super) fn leftover_skirmish_command_button_options(
        &self,
        ability: &str,
    ) -> SpecialPowerCommandOption {
        if let Some(actions) = self
            .receiving_module_content
            .as_ref()
            .map(|content| content.action_definitions())
        {
            return actions
                .buttons
                .find_command_button_resolved(ability)
                .map(|button| SpecialPowerCommandOption::from_bits_truncate(button.options_bits))
                .unwrap_or_else(|| SpecialPowerCommandOption::from_bits_truncate(0));
        }
        if let Some(bar) = self.control_bar_bridge() {
            if let Some(btn) = bar.find_command_button_by_name(ability) {
                return SpecialPowerCommandOption::from_bits_truncate(btn.get_options_bits());
            }
        }
        if let Some(bar) = self.world_ini_control_bar() {
            if let Some(btn) = bar.find_command_button_resolved(ability) {
                return SpecialPowerCommandOption::from_bits_truncate(btn.options_bits);
            }
        }
        SpecialPowerCommandOption::from_bits_truncate(0)
    }

    pub(super) fn host_script_relationship(
        &self,
        viewer: u32,
        candidate: &crate::game_logic::Object,
    ) -> game_engine::common::game_common::Relationship {
        use crate::game_logic::Team;
        use game_engine::common::game_common::Relationship;
        let Some(oid) = candidate.owner_player_id else {
            let vt = self
                .players
                .get(&viewer)
                .map(|p| p.team)
                .unwrap_or(Team::Neutral);
            if candidate.team == Team::Neutral || vt == Team::Neutral {
                return Relationship::Neutral;
            }
            if candidate.team == vt {
                return Relationship::Allies;
            }
            return Relationship::Enemies;
        };
        self.players
            .get(&viewer)
            .and_then(|p| p.map_relationship(oid))
            .unwrap_or_else(|| {
                let vt = self
                    .players
                    .get(&viewer)
                    .map(|p| p.team)
                    .unwrap_or(candidate.team);
                let ot = self
                    .players
                    .get(&oid)
                    .map(|p| p.team)
                    .unwrap_or(candidate.team);
                if vt == ot {
                    Relationship::Allies
                } else if vt == Team::Neutral || ot == Team::Neutral {
                    Relationship::Neutral
                } else {
                    Relationship::Enemies
                }
            })
    }

    /// C++ `getPlayersWithRelationship(ALLOW_ENEMIES)` — player map, not faction Team.
    pub(super) fn host_script_enemy_player_mask(&self, attacker_pid: u32) -> u32 {
        use crate::game_logic::Team;
        use game_engine::common::game_common::Relationship;
        let mut mask = 0u32;
        for &oid in self.players.keys() {
            if oid == attacker_pid {
                continue;
            }
            let rel = self
                .players
                .get(&attacker_pid)
                .and_then(|p| p.map_relationship(oid))
                .unwrap_or_else(|| {
                    let vt = self
                        .players
                        .get(&attacker_pid)
                        .map(|p| p.team)
                        .unwrap_or(Team::Neutral);
                    let ot = self
                        .players
                        .get(&oid)
                        .map(|p| p.team)
                        .unwrap_or(Team::Neutral);
                    if vt == Team::Neutral || ot == Team::Neutral {
                        Relationship::Neutral
                    } else {
                        Relationship::Enemies
                    }
                });
            if rel == Relationship::Enemies {
                mask |= 1u32 << oid.min(15);
            }
        }
        if mask == 0 {
            for obj in self.objects.registered_values() {
                if !obj.is_alive() {
                    continue;
                }
                let Some(pid) = obj.owner_player_id else {
                    continue;
                };
                if pid == attacker_pid {
                    continue;
                }
                let rel = self
                    .players
                    .get(&attacker_pid)
                    .and_then(|p| p.map_relationship(pid))
                    .unwrap_or(Relationship::Enemies);
                if rel == Relationship::Enemies {
                    mask |= 1u32 << pid.min(15);
                }
            }
        }
        mask
    }

    /// C++ `PartitionManager::getNearestGroupWithValue` / leftover cell cash strict `>`.
    /// ALLOW_ENEMIES player mask (relationship, not faction Team). Per-cell aggregate
    /// cash, BFS from the group center, dest is the cell corner.
    #[cfg(test)]
    pub(crate) fn fixture_nearest_enemy_scalar_group(
        &self,
        attacker: u32,
        source: glam::Vec3,
        required: i32,
    ) -> Option<glam::Vec3> {
        self.host_script_nearest_enemy_group_with_value(attacker, source, required)
    }

    pub(super) fn host_script_nearest_enemy_group_with_value(
        &self,
        attacker_pid: u32,
        origin: glam::Vec3,
        value: i32,
    ) -> Option<glam::Vec3> {
        let enemy_mask = self.host_script_enemy_player_mask(attacker_pid);
        let source = glam::Vec3::new(origin.x, origin.z, 0.0);
        let location = self
            .world_services
            .shroud()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .nearest_host_scalar_group(
                &source,
                enemy_mask,
                value,
                gamelogic::object::collide::partition_manager::ValueOrThreat::CashValue,
            )?;
        Some(glam::Vec3::new(location.x, 0.0, location.y))
    }

    pub(super) fn host_script_coord_to_world(x: f32, y: f32, z: f32) -> glam::Vec3 {
        // Generals Coord3D: (x,y) map plane, z = height.
        glam::Vec3::new(x, z, y)
    }

    pub(super) fn host_script_create_team(&self, team_name: &str) -> crate::game_logic::Team {
        if let Ok(factory) = self.team_factory.lock() {
            if let Some(proto) = factory.find_team_prototype(team_name) {
                let owner = proto.get_owner_name().to_string();
                if !owner.is_empty() {
                    if let Some(pid) = self.host_player_id_for_script_token(&owner) {
                        if let Some(player) = self.players.get(&pid) {
                            return player.team;
                        }
                    }
                }
            }
        }
        Self::resolve_host_team_name(team_name).unwrap_or(crate::game_logic::Team::Neutral)
    }

    /// ScriptActions.cpp:952 resolves or creates the receiving Team before newObject.
    pub(super) fn apply_owned_script_create_object_with_effects(
        &mut self,
        request: generals_sim::scripting::world::ScriptObjectCreation<'_>,
        calling: Option<u32>,
        condition: Option<u32>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut created_identity = None;
        let resolved = self.resolve_owned_script_team(request.team, calling, condition)?;
        let team_id = if let Some((id, _)) = resolved {
            id
        } else {
            if request.team == generals_sim::scripting::program::THIS_TEAM {
                return Ok(());
            }
            self.require_owned_team_creation_interpreter(request.team, true, interpreter)?;
            let creation = self
                .team_factory
                .lock()
                .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
                .create_inactive_team_with_owned_effects(request.team);
            let Some((team, effects)) = creation else {
                return Ok(());
            };
            let id = {
                let team = team
                    .read()
                    .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?;
                team.get_id()
            };
            created_identity = Some(team.clone());
            self.run_owned_team_creation_actions(&team, effects, interpreter, ui)?;
            if let Some(current) = self
                .team_factory
                .lock()
                .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
                .instances()
                .find_by_id(id)
            {
                if !std::sync::Arc::ptr_eq(&current, &team) {
                    return Ok(());
                }
                current
                    .write()
                    .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
                    .set_active();
            }
            id
        };
        // Re-resolve after callbacks: deleted/replaced teams cannot admit objects.
        let identity = self
            .team_factory
            .lock()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
            .instances()
            .find_by_id(team_id)
            .filter(|current| {
                created_identity
                    .as_ref()
                    .is_none_or(|created| std::sync::Arc::ptr_eq(current, created))
            })
            .and_then(|team| {
                team.read().ok().map(|team| {
                    (
                        team.get_name().as_str().to_owned(),
                        team.get_controlling_player_id(),
                    )
                })
            });
        let Some((name, Some(controller))) = identity else {
            return Ok(());
        };
        let position = Self::host_script_coord_to_world(request.x, request.y, request.z);
        if let Some(id) = self.create_object_on_exact_script_team_with_effects_checked(
            request.template,
            controller,
            &name,
            team_id,
            position,
            false,
            interpreter,
            ui,
        )? {
            if let Some(object) = self.objects.get_mut(&id) {
                object.set_orientation_with_partition_owner(
                    request.angle,
                    &mut self.partition_manager,
                );
            }
        }
        Ok(())
    }

    pub(super) fn apply_owned_script_spawn_with_effects(
        &mut self,
        name: Option<&str>,
        request: generals_sim::scripting::world::ScriptObjectCreation<'_>,
        calling: Option<u32>,
        condition: Option<u32>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        let name = name.filter(|name| !name.is_empty());
        let old_named_object = name.and_then(|name| self.host_object_id_by_script_name(name));
        if old_named_object
            .and_then(|id| self.objects.get(&id))
            .is_some_and(|object| !object.status.effectively_dead)
        {
            return None;
        }
        let team_name = request.team;
        let mut pos = Self::host_script_coord_to_world(request.x, request.y, request.z);
        if request.z == 0.0 {
            if let Some(h) = self.terrain_height_at(glam::Vec3::new(pos.x, 0.0, pos.z)) {
                pos.y = h;
            }
        }
        self.require_owned_team_creation_interpreter(team_name, false, interpreter)
            .ok()?;
        // The calling and condition Teams come from the driving script invocation.
        let resolved = self
            .resolve_owned_script_team(team_name, calling, condition)
            .ok()?;
        if resolved.is_none() && team_name == generals_sim::scripting::program::THIS_TEAM {
            return None;
        }
        let selected = {
            let mut factory = self.team_factory.lock().ok()?;
            if let Some((id, _)) = resolved {
                factory.instances().find_by_id(id).map(|team| (team, Vec::new()))
            } else {
                factory
                    .find_team_with_owned_effects(team_name)
                    .or_else(|| factory.create_inactive_team_with_owned_effects(team_name))
            }
        };
        let id = if let Some((selected, effects)) = selected {
            let identity = selected.read().ok()?.get_id();
            if let Err(error) =
                self.run_owned_team_creation_actions(&selected, effects, interpreter, ui)
            {
                log::error!("script object creation callback failed: {error}");
                return None;
            }
            let current = self.team_factory.lock().ok()?.instances().find_by_id(identity)?;
            if !std::sync::Arc::ptr_eq(&current, &selected) {
                return None;
            }
            let (controller, selected_name) = {
                let current = current.read().ok()?;
                (
                    current.get_controlling_player_id()?,
                    current.get_name().as_str().to_owned(),
                )
            };
            self.create_object_on_exact_script_team_with_effects(
                request.template,
                controller,
                &selected_name,
                identity,
                pos,
                true,
                interpreter,
                ui,
            )?
        } else {
            // Source cannot construct an object when no receiving Team exists.
            return None;
        };
        if let Some(obj) = self.objects.get_mut(&id) {
            obj.set_orientation_with_partition_owner(request.angle, &mut self.partition_manager);
            // The semantic factory admitted the actual resident Team; a dead
            // controller may have redirected it to neutral. Never overwrite
            // that canonical name from the original requested script string.
            if let Some(unit_name) = name {
                obj.name = unit_name.to_string();
            }
        }
        if let Some(unit_name) = name {
            if old_named_object.is_some() || self.named_script_cache.did_exist(unit_name) {
                self.transfer_receiving_script_name(unit_name, id);
            } else {
                self.add_receiving_named_script_object(id);
            }
        }
        Some(id)
    }

    pub(super) fn host_script_create_reinforcement_team_with_effects(
        &mut self,
        team_name: &str,
        waypoint_name: &str,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(dest) = self.host_script_waypoint_position(waypoint_name) else {
            return;
        };
        let mut origin = dest;
        let (start, transport, units, team_starts_full, transports_exit) = {
            let Ok(factory) = self.team_factory.lock() else {
                return;
            };
            let Some(proto) = factory.find_team_prototype(team_name) else {
                return;
            };
            (
                proto.get_start_reinforce_waypoint().to_string(),
                proto.get_transport_unit_type().to_string(),
                proto
                    .units_info()
                    .iter()
                    .filter(|unit| unit.max_units >= 1 && !unit.unit_thing_name.is_empty())
                    .map(|unit| (unit.unit_thing_name.to_string(), unit.max_units))
                    .collect::<Vec<_>>(),
                proto.get_team_starts_full(),
                proto.get_transports_exit(),
            )
        };
        let mut need_to_move_to_destination = false;
        if !start.is_empty() {
            if let Some(start_pos) = self.host_script_waypoint_position(&start) {
                need_to_move_to_destination = start_pos.x != dest.x || start_pos.z != dest.z;
                origin = start_pos;
            }
        }
        if let Err(error) =
            self.require_owned_team_creation_interpreter(team_name, true, interpreter)
        {
            log::error!("reinforcement Team creation failed: {error}");
            return;
        }
        // C++510 creates one inactive instance before any transport/member.
        let created = self
            .team_factory
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .create_inactive_team_with_owned_effects(team_name);
        let Some((team, effects)) = created else {
            return;
        };
        let identity = team
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .get_id();
        if let Err(error) = self.run_owned_team_creation_actions(&team, effects, interpreter, ui) {
            log::error!("reinforcement creation callback failed: {error}");
            return;
        }
        let current = self
            .team_factory
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .instances()
            .find_by_id(identity);
        if current.is_none_or(|current| !std::sync::Arc::ptr_eq(&current, &team)) {
            return;
        }
        let Some(controller) = team
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .get_controlling_player_id()
        else {
            return;
        };

        // C++ creates the reinforcement transport first because its
        // DeliverPayload module decides whether every payload is wrapped.
        let mut primary_transport = None;
        let mut transport_template = None;
        let mut has_deliver_payload = false;
        let mut deliver_payload_data = None;
        let mut put_in_container = None;
        if !transport.is_empty() {
            if let Some(id) = self.create_object_on_exact_script_team_with_effects(
                &transport,
                controller,
                team_name,
                identity,
                origin,
                false,
                interpreter,
                ui,
            ) {
                // Exact-team construction deliberately skips admission for an
                // inactive reinforcement.  Add the member now without
                // activating the team, matching ThingFactory::newObject's
                // constructor-time roster insertion.
                self.admit_team_for_host_object_with_effects(id, interpreter, false, ui);
                primary_transport = Some(id);
                if let Some(object) = self.objects.get_mut(&id) {
                    object.set_orientation_with_partition_owner(0.0, &mut self.partition_manager);
                }
                if let Some(object) = self.objects.get(&id) {
                    transport_template = Some(object.get_template().clone());
                    if object.authors_behavior_module("DeliverPayloadAIUpdate") {
                        has_deliver_payload = true;
                        deliver_payload_data = object
                            .get_template()
                            .authored_module_data::<game_engine::common::thing::deliver_payload_ai_data::DeliverPayloadAIUpdateModuleData>(
                                "DeliverPayloadAIUpdate",
                            )
                            .map(|data| (*data).clone());
                        put_in_container = deliver_payload_data
                            .as_ref()
                            .map(|data| data.put_in_container_name.to_string())
                            .filter(|name| !name.is_empty());
                    }
                }
            }
        }

        // C++ unit rows: X advances by 2.25 times the object's geometry
        // radius, Z samples terrain at the final X/Y, and each completed row
        // advances source-Y by two radii.  Host vectors are X/height/Z.
        let mut row_origin = origin;
        for (thing, count) in units {
            let mut pos = row_origin;
            let mut row_radius = 0.0f32;
            let mut spawned_any = false;
            for index in 0..count {
                let Some(id) = self.create_object_on_exact_script_team_with_effects(
                    &thing,
                    controller,
                    team_name,
                    identity,
                    row_origin,
                    false,
                    interpreter,
                    ui,
                ) else {
                    continue;
                };
                self.admit_team_for_host_object_with_effects(id, interpreter, false, ui);
                let Some(radius) = self
                    .objects
                    .get(&id)
                    .map(|object| object.geometry_info().major_radius)
                else {
                    continue;
                };
                pos = row_origin;
                pos.x = row_origin.x + 2.25 * index as f32 * radius;
                pos.y = self.raw_terrain_ground_height_at(pos);
                let frame = self.frame;
                if let Some(object) = self.objects.get_mut(&id) {
                    object.set_position_with_partition_owner(
                        pos,
                        frame,
                        ui,
                        &mut self.partition_manager,
                    );
                    object.set_orientation_with_partition_owner(0.0, &mut self.partition_manager);
                }
                row_radius = radius;
                spawned_any = true;
            }
            if spawned_any {
                row_origin.z = pos.z + 2.0 * row_radius;
            }
        }

        // TeamStartsFull first partitions loadable units into transports that
        // already belong to the team.  The scripted reinforcement transport is
        // explicitly excluded from this partition pass.
        if team_starts_full {
            use game_engine::common::partition_solver::{
                BinPartitionSolver, EntriesVec, SolutionType, SpacesVec,
            };

            let member_ids = team
                .read()
                .unwrap_or_else(|error| error.into_inner())
                .get_members()
                .to_vec();
            let mut unit_entries = EntriesVec::new();
            let mut transport_spaces = SpacesVec::new();
            for member in member_ids {
                if primary_transport.is_some_and(|transport| transport.0 == member) {
                    continue;
                }
                let Some(object) = self.host_object(ObjectId(member)) else {
                    continue;
                };
                if object.is_kind_of(crate::game_logic::KindOf::Transport) {
                    let capacity = object.transport_capacity();
                    if object.can_contain() && capacity > 0 {
                        transport_spaces.push((member, capacity.min(u32::MAX as usize) as u32));
                    }
                } else {
                    let slots = object.transport_slot_count();
                    unit_entries.push((
                        member,
                        if slots == 0 {
                            0x7fffff
                        } else {
                            slots.min(u32::MAX as usize) as u32
                        },
                    ));
                }
            }
            let mut partition =
                BinPartitionSolver::new(unit_entries, transport_spaces, SolutionType::PreferFastSolution);
            partition.solve();
            for (unit, trans) in partition.get_solution() {
                self.reinforcement_add_to_contain_with_effects(
                    ObjectId(*trans),
                    ObjectId(*unit),
                    ui,
                );
            }
        }

        // Load everything left over into the scripted transport.  Capacity is
        // tested before insertion; a full transport causes another transport
        // to be created beside the destination before this payload is wrapped
        // and loaded.
        if let Some(mut current_transport) = primary_transport {
            let mut transport_count = 1i32;
            let member_ids = team
                .read()
                .unwrap_or_else(|error| error.into_inner())
                .get_members()
                .to_vec();
            for member in member_ids {
                let id = ObjectId(member);
                let Some(object) = self.host_object(id) else {
                    continue;
                };
                if transport_template.as_ref().is_some_and(|template| {
                    object.get_template().is_equivalent_to(template)
                }) || object.contained_by.is_some()
                {
                    continue;
                }
                if !self.reinforcement_valid_container_for(current_transport, id, false) {
                    continue;
                }
                let Some(radius) = self
                    .host_object(current_transport)
                    .map(|transport| transport.geometry_info().major_radius)
                else {
                    continue;
                };
                let mut pos = dest;
                pos.x += transport_count as f32 * radius;
                pos.y = self.raw_terrain_ground_height_at(pos);
                if !self.reinforcement_valid_container_for(current_transport, id, true) {
                    if let Some(new_transport) = self.create_object_on_exact_script_team_with_effects(
                        &transport,
                        controller,
                        team_name,
                        identity,
                        pos,
                        false,
                        interpreter,
                        ui,
                    ) {
                        self.admit_team_for_host_object_with_effects(
                            new_transport,
                            interpreter,
                            false,
                            ui,
                        );
                        current_transport = new_transport;
                        transport_count += 1;
                        if let Some(object) = self.objects.get_mut(&new_transport) {
                            object.set_orientation_with_partition_owner(
                                0.0,
                                &mut self.partition_manager,
                            );
                        }
                    }
                }

                let mut payload = id;
                if let Some(container_template) = put_in_container.as_deref() {
                    if let Some(container) = self.create_object_on_exact_script_team_with_effects(
                        container_template,
                        controller,
                        team_name,
                        identity,
                        pos,
                        false,
                        interpreter,
                        ui,
                    ) {
                        self.admit_team_for_host_object_with_effects(
                            container,
                            interpreter,
                            false,
                            ui,
                        );
                        if self.parachute_can_contain(container, id) {
                            match self.attach_parachute_rider_owned(container, id, ui) {
                                Ok(true) => payload = container,
                                Ok(false) => {}
                                Err(error) => {
                                    log::error!("reinforcement PutInContainer failed: {error}");
                                }
                            }
                        }
                    }
                }
                self.reinforcement_add_to_contain_with_effects(current_transport, payload, ui);
            }
        }

        // Validate that creation callbacks did not replace or destroy the
        // receiving team before issuing orders.  C++ activates a transported
        // reinforcement team only when its transport evacuates; a team with
        // no transport is activated here, immediately before the group move.
        let team_is_current = self
            .team_factory
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .instances()
            .find_by_id(identity)
            .is_some_and(|current| std::sync::Arc::ptr_eq(&current, &team));
        if !team_is_current {
            return;
        }

        let member_ids = team
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .get_members()
            .to_vec();
        if primary_transport.is_some() {
            for member in member_ids {
                let id = ObjectId(member);
                let Some((is_transport, is_held, has_ai)) = self.host_object(id).map(|object| {
                    (
                        transport_template.as_ref().is_some_and(|template| {
                            object.get_template().is_equivalent_to(template)
                        }),
                        object.status.disabled_held,
                        object.has_ai_update_interface(),
                    )
                }) else {
                    continue;
                };
                if is_transport {
                    if !has_ai {
                        continue;
                    }
                    if has_deliver_payload {
                        self.start_reinforcement_deliver_payload_with_effects(
                            id,
                            dest,
                            deliver_payload_data.as_ref(),
                            ui,
                        );
                    } else {
                        let _ = self.apply_unit_locomotor_set(id, "normal");
                        let mut executor = crate::command_executor::CommandExecutor::new_with_effects(
                            self,
                            0,
                            ui.reborrow(),
                        );
                        let _ = executor.execute_move_to_and_evacuate_with_source(
                            &[id],
                            dest,
                            transports_exit,
                            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT,
                        );
                    }
                } else if !is_held && has_ai {
                    let _ = self.apply_unit_locomotor_set(id, "normal");
                    let _ = self.unit_command_script_move_to(id, dest);
                }
            }
        } else {
            team.write()
                .unwrap_or_else(|error| error.into_inner())
                .set_active();
            if need_to_move_to_destination {
                let group = self.create_team_ai_group(&member_ids);
                let ordered_members = self.ai_group_members(group);
                let mut executor = crate::command_executor::CommandExecutor::new_with_effects(
                    self,
                    0,
                    ui.reborrow(),
                );
                let _ = executor.execute_script_team_move(&ordered_members, dest);
            }
        }
    }

    /// TransportContain::isValidContainerFor as used by reinforcements.  This
    /// is a direct container query, not a player Enter action: no distance,
    /// shroud, or command-source gate applies.
    fn reinforcement_valid_container_for(
        &self,
        container_id: ObjectId,
        rider_id: ObjectId,
        check_capacity: bool,
    ) -> bool {
        if container_id == rider_id {
            return false;
        }
        let (Some(container), Some(rider)) = (
            self.host_object(container_id),
            self.host_object(rider_id),
        ) else {
            return false;
        };
        let validation_rider_id = if rider.thing().template.contain_module.kind
            == crate::game_logic::ContainModuleKind::Parachute
        {
            rider.contained_unit_ids().first().copied().unwrap_or(rider_id)
        } else {
            rider_id
        };
        let Some(validation_rider) = self.host_object(validation_rider_id) else {
            return false;
        };
        if !container.can_contain()
            || !container
                .thing()
                .template
                .contain_module
                .leftover_kind_masks_admit(validation_rider.kind_of_cpp_mask())
        {
            return false;
        }
        let relationship = self.normal_enter_relationship(validation_rider, container);
        if !container.allows_normal_enter_for_relationship(relationship) {
            return false;
        }
        if container.normal_enter_requires_exact_controller()
            && !self.normal_enter_controller_matches(validation_rider, container)
        {
            return false;
        }
        let Some(slots) = self.effective_transport_slot_count(validation_rider_id) else {
            return false;
        };
        if slots == 0 {
            return false;
        }
        if !check_capacity {
            return true;
        }
        let capacity = container.transport_capacity();
        if capacity == 0 {
            return false;
        }
        let mut used = 0usize;
        for occupant in container.contained_unit_ids() {
            let Some(occupant_slots) = self.effective_transport_slot_count(*occupant) else {
                return false;
            };
            used = used.saturating_add(occupant_slots);
        }
        used.saturating_add(slots) <= capacity
    }

    /// OpenContain::addToContain for reinforcement creation: list insertion,
    /// world removal, TransportContain onContaining, owner stamp, and load
    /// sound, without fabricating an Enter path.
    fn reinforcement_add_to_contain_with_effects(
        &mut self,
        container_id: ObjectId,
        rider_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let (Some(container), Some(rider)) = (
            self.host_object(container_id),
            self.host_object(rider_id),
        ) else {
            return false;
        };
        if rider.contained_by.is_some() {
            return false;
        }
        let enclosing = container.is_enclosing_container_for(rider);
        let container_pos = container.get_position();
        if !self
            .objects
            .get_mut(&container_id)
            .is_some_and(|container| container.add_occupant(rider_id))
        {
            return false;
        }
        self.set_owned_containment_with_track_effects(
            rider_id,
            container_id,
            enclosing,
            effects,
        );
        let frame = self.frame;
        let _ = self.set_owned_object_position_with_effects(
            rider_id,
            container_pos,
            frame,
            effects,
        );
        if !self.apply_owned_transport_contain_on_enter(container_id, rider_id, effects) {
            return false;
        }
        self.stamp_player_who_entered(container_id, rider_id);
        self.play_container_enter_sound(container_id, effects);
        true
    }

    /// Begin DeliverPayloadAIUpdate's scripted-reinforcement delivery order.
    /// The persistent carrier state is the same authored delivery approach /
    /// door-delay / staggered-release / departure machine used by retail
    /// DeliverPayload carriers; reinforcement releases existing passengers
    /// rather than spawning a visible artillery shell.
    fn start_reinforcement_deliver_payload_with_effects(
        &mut self,
        id: ObjectId,
        destination: glam::Vec3,
        data: Option<&game_engine::common::thing::deliver_payload_ai_data::DeliverPayloadAIUpdateModuleData>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_artillery_barrage_flight::{
            ArtilleryPayload, HostArtilleryBarrageFlightData,
        };
        use crate::game_logic::special_power_strikes::ArtilleryBarrageScienceTier;
        use game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL;

        let Some(object) = self.host_object(id) else {
            return;
        };
        let launch = object.get_position();
        let wing_physics = object.loco_appearance == crate::game_logic::LocomotorAppearance::Wings
            && object.selected_locomotor_definition.is_some()
            && object.authors_behavior_module("PhysicsBehavior")
            && object.authors_behavior_module("DeliverPayloadAIUpdate");
        let speed_per_frame = object.effective_max_speed() * SECONDS_PER_LOGICFRAME_REAL;
        let mut flight = HostArtilleryBarrageFlightData::start(
            launch,
            destination,
            ArtilleryBarrageScienceTier::Level1,
        );
        flight.aim = destination;
        flight.payload = Some(ArtilleryPayload::ReinforcementPassengers);
        flight.delivery_distance = data.map_or(0.0, |data| data.max_distance_to_target);
        flight.pre_open_distance = 0.0;
        flight.speed_per_frame = speed_per_frame;
        flight.map_min = self.world_min;
        flight.map_max = self.world_max;
        if let Some(data) = data {
            // INI DropOffset/DropVariance are source X/Y/Z vectors; the host
            // uses X/height/Z.
            flight.reinforcement_drop_offset = glam::Vec3::new(
                data.drop_offset.x,
                data.drop_offset.z,
                data.drop_offset.y,
            );
            flight.reinforcement_drop_variance = glam::Vec3::new(
                data.drop_variance.x,
                data.drop_variance.z,
                data.drop_variance.y,
            );
        }
        flight.start_authored_delivery(
            data.map_or(0, |data| data.door_delay),
            data.map_or(0, |data| data.drop_delay),
            data.map_or(1, |data| data.max_number_attempts),
        );
        if wing_physics {
            flight.enable_wing_physics();
        }
        if let Some(object) = self.objects.get_mut(&id) {
            object.artillery_barrage_transport = Some(flight);
        }
        if wing_physics {
            self.issue_artillery_aircraft_move(id, destination);
        }
        let radius = data.map_or(0.0, |data| data.delivery_decal_radius);
        if radius > 0.0 {
            let _ = self.create_delivery_radius_decal_with_effects(id, destination, radius, effects);
        }
    }

    /// C++ `ScriptActions::doTeamHuntWithCommandButton` live drain.
    /// C++ `Object::leaveGroup` removes membership but leaves the independent
    /// formation ID and offset unchanged.
    pub(super) fn host_object_leave_group(&mut self, id: ObjectId) {
        self.leave_ai_group(id);
    }

    fn receiving_garrison_members(
        &self,
        name: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        Ok(self
            .resolve_owned_script_team(name, calling, condition)?
            .map(|(_, members)| members.into_iter().map(ObjectId).collect())
            .unwrap_or_default())
    }

    pub(super) fn apply_receiving_team_exit_all(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((_, members)) = self.resolve_owned_script_team(team, calling, condition)? else {
            return Ok(());
        };
        // ScriptActions::doTeamExitAll creates and fills the AIGroup before
        // groupEvacuate; admission also leaves any previous group immediately.
        let group = self.create_team_ai_group(&members);
        for id in self.ai_group_members(group) {
            if self.ai_group_id_of(id) != Some(group) {
                continue;
            }
            let Some(member) = self.host_object(id) else {
                continue;
            };
            let has_ai = member.has_ai_update_interface();
            let is_structure = member.is_kind_of(crate::game_logic::KindOf::Structure);
            let airborne_aircraft = member.is_kind_of(crate::game_logic::KindOf::Aircraft)
                && member.status.airborne_target;

            if airborne_aircraft && has_ai {
                // C++ AIGroup.cpp:2416-2422 snapshots the aircraft position,
                // picks the highest receiving-world layer below it, and
                // synchronously calls aiMoveToAndEvacuate(CMD_FROM_SCRIPT).
                // Run the same existing owner-bound transport state machine
                // here, inline with roster traversal, before the next member's
                // evacuation callbacks.
                let Some((position, ground_height)) = self
                    .host_object(id)
                    .map(|object| (object.get_position(), object.ground_height))
                else {
                    continue;
                };
                let destination_y = self.evacuation_surface_height(position, ground_height);
                let destination = glam::Vec3::new(position.x, destination_y, position.z);
                let mut executor = crate::command_executor::CommandExecutor::new_with_effects(
                    self,
                    0,
                    effects.reborrow(),
                );
                executor.execute_move_to_and_evacuate_with_source(
                    &[id],
                    destination,
                    false,
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT,
                )?;
                continue;
            }

            if has_ai {
                self.order_owned_script_passengers_to_exit(id, true);
            } else if is_structure {
                // Buildings have no AIUpdateInterface in C++; groupEvacuate
                // directly orders each passenger to exit without removing it.
                self.order_owned_script_passengers_to_exit(id, false);
            }
        }
        Ok(())
    }

    pub(super) fn apply_receiving_garrison_request(
        &mut self,
        req: generals_sim::scripting::world::HostScriptGarrisonEnterExitRequest,
        this_object: Option<ObjectId>,
        calling: Option<u32>,
        condition: Option<u32>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use generals_sim::scripting::world::HostScriptGarrisonEnterExitRequest;

        match req {
            HostScriptGarrisonEnterExitRequest::TeamEnter { team, dest } => {
                let Some(dest_id) = self.owned_named_script_object(&dest, this_object) else {
                    return Ok(());
                };
                let members = self.receiving_garrison_members(&team, calling, condition)?;
                for id in members {
                    self.host_script_ai_enter(id, dest_id)?;
                }
            }
            HostScriptGarrisonEnterExitRequest::TeamGarrisonSpecific { team, building } => {
                let Some(building_id) = self.owned_named_script_object(&building, this_object)
                else {
                    return Ok(());
                };
                let members = self.receiving_garrison_members(&team, calling, condition)?;
                let player_id = members
                    .first()
                    .and_then(|id| self.host_object(*id).and_then(|o| o.owner_player_id));
                if !self.host_script_building_can_garrison(building_id, player_id) {
                    return Ok(());
                }
                for id in members {
                    self.host_script_ai_enter(id, building_id)?;
                }
            }
            HostScriptGarrisonEnterExitRequest::ExitSpecificBuilding { building } => {
                let Some(id) = self.owned_named_script_object(&building, this_object) else {
                    return Ok(());
                };
                if !self
                    .host_object(id)
                    .is_some_and(|o| o.is_kind_of(crate::game_logic::KindOf::Structure))
                {
                    return Ok(());
                }
                self.host_script_ai_evacuate_with_effects(id, effects)?;
            }
            HostScriptGarrisonEnterExitRequest::TeamGarrisonNearest { team } => {
                self.host_script_team_garrison_nearest(&team, calling, condition)?;
            }
            HostScriptGarrisonEnterExitRequest::TeamExitAllBuildings { team } => {
                for id in self.receiving_garrison_members(&team, calling, condition)? {
                    self.host_script_ai_exit_with_effects(id, effects);
                }
            }
            HostScriptGarrisonEnterExitRequest::NamedGarrisonSpecific { unit, building } => {
                let Some(unit_id) = self.owned_named_script_object(&unit, this_object) else {
                    return Ok(());
                };
                let Some(building_id) = self.owned_named_script_object(&building, this_object)
                else {
                    return Ok(());
                };
                let player_id = self.host_object(unit_id).and_then(|o| o.owner_player_id);
                if !self.host_script_building_can_garrison(building_id, player_id) {
                    return Ok(());
                }
                self.host_script_ai_enter(unit_id, building_id)?;
            }
            HostScriptGarrisonEnterExitRequest::NamedGarrisonNearest { unit } => {
                if let Some(id) = self.owned_named_script_object(&unit, this_object) {
                    self.host_script_garrison_nearest_for_object(id)?;
                }
            }
            HostScriptGarrisonEnterExitRequest::NamedExitBuilding { unit } => {
                let Some(id) = self.owned_named_script_object(&unit, this_object) else {
                    return Ok(());
                };
                self.host_script_ai_exit_with_effects(id, effects);
            }
            HostScriptGarrisonEnterExitRequest::PlayerGarrisonAll { player } => {
                self.host_script_player_garrison_all(&player)?;
            }
            HostScriptGarrisonEnterExitRequest::PlayerExitAll { player } => {
                self.host_script_player_exit_all_with_effects(&player, effects)?;
            }
        }
        Ok(())
    }

    pub(super) fn host_script_contain_slots_available(
        obj: &crate::game_logic::object::Object,
    ) -> i32 {
        if let Some(bd) = obj.building_data.as_ref() {
            return bd.max_garrison as i32 - bd.garrisoned_units.len() as i32;
        }
        let max = obj.max_transport as i32;
        if max > 0 {
            return max - obj.occupants.len() as i32;
        }
        0
    }

    pub(super) fn host_script_building_can_garrison(
        &self,
        building_id: ObjectId,
        player_id: Option<u32>,
    ) -> bool {
        use crate::game_logic::KindOf;
        let Some(building) = self.host_object(building_id) else {
            return false;
        };
        if !building.is_kind_of(KindOf::Structure)
            || !building.is_alive()
            || building.status.destroyed
        {
            return false;
        }
        if Self::host_script_contain_slots_available(building) <= 0 {
            return false;
        }
        building.player_who_entered.is_none()
            || (player_id.is_some() && building.player_who_entered == player_id)
    }

    pub(super) fn host_script_ai_enter(
        &mut self,
        unit: ObjectId,
        dest: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::AIState;
        if !self
            .host_object(unit)
            .is_some_and(|object| object.has_ai_update_interface())
        {
            return Ok(());
        }
        let Some(pos) = self.host_object(dest).map(|obj| obj.get_position()) else {
            return Ok(());
        };
        self.host_object_leave_group(unit);
        let _ = self.apply_unit_locomotor_set(unit, "normal");
        self.unit_command_stop_moving_order_target(unit, Some(dest))?;
        if !self.unit_command_path_with_state_ignoring(unit, pos, AIState::Entering, Some(dest))? {
            let frame = self.frame;
            if let Some((obj, audio_events)) = self.host_object_and_audio_events_mut(unit) {
                obj.ignored_obstacle_id = Some(dest);
                obj.set_ai_state(
                    AIState::Entering,
                    frame,
                    &mut crate::game_logic::ObjectAudio::queue(audio_events),
                );
            }
        }
        Ok(())
    }
    pub(super) fn host_script_ai_evacuate(&mut self, id: ObjectId) -> generals_sim::GameLogicResult<()> {
        self.host_script_ai_evacuate_with_effects(id, &mut Default::default())
    }

    pub(super) fn host_script_ai_evacuate_with_effects(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.host_object_leave_group(id);
        let _ = self.apply_unit_locomotor_set(id, "normal");
        self.evacuate_container_now_with_effects(id, false, effects)?;
        Ok(())
    }

    pub(super) fn host_script_ai_exit(&mut self, id: ObjectId) {
        self.host_script_ai_exit_with_effects(id, &mut Default::default());
    }

    pub(super) fn host_script_ai_exit_with_effects(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.host_object_leave_group(id);
        let _ = self.apply_unit_locomotor_set(id, "normal");
        let Some(cid) = self.host_object(id).and_then(|obj| obj.contained_by) else {
            return;
        };
        let pos = self
            .host_object(cid)
            .map(|obj| obj.get_position())
            .unwrap_or(glam::Vec3::ZERO);
        let _ = self.unit_command_exit_drop_with_effects(id, pos, effects);
    }

    pub(super) fn host_script_is_garrison_nearest_candidate(
        &self,
        building: &crate::game_logic::object::Object,
        leader_off_map: bool,
        leader_is_hacker: bool,
        player_id: Option<u32>,
    ) -> bool {
        use crate::game_logic::KindOf;
        use game_engine::common::game_common::Relationship;
        if building.status.off_map != leader_off_map {
            return false;
        }
        let is_internet = building.is_kind_of(KindOf::FSInternetCenter);
        if leader_is_hacker {
            // The hacker branch uses only the internet-center kind filter;
            // actual container capacity is checked during the later visit.
            return is_internet;
        }
        let Some(player_id) = player_id.filter(|id| self.players.contains_key(id)) else {
            return false;
        };
        if building.status.effectively_dead
            || !building.is_kind_of(KindOf::Structure)
            || !building.is_garrison_contain()
        {
            return false;
        }
        if building.owner_player_id == Some(player_id) {
            return true;
        }
        let relationship = Self::object_relationship_from_owner_to_team_identity(
            &self.team_factory,
            &self.players,
            Some(player_id),
            building.owner_player_id,
            building.team_instance_id,
            &building.team_instance_name,
        );
        relationship == Relationship::Neutral && building.garrison_count() == 0
    }

    pub(super) fn host_script_team_garrison_nearest(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::KindOf;
        let Some((team_id, members)) = self.resolve_owned_script_team(team, calling, condition)?
        else {
            return Ok(());
        };
        let player_id = {
            let factory = self.team_factory.lock().map_err(|error| {
                generals_sim::GameLogicError::Threading(error.to_string())
            })?;
            let Some(team) = factory.instances().find_by_id(team_id) else {
                return Ok(());
            };
            let team = team.read().map_err(|error| {
                generals_sim::GameLogicError::Threading(error.to_string())
            })?;
            team.get_controlling_player_id()
        };
        let members: Vec<_> = members.into_iter().map(ObjectId).collect();
        let Some(&leader_id) = members.first() else {
            return Ok(());
        };
        let Some((leader_pos, leader_off_map, leader_is_hacker)) =
            self.host_object(leader_id).map(|obj| {
                (
                    obj.get_position(),
                    obj.status.off_map,
                    obj.is_kind_of(KindOf::MoneyHacker),
                )
            })
        else {
            return Ok(());
        };
        let mut buildings: Vec<(f32, ObjectId)> = self
            .objects
            .registered_values()
            .filter(|obj| obj.id != leader_id)
            .filter(|obj| {
                self.host_script_is_garrison_nearest_candidate(
                    obj,
                    leader_off_map,
                    leader_is_hacker,
                    player_id,
                )
            })
            .map(|obj| {
                let pos = obj.get_position();
                let dx = pos.x - leader_pos.x;
                let dy = pos.y - leader_pos.y;
                let dz = pos.z - leader_pos.z;
                (dx * dx + dy * dy + dz * dz, obj.id)
            })
            .collect();
        buildings.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut member_idx = 0usize;
        for (_, building_id) in buildings {
            let slots = self
                .host_object(building_id)
                .map(Self::host_script_contain_slots_available)
                .unwrap_or(0);
            if slots <= 0 {
                continue;
            }
            let mut filled = 0i32;
            while filled < slots && member_idx < members.len() {
                let member_id = members[member_idx];
                member_idx += 1;
                let ok = self.host_object(member_id).is_some_and(|obj| {
                    obj.has_ai_update_interface()
                        && obj.is_kind_of(KindOf::Infantry)
                        && !obj.is_kind_of(KindOf::NoGarrison)
                });
                if !ok {
                    continue;
                }
                self.host_script_ai_enter(member_id, building_id)?;
                filled += 1;
            }
            if member_idx >= members.len() {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn host_script_named_garrison_nearest(
        &mut self,
        unit: &str,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(id) = self.host_object_id_by_script_name(unit) {
            self.host_script_garrison_nearest_for_object(id)?;
        }
        Ok(())
    }

    pub(super) fn host_script_garrison_nearest_for_object(
        &mut self,
        unit_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::KindOf;
        let Some((unit_pos, unit_off_map, unit_is_hacker, player_id)) =
            self.host_object(unit_id).map(|obj| {
                (
                    obj.get_position(),
                    obj.status.off_map,
                    obj.is_kind_of(KindOf::MoneyHacker),
                    obj.owner_player_id,
                )
            })
        else {
            return Ok(());
        };
        let mut best: Option<(f32, ObjectId)> = None;
        for obj in self.objects.registered_values() {
            if obj.id == unit_id {
                continue;
            }
            // ScriptActions::doUnitGarrisonNearestBuilding filters structure
            // and map status first, then checks the actual contain interface
            // and its entering player. Unlike the team action, it does not
            // filter by free capacity before issuing aiEnter.
            if !obj.is_kind_of(KindOf::Structure)
                || obj.status.off_map != unit_off_map
                || obj.is_kind_of(KindOf::FSInternetCenter) != unit_is_hacker
                || obj.get_template().contain_module.kind
                    == crate::game_logic::ContainModuleKind::None
            {
                continue;
            }
            if obj.player_who_entered.is_some()
                && (player_id.is_none() || obj.player_who_entered != player_id)
            {
                continue;
            }
            let pos = obj.get_position();
            let dx = pos.x - unit_pos.x;
            let dy = pos.y - unit_pos.y;
            let dz = pos.z - unit_pos.z;
            let dist = dx * dx + dy * dy + dz * dz;
            if best.is_none_or(|(best_dist, _)| dist < best_dist) {
                best = Some((dist, obj.id));
            }
        }
        let Some((_, building_id)) = best else {
            return Ok(());
        };
        self.host_script_ai_enter(unit_id, building_id)?;
        Ok(())
    }

    pub(super) fn host_script_player_garrison_all(
        &mut self,
        player: &str,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::KindOf;
        let Some(pid) = self.host_player_id_for_script_token(player) else {
            return Ok(());
        };
        let unit_ids: Vec<ObjectId> = self
            .objects
            .registered_values()
            .filter(|obj| {
                obj.is_alive()
                    && !obj.status.destroyed
                    && obj.owner_player_id == Some(pid)
                    && !obj.is_kind_of(KindOf::Structure)
                    && obj.is_kind_of(KindOf::Infantry)
                    && !obj.is_kind_of(KindOf::NoGarrison)
            })
            .map(|obj| obj.id)
            .collect();
        for unit_id in unit_ids {
            let Some(unit_pos) = self.host_object(unit_id).map(|obj| obj.get_position()) else {
                continue;
            };
            let mut best: Option<(f32, ObjectId)> = None;
            for obj in self.objects.registered_values() {
                if obj.id == unit_id {
                    continue;
                }
                if !self.host_script_building_can_garrison(obj.id, Some(pid)) {
                    continue;
                }
                let pos = obj.get_position();
                let dx = pos.x - unit_pos.x;
                let dy = pos.y - unit_pos.y;
                let dz = pos.z - unit_pos.z;
                let dist = dx * dx + dy * dy + dz * dz;
                if best.is_none_or(|(best_dist, _)| dist < best_dist) {
                    best = Some((dist, obj.id));
                }
            }
            let Some((_, building_id)) = best else {
                continue;
            };
            self.host_script_ai_enter(unit_id, building_id)?;
        }
        Ok(())
    }

    pub(super) fn host_script_player_exit_all(&mut self, player: &str) -> generals_sim::GameLogicResult<()> {
        self.host_script_player_exit_all_with_effects(player, &mut Default::default())
    }

    pub(super) fn host_script_player_exit_all_with_effects(
        &mut self,
        player: &str,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::KindOf;
        let Some(pid) = self.host_player_id_for_script_token(player) else {
            return Ok(());
        };
        let ids: Vec<ObjectId> = self
            .objects
            .registered_values()
            .filter(|obj| {
                obj.is_alive()
                    && !obj.status.destroyed
                    && obj.owner_player_id == Some(pid)
                    && obj.is_kind_of(KindOf::Structure)
            })
            .map(|obj| obj.id)
            .collect();
        for id in ids {
            self.host_script_ai_evacuate_with_effects(id, effects)?;
        }
        Ok(())
    }

    /// Leftover `command_button_is_hunt_capable` + C++ findCommandButton NULL → no-op.
    pub(super) fn leftover_command_button_is_hunt_capable(&self, ability: &str) -> bool {
        if ability.is_empty() {
            return false;
        }
        if let Some(actions) = self
            .receiving_module_content
            .as_ref()
            .map(|content| content.action_definitions())
        {
            let Some(btn) = actions.buttons.find_command_button_resolved(ability) else {
                return false;
            };
            return Self::leftover_command_type_is_hunt_capable(
                game_engine::common::ini::ini_command_button::map_gui_command_to_command_type(&btn.command),
                btn.get_special_power_template().is_some(),
                btn.options_bits,
            );
        }
        if let Some(bar) = self.control_bar_bridge() {
            if let Some(btn) = bar.find_command_button_by_name(ability) {
                return Self::leftover_command_type_is_hunt_capable(
                    btn.get_command_type(),
                    btn.get_special_power_template().is_some(),
                    btn.get_options_bits(),
                );
            }
        }
        if let Some(bar) = self.world_ini_control_bar() {
            if let Some(btn) = bar.find_command_button_resolved(ability) {
                return Self::leftover_command_type_is_hunt_capable(
                    game_engine::common::ini::ini_command_button::map_gui_command_to_command_type(&btn.command),
                    btn.get_special_power_template().is_some(),
                    btn.options_bits,
                );
            }
            if !bar.get_button_names().is_empty() {
                return false;
            }
        }
        false
    }

    /// Leftover `ScriptActionDispatcher::command_button_is_hunt_capable` switch.
    pub(super) fn leftover_command_type_is_hunt_capable(
        command_type: game_engine::common::message_stream::CommandType,
        has_special_power_template: bool,
        options_bits: u32,
    ) -> bool {
        use game_engine::common::message_stream::CommandType;
        match command_type {
            CommandType::DoSpecialPower => {
                if !has_special_power_template {
                    return false;
                }
                let options = SpecialPowerCommandOption::from_bits_truncate(options_bits);
                options.intersects(
                    SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT
                        | SpecialPowerCommandOption::NEED_TARGET_NEUTRAL_OBJECT
                        | SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT,
                )
            }
            CommandType::SwitchWeapons
            | CommandType::DoAttackObject
            | CommandType::Enter
            | CommandType::ConvertToCarbomb => true,
            _ => false,
        }
    }
    pub(super) fn host_script_team_member_ids(&self, team_name: &str) -> Vec<ObjectId> {
        let needle = team_name.trim();
        if needle.is_empty() {
            return Vec::new();
        }
        // C++ team lookup resolves the named team instance first; the faction
        // fallback exists only for worlds whose objects carry no team
        // instance identity. Once a named team has members, the faction
        // fallback must not mix same-faction enemies into the scripted group
        // (a USA-owned hut must not join "teamAmerica" and flip the group's
        // controlling player).
        let by_instance: Vec<ObjectId> = self
            .objects
            .registered_values()
            .filter(|obj| {
                obj.is_alive()
                    && !obj.status.destroyed
                    && !obj.team_instance_name.is_empty()
                    && obj.team_instance_name.eq_ignore_ascii_case(needle)
            })
            .map(|obj| obj.id)
            .collect();
        if !by_instance.is_empty() {
            return by_instance;
        }
        let faction = Self::resolve_host_team_name(team_name);
        self.objects
            .registered_values()
            .filter(|obj| {
                obj.is_alive()
                    && !obj.status.destroyed
                    && (faction.map(|t| obj.team == t).unwrap_or(false)
                        || obj.team.get_name().eq_ignore_ascii_case(needle))
            })
            .map(|obj| obj.id)
            .collect()
    }

    #[cfg(test)]
    pub(super) fn host_script_point_in_trigger(&self, pos: glam::Vec3, trigger_name: &str) -> bool {
        self.world_services
            .terrain()
            .read()
            .ok()
            .and_then(|terrain| {
                terrain
                    .get_trigger_area_by_name(trigger_name)
                    .map(|trigger| {
                        trigger.point_in_trigger_int(&glam::IVec3::new(
                            pos.x as i32,
                            pos.z as i32,
                            0,
                        ))
                    })
            })
            .unwrap_or(false)
    }

    pub(super) fn host_script_leftover_waypoint(
        &self,
        waypoint_name: &str,
    ) -> Option<(u32, glam::Vec3)> {
        let (id, mut position) = self.authored_script_waypoint(waypoint_name)?;
        if let Some(height) = self.terrain_height_at(glam::Vec3::new(position.x, 0.0, position.z)) {
            position.y = height;
        }
        Some((id, position))
    }

    pub(super) fn authored_script_waypoint(
        &self,
        waypoint_name: &str,
    ) -> Option<(u32, glam::Vec3)> {
        let terrain_owner_handle = self.world_services.terrain();
        let (wid, loc) = terrain_owner_handle.read().ok().and_then(|terrain| {
            terrain
                .waypoints()
                .by_name(waypoint_name)
                .map(|wp| (wp.get_id(), *wp.get_location()))
        })?;
        Some((wid, glam::Vec3::new(loc.x, loc.z, loc.y)))
    }

    pub(super) fn host_script_waypoint_position(&self, waypoint_name: &str) -> Option<glam::Vec3> {
        self.host_script_leftover_waypoint(waypoint_name)
            .map(|(_, pos)| pos)
    }

    /// C++ `TheTerrainLogic->getClosestWaypointOnPath` id for checkBridges.
    pub(super) fn host_script_closest_waypoint_id(
        &self,
        path_label: &str,
        from: glam::Vec3,
    ) -> Option<u32> {
        let leftover_pos = glam::Vec3::new(from.x, from.z, from.y);
        let terrain_owner_handle = self.world_services.terrain();
        let terrain = terrain_owner_handle.read().ok()?;
        let start = terrain.waypoints().closest_on_path(&leftover_pos, path_label)?;
        Some(start.get_id())
    }

    /// C++ `aiFollowWaypointPath` / `groupFollowWaypointPath` / Exact / AsTeam.
    pub(super) fn host_script_issue_follow_waypoint_path(
        &mut self,
        units: &[ObjectId],
        waypoints: &[glam::Vec3],
        exact: bool,
        as_team: bool,
        completion: Option<&generals_sim::terrain::WaypointIdentity>,
        linked_start: Option<u32>,
    ) {
        if waypoints.is_empty() {
            return;
        }
        let mut movers: Vec<(ObjectId, glam::Vec3)> = Vec::new();
        for &unit_id in units {
            let Some(unit) = self.host_object(unit_id) else {
                continue;
            };
            if !unit.has_ai_update_interface() || !unit.is_alive() || !unit.can_move() {
                continue;
            }
            if unit.is_kind_of(crate::game_logic::KindOf::Immobile)
                || unit.is_kind_of(crate::game_logic::KindOf::Structure)
            {
                continue;
            }
            movers.push((unit_id, unit.get_position()));
        }
        if movers.is_empty() {
            return;
        }
        let (mut cx, mut cz) = (0.0f32, 0.0f32);
        for (_, pos) in &movers {
            cx += pos.x;
            cz += pos.z;
        }
        let n = movers.len() as f32;
        cx /= n;
        cz /= n;
        // C++ AIFollowWaypointPathState::onEnter (AIStates.cpp:3988-4007):
        // as-team offsets are always the unit's current position minus the
        // live group center, never a stored formation slot.
        for (unit_id, pos) in movers {
            if self.unit_refuses_ai_orders(unit_id) {
                continue;
            }
            if !exact && !as_team
                && let Some(start) = linked_start
                && self.start_linked_aircraft_waypoint(unit_id, start)
            {
                continue;
            }
            let offset = if as_team {
                glam::Vec2::new(pos.x - cx, pos.z - cz)
            } else {
                glam::Vec2::ZERO
            };
            let unit_wps: Vec<glam::Vec3> = waypoints
                .iter()
                .map(|wp| glam::Vec3::new(wp.x + offset.x, wp.y, wp.z + offset.y))
                .collect();
            let goal = *unit_wps.last().unwrap();
            let via = &unit_wps[..unit_wps.len().saturating_sub(1)];
            let adjusts = self.note_move_to_request_path(unit_id);
            if !exact {
                if let Some(unit) = self.host_object_mut(unit_id) {
                    if !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit) {
                        unit.set_adjust_destinations(false);
                    }
                }
            }
            if let Some(unit) = self.host_object_mut(unit_id) {
                unit.clear_pending_waypoint_labels();
                unit.last_command_source =
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT;
            }
            let _ = self.unit_command_waypoint_path_prep(unit_id, as_team);
            let assigned = if exact {
                self.assign_unit_path_exact(unit_id, goal, via)
            } else {
                self.assign_unit_path(unit_id, goal, via)
            };
            if assigned && adjusts {
                self.register_path_goal(unit_id, goal);
            }
            if assigned {
                if let Some(unit) = self.host_object_mut(unit_id) {
                    if let Some(completion) = completion {
                        unit.stamp_pending_waypoint(completion.id, completion.labels.clone());
                    }
                }
            }
        }
    }

    /// C++ AIGroup::friend_moveFormationToPos issues aiFollowPath with the
    /// trimmed shared spine. Preserve the existing formation by shifting the
    /// shared path by the member's stored formation offset here; the scripted
    /// as-team installer itself never applies formation slots.
    pub(in crate::game_logic) fn host_script_issue_group_follow_path(
        &mut self,
        unit: ObjectId,
        path: &[glam::Vec3],
    ) {
        let form_off = self
            .host_object(unit)
            .map(|o| o.formation_offset)
            .unwrap_or(glam::Vec2::ZERO);
        let shifted: Vec<glam::Vec3> = if form_off == glam::Vec2::ZERO {
            path.to_vec()
        } else {
            path.iter()
                .map(|wp| glam::Vec3::new(wp.x + form_off.x, wp.y, wp.z + form_off.y))
                .collect()
        };
        self.host_script_issue_follow_waypoint_path(&[unit], &shifted, false, true, None, None);
    }

    pub(super) fn host_script_area_center(&self, area_name: &str) -> Option<glam::Vec3> {
        let center = {
            let terrain = self.world_services.terrain().read().ok()?;
            let trigger = terrain.get_trigger_area_by_name(area_name)?;
            // PolygonTrigger::getCenterPoint uses the bounds midpoint. Its
            // standalone convenience method reads ambient terrain for Z.
            let bounds = trigger.get_bounds();
            (
                (bounds.lo.x + bounds.hi.x) as f32 / 2.0,
                (bounds.lo.y + bounds.hi.y) as f32 / 2.0,
            )
        };
        let mut pos = glam::Vec3::new(center.0, 0.0, center.1);
        if let Some(height) = self.terrain_height_at(glam::Vec3::new(pos.x, 0.0, pos.z)) {
            pos.y = height;
        }
        Some(pos)
    }

    /// CPP ScriptActions1414-1436: resolve team then victim, retain roster
    /// identity and issue group AttackObject at the synchronous action phase.
    /// CPP1362: validate the target team and AI before source preparation.
    pub(super) fn apply_owned_named_attack_team(
        &mut self,
        unit: &str,
        team: &str,
        this_object: Option<ObjectId>,
        calling: Option<u32>,
        condition: Option<u32>,
        force_normal: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(id) = self.owned_named_script_object(unit, this_object) else {
            return Ok(());
        };
        let Some((team_id, _members)) = self.resolve_owned_script_team(team, calling, condition)?
        else {
            return Ok(());
        };
        if !self
            .host_object(id)
            .is_some_and(|object| object.has_ai_update_interface())
        {
            return Ok(());
        }
        self.host_object_leave_group(id);
        self.apply_unit_locomotor_set(id, "normal");
        self.apply_owned_attack_team_member(id, team_id, force_normal, effects)?;
        Ok(())
    }

    pub(super) fn apply_owned_attack_team_member(
        &mut self,
        id: ObjectId,
        team_id: u32,
        force_normal: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.unit_refuses_ai_orders(id) {
            return Ok(());
        }
        self.drop_jet_targeters_on_attack_exit(id);
        self.clear_unit_movement_path(id);
        let frame = self.frame;
        let (object, audio_events) = self.host_object_and_audio_events_mut(id).unwrap();
        Self::clear_owned_named_ai_goal(
            object,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio_events),
        );
        object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(audio_events));
        object.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio_events),
        );
        let identity = format!("owned:{team_id}");
        let target = self.choose_attack_team_victim_with_policy(id, &identity, false, force_normal);
        if let Some(target) = target {
            self.unit_command_script_attack_with_effects(id, target, effects)?;
        }
        if let Some(object) = self.host_object_mut(id) {
            object.set_max_shots_to_fire(-1);
            object.set_auto_acquire_when_idle(true);
            object.attack_priority_set = Some(format!("AIGroup.AttackTeam.{identity}"));
            object.last_command_source =
                crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT;
        }
        Ok(())
    }

    /// CPP ScriptActions1336–1359: validate first, then leave/Normal/AttackArea.
    pub(super) fn apply_owned_named_attack_area(
        &mut self,
        unit: &str,
        area: &str,
        this_object: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(id) = self.owned_named_script_object(unit, this_object) else {
            return Ok(());
        };
        self.apply_owned_named_attack_area_with_effects(id, area, &mut Default::default())
    }

    pub(super) fn apply_owned_named_attack_area_with_effects(
        &mut self,
        id: ObjectId,
        area: &str,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.host_named_guard_area_polygon(area).is_none()
            || !self
                .host_object(id)
                .is_some_and(|object| object.has_ai_update_interface())
        {
            return Ok(());
        }
        self.host_object_leave_group(id);
        self.apply_unit_locomotor_set(id, "normal");
        self.host_script_attack_area_with_effects(id, area, effects)?;
        Ok(())
    }

    /// ScriptActions.cpp:1387 and AIGroup.cpp:2538 form the group before
    /// qualifying the polygon, then issue AttackArea to its AI members.
    pub(super) fn apply_owned_team_attack_area(
        &mut self,
        team: &str,
        area: &str,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((_, members)) = self.resolve_owned_script_team(team, calling, condition)? else {
            return Ok(());
        };
        let group = self.create_team_ai_group(&members);
        let Some(area) = self.qualified_script_area(area, current_player) else {
            return Ok(());
        };
        if self.host_named_guard_area_polygon(&area).is_none() {
            return Ok(());
        }
        for id in self.ai_group_members(group) {
            if self.ai_group_id_of(id) == Some(group)
                && self
                    .host_object(id)
                    .is_some_and(|object| object.has_ai_update_interface())
            {
                self.host_script_attack_area_with_effects(id, &area, effects)?;
            }
        }
        Ok(())
    }

    fn host_script_attack_area_with_effects(
        &mut self,
        unit_id: ObjectId,
        area_name: &str,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // AIUpdate.cpp:3634 admits mobile, non-projectile actors.
        if self.unit_refuses_ai_orders(unit_id)
            || !self.host_object(unit_id).is_some_and(|unit| {
                unit.is_mobile_for_ai_command() && !unit.is_kind_of(KindOf::Projectile)
            })
        {
            return Ok(());
        }
        let tag = format!("AIGroup.AttackArea.poly:{area_name}");
        let center = self
            .host_named_guard_area_polygon(area_name)
            .map(|(center, _, _)| center);
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.set_auto_acquire_when_idle(true);
            unit.attack_priority_set = Some(tag.clone());
        }
        let victim = self.find_attack_area_victim(
            unit_id,
            center.unwrap_or(glam::Vec3::ZERO),
            1.0,
            Some(area_name),
        );
        if let Some(vid) = victim {
            self.unit_command_script_attack_with_effects(unit_id, vid, effects)?;
            if let Some(unit) = self.objects.get_mut(&unit_id) {
                unit.set_auto_acquire_when_idle(true);
                unit.attack_priority_set = Some(tag);
            }
        } else if let Some(dest) = center {
            let _ = self.unit_command_script_attack_move_to_with_effects(unit_id, dest, effects);
            if let Some(unit) = self.objects.get_mut(&unit_id) {
                unit.attack_priority_set = Some(tag);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn waypoint_follow_clears_adjust_for_aircraft() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "waypoint_follow_clears_adjust_for_aircraft",
        || {
            use crate::game_logic::{GameLogic, Team};
            // CPP AIUpdate.cpp:2339–2380 rejects a NULL current locomotor even
            // for infantry. Bind real authored locomotors through normal creation;
            // a KindOf-only Object::new fixture cannot model ground movement.
            // Locomotor.ini loads before Object templates (GameEngine.cpp:428-458),
            // into the receiving world's own store.
            let mut logic = GameLogic::new();
            let mut locomotors =
                game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
            locomotors
                .apply_source(
                    r#"
Locomotor WaypointFixtureGround
  Surfaces = GROUND
  Speed = 20
  SpeedDamaged = 20
  TurnRate = 180
  Acceleration = 100
  AccelerationDamaged = 100
  Braking = 100
  Appearance = TWO_LEGS
End
Locomotor WaypointFixtureAir
  Surfaces = AIR
  Speed = 30
  SpeedDamaged = 30
  TurnRate = 180
  Acceleration = 100
  AccelerationDamaged = 100
  Braking = 100
  Appearance = HOVER
  PreferredHeight = 50
  AllowAirborneMotiveForce = Yes
End
"#,
                )
                .expect("authored waypoint locomotors");
            logic
                .admit_locomotor_definitions(locomotors)
                .expect("Locomotors admitted before Object content");
            // Use the actual registered C++ class, not the old projection-only
            // AIUpdate shorthand (ModuleFactory.cpp:396).
            logic
                .admit_receiving_module_content(
                    crate::assets::ReceivingObjectContent::from_sources([(
                        "waypoint_fixture.ini".to_owned(),
                        r#"
Object WaypointFixtureAircraft
  KindOf = VEHICLE AIRCRAFT
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface ModuleTag_AI
  End
  Locomotor = SET_NORMAL WaypointFixtureAir
End
Object WaypointFixtureInfantry
  KindOf = INFANTRY
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface ModuleTag_AI
  End
  Locomotor = SET_NORMAL WaypointFixtureGround
End
"#
                        .to_owned(),
                    )])
                    .unwrap(),
                )
                .unwrap();
            let air = logic
                .create_object("WaypointFixtureAircraft", Team::USA, glam::Vec3::ZERO)
                .unwrap();
            let foot = logic
                .create_object(
                    "WaypointFixtureInfantry",
                    Team::USA,
                    glam::Vec3::new(10.0, 0.0, 0.0),
                )
                .unwrap();
            // CPP ScriptActions.cpp:1623 chooses SET_NORMAL before following.
            assert!(logic.apply_unit_locomotor_set(air, "normal"));
            assert!(logic.apply_unit_locomotor_set(foot, "normal"));
            assert!(logic.unit_can_move(air));
            assert!(logic.unit_can_move(foot));
            assert!(logic.host_object(air).unwrap().cur_locomotor_name.is_some());
            assert!(logic
                .host_object(foot)
                .unwrap()
                .cur_locomotor_name
                .is_some());
            assert!(
                !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(
                    logic.host_object(air).unwrap()
                )
            );
            assert!(
                crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(
                    logic.host_object(foot).unwrap()
                )
            );
            assert!(logic.host_object(air).unwrap().adjust_destinations());
            assert!(logic.host_object(foot).unwrap().adjust_destinations());
            let wps = [glam::Vec3::new(40.0, 0.0, 0.0)];
            logic.host_script_issue_follow_waypoint_path(&[air], &wps, false, false, None, None);
            logic.host_script_issue_follow_waypoint_path(&[foot], &wps, false, false, None, None);
            assert!(
                !logic.host_object(air).unwrap().adjust_destinations(),
                "an aircraft waypoint path must not adjust"
            );
            assert!(
                logic.host_object(foot).unwrap().adjust_destinations(),
                "infantry on the ground keeps the move-request flag"
            );
            assert_eq!(
                logic.host_object(foot).unwrap().path_goal_position,
                Some(wps[0]),
                "actual waypoint command admitted"
            );
        },
    );
}

#[cfg(test)]
#[path = "area_owner_tests.rs"]
mod area_owner_tests;
