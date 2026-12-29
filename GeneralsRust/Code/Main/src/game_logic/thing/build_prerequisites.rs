//! Names resolved once at definition admission; gameplay borrows the session.
use super::*;
use game_engine::common::rts::{ProductionPrerequisite, ScienceType, ThingTemplateHandle};

#[derive(Debug, Clone, Default)]
pub(crate) struct PrerequisiteDefinitions {
    templates: HashMap<ThingTemplateHandle, String>,
    sciences: HashMap<ScienceType, String>,
}

impl PrerequisiteDefinitions {
    /// Resolve a handle from this template's admitted prerequisite catalog.
    pub(crate) fn template_name(&self, handle: ThingTemplateHandle) -> Option<&str> {
        self.templates.get(&handle).map(String::as_str)
    }

    pub(super) fn admit(prereqs: &[ProductionPrerequisite]) -> Self {
        Self::resolve(
            prereqs,
            |handle| {
                let id = u16::try_from(handle.value()).ok()?;
                let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
                Some(
                    guard
                        .as_ref()?
                        .find_by_template_id(id)?
                        .get_name()
                        .to_string(),
                )
            },
            |science| {
                let store = game_engine::common::rts::get_science_store()?;
                let name = store.get_internal_name_for_science(science);
                (!name.is_empty()).then(|| name.to_string())
            },
        )
    }

    pub(crate) fn admit_receiving(
        prereqs: &mut [ProductionPrerequisite],
        content: &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
    ) -> Result<Self, String> {
        for prerequisite in prereqs.iter_mut() {
            prerequisite.resolve_names_with(|name| {
                let plan = content
                    .admitted_template(name)
                    .ok_or_else(|| format!("Missing receiving prerequisite '{name}'"))?;
                Ok(Some(ThingTemplateHandle::new(plan.template_id() as u32)))
            })?;
            for unit in prerequisite.get_unit_prereqs() {
                let id = unit
                    .unit
                    .filter(|id| id.is_valid())
                    .and_then(|id| u16::try_from(id.value()).ok())
                    .ok_or("Receiving prerequisite has no resolved template identity")?;
                if content.template_name_for_id(id).is_none() {
                    return Err(format!(
                        "Unknown receiving prerequisite template identity {id}"
                    ));
                }
            }
            for &science in prerequisite.get_science_prereqs() {
                if content.science_name(science).is_none() {
                    return Err(format!("Unknown receiving science identity {science}"));
                }
            }
        }
        Ok(Self::resolve(
            prereqs,
            |handle| {
                content
                    .template_name_for_id(u16::try_from(handle.value()).ok()?)
                    .map(str::to_owned)
            },
            |science| content.science_name(science).map(str::to_owned),
        ))
    }

    pub(crate) fn resolve(
        prereqs: &[ProductionPrerequisite],
        template_name: impl Fn(ThingTemplateHandle) -> Option<String>,
        science_name: impl Fn(ScienceType) -> Option<String>,
    ) -> Self {
        let mut definitions = Self::default();
        for prereq in prereqs {
            for unit in prereq.get_unit_prereqs() {
                if let Some(handle) = unit.unit.filter(|handle| handle.is_valid()) {
                    if let Some(name) = (!unit.name.is_empty())
                        .then(|| unit.name.clone())
                        .or_else(|| template_name(handle))
                    {
                        definitions.templates.insert(handle, name);
                    }
                }
            }
            for &science in prereq.get_science_prereqs() {
                if let Some(name) = science_name(science) {
                    definitions.sciences.insert(science, name);
                }
            }
        }
        definitions
    }
}

/// One immutable quote batch. Only world-resolved templates can be
/// grouped by name. A local template with the same spelling may have
/// different reskin or variation edges, so keep those rows separate.
pub(crate) struct ProductionCounts<'a> {
    owner: u32,
    rows: Vec<(&'a ThingTemplate, i32, i32)>,
}

