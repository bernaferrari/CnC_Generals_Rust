// Component defaults used when constructing the owning type.

impl Default for TemplateClassification {
    fn default() -> Self {
        Self {
            legacy_traits: std::sync::OnceLock::new(),
            roles: Default::default(),
            physical_class: std::sync::OnceLock::new(),
            has_missile_launcher_behavior: None,
            has_point_defense_laser: None,
            has_propaganda_tower_behavior: None,
            static_frame_mask: None,
            static_live_frame_mask: 0,
            is_bridge_span_name: None,
            is_mobile_name_fallback: None,
        }
    }
}

impl Default for TemplateBody {
    fn default() -> Self {
        Self {
            max_health: 100.0,
            transition_damage_definition: None,
            body_kind: None,
            highlander_body: false,
            body_initial_health: None,
            body_definition_error: None,
            armor: 0.0,
            armor_sets: Vec::new(),
            armor_definitions: None,
            subdual_damage_cap: 0.0,
            subdual_heal_rate_frames: 0,
            subdual_heal_amount: 0.0,
        }
    }
}

impl Default for TemplateWeapons {
    fn default() -> Self {
        Self {
            selected_weapon_sets: None,
            mine_weapon_set_names: None,
            mine_weapon_set_shared: false,
            lock_weapon_slot: None,
            primary_weapon: None,
            primary_weapon_name: None,
            primary_weapon_explicitly_none: false,
            mine_clearing_primary_weapon: None,
            mine_clearing_primary_weapon_name: None,
            secondary_weapon: None,
            secondary_weapon_name: None,
            tertiary_weapon: None,
            tertiary_weapon_name: None,
            preferred_against: [Vec::new(), Vec::new(), Vec::new()],
            share_weapon_reload_time: false,
            auto_choose_masks: default_auto_choose_masks(),
            weapon_lock_shared_across_sets: false,
            primary_auto_choose_none: false,
            fire_weapon_when_damaged_behaviors: Vec::new(),
            fire_weapon_when_dead_behaviors: Vec::new(),
        }
    }
}

impl Default for TemplateVision {
    fn default() -> Self {
        Self {
            sight_range: 0.0,
            shroud_clearing_range: default_template_shroud_clearing_range(),
            shroud_reveal_to_all_range: default_template_shroud_reveal_to_all_range(),
            reveal_to_all: false,
            always_visible: false,
            radar_upgrade_rules: None,
            radar_extend_frames: None,
            radar_priority: 0,
        }
    }
}

impl Default for TemplateConstruction {
    fn default() -> Self {
        Self {
            build_cost: Resources::default(),
            build_time: 1.0,
            buildable_status: 0,
            command_set_name: String::new(),
            refund_value: 0,
            threat_value: 0,
            production_exit_metadata: None,
            max_simultaneous_link_key: None,
            max_simultaneous_determined_by_superweapon_restriction: false,
            max_simultaneous_of_type: 0,
            upgrade_cameo_names: Default::default(),
            production_prerequisites: Vec::new(),
            prerequisite_definitions: Default::default(),
            build_variations: Vec::new(),
        }
    }
}

impl Default for TemplateDocking {
    fn default() -> Self {
        Self {
            dock_kind: DockKind::None,
            dock_number_approach_positions: None,
            dock_temporary_stealth_frames: 0,
            dock_starting_boxes: None,
            repair_dock_frames_for_full_heal: None,
            dock_delete_when_empty: false,
            supply_truck_metadata: None,
            parking_place: None,
            flight_deck: None,
        }
    }
}

impl Default for TemplateAudio {
    fn default() -> Self {
        Self {
            supplies_depleted_voice: String::new(),
            voice_defect: None,
            voice_fear: None,
            sound_promoted: [None, None, None],
            wave_guide_audio: None,
            sound_move_start: None,
            sound_move_start_damaged: None,
            sound_move_loop: None,
            sound_move_loop_damaged: None,
            sound_ambient: None,
            sound_ambient_damaged: None,
            sound_ambient_really_damaged: None,
            sound_ambient_rubble: None,
        }
    }
}

impl Default for TemplateTransport {
    fn default() -> Self {
        Self {
            railed_transport_slots: None,
            railed_path_prefix_name: String::new(),
            contain_module: ContainModuleMetadata::default(),
            transport_slot_count: None,
            garrison_contain_max: None,
        }
    }
}

impl Default for TemplateAi {
    fn default() -> Self {
        Self {
            deploy_style_metadata: None,
            slaved_update_metadata: None,
            worker_ai_update: false,
            enter_guard: false,
            hijack_guard: false,
            auto_acquire_enemies_when_idle: 0,
            authored_ai_update_interface: None,
            forbid_player_commands: false,
            mood_attack_check_rate: crate::game_logic::object::default_mood_attack_check_rate(),
        }
    }
}

impl Default for TemplatePowers {
    fn default() -> Self {
        Self {
            hack_internet_ai_update: None,
            hacker_disable_building: None,
            charge_plant_abilities: Vec::new(),
            special_power_modules: Vec::new(),
            cash_hack_module: None,
            defector_detection_frames: None,
            leftover_sa_trigger_sound: None,
            special_power_cooldown: 10.0,
        }
    }
}

impl Default for TemplateCapture {
    fn default() -> Self {
        Self {
            capturable: false,
            immune_to_capture: false,
            power: CapturePowerKind::None,
            starts_paused: false,
            upgrade_trigger: None,
            start_ability_range: None,
            unpack_time_ms: None,
            preparation_time_ms: None,
            do_fx: false,
            pack_time_ms: None,
            pack_unpack_variation_factor: 0.0,
            unpack_sound: None,
            pack_sound: None,
            trigger_sound: None,
        }
    }
}

impl Default for TemplateVeterancy {
    fn default() -> Self {
        Self {
            experience_value: 0.0,
            experience_values: [0.0; 4],
            skill_point_values:
                [crate::game_logic::host_rank_ui::USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL; 4],
            veterancy_xp_thresholds: [60.0, 150.0, 300.0],
            is_trainable: false,
        }
    }
}

impl Default for TemplatePhysics {
    fn default() -> Self {
        Self {
            physics_mass: 1.0,
            shock_resistance: 0.0,
            shock_max_yaw: 0.05,
            shock_max_pitch: 0.025,
            shock_max_roll: 0.025,
            pitch_roll_yaw_factor: 2.0,
            forward_friction: 0.15,
            lateral_friction: 0.15,
            z_friction: 0.8,
            aerodynamic_friction: 0.0,
            center_of_mass_offset: 0.0,
            allow_bouncing: false,
            allow_collide_force: true,
            kill_when_resting_on_ground: false,
            min_fall_height_for_damage: Some(40.0),
            min_fall_speed_for_damage: default_template_min_fall_speed(),
            fall_height_damage_factor: 1.0,
            crusher_level: 0,
            crushable_level: 255,
        }
    }
}

impl Default for TemplateGeometry {
    fn default() -> Self {
        Self {
            fence_width: 0.0,
            fence_x_offset: 0.0,
            geometry_info: HostGeometryInfo::default(),
        }
    }
}
