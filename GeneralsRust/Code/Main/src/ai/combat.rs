use super::*;
use generals_sim::ai_economy;

/// Resolve visibility and cost once per strike, before sampling its aim grid.
struct StrikeTarget {
    position: Vec3,
    value: f32,
}

fn strike_value(targets: &[StrikeTarget], center: Vec3, radius: f32) -> i32 {
    let radius = radius.max(4.0 * crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL);
    let mut cash = 0_f32;
    for target in targets {
        let dx = center.x - target.position.x;
        let dz = center.z - target.position.z;
        let squared = dx * dx + dz * dz;
        if squared < radius * radius {
            cash += (1. - squared.sqrt() / (2. * radius)) * target.value;
        }
    }
    cash as i32
}

impl AIPlayer {
    /// Minimum seconds between host AI **attack re-evaluations**.
    ///
    /// Residual-locked at 60s (not gate-driven early-attack).
    /// Shares the **numeric** 60s value from C++ `AIPlayer::checkReadyTeams`
    /// (`GeneralsMD/.../AI/AIPlayer.cpp`: force-start ready team after
    /// `60 * LOGICFRAMES_PER_SECOND`), but this is **not** a port of that function.
    /// C++ uses 60s for team activation at rally; this host AI uses 60s as the
    /// spacing between attack decisions (scripted raids and the script-absent
    /// ready-team fallback in `evaluate_attack_opportunities` below).
    pub const ATTACK_RECHECK_SECONDS: f32 = 60.0;

    /// Retail `AIData.ini` defaults (Default/AIData.ini).
    /// StructureSeconds = 0 → try structure decisions every AI economic tick when ready.
    pub const STRUCTURE_SECONDS: f32 = ai_economy::DEFAULT_STRUCTURE_SECONDS;
    /// TeamSeconds = 10 → wait between successful new-team selections.
    pub const TEAM_SECONDS: f32 = ai_economy::DEFAULT_TEAM_SECONDS;
    /// C++ `AISkirmishPlayer::doTeamBuilding`: `m_teamDelay = 2 * LOGICFRAMES_PER_SECOND`.
    pub const TEAM_QUEUE_RETRY_SECONDS: f32 = 2.0;
    /// RebuildDelayTimeSeconds = 30 (base rebuild delay residual; full C++ path unported).
    pub const REBUILD_DELAY_SECONDS: f32 = ai_economy::REBUILD_DELAY_SECONDS as f32;
    /// Wealthy resource threshold (AIData `Wealthy`).
    pub const WEALTHY_RESOURCES: u32 = ai_economy::RESOURCES_WEALTHY as u32;
    /// Poor resource threshold (AIData `Poor`).
    pub const POOR_RESOURCES: u32 = ai_economy::RESOURCES_POOR as u32;
    /// StructuresWealthyRate — interval divisor when wealthy (2=twice as fast).
    pub const STRUCTURES_WEALTHY_RATE: f32 = ai_economy::STRUCTURES_WEALTHY_MODIFIER;
    /// StructuresPoorRate.
    pub const STRUCTURES_POOR_RATE: f32 = ai_economy::STRUCTURES_POOR_MODIFIER;
    /// TeamsWealthyRate.
    pub const TEAMS_WEALTHY_RATE: f32 = ai_economy::TEAMS_WEALTHY_MODIFIER;
    /// TeamsPoorRate.
    pub const TEAMS_POOR_RATE: f32 = ai_economy::TEAMS_POOR_MODIFIER;
    /// Retail AIData `TeamResourcesToStart` fallback when leftover AIData is unset.
    pub const TEAM_RESOURCES_TO_START: f32 = 0.1;

    /// Evaluate opportunities to attack enemies.
    ///
    /// C++ `AIPlayer` has no all-army raid latch: `checkReadyTeams`
    /// (`AIPlayer.cpp:2729-2803`) activates a ready team and its OnCreate
    /// script issues the AttackMove.  This workspace ships no skirmish
    /// script set, so activation alone issues no orders at all.  The
    /// fallback here stands in for the missing script: a ready team plus a
    /// known enemy is attack-moved toward that enemy — exactly what
    /// `apply_on_create_host_orders` runs for a scripted AttackMove team —
    /// re-evaluated on the `ATTACK_RECHECK_SECONDS` cadence (the
    /// checkReadyTeams 60s force-start numeric residual).  No strength
    /// thresholds or difficulty tuning beyond that.
    pub(super) fn evaluate_attack_opportunities(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
    ) {
        // C++ AIPlayer has no all-army raid latch. Teams only AttackMove when
        // OnCreate scripts say so (checkReadyTeams → setActive). Keep the host
        // attack_in_progress flag only so a finished raid can clear.
        self.clear_finished_attack(game_logic);

        // Spacing between fallback launches (not an all-army gate: the army
        // is never dumped — only ready-team members are ever ordered).
        let since_last_attack = current_time - self.last_attack_time;
        if self.attack_in_progress || since_last_attack < Self::ATTACK_RECHECK_SECONDS {
            return;
        }
        let Some(enemy_id) = self.enemy_player_id else {
            return;
        };
        if game_logic.get_player(enemy_id).is_none() {
            return;
        }
        let attack_units: Vec<ObjectId> = self
            .team_ready_queue
            .iter()
            // C++ reinforcement teams joinTeam (copy an existing teammate's
            // order); they never initiate an attack.
            .filter(|team| !team.reinforcement)
            // Teams whose OnCreate script carries hunt/guard/attack orders
            // are commanded by the script path on activation.
            .filter(|team| {
                !self.ready_team_has_on_create_orders(
                    team,
                    AiWorldView::new(game_logic).script_interpreter(),
                )
            })
            .flat_map(|team| {
                team.work_orders
                    .iter()
                    // AIPlayer.cpp:1068 assigns these to a depot, even if the
                    // worker has an attack and the team has no OnCreate script.
                    .filter(|order| !order.is_resource_gatherer)
                    .flat_map(|order| order.observed_unit_ids.iter().copied())
            })
            .filter(|&unit_id| {
                game_logic.host_object(unit_id).is_some_and(|object| {
                    game_logic.object_owned_by_player(object, self.player_id)
                        && object.is_alive()
                        && object.can_attack()
                        && object.is_mobile()
                })
            })
            .collect();
        if !attack_units.is_empty() {
            self.attack_move_units(game_logic, &attack_units, current_time);
        }
    }

