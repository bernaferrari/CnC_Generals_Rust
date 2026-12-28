//! Ordered native client module-data capture and copied-parent resolution.
use super::*;
use game_engine::common::system::kind_of::KindOfMask;
use game_engine::common::thing::thing_template::CopiedModulePolicy;

impl ClientModuleParseContext {
    pub(super) fn apply_kind_of(&mut self, value: &str) {
        if let Ok(updated) = KindOfMask::parse_ini(self.kind_of, value) {
            self.kind_of = updated;
        }
    }

    /// ThingTemplate.cpp:382–455 uses the flags at this declaration for both
    /// behavior and client modules. Each caller first matches its own interfaces.
    pub(super) fn retains_copied_module(
        self,
        policy: CopiedModulePolicy<'_>,
        incoming: &str,
    ) -> bool {
        let immune = KindOfMask::AIRCRAFT
            | KindOfMask::SHRUBBERY
            | KindOfMask::OPTIMIZED_TREE
            | KindOfMask::STRUCTURE
            | KindOfMask::DRAWABLE_ONLY
            | KindOfMask::MOB_NEXUS
            | KindOfMask::IGNORED_IN_GUI
            | KindOfMask::CLEARED_BY_BUILD
            | KindOfMask::DEFENSIVE_WALL
            | KindOfMask::BALLISTIC_MISSILE
            | KindOfMask::SUPPLY_SOURCE
            | KindOfMask::BOAT
            | KindOfMask::INERT
            | KindOfMask::BRIDGE
            | KindOfMask::LANDMARK_BRIDGE
            | KindOfMask::BRIDGE_TOWER;
        let candidates = KindOfMask::SCORE
            | KindOfMask::VEHICLE
            | KindOfMask::INFANTRY
            | KindOfMask::PORTABLE_STRUCTURE;
        policy.survives_override(
            incoming,
            self.trainable,
            self.kind_of.intersects(immune),
            self.kind_of.intersects(candidates),
        )
    }
}

impl ObjectDefinition {
    pub(super) fn capture_client_modules(
        &mut self,
        properties: &HashMap<String, String>,
        create_overrides: bool,
    ) {
        self.client_module_operations.clear();
        self.capture_behavior_module_operations(properties, create_overrides);
        self.capture_client_module_operations(properties, None, create_overrides);
        self.resolve_client_modules(&[], ClientModuleParseContext::default());
    }

    pub(super) fn capture_client_module_operations(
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
                self.client_module_operations
                    .push(ClientModuleOperation::KindOf(value.to_owned()));
            }
            if name.eq_ignore_ascii_case("IsTrainable") {
                self.client_module_operations
                    .push(ClientModuleOperation::Trainable(
                        value.eq_ignore_ascii_case("yes"),
                    ));
            }
            if name == "RemoveModule" || name == "ReplaceModule" {
                self.client_module_operations
                    .push(ClientModuleOperation::Remove(value.to_owned()));
            }
            if let Some(kind) = match name {
                "Draw" => Some(ClientModuleKind::Draw),
                "ClientUpdate" => Some(ClientModuleKind::ClientUpdate),
                _ => None,
            } {
                let mut tokens = value.split_whitespace();
                if let Some(class_name) = tokens.next() {
                    self.client_module_operations
                        .push(ClientModuleOperation::Add {
                            declaration: ClientModuleDeclaration {
                                kind,
                                class_name: class_name.to_owned(),
                                module_tag: tokens.next().map(str::to_owned),
                                body: properties
                                    .get(&format!("{}.__body", field.key()))
                                    .cloned()
                                    .unwrap_or_default(),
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
                self.capture_client_module_operations(
                    &fields.nested_properties(field.key()),
                    Some(name),
                    create_overrides,
                );
            }
        }
    }

    /// Replay C++ parseModuleName/clearCopiedFromDefaultEntries for client
    /// interfaces. Parent entries are copied; newly authored entries are not.
    pub(crate) fn resolve_client_modules(
        &mut self,
        parent: &[ClientModuleDeclaration],
        mut context: ClientModuleParseContext,
    ) {
        let mut resolved = parent
            .iter()
            .cloned()
            .map(|module| (module, true))
            .collect::<Vec<_>>();
        for operation in &self.client_module_operations {
            match operation {
                ClientModuleOperation::KindOf(value) => context.apply_kind_of(value),
                ClientModuleOperation::Trainable(value) => context.trainable = *value,
                ClientModuleOperation::Remove(tag) => {
                    resolved.retain(|(module, _)| module.module_tag.as_ref() != Some(tag))
                }
                ClientModuleOperation::Add {
                    declaration,
                    clear_copied,
                } => {
                    if *clear_copied {
                        resolved.retain(|(module, copied)| {
                            if !copied || module.kind != declaration.kind {
                                return true;
                            }
                            let policy = CopiedModulePolicy {
                                name: &module.class_name,
                                tag: module.module_tag.as_deref().unwrap_or(""),
                                inheritable: module.inheritable,
                                overrideable_by_like_kind: module.overrideable_by_like_kind,
                            };
                            context.retains_copied_module(policy, &declaration.class_name)
                        });
                    }
                    resolved.push((declaration.clone(), false));
                }
            }
        }
        self.client_module_parse_context = context;
        self.client_modules = resolved.into_iter().map(|(module, _)| module).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_module_mask_tracks_incremental_high_bit_exclusions() {
        let mut context = ClientModuleParseContext::default();
        let survives = |context: ClientModuleParseContext| {
            context.retains_copied_module(
                CopiedModulePolicy {
                    name: "StealthUpdate",
                    tag: "ModuleTag_DefaultStealthUpdate",
                    inheritable: false,
                    overrideable_by_like_kind: true,
                },
                "LifetimeUpdate",
            )
        };
        context.apply_kind_of("PORTABLE_STRUCTURE");
        assert!(survives(context));
        context.apply_kind_of("+OPTIMIZED_TREE");
        assert!(!survives(context));
        context.apply_kind_of("-OPTIMIZED_TREE +BALLISTIC_MISSILE");
        assert!(!survives(context));
        context.apply_kind_of("-BALLISTIC_MISSILE");
        assert!(survives(context));
        context.apply_kind_of("NONE");
        assert!(!survives(context));
    }
}
