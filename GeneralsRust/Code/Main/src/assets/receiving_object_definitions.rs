//! Immutable receiving host projections paired with the typed content owner.
//! This uses the existing Object field and inheritance kernels, without a manager
//! instance, global pending override stream, or typed ModuleData construction.
use super::{IniParser, ObjectDefinition, WW3DAssetManager};
use game_engine::common::thing::thing_template::ObjectIniFields;
use super::ini_parser::CompiledParticleDraw;
use game_engine::common::fast_hash::FxHashMap;
use std::sync::Arc;

#[derive(Clone)]
struct EffectiveObjectDefinition {
    definition: Arc<ObjectDefinition>,
    particle_draws: Option<Arc<[CompiledParticleDraw]>>,
}

impl EffectiveObjectDefinition {
    fn new(definition: ObjectDefinition) -> Self {
        let draws = definition.compile_particle_draws();
        Self {
            definition: Arc::new(definition),
            particle_draws: (!draws.is_empty()).then(|| draws.into()),
        }
    }
}

#[derive(Clone)]
struct BootObjectDeclaration {
    source_index: usize,
    start: usize,
    end: usize,
    is_object: bool,
    name: String,
    parent: Option<String>,
}

struct BootSourceScan<'a> {
    lines: Vec<&'a str>,
    declarations: Vec<BootObjectDeclaration>,
    scan_error: Option<String>,
}

/// Scan one source with the same extent grammar as the serial projection
/// loader. Declaration parsing is deliberately not performed here: the scan
/// only establishes the exact ordered work items and the first structural
/// error position.
fn scan_boot_source(source_index: usize, text: &str) -> BootSourceScan<'_> {
    let lines = text.lines().collect::<Vec<_>>();
    let mut declarations = Vec::new();
    let mut scan_error = None;
    let mut index = 0;
    while index < lines.len() {
        let header = lines[index].split(';').next().unwrap_or("").trim();
        let tokens = header.split_whitespace().collect::<Vec<_>>();
        let Some(kind) = tokens.first() else {
            index += 1;
            continue;
        };
        if !["Object", "ObjectReskin", "ChildObject"]
            .iter()
            .any(|word| kind.eq_ignore_ascii_case(word))
            || tokens.get(1) == Some(&"=")
        {
            index += 1;
            continue;
        }
        let Some(name) = tokens.get(1) else {
            scan_error = Some("Missing receiving Object name".to_owned());
            break;
        };
        let parent = tokens.get(2).map(|parent| (*parent).to_owned());
        let (_, next) = ObjectIniFields::capture_body(&lines, index + 1);
        if next <= index || next > lines.len() {
            scan_error = Some("Invalid receiving Object extent".to_owned());
            break;
        }
        declarations.push(BootObjectDeclaration {
            source_index,
            start: index,
            end: next,
            is_object: kind.eq_ignore_ascii_case("Object"),
            name: (*name).to_owned(),
            parent,
        });
        index = next;
    }
    BootSourceScan {
        lines,
        declarations,
        scan_error,
    }
}

fn scan_boot_sources(sources: &[(String, String)]) -> Vec<BootSourceScan<'_>> {
    if sources.is_empty() {
        return Vec::new();
    }
    let worker_count = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(4)
        .min(sources.len());
    let chunk_size = sources.len().div_ceil(worker_count);
    let mut chunk_results = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for (chunk_index, chunk) in sources.chunks(chunk_size).enumerate() {
            handles.push(scope.spawn(move || {
                let scans = chunk
                    .iter()
                    .enumerate()
                    .map(|(offset, (_, text))| {
                        scan_boot_source(chunk_index * chunk_size + offset, text.as_str())
                    })
                    .collect::<Vec<_>>();
                (chunk_index, scans)
            }));
        }
        let mut results = Vec::with_capacity(handles.len());
        for handle in handles {
            let result = handle
                .join()
                .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
            results.push(result);
        }
        results
    });
    chunk_results.sort_by_key(|(chunk_index, _)| *chunk_index);
    let mut scans = Vec::with_capacity(sources.len());
    for (_, chunk) in chunk_results {
        scans.extend(chunk);
    }
    scans
}

