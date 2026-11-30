use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use syn::punctuated::Punctuated;
use syn::visit::Visit;
use syn::{Ident, ImplItem, ItemImpl, Token};

struct Found {
    ty: String,
    methods: BTreeSet<String>,
    hooks: Option<BTreeSet<String>>,
    expanded: bool,
    qualified: bool,
    bare: bool,
}

#[derive(Default)]
struct Impls {
    found: Vec<Found>,
    imports_shared: bool,
    aliases_shared: bool,
}

fn names_shared(tree: &syn::UseTree, under_visit_js: bool) -> bool {
    match tree {
        syn::UseTree::Path(path) => {
            names_shared(&path.tree, under_visit_js || path.ident == "visit_js")
        }
        syn::UseTree::Name(name) => under_visit_js && name.ident == "VisitJs",
        syn::UseTree::Group(group) => group
            .items
            .iter()
            .any(|item| names_shared(item, under_visit_js)),
        syn::UseTree::Rename(_) | syn::UseTree::Glob(_) => false,
    }
}

fn aliases_shared(tree: &syn::UseTree, under_visit_js: bool) -> bool {
    match tree {
        syn::UseTree::Path(path) => {
            aliases_shared(&path.tree, under_visit_js || path.ident == "visit_js")
        }
        syn::UseTree::Rename(rename) => {
            rename.ident == "visit_js" || (under_visit_js && rename.ident == "VisitJs")
        }
        syn::UseTree::Glob(_) => under_visit_js,
        syn::UseTree::Group(group) => group
            .items
            .iter()
            .any(|item| aliases_shared(item, under_visit_js)),
        syn::UseTree::Name(_) => false,
    }
}

fn hooks_calls(text: &str) -> usize {
    text.match_indices("hooks!")
        .filter(|(at, _)| {
            let before = text[..*at].chars().next_back();
            !before.is_some_and(|ch| ch.is_alphanumeric() || ch == '_')
        })
        .count()
}

fn hooked(item: &ImplItem) -> Option<BTreeSet<String>> {
    let ImplItem::Macro(call) = item else {
        return None;
    };
    let last = call.mac.path.segments.last()?;
    if last.ident != "hooks" {
        return None;
    }
    let names = call
        .mac
        .parse_body_with(Punctuated::<Ident, Token![,]>::parse_terminated)
        .expect("hooks! takes a list of method names");
    Some(names.iter().map(ToString::to_string).collect())
}

impl<'ast> Visit<'ast> for Impls {
    fn visit_item_use(&mut self, it: &'ast syn::ItemUse) {
        self.imports_shared |= names_shared(&it.tree, false);
        self.aliases_shared |= aliases_shared(&it.tree, false);
    }

    fn visit_item_impl(&mut self, it: &'ast ItemImpl) {
        let trait_path = it.trait_.as_ref().map(|(_, path, _)| path);
        let is_visit_js = trait_path
            .and_then(|path| path.segments.last())
            .is_some_and(|last| last.ident == "VisitJs");
        if let Some(path) = trait_path.filter(|_| is_visit_js) {
            let methods = it
                .items
                .iter()
                .filter_map(|item| match item {
                    ImplItem::Fn(method) => Some(method.sig.ident.to_string()),
                    _ => None,
                })
                .collect();
            let hooks = it.items.iter().find_map(hooked);
            let expanded = it
                .items
                .iter()
                .any(|item| matches!(item, ImplItem::Macro(_)) && hooked(item).is_none());
            let ty = &it.self_ty;
            self.found.push(Found {
                ty: type_name(ty),
                methods,
                hooks,
                expanded,
                qualified: path
                    .segments
                    .iter()
                    .any(|segment| segment.ident == "visit_js"),
                bare: path.segments.len() == 1,
            });
        }
        syn::visit::visit_item_impl(self, it);
    }
}

fn type_name(ty: &syn::Type) -> String {
    match ty {
        syn::Type::Path(path) => path
            .path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect::<Vec<_>>()
            .join("::"),
        _ => String::from("?"),
    }
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn every_shared_walker_visitor_lists_exactly_the_methods_it_overrides() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(crates).expect("reading the crates directory") {
        sources(
            &entry.expect("a crate entry").path().join("src"),
            &mut files,
        );
    }
    files.sort();
    let mut checked = 0;
    let mut hooked_impls = 0;
    let mut hooks_written = 0;
    let mut wrong = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).expect("reading a source file");
        let walker = file.components().any(|part| part.as_os_str() == "visit_js");
        if !walker {
            hooks_written += hooks_calls(&text);
            if text.contains("const HOOKS") {
                wrong.push(format!("{}: writes const HOOKS by hand", file.display()));
            }
        }
        if !text.contains("VisitJs") {
            continue;
        }
        let parsed = syn::parse_file(&text).expect("a source file parses");
        let mut impls = Impls::default();
        impls.visit_file(&parsed);
        let imports_shared = impls.imports_shared;
        let aliased = impls.aliases_shared;
        for found in impls.found {
            hooked_impls += usize::from(found.hooks.is_some() && !walker);
            let shared = found.qualified || (found.bare && imports_shared) || aliased;
            if !shared && found.hooks.is_none() {
                continue;
            }
            checked += 1;
            if found.expanded || found.hooks.as_ref() != Some(&found.methods) {
                wrong.push(format!(
                    "{} {}: overrides {:?}, hooks {:?}, other macros {}",
                    file.display(),
                    found.ty,
                    found.methods,
                    found.hooks,
                    found.expanded
                ));
            }
        }
    }
    assert!(checked > 100, "only {checked} VisitJs impls found");
    assert_eq!(
        hooks_written, hooked_impls,
        "a hooks! call sits where the check cannot read its impl (inside a macro?)"
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
