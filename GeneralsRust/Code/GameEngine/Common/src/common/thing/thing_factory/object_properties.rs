//! Parse object fields, repeated properties and nested INI module bodies.

use super::{INI, strip_ini_comment};
use std::collections::HashMap;

/// Read key=value lines from the INI stream until `End` is encountered.
///
/// This mirrors the C++ `initFromINI` approach where the INI cursor is already
/// positioned inside an `Object ... End` block.  Each line is split on `=` and
/// collected into a HashMap.  Sub-blocks (e.g. `Behavior ... End`,
/// `WeaponSet ... End`) are consumed but their contents are stored under a
/// compound key like `"WeaponSet0.Conditions"` so that dedicated parsers can
/// pick them up later.
pub(crate) fn consume_ini_properties(ini: &mut INI) -> HashMap<String, String> {
    let mut properties = HashMap::new();
    let mut block_key_prefix: Option<String> = None;
    let mut block_depth = 0u32;
    let mut weapon_set_counter = 0u32;
    let mut armor_set_counter = 0u32;
    let mut module_body_lines: Vec<String> = Vec::new();

    loop {
        ini.read_line().ok();
        if ini.is_end_of_file() {
            break;
        }

        let line = ini.get_buffer().to_string();
        if line.is_empty() {
            continue;
        }

        let first_token = line.split_whitespace().next().unwrap_or("");

        // Handle block nesting
        if first_token.eq_ignore_ascii_case("End") {
            if block_depth > 0 {
                if block_depth > 1 {
                    append_module_body_line(&mut module_body_lines, "End");
                }
                block_depth -= 1;
                if block_depth == 0 {
                    flush_module_body(
                        &mut properties,
                        block_key_prefix.as_deref(),
                        &mut module_body_lines,
                    );
                    block_key_prefix = None;
                }
                continue;
            }
            // Top-level End -- we're done
            break;
        }

        if block_depth == 0 {
            if let Some((key, value)) = split_ini_assignment(&line) {
                if object_field_starts_subblock(key) {
                    insert_object_property(&mut properties, key, value);
                    block_key_prefix = object_prefixed_subblock_key(
                        key,
                        &mut weapon_set_counter,
                        &mut armor_set_counter,
                        &properties,
                    );
                    block_depth = 1;
                    module_body_lines.clear();
                    continue;
                }

                insert_object_property(&mut properties, key, value);
                continue;
            }

            if first_token.eq_ignore_ascii_case("RemoveModule") {
                let rest = line[first_token.len()..].trim();
                insert_object_property(&mut properties, "RemoveModule", rest);
                continue;
            }

            if object_field_starts_subblock(first_token) {
                let rest = line[first_token.len()..].trim();
                insert_object_property(&mut properties, first_token, rest);
                block_key_prefix = object_prefixed_subblock_key(
                    first_token,
                    &mut weapon_set_counter,
                    &mut armor_set_counter,
                    &properties,
                );
                block_depth = 1;
                module_body_lines.clear();
                // This is the opening declaration, not one of its fields.
                // Match the assignment and raw-text opening branches above.
                continue;
            }
        }

        // Inside a sub-block
        if block_depth > 0 {
            store_subblock_line(
                &mut properties,
                block_key_prefix.as_deref(),
                &mut module_body_lines,
                &line,
                first_token,
            );
            if let Some((key, _value)) = split_ini_assignment(&line) {
                if object_field_starts_subblock(key)
                    || object_module_assignment_starts_subblock(key)
                {
                    block_depth += 1;
                }
            } else if object_field_starts_subblock(first_token)
                || object_module_field_starts_subblock(first_token)
            {
                block_depth += 1;
            }
            continue;
        }

        debug_assert!(block_depth == 0);
    }

    properties
}

fn split_ini_assignment(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once('=')?;
    Some((key.trim(), value.trim()))
}

fn object_field_starts_subblock(field: &str) -> bool {
    matches!(
        field.to_ascii_lowercase().as_str(),
        "armorset"
            | "weaponset"
            | "prerequisites"
            | "behavior"
            | "body"
            | "draw"
            | "clientupdate"
            | "addmodule"
            | "replacemodule"
            | "inheritablemodule"
            | "overrideablebylikekind"
            | "unitspecificsounds"
            | "unitspecificfx"
    )
}

/// End-terminated blocks that may occur inside an object module.  Retail INI
/// also permits ordinary module fields without `=` (for example
/// `AnimationSpeedFactorRange 0.9 1.1`), so absence of an assignment is not by
/// itself evidence that a line opens a nested block.
fn object_module_field_starts_subblock(field: &str) -> bool {
    matches!(
        field.to_ascii_lowercase().as_str(),
        "defaultconditionstate"
            | "conditionstate"
            | "transitionstate"
            | "turret"
            | "altturret"
            | "attackareadecal"
            | "targetingreticledecal"
            | "griddecaltemplate"
            | "deliverydecal"
    )
}

