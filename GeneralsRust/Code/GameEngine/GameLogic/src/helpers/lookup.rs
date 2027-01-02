// Thing-template, factory, FX/OCL store, and GameText lookup helpers
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

/// Adapt the receiving immutable content definition without selecting a factory.
pub(crate) fn adapt_owned_thing_template(
    inner: Arc<EngineThingTemplate>,
) -> Arc<dyn crate::common::ThingTemplate> {
    Arc::new(EngineThingTemplateAdapter::new(inner))
}

struct EngineThingTemplateAdapter {
    inner: Arc<EngineThingTemplate>,
    name: crate::common::AsciiString,
    geometry: crate::common::GeometryInfo,
    kindof_mask: u128,
    behavior_modules: Vec<crate::common::TemplateModuleInfo>,
    draw_modules: Vec<crate::common::TemplateModuleInfo>,
    client_update_modules: Vec<crate::common::TemplateModuleInfo>,
    command_set_string: crate::common::AsciiString,
}

impl std::fmt::Debug for EngineThingTemplateAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineThingTemplateAdapter")
            .field("name", &self.name)
            .field("template_id", &self.inner.get_template_id())
            .finish()
    }
}

impl EngineThingTemplateAdapter {
    fn convert_audio_event(
        sound: &game_engine::common::audio::audio_event_rts::AudioEventRts,
    ) -> game_engine::common::audio::AudioEventRts {
        let name = if sound.event_name.is_empty() {
            &sound.filename_to_load
        } else {
            &sound.event_name
        };
        game_engine::common::audio::AudioEventRts::with_event_name(name.as_str())
    }

    fn convert_module_info(
        info: &game_engine::common::thing::thing_template::ModuleInfo,
    ) -> Vec<crate::common::TemplateModuleInfo> {
        info.iter()
            .map(|entry| crate::common::TemplateModuleInfo {
                name: entry.name.clone().into(),
                module_tag: entry.module_tag.clone().into(),
                data: entry.data.clone(),
                interface_mask: entry.interface_flags(),
            })
            .collect()
    }

    fn new(inner: Arc<EngineThingTemplate>) -> Self {
        let name = crate::common::AsciiString::from(inner.get_name().as_str());
        let command_set_string =
            crate::common::AsciiString::from(inner.get_command_set_string().as_str());
        let geo = inner.get_template_geometry_info();
        let geometry = crate::common::GeometryInfo {
            shape: *geo,
            ..Default::default()
        };

        Self {
            kindof_mask: inner.get_kindof_bits(),
            behavior_modules: Self::convert_module_info(inner.get_behavior_module_info()),
            draw_modules: Self::convert_module_info(inner.get_draw_module_info()),
            client_update_modules: Self::convert_module_info(inner.get_client_update_module_info()),
            inner,
            name,
            geometry,
            command_set_string,
        }
    }

    fn kind_index(kind: crate::common::KindOf) -> Option<u32> {
        kind.cpp_bit()
    }
}

impl crate::common::ThingTemplate for EngineThingTemplateAdapter {
    fn get_name(&self) -> &crate::common::AsciiString {
        &self.name
    }

    fn constructor_final_override(&self) -> Option<Arc<dyn crate::common::ThingTemplate>> {
        let final_inner = EngineThingTemplate::get_final_override(&self.inner);
        if Arc::ptr_eq(&final_inner, &self.inner) {
            None
        } else {
            Some(Arc::new(EngineThingTemplateAdapter::new(final_inner)))
        }
    }



    fn get_template_geometry_info(&self) -> crate::common::GeometryInfo {
        self.geometry
    }

    fn get_template_geometry_type(&self) -> Option<game_engine::system::geometry::GeometryType> {
        Some(self.inner.get_template_geometry_info().geometry_type)
    }

    fn calc_vision_range(&self) -> crate::common::Real {
        self.inner.calc_vision_range()
    }

    fn calc_shroud_clearing_range(&self) -> crate::common::Real {
        self.inner.calc_shroud_clearing_range()
    }






    fn get_energy_production(&self) -> crate::common::Int {
        self.inner.get_energy_production()
    }

    fn get_energy_bonus(&self) -> crate::common::Int {
        self.inner.get_energy_bonus()
    }

    fn get_per_unit_sound(&self, name: &str) -> Option<game_engine::common::audio::AudioEventRts> {
        let key = game_engine::common::rts::AsciiString::from(name);
        self.inner
            .get_per_unit_sound(&key)
            .map(Self::convert_audio_event)
    }

