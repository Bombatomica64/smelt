//! TypeScript lowering regression tests for Map and Set methods, generators,
//! control flow, tuple and negative bracket indexing, interface conformance, and
//! Vitest suite lowering (`describe` / `test` titles, `expect` matchers).

use super::*;

#[test]
fn lowers_set_mutation_methods() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
let values: Set<number> = new Set([1, 2]);
const same = values.add(3);
const deleted = values.delete(2);
values.clear();
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::SetAdd { .. })),
        "expected Set.add lowering",
    );
    ensure!(
        body.exprs.iter().any(|expr| {
            matches!(
                expr.kind,
                ExprKind::SetRemove {
                    op: SetRemoveOp::Delete,
                    ..
                }
            )
        }),
        "expected Set.delete lowering",
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::SetClear { .. })),
        "expected Set.clear lowering",
    );
    Ok(())
}

#[test]
fn lowers_map_and_set_size_properties() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const values: Set<number> = new Set([1, 2]);
const mapping: Map<string, number> = new Map();
const setSize = values.size;
const mapSize = mapping.size;
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure_eq!(
        body.exprs
            .iter()
            .filter(|expr| matches!(expr.kind, ExprKind::Len { .. }))
            .count(),
        2,
    );
    Ok(())
}

#[test]
fn lowers_map_and_set_projection_methods() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const values: Set<number> = new Set([1, 2]);
const valueKeys = values.keys();
const valueList = values.values();
const valueEntries = values.entries();
const mapping: Map<string, number> = new Map();
const mapKeys = mapping.keys();
const mapValues = mapping.values();
const mapEntries = mapping.entries();
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    // Requirement changed: `keys()`/`values()`/`entries()` used to lower to
    // projections producing ARRAYS (`DictProjection`/`SetProjection` typed as
    // lists), which JavaScript's are not. They are live, single-pass
    // iterators (`JSON.stringify(map.keys())` is `{}`, a second spread of the
    // same iterator is empty, and an entry added later is seen), so each now
    // lowers to a `CollectionIterator` typed as a synchronous generator of the
    // same element type. Behaviour is pinned by the `collection_iterators`
    // Node-parity fixture.
    let iterators = body
        .exprs
        .iter()
        .filter_map(|expr| match expr.kind {
            ExprKind::CollectionIterator { op, set, .. } => Some((op, set, expr.ty)),
            _ => None,
        })
        .collect::<Vec<_>>();
    ensure_eq!(iterators.len(), 6);
    ensure_eq!(iterators.iter().filter(|(_, set, _)| *set).count(), 3);
    ensure!(
        iterators.iter().all(|(_, _, ty)| matches!(
            ctx.krate.types.get(*ty),
            Some(Type::Generator {
                is_async: false,
                ..
            })
        )),
        "every collection iterator is typed as a synchronous generator"
    );
    ensure_eq!(
        iterators
            .iter()
            .filter(|(op, _, _)| matches!(op, DictProjectionOp::Entries))
            .count(),
        2,
    );
    Ok(())
}

#[test]
fn lowers_map_constructor_has_and_get_methods() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const mapping: Map<string, number> = new Map();
const literal = new Map([["a", 1], ["b", 2]]);
const has = mapping.has("a");
const value = mapping.get("a");
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    let dict_lit_entries = body
        .exprs
        .iter()
        .filter_map(|expr| match &expr.kind {
            ExprKind::DictLit(entries) => Some(entries.len()),
            _ => None,
        })
        .collect::<Vec<_>>();
    ensure!(
        dict_lit_entries.contains(&0) && dict_lit_entries.contains(&2),
        "Map constructors did not lower to expected DictLit entries"
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictContainsKey { .. })),
        "Map.has did not lower to DictContainsKey"
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictGet { .. })),
        "Map.get did not lower to DictGet"
    );
    Ok(())
}

#[test]
fn lowers_untyped_map_has_with_string_key() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
class Container {
  private serviceMap = new Map();

  get(name: string) {
    if (this.serviceMap.has(name)) {
      return this.serviceMap.get(name);
    }
    this.serviceMap.set(name, {});
    return this.serviceMap.get(name);
  }
}
"),
        &mut ctx,
    )?;
    ensure_signature(&ctx, "new", "new() -> Container")?;
    ensure_exprs!(&ctx, DictContainsKey, DictGet, DictSet);
    Ok(())
}

#[test]
fn lowers_map_mutation_methods() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
let mapping: Map<string, number> = new Map();
const same = mapping.set("a", 1);
const deleted = mapping.delete("a");
mapping.clear();
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictSet { .. })),
        "expected Map.set lowering",
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictRemoveKey { .. })),
        "expected Map.delete lowering",
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::DictClear { .. })),
        "expected Map.clear lowering",
    );
    Ok(())
}

#[test]
fn lowers_string_split_method() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const word = "a,b,c";
const parts = word.split(",");
const limited = word.split(",", 2);
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::StringSplit { .. }))
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::StringSplit { limit: Some(_), .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn preserves_regexp_separator_from_static_object_for_string_split() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function parts(value: string) {
  return value.split(patterns.separator);
}
const patterns = { separator: /[T ]/i };
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = named_function_item(&ctx, module, "parts")
        .and_then(|function| function_body(&ctx, function))?;
    let split_separator = body.exprs.iter().find_map(|expr| match &expr.kind {
        ExprKind::StringSplit { separator, .. } => Some(*separator),
        _ => None,
    });
    let separator = split_separator.ok_or_else(|| "expected StringSplit expression".to_owned())?;
    let separator_ty = body
        .exprs
        .get(usize::try_from(separator.0).map_err(|error| error.to_string())?)
        .ok_or_else(|| "missing split separator expression".to_owned())?
        .ty;
    ensure!(
        matches!(
            ctx.krate.types.get(separator_ty),
            Some(Type::Class { name, .. })
                if ctx.krate.symbols.get(*name).is_some_and(|name| name == "RegExp")
        ),
        "expected object-held regex separator to retain RegExp type"
    );
    Ok(())
}

#[test]
fn rejects_unknown_identifier() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(ts!("console.log(x);"), &mut ctx)?;
    assert_unsupported_ts(&errors, "unresolved identifier")
}

