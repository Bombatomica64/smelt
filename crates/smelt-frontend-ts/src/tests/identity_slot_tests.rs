//! Value reads of module-level objects, object namespaces and switches the
//! literal-label `Match` cannot express.
//!
//! - A module object read as a VALUE is one allocation: every read is a
//!   `GlobalGet` of the same slot (`lowering::module_init::identity_slots`).
//! - An object namespace of methods read as a value is a dictionary of its
//!   members, typed when they share a type.
//! - A `switch` over an erased discriminant, or with a label that is no
//!   literal, is a chain of `===` tests, never a `Match` on literal labels.

use super::*;

/// The `GlobalGet` items a function body reads.
fn global_reads(body: &smelt_hir::Body) -> Vec<smelt_hir::ItemId> {
    body.exprs
        .iter()
        .filter_map(|expr| match expr.kind {
            ExprKind::GlobalGet { item } => Some(item),
            _ => None,
        })
        .collect()
}

#[test]
fn module_object_value_reads_share_one_slot() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const defaults = { weekStartsOn: 0, locale: "en" };
let current: { weekStartsOn: number; locale: string } | undefined = undefined;

export function remember(): void {
  current = defaults;
}

export function same(): boolean {
  return current === defaults;
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let remember = global_reads(function_body(
        &ctx,
        named_function_item(&ctx, module, "remember")?,
    )?);
    let same = global_reads(function_body(
        &ctx,
        named_function_item(&ctx, module, "same")?,
    )?);
    let shared = remember.iter().find(|item| same.contains(item));
    ensure!(
        shared.is_some(),
        "both functions should read `defaults` through one slot, got {remember:?} and {same:?}",
    );
    Ok(())
}

#[test]
fn uniform_object_namespace_value_is_a_typed_dict() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
export const formatters = {
  y(value: number): string { return String(value); },
  M(value: number): string { return String(value + 1); },
};

export function pick(token: string): ((value: number) => string) | undefined {
  return formatters[token as keyof typeof formatters];
}
"),
        &mut ctx,
    )?;
    let typed_dict = ctx.krate.bodies.iter().flat_map(|body| body.exprs.iter()).any(|expr| {
        matches!(expr.kind, ExprKind::DictLit(_))
            && matches!(
                ctx.krate.types.get(expr.ty),
                Some(Type::Dict(_, value)) if matches!(ctx.krate.types.get(*value), Some(Type::Function(_)))
            )
    });
    ensure!(
        typed_dict,
        "the namespace value should be a Dict<String, Function>"
    );
    Ok(())
}

#[test]
fn switch_over_erased_discriminant_is_an_equality_chain() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
export function erased(value: unknown): number {
  switch (value) {
    case "a": return 1;
    case undefined: return 2;
    default: return 3;
  }
}

export function text(value: string): number {
  switch (value) {
    case "a": return 1;
    default: return 3;
  }
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let has_match = |name: &str| -> Result<bool, String> {
        let body = function_body(&ctx, named_function_item(&ctx, module, name)?)?;
        Ok(body
            .stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::Match { .. })))
    };
    ensure!(
        !has_match("erased")?,
        "an erased discriminant should not lower to a label Match"
    );
    ensure!(
        has_match("text")?,
        "a string discriminant with literal labels keeps its Match"
    );
    Ok(())
}

/// The `RegExp` constructions a function body evaluates itself.
fn regexp_constructions(ctx: &HirCtx, body: &smelt_hir::Body) -> usize {
    body.exprs
        .iter()
        .filter(|expr| {
            matches!(&expr.kind, ExprKind::New { class, .. }
                if ctx.krate.symbols.get(*class) == Some("RegExp"))
        })
        .count()
}

#[test]
fn module_set_and_stateless_regex_literal_read_slots() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const SEPARATORS = new Set(["-", "_"]);
const PATTERN = /a/g;

export function separator(ch: string): boolean {
  return SEPARATORS.has(ch) || /[A-Z]/u.test(ch);
}

export function counted(text: string): boolean {
  return PATTERN.test(text);
}

