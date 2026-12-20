pub type LocomotorTemplateLookup<'a> =
    dyn FnMut(&str) -> Result<Option<Arc<LocomotorTemplate>>, String> + 'a;

#[derive(Debug, Clone)]
pub struct LocomotorSet {
    locomotors: HashMap<String, Locomotor>,
    locomotor_order: Vec<String>,
    active_locomotor: Option<String>,
    valid_surfaces: LocomotorSurfaceTypeMask,
    downhill_only: bool,
}

impl LocomotorSet {
    pub fn new() -> Self {
        Self {
            locomotors: HashMap::new(),
            locomotor_order: Vec::new(),
            active_locomotor: None,
            valid_surfaces: 0,
            downhill_only: false,
        }
    }

    pub fn from_surfaces(surfaces: LocomotorSurfaceTypeMask) -> Self {
        let mut set = Self::new();
        set.valid_surfaces = surfaces;
        set
    }

    pub fn add_locomotor(&mut self, name: String, locomotor: Locomotor) {
        self.valid_surfaces |= locomotor.get_legal_surfaces();
        if locomotor.template.downhill_only { self.downhill_only = true; }
        if self.active_locomotor.is_none() { self.active_locomotor = Some(name.clone()); }
        if !self.locomotors.contains_key(&name) { self.locomotor_order.push(name.clone()); }
        self.locomotors.insert(name, locomotor);
    }

    pub fn find_locomotor(&self, surface_mask: LocomotorSurfaceTypeMask) -> Option<&Locomotor> {
        self.locomotor_order.iter().filter_map(|n| self.locomotors.get(n)).find(|l| (l.get_legal_surfaces() & surface_mask) != 0)
    }

    pub fn set_active(&mut self, name: &str) -> bool {
        if self.locomotors.contains_key(name) {
            self.active_locomotor = Some(name.to_string());
            true
        } else {
            false
        }
    }

    pub fn get_active_mut(&mut self) -> Option<&mut Locomotor> {
        let name = self.active_locomotor.as_ref()?;
        self.locomotors.get_mut(name)
    }
    pub fn get_active(&self) -> Option<&Locomotor> {
        self.active_locomotor.as_ref().and_then(|n| self.locomotors.get(n))
    }
    pub fn get_locomotor(&self, name: &str) -> Option<&Locomotor> { self.locomotors.get(name) }
    pub fn active_name(&self) -> Option<&str> { self.active_locomotor.as_deref() }
    pub fn get_valid_surfaces(&self) -> LocomotorSurfaceTypeMask { self.valid_surfaces }
    pub fn is_downhill_only(&self) -> bool { self.downhill_only }
    pub fn get_default_locomotor(&self) -> Option<&Locomotor> {
        self.get_active().or_else(|| self.locomotor_order.first().and_then(|n| self.locomotors.get(n)))
    }
    pub fn len(&self) -> usize { self.locomotors.len() }
    pub fn is_empty(&self) -> bool { self.locomotors.is_empty() }
}

pub type LocomotorDefinitions = game_engine::common::owned_lock::ProjectedRwLock<
    game_engine::common::ini_stores::WorldIniDefs,
    game_engine::common::ini::ini_locomotor::LocomotorStore,
>;

pub struct LocomotorStore {
    templates: RwLock<HashMap<String, Arc<LocomotorTemplate>>>,
    definitions: Option<LocomotorDefinitions>,
}

impl LocomotorStore {
    pub fn new() -> Self {
        Self { templates: RwLock::new(HashMap::new()), definitions: None }
    }

    pub fn with_definitions(definitions: LocomotorDefinitions) -> Self {
        Self { definitions: Some(definitions), ..Self::new() }
    }

    pub fn register_template(&self, template: LocomotorTemplate) {
        let name = template.name.clone();
        if let Ok(mut templates) = self.templates.write() {
            templates.insert(name, Arc::new(template));
        }
    }

    pub fn get_template(&self, name: &str) -> Option<Arc<LocomotorTemplate>> {
        if let Ok(templates) = self.templates.read() {
            if let Some(found) = templates.get(name).cloned() {
                return Some(found);
            }
        }
        let converted = {
            let definitions = self.definitions.as_ref()?.read();
            crate::locomotor::ini_bridge::convert_named(&definitions, name)?
        };
        self.register_template(converted);
        self.templates.read().ok()?.get(name).cloned()
    }

    pub fn sync_from_definitions(&self) {
        let Some(definitions) = self.definitions.as_ref() else { return; };
        let definitions = definitions.read();
        crate::locomotor::ini_bridge::sync_common_store_into(&definitions, self);
    }

    pub fn create_locomotor(&self, template_name: &str) -> Option<Locomotor> {
        self.get_template(template_name).map(Locomotor::new)
    }
}

pub fn new_locomotor_store(definitions: LocomotorDefinitions) -> Arc<LocomotorStore> {
    Arc::new(LocomotorStore::with_definitions(definitions))
}