    /// True when the ready team's OnCreate script carries hunt/guard/attack
    /// orders — the script path commands the team after activation, so the
    /// script-absent fallback in `evaluate_attack_opportunities` must leave
    /// it alone.
    fn ready_team_has_on_create_orders(
        &self,
        team: &AITeamQueue,
        engine: Option<&generals_sim::scripting::interpreter::ScriptInterpreter>,
    ) -> bool {
        let on_create = self
            .team_factory
            .lock()
            .ok()
            .and_then(|factory| {
                factory
                    .find_team_prototype(&team.name)
                    .map(|proto| proto.get_script_on_create().to_string())
            })
            .unwrap_or_default();
        Self::classify_on_create_script_with_interpreter(&on_create, engine) != OnCreateIntent::None
    }

    /// AIData wealth/poor rate: returns speed multiplier (>= rate means faster).
    pub(super) fn resource_speed_rate(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        for_structures: bool,
    ) -> f32 {
        let game_logic = &AiWorldView::new(game_logic);
        let supplies = game_logic
            .get_player(self.player_id)
            .map(|p| p.resources.supplies)
            .unwrap_or(0);
        if supplies >= Self::WEALTHY_RESOURCES {
            if for_structures {
                Self::STRUCTURES_WEALTHY_RATE
            } else {
                Self::TEAMS_WEALTHY_RATE
            }
        } else if supplies <= Self::POOR_RESOURCES {
            if for_structures {
                Self::STRUCTURES_POOR_RATE
            } else {
                Self::TEAMS_POOR_RATE
            }
        } else {
            1.0
        }
    }

    /// Base interval seconds scaled by wealth/poor rates only.
    ///
    /// C++ AIPlayer.cpp:779-788/:814-823/:1702-1706: the structure and team
    /// timers are `m_structureSeconds*FPS` / `m_teamSeconds*FPS`, divided only
    /// by the poor/wealthy rate modifiers.  Difficulty never scales them.
    pub(super) fn scaled_interval_seconds(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        base_seconds: f32,
        for_structures: bool,
    ) -> f32 {
        let game_logic = &AiWorldView::new(game_logic);
        if base_seconds <= 0.0 {
            return 0.0;
        }
        let rate = self
            .resource_speed_rate(game_logic, for_structures)
            .max(0.01);
        // C++ rate multiplies speed → shorter wait when rate > 1.
        base_seconds / rate
    }

