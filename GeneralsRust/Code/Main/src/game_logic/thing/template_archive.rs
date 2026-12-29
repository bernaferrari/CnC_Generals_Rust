// Keep the archived field names and order independent of runtime ownership.
generals_sim::flat_snapshot! {
    ThingTemplate, "ThingTemplate", {
        name: String => name,
        #[serde(skip)]
        legacy_traits: std::sync::OnceLock<LegacyTemplateTraits> => classification.legacy_traits,
        #[serde(skip)]
        roles: roles::Roles => classification.roles,
        #[serde(skip)]
        physical_class: std::sync::OnceLock<(generals_sim::material::Material, generals_sim::material::SizeClass)> => classification.physical_class,
        display_name: String => display_name,
        kind_of: crate::game_logic::KindOfSet => kind_of,
        #[serde(default)]
        default_draw_without_fog_memory: bool => draw.default_draw_without_fog_memory,
        #[serde(skip)]
        has_particle_sys_bones: bool => draw.has_particle_sys_bones,
        #[serde(skip)]
        has_default_particle_sys_bones: bool => draw.has_default_particle_sys_bones,
        #[serde(skip)]
        particle_sys_bone_condition_mask: u128 => draw.particle_sys_bone_condition_mask,
        #[serde(skip)]
        has_origin_particle_sys_bones: bool => draw.has_origin_particle_sys_bones,
        #[serde(skip)]
        has_missile_launcher_behavior: Option<bool> => classification.has_missile_launcher_behavior,
        #[serde(skip)]
        has_point_defense_laser: Option<bool> => classification.has_point_defense_laser,
        #[serde(skip)]
        has_propaganda_tower_behavior: Option<bool> => classification.has_propaganda_tower_behavior,
        #[serde(skip)]
        static_frame_mask: Option<u64> => classification.static_frame_mask,
        #[serde(skip)]
        static_live_frame_mask: u64 => classification.static_live_frame_mask,
        #[serde(skip)]
        is_bridge_span_name: Option<bool> => classification.is_bridge_span_name,
        #[serde(skip)]
        is_mobile_name_fallback: Option<bool> => classification.is_mobile_name_fallback,
        #[serde(skip)]
        client_module_declarations: Option<Box<[crate::assets::ClientModuleDeclaration]>> => draw.client_module_declarations,
        #[serde(skip)]
        receiving_object_definition: Option<std::sync::Arc<crate::assets::ObjectDefinition>> => modules.receiving_object_definition,
        #[serde(skip)]
        turret_spawn_definition: Option<Box<crate::game_logic::object::TurretSpawnSpec>> => modules.turret_spawn_definition,
        #[serde(skip)]
        receiving_client_template: Option<ReceivingClientTemplate> => draw.receiving_client_template,
        #[serde(skip)]
        power_plant_sabotage_rules: Box<[PowerPlantSabotageRule]> => power_plant.power_plant_sabotage_rules,
        #[serde(skip)]
        transition_damage_definition: Option<std::sync::Arc<crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxData>> => body.transition_damage_definition,
        #[serde(skip)]
        native_die_declarations: Option<Box<[crate::game_logic::native_die_definition::NativeDieDeclaration]>> => modules.native_die_declarations,
        max_health: f32 => body.max_health,
        #[serde(skip)]
        body_kind: Option<BodyKind> => body.body_kind,
        #[serde(skip)]
        highlander_body: bool => body.highlander_body,
        #[serde(skip)]
        native_lifecycle_definitions: Option<Box<[crate::game_logic::native_lifecycle_definition::NativeLifecycleDefinition]>> => modules.native_lifecycle_definitions,
        #[serde(skip)]
        native_lifecycle_error: Option<String> => modules.native_lifecycle_error,
        #[serde(skip)]
        body_initial_health: Option<f32> => body.body_initial_health,
        #[serde(skip)]
        body_definition_error: Option<String> => body.body_definition_error,
        #[serde(skip)]
        selected_weapon_sets: Option<crate::game_logic::object::selected_weapon_set::BoundWeaponSets> => weapons.selected_weapon_sets,
        #[serde(skip)]
        mine_weapon_set_names: Option<[Option<String>; 3]> => weapons.mine_weapon_set_names,
        #[serde(skip)]
        mine_weapon_set_shared: bool => weapons.mine_weapon_set_shared,
        armor: f32 => body.armor,
        #[serde(default)]
        sight_range: f32 => vision.sight_range,
        #[serde(default = "default_template_shroud_clearing_range")]
        shroud_clearing_range: f32 => vision.shroud_clearing_range,
        #[serde(default = "default_template_shroud_reveal_to_all_range")]
        shroud_reveal_to_all_range: f32 => vision.shroud_reveal_to_all_range,
        #[serde(default)]
        reveal_to_all: bool => vision.reveal_to_all,
        #[serde(default)]
        always_visible: bool => vision.always_visible,
        build_cost: Resources => construction.build_cost,
        build_time: f32 => construction.build_time,
        #[serde(default)]
        buildable_status: u32 => construction.buildable_status,
        command_set_name: String => construction.command_set_name,
        #[serde(default)]
        refund_value: u16 => construction.refund_value,
        #[serde(default)]
        threat_value: u16 => construction.threat_value,
        model_name: Option<String> => model_name,
        #[serde(skip)]
        authored_draw_modules: Option<std::sync::Arc<ReceivingDrawModels>> => draw.authored_draw_modules,
        texture_name: Option<String> => draw.texture_name,
        #[serde(default = "default_asset_scale")]
        asset_scale: f32 => asset_scale,
        #[serde(default)]
        dock_kind: DockKind => docking.dock_kind,
        #[serde(default)]
        dock_number_approach_positions: Option<i32> => docking.dock_number_approach_positions,
        dock_temporary_stealth_frames: u32 => docking.dock_temporary_stealth_frames,
        #[serde(default)]
        dock_starting_boxes: Option<i32> => docking.dock_starting_boxes,
        #[serde(skip)]
        repair_dock_frames_for_full_heal: Option<f32> => docking.repair_dock_frames_for_full_heal,
        #[serde(default)]
        dock_delete_when_empty: bool => docking.dock_delete_when_empty,
        #[serde(default)]
        supply_truck_metadata: Option<SupplyTruckMetadata> => docking.supply_truck_metadata,
        #[serde(default)]
        supplies_depleted_voice: String => audio.supplies_depleted_voice,
        #[serde(skip)]
        voice_defect: Option<String> => audio.voice_defect,
        #[serde(skip)]
        voice_fear: Option<String> => audio.voice_fear,
        #[serde(skip)]
        sound_promoted: [Option<String>; 3] => audio.sound_promoted,
        #[serde(default)]
        railed_transport_slots: Option<usize> => transport.railed_transport_slots,
        #[serde(default)]
        railed_path_prefix_name: String => transport.railed_path_prefix_name,
        #[serde(default)]
        contain_module: ContainModuleMetadata => transport.contain_module,
        #[serde(default)]
        stealth_update: Option<crate::game_logic::object::StealthUpdateData> => stealth.stealth_update,
        #[serde(default)]
        stealth_disguise_fx: Option<String> => stealth.stealth_disguise_fx,
        #[serde(default)]
        stealth_disguise_reveal_fx: Option<String> => stealth.stealth_disguise_reveal_fx,
        #[serde(default)]
        stealth_enemy_detection_eva: Option<String> => stealth.stealth_enemy_detection_eva,
        #[serde(default)]
        stealth_own_detection_eva: Option<String> => stealth.stealth_own_detection_eva,
        #[serde(default)]
        parking_place: Option<ParkingPlaceMetadata> => docking.parking_place,
        #[serde(default)]
        flight_deck: Option<FlightDeckMetadata> => docking.flight_deck,
        #[serde(default)]
        deploy_style_metadata: Option<DeployStyleMetadata> => ai.deploy_style_metadata,
        #[serde(default)]
        slaved_update_metadata: Option<crate::game_logic::host_slave_drones::SlavedUpdateMetadata> => ai.slaved_update_metadata,
        #[serde(default)]
        production_exit_metadata: Option<ProductionExitMetadata> => construction.production_exit_metadata,
        #[serde(default)]
        authored_structure_topple: bool => destruction.authored_structure_topple,
        #[serde(skip)]
        structure_topple_definition: Option<
                Result<
                    std::sync::Arc<
                        crate::game_logic::host_structure_topple::definition::StructureToppleDefinition,
                    >,
                    String,
                >,
            > => destruction.structure_topple_definition,
        #[serde(default)]
        wave_guide_audio: Option<crate::game_logic::host_wave_guide::WaveGuideAudioMetadata> => audio.wave_guide_audio,
        #[serde(default)]
        authored_structure_collapse: bool => destruction.authored_structure_collapse,
        #[serde(default)]
        veterancy_crate_collide: Option<VeterancyCrateCollideMetadata> => destruction.veterancy_crate_collide,
        #[serde(default)]
        pilot_find_vehicle: Option<PilotFindVehicleMetadata> => destruction.pilot_find_vehicle,
        #[serde(default)]
        eject_pilot_die: Option<EjectPilotDieMetadata> => destruction.eject_pilot_die,
        #[serde(default)]
        hijacker_parachute_name: Option<String> => destruction.hijacker_parachute_name,
        #[serde(default)]
        rebuild_hole_expose: Option<RebuildHoleExposeDieMetadata> => destruction.rebuild_hole_expose,
        #[serde(default)]
        hack_internet_ai_update: Option<HackInternetAIUpdateMetadata> => powers.hack_internet_ai_update,
        #[serde(default)]
        hacker_disable_building: Option<HackerDisableBuildingMetadata> => powers.hacker_disable_building,
        #[serde(default)]
        charge_plant_abilities: Vec<ChargePlantAbilityMetadata> => powers.charge_plant_abilities,
        #[serde(default)]
        special_power_modules: Vec<SpecialPowerModuleMetadata> => powers.special_power_modules,
        #[serde(default)]
        cash_hack_module: Option<CashHackModuleMetadata> => powers.cash_hack_module,
        #[serde(default)]
        defector_detection_frames: Option<u32> => powers.defector_detection_frames,
        #[serde(default)]
        energy_production: Option<i32> => power_plant.energy_production,
        #[serde(default)]
        max_simultaneous_link_key: Option<String> => construction.max_simultaneous_link_key,
        #[serde(default)]
        max_simultaneous_of_type: u16 => construction.max_simultaneous_of_type,
        #[serde(default)]
        max_simultaneous_determined_by_superweapon_restriction: bool => construction.max_simultaneous_determined_by_superweapon_restriction,
        #[serde(default)]
        energy_bonus: Option<i32> => power_plant.energy_bonus,
        #[serde(default)]
        overcharge_behavior: Option<OverchargeBehaviorMetadata> => power_plant.overcharge_behavior,
        #[serde(default)]
        power_plant_update: Option<PowerPlantUpdateMetadata> => power_plant.power_plant_update,
        #[serde(default)]
        transport_slot_count: Option<usize> => transport.transport_slot_count,
        #[serde(default)]
        capturable: bool => capture.capturable,
        #[serde(default)]
        immune_to_capture: bool => capture.immune_to_capture,
        #[serde(default)]
        garrison_contain_max: Option<usize> => transport.garrison_contain_max,
        #[serde(default)]
        capture_power: CapturePowerKind => capture.power,
        #[serde(default)]
        capture_starts_paused: bool => capture.starts_paused,
        #[serde(default)]
        capture_upgrade_trigger: Option<String> => capture.upgrade_trigger,
        #[serde(default)]
        worker_ai_update: bool => ai.worker_ai_update,
        #[serde(default)]
        stealth_upgrades: Vec<UpgradeMuxTriggers> => stealth.stealth_upgrades,
        #[serde(default)]
        horde_update: Option<HordeUpdateRules> => upgrades.horde_update,
        #[serde(default)]
        model_condition_upgrades: Vec<ModelConditionUpgradeRule> => upgrades.model_condition_upgrades,
        #[serde(default)]
        sub_objects_upgrades: Vec<SubObjectsUpgradeRule> => upgrades.sub_objects_upgrades,
        #[serde(default)]
        capture_start_ability_range: Option<f32> => capture.start_ability_range,
        #[serde(default)]
        capture_unpack_time_ms: Option<u32> => capture.unpack_time_ms,
        #[serde(default)]
        capture_preparation_time_ms: Option<u32> => capture.preparation_time_ms,
        #[serde(default)]
        capture_do_fx: bool => capture.do_fx,
        #[serde(default)]
        capture_pack_time_ms: Option<u32> => capture.pack_time_ms,
        #[serde(default)]
        capture_pack_unpack_variation_factor: f32 => capture.pack_unpack_variation_factor,
        #[serde(default)]
        capture_unpack_sound: Option<String> => capture.unpack_sound,
        #[serde(default)]
        capture_pack_sound: Option<String> => capture.pack_sound,
        #[serde(default)]
        capture_trigger_sound: Option<String> => capture.trigger_sound,
        #[serde(default)]
        leftover_sa_trigger_sound: Option<String> => powers.leftover_sa_trigger_sound,
        special_power_cooldown: f32 => powers.special_power_cooldown,
        experience_value: f32 => veterancy.experience_value,
        #[serde(default)]
        experience_values: [f32; 4] => veterancy.experience_values,
        #[serde(default = "default_template_skill_point_values")]
        skill_point_values: [i32; 4] => veterancy.skill_point_values,
        veterancy_xp_thresholds: [f32; 3] => veterancy.veterancy_xp_thresholds,
        #[serde(default)]
        is_trainable: bool => veterancy.is_trainable,
        #[serde(default)]
        enter_guard: bool => ai.enter_guard,
        #[serde(default)]
        hijack_guard: bool => ai.hijack_guard,
        #[serde(default)]
        veterancy_gain_creates: Vec<VeterancyGainCreateMetadata> => upgrades.veterancy_gain_creates,
        #[serde(default)]
        radar_upgrade_rules: Option<Vec<crate::game_logic::host_radar::RadarUpgradeRules>> => vision.radar_upgrade_rules,
        #[serde(default)]
        radar_extend_frames: Option<u32> => vision.radar_extend_frames,
        #[serde(default)]
        authored_instant_death: Option<Vec<crate::game_logic::host_instant_death::HostInstantDeathIni>> => destruction.authored_instant_death,
        #[serde(default)]
        authored_slow_death: Option<Vec<generals_sim::object::slow_death::HostSlowDeathIni>> => destruction.authored_slow_death,
        #[serde(default)]
        grant_upgrade_creates: Vec<GrantUpgradeCreateMetadata> => upgrades.grant_upgrade_creates,
        #[serde(default)]
        lock_weapon_slot: Option<u8> => weapons.lock_weapon_slot,
        #[serde(default)]
        has_preorder_create: bool => modules.has_preorder_create,
        #[serde(default)]
        has_special_power_create: bool => modules.has_special_power_create,
        #[serde(default)]
        has_supply_center_create: bool => modules.has_supply_center_create,
        #[serde(default)]
        has_supply_warehouse_create: bool => modules.has_supply_warehouse_create,
        primary_weapon: Option<Weapon> => weapons.primary_weapon,
        primary_weapon_name: Option<String> => weapons.primary_weapon_name,
        #[serde(default)]
        primary_weapon_explicitly_none: bool => weapons.primary_weapon_explicitly_none,
        #[serde(default)]
        mine_clearing_primary_weapon: Option<Weapon> => weapons.mine_clearing_primary_weapon,
        #[serde(default)]
        mine_clearing_primary_weapon_name: Option<String> => weapons.mine_clearing_primary_weapon_name,
        secondary_weapon: Option<Weapon> => weapons.secondary_weapon,
        secondary_weapon_name: Option<String> => weapons.secondary_weapon_name,
        #[serde(default)]
        tertiary_weapon: Option<Weapon> => weapons.tertiary_weapon,
        #[serde(default)]
        tertiary_weapon_name: Option<String> => weapons.tertiary_weapon_name,
        #[serde(default)]
        preferred_against: [Vec<KindOf>; 3] => weapons.preferred_against,
        #[serde(default)]
        share_weapon_reload_time: bool => weapons.share_weapon_reload_time,
        #[serde(default = "default_auto_choose_masks")]
        auto_choose_masks: [u32; 3] => weapons.auto_choose_masks,
        #[serde(default)]
        weapon_lock_shared_across_sets: bool => weapons.weapon_lock_shared_across_sets,
        #[serde(default)]
        primary_auto_choose_none: bool => weapons.primary_auto_choose_none,
        #[serde(default)]
        fire_weapon_when_damaged_behaviors: Vec<crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDamagedMetadata> => weapons.fire_weapon_when_damaged_behaviors,
        #[serde(default)]
        fire_weapon_when_dead_behaviors: Vec<crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadMetadata> => weapons.fire_weapon_when_dead_behaviors,
        locomotor_name: Option<String> => locomotion.locomotor_name,
        #[serde(default)]
        locomotor_set_names: Vec<String> => locomotion.locomotor_set_names,
        #[serde(default)]
        authored_locomotor_sets: Option<Vec<crate::game_logic::host_upgrade_module::AuthoredLocomotorSet>> => locomotion.authored_locomotor_sets,
        #[serde(default)]
        create_crate_data: Vec<String> => destruction.create_crate_data,
        #[serde(default)]
        armor_sets: Vec<HostArmorSet> => body.armor_sets,
        #[serde(skip)]
        armor_definitions: Option<std::sync::Arc<generals_sim::armor::ArmorDefinitions>> => body.armor_definitions,
        #[serde(default)]
        subdual_damage_cap: f32 => body.subdual_damage_cap,
        #[serde(default)]
        subdual_heal_rate_frames: u32 => body.subdual_heal_rate_frames,
        #[serde(default)]
        subdual_heal_amount: f32 => body.subdual_heal_amount,
        #[serde(default = "default_template_physics_mass")]
        physics_mass: f32 => physics.physics_mass,
        #[serde(default)]
        shock_resistance: f32 => physics.shock_resistance,
        #[serde(default = "default_template_shock_max_yaw")]
        shock_max_yaw: f32 => physics.shock_max_yaw,
        #[serde(default = "default_template_shock_max_pitch")]
        shock_max_pitch: f32 => physics.shock_max_pitch,
        #[serde(default = "default_template_shock_max_roll")]
        shock_max_roll: f32 => physics.shock_max_roll,
        #[serde(default = "default_template_pitch_roll_yaw_factor")]
        pitch_roll_yaw_factor: f32 => physics.pitch_roll_yaw_factor,
        #[serde(default = "default_template_forward_friction")]
        forward_friction: f32 => physics.forward_friction,
        #[serde(default = "default_template_lateral_friction")]
        lateral_friction: f32 => physics.lateral_friction,
        #[serde(default = "default_template_z_friction")]
        z_friction: f32 => physics.z_friction,
        #[serde(default)]
        aerodynamic_friction: f32 => physics.aerodynamic_friction,
        #[serde(default)]
        center_of_mass_offset: f32 => physics.center_of_mass_offset,
        #[serde(default)]
        allow_bouncing: bool => physics.allow_bouncing,
        #[serde(default = "default_template_allow_collide_force")]
        allow_collide_force: bool => physics.allow_collide_force,
        #[serde(default)]
        kill_when_resting_on_ground: bool => physics.kill_when_resting_on_ground,
        #[serde(skip, default = "default_template_min_fall_height")]
        min_fall_height_for_damage: Option<f32> => physics.min_fall_height_for_damage,
        #[serde(default = "default_template_min_fall_speed")]
        min_fall_speed_for_damage: f32 => physics.min_fall_speed_for_damage,
        #[serde(default = "default_template_fall_height_damage_factor")]
        fall_height_damage_factor: f32 => physics.fall_height_damage_factor,
        #[serde(default)]
        crusher_level: u8 => physics.crusher_level,
        #[serde(default = "default_template_crushable_level")]
        crushable_level: u8 => physics.crushable_level,
        #[serde(default)]
        fence_width: f32 => geometry.fence_width,
        #[serde(default)]
        fence_x_offset: f32 => geometry.fence_x_offset,
        #[serde(default)]
        shadow_size_x: f32 => draw.shadow_size_x,
        #[serde(default)]
        shadow_size_y: f32 => draw.shadow_size_y,
        #[serde(default)]
        shadow_type: u32 => draw.shadow_type,
        #[serde(default)]
        shadow_offset_x: f32 => draw.shadow_offset_x,
        #[serde(default)]
        shadow_offset_y: f32 => draw.shadow_offset_y,
        #[serde(default)]
        shadow_texture: Option<String> => draw.shadow_texture,
        #[serde(default)]
        radar_priority: u8 => vision.radar_priority,
        #[serde(default)]
        sound_move_start: Option<Box<str>> => audio.sound_move_start,
        #[serde(default)]
        sound_move_start_damaged: Option<Box<str>> => audio.sound_move_start_damaged,
        #[serde(default)]
        sound_move_loop: Option<Box<str>> => audio.sound_move_loop,
        #[serde(default)]
        sound_move_loop_damaged: Option<Box<str>> => audio.sound_move_loop_damaged,
        #[serde(default)]
        sound_ambient: Option<Box<str>> => audio.sound_ambient,
        #[serde(default)]
        sound_ambient_damaged: Option<Box<str>> => audio.sound_ambient_damaged,
        #[serde(default)]
        sound_ambient_really_damaged: Option<Box<str>> => audio.sound_ambient_really_damaged,
        #[serde(default)]
        sound_ambient_rubble: Option<Box<str>> => audio.sound_ambient_rubble,
        #[serde(default)]
        upgrade_cameo_names: std::sync::Arc<[String; 5]> => construction.upgrade_cameo_names,
        #[serde(default)]
        geometry_info: HostGeometryInfo => geometry.geometry_info,
        #[serde(default)]
        structure_rubble_height: u8 => destruction.structure_rubble_height,
        #[serde(default)]
        auto_acquire_enemies_when_idle: u32 => ai.auto_acquire_enemies_when_idle,
        #[serde(default)]
        authored_ai_update_interface: Option<bool> => ai.authored_ai_update_interface,
        #[serde(default)]
        forbid_player_commands: bool => ai.forbid_player_commands,
        #[serde(skip, default = "crate::game_logic::object::default_mood_attack_check_rate")]
        mood_attack_check_rate: u32 => ai.mood_attack_check_rate,
        #[serde(skip)]
        production_prerequisites: Vec<game_engine::common::rts::ProductionPrerequisite> => construction.production_prerequisites,
        #[serde(skip)]
        prerequisite_definitions: super::build_prerequisites::PrerequisiteDefinitions => construction.prerequisite_definitions,
        #[serde(default)]
        reskinned_from: Option<String> => reskinned_from,
        #[serde(default)]
        build_variations: Vec<String> => construction.build_variations,
    }
    |saved| Self {
        name: saved.name,
        classification: TemplateClassification {
            legacy_traits: saved.legacy_traits,
            roles: saved.roles,
            physical_class: saved.physical_class,
            has_missile_launcher_behavior: saved.has_missile_launcher_behavior,
            has_point_defense_laser: saved.has_point_defense_laser,
            has_propaganda_tower_behavior: saved.has_propaganda_tower_behavior,
            static_frame_mask: saved.static_frame_mask,
            static_live_frame_mask: saved.static_live_frame_mask,
            is_bridge_span_name: saved.is_bridge_span_name,
            is_mobile_name_fallback: saved.is_mobile_name_fallback,
        },
        display_name: saved.display_name,
        kind_of: saved.kind_of,
        draw: TemplateDraw {
            default_draw_without_fog_memory: saved.default_draw_without_fog_memory,
            has_particle_sys_bones: saved.has_particle_sys_bones,
            has_default_particle_sys_bones: saved.has_default_particle_sys_bones,
            particle_sys_bone_condition_mask: saved.particle_sys_bone_condition_mask,
            has_origin_particle_sys_bones: saved.has_origin_particle_sys_bones,
            client_module_declarations: saved.client_module_declarations,
            receiving_client_template: saved.receiving_client_template,
            authored_draw_modules: saved.authored_draw_modules,
            texture_name: saved.texture_name,
            shadow_size_x: saved.shadow_size_x,
            shadow_size_y: saved.shadow_size_y,
            shadow_type: saved.shadow_type,
            shadow_offset_x: saved.shadow_offset_x,
            shadow_offset_y: saved.shadow_offset_y,
            shadow_texture: saved.shadow_texture,
        },
        modules: TemplateModules {
            receiving_object_definition: saved.receiving_object_definition,
            turret_spawn_definition: saved.turret_spawn_definition,
            native_die_declarations: saved.native_die_declarations,
            native_lifecycle_definitions: saved.native_lifecycle_definitions,
            native_lifecycle_error: saved.native_lifecycle_error,
            has_preorder_create: saved.has_preorder_create,
            has_special_power_create: saved.has_special_power_create,
            has_supply_center_create: saved.has_supply_center_create,
            has_supply_warehouse_create: saved.has_supply_warehouse_create,
        },
        power_plant: PowerPlantRules {
            power_plant_sabotage_rules: saved.power_plant_sabotage_rules,
            energy_production: saved.energy_production,
            energy_bonus: saved.energy_bonus,
            overcharge_behavior: saved.overcharge_behavior,
            power_plant_update: saved.power_plant_update,
        },
        body: TemplateBody {
            transition_damage_definition: saved.transition_damage_definition,
            max_health: saved.max_health,
            body_kind: saved.body_kind,
            highlander_body: saved.highlander_body,
            body_initial_health: saved.body_initial_health,
            body_definition_error: saved.body_definition_error,
            armor: saved.armor,
            armor_sets: saved.armor_sets,
            armor_definitions: saved.armor_definitions,
            subdual_damage_cap: saved.subdual_damage_cap,
            subdual_heal_rate_frames: saved.subdual_heal_rate_frames,
            subdual_heal_amount: saved.subdual_heal_amount,
        },
        weapons: TemplateWeapons {
            selected_weapon_sets: saved.selected_weapon_sets,
            mine_weapon_set_names: saved.mine_weapon_set_names,
            mine_weapon_set_shared: saved.mine_weapon_set_shared,
            lock_weapon_slot: saved.lock_weapon_slot,
            primary_weapon: saved.primary_weapon,
            primary_weapon_name: saved.primary_weapon_name,
            primary_weapon_explicitly_none: saved.primary_weapon_explicitly_none,
            mine_clearing_primary_weapon: saved.mine_clearing_primary_weapon,
            mine_clearing_primary_weapon_name: saved.mine_clearing_primary_weapon_name,
            secondary_weapon: saved.secondary_weapon,
            secondary_weapon_name: saved.secondary_weapon_name,
            tertiary_weapon: saved.tertiary_weapon,
            tertiary_weapon_name: saved.tertiary_weapon_name,
            preferred_against: saved.preferred_against,
            share_weapon_reload_time: saved.share_weapon_reload_time,
            auto_choose_masks: saved.auto_choose_masks,
            weapon_lock_shared_across_sets: saved.weapon_lock_shared_across_sets,
            primary_auto_choose_none: saved.primary_auto_choose_none,
            fire_weapon_when_damaged_behaviors: saved.fire_weapon_when_damaged_behaviors,
            fire_weapon_when_dead_behaviors: saved.fire_weapon_when_dead_behaviors,
        },
        vision: TemplateVision {
            sight_range: saved.sight_range,
            shroud_clearing_range: saved.shroud_clearing_range,
            shroud_reveal_to_all_range: saved.shroud_reveal_to_all_range,
            reveal_to_all: saved.reveal_to_all,
            always_visible: saved.always_visible,
            radar_upgrade_rules: saved.radar_upgrade_rules,
            radar_extend_frames: saved.radar_extend_frames,
            radar_priority: saved.radar_priority,
        },
        construction: TemplateConstruction {
            build_cost: saved.build_cost,
            build_time: saved.build_time,
            buildable_status: saved.buildable_status,
            command_set_name: saved.command_set_name,
            refund_value: saved.refund_value,
            threat_value: saved.threat_value,
            production_exit_metadata: saved.production_exit_metadata,
            max_simultaneous_link_key: saved.max_simultaneous_link_key,
            max_simultaneous_of_type: saved.max_simultaneous_of_type,
            max_simultaneous_determined_by_superweapon_restriction: saved
                .max_simultaneous_determined_by_superweapon_restriction,
            upgrade_cameo_names: saved.upgrade_cameo_names,
            production_prerequisites: saved.production_prerequisites,
            prerequisite_definitions: saved.prerequisite_definitions,
            build_variations: saved.build_variations,
        },
        model_name: saved.model_name,
        asset_scale: saved.asset_scale,
        docking: TemplateDocking {
            dock_kind: saved.dock_kind,
            dock_number_approach_positions: saved.dock_number_approach_positions,
            dock_temporary_stealth_frames: saved.dock_temporary_stealth_frames,
            dock_starting_boxes: saved.dock_starting_boxes,
            repair_dock_frames_for_full_heal: saved.repair_dock_frames_for_full_heal,
            dock_delete_when_empty: saved.dock_delete_when_empty,
            supply_truck_metadata: saved.supply_truck_metadata,
            parking_place: saved.parking_place,
            flight_deck: saved.flight_deck,
        },
        audio: TemplateAudio {
            supplies_depleted_voice: saved.supplies_depleted_voice,
            voice_defect: saved.voice_defect,
            voice_fear: saved.voice_fear,
            sound_promoted: saved.sound_promoted,
            wave_guide_audio: saved.wave_guide_audio,
            sound_move_start: saved.sound_move_start,
            sound_move_start_damaged: saved.sound_move_start_damaged,
            sound_move_loop: saved.sound_move_loop,
            sound_move_loop_damaged: saved.sound_move_loop_damaged,
            sound_ambient: saved.sound_ambient,
            sound_ambient_damaged: saved.sound_ambient_damaged,
            sound_ambient_really_damaged: saved.sound_ambient_really_damaged,
            sound_ambient_rubble: saved.sound_ambient_rubble,
        },
        transport: TemplateTransport {
            railed_transport_slots: saved.railed_transport_slots,
            railed_path_prefix_name: saved.railed_path_prefix_name,
            contain_module: saved.contain_module,
            transport_slot_count: saved.transport_slot_count,
            garrison_contain_max: saved.garrison_contain_max,
        },
        stealth: TemplateStealth {
            stealth_update: saved.stealth_update,
            stealth_disguise_fx: saved.stealth_disguise_fx,
            stealth_disguise_reveal_fx: saved.stealth_disguise_reveal_fx,
            stealth_enemy_detection_eva: saved.stealth_enemy_detection_eva,
            stealth_own_detection_eva: saved.stealth_own_detection_eva,
            stealth_upgrades: saved.stealth_upgrades,
        },
        ai: TemplateAi {
            deploy_style_metadata: saved.deploy_style_metadata,
            slaved_update_metadata: saved.slaved_update_metadata,
            worker_ai_update: saved.worker_ai_update,
            enter_guard: saved.enter_guard,
            hijack_guard: saved.hijack_guard,
            auto_acquire_enemies_when_idle: saved.auto_acquire_enemies_when_idle,
            authored_ai_update_interface: saved.authored_ai_update_interface,
            forbid_player_commands: saved.forbid_player_commands,
            mood_attack_check_rate: saved.mood_attack_check_rate,
        },
        destruction: TemplateDestruction {
            authored_structure_topple: saved.authored_structure_topple,
            structure_topple_definition: saved.structure_topple_definition,
            authored_structure_collapse: saved.authored_structure_collapse,
            veterancy_crate_collide: saved.veterancy_crate_collide,
            pilot_find_vehicle: saved.pilot_find_vehicle,
            eject_pilot_die: saved.eject_pilot_die,
            hijacker_parachute_name: saved.hijacker_parachute_name,
            rebuild_hole_expose: saved.rebuild_hole_expose,
            authored_instant_death: saved.authored_instant_death,
            authored_slow_death: saved.authored_slow_death,
            create_crate_data: saved.create_crate_data,
            structure_rubble_height: saved.structure_rubble_height,
        },
        powers: TemplatePowers {
            hack_internet_ai_update: saved.hack_internet_ai_update,
            hacker_disable_building: saved.hacker_disable_building,
            charge_plant_abilities: saved.charge_plant_abilities,
            special_power_modules: saved.special_power_modules,
            cash_hack_module: saved.cash_hack_module,
            defector_detection_frames: saved.defector_detection_frames,
            leftover_sa_trigger_sound: saved.leftover_sa_trigger_sound,
            special_power_cooldown: saved.special_power_cooldown,
        },
        capture: TemplateCapture {
            capturable: saved.capturable,
            immune_to_capture: saved.immune_to_capture,
            power: saved.capture_power,
            starts_paused: saved.capture_starts_paused,
            upgrade_trigger: saved.capture_upgrade_trigger,
            start_ability_range: saved.capture_start_ability_range,
            unpack_time_ms: saved.capture_unpack_time_ms,
            preparation_time_ms: saved.capture_preparation_time_ms,
            do_fx: saved.capture_do_fx,
            pack_time_ms: saved.capture_pack_time_ms,
            pack_unpack_variation_factor: saved.capture_pack_unpack_variation_factor,
            unpack_sound: saved.capture_unpack_sound,
            pack_sound: saved.capture_pack_sound,
            trigger_sound: saved.capture_trigger_sound,
        },
        upgrades: TemplateUpgrades {
            horde_update: saved.horde_update,
            model_condition_upgrades: saved.model_condition_upgrades,
            sub_objects_upgrades: saved.sub_objects_upgrades,
            veterancy_gain_creates: saved.veterancy_gain_creates,
            grant_upgrade_creates: saved.grant_upgrade_creates,
        },
        veterancy: TemplateVeterancy {
            experience_value: saved.experience_value,
            experience_values: saved.experience_values,
            skill_point_values: saved.skill_point_values,
            veterancy_xp_thresholds: saved.veterancy_xp_thresholds,
            is_trainable: saved.is_trainable,
        },
        locomotion: TemplateLocomotion {
            locomotor_name: saved.locomotor_name,
            locomotor_set_names: saved.locomotor_set_names,
            authored_locomotor_sets: saved.authored_locomotor_sets,
        },
        physics: TemplatePhysics {
            physics_mass: saved.physics_mass,
            shock_resistance: saved.shock_resistance,
            shock_max_yaw: saved.shock_max_yaw,
            shock_max_pitch: saved.shock_max_pitch,
            shock_max_roll: saved.shock_max_roll,
            pitch_roll_yaw_factor: saved.pitch_roll_yaw_factor,
            forward_friction: saved.forward_friction,
            lateral_friction: saved.lateral_friction,
            z_friction: saved.z_friction,
            aerodynamic_friction: saved.aerodynamic_friction,
            center_of_mass_offset: saved.center_of_mass_offset,
            allow_bouncing: saved.allow_bouncing,
            allow_collide_force: saved.allow_collide_force,
            kill_when_resting_on_ground: saved.kill_when_resting_on_ground,
            min_fall_height_for_damage: saved.min_fall_height_for_damage,
            min_fall_speed_for_damage: saved.min_fall_speed_for_damage,
            fall_height_damage_factor: saved.fall_height_damage_factor,
            crusher_level: saved.crusher_level,
            crushable_level: saved.crushable_level,
        },
        geometry: TemplateGeometry {
            fence_width: saved.fence_width,
            fence_x_offset: saved.fence_x_offset,
            geometry_info: saved.geometry_info,
        },
        reskinned_from: saved.reskinned_from,
    }
}