fn object_module_assignment_starts_subblock(field: &str) -> bool {
    matches!(
        field.to_ascii_lowercase().as_str(),
        "conditionstate" | "transitionstate"
    )
}

fn canonical_object_field(field: &str) -> String {
    match field.to_ascii_lowercase().as_str() {
        "behavior" => "Behavior".to_string(),
        "body" => "Body".to_string(),
        "draw" => "Draw".to_string(),
        "clientupdate" => "ClientUpdate".to_string(),
        "addmodule" => "AddModule".to_string(),
        "replacemodule" => "ReplaceModule".to_string(),
        "inheritablemodule" => "InheritableModule".to_string(),
        "overrideablebylikekind" => "OverrideableByLikeKind".to_string(),
        "removemodule" => "RemoveModule".to_string(),
        "locomotor" => "Locomotor".to_string(),
        "weaponset" => "WeaponSet".to_string(),
        "armorset" => "ArmorSet".to_string(),
        "unitspecificsounds" => "UnitSpecificSounds".to_string(),
        "unitspecificfx" => "UnitSpecificFX".to_string(),
        "prerequisites" => "Prerequisites".to_string(),
        _ => field.to_string(),
    }
}

fn is_module_override_field(field: &str) -> bool {
    matches!(
        field.to_ascii_lowercase().as_str(),
        "addmodule" | "replacemodule" | "inheritablemodule" | "overrideablebylikekind"
    )
}

fn insert_object_property(properties: &mut HashMap<String, String>, key: &str, value: &str) {
    let canonical = canonical_object_field(key);
    // INI.cpp:1465-1505 dispatches every Object field immediately. Keep
    // repeated scalars as well as module headers and record one authored lane.
    let declaration_order = properties.len();
    insert_repeated_property(properties, canonical.clone(), value.to_string());
    let header = current_repeatable_key(properties, &canonical);
    properties.insert(
        format!("{header}.__declaration_order"),
        declaration_order.to_string(),
    );
}

fn object_prefixed_subblock_key(
    block_name: &str,
    weapon_set_counter: &mut u32,
    armor_set_counter: &mut u32,
    properties: &HashMap<String, String>,
) -> Option<String> {
    if block_name.eq_ignore_ascii_case("WeaponSet") {
        let key = format!("WeaponSet{}", *weapon_set_counter);
        *weapon_set_counter += 1;
        Some(key)
    } else if block_name.eq_ignore_ascii_case("ArmorSet") {
        let key = format!("ArmorSet{}", *armor_set_counter);
        *armor_set_counter += 1;
        Some(key)
    } else {
        Some(current_repeatable_key(
            properties,
            &canonical_object_field(block_name),
        ))
    }
}

fn current_repeatable_key(properties: &HashMap<String, String>, field: &str) -> String {
    let mut last = field.to_string();
    for index in 1.. {
        let repeated = format!("{}#{}", field, index);
        if properties.contains_key(&repeated) {
            last = repeated;
        } else {
            break;
        }
    }
    last
}

fn is_object_module_prefix(prefix: &str) -> bool {
    let last = prefix
        .split('#')
        .next()
        .unwrap_or(prefix)
        .rsplit('.')
        .next()
        .unwrap_or(prefix);
    matches!(
        last.to_ascii_lowercase().as_str(),
        "behavior" | "body" | "draw" | "clientupdate"
    ) || is_module_override_field(prefix.split(['#', '.']).next().unwrap_or(prefix))
}

fn append_module_body_line(body_lines: &mut Vec<String>, line: &str) {
    let trimmed = line.trim();
    if !trimmed.is_empty() {
        body_lines.push(trimmed.to_string());
    }
}

fn flush_module_body(
    properties: &mut HashMap<String, String>,
    prefix: Option<&str>,
    body_lines: &mut Vec<String>,
) {
    if let Some(prefix) = prefix {
        if is_object_module_prefix(prefix) && !body_lines.is_empty() {
            properties.insert(format!("{}.__body", prefix), body_lines.join("\n"));
        }
    }
    body_lines.clear();
}

fn store_subblock_line(
    properties: &mut HashMap<String, String>,
    prefix: Option<&str>,
    body_lines: &mut Vec<String>,
    line: &str,
    first_token: &str,
) {
    let Some(prefix) = prefix else {
        return;
    };
    if is_object_module_prefix(prefix) {
        append_module_body_line(body_lines, line);
    }
    if let Some((key, value)) = split_ini_assignment(line) {
        insert_repeated_property(properties, format!("{}.{}", prefix, key), value.to_string());
    } else if !first_token.is_empty() {
        insert_repeated_property(
            properties,
            format!("{}.<raw>", prefix),
            line.trim().to_string(),
        );
    }
}