impl GameLogic {
    pub(crate) fn production_counts(&self, owner: u32) -> ProductionCounts<'_> {
        let mut counts = ProductionCounts {
            owner,
            rows: Vec::new(),
        };
        let mut index = game_engine::common::fast_hash::FxHashMap::default();
        for object in self.host_objects().registered_values() {
            if object.owner_player_id != Some(owner) || object.status.under_construction {
                continue;
            }
            let name = object.identity.template_name.as_str();
            let row = if let Some(&row) = index.get(name) {
                row
            } else {
                let row = counts.rows.len();
                let template = if let Some(defined) = self.definitions.templates.get(name) {
                    index.insert(name, row);
                    defined
                } else {
                    &object.thing().template
                };
                counts.rows.push((template, 0, 0));
                row
            };
            counts.rows[row].1 += 1;
            counts.rows[row].2 += i32::from(object.is_alive() && !object.status.effectively_dead);
        }
        counts
    }
}

impl ThingTemplate {
    /// CPP ThingTemplate.cpp:1454–1492; catalog lookup has already selected
    /// the final override. Reskin and build-variation identities remain data.
    pub(crate) fn is_equivalent_to(&self, other: &Self) -> bool {
        self.name == other.name
            || self
                .reskinned_from
                .as_deref()
                .is_some_and(|base| base == other.name)
            || other
                .reskinned_from
                .as_deref()
                .is_some_and(|base| base == self.name)
            || matches!((&self.reskinned_from, &other.reskinned_from), (Some(a), Some(b)) if a == b)
            || self
                .construction.build_variations
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&other.name))
            || other
                .construction.build_variations
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&self.name))
    }

    pub(crate) fn bind_receiving_template_facts(
        &mut self,
        plan: &game_engine::common::thing::thing_template::AdmittedReceivingTemplate,
        content: &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
    ) -> Result<(), String> {
        use game_engine::common::system::kind_of::KindOfMask;
        use generals_sim::crate_pickup::power_plant_sabotage::PowerPlantSabotageRule;

        let sabotage_rules =
            PowerPlantSabotageRule::from_admitted_template(plan, content.science_facts_ref())?;
        let mut prereqs = plan.production_prerequisites().to_vec();
        let definitions = PrerequisiteDefinitions::admit_receiving(&mut prereqs, content)?;
        self.construction.production_prerequisites = prereqs;
        self.construction.prerequisite_definitions = definitions;
        self.construction.command_set_name = plan.command_set_name().to_string();
        self.construction.buildable_status = plan.buildable_status();
        self.reskinned_from = plan.reskin_name().map(str::to_owned);
        self.construction.build_variations = plan.build_variations().map(str::to_owned).collect();
        // Construction uses the effective template. A Map.ini override can
        // remove DOZER even when the base factory node still has that flag.
        if plan.template().is_kind_of_mask(KindOfMask::DOZER.bits()) {
            self.kind_of.insert(crate::game_logic::KindOf::Dozer);
        } else {
            self.kind_of.remove(&crate::game_logic::KindOf::Dozer);
        }
        // ThingTemplate.cpp initializes this field to zero before the factory
        // copies any defaults or applies authored overrides.
        self.power_plant.energy_production = Some(plan.template().get_energy_production());
        self.power_plant.power_plant_sabotage_rules = sabotage_rules;
        for declaration in self.modules.native_die_declarations.iter_mut().flatten() {
            declaration.bind_crate_names(plan.behavior_modules());
        }
        Ok(())
    }

    /// Template names to own before this one: any one of every group.
    #[cfg(gpui_menu_native)]
    pub(crate) fn required_buildings(&self) -> Vec<Vec<String>> {
        let mut groups: Vec<Vec<String>> = Vec::new();
        for prereq in &self.construction.production_prerequisites {
            for (i, unit) in prereq.get_unit_prereqs().iter().enumerate() {
                let name = if unit.name.is_empty() {
                    unit.unit.and_then(|handle| self.construction.prerequisite_definitions.template_name(handle)).unwrap_or_default()
                } else {
                    &unit.name
                };
                if name.is_empty() { continue; }
                match groups.last_mut() {
                    Some(group) if i > 0 && unit.flags.has_or_with_prev() => group.push(name.to_owned()),
                    _ => groups.push(vec![name.to_owned()]),
                }
            }
        }
        groups
    }

    pub(crate) fn prerequisites_satisfied(&self, world: &GameLogic, player: &Player) -> bool {
        self.prerequisites_with_counts(world, player, None)
    }

    pub(crate) fn prerequisites_with_counts(
        &self,
        world: &GameLogic,
        player: &Player,
        batch: Option<&ProductionCounts<'_>>,
    ) -> bool {
        self.construction.production_prerequisites.iter().all(|prereq| {
            // Retain Common's original science/AND/OR/MAX_PREREQ algorithm.
            prereq.is_satisfied_with_counter(
                |science| {
                    self.construction.prerequisite_definitions
                        .sciences
                        .get(&science)
                        .is_some_and(|name| {
                            player.unlocked_sciences.iter().any(|owned| {
                                owned.eq_ignore_ascii_case(name)
                                    || owned.eq_ignore_ascii_case(&format!("SCIENCE_{name}"))
                                    || name.eq_ignore_ascii_case(&format!("SCIENCE_{owned}"))
                            })
                        })
                },
                |handles, ignore_dead, counts| {
                    use game_engine::common::rts::production_prerequisite::MAX_PREREQ;
                    counts.fill(0);
                    // Resolve the query once, outside the live object scan.
                    let mut required = [None; MAX_PREREQ];
                    let required = &mut required[..handles.len()];
                    for (index, &handle) in handles.iter().enumerate() {
                        required[index] = prereq.get_unit_prereqs().get(index)
                            .filter(|unit| !unit.name.is_empty())
                            .map(|unit| &unit.name)
                            .or_else(|| self.construction.prerequisite_definitions.templates.get(&handle))
                            .and_then(|name| world.definitions.templates.get(name));
                    }
                    if required.iter().all(Option::is_none) {
                        return;
                    }
                    // CPP Team::countObjectsByThingTemplate counts an object
                    // only for its first matching entry, even for duplicate
                    // or equivalent prerequisite templates.
                    let mut add = |actual: &ThingTemplate, n: i32| {
                        if let Some(index) = required.iter().position(|wanted| {
                            wanted.is_some_and(|template| actual.is_equivalent_to(template))
                        }) {
                            counts[index] += n;
                        }
                    };
                    if let Some(batch) = batch.filter(|batch| batch.owner == player.id) {
                        for &(actual, all, alive) in &batch.rows {
                            add(actual, if ignore_dead { alive } else { all });
                        }
                        return;
                    }
                    for object in world.host_objects().registered_values() {
                        if object.owner_player_id != Some(player.id)
                            || object.status.under_construction
                            || (ignore_dead
                                && (!object.is_alive() || object.status.effectively_dead))
                        {
                            continue;
                        }
                        let actual = world
                            .definitions.templates
                            .get(&object.identity.template_name)
                            .unwrap_or(&object.thing().template);
                        add(actual, 1);
                    }
                },
            )
        })
    }
}

impl GameLogic {
    /// CPP Player::canBuild: permission, status, prerequisites, then type cap.
    /// Cash, faction similarity and producer availability are separate queries.
    pub(in crate::game_logic) fn script_player_can_build_template(
        &self,
        player: &Player,
        name: &str,
    ) -> bool {
        use crate::game_logic::host_production_buildable_command_residual::{
            BSTATUS_IGNORE_PREREQUISITES, BSTATUS_NO, BSTATUS_ONLY_BY_AI,
        };
        let Some(template) = self.definitions.templates.get(name) else {
            return false;
        };
        if !player.allowed_to_build(template.is_kind_of(KindOf::Structure)) {
            return false;
        }
        match template.construction.buildable_status {
            BSTATUS_NO => return false,
            BSTATUS_IGNORE_PREREQUISITES => return true,
            BSTATUS_ONLY_BY_AI if !player.is_computer() => return false,
            _ => {}
        }
        template.prerequisites_satisfied(self, player)
            && self.can_build_more_of_type(Some(player.id), player.team, name)
    }
}
