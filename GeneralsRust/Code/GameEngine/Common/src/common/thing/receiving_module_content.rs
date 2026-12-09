//! Ordered receiving Object module definitions and their one name-key/data owner.
//! ThingFactory.cpp106-170,348-407,185-217 are the lifecycle authority.
//! Effective versions retain immutable base lineage, never mutable override links.
#[path = "receiving_module_content/upgrade_tooltip.rs"]
mod upgrade_tooltip;
use super::{
    module_factory::{ModuleFactory, ReceivingModuleError},
    thing_factory::{strip_ini_comment, try_parse_object_block_properties},
    thing_template::{AdmittedReceivingTemplate, ReceivingTemplateKind, ThingTemplate},
};
use crate::common::ini::INILoadType;
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};
pub use upgrade_tooltip::{UpgradeTooltipObservation, UpgradeTooltipSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceivingDefinitionKind {
    Object,
    ObjectReskin,
    ChildObject,
}

#[derive(Clone)]
struct TemplateVersion {
    master: Arc<AdmittedReceivingTemplate>,
    overrides: Vec<Arc<AdmittedReceivingTemplate>>,
    map_only: bool,
}

impl TemplateVersion {
    fn current(&self) -> &Arc<AdmittedReceivingTemplate> {
        self.overrides.last().unwrap_or(&self.master)
    }
}

/// Read-only resolution of a saved template name in one receiving catalog.
/// The named base matches C++ `findTemplate`; the effective admission matches
/// the final override used to construct and compare its Drawable.
#[derive(Clone)]
pub struct ReceivingTemplateResolution {
    base: Arc<AdmittedReceivingTemplate>,
    effective: Arc<AdmittedReceivingTemplate>,
}

/// Stable identity for one admitted definition. Equality is identity, not name.
#[derive(Clone)]
pub struct ReceivingTemplateIdentity(Arc<AdmittedReceivingTemplate>);

impl std::fmt::Debug for ReceivingTemplateIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("ReceivingTemplateIdentity")
            .field(&self.0.name())
            .finish()
    }
}

impl PartialEq for ReceivingTemplateIdentity {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ReceivingTemplateIdentity {}

impl ReceivingTemplateIdentity {
    pub fn name(&self) -> &str {
        self.0.name()
    }

    pub fn admitted_template(&self) -> &AdmittedReceivingTemplate {
        &self.0
    }

    pub fn matches_admission(&self, candidate: &AdmittedReceivingTemplate) -> bool {
        std::ptr::eq(self.0.as_ref(), candidate)
    }
}

impl ReceivingTemplateResolution {
    pub fn base_admission(&self) -> &AdmittedReceivingTemplate {
        &self.base
    }

    pub fn effective_admission(&self) -> &AdmittedReceivingTemplate {
        &self.effective
    }

    pub fn effective_admission_arc(&self) -> Arc<AdmittedReceivingTemplate> {
        Arc::clone(&self.effective)
    }

    pub fn effective_identity(&self) -> ReceivingTemplateIdentity {
        ReceivingTemplateIdentity(Arc::clone(&self.effective))
    }

    pub fn base_identity(&self) -> ReceivingTemplateIdentity {
        ReceivingTemplateIdentity(Arc::clone(&self.base))
    }
}

pub struct ReceivingModuleContent {
    action_base: Arc<ReceivingActionDefinitions>,
    action_current: Arc<ReceivingActionDefinitions>,
    templates: HashMap<String, TemplateVersion>,
    declaration_order: Vec<String>,
    next_template_id: u16,
    compatibility_view: OnceLock<Arc<HashMap<String, Arc<ThingTemplate>>>>,
    modules: ModuleFactory,
}

type TemplateForkMap = HashMap<*const ThingTemplate, (Arc<ThingTemplate>, Arc<ThingTemplate>)>;
type AdmissionForkMap = HashMap<
    *const AdmittedReceivingTemplate,
    (Arc<AdmittedReceivingTemplate>, Arc<AdmittedReceivingTemplate>),
>;

impl Clone for ReceivingModuleContent {
    /// Cloning a catalog starts a separate receiving session.
    fn clone(&self) -> Self {
        let (modules, mut data_remap) = self.modules.fork_for_session();
        self.fork_with_remap(modules, &mut data_remap).0
    }
}

impl ReceivingModuleContent {
    fn fork_with_remap(
        &self,
        modules: ModuleFactory,
        data_remap: &mut super::module::ModuleDataRemap,
    ) -> (Self, TemplateForkMap, AdmissionForkMap) {
        let mut template_remap = TemplateForkMap::new();
        let mut admission_remap = AdmissionForkMap::new();
        let mut fork_admission = |admission: &Arc<AdmittedReceivingTemplate>| {
            let key = Arc::as_ptr(admission);
            if let Some((_, existing)) = admission_remap.get(&key) {
                return Arc::clone(existing);
            }
            let template = ThingTemplate::fork_receiving_template(
                admission.template_arc(),
                &mut template_remap,
                &mut |data| data_remap.remap(data),
            );
            let fork = Arc::new(AdmittedReceivingTemplate::from_forked_template(template));
            admission_remap.insert(key, (Arc::clone(admission), Arc::clone(&fork)));
            fork
        };
        let templates = self.templates.iter().map(|(name, version)| {
            (name.clone(), TemplateVersion {
                master: fork_admission(&version.master),
                overrides: version.overrides.iter().map(&mut fork_admission).collect(),
                map_only: version.map_only,
            })
        }).collect();
        (Self {
            action_base: Arc::clone(&self.action_base),
            action_current: Arc::clone(&self.action_current),
            templates,
            declaration_order: self.declaration_order.clone(),
            next_template_id: self.next_template_id,
            compatibility_view: OnceLock::new(),
            modules,
        }, template_remap, admission_remap)
    }

