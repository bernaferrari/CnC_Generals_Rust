/// Immutable receiving definitions for the original name-based Xfer linkage.
pub type LocomotorTemplateLookup<'a> =
    dyn FnMut(&str) -> Result<Option<Arc<LocomotorTemplate>>, String> + 'a;

// ============================================================================
// LOCOMOTOR SET
// ============================================================================

/// Locomotor set for managing multiple locomotors per unit
/// Matches C++ LocomotorSet.h
#[derive(Debug, Clone)]
pub struct LocomotorSet {
    locomotors: HashMap<String, Locomotor>,
    locomotor_order: Vec<String>,
    active_locomotor: Option<String>,
    /// Bitmask of valid surfaces across all added locomotors
    /// Matches C++ LocomotorSet::m_validLocomotorSurfaces
    valid_surfaces: LocomotorSurfaceTypeMask,
    /// Whether this set only allows downhill movement
    /// Matches C++ LocomotorSet::m_downhillOnly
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

    /// Surfaces-only set for `Pathfinder::validMovementTerrain` (C++ takes the Locomotor*).
    pub fn from_surfaces(surfaces: LocomotorSurfaceTypeMask) -> Self {
        let mut set = Self::new();
        set.valid_surfaces = surfaces;
        set
    }

    /// Clear all locomotors - matches C++ LocomotorSet::clear()
    pub fn clear(&mut self) {
        self.locomotors.clear();
        self.locomotor_order.clear();
        self.active_locomotor = None;
        self.valid_surfaces = 0;
        self.downhill_only = false;
    }

    /// Add a locomotor from a template - matches C++ LocomotorSet::addLocomotor()
    pub fn add_locomotor(&mut self, name: String, locomotor: Locomotor) {
        self.valid_surfaces |= locomotor.get_legal_surfaces();
        if locomotor.template.downhill_only {
            self.downhill_only = true;
        }
        if self.active_locomotor.is_none() {
            self.active_locomotor = Some(name.clone());
        }
        if !self.locomotors.contains_key(&name) {
            self.locomotor_order.push(name.clone());
        }
        self.locomotors.insert(name, locomotor);
    }

    pub fn find_locomotor(&self, surface_mask: LocomotorSurfaceTypeMask) -> Option<&Locomotor> {
        for name in &self.locomotor_order {
            if let Some(loco) = self.locomotors.get(name) {
                if (loco.get_legal_surfaces() & surface_mask) != 0 {
                    return Some(loco);
                }
            }
        }
        None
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
        self.active_locomotor
            .as_ref()
            .and_then(|name| self.locomotors.get(name))
    }

    pub fn get_locomotor(&self, name: &str) -> Option<&Locomotor> {
        self.locomotors.get(name)
    }

    pub fn active_name(&self) -> Option<&str> {
        self.active_locomotor.as_deref()
    }

    /// Get the valid surface mask across all locomotors
    /// Matches C++ LocomotorSet::getValidSurfaces()
    pub fn get_valid_surfaces(&self) -> LocomotorSurfaceTypeMask {
        self.valid_surfaces
    }

    /// Check if this set only allows downhill movement
    /// Matches C++ LocomotorSet::isDownhillOnly()
    pub fn is_downhill_only(&self) -> bool {
        self.downhill_only
    }

    /// Returns the currently active locomotor (or the first entry) matching the C++ default logic.
    pub fn get_default_locomotor(&self) -> Option<&Locomotor> {
        if let Some(active) = self.get_active() {
            return Some(active);
        }
        self.locomotor_order
            .first()
            .and_then(|name| self.locomotors.get(name))
    }

    pub fn len(&self) -> usize {
        self.locomotors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.locomotors.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Locomotor)> {
        self.locomotors.iter()
    }


}

// ============================================================================
// TERRAIN SPEED MULTIPLIERS
// ============================================================================

/// Terrain speed multiplier table
#[derive(Debug, Clone)]
pub struct TerrainSpeedTable {
    multipliers: HashMap<(LocomotorAppearance, u8), Real>,
}

impl TerrainSpeedTable {
    pub fn new() -> Self {
        let mut table = Self {
            multipliers: HashMap::new(),
        };
        table.init_default_multipliers();
        table
    }

    fn init_default_multipliers(&mut self) {
        // C++ has no appearance×terrain speed table; multipliers stay 1.0.
        let _ = self;
    }

    fn set(&mut self, appearance: LocomotorAppearance, terrain: u8, multiplier: Real) {
        self.multipliers.insert((appearance, terrain), multiplier);
    }

    pub fn get_multiplier(&self, _appearance: LocomotorAppearance, _terrain: u8) -> Real {
        1.0
    }
}

// ============================================================================
// LOCOMOTOR STORE (PER WORLD)
// ============================================================================

/// The authored Locomotor.ini catalog a world's [`LocomotorStore`] converts
/// from: that world's own `CommonServices::ini.locomotor_handle()`.
pub type LocomotorDefinitions = game_engine::common::owned_lock::ProjectedRwLock<
    game_engine::common::ini_stores::WorldIniDefs,
    game_engine::common::ini::ini_locomotor::LocomotorStore,
>;

/// C++ `TheLocomotorStore` of one GameEngine: live templates converted from
/// that engine's own Locomotor.ini definitions, never another world's.
pub struct LocomotorStore {
    templates: RwLock<HashMap<String, Arc<LocomotorTemplate>>>,
    terrain_speeds: TerrainSpeedTable,
    definitions: Option<LocomotorDefinitions>,
}

impl LocomotorStore {
    /// A store with no authored definitions (fixtures register templates).
    pub fn new() -> Self {
        Self {
            templates: RwLock::new(HashMap::new()),
            terrain_speeds: TerrainSpeedTable::new(),
            definitions: None,
        }
    }

    /// A store that converts its templates from `definitions`.
    pub fn with_definitions(definitions: LocomotorDefinitions) -> Self {
        Self {
            definitions: Some(definitions),
            ..Self::new()
        }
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
        if let Ok(templates) = self.templates.read() {
            templates.get(name).cloned()
        } else {
            None
        }
    }

    /// Register every authored definition of this world (C++ the store is
    /// filled by its own engine's `INI::load` of Locomotor.ini).
    pub fn sync_from_definitions(&self) {
        let Some(definitions) = self.definitions.as_ref() else {
            return;
        };
        let definitions = definitions.read();
        crate::locomotor::ini_bridge::sync_common_store_into(&definitions, self);
    }

    pub fn create_locomotor(&self, template_name: &str) -> Option<Locomotor> {
        self.get_template(template_name)
            .map(|template| Locomotor::new(template))
    }

    pub fn get_terrain_multiplier(&self, appearance: LocomotorAppearance, terrain: u8) -> Real {
        self.terrain_speeds.get_multiplier(appearance, terrain)
    }

    /// Per-frame update - matches C++ LocomotorStore::update() (Locomotor.cpp:540)
    pub fn update(&self) {}
}

/// A world's locomotor store over its own authored `definitions`.
pub fn new_locomotor_store(definitions: LocomotorDefinitions) -> Arc<LocomotorStore> {
    Arc::new(LocomotorStore::with_definitions(definitions))
}