#[test]
fn formats_compact_hir() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!("let count = 42;
console.log(count);
"),
        &mut ctx,
    )?;

    let output = smelt_hir::format_compact(&ctx.krate, &[("sample.ts".to_owned(), module_id)]);

    ensure_eq!(
        output,
        "module sample.ts (ModuleId(0))\n  body BodyId(0)\n  locals\n    %0 let count: Float\n  exprs\n    #0: Float = 42.0\n    #1: Float = %0\n    #2: None = @0(console_log)\n    #3: None = call #2(#1)\n  stmts\n    s0: let %0: Float = #0\n    s1: #3\n\ninterned types\n  t0 = Float\n  t1 = None\n"
    );
    Ok(())
}

#[test]
fn normalizes_camel_case() -> Result<(), String> {
    ensure_eq!(camel_to_snake("myFunction"), "my_function");
    ensure_eq!(camel_to_snake("URLParser"), "url_parser");
    ensure_eq!(camel_to_snake("IPAddr"), "ip_addr");
    ensure_eq!(camel_to_snake("_internal"), "_internal");
    Ok(())
}

#[test]
fn lowers_function_declaration_and_direct_call() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!("function add(a: number, b: number): number {
  return a + b;
}
const result = add(2, 3);
console.log(result);
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;

    ensure_eq!(module.items.len(), 1);
    ensure_eq!(ctx.krate.items.len(), 2);
    ensure_eq!(ctx.krate.bodies.len(), 2);
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_generator_yields_as_resumable_suspension_points() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function* values(limit: number): Generator<number> {
  for (let i = 0; i < limit; i += 1) {
    yield i;
  }
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure_eq!(module.items.len(), 1);
    let function = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(function) if ctx.krate.symbols.get(function.name) == Some("values") => {
                Some(function)
            }
            _ => None,
        })
        .ok_or_else(|| "missing generator function".to_owned())?;
    let body = function_body(&ctx, function)?;
    ensure!(body.is_generator());
    ensure!(matches!(
        ctx.krate.types.get(function.return_ty),
        Some(Type::Generator {
            is_async: false,
            ..
        })
    ));
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::GeneratorYield { .. })),
        "yield should remain a resumable suspension point"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// A `for...of` over a synchronous generator drains it through the resume
/// protocol rather than the index-based loop lowering, which only supports
/// arrays, strings, and records. Regression for PR #178's generator emission:
/// `for (const v of gen())` previously failed with "index access is only
/// lowered for arrays, strings, and records".
#[test]
fn lowers_for_of_over_sync_generator_via_resume_protocol() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
function* values(limit: number): Generator<number> {
  for (let i = 0; i < limit; i += 1) {
    yield i;
  }
}

function total(): number {
  let sum = 0;
  for (const v of values(5)) {
    sum += v;
  }
  return sum;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    ensure_eq!(module.items.len(), 2);
    let function = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(function) if ctx.krate.symbols.get(function.name) == Some("total") => {
                Some(function)
            }
            _ => None,
        })
        .ok_or_else(|| "missing total function".to_owned())?;
    let body = function_body(&ctx, function)?;
    // The loop must not lower to an index-based `Stmt::For` over the generator;
    // instead it resumes the generator and reads its yielded values.
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::GeneratorNext { .. })),
        "for-of over a generator should resume it via GeneratorNext"
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::GeneratorDone { .. })),
        "for-of over a generator should test completion via GeneratorDone"
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::GeneratorValue { .. })),
        "for-of over a generator should read yielded values via GeneratorValue"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// Async generators carry generator return annotations rather than
/// `Promise<T>`, while still using Smelt's async state-machine metadata.
#[test]
fn lowers_free_async_generator_declaration() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
async function* values(): AsyncGenerator<number, void> {
  yield 1;
}
"),
        &mut ctx,
    )?;
    let function = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(function) if ctx.krate.symbols.get(function.name) == Some("values") => {
                Some(function)
            }
            _ => None,
        })
        .ok_or_else(|| "missing free async generator".to_owned())?;
    let body = function_body(&ctx, function)?;
    ensure!(body.async_state_machine().is_some());
    ensure!(body.is_generator());
    ensure!(matches!(
        ctx.krate.types.get(function.return_ty),
        Some(Type::Generator { is_async: true, .. })
    ));
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::GeneratorYield { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// Captures referenced only through a nested function-expression generator
/// must propagate through every enclosing closure.
///
/// Corrected expectation: the typed `yield*` used to be one
/// `GeneratorDelegate` op; it is now ECMA-262's step loop whose suspension is
/// `GeneratorYieldDelegated` (forwarding `next(v)`, `throw(e)`, `return(v)`
/// to the delegate, `docs/design/iterator-protocol.md`). The delegation stays
/// typed (`Generator<number, number, unknown>`), which is what this asserts.
#[test]
fn captures_local_helpers_through_nested_generator_arguments() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
function consume(body: () => Generator<number, number, unknown>): Generator<number, number, unknown> {
  return body();
}

function testCase(): Generator<number, number, unknown> {
  const seed = 1;
  function* good(): Generator<number, number, unknown> {
    yield seed;
    return seed;
  }
  function outer(): Generator<number, number, unknown> {
    return consume(function* (): Generator<number, number, unknown> {
      return yield* good();
    });
  }
  return outer();
}
"),
        &mut ctx,
    )?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.is_generator()
                && body
                    .exprs
                    .iter()
                    .any(|expr| matches!(expr.kind, ExprKind::GeneratorYieldDelegated { .. }))
        }),
        "nested generator should retain typed delegation",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// Source `async function*` syntax remains authoritative when overload