    fn clone_for_transaction(
        &self,
    ) -> (Self, super::module::ModuleDataRemap, TemplateForkMap, AdmissionForkMap) {
        let (modules, mut data_remap) = self.modules.fork_for_transaction();
        let (candidate, templates, admissions) = self.fork_with_remap(modules, &mut data_remap);
        (candidate, data_remap, templates, admissions)
    }

    fn commit_transaction(
        &mut self,
        mut candidate: Self,
        data_remap: super::module::ModuleDataRemap,
        templates: TemplateForkMap,
        admissions: AdmissionForkMap,
    ) {
        let mut templates: TemplateForkMap = templates.into_values()
            .map(|(original, fork)| (Arc::as_ptr(&fork), (fork, original)))
            .collect();
        let mut admissions: AdmissionForkMap = admissions.into_values()
            .map(|(original, fork)| (Arc::as_ptr(&fork), (fork, original)))
            .collect();
        let mut restore_admission = |admission: &Arc<AdmittedReceivingTemplate>| {
            let key = Arc::as_ptr(admission);
            if let Some((_, original)) = admissions.get(&key) {
                if admission.template().is_build_facility() {
                    original.template().mark_as_build_facility();
                }
                return Arc::clone(original);
            }
            let template = ThingTemplate::fork_receiving_template(
                admission.template_arc(),
                &mut templates,
                &mut |data| data_remap.restore(data),
            );
            let restored = Arc::new(AdmittedReceivingTemplate::from_forked_template(template));
            admissions.insert(key, (Arc::clone(admission), Arc::clone(&restored)));
            restored
        };
        for version in candidate.templates.values_mut() {
            version.master = restore_admission(&version.master);
            for admission in &mut version.overrides {
                *admission = restore_admission(admission);
            }
        }
        candidate.modules.restore_transaction_handles(&data_remap);
        data_remap.commit();
        *self = candidate;
    }