    /// AttackMove the given units toward the enemy base (OnCreate residual).
    pub(super) fn attack_move_units(
        &mut self,
        game_logic: &mut GameLogic,
        attack_units: &[ObjectId],
        current_time: f32,
    ) {
        if attack_units.is_empty()
            || self.enemy_player_id.is_some_and(|enemy| !self.may_keep_enemy(game_logic, enemy))
        {
            return;
        }
        let enemy_base = if let Some(enemy_id) = self.enemy_player_id {
            if game_logic.get_player(enemy_id).is_some() {
                self.find_enemy_base_center(game_logic, enemy_id)
            } else {
                Vec3::ZERO
            }
        } else {
            Vec3::ZERO
        };
        let enemy_player = self
            .enemy_player_id
            .filter(|eid| game_logic.get_player(*eid).is_some());
        let focus_enemy = enemy_player.and_then(|enemy_id| {
            let view = AiWorldView::new(game_logic);
            view
                .host_objects()
                .registered()
                .filter(|(_, o)| {
                    view.object_owned_by_player(o, enemy_id)
                        && o.is_kind_of(crate::game_logic::KindOf::Attackable)
                        && view.can_see_enemy(self.player_id, o)
                })
                .min_by(|(id_a, a), (id_b, b)| {
                    let da = a.get_position().distance_squared(enemy_base);
                    let db = b.get_position().distance_squared(enemy_base);
                    da.total_cmp(&db).then(id_a.cmp(id_b))
                })
                .map(|(id, _)| *id)
        });

        for &unit_id in attack_units {
            if let Some(focus) = focus_enemy {
                game_logic.apply_engagement_decision_aware_for_ai(unit_id, focus);
            }
            let mobile = game_logic
                .host_object(unit_id)
                .map(|u| u.is_mobile() && u.is_alive())
                .unwrap_or(false);
            if !mobile {
                continue;
            }
            if let Some(unit) = game_logic.host_object_mut(unit_id) {
                unit.is_final_goal = true;
                unit.num_frames_blocked = 0;
                unit.is_blocked_and_stuck = false;
                unit.set_status_moving(true);
            }
            if game_logic.assign_unit_path(unit_id, enemy_base, &[]) {
                let _ = game_logic.set_ai_state_decision_aware_for_ai(unit_id, AIState::AttackMoving);
                if let Some(unit) = game_logic.host_object_mut(unit_id) {
                    unit.is_attack_path = true;
                    unit.requested_destination = Some(enemy_base);
                }
            } else {
                if let Some(unit) = game_logic.objects.get_mut(&unit_id) {
                    unit.move_to(
                        enemy_base,
                        game_logic.frame,
                        &mut game_logic.movement_events.writer(game_logic.frame),
                        &mut crate::game_logic::ObjectAudio::queue(
                            &mut game_logic.queued_audio_events,
                        ),
                    );
                    unit.is_attack_path = true;
                    unit.requested_destination = Some(enemy_base);
                }
                let _ = game_logic.set_ai_state_decision_aware_for_ai(unit_id, AIState::AttackMoving);
                {}
            }
        }
        self.attack_in_progress = true;
        self.last_attack_time = current_time;
        self.activity_count = self.activity_count.saturating_add(1);
    }

    /// Launch coordinated attack
    #[cfg(test)]
    pub(crate) fn launch_attack(&mut self, game_logic: &mut GameLogic, current_time: f32) {
        log::debug!(
            "AI Player {} ({}) launching attack!",
            self.player_id,
            self.team.get_name()
        );

        let mut attack_units = Vec::new();
        for (object_id, object) in game_logic.host_objects().registered() {
            if game_logic.object_owned_by_player(object, self.player_id)
                && object.is_alive()
                && object.can_attack()
                && object.is_mobile()
            {
                attack_units.push(*object_id);
            }
        }
        self.attack_move_units(game_logic, &attack_units, current_time);
    }

    /// Clear the host raid latch once launched attackers are idle or gone.
    ///
    /// C++ `AIPlayer` / `AISkirmishPlayer` have no permanent `m_attackInProgress`.
    /// Teams activate via `checkReadyTeams` (`AIPlayer.cpp:2729`) when idle (or
    /// after 60s) and later scripts can start another attack. The host latch
    /// must not survive the raid or AI attacks exactly once per game.
    pub(super) fn clear_finished_attack(&mut self, game_logic: &(impl AiReadSource + ?Sized)) {
        let game_logic = &AiWorldView::new(game_logic);
        if !self.attack_in_progress {
            return;
        }
        if !self.raid_units_still_committed(game_logic) {
            self.attack_in_progress = false;
        }
    }

    pub(super) fn raid_units_still_committed(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        game_logic.host_objects().registered_values().any(|object| {
            game_logic.object_owned_by_player(object, self.player_id)
                && object.is_alive()
                && object.can_attack()
                && object.is_mobile()
                && matches!(
                    object.ai_state(),
                    AIState::AttackMoving | AIState::Attacking | AIState::AttackingGround
                )
        })
    }

