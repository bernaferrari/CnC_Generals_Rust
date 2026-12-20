use super::*;
use std::collections::{HashMap, hash_map::Entry};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use log::{trace, warn};

use crate::common::ini::{INI, INIError, INILoadType, INIResult};

impl ScienceStore {
    /// Load science definitions from the provided INI paths.
    pub fn load_from_paths<P>(
        &mut self,
        base_paths: &[P],
        override_paths: &[P],
    ) -> Result<(), ScienceLoadError>
    where
        P: AsRef<Path>,
    {
        let mut definitions: HashMap<String, ScienceDefinition> = HashMap::new();
        let mut definition_order = Vec::new();

        for path in base_paths {
            ingest_science_file(
                path.as_ref(),
                false,
                &mut definitions,
                &mut definition_order,
            )?;
        }

        for path in override_paths {
            ingest_science_file(path.as_ref(), true, &mut definitions, &mut definition_order)?;
        }

        self.init();

        for science in definition_order {
            if let Some(definition) = definitions.remove(&science) {
                self.ingest_definition(definition);
            }
        }

        self.rebuild_root_sciences();
        Ok(())
    }

    /// Read the same Science file grammar from already selected archive bytes.
    /// This initializes only this store; it never publishes the application store.
    pub fn load_from_sources(
        &mut self,
        sources: &[(&str, &[u8], bool)],
    ) -> Result<(), ScienceLoadError> {
        let mut definitions = HashMap::new();
        let mut order = Vec::new();
        for &(path, bytes, is_override) in sources {
            ingest_science_reader(
                Path::new(path),
                std::io::Cursor::new(bytes),
                is_override,
                true,
                &mut definitions,
                &mut order,
            )?;
        }
        self.init();
        for id in order {
            if let Some(definition) = definitions.remove(&id) {
                self.ingest_definition(definition);
            }
        }
        self.rebuild_root_sciences();
        Ok(())
    }

    /// Ordered receiving Map/Solo overrides through the existing block parser.
    /// The outer source selection owns the complete mixed companion bytes.
    pub fn apply_override_text(&mut self, source: &str) -> INIResult<()> {
        let mut ini = INI::new();
        ini.with_inline_source_and_load_type(source, INILoadType::CreateOverrides, |ini| {
            loop {
                ini.read_line()?;
                if ini.is_eof() {
                    break;
                }
                let tokens = ini.get_line_tokens();
                let science = tokens
                    .first()
                    .is_some_and(|token| token.eq_ignore_ascii_case("Science"))
                    && tokens.get(1) != Some(&"=");
                if science {
                    self.parse_science_definition(ini)?;
                }
            }
            Ok(())
        })
    }

    /// Parse science definition from INI file
    pub fn parse_science_definition(&mut self, ini: &mut INI) -> INIResult<()> {
        let tokens = ini.get_line_tokens();
        let name = tokens
            .iter()
            .skip(1)
            .find(|token| **token != "=")
            .ok_or(INIError::InvalidData)?
            .to_string();

        let mut definition = ScienceDefinition {
            name,
            ..Default::default()
        };

        loop {
            ini.read_line()?;
            if ini.is_eof() {
                return Err(INIError::MissingEndToken);
            }

            let line_tokens = ini.get_line_tokens();
            if line_tokens.is_empty() {
                continue;
            }

            let key = line_tokens[0];
            if key.eq_ignore_ascii_case("End") {
                break;
            }

            let mut value_tokens: Vec<&str> = line_tokens.iter().skip(1).copied().collect();
            value_tokens.retain(|token| *token != "=");

            let value = value_tokens.join(" ");
            if value.is_empty() && !key.eq_ignore_ascii_case("PrerequisiteSciences") {
                return Err(INIError::InvalidData);
            }

            match key.to_ascii_lowercase().as_str() {
                "prerequisitesciences" => {
                    if value.split_whitespace()
                        .take_while(|name| !name.eq_ignore_ascii_case("None"))
                        .any(|name| self.get_science_from_internal_name(name) == SCIENCE_INVALID)
                    {
                        return Err(INIError::InvalidData);
                    }
                    definition.prereq_names = Some(parse_science_names(&value));
                }
                "sciencepurchasepointcost" => {
                    definition.cost =
                        Some(value.parse::<i32>().map_err(|_| INIError::InvalidData)?);
                }
                "isgrantable" => {
                    definition.grantable = Some(INI::parse_bool(&value)?);
                }
                "displayname" => {
                    definition.display_name = Some(INI::translate_label(&value)?);
                }
                "description" => {
                    definition.description = Some(INI::translate_label(&value)?);
                }
                _ => return Err(INIError::UnknownToken),
            }
        }

        let is_override = ini.get_load_type() == INILoadType::CreateOverrides;
        self.ingest_definition_mode(definition, is_override);
        self.rebuild_root_sciences();
        Ok(())
    }
}