/// contextual typing initially presents the synchronous generator overload.
#[test]
fn async_function_expression_delegates_under_overloaded_context() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_checked_ok(
        ts!(r"
function safeTry(body: () => Generator<number, number, unknown>): number;
function safeTry(body: () => AsyncGenerator<number, number, unknown>): Promise<number>;
function safeTry(body: unknown): unknown { return body; }

async function* values(): AsyncGenerator<number, number, unknown> {
  yield 1;
  return 2;
}

const result = safeTry(async function* () {
  return yield* values();
});
"),
        &mut ctx,
    )?;
    ensure!(
        ctx.krate.bodies.iter().any(|body| {
            body.is_generator()
                && body.async_state_machine().is_some()
                && body
                    .exprs
                    .iter()
                    .any(|expr| matches!(expr.kind, ExprKind::GeneratorDelegate { .. }))
        }),
        "async function expression should delegate to the async generator",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// Synchronous generators must not await or delegate an async-only carrier.
#[test]
fn synchronous_generator_rejects_async_delegate() {
    let mut ctx = HirCtx::new();
    let errors = to_hir(
        r"
async function* asyncValues(): AsyncGenerator<number, void, unknown> {
  yield 1;
}
function* syncValues(): Generator<number, void, unknown> {
  yield* asyncValues();
}
",
        FileId(0),
        &mut ctx,
    )
    .expect_err("sync yield* must reject an async generator");
    assert!(errors.iter().any(|error| {
        error
            .message
            .contains("synchronous generator cannot delegate to an AsyncGenerator")
    }));
}

#[test]
fn lowers_if_else_while_and_for_of_to_hir() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!("let count = 0;
if (count < 10) {
  console.log(count);
} else {
  console.log(count);
}
while (count < 10) {
  break;
}
for (let item: number of count) {
  continue;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::If { .. }))
    );
    ensure!(
        body.stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::While { .. }))
    );
    ensure!(
        body.stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::For { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn c_style_for_lowers_update_into_separate_block_not_body() -> Result<(), String> {
    // Regression: a C-style `for (init; test; update)` with a `continue` in the
    // body must NOT append the update to the loop body — otherwise `continue`
    // (which jumps to the loop header) skips the update and spins forever. The
    // update must live in its own block (`WhileUpdateBlock.update`) so MIR can
    // make it the `continue` target.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
for (let i = 0; i < 10; i++) {
  if (i === 3) {
    continue;
  }
  console.log(i);
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    let Some(Stmt::WhileUpdateBlock {
        body: loop_body,
        update,
        ..
    }) = body
        .stmts
        .iter()
        .find(|stmt| matches!(stmt, Stmt::WhileUpdateBlock { .. }))
    else {
        return Err("expected C-style for to lower to WhileUpdateBlock".to_owned());
    };

    let is_assign = |block_id: &smelt_hir::BlockId| -> Result<bool, String> {
        let block = body
            .blocks
            .get(usize::try_from(block_id.0).map_err(|err| err.to_string())?)
            .ok_or_else(|| "expected block".to_owned())?;
        Ok(block.stmts.iter().any(|stmt| {
            usize::try_from(stmt.0)
                .is_ok_and(|index| matches!(body.stmts.get(index), Some(Stmt::Assign { .. })))
        }))
    };

    // The update assignment (`i++` -> `i = i + 1`) must be in the update block,
    // and NOT duplicated into the loop body.
    ensure!(
        is_assign(update)?,
        "update block should contain the loop-update assignment",
    );
    ensure!(
        !is_assign(loop_body)?,
        "loop body must not contain the update assignment (would be skipped by continue)",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_set_for_of_to_projection() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const values: Set<number> = new Set([1, 2]);
let total = 0;
for (let item: number of values) {
  total = total + item;
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    // Requirement changed: a `for...of` over a Set iterated a snapshot of its
    // members (`SetProjection` + `Stmt::For`), so a member added during the
    // loop was never visited, which JavaScript's live iteration does. It now
    // walks the set by position below its live size (`CollectionLen`,
    // `CollectionAt`, `Stmt::WhileUpdate`); the `collection_iterators`
    // Node-parity fixture pins the behaviour.
    ensure!(
        body.exprs.iter().any(|expr| matches!(
            expr.kind,
            ExprKind::CollectionAt {
                op: DictProjectionOp::Values,
                set: true,
                ..
            }
        )),
        "expected the set for-of to read members by position",
    );
    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::CollectionLen { set: true, .. }))
    );
    ensure!(
        body.stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::WhileUpdate { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_map_for_of_to_entries_projection() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const mapping: Map<string, number> = new Map([["a", 1], ["b", 2]]);
let last: [string, number] = ["", 0];
for (const entry: [string, number] of mapping) {
  last = entry;
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    // Requirement changed: a `for...of` over a Map iterated a snapshot of its
    // entries (`DictProjection` + `Stmt::For`); it now walks the map's entries
    // by position below its live size, as JavaScript's live iteration does
    // (see `lowers_set_for_of_to_projection`).
    ensure!(
        body.exprs.iter().any(|expr| matches!(
            expr.kind,
            ExprKind::CollectionAt {
                op: DictProjectionOp::Entries,
                set: false,
                ..
            }
        )),
        "expected the Map for-of to read entries by position",
    );
    ensure!(
        body.stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::WhileUpdate { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_destructured_for_of_bindings() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const pairs: [string, number][] = [["a", 1]];
let total: number = 0;
for (const [key, value] of pairs) {
  total = total + value;
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::TupleIndex { .. })),
        "expected destructured for-of binding to lower tuple indexes",
    );
    ensure!(
        body.stmts
            .iter()
            .any(|stmt| matches!(stmt, Stmt::For { .. }))
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_static_tuple_index() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const pair: [string, number] = ["Ada", 1];
const name = pair[0];
const count = pair[1];
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    let indexes = body
        .exprs
        .iter()
        .filter_map(|expr| match expr.kind {
            ExprKind::TupleIndex { index, .. } => Some(index),
            _ => None,
        })
        .collect::<Vec<_>>();
    ensure!(
        indexes == [0, 1],
        "expected static tuple index lowering for both tuple fields"
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_negative_array_bracket_read_to_undefined() -> Result<(), String> {
    // `arr[-1]` is a JavaScript property lookup that never names an element, so
    // it lowers to an honest optional `None` (undefined) instead of rejecting or
    // wrapping like `.at(-1)`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const values: number[] = [1, 2, 3];
const missing = values[-1];
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    let none_index_read = body.exprs.iter().find(|expr| {
        matches!(expr.kind, ExprKind::Literal(Literal::None))
            && matches!(ctx.krate.types.get(expr.ty), Some(Type::Optional(..)))
    });
    ensure!(
        none_index_read.is_some(),
        "expected negative array bracket read to lower to an optional None literal",
    );
    // No element `Index` read should be emitted for the negative access.
    ensure!(
        !body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Index { .. })),
        "negative array bracket read must not emit an element Index access",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_negative_string_bracket_read_to_undefined() -> Result<(), String> {
    // `str[-1]` mirrors the array case: an out-of-range property lookup yields
    // `undefined`, lowered to an optional `None`.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const text = "hello";
const missing = text[-1];
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs.iter().any(|expr| {
            matches!(expr.kind, ExprKind::Literal(Literal::None))
                && matches!(ctx.krate.types.get(expr.ty), Some(Type::Optional(..)))
        }),
        "expected negative string bracket read to lower to an optional None literal",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_negative_tuple_bracket_read_to_undefined() -> Result<(), String> {
    // A negative tuple bracket index is a property lookup too, so it lowers to
    // undefined rather than a `TupleIndex` field access.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const pair: [string, number] = ["Ada", 1];
const missing = pair[-1];
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        body.exprs.iter().any(|expr| {
            matches!(expr.kind, ExprKind::Literal(Literal::None))
                && matches!(ctx.krate.types.get(expr.ty), Some(Type::Optional(..)))
        }),
        "expected negative tuple bracket read to lower to an optional None literal",
    );
    ensure!(
        !body
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::TupleIndex { .. })),
        "negative tuple bracket read must not emit a TupleIndex field access",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_negative_array_bracket_write_as_noop() -> Result<(), String> {
    // `arr[-1] = value` sets a string-keyed property that does not change the
    // array's elements, so the write is a no-op on the collection. The
    // right-hand side is still evaluated (as a discarded expression statement)
    // to preserve its side effects and no element assignment is produced.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r"
const values: number[] = [1, 2, 3];
values[-1] = 99;
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    ensure!(
        !body.stmts.iter().any(|stmt| matches!(
            stmt,
            Stmt::Assign { target, .. }
                if usize::try_from(target.0)
                    .ok()
                    .and_then(|index| body.exprs.get(index))
                    .is_some_and(|expr| matches!(expr.kind, ExprKind::Index { .. }))
        )),
        "negative array bracket write must not emit an element assignment",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn rejects_dynamic_tuple_index() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(
        ts!(r#"
const pair: [string, number] = ["Ada", 1];
const index = 1;
const value = pair[index];
"#),
        &mut ctx,
    )?;

    assert_unsupported_ts(
        &errors,
        "tuple indexing requires a static non-negative integer index",
    )
}

#[test]
fn lowers_try_catch_finally_to_hir() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!("try {
  throw 'x';
} catch (error) {
  console.log(error);
} finally {
  console.log('done');
}
"),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    let Some(Stmt::TryCatch {
        body: try_body,
        catch_binding: Some(_),
        catch_body: Some(catch_body),
        finally_body: Some(finally_body),
    }) = body
        .stmts
        .iter()
        .find(|stmt| matches!(stmt, Stmt::TryCatch { .. }))
    else {
        return Err("expected try/catch/finally to lower to HIR".to_owned());
    };
    let try_block = body
        .blocks
        .get(
            usize::try_from(try_body.0)
                .map_err(|err| format!("try block id {try_body:?} does not fit in usize: {err}"))?,
        )
        .ok_or_else(|| format!("missing try block {try_body:?}"))?;
    let catch_block =
        body.blocks
            .get(usize::try_from(catch_body.0).map_err(|err| {
                format!("catch block id {catch_body:?} does not fit in usize: {err}")
            })?)
            .ok_or_else(|| format!("missing catch block {catch_body:?}"))?;
    let finally_block = body
        .blocks
        .get(usize::try_from(finally_body.0).map_err(|err| {
            format!("finally block id {finally_body:?} does not fit in usize: {err}")
        })?)
        .ok_or_else(|| format!("missing finally block {finally_body:?}"))?;
    ensure!(try_block.stmts.iter().any(|stmt| {
        usize::try_from(stmt.0)
            .is_ok_and(|stmt_index| matches!(body.stmts.get(stmt_index), Some(Stmt::Throw(_))))
    }));
    ensure!(!catch_block.stmts.is_empty());
    ensure!(!finally_block.stmts.is_empty());
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn rejects_missing_implemented_interface_field() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(
        ts!("interface Named { name: string; }
class User implements Named {
  constructor() {}
}
"),
        &mut ctx,
    )?;
    assert_unsupported_ts(&errors, "field `name`")
}

#[test]
fn rejects_implemented_method_signature_mismatch() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(
        ts!("interface Named { label(prefix: string): string; }
class User implements Named {
  label(prefix: number): string { return \"x\"; }
}
"),
        &mut ctx,
    )?;
    assert_unsupported_ts(&errors, "mismatched signature")
}

/// Return whether the lowered crate contains a test function with the given
/// sanitized Rust name.
fn has_test_named(ctx: &HirCtx, name: &str) -> bool {
    ctx.krate.items.iter().any(|item| {
        matches!(item, Item::Function(function)
            if function.is_test && ctx.krate.symbols.get(function.name) == Some(name))
    })
}

#[test]
fn describe_body_class_declaration_registers_suite_helper_type() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";

describe("pairs", () => {
  class Pair {
    constructor(
      public a: number,
      public b: number,
    ) {}
  }

  it("builds a pair", () => {
    const pair = new Pair(1, 2);
    expect(pair.a).toBe(1);
  });
});
"#),
        &mut ctx,
    )?;
    ensure!(
        ctx.krate
            .items
            .iter()
            .any(|item| matches!(item, Item::Class(class)
            if ctx
                .krate
                .names
                .get(class.name)
                .is_some_and(|name| name.starts_with("Pair")))),
        "a class declared in a describe body should register as a suite-level class",
    );
    ensure!(
        has_test_named(&ctx, "test_pairs_builds_a_pair"),
        "the suite test case should still lower alongside the helper class",
    );
    Ok(())
}

#[test]
fn sibling_describe_classes_keep_distinct_lexical_identities() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";
describe("outer", () => {
  describe("empty", () => {
    class Person { constructor() {} }
    it("constructs", () => { expect(new Person()).toBeInstanceOf(Person); });
  });
  describe("connected", () => {
    class Person {
      name: string;
      friends: Person[] = [];
      self?: Person;
      constructor(name: string) { this.name = name; }
    }
    it("keeps graph", () => {
      const person = new Person("jake");
      person.self = person;
      person.friends = [person];
      expect(person.name).toBe("jake");
    });
  });
});
"#),
        &mut ctx,
    )?;

    let people = ctx
        .krate
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Class(class)
                if ctx
                    .krate
                    .names
                    .get(class.name)
                    .is_some_and(|name| name.starts_with("Person")) =>
            {
                Some(class)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    ensure_eq!(people.len(), 2);
    let [first, second] = people.as_slice() else {
        return Err("expected exactly two suite-local Person classes".to_owned());
    };
    ensure!(
        first.name != second.name,
        "sibling suite-local classes need distinct HIR type symbols",
    );
    ensure_eq!(first.fields.len(), 0);
    ensure!(
        second.fields.iter().any(|field| {
            ctx.krate.symbols.get(field.name) == Some("friends")
                && matches!(ctx.krate.types.get(field.ty), Some(Type::List(_)))
        }),
        "the recursive Person field should retain the second class shape",
    );
    Ok(())
}

#[test]
fn test_title_folds_suite_const_string_interpolation() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";

describe("pull", () => {
  const methodName = "pull";

  it(`\`_.${methodName}\` should work`, () => {
    expect(1).toBe(1);
  });
});
"#),
        &mut ctx,
    )?;
    ensure!(
        has_test_named(&ctx, "test_pull_pull_should_work"),
        "a suite const-string interpolation should fold into the test name",
    );
    Ok(())
}

#[test]
fn test_title_folds_loop_conditional_interpolation() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";

describe("throttle", () => {
  [0, 1].forEach(index => {
    it(`should call${index ? " and reset" : ""}`, () => {
      expect(index).toBe(index);
    });
  });
});
"#),
        &mut ctx,
    )?;
    ensure!(
        has_test_named(&ctx, "test_throttle_case_0_should_call"),
        "the falsy-index iteration should fold the empty conditional branch",
    );
    ensure!(
        has_test_named(&ctx, "test_throttle_case_1_should_call_and_reset"),
        "the truthy-index iteration should fold the non-empty conditional branch",
    );
    Ok(())
}

#[test]
fn test_title_folds_const_array_index_interpolation() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";

describe("findLast", () => {
  const expected = [1, undefined, 3];

  it(`returns \`${expected[1]}\` if missing`, () => {
    expect(1).toBe(1);
  });
});
"#),
        &mut ctx,
    )?;
    ensure!(
        has_test_named(&ctx, "test_findlast_returns_undefined_if_missing"),
        "indexing a const array literal by a literal index should fold into the title",
    );
    Ok(())
}

