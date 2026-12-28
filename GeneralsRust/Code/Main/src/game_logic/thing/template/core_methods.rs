use super::*;

impl ThingTemplate {
    pub(crate) fn install_receiving_client_plan(
        &mut self,
        plan: std::sync::Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
    ) {
        if self.receiving_client_template.as_ref().is_none_or(|current| {
            !Arc::ptr_eq(&current.definition, &plan)
        }) {
            self.receiving_client_template = Some(ReceivingClientTemplate::new(plan));
        }
    }

    pub(crate) fn is_optimized_map_tree(&self) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;

        self.receiving_client_template.as_ref().is_some_and(|typed| {
            typed
                .definition
                .template()
                .is_kind_of_mask(KindOfMask::OPTIMIZED_TREE.bits())
        })
    }

    pub(crate) fn is_authored_cash_generator(&self) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;

        self.receiving_client_template.as_ref().is_some_and(|typed| {
            typed.definition.template().is_kind_of_mask(KindOfMask::CASH_GENERATOR.bits())
        })
    }

    pub(crate) fn is_map_shrubbery(&self) -> bool {
        self.is_kind_of(crate::game_logic::KindOf::Shrubbery)
    }

    pub(crate) fn placement_preview_facts(&self) -> Option<(f32, (f32, f32, bool))> {
        self.receiving_client_template
            .as_ref()
            .map(ReceivingClientTemplate::placement_preview_facts)
    }

    /// C++ `ThingTemplate::getPlacementViewAngle` from the admitted definition.
    pub(crate) fn placement_view_angle(&self) -> Option<f32> {
        self.receiving_client_template
            .as_ref()
            .map(|typed| typed.definition.template().get_placement_view_angle())
    }

    pub(crate) fn factory_exit_widths(&self) -> Option<(f32, f32)> {
        self.receiving_client_template
            .as_ref()
            .map(ReceivingClientTemplate::factory_exit_widths)
    }

    /// StickyBombUpdate authored OffsetZ, projected once at admission.
    pub(crate) fn sticky_bomb_offset_z(&self) -> Option<f32> {
        self.receiving_client_template
            .as_ref()
            .and_then(|template| template.sticky_bomb_offset_z)
    }

    pub(crate) fn particle_uplink_settings(
        &self,
    ) -> Option<generals_sim::special_power_strikes::ParticleUplinkSettings> {
        self.receiving_client_template
            .as_ref()
            .and_then(ReceivingClientTemplate::particle_uplink_settings)
    }

    /// Whether QueueProductionExitUpdate runs before SpawnBehavior in the
    /// admitted behavior module list. Templates without a SpawnBehavior run
    /// their Queue update before production.
    pub(crate) fn queue_exit_precedes_spawn_behavior(&self) -> bool {
        if let Some(receiving) = self.receiving_client_template.as_ref() {
            for module in receiving.behavior_modules().iter() {
                let name = module.name.as_str();
                if name.eq_ignore_ascii_case("QueueProductionExitUpdate") {
                    return true;
                }
                if name.eq_ignore_ascii_case("SpawnBehavior") {
                    return false;
                }
            }
        }
        if let Some(definition) = self.receiving_object_definition.as_deref() {
            for module in &definition.behavior_modules {
                let name = module.class_name.as_str();
                if name.eq_ignore_ascii_case("QueueProductionExitUpdate") {
                    return true;
                }
                if name.eq_ignore_ascii_case("SpawnBehavior") {
                    return false;
                }
            }
        }
        true
    }

    /// C++ Object::getObjectExitInterface checks behavior modules in authored
    /// order before falling back to the OpenContain interface.
    pub(crate) fn rally_point_exit_owner(&self) -> RallyPointExitOwner {
        if let Some(definition) = self.receiving_object_definition.as_deref() {
            for module in &definition.behavior_modules {
                let class = module.class_name.as_str();
                if [
                    "QueueProductionExitUpdate",
                    "DefaultProductionExitUpdate",
                    "SupplyCenterProductionExitUpdate",
                ]
                .iter()
                .any(|name| class.eq_ignore_ascii_case(name))
                {
                    return RallyPointExitOwner::Production;
                }
                if class.eq_ignore_ascii_case("ParkingPlaceBehavior") {
                    return RallyPointExitOwner::Parking;
                }
                if ["SpawnPointProductionExitUpdate", "FlightDeckBehavior"]
                    .iter()
                    .any(|name| class.eq_ignore_ascii_case(name))
                {
                    return RallyPointExitOwner::OtherBehavior;
                }
            }
        } else if self.production_exit_metadata.is_some() {
            // Programmatic templates have no authored declaration list.
            return RallyPointExitOwner::Production;
        }

        if self.contain_module.kind != ContainModuleKind::None {
            RallyPointExitOwner::OpenContain
        } else {
            RallyPointExitOwner::None
        }
    }

    /// Whether the exact admitted source marks this template as a bridge.
    pub(crate) fn receiving_bridge(&self) -> Option<bool> {
        if let Some(typed) = &self.receiving_client_template {
            return Some(typed.is_bridge());
        }
        self.receiving_object_definition.as_ref().map(|definition| {
            definition
                .attributes
                .iter()
                .find_map(|(key, value)| key.eq_ignore_ascii_case("IsBridge").then_some(value))
                .is_some_and(|value| {
                    matches!(
                        value.trim().to_ascii_lowercase().as_str(),
                        "yes" | "true" | "1"
                    )
                })
        })
    }

    pub(crate) fn authored_ai_update_interface(&self) -> Option<bool> {
        self.authored_ai_update_interface
    }

    pub(crate) fn set_authored_ai_update_interface(&mut self, presence: Option<bool>) {
        self.authored_ai_update_interface = presence;
    }

    /// Fast inline string equality avoiding dynamic `DYLD-STUB$$memcmp` calls
    /// on short ASCII template names.
    #[inline]
    pub(crate) fn matches_name(&self, name: &str) -> bool {
        let a = self.name.as_bytes();
        let b = name.as_bytes();
        let len = a.len();
        if len != b.len() {
            return false;
        }
        if len >= 8 {
            let mut i = 0;
            let end = len - 8;
            while i < end {
                if a[i..i + 8] != b[i..i + 8] {
                    return false;
                }
                i += 8;
            }
            a[end..len] == b[end..len]
        } else {
            a == b
        }
    }

    /// Reuse compatibility checks for this exact source name. Renamed aliases
    /// use the effective Object name.
    #[inline]
    pub(crate) fn legacy_traits_for_name(&self, name: &str) -> Option<&LegacyTemplateTraits> {
        let traits = self
            .legacy_traits
            .get_or_init(|| LegacyTemplateTraits::from_name(&self.name));
        let a = traits.source_name.as_bytes();
        let b = name.as_bytes();
        let len = a.len();
        if len != b.len() {
            return None;
        }
        if len >= 8 {
            let mut i = 0;
            let end = len - 8;
            while i < end {
                if a[i..i + 8] != b[i..i + 8] {
                    return None;
                }
                i += 8;
            }
            if a[end..len] != b[end..len] {
                return None;
            }
            Some(traits)
        } else {
            (a == b).then_some(traits)
        }
    }

    /// Shared physical classification of this template's body.
    pub(crate) fn physical_class(
        &self,
    ) -> (generals_sim::material::Material, generals_sim::material::SizeClass) {
        *self.physical_class.get_or_init(|| {
            use generals_sim::material::{Material, SizeClass};
            (Material::classify_body(&self.name), SizeClass::classify(&self.name))
        })
    }

    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            legacy_traits: std::sync::OnceLock::new(),
            roles: Default::default(),
            physical_class: std::sync::OnceLock::new(),
            display_name: name.to_string(),
            kind_of: crate::game_logic::KindOfSet::new(),
            default_draw_without_fog_memory: false,
            has_particle_sys_bones: false,
            has_default_particle_sys_bones: false,
            particle_sys_bone_condition_mask: 0,
            has_origin_particle_sys_bones: false,
            has_missile_launcher_behavior: None,
            has_point_defense_laser: None,
            has_propaganda_tower_behavior: None,
            static_frame_mask: None,
            static_live_frame_mask: 0,
            is_bridge_span_name: None,
            is_mobile_name_fallback: None,
            max_health: 100.0,
            client_module_declarations: None,
            receiving_object_definition: None,
            turret_spawn_definition: None,
            receiving_client_template: None,
            power_plant_sabotage_rules: Default::default(),
            transition_damage_definition: None,
            body_kind: None,
            highlander_body: false,
            native_lifecycle_definitions: None,
            native_lifecycle_error: None,
            body_initial_health: None,
            body_definition_error: None,
            selected_weapon_sets: None,
            mine_weapon_set_names: None,
            mine_weapon_set_shared: false,
            armor: 0.0,
            sight_range: 0.0,
            shroud_clearing_range: default_template_shroud_clearing_range(),
            shroud_reveal_to_all_range: default_template_shroud_reveal_to_all_range(),
            reveal_to_all: false,
            always_visible: false,
            build_cost: Resources::default(),
            build_time: 1.0,
            buildable_status: 0,
            command_set_name: String::new(),
            refund_value: 0,
            threat_value: 0,
            model_name: None,
            authored_draw_modules: None,
            texture_name: None,
            asset_scale: default_asset_scale(),
            dock_kind: DockKind::None,
            dock_number_approach_positions: None,
            dock_temporary_stealth_frames: 0,
            dock_starting_boxes: None,
            repair_dock_frames_for_full_heal: None,
            dock_delete_when_empty: false,
            supply_truck_metadata: None,
            supplies_depleted_voice: String::new(),
            voice_defect: None,
            voice_fear: None,
            sound_promoted: [None, None, None],
            railed_transport_slots: None,
            railed_path_prefix_name: String::new(),

            contain_module: ContainModuleMetadata::default(),

            stealth_update: None,
            stealth_disguise_fx: None,
            stealth_disguise_reveal_fx: None,
            stealth_enemy_detection_eva: None,
            stealth_own_detection_eva: None,
            parking_place: None,
            flight_deck: None,
            deploy_style_metadata: None,
            slaved_update_metadata: None,
            production_exit_metadata: None,
            authored_structure_topple: false,
            structure_topple_definition: None,
            wave_guide_audio: None,
            authored_structure_collapse: false,
            veterancy_crate_collide: None,
            pilot_find_vehicle: None,
            eject_pilot_die: None,
            hijacker_parachute_name: None,
            rebuild_hole_expose: None,
            hack_internet_ai_update: None,
            hacker_disable_building: None,
            charge_plant_abilities: Vec::new(),
            special_power_modules: Vec::new(),
            cash_hack_module: None,
            defector_detection_frames: None,
            energy_production: None,
            max_simultaneous_link_key: None,
            max_simultaneous_determined_by_superweapon_restriction: false,
            max_simultaneous_of_type: 0,
            energy_bonus: None,
            overcharge_behavior: None,
            power_plant_update: None,
            transport_slot_count: None,
            capturable: false,
            immune_to_capture: false,
            garrison_contain_max: None,
            capture_power: CapturePowerKind::None,
            capture_starts_paused: false,
            capture_upgrade_trigger: None,
            stealth_upgrades: Vec::new(),
            horde_update: None,
            model_condition_upgrades: Vec::new(),
            sub_objects_upgrades: Vec::new(),
            worker_ai_update: false,
            capture_start_ability_range: None,
            capture_unpack_time_ms: None,
            capture_preparation_time_ms: None,
            capture_do_fx: false,
            capture_pack_time_ms: None,
            capture_pack_unpack_variation_factor: 0.0,
            capture_unpack_sound: None,
            capture_pack_sound: None,
            capture_trigger_sound: None,
            leftover_sa_trigger_sound: None,

            special_power_cooldown: 10.0,

            experience_value: 0.0,
            experience_values: [0.0; 4],
            skill_point_values:
                [crate::game_logic::host_rank_ui::USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL;
                    4],
            veterancy_xp_thresholds: [60.0, 150.0, 300.0],
            is_trainable: false,
            enter_guard: false,
            hijack_guard: false,
            veterancy_gain_creates: Vec::new(),
            radar_upgrade_rules: None,
            radar_extend_frames: None,
            native_die_declarations: None,
            authored_instant_death: None,
            authored_slow_death: None,
            grant_upgrade_creates: Vec::new(),
            lock_weapon_slot: None,
            has_preorder_create: false,
            has_special_power_create: false,
            has_supply_center_create: false,
            has_supply_warehouse_create: false,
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
            locomotor_name: None,
            locomotor_set_names: Vec::new(),
            authored_locomotor_sets: None,
            create_crate_data: Vec::new(),
            armor_sets: Vec::new(),
            armor_definitions: None,
            subdual_damage_cap: 0.0,
            subdual_heal_rate_frames: 0,
            subdual_heal_amount: 0.0,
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
            fence_width: 0.0,
            fence_x_offset: 0.0,
            shadow_size_x: 0.0,
            shadow_size_y: 0.0,
            shadow_type: 0,
            shadow_offset_x: 0.0,
            shadow_offset_y: 0.0,
            shadow_texture: None,

            radar_priority: 0,
            sound_move_start: None,
            sound_move_start_damaged: None,
            sound_move_loop: None,
            sound_move_loop_damaged: None,
            sound_ambient: None,
            sound_ambient_damaged: None,
            sound_ambient_really_damaged: None,
            sound_ambient_rubble: None,
            upgrade_cameo_names: Default::default(),

            geometry_info: HostGeometryInfo::default(),
            structure_rubble_height: 0,
            auto_acquire_enemies_when_idle: 0,
            authored_ai_update_interface: None,
            forbid_player_commands: false,
            mood_attack_check_rate: crate::game_logic::object::default_mood_attack_check_rate(),
            production_prerequisites: Vec::new(),
            prerequisite_definitions: Default::default(),
            reskinned_from: None,
            build_variations: Vec::new(),
        }
    }
    /// C++ `ThingTemplate::getExperienceValue(level)`. Uses the authored
    /// 4-int table when any token is non-zero; otherwise the single
    /// `experience_value` field (tests / unparsed templates).
    pub fn experience_value_for_level(&self, level: VeterancyLevel) -> f32 {
        let idx = match level {
            VeterancyLevel::Rookie => 0,
            VeterancyLevel::Veteran => 1,
            VeterancyLevel::Elite => 2,
            VeterancyLevel::Heroic => 3,
        };
        if self.experience_values.iter().any(|v| *v != 0.0) {
            self.experience_values[idx]
        } else {
            self.experience_value
        }
    }

    /// C++ `ThingTemplate::getSkillPointValue(level)`.
    pub fn skill_point_value_for_level(&self, level: VeterancyLevel) -> i32 {
        let idx = match level {
            VeterancyLevel::Rookie => 0,
            VeterancyLevel::Veteran => 1,
            VeterancyLevel::Elite => 2,
            VeterancyLevel::Heroic => 3,
        };
        let value = self.skill_point_values[idx];
        if value == crate::game_logic::host_rank_ui::USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL
        {
            self.experience_value_for_level(level) as i32
        } else {
            value
        }
    }

    pub fn charge_plant_ability_for_timed(&self) -> Option<&ChargePlantAbilityMetadata> {
        self.charge_plant_abilities
            .iter()
            .find(|ability| ability.is_timed_charge_power())
    }

    pub fn charge_plant_ability_for_remote(&self) -> Option<&ChargePlantAbilityMetadata> {
        self.charge_plant_abilities
            .iter()
            .find(|ability| ability.is_remote_charge_power())
    }

    /// Preserve finite authored C++ Scale values, including zero and reflection.
    /// Nonfinite values retain the prior value instead of entering a WGPU transform.
    pub fn set_asset_scale(&mut self, scale: f32) -> &mut Self {
        if scale.is_finite() {
            self.asset_scale = scale;
        }
        self
    }

    /// Whether this template crossed the typed authority boundary for an
    /// Overcharge command.  The behavior alone is authoritative: C++ permits
    /// an authored module when ThingTemplate::EnergyBonus retains its default
    /// zero.  The parser rejects malformed present bonus fields before this
    /// can return true.
    #[inline]
    pub fn supports_overcharge(&self) -> bool {
        self.overcharge_behavior.is_some()
    }

    /// C++ `Object::getSpecialPowerModule`-style lookup by the host command
    /// adapter.  The stored module record remains keyed by exact loaded
    /// template name/id; the enum comparison merely routes an already parsed
    /// command to the first matching source module in declaration order.
    #[inline]
    pub fn special_power_module_for_command(
        &self,
        power: &crate::command_system::SpecialPowerType,
    ) -> Option<&SpecialPowerModuleMetadata> {
        self.special_power_modules
            .iter()
            .find(|module| module.command_power.as_ref() == Some(power))
    }

    /// Whether this exact Object INI template participates in the C++
    /// `DeterminedBySuperweaponRestriction` link-key quota.
    #[inline]
    pub fn has_superweapon_restriction_link_key(&self) -> bool {
        self.max_simultaneous_determined_by_superweapon_restriction
            && self
                .max_simultaneous_link_key
                .as_deref()
                .is_some_and(|key| !key.trim().is_empty())
    }

    /// C++ `ThingTemplate::getMaxSimultaneousOfType`.
    #[inline]
    pub fn get_max_simultaneous_of_type(&self, superweapon_restriction: u32) -> u32 {
        if self.max_simultaneous_determined_by_superweapon_restriction {
            superweapon_restriction
        } else {
            u32::from(self.max_simultaneous_of_type)
        }
    }

    /// C++ `countExisting` template match: `isEquivalentTo` (name) or shared
    /// `MaxSimultaneousLinkKey`.
    #[inline]
    pub fn counts_toward_max_simultaneous_of(&self, wanted: &ThingTemplate) -> bool {
        if self.is_equivalent_to(wanted) {
            return true;
        }
        match (
            wanted
                .max_simultaneous_link_key
                .as_deref()
                .map(str::trim)
                .filter(|key| !key.is_empty()),
            self.max_simultaneous_link_key
                .as_deref()
                .map(str::trim)
                .filter(|key| !key.is_empty()),
        ) {
            (Some(wanted_key), Some(candidate_key))
                if wanted_key.eq_ignore_ascii_case(candidate_key) =>
            {
                true
            }
            _ => false,
        }
    }

    /// Attach host primary weapon stats (damage/range/reload) to this template.
    /// C++ CreateCrateDie CrateData residual append.
    pub fn add_create_crate_data(&mut self, crate_data_name: &str) -> &mut Self {
        let n = crate_data_name.trim();
        if !n.is_empty() {
            self.create_crate_data.push(n.to_string());
        }
        self
    }

    #[inline]
    #[inline]
    pub fn is_kind_of(&self, kind: KindOf) -> bool {
        self.kind_of.contains(&kind)
    }

    /// C++ Object ctor: `m_shroudClearingRange == -1` → `m_visionRange`.
    pub fn resolved_shroud_clearing_range(&self) -> f32 {
        if self.shroud_clearing_range < 0.0 {
            self.sight_range
        } else {
            self.shroud_clearing_range
        }
    }

    pub fn add_kind_of(&mut self, kind: KindOf) -> &mut Self {
        self.kind_of.insert(kind);
        self
    }

    pub fn set_health(&mut self, health: f32) -> &mut Self {
        self.max_health = health;
        self
    }

    /// Author a `RebuildHoleExposeDie` HoleName / HoleMaxHealth pair.
    pub fn set_rebuild_hole_expose(&mut self, hole_name: &str, hole_max_health: f32) -> &mut Self {
        self.rebuild_hole_expose = Some(RebuildHoleExposeDieMetadata::authored(
            hole_name,
            hole_max_health,
        ));
        self
    }

    pub fn set_cost(&mut self, supplies: u32, power: i32) -> &mut Self {
        self.build_cost = Resources { supplies, power };
        self
    }

    /// C++ `ThingTemplate::getThreatValue` reads this exact template version.
    /// Only explicit programmatic compatibility can consult the legacy factory.
    pub fn get_threat_value(&self) -> u16 {
        if let Some(receiving) = &self.receiving_client_template {
            return receiving.threat_value();
        }
        template_threat_value(&self.name).unwrap_or(self.threat_value)
    }

    /// C++ ControlBarCommand.cpp:1119-1121 / 1175-1177 — hide for humans.
    /// `ThingTemplate::getBuildable` consults GameLogic override first.
    /// C++ `ThingTemplate::parsePrerequisites` via leftover parse_prerequisites_block.
    pub fn parse_prerequisites_from_ini_lines(&mut self, lines: &[String]) {
        let mut scratch = game_engine::common::thing::thing_template::ThingTemplate::new();
        scratch.parse_prerequisites_block(lines);
        self.set_production_prerequisites(scratch.get_prereqs().to_vec());
    }

    /// Copy leftover-factory `m_prereqInfo` (already parsed + resolveNames).
    pub fn set_production_prerequisites(
        &mut self,
        prereqs: Vec<game_engine::common::rts::ProductionPrerequisite>,
    ) {
        self.prerequisite_definitions =
            super::super::build_prerequisites::PrerequisiteDefinitions::admit(&prereqs);
        self.production_prerequisites = prereqs;
    }

    pub fn set_model(&mut self, model: &str) -> &mut Self {
        self.model_name = Some(model.to_string());
        self
    }
}
