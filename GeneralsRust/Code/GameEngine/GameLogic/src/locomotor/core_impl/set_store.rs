#[derive(Debug, Clone)]
pub(crate) struct LocomotorSet {
}

impl LocomotorSet {
    pub(crate) fn new() -> Self {
        Self {
        }
    }
}

impl Default for LocomotorSet {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) type LocomotorDefinitions = game_engine::common::owned_lock::ProjectedRwLock<
    game_engine::common::ini_stores::WorldIniDefs,
    game_engine::common::ini::ini_locomotor::LocomotorStore,
>;

pub(crate) struct LocomotorStore {
    templates: RwLock<HashMap<String, Arc<LocomotorTemplate>>>,
    definitions: Option<LocomotorDefinitions>,
}

impl LocomotorStore {
    pub(crate) fn new() -> Self {
        Self { templates: RwLock::new(HashMap::new()), definitions: None }
    }

    pub(crate) fn with_definitions(definitions: LocomotorDefinitions) -> Self {
        Self { definitions: Some(definitions), ..Self::new() }
    }

    pub(crate) fn register_template(&self, template: LocomotorTemplate) {
        let name = template.name.clone();
        if let Ok(mut templates) = self.templates.write() {
            templates.insert(name, Arc::new(template));
        }
    }

    pub(crate) fn sync_from_definitions(&self) {
        let Some(definitions) = self.definitions.as_ref() else { return; };
        let definitions = definitions.read();
        crate::locomotor::ini_bridge::sync_common_store_into(&definitions, self);
    }
}

impl Default for LocomotorStore {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn new_locomotor_store(definitions: LocomotorDefinitions) -> Arc<LocomotorStore> {
    Arc::new(LocomotorStore::with_definitions(definitions))
}