    /// Construction neither registers classes nor publishes a mutable owner.
    pub fn new(mut modules: ModuleFactory) -> Self {
        let actions = Arc::new(ReceivingActionDefinitions::default());
        modules.replace_receiving_special_power_definitions(Arc::new(actions.powers.clone()));
        Self {
            action_base: actions.clone(),
            action_current: actions,
            templates: HashMap::new(),
            declaration_order: Vec::new(),
            next_template_id: 1,
            compatibility_view: OnceLock::new(),
            modules,
        }
    }
    pub fn admit_action_definitions(&mut self, definitions: Arc<ReceivingActionDefinitions>) {
        self.modules
            .replace_receiving_special_power_definitions(Arc::new(definitions.powers.clone()));
        self.action_base = definitions.clone();
        self.action_current = definitions;
    }
    pub fn action_definitions(&self) -> &ReceivingActionDefinitions {
        &self.action_current
    }
    /// Same immutable admitted catalog, borrowed across a short UI operation.
    pub fn action_definitions_shared(&self) -> Arc<ReceivingActionDefinitions> {
        Arc::clone(&self.action_current)
    }
    pub fn admit_action_overrides(&mut self, sources: &[String]) -> Result<(), String> {
        let mut definitions = (*self.action_base).clone();
        for source in sources {
            definitions.apply_source(source, self.modules.receiving_science_names())?;
        }
        self.modules
            .replace_receiving_special_power_definitions(Arc::new(definitions.powers.clone()));
        self.action_current = Arc::new(definitions);
        Ok(())
    }
    pub fn template_name_for_id(&self, id: u16) -> Option<&str> {
        self.templates
            .values()
            .find(|entry| entry.master.template_id() == id)
            .map(|entry| entry.master.name())
    }
    /// Apply the same already-selected Map/Solo bytes to the receiving immutable
    /// science definitions before Object module admission resolves science names.
    pub fn admit_science_overrides(&mut self, sources: &[String]) -> Result<(), String> {
        let mut definitions = self.modules.receiving_science_names().definitions().clone();
        definitions.reset();
        for source in sources {
            definitions
                .apply_override_text(source)
                .map_err(|error| error.to_string())?;
        }
        self.modules.replace_receiving_science_facts(Arc::new(
            crate::common::rts::science::ScienceNameFacts::from_store(&definitions),
        ));
        Ok(())
    }
    pub fn science_facts(&self) -> Arc<crate::common::rts::science::ScienceNameFacts> {
        self.modules.receiving_science_facts()
    }
    /// Borrow the definitions for the session currently executing this operation.
    pub fn science_facts_ref(&self) -> &crate::common::rts::science::ScienceNameFacts {
        self.modules.receiving_science_names()
    }
    pub fn science_type(&self, name: &str) -> Option<crate::common::rts::ScienceType> {
        self.modules.receiving_science_names().science(name)
    }
    pub fn science_name(&self, science: crate::common::rts::ScienceType) -> Option<&str> {
        self.modules.receiving_science_names().name(science)
    }
    /// Boot forward names resolve only after all ordered source files are loaded.
    pub fn validate_production_prerequisites(&self) -> Result<(), String> {
        for (_, plan) in self.admitted_templates() {
            self.validate_prerequisites_for(plan, None)?;
        }
        Ok(())
    }
    fn validate_prerequisites_for(
        &self,
        plan: &AdmittedReceivingTemplate,
        current: Option<(&str, u16)>,
    ) -> Result<(), String> {
        // C++ ThingTemplate.cpp:1269-1272: Command centers are considered factories.
        if plan
            .template()
            .is_kind_of_mask(crate::common::system::kind_of::KindOfMask::COMMANDCENTER.bits())
        {
            plan.template().mark_as_build_facility();
        }
        const MAX_BF: usize = 32;
        for prerequisite in plan.production_prerequisites() {
            let mut prerequisite = prerequisite.clone();
            let mut resolved_names: Vec<(u32, String)> = Vec::new();
            prerequisite.resolve_names_with(|name| {
                let id = current
                    .filter(|(current, _)| *current == name)
                    .map(|(_, id)| id)
                    .or_else(|| {
                        self.admitted_template(name)
                            .map(|template| template.template_id())
                    })
                    .ok_or_else(|| {
                        format!(
                            "Missing receiving prerequisite '{name}' for '{}'",
                            plan.name()
                        )
                    })?;
                resolved_names.push((id as u32, name.to_owned()));
                Ok(Some(crate::common::rts::ThingTemplateHandle::new(
                    id as u32,
                )))
            })?;
            // C++ ThingTemplate.cpp:1254-1266: mark every template returned by
            // getAllPossibleBuildFacilityTemplates on the shared master template.
            for handle in prerequisite.get_all_possible_build_facility_templates(MAX_BF) {
                if let Some((_, cur_id)) = current {
                    if handle.value() == cur_id as u32 {
                        plan.template().mark_as_build_facility();
                    }
                }
                if let Some((_, name)) = resolved_names
                    .iter()
                    .find(|(resolved_id, _)| *resolved_id == handle.value())
                {
                    if let Some(entry) = self.templates.get(name) {
                        entry.master.template().mark_as_build_facility();
                    }
                }
            }
        }
        Ok(())
    }
    pub fn module_factory_mut(&mut self) -> &mut ModuleFactory {
        &mut self.modules
    }
    pub fn admitted_template(&self, name: &str) -> Option<Arc<AdmittedReceivingTemplate>> {
        self.templates
            .get(name)
            .map(|entry| Arc::clone(entry.current()))
    }

    pub fn resolve_template(&self, name: &str) -> Option<ReceivingTemplateResolution> {
        let version = self.templates.get(name)?;
        Some(ReceivingTemplateResolution {
            base: Arc::clone(&version.master),
            effective: Arc::clone(version.current()),
        })
    }

    /// Borrow the same master node that ThingFactory::findTemplate returns.
    pub fn master_template(&self, name: &str) -> Option<&AdmittedReceivingTemplate> {
        self.templates.get(name).map(|entry| entry.master.as_ref())
    }

    /// ThingFactory::firstTemplate / nextTemplate order. New names prepend,
    /// including map-only roots. Overrides of existing names stay off the list.
    pub fn master_templates(&self) -> impl Iterator<Item = &AdmittedReceivingTemplate> {
        self.declaration_order
            .iter()
            .rev()
            .filter_map(|name| self.master_template(name))
    }