fn parse_boot_declarations(
    sources: &[(String, String)],
    scans: &[BootSourceScan<'_>],
    declarations: &[BootObjectDeclaration],
) -> Vec<Result<ObjectDefinition, String>> {
    if declarations.is_empty() {
        return Vec::new();
    }
    let worker_count = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(4)
        .min(declarations.len());
    let chunk_size = declarations.len().div_ceil(worker_count);
    let mut chunk_results = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for (chunk_index, chunk) in declarations.chunks(chunk_size).enumerate() {
            handles.push(scope.spawn(move || {
                let parsed = chunk
                    .iter()
                    .map(|declaration| {
                        let scan = &scans[declaration.source_index];
                        let lines = &scan.lines[declaration.start..declaration.end];
                        ReceivingObjectDefinitions::parse_current_declaration(
                            lines,
                            &declaration.name,
                            sources[declaration.source_index].0.as_str(),
                            false,
                        )
                    })
                    .collect::<Vec<_>>();
                (chunk_index, parsed)
            }));
        }
        let mut results = Vec::with_capacity(handles.len());
        for handle in handles {
            let result = handle
                .join()
                .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
            results.push(result);
        }
        results
    });
    chunk_results.sort_by_key(|(chunk_index, _)| *chunk_index);
    let mut parsed = Vec::with_capacity(declarations.len());
    for (_, mut chunk) in chunk_results {
        parsed.append(&mut chunk);
    }
    parsed
}

#[derive(Clone)]
pub(crate) struct ReceivingObjectDefinitions {
    base: FxHashMap<String, EffectiveObjectDefinition>,
    current: FxHashMap<String, EffectiveObjectDefinition>,
    base_order: Vec<String>,
    current_order: Vec<String>,
}
impl ReceivingObjectDefinitions {
    pub(crate) fn new(snapshot: impl IntoIterator<Item = (String, ObjectDefinition)>) -> Self {
        let mut base = FxHashMap::default();
        let mut base_order = Vec::new();
        for (name, row) in snapshot {
            let key = name.to_owned();
            if !base.contains_key(&key) {
                base_order.push(key.clone());
            }
            base.insert(key, EffectiveObjectDefinition::new(row));
        }
        Self {
            current: base.clone(),
            current_order: base_order.clone(),
            base,
            base_order,
        }
    }
    pub(crate) fn get(&self, name: &str) -> Option<&Arc<ObjectDefinition>> {
        self.current.get(name).map(|row| &row.definition)
    }

    pub(crate) fn particle_sys_bones(
        &self,
        name: &str,
        condition_bits: u128,
        has_installed_particle_owner: impl FnMut(&str) -> bool,
    ) -> Vec<(String, String)> {
        let Some(row) = self.current.get(name) else {
            return Vec::new();
        };
        let Some(draws) = &row.particle_draws else {
            return Vec::new();
        };
        row.definition.particle_sys_bones_for_compiled_draws(
            draws, condition_bits, has_installed_particle_owner,
        )
    }
    pub(crate) fn rows(&self) -> impl Iterator<Item = &Arc<ObjectDefinition>> {
        self.current_order
            .iter()
            .filter_map(|key| self.get(key))
    }
    pub(crate) fn reset_map_overrides(&mut self) {
        self.current = self.base.clone();
        self.current_order = self.base_order.clone();
    }