#[test]
fn expect_to_throw_accepts_erased_callable_value() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    // `makeThrower` resolves to an erased callable here (no concrete function
    // type), as a cross-module helper would; `toThrow` must still lower.
    lower_path_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";
import { makeThrower } from "./makeThrower";

describe("once", () => {
  it("throws", () => {
    const resultFunc = makeThrower();
    expect(resultFunc).toThrow();
  });
});
"#),
        "src/once.spec.ts",
        &mut ctx,
    )?;
    ensure!(
        has_test_named(&ctx, "test_once_throws"),
        "expect(value).toThrow() over an erased callable should lower the test",
    );
    Ok(())
}

#[test]
fn expect_to_contain_accepts_erased_expected_in_collection() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    // `pick(array)` resolves to an erased value; toContain over a concrete list
    // actual must still lower via the runtime containment check.
    lower_path_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";
import { pick } from "./pick";

describe("sample", () => {
  const array = [1, 2, 3, 4, 5];

  it("contains the picked element", () => {
    const actual = pick(array);
    expect(array).toContain(actual);
  });
});
"#),
        "src/sample.spec.ts",
        &mut ctx,
    )?;
    ensure!(
        has_test_named(&ctx, "test_sample_contains_the_picked_element"),
        "expect(collection).toContain(erased) should lower the test",
    );
    Ok(())
}

