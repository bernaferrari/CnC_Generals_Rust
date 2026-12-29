use super::WW3DAssetManager;
use crate::assets::ini_parser::ObjectDefinition;
use log::warn;
#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};

fn inheritance_source<'a>(row: &'a ObjectDefinition, default: Option<&'a str>) -> Option<&'a str> {
    row.parent_name.as_deref().or_else(|| {
        default.filter(|_| !WW3DAssetManager::is_default_thing_template_name(&row.name))
    })
}

impl WW3DAssetManager {
    /// Plan one parent-first pass. Walking explicit chains avoids recursion for
    /// deeply nested mod content. Roots are sorted so even a malformed cycle
    /// has a stable starting point, independent of worker scheduling.
    pub(super) fn resolve_definitions(
        raw: HashMap<String, ObjectDefinition>,
    ) -> HashMap<String, ObjectDefinition> {
        let mut resolved = HashMap::with_capacity(raw.len());
        let mut depth: HashMap<String, usize> = HashMap::with_capacity(raw.len());
        let mut pending: BTreeMap<_, _> = raw.into_iter().collect();
        let default = pending
            .keys()
            .find(|name| Self::is_default_thing_template_name(name))
            .cloned();
        let mut levels: Vec<Vec<_>> = Vec::new();
        let mut chain = Vec::new();
        while let Some(root) = pending.pop_first() {
            chain.push(root);
            let mut level = 0;
            while let Some((_, row)) = chain.last() {
                let Some(parent) = inheritance_source(row, default.as_deref()) else {
                    break;
                };
                if let Some(entry) = pending.remove_entry(parent) {
                    chain.push(entry);
                } else {
                    if let Some(parent_depth) = depth.get(parent) {
                        level = parent_depth + 1;
                    } else if let Some((name, seed)) = chain.iter().find(|(name, _)| name == parent)
                    {
                        // Match the recursive loader's fallback at a repeated name.
                        warn!("Detected cyclic object inheritance while resolving '{name}'");
                        resolved.insert(name.clone(), seed.clone());
                    }
                    break;
                }
            }
            while let Some((name, row)) = chain.pop() {
                if levels.len() == level {
                    levels.push(Vec::new());
                }
                depth.insert(name.clone(), level);
                levels[level].push((name, row));
                level += 1;
            }
        }

        // Independent siblings borrow the completed parents. Only a named
        // parent becomes a full copy, as the merge mutates that template.
        for rows in levels {
            #[cfg(not(target_arch = "wasm32"))]
            let rows = rows.into_par_iter();
            #[cfg(target_arch = "wasm32")]
            let rows = rows.into_iter();
            let merged = rows
                .map(|(name, row)| {
                    let parent = inheritance_source(&row, default.as_deref())
                        .and_then(|key| resolved.get(key));
                    let result = match parent {
                        Some(parent) if row.parent_name.is_some() => {
                            Self::merge_definition_inheritance(parent.clone(), row)
                        }
                        Some(template) => Self::merge_default_thing_template(template, row),
                        None => row,
                    };
                    (name, result)
                })
                .collect::<Vec<_>>();
            resolved.extend(merged);
        }
        resolved
    }

