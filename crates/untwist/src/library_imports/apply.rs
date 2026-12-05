use std::collections::{BTreeMap, BTreeSet};

use oxc_allocator::Allocator;
use oxc_ast::ast::{Argument, Expression, Statement};
use oxc_ast_visit::{walk, Visit};
use untwist_core::parse::{has_error, parse_program};
use untwist_core::semantic::build_scoping;
use untwist_rename::library::{
    intersect_ranges, version_key, whole_module_matches, Ranges, WholeModule,
};

use super::{ImportsReport, Kept, KeptReason, Replaced};
use crate::bundle::BundleOutput;

const REQUIRE: &str = "require";
const SCRIPT_SUFFIX: &str = ".js";
const NODE_MODULES: &str = "node_modules/";
const MODULE_STATE: [&str; 4] = [
    "__webpack_require__",
    "__webpack_modules__",
    "require.main",
    "module.parent",
];
const BUNDLE_STATE: [&str; 2] = ["require.cache", "module.hot"];
const ARGUMENTS: &str = "arguments";

struct Candidate {
    index: usize,
    whole: WholeModule,
    specifier: String,
    requires: Vec<usize>,
    shim: bool,
}

#[derive(Default)]
struct Requires {
    literal: Vec<String>,
    dynamic: bool,
    esm: bool,
    functions: usize,
    wrapper_arguments: bool,
}

impl<'a> Visit<'a> for Requires {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        if matches!(
            it,
            Statement::ImportDeclaration(_)
                | Statement::ExportAllDeclaration(_)
                | Statement::ExportDefaultDeclaration(_)
                | Statement::ExportNamedDeclaration(_)
        ) {
            self.esm = true;
        }
        walk::walk_statement(self, it);
    }

    fn visit_call_expression(&mut self, it: &oxc_ast::ast::CallExpression<'a>) {
        if matches!(&it.callee, Expression::Identifier(id) if id.name == REQUIRE) {
            match it.arguments.as_slice() {
                [Argument::StringLiteral(literal)] => {
                    self.literal
                        .push(untwist_core::ast_util::js_text::js_text(literal.value).into_owned());
                }
                _ => self.dynamic = true,
            }
        }
        walk::walk_call_expression(self, it);
    }

    fn visit_import_expression(&mut self, it: &oxc_ast::ast::ImportExpression<'a>) {
        self.esm = true;
        walk::walk_import_expression(self, it);
    }

    fn visit_function(
        &mut self,
        it: &oxc_ast::ast::Function<'a>,
        flags: oxc_syntax::scope::ScopeFlags,
    ) {
        self.functions += 1;
        walk::walk_function(self, it, flags);
        self.functions -= 1;
    }

    fn visit_identifier_reference(&mut self, it: &oxc_ast::ast::IdentifierReference<'a>) {
        if self.functions == 0 && it.name == ARGUMENTS {
            self.wrapper_arguments = true;
        }
    }
}