    /// Ordered boot declarations share the actual incoming sources with the
    /// strict typed producer; no global resolved snapshot is recaptured.
    ///
    /// The declarations themselves are independent parse units: inheritance is
    /// applied only after parsing, from the ordered admission state. Scan and
    /// parse therefore run in ordered parallel chunks, while admission and all
    /// error decisions remain a serial replay of the original source order.
    pub(crate) fn from_boot_sources(sources: &[(String, String)]) -> Result<Self, String> {
        let scans = scan_boot_sources(sources);
        let mut declarations = Vec::new();
        let mut scan_error = None;
        for scan in &scans {
            declarations.extend(scan.declarations.iter().cloned());
            if let Some(error) = &scan.scan_error {
                scan_error = Some(error.clone());
                break;
            }
        }

        let parsed = parse_boot_declarations(sources, &scans, &declarations);
        debug_assert_eq!(parsed.len(), declarations.len());
        let mut owner = Self::new(std::iter::empty());
        for (declaration, child) in declarations.iter().zip(parsed) {
            owner.admit_boot_declaration(declaration, child?)?;
        }
        if let Some(error) = scan_error {
            return Err(error);
        }
        owner.base = owner.current.clone();
        owner.base_order = owner.current_order.clone();
        Ok(owner)
    }

    fn admit_boot_declaration(
        &mut self,
        declaration: &BootObjectDeclaration,
        child: ObjectDefinition,
    ) -> Result<(), String> {
        let key = declaration.name.clone();
        let definition = if declaration.is_object {
            if let Some(previous) = self.get(&declaration.name) {
                WW3DAssetManager::merge_definition_inheritance((**previous).clone(), child)
            } else if let Some(default) = self.get("DefaultThingTemplate") {
                WW3DAssetManager::merge_default_thing_template((**default).clone(), child)
            } else {
                child
            }
        } else {
            let parent = declaration
                .parent
                .as_deref()
                .ok_or("Receiving inherited Object has no parent")?;
            let parent = self
                .get(parent)
                .ok_or_else(|| format!("Missing receiving parent '{parent}'"))?;
            WW3DAssetManager::merge_definition_inheritance((**parent).clone(), child)
        };
        if !self.current.contains_key(&key) {
            self.current_order.push(key.clone());
        }
        self.current.insert(key, EffectiveObjectDefinition::new(definition));
        Ok(())
    }