fn insert_repeated_property(properties: &mut HashMap<String, String>, key: String, value: String) {
    if !properties.contains_key(&key) {
        properties.insert(key, value);
        return;
    }

    for index in 1.. {
        let repeated_key = format!("{}#{}", key, index);
        if !properties.contains_key(&repeated_key) {
            properties.insert(repeated_key, value);
            return;
        }
    }
}

pub(super) fn capture_object_block_properties(
    lines: &[&str],
    start: usize,
) -> (HashMap<String, String>, usize, bool) {
    let mut properties = HashMap::new();
    let mut block_key_prefix: Option<String> = None;
    let mut depth: u32 = 0;
    let mut index = start;
    let mut weapon_set_counter = 0u32;
    let mut armor_set_counter = 0u32;
    let mut module_body_lines: Vec<String> = Vec::new();

    while index < lines.len() {
        let line = strip_ini_comment(lines[index]).trim();
        if line.is_empty() {
            index += 1;
            continue;
        }

        let first_token = line.split_whitespace().next().unwrap_or("");
        if first_token.eq_ignore_ascii_case("End") {
            if depth > 0 {
                if depth > 1 {
                    append_module_body_line(&mut module_body_lines, "End");
                }
                depth -= 1;
                if depth == 0 {
                    flush_module_body(
                        &mut properties,
                        block_key_prefix.as_deref(),
                        &mut module_body_lines,
                    );
                    block_key_prefix = None;
                }
                index += 1;
                continue;
            }
            return (properties, index + 1, true);
        }

        if depth == 0 {
            if let Some((key, value)) = split_ini_assignment(line) {
                insert_object_property(&mut properties, key, value);
                if object_field_starts_subblock(key) {
                    block_key_prefix = object_prefixed_subblock_key(
                        key,
                        &mut weapon_set_counter,
                        &mut armor_set_counter,
                        &properties,
                    );
                    depth += 1;
                    module_body_lines.clear();
                }
                index += 1;
                continue;
            }

            if first_token.eq_ignore_ascii_case("RemoveModule") {
                let rest = line[first_token.len()..].trim();
                insert_object_property(&mut properties, "RemoveModule", rest);
                index += 1;
                continue;
            }

            if object_field_starts_subblock(first_token) {
                let rest = line[first_token.len()..].trim();
                insert_object_property(&mut properties, first_token, rest);
                block_key_prefix = object_prefixed_subblock_key(
                    first_token,
                    &mut weapon_set_counter,
                    &mut armor_set_counter,
                    &properties,
                );
                depth += 1;
                module_body_lines.clear();
            }
            index += 1;
            continue;
        }

        // W3D draw modules contain nested, End-terminated condition and
        // transition blocks whose declaration itself uses `=`.  Missing
        // this extra depth closes the Draw block at the first condition's
        // End and leaks Model/Animation/etc. into the Object field table.
        store_subblock_line(
            &mut properties,
            block_key_prefix.as_deref(),
            &mut module_body_lines,
            line,
            first_token,
        );
        if let Some((key, _value)) = split_ini_assignment(line) {
            if object_field_starts_subblock(key) || object_module_assignment_starts_subblock(key) {
                depth += 1;
            }
        } else if object_field_starts_subblock(first_token)
            || object_module_field_starts_subblock(first_token)
        {
            depth += 1;
        }
        index += 1;
    }

    (properties, index, false)
}

pub(super) fn skip_ini_block(lines: &[&str], mut index: usize) -> usize {
    let mut nested_depth = 0usize;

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
        let Some(first) = tokens.first().copied() else {
            index += 1;
            continue;
        };

        if first.eq_ignore_ascii_case("End") {
            if nested_depth == 0 {
                return index + 1;
            }
            nested_depth = nested_depth.saturating_sub(1);
            index += 1;
            continue;
        }

        if nested_depth == 0 {
            if let Some((key, _value)) = split_ini_assignment(line) {
                if object_field_starts_subblock(key) {
                    nested_depth += 1;
                }
            } else if object_field_starts_subblock(first) {
                nested_depth += 1;
            }
        } else if let Some((key, _value)) = split_ini_assignment(line) {
            if object_field_starts_subblock(key) || object_module_assignment_starts_subblock(key) {
                nested_depth += 1;
            }
        } else if object_field_starts_subblock(first) || object_module_field_starts_subblock(first)
        {
            nested_depth += 1;
        }

        index += 1;
    }

    index
}
