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
}

impl crate::common::ThingTemplate for EngineThingTemplateAdapter {
    fn get_name(&self) -> &crate::common::AsciiString {
        &self.name
    }





    // ThingTemplate.cpp:182–185. The Drawable chooses damaged-state fallback
    // after resolving these separate authored slots.










}

// Residual closed (wave 29): GameLogic helpers RNG draws share the Common
// `random_value` ADC stream (no parallel GAME_LOGIC_SEED / GAME_CLIENT_SEED).
// Fail-closed: network residual still deferred; CRC of seed words remains
// host-local crc32fast of the Common 6-word state.

/// TheThingFactory singleton - object creation factory (matching C++ TheThingFactory)
pub(crate) struct TheThingFactory;

impl TheThingFactory {

    pub(crate) fn find_template(name: impl AsRef<str>) -> Option<Arc<dyn crate::common::ThingTemplate>> {
        game_engine::common::thing::template_lookup::find_template_or_initialize(name.as_ref())
            .map(adapt_owned_thing_template)
    }
}

impl crate::system::engine_stores::WorldServices {
}