    /// C++ `ScriptActions::doSkirmishFireSpecialPowerAtMostCost`.
    /// Fires only the named SpecialPower template, never the first ready one.
    pub fn fire_named_special_power(&mut self, game_logic: &mut GameLogic, power_name: &str) {
        if power_name.is_empty() {
            return;
        }
        let Some(enemy_id) = self.enemy_player_id else {
            return;
        };
        if !self.may_keep_enemy(game_logic, enemy_id) {
            return;
        }
        let enemy_player_id = enemy_id;

        // C++ ScriptActions::doSkirmishFireSpecialPowerAtMostCost
        // (ScriptActions.cpp:4164-4211) loops player team prototypes → team
        // instances → member objects. The `break` at 4207 exits only the
        // innermost object loop, so EVERY team instance attempts its first
        // ready module: several ready superweapons in different team
        // instances all fire. Candidates are grouped by team instance;
        // objects with no team instance form a single fallback group
        // (mirrors the GameLogic port fallback in actions_skirmish.rs).
        let mut instance_order: Vec<Option<u32>> = Vec::new();
        let mut instances: std::collections::HashMap<
            Option<u32>,
            Vec<(
                ObjectId,
                crate::command_system::SpecialPowerType,
                String,
                bool,
                Option<String>,
            )>,
        > = std::collections::HashMap::new();
        for (id, object) in game_logic.host_objects().registered() {
            if !game_logic.object_owned_by_player(object, self.player_id) || !object.is_alive() {
                continue;
            }
            // C++ getSpecialPowerModule(power) returns the FIRST module
            // matching the template; a non-ready first module skips the
            // object rather than falling through to a second match.
            let Some(module) = object
                .thing()
                .template
                .special_power_modules
                .iter()
                .find(|module| {
                    module
                        .special_power_template
                        .eq_ignore_ascii_case(power_name)
                })
            else {
                continue;
            };
            let Some(power) = module.command_power.clone() else {
                continue;
            };
            if !game_logic.is_special_power_ready_for(*id, &power) {
                continue;
            }
            let sneak = matches!(power, crate::command_system::SpecialPowerType::SneakAttack);
            let key = object.team_instance_identity();
            if !instances.contains_key(&key) {
                instance_order.push(key);
            }
            instances.entry(key).or_default().push((
                *id,
                power,
                module.special_power_template.clone(),
                sneak,
                module.reference_object.clone(),
            ));
        }
        if instances.is_empty() {
            return;
        }

        for key in instance_order {
            let Some(members) = instances.get(&key) else {
                continue;
            };
            let Some((caster, power, template_name, sneak, reference_object)) =
                members.iter().cloned().next()
            else {
                continue;
            };
            let cluster = matches!(
                power,
                crate::command_system::SpecialPowerType::ClusterMines
                    | crate::command_system::SpecialPowerType::NukeDrop
            );
            let location = if cluster {
                self.compute_cluster_mines_target(game_logic, enemy_player_id)
            } else {
                let mut radius = 50.0;
                let cursor = Self::radius_cursor_for_power(&power, &template_name);
                if cursor > radius {
                    radius = cursor;
                }
                self.compute_superweapon_target(game_logic, enemy_player_id, radius, !sneak)
            };
            let mut location = if let Some(location) = location {
                location
            } else {
                // C++ break at 4207 is unconditional once a ready module
                // is found: a failed target search ends this team
                // instance's attempt but never the outer instance loop.
                continue;
            };
            if sneak {
                let ref_template = reference_object
                    .as_deref()
                    .unwrap_or(crate::game_logic::GLA_SNEAK_TUNNEL_TEMPLATE);
                if let Some(legal) = self.calc_closest_construction_zone_location(
                    game_logic,
                    ref_template,
                    location,
                ) {
                    location = legal;
                } else {
                    continue;
                }
            }
            if location.length_squared() > 0.0 {
                game_logic.queue_command(crate::command_system::GameCommand {
                    command_type: crate::command_system::CommandType::DoSpecialPower {
                        power_type: power,
                        target: crate::command_system::PowerTarget::Location(location),
                    },
                    player_id: self.player_id,
                    command_id: 0,
                    timestamp: std::time::SystemTime::now(),
                    selected_units: vec![caster],
                    modifier_keys: crate::command_system::ModifierKeys::default(),
                });
                self.activity_count = self.activity_count.saturating_add(1);
            }
            // C++ break at 4207: one attempt per team instance with its
            // first ready module; the outer team-instance loops continue.
        }
    }

    /// C++ `Player::calcClosestConstructionZoneLocation`: seed
    /// `NO_OBJECT_OVERLAP`, then wiggle if the sneak pad is illegal.
    pub(super) fn calc_closest_construction_zone_location(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        template_name: &str,
        seed: Vec3,
    ) -> Option<Vec3> {
        let game_logic = &AiWorldView::new(game_logic);
        if game_logic.is_location_legal_to_build(self.player_id, seed, template_name) {
            return Some(seed);
        }
        const STEP: f32 = 20.0;
        for ring in 1..12 {
            let reach = STEP * ring as f32;
            for dx in [-1_i32, 0, 1] {
                for dz in [-1_i32, 0, 1] {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let candidate = Vec3::new(
                        seed.x + dx as f32 * reach,
                        seed.y,
                        seed.z + dz as f32 * reach,
                    );
                    if game_logic.is_location_legal_to_build(
                        self.player_id,
                        candidate,
                        template_name,
                    ) {
                        return Some(candidate);
                    }
                }
            }
        }
        None
    }