    /// The caller validates these same sources through the strict typed producer
    /// first. This second projection creates no typed data or runtime keys.
    pub(crate) fn map_override_draft(&self, sources: &[String]) -> Result<Self, String> {
        let mut draft = self.clone();
        draft.reset_map_overrides();
        for (index, source) in sources.iter().enumerate() {
            draft.apply_source(&format!("<receiving companion {index}>"), source, true)?;
        }
        Ok(draft)
    }
    fn apply_source(
        &mut self,
        path: &str,
        source: &str,
        create_overrides: bool,
    ) -> Result<(), String> {
        let lines = source.lines().collect::<Vec<_>>();
        let mut index = 0;
        while index < lines.len() {
            let header = lines[index].split(';').next().unwrap_or("").trim();
            let tokens = header.split_whitespace().collect::<Vec<_>>();
            let Some(kind) = tokens.first() else {
                index += 1;
                continue;
            };
            if !["Object", "ObjectReskin", "ChildObject"]
                .iter()
                .any(|word| kind.eq_ignore_ascii_case(word))
                || tokens.get(1) == Some(&"=")
            {
                index += 1;
                continue;
            }
            let name = tokens.get(1).ok_or("Missing receiving Object name")?;
            let parent = tokens.get(2).copied();
            let (properties, next) = ObjectIniFields::capture_body(&lines, index + 1);
            if next <= index || next > lines.len() {
                return Err("Invalid receiving Object extent".into());
            }
            let key = (*name).to_owned();
            let definition = if kind.eq_ignore_ascii_case("Object") {
                if let Some(previous) = self.get(name) {
                    if create_overrides {
                        let mut next = (**previous).clone();
                        next.apply_create_override_properties(&properties);
                        next
                    } else {
                        let child = Self::parse_current_declaration(
                            &lines[index..next],
                            name,
                            path,
                            false,
                        )?;
                        WW3DAssetManager::merge_definition_inheritance((**previous).clone(), child)
                    }
                } else {
                    let child = Self::parse_current_declaration(
                        &lines[index..next],
                        name,
                        path,
                        create_overrides,
                    )?;
                    if let Some(default) = self.get("DefaultThingTemplate") {
                        WW3DAssetManager::merge_default_thing_template((**default).clone(), child)
                    } else {
                        child
                    }
                }
            } else {
                let parent = parent.ok_or("Receiving inherited Object has no parent")?;
                let parent = self
                    .get(parent)
                    .ok_or_else(|| format!("Missing receiving parent '{parent}'"))?;
                let child = Self::parse_current_declaration(
                    &lines[index..next],
                    name,
                    path,
                    create_overrides,
                )?;
                WW3DAssetManager::merge_definition_inheritance((**parent).clone(), child)
            };
            if !self.current.contains_key(&key) {
                self.current_order.push(key.clone());
            }
            self.current.insert(key, EffectiveObjectDefinition::new(definition));
            index = next;
        }
        Ok(())
    }
    fn parse_current_declaration(
        lines: &[&str],
        name: &str,
        path: &str,
        create_overrides: bool,
    ) -> Result<ObjectDefinition, String> {
        let mut parser = IniParser::new();
        parser
            .parse_ini_content_with_overrides(&lines.join("\n"), path, create_overrides)
            .map_err(|error| error.to_string())?;
        parser
            .get_definition(name)
            .cloned()
            .ok_or_else(|| format!("Missing parsed receiving Object '{name}'"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn base() -> ReceivingObjectDefinitions {
        let mut parser = IniParser::new();
        parser
            .parse_ini_content("Object Parent\nScale = 2\nEnd", "owned-base.ini")
            .unwrap();
        ReceivingObjectDefinitions::new(
            parser
                .get_all_definitions()
                .iter()
                .map(|(name, row)| (name.clone(), row.clone())),
        )
    }
    #[test]
    fn parallel_boot_projection_preserves_cross_file_order_inheritance_and_peer() {
        let owner = ReceivingObjectDefinitions::from_boot_sources(&[
            (
                "z-first.ini".into(),
                "Object DefaultThingTemplate\nScale = 1.5\nEnd\nObject Parent\nScale = 2\nEnd".into(),
            ),
            (
                "a-second.ini".into(),
                "Object Parent\nScale = 3\nEnd\nChildObject Child Parent\nEnd\nObject Peer\nEnd".into(),
            ),
        ])
        .unwrap();
        assert_eq!(owner.get("Parent").unwrap().scale, 3.0);
        assert_eq!(owner.get("Child").unwrap().scale, 3.0);
        assert_eq!(owner.get("Peer").unwrap().scale, 1.5);
        assert_eq!(
            owner.current_order,
            vec![
                "DefaultThingTemplate".to_owned(),
                "Parent".to_owned(),
                "Child".to_owned(),
                "Peer".to_owned(),
            ]
        );
    }
    #[test]
    fn parallel_boot_projection_preserves_missing_parent_and_scan_errors() {
        let missing_parent = match ReceivingObjectDefinitions::from_boot_sources(&[(
            "objects.ini".into(),
            "ChildObject Child Missing\nEnd".into(),
        )]) {
            Err(error) => error,
            Ok(_) => panic!("missing receiving parent must be rejected"),
        };
        assert_eq!(missing_parent, "Missing receiving parent 'Missing'");
        let missing_name = match ReceivingObjectDefinitions::from_boot_sources(&[(
            "objects.ini".into(),
            "Object\nEnd".into(),
        )]) {
            Err(error) => error,
            Ok(_) => panic!("missing receiving Object name must be rejected"),
        };
        assert_eq!(missing_name, "Missing receiving Object name");
    }
    #[test]
    fn receiving_map_projection_preserves_duplicate_source_order_inheritance_and_peer() {
        let owner = base();
        let prior = Arc::clone(owner.get("Parent").unwrap());
        let map = "Object Parent\nScale = 3\nEnd\nObject Parent\nScale = 4\nEnd\nChildObject MapOnly Parent\nEnd".to_owned();
        let mut next = owner.map_override_draft(&[map]).unwrap();
        assert_eq!(next.get("Parent").unwrap().scale, 4.0);
        assert_eq!(next.get("MapOnly").unwrap().scale, 4.0);
        assert_eq!(owner.get("Parent").unwrap().scale, 2.0);
        assert!(Arc::ptr_eq(owner.get("Parent").unwrap(), &prior));
        next.reset_map_overrides();
        assert!(Arc::ptr_eq(next.get("Parent").unwrap(), &prior));
        assert!(next.get("MapOnly").is_none());
    }
    #[test]
    fn rejected_receiving_projection_tail_preserves_accepted_base_and_map() {
        let base = base();
        let owner = base
            .map_override_draft(&["Object Parent\nScale = 7\nEnd".into()])
            .unwrap();
        let before = Arc::clone(owner.get("Parent").unwrap());
        let error = owner
            .map_override_draft(&[
                "Object Parent\nScale = 9\nEnd\nChildObject Broken MissingParent\nEnd".into(),
            ])
            .err()
            .unwrap();
        assert!(error.contains("Missing receiving parent"), "{error}");
        assert!(Arc::ptr_eq(owner.get("Parent").unwrap(), &before));
        assert_eq!(owner.get("Parent").unwrap().scale, 7.0);
        assert!(owner.get("Broken").is_none());
        assert_eq!(
            owner
                .map_override_draft(&[])
                .unwrap()
                .get("Parent")
                .unwrap()
                .scale,
            2.0
        );
    }
    #[test]
    fn receiving_definition_and_map_override_keep_case_distinct_source_identities() {
        use game_engine::common::{
            ini::INILoadType,
            name_key_generator::NameKeyNamespace,
            thing::{
                module_factory::ModuleFactory, receiving_module_content::ReceivingModuleContent,
            },
        };
        let source = "Object Foo\nScale = 2\nEnd\nObject foo\nScale = 3\nEnd";
        let mut parser = IniParser::new();
        parser
            .parse_ini_content(source, "exact-case-base.ini")
            .unwrap();
        let owner = ReceivingObjectDefinitions::new(
            parser
                .get_all_definitions()
                .iter()
                .map(|(name, row)| (name.clone(), row.clone())),
        );
        let mut typed =
            ReceivingModuleContent::new(ModuleFactory::new_receiving(NameKeyNamespace::new()));
        assert_eq!(
            typed.load_ini_text(source, INILoadType::Overwrite).unwrap(),
            2
        );
        let upper = typed.admitted_template("Foo").unwrap();
        let lower = typed.admitted_template("foo").unwrap();
        assert!(!Arc::ptr_eq(&upper, &lower));
        assert_eq!(owner.get("Foo").unwrap().scale, 2.0);
        assert_eq!(owner.get("foo").unwrap().scale, 3.0);
        assert!(owner.get("FOO").is_none());
        assert!(typed.admitted_template("FOO").is_none());
        let override_source = "Object foo\nScale = 7\nEnd".to_owned();
        let next = owner
            .map_override_draft(&[override_source.clone()])
            .unwrap();
        typed
            .load_ini_text(&override_source, INILoadType::CreateOverrides)
            .unwrap();
        assert_eq!(next.get("Foo").unwrap().scale, 2.0);
        assert_eq!(next.get("foo").unwrap().scale, 7.0);
        assert!(Arc::ptr_eq(
            &upper,
            &typed.admitted_template("Foo").unwrap()
        ));
        assert!(!Arc::ptr_eq(
            &lower,
            &typed.admitted_template("foo").unwrap()
        ));
        assert_eq!(owner.get("foo").unwrap().scale, 3.0);
    }
}
