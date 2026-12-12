//! The swarm checker's signature step: a refactor of a long function must
//! leave its callers alone. Compares one Rust file before and after:
//!
//! - every function the piece names keeps its visibility and signature;
//! - every `pub` item keeps its tokens (a function its visibility and
//!   signature, anything else the whole item);
//! - no `pub` item is added. `pub(crate)`, `pub(super)` and private items
//!   may be added freely: those are the new helpers.
//!
//! Items are keyed by where they sit (inline modules, `impl` and `trait`
//! blocks) and their name. Attributes and doc comments aren't compared,
//! so an added `#[expect(...)]` is not a change.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use quote::ToTokens;
use syn::{ImplItem, Item, TraitItem, Visibility};

/// One item as the comparison sees it.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    public: bool,
    /// Visibility and signature for a function; the item without its
    /// attributes otherwise.
    tokens: String,
}

/// Items by key (`scope::name`); a key can repeat under `#[cfg]`.
type Items = BTreeMap<String, Vec<Entry>>;

/// What changed that shouldn't have, one line each. `before` is `None` for
/// a file the piece added.
pub fn problems(before: Option<&str>, after: &str, functions: &[String]) -> Result<Vec<String>> {
    let after_items = items(after).context("parse the file after")?;
    let before_items = match before {
        Some(text) => items(text).context("parse the file before")?,
        None => Items::new(),
    };
    let mut out = Vec::new();
    for (key, was) in &before_items {
        let name = key.rsplit("::").next().unwrap_or(key);
        let named = functions.iter().any(|f| f == name);
        let kept: Vec<&Entry> = was.iter().filter(|e| e.public || named).collect();
        if kept.is_empty() {
            continue;
        }
        let now: Vec<&Entry> = after_items
            .get(key)
            .map(|v| v.iter().collect())
            .unwrap_or_default();
        for e in kept {
            if !now.contains(&e) {
                out.push(if now.is_empty() {
                    format!("`{key}` is gone")
                } else {
                    format!("`{key}` changed: was `{}`", e.tokens)
                });
            }
        }
    }
    for (key, now) in &after_items {
        let public_now = now.iter().filter(|e| e.public).count();
        let public_before = before_items
            .get(key)
            .map(|v| v.iter().filter(|e| e.public).count())
            .unwrap_or(0);
        if public_now > public_before {
            out.push(format!("`{key}` is a new `pub` item"));
        }
    }
    Ok(out)
}

fn items(text: &str) -> Result<Items> {
    let file = syn::parse_file(text)?;
    let mut private = BTreeSet::new();
    private_types(&file.items, &mut private);
    let mut out = Items::new();
    walk(&file.items, "", &private, &mut out);
    Ok(out)
}

/// Names of the types this file declares without `pub`. A trait impl on one
/// of them is no more public than the type, so its methods aren't new `pub`
/// items.
fn private_types(items: &[Item], out: &mut BTreeSet<String>) {
    for item in items {
        let (ident, vis) = match item {
            Item::Struct(x) => (&x.ident, &x.vis),
            Item::Enum(x) => (&x.ident, &x.vis),
            Item::Type(x) => (&x.ident, &x.vis),
            Item::Mod(m) => {
                if let Some((_, inner)) = &m.content {
                    private_types(inner, out);
                }
                continue;
            }
            _ => continue,
        };
        if !public(vis) {
            out.insert(ident.to_string());
        }
    }
}

/// The last name in an impl's self type: `Foo` for `Foo`, `a::Foo<T>`.
fn self_name(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        _ => None,
    }
}

fn public(vis: &Visibility) -> bool {
    matches!(vis, Visibility::Public(_))
}

fn push(out: &mut Items, scope: &str, name: String, public: bool, tokens: String) {
    let key = if scope.is_empty() {
        name
    } else {
        format!("{scope}::{name}")
    };
    out.entry(key).or_default().push(Entry { public, tokens });
}