    /// Host residual of C++ `AIPlayer::computeSuperweaponTarget`.
    /// Ground plane is host XZ (C++ samples XY).
    pub(super) fn compute_superweapon_target(
        &mut self,
        world: &GameLogic,
        enemy_player_id: u32,
        weapon_radius: f32,
        target_military_units: bool,
    ) -> Option<Vec3> {
        let game_logic = &AiWorldView::new(world);
        let targets = self.strike_targets(game_logic, enemy_player_id, target_military_units);
        if targets.is_empty() {
            return None;
        }
        let radius = weapon_radius.max(1.0);
        let (mut min_x, mut min_z, mut max_x, mut max_z) =
            self.player_structure_bounds(game_logic, enemy_player_id);
        if min_x == 0.0 && min_z == 0.0 && max_x == 0.0 && max_z == 0.0 {
            let (lo, hi) = game_logic.world_bounds();
            min_x = lo.x;
            min_z = lo.z;
            max_x = hi.x;
            max_z = hi.z;
        }

        min_x += radius;
        max_x -= radius;
        if max_x < min_x {
            let mid = (max_x + min_x) * 0.5;
            min_x = mid;
            max_x = mid;
        }
        if max_z < min_z {
            let mid = (max_z + min_z) * 0.5;
            min_z = mid;
            max_z = mid;
        }

        let width = (max_x - min_x).max(0.0);
        let height = (max_z - min_z).max(0.0);
        let mut x_count = game_engine::base_type::real_to_int_ceil(width / radius) + 1;
        let mut z_count = game_engine::base_type::real_to_int_ceil(height / radius) + 1;
        if x_count > 10 {
            x_count = 10;
        }
        if z_count > 10 {
            z_count = 10;
        }
        if x_count < 1 {
            x_count = 1;
        }
        if z_count < 1 {
            z_count = 1;
        }

        // C++ consumes one GameLogicRandomValue(1, 4) from this world.
        let (x_delta, z_delta, x_start, z_start) = match world.logic_random.next_int(1, 4) {
            1 => (1_i32, 1_i32, 0_i32, 0_i32),
            2 => (-1, 1, x_count, 0),
            3 => (1, -1, 0, z_count),
            _ => (-1, -1, x_count, z_count),
        };

        let mut best_cash: i32 = -1;
        let mut best_pos = Vec3::new(min_x, 0.0, min_z);
        let mut x_index = x_start;
        for _ in 0..x_count {
            let mut z_index = z_start;
            for _ in 0..z_count {
                let pos = Vec3::new(
                    min_x + (width * x_index as f32) / x_count as f32,
                    0.0,
                    min_z + (height * z_index as f32) / z_count as f32,
                );
                let value = strike_value(&targets, pos, 2.0 * radius);
                if value > best_cash {
                    best_cash = value;
                    best_pos = pos;
                }
                z_index += z_delta;
            }
            x_index += x_delta;
        }

        // Search the whole footprint around the coarse winner on the XZ plane.
        let mut fine_best = best_pos;
        let mut fine_cash: i32 = -1;
        let mut fine_count = 0_i32;
        let spacing = radius / 10.0;
        for x in -5..=5 {
            for z in -5..=5 {
                let pos = best_pos + Vec3::new(x as f32 * spacing, 0.0, z as f32 * spacing);
                let value = strike_value(&targets, pos, radius);
                if value > fine_cash {
                    fine_cash = value;
                    fine_best = pos;
                    fine_count = 1;
                } else if value == fine_cash {
                    fine_best.x += pos.x;
                    fine_best.z += pos.z;
                    fine_count += 1;
                }
            }
        }
        if fine_count > 1 {
            fine_best.x /= fine_count as f32;
            fine_best.z /= fine_count as f32;
        }
        if fine_cash > -1 {
            // C++ AIPlayer.cpp:1254: lift final target onto terrain height.
            fine_best.y = game_logic.terrain_ground_height(fine_best);
            Some(fine_best)
        } else {
            None
        }
    }

    /// C++ `ScriptActions` radius: `max(50, power->getRadiusCursorRadius())`.
    pub(super) fn radius_cursor_for_power(
        power: &crate::command_system::SpecialPowerType,
        template_name: &str,
    ) -> f32 {
        use crate::command_system::SpecialPowerType as P;
        if let Some(radius) = generals_sim::special_power::fallback_radius_cursor(template_name) {
            return radius;
        }
        match power {
            P::ClusterMines | P::NukeDrop => 100.0,
            P::ScudStorm => 200.0,
            P::DaisyCutter | P::AirForceDaisyCutter => 170.0,
            P::NuclearMissile | P::NukeNeutronMissile | P::SuperweaponNeutronMissile => 210.0,
            P::EmpPulse => 200.0,
            P::SpySatellite => 300.0,
            P::SpyDrone => 250.0,
            P::Artillery => 125.0,
            P::CarpetBomb => 100.0,
            P::EarlyChinaCarpetBomb | P::NukeChinaCarpetBomb | P::AirForceCarpetBomb => 180.0,
            P::AnthraxBomb => 250.0,
            P::EmergencyRepair | P::EarlyEmergencyRepair => 100.0,
            P::GpsScrambler | P::StealthGpsScrambler => 100.0,
            P::Frenzy | P::EarlyFrenzy => 200.0,
            P::LeafletDrop | P::EarlyLeafletDrop => 110.0,
            _ => 0.0,
        }
    }
    /// C++ `AISkirmishPlayer::computeSuperweaponTarget` cluster-mines branch.
    pub(super) fn compute_cluster_mines_target(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
        enemy_player_id: u32,
    ) -> Option<Vec3> {
        let game_logic = &AiWorldView::new(game_logic);
        let start_index = game_logic
            .get_player(self.player_id)
            .map(|p| p.start_position.max(0))
            .unwrap_or(0);
        let mode = game_logic.logic_random_next_int(0, 2);
        let path_label = match mode {
            1 => format!("SkirmFlank{}", start_index + 1),
            2 => format!("SkirmBackdoor{}", start_index + 1),
            _ => format!("SkirmCenter{}", start_index + 1),
        };
        let goal = if let Some(waypoint) =
            game_logic.closest_waypoint_on_path_host(self.base_center, &path_label)
        {
            waypoint
        } else {
            // C++ falls back to enemy structure-bounds center when the labeled
            // path is missing.
            let (min_x, min_z, max_x, max_z) =
                self.player_structure_bounds(game_logic, enemy_player_id);
            if min_x == 0.0 && min_z == 0.0 && max_x == 0.0 && max_z == 0.0 {
                self.find_enemy_base_center(game_logic, enemy_player_id)
            } else {
                Vec3::new(
                    min_x + (max_x - min_x) * 0.5,
                    0.0,
                    min_z + (max_z - min_z) * 0.5,
                )
            }
        };
        let mut offset_x = goal.x - self.base_center.x;
        let mut offset_z = goal.z - self.base_center.z;
        let length = (offset_x * offset_x + offset_z * offset_z).sqrt();
        if length > 0.001 {
            offset_x /= length;
            offset_z /= length;
        }
        offset_x *= self.base_radius;
        offset_z *= self.base_radius;
        let mut target = Vec3::new(
            self.base_center.x + offset_x,
            0.0,
            self.base_center.z + offset_z,
        );
        target.y = game_logic.terrain_ground_height(target);
        Some(target)
    }

