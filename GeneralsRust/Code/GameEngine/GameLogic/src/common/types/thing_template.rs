// Thing / Snapshot / ThingTemplate traits
//
// Split from `types.rs` for module-size parity.
// Observable behavior is unchanged.

// Coordinate helper functions

// Trait definitions for object system interfaces

/// Thing template interface trait
pub(crate) trait ThingTemplate: Any + AsAny + Send + Sync + std::fmt::Debug {
    fn get_name(&self) -> &AsciiString;

    /// Final override selected by C++ Object::Object before module/data reads.
    fn constructor_final_override(&self) -> Option<Arc<dyn ThingTemplate>> {
        None
    }
    fn get_template_geometry_info(&self) -> GeometryInfo;
    fn get_template_geometry_type(&self) -> Option<EngineGeometryType> {
        None
    }
    fn calc_vision_range(&self) -> Real;
    fn calc_shroud_clearing_range(&self) -> Real;
    fn is_kind_of(&self, kind: KindOf) -> bool;

    fn weapon_template_sets(&self) -> &[EngineWeaponTemplateSet] {
        &[]
    }
    /// C++ ThingTemplate::findArmorTemplateSet on this immutable definition.
    /// Adapters return the authored set directly; do not copy a second catalog.
    fn find_armor_template_set(&self, _flags: &ArmorSetBitFlags) -> Option<&ArmorTemplateSet> {
        None
    }
    fn get_build_cost(&self) -> Int {
        0
    }
    /// C++ ThingTemplate::getFenceWidth().
    fn get_fence_width(&self) -> Real {
        0.0
    }
    /// C++ `ThingTemplate::getShadowType` bits (`SHADOW_NONE` = 0).
    fn get_shadow_type_bits(&self) -> u32 {
        0
    }
    /// C++ `ThingTemplate::getShadowSizeX`.
    fn get_shadow_size_x(&self) -> Real {
        0.0
    }
    /// C++ `ThingTemplate::getShadowSizeY`.
    fn get_shadow_size_y(&self) -> Real {
        0.0
    }
    /// C++ `ThingTemplate::getShadowOffsetX`.
    fn get_shadow_offset_x(&self) -> Real {
        0.0
    }
    /// C++ `ThingTemplate::getShadowOffsetY`.
    fn get_shadow_offset_y(&self) -> Real {
        0.0
    }
    /// C++ `ThingTemplate::getShadowTextureName`.
    fn get_shadow_texture_name(&self) -> &str {
        ""
    }

    fn get_experience_value(&self, _level: usize) -> Int {
        0
    }
    /// C++ `ThingTemplate::getSkillPointValue(veterancyLevel)`.
    fn get_skill_point_value(&self, level: usize) -> Int {
        self.get_experience_value(level)
    }
    /// C++ ThingTemplate::getFactoryExitWidth() — width of the exit rectangle
    /// in front of production structures (BuildAssistant.cpp:760).
    fn get_factory_exit_width(&self) -> Real {
        0.0
    }
    /// C++ ThingTemplate::getFactoryExtraBibWidth() — extra bib clearance
    /// widening placement bounds (BuildAssistant.cpp:761).
    fn get_factory_extra_bib_width(&self) -> Real {
        0.0
    }
    /// C++ ThingTemplate::getThreatValue().
    fn get_threat_value(&self) -> UnsignedInt {
        0
    }
    /// C++ ThingTemplate::getShroudRevealToAllRange().
    fn get_shroud_reveal_to_all_range(&self) -> Real {
        0.0
    }

    fn get_model_name(&self) -> &str {
        self.get_name()
    }

    fn get_draw_module_info(&self) -> &[TemplateModuleInfo] {
        &[]
    }

    fn get_client_update_module_info(&self) -> &[TemplateModuleInfo] {
        &[]
    }

    /// Behavior module descriptors (mirrors C++ ThingTemplate)
    fn get_behavior_module_info(&self) -> &[TemplateModuleInfo] {
        &[]
    }

    /// Calculate cost to build with player modifiers.
    /// Uses player modifiers when a Player is supplied.
    fn calc_cost_to_build(&self, player: Option<&dyn std::any::Any>) -> Int {
        let base_cost = self.get_build_cost();
        // C++ ThingTemplate.cpp:1506-1509 `if (!player) return 0;` — a playerless
        // quote is zero, not the sticker price; callers must pass the player to
        // see faction/KindOf/handicap modifiers.
        let Some(player) = player.and_then(|p| p.downcast_ref::<crate::player::Player>()) else {
            return 0;
        };

        let mods = crate::common::types::build_cost_modifiers(self, player, calc_kind_of_mask(self));
        let calc = generals_sim::production::build_cost::BuildCostCalculator::new();
        calc.calc_cost_to_build(base_cost, &mods)
    }

    /// Energy production/consumption for this template (negative = consumption).
    fn get_energy_production(&self) -> Int {
        0
    }

    /// Extra energy bonus granted by upgrades (e.g., reactor).
    fn get_energy_bonus(&self) -> Int {
        0
    }

    /// Per-unit sound lookup (matches ThingTemplate::getPerUnitSound).
    fn get_per_unit_sound(&self, _name: &str) -> Option<game_engine::common::audio::AudioEventRts> {
        None
    }
}

fn calc_kind_of_mask<T: ThingTemplate + ?Sized>(template: &T) -> KindOfMaskType {
    let mut mask: KindOfMaskType = KIND_OF_MASK_NONE;
    for &kind in ALL_KIND_OF {
        if template.is_kind_of(kind) {
            mask |= kind.cpp_mask();
        }
    }
    mask
}

pub(crate) fn build_cost_modifiers<T: ThingTemplate + ?Sized>(
    template: &T,
    player: &crate::player::Player,
    mask: KindOfMaskType,
) -> generals_sim::production::build_cost::PlayerBuildModifiers {
    generals_sim::production::build_cost::PlayerBuildModifiers {
        production_cost_change_percent: player.get_production_cost_change_percent(template.get_name().as_str()),
        handicap_cost_multiplier: player.get_handicap().get_cost_multiplier_for_template(template),
        production_cost_change_by_kind: player.get_production_cost_change_based_on_kind_of(mask),
        ..Default::default()
    }
}

