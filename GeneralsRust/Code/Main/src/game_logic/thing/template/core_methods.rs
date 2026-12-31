use super::*;

impl ThingTemplate {
    pub(crate) fn install_receiving_client_plan(
        &mut self,
        plan: std::sync::Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
    ) {
        if self.draw.receiving_client_template.as_ref().is_none_or(|current| {
            !Arc::ptr_eq(&current.definition, &plan)
        }) {
            self.draw.receiving_client_template = Some(ReceivingClientTemplate::new(plan));
        }
    }

    pub(crate) fn is_optimized_map_tree(&self) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;

        self.draw.receiving_client_template.as_ref().is_some_and(|typed| {
            typed
                .definition
                .template()
                .is_kind_of_mask(KindOfMask::OPTIMIZED_TREE.bits())
        })
    }

    pub(crate) fn is_authored_cash_generator(&self) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;

        self.draw.receiving_client_template.as_ref().is_some_and(|typed| {
            typed.definition.template().is_kind_of_mask(KindOfMask::CASH_GENERATOR.bits())
        })
    }

    pub(crate) fn is_map_shrubbery(&self) -> bool {
        self.is_kind_of(crate::game_logic::KindOf::Shrubbery)
    }

    pub(crate) fn placement_preview_facts(&self) -> Option<(f32, (f32, f32, bool))> {
        self.draw.receiving_client_template
            .as_ref()
            .map(ReceivingClientTemplate::placement_preview_facts)
    }

    /// C++ `ThingTemplate::getPlacementViewAngle` from the admitted definition.
    pub(crate) fn placement_view_angle(&self) -> Option<f32> {
        self.draw.receiving_client_template
            .as_ref()
            .map(|typed| typed.definition.template().get_placement_view_angle())
    }

    pub(crate) fn factory_exit_widths(&self) -> Option<(f32, f32)> {
        self.draw.receiving_client_template
            .as_ref()
            .map(ReceivingClientTemplate::factory_exit_widths)
    }

    /// StickyBombUpdate authored OffsetZ, projected once at admission.
    pub(crate) fn sticky_bomb_offset_z(&self) -> Option<f32> {
        self.draw.receiving_client_template
            .as_ref()
            .and_then(|template| template.sticky_bomb_offset_z)
    }

    pub(crate) fn particle_uplink_settings(
        &self,
    ) -> Option<generals_sim::special_power_strikes::ParticleUplinkSettings> {
        self.draw.receiving_client_template
            .as_ref()
            .and_then(ReceivingClientTemplate::particle_uplink_settings)
    }

    /// Whether QueueProductionExitUpdate runs before SpawnBehavior in the
    /// admitted behavior module list. Templates without a SpawnBehavior run
    /// their Queue update before production.
    pub(crate) fn queue_exit_precedes_spawn_behavior(&self) -> bool {
        if let Some(receiving) = self.draw.receiving_client_template.as_ref() {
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
        if let Some(definition) = self.modules.receiving_object_definition.as_deref() {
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
        if let Some(definition) = self.modules.receiving_object_definition.as_deref() {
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
        } else if self.construction.production_exit_metadata.is_some() {
            // Programmatic templates have no authored declaration list.
            return RallyPointExitOwner::Production;
        }

        if self.transport.contain_module.kind != ContainModuleKind::None {
            RallyPointExitOwner::OpenContain
        } else {
            RallyPointExitOwner::None
        }
    }

    /// Whether the exact admitted source marks this template as a bridge.
    pub(crate) fn receiving_bridge(&self) -> Option<bool> {
        if let Some(typed) = &self.draw.receiving_client_template {
            return Some(typed.is_bridge());
        }
        self.modules.receiving_object_definition.as_ref().map(|definition| {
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
        self.ai.authored_ai_update_interface
    }

    pub(crate) fn set_authored_ai_update_interface(&mut self, presence: Option<bool>) {
        self.ai.authored_ai_update_interface = presence;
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
            .classification.legacy_traits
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
        *self.classification.physical_class.get_or_init(|| {
            use generals_sim::material::{Material, SizeClass};
            (Material::classify_body(&self.name), SizeClass::classify(&self.name))
        })
    }

    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            classification: Default::default(),
            display_name: name.to_string(),
            kind_of: crate::game_logic::KindOfSet::new(),
            draw: Default::default(),
            body: Default::default(),
            modules: Default::default(),
            power_plant: Default::default(),
            weapons: Default::default(),
            vision: Default::default(),
            construction: Default::default(),
            model_name: None,
            asset_scale: default_asset_scale(),
            docking: Default::default(),
            audio: Default::default(),
            transport: Default::default(),
            stealth: Default::default(),
            ai: Default::default(),
            destruction: Default::default(),
            powers: Default::default(),
            capture: Default::default(),
            upgrades: Default::default(),
            veterancy: Default::default(),
            locomotion: Default::default(),
            physics: Default::default(),
            geometry: Default::default(),
            reskinned_from: None,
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
        if self.veterancy.experience_values.iter().any(|v| *v != 0.0) {
            self.veterancy.experience_values[idx]
        } else {
            self.veterancy.experience_value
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
        let value = self.veterancy.skill_point_values[idx];
        if value == crate::game_logic::host_rank_ui::USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL
        {
            self.experience_value_for_level(level) as i32
        } else {
            value
        }
    }

    pub fn charge_plant_ability_for_timed(&self) -> Option<&ChargePlantAbilityMetadata> {
        self.powers.charge_plant_abilities
            .iter()
            .find(|ability| ability.is_timed_charge_power())
    }

    pub fn charge_plant_ability_for_remote(&self) -> Option<&ChargePlantAbilityMetadata> {
        self.powers.charge_plant_abilities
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
        self.power_plant.overcharge_behavior.is_some()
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
        use crate::command_system::SpecialPowerType::{
            BattlePlanBombardment, BattlePlanHoldTheLine, BattlePlanSearchAndDestroy,
        };
        // The option selects the plan, but all three share the same source
        // module, pause count and recharge timer (ControlBarCommand.cpp:1417).
        let plan = matches!(
            power,
            BattlePlanBombardment | BattlePlanHoldTheLine | BattlePlanSearchAndDestroy
        );
        self.powers.special_power_modules.iter().find(|module| {
            module.command_power.as_ref() == Some(power)
                || (plan
                    && module
                        .special_power_template
                        .eq_ignore_ascii_case("SpecialAbilityChangeBattlePlans"))
        })
    }

    /// Whether this exact Object INI template participates in the C++
    /// `DeterminedBySuperweaponRestriction` link-key quota.
    #[inline]
    pub fn has_superweapon_restriction_link_key(&self) -> bool {
        self.construction.max_simultaneous_determined_by_superweapon_restriction
            && self
                .construction.max_simultaneous_link_key
                .as_deref()
                .is_some_and(|key| !key.trim().is_empty())
    }

    /// C++ `ThingTemplate::getMaxSimultaneousOfType`.
    #[inline]
    pub fn get_max_simultaneous_of_type(&self, superweapon_restriction: u32) -> u32 {
        if self.construction.max_simultaneous_determined_by_superweapon_restriction {
            superweapon_restriction
        } else {
            u32::from(self.construction.max_simultaneous_of_type)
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
                .construction.max_simultaneous_link_key
                .as_deref()
                .map(str::trim)
                .filter(|key| !key.is_empty()),
            self.construction.max_simultaneous_link_key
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
            self.destruction.create_crate_data.push(n.to_string());
        }
        self
    }

    #[inline]
    pub fn is_kind_of(&self, kind: KindOf) -> bool {
        self.kind_of.contains(&kind)
    }

    /// C++ Object ctor: `m_shroudClearingRange == -1` → `m_visionRange`.
    pub fn resolved_shroud_clearing_range(&self) -> f32 {
        if self.vision.shroud_clearing_range < 0.0 {
            self.vision.sight_range
        } else {
            self.vision.shroud_clearing_range
        }
    }

    pub fn add_kind_of(&mut self, kind: KindOf) -> &mut Self {
        self.kind_of.insert(kind);
        self
    }

    pub fn set_health(&mut self, health: f32) -> &mut Self {
        self.body.max_health = health;
        self
    }

    /// Author a `RebuildHoleExposeDie` HoleName / HoleMaxHealth pair.
    pub fn set_rebuild_hole_expose(&mut self, hole_name: &str, hole_max_health: f32) -> &mut Self {
        self.destruction.rebuild_hole_expose = Some(RebuildHoleExposeDieMetadata::authored(
            hole_name,
            hole_max_health,
        ));
        self
    }

    pub fn set_cost(&mut self, supplies: u32, power: i32) -> &mut Self {
        self.construction.build_cost = Resources { supplies, power };
        self
    }

    /// C++ `ThingTemplate::getThreatValue` reads this exact template version.
    /// Only explicit programmatic compatibility can consult the legacy factory.
    pub fn get_threat_value(&self) -> u16 {
        if let Some(receiving) = &self.draw.receiving_client_template {
            return receiving.threat_value();
        }
        template_threat_value(&self.name).unwrap_or(self.construction.threat_value)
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
        self.construction.prerequisite_definitions =
            super::super::build_prerequisites::PrerequisiteDefinitions::admit(&prereqs);
        self.construction.production_prerequisites = prereqs;
    }

    pub fn set_model(&mut self, model: &str) -> &mut Self {
        self.model_name = Some(model.to_string());
        self
    }
}

include!("core_methods_defaults.rs");