    /// C++ `AIPlayer::repairStructure` (`AIPlayer.cpp:2254-2280`).
    pub fn repair_structure(&mut self, game_logic: &GameLogic, structure_id: ObjectId) {
        self.repair_structure_in_view(game_logic, structure_id)
    }

    fn repair_structure_in_view(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
        structure_id: ObjectId,
    ) {
        let game_logic = &AiWorldView::new(game_logic);
        use generals_sim::object::BodyDamageType;
        let Some(structure) = game_logic.host_object(structure_id) else {
            return;
        };
        if matches!(structure.body_damage_state, BodyDamageType::Pristine)
            && structure.health.current + 0.01 >= structure.health.maximum
        {
            return;
        }
        self.queue_damaged_structure_repair(structure_id);
    }

    /// Queue a structure after its driving owner has observed a damaged body.
    pub(crate) fn queue_damaged_structure_repair(&mut self, structure_id: ObjectId) {
        if self.structures_to_repair.contains(&structure_id) {
            return;
        }
        if self.structures_to_repair.len() >= MAX_STRUCTURES_TO_REPAIR {
            return;
        }
        self.structures_to_repair.push(structure_id);
    }

    /// C++ `AISkirmishPlayer::checkBridges` (AISkirmishPlayer.cpp:694-711).
    ///
    /// Walk leftover `way->getNext()` hops. Live
    /// `clientSafeQuickDoesPathExist` continues; else leftover
    /// `findBrokenBridge` (then live destroyed-layer scan) → `repairStructure`
    /// → true. Does **not** enqueue every damaged span.
    pub fn check_bridges(
        &mut self,
        game_logic: &GameLogic,
        unit_id: ObjectId,
        start_waypoint_id: u32,
    ) -> bool {
        self.check_bridges_in_view(game_logic, unit_id, start_waypoint_id)
    }

    fn check_bridges_in_view(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
        unit_id: ObjectId,
        start_waypoint_id: u32,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        let Some(unit) = game_logic.host_object(unit_id) else {
            return false;
        };
        // C++: if (!ai) return false;
        if unit.is_kind_of(KindOf::Structure) || unit.is_kind_of(KindOf::Immobile) {
            return false;
        }
        let unit_pos = unit.get_position();
        let surfaces = if unit.locomotor_surfaces != 0 {
            unit.locomotor_surfaces
        } else {
            generals_sim::pathfinding::SURFACE_GROUND
        };
        let hop_targets = game_logic.owned_waypoint_hops(start_waypoint_id);

        for target in hop_targets {
            let hop = Vec3::new(target.x, target.z, target.y);
            // Player path: live zone connectivity. Leftover empty zones
            // would report true and skip a destroyed span.
            if game_logic.quick_path_exists(unit_pos, hop, surfaces) {
                continue;
            }
            if let Some(bridge_id) = game_logic.find_broken_bridge(unit_pos, hop) {
                self.repair_structure_in_view(game_logic, bridge_id);
                return true;
            }
        }
        false
    }

    /// C++ `AIPlayer::updateBridgeRepair` (`AIPlayer.cpp:2296-2384`).
    #[cfg(test)]
    pub(super) fn update_bridge_repair(&mut self, world: &mut GameLogic, now: f32) {
        if let Some(effect) = self.prepare_bridge_repair(world, now) {
            match effect {
                super::postmilitary_owner::BridgeRepairEffect::QueueDozer => {
                    self.queue_dozer(world, now);
                    self.dozer_queued_for_repair = true;
                }
                effect => {
                    let repairing = effect.execute(world, self.player_id);
                    if repairing {
                        self.dozer_is_repairing = true;
                    }
                }
            }
        }
    }

