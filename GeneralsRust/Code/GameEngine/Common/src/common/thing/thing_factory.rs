////////////////////////////////////////////////////////////////////////////////
//																			//
//  (c) 2001-2003 Electronic Arts Inc.										//
//																			//
////////////////////////////////////////////////////////////////////////////////

//! Thing factory for creating objects and drawables
//! This is how we make our things!

use crate::common::{
    global_data,
    ini::{INI, INILoadType as IniLoadType},
    random_value::get_game_logic_random_value,
    rts::{AsciiString, UnsignedShort},
    system::{
        kind_of::KindOfMask,
        subsystem_interface::{SubsystemInterface, SubsystemResult, SubsystemState},
    },
    thing::{
        module::{Drawable, Object},
        thing_template::ThingTemplate,
    },
};

use log::{debug, info, warn};
use std::{
    any::Any,
    collections::{BTreeSet, HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// Template hash size constant
const TEMPLATE_HASH_SIZE: usize = 12288;

/// Object status mask type
pub type ObjectStatusMaskType = u32;

/// Drawable status type
pub type DrawableStatus = u32;

/// Constants for drawable status
pub const DRAWABLE_STATUS_NONE: DrawableStatus = 0;

/// Constants for object status mask
pub const OBJECT_STATUS_MASK_NONE: ObjectStatusMaskType = 0;

/// Error types for thing creation
#[derive(Debug)]
pub enum ThingCreationError {
    BadArg,
    TemplateNotFound,
    CreationFailed(String),
}

impl std::fmt::Display for ThingCreationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ThingCreationError::BadArg => write!(f, "Bad argument provided"),
            ThingCreationError::TemplateNotFound => write!(f, "Template not found"),
            ThingCreationError::CreationFailed(msg) => write!(f, "Creation failed: {}", msg),
        }
    }
}

impl std::error::Error for ThingCreationError {}

/// Hash map type for thing templates
type ThingTemplateHashMap = HashMap<AsciiString, Arc<ThingTemplate>>;

/// Thing template load type for override handling
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThingLoadType {
    Normal,
    CreateOverrides,
}

/// Thing factory implementation
pub struct ThingFactory {
    first_template: Option<Arc<ThingTemplate>>,
    next_template_id: UnsignedShort,
    /// C++ master-list lookup. CREATE_OVERRIDES children never replace these
    /// master entries; they live in `override_chains` until reset.
    template_hash_map: ThingTemplateHashMap,
    /// Completed hidden overrides in source order, keyed by their master's
    /// template name. Compatibility links mirror this catalog-owned chain for
    /// legacy `getFinalOverride` readers.
    override_chains: HashMap<AsciiString, Vec<Arc<ThingTemplate>>>,
    detached_view: Option<Arc<DetachedTemplateView>>,
}

/// Immutable namespace shared by a detached factory's template readers.
pub(super) struct DetachedTemplateView {
    first_template: Option<Arc<ThingTemplate>>,
    templates: ThingTemplateHashMap,
}

impl std::fmt::Debug for DetachedTemplateView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DetachedTemplateView")
            .field("count", &self.templates.len())
            .finish()
    }
}

impl DetachedTemplateView {
    pub(super) fn find(&self, name: &AsciiString) -> Option<Arc<ThingTemplate>> {
        self.templates.get(name).cloned()
    }
}

/// Object creator callback to bridge Common ThingFactory -> GameLogic.
///
/// `create_object` is C++ `ThingFactory::newObject` after the build-variation
/// draw (ThingFactory.cpp:300-319): create with `status_bits` already set,
/// run every CreateModule's onCreate, register with the partition, then
/// initObject, in that order and exactly once.
pub trait ObjectCreator: Send + Sync {
    fn create_object(
        &self,
        template: &ThingTemplate,
        status_bits: ObjectStatusMaskType,
        team: Option<Arc<dyn Team>>,
    ) -> Result<Box<dyn Object>, ThingCreationError>;
}

/// Drawable creator callback to bridge Common ThingFactory -> GameClient.
pub trait DrawableCreator: Send + Sync {
    fn create_drawable(
        &self,
        template: &ThingTemplate,
        status_bits: DrawableStatus,
    ) -> Result<Box<dyn Drawable>, ThingCreationError>;
}

pub fn set_object_creator(creator: Option<Arc<dyn ObjectCreator>>) {
    let bridge = bridge();
    *bridge.object_creator.lock().unwrap_or_else(|p| p.into_inner()) = creator;
}

pub fn set_drawable_creator(creator: Option<Arc<dyn DrawableCreator>>) {
    let bridge = bridge();
    *bridge.drawable_creator.lock().unwrap_or_else(|p| p.into_inner()) = creator;
}

/// Map.ini / solo.ini `Object` CREATE_OVERRIDES captured from leftover
/// `ThingFactory::parseObjectDefinition`. Live spawn uses AssetManager +
/// `GameLogic.templates`, so this store is the leftover-only handoff.
#[derive(Clone, Debug)]
pub struct ObjectCreateOverride {
    pub name: String,
    pub reskin_from: String,
    pub properties: HashMap<String, String>,
}

pub type ObjectCreateOverridesLiveOverlay =
    fn(name: &str, reskin_from: &str, properties: &HashMap<String, String>);

/// Bridge slots owned by `CommonServices`.
pub(crate) struct ThingBridgeSlots {
    object_creator: Mutex<Option<Arc<dyn ObjectCreator>>>,
    drawable_creator: Mutex<Option<Arc<dyn DrawableCreator>>>,
    overrides: Mutex<Vec<ObjectCreateOverride>>,
    overlay: Mutex<Option<ObjectCreateOverridesLiveOverlay>>,
}

impl Default for ThingBridgeSlots {
    fn default() -> Self {
        Self {
            object_creator: Mutex::new(None),
            drawable_creator: Mutex::new(None),
            overrides: Mutex::new(Vec::new()),
            overlay: Mutex::new(None),
        }
    }
}

fn bridge() -> std::sync::Arc<ThingBridgeSlots> {
    std::sync::Arc::clone(
        &crate::common::common_services::common_services()
            .system
            .thing_bridge,
    )
}

pub fn register_object_create_overrides_live_overlay(overlay: ObjectCreateOverridesLiveOverlay) {
    let bridge = bridge();
    *bridge.overlay.lock().unwrap_or_else(|p| p.into_inner()) = Some(overlay);
}

