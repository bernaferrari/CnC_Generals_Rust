//! Pre-admission factory validation, initial `Object` construction, and
//! template/residual module installation.

use super::*;

pub(super) struct PreparedFactoryActor {
    pub(super) id: ObjectId,
    pub(super) team: Team,
    pub(super) owner_player_id: Option<u32>,
    pub(super) activate_team: bool,
    pub(super) is_structure: bool,
    pub(super) counts_as_unit: bool,
    pub(super) starts_under_construction: bool,
    pub(super) player_template_veterancy: Option<crate::game_logic::VeterancyLevel>,
}

impl GameLogic {
    pub(super) fn validate_factory_template_and_team(
        &self,
        template: &ThingTemplate,
        template_name: &str,
        owner_player_id: Option<u32>,
        initial_team: Option<SpawnTeam<'_>>,
    ) -> generals_sim::GameLogicResult<()> {
        if Self::authored_spawn_behavior_template(template).is_some()
            && let Some(reason) = Self::unsupported_spawn_exit(template)
        {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Object '{template_name}': SpawnBehavior exit unsupported: {reason}"
            )));
        }
        if let Some(source) = &template.draw.receiving_client_template {
            source.validate_turret_slots().map_err(|error| {
                generals_sim::GameLogicError::Configuration(format!(
                    "Object '{template_name}' turret definition: {error}"
                ))
            })?;
        }
        if let Some(error) = &template.modules.native_lifecycle_error {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Object '{template_name}' native lifecycle: {error}"
            )));
        }
        if let Some(error) = &template.body.body_definition_error {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Object '{template_name}' Body definition: {error}"
            )));
        }
        if let Some(Err(error)) = &template.destruction.structure_topple_definition {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Object '{template_name}' structure topple: {error}"
            )));
        }
        if let Some(SpawnTeam {
            name, id: identity, ..
        }) = initial_team
        {
            self.with_exact_team_entry(
                identity,
                "constructor exact Team identity is missing",
                |selected| {
                    if selected.get_name().as_str() != name
                        || selected.get_controlling_player_id() != owner_player_id
                    {
                        return Err(generals_sim::GameLogicError::Configuration(
                            "constructor exact Team/controller does not match its receiving arguments"
                                .into(),
                        ));
                    }
                    Ok(())
                },
            )?;
        }
        Ok(())
    }

    pub(super) fn build_initial_host_object(
        &mut self,
        mut template: ThingTemplate,
        spawn: FactorySpawn<'_>,
    ) -> generals_sim::GameLogicResult<(Object, PreparedFactoryActor)> {
        let FactorySpawn {
            template_name,
            team,
            owner_player_id,
            creation_purpose,
            initial_team,
            ..
        } = spawn;
        // C++ Object::setTeam (Object.cpp806-814): semantic creation still
        // succeeds for a dead/observer controller, but its ACTUAL actor joins
        // the receiving neutral default Team. Snapshot field restoration does
        // not call this semantic factory and must not apply this rule.
        let neutral_redirect = owner_player_id
            .map(|owner| self.inactive_controller_neutral_team(owner))
            .transpose()?
            .flatten();
        let (team, owner_player_id, initial_team) = match neutral_redirect.as_ref() {
            Some(neutral) => (
                neutral.team,
                Some(neutral.owner),
                Some(SpawnTeam {
                    name: &neutral.name,
                    id: neutral.identity,
                    activate: initial_team.is_none_or(|team| team.activate),
                }),
            ),
            None => (team, owner_player_id, initial_team),
        };
        // C++ Object.cpp asks the controlling Player for the exact
        // `ProductionVeterancyLevel` while constructing every Object.
        // Resolve it before moving the ThingTemplate into Object so a
        // selected General's authored per-unit rank is independent of the
        // shared base Team.
        let player_template_veterancy = owner_player_id.and_then(|player_id| {
            self.player_template_production_veterancy(player_id, template_name)
        });
        let is_structure = template.is_kind_of(KindOf::Structure);
        let counts_as_unit = Self::template_counts_as_unit(&template);
        let id = self.allocate_object_id();
        self.validate_host_object_admission(id)?;
        // Instantiate the receiving immutable WeaponSet once, before
        // onCreate. Never replace an admitted local row with an ambient
        // catalog lookup; ordinary unbound templates still resolve here.
        if let Some(catalog) = self.rules.combat_rules.weapon_definitions.as_ref() {
            template.bind_receiving_weapon_sets(catalog);
        }
        let [weapon, secondary_weapon, tertiary_weapon] =
            if let Some(row) = template.instantiate_initial_weapon_row(self.timing.frame) {
                row
            } else {
                let row = [
                    template.resolve_primary_weapon(self.timing.frame),
                    template.resolve_secondary_weapon(self.timing.frame),
                    template.resolve_tertiary_weapon(self.timing.frame),
                ];
                template.bind_selected_weapon_sets(row.clone());
                row
            };
        let movement_stats = template
            .locomotion.locomotor_name
            .as_deref()
            .and_then(|name| self.resolve_receiving_movement(name));
        let loco_binding = template
            .locomotion.locomotor_name
            .as_deref()
            .and_then(|name| self.resolve_receiving_locomotor(name));
        // C++ AIUpdate ctor → chooseLocomotorSet(LOCOMOTORSET_NORMAL)
        // constructs a Locomotor for every member of the set in
        // declaration order (3 logic-stream draws each, AIUpdate.cpp
        // :813-827 → Locomotor.cpp:647-649) before the active pick.
        // Capture the member count/index before `template` moves into
        // the Object.
        let loco_set_member_count = template.locomotion.locomotor_set_names.len().max(1);
        let loco_set_active_index = if template.locomotion.locomotor_set_names.is_empty() {
            // Legacy fixture without an authored SET row: the active
            // binding is the set's only member.
            Some(0)
        } else {
            template.locomotion.locomotor_name.as_deref().and_then(|name| {
                template
                    .locomotion.locomotor_set_names
                    .iter()
                    .position(|member| member == name)
            })
        };
        // C++ Object.cpp:160-497 / onObjectCreated: create policy comes
        // from ThingTemplate INI (AutoChooseSources, FireOCLAfterWeaponCooldown).
        // Name residuals below are missing-INI fallbacks only.
        let primary_auto_choose_none = template.weapons.primary_auto_choose_none;
        let partition_cash = template.construction.build_cost.supplies;
        let partition_threat = u32::from(template.get_threat_value());
        let mut initial_status = ObjectStatus::default();
        if matches!(
            creation_purpose,
            FactoryCreationPurpose::OrdinaryConstruction | FactoryCreationPurpose::Reconstruction
        ) || (creation_purpose == FactoryCreationPurpose::InstantLineBuild && is_structure)
        {
            initial_status.under_construction = true;
        }
        initial_status.reconstructing = creation_purpose == FactoryCreationPurpose::Reconstruction;
        if let Some(catalog) = &self.rules.combat_rules.armor_definitions {
            template.body.armor_definitions = Some(std::sync::Arc::clone(catalog));
        }
        let temporary_weapons = self.temporary_weapon_runtime_for_template(&template, self.timing.frame);
        let mut object = Object::new_with_initial_status_and_temporary_weapons(
            template,
            id,
            team,
            self.timing.frame,
            initial_status,
            temporary_weapons,
            self.body_damage_policy(),
        );
        object.bind_native_lifecycle(
            self.timing.frame,
            &self.timing.logic_random,
            self.view.draw_effects.native_hulk_max_lifetime_override,
            self.rules.combat_rules.weapon_definitions.as_ref(),
        );
        object.bind_physics_rules(
            self.rules.combat_rules.physics_definitions.effective,
            self.rules.combat_rules.physics_definitions.base.gravity,
        );
        object.owner_player_id = owner_player_id;
        if let Some(SpawnTeam {
            name: team_name,
            id: team_id,
            ..
        }) = initial_team
        {
            object.identity.team_instance_name = team_name.to_owned();
            object.identity.team_instance_id = Some(team_id);
        }
        if object.identity.team_instance_name.is_empty() {
            object.identity.team_instance_name = self.default_host_team_instance_name(owner_player_id, team);
        }
        object.sensors.vision.partition_cash_value = partition_cash;
        object.sensors.vision.partition_threat_value = partition_threat;
        let starts_under_construction = object.status.under_construction;

        // Primary weapon from template when defined; kind-based fallback only as last resort.
        if let Some(weapon) = weapon {
            object.armament.weapon = Some(weapon);
        }
        // Secondary slot: fail-closed (only when template names/stats resolve).
        if let Some(secondary) = secondary_weapon {
            object.armament.secondary_weapon = Some(Box::new(secondary));
        }
        // Tertiary is a separate WeaponSet storage slot.  Conditional
        // templates may strip/rebind it below (for example Comanche pods),
        // but it must never overwrite SECONDARY on creation.
        if let Some(tertiary) = tertiary_weapon {
            object.armament.tertiary_weapon = Some(Box::new(tertiary));
        }

        if !object.thing().template.has_receiving_weapon_sets() {
            apply_missing_weapon_defaults(&mut object, primary_auto_choose_none);
        }

        // Locomotor catalog → host Movement + braking/wander/damaged.
        // Fail-closed: only when template sets locomotor_name and store resolves.
        if let Some(binding) = loco_binding {
            crate::game_logic::locomotor_bootstrap::apply_host_locomotor_facts(
                &mut object,
                &binding,
            );
            crate::game_logic::locomotor_bootstrap::seed_locomotor_set_wander_phase(
                &mut object,
                loco_set_member_count,
                loco_set_active_index.map(|index| (index, binding.wander_length_factor)),
            );
        } else if let Some(stats) = movement_stats {
            object.movement.max_speed = stats.max_speed;
            object.movement.acceleration = stats.acceleration;
            object.movement.turn_rate = stats.turn_rate;
        }

        let actor = PreparedFactoryActor {
            id,
            team,
            owner_player_id,
            activate_team: initial_team.is_none_or(|team| team.activate),
            is_structure,
            counts_as_unit,
            starts_under_construction,
            player_template_veterancy,
        };
        Ok((object, actor))
    }

    fn apply_object_min_veterancy(
        &mut self,
        object: &mut Object,
        level: crate::game_logic::VeterancyLevel,
    ) {
        let health_bonus = self.rules.combat_rules.veterancy_health_bonus;
        self.with_veterancy_feedback_and_locomotors(
            object,
            |object, audio, feedback, locomotors| {
                object.set_min_veterancy_level_with_health_bonus_table(
                    level,
                    &health_bonus,
                    audio,
                    feedback,
                    locomotors,
                )
            },
        );
    }

    pub(super) fn install_factory_object_modules(
        &mut self,
        object: &mut Object,
        template_name: &str,
        player_template_veterancy: Option<crate::game_logic::VeterancyLevel>,
    ) {
        if object.plays(crate::game_logic::Role::AngryMob) {
            object.template_mut().add_kind_of(KindOf::Selectable);
            object.template_mut().add_kind_of(KindOf::Infantry);
            object.template_mut().add_kind_of(KindOf::Attackable);
            object.template_mut().add_kind_of(KindOf::MobNexus);
            let need_loco = object.movement.max_speed
                < crate::game_logic::host_angry_mob::ANGRY_MOB_LOCOMOTOR_SPEED - 0.01;
            if need_loco {
                if let Some(binding) = self.resolve_receiving_locomotor(
                    crate::game_logic::locomotor_bootstrap::ANGRY_MOB_NEXUS_LOCOMOTOR,
                ) {
                    crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(
                        object, &binding,
                    );
                } else {
                    object.movement.max_speed =
                        crate::game_logic::host_angry_mob::ANGRY_MOB_LOCOMOTOR_SPEED;
                    object.movement.acceleration = 100.0;
                    object.movement.turn_rate = 500.0_f32.to_radians();
                }
            }
        }

        // Typed admission: a captured Object's declared mine module selects
        // and parameterizes the runtime (MinefieldBehavior.cpp:59-112 /
        // DemoTrapUpdate.cpp:46-87 / StickyBombUpdate.cpp:29-42 only
        // construct when authored).
        object.effects.mine_data = object
            .thing()
            .template
            .modules.receiving_object_definition
            .as_ref()
            .and_then(|definition| {
                crate::game_logic::host_mines::admitted_data_for_modules(
                    &definition.behavior_modules,
                    self.timing.frame,
                )
            }).map(Box::new);

        // Host residual: GLA Battle Bus TransportContain Slots=8 + passenger fire.
        if object.plays(crate::game_logic::Role::BattleBus) {
            object.install_battle_bus_transport();
        }
        // C++ HighlanderBody.cpp:33-34 is the authored Body module only;
        // no template-name peel.
        let highlander = object
            .thing()
            .template
            .modules.receiving_object_definition
            .as_ref()
            .is_some_and(|definition| {
                definition
                    .behavior_modules
                    .iter()
                    .any(|module| module.class_name.eq_ignore_ascii_case("HighlanderBody"))
            });
        if highlander {
            object.install_highlander_body();
        }
        object.install_deploy_style_if_needed();
        if let Some(data) = object.get_template().ai.slaved_update_metadata.as_ref() {
            let repairs = data.repair_rate > 0.0;
            object.squad.slaved_update = Some(Default::default());
            if repairs {
                object.model_condition_bits |=
                    game_engine::common::model_condition::ModelConditionFlags::PACKING.bits();
            }
        }
        object.install_tensile_formation_if_needed();
        if object.has_tensile_formation() {
            self.behavior.behavior_modules.tensile_formation_reg.record_install();
        }
        object.install_fire_spread_if_needed();
        object.install_base_regenerate_if_needed();
        if object.condition.healing.base_regenerate.is_some() {
            self.behavior.behavior_modules.base_regenerate_reg.record_install();
        }
        object.install_default_auto_heal_if_needed();
        object.install_animation_steering_if_needed();
        if object.display.collapse.animation_steering.is_some() {
            self.behavior.behavior_modules.animation_steering_reg.record_install();
        }
        object.install_authored_float_update();
        if object.display.collapse.float_update.is_some() {
            self.behavior.behavior_modules.float_update_reg.record_install();
        }
        object.install_authored_prone_update();
        if object.display.collapse.prone_update.is_some() {
            self.behavior.behavior_modules.prone_update_reg.record_install();
        }
        object.install_radius_decal_update_if_needed();
        if object.display.appearance.radius_decal_update.is_some() {
            self.behavior.behavior_modules.radius_decal_update_reg.record_install();
        }
        object.install_spectre_gunship_deployment_if_needed();
        if object.abilities.powers.spectre_gunship_deployment.is_some() {
            self.weapons.warheads.spectre_gunship_deployment_reg.record_install();
        }
        object.install_smart_bomb_target_homing_if_needed();
        if object.aircraft.flights.smart_bomb_target_homing.is_some() {
            self.weapons.warheads.smart_bomb_target_homing_reg.record_install();
        }
        // C++ ModuleFactory binds UpgradeDie from the Object's authored
        // module data (UpgradeDieModuleData::m_upgradeName); no name sniff.
        let authored_upgrade_die = object
            .thing()
            .template
            .modules.native_die_declarations
            .as_deref()
            .and_then(|declarations| {
                declarations
                    .iter()
                    .find_map(|declaration| match &declaration.kind {
                        crate::game_logic::native_die_definition::NativeDieKind::Upgrade {
                            upgrade_to_remove,
                        } => Some(upgrade_to_remove.clone()),
                        _ => None,
                    })
            });
        if let Some(up) = authored_upgrade_die {
            object.install_upgrade_die(up);
        }

        // Host residual: GLA Technical TransportContain Slots=5 (infantry passengers).
        // PRIMARY binds from the authored WeaponSet above (C++
        // WeaponSet::updateWeaponSet), not a template-name peel.
        // Fail-closed: not chassis reskin / PassengersAllowedToFire.
        if object.plays(crate::game_logic::Role::Technical) {
            object.install_technical_transport();
        }

        // China Battlemaster PRIMARY binds from the authored WeaponSet above (C++
        // WeaponSet::updateWeaponSet), not a template-name peel.
        // Uranium/horde/nationalism stay on refresh_battlemaster_weapon.

        // GLA Marauder PRIMARY binds from the authored WeaponSet above (C++
        // WeaponSet::updateWeaponSet), not a template-name peel.

        // C++ StealthDetectorUpdate is an authored module: every template
        // declaring it detects with its own data (StealthDetectorUpdate.cpp).
        object.install_authored_stealth_detector();
        // C++ StealthUpdate is an authored module too: its constructor
        // arms StealthDelay and InnateStealth CAN_STEALTH (StealthUpdate.cpp:107-147).
        object.construct_stealth_update(self.timing.frame, &mut self.view.session_view.client_random);

        // C++ TunnelContain: entrances share the player's TunnelTracker whose
        // capacity is GameData MaxTunnelCapacity (TunnelTracker.cpp:81-84).
        if object
            .thing()
            .template
            .transport.contain_module
            .kind
            .is_tunnel_contain()
        {
            let capacity = usize::try_from(self.economy.infrastructure.tunnel_network.capacity()).unwrap_or(0);
            object.install_tunnel_network(capacity);
        }

        if object
            .thing()
            .template
            .transport.contain_module
            .kind
            .is_cave_contain()
        {
            let cave_index = object.thing().template.transport.contain_module.cave_index;
            let capacity = usize::try_from(self.economy.infrastructure.cave_system.capacity()).unwrap_or(0);
            object.install_cave_contain(cave_index, capacity);
        }

        // Host residual: AirF Combat Chinook TransportContain Slots=8 + passenger fire.
        // Regular AmericaVehicleChinook: same slots + ChinookAI, no passenger fire.
        if crate::game_logic::host_combat_chinook::is_authored_combat_chinook(
            &object.thing().template,
        ) {
            object.install_combat_chinook_transport(self.timing.frame);
        } else if object.plays(crate::game_logic::Role::Chinook) {
            object.install_chinook_transport();
        }

        // Host residual: China Listening Outpost detect 300 + transport Slots=2 +
        // InnateStealth + ArmedRiders dummy. Fail-closed: not IR FX / multi-door.
        let is_listening_outpost_spawn =
            object.plays(crate::game_logic::Role::ListeningOutpost);
        if is_listening_outpost_spawn {
            object.install_listening_outpost_transport(self.timing.frame);
        }

        // Host residual: China Troop Crawler TransportContain Slots=8 +
        // StealthDetector (VisionRange 175) + TroopCrawlerAssault DEPLOY.
        // Fail-closed: not multi-exit-path / HealthRegen / wounded retrieve.
        let is_troop_crawler_spawn =
            object.plays(crate::game_logic::Role::TroopCrawler);
        if is_troop_crawler_spawn {
            object.install_troop_crawler_transport();
            // PRIMARY binds from the authored WeaponSet above (C++
            // WeaponSet::updateWeaponSet from ThingTemplate), not a
            // template-name host table.
            // VisionRange residual (175) for effective_detection_range fallback.
            object.template_mut().vision.sight_range = object
                .thing()
                .template
                .vision.sight_range
                .max(crate::game_logic::host_troop_crawler::TROOP_CRAWLER_VISION_RANGE);
        }

        // Host residual: America Humvee TransportContain Slots=5 + passenger fire.
        // Fail-closed: not multi-exit-path / drone ObjectCreationUpgrade matrix.
        if crate::game_logic::host_humvee::is_humvee_template(template_name) {
            object.install_humvee_transport();
        }
        object.adopt_authored_transport();
        // Humvee PRIMARY binds from the authored WeaponSet above (C++
        // WeaponSet::updateWeaponSet); no create-time name peel.

        // USA Avenger PRIMARY/SECONDARY bind from the authored WeaponSet
        // above (C++ WeaponSet::updateWeaponSet from ThingTemplate), not a
        // template-name host table.

        // Patriot PRIMARY/SECONDARY(assist)/TERTIARY(AA) bind from the authored
        // WeaponSet above (C++ WeaponSet::updateWeaponSet), no host override.

        // USA Crusader / Paladin (incl. Lazr_) PRIMARY binds from the
        // authored WeaponSet above (C++ WeaponSet::updateWeaponSet), not a
        // usa_tanks template-name peel.

        // USA Tomahawk PRIMARY binds from the authored WeaponSet above
        // (C++ WeaponSet::updateWeaponSet from ThingTemplate), not a
        // template-name host table.

        // America Fire Base PRIMARY howitzer binds from the authored
        // WeaponSet above (C++ WeaponSet::updateWeaponSet), not a
        // template-name peel. SPAWNS_ARE_THE_WEAPONS /
        // garrison HiveStructure matrix stays out of scope.

        // USA Stealth Fighter PRIMARY binds from the authored WeaponSet
        // above (C++ WeaponSet::updateWeaponSet from ThingTemplate), not a
        // template-name host table.

        // USA Comanche PRIMARY/SECONDARY bind from the authored WeaponSet
        // above (C++ WeaponSet::updateWeaponSet from ThingTemplate), not a
        // template-name host table.

        // Battle Drone PRIMARY binds from the authored WeaponSet above
        // (C++ WeaponSet::updateWeaponSet), not a template-name peel.

        // China Red Guard PRIMARY binds from the authored WeaponSet above
        // (C++ WeaponSet::updateWeaponSet), not a template-name peel.

        // China Tank Hunter PRIMARY binds from the authored WeaponSet above
        // (C++ WeaponSet::updateWeaponSet), not a template-name peel.

        // Colonel Burton PRIMARY binds from the authored WeaponSet above
        // (C++ WeaponSet::updateWeaponSet), not a template-name peel.
        // Knife residual stays at fire-time.

        // C++ VeterancyGainCreate.cpp:68-71 — IsPilot companion StartingLevel
        // still goes through ExperienceTracker::setMinVeterancyLevel (trainable
        // gate + onVeterancyLevelChanged health/weaponset). Direct level writes
        // leave HP/weapon at Rookie.
        if let Some(target) = object
            .thing()
            .template
            .destruction.veterancy_crate_collide
            .as_ref()
            .and_then(|metadata| metadata.pilot_starting_level())
            && object.is_trainable()
        {
            self.apply_object_min_veterancy(object, target);
        }

        if object.plays(crate::game_logic::Role::Worker)
            && object
                .thing()
                .template
                .modules.receiving_object_definition
                .is_none()
        {
            object.movement.max_speed =
                crate::game_logic::host_gla_worker::worker_speed(false);
        }

        // Host residual: USA Missile Defender PRIMARY missile + SECONDARY laser guided.
        // Laser is AutoChooseSources SECONDARY NONE (special-only).
        if object.plays(crate::game_logic::Role::MissileDefender) {
            // PRIMARY binds from the authored WeaponSet above (C++
            // WeaponSet::updateWeaponSet), not a template-name peel.
            use crate::game_logic::host_missile_defender::missile_defender_laser_guided_weapon;
            object.armament.secondary_weapon = Some(Box::new(missile_defender_laser_guided_weapon()));
            object.template_mut().apply_retail_button_only_auto_choose();
        }

        // Host residual: America Hellfire Drone AutoAcquire + HellfireMissileWeapon.
        // Weapon bound via weapon_bootstrap primary; no extra strip.
        // Auto-fire residual runs from update_combat when idle.

        if let Some(level) = player_template_veterancy {
            self.apply_object_min_veterancy(object, level);
        }

        // HordeUpdate ctor: UPDATE_SLEEP(GameLogicRandomValue(1, UpdateRate)).
        // The first wake is therefore staggered per object rather than every
        // horde scanning in lockstep on the spawn frame.
        if let Some(rules) = object.thing().template.upgrades.horde_update.as_ref() {
            let delay = self
                .timing.logic_random
                .next_int(1, rules.update_rate_frames.max(1) as i32)
                .max(1) as u32;
            object.armament.bonuses.last_horde_refresh_frame = self.timing.frame;
            object.armament.bonuses.horde_next_wake_frame = self.timing.frame.saturating_add(delay);
            object.armament.bonuses.horde_wake_initialized = false;
            object.armament.bonuses.horde_true_member = false;
        }

        object.ensure_transition_damage_fx();
        object.ensure_fx_list_die();
        object.ensure_create_object_die();
        object.ensure_lifetime_update_with_hulk_override(
            self.timing.frame,
            self.view.draw_effects.native_hulk_max_lifetime_override,
        );
        object.ensure_height_die(self.timing.frame);
        if object.sensors.detector.enabled {
            // C++ StealthDetectorUpdate ctor: UPDATE_SLEEP(GameLogicRandomValue(1, rate))
            // so detectors do not IR-ping / scan in lockstep on the spawn frame.
            object.apply_stealth_detector_ctor_stagger(self.timing.frame, &self.timing.logic_random);
        }
        if let Some(data) = object.thing().template.transport.contain_module.parachute.as_ref() {
            // GameLogicRandomValueReal returns immediately for a zero-width
            // interval, so a zero rate does not advance the logic stream.
            let pitch_max = data.pitch_rate_max;
            let roll_max = data.roll_rate_max;
            let pitch = self.timing.logic_random.next_real(-pitch_max, pitch_max);
            let roll = self.timing.logic_random.next_real(-roll_max, roll_max);
            object.aircraft.flights.parachute_attachments = Some(Default::default());
            object.set_status_parachuting(true);
            let chute = object.status.parachute_mut();
            chute.open = false;
            chute.start_height = 1e10;
            chute.pitch = 0.;
            chute.roll = 0.;
            chute.pitch_rate = pitch;
            chute.roll_rate = roll;
            object.set_drawable_hidden(true);
        }
    }
}

