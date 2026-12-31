//! T6: game-path production code must not call `Adapter::request_device`.
//!
//! The session DeviceAuthority is the only owner allowed to call the adapter.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use syn::visit::{self, Visit};
use syn::{Attribute, Meta};

fn code_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../../..")
        .canonicalize()
        .expect("resolve GeneralsRust/Code from ww3d-gpu")
}

fn skip_dir(name: &str) -> bool {
    matches!(
        name,
        "examples" | "bin" | "tests" | "GameNetwork" | "target"
    )
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()));
    for entry in entries {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if skip_dir(name) {
                continue;
            }
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name.contains("example") {
                continue;
            }
            out.push(path);
        }
    }
}

#[test]
fn game_path_production_does_not_call_adapter_request_device() {
    let root = code_root();
    let mut files = Vec::new();
    collect_rs_files(&root.join("Main/src"), &mut files);
    collect_rs_files(&root.join("GameEngine"), &mut files);
    collect_rs_files(&root.join("Libraries/Source/WWVegas"), &mut files);
    assert!(
        !files.is_empty(),
        "expected game-path Rust sources under {}",
        root.display()
    );

    let authority = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/device_authority.rs")
        .canonicalize()
        .expect("resolve device authority");
    let mut census = Census::default();
    for path in files {
        if path == authority {
            continue;
        }
        let source =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        census.inspect(&path, &source);
    }
    let offenders = census.offenders();
    assert!(
        offenders.is_empty(),
        "game-path production must use DeviceAuthority instead of Adapter::request_device: {offenders:#?}"
    );
}

/// A feature that can also be enabled outside tests is still production code.
fn requires_test(meta: &Meta) -> bool {
    if meta.path().is_ident("test") {
        return true;
    }
    let Meta::List(list) = meta else {
        return false;
    };
    type Args = syn::punctuated::Punctuated<Meta, syn::Token![,]>;
    let Ok(args) = list.parse_args_with(Args::parse_terminated) else {
        return false;
    };
    (list.path.is_ident("all") && args.iter().any(requires_test))
        || (list.path.is_ident("any") && !args.is_empty() && args.iter().all(requires_test))
}

fn test_only(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("test")
            || (a.path().is_ident("cfg")
                && a.parse_args::<Meta>()
                    .is_ok_and(|meta| requires_test(&meta)))
    })
}

#[derive(Default)]
struct Census {
    // A cfg(test) edge ends the search. A shared source is test-only only if
    // *every* route to it goes through such an edge.
    parents: HashMap<PathBuf, Vec<Option<PathBuf>>>,
    calls: Vec<PathBuf>,
}

impl Census {
    fn inspect(&mut self, path: &Path, source: &str) {
        if !source.contains("request_device")
            && !source
                .lines()
                .any(|line| line.contains("mod ") && line.contains(';'))
        {
            return;
        }
        let file =
            syn::parse_file(source).unwrap_or_else(|err| panic!("parse {}: {err}", path.display()));
        let gated = test_only(&file.attrs);
        for item in &file.items {
            if let syn::Item::Mod(module) = item
                && module.content.is_none()
            {
                let child = child_path(path, module);
                let parent = (!gated && !test_only(&module.attrs)).then(|| path.to_owned());
                self.parents.entry(child).or_default().push(parent);
            }
        }
        if !gated && source.contains("request_device") {
            let mut calls = AdapterCalls::default();
            calls.visit_file(&file);
            if calls.found {
                self.calls.push(path.to_owned());
            }
        }
    }

    fn offenders(mut self) -> Vec<PathBuf> {
        let mut tests = HashSet::new();
        loop {
            let before = tests.len();
            for (child, parents) in &self.parents {
                if parents
                    .iter()
                    .flatten()
                    .all(|parent| tests.contains(parent))
                {
                    tests.insert(child);
                }
            }
            if tests.len() == before {
                break;
            }
        }
        self.calls.retain(|path| !tests.contains(path));
        self.calls.sort();
        self.calls
    }
}

fn child_path(parent: &Path, module: &syn::ItemMod) -> PathBuf {
    let dir = parent.parent().expect("module directory");
    for attr in &module.attrs {
        if attr.path().is_ident("path")
            && let Meta::NameValue(value) = &attr.meta
            && let syn::Expr::Lit(lit) = &value.value
            && let syn::Lit::Str(path) = &lit.lit
        {
            let child = dir.join(path.value());
            return child.canonicalize().unwrap_or(child);
        }
    }
    let stem = parent.file_stem().unwrap().to_str().unwrap();
    let dir = match stem {
        "lib" | "main" | "mod" => dir.to_owned(),
        _ => dir.join(stem),
    };
    let child = dir.join(module.ident.to_string());
    if child.join("mod.rs").is_file() {
        child.join("mod.rs")
    } else {
        child.with_extension("rs")
    }
}

#[derive(Default)]
struct AdapterCalls {
    found: bool,
}

impl<'ast> Visit<'ast> for AdapterCalls {
    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if !test_only(&module.attrs) {
            visit::visit_item_mod(self, module);
        }
    }

    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        if !test_only(&function.attrs) {
            visit::visit_item_fn(self, function);
        }
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.found |= call.method == "request_device";
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = &*call.func {
            let mut segments = path.path.segments.iter().rev();
            self.found |= segments.next().is_some_and(|s| s.ident == "request_device")
                && segments.next().is_some_and(|s| s.ident == "Adapter");
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let tokens = node.tokens.to_string().replace(' ', "");
        self.found |=
            tokens.contains(".request_device(") || tokens.contains("Adapter::request_device(");
    }
}

#[test]
fn only_exclusively_test_gated_modules_are_exempt() {
    let mut census = Census::default();
    census.inspect(
        Path::new("src/lib.rs"),
        r#"
        #[cfg(all(test, not(target_arch = "wasm32")))]
        #[path = "support.rs"]
        mod fixtures;
        #[cfg(test)]
        mod shared;
        #[path = "shared.rs"]
        mod live;
        #[cfg(any(test, feature = "graphics"))]
        mod renderer_tests;
        #[cfg(test)]
        mod inline { fn test() { adapter.request_device(); } }
        fn allowed() { DeviceAuthority::request_device(authority, adapter); }
    "#,
    );
    census.inspect(
        Path::new("src/support.rs"),
        "mod nested; fn f() { adapter.request_device(); }",
    );
    for path in [
        "src/support/nested.rs",
        "src/shared.rs",
        "src/renderer_tests.rs",
    ] {
        census.inspect(Path::new(path), "fn f() { adapter. request_device (); }");
    }
    census.inspect(
        Path::new("src/other.rs"),
        "fn f() { wgpu::Adapter::request_device(adapter); }",
    );
    assert_eq!(
        census.offenders(),
        ["src/other.rs", "src/renderer_tests.rs", "src/shared.rs"].map(PathBuf::from)
    );
}
