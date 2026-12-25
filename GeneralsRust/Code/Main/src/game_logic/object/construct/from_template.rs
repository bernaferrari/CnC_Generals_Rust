use super::*;

impl Object {
    pub fn new(template: impl Into<SharedTemplate>, id: ObjectId, team: Team) -> Self {
        Self::new_with_logic_frame(template, id, team, 0)
    }

    /// Validate authored construction data before creating any object state.
    pub fn try_new(
        template: impl Into<SharedTemplate>,
        id: ObjectId,
        team: Team,
    ) -> generals_sim::GameLogicResult<Self> {
        Self::try_new_with_logic_frame(template, id, team, 0)
    }

    /// Construct an Object with the authoritative logic frame used by C++
    /// `Weapon::Weapon` when it schedules each temporary weapon's
    /// `SuspendFXFrame`.  The legacy constructor remains frame-zero for
    /// command/test callers that do not own a GameLogic clock.
    pub fn new_with_logic_frame(
        template: impl Into<SharedTemplate>,
        id: ObjectId,
        team: Team,
        logic_frame: u32,
    ) -> Self {
        Self::try_new_with_logic_frame(template, id, team, logic_frame)
            .expect("Object construction requires a valid authored turret definition")
    }

    /// Checked variant for callers admitting authored or otherwise untrusted content.
    pub fn try_new_with_logic_frame(
        template: impl Into<SharedTemplate>,
        id: ObjectId,
        team: Team,
        logic_frame: u32,
    ) -> generals_sim::GameLogicResult<Self> {
        let template = template.into();
        if let Some(source) = &template.receiving_client_template {
            source.validate_turret_slots().map_err(|error| {
                generals_sim::GameLogicError::Configuration(format!(
                    "Object '{}' turret definition: {error}",
                    template.name
                ))
            })?;
        }
        Ok(Self::new_with_initial_status(
            template,
            id,
            team,
            logic_frame,
            ObjectStatus::default(),
        ))
    }

    /// C++ Object receives its initial status from ThingFactory. This keeps
    /// constructor-owned state available before any world onCreate callback;
    /// supplying UNDER_CONSTRUCTION does not imply a dozer's one-HP scaffold.
    pub(crate) fn new_with_initial_status(
        template: impl Into<SharedTemplate>,
        id: ObjectId,
        team: Team,
        logic_frame: u32,
        initial_status: ObjectStatus,
    ) -> Self {
        let template = template.into();
        let runtime = crate::game_logic::host_temporary_weapon_behavior::standalone_temporary_weapon_runtime(&template, logic_frame);
        Self::new_with_initial_status_and_temporary_weapons(
            template,
            id,
            team,
            logic_frame,
            initial_status,
            runtime,
            crate::game_logic::body_damage_rules::BodyDamagePolicy::StandaloneRetail,
        )
    }