    pub(super) fn prepare_bridge_repair(
        &mut self,
        game_logic: &GameLogic,
        current_time: f32,
    ) -> Option<super::postmilitary_owner::BridgeRepairEffect> {
        use generals_sim::object::BodyDamageType;
        if self.structures_to_repair.is_empty() {
            return None;
        }
        let ordinary = self.ordinary_timing.is_some();
        if let Some(timing) = &mut self.ordinary_timing {
            // AIPlayer.cpp:2298–2304 visits every logic frame while work exists.
            timing.bridge_timer = timing.bridge_timer.wrapping_sub(1);
            if timing.bridge_timer > 0 {
                return None;
            }
            timing.bridge_timer = LOGIC_FRAMES_PER_SECOND as i32;
        } else if self.last_bridge_repair_time >= 0.0 && current_time - self.last_bridge_repair_time < 1.0 {
            return None;
        } else {
            self.last_bridge_repair_time = current_time;
        }

        while !self.structures_to_repair.is_empty() {
            let head = self.structures_to_repair[0];
            if game_logic.host_object(head).is_some_and(|o| ordinary || o.is_alive()) {
                break;
            }
            self.structures_to_repair.remove(0);
        }
        if self.structures_to_repair.is_empty() {
            return None;
        }
        let bridge_id = self.structures_to_repair[0];
        let Some(bridge) = game_logic.host_object(bridge_id) else {
            return None;
        };
        let bridge_pos = bridge.get_position();
        let bridge_pristine = matches!(bridge.body_damage_state, BodyDamageType::Pristine)
            && (ordinary || bridge.health.current + 0.01 >= bridge.health.maximum);

        if self.repair_dozer.is_none() {
            self.dozer_is_repairing = false;
            if self.dozer_queued_for_repair {
                return None;
            }
            if let Some(dozer_id) =
                Self::find_available_dozer(game_logic, self.player_id, bridge_pos, None)
            {
                self.repair_dozer = Some(dozer_id);
                if let Some(dozer) = game_logic.host_object(dozer_id) {
                    self.repair_dozer_origin = dozer.get_position();
                }
                return Some(super::postmilitary_owner::BridgeRepairEffect::Repair {
                    dozer: dozer_id,
                    bridge: bridge_id,
                });
            }
            return Some(super::postmilitary_owner::BridgeRepairEffect::QueueDozer);
        }

        let Some(dozer_id) = self.repair_dozer else {
            return None;
        };
        let Some(dozer) = game_logic
            .host_object(dozer_id)
            .filter(|dozer| ordinary || dozer.is_alive())
        else {
            self.repair_dozer = None;
            if let Some(timing) = &mut self.ordinary_timing {
                timing.bridge_timer = 0;
            }
            self.last_bridge_repair_time = -1.0;
            return None;
        };
        let dozer_idle = if ordinary {
            dozer.dozer_tasks.requests.iter().all(|task| task.target.is_none())
        } else {
            dozer.ai_state() == AIState::Idle
        };

        if self.dozer_is_repairing {
            if !dozer_idle {
                return None;
            }
            if bridge_pristine {
                self.structures_to_repair.remove(0);
                self.dozer_is_repairing = false;
                if self.structures_to_repair.is_empty() {
                    let use_base = if ordinary {
                        self.base_center_set
                    } else {
                        self.base_center.length_squared() > 0.0
                    };
                    let home = if use_base {
                        self.base_center
                    } else {
                        self.repair_dozer_origin
                    };
                    // Adjustment and the actual move run after restoring the owner.
                    return Some(super::postmilitary_owner::BridgeRepairEffect::Home {
                        dozer: dozer_id,
                        position: home,
                    });
                }
                if !ordinary {
                    return None;
                }
            }
        }

        Some(super::postmilitary_owner::BridgeRepairEffect::Repair {
            dozer: dozer_id,
            bridge: bridge_id,
        })
    }

    pub(super) fn player_structure_bounds(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        enemy_player_id: u32,
    ) -> (f32, f32, f32, f32) {
        let game_logic = &AiWorldView::new(game_logic);
        let mut any = false;
        let mut min_x = 0.0;
        let mut min_z = 0.0;
        let mut max_x = 0.0;
        let mut max_z = 0.0;
        for object in game_logic.host_objects().registered_values() {
            if !game_logic.object_owned_by_player(object, enemy_player_id)
                || !object.is_kind_of(KindOf::Structure)
                || !game_logic.can_see_enemy(self.player_id, object)
            {
                continue;
            }
            let p = object.get_position();
            if !any {
                min_x = p.x;
                max_x = p.x;
                min_z = p.z;
                max_z = p.z;
                any = true;
            } else {
                min_x = min_x.min(p.x);
                max_x = max_x.max(p.x);
                min_z = min_z.min(p.z);
                max_z = max_z.max(p.z);
            }
        }
        if any {
            (min_x, min_z, max_x, max_z)
        } else {
            (0.0, 0.0, 0.0, 0.0)
        }
    }

    #[cfg(test)]
    pub(super) fn player_superweapon_value(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        enemy_player_id: u32,
        center: Vec3,
        radius: f32,
        include_military_units: bool,
    ) -> i32 {
        let targets = self.strike_targets(&AiWorldView::new(game_logic), enemy_player_id, include_military_units);
        strike_value(&targets, center, radius)
    }