pub fn leftover_object_create_overrides() -> Vec<ObjectCreateOverride> {
    let bridge = bridge();
    bridge.overrides.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

pub fn leftover_object_create_override(name: &str) -> Option<ObjectCreateOverride> {
    let bridge = bridge();
    bridge
        .overrides
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .rev()
        .find(|entry| entry.name.eq_ignore_ascii_case(name))
        .cloned()
}

pub fn clear_object_create_overrides() {
    let bridge = bridge();
    bridge.overrides.lock().unwrap_or_else(|p| p.into_inner()).clear();
}

fn record_object_create_override(
    name: &str,
    reskin_from: &str,
    properties: &HashMap<String, String>,
) {
    let bridge_slots = bridge();
    {
        let mut guard = bridge_slots.overrides.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(existing) = guard
            .iter_mut()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
        {
            existing.reskin_from = reskin_from.to_string();
            existing.properties = properties.clone();
        } else {
            guard.push(ObjectCreateOverride {
                name: name.to_string(),
                reskin_from: reskin_from.to_string(),
                properties: properties.clone(),
            });
        }
    }
    // The overlay may re-enter the override store, so release the store lock
    // above before invoking it.
    let overlay = *bridge_slots.overlay.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(overlay) = overlay {
        overlay(name, reskin_from, properties);
    }
}

mod object_properties;
pub(crate) use object_properties::consume_ini_properties;
use object_properties::{capture_object_block_properties, skip_ini_block};

impl ThingFactory {
    pub fn new() -> Self {
        Self {
            first_template: None,
            next_template_id: 1, // Not zero!
            template_hash_map: HashMap::with_capacity(TEMPLATE_HASH_SIZE),
            override_chains: HashMap::new(),
            detached_view: None,
        }
    }

    /// Compatibility read view of already-admitted receiving definitions.
    /// Copies fresh identity links and shares immutable typed ModuleData. This
    /// never parses content, allocates name keys, or publishes a factory.
    pub(super) fn from_receiving_versions<'a>(
        versions: impl IntoIterator<Item = &'a ThingTemplate>,
        next_template_id: UnsignedShort,
    ) -> Self {
        fn historical_parent(
            source: &Arc<ThingTemplate>,
            copies: &mut HashMap<*const ThingTemplate, Arc<ThingTemplate>>,
        ) -> Arc<ThingTemplate> {
            let mut chain = Vec::new();
            let mut cursor = Some(Arc::clone(source));
            while let Some(template) = cursor {
                if copies.contains_key(&Arc::as_ptr(&template)) {
                    break;
                }
                cursor = template.get_reskinned_from().cloned();
                chain.push(template);
            }
            for source in chain.into_iter().rev() {
                let mut copy = ThingTemplate::new();
                copy.set_template_id(source.get_template_id());
                copy.set_template_name(source.get_name().clone());
                copy.copy_from(&source);
                if let Some(parent) = source.get_reskinned_from() {
                    copy.set_detached_reskin_parent(Arc::clone(&copies[&Arc::as_ptr(parent)]));
                }
                copies.insert(Arc::as_ptr(&source), Arc::new(copy));
            }
            Arc::clone(&copies[&Arc::as_ptr(source)])
        }
        let sources = versions.into_iter().collect::<Vec<_>>();
        // The weak namespace reference exists before any template is built;
        // it becomes usable only after this private construction is complete.
        let owner = Arc::new_cyclic(|identity| {
            let mut templates = ThingTemplateHashMap::with_capacity(TEMPLATE_HASH_SIZE);
            let mut historical = HashMap::new();
            let mut pending: Vec<usize> = (0..sources.len()).collect();
            while !pending.is_empty() {
                let before = pending.len();
                pending.retain(|&index| {
                    let source = sources[index];
                    let parent = match source.get_reskinned_from() {
                        Some(parent) => match templates.get(parent.get_name()) {
                            Some(parent) => Some(Arc::clone(parent)),
                            None => return true,
                        },
                        None => None,
                    };
                    let mut template = ThingTemplate::new();
                    template.set_template_id(source.get_template_id());
                    template.set_template_name(source.get_name().clone());
                    template.copy_from(source);
                    if index > 0 {
                        template.set_detached_next(
                            identity.clone(),
                            sources[index - 1].get_name().clone(),
                        );
                    }
                    if let Some(parent) = parent {
                        template.set_detached_reskin_parent(parent);
                    }
                    let name = template.get_name().clone();
                    assert!(
                        templates.insert(name.clone(), Arc::new(template)).is_none(),
                        "Duplicate Thing Template name found: {name}"
                    );
                    false
                });
                if pending.len() == before {
                    // An override may reskin from an older version of a name
                    // that is also current in this view. Break the apparent
                    // name cycle with an owner-local copy of that older chain.
                    let index = pending.remove(0);
                    let source = sources[index];
                    let parent = historical_parent(
                        source.get_reskinned_from().expect("unresolved parent"),
                        &mut historical,
                    );
                    let mut template = ThingTemplate::new();
                    template.set_template_id(source.get_template_id());
                    template.set_template_name(source.get_name().clone());
                    template.copy_from(source);
                    if index > 0 {
                        template.set_detached_next(
                            identity.clone(),
                            sources[index - 1].get_name().clone(),
                        );
                    }
                    template.set_detached_reskin_parent(parent);
                    let name = template.get_name().clone();
                    assert!(
                        templates.insert(name.clone(), Arc::new(template)).is_none(),
                        "Duplicate Thing Template name found: {name}"
                    );
                }
            }
            let first_template = sources
                .last()
                .and_then(|source| templates.get(source.get_name()).cloned());
            DetachedTemplateView {
                first_template,
                templates,
            }
        });
        let mut view = Self::new();
        view.first_template = owner.first_template.clone();
        view.template_hash_map = owner.templates.clone();
        view.override_chains.clear();
        view.detached_view = Some(owner);
        view.next_template_id = next_template_id;
        view
    }

    fn build_new_template(&mut self, name: &str) -> ThingTemplate {
        let mut new_template = ThingTemplate::new();

        // If default master is present, copy data from it. C++ uses the master
        // lookup here, not a final override node.
        if let Some(default_template) = self.master_template("DefaultThingTemplate") {
            new_template.copy_from(&default_template);
            new_template.set_copied_from_default();
        }

        // Give template a unique identifier
        new_template.set_template_id(self.next_template_id);
        self.next_template_id += 1;
        debug_assert!(self.next_template_id != 0, "Template ID wrapped to zero");
        new_template.set_template_name(AsciiString::from(name));
        new_template
    }

    /// Create a new template with the given name
    pub fn new_template(&mut self, name: &str) -> Arc<ThingTemplate> {
        let new_template = self.build_new_template(name);
        self.add_template(Arc::new(new_template));
        self.master_template(name)
            .expect("newly-added ThingTemplate missing")
    }

    /// Copy `source` the way C++ `*newTemplate = *child` does for a hidden
    /// override: scalar/module data plus the source template name and ID, but
    /// not the master's next-template list link or its override-link cell.
    fn clone_for_override(source: &ThingTemplate) -> ThingTemplate {
        let mut clone = ThingTemplate::new();
        clone.copy_from(source);
        clone.set_template_id(source.get_template_id());
        clone.set_template_name(source.get_name().clone());
        clone
    }

    /// Master-list lookup, exactly the node C++ `findTemplate` keeps in its
    /// hash map. Overrides never replace this entry.
    pub fn master_template(&self, name: &str) -> Option<Arc<ThingTemplate>> {
        self.template_hash_map.get(name).cloned()
    }

    /// Completed hidden overrides in declaration order. The master is not
    /// included; reset drops this entire chain for ordinary templates.
    pub fn template_override_chain(&self, name: &str) -> Option<&[Arc<ThingTemplate>]> {
        self.override_chains.get(name).map(Vec::as_slice)
    }

    /// Effective lookup used by Rust consumers that need the data C++ reaches
    /// through `Overridable::getFinalOverride`.
    pub fn find_effective_template(&self, name: &str) -> Option<Arc<ThingTemplate>> {
        self.override_chains
            .get(name)
            .and_then(|chain| chain.last())
            .cloned()
            .or_else(|| self.master_template(name))
    }

    fn effective_template_for_master(
        &self,
        master: &Arc<ThingTemplate>,
    ) -> Option<Arc<ThingTemplate>> {
        self.override_chains
            .get(master.get_name())
            .and_then(|chain| chain.last())
            .cloned()
            .or_else(|| Some(Arc::clone(master)))
    }

    fn complete_override(
        &mut self,
        master: &Arc<ThingTemplate>,
        template: ThingTemplate,
    ) -> Arc<ThingTemplate> {
        let parent = self
            .effective_template_for_master(master)
            .expect("master template must have an effective node");
        let completed = Arc::new(template);
        parent.set_next_override(Some(Arc::clone(&completed)));
        self.override_chains
            .entry(master.get_name().clone())
            .or_default()
            .push(Arc::clone(&completed));
        completed
    }

    /// Create a new completed override template. Parsing uses the same copy
    /// rules but stages its mutable candidate before committing it here, so
    /// `Arc::make_mut` can never detach live catalog data from the chain.
    pub fn new_override(
        &mut self,
        thing_template: Arc<ThingTemplate>,
    ) -> Result<Arc<ThingTemplate>, String> {
        let name = thing_template.get_name().clone();
        let Some(master) = self.master_template(name.as_str()) else {
            return Err(format!("Template '{}' not in master list", name));
        };
        let parent = self
            .effective_template_for_master(&master)
            .expect("master template must have an effective node");
        let mut new_template = Self::clone_for_override(parent.as_ref());
        new_template.set_copied_from_default();
        new_template.mark_as_override();
        Ok(self.complete_override(&master, new_template))
    }

    /// Get the first template in the list
    pub fn first_template(&self) -> Option<&Arc<ThingTemplate>> {
        self.first_template.as_ref()
    }

    /// C++ `findTemplate` master-list lookup. Hidden overrides do not replace
    /// this entry; use `find_effective_template` where the caller needs the
    /// data C++ reaches through `getFinalOverride`.
    pub fn find_template(&self, name: &str, check: bool) -> Option<Arc<ThingTemplate>> {
        if let Some(template) = self.master_template(name) {
            return Some(template);
        }

        #[cfg(feature = "load_test_assets")]
        {
            const TEST_STRING: &str = "TEST_";
            if name.starts_with(TEST_STRING) {
                // Create test template on demand
                let mut template = self.new_template("Un-namedTemplate");
                template.init_for_lta(&AsciiString::from(name));

                // Update hash map
                self.template_hash_map.remove("Un-namedTemplate");
                self.template_hash_map
                    .insert(AsciiString::from(name), template.clone());

                return Some(template);
            }
        }

        if check && !name.is_empty() {
            panic!("Failed to find thing template {} (case sensitive)", name);
        }

        None
    }

    /// Find template by ID
    pub fn find_by_template_id(&self, id: UnsignedShort) -> Option<Arc<ThingTemplate>> {
        let mut current = self.first_template.clone();
        while let Some(template) = current {
            if template.get_template_id() == id {
                return Some(template.clone());
            }
            current = template.get_next_template();
        }
        None
    }

    /// Create a new object from template
    pub fn new_object(
        &self,
        template: &ThingTemplate,
        team: Option<Arc<dyn Team>>,
        status_bits: ObjectStatusMaskType,
    ) -> Result<Box<dyn Object>, ThingCreationError> {
        // Hold an optional Arc to a variation template if we find one
        let variation_holder: Option<Arc<ThingTemplate>>;

        let variations = template.get_build_variations();
        let final_template = if !variations.is_empty() {
            // C++ ThingFactory::newObject (ThingFactory.cpp:289-292) always
            // draws GameLogicRandomValue(0, size-1), including size == 1.
            let max = variations.len().saturating_sub(1) as i32;
            let index = get_game_logic_random_value(0, max) as usize;
            if let Some(variation_name) = variations.get(index) {
                if let Some(variation) = self.find_template(variation_name.as_str(), false) {
                    variation_holder = Some(variation);
                    // Return reference to the held variation
                    let Some(variation_holder) = variation_holder.as_deref() else {
                        return Err(ThingCreationError::TemplateNotFound);
                    };
                    variation_holder
                } else {
                    variation_holder = None;
                    template
                }
            } else {
                variation_holder = None;
                template
            }
        } else {
            variation_holder = None;
            template
        };
        let _ = &variation_holder; // suppress unused_assignments

        // Verify template is not drawable-only
        if final_template.is_kind_of_mask(KindOfMask::DRAWABLE_ONLY.bits() as u64) {
            return Err(ThingCreationError::CreationFailed(format!(
                "Cannot create Objects with template {}, only Drawables",
                final_template.get_name()
            )));
        }

        // C++ ThingFactory.cpp:300-319 after the variation draw:
        // friend_createObject (statusBits set before onCreate), every
        // CreateModule's onCreate, PartitionManager::registerObject, then
        // initObject. The installed ObjectCreator owns that whole birth, once.
        self.create_object_impl(final_template, status_bits, team)
    }

    /// Create a new drawable from template
    pub fn new_drawable(
        &self,
        template: &ThingTemplate,
        status_bits: DrawableStatus,
    ) -> Result<Box<dyn Drawable>, ThingCreationError> {
        // Create the drawable (this would interface with GameClient)
        let drawable = self.create_drawable_impl(template, status_bits)?;

        Ok(drawable)
    }

    /// Parse object definition from INI
    pub fn parse_object_definition(
        &mut self,
        ini: &mut INI,
        name: &str,
        reskin_from: &str,
    ) -> Result<(), String> {
        self.parse_object_definition_with_factory(ini, name, reskin_from, None)
    }

    #[cfg(test)]
    pub(super) fn parse_object_definition_with_module_factory(
        &mut self,
        ini: &mut INI,
        name: &str,
        reskin_from: &str,
        module_factory: &mut crate::common::thing::module_factory::ModuleFactory,
    ) -> Result<(), String> {
        self.parse_object_definition_with_factory(ini, name, reskin_from, Some(module_factory))
    }

    fn parse_object_definition_with_factory(
        &mut self,
        ini: &mut INI,
        name: &str,
        reskin_from: &str,
        mut module_factory: Option<&mut crate::common::thing::module_factory::ModuleFactory>,
    ) -> Result<(), String> {
        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            // Set global variable for debugging
            // TheThingTemplateBeingParsedName = name.clone();
        }

        enum ParseTarget {
            NewMaster(ThingTemplate),
            Override {
                master: Arc<ThingTemplate>,
                template: ThingTemplate,
            },
        }

        let override_load = ini.get_load_type() == IniLoadType::CreateOverrides;
        // Find existing master or create a new master-list node. Unlike the
        // old Arc reinsertion path, CREATE_OVERRIDES never replaces this map
        // entry: a completed child is committed to the catalog chain below.
        let mut target = if let Some(existing) = self.master_template(name) {
            if !override_load {
                // Bounded deviation: interactive C++ DEBUG_CRASH Abort ends the
                // load before initFromINI. Release C++ compiles the diagnostic
                // out and reparses the same master allocation; immutable Arc
                // masters cannot reproduce that without stable-handle redesign.
                return Err(format!(
                    "[LINE: {} in '{}'] Duplicate factionunit {} found!",
                    ini.get_line_num(),
                    ini.get_filename(),
                    name
                ));
            } else {
                let parent = self
                    .find_effective_template(name)
                    .expect("existing master must have an effective node");
                let mut template = Self::clone_for_override(parent.as_ref());
                template.set_copied_from_default();
                template.mark_as_override();
                ParseTarget::Override {
                    master: existing,
                    template,
                }
            }
        } else {
            // Stage a new master before publishing it. The initial parse is
            // therefore the same Arc retained by the master list and lookup;
            // no Arc::make_mut clone can split list, map, and caller identity.
            let mut template = self.build_new_template(name);
            if override_load {
                // C++ ThingFactory.cpp:360-365 — mark so reset() deletes map-only templates.
                template.mark_as_override();
            }
            ParseTarget::NewMaster(template)
        };

        // Handle reskinning. Both branches consume the authored block before
        // reporting a parse error so the INI cursor remains aligned with C++.
        if !reskin_from.is_empty() {
            if let Some(reskin_template) = self.master_template(reskin_from) {
                let properties = consume_ini_properties(ini);
                let tmpl = match &mut target {
                    ParseTarget::NewMaster(template) | ParseTarget::Override { template, .. } => template,
                };
                tmpl.copy_from(&reskin_template);
                tmpl.set_copied_from_default();
                tmpl.set_reskinned_from(reskin_template);
                tmpl.parse_reskin_fields_for_load_with_factory(
                    &properties,
                    ini.get_load_type(),
                    module_factory.as_deref_mut(),
                )?;

                if override_load {
                    record_object_create_override(name, reskin_from, &properties);
                }
            } else {
                return Err(format!(
                    "ObjectReskin must come after the original Object ({}, {})",
                    reskin_from, name
                ));
            }
        } else {
            // Regular initialization -- parse INI fields into the template.
            // C++ does: ini->initFromINI(self, self->getFieldParse()).
            let properties = consume_ini_properties(ini);
            let tmpl = match &mut target {
                ParseTarget::NewMaster(template) | ParseTarget::Override { template, .. } => template,
            };
            let parse_result = tmpl.parse_object_fields_for_load_with_factory(
                &properties,
                ini.get_load_type(),
                module_factory.as_deref_mut(),
            );
            parse_result?;

            if override_load {
                record_object_create_override(name, reskin_from, &properties);
            }
        }

        // Validate and resolve the exact node that will be visible. Override
        // children are committed only after their data is complete, preventing
        // Arc::make_mut from cloning parsed fields into a detached snapshot.
        match &mut target {
            ParseTarget::NewMaster(template) => {
                template.validate();
                if override_load {
                    // C++ ThingFactory.cpp:404-407
                    template.resolve_names();
                }
                let completed = std::mem::replace(template, ThingTemplate::new());
                self.add_template(Arc::new(completed));
            }
            ParseTarget::Override { master, template } => {
                template.validate();
                // C++ ThingFactory.cpp:404-407 resolves this declaration before
                // a later Object or Solo file can introduce a missing row.
                template.resolve_names();
                let completed = std::mem::replace(template, ThingTemplate::new());
                self.complete_override(master, completed);
            }
        }

        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            // Clear global variable
            // TheThingTemplateBeingParsedName.clear();
        }

        Ok(())
    }

    /// Add template to the database
    fn add_template(&mut self, mut template: Arc<ThingTemplate>) {
        // Check for duplicates
        if self.template_hash_map.contains_key(template.get_name()) {
            panic!(
                "Duplicate Thing Template name found: {}",
                template.get_name()
            );
        }

        // Link to list
        Arc::make_mut(&mut template).set_next_template(self.first_template.clone());

        // Add to hash map
        self.template_hash_map
            .insert(template.get_name().clone(), template.clone());

        // Update first template
        self.first_template = Some(template);
    }

    /// Free all template database data
    #[allow(dead_code)]
    fn free_database(&mut self) {
        // Clear all templates
        self.first_template = None;
        self.template_hash_map.clear();
        self.override_chains.clear();
        self.detached_view = None;
    }

    /// Implementation detail - create object
    fn create_object_impl(
        &self,
        _template: &ThingTemplate,
        _status_bits: ObjectStatusMaskType,
        _team: Option<Arc<dyn Team>>,
    ) -> Result<Box<dyn Object>, ThingCreationError> {
        let bridge = bridge();
        let creator = bridge
            .object_creator
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .ok_or_else(|| {
                ThingCreationError::CreationFailed("Object creator not registered".to_string())
            })?;
        creator.create_object(_template, _status_bits, _team)
    }

    /// Implementation detail - create drawable
    fn create_drawable_impl(
        &self,
        _template: &ThingTemplate,
        _status_bits: DrawableStatus,
    ) -> Result<Box<dyn Drawable>, ThingCreationError> {
        let bridge = bridge();
        let creator = bridge
            .drawable_creator
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .ok_or_else(|| {
                ThingCreationError::CreationFailed("Drawable creator not registered".to_string())
            })?;
        creator.create_drawable(_template, _status_bits)
    }
}

