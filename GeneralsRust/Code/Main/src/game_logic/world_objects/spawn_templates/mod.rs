//! Host objects `impl GameLogic` — `spawn_templates`.
//! templates, vision, spawn_faction_base. Child of `world_objects` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

/// Return every exact source locomotor from one named Object INI set.  The
/// source parser preserves outer declaration order, so duplicate SET_NORMAL
/// rows deliberately remain ambiguous rather than silently becoming the row
/// a lossy attribute map happened to retain.
fn unambiguous_locomotors_for_set(
    definition: &crate::assets::ObjectDefinition,
    set_name: &str,
) -> Option<Vec<String>> {
    let mut matching = definition
        .locomotor_sets
        .iter()
        .filter(|row| row.set_name.eq_ignore_ascii_case(set_name));
    let row = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    (!row.locomotor_names.is_empty()).then(|| row.locomotor_names.clone())
}

#[cfg(test)]
fn locomotor_member_names_from_raw(raw: &str) -> Vec<String> {
    let mut parts = raw.split_whitespace();
    let Some(first) = parts.next() else {
        return Vec::new();
    };
    let skip_set = first.eq_ignore_ascii_case("SET_NORMAL")
        || first.eq_ignore_ascii_case("SET_NORMAL_UPGRADED")
        || first.eq_ignore_ascii_case("SET_PANIC")
        || first.eq_ignore_ascii_case("SET_TAXIING")
        || first.eq_ignore_ascii_case("SET_FREEFALL")
        || first.eq_ignore_ascii_case("SET_WANDER")
        || first.eq_ignore_ascii_case("SET_SUPERSONIC")
        || first.eq_ignore_ascii_case("SET_SLUGGISH");
    let mut names = Vec::new();
    if !skip_set && !first.is_empty() && !first.eq_ignore_ascii_case("none") {
        names.push(first.to_string());
    }
    for part in parts {
        if !part.is_empty() && !part.eq_ignore_ascii_case("none") {
            names.push(part.to_string());
        }
    }
    names
}

fn parse_auto_acquire_idle_bits_from_ini(text: &str) -> u32 {
    use game_engine::common::thing::ai_update_data::{
        AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS, AUTO_ACQUIRE_IDLE_NO,
        AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING, AUTO_ACQUIRE_IDLE_STEALTHED,
    };
    let mut bits = 0u32;
    for tok in text.split(|c: char| c.is_whitespace() || matches!(c, '+' | '|' | ',')) {
        let t = tok.trim();
        if t.is_empty() || t == "=" {
            continue;
        }
        match t.to_ascii_uppercase().as_str() {
            "YES" => bits |= AUTO_ACQUIRE_IDLE,
            "STEALTHED" => bits |= AUTO_ACQUIRE_IDLE_STEALTHED,
            "NO" => bits |= AUTO_ACQUIRE_IDLE_NO,
            "NOTWHILEATTACKING" => bits |= AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING,
            "ATTACK_BUILDINGS" => bits |= AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS,
            _ => {}
        }
    }
    bits
}

fn leftover_object_definition_for_live(
    name: &str,
    reskin_from: &str,
    properties: &std::collections::HashMap<String, String>,
) -> crate::assets::ObjectDefinition {
    // An exact catalog hit is the already-overlaid override; never replay it.
    if let Some(definition) = get_asset_manager().and_then(|manager_arc| {
        manager_arc
            .lock()
            .ok()
            .and_then(|manager| manager.resolve_object_definition(name, None).cloned())
    }) {
        return definition;
    }
    let mut definition = if let Some(manager_arc) = get_asset_manager() {
        manager_arc.lock().ok().and_then(|manager| {
            None.or_else(|| {
                    (!reskin_from.is_empty())
                        .then(|| {
                            manager
                                .resolve_object_definition(reskin_from, None)
                                .cloned()
                        })
                        .flatten()
                        .map(|mut parent| {
                            parent.name = name.to_string();
                            parent.parent_name = Some(reskin_from.to_string());
                            parent
                        })
                })
        })
    } else {
        None
    }
    .unwrap_or_else(|| crate::assets::ObjectDefinition::new(name.to_string()));
    definition.apply_create_override_properties(properties);
    definition
}

fn overlay_leftover_object_create_overrides_to_live(
    name: &str,
    reskin_from: &str,
    properties: &std::collections::HashMap<String, String>,
) {
    if let Some(manager_arc) = get_asset_manager() {
        if let Ok(mut manager) = manager_arc.try_lock() {
            manager.overlay_object_create_overrides(name, reskin_from, properties);
        }
    }
}

