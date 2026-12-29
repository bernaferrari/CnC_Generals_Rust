//! Receiving object creation lists for one match and its map overrides.
use crate::game_logic::GameLogic;
use generals_sim::object_creation_list::{
    ObjectCreationList, ObjectCreationListDefinitions,
};

impl GameLogic {
    /// Exact receiving named definition; absence never selects a global store.
    pub(crate) fn object_creation_list_definition(&self, name: &str) -> Option<ObjectCreationList> {
        self.definitions.map_definitions.object_creation_lists.get(name).cloned()
    }

    pub(in crate::game_logic) fn has_object_creation_list(&self, name: &str) -> bool {
        self.definitions.map_definitions.object_creation_lists.get(name).is_some()
    }

    /// C++ OCLSpecialPower::findOCL — first owned UpgradeOCL else the OCL
    /// token on the module matching `power_template`, resolved against this
    /// session's receiving store only.
    pub(in crate::game_logic) fn receiving_special_power_ocl(
        &self,
        source: &super::super::Object,
        power_template: &str,
    ) -> Option<ObjectCreationList> {
        let module = source
            .thing()
            .template
            .modules.receiving_object_definition
            .as_ref()?
            .behavior_modules
            .iter()
            .find(|module| {
                module.class_name.eq_ignore_ascii_case("OCLSpecialPower")
                    && module
                        .attribute("SpecialPowerTemplate")
                        .and_then(|value| value.split_whitespace().next())
                        .is_some_and(|name| name.eq_ignore_ascii_case(power_template))
            })?;
        let player = self
            .player_owner_for_host_object(source)
            .and_then(|pid| self.roster.players.get(&pid));
        let override_ocl = module
            .attribute("UpgradeOCL")
            .into_iter()
            .flat_map(str::lines)
            .filter_map(|line| {
                let mut tokens = line.split_whitespace();
                Some((tokens.next()?, tokens.next()?))
            })
            .find_map(|(science, ocl)| {
                player
                    .is_some_and(|p| {
                        p.unlocked_sciences
                            .iter()
                            .any(|owned| owned.eq_ignore_ascii_case(science))
                    })
                    .then_some(ocl)
            });
        let name = override_ocl.or_else(|| {
            module
                .attribute("OCL")
                .and_then(|value| value.lines().next_back())
                .and_then(|line| line.split_whitespace().next())
        })?;
        self.object_creation_list_definition(name)
    }

    /// One immutable application definition set is captured before match workers.
    /// Map/Solo replaces named lists on a private effective map, never this base.
    pub(crate) fn admit_ocl_application_sources(
        &mut self,
        sources: &[String],
    ) -> Result<(), String> {
        self.definitions.map_definitions.object_creation_lists.admit_application_sources(sources)
    }

    /// Admit the immutable OCL application catalog owned by this session.
    /// The application baseline is fixed before live Objects capture die
    /// declarations; later map-specific OCL changes use the override path.
    pub fn admit_object_creation_list_sources<I>(&mut self, sources: I) -> Result<(), String>
    where
        I: IntoIterator<Item = String>,
    {
        if !self.objects.registered_is_empty() {
            return Err("Object creation lists must be admitted before live Objects".into());
        }
        let sources: Vec<String> = sources.into_iter().collect();
        self.admit_ocl_application_sources(&sources)
    }
    pub(crate) fn ocl_application_definitions(
        &self,
    ) -> std::sync::Arc<ObjectCreationListDefinitions> {
        self.definitions.map_definitions.object_creation_lists.application_definitions()
    }

    pub(crate) fn seed_ocl_application_definitions(
        &mut self,
        base: std::sync::Arc<ObjectCreationListDefinitions>,
    ) {
        self.definitions.map_definitions.object_creation_lists.seed_application_definitions(base);
    }

    pub(crate) fn reset_ocl_map_definitions(&mut self) {
        self.definitions.map_definitions.object_creation_lists.reset_to_application();
    }

    pub(crate) fn apply_receiving_ocl_overrides(
        &mut self,
        sources: &[String],
    ) -> Result<(), String> {
        self.definitions.map_definitions.object_creation_lists.apply_map_overrides(sources)
    }

    #[cfg(test)]
    pub(crate) fn admit_weapon_ocl_definition(
        &mut self,
        name: &str,
        ocl: ObjectCreationList,
    ) -> Result<(), String> {
        self.definitions.map_definitions.object_creation_lists.admit_definition(name, ocl)
    }
}
#[cfg(test)]
#[path = "object_creation_lists/ocl_content_tests.rs"]
mod ocl_content_tests;