fn apply_missing_weapon_defaults(object: &mut Object, primary_auto_choose_none: bool) {
    // Strategy Center: AutoChooseSources=PRIMARY NONE is on the
    // template when Object INI loaded (C++ FactionBuilding.ini:6970).
    // resolve_primary_weapon already refuses kind-based Weapon::default.
    // Missing-INI fallback: hand-built FS_STRATEGY_CENTER fixtures
    // still strip the kind-default so Bombardment can re-equip.
    if !primary_auto_choose_none
        && (object.plays(crate::game_logic::Role::StrategyCenter)
            || object.is_kind_of(KindOf::FSStrategyCenter))
    {
        use crate::game_logic::host_strategy_center::STRATEGY_CENTER_GUN_DAMAGE;
        let is_gun = object.armament.weapon.as_ref().is_some_and(|w| {
            (w.damage - STRATEGY_CENTER_GUN_DAMAGE).abs() < 0.001
                && (w.range - 400.0).abs() < 0.001
        });
        if !is_gun {
            object.armament.weapon = None;
            object.armament.secondary_weapon = None;
        }
    }

    // Quad Cannon: Weapon.ini AntiGround/AntiAirborne already flow
    // through weapon_from_store. Force masks only when the store
    // left C++ defaults (missing-INI / unparsed anti-mask).
    if object.authors_quad_cannon_gun() {
        let store_missed_masks = object.armament.weapon.as_ref().is_some_and(|w| w.can_target_air)
            || object
                .armament.secondary_weapon
                .as_ref()
                .is_some_and(|w| w.can_target_ground);
        if store_missed_masks {
            if let Some(w) = object.armament.weapon.as_mut() {
                w.can_target_ground = true;
                w.can_target_air = false;
            }
            if let Some(w) = object.armament.secondary_weapon.as_deref_mut() {
                w.can_target_air = true;
                w.can_target_ground = false;
            }
        }
    }
}