    /// Completed hidden overrides in declaration order, excluding the master.
    /// The borrow is scoped to this catalog so reset cannot leave a stale chain.
    pub fn template_override_chain(
        &self,
        name: &str,
    ) -> Option<&[Arc<AdmittedReceivingTemplate>]> {
        self.templates.get(name).map(|entry| entry.overrides.as_slice())
    }
    /// Original master-list order is newest first; overrides do not add nodes.
    pub fn admitted_templates(
        &self,
    ) -> impl Iterator<Item = (&str, &Arc<AdmittedReceivingTemplate>)> {
        self.declaration_order.iter().rev().filter_map(|name| {
            self.templates
                .get(name)
                .map(|entry| (name.as_str(), entry.current()))
        })
    }
    /// Existing prereq/build-variation readers may observe this detached view at
    /// explicit accepted startup. They never provide the receiving native plan.
    pub fn compatibility_template_view(&self) -> super::thing_factory::ThingFactory {
        super::thing_factory::ThingFactory::from_receiving_versions(
            self.declaration_order.iter().filter_map(|name| {
                self.templates
                    .get(name)
                    .map(|entry| entry.current().template())
            }),
            self.next_template_id,
        )
    }

    /// Detached effective templates shared by observations of this catalog version.
    /// The cache belongs to this owner; mutation invalidates it without changing
    /// snapshots already held by an operation or by another catalog.
    pub fn shared_compatibility_templates(&self) -> Arc<HashMap<String, Arc<ThingTemplate>>> {
        Arc::clone(self.compatibility_view.get_or_init(|| {
            let factory = self.compatibility_template_view();
            Arc::new(
                self.admitted_templates()
                    .filter_map(|(name, _)| {
                        factory
                            .find_effective_template(name)
                            .map(|template| (name.to_owned(), template))
                    })
                    .collect(),
            )
        }))
    }

    /// Parse each actual declaration once, in supplied source order. File admission
    /// is atomic: a failed tail cannot mutate the live namespace, data list or plans.
    pub fn load_ini_text(
        &mut self,
        content: &str,
        load_type: INILoadType,
    ) -> Result<usize, ReceivingModuleError> {
        let (mut candidate, data_remap, templates, admissions) = self.clone_for_transaction();
        let loaded = candidate.load_ini_text_in_place(content, load_type)?;
        self.commit_transaction(candidate, data_remap, templates, admissions);
        Ok(loaded)
    }