fn normalize(base: &str, specifier: &str) -> Option<String> {
    if !specifier.starts_with("./") && !specifier.starts_with("../") {
        return None;
    }
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for part in specifier.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

fn package_path(specifier: &str) -> Option<String> {
    let plain = !specifier.is_empty()
        && !specifier.starts_with(['.', '/'])
        && !specifier.contains(':')
        && specifier
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..");
    plain.then(|| format!("{NODE_MODULES}{specifier}"))
}

fn installs_at(module: &str, whole: &WholeModule, specifier: &str) -> bool {
    let row_file = specifier
        .strip_prefix(whole.label.as_str())
        .and_then(|rest| rest.strip_prefix('/'));
    let same_file = row_file.is_some_and(|file| {
        file == whole.module
            || [SCRIPT_SUFFIX, ".cjs"]
                .iter()
                .any(|suffix| file.strip_suffix(suffix) == Some(whole.module.as_str()))
    });
    same_file && module.strip_prefix(NODE_MODULES) == Some(specifier)
}

fn under_node_modules(module: &str) -> bool {
    module.starts_with(NODE_MODULES) || module.contains(&format!("/{NODE_MODULES}"))
}

fn shadowed(paths: &BTreeMap<&str, usize>, module: &str, label: &str) -> bool {
    let mut dir = module;
    while let Some((parent, _)) = dir.rsplit_once('/') {
        let prefix = format!("{parent}/{NODE_MODULES}{label}/");
        if paths
            .range(prefix.as_str()..)
            .next()
            .is_some_and(|(path, _)| path.starts_with(&prefix))
        {
            return true;
        }
        dir = parent;
    }
    false
}

fn placement(
    paths: &BTreeMap<&str, usize>,
    module: &str,
    whole: &WholeModule,
    specifier: &str,
) -> Option<bool> {
    if installs_at(module, whole, specifier) {
        return Some(false);
    }
    match under_node_modules(module) || shadowed(paths, module, &whole.label) {
        true => None,
        false => Some(true),
    }
}

fn resolve(paths: &BTreeMap<&str, usize>, base: &str, specifier: &str) -> Option<usize> {
    let joined = normalize(base, specifier).or_else(|| package_path(specifier))?;
    [
        joined.clone(),
        format!("{joined}{SCRIPT_SUFFIX}"),
        format!("{joined}/index{SCRIPT_SUFFIX}"),
    ]
    .iter()
    .find_map(|path| paths.get(path.as_str()).copied())
}

enum Scan {
    None,
    Kept(Kept),
    Candidate(Candidate),
}

fn scan_module(bundle: &BundleOutput, paths: &BTreeMap<&str, usize>, index: usize) -> Scan {
    let module = &bundle.modules[index];
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, &module.code);
    if has_error(&parsed.diagnostics) {
        return Scan::None;
    }
    let sem = build_scoping(&parsed.program);
    let mut wholes = whole_module_matches(&parsed.program, &sem.scoping);
    wholes.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.module.cmp(&b.module)));
    wholes.dedup_by(|a, b| a.label == b.label && a.module == b.module);
    let Some(first) = wholes.first().cloned() else {
        return Scan::None;
    };
    let kept = |reason| {
        Scan::Kept(Kept {
            module: module.path.clone(),
            package: first.label.clone(),
            reason,
        })
    };
    if wholes.len() > 1 {
        return kept(KeptReason::Ambiguous);
    }
    let mut requires = Requires::default();
    requires.visit_program(&parsed.program);
    let Some(specifier) = first.specifier.clone() else {
        return kept(KeptReason::Format);
    };
    if requires.esm {
        return kept(KeptReason::Format);
    }
    let Some(shim) = placement(paths, &module.path, &first, &specifier) else {
        return kept(KeptReason::Location);
    };
    let bundler_state =
        requires.wrapper_arguments || MODULE_STATE.iter().any(|name| module.code.contains(name));
    let resolved: Option<Vec<usize>> = requires
        .literal
        .iter()
        .map(|specifier| resolve(paths, &module.path, specifier))
        .collect();
    match (requires.dynamic || bundler_state, resolved) {
        (false, Some(requires)) => Scan::Candidate(Candidate {
            index,
            whole: first,
            specifier,
            requires,
            shim,
        }),
        _ => kept(KeptReason::SideEffects),
    }
}

fn highest(ranges: &Ranges) -> Option<String> {
    ranges
        .iter()
        .map(|(_, high)| high.clone())
        .max_by(|a, b| version_key(a).cmp(&version_key(b)))
}

fn same_package(
    candidates: Vec<Candidate>,
    kept: &mut Vec<Kept>,
    bundle: &BundleOutput,
) -> Vec<Candidate> {
    let labels: BTreeMap<usize, String> = candidates
        .iter()
        .map(|candidate| (candidate.index, candidate.whole.label.clone()))
        .collect();
    let (own, foreign): (Vec<Candidate>, Vec<Candidate>) =
        candidates.into_iter().partition(|candidate| {
            candidate.requires.iter().all(|dep| {
                labels
                    .get(dep)
                    .is_none_or(|label| *label == candidate.whole.label)
            })
        });
    kept.extend(foreign.into_iter().map(|candidate| Kept {
        module: bundle.modules[candidate.index].path.clone(),
        package: candidate.whole.label,
        reason: KeptReason::Dependency,
    }));
    own
}