#[test]
fn expect_to_contain_accepts_erased_actual_collection() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    // `keysIn(value)` resolves to an erased value when the helper's module is
    // not part of this lowering unit; toContain must project the erased actual
    // to an erased list and run the containment check at runtime instead of
    // rejecting the matcher.
    lower_path_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";
import { keysIn } from "./keysIn";

describe("sample", () => {
  it("does not expose buffer keys", () => {
    const actual = keysIn({ a: 1 });
    expect(actual).not.toContain("offset");
  });
});
"#),
        "src/sample.spec.ts",
        &mut ctx,
    )?;
    ensure!(
        has_test_named(&ctx, "test_sample_does_not_expose_buffer_keys"),
        "expect(erased).toContain(value) should lower the test",
    );
    ensure!(
        ctx.krate
            .bodies
            .iter()
            .flat_map(|body| body.exprs.iter())
            .any(|expr| matches!(expr.kind, ExprKind::ListContains { .. })),
        "erased actual should lower to a runtime list containment check",
    );
    Ok(())
}

/// Count the lowered expressions, across every body, that satisfy `pred`.
fn count_exprs(ctx: &HirCtx, pred: impl Fn(&ExprKind) -> bool) -> usize {
    ctx.krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .filter(|expr| pred(&expr.kind))
        .count()
}

/// Regression for the `toContain` dynamic boundary (see
/// `erased_contains_expr`): an `unknown` actual has no static shape, and
/// vitest picks substring vs element search from the LIVE value, so the
/// lowering must read the runtime tag. The same file's statically typed
/// actuals must keep their typed paths — no runtime tag read for them.
#[test]
fn expect_to_contain_on_erased_actual_dispatches_on_runtime_tag() -> Result<(), String> {
    let mut erased_ctx = HirCtx::new();
    lower_path_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";

describe("erased", () => {
  it("contains", () => {
    const value: unknown = "hello world";
    expect(value).toContain("world");
  });
});
"#),
        "src/erased.test.ts",
        &mut erased_ctx,
    )?;
    let is_string_tag = |kind: &ExprKind| {
        matches!(
            kind,
            ExprKind::UnknownIs {
                kind: smelt_hir::UnknownKind::String,
                ..
            }
        )
    };
    let is_array_tag = |kind: &ExprKind| {
        matches!(
            kind,
            ExprKind::UnknownIs {
                kind: smelt_hir::UnknownKind::Array,
                ..
            }
        )
    };
    ensure!(
        count_exprs(&erased_ctx, is_string_tag) == 1 && count_exprs(&erased_ctx, is_array_tag) == 1,
        "an erased toContain actual should dispatch on its string and array runtime tags",
    );
    ensure!(
        count_exprs(&erased_ctx, |kind| matches!(
            kind,
            ExprKind::StringContains { .. }
        )) == 1
            && count_exprs(&erased_ctx, |kind| matches!(
                kind,
                ExprKind::ListContains { .. }
            )) == 1,
        "an erased toContain actual should carry both a substring and an element search",
    );

    let mut typed_ctx = HirCtx::new();
    lower_path_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";

