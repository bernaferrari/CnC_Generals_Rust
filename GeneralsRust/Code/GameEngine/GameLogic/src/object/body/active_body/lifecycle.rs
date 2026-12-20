use super::*;

impl ActiveBody {
    /// Bind the exact admitted definition, including derived body definitions.
    pub fn bind_module_data(&mut self, data: ModuleDataHandle) {
        fn project(data: &dyn ModuleData) -> &ActiveBodyModuleData {
            data.downcast_ref::<ActiveBodyModuleData>()
                .or_else(|| {
                    data.downcast_ref::<super::super::structure_body::StructureBodyModuleData>()
                        .map(|d| &d.base)
                })
                .or_else(|| {
                    data.downcast_ref::<super::super::hive_structure_body::HiveStructureBodyModuleData>()
                        .map(|d| &d.base.base)
                })
                .or_else(|| {
                    data.downcast_ref::<super::super::undead_body::UndeadBodyModuleData>()
                        .map(|d| &d.base)
                })
                .expect("active body module data has an incompatible type")
        }
        let view = ModuleDataView::new(data, project);
        drop(view.read());
        self.shared_module_data = Some(view);
    }

    pub(super) fn with_module_data<R>(&self, f: impl FnOnce(&ActiveBodyModuleData) -> R) -> R {
        match &self.shared_module_data {
            Some(data) => f(&data.read()),
            None => f(&self.module_data),
        }
    }