    pub(crate) fn merge_definition_inheritance(
        mut parent: ObjectDefinition,
        mut child: ObjectDefinition,
    ) -> ObjectDefinition {
        let source_declarations = ObjectDefinition::inherited_source_declarations(&parent, &child);
        let initial_context = parent.client_module_parse_context;
        parent.source_declarations = source_declarations;
        Self::merge_behavior_modules(&mut parent, &mut child);
        parent.name = child.name;
        parent.parent_name = child.parent_name;
        if !child.object_type.is_empty() {
            parent.object_type = child.object_type;
        }
        if !child.display_name.is_empty() {
            parent.display_name = child.display_name;
        }
        parent.model_name = child.model_name.or(parent.model_name);
        parent.draw_module = child.draw_module.or(parent.draw_module);
        let inherited_client_modules = std::mem::take(&mut parent.client_modules);
        parent.client_module_operations = child.client_module_operations;

        parent.armor_type = child.armor_type.or(parent.armor_type);
        parent.hit_points = child.hit_points.or(parent.hit_points);
        // An explicit child `Scale = 1.0` must reset a parent's non-default
        // asset scale.  Comparing only the numeric value loses C++ INI
        // provenance for ChildObject/ObjectReskin inheritance.
        if child.scale_was_specified {
            parent.scale = child.scale;
            parent.scale_was_specified = true;
        }
        parent.owner = child.owner.or(parent.owner);
        parent.primary_weapon = child.primary_weapon.or(parent.primary_weapon);
        parent.secondary_weapon = child.secondary_weapon.or(parent.secondary_weapon);
        parent.tertiary_weapon = child.tertiary_weapon.or(parent.tertiary_weapon);

        // C++ ThingTemplate::parseWeaponTemplateSet clears every inherited
        // WeaponSet on the first child-authored WeaponSet
        // (`m_weaponsCopiedFromDefault`).  Retain the child's complete source
        // order rather than hybrid-merging condition rows: an omitted mine
        // row in a ChildObject must not leak through from its parent.
        if !child.weapon_sets.is_empty() {
            parent.weapon_sets = child.weapon_sets;
        }
        if !child.armor_sets.is_empty() {
            parent.armor_sets = child.armor_sets;
        }
        parent.subdual_damage_cap = child.subdual_damage_cap.or(parent.subdual_damage_cap);
        parent.subdual_heal_rate_frames = child
            .subdual_heal_rate_frames
            .or(parent.subdual_heal_rate_frames);
        parent.subdual_heal_amount = child.subdual_heal_amount.or(parent.subdual_heal_amount);

        // A ChildObject/ObjectReskin overrides the parent set it names, but
        // every row authored by the child stays in source order.  In
        // particular, a custom child with duplicate SET_NORMAL declarations
        // remains visibly ambiguous to RiderChangeContain rather than being
        // collapsed to the final declaration by the old compatibility map.
        if !child.locomotor_sets.is_empty() {
            parent.locomotor_sets.retain(|parent_set| {
                !child.locomotor_sets.iter().any(|child_set| {
                    child_set
                        .set_name
                        .eq_ignore_ascii_case(&parent_set.set_name)
                })
            });
            parent.locomotor_sets.extend(child.locomotor_sets);
        }

        parent.textures.extend(child.textures);
        parent.attributes.extend(child.attributes);

        parent.resolve_client_modules(&inherited_client_modules, initial_context);
        if parent.source_declarations.is_some() {
            parent.draw_modules = Self::resolved_draw_module_bodies(
                &parent.client_modules,
                &parent.draw_modules,
                &child.draw_modules,
            );
        } else if !child.draw_modules.is_empty() {
            parent.draw_modules = child.draw_modules;
        }
        parent
    }

    fn merge_behavior_modules(parent: &mut ObjectDefinition, child: &mut ObjectDefinition) {
        let surviving_copied = {
            let clearing_operations = child.behavior_operations_for_clearing();
            ObjectDefinition::surviving_copied_default_behavior_modules(
                &parent.behavior_modules,
                &parent.copied_default_behavior_modules,
                clearing_operations.as_ref(),
                parent.client_module_parse_context,
            )
        };

        if !parent.copied_default_behavior_modules.is_empty() {
            let copied_tags = &parent.copied_default_behavior_modules;
            parent.behavior_modules.retain(|module| {
                let Some(tag) = module.module_tag.as_deref() else {
                    return true;
                };
                let copied = copied_tags
                    .iter()
                    .any(|copied| copied.module_tag.eq_ignore_ascii_case(tag));
                !copied
                    || surviving_copied
                        .iter()
                        .any(|copied| copied.module_tag.eq_ignore_ascii_case(tag))
            });
            parent.copied_default_behavior_modules = surviving_copied;
        }
        parent.behavior_module_operations = std::mem::take(&mut child.behavior_module_operations);
        // Behavior module tags are the C++ INI override identity.  A child
        // with the same tag replaces that one parent module in place; a new
        // tag appends in source order.  Merging only raw field names would
        // cross-contaminate unrelated modules such as DockUpdate and Contain.
        for child_module in std::mem::take(&mut child.behavior_modules) {
            if let Some(child_tag) = child_module.module_tag.as_deref() {
                if let Some(index) = parent.behavior_modules.iter().position(|parent_module| {
                    parent_module
                        .module_tag
                        .as_deref()
                        .is_some_and(|parent_tag| parent_tag.eq_ignore_ascii_case(child_tag))
                }) {
                    parent
                        .copied_default_behavior_modules
                        .retain(|copied| !copied.module_tag.eq_ignore_ascii_case(child_tag));
                    parent.behavior_modules[index] = child_module;
                    continue;
                }
            }
            parent.behavior_modules.push(child_module);
        }
    }

    pub(super) fn is_default_thing_template_name(name: &str) -> bool {
        name.eq_ignore_ascii_case("DefaultThingTemplate")
    }