describe("typed", () => {
  it("contains", () => {
    expect("hello world").toContain("world");
    expect(["a", "b"]).toContain("b");
    const headers = new Headers({ "content-type": "text/plain" });
    expect(headers.get("content-type")).toContain("text");
  });
});
"#),
        "src/typed.test.ts",
        &mut typed_ctx,
    )?;
    ensure!(
        count_exprs(&typed_ctx, |kind| matches!(
            kind,
            ExprKind::UnknownIs { .. }
        )) == 0,
        "typed and optional toContain actuals must not read a runtime tag",
    );
    ensure!(
        count_exprs(&typed_ctx, |kind| matches!(
            kind,
            ExprKind::StringContains { .. }
        )) == 2
            && count_exprs(&typed_ctx, |kind| matches!(
                kind,
                ExprKind::ListContains { .. }
            )) == 1,
        "typed toContain actuals keep their typed string/list containment",
    );
    Ok(())
}

/// A class method reached through a getter (`c.req.header(..)`, overloaded)
/// lowers inside a local arrow and a callback exactly as in a function body:
/// the getter read is typed as the getter's return, so the call is a direct
/// `Method` dispatch, never an erased member read.
#[test]
fn getter_reached_class_method_lowers_inside_closures() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r#"
class Req {
  header(name: "a" | "b"): string | undefined;
  header(name: string): string | undefined;
  header(name: string): string | undefined {
    return name;
  }
}

class Ctx {
  #req: Req | undefined;
  get req(): Req {
    this.#req ??= new Req();
    return this.#req;
  }
}

const handler = (c: Ctx) => {
  const value = c.req.header("x") || "";
  return value;
};

export function names(c: Ctx, keys: string[]): string[] {
  return keys.filter((key) => c.req.header(key) !== undefined);
}

export function run(c: Ctx): string {
  return handler(c);
}
"#),
        "src/getter.ts",
        &mut ctx,
    )?;
    let header = ctx.krate.symbols.intern("header");
    ensure!(
        count_exprs(
            &ctx,
            |kind| matches!(kind, ExprKind::Method { method, .. } if *method == header)
        ) >= 2,
        "getter-reached `header` calls should lower to class method dispatch in both closures",
    );
    Ok(())
}