export function fresh(text: string): boolean {
  return /a/g.test(text);
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let separator = function_body(&ctx, named_function_item(&ctx, module, "separator")?)?;
    let slots: std::collections::HashSet<_> = global_reads(separator).into_iter().collect();
    ensure!(
        slots.len() == 2,
        "the set and the stateless literal should each read their own slot, got {slots:?}",
    );
    ensure!(
        !separator
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::SetLit(_))),
        "`separator` should not rebuild the set",
    );
    ensure!(
        regexp_constructions(&ctx, separator) == 0,
        "`separator` should not construct a RegExp",
    );
    let counted = function_body(&ctx, named_function_item(&ctx, module, "counted")?)?;
    ensure!(
        global_reads(counted).len() == 1 && regexp_constructions(&ctx, counted) == 0,
        "`PATTERN` should be read through its slot, `lastIndex` shared",
    );
    // A `/g` literal carries `lastIndex` state: each evaluation is its own object.
    let fresh = function_body(&ctx, named_function_item(&ctx, module, "fresh")?)?;
    ensure!(
        global_reads(fresh).is_empty() && regexp_constructions(&ctx, fresh) == 1,
        "a `/g` literal must stay a fresh RegExp per evaluation",
    );
    Ok(())
}

/// The names of the module slots `source` declares, and whether `read` reads
/// one.
fn slots_and_read(source: &str) -> Result<(Vec<String>, bool), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(source, &mut ctx)?;
    let slots = ctx
        .krate
        .items
        .iter()
        .filter_map(|item| {
            if let Item::MutableGlobal(global) = item {
                Some(global.name)
            } else {
                None
            }
        })
        .map(|name| ctx.krate.symbols.get(name).unwrap_or_default().to_owned())
        .collect();
    let module = module(&ctx, module_id)?;
    let read = function_body(&ctx, named_function_item(&ctx, module, "read")?)?;
    Ok((slots, !global_reads(read).is_empty()))
}

/// A module constant with literals, an object, a list of objects and a list
/// of numbers, read by `read` and by the module body.
fn nested_constant(read: &str) -> String {
    format!(
        r"
interface Leaf {{ n: number }}
interface Conf {{ width: number; leaf: Leaf; leaves: Leaf[]; sizes: number[] }}
const conf: Conf = {{ width: 3, leaf: {{ n: 1 }}, leaves: [{{ n: 2 }}], sizes: [4, 5] }};
export function read(key: number): unknown {{ {read} }}
console.log(conf.width);
"
    )
}

#[test]
fn a_read_that_reaches_an_inner_object_shares_the_declared_one() -> Result<(), String> {
    // Each hands out an object inside `conf`: the module body and `read` have
    // to name one slot, the declaration's (not a `smelt_identity` copy).
    for read in [
        "return conf.leaf;",
        "return conf.leaves[0];",
        "return conf.leaves[key];",
        "return conf.sizes;",
        "const { leaf } = conf; return leaf;",
        "const { leaves: [first] } = conf; return first;",
        "return { ...conf };",
        "return [...conf.leaves];",
        "for (const leaf of conf.leaves) { return leaf; } return 0;",
        "return conf.leaves.find((leaf) => leaf.n === key);",
    ] {
        let (slots, reads) = slots_and_read(&nested_constant(read))?;
        ensure!(
            slots == ["conf"] && reads,
            "`{read}`: {slots:?} slots, read: {reads}"
        );
    }
    Ok(())
}

#[test]
fn a_constant_read_for_its_primitives_stays_folded() -> Result<(), String> {
    let (slots, reads) = slots_and_read(&nested_constant("return conf.width;"))?;
    ensure!(slots.is_empty() && !reads, "{slots:?} slots, read: {reads}");
    Ok(())
}

#[test]
fn a_literal_some_code_can_change_is_read_from_the_slot() -> Result<(), String> {
    // `leaf` puts the constant in a slot. `width` still folds beside it, but
    // only while no write reaches it. The writes through an alias, a call that
    // receives the object and `Object.assign` are found by the program-wide
    // analysis: the `const_object_folding` parity fixture covers them.
    let constant = |change: &str| {
        format!(
            r"
interface Conf {{ width?: number; leaf: {{ n: number }} }}
const conf: Conf = {{ width: 3, leaf: {{ n: 1 }} }};
export function leaf(): {{ n: number }} {{ return conf.leaf; }}
export function read(): number | undefined {{ return conf.width; }}
function grow(target: Conf): void {{ target.width = 8; }}
{change}
"
        )
    };
    let (slots, reads) = slots_and_read(&constant("grow({ leaf: conf.leaf });"))?;
    ensure!(
        slots == ["conf"] && !reads,
        "unchanged: {slots:?} slots, read: {reads}"
    );
    for change in ["conf.width = 4;", "delete conf.width;"] {
        let changed = slots_and_read(&constant(change))?;
        ensure!(
            changed == (vec!["conf".to_owned()], true),
            "`{change}`: {changed:?}"
        );
    }
    Ok(())
}