fn every_installed_file_replaced(settled: &[(Candidate, String)], bundle: &BundleOutput) -> bool {
    let installed: BTreeSet<usize> = settled
        .iter()
        .filter(|(candidate, _)| !candidate.shim)
        .map(|(candidate, _)| candidate.index)
        .collect();
    bundle
        .modules
        .iter()
        .enumerate()
        .all(|(index, module)| !module.path.starts_with(NODE_MODULES) || installed.contains(&index))
}

fn settle(
    mut candidates: Vec<Candidate>,
    kept: &mut Vec<Kept>,
    bundle: &BundleOutput,
) -> Vec<(Candidate, String)> {
    loop {
        let present: BTreeSet<usize> = candidates.iter().map(|candidate| candidate.index).collect();
        let (ready, broken): (Vec<Candidate>, Vec<Candidate>) = candidates
            .into_iter()
            .partition(|candidate| candidate.requires.iter().all(|dep| present.contains(dep)));
        let mut windows: BTreeMap<String, Option<Ranges>> = BTreeMap::new();
        for candidate in &ready {
            let window = windows
                .entry(candidate.whole.label.clone())
                .or_insert_with(|| Some(candidate.whole.ranges.clone()));
            *window = window
                .take()
                .map(|known| intersect_ranges(&known, &candidate.whole.ranges))
                .filter(|ranges| !ranges.is_empty());
        }
        let pinned: BTreeMap<String, String> = windows
            .into_iter()
            .filter_map(|(label, window)| Some((label, highest(&window?)?)))
            .collect();
        let (fits, ambiguous): (Vec<Candidate>, Vec<Candidate>) = ready
            .into_iter()
            .partition(|candidate| pinned.contains_key(&candidate.whole.label));
        let dropped = broken.len() + ambiguous.len();
        let reason_of = |candidate: &Candidate, reason| Kept {
            module: bundle.modules[candidate.index].path.clone(),
            package: candidate.whole.label.clone(),
            reason,
        };
        kept.extend(
            broken
                .iter()
                .map(|candidate| reason_of(candidate, KeptReason::SideEffects)),
        );
        kept.extend(
            ambiguous
                .iter()
                .map(|candidate| reason_of(candidate, KeptReason::Ambiguous)),
        );
        if dropped == 0 {
            return fits
                .into_iter()
                .map(|candidate| {
                    let version = pinned[&candidate.whole.label].clone();
                    (candidate, version)
                })
                .collect();
        }
        candidates = fits;
    }
}

fn shim(label: &str, version: &str, specifier: &str) -> String {
    format!(
        "// {label} {version}: replaced by the package, see package.json\nmodule.exports = require({});\n",
        serde_json::to_string(specifier).unwrap_or_default()
    )
}