#[test]
fn lowers_new_map_with_declared_union_value_type() -> Result<(), String> {
    // A `Map<K, V>` annotation whose value type is a union should accept
    // heterogeneous `[key, value]` entries: each entry coerces to the declared
    // union value type instead of requiring a single homogeneous value type.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
export function tags(): Map<string, string | number> {
  return new Map<string, string | number>([["a", 1], ["b", "two"]]);
}
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let function = function_item(&ctx, module, 0)?;
    let body = function_body(&ctx, function)?;

    let dict_ty = body
        .exprs
        .iter()
        .find_map(|expr| match &expr.kind {
            ExprKind::DictLit(entries) if entries.len() == 2 => Some(expr.ty),
            _ => None,
        })
        .ok_or("expected a two-entry Map DictLit")?;
    let Some(Type::JsMap(key_ty, value_ty)) = ctx.krate.types.get(dict_ty) else {
        return Err("Map literal type must be a JsMap".to_owned());
    };
    ensure!(
        ctx.krate.types.get(*key_ty) == Some(&Type::String),
        "declared Map key type should stay String",
    );
    ensure!(
        matches!(ctx.krate.types.get(*value_ty), Some(Type::Union(_))),
        "declared Map value type should preserve the union annotation",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_new_map_with_inferred_union_value_type() -> Result<(), String> {
    // Without a `Map<K, V>` annotation, mixed entry value types are widened to
    // the union of the observed types, mirroring array-literal inference rather
    // than being rejected as non-homogeneous.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const mapping = new Map([["a", 1], ["b", "two"]]);
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    let dict_ty = body
        .exprs
        .iter()
        .find_map(|expr| match &expr.kind {
            ExprKind::DictLit(entries) if entries.len() == 2 => Some(expr.ty),
            _ => None,
        })
        .ok_or("expected a two-entry Map DictLit")?;
    let Some(Type::JsMap(key_ty, value_ty)) = ctx.krate.types.get(dict_ty) else {
        return Err("Map literal type must be a JsMap".to_owned());
    };
    ensure!(
        ctx.krate.types.get(*key_ty) == Some(&Type::String),
        "homogeneous string keys should infer a String key type",
    );
    ensure!(
        matches!(
            ctx.krate.types.get(*value_ty),
            Some(Type::Union(_) | Type::Unknown)
        ),
        "mixed entry values should infer a union (or erased) value type",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

#[test]
fn lowers_new_map_with_homogeneous_entries() -> Result<(), String> {
    // Regression: homogeneous entries still infer a single shared value type.
    let mut ctx = HirCtx::new();
    let module_id = lower_ok(
        ts!(r#"
const mapping = new Map([["a", 1], ["b", 2]]);
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let body = module_body(&ctx, module)?;

    let dict_ty = body
        .exprs
        .iter()
        .find_map(|expr| match &expr.kind {
            ExprKind::DictLit(entries) if entries.len() == 2 => Some(expr.ty),
            _ => None,
        })
        .ok_or("expected a two-entry Map DictLit")?;
    let Some(Type::JsMap(key_ty, value_ty)) = ctx.krate.types.get(dict_ty) else {
        return Err("Map literal type must be a JsMap".to_owned());
    };
    ensure!(
        ctx.krate.types.get(*key_ty) == Some(&Type::String),
        "homogeneous string keys should infer a String key type",
    );
    ensure!(
        ctx.krate.types.get(*value_ty) == Some(&Type::Float),
        "homogeneous numeric values should infer a single Float value type",
    );
    ensure!(smelt_hir::validate(&ctx.krate).is_empty());
    Ok(())
}

/// `sample(...)`-style helpers return `T | undefined`, so
/// `expect(collection).toContain(sample(collection))` passes an optional needle
/// whose inner type matches the collection element type. JavaScript containment
/// compares the needle against each element regardless of nullability, so the
/// optional expected is accepted (the emitter guards the `undefined` at runtime)
/// instead of being rejected with "requires a string, array, set, or tuple
/// actual value with a matching expected value". es-toolkit's `sample` spec
/// exercises this over both list and tuple actuals.
#[test]
fn expect_to_contain_accepts_optional_expected_in_collection() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_path_ok(
        ts!(r#"
import { describe, expect, it } from "vitest";

function firstNum(items: number[]): number | undefined {
  if (items.length === 0) {
    return undefined;
  }
  return items[0];
}

describe("sample", () => {
  it("list actual with optional needle", () => {
    const values: number[] = [10, 20, 30];
    const picked = firstNum(values);
    expect(values).toContain(picked);
  });

  it("tuple actual with optional needle", () => {
    const picked = firstNum([1, 2, 3]);
    expect([1, 2, 3]).toContain(picked);
  });
});
"#),
        "src/sample.spec.ts",
        &mut ctx,
    )?;
    ensure!(
        has_test_named(&ctx, "test_sample_list_actual_with_optional_needle"),
        "list toContain with an optional needle should lower the test",
    );
    ensure!(
        has_test_named(&ctx, "test_sample_tuple_actual_with_optional_needle"),
        "tuple toContain with an optional needle should lower the test",
    );
    Ok(())
}

/// `toBeInstanceOf` is the `instanceof` test, so it can fail, and `.not` inverts it.
#[test]
fn to_be_instance_of_asserts_the_instanceof_test() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r#"
import { expect, it } from "vitest";
class Person {}
class Robot {}
it("checks", () => {
  expect(new Person()).toBeInstanceOf(Person);
  expect(new Person()).not.toBeInstanceOf(Robot);
});
"#),
        &mut ctx,
    )?;
    let tests = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| &body.exprs)
        .filter(|expr| matches!(expr.kind, ExprKind::InstanceOf { .. }))
        .count();
    ensure_eq!(tests, 2);
    Ok(())
}

/// An async call's result is a `Promise`. The test keeps the call, which runs in
/// JavaScript too, and the emitter answers it by the type.
#[test]
fn a_future_is_an_instance_of_promise() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(r"
async function run(): Promise<void> {}
export function check(): boolean { return run() instanceof Promise; }
"),
        &mut ctx,
    )?;
    let tests_a_future = ctx.krate.bodies.iter().any(|body| {
        body.exprs.iter().any(|expr| {
            let ExprKind::InstanceOf { value, .. } = expr.kind else {
                return false;
            };
            let operand = usize::try_from(value.0)
                .ok()
                .and_then(|index| body.exprs.get(index));
            let tested = operand.map(|held| held.ty);
            tested.is_some_and(|ty| matches!(ctx.krate.types.get(ty), Some(Type::Future(_))))
        })
    });
    ensure!(tests_a_future);
    Ok(())
}

/// A computed enum member (an initializer that is not a constant expression)
/// is reported as that, not as an unresolved enum name; its folded siblings
/// still read.
#[test]
fn rejects_computed_enum_member_by_cause() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(
        ts!("const s = \"abc\";\nenum E { A = 1, B = s.length }\nconsole.log(E.A, E.B);\n"),
        &mut ctx,
    )?;
    assert_unsupported_ts(&errors, "enum member `E.B` is computed")?;
    if errors
        .iter()
        .any(|error| format!("{error:?}").contains("unresolved identifier"))
    {
        return Err(format!("the enum name must resolve: {errors:?}"));
    }
    Ok(())
}

/// Iterating an instance whose `[Symbol.iterator](): Iterator<T>` returns a
/// hand-written iterator object lowers, by `for-of`, spread and `Array.from`
/// alike, through the adapter generator over the literal's `next`.
///
/// Old requirement (#552): refused ("returns a hand-written iterator"), since
/// only a generator was modelled and anything else iterated the instance
/// itself as one item. New requirement: JavaScript drives the iterator's
/// `next()` until `done` (ECMA-262 `GetIterator`/`IteratorStep`), so the
/// method answers the typed iterator `Iterator<number>` (a
/// `Generator { Float, None, None }`) and every consumer drives the adapter, the
/// carrier `SmeltGenerator::from_protocol` (op `GeneratorFromProtocol`; it was
/// a synthesized generator closure calling only `next()` and `return()`, which
/// dropped the values `next(v)`/`return(v)` send and every `throw(e)`, see
/// `node_parity::iterator_protocol_resume`). The guarantee #552 kept (never iterate the
/// instance itself) holds because the consumer only ever sees the generator;
/// `iterator_protocol_object_literal` pins the behaviour against Node.
#[test]
fn lowers_hand_written_iterator_object() -> Result<(), String> {
    let class = "class C {\n  constructor(private n: number) {}\n  [Symbol.iterator](): Iterator<number> {\n    let n = this.n;\n    return { next: () => (n > 0 ? { value: n--, done: false } : { value: 0, done: true }) };\n  }\n}\n";
    for use_site in [
        "for (const v of new C(3)) console.log(v);\n",
        "console.log([...new C(3)].length);\n",
        "console.log(Array.from(new C(3)).length);\n",
    ] {
        let mut ctx = HirCtx::new();
        let source = format!("{class}{use_site}");
        lower_ok(&source, &mut ctx)?;
        let typed_iterator = ctx.krate.types.all().iter().any(|ty| {
            matches!(
                ty,
                Type::Function(function) if matches!(
                    ctx.krate.types.get(function.return_ty),
                    Some(Type::Generator { is_async: false, yield_ty, return_ty, next_ty })
                        if ctx.krate.types.get(*yield_ty) == Some(&Type::Float)
                            && ctx.krate.types.get(*return_ty).is_some_and(Type::is_bare_absent)
                            && ctx.krate.types.get(*next_ty).is_some_and(Type::is_bare_absent)
                )
            )
        });
        ensure!(
            typed_iterator,
            "`Iterator<number>` should be the typed generator: {use_site}"
        );
        ensure!(
            ctx.krate.bodies.iter().any(|body| body
                .exprs
                .iter()
                .any(|expr| matches!(expr.kind, ExprKind::GeneratorFromProtocol { .. }))),
            "the hand-written iterator should be driven by the protocol carrier: {use_site}",
        );
        ensure!(
            !ctx.krate.types.all().iter().any(|ty| matches!(ty, Type::Class { name, .. } if ctx.krate.names.get(*name).or_else(|| ctx.krate.symbols.get(*name)) == Some("Iterator"))),
            "`Iterator<number>` should not stay an opaque class: {use_site}",
        );
    }
    Ok(())
}

/// A step literal in an `IteratorResult<T>` slot is the step itself: `done:
/// false` yields at `T`, `done: true` completes, a computed `done` picks the
/// arm at run time; none of them builds a record.
#[test]
fn lowers_iterator_result_literals_as_steps() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_ok(
        ts!(
            "class R {\n  private i = 0;\n  next(): IteratorResult<number> {\n    if (this.i > 9) return { value: undefined, done: true };\n    if (this.i > 5) return { value: this.i, done: this.i++ > 7 };\n    return { value: this.i++, done: false };\n  }\n}\n"
        ),
        &mut ctx,
    )?;
    let kinds = ctx
        .krate
        .bodies
        .iter()
        .flat_map(|body| body.exprs.iter())
        .map(|expr| &expr.kind)
        .collect::<Vec<_>>();
    ensure!(
        kinds
            .iter()
            .any(|kind| matches!(kind, ExprKind::GeneratorYielded { .. })),
        "expected a yielded step"
    );
    ensure!(
        kinds
            .iter()
            .filter(|kind| matches!(kind, ExprKind::GeneratorCompleted { .. }))
            .count()
            >= 2,
        "expected the literal and the computed completed steps",
    );
    ensure!(
        kinds
            .iter()
            .any(|kind| matches!(kind, ExprKind::Conditional { .. })),
        "a computed `done` should choose the step at run time",
    );
    Ok(())
}