impl SubsystemInterface for ThingFactory {
    fn name(&self) -> &str {
        "ThingFactory"
    }

    fn init(&mut self) -> SubsystemResult<()> {
        // Initialization if needed
        Ok(())
    }

    fn reset(&mut self) -> SubsystemResult<()> {
        clear_object_create_overrides();

        // C++ Overridable::deleteOverrides preserves a non-override master but
        // destroys every hidden child beneath it. Clear the compatibility links
        // before dropping the catalog-owned chain arcs.
        let mut map_only_names = Vec::new();
        for (name, template) in &self.template_hash_map {
            if template.is_override() {
                map_only_names.push(name.clone());
            }
            if !template.has_frozen_override_link() {
                template.delete_overrides();
            }
        }
        self.override_chains.clear();

        for name in map_only_names {
            self.template_hash_map.remove(&name);
        }

        // Map-only masters are prepended after boot content, so they form the
        // head segment in C++ master-list order. Skip that segment instead of
        // selecting an arbitrary HashMap value.
        if self
            .first_template
            .as_ref()
            .is_some_and(|template| template.is_override())
        {
            let mut cursor = self
                .first_template
                .as_ref()
                .and_then(|template| template.get_next_template());
            let mut replacement = None;
            while let Some(template) = cursor {
                if !template.is_override()
                    && self
                        .template_hash_map
                        .get(template.get_name())
                        .is_some_and(|mapped| Arc::ptr_eq(mapped, &template))
                {
                    replacement = Some(template);
                    break;
                }
                cursor = template.get_next_template();
            }
            self.first_template = replacement;
        }
        Ok(())
    }