pub fn apply(bundle: &mut BundleOutput) -> ImportsReport {
    if BUNDLE_STATE.iter().any(|name| {
        bundle
            .modules
            .iter()
            .any(|module| module.code.contains(name))
    }) {
        return ImportsReport::default();
    }
    let paths: BTreeMap<&str, usize> = bundle
        .modules
        .iter()
        .enumerate()
        .map(|(index, module)| (module.path.as_str(), index))
        .collect();
    let mut kept = Vec::new();
    let mut candidates = Vec::new();
    for index in 0..bundle.modules.len() {
        match scan_module(bundle, &paths, index) {
            Scan::None => {}
            Scan::Kept(found) => kept.push(found),
            Scan::Candidate(candidate) => candidates.push(candidate),
        }
    }
    let candidates = same_package(candidates, &mut kept, bundle);
    let mut settled = settle(candidates, &mut kept, bundle);
    if !every_installed_file_replaced(&settled, bundle) {
        kept.extend(settled.drain(..).map(|(candidate, _)| Kept {
            module: bundle.modules[candidate.index].path.clone(),
            package: candidate.whole.label,
            reason: KeptReason::NodeModules,
        }));
    }
    let mut report = ImportsReport {
        kept,
        ..ImportsReport::default()
    };
    for (candidate, version) in settled {
        let module = &mut bundle.modules[candidate.index];
        module.code = shim(&candidate.whole.label, &version, &candidate.specifier);
        module.map = None;
        report
            .pins
            .insert(candidate.whole.label.clone(), version.clone());
        report.replaced.push(Replaced {
            module: module.path.clone(),
            package: candidate.whole.label,
            version,
            specifier: candidate.specifier,
            shim: candidate.shim,
        });
    }
    report.kept.sort_by(|a, b| a.module.cmp(&b.module));
    report.replaced.sort_by(|a, b| a.module.cmp(&b.module));
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_specifier_resolves_against_the_module_directory() {
        assert_eq!(
            normalize("node_modules/a/lib/x.js", "../y").as_deref(),
            Some("node_modules/a/y")
        );
        assert_eq!(normalize("x.js", "./y.js").as_deref(), Some("y.js"));
        assert_eq!(normalize("x.js", "../y.js"), None);
        assert_eq!(normalize("x.js", "lodash"), None);
        assert_eq!(
            package_path("base64-js/index.js").as_deref(),
            Some("node_modules/base64-js/index.js")
        );
        assert_eq!(package_path("../x"), None);
        assert_eq!(package_path("node:fs"), None);
        assert_eq!(package_path("a//b"), None);
    }

    #[test]
    fn a_module_under_any_node_modules_or_beside_a_nested_copy_gets_no_shim() {
        let modules = [
            "sub/main.js",
            "sub/node_modules/ieee754/index.js",
            "app/lib/vendor.js",
            "app/node_modules/pad/index.js",
            "top.js",
        ];
        let paths: BTreeMap<&str, usize> = modules
            .iter()
            .enumerate()
            .map(|(index, path)| (*path, index))
            .collect();
        assert!(under_node_modules("sub/node_modules/ieee754/index.js"));
        assert!(under_node_modules("node_modules/a/index.js"));
        assert!(!under_node_modules("sub/my_node_modules/a.js"));
        assert!(shadowed(&paths, "app/lib/vendor.js", "pad"));
        assert!(!shadowed(&paths, "app/lib/vendor.js", "ieee754"));
        assert!(!shadowed(&paths, "top.js", "pad"));
        assert!(!shadowed(&paths, "sub/main.js", "pad"));
    }

    fn reads_wrapper_arguments(code: &str) -> bool {
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, code);
        let mut requires = Requires::default();
        requires.visit_program(&parsed.program);
        requires.wrapper_arguments
    }

    #[test]
    fn only_arguments_outside_every_function_reads_the_module_wrapper() {
        assert!(reads_wrapper_arguments(
            "module.exports = arguments.length;"
        ));
        assert!(reads_wrapper_arguments(
            "module.exports = () => arguments[0];"
        ));
        assert!(!reads_wrapper_arguments(
            "module.exports = function () { return arguments.length; };"
        ));
        assert!(!reads_wrapper_arguments(
            "class A { m() { return () => arguments; } }"
        ));
    }

    fn whole(label: &str, module: &str) -> WholeModule {
        WholeModule {
            label: label.to_string(),
            ranges: Vec::new(),
            module: module.to_string(),
            specifier: None,
        }
    }

    #[test]
    fn a_module_is_left_to_npm_only_at_the_path_its_specifier_installs() {
        let row = whole("qs", "lib/formats");
        let specifier = "qs/lib/formats.js";
        let paths = BTreeMap::new();
        let placement = |module, row, specifier| placement(&paths, module, row, specifier);
        assert_eq!(
            placement("node_modules/qs/lib/formats.js", &row, specifier),
            Some(false)
        );
        assert_eq!(
            placement("node_modules/qs/lib/utils.js", &row, specifier),
            None
        );
        assert_eq!(
            placement("node_modules/qs/lib/formats.js", &row, "qs"),
            None
        );
        assert_eq!(placement("vendor/formats.js", &row, specifier), Some(true));
        assert_eq!(
            placement(
                "node_modules/qs/lib/formats.js",
                &whole("qs", "lib/utils"),
                specifier
            ),
            None
        );
    }

    #[test]
    fn the_pinned_version_is_the_highest_the_window_allows() {
        let ranges = vec![
            ("4.17.15".to_string(), "4.17.9".to_string()),
            ("4.17.10".to_string(), "4.17.21".to_string()),
        ];
        assert_eq!(highest(&ranges).as_deref(), Some("4.17.21"));
    }
}