    // ThingTemplate.cpp:182–185. The Drawable chooses damaged-state fallback
    // after resolving these separate authored slots.















    fn is_kind_of(&self, kind: crate::common::KindOf) -> bool {
        let Some(idx) = Self::kind_index(kind) else {
            return false;
        };
        self.kindof_mask
            .checked_shr(idx)
            .map(|bits| (bits & 1) != 0)
            .unwrap_or(false)
    }


    fn weapon_template_sets(
        &self,
    ) -> &[game_engine::common::thing::thing_template::WeaponTemplateSet] {
        self.inner.weapon_template_sets()
    }

    fn find_armor_template_set(
        &self,
        flags: &game_engine::common::bit_flags::ArmorSetBitFlags,
    ) -> Option<&game_engine::common::thing::thing_template::ArmorTemplateSet> {
        self.inner.find_armor_template_set(flags)
    }

    fn get_build_cost(&self) -> crate::common::Int {
        self.inner.get_build_cost() as crate::common::Int
    }

    fn get_fence_width(&self) -> crate::common::Real {
        self.inner.get_fence_width()
    }


    fn get_experience_value(&self, level: usize) -> crate::common::Int {
        self.inner.get_experience_value(level)
    }

    fn get_skill_point_value(&self, level: usize) -> crate::common::Int {
        self.inner.get_skill_point_value(level)
    }









    fn get_threat_value(&self) -> UnsignedInt {
        self.inner.get_threat_value() as UnsignedInt
    }

    fn get_shroud_reveal_to_all_range(&self) -> Real {
        self.inner.get_shroud_reveal_to_all_range()
    }




    fn calc_cost_to_build(&self, player: Option<&dyn std::any::Any>) -> crate::common::Int {
        let Some(player) = player.and_then(|p| p.downcast_ref::<crate::player::Player>()) else {
            return self.get_build_cost();
        };

        let mods = crate::common::types::build_cost_modifiers(self, player, self.kindof_mask);
        let calc = generals_sim::production::build_cost::BuildCostCalculator::new();
        calc.calc_cost_to_build(self.get_build_cost(), &mods)
    }



    fn get_draw_module_info(&self) -> &[crate::common::TemplateModuleInfo] {
        &self.draw_modules
    }

    fn get_client_update_module_info(&self) -> &[crate::common::TemplateModuleInfo] {
        &self.client_update_modules
    }

    fn get_behavior_module_info(&self) -> &[crate::common::TemplateModuleInfo] {
        &self.behavior_modules
    }


    fn get_shadow_type_bits(&self) -> u32 {
        self.inner.get_shadow_type().bits() as u32
    }
    fn get_shadow_size_x(&self) -> crate::common::Real {
        self.inner.get_shadow_size_x()
    }
    fn get_shadow_size_y(&self) -> crate::common::Real {
        self.inner.get_shadow_size_y()
    }
    fn get_shadow_offset_x(&self) -> crate::common::Real {
        self.inner.get_shadow_offset_x()
    }
    fn get_shadow_offset_y(&self) -> crate::common::Real {
        self.inner.get_shadow_offset_y()
    }
    fn get_shadow_texture_name(&self) -> &str {
        self.inner.get_shadow_texture_name().as_str()
    }
}

// Residual closed (wave 29): GameLogic helpers RNG draws share the Common
// `random_value` ADC stream (no parallel GAME_LOGIC_SEED / GAME_CLIENT_SEED).
// Fail-closed: network residual still deferred; CRC of seed words remains
// host-local crc32fast of the Common 6-word state.

/// TheThingFactory singleton - object creation factory (matching C++ TheThingFactory)
pub(crate) struct TheThingFactory;

impl TheThingFactory {

    /// Find template by name using the shared ThingFactory.
    pub(crate) fn find_template_in(
        common: &game_engine::common::common_services::CommonServices,
        name: &str,
    ) -> Option<Arc<dyn crate::common::ThingTemplate>> {
        let template = common
            .thing_factory
            .lock()
            .as_ref()?
            .find_effective_template(name)?;
        Some(Arc::new(EngineThingTemplateAdapter::new(template)))
    }

    pub(crate) fn find_template(name: impl AsRef<str>) -> Option<Arc<dyn crate::common::ThingTemplate>> {
        game_engine::common::thing::template_lookup::find_template_or_initialize(name.as_ref())
            .map(adapt_owned_thing_template)
    }
}

impl crate::system::engine_stores::WorldServices {
}