    /// Copy DefaultThingTemplate scalars/collections the way C++
    /// `ThingFactory::newTemplate` does (`*newTemplate = *defaultT`).
    ///
    /// A declared Draw follows the existing replacement policy. Without one,
    /// the default Draw and its model remain the effective source definition,
    /// matching the copied template before any Object-local fields are parsed.
    pub(crate) fn merge_default_thing_template(
        default: &ObjectDefinition,
        mut child: ObjectDefinition,
    ) -> ObjectDefinition {
        child.source_declarations =
            ObjectDefinition::inherited_source_declarations(default, &child);
        child.resolve_client_modules(&default.client_modules, default.client_module_parse_context);
        if child.source_declarations.is_some() {
            child.draw_modules = Self::resolved_draw_module_bodies(
                &child.client_modules,
                &default.draw_modules,
                &child.draw_modules,
            );
        }
        if child.source_declarations.is_none()
            && child.draw_modules.is_empty()
            && child.draw_module.is_none()
        {
            child.draw_modules = default.draw_modules.clone();
            child.draw_module = default.draw_module.clone();
            if child.model_name.is_none() {
                child.model_name = default.model_name.clone();
            }
        }

        if child.draw_module.is_none() {
            child.draw_module = child
                .draw_modules
                .first()
                .map(|module| module.declaration.clone());
            if child.model_name.is_none() && !child.draw_modules.is_empty() {
                child.model_name = default.model_name.clone();
            }
        }
        Self::inherit_default_behaviors(default, &mut child);
        child.attributes =
            Self::overlay_ini_attributes(default.attributes.clone(), child.attributes);

        if child.weapon_sets.is_empty() {
            child.weapon_sets = default.weapon_sets.clone();
            if child.primary_weapon.is_none() {
                child.primary_weapon = default.primary_weapon.clone();
            }
            if child.secondary_weapon.is_none() {
                child.secondary_weapon = default.secondary_weapon.clone();
            }
            if child.tertiary_weapon.is_none() {
                child.tertiary_weapon = default.tertiary_weapon.clone();
            }
        }
        if child.armor_sets.is_empty() {
            child.armor_sets = default.armor_sets.clone();
            if child.armor_type.is_none() {
                child.armor_type = default.armor_type.clone();
            }
        }
        child.hit_points = child.hit_points.or(default.hit_points);
        if !child.scale_was_specified {
            child.scale = default.scale;
            child.scale_was_specified = default.scale_was_specified;
        }
        if child.owner.is_none() {
            child.owner = default.owner.clone();
        }
        child.subdual_damage_cap = child.subdual_damage_cap.or(default.subdual_damage_cap);
        child.subdual_heal_rate_frames = child
            .subdual_heal_rate_frames
            .or(default.subdual_heal_rate_frames);
        child.subdual_heal_amount = child.subdual_heal_amount.or(default.subdual_heal_amount);
        if child.locomotor_sets.is_empty() {
            child.locomotor_sets = default.locomotor_sets.clone();
        }
        child
    }

    fn inherit_default_behaviors(default: &ObjectDefinition, child: &mut ObjectDefinition) {
        // ThingFactory.cpp copies DefaultThingTemplate wholesale before the
        // Object body is parsed. Behavior rows therefore begin with the
        // default rows, but each child module can clear a copied row whose
        // registered interface mask overlaps it (ThingTemplate.cpp:382-455).
        if default.behavior_modules.is_empty() {
            return;
        }
        let copied_behavior_facts = default.copied_default_behavior_facts();
        let child_behavior_operations = child.behavior_operations_for_clearing();
        let surviving_copied = ObjectDefinition::surviving_copied_default_behavior_modules(
            &default.behavior_modules,
            &copied_behavior_facts,
            child_behavior_operations.as_ref(),
            default.client_module_parse_context,
        );
        let mut behavior_modules = default
            .behavior_modules
            .iter()
            .filter(|module| {
                module.module_tag.is_none()
                    || module.module_tag.as_deref().is_some_and(|tag| {
                        surviving_copied
                            .iter()
                            .any(|copied| copied.module_tag.eq_ignore_ascii_case(tag))
                    })
            })
            .cloned()
            .collect::<Vec<_>>();
        behavior_modules.append(&mut child.behavior_modules);
        child.behavior_modules = behavior_modules;
        child.copied_default_behavior_modules = surviving_copied;
    }

    /// Project only the Draw bodies selected by the existing original-policy
    /// resolver. A copied Inheritable/like-kind survivor is not an all-parent
    /// append; removals and replacements already determined the exact order.
    fn resolved_draw_module_bodies(
        resolved: &[crate::assets::ClientModuleDeclaration],
        inherited: &[crate::assets::DrawModuleDefinition],
        authored: &[crate::assets::DrawModuleDefinition],
    ) -> Vec<crate::assets::DrawModuleDefinition> {
        resolved
            .iter()
            .filter(|entry| entry.kind == crate::assets::ClientModuleKind::Draw)
            .filter_map(|entry| {
                // A replacement reusing a tag selects its authored body.
                authored
                    .iter()
                    .chain(inherited.iter())
                    .find(|body| {
                        let mut tokens = body.declaration.split_whitespace();
                        tokens.next() == Some(entry.class_name.as_str())
                            && tokens.next() == entry.module_tag.as_deref()
                    })
                    .cloned()
            })
            .collect()
    }

    fn overlay_ini_attributes(
        mut base: HashMap<String, String>,
        overlay: HashMap<String, String>,
    ) -> HashMap<String, String> {
        for (key, value) in overlay {
            if let Some(existing) = base
                .keys()
                .find(|existing| existing.eq_ignore_ascii_case(&key))
                .cloned()
            {
                base.remove(&existing);
            }
            base.insert(key, value);
        }
        base
    }
}
