//! Advisory size review. Read relative Rust paths on stdin. Pass an optional
//! baseline tree to report only new or growing items over the review limits.
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, BufRead},
    path::Path,
};
use syn::{
    Block, Signature,
    visit::{self, Visit},
};

#[derive(Default)]
struct Review {
    scope: Vec<String>,
    findings: BTreeMap<String, (usize, usize)>,
}

impl Review {
    fn measure(&mut self, name: &str, metric: &str, line: usize, value: usize, limit: usize) {
        if value > limit {
            let label = format!(
                "{}::{name} ({metric}, review above {limit})",
                self.scope.join("::")
            );
            let entry = self.findings.entry(label).or_default();
            if entry.1 < value {
                *entry = (line, value);
            }
        }
    }

    fn function(&mut self, sig: &Signature, body: Option<&Block>) {
        let name = sig.ident.to_string();
        let line = sig.fn_token.span.start().line;
        let arguments = sig
            .inputs
            .iter()
            .filter(|arg| matches!(arg, syn::FnArg::Typed(_)))
            .count();
        self.measure(&name, "parameters", line, arguments, 7);
        if let Some(body) = body {
            let end = body.brace_token.span.close().end().line;
            self.measure(&name, "function lines", line, end - line + 1, 80);
        }
    }
}

impl<'ast> Visit<'ast> for Review {
    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        self.measure(
            &item.ident.to_string(),
            "fields",
            item.ident.span().start().line,
            item.fields.len(),
            40,
        );
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        self.scope.push(item.ident.to_string());
        visit::visit_item_mod(self, item);
        self.scope.pop();
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        use syn::spanned::Spanned;
        self.scope
            .push(item.self_ty.span().source_text().unwrap_or_default());
        visit::visit_item_impl(self, item);
        self.scope.pop();
    }

    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        self.scope.push(item.ident.to_string());
        visit::visit_item_trait(self, item);
        self.scope.pop();
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        self.function(&item.sig, Some(&item.block));
        visit::visit_item_fn(self, item);
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        self.function(&item.sig, Some(&item.block));
        visit::visit_impl_item_fn(self, item);
    }

    fn visit_trait_item_fn(&mut self, item: &'ast syn::TraitItemFn) {
        self.function(&item.sig, item.default.as_ref());
        visit::visit_trait_item_fn(self, item);
    }
}

fn review(source: &str) -> syn::Result<Review> {
    let mut review = Review::default();
    review.measure("file", "lines", 1, source.lines().count(), 1_000);
    review.visit_file(&syn::parse_file(source)?);
    Ok(review)
}

fn main() -> io::Result<()> {
    let baseline = env::args_os().nth(1);
    for path in io::stdin().lock().split(0) {
        let bytes = path?;
        let path = String::from_utf8(bytes).map_err(io::Error::other)?;
        let previous = if let Some(root) = &baseline {
            match fs::read_to_string(Path::new(root).join(&path)) {
                Ok(source) => review(&source).unwrap_or_default(),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Review::default(),
                Err(error) => return Err(error),
            }
        } else {
            Review::default()
        };
        let source = fs::read_to_string(&path)?;
        let current = match review(&source) {
            Ok(review) => review,
            Err(error) => {
                eprintln!("{path} could not be parsed as a complete Rust module ({error})");
                continue;
            }
        };
        for (name, (line, size)) in current.findings {
            if previous
                .findings
                .get(&name)
                .is_none_or(|&(_, old)| old < size)
            {
                println!("{path}:{line} {} = {size}", name.trim_start_matches("::"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_syntax_and_excludes_receivers_and_comments() {
        let fields = (0..41)
            .map(|i| format!("f{i}: Option<Result<A,B>>,"))
            .collect::<String>();
        let source = format!(
            "struct Row {{ {fields} }} impl Row {{
            fn small(&self,a:T,b:T,c:T,d:T,e:T,f:T,g:T) {{ /* x,y */ }}
            fn large(&self,a:T,b:T,c:T,d:T,e:T,f:T,g:T,h:T) {{}}
        }}"
        );
        let findings = review(&source).unwrap().findings;
        assert_eq!(findings.len(), 2);
        assert!(
            findings
                .iter()
                .any(|(key, value)| key.contains("Row::large") && value.1 == 8)
        );
        assert!(findings.values().any(|&(_, value)| value == 41));
    }

    #[test]
    fn flags_only_lines_above_the_limit() {
        let source = format!(
            "fn a() {{\n{}}}\nfn b() {{\n{}}}\n{}",
            "\n".repeat(78),
            "\n".repeat(79),
            "\n".repeat(840)
        );
        let findings = review(&source).unwrap().findings;
        assert_eq!(findings.len(), 2);
        assert!(findings.values().any(|&(_, value)| value == 81));
        assert!(findings.values().any(|&(_, value)| value == 1001));
    }
}