    fn update(&mut self, _delta_time: std::time::Duration) -> SubsystemResult<()> {
        // No regular updates needed
        Ok(())
    }

    fn shutdown(&mut self) -> SubsystemResult<()> {
        // Clean up resources
        self.template_hash_map.clear();
        self.first_template = None;
        self.detached_view = None;
        Ok(())
    }

    fn state(&self) -> SubsystemState {
        SubsystemState::Running // Simplified for now
    }

    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self as &(dyn Any + Send + Sync)
    }

    fn as_any_mut(&mut self) -> &mut (dyn Any + Send + Sync) {
        self as &mut (dyn Any + Send + Sync)
    }

    fn post_process_load(&mut self) -> SubsystemResult<()> {
        // C++ ThingFactory::postProcessLoad walks the master list (newest
        // source master first), not hash-table order. Mutate the map-owned Arc
        // in that order; compatibility duplicate reparse may still leave an
        // older list node with the same name, so names are the join key here.
        let mut ordered_names = Vec::new();
        let mut cursor = self.first_template.clone();
        while let Some(template) = cursor {
            ordered_names.push(template.get_name().clone());
            cursor = template.get_next_template();
        }
        for name in ordered_names {
            if let Some(template) = self.template_hash_map.get_mut(&name) {
                Arc::make_mut(template).resolve_names();
            }
        }

        Ok(())
    }
}