    fn strike_targets(
        &self,
        game_logic: &AiWorldView<'_>,
        enemy_player_id: u32,
        include_military_units: bool,
    ) -> Vec<StrikeTarget> {
        let mut targets = Vec::new();
        for object in game_logic.host_objects().registered_values() {
            if !game_logic.object_owned_by_player(object, enemy_player_id)
                || object.is_kind_of(KindOf::Projectile)
                || !game_logic.can_see_enemy(self.player_id, object)
            {
                continue;
            }
            let mut apply_neg = false;
            if !include_military_units {
                if object.is_kind_of(KindOf::FSBaseDefense)
                    || object.is_kind_of(KindOf::TechBaseDefense)
                {
                    apply_neg = true;
                } else if (object.is_kind_of(KindOf::Vehicle)
                    || object.is_kind_of(KindOf::Infantry))
                    && !object.is_kind_of(KindOf::Dozer)
                    && !object.is_kind_of(KindOf::Harvester)
                {
                    apply_neg = true;
                }
            } else if object.is_kind_of(KindOf::Aircraft) && object.is_significantly_above_terrain()
            {
                continue;
            }
            let mut value = game_logic.modified_build_cost_supplies(
                enemy_player_id,
                &object.thing().template.name,
                object.thing().template.build_cost.supplies,
            ) as f32;
            if object.is_kind_of(KindOf::CommandCenter) || object.is_kind_of(KindOf::FSSuperweapon)
            {
                if include_military_units {
                    value /= 10.0;
                } else {
                    value *= 5.0;
                }
            }
            targets.push(StrikeTarget {
                position: object.get_position(),
                value: if apply_neg { -5. * value } else { value },
            });
        }
        targets
    }

    /// Scout a known start or the opposite part of the playable map when
    /// nothing is visible. Never aim a march at an unseen expansion.
    pub(super) fn find_enemy_base_center(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        enemy_player_id: u32,
    ) -> Vec3 {
        let game_logic = &AiWorldView::new(game_logic);
        let mut center = Vec3::ZERO;
        let mut count = 0;
        let mut closest = None;
        let mut distance = (f32::INFINITY, u32::MAX);
        for object in game_logic.host_objects().registered_values() {
            let building = object.is_kind_of(KindOf::CommandCenter) || object.is_kind_of(KindOf::Structure);
            if !(building || object.is_mobile())
                || object.is_kind_of(KindOf::Projectile)
                || !game_logic.object_owned_by_player(object, enemy_player_id)
                || !game_logic.can_see_enemy(self.player_id, object)
            {
                continue;
            }
            if building {
                center += object.get_position();
                count += 1;
            } else {
                let delta = object.get_position() - self.base_center;
                let d = (delta.x * delta.x + delta.z * delta.z, object.id.0);
                if d < distance {
                    distance = d;
                    closest = Some(object.get_position());
                }
            }
        }
        if count > 0 {
            return center / count as f32;
        }
        if let Some(point) = closest.or_else(|| game_logic.player_start(enemy_player_id)) {
            return point;
        }
        let (lo, hi) = game_logic.world_bounds();
        let middle = (lo + hi) * 0.5;
        let far = |v, low, high, mid| if v <= mid { high } else { low };
        let corner = Vec3::new(
            far(self.base_center.x, lo.x, hi.x, middle.x),
            0.,
            far(self.base_center.z, lo.z, hi.z, middle.z),
        );
        let point = middle.lerp(corner, 0.75);
        point.with_y(game_logic.terrain_ground_height(point))
    }

    /// Update strategic phase based on game state
    pub(super) fn update_strategy_phase(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
        current_time: f32,
    ) {
        let game_logic = &AiWorldView::new(game_logic);
        let game_time = current_time; // Game time in seconds

        match game_time {
            t if t < 300.0 => self.current_strategy = AIStrategy::EarlyGame, // First 5 minutes
            t if t < 900.0 => self.current_strategy = AIStrategy::MidGame,   // 5-15 minutes
            _ => self.current_strategy = AIStrategy::LateGame,               // After 15 minutes
        }

        // Check for desperate situation
        if let Some(player) = game_logic.get_player(self.player_id) {
            if player.resources.supplies < 200 {
                self.current_strategy = AIStrategy::Desperate;
            }
        }
    }

    /// Update build phase based on progress
    pub(super) fn update_build_phase(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
        _current_time: f32,
    ) {
        let game_logic = &AiWorldView::new(game_logic);
        // Count constructed buildings
        let built_buildings = self.building_queue.iter().filter(|b| b.is_built).count();

        // Count military units
        let military_units = game_logic
            .host_objects()
            .registered()
            .filter(|(_, obj)| {
                game_logic.object_owned_by_player(obj, self.player_id) && obj.can_attack()
            })
            .count();

        self.build_phase = match (built_buildings, military_units) {
            (0..=2, _) => AIBuildPhase::BaseConstruction,
            (_, 0..=5) => AIBuildPhase::UnitProduction,
            (3..=5, _) => AIBuildPhase::Expansion,
            _ => AIBuildPhase::MassProduction,
        };
    }
}