/// A function's signature as callers see it: a parameter's `mut` binding
/// is the body's business, so `mut x: T` and `x: T` read the same.
fn sig_text(sig: &syn::Signature) -> String {
    let mut sig = sig.clone();
    for arg in &mut sig.inputs {
        if let syn::FnArg::Typed(t) = arg
            && let syn::Pat::Ident(id) = t.pat.as_mut()
        {
            id.mutability = None;
        }
    }
    sig.to_token_stream().to_string()
}

/// The item's tokens without its attributes.
fn bare<T: Clone + ToTokens>(item: &T, strip: impl FnOnce(&mut T)) -> String {
    let mut item = item.clone();
    strip(&mut item);
    item.to_token_stream().to_string()
}

fn walk(items: &[Item], scope: &str, private: &BTreeSet<String>, out: &mut Items) {
    for item in items {
        match item {
            Item::Fn(f) => push(
                out,
                scope,
                f.sig.ident.to_string(),
                public(&f.vis),
                format!("{} {}", f.vis.to_token_stream(), sig_text(&f.sig)),
            ),
            Item::Mod(m) => {
                if let Some((_, inner)) = &m.content {
                    let s = join(scope, &format!("mod {}", m.ident));
                    walk(inner, &s, private, out);
                }
            }
            Item::Impl(i) => {
                let mut s = String::from("impl ");
                if let Some((_, path, _)) = &i.trait_ {
                    s.push_str(&path.to_token_stream().to_string());
                    s.push_str(" for ");
                }
                s.push_str(&i.self_ty.to_token_stream().to_string());
                let s = join(scope, &s);
                // A trait impl's methods are as public as the trait, unless
                // the type is one of this file's private ones.
                let in_trait = i.trait_.is_some()
                    && !self_name(&i.self_ty).is_some_and(|n| private.contains(&n));
                for ii in &i.items {
                    if let ImplItem::Fn(f) = ii {
                        push(
                            out,
                            &s,
                            f.sig.ident.to_string(),
                            public(&f.vis) || in_trait,
                            format!("{} {}", f.vis.to_token_stream(), sig_text(&f.sig)),
                        );
                    }
                }
            }
            Item::Trait(t) => {
                let s = join(scope, &format!("trait {}", t.ident));
                for ti in &t.items {
                    if let TraitItem::Fn(f) = ti {
                        push(
                            out,
                            &s,
                            f.sig.ident.to_string(),
                            public(&t.vis),
                            sig_text(&f.sig).to_string(),
                        );
                    }
                }
            }
            Item::Struct(x) => push(
                out,
                scope,
                format!("struct {}", x.ident),
                public(&x.vis),
                bare(x, |x| {
                    x.attrs.clear();
                    for f in x.fields.iter_mut() {
                        f.attrs.clear();
                    }
                }),
            ),
            Item::Enum(x) => push(
                out,
                scope,
                format!("enum {}", x.ident),
                public(&x.vis),
                bare(x, |x| {
                    x.attrs.clear();
                    for v in &mut x.variants {
                        v.attrs.clear();
                        for f in v.fields.iter_mut() {
                            f.attrs.clear();
                        }
                    }
                }),
            ),
            Item::Type(x) => push(
                out,
                scope,
                format!("type {}", x.ident),
                public(&x.vis),
                bare(x, |x| x.attrs.clear()),
            ),
            Item::Const(x) => push(
                out,
                scope,
                format!("const {}", x.ident),
                public(&x.vis),
                format!("{}: {}", x.ident, x.ty.to_token_stream()),
            ),
            Item::Static(x) => push(
                out,
                scope,
                format!("static {}", x.ident),
                public(&x.vis),
                format!("{}: {}", x.ident, x.ty.to_token_stream()),
            ),
            _ => {}
        }
    }
}

