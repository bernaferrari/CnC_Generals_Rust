use super::*;
use crate::assets::AuthoredDrawModel;

/// Backing slice of Draw modules: shares the immutable `Arc<ObjectDefinition>`
/// directly when admitted from `ReceivingObjectDefinitions` instead of cloning
/// ~22 MB of `DrawModuleDefinition` trees per world.
#[derive(Debug, Clone)]
enum DrawModuleStorage {
    Shared(std::sync::Arc<crate::assets::ObjectDefinition>),
    Owned(Box<[crate::assets::DrawModuleDefinition]>),
}

impl DrawModuleStorage {
    #[inline]
    fn as_slice(&self) -> &[crate::assets::DrawModuleDefinition] {
        match self {
            Self::Shared(def) => &def.draw_modules,
            Self::Owned(boxed) => boxed,
        }
    }
}

impl PartialEq for DrawModuleStorage {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.as_slice(), other.as_slice()) || self.as_slice() == other.as_slice()
    }
}

/// Thing Template - shared configuration data for Things
/// Immutable receiving Draw data copied from effective content. This runtime
/// identity is rebound after load and never extends historical save records.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ReceivingDrawModels {
    base_model: Option<String>,
    modules: DrawModuleStorage,
    // Tokenized once during admission; native projection shares this exact list.
    module_class_names: std::sync::Arc<Vec<String>>,
    transition_particle_modules: Box<[(u32, String)]>,
    /// Selection is a pure function of (immutable modules, bits); every object
    /// of this template asks for the same few condition masks every frame.
    select_cache: SelectCache<DrawSelection>,
    // Drawable bone queries visit only ObjectDraw interfaces, in declaration
    // order, even when a selected state has no visible model.
    object_draw_cache: SelectCache<Arc<[AuthoredDrawModel]>>,
    first_model_cache: SelectCache<String>,
}

/// Memo of `ReceivingDrawModels::select`. A copy starts empty and the cache is
/// never part of the value's identity.
#[derive(Debug)]
struct SelectCache<T>(
    std::sync::Mutex<
        game_engine::common::fast_hash::FxHashMap<u128, T>,
    >,
);

#[derive(Debug, Clone)]
struct DrawSelection {
    native: Arc<[AuthoredDrawModel]>,
    visible: Arc<[AuthoredDrawModel]>,
}

impl DrawSelection {
    fn new(rows: Vec<AuthoredDrawModel>) -> Self {
        let native: Arc<[AuthoredDrawModel]> = rows.into();
        // Model=None still owns playback. Most rosters can share the same
        // allocation for the native and mesh views of the selected state.
        let visible = if native.iter().any(|model| model.model_key.is_empty()) {
            native
                .iter()
                .filter(|model| !model.model_key.is_empty())
                .cloned()
                .collect()
        } else {
            Arc::clone(&native)
        };
        Self { native, visible }
    }
}

impl<T: Clone> SelectCache<T> {
    /// Distinct condition masks per template are few; bound it regardless.
    const MAX_ENTRIES: usize = 256;

    fn get(&self, bits: u128) -> Option<T> {
        self.0.lock().ok()?.get(&bits).cloned()
    }

    fn insert(&self, bits: u128, value: &T) {
        if let Ok(mut cache) = self.0.lock() {
            if cache.len() >= Self::MAX_ENTRIES {
                cache.clear();
            }
            cache.insert(bits, value.clone());
        }
    }
}

impl<T> Default for SelectCache<T> {
    fn default() -> Self {
        Self(Default::default())
    }
}