    /// Admit an ordered set of named Object sources atomically. Parse each
    /// file in its own context and preserve the existing live handles only
    /// after the complete sequence succeeds.
    pub fn load_ini_sources<'a>(
        &mut self,
        sources: impl IntoIterator<Item = (&'a str, &'a str)>,
        load_type: INILoadType,
    ) -> Result<usize, ReceivingModuleError> {
        let sources: Vec<(&'a str, &'a str)> = sources.into_iter().collect();
        if sources.is_empty() {
            return Ok(0);
        }

        let (mut candidate, data_remap, templates, admissions) = self.clone_for_transaction();
        let mut loaded = 0;

        #[cfg(not(target_arch = "wasm32"))]
        if sources.len() > 1 {
            let worker_count = std::thread::available_parallelism()
                .map(|count| count.get())
                .unwrap_or(4)
                .min(sources.len());
            let chunk_size = sources.len().div_ceil(worker_count);
            let parsed_sources: Vec<ParsedIniSource<'a>> = std::thread::scope(|scope| {
                let handles = sources
                    .chunks(chunk_size)
                    .map(|chunk| {
                        scope.spawn(move || {
                            chunk
                                .iter()
                                .map(|&(path, content)| scan_and_parse_ini_source(path, content))
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect::<Vec<_>>();
                let mut out = Vec::with_capacity(sources.len());
                for handle in handles {
                    out.extend(
                        handle
                            .join()
                            .unwrap_or_else(|payload| std::panic::resume_unwind(payload)),
                    );
                }
                out
            });
            for parsed in parsed_sources {
                let path = parsed.path;
                for item in parsed.items {
                    match item {
                        ParsedIniItem::Declaration(decl) => {
                            let declaration = || {
                                format!("{} {} at line {}", decl.header, decl.name, decl.line_no)
                            };
                            candidate
                                .admit_source_in_place(
                                    decl.name,
                                    decl.parent,
                                    decl.kind,
                                    &decl.properties,
                                    load_type,
                                )
                                .map_err(|error| {
                                    error
                                        .context(declaration())
                                        .context(format!("Receiving Object source '{path}'"))
                                })?;
                            loaded += 1;
                        }
                        ParsedIniItem::Error(error) => {
                            return Err(error.context(format!("Receiving Object source '{path}'")));
                        }
                    }
                }
            }
            self.commit_transaction(candidate, data_remap, templates, admissions);
            return Ok(loaded);
        }

        for (path, content) in sources {
            loaded += candidate
                .load_ini_text_in_place(content, load_type)
                .map_err(|error| error.context(format!("Receiving Object source '{path}'")))?;
        }
        self.commit_transaction(candidate, data_remap, templates, admissions);
        Ok(loaded)
    }

    /// Apply the original ThingFactory reset and Map/Solo override sequence
    /// within one draft. Validate dependent host definitions before restoring
    /// the live template and ModuleData identities in the accepted draft.
    ///
    /// C++ `GameLogic.cpp:2404-2416` + `INI.cpp:342-375`: each source (`map.ini`
    /// then `solo.ini`) dispatches top-level blocks in strict file order so an
    /// `Object` override only observes `Science` and action definitions that
    /// appeared earlier in the file sequence.
    pub fn apply_map_overrides<R>(
        &mut self,
        sources: &[String],
        validate: impl FnOnce(&Self) -> Result<R, ReceivingModuleError>,
    ) -> Result<R, ReceivingModuleError> {
        let (mut candidate, data_remap, templates, admissions) = self.clone_for_transaction();
        candidate.reset_map_overrides();
        let mut science_definitions = candidate
            .modules
            .receiving_science_names()
            .definitions()
            .clone();
        let mut action_definitions = (*candidate.action_base).clone();
        for source in sources {
            candidate.apply_map_override_source_in_place(
                source,
                &mut science_definitions,
                &mut action_definitions,
            )?;
        }
        candidate.action_current = Arc::new(action_definitions);
        let validated = validate(&candidate)?;
        self.commit_transaction(candidate, data_remap, templates, admissions);
        Ok(validated)
    }

    fn apply_map_override_source_in_place(
        &mut self,
        content: &str,
        science_definitions: &mut crate::common::rts::science::ScienceStore,
        action_definitions: &mut ReceivingActionDefinitions,
    ) -> Result<(), ReceivingModuleError> {
        use crate::common::thing::thing_template::ObjectIniFields;
        let lines = content.lines().collect::<Vec<_>>();
        let mut index = 0;
        while index < lines.len() {
            let line = strip_ini_comment(lines[index]).trim();
            let tokens = line.split_whitespace().collect::<Vec<_>>();
            let Some(header) = tokens.first() else {
                index += 1;
                continue;
            };
            // An `Object = ...` / `Science = ...` assignment inside another block
            // is never a top-level declaration.
            if tokens.get(1) == Some(&"=") {
                index += 1;
                continue;
            }
            if header.eq_ignore_ascii_case("Science") {
                let (_, next) = ObjectIniFields::capture_body(&lines, index + 1);
                let text = lines[index..next.min(lines.len())].join("\n");
                science_definitions
                    .apply_override_text(&text)
                    .map_err(|error| ReceivingModuleError::from(error.to_string()))?;
                self.modules.replace_receiving_science_facts(Arc::new(
                    crate::common::rts::science::ScienceNameFacts::from_store(science_definitions),
                ));
                index = next;
                continue;
            }
            if ["CommandButton", "CommandSet", "SpecialPower"]
                .iter()
                .any(|kind| header.eq_ignore_ascii_case(kind))
            {
                let (_, next) = ObjectIniFields::capture_body(&lines, index + 1);
                let text = lines[index..next.min(lines.len())].join("\n");
                action_definitions.apply_source_with_load_type(
                    &text,
                    self.modules.receiving_science_names(),
                    INILoadType::CreateOverrides,
                )?;
                if header.eq_ignore_ascii_case("SpecialPower") {
                    self.modules
                        .replace_receiving_special_power_definitions(Arc::new(
                            action_definitions.powers.clone(),
                        ));
                }
                index = next;
                continue;
            }
            let kind = if header.eq_ignore_ascii_case("Object") {
                ReceivingDefinitionKind::Object
            } else if header.eq_ignore_ascii_case("ObjectReskin") {
                ReceivingDefinitionKind::ObjectReskin
            } else if header.eq_ignore_ascii_case("ChildObject") {
                ReceivingDefinitionKind::ChildObject
            } else {
                index += 1;
                continue;
            };
            let name = *tokens
                .get(1)
                .ok_or_else(|| format!("Missing receiving Object name at line {}", index + 1))?;
            let parent = tokens.get(2).copied();
            let declaration = || format!("{header} {name} at line {}", index + 1);
            let (properties, next) = try_parse_object_block_properties(&lines, index + 1)
                .map_err(|error| ReceivingModuleError::from(error).context(declaration()))?;
            self.admit_source_in_place(name, parent, kind, &properties, INILoadType::CreateOverrides)
                .map_err(|error| error.context(declaration()))?;
            index = next;
        }
        Ok(())
    }

    fn load_ini_text_in_place(
        &mut self,
        content: &str,
        load_type: INILoadType,
    ) -> Result<usize, ReceivingModuleError> {
        let parsed = scan_and_parse_ini_source("", content);
        let mut loaded = 0;
        for item in parsed.items {
            match item {
                ParsedIniItem::Declaration(decl) => {
                    let declaration = || format!("{} {} at line {}", decl.header, decl.name, decl.line_no);
                    self.admit_source_in_place(
                        decl.name,
                        decl.parent,
                        decl.kind,
                        &decl.properties,
                        load_type,
                    )
                    .map_err(|error| error.context(declaration()))?;
                    loaded += 1;
                }
                ParsedIniItem::Error(error) => return Err(error),
            }
        }
        Ok(loaded)
    }
    /// Map/Solo callers with already-captured properties admit just that actual
    /// declaration. Parents come from this catalog, never replayed source history.
    pub fn admit_source_definition(
        &mut self,
        name: &str,
        parent: Option<&str>,
        kind: ReceivingDefinitionKind,
        properties: &HashMap<String, String>,
        load_type: INILoadType,
    ) -> Result<Arc<AdmittedReceivingTemplate>, ReceivingModuleError> {
        let (mut candidate, data_remap, templates, admissions) = self.clone_for_transaction();
        candidate.admit_source_in_place(name, parent, kind, properties, load_type)?;
        self.commit_transaction(candidate, data_remap, templates, admissions);
        Ok(self.admitted_template(name).expect("committed admission"))
    }
    fn admit_source_in_place(
        &mut self,
        name: &str,
        parent: Option<&str>,
        kind: ReceivingDefinitionKind,
        properties: &HashMap<String, String>,
        load_type: INILoadType,
    ) -> Result<Arc<AdmittedReceivingTemplate>, ReceivingModuleError> {
        if name.is_empty() {
            return Err("Receiving Object name is empty".into());
        }
        if self.modules.receiving_name_keys_mut().is_none() {
            return Err("Receiving content requires its originating name-key namespace".into());
        }
        if load_type == INILoadType::Invalid {
            return Err("Invalid receiving Object load type".into());
        }
        let previous = self.templates.get(name).cloned();
        let override_load = load_type == INILoadType::CreateOverrides;
        // Each catalog owns its master and its ordered immutable override chain.
        // No compatibility override slot is allocated in receiving templates.
        let mut template = ThingTemplate::new_receiving();
        let id = if let Some(entry) = &previous {
            entry.master.template().get_template_id()
        } else {
            let id = self.next_template_id;
            self.next_template_id = id
                .checked_add(1)
                .ok_or("Receiving template identity exhausted")?;
            id
        };
        template.set_template_id(id);
        template.set_template_name(name.into());
        if let Some(entry) = &previous {
            let source = if override_load {
                entry.current()
            } else {
                &entry.master
            };
            template.copy_from(source.template());
            if override_load {
                template.set_copied_from_default();
            }
        } else if let Some(default) = self.templates.get("DefaultThingTemplate") {
            template.copy_from(default.master.template());
            template.set_copied_from_default();
        }
        if override_load {
            template.mark_as_override();
        }
        if kind != ReceivingDefinitionKind::Object {
            let parent = parent.ok_or("Receiving inherited Object has no parent")?;
            let entry = self.templates.get(parent).ok_or_else(|| {
                format!("Receiving parent '{parent}' must be admitted before '{name}'")
            })?;
            let source = if kind == ReceivingDefinitionKind::ObjectReskin {
                &entry.master
            } else {
                entry.current()
            };
            template.copy_from(source.template());
            template.set_copied_from_default();
            if kind == ReceivingDefinitionKind::ObjectReskin {
                template.set_reskinned_from(Arc::clone(source.template_arc()));
            }
            // ChildObject is the existing Rust content extension; the selected
            // original Generals source defines Object/ObjectReskin only.
        }
        template.parse_receiving_definition_fields(
            properties,
            load_type,
            if kind == ReceivingDefinitionKind::ObjectReskin {
                ReceivingTemplateKind::Reskin
            } else {
                ReceivingTemplateKind::Object
            },
            &mut self.modules,
        )?;
        template.validate();
        let admitted = Arc::new(AdmittedReceivingTemplate::from_parsed_template(template)?);
        // ThingFactory.cpp406 resolves override names at this declaration,
        // not after a later Object or Solo file can introduce a missing row.
        if override_load {
            self.validate_prerequisites_for(&admitted, Some((name, id)))?;
        }

        if let Some(mut entry) = previous {
            if override_load {
                entry.overrides.push(Arc::clone(&admitted));
            } else {
                entry.master = Arc::clone(&admitted);
            }
            self.templates.insert(name.to_owned(), entry);
        } else {
            self.declaration_order.push(name.to_owned());
            self.templates.insert(
                name.to_owned(),
                TemplateVersion {
                    master: Arc::clone(&admitted),
                    overrides: Vec::new(),
                    map_only: override_load,
                },
            );
        }
        self.compatibility_view.take();
        Ok(admitted)
    }
    /// ThingFactory::reset removes override versions/map-only roots. ModuleFactory
    /// reset is explicitly a no-op, so its data list and namespace remain intact.
    pub fn reset_map_overrides(&mut self) {
        self.compatibility_view.take();
        self.action_current = self.action_base.clone();
        self.modules
            .replace_receiving_special_power_definitions(Arc::new(
                self.action_current.powers.clone(),
            ));
        self.modules.reset_receiving_science_overrides();
        self.templates.retain(|_, entry| {
            if entry.map_only {
                false
            } else {
                entry.overrides.clear();
                true
            }
        });
        self.declaration_order
            .retain(|name| self.templates.contains_key(name));
    }
}

struct ParsedIniDeclaration<'a> {
    header: &'a str,
    name: &'a str,
    parent: Option<&'a str>,
    kind: ReceivingDefinitionKind,
    line_no: usize,
    properties: HashMap<String, String>,
}

enum ParsedIniItem<'a> {
    Declaration(ParsedIniDeclaration<'a>),
    Error(ReceivingModuleError),
}

struct ParsedIniSource<'a> {
    path: &'a str,
    items: Vec<ParsedIniItem<'a>>,
}