fn join(scope: &str, s: &str) -> String {
    if scope.is_empty() {
        s.to_string()
    } else {
        format!("{scope}::{s}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEFORE: &str = r#"
pub struct S { pub a: u8 }
impl S {
    /// Long.
    pub fn long(&self, x: u8) -> u8 { let y = x; y + self.a }
    fn private_long(&self) {}
}
fn helper_kept(a: u8) -> u8 { a }
"#;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_split_that_only_adds_private_helpers_passes() {
        let after = r#"
pub struct S { pub a: u8 }
impl S {
    #[expect(clippy::too_many_lines, reason = "a table")]
    pub fn long(&self, x: u8) -> u8 { step(x) + self.a }
    fn private_long(&self) { self.part() }
    fn part(&self) {}
    pub(crate) fn shared(&self) {}
}
fn step(x: u8) -> u8 { x }
fn helper_kept(a: u8, b: u8) -> u8 { a + b }
"#;
        let p = problems(Some(BEFORE), after, &names(&["long", "private_long"])).unwrap();
        assert!(p.is_empty(), "{p:?}");
    }

    #[test]
    fn changed_signatures_and_new_pub_items_are_reported() {
        let cases = [
            // (after, functions named, what the report must mention)
            (
                BEFORE.replace("fn private_long(&self)", "fn private_long(&self, n: u8)"),
                vec!["private_long"],
                "impl S::private_long` changed",
            ),
            (
                BEFORE.replace(
                    "pub fn long(&self, x: u8)",
                    "pub(crate) fn long(&self, x: u8)",
                ),
                vec![],
                "impl S::long` changed",
            ),
            (
                BEFORE.replace("pub a: u8", "pub a: u16"),
                vec![],
                "struct S` changed",
            ),
            (
                format!("{BEFORE}\npub fn exported() {{}}\n"),
                vec![],
                "`exported` is a new `pub` item",
            ),
            (
                BEFORE.replace("    fn private_long(&self) {}\n", ""),
                vec!["private_long"],
                "impl S::private_long` is gone",
            ),
        ];
        for (after, fns, want) in cases {
            let p = problems(Some(BEFORE), &after, &names(&fns)).unwrap();
            assert!(
                p.iter().any(|l| l.contains(want)),
                "want {want:?} in {p:?} for:\n{after}"
            );
        }
    }

    #[test]
    fn a_private_helper_not_named_may_change() {
        let after = BEFORE.replace("fn helper_kept(a: u8)", "fn helper_kept(a: u16)");
        let p = problems(Some(BEFORE), &after, &names(&["long"])).unwrap();
        assert!(p.is_empty(), "{p:?}");
    }

    #[test]
    fn a_new_file_may_hold_crate_visible_helpers_but_no_pub_items() {
        let ok = problems(None, "pub(crate) fn h() {}\nfn g() {}\n", &[]).unwrap();
        assert!(ok.is_empty(), "{ok:?}");
        let bad = problems(None, "pub fn h() {}\n", &[]).unwrap();
        assert_eq!(bad, vec!["`h` is a new `pub` item".to_string()]);
    }

    #[test]
    fn a_dropped_mut_binding_is_not_a_signature_change() {
        let before = "pub(crate) async fn open(a: u8, mut choice: String) -> u8 { a }";
        let after = "pub(crate) async fn open(a: u8, choice: String) -> u8 { a }";
        let p = problems(Some(before), after, &["open".to_string()]).unwrap();
        assert!(p.is_empty(), "{p:?}");
    }

    #[test]
    fn a_trait_impl_on_a_private_type_is_not_a_new_pub_item() {
        let before = "fn run() {}";
        let after = "fn run() {}\nstruct Banners { a: bool }\n\
                     impl Default for Banners { fn default() -> Self { Self { a: true } } }\n\
                     pub struct Open;\n\
                     impl Default for Open { fn default() -> Self { Open } }";
        let p = problems(Some(before), after, &[]).unwrap();
        assert_eq!(
            p,
            vec![
                "`impl Default for Open::default` is a new `pub` item",
                "`struct Open` is a new `pub` item",
            ]
        );
    }
}
