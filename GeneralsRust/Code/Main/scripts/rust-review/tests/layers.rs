//! Main still links graphics for the executable. Until the match host moves
//! into its own crate, guard the direct source edges Cargo cannot distinguish.
use std::{fs, path::Path};
use syn::{UseTree, visit::Visit};

#[derive(Default)]
struct Dependencies(Vec<(usize, String)>);

impl Dependencies {
    fn check(&mut self, root: &syn::Ident, module: Option<&syn::Ident>) {
        let name = root.to_string();
        let forbidden = match name.as_str() {
            "wgpu" | "ww3d_gpu" | "ww3d_renderer_3d" | "ww3d_engine" => Some(name),
            "crate" => module
                .filter(|id| *id == "ui" || *id == "graphics")
                .map(|id| format!("crate::{id}")),
            _ => None,
        };
        if let Some(edge) = forbidden {
            self.0.push((root.span().start().line, edge));
        }
    }

    fn import(&mut self, root: Option<&syn::Ident>, tree: &UseTree) {
        let ident = match tree {
            UseTree::Group(group) => {
                for item in &group.items {
                    self.import(root, item);
                }
                return;
            }
            UseTree::Path(p) if root.is_none() => return self.import(Some(&p.ident), &p.tree),
            UseTree::Path(p) => &p.ident,
            UseTree::Name(n) => &n.ident,
            UseTree::Rename(r) => &r.ident,
            UseTree::Glob(_) => {
                if let Some(root) = root {
                    self.check(root, None);
                }
                return;
            }
        };
        self.check(root.unwrap_or(ident), Some(ident));
    }
}

impl<'ast> Visit<'ast> for Dependencies {
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.import(None, &item.tree);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        if let Some(first) = path.segments.first() {
            self.check(&first.ident, path.segments.get(1).map(|p| &p.ident));
        }
        syn::visit::visit_path(self, path);
    }
}

#[test]
fn catches_grouped_aliases_and_qualified_types() {
    let mut deps = Dependencies::default();
    deps.visit_file(&syn::parse_quote! {
        use crate::{game_logic::Team, ui as panels, graphics::RenderItem};
        use wgpu as backend;
        type Time = ww3d_engine::FrameTiming;
        const EXAMPLE: &str = "crate::ui";
    });
    let mut edges: Vec<_> = deps.0.into_iter().map(|(_, name)| name).collect();
    edges.sort();
    assert_eq!(
        edges,
        ["crate::graphics", "crate::ui", "wgpu", "ww3d_engine"]
    );
}

#[test]
fn world_commands_and_cpu_models_do_not_import_ui_or_renderers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src");
    let mut dirs = [
        "game_logic",
        "command_executor",
        "match_host",
        "assets/models",
    ]
    .map(|dir| root.join(dir))
    .to_vec();
    let mut violations = Vec::new();
    while let Some(dir) = dirs.pop() {
        for file in fs::read_dir(&dir).unwrap() {
            let path = file.unwrap().path();
            let stem = path.file_stem().unwrap().to_string_lossy();
            if stem == "tests" || stem.ends_with("_tests") || stem.starts_with("test_") {
                continue;
            }
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let source = fs::read_to_string(&path).unwrap();
                // Most files have no relevant names. Avoid parsing those in CI.
                if !["ui", "graphics", "wgpu", "ww3d_"]
                    .iter()
                    .any(|key| source.contains(key))
                {
                    continue;
                }
                let mut deps = Dependencies::default();
                let file =
                    syn::parse_file(&source).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                deps.visit_file(&file);
                for (line, edge) in deps.0 {
                    violations.push(format!(
                        "{}:{line} imports {edge}",
                        path.strip_prefix(&root).unwrap().display()
                    ));
                }
            }
        }
    }
    violations.sort();
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}