/// Forward declaration for Team
pub trait Team: Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn team_id(&self) -> Option<u32> {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ObjectDeclaration {
    name: String,
    reskin_from: Option<String>,
}

/// Guard over the instance's `ThingFactory` slot; holds its own `Arc` to the lock.
pub struct ThingFactoryGuard {
    guard: crate::common::owned_lock::OwnedMutexGuard<Option<ThingFactory>>,
}

impl ThingFactoryGuard {
    fn from_arc(
        owner: Arc<parking_lot::Mutex<Option<ThingFactory>>>,
    ) -> Result<Self, std::sync::PoisonError<()>> {
        Ok(Self { guard: owner.lock_arc() })
    }

    fn try_from_arc(owner: Arc<parking_lot::Mutex<Option<ThingFactory>>>) -> Option<Self> {
        Some(Self { guard: owner.try_lock_arc()? })
    }
}

impl std::ops::Deref for ThingFactoryGuard {
    type Target = Option<ThingFactory>;
    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

impl std::ops::DerefMut for ThingFactoryGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.guard
    }
}

fn active_thing_factory_slot() -> Arc<parking_lot::Mutex<Option<ThingFactory>>> {
    Arc::clone(&crate::common::common_services::common_services().thing_factory)
}

/// Get the global thing factory instance (active CommonServices bag).
pub fn get_thing_factory() -> Result<ThingFactoryGuard, std::sync::PoisonError<()>> {
    ThingFactoryGuard::from_arc(active_thing_factory_slot())
}

/// Non-blocking lock so map-load bridge width lookup can fail-open.
/// Returns None when CommonServices is unbound (does not panic).
pub fn try_get_thing_factory() -> Option<ThingFactoryGuard> {
    let services = crate::common::common_services::try_common_services()?;
    ThingFactoryGuard::try_from_arc(Arc::clone(&services.thing_factory))
}

/// Replay top-level Locomotor lines into AI module data after the GameLogic hook is registered.
pub fn apply_stored_locomotors_to_all_templates() {
    let Ok(mut factory_guard) = get_thing_factory() else {
        return;
    };
    let Some(factory) = factory_guard.as_mut() else {
        return;
    };
    for template in factory.template_hash_map.values_mut() {
        // Avoid detaching the lookup entry from the master list for a replay
        // that has nothing to apply.
        if template.locomotor_sets().is_empty() {
            continue;
        }
        let template = Arc::make_mut(template);
        if let Err(err) = template.apply_stored_locomotors_to_ai_module() {
            warn!("Failed to apply stored locomotors: {err}");
        }
    }
}

/// Initialize the global thing factory
pub fn init_thing_factory() -> Result<(), String> {
    init_thing_factory_inner(None)
}

/// Parse startup content against an explicit native constructor catalog. The
/// catalog is never published; immutable typed module data belongs to templates.
pub fn init_thing_factory_with_module_factory(
    module_factory: &mut crate::common::thing::module_factory::ModuleFactory,
) -> Result<(), String> {
    init_thing_factory_inner(Some(module_factory))
}

fn init_thing_factory_inner(
    module_factory: Option<&mut crate::common::thing::module_factory::ModuleFactory>,
) -> Result<(), String> {
    let mut factory = ThingFactory::new();
    factory
        .init()
        .map_err(|e| format!("Failed to initialize thing factory: {:?}", e))?;

    let loaded = load_runtime_object_templates_with_module_factory(&mut factory, module_factory)?;
    if loaded > 0 {
        // C++ ThingFactory is quiet on retail boot; keep the count at debug.
        debug!("ThingFactory loaded {} object declarations", loaded);
    } else {
        debug!("ThingFactory initialized without runtime object declarations");
    }

    let mut factory_guard = get_thing_factory().map_err(|_| "Failed to lock thing factory")?;
    *factory_guard = Some(factory);
    Ok(())
}