impl<T> Clone for SelectCache<T> {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl<T> PartialEq for SelectCache<T> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl ReceivingDrawModels {
    /// A structure can spawn secondary meshes (scaffolds, cranes and
    /// rubble) on a condition change, including during a transition.
    pub(crate) fn structure_models(&self, weather: u128) -> impl Iterator<Item = &str> {
        use crate::game_logic::host_enum_table_residual::{night_model_bit, snow_model_bit};
        let excluded = ((1u128 << snow_model_bit()) | (1u128 << night_model_bit())) & !weather;
        self.modules.as_slice().iter().flat_map(|module| &module.condition_states)
            .filter_map(move |state| {
                let crate::assets::ini_parser::AuthoredConditionModel::Named(name) = &state.model else {
                    return None;
                };
                let masks = state.condition_set_masks();
                (masks.is_empty() || masks.iter().flatten().any(|bits| bits & excluded == 0))
                    .then_some(name.as_str())
            })
    }

    /// The module has a model only in states of being built. Whatever it plays
    /// on the way out of them belongs to the site as well, not to the building.
    #[cfg(feature = "game_client")]
    pub(crate) fn only_for_construction(&self, module: u32) -> bool {
        self.modules.as_slice().get(module as usize).is_some_and(crate::assets::DrawModuleDefinition::only_for_construction)
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn model_draw_shadow_module_indices(&self) -> impl Iterator<Item = u32> + '_ {
        self.modules
            .as_slice()
            .iter()
            .enumerate()
            .filter(|(_, module)| module.has_object_draw_interface())
            .map(|(index, _)| index as u32)
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn draw_module_tags(&self) -> impl Iterator<Item = (u32, &str)> {
        self.modules.as_slice().iter().enumerate().filter_map(|(index, module)| {
            Some((index as u32, module.declaration.split_whitespace().nth(1)?))
        })
    }

    /// Drawable.cpp:436-448 reads ordered classes from its receiving ThingTemplate.
    /// This is authored identity, independent of selected models or GPU residency.
    pub(crate) fn module_class_names(&self) -> std::sync::Arc<Vec<String>> {
        std::sync::Arc::clone(&self.module_class_names)
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn module_class_name(&self, index: u32) -> Option<&str> {
        self.module_class_names.get(index as usize).map(String::as_str)
    }

    pub(crate) fn object_draws(
        &self,
        bits: u128,
    ) -> std::result::Result<Arc<[AuthoredDrawModel]>, ()> {
        if let Some(hit) = self.object_draw_cache.get(bits) {
            return Ok(hit);
        }
        let selected = crate::assets::ObjectDefinition::select_object_draws_from_modules(
            self.modules.as_slice(), bits,
        )?.into();
        self.object_draw_cache.insert(bits, &selected);
        Ok(selected)
    }

    /// Complete receiving render-state roster; camera interfaces remain separate.
    pub(crate) fn native_render_draws(
        &self,
        bits: u128,
    ) -> std::result::Result<Arc<[AuthoredDrawModel]>, ()> {
        Ok(self.native_render_selection(bits)?.native)
    }

    fn native_render_selection(&self, bits: u128) -> std::result::Result<DrawSelection, ()> {
        if let Some(hit) = self.select_cache.get(bits) {
            return Ok(hit);
        }
        let rows = crate::assets::ObjectDefinition::select_native_render_draws_from_modules(
            self.modules.as_slice(),
            bits,
            self.base_model.as_deref(),
        )?;
        let selected = DrawSelection::new(rows);
        self.select_cache.insert(bits, &selected);
        Ok(selected)
    }

    pub(crate) fn apply_live_draw_transition_playback(
        &self,
        bits: u128,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        playback: &mut std::collections::HashMap<
            crate::assets::LiveDrawPlaybackKey,
            crate::assets::LiveDrawPlayback,
        >,
    ) -> std::result::Result<Arc<[AuthoredDrawModel]>, ()> {
        let dest = self.native_render_selection(bits)?;
        let mut changed = None;
        for (index, model) in dest.native.iter().enumerate() {
            if let Some(replacement) = crate::assets::ObjectDefinition::advance_live_draw_module(
                self.modules.as_slice(),
                playback,
                identity,
                model,
            ) {
                let models = changed.get_or_insert_with(|| dest.native.to_vec());
                models[index] = replacement;
            }
        }
        if let Some(mut models) = changed {
            models.retain(|model| !model.model_key.is_empty());
            Ok(models.into())
        } else {
            Ok(dest.visible)
        }
    }

    pub(crate) fn transition_particle_modules(&self) -> &[(u32, String)] {
        &self.transition_particle_modules
    }

    pub(crate) fn state_particle_rows(
        &self,
        module_index: u32,
        state_index: u32,
    ) -> Option<&[(String, String)]> {
        Some(self.modules.as_slice().get(module_index as usize)?
            .condition_states.get(state_index as usize)?
            .particle_sys_bones.as_slice())
    }

    pub(crate) fn first_object_draw(
        &self,
        bits: u128,
    ) -> std::result::Result<Option<crate::assets::AuthoredDrawModel>, ()> {
        crate::assets::ObjectDefinition::select_first_object_draw_from_modules(self.modules.as_slice(), bits)
    }

    /// First model key of `select`, without cloning the selected states.
    pub(crate) fn first_model_key(&self, bits: u128) -> String {
        if let Some(hit) = self.first_model_cache.get(bits) {
            return hit;
        }
        let key =
            crate::assets::ObjectDefinition::first_selected_model_key_from_modules(self.modules.as_slice(), bits)
                .unwrap_or_else(|| self.base_model.clone().unwrap_or_default());
        self.first_model_cache.insert(bits, &key);
        key
    }

    pub(crate) fn select(&self, bits: u128) -> Arc<[AuthoredDrawModel]> {
        self.native_render_selection(bits)
            .map(|selection| selection.visible)
            .unwrap_or_default()
    }
}

impl ThingTemplate {
    /// Admit exact effective Draw state from this session's content. An empty
    /// table is an authored absence, not permission to guess from the name.
    pub(crate) fn set_authored_draw_models(
        &mut self,
        model: Option<&str>,
        modules: &[crate::assets::DrawModuleDefinition],
    ) {
        self.set_authored_draw_models_storage(
            model,
            modules,
            DrawModuleStorage::Owned(modules.to_vec().into_boxed_slice()),
        );
    }

    /// Zero-clone variant sharing the already-Arc'd `ObjectDefinition`'s draw
    /// module slice directly instead of deep-cloning ~22 MB of DrawModuleDefinitions.
    pub(crate) fn set_authored_draw_models_from_arc(
        &mut self,
        definition_arc: &std::sync::Arc<crate::assets::ObjectDefinition>,
    ) {
        self.set_authored_draw_models_storage(
            definition_arc.model_name.as_deref(),
            &definition_arc.draw_modules,
            DrawModuleStorage::Shared(std::sync::Arc::clone(definition_arc)),
        );
    }

    fn set_authored_draw_models_storage(
        &mut self,
        model: Option<&str>,
        modules: &[crate::assets::DrawModuleDefinition],
        storage: DrawModuleStorage,
    ) {
        let independent_model = model
            .map(str::trim)
            .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("none"))
            .map(str::to_owned);
        // The compatibility model_name row can come from any nested Model
        // field. Exact pristine Draw selection must take precedence, including
        // Model=None; only a definition without selectable Draw state may use
        // the independently authored base model.
        self.model_name =
            match crate::assets::ObjectDefinition::select_draw_models_from_modules(modules, 0) {
                Some(models) => models.into_iter().next().map(|model| model.model_key),
                None => independent_model,
            };
        self.draw.authored_draw_modules = Some(std::sync::Arc::new(ReceivingDrawModels {
            base_model: self.model_name.clone(),
            select_cache: SelectCache::default(),
            object_draw_cache: SelectCache::default(),
            first_model_cache: SelectCache::default(),
            modules: storage,
            transition_particle_modules: modules.iter().enumerate().filter_map(|(index, module)| {
                let has_transition = module.condition_states.iter().any(|state| state.is_transition);
                let has_particles = module.condition_states.iter().any(|state| !state.particle_sys_bones.is_empty());
                if !(has_transition && has_particles && module.has_object_draw_interface()) {
                    return None;
                }
                let tag = module.declaration.split_whitespace().nth(1)?;
                Some((index as u32, tag.to_owned()))
            }).collect(),
            module_class_names: std::sync::Arc::new(
                modules
                    .iter()
                    .filter_map(|module| {
                        module
                            .declaration
                            .split_whitespace()
                            .next()
                            .map(str::to_owned)
                    })
                    .collect(),
            ),
        }));
    }

    pub(crate) fn has_authored_draw_modules(&self) -> bool {
        self.draw.authored_draw_modules.is_some()
    }

    pub(crate) fn has_authored_no_model(&self) -> bool {
        self.draw.authored_draw_modules.is_some() && self.model_name.is_none()
    }

    /// `None` retains the historical curated fallback. `Some(empty)` is a
    /// resolved suppression for this condition bank, not a missing catalogue.
    pub(crate) fn authored_draw_models_for_conditions(
        &self,
        bits: u128,
    ) -> Option<Arc<[AuthoredDrawModel]>> {
        self.draw.authored_draw_modules
            .as_deref()
            .map(|models| models.select(bits))
    }

    pub(crate) fn receiving_draw_models(&self) -> Option<std::sync::Arc<ReceivingDrawModels>> {
        self.draw.authored_draw_modules.clone()
    }

    pub(crate) fn receiving_draw_models_ref(&self) -> Option<&ReceivingDrawModels> {
        self.draw.authored_draw_modules.as_deref()
    }

    /// First actual model in original Draw-module order for this Object's
    /// current condition bank. An authored empty selection never guesses.
    pub(crate) fn model_name_for_conditions(&self, bits: u128) -> String {
        match self.draw.authored_draw_modules.as_deref() {
            Some(models) => models.first_model_key(bits),
            None => self.get_model_name().to_owned(),
        }
    }

    /// Only unresolved curated templates may use their name as a model guess.
    pub fn get_model_name(&self) -> &str {
        if self.has_authored_no_model() {
            ""
        } else {
            self.model_name.as_deref().unwrap_or(&self.name)
        }
    }

    /// Get the W3D model filename (with .w3d extension if needed)
    pub fn get_w3d_filename(&self) -> String {
        let model_name = self.get_model_name();
        if model_name.is_empty() {
            return String::new();
        }
        if model_name.to_lowercase().ends_with(".w3d") {
            model_name.to_string()
        } else {
            format!("{}.w3d", model_name)
        }
    }
}

#[cfg(test)]
mod authored_model_identity_tests {
    use super::*;