fn leftover_thing_template_for_prereq(
    name: &str,
) -> Option<std::sync::Arc<game_engine::common::thing::thing_template::ThingTemplate>> {
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    factory.find_effective_template(name)
}

/// Leftover `parseHeightToSpeed` / `height_to_speed`: `sqrt(|2*g*h|)`.
fn apply_production_prerequisites_from_definition(
    template: &mut crate::game_logic::ThingTemplate,
    definition: &crate::assets::ObjectDefinition,
    receiving: Option<
        &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
    >,
) -> Result<(), String> {
    if let Some(content) = receiving {
        let plan = content.admitted_template(&definition.name).ok_or_else(|| {
            format!(
                "Missing receiving production definition '{}'",
                definition.name
            )
        })?;
        return template.bind_receiving_template_facts(&plan, content);
    }
    if let Some(leftover) = leftover_thing_template_for_prereq(&template.name)
        .or_else(|| leftover_thing_template_for_prereq(&definition.name))
    {
        template.reskinned_from = leftover
            .get_reskinned_from()
            .map(|base| base.get_name().to_string());
        template.build_variations = leftover
            .get_build_variations()
            .iter()
            .map(ToString::to_string)
            .collect();
        template.set_production_prerequisites(leftover.get_prereqs().to_vec());
        return Ok(());
    }
    if definition.prerequisite_lines.is_empty() {
        return Ok(());
    }
    let lines: Vec<String> = definition
        .prerequisite_lines
        .iter()
        .map(|(key, value)| format!("{key} = {value}"))
        .collect();
    template.parse_prerequisites_from_ini_lines(&lines);
    Ok(())
}

#[cfg(test)]
fn apply_locomotor_set_names_from_definition(
    template: &mut crate::game_logic::ThingTemplate,
    unambiguous_normal: Option<&[String]>,
    raw_locomotor: Option<&str>,
) {
    if let Some(names) = unambiguous_normal {
        if !names.is_empty() {
            template.set_locomotor_set_names(names);
            return;
        }
    }
    if let Some(raw) = raw_locomotor {
        let names = locomotor_member_names_from_raw(raw);
        if !names.is_empty() {
            template.set_locomotor_set_names(&names);
            return;
        }
    }
    let fallback =
        crate::game_logic::locomotor_bootstrap::locomotor_set_names_for_unit(&template.name);
    if fallback.len() >= 2 {
        template.set_locomotor_set_names(&fallback);
    }
}

#[inline]
fn definition_has_rider_change_contain(definition: &crate::assets::ObjectDefinition) -> bool {
    definition
        .behavior_modules
        .iter()
        .any(|module| module.class_name.eq_ignore_ascii_case("RiderChangeContain"))
}

fn host_unlook_persist_frames() -> u32 {
    crate::game_logic::host_gamedata_lobby_residual::UNLOOK_PERSIST_DURATION_FRAMES_RESIDUAL.max(0)
        as u32
}

fn container_blocks_passenger_look(container: &Object) -> bool {
    let kind = container.thing().template.contain_module.kind;
    kind != crate::game_logic::ContainModuleKind::None && !container.is_garrison_contain()
}

fn restamp_host_partition_look(
    layer: &mut generals_sim::shroud::SightingLayer,
    shroud: &mut generals_sim::shroud::ShroudManager,
    id: ObjectId,
    center: glam::Vec3,
    range: f32,
    mask: u32,
    persist: u32,
    frame: u32,
) {
    layer.visit(id, generals_sim::shroud::Sighting { center, range, mask }, |previous| {
        if let Some(old) = previous {
            if old.mask == mask && old.range == range && shroud.same_sight_origin(&old.center, &center) {
                return;
            }
            shroud.queue_object_unlook(&old.center, old.range, old.mask, persist, frame);
        }
        shroud.object_look(&center, range, mask);
    });
}

mod ai_interface;
mod definition;
mod metadata;
mod seeding;
mod setup;
mod upgrade_module_metadata;
mod vision;
pub(crate) use vision::HostVisionPassCache;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod client_module_admission_tests;

#[cfg(test)]
mod model_less_template_tests;

#[cfg(test)]
mod receiving_content_owner_tests;

#[cfg(test)]
mod receiving_prerequisite_owner_tests;

#[cfg(test)]
mod receiving_threat_owner_tests;

#[cfg(test)]
mod receiving_action_catalog_owner_tests;

#[cfg(test)]
mod leftover_override_replay_tests;