/// Shutdown the global thing factory
pub fn shutdown_thing_factory() {
    if let Ok(mut factory_guard) = get_thing_factory() {
        *factory_guard = None;
    }
}

/// C++ `Data/INI/Object/System.ini` drawable-only objects used by FXList
/// (`GenericTracer` → `W3DTracerDraw`, `GenericRope` → `W3DRopeDraw`).
pub const SYSTEM_INI_DRAWABLE_ONLY_FALLBACK: &str = r#"
Object GenericTracer

  KindOf = DRAWABLE_ONLY
  EditorSorting = SYSTEM
  Draw          = W3DTracerDraw            ModuleTag_01
    ;nothing
  End

End

Object GenericRope

  KindOf = DRAWABLE_ONLY
  EditorSorting = SYSTEM
  Draw          = W3DRopeDraw            ModuleTag_01
    ;nothing
  End

End
"#;

const SYSTEM_INI_CANDIDATES: &[&str] = &[
    "windows_game/extracted_big_files/INIZH/Data/INI/Object/System.ini",
    "windows_game/extracted_big_files_v2/INI/Object/System.ini",
    "../windows_game/extracted_big_files/INIZH/Data/INI/Object/System.ini",
    "../../windows_game/extracted_big_files/INIZH/Data/INI/Object/System.ini",
    "../../../windows_game/extracted_big_files/INIZH/Data/INI/Object/System.ini",
    "../../../../windows_game/extracted_big_files/INIZH/Data/INI/Object/System.ini",
    "Data/INI/Object/System.ini",
];

fn template_missing_object_fields(template: &ThingTemplate) -> bool {
    template.get_draw_module_info().is_empty()
        && template.get_behavior_module_info().is_empty()
        && template.get_kindof_bits() == 0
}

/// Create an empty ThingFactory singleton if none exists (does **not** scan all Object INI).
pub fn ensure_thing_factory_exists() -> bool {
    let Ok(mut guard) = get_thing_factory() else {
        return false;
    };
    if guard.is_none() {
        *guard = Some(ThingFactory::new());
    }
    guard.is_some()
}

fn read_system_ini_text() -> Option<String> {
    let mut search_roots = Vec::new();
    if let Ok(cwd) = env::current_dir() {
        search_roots.push(cwd);
    }
    if let Ok(manifest) = env::var("CARGO_MANIFEST_DIR") {
        search_roots.push(PathBuf::from(manifest));
    }
    for root in &search_roots {
        for rel in SYSTEM_INI_CANDIDATES {
            let path = root.join(rel);
            if let Ok(text) = fs::read_to_string(&path) {
                if text.contains("Object GenericTracer") {
                    return Some(text);
                }
            }
        }
    }
    None
}

/// Load C++ `System.ini` GenericTracer/GenericRope (disk if present, else fallback text).
/// Safe to call from tests without `init_thing_factory` (which scans every Object INI).
pub fn ensure_system_ini_drawable_only_templates() -> bool {
    if !ensure_thing_factory_exists() {
        return false;
    }
    if let Some(text) = read_system_ini_text() {
        load_templates_from_ini_text(&text, "System.ini");
    } else {
        load_templates_from_ini_text(SYSTEM_INI_DRAWABLE_ONLY_FALLBACK, "System.ini");
    }
    generic_tracer_template_matches_system_ini()
}

/// Load the same System.ini drawable-only compatibility templates into an
/// explicitly supplied Common instance, without consulting the active bag.
pub fn ensure_system_ini_drawable_only_templates_in(
    common: &crate::common::common_services::CommonServices,
) -> bool {
    let text = read_system_ini_text()
        .unwrap_or_else(|| SYSTEM_INI_DRAWABLE_ONLY_FALLBACK.to_string());
    let mut guard = common.thing_factory.lock();
    if guard.is_none() {
        *guard = Some(ThingFactory::new());
    }
    let Some(factory) = guard.as_mut() else {
        return false;
    };
    factory.load_ini_text(&text);
    let Some(template) = factory.find_template("GenericTracer", false) else {
        return false;
    };
    let drawable_only = (template.get_kindof_mask()
        & crate::common::system::kind_of::KindOfMask::DRAWABLE_ONLY.bits())
        != 0;
    let has_tracer_draw = template.get_draw_module_info().iter().any(|entry| {
        entry.name.as_str().eq_ignore_ascii_case("W3DTracerDraw")
            && entry
                .module_tag
                .as_str()
                .eq_ignore_ascii_case("ModuleTag_01")
    });
    drawable_only && has_tracer_draw
}

/// True when GenericTracer is DRAWABLE_ONLY with Draw = W3DTracerDraw ModuleTag_01.
pub fn generic_tracer_template_matches_system_ini() -> bool {
    let Ok(guard) = get_thing_factory() else {
        return false;
    };
    let Some(factory) = guard.as_ref() else {
        return false;
    };
    let Some(template) = factory.find_template("GenericTracer", false) else {
        return false;
    };
    let drawable_only = (template.get_kindof_mask()
        & crate::common::system::kind_of::KindOfMask::DRAWABLE_ONLY.bits())
        != 0;
    let has_tracer_draw = template.get_draw_module_info().iter().any(|entry| {
        entry.name.as_str().eq_ignore_ascii_case("W3DTracerDraw")
            && entry
                .module_tag
                .as_str()
                .eq_ignore_ascii_case("ModuleTag_01")
    });
    drawable_only && has_tracer_draw
}

impl ThingFactory {
    /// Parse `Object` / `ObjectReskin` blocks into this factory (fills empty shells).
    pub fn load_ini_text(&mut self, content: &str) -> usize {
        self.load_ini_text_inner(content, None)
    }

    pub fn load_ini_text_with_module_factory(
        &mut self,
        content: &str,
        module_factory: &mut crate::common::thing::module_factory::ModuleFactory,
    ) -> usize {
        self.load_ini_text_inner(content, Some(module_factory))
    }