    #[test]
    fn authored_model_less_identity_suppresses_alias_but_keeps_curated_peer() {
        let mut authored = ThingTemplate::new("USA_Ranger");
        let peer = authored.clone();
        authored.set_authored_draw_models(None, &[]);
        assert_eq!(authored.get_model_name(), "");
        assert_eq!(authored.get_w3d_filename(), "");
        assert!(crate::assets::model_key_from_template(None, &authored).is_empty());
        assert!(authored.authored_draw_models_for_conditions(0).unwrap().is_empty());
        assert_eq!(peer.get_model_name(), "USA_Ranger");
        assert!(peer.authored_draw_models_for_conditions(0).is_none());
        for absent in ["", "None", " NONE "] {
            authored.set_authored_draw_models(Some(absent), &[]);
            assert!(authored.get_model_name().is_empty());
        }
    }

    #[test]
    fn authored_model_identity_selects_none_and_named_condition_states_per_receiver() {
        let mut parser = crate::assets::IniParser::new();
        parser.parse_ini_content("Object StateVisual\n Draw = W3DModelDraw ModuleTag_Draw\n DefaultConditionState\n Model = None\n End\n ConditionState = DAMAGED\n Model = DamagedActual\n End\n End\nEnd\n", "owned_model.ini").unwrap();
        let def = parser.get_definition("StateVisual").unwrap();
        let mut first = ThingTemplate::new("StateVisual");
        first.set_authored_draw_models(def.model_name.as_deref(), &def.draw_modules);
        // A later nested Model row is deliberately a misleading compatibility
        // hint: it must not replace the exact pristine Model=None decision.
        first.set_authored_draw_models(Some("DamagedActual"), &def.draw_modules);
        assert!(first.has_authored_no_model());
        assert!(first.get_model_name().is_empty());
        assert!(crate::assets::model_key_from_template(None, &first).is_empty());
        let bits = 1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_DAMAGED;
        let receiving = first.receiving_draw_models_ref().unwrap();
        let attachments = receiving.object_draws(bits).unwrap();
        assert_eq!(attachments[0].model_key, "DamagedActual");
        assert!(Arc::ptr_eq(&attachments, &receiving.object_draws(bits).unwrap()));
        assert!(receiving.object_draws(0).unwrap()[0].model_key.is_empty());
        let no_model = receiving.native_render_draws(0).unwrap();
        assert_eq!(no_model.len(), 1);
        assert!(no_model[0].model_key.is_empty());
        assert!(Arc::ptr_eq(&no_model, &receiving.native_render_draws(0).unwrap()));
        let damaged = receiving.native_render_draws(bits).unwrap();
        assert_eq!(damaged[0].model_key, "DamagedActual");
        assert!(Arc::ptr_eq(&damaged, &receiving.native_render_draws(bits).unwrap()));
        assert!(
            first
                .authored_draw_models_for_conditions(0)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            first.authored_draw_models_for_conditions(bits).unwrap()[0].model_key,
            "DamagedActual"
        );
        let mut peer_parser = crate::assets::IniParser::new();
        peer_parser.parse_ini_content("Object StateVisual\n Draw = W3DModelDraw ModuleTag_Draw\n DefaultConditionState\n Model = PristinePeer\n End\n ConditionState = DAMAGED\n Model = None\n End\n End\nEnd\n", "peer_model.ini").unwrap();
        let peer_def = peer_parser.get_definition("StateVisual").unwrap();
        let mut peer = ThingTemplate::new("StateVisual");
        peer.set_authored_draw_models(peer_def.model_name.as_deref(), &peer_def.draw_modules);
        assert_eq!(peer.get_model_name(), "PristinePeer");
        assert!(!peer.has_authored_no_model());
        assert_eq!(
            peer.authored_draw_models_for_conditions(0).unwrap()[0].model_key,
            "PristinePeer"
        );
        assert!(
            peer.authored_draw_models_for_conditions(bits)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            first.authored_draw_models_for_conditions(bits).unwrap()[0].model_key,
            "DamagedActual"
        );
        let mut first_object = crate::game_logic::Object::new(
            first.clone(),
            crate::game_logic::ObjectId(42),
            crate::game_logic::Team::USA,
        );
        let peer_object = crate::game_logic::Object::new(
            peer.clone(),
            crate::game_logic::ObjectId(42),
            crate::game_logic::Team::USA,
        );
        first_object.model_condition_bits = bits;
        assert_eq!(
            first_object
                .get_template()
                .model_name_for_conditions(first_object.model_condition_bits),
            "DamagedActual"
        );
        assert_eq!(
            peer_object
                .get_template()
                .model_name_for_conditions(peer_object.model_condition_bits),
            "PristinePeer"
        );
        first_object.model_condition_bits = 0;
        assert!(
            first_object
                .get_template()
                .model_name_for_conditions(first_object.model_condition_bits)
                .is_empty()
        );
        // Immutable receiving metadata adds no bytes to positional template saves.
        let mut wire_peer = first.clone();
        wire_peer.draw.authored_draw_modules = None;
        assert_eq!(
            generals_save::codec::encode(&first).unwrap(),
            generals_save::codec::encode(&wire_peer).unwrap()
        );
    }
}
