//! Immutable receiving armor definitions. C++ ArmorStore::reset is a no-op.
pub(crate) use generals_sim::armor::ArmorDefinitions;
use std::sync::Arc;

impl super::GameLogic {
    /// Admit at the original content phase before factory callbacks. Rebinding
    /// existing definition views also preserves C++ named ArmorTemplate identity
    /// when a Map.ini block replaces a row in the current session.
    pub fn admit_armor_definitions(&mut self, catalog: Arc<ArmorDefinitions>) {
        self.rules.combat_rules.armor_definitions = Some(Arc::clone(&catalog));
        for template in self.definitions.templates.values_mut() {
            template.body.armor_definitions = Some(Arc::clone(&catalog));
        }
        for object in self.objects.registered_values_mut() {
            object.template_mut().body.armor_definitions = Some(Arc::clone(&catalog));
        }
    }
    pub(crate) fn current_armor_definitions(&self) -> Option<&Arc<ArmorDefinitions>> {
        self.rules.combat_rules.armor_definitions.as_ref()
    }
}

#[cfg(test)]
#[path = "armor_definition_owner_tests.rs"]
mod tests;