/// INI block entry point for Science definitions.
pub fn parse_science_definition_block(ini: &mut INI) -> INIResult<()> {
    if get_science_store().is_none() {
        init_science_store();
    }

    let mut store = get_science_store_mut().ok_or(INIError::UnknownError)?;
    store.parse_science_definition(ini)
}

fn ingest_science_file(
    path: &Path,
    is_override: bool,
    definitions: &mut HashMap<String, ScienceDefinition>,
    definition_order: &mut Vec<String>,
) -> Result<(), ScienceLoadError> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            warn!(
                "ScienceStore: optional science INI '{:?}' not found; skipping",
                path
            );
            return Ok(());
        }
        Err(err) => {
            return Err(ScienceLoadError::Io {
                path: path.to_path_buf(),
                source: err,
            });
        }
    };

    ingest_science_reader(
        path,
        BufReader::new(file),
        is_override,
        false,
        definitions,
        definition_order,
    )
}

fn ingest_science_reader(
    path: &Path,
    mut reader: impl BufRead,
    is_override: bool,
    reject_duplicates: bool,
    definitions: &mut HashMap<String, ScienceDefinition>,
    definition_order: &mut Vec<String>,
) -> Result<(), ScienceLoadError> {
    trace!("ScienceStore: loading sciences from {:?}", path);
    let mut current: Option<ScienceDefinition> = None;
    let mut line = String::new();
    let mut line_no = 0usize;

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                line_no += 1;
                let trimmed = strip_comments(&line);
                if trimmed.is_empty() {
                    continue;
                }

                let mut parts = trimmed.split_whitespace();
                let Some(keyword) = parts.next() else {
                    continue;
                };

                if keyword.eq_ignore_ascii_case("Science") {
                    let name = parts.collect::<Vec<_>>().join(" ").trim().to_string();
                    if name.is_empty() {
                        return Err(ScienceLoadError::Parse {
                            path: path.to_path_buf(),
                            line: line_no,
                            message: "Science block missing name".to_string(),
                        });
                    }

                    if current.is_some() {
                        return Err(ScienceLoadError::Parse {
                            path: path.to_path_buf(),
                            line: line_no,
                            message: "Science block missing End".to_string(),
                        });
                    }
                    if reject_duplicates && definitions.contains_key(&name) {
                        return Err(ScienceLoadError::Parse {
                            path: path.to_path_buf(),
                            line: line_no,
                            message: format!("Duplicate science '{}'", name),
                        });
                    }

                    current = Some(ScienceDefinition {
                        name,
                        ..Default::default()
                    });
                    continue;
                }

                if keyword.eq_ignore_ascii_case("End") {
                    if let Some(def) = current.take() {
                        merge_science_definition(
                            path,
                            def,
                            definitions,
                            definition_order,
                            is_override,
                        );
                    } else {
                        return Err(ScienceLoadError::Parse {
                            path: path.to_path_buf(),
                            line: line_no,
                            message: "Unexpected End".to_string(),
                        });
                    }
                    continue;
                }

                let (key, value) = if let Some((key, value)) = trimmed.split_once('=') {
                    (key.trim(), value.trim())
                } else if let Some((key, value)) = trimmed.split_once(char::is_whitespace) {
                    (key.trim(), value.trim())
                } else {
                    return Err(ScienceLoadError::Parse {
                        path: path.to_path_buf(),
                        line: line_no,
                        message: format!("Malformed Science line '{}'", trimmed),
                    });
                };

                if let Some(def) = current.as_mut() {
                    match key.to_lowercase().as_str() {
                        "prerequisitesciences" => {
                            if let Some(name) = value.split_whitespace()
                                .take_while(|name| !name.eq_ignore_ascii_case("None"))
                                .find(|name| !definitions.contains_key(*name))
                            {
                                return Err(ScienceLoadError::Parse {
                                    path: path.to_path_buf(),
                                    line: line_no,
                                    message: format!("Unknown prerequisite science '{}'", name),
                                });
                            }
                            def.prereq_names = Some(parse_science_names(value));
                        }
                        "sciencepurchasepointcost" => match value.parse::<i32>() {
                            Ok(cost) => def.cost = Some(cost),
                            Err(_) => {
                                return Err(ScienceLoadError::Parse {
                                    path: path.to_path_buf(),
                                    line: line_no,
                                    message: format!(
                                        "Invalid SciencePurchasePointCost value '{}'",
                                        value
                                    ),
                                });
                            }
                        },
                        "isgrantable" => {
                            def.grantable = Some(INI::parse_bool(value).map_err(|error| ScienceLoadError::Parse {
                                path: path.to_path_buf(),
                                line: line_no,
                                message: format!("Invalid IsGrantable value '{}': {}", value, error),
                            })?);
                        }
                        "displayname" | "description" => {
                            let label = INI::translate_label(value).map_err(|error| ScienceLoadError::Parse {
                                path: path.to_path_buf(),
                                line: line_no,
                                message: format!("Invalid {} value '{}': {}", key, value, error),
                            })?;
                            if key.eq_ignore_ascii_case("displayname") {
                                def.display_name = Some(label);
                            } else {
                                def.description = Some(label);
                            }
                        }
                        _ => return Err(ScienceLoadError::Parse {
                            path: path.to_path_buf(),
                            line: line_no,
                            message: format!("Unknown Science field '{}'", key),
                        }),
                    }
                } else {
                    return Err(ScienceLoadError::Parse {
                        path: path.to_path_buf(),
                        line: line_no,
                        message: format!("Unexpected token '{}' outside Science", key),
                    });
                }
            }
            Err(err) => {
                return Err(ScienceLoadError::Io {
                    path: path.to_path_buf(),
                    source: err,
                });
            }
        }
    }

    if current.is_some() {
        return Err(ScienceLoadError::Parse {
            path: path.to_path_buf(),
            line: line_no,
            message: "Science block missing End".to_string(),
        });
    }

    Ok(())
}