    /// The receiving session supplies the already constructed private Weapons;
    /// this constructor never rebinds them or rediscovers their definition owner.
    pub(crate) fn new_with_initial_status_and_temporary_weapons(
        template: impl Into<SharedTemplate>,
        id: ObjectId,
        team: Team,
        logic_frame: u32,
        mut initial_status: ObjectStatus,
        temporary_weapon_runtime: generals_sim::weapon::temporary::TemporaryWeaponRuntimeBundle,
        body_damage_policy: crate::game_logic::body_damage_rules::BodyDamagePolicy,
    ) -> Self {
        let mut template = template.into();
        if template.selected_weapon_sets.is_none() {
            let base = [
                template.resolve_primary_weapon(logic_frame),
                template.resolve_secondary_weapon(logic_frame),
                template.resolve_tertiary_weapon(logic_frame),
            ];
            template.bind_selected_weapon_sets(base);
        }
        let initial_drawable_scale =
            crate::assets::mesh_asset_resolve::mesh_scale_from_template(&template);
        let template_name = template.name.clone();
        let authors_horde_update = template.horde_update.is_some();
        let inactive_body =
            template.body_kind == Some(crate::game_logic::thing::BodyKind::Inactive);
        let max_health = if inactive_body {
            0.0
        } else {
            template.max_health
        };
        // C++ ActiveBody ctor: current/prev/initial = INI InitialHealth; max = MaxHealth.
        let initial_health = if inactive_body {
            0.0
        } else {
            template.body_initial_health.unwrap_or(max_health)
        };
        initial_status.effectively_dead |= inactive_body;
        let (auto_acquire_idle_bits, forbid_player_commands) = template
            .receiving_client_template
            .as_ref()
            .and_then(|definition| definition.receiving_ai_policy())
            .unwrap_or((
                template.auto_acquire_enemies_when_idle,
                template.forbid_player_commands,
            ));
        let auto_acquire_when_idle = (auto_acquire_idle_bits
            & game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE)
            != 0;
        let mood_attack_check_rate = template
            .receiving_client_template
            .as_ref()
            .and_then(|definition| {
                definition
                    .receiving_ai_base_data()
                    .map(|data| data.mood_attack_check_rate())
            })
            .unwrap_or(template.mood_attack_check_rate);

        let locomotor_set_names = template.locomotor_set_names.clone();
        let cur_locomotor_name = template.locomotor_name.clone();
        let crusher_level = template.crusher_level;
        let crushable_level = template.crushable_level;
        let has_squish_collide =
            crate::game_logic::host_squish_collide::template_has_squish_collide(&template_name);
        // A normal player Enter requires a real Contain module.  Capture its
        // authored capacity before the template moves into `Thing`; do not
        // synthesize slots from the vehicle's footprint or selection radius.
        // Keep the older railed field as a snapshot compatibility bridge.
        let authored_transport_slots = if template.contain_module.kind.is_mobile_container()
            || template.contain_module.kind == crate::game_logic::ContainModuleKind::InternetHack
        {
            template.contain_module.slots
        } else {
            None
        }
        .or(template.railed_transport_slots)
        .unwrap_or(0);
        let authored_helix_contain = template.contain_module.is_helix_contain;
        let authored_passengers_allowed_to_fire =
            template.contain_module.passengers_allowed_to_fire;

        // Determine object type from template
        let object_type = if template.is_kind_of(KindOf::Infantry) {
            ObjectType::Infantry
        } else if template.is_kind_of(KindOf::Vehicle) {
            ObjectType::Vehicle
        } else if template.is_kind_of(KindOf::Aircraft) {
            ObjectType::Aircraft
        } else if template.is_kind_of(KindOf::Structure) {
            ObjectType::Building
        } else {
            ObjectType::Neutral
        };

        // C++ Object copies ThingTemplate::m_geometryInfo; pick radius is the
        // bounding circle (`Geometry.cpp:468-495`), not a KindOf table.
        let selection_radius = template.geometry_info.bounding_circle_radius();

        let mut building_data = if object_type == ObjectType::Building {
            let building_type = BuildingType::from_template_name(&template_name);
            Some(BuildingData::new(building_type))
        } else {
            None
        };

        // `GarrisonContain::ContainMax` is an authored containment interface,
        // not a building-name category.  HealContain uses the same ContainMax
        // body-count list (C++ OpenContain) so barracks/hospitals are enterable
        // without becoming GarrisonContain (garrison_contain_max stays None).
        let authored_garrison_capacity = if matches!(
            template.contain_module.kind,
            crate::game_logic::ContainModuleKind::Garrison
                | crate::game_logic::ContainModuleKind::Heal
        ) {
            template.contain_module.slots
        } else {
            None
        }
        .or(template.garrison_contain_max);
        if let (Some(building), Some(contain_max)) =
            (building_data.as_mut(), authored_garrison_capacity)
        {
            building.max_garrison = contain_max;
        }

        let special_power_cooldown = template.special_power_cooldown;
        let spawn_behavior = initial_spawn_behavior(&template);
        let subdual_damage_cap = template.subdual_damage_cap.max(0.0);
        let subdual_heal_rate_frames = template.subdual_heal_rate_frames;
        let subdual_heal_amount = template.subdual_heal_amount.max(0.0);
        let pitch_roll_yaw_factor =
            if template.pitch_roll_yaw_factor.is_finite() && template.pitch_roll_yaw_factor > 0.0 {
                template.pitch_roll_yaw_factor
            } else {
                2.0
            };
        let physics_mass = template.physics_mass.max(1.0e-4);
        let shock_resistance = template.shock_resistance.max(0.0);
        // C++ PhysicsBehaviorModuleData: authored positive-nonzero shock rotation scales.
        let shock_max_yaw = template.shock_max_yaw;
        let shock_max_pitch = template.shock_max_pitch;
        let shock_max_roll = template.shock_max_roll;
        let forward_friction = template.forward_friction;
        let lateral_friction = template.lateral_friction;
        let z_friction = template.z_friction;
        let aerodynamic_friction = template.aerodynamic_friction;
        let center_of_mass_offset = template.center_of_mass_offset;
        let kill_when_resting_on_ground = template.kill_when_resting_on_ground;
        let min_fall_speed_for_damage = if template.min_fall_speed_for_damage.is_finite()
            && template.min_fall_speed_for_damage > 0.0
        {
            template.min_fall_speed_for_damage
        } else {
            Self::height_to_fall_speed(40.0)
        };
        let fall_height_damage_factor = if template.fall_height_damage_factor.is_finite() {
            template.fall_height_damage_factor
        } else {
            1.0
        };
        let allow_collide_force = template.allow_collide_force;
        let allow_bouncing = template.allow_bouncing;

        let (mut power_provided, mut power_consumed) = building_data
            .as_ref()
            .map(|data| (data.power_output, data.power_requirement))
            .unwrap_or((0, 0));
        // C++ `EnergyProduction` is a parsed Object INI field.  In
        // particular, do not derive power use from a Particle/Scud/Nuke
        // basename: a spoofed structure with those words owns no power delta.
        if let Some(energy) = template.energy_production {
            let (p, c) =
                crate::game_logic::host_superweapon_kindof::apply_energy_production_to_power(
                    energy,
                );
            power_provided = p;
            power_consumed = c;
        } else if let Some(energy) =
            crate::game_logic::host_superweapon_kindof::superweapon_energy_production_for_template(
                &template_name,
            )
        {
            // Retail Object INI EnergyProduction residual for the Superweapon
            // link-key structures (PUC / Nuke drain 10, Scud Storm 0). Applied
            // when the live template carries no parsed energy so map-placed
            // and test-spawned SW structures still match retail team power.
            let (p, c) =
                crate::game_logic::host_superweapon_kindof::apply_energy_production_to_power(
                    energy,
                );
            power_provided = p;
            power_consumed = c;
        }

        let mut template = template;
        template.bind_weapon_set_create_policy();
        let tracker = template.weapon_tracker_bind();
        let dock_starting_boxes = template.dock_starting_boxes.unwrap_or(0);
        let vision_range = template.sight_range.max(0.0);
        let shroud_clearing_range = template.resolved_shroud_clearing_range().max(0.0);
        let locomotor_set_names = template.locomotor_set_names.clone();
        let locomotor_name = template.locomotor_name.clone();
        let turret = turret_spawn_for_thing_template(&template);
        let alt_turret = super::super::turret_spawn::turret_spawn_alt_for_thing_template(&template);
        let is_fs_fake = template.is_kind_of(crate::game_logic::KindOf::FSFake);

        let occlusion_delay_frames = template_occlusion_delay_frames(&template);
        let mut dozer_tasks = dozer_tasks::DozerTasks::default();
        if template
            .receiving_client_template
            .as_ref()
            .and_then(|source| source.dozer_ai_identity())
            .is_some()
        {
            dozer_tasks.finish_primary_reset(logic_frame);
        }
        let worker_ai_update = template
            .receiving_client_template
            .as_ref()
            .and_then(|definition| definition.dozer_ai_is_worker())
            .unwrap_or(false);
        let bone_fx_damage =
            crate::game_logic::host_bone_fx_damage::HostBoneFxDamageData::from_object_template(&template)
                .map(Box::new);
        Self {
            core: generals_sim::object::ObjectCore::new(template.is_kind_of(KindOf::Selectable)),
            thing: Thing::new(template),
            id,
            team,
            owner_player_id: None,
            team_instance_name: String::new(),
            team_instance_id: None,
            name: String::new(),
            debris_draw: None,
            loose: None,
            status: initial_status,

            eject_pilot_die_applied: false,
            model_condition_bits: 0,
            object_weather: 0,
            object_time: 0,

            radar_extension: Default::default(),
            production_doors: Default::default(),
            rebuild_hole: Default::default(),
            producer_id: None,
            builder_id: None,
            dozer_tasks,

            preferred_dock_id: None,
            supply_center_spawn_behavior_fired: false,
            supply_truck_state: SupplyTruckState::Idle,
            supply_truck_force_pending: false,
            supply_truck_next_dock_action_frame: 0,
            dock_active_docker: None,
            railed_transit: Default::default(),
            railed_dock: Default::default(),

            warehouse_boxes: dock_starting_boxes,
            carried_supply_boxes: 0,
            drawable_supply_boxes: dock_starting_boxes,
            drawable_supply_max_boxes: dock_starting_boxes,
            repair_dock_cache: Default::default(),

            highlander_body: false,
            upgrade_die: None,
            construction_complete_clear_frame: 0,
            sole_healing_benefactor: None,
            sole_healing_benefactor_expiration_frame: 0,
            idle_since_frame: 0,
            shock: generals_sim::shock::ShockPhysicsState::from_module_data(
                shock_resistance,
                shock_max_yaw,
                shock_max_pitch,
                shock_max_roll,
                allow_bouncing,
            ),
            locomotor_surfaces: 0,
            cell_is_cliff: false,
            cell_is_underwater: false,
            last_surface_sample: None,
            kill_when_resting_on_ground,
            physics_rules: crate::game_logic::physics_rules::default_host_physics_rules(),
            body_damage_policy,
            min_fall_speed_for_damage,
            fall_height_damage_factor,
            immune_to_falling_damage: false,
            bounce_land_events: 0,
            last_bounce_fall_dy: 0.0,
            bounce_sound_name: String::new(),
            last_bounce_volume: 0.0,
            bounce_audio_pending: 0,
            crusher_level,
            crushable_level,
            has_squish_collide,
            topple_data: None,
            structure_topple_data: None,
            structure_collapse_data: None,
            keep_object_die: None,
            wave_guide_data: None,
            fire_weapon_when_dead_fired: false,
            bone_fx_damage,
            poisoned_behavior: None,
            defection_helper: None,
            fire_weapon_power: None,
            temporary_weapon_runtime,
            transition_damage_fx: None,
            pending_transition_damage_fx: Vec::new(),
            fx_list_die: None,
            pending_death_fx: None,
            pending_death_audio: None,
            pending_death_audio_stop: false,
            create_object_die: None,
            pending_create_object_die_spawns: Vec::new(),
            create_object_die_transfer_damage: 0.0,
            create_object_die_transfer_subdual: 0.0,
            create_object_die_transfer_source: None,
            pending_instant_death_weapon: None,
            crush_die: None,
            native_die_runtime: Default::default(),
            native_lifecycle: None,
            lifetime_update: None,
            slow_death: None,
            height_die: None,
            fuel_air_gas_slow_death: None,
            missile_launcher_building: None,
            scud_storm_missile_flight: None,
            carpet_bomb_payload: false,
            cargo_delivery: None,
            artillery_barrage_shell: false,
            artillery_barrage_transport: None,
            a10_strike_missile: false,
            a10_strike_transport: None,
            leaflet_transport_target: None,
            leaflet_container: false,
            paradrop_transport_target: None,
            paradrop_parachute: false,
            parachute_attachments: None,
            daisy_cutter_bomb: false,
            anthrax_bomb_payload: false,
            sneak_tunnel_start: false,
            cluster_mines_bomb: false,
            emp_pulse_bomb: false,
            emp_pulse_spheroid: false,
            emp_pulse_spheroid_expires_frame: None,
            particle_trail_remnant: false,
            particle_trail_remnant_expires_frame: None,
            nuke_radiation_field: false,
            nuke_radiation_field_expires_frame: None,
            anthrax_toxin_field: false,
            anthrax_toxin_field_expires_frame: None,
            spectre_howitzer_shell: false,
            spectre_howitzer_shell_expires_frame: None,
            particle_orbital_laser: false,
            particle_orbital_laser_expires_frame: None,
            particle_connector_laser: false,
            particle_connector_laser_expires_frame: None,
            booby_trap_special: false,
            booby_trap_attached_to: None,
            countermeasure_flare: false,
            countermeasure_flare_expires_frame: None,
            angry_mob_member: false,
            mob_member_self_tasking: false,
            angry_mob_nexus_id: None,
            helix_napalm_bomb_projectile: false,
            aurora_bomb_projectile: false,
            aurora_bomb_aim: None,
            aurora_bomb_mission_id: None,
            inferno_fire_field: false,
            inferno_fire_field_upgraded: false,
            inferno_fire_field_expires_frame: None,
            inferno_fire_field_zone_id: None,
            return_to_base_requested: false,
            jet_ai: HostJetAi::default(),

            frenzy_invisible_marker: false,
            ambush_fade_in: false,
            gps_scrambler_marker: false,
            emergency_repair_marker: false,
            spy_satellite_ping: false,
            spy_satellite_ping_expires_frame: None,
            radar_van_ping: false,
            radar_van_ping_expires_frame: None,
            firewall_segment: false,
            firewall_segment_expires_frame: None,
            firewall_segment_wall_id: None,
            firewall_segment_dir: None,
            tensile_formation: None,
            fire_spread: None,
            base_regenerate: None,
            default_auto_heal: None,
            ambulance_auto_heal: None,

            animation_steering: None,
            float_update: None,
            prone_update: None,
            radius_decal_update: None,
            spectre_gunship_deployment: None,
            spectre_gunship_update: None,
            smart_bomb_target_homing: None,
            helicopter_slow_death: None,
            jet_slow_death: None,
            collision_interaction: Default::default(),
            allow_collide_force,
            can_path_through_units: false,
            ignore_collisions_until_frame: 0,
            is_blocked: false,
            is_blocked_and_stuck: false,
            retry_path: false,
            try_one_more_repath: false,
            cur_max_blocked_speed: 0.0,
            num_frames_blocked: 0,
            standstill: (glam::Vec3::ZERO, 0),
            bump_speed_limit: 999_999.0,
            locomotor_set_names,
            cur_locomotor_name,
            selected_locomotor_definition: None,
            is_panicking: false,
            physics_mass,
            contained_items_mass: 0.0,
            physics_accel: glam::Vec3::ZERO,
            physics_previous_accel: glam::Vec3::ZERO,
            motive_force_expires: 0,
            waiting_for_path: false,
            final_position: Default::default(),
            ignored_obstacle_id: None,
            pathfind_cur_cell: (-1, -1),
            pathfind_goal_cell: (-1, -1),
            pathfind_goal_layer: 1,
            pathfind_goal_on_ground: true,
            pending_quick_path_goal: false,
            movement_yield: Default::default(),
            physics_motion: generals_sim::physics_motion::PhysicsMotionState {
                original_allow_bounce: allow_bouncing,
                ..Default::default()
            },
            forward_friction,
            lateral_friction,
            z_friction,
            aerodynamic_friction,
            velocity_magnitude_cache: -1.0,
            center_of_mass_offset,
            pitch_roll_yaw_factor,
            is_braking: false,
            braking_factor: 1.0,
            braking: default_braking(),
            airborne_targeting_height: i32::MAX,
            physics_turning: PhysicsTurningType::TurnNone,
            loco_behavior_z: LocomotorBehaviorZ::NoZMotiveForce,
            loco_preferred_height: 0.0,
            loco_preferred_height_damping: 1.0,
            maintain_pos_valid: false,
            maintain_pos: None,
            loco_appearance: LocomotorAppearance::Other,
            min_turn_speed: 0.0,
            min_speed: 0.0,
            locomotor_goal_type: LocoGoalType::None,
            locomotor_goal_angle: 0.0,

            ultra_accurate: false,
            moving_backwards: false,
            doing_three_point_turn: false,
            no_slow_down_as_approaching_dest: false,
            path_extra_distance: 0.0,
            over_water: false,
            circling_radius: 0.0,
            precise_z_pos: false,
            allow_invalid_position: false,
            max_thrust_angle: 0.0,
            is_dozer: false,
            on_invalid_movement_terrain: false,
            turn_pivot_offset: 0.0,
            wander_width_factor: 0.0,
            wander_angle_offset: 0.0,
            wander_offset_increment: 0.0,
            wander_offset_increasing: true,
            downhill_only: false,
            is_climbing: false,
            donut_timer: u32::MAX,
            max_lift: 0.0,
            speed_limit_z: 999999.0,
            group_speed_factor: 1.0,
            desired_speed: 999_999.0,
            is_attack_path: false,
            is_exact_path: false,
            is_approach_path: false,
            is_safe_path: false,
            is_final_goal: false,
            requested_victim_id: None,
            horizontal_stepped_frame: None,
            ground_rebound_bias: 0.,
            safe_path_repulsor2: None,

            requested_destination: None,
            movement_goal_object: None,
            path_goal_position: None,
            pending_move: None,
            attack_move_retry_count: 0,
            attack_move_sleep_until: 0,
            completed_waypoint_labels: Vec::new(),
            completed_waypoint_id: None,
            pending_waypoint_labels: Vec::new(),
            pending_waypoint_id: None,
            path_timestamp: 0,
            queue_for_path_frame: 0,
            max_shots_to_fire: -1,
            worker_ai_update,
            move_loop_audio: None,
            ambient_audio: None,
            ambient_sound_enabled_from_script: true,
            active_body_ledger: generals_sim::object::active_body::ActiveBodyLedger::new(
                initial_health,
                max_health,
                if inactive_body {
                    generals_sim::object::BodyDamageType::Pristine
                } else {
                    body_damage_policy.classify(initial_health, max_health)
                },
                subdual_damage_cap,
                subdual_heal_rate_frames,
                subdual_heal_amount,
            ),
            movement: Movement::default(),
            experience: Experience::default(),
            experience_sink: None,
            experience_scalar: 1.0,
            weapon: None,
            secondary_weapon: None,
            tertiary_weapon: None,
            target: None,
            capture_channel: None,
            capture_flash_phase: 0.0,
            hacker_disable_channel: None,
            charge_plant_unpack_remaining_seconds: None,

            construction_percent: 1.0, // Fully constructed by default
            building_data: building_data.map(Box::new),
            production_exit_state: Default::default(),
            stored_resources: Resources::default(),
            power_provided,
            power_consumed,
            selection_flash: Default::default(),
            script_flash: Default::default(),

            dock_cancel_epoch: 0,
            unit_ai_runtime: generals_sim::object::ai::UnitAiState::with_auto_acquire(
                auto_acquire_when_idle,
            ),
            construction_power_admitted: false,
            object_type,
            template_name: template_name.clone(),
            target_location: None,
            crate_created: None,
            hijacker: Default::default(),
            drawable_hidden: false,

            armor_crate_upgrade: 0,

            force_attack: false,
            show_health_bar: true, // Show health bars by default
            selection_radius,
            ground_height: 0.0,
            ground_height_from_terrain: false,
            team_color: team.get_color(),
            occupants: Vec::new(),
            player_who_entered: None,

            max_transport: authored_transport_slots,
            passengers_allowed_to_fire: authored_passengers_allowed_to_fire,
            armed_riders_upgrade_weapon_set: false,
            weapon_condition_flags: 0,
            weapon_bonus_player_upgrade: false,
            armor_set_player_upgrade: false,
            armor_set_veteran: false,
            armor_set_elite: false,
            armor_set_hero: false,
            weapon_bonus_veteran: false,
            weapon_bonus_elite: false,
            weapon_bonus_hero: false,
            locomotor_upgrade: false,
            terrain_decal: generals_sim::terrain_decal::TerrainDecalState {
                decal_type: if is_fs_fake {
                    crate::game_logic::host_battlemaster::TERRAIN_DECAL_SHADOW_TEXTURE
                } else {
                    generals_sim::terrain_decal::TERRAIN_DECAL_NONE
                },
                opacity: if is_fs_fake { 1.0 } else { 0.0 },
                ..Default::default()
            },
            sub_object_visibility: crate::game_logic::host_battlemaster::leftover_horde_flag_visibility(
                authors_horde_update,
            ),
            special_power_completion: None,
            special_power_paused: std::collections::HashMap::new(),
            is_battle_bus_transport: false,
            battle_bus_body: None,
            armor_set_second_life: false,
            is_technical_transport: false,
            is_combat_cycle_transport: false,
            combat_cycle_rider: 0,
            rider_change: Default::default(),
            is_tunnel_network: false,
            cave_index: 0,
            cave_needs_build_complete: true,
            is_cave_contain: false,
            is_combat_chinook_transport: false,
            chinook_ai: None,
            contained_by: None,
            is_recruitable: true,
            cheer_timer: 0.0,
            prone_timer: 0.0,
            emoticon_name: String::new(),
            emoticon_frames_left: 0,
            custom_indicator_color: None,
            close_enough_dist: None,
            close_enough_dist_3d: false,
            is_surrendered: false,
            formation_id: 0,
            formation_offset: glam::Vec2::ZERO,
            overcharge_enabled: false,
            radar_upgrade_executed: Vec::new(),
            object_creation_upgrade_executed: Vec::new(),
            status_bits_upgrade_executed: Vec::new(),
            cost_modifier_upgrade_executed: Vec::new(),
            radar_upgrade_contributors: Vec::new(),
            pending_radar_disabled_edges: Vec::new(),
            active_weapon_slot: 0,
            weapon_lock_type: WeaponLockType::NotLocked,
            weapon_lock_slot: 0,
            weapon_fire_status: WeaponFireStatus::ReadyToFire,
            fire_sound_loop_until_frame: 0,
            fire_sound_loop_name: String::new(),
            weapon_instances: std::array::from_fn(|_| WeaponInstanceState::default()),
            pre_attack_target: None,
            pre_attack_ready_at: 0.0,
            consecutive_shot_target: None,
            consecutive_shots_at_target: 0,
            leech_range_active_primary: false,
            leech_range_active_secondary: false,
            leech_range_active_tertiary: false,
            last_fire_slot: 0,
            last_fire_damage: 0.0,
            last_fire_sim_time: 0.0,
            last_fire_frame: 0,
            fire_intent_count: 0,
            assist_clip_fire_commits: 0,
            last_weapon_discharge_sequence: 0,
            last_weapon_discharge_slot: 0,
            last_weapon_discharge_barrel: 0,
            last_weapon_discharge_frame: 0,
            visual_object_generation: 0,
            visual_draw_identity_token: std::sync::Arc::new(()),
            gait_sample: None,
            has_drawable: true,
            spawn_behavior,
            partition_namespace: Default::default(),
            visual_draw_state_revision: 1,
            native_pose_revision: 1,
            pending_weapon_visual_capture: None,
            pending_weapon_fire_commit: None,
            guard_radius: 0.0,
            guard_mode: GuardMode::Normal,

            frame_exit_not_busy: 0,
            exit_path_cursor: Default::default(),
            open_contain_rally_point: None,
            pathfind_layer: 1,
            containment_door: Default::default(),
            last_load_sound_frame: 0,
            last_unload_sound_frame: 0,

            applied_upgrades: HashSet::new(),
            completed_object_upgrades: HashSet::new(),
            special_power_ready: true,
            eva_superweapon_ready_pending: false,
            special_power_cooldown,
            special_power_cooldown_remaining: 0.0,
            special_power_cooldowns: HashMap::new(),
            authored_special_power_timers: HashMap::new(),
            authored_public_timer_registered: HashSet::new(),
            authored_public_timer_hidden_by_science: HashSet::new(),
            authored_superweapon_eva_ready_played: HashSet::new(),
            special_power_override_destination: None,
            special_power_override_type: None,
            mine_data: None,
            #[cfg(test)]
            fixture_assisted_targeting: None,
            detector: Default::default(),
            innate_stealth: false,
            stealth_update: Default::default(),
            stealth_update_awake: false,
            disguise_as_template: None,
            disguise_pending_template: None,
            disguise_pending_team: None,
            disguise_pending_player_id: None,
            disguise_as_team: None,
            disguise_as_player_id: None,
            vision_spies: Default::default(),
            weapon_bonus_enthusiastic: false,
            weapon_bonus_subliminal: false,
            weapon_bonus_garrisoned: false,
            weapon_bonus_horde: false,
            weapon_bonus_target_faerie_fire: false,
            weapon_bonus_nationalism: false,
            weapon_bonus_fanaticism: false,
            last_horde_refresh_frame: 0,
            horde_next_wake_frame: 0,
            horde_wake_initialized: false,
            horde_true_member: false,

            weapon_bonus_frenzy: false,
            weapon_bonus_frenzy_until_frame: 0,
            weapon_bonus_frenzy_level: 0,
            weapon_bonus_battle_plan_bombardment: false,
            weapon_bonus_battle_plan_hold_the_line: false,
            weapon_bonus_battle_plan_search_and_destroy: false,
            weapon_bonus_drone_spotting: false,
            weapon_bonus_solo: 0,
            is_receiving_difficulty_bonus: false,

            battle_plan_sight_scalar_applied: 1.0,
            body_damage_scalar: 1.0,

            continuous_fire_level: 0,
            continuous_fire_one_shots: tracker.continuous_fire_one_shots,
            continuous_fire_two_shots: tracker.continuous_fire_two_shots,
            continuous_fire_coast_frames: tracker.continuous_fire_coast_frames,
            auto_reload_when_idle_frames: tracker.auto_reload_when_idle_frames,
            frame_to_force_reload: 0,
            continuous_fire_coast_until_frame: 0,

            faerie_fire_until_frame: 0,
            is_humvee_transport: false,
            is_listening_outpost_transport: false,
            is_troop_crawler_transport: false,
            initial_transport_payload_created: false,
            assault_transport: None,
            deploy_style: None,
            slaved_update: None,
            command_button_hunt: None,
            last_command_source: crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI,
            attack_move_command_src: None,
            overlord_redirection_active: false,
            overlord_portable_occupant: None,
            is_helix_transport: authored_helix_contain,
            command_set_override: None,
            demo_suicided_detonating: false,
            turret_ai: super::super::turret_ai_state::TurretAiState {
                turret_angle_deg: turret.angle_deg,
                turret_pitch_deg: turret.pitch_deg,
                turret_idle_scan_next_frame: 0,
                turret_idle_scanning: false,
                turret_idle_scan_desired_angle_deg: 0.0,
                turret_idle_scan_index: 0,
                turret_holding: false,
                turret_hold_until_frame: 0,
                turret_idle_recentering: false,
                turret_mood_target: false,
                turret_target_id: None,
                turret_force_attacking: false,
                turret_enabled: turret.enabled,
                turret_turn_rate_rad: turret.turn_rate_rad,
                turret_substate: TurretSubState::Idle,
                turret_rotating: false,
                turret_natural_angle_deg: turret.natural_angle_deg,
                turret_natural_pitch_deg: turret.natural_pitch_deg,
                turret_recenter_frames: turret.recenter_frames,
            },
            turret_runtime: super::super::turret_runtime::HostTurretExtra::from_spawn(&turret),
            alt_turret_runtime: alt_turret
                .as_ref()
                .map(super::super::turret_runtime::HostTurretExtra::from_spawn).map(Box::new),
            alt_turret_ai: alt_turret
                .as_ref()
                .map(super::super::turret_ai_state::TurretAiState::from_spawn).map(Box::new),
            ai_attitude: 0, // HostAiAttitude::Normal
            repulsor_until_frame: 0,
            status_damage_tracked: String::new(),
            status_damage_heal_frame: 0,
            last_damage_source: None,
            last_damage_source_template: String::new(),
            last_damage_source_player_mask: 0,
            section_damage: [0.0; 4],
            slipping: false,
            crash_skid: None,
            deferred_destruction_credit: None,
            kill_score_phase: Default::default(),
            health_box_offset: [0.0, 0.0, 0.0],
            uses_inactive_body: false,
            inactive_body_die_called: false,
            next_mood_check_time: 0,
            randomly_offset_mood_check: false,
            idle_mood_reset_pending: true,
            mood_attack_check_rate,
            vision_range,
            shroud_clearing_range,
            shroud_range: 0.0,
            partition_cash_value: 0,
            partition_threat_value: 0,
            partition_last_affect: None,
            partition_last_affect_applied: false,

            auto_acquire_idle_bits,
            forbid_player_commands,

            attack_priority_set: None,
            camo_friendly_opacity: 1.0,
            camo_stealth_look: 0,
            pending_second_material_pass: None,
            drawable_fade_mode: 0,
            drawable_fade_start_frame: 0,
            drawable_fade_frames: 0,
            drawable_explicit_opacity: 1.0,
            drawable_instance_scale: initial_drawable_scale,
            drawable_tint_status: 0,
            drawable_prev_tint_status: 0,
            drawable_expiration_date: 0,
            drawable_loco_pitch: 0.0,
            drawable_loco_pitch_rate: 0.0,
            drawable_loco_roll: 0.0,
            drawable_loco_roll_rate: 0.0,
            drawable_loco_yaw: 0.0,
            drawable_loco_accel_pitch: 0.0,
            drawable_loco_accel_pitch_rate: 0.0,
            drawable_loco_accel_roll: 0.0,
            drawable_loco_accel_roll_rate: 0.0,
            drawable_overlay_icons: Vec::new(),
            // C++ Object.cpp:478-479: m_safeOcclusionFrame = frame + OcclusionDelay.
            safe_occlusion_frame: logic_frame.saturating_add(occlusion_delay_frames),
        }
    }
}
