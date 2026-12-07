//! Ordered behavior-module capture and copied-default retention policy.
//!
//! The value parser keeps module bodies on `BehaviorModuleDefinition`. This
//! lane keeps only declaration order, wrapper flags, and the scalar KindOf /
//! IsTrainable state needed to replay C++ `clearCopiedFromDefaultEntries`.
use super::*;

impl ObjectDefinition {
    pub(super) fn capture_behavior_module_operations(
        &mut self,
        properties: &HashMap<String, String>,
        create_overrides: bool,
    ) {
        self.behavior_module_operations.clear();
        self.capture_behavior_module_operations_in(properties, None, create_overrides);
    }

    pub(super) fn capture_behavior_module_operations_in(
        &mut self,
        properties: &HashMap<String, String>,
        wrapper: Option<&str>,
        create_overrides: bool,
    ) {
        use game_engine::common::thing::thing_template::ObjectIniFields;
        let fields = ObjectIniFields::new(properties);
        for field in fields.declarations() {
            let name = field.name();
            let value = field.value();
            if name.eq_ignore_ascii_case("KindOf") {
                self.behavior_module_operations
                    .push(BehaviorModuleOperation::KindOf(value.to_owned()));
            }
            if name.eq_ignore_ascii_case("IsTrainable") {
                self.behavior_module_operations
                    .push(BehaviorModuleOperation::Trainable(
                        value.eq_ignore_ascii_case("yes"),
                    ));
            }
            if name == "RemoveModule" || name == "ReplaceModule" {
                self.behavior_module_operations
                    .push(BehaviorModuleOperation::Remove(value.to_owned()));
            }
            if matches!(name, "Behavior" | "Body") {
                let mut tokens = value.split_whitespace();
                if let Some(class_name) = tokens.next() {
                    self.behavior_module_operations
                        .push(BehaviorModuleOperation::Add {
                            declaration: BehaviorModuleDeclaration {
                                class_name: class_name.to_owned(),
                                module_tag: tokens.next().map(str::to_owned),
                                inheritable: wrapper == Some("InheritableModule"),
                                overrideable_by_like_kind: wrapper
                                    == Some("OverrideableByLikeKind"),
                            },
                            clear_copied: !create_overrides,
                        });
                }
            }
            if matches!(
                name,
                "AddModule" | "InheritableModule" | "OverrideableByLikeKind" | "ReplaceModule"
            ) {
                self.capture_behavior_module_operations_in(
                    &fields.nested_properties(field.key()),
                    Some(name),
                    create_overrides,
                );
            }
        }
    }

