//! Public API purity check for cs-domain.
//!
//! Parses every source file outside `infrastructure/` and fails when a public
//! item names a polars type (`polars*::…`, `DataFrame`, `LazyFrame`, `Series`)
//! in its signature, fields or aliased type. Items are parsed rather than
//! grepped, so multi-line signatures and public fields are covered (RS-7.5).
//!
//! Usage: cargo run --manifest-path tools/api-purity/Cargo.toml -- cs-domain/src

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Fields, ImplItem, Item, TraitItem, Visibility};

const FORBIDDEN_TYPES: [&str; 3] = ["DataFrame", "LazyFrame", "Series"];
const FORBIDDEN_CRATE_PREFIX: &str = "polars";
const EXCLUDED_DIR: &str = "infrastructure";

#[derive(Debug)]
struct Violation {
    line: usize,
    item: String,
    ty: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {} exposes {}", self.line, self.item, self.ty)
    }
}

/// Collects the forbidden type paths inside whatever it visits.
#[derive(Default)]
struct TypeFinder {
    found: Vec<String>,
}

impl<'ast> Visit<'ast> for TypeFinder {
    fn visit_path(&mut self, path: &'ast syn::Path) {
        let segments: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        let from_polars = segments
            .first()
            .is_some_and(|s| s.starts_with(FORBIDDEN_CRATE_PREFIX));
        let forbidden_name = segments
            .last()
            .is_some_and(|s| FORBIDDEN_TYPES.contains(&s.as_str()));
        if from_polars || forbidden_name {
            self.found.push(segments.join("::"));
        }
        syn::visit::visit_path(self, path);
    }
}

fn is_pub(vis: &Visibility) -> bool {
    matches!(vis, Visibility::Public(_))
}

fn is_cfg_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr
                .meta
                .require_list()
                .is_ok_and(|list| list.tokens.to_string().trim() == "test")
    })
}

fn item_attrs(item: &Item) -> &[syn::Attribute] {
    match item {
        Item::Const(i) => &i.attrs,
        Item::Enum(i) => &i.attrs,
        Item::Fn(i) => &i.attrs,
        Item::Impl(i) => &i.attrs,
        Item::Mod(i) => &i.attrs,
        Item::Static(i) => &i.attrs,
        Item::Struct(i) => &i.attrs,
        Item::Trait(i) => &i.attrs,
        Item::Type(i) => &i.attrs,
        _ => &[],
    }
}

struct Checker {
    violations: Vec<Violation>,
}

impl Checker {
    fn check<T: Spanned>(&mut self, item: String, node: &T, visit: impl FnOnce(&mut TypeFinder)) {
        let mut finder = TypeFinder::default();
        visit(&mut finder);
        let line = node.span().start().line;
        for ty in finder.found {
            self.violations.push(Violation {
                line,
                item: item.clone(),
                ty,
            });
        }
    }

    fn check_fields(&mut self, owner: &str, fields: &Fields, only_pub: bool) {
        for (i, field) in fields.iter().enumerate() {
            if only_pub && !is_pub(&field.vis) {
                continue;
            }
            let name = field
                .ident
                .as_ref()
                .map_or_else(|| i.to_string(), |ident| ident.to_string());
            self.check(format!("field {owner}.{name}"), field, |f| f.visit_type(&field.ty));
        }
    }

    fn check_items(&mut self, items: &[Item]) {
        for item in items {
            if is_cfg_test(item_attrs(item)) {
                continue;
            }
            match item {
                Item::Fn(f) if is_pub(&f.vis) => {
                    self.check(format!("fn {}", f.sig.ident), f, |v| v.visit_signature(&f.sig))
                }
                Item::Struct(s) if is_pub(&s.vis) => {
                    self.check_fields(&s.ident.to_string(), &s.fields, true)
                }
                Item::Enum(e) if is_pub(&e.vis) => {
                    for variant in &e.variants {
                        let owner = format!("{}::{}", e.ident, variant.ident);
                        self.check_fields(&owner, &variant.fields, false);
                    }
                }
                Item::Type(t) if is_pub(&t.vis) => {
                    self.check(format!("type {}", t.ident), t, |v| v.visit_type(&t.ty))
                }
                Item::Const(c) if is_pub(&c.vis) => {
                    self.check(format!("const {}", c.ident), c, |v| v.visit_type(&c.ty))
                }
                Item::Static(s) if is_pub(&s.vis) => {
                    self.check(format!("static {}", s.ident), s, |v| v.visit_type(&s.ty))
                }
                Item::Trait(t) if is_pub(&t.vis) => {
                    for trait_item in &t.items {
                        if let TraitItem::Fn(m) = trait_item {
                            let name = format!("trait method {}::{}", t.ident, m.sig.ident);
                            self.check(name, m, |v| v.visit_signature(&m.sig));
                        }
                    }
                }
                // Inherent impls only: a trait impl's signatures are the trait's.
                Item::Impl(i) if i.trait_.is_none() => {
                    for impl_item in &i.items {
                        if let ImplItem::Fn(m) = impl_item {
                            if is_pub(&m.vis) && !is_cfg_test(&m.attrs) {
                                let name = format!("method {}", m.sig.ident);
                                self.check(name, m, |v| v.visit_signature(&m.sig));
                            }
                        }
                    }
                }
                Item::Mod(m) => {
                    if let Some((_, items)) = &m.content {
                        self.check_items(items);
                    }
                }
                _ => {}
            }
        }
    }
}