    /// Native Object restore cannot rebind process-local particle IDs without
    /// the receiving ParticleSystemManager. Invalid C++ sentinel IDs are inert.
    #[cfg(test)]
    pub(crate) fn validate_native_restore_particles(&self) -> Result<(), String> {
        let mut cursor = self.state.particle_systems.as_ref();
        while let Some(system) = cursor {
            if system.particle_system_id != 0 {
                return Err(
                    "native ActiveBody restore requires a receiving particle-system owner".into(),
                );
            }
            cursor = system.next.as_ref();
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn set_owner_particle_ids_for_test(&mut self, ids: &[u32]) {
        self.state.particle_systems = None;
        for id in ids.iter().rev().copied() {
            owner_effects::record_body_particle_system(&mut self.state, id);
        }
    }

    #[cfg(test)]
    pub(crate) fn first_owner_particle_id_for_test(&self) -> Option<u32> {
        self.state
            .particle_systems
            .as_ref()
            .map(|system| system.particle_system_id)
    }

    /// Create a new active body

    /// Create a new active body with a known owner ID.
    pub fn new_with_owner(module_data: ActiveBodyModuleData, owner_id: ObjectId) -> Self {
        let mut body = Self::new_inert_with_owner(module_data, owner_id);
        body.armor_world = try_active_services().as_ref().map(Arc::downgrade);
        let _ = body.set_correct_damage_state_without_owner_lookup();
        if let Some(default_name) = body.module_data.default_armor_template.clone() {
            if let Err(err) = body.set_armor_by_name(default_name.clone()) {
                log::warn!(
                    "Failed to apply default armor template {}: {}",
                    default_name.as_str(),
                    err
                );
            }
        }
        body
    }

    /// The actual initializer, without definition lookup or owner effects.
    /// Native installation completes original armor/damage-state construction
    /// while borrowing its exact owner, before later creation callbacks.
    pub(crate) fn new_inert_with_owner(
        module_data: ActiveBodyModuleData,
        owner_id: ObjectId,
    ) -> Self {
        let mut base_data = BodyModuleData::default();
        base_data.set_module_tag_name_key(module_data.module_tag_name_key);
        let base = BodyModule::new(base_data);
        let mut state = ActiveBodyState::default();
        state.current_health = module_data.initial_health;
        state.previous_health = module_data.initial_health;
        state.max_health = module_data.max_health;
        state.initial_health = module_data.initial_health;

        Self {
            base,
            module_data,
            shared_module_data: None,
            state,
            armor: Armor::default(),
            armor_template_name: None,
            engine_template: None,
            definitions: None,
            armor_world: None,
            owner_id,
            treat_as_structure: false,
            min_health_floor: 0.0,
        }
    }

    /// Create a new active body without an owner handle (legacy/tests).
    /// Owner-dependent features (pilot kill, garrison slay, status effects)
    /// will be no-ops when the ID is `INVALID_ID`.
    pub fn new(module_data: ActiveBodyModuleData) -> Self {
        Self::new_with_owner(module_data, INVALID_ID)
    }

    /// Provide the engine ThingTemplate backing this body for parity lookups.
    pub fn set_engine_template(&mut self, template: Arc<DefaultThingTemplate>) {
        self.engine_template = Some(template);
        {
            let state = &mut self.state;
            state.armor_flags_dirty = true;
        }
    }

    /// C++ ActiveBody.cpp:158-163 resolves the constructing Object's authored
    /// ArmorSet before the next module constructor or onObjectCreated callback.
    /// Installation lends the exact definition; no numeric owner lookup occurs.
    fn bind_object_template(&mut self, template: Arc<dyn ThingTemplate>) -> BodyResult<()> {
        self.engine_template = Some(template);
        self.state.armor_flags_dirty = true;
        self.validate_armor_and_damage_fx()?;
        // Caller (`install_body_for_module_with_definitions`) applies rubble pose
        // directly to the exact borrowed owner; never look up by numeric ID here.
        let _ = self.set_correct_damage_state_without_owner_lookup();
        Ok(())
    }

    pub(crate) fn bind_compatibility_object_template(
        &mut self,
        template: Arc<dyn ThingTemplate>,
        world: Option<Arc<WorldServices>>,
    ) -> BodyResult<()> {
        self.armor_world = world
            .or_else(try_active_services)
            .as_ref()
            .map(Arc::downgrade);
        self.bind_object_template(template)
    }

    pub(crate) fn bind_object_template_with_definitions(
        &mut self,
        template: Arc<dyn ThingTemplate>,
        definitions: Arc<BodyDefinitionCatalog>,
    ) -> BodyResult<()> {
        self.definitions = Some(definitions);
        self.armor_world = None;
        self.bind_object_template(template)
    }

    pub(super) fn is_structure_for_damage_state(&self) -> bool {
        if self.treat_as_structure {
            return true;
        }

        self.engine_template
            .as_ref()
            .map(|template| template.is_kind_of(crate::common::KindOf::Structure))
            .unwrap_or(false)
    }

    pub fn set_treat_as_structure(&mut self, value: bool) {
        self.treat_as_structure = value;
        let _ = self.set_correct_damage_state();
    }

    /// Arm the C++ ImmortalBody 1-HP floor so `attempt_damage` / `set_max_health`
    /// hit `internal_change_health` with the same clamp as the virtual override.
    pub fn set_min_health_floor(&mut self, floor: f32) {
        self.min_health_floor = floor.max(0.0);
    }

    pub fn min_health_floor(&self) -> f32 {
        self.min_health_floor
    }

    /// Calculate damage state based on health ratio and global thresholds.
    ///
    /// C++ ActiveBody::calcDamageState uses the same threshold flow for units and
    /// structures; structure-specific behavior is handled later (for rubble side-effects).
    pub(super) fn calc_damage_state(
        health: f32,
        max_health: f32,
        _is_structure: bool,
        damaged_thresh: f32,
        really_damaged_thresh: f32,
    ) -> BodyDamageType {
        generals_sim::object::body::classify_body_damage(
            health,
            max_health,
            (damaged_thresh, really_damaged_thresh),
        )
    }

    pub(crate) fn set_treat_as_structure_without_owner_lookup(&mut self, value: bool) {
        self.treat_as_structure = value;
        let _ = self.set_correct_damage_state_without_owner_lookup();
    }

    pub(super) fn set_correct_damage_state_without_owner_lookup(&mut self) -> (bool, BodyDamageType) {
        let is_structure = self.is_structure_for_damage_state();
        let thresholds = match &self.definitions {
            Some(definitions) => definitions.thresholds(),
            None => global_data::read_safe().ok().map(|global| {
                (
                    global.unit_damaged_thresh,
                    global.unit_really_damaged_thresh,
                )
            }),
        };
        let state = &mut self.state;
        // C++ calcDamageState returns BODY_PRISTINE before the divide when
        // TheGlobalData is null.
        let new_state = if let Some((damaged_thresh, really_damaged_thresh)) = thresholds {
            Self::calc_damage_state(
                state.current_health,
                state.max_health,
                is_structure,
                damaged_thresh,
                really_damaged_thresh,
            )
        } else {
            BodyDamageType::Pristine
        };
        state.current_damage_state = new_state;
        (is_structure, new_state)
    }

    /// Set the correct damage state based on current health
    pub(super) fn set_correct_damage_state(&mut self) -> BodyResult<()> {
        let (is_structure, new_state) = self.set_correct_damage_state_without_owner_lookup();

        // C++ ActiveBody.cpp:184-212: apply structure-rubble pose (geometry Z,
        // pathfinder reclassify, NO_COLLISIONS) when the owner lock is free.
        if is_structure && new_state == BodyDamageType::Rubble {
            if let Some(owner) = self.get_owner() {
                if let Ok(mut owner_guard) = owner.try_write() {
                    owner_guard.apply_structure_rubble_pose_for_state(new_state);
                }
            }
        }

        Ok(())
    }
}
