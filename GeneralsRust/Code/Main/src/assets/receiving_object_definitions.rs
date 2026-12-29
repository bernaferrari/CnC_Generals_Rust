//! Immutable receiving host projections paired with the typed content owner.
//! This uses the existing Object field and inheritance kernels, without a manager
//! instance, global pending override stream, or typed ModuleData construction.
use super::ini_parser::CompiledParticleDraw;
use super::{IniParser, ObjectDefinition, WW3DAssetManager};
use game_engine::common::fast_hash::FxHashMap;
use game_engine::common::thing::thing_template::ObjectIniFields;
#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;
use std::collections::HashMap;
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

/// A single declaration and its already captured Common properties. The parser
/// also needs the original lines for client-only fields and source locations.
struct Declaration<'a> {
    name: &'a str,
    parent: Option<&'a str>,
    lines: &'a [&'a str],
    start: usize,
    properties: HashMap<String, String>,
}

impl Declaration<'_> {
    fn parse(self, path: &str, create_overrides: bool) -> Result<ObjectDefinition, String> {
        IniParser::parse_captured_object(
            self.lines,
            path,
            self.start,
            self.name,
            self.properties,
            create_overrides,
        )
    }
}

fn visit_declarations(
    text: &str,
    mut visit: impl FnMut(Declaration<'_>) -> Result<(), String>,
) -> Result<(), String> {
    let lines: Vec<_> = text.lines().collect();
    let mut index = 0;
    while index < lines.len() {
        let start = index;
        index += 1;
        let mut tokens = lines[start]
            .split(';')
            .next()
            .unwrap_or_default()
            .split_whitespace();
        let Some(kind) = tokens.next() else { continue };
        let inherited = !kind.eq_ignore_ascii_case("Object");
        if inherited
            && !kind.eq_ignore_ascii_case("ObjectReskin")
            && !kind.eq_ignore_ascii_case("ChildObject")
        {
            continue;
        }
        let name = tokens.next().ok_or("Missing receiving Object name")?;
        if name == "=" {
            continue;
        }
        let parent = if inherited {
            Some(
                tokens
                    .next()
                    .ok_or("Receiving inherited Object has no parent")?,
            )
        } else {
            None
        };
        let (properties, next) = ObjectIniFields::capture_body(&lines, index);
        let body = lines
            .get(start..next)
            .filter(|body| !body.is_empty())
            .ok_or("Invalid receiving Object extent")?;
        visit(Declaration {
            name,
            parent,
            lines: body,
            start,
            properties,
        })?;
        index = next;
    }
    Ok(())
}

#[derive(Clone, Default)]
struct Definitions {
    rows: FxHashMap<String, EffectiveObjectDefinition>,
    order: Vec<String>,
}

impl Definitions {
    fn insert(&mut self, key: String, definition: ObjectDefinition) {
        if !self.rows.contains_key(&key) {
            self.order.push(key.clone());
        }
        self.rows
            .insert(key, EffectiveObjectDefinition::new(definition));
    }
}

/// The boot catalog is immutable. A map owns only the definitions it changes.
/// Replacements keep their original positions and map-only names append in order.
#[derive(Clone)]
pub(crate) struct ReceivingObjectDefinitions {
    base: Arc<Definitions>,
    overrides: Definitions,
}

impl ReceivingObjectDefinitions {
    #[cfg(test)]
    pub(crate) fn new(snapshot: impl IntoIterator<Item = (String, ObjectDefinition)>) -> Self {
        let mut base = Definitions::default();
        for (name, row) in snapshot {
            base.insert(name, row);
        }
        Self::from_base(Arc::new(base))
    }

    fn from_base(base: Arc<Definitions>) -> Self {
        Self {
            base,
            overrides: Definitions::default(),
        }
    }

    fn effective(&self, name: &str) -> Option<&EffectiveObjectDefinition> {
        self.overrides
            .rows
            .get(name)
            .or_else(|| self.base.rows.get(name))
    }

    pub(crate) fn get(&self, name: &str) -> Option<&Arc<ObjectDefinition>> {
        self.effective(name).map(|row| &row.definition)
    }

    pub(crate) fn particle_sys_bones<'a>(
        &'a self,
        selections: &mut super::ParticleSelections<'a>,
        name: &str,
        condition_bits: u128,
        skip_module: impl FnMut(&str, bool) -> bool,
    ) -> std::borrow::Cow<'a, [(String, String)]> {
        let Some(row) = self.effective(name) else {
            return Default::default();
        };
        let Some(draws) = &row.particle_draws else {
            return Default::default();
        };
        row.definition.particle_sys_bones_for_compiled_draws(
            draws,
            selections,
            condition_bits,
            skip_module,
        )
    }

    pub(crate) fn rows(&self) -> impl Iterator<Item = &Arc<ObjectDefinition>> {
        let additions = self
            .overrides
            .order
            .iter()
            .filter(|key| !self.base.rows.contains_key(*key));
        self.base
            .order
            .iter()
            .chain(additions)
            .filter_map(|key| self.get(key))
    }

    pub(crate) fn reset_map_overrides(&mut self) {
        self.overrides = Definitions::default();
    }

    /// Parse independent files concurrently, then resolve inheritance and report
    /// errors in source order. A later scan error cannot mask an earlier bad parent.
    pub(crate) fn from_boot_sources(sources: &[(String, String)]) -> Result<Self, String> {
        #[cfg(not(target_arch = "wasm32"))]
        let files = sources.par_iter();
        #[cfg(target_arch = "wasm32")]
        let files = sources.iter();
        let parsed = files
            .map(|(path, text)| {
                let mut rows = Vec::new();
                let result = visit_declarations(text, |decl| {
                    rows.push(decl.parse(path, false)?);
                    Ok(())
                });
                (rows, result)
            })
            .collect::<Vec<_>>();
        let mut catalog = Self::from_base(Arc::default());
        for (rows, result) in parsed {
            for row in rows {
                catalog.admit(row)?;
            }
            result?;
        }
        Ok(Self::from_base(Arc::new(catalog.overrides)))
    }

    fn admit(&mut self, child: ObjectDefinition) -> Result<(), String> {
        let row = if let Some(parent) = child.parent_name.as_deref() {
            let parent = self
                .get(parent)
                .ok_or_else(|| format!("Missing receiving parent '{parent}'"))?;
            WW3DAssetManager::merge_definition_inheritance((**parent).clone(), child)
        } else if let Some(previous) = self.get(&child.name) {
            WW3DAssetManager::merge_definition_inheritance((**previous).clone(), child)
        } else if let Some(default) = self.get("DefaultThingTemplate") {
            WW3DAssetManager::merge_default_thing_template(default, child)
        } else {
            child
        };
        self.overrides.insert(row.name.clone(), row);
        Ok(())
    }

    /// Each map starts at the boot catalog, even if a previous map is active.
    pub(crate) fn map_override_draft(&self, sources: &[String]) -> Result<Self, String> {
        let mut draft = Self::from_base(Arc::clone(&self.base));
        for (index, source) in sources.iter().enumerate() {
            let path = format!("<receiving companion {index}>");
            visit_declarations(source, |decl| {
                if let Some(parent) = decl.parent {
                    if draft.get(parent).is_none() {
                        return Err(format!("Missing receiving parent '{parent}'"));
                    }
                } else if let Some(previous) = draft.get(decl.name) {
                    let mut row = (**previous).clone();
                    row.apply_create_override_properties(&decl.properties);
                    draft.overrides.insert(decl.name.to_owned(), row);
                    return Ok(());
                }
                draft.admit(decl.parse(&path, true)?)
            })?;
        }
        Ok(draft)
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
    fn receiving_objects_keep_original_file_offsets_and_properties() {
        let source = "; header\r\nObject A\r\nEnd\r\n\r\nObject B ; second\r\n Scale = 2\r\nEnd";
        let owner =
            ReceivingObjectDefinitions::from_boot_sources(&[("units.ini".into(), source.into())])
                .unwrap();
        let mut serial = IniParser::new();
        serial.parse_ini_content(source, "units.ini").unwrap();
        let row = owner.get("B").unwrap();
        let captured = &row.source_declarations.as_ref().unwrap()[0];
        assert_eq!((&*captured.filename, captured.line), ("units.ini", 5));
        assert_eq!(
            row.source_declarations,
            serial.get_definition("B").unwrap().source_declarations
        );
    }

    #[test]
    fn map_drafts_share_boot_rows_and_append_only_new_names() {
        let base = base();
        let first = base
            .map_override_draft(&[
                "Object Parent\nScale = 7\nEnd\nObject A\nEnd\nObject A\nScale = 3\nEnd".into(),
                "ObjectReskin B Parent\nEnd".into(),
            ])
            .unwrap();
        assert!(Arc::ptr_eq(&first.base, &base.base));
        assert_eq!(
            first
                .rows()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>(),
            ["Parent", "A", "B"]
        );
        assert_eq!(first.get("B").unwrap().scale, 7.0);
        let second = first
            .map_override_draft(&["ChildObject C Parent\nEnd".into()])
            .unwrap();
        assert!(Arc::ptr_eq(
            second.get("Parent").unwrap(),
            base.get("Parent").unwrap()
        ));
        assert_eq!(second.overrides.rows.len(), 1);
        assert_eq!(second.get("C").unwrap().scale, 2.0);
        assert!(second.get("A").is_none());
    }

    #[test]
    fn parallel_boot_projection_preserves_cross_file_order_inheritance_and_peer() {
        let owner = ReceivingObjectDefinitions::from_boot_sources(&[
            (
                "z-first.ini".into(),
                "Object DefaultThingTemplate\nScale = 1.5\nEnd\nObject Parent\nScale = 2\nEnd"
                    .into(),
            ),
            (
                "a-second.ini".into(),
                "Object Parent\nScale = 3\nEnd\nChildObject Child Parent\nEnd\nObject Peer\nEnd"
                    .into(),
            ),
        ])
        .unwrap();
        assert_eq!(owner.get("Parent").unwrap().scale, 3.0);
        assert_eq!(owner.get("Child").unwrap().scale, 3.0);
        assert_eq!(owner.get("Peer").unwrap().scale, 1.5);
        assert_eq!(
            owner
                .rows()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>(),
            vec![
                "DefaultThingTemplate".to_owned(),
                "Parent".to_owned(),
                "Child".to_owned(),
                "Peer".to_owned(),
            ]
        );
    }
    #[test]
    fn boot_projection_inherits_default_destroy_die_until_die_overlap() {
        let owner = ReceivingObjectDefinitions::from_boot_sources(&[(
            "objects.ini".into(),
            "Object DefaultThingTemplate\nBehavior = DestroyDie ModuleTag_DefaultDestroyDie\nEnd\nEnd\nObject Bare\nEnd\nObject AuthoredDie\nBehavior = KeepObjectDie ModuleTag_KeepObject\nEnd\nEnd"
                .into(),
        )])
        .unwrap();
        let classes = |name: &str| {
            owner
                .get(name)
                .unwrap()
                .behavior_modules
                .iter()
                .map(|module| module.class_name.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(classes("Bare"), ["DestroyDie"]);
        assert_eq!(classes("AuthoredDie"), ["KeepObjectDie"]);
    }
    #[test]
    fn parallel_boot_projection_preserves_missing_parent_and_scan_errors() {
        let missing_parent = match ReceivingObjectDefinitions::from_boot_sources(&[(
            "objects.ini".into(),
            "ChildObject Child Missing\nEnd\nObject\nEnd".into(),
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