/// Pure, side-effect-free scan and block-property capture for one Object INI
/// source. Safe to run in parallel across files before ordered serial admission.
fn scan_and_parse_ini_source<'a>(path: &'a str, content: &'a str) -> ParsedIniSource<'a> {
    let lines = content.lines().collect::<Vec<_>>();
    let mut index = 0;
    let mut items = Vec::new();
    while index < lines.len() {
        let line = strip_ini_comment(lines[index]).trim();
        let tokens = line.split_whitespace().collect::<Vec<_>>();
        let Some(&header) = tokens.first() else {
            index += 1;
            continue;
        };
        // An Object = field in another block is not an Object declaration.
        if tokens.get(1) == Some(&"=") {
            index += 1;
            continue;
        }
        let kind = if header.eq_ignore_ascii_case("Object") {
            ReceivingDefinitionKind::Object
        } else if header.eq_ignore_ascii_case("ObjectReskin") {
            ReceivingDefinitionKind::ObjectReskin
        } else if header.eq_ignore_ascii_case("ChildObject") {
            ReceivingDefinitionKind::ChildObject
        } else {
            index += 1;
            continue;
        };
        let Some(&name) = tokens.get(1) else {
            items.push(ParsedIniItem::Error(ReceivingModuleError::from(format!(
                "Missing receiving Object name at line {}",
                index + 1
            ))));
            break;
        };
        let parent = tokens.get(2).copied();
        let line_no = index + 1;
        match try_parse_object_block_properties(&lines, index + 1) {
            Ok((properties, next)) => {
                items.push(ParsedIniItem::Declaration(ParsedIniDeclaration {
                    header,
                    name,
                    parent,
                    kind,
                    line_no,
                    properties,
                }));
                index = next;
            }
            Err(error) => {
                items.push(ParsedIniItem::Error(
                    ReceivingModuleError::from(error)
                        .context(format!("{header} {name} at line {line_no}")),
                ));
                break;
            }
        }
    }
    ParsedIniSource { path, items }
}