fn merge_science_definition(
    path: &Path,
    mut definition: ScienceDefinition,
    definitions: &mut HashMap<String, ScienceDefinition>,
    definition_order: &mut Vec<String>,
    is_override: bool,
) {
    // Ensure base definitions provide defaults when fields are omitted.
    if !is_override {
        definition.display_name.get_or_insert_with(Default::default);
        definition.description.get_or_insert_with(Default::default);
        definition.cost.get_or_insert(0);
        definition.grantable.get_or_insert(true);
        definition.prereq_names.get_or_insert_with(Vec::new);
    }

    let science_name = definition.name.clone();
    match definitions.entry(science_name.clone()) {
        Entry::Occupied(mut entry) => {
            let existing = entry.get_mut();

            if let Some(display_name) = definition.display_name.take() {
                existing.display_name = Some(display_name);
            }

            if let Some(description) = definition.description.take() {
                existing.description = Some(description);
            }

            if let Some(prereqs) = definition.prereq_names.take() {
                existing.prereq_names = Some(prereqs);
            }

            if let Some(cost) = definition.cost.take() {
                existing.cost = Some(cost);
            }

            if let Some(grantable) = definition.grantable.take() {
                existing.grantable = Some(grantable);
            }
        }
        Entry::Vacant(entry) => {
            definition_order.push(science_name.clone());
            entry.insert(definition);
        }
    }

    trace!(
        "ScienceStore: merged science '{}' from {:?}",
        science_name, path
    );
}

/// C++ INI::parseScienceVector clears the entire vector on the `None` token.
fn parse_science_names(value: &str) -> Vec<String> {
    let tokens = value.split_whitespace().collect::<Vec<_>>();
    if tokens
        .iter()
        .any(|token| token.eq_ignore_ascii_case("None"))
    {
        Vec::new()
    } else {
        tokens.into_iter().map(str::to_owned).collect()
    }
}

fn strip_comments(line: &str) -> &str {
    let mut end = line.len();

    if let Some(idx) = line.find("//") {
        end = end.min(idx);
    }

    if let Some(idx) = line.find(';') {
        end = end.min(idx);
    }

    line[..end].trim()
}