/// An iterator whose step type is unknown to Smelt is still refused rather
/// than iterated as one item: the element type has no source of truth to keep
/// (see `docs/design/iterator-protocol.md`).
///
/// Corrected scope. Old: an unannotated `[Symbol.iterator]()` answering an
/// object literal was refused in every build. New: with the TypeScript
/// checker's facts the method takes the `Iterator<T, R>` its inferred result
/// structure spells (`checker_types::iterator_shape`, Node-parity fixture
/// `iterator_protocol_inferred`); this test lowers WITHOUT checker facts,
/// where nothing states the step type, and the refusal still holds.
#[test]
fn rejects_iterator_with_untyped_steps() -> Result<(), String> {
    let class = "class C {\n  [Symbol.iterator]() {\n    let n = 3;\n    return { next: () => (n > 0 ? { value: n--, done: false } : { value: 0, done: true }) };\n  }\n}\n";
    for use_site in [
        "for (const v of new C()) console.log(v);\n",
        "console.log([...new C()].length);\n",
        "const [a] = new C();\nconsole.log(a);\n",
    ] {
        let mut ctx = HirCtx::new();
        let source = format!("{class}{use_site}");
        let errors = lowering_errors(&source, &mut ctx)?;
        assert_unsupported_ts(&errors, "is not typed as `IteratorResult<T>`")?;
    }
    Ok(())
}

/// A record type whose one member is keyed by `[Symbol.iterator]` lowers to
/// a struct (never a `Dict`, whose string keys would iterate as entries),
/// and a literal for it builds that struct whether its member value has the
/// declared type (`() => Iterator<number>`) or returns a generator the
/// backend views at it (`Generator<number>`, whose resume channel is erased).
///
/// Corrected expectation (#616). Old requirement: the `Generator<number>`
/// value was refused ("`[Symbol.*]` member's value does not have the type
/// its record declares"), because the literal was built as a map and
/// converted to the record with a placeholder in that member. New
/// requirement: the member is assignable through the function-shape adapter
/// (`function_value_adapts_generator_to`), so the literal is the record
/// itself, its member the adapted function; Node parity of both spellings is
/// checked by `node-parity/symbol_iterator_member_generator.ts`.
#[test]
fn symbol_keyed_member_returning_another_generator_type_builds_the_record() -> Result<(), String> {
    let declared = "type Steps = { [Symbol.iterator]: () => Iterator<number> };\n";
    for value in ["gen", "() => gen()"] {
        for return_ty in ["Generator<number>", "Iterator<number>"] {
            let mut ctx = HirCtx::new();
            let source = format!(
                "{declared}function* gen(): {return_ty} {{ yield 1; }}\nconst s: Steps = {{ [Symbol.iterator]: {value} }};\nfor (const v of s) console.log(v);\n"
            );
            to_hir(&source, FileId(0), &mut ctx).map_err(|lowering_errors| {
                format!("expected `{value}` returning `{return_ty}` to lower: {lowering_errors:?}")
            })?;
        }
    }
    Ok(())
}

/// An iterator object literal with state is a record with bound methods
/// (decision A1, `stmt::stateful_iterator`); the shapes that stay refused are
/// a protocol method reading `this` that declares parameters, and a member
/// besides the protocol's that is a function.
///
/// Corrected expectation: this test used to require that ANY literal with a
/// state member, or a `next` reading its own `this`, was refused ("keep the
/// state in closures"), because object literals with methods lowered as
/// erased records no adapter could drive. They now lower as typed records
/// whose methods bind `this` (`docs/design/iterator-protocol.md` section 5,
/// checked against Node by `node-parity/iterator_literal_state.ts`), so the
/// requirement is now on the shapes that record cannot hold.
#[test]
fn rejects_iterator_literal_shapes_a_record_cannot_hold() -> Result<(), String> {
    for (literal, needle) in [
        (
            "{ i: 0, next(sent?: number) { return { value: this.i, done: false }; } }",
            "reads `this` and declares parameters",
        ),
        (
            "{ i: 0, step() { return 1; }, next: () => ({ value: 1, done: false }) }",
            "with methods besides `next`, `return` and `throw`",
        ),
    ] {
        let mut ctx = HirCtx::new();
        let source = format!(
            "class C {{\n  [Symbol.iterator](): Iterator<number> {{\n    return {literal};\n  }}\n}}\nfor (const v of new C()) console.log(v);\n"
        );
        let errors = lowering_errors(&source, &mut ctx)?;
        assert_unsupported_ts(&errors, needle)?;
    }
    Ok(())
}

/// An iterator held in an object literal binding that its uses keep a map
/// (here: without checker facts, nothing types the binding's record) is an
/// erased record no typed adapter can drive: handing it to an
/// `Iterator<number>` slot is refused, not passed on as the erased record
/// (which failed to compile as a `SmeltGenerator`). Corrected message: the
/// refusal now names why the record is erased; with checker facts this binding
/// is a typed record (`node-parity/iterator_literal_state.ts`).
#[test]
fn rejects_erased_record_in_an_iterator_slot() -> Result<(), String> {
    let mut ctx = HirCtx::new();
    let source = "class C {\n  [Symbol.iterator](): Iterator<number> {\n    const it = {\n      i: 0,\n      next(): IteratorResult<number> {\n        return this.i < 3 ? { value: this.i++, done: false } : { value: undefined, done: true };\n      },\n    };\n    return it;\n  }\n}\nfor (const v of new C()) console.log(v);\n";
    let errors = lowering_errors(source, &mut ctx)?;
    assert_unsupported_ts(&errors, "an iterator object kept as an erased record")
}