    /// Ordered operations plus a compatibility fallback for uncaptured
    /// programmatic rows. Parsed INI rows already have Add operations; manual
    /// `behavior_modules` still need their class interface to participate in
    /// default clearing instead of silently disabling it.
    pub(crate) fn behavior_operations_for_clearing(
        &self,
    ) -> std::borrow::Cow<'_, [BehaviorModuleOperation]> {
        let has_add = self
            .behavior_module_operations
            .iter()
            .any(|operation| matches!(operation, BehaviorModuleOperation::Add { .. }));
        if has_add || self.behavior_modules.is_empty() {
            return std::borrow::Cow::Borrowed(&self.behavior_module_operations);
        }
        let mut operations = self.behavior_module_operations.clone();
        operations.extend(self.behavior_modules.iter().map(|module| {
            BehaviorModuleOperation::Add {
                declaration: BehaviorModuleDeclaration {
                    class_name: module.class_name.clone(),
                    module_tag: module.module_tag.clone(),
                    inheritable: false,
                    overrideable_by_like_kind: false,
                },
                clear_copied: true,
            }
        }));
        std::borrow::Cow::Owned(operations)
    }

    /// Mark every behavior row authored by DefaultThingTemplate as copied for
    /// a receiving object. Wrapper flags come from that default object's own
    /// ordered declaration capture.
    pub(crate) fn copied_default_behavior_facts(&self) -> Vec<CopiedDefaultBehaviorModule> {
        self.behavior_modules
            .iter()
            .filter_map(|module| {
                let tag = module.module_tag.as_ref()?;
                let declaration = self.behavior_module_operations.iter().find_map(|operation| {
                    let BehaviorModuleOperation::Add { declaration, .. } = operation else {
                        return None;
                    };
                    let tag_matches = declaration
                        .module_tag
                        .as_deref()
                        .is_some_and(|candidate| candidate.eq_ignore_ascii_case(tag));
                    (tag_matches
                        || (declaration.module_tag.is_none()
                            && declaration.class_name == module.class_name))
                    .then_some(declaration)
                });
                Some(CopiedDefaultBehaviorModule {
                    module_tag: tag.clone(),
                    inheritable: declaration.is_some_and(|decl| decl.inheritable),
                    overrideable_by_like_kind: declaration
                        .is_some_and(|decl| decl.overrideable_by_like_kind),
                })
            })
            .collect()
    }

    /// Replay C++ ThingTemplate.cpp:382-455 for copied DefaultThingTemplate
    /// behavior rows. Parent-authored rows are outside `copied_modules` and are
    /// never removed merely because an incoming module shares an interface.
    pub(crate) fn surviving_copied_default_behavior_modules(
        parent_modules: &[BehaviorModuleDefinition],
        copied_modules: &[CopiedDefaultBehaviorModule],
        operations: &[BehaviorModuleOperation],
        initial_context: ClientModuleParseContext,
    ) -> Vec<CopiedDefaultBehaviorModule> {
        use game_engine::common::system::kind_of::KindOfMask;
        use game_engine::common::thing::module::{ModuleInterfaceType, ModuleType};
        use game_engine::common::thing::module_factory::ModuleFactory;
        use game_engine::common::thing::thing_template::CopiedModulePolicy;

        let mut surviving = copied_modules
            .iter()
            .filter(|copied| {
                parent_modules.iter().any(|module| {
                    module
                        .module_tag
                        .as_deref()
                        .is_some_and(|tag| tag.eq_ignore_ascii_case(&copied.module_tag))
                })
            })
            .cloned()
            .collect::<Vec<_>>();
        if surviving.is_empty() {
            return surviving;
        }

        let mut kind_of = initial_context.kind_of;
        let mut trainable = initial_context.trainable;
        for operation in operations {
            match operation {
                BehaviorModuleOperation::KindOf(value) => {
                    if let Ok(updated) = KindOfMask::parse_ini(kind_of, value) {
                        kind_of = updated;
                    }
                }
                BehaviorModuleOperation::Trainable(value) => trainable = *value,
                BehaviorModuleOperation::Remove(tag) => {
                    surviving.retain(|copied| !copied.module_tag.eq_ignore_ascii_case(tag));
                }
                BehaviorModuleOperation::Add {
                    declaration,
                    clear_copied,
                } => {
                    if !clear_copied {
                        continue;
                    }
                    let incoming_mask = ModuleFactory::find_builtin_module_interface_mask(
                        &declaration.class_name,
                        ModuleType::Behavior,
                    );
                    if incoming_mask == ModuleInterfaceType::NONE {
                        continue;
                    }
                    let tokens = kind_of.to_string_list();
                    let has = |name: &str| {
                        tokens.iter().any(|token| token.eq_ignore_ascii_case(name))
                    };
                    let disallowed = [
                        "AIRCRAFT",
                        "SHRUBBERY",
                        "OPTIMIZED_TREE",
                        "STRUCTURE",
                        "DRAWABLE_ONLY",
                        "MOB_NEXUS",
                        "IGNORED_IN_GUI",
                        "CLEARED_BY_BUILD",
                        "DEFENSIVE_WALL",
                        "BALLISTIC_MISSILE",
                        "SUPPLY_SOURCE",
                        "BOAT",
                        "INERT",
                        "BRIDGE",
                        "LANDMARK_BRIDGE",
                        "BRIDGE_TOWER",
                    ]
                    .iter()
                    .any(|name| has(name));
                    let candidate = ["SCORE", "VEHICLE", "INFANTRY", "PORTABLE_STRUCTURE"]
                        .iter()
                        .any(|name| has(name));

                    surviving.retain(|copied| {
                        let Some(module) = parent_modules.iter().find(|module| {
                            module
                                .module_tag
                                .as_deref()
                                .is_some_and(|tag| tag.eq_ignore_ascii_case(&copied.module_tag))
                        }) else {
                            return false;
                        };
                        let copied_mask = ModuleFactory::find_builtin_module_interface_mask(
                            &module.class_name,
                            ModuleType::Behavior,
                        );
                        if copied_mask.0 & incoming_mask.0 == 0 {
                            return true;
                        }
                        CopiedModulePolicy {
                            name: &module.class_name,
                            tag: &copied.module_tag,
                            inheritable: copied.inheritable,
                            overrideable_by_like_kind: copied.overrideable_by_like_kind,
                        }
                        .survives_override(
                            &declaration.class_name,
                            trainable,
                            disallowed,
                            candidate,
                        )
                    });
                }
            }
        }
        surviving
    }
}