#[cfg(test)]
#[path = "receiving_module_content_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "receiving_audio_owner_tests.rs"]
mod audio_owner_tests;

/// Immutable action definitions paired with receiving Object module admission.
/// These definitions carry no live Player/Object/timer state.
#[derive(Clone, Debug, Default)]
pub struct ReceivingActionDefinitions {
    pub buttons: crate::common::ini::ini_command_button::ControlBar,
    pub sets: crate::common::ini::ini_command_set::CommandSetManager,
    pub powers: crate::common::rts::special_power::SpecialPowerStore,
}
impl ReceivingActionDefinitions {
    pub fn apply_source(
        &mut self,
        source: &str,
        sciences: &crate::common::rts::science::ScienceNameFacts,
    ) -> Result<(), String> {
        self.apply_source_with_load_type(
            source,
            sciences,
            crate::common::ini::INILoadType::CreateOverrides,
        )
    }

    /// Startup uses C++ overwrite rules; Map.ini and Solo.ini use overrides.
    pub fn apply_source_with_load_type(
        &mut self,
        source: &str,
        sciences: &crate::common::rts::science::ScienceNameFacts,
        load_type: crate::common::ini::INILoadType,
    ) -> Result<(), String> {
        use crate::common::ini::INI;
        use crate::common::thing::thing_template::ObjectIniFields;
        let lines = source.lines().collect::<Vec<_>>();
        let mut index = 0;
        while index < lines.len() {
            let header = lines[index].split(';').next().unwrap_or_default().trim();
            let tokens = header.split_whitespace().collect::<Vec<_>>();
            if tokens.is_empty() {
                index += 1;
                continue;
            }
            // Top-level INI input consists of named/unnamed blocks. Reuse the
            // retained nested Object extent kernel to keep embedded fields out
            // of the top-level declaration stream.
            let (_, next) = ObjectIniFields::capture_body(&lines, index + 1);
            let kind = tokens[0];
            if ["CommandButton", "CommandSet", "SpecialPower"]
                .iter()
                .any(|name| kind.eq_ignore_ascii_case(name))
            {
                let name = *tokens
                    .get(1)
                    .ok_or("Missing receiving action definition name")?;
                if name == "=" {
                    return Err("Invalid receiving action definition header".into());
                }
                let text = lines[index..next.min(lines.len())].join("\n");
                let mut ini = INI::new();
                ini.with_inline_source_and_load_type(&text, load_type, |ini| {
                    ini.read_line()?;
                    let _ = ini.get_first_token();
                    if kind.eq_ignore_ascii_case("CommandButton") {
                        self.buttons.parse_receiving_definition(ini, name, sciences)
                    } else if kind.eq_ignore_ascii_case("CommandSet") {
                        self.sets
                            .parse_receiving_definition(ini, name, &self.buttons)
                    } else {
                        let (_, properties) = ini.read_receiving_named_properties()?;
                        self.powers
                            .parse_receiving_definition(name, &properties, load_type, sciences)
                            .map_err(|_| crate::common::ini::INIError::InvalidData)
                    }
                })
                .map_err(|error| format!("Receiving {kind} {name}: {error}"))?;
            }
            if next <= index {
                return Err("Invalid receiving action block extent".into());
            }
            index = next;
        }
        Ok(())
    }
}

