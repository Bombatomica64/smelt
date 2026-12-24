//! Which fields of a program are stored as options, and which are settled.

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::{FileId, Type};

use crate::lower_hir;
use crate::{HirOrigin, Mir, Rvalue, Statement};

/// `source`, lowered to MIR.
fn lowered(source: &str) -> Result<Mir, String> {
    let mut ctx = HirCtx::new();
    to_hir(source, FileId(0), &mut ctx)
        .map_err(|error| format!("HIR lowering failed: {error:?}"))?;
    lower_hir(&ctx.krate).map_err(|errors| format!("MIR lowering failed: {errors:?}"))
}

/// The fields stored as options, as `Class.field` in order.
fn options(source: &str) -> Result<Vec<String>, String> {
    let mir = lowered(source)?;
    let name = |symbol| mir.symbols.get(symbol).unwrap_or("?");
    let mut found: Vec<String> = mir
        .classes
        .iter()
        .flat_map(|class| class.fields.iter().map(move |field| (class.name, field)))
        .filter(|(_, field)| matches!(mir.types.get(field.ty), Some(Type::Optional(..))))
        .map(|(class, field)| format!("{}.{}", name(class), name(field.name)))
        .collect();
    found.sort();
    Ok(found)
}

/// How many fields the struct literal of the constructor of `class` has.
fn literal_fields(source: &str, class: &str) -> Result<usize, String> {
    let mir = lowered(source)?;
    let made = mir.functions.iter().find(|function| {
        matches!(function.origin, HirOrigin::ClassConstructor { class: own, .. }
            if mir.symbols.get(own) == Some(class))
    });
    made.into_iter()
        .flat_map(|function| &function.blocks)
        .flat_map(|block| &block.statements)
        .filter_map(Statement::value)
        .find_map(|value| {
            let Rvalue::Struct { fields, .. } = value else {
                return None;
            };
            Some(fields.len())
        })
        .ok_or_else(|| format!("no literal of {class}"))
}

/// Checks that the fields of `source` stored as options are `wanted`.
fn check_options(source: &str, wanted: &[&str]) -> Result<(), String> {
    let found = options(source)?;
    if found == wanted {
        return Ok(());
    }
    Err(format!("{found:?} and not {wanted:?} in\n{source}"))
}

/// The field a constructor leaves unset is the option, not the one it settles,
/// whichever class is declared first.
#[test]
fn the_unset_field_of_a_cycle_is_the_option() -> Result<(), String> {
    let part = "class Part { constructor(public whole: Whole) {} }";
    let whole = "class Whole { part: Part; constructor() { this.part = new Part(this); } }";
    for source in [format!("{part}\n{whole}"), format!("{whole}\n{part}")] {
        check_options(&source, &["Whole.part"])?;
    }
    Ok(())
}

/// With every field settled, the first field in source order that closes the cycle
/// is the option, and one is enough.
#[test]
fn a_cycle_of_settled_fields_has_one_option() -> Result<(), String> {
    let source = "class A { constructor(public b: B) {} }\n\
                  class B { constructor(public c: C) {} }\n\
                  class C { constructor(public a: A) {} }";
    check_options(source, &["C.a"])
}

/// Two cycles that share a field, and one that shares nothing with them.
#[test]
fn every_cycle_is_broken() -> Result<(), String> {
    let source = "class A { constructor(public b: B) {} }\n\
                  class B { constructor(public a: A, public c: C) {} }\n\
                  class C { constructor(public b: B) {} }\n\
                  class D { constructor(public d: D) {} }";
    check_options(source, &["B.a", "C.b", "D.d"])
}

/// A list, a map, a function and an optional start without a record, so they end a
/// cycle and nothing changes; neither does a class on no cycle.
#[test]
fn a_default_that_ends_stays_as_it_is() -> Result<(), String> {
    let source = "class Tree { items: Tree[] = []; by = new Map<string, Tree>(); leaf!: Leaf; \
                  up: () => Tree = () => this; }\n\
                  class Leaf { n = 1; }";
    check_options(source, &[])
}

/// A subclass's field is an option when the cycle goes through its base, and so is
/// the same field declared again below.
#[test]
fn a_cycle_through_a_base_class() -> Result<(), String> {
    let source = "class Base { other!: Other; }\n\
                  class Sub extends Base { }\n\
                  class Other { constructor(public sub: Sub) {} }";
    check_options(source, &["Base.other"])
}

/// A field every way stores before `this` is used is in the literal; with a store
/// after a use, in a loop or on one way only, the literal stays empty.
#[test]
fn a_settled_field_is_in_the_literal() -> Result<(), String> {
    let class = |body: &str| {
        format!(
            "class Leaf {{ n = 1; }}\n\
             class Tree {{ leaf!: Leaf; constructor(up: boolean) {{ {body} }} look(): void {{}} }}"
        )
    };
    for (body, fields) in [
        ("this.leaf = new Leaf();", 1),
        (
            "if (up) this.leaf = new Leaf(); else this.leaf = new Leaf();",
            1,
        ),
        ("this.leaf = new Leaf(); this.look();", 1),
        ("this.look(); this.leaf = new Leaf();", 0),
        ("if (up) this.leaf = new Leaf();", 0),
        ("const f = () => this; f(); this.leaf = new Leaf();", 0),
    ] {
        let found = literal_fields(&class(body), "Tree")?;
        if found != fields {
            return Err(format!("{found} fields and not {fields} for `{body}`"));
        }
    }
    Ok(())
}