fn violations_in(source: &str) -> syn::Result<Vec<Violation>> {
    let file = syn::parse_file(source)?;
    let mut checker = Checker {
        violations: Vec::new(),
    };
    checker.check_items(&file.items);
    Ok(checker.violations)
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != EXCLUDED_DIR) {
                rust_files(&path, out)?;
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let Some(root) = std::env::args().nth(1).map(PathBuf::from) else {
        eprintln!("usage: api-purity <crate src dir>");
        return ExitCode::from(2);
    };

    let mut files = Vec::new();
    if let Err(e) = rust_files(&root, &mut files) {
        eprintln!("cannot read {}: {e}", root.display());
        return ExitCode::from(2);
    }
    files.sort();

    let mut failed = false;
    for path in &files {
        let source = match std::fs::read_to_string(path) {
            Ok(source) => source,
            Err(e) => {
                eprintln!("cannot read {}: {e}", path.display());
                return ExitCode::from(2);
            }
        };
        match violations_in(&source) {
            Ok(found) => {
                for v in found {
                    println!("  FAIL {}:{v}", path.display());
                    failed = true;
                }
            }
            Err(e) => {
                eprintln!("cannot parse {}: {e}", path.display());
                return ExitCode::from(2);
            }
        }
    }

    println!(
        "{} files outside {EXCLUDED_DIR}/ checked: {}",
        files.len(),
        if failed { "FAILED" } else { "clean" }
    );
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flagged(source: &str) -> Vec<String> {
        violations_in(source)
            .unwrap()
            .into_iter()
            .map(|v| format!("{} exposes {}", v.item, v.ty))
            .collect()
    }

    #[test]
    fn multi_line_pub_fn_is_caught() {
        let src = "pub fn load(\n    symbol: &str,\n    chain: DataFrame,\n) -> Result<(), E> { todo!() }";
        assert_eq!(flagged(src), ["fn load exposes DataFrame"]);
    }

    #[test]
    fn pub_field_is_caught_private_field_is_not() {
        let src = "pub struct Snapshot { pub chain: DataFrame, cache: LazyFrame }";
        assert_eq!(flagged(src), ["field Snapshot.chain exposes DataFrame"]);
    }

    #[test]
    fn polars_paths_and_generic_arguments_are_caught() {
        let src = "pub fn frames() -> Vec<polars::prelude::LazyFrame> { todo!() }\n\
                   pub type Columns = Vec<Series>;";
        assert_eq!(
            flagged(src),
            [
                "fn frames exposes polars::prelude::LazyFrame",
                "type Columns exposes Series"
            ]
        );
    }

    #[test]
    fn private_items_trait_impls_and_test_modules_are_ignored() {
        let src = "fn helper(df: DataFrame) {}\n\
                   pub(crate) fn internal(df: DataFrame) {}\n\
                   impl From<DataFrame> for Chain { fn from(df: DataFrame) -> Self { todo!() } }\n\
                   #[cfg(test)] mod tests { pub fn fixture() -> DataFrame { todo!() } }";
        assert!(flagged(src).is_empty());
    }

    #[test]
    fn inherent_pub_methods_enum_fields_and_trait_methods_are_caught() {
        let src = "impl Chain { pub fn frame(&self) -> &DataFrame { todo!() } fn raw(&self) -> DataFrame { todo!() } }\n\
                   pub enum Source { Frame(DataFrame) }\n\
                   pub trait Loader { fn load(&self) -> LazyFrame; }";
        assert_eq!(
            flagged(src),
            [
                "method frame exposes DataFrame",
                "field Source::Frame.0 exposes DataFrame",
                "trait method Loader::load exposes LazyFrame"
            ]
        );
    }
}