    fn load_ini_text_inner(
        &mut self,
        content: &str,
        mut module_factory: Option<&mut crate::common::thing::module_factory::ModuleFactory>,
    ) -> usize {
        let factory = self;
        let mut loaded = 0usize;
        let lines: Vec<&str> = content.lines().collect();
        let mut index = 0usize;

        while index < lines.len() {
            let line = strip_ini_comment(lines[index]).trim();
            if line.is_empty() {
                index += 1;
                continue;
            }

            let raw_tokens: Vec<&str> = line.split_whitespace().collect();
            let tokens: Vec<&str> = raw_tokens.iter().copied().filter(|t| *t != "=").collect();
            let Some(keyword) = tokens.first().copied() else {
                index += 1;
                continue;
            };

            // C++ INI declarations are `Object <name>`.  A leading
            // `Object = <name>` line is a property of a foreign block — a
            // CommandButton `Object = ...` reference or a Prerequisites list
            // entry.  Treating it as a declaration fabricated prereq-less
            // templates that shadowed the real authored blocks (the merged
            // retail System.ini is full of CommandButton references), so
            // only the equals-free declaration form may start a block here.
            if raw_tokens.len() >= 2 && raw_tokens[1] == "=" {
                index += 1;
                continue;
            }
            if keyword.eq_ignore_ascii_case("Object") {
                if let Some(name) = tokens.get(1) {
                    let (properties, end_idx) = parse_object_block_properties(&lines, index + 1);
                    let existing = factory.find_template(name, false);
                    let should_fill = existing
                        .as_ref()
                        .map(|tmpl| template_missing_object_fields(tmpl))
                        .unwrap_or(true);
                    if should_fill {
                        let mut tmpl = existing.unwrap_or_else(|| factory.new_template(name));
                        {
                            let tmpl_ref = Arc::make_mut(&mut tmpl);
                            if let Err(err) = tmpl_ref.parse_object_fields_for_load_with_factory(
                                &properties,
                                IniLoadType::Overwrite,
                                module_factory.as_deref_mut(),
                            ) {
                                warn!("Skipping object '{}': {}", name, err);
                                index = end_idx;
                                continue;
                            }
                        }
                        factory
                            .template_hash_map
                            .insert(AsciiString::from(*name), tmpl);
                        loaded += 1;
                    }
                    index = end_idx;
                    continue;
                }
                index = skip_ini_block(&lines, index + 1);
                continue;
            }

            if keyword.eq_ignore_ascii_case("ObjectReskin") {
                if let Some(name) = tokens.get(1) {
                    let (properties, end_idx) = parse_object_block_properties(&lines, index + 1);
                    if factory.find_template(name, false).is_none() {
                        let mut tmpl = factory.new_template(name);
                        if let Some(source) = tokens.get(2) {
                            if let Some(parent) = factory.find_template(source, false) {
                                let tmpl_ref = Arc::make_mut(&mut tmpl);
                                tmpl_ref.copy_from(&parent);
                                tmpl_ref.set_copied_from_default();
                                tmpl_ref.set_reskinned_from(parent);
                            }
                        }
                        {
                            let tmpl_ref = Arc::make_mut(&mut tmpl);
                            if let Err(err) = tmpl_ref.parse_reskin_fields_for_load_with_factory(
                                &properties,
                                IniLoadType::Overwrite,
                                module_factory.as_deref_mut(),
                            ) {
                                warn!("Skipping object reskin '{}': {}", name, err);
                                index = end_idx;
                                continue;
                            }
                        }
                        factory
                            .template_hash_map
                            .insert(AsciiString::from(*name), tmpl);
                        loaded += 1;
                    }
                    index = end_idx;
                    continue;
                }
                index = skip_ini_block(&lines, index + 1);
                continue;
            }

            index += 1;
        }

        if loaded > 0 {
            // Per-INI-file loads can fire hundreds of times during Object/*.ini
            // admission; C++ does not spam stdout. Gate behind debug.
            debug!(
                "ThingFactory loaded {} object templates from INI text",
                loaded
            );
        }
        loaded
    }
}

/// Load object templates from raw INI text content (e.g. extracted from BIG archives).
///
/// This parses `Object <Name> ... End` and `ObjectReskin <Name> <Source> ... End` blocks
/// from the provided text, creates ThingTemplates, and populates them with property data
/// (KindOf, BuildCost, VisionRange, geometry, etc.) by calling
/// `parse_object_fields_from_ini` on each block's key=value pairs.
///
/// Returns the number of templates created or filled. Existing **empty** name-only
/// shells (from `load_runtime_object_templates`) are filled in place.
pub fn load_templates_from_ini_text(content: &str, _source_name: &str) -> usize {
    if !ensure_thing_factory_exists() {
        return 0;
    }
    let mut factory_guard = match get_thing_factory() {
        Ok(g) => g,
        Err(_) => return 0,
    };
    match factory_guard.as_mut() {
        Some(factory) => factory.load_ini_text(content),
        None => 0,
    }
}

/// Compatibility content residence with explicitly supplied parsing authority.
/// No module catalog is installed globally and no already-parsed data is repaired.
pub fn load_templates_from_ini_text_with_module_factory(
    content: &str,
    _source_name: &str,
    module_factory: &mut crate::common::thing::module_factory::ModuleFactory,
) -> usize {
    if !ensure_thing_factory_exists() {
        return 0;
    }
    let Ok(mut guard) = get_thing_factory() else {
        return 0;
    };
    guard.as_mut().map_or(0, |factory| {
        factory.load_ini_text_with_module_factory(content, module_factory)
    })
}

/// Parse properties from an Object/ObjectReskin block into a HashMap.
///
/// Returns `(properties, end_line_index)` where `end_line_index` is the line
/// *after* the closing `End`.
pub(super) fn parse_object_block_properties(
    lines: &[&str],
    start: usize,
) -> (HashMap<String, String>, usize) {
    let (fields, next, _) = capture_object_block_properties(lines, start);
    (fields, next)
}

pub(super) fn try_parse_object_block_properties(
    lines: &[&str],
    start: usize,
) -> Result<(HashMap<String, String>, usize), String> {
    let (fields, next, terminated) = capture_object_block_properties(lines, start);
    if terminated {
        Ok((fields, next))
    } else {
        Err("Unterminated receiving Object declaration".to_owned())
    }
}

fn load_runtime_object_templates_with_module_factory(
    factory: &mut ThingFactory,
    mut module_factory: Option<&mut crate::common::thing::module_factory::ModuleFactory>,
) -> Result<usize, String> {
    let sources = discover_object_ini_sources();

    let mut declarations = Vec::new();
    for path in sources {
        let contents = match fs::read_to_string(&path) {
            Ok(contents) => contents,
            Err(err) => {
                warn!("Failed to read object INI '{}': {}", path.display(), err);
                continue;
            }
        };

        let mut parsed = parse_object_declarations(&contents);
        if parsed.is_empty() {
            debug!(
                "No object declarations discovered in '{}'",
                path.to_string_lossy()
            );
        }
        declarations.append(&mut parsed);
    }
    for contents in read_vfs_object_ini_bodies() {
        declarations.append(&mut parse_object_declarations(&contents));
    }

    let mut seen = HashSet::new();
    let mut bases = Vec::new();
    let mut reskins = Vec::new();
    for declaration in declarations {
        let normalized = declaration.name.to_ascii_lowercase();
        if !seen.insert(normalized) {
            continue;
        }
        if declaration.reskin_from.is_some() {
            reskins.push(declaration);
        } else {
            bases.push(declaration);
        }
    }

    let mut loaded = 0usize;
    for declaration in bases.into_iter().chain(reskins.into_iter()) {
        if factory.find_template(&declaration.name, false).is_some() {
            continue;
        }

        let _template = factory.new_template(&declaration.name);
        loaded += 1;
    }

    // Name-only shells are not C++ templates. Fill System.ini drawable-only
    // objects (GenericTracer/GenericRope) so FXList newDrawable has W3DTracerDraw.
    if let Some(text) = read_system_ini_text() {
        loaded += factory.load_ini_text_inner(&text, module_factory.as_deref_mut());
    } else {
        loaded += factory.load_ini_text_inner(SYSTEM_INI_DRAWABLE_ONLY_FALLBACK, module_factory);
    }

    Ok(loaded)
}