#[cfg(test)]
mod receiving_action_catalog_tests {
    use super::*;
    #[test]
    fn ordered_action_overrides_use_own_science_and_command_catalog_and_isolate_peer() {
        use crate::common::rts::science::{
            SCIENCE_INVALID, ScienceInfo, ScienceNameFacts, ScienceStore,
        };
        let mut sciences = ScienceStore::new();
        sciences.add_science(ScienceInfo::new(SCIENCE_INVALID, "SCIENCE_CatalogOwn"));
        let facts = ScienceNameFacts::from_store(&sciences);
        let science = facts.science("SCIENCE_CatalogOwn").unwrap();
        let mut base = ReceivingActionDefinitions::default();
        base.apply_source("SpecialPower OwnedPower\nReloadTime = 3000\nRequiredScience = SCIENCE_CatalogOwn\nEnd\nCommandButton OwnedButton\nCommand = SPECIAL_POWER\nSpecialPower = OwnedPower\nScience = SCIENCE_CatalogOwn\nEnd\nCommandSet OwnedSet\n1 = OwnedButton\nEnd\n",&facts).unwrap();
        let id = base.powers.find_template("OwnedPower").unwrap().id;
        let mut a = base.clone();
        let mut b = base.clone();
        a.apply_source("SpecialPower OwnedPower\nReloadTime = 6000\nEnd\nCommandButton OwnedButton\nTextLabel = OWNED_A\nEnd\n",&facts).unwrap();
        a.apply_source("SpecialPower OwnedPower\nPublicTimer = Yes\nEnd\nCommandButton OwnedButton\nButtonImage = OWNED_A_IMAGE\nEnd\n",&facts).unwrap();
        b.apply_source("SpecialPower OwnedPower\nReloadTime = 9000\nEnd\nCommandButton OwnedButton\nTextLabel = OWNED_B\nEnd\n",&facts).unwrap();
        let power = a.powers.find_template("OwnedPower").unwrap();
        assert_eq!(
            (
                power.id,
                power.reload_time,
                power.required_science,
                power.public_timer
            ),
            (id, 180, science, true)
        );
        assert_eq!(
            b.powers.find_template("OwnedPower").unwrap().reload_time,
            270
        );
        assert_eq!(
            base.powers.find_template("OwnedPower").unwrap().reload_time,
            90
        );
        let button = a
            .buttons
            .find_command_button_resolved("OwnedButton")
            .unwrap();
        assert_eq!(button.text_label, "OWNED_A");
        assert_eq!(button.button_image, "OWNED_A_IMAGE");
        assert_eq!(button.sciences_ids, vec![science]);
        assert_eq!(
            a.sets
                .find_command_set_resolved("OwnedSet")
                .unwrap()
                .buttons[0]
                .as_deref(),
            Some("OwnedButton")
        );
        assert_eq!(
            b.buttons
                .find_command_button_resolved("OwnedButton")
                .unwrap()
                .text_label,
            "OWNED_B"
        );
        assert!(
            a.apply_source("CommandSet Invalid\n1 = MissingOwnedButton\nEnd\n", &facts)
                .is_err()
        );
        assert!(
            a.apply_source("SpecialPower Broken\nReloadTime = 6000\n", &facts)
                .is_err()
        );
        assert!(
            a.apply_source(
                "SpecialPower Broken\nRequiredScience = SCIENCE_Foreign\nEnd\n",
                &facts
            )
            .is_err()
        );
    }
}