fn discover_object_ini_sources() -> Vec<PathBuf> {
    let mut roots = BTreeSet::new();

    if let Ok(cwd) = env::current_dir() {
        for ancestor in cwd.ancestors() {
            roots.insert(ancestor.to_path_buf());
        }
    }

    if let Ok(exe) = env::current_exe() {
        if let Some(parent) = exe.parent() {
            for ancestor in parent.ancestors() {
                roots.insert(ancestor.to_path_buf());
            }
        }
    }

    let mod_dir = {
        let guard = global_data::read();
        guard.writable.mod_dir.clone()
    };
    if !mod_dir.trim().is_empty() {
        let mod_root = PathBuf::from(mod_dir.trim());
        roots.insert(mod_root.clone());
        if let Ok(canonical) = fs::canonicalize(&mod_root) {
            roots.insert(canonical);
        }
    }

    let mut seen = HashSet::new();
    let mut files = Vec::new();
    // `extracted_asset_roots` already evaluates every configured/cwd/exe
    // discovery root.  Re-running that bounded filesystem scan for every
    // ancestor below produces the same candidates repeatedly (the `seen`
    // set then discards them), and can turn the first lazy ThingFactory
    // lookup into a minutes-long startup.  Compute the candidates once for
    // this discovery pass while retaining the original per-root insertion
    // order and precedence below.
    let extracted_roots = crate::common::system::install_layout::extracted_asset_roots();

    for root in roots {
        push_object_ini_file(
            &mut files,
            &mut seen,
            root.join("Data/INI/Default/Object.ini"),
        );
        push_object_ini_file(&mut files, &mut seen, root.join("Data/INI/Object.ini"));
        push_object_ini_dir(&mut files, &mut seen, &root.join("Data/INI/Object"));

        for extracted in &extracted_roots {
            push_object_ini_file(
                &mut files,
                &mut seen,
                extracted.join("Data/INI/Default/Object.ini"),
            );
            push_object_ini_file(&mut files, &mut seen, extracted.join("Data/INI/Object.ini"));
            push_object_ini_dir(&mut files, &mut seen, &extracted.join("Data/INI/Object"));
        }
    }

    files
}

fn push_object_ini_file(files: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>, path: PathBuf) {
    if path.is_file()
        && crate::common::system::install_layout::ini_loose_override_is_authoritative(&path)
    {
        let key = fs::canonicalize(&path).unwrap_or(path.clone());
        if seen.insert(key) {
            files.push(path);
        }
    }
}

fn read_vfs_object_ini_bodies() -> Vec<String> {
    use crate::common::ascii_string::AsciiString as FsAscii;
    use crate::common::system::file::{File, FileAccess};
    use crate::common::system::file_system::{FilenameList, get_file_system};

    let fs = get_file_system();
    let Ok(mut guard) = fs.lock() else {
        return Vec::new();
    };
    let mut names = FilenameList::new();
    guard.get_file_list_in_directory(
        &FsAscii::from("Data/INI/Object"),
        &FsAscii::from("*.ini"),
        &mut names,
        false,
    );
    for fixed in ["Data/INI/Object.ini", "Data/INI/Default/Object.ini"] {
        names.insert(FsAscii::from(fixed));
    }
    let mut bodies = Vec::new();
    for name in names.iter() {
        let virtual_name = name.as_str();
        let normalized = virtual_name.replace('\\', "/").to_ascii_lowercase();
        let is_object = normalized == "data/ini/object.ini"
            || normalized == "data/ini/default/object.ini"
            || (normalized.starts_with("data/ini/object/") && normalized.ends_with(".ini"));
        if !is_object {
            continue;
        }
        let Some(mut file) =
            guard.open_file(virtual_name, FileAccess::READ.combine(FileAccess::BINARY))
        else {
            continue;
        };
        let Ok(bytes) = file.read_entire_and_close() else {
            continue;
        };
        if !crate::common::system::install_layout::ini_bytes_are_authoritative(&bytes) {
            continue;
        }
        if let Ok(text) = String::from_utf8(bytes) {
            bodies.push(text);
        }
    }
    bodies
}

fn push_object_ini_dir(files: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>, dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    let mut ini_files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_ini = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("ini"))
            .unwrap_or(false);
        if is_ini && path.is_file() {
            ini_files.push(path);
        }
    }
    ini_files.sort();

    for path in ini_files {
        push_object_ini_file(files, seen, path);
    }
}

pub(super) fn strip_ini_comment(line: &str) -> &str {
    line.split_once(';')
        .map(|(prefix, _)| prefix)
        .unwrap_or(line)
}

fn parse_object_declarations(contents: &str) -> Vec<ObjectDeclaration> {
    let mut declarations = Vec::new();
    let lines: Vec<&str> = contents.lines().collect();
    let mut index = 0usize;

    while index < lines.len() {
        let line = strip_ini_comment(lines[index]).trim();
        if line.is_empty() {
            index += 1;
            continue;
        }

        let tokens: Vec<&str> = line
            .split_whitespace()
            .filter(|token| *token != "=")
            .collect();
        let Some(keyword) = tokens.first().copied() else {
            index += 1;
            continue;
        };

        if keyword.eq_ignore_ascii_case("Object") {
            if let Some(name) = tokens.get(1) {
                declarations.push(ObjectDeclaration {
                    name: (*name).to_string(),
                    reskin_from: None,
                });
            }
            index = skip_ini_block(&lines, index + 1);
            continue;
        }

        if keyword.eq_ignore_ascii_case("ObjectReskin") {
            if let (Some(name), Some(source)) = (tokens.get(1), tokens.get(2)) {
                declarations.push(ObjectDeclaration {
                    name: (*name).to_string(),
                    reskin_from: Some((*source).to_string()),
                });
            }
            index = skip_ini_block(&lines, index + 1);
            continue;
        }

        index += 1;
    }

    declarations
}
#[cfg(test)]
mod tests;
