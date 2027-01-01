//! Bun's `int32` (`import type { int32 } from "bun"`): slot typing, store
//! proofs and the TS100031–TS100034 diagnostics.
//!
//! The design is Bun's proposal in oven-sh/bun#45631 at commit 1ce5e158, which
//! Bun 1.5 no longer follows (see `lowering::int32`). Each acceptance test
//! pins the HIR slot type; each rejection test pins the exact message text,
//! which follows the proposal's wording.

use super::*;
use smelt_hir::IntWidth;

/// The `Cursor`/`advance` example from the documentation of Bun's proposal, verbatim.
const CURSOR: &str = "import type { int32 } from \"bun\";\n\nclass Cursor {\n  line: int32 = 0;\n  column: int32 = 0;\n}\n\nfunction advance(cursor: Cursor, by: int32): int32 {\n  cursor.column = (cursor.column + by) | 0;\n  return cursor.column;\n}\n\nconst c = new Cursor();\nconsole.log(advance(c, 3));\n";

/// The single diagnostic of a failed lowering.
fn single_error(source: &str) -> Result<SmeltError, String> {
    let mut ctx = HirCtx::new();
    let errors = lowering_errors(source, &mut ctx)?;
    match errors.as_slice() {
        [error] => Ok(error.clone()),
        _ => Err(format!("expected exactly one diagnostic, got {errors:?}")),
    }
}

/// Asserts that lowering `source` fails with `code` and exactly `message`.
fn assert_rejected(source: &str, code: &str, message: &str) -> Result<(), String> {
    let error = single_error(source)?;
    ensure_eq!(error.code, code);
    ensure_eq!(error.message.as_str(), message);
    ensure_eq!(
        error.category,
        smelt_stdlib::DiagnosticCategory::TypeConstraint
    );
    Ok(())
}

/// The type of the field `field` of the class or interface named `owner`.
fn field_type(ctx: &HirCtx, owner: &str, field: &str) -> Option<Type> {
    ctx.krate.items.iter().find_map(|item| {
        let fields = match item {
            Item::Class(class) if ctx.krate.symbols.source(class.name) == Some(owner) => {
                &class.fields
            }
            Item::Interface(interface)
                if ctx.krate.symbols.source(interface.name) == Some(owner) =>
            {
                &interface.fields
            }
            _ => return None,
        };
        fields
            .iter()
            .find(|candidate| ctx.krate.symbols.source(candidate.name) == Some(field))
            .and_then(|candidate| ctx.krate.types.get(candidate.ty).cloned())
    })
}

/// The function item named `name`.
fn function_named<'a>(ctx: &'a HirCtx, name: &str) -> Option<&'a Function> {
    ctx.krate.items.iter().find_map(|item| match item {
        Item::Function(function) if ctx.krate.symbols.source(function.name) == Some(name) => {
            Some(function)
        }
        _ => None,
    })
}

/// Lowers `source` and asserts it is accepted.
fn accepted(source: &str) -> Result<HirCtx, String> {
    let mut ctx = HirCtx::new();
    lower_ok(source, &mut ctx)?;
    Ok(ctx)
}

const I32: Type = Type::FixedInt(IntWidth::I32);

#[test]
fn bun_cursor_example_types_fields_params_and_result_as_i32() -> Result<(), String> {
    let ctx = accepted(CURSOR)?;
    ensure_eq!(field_type(&ctx, "Cursor", "line"), Some(I32));
    ensure_eq!(field_type(&ctx, "Cursor", "column"), Some(I32));
    let advance = function_named(&ctx, "advance").ok_or("no advance")?;
    ensure_eq!(ctx.krate.types.get(advance.params[1].ty), Some(&I32));
    ensure_eq!(ctx.krate.types.get(advance.return_ty), Some(&I32));
    // `cursor` is a class, not an int32.
    ensure!(ctx.krate.types.get(advance.params[0].ty) != Some(&I32));
    Ok(())
}

#[test]
fn an_aliased_import_keeps_the_meaning() -> Result<(), String> {
    let ctx = accepted(
        "import type { int32 as i32 } from \"bun\";\ntype Count = i32;\nclass Box {\n  n: i32 = 1;\n  m: Count = 2;\n}\nconsole.log(new Box().n);\n",
    )?;
    ensure_eq!(field_type(&ctx, "Box", "n"), Some(I32));
    ensure_eq!(field_type(&ctx, "Box", "m"), Some(I32));
    Ok(())
}

#[test]
fn a_local_int32_alias_is_a_number() -> Result<(), String> {
    let ctx = accepted(
        "type int32 = number;\nclass Box {\n  n: int32 = 1.5;\n}\nconsole.log(new Box().n);\n",
    )?;
    ensure_eq!(field_type(&ctx, "Box", "n"), Some(Type::Float));
    Ok(())
}

#[test]
fn int32_inside_another_type_is_a_number() -> Result<(), String> {
    let ctx = accepted(
        "import type { int32 } from \"bun\";\ninterface Shape {\n  sizes: int32[];\n  maybe: int32 | undefined;\n  opt?: int32;\n}\nconst s: Shape = { sizes: [1.5], maybe: 2.5, opt: 3 };\nconsole.log(s.sizes[0], s.maybe, s.opt);\n",
    )?;
    let sizes = field_type(&ctx, "Shape", "sizes").ok_or("no sizes")?;
    let Type::List(item) = sizes else {
        return Err(format!("sizes is {sizes:?}"));
    };
    ensure_eq!(ctx.krate.types.get(item), Some(&Type::Float));
    let maybe = field_type(&ctx, "Shape", "maybe").ok_or("no maybe")?;
    let Type::Optional(inner, _) = maybe else {
        return Err(format!("maybe is {maybe:?}"));
    };
    ensure_eq!(ctx.krate.types.get(inner), Some(&Type::Float));
    // An optional property is an int32 or undefined.
    let opt = field_type(&ctx, "Shape", "opt").ok_or("no opt")?;
    let Type::Optional(inner, _) = opt else {
        return Err(format!("opt is {opt:?}"));
    };
    ensure_eq!(ctx.krate.types.get(inner), Some(&I32));
    Ok(())
}

#[test]
fn every_proven_form_of_buns_table_is_accepted() -> Result<(), String> {
    accepted(
        "import type { int32 } from \"bun\";\nfunction f(a: number, b: number, text: string, end: int32): int32 {\n  let x: int32 = 7;\n  x = -1;\n  x = 2 ** 31 - 1;\n  x = a | b;\n  x = a & b;\n  x = a ^ b;\n  x = ~a;\n  x = a << b;\n  x = a >> b;\n  x = a >>> 1;\n  x = Math.imul(a, b);\n  x = Math.clz32(a);\n  x = text.length;\n  x = text.indexOf(\"z\");\n  x = (a & 255) * 3 + 1;\n  x = (a & 255) % 7;\n  x = a as int32;\n  x = end;\n  for (let i: int32 = 0; i < end; i++) {\n    x = i + 1;\n  }\n  let j: int32 = 0;\n  while (j < text.length) {\n    j++;\n  }\n  return x + 0 > 3 ? x : j;\n}\nconsole.log(f(1, 2, \"abc\", 4));\n",
    )?;
    Ok(())
}

/// A literal whose int32 is proven is the record it is stored as, inside
/// another literal too, and not a dictionary read back field by field.
#[test]
fn a_proven_literal_is_its_record() -> Result<(), String> {
    let ctx = accepted(
        "import type { int32 } from \"bun\";\ninterface Labelled { column: int32; label: string; }\ninterface Line { at: Labelled; end?: int32; }\ninterface Tag<T> { v: T; n: int32; }\nconst p: Labelled = { column: 7, label: \"a\" };\nconst l: Line = { at: { column: 1 + 1, label: \"b\" }, end: 9 };\nconst t: Tag<string> = { v: \"c\", n: 3 };\nconsole.log(p.column, l.at.column, l.end, t.n);\n",
    )?;
    let mut records = Vec::new();
    for expr in ctx.krate.bodies.iter().flat_map(|body| &body.exprs) {
        if !matches!(expr.kind, ExprKind::DictLit(_)) {
            continue;
        }
        match ctx.krate.types.get(expr.ty) {
            Some(Type::Class { name, .. }) => {
                records.push(ctx.krate.symbols.source(*name).unwrap_or_default());
            }
            other => return Err(format!("a literal is a {other:?}")),
        }
    }
    records.sort_unstable();
    ensure_eq!(records, ["Labelled", "Labelled", "Line", "Tag"]);
    Ok(())
}

#[test]
fn as_int32_is_bitwise_or_zero() -> Result<(), String> {
    let ctx = accepted(
        "import type { int32 } from \"bun\";\nconst n: number = 3.7;\nconst k = n as int32;\nconsole.log(k);\n",
    )?;
    let body = ctx.krate.bodies.last().ok_or("no body")?;
    ensure!(
        body.exprs.iter().any(|expr| matches!(
            expr.kind,
            ExprKind::BinOp {
                op: BinOp::BitOr,
                ..
            }
        )),
        "`as int32` must lower to `| 0`"
    );
    Ok(())
}

#[test]
fn unproven_sum_reports_buns_message() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nclass Cursor {\n  column: int32 = 0;\n}\nfunction advance(cursor: Cursor, by: int32): void {\n  cursor.column = cursor.column + by;\n}\nadvance(new Cursor(), 1);\n",
        "smelt::int32-unproven",
        "Property 'column' of 'Cursor' is an 'int32', and the compiler cannot prove that 'cursor.column + by' is one: it can be anything from -4294967296 to 4294967294. Write '(cursor.column + by) | 0'.",
    )
}

#[test]
fn a_number_is_not_an_int32() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nfunction f(n: number): int32 {\n  return n;\n}\nconsole.log(f(1));\n",
        "smelt::int32-unproven",
        "The result of 'f' is an 'int32', and the compiler cannot prove that 'n' is one: all that is known is that it is a 'number', which can have a fraction, be out of range, or be NaN or -0. Write 'n | 0'.",
    )
}

#[test]
fn a_product_suggests_math_imul() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nfunction f(a: int32, b: int32): void {\n  const p: int32 = a * b;\n  console.log(p);\n}\nf(2, 3);\n",
        "smelt::int32-unproven",
        "'p' is an 'int32', and the compiler cannot prove that 'a * b' is one: a product can be too large to be exact, and it can be -0. Write 'Math.imul(a, b)'.",
    )
}

#[test]
fn a_division_is_not_proven() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nfunction f(a: int32): void {\n  const h: int32 = a / 2;\n  console.log(h);\n}\nf(4);\n",
        "smelt::int32-unproven",
        "'h' is an 'int32', and the compiler cannot prove that 'a / 2' is one: a division can leave a fraction. Write '(a / 2) | 0'.",
    )
}

#[test]
fn an_array_length_can_exceed_int32() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nfunction f(xs: number[]): void {\n  const n: int32 = xs.length;\n  console.log(n);\n}\nf([1]);\n",
        "smelt::int32-unproven",
        "'n' is an 'int32', and the compiler cannot prove that 'xs.length' is one: it can be anything from 0 to 4294967295. Write 'xs.length | 0'.",
    )
}

#[test]
fn an_unsigned_shift_can_exceed_int32() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nfunction f(a: number): void {\n  const n: int32 = a >>> 0;\n  console.log(n);\n}\nf(1);\n",
        "smelt::int32-unproven",
        "'n' is an 'int32', and the compiler cannot prove that 'a >>> 0' is one: it can be anything from 0 to 4294967295. Write '(a >>> 0) | 0'.",
    )
}

#[test]
fn an_increment_with_no_limit_in_sight_is_not_proven() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nfunction f(): void {\n  let i: int32 = 0;\n  i++;\n  console.log(i);\n}\nf();\n",
        "smelt::int32-unproven",
        "'i' is an 'int32', and the compiler cannot prove that 'i++' is one: it can be anything from -2147483647 to 2147483648. Write 'i = (i + 1) | 0'.",
    )
}

#[test]
fn an_increment_under_less_or_equal_is_not_proven() -> Result<(), String> {
    let error = single_error(
        "import type { int32 } from \"bun\";\nfunction f(end: int32): void {\n  for (let i: int32 = 0; i <= end; i++) {\n    console.log(i);\n  }\n}\nf(3);\n",
    )?;
    ensure_eq!(error.code, "smelt::int32-unproven");
    ensure!(
        error.message.starts_with("'i' is an 'int32'"),
        "{}",
        error.message
    );
    Ok(())
}

/// The loop test bounds the counter in the update only when the body never
/// writes the counter: here the body can set it to the maximum first.
#[test]
fn a_body_write_voids_the_loop_test_for_the_update() -> Result<(), String> {
    let error = single_error(
        "import type { int32 } from \"bun\";\nfunction f(end: int32): void {\n  for (let i: int32 = 0; i < end; i++) {\n    i = 2147483647;\n  }\n}\nf(3);\n",
    )?;
    ensure_eq!(error.code, "smelt::int32-unproven");
    ensure!(error.message.contains("'i++'"), "{}", error.message);
    Ok(())
}

/// A test proves nothing about a counter read after the counter was
/// written again in the same guarded region.
#[test]
fn a_read_after_the_increment_is_not_bounded_by_the_test() -> Result<(), String> {
    let error = single_error(
        "import type { int32 } from \"bun\";\nfunction f(end: int32): int32 {\n  let i: int32 = 0;\n  let x: int32 = 0;\n  while (i < end) {\n    i++;\n    x = i + 1;\n  }\n  return x;\n}\nf(3);\n",
    )?;
    ensure_eq!(error.code, "smelt::int32-unproven");
    ensure!(
        error.message.starts_with("'x' is an 'int32'"),
        "{}",
        error.message
    );
    Ok(())
}

/// An increment inside a loop nested under the test runs many times per
/// test, so the test does not bound it.
#[test]
fn an_increment_in_a_nested_loop_is_not_bounded_by_the_outer_test() -> Result<(), String> {
    let error = single_error(
        "import type { int32 } from \"bun\";\nfunction f(end: int32, k: number): int32 {\n  let i: int32 = 0;\n  while (i < end) {\n    let j = 0;\n    while (j < k) {\n      i++;\n      j++;\n    }\n  }\n  return i;\n}\nf(3, 2);\n",
    )?;
    ensure_eq!(error.code, "smelt::int32-unproven");
    ensure!(error.message.contains("'i++'"), "{}", error.message);
    Ok(())
}

#[test]
fn a_fraction_is_not_an_int32() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nconst x: int32 = 1.5;\nconsole.log(x);\n",
        "smelt::int32-not-int32",
        "'x' is an 'int32', and '1.5' is not: it has a fraction.",
    )
}

#[test]
fn two_to_the_31_is_not_an_int32() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nconst x: int32 = 2 ** 31;\nconsole.log(x);\n",
        "smelt::int32-not-int32",
        "'x' is an 'int32', and '2 ** 31' is not: an int32 is a whole number from -2147483648 to 2147483647.",
    )
}

#[test]
fn negative_zero_is_not_an_int32() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nconst x: int32 = -0;\nconsole.log(x);\n",
        "smelt::int32-not-int32",
        "'x' is an 'int32', and '-0' is not: it is -0.",
    )
}

#[test]
fn an_argument_is_a_store() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nfunction half(n: int32): number {\n  return n / 2;\n}\nconsole.log(half(2.5));\n",
        "smelt::int32-not-int32",
        "Parameter 'n' of 'half' is an 'int32', and '2.5' is not: it has a fraction.",
    )
}

#[test]
fn an_object_literal_property_is_a_store() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\ninterface Point {\n  x: int32;\n}\nconst p: Point = { x: 0.5 };\nconsole.log(p.x);\n",
        "smelt::int32-not-int32",
        "Property 'x' of 'Point' is an 'int32', and '0.5' is not: it has a fraction.",
    )
}

#[test]
fn a_function_with_an_int32_parameter_used_as_a_value() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nfunction half(n: int32): number {\n  return n / 2;\n}\nconsole.log([2, 4].map(half));\n",
        "smelt::int32-function-as-value",
        "Parameter 'n' of 'half' is an 'int32', and the function is used as a value here, so the compiler cannot see every call. Call the function directly, or declare the parameter 'number' and convert it inside with '| 0'.",
    )
}

#[test]
fn a_pair_from_a_callback_keeps_each_record_at_its_place() -> Result<(), String> {
    let program = |answer: &str| {
        format!(
            "import type {{ int32 }} from \"bun\";\ninterface Cursor {{ column: int32; }}\ninterface Loose {{ column: number; }}\nconst cursors: Cursor[] = [{{ column: 1 }}];\nconst wides: Loose[] = [{{ column: 1.5 }}];\nconst pairs = cursors.map({answer});\nconsole.log(pairs.length);\n"
        )
    };
    accepted(&program("(x): [Cursor, Loose] => [x, wides[0]]"))?;
    assert_rejected(
        &program("(x): [Cursor, Cursor] => [x, wides[0]]"),
        "smelt::int32-differs",
        "A 'Loose' is used as a 'Cursor', and 'column' is an 'int32' in only one of the two. Declare it 'int32' in both, or in neither.",
    )
}

#[test]
fn a_member_that_is_int32_in_only_one_of_two_types() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\ninterface Point {\n  x: number;\n}\nclass Pixel implements Point {\n  x: int32 = 0;\n}\nconsole.log(new Pixel().x);\n",
        "smelt::int32-differs",
        "A 'Pixel' is used as a 'Point', and 'x' is an 'int32' in only one of the two. Declare it 'int32' in both, or in neither.",
    )
}

/// Every way a program can store a value, each with one that is no int32 and
/// the diagnostic it must stop with. All of these print another number in Node
/// than an `i32` slot would hold.
#[test]
fn every_kind_of_store_is_proven_or_refused() -> Result<(), String> {
    const CURSOR: &str =
        "interface Cursor { column: int32; }\ninterface Loose { column: number; }\n";
    let not_int32 = "smelt::int32-not-int32";
    let unproven = "smelt::int32-unproven";
    let differs = "smelt::int32-differs";
    let cases = [
        // Writes inside an expression.
        (
            "function f(): number { let i: int32 = 1; const y = (i = 1.5); return i + y; }",
            not_int32,
        ),
        (
            "function f(): number { let i: int32 = 2147483647; return i++; }",
            unproven,
        ),
        (
            "function f(n: number): number { let i: int32 = 0; let c = 0; while (i < 2147483647) { c += (i++) + (i++); if (c > n) break; } return i; }",
            unproven,
        ),
        (
            "function g(n: number): void {}\nfunction f(): void { let i: int32 = 0; g(i += 1); }",
            unproven,
        ),
        (
            "class C { n: int32 = 0; next(): number { return this.n++; } }",
            unproven,
        ),
        // The test also writes what it bounds.
        (
            "function f(i: int32): void { if (i < 10 && (i = 2147483647) > 0) { i = i + 1; } }",
            unproven,
        ),
        // A module variable another function writes.
        (
            "let i: int32 = 5;\nfunction set(): void { i = 2147483647; }\nif (i < 10) { set(); i = i + 1; }",
            unproven,
        ),
        // Literals that become a record somewhere inside another value.
        ("const xs: Cursor[] = [{ column: 1.5 }];", not_int32),
        (
            "const xs: Cursor[] = [];\nxs.push({ column: 1.5 });",
            not_int32,
        ),
        (
            "const xs: Cursor[] = [];\nxs[0] = { column: 1.5 };",
            not_int32,
        ),
        (
            "const xs: Cursor[] = [];\nxs.unshift({ column: 1.5 });",
            not_int32,
        ),
        (
            "const m = new Map<string, Cursor>();\nm.set(\"a\", { column: 1.5 });",
            not_int32,
        ),
        (
            "const s = new Set<Cursor>();\ns.add({ column: 1.5 });",
            not_int32,
        ),
        (
            "interface Doc { cursor: Cursor; }\nconst d: Doc = { cursor: { column: 1.5 } };",
            not_int32,
        ),
        (
            "const r: Record<string, Cursor> = { a: { column: 1.5 } };",
            not_int32,
        ),
        (
            "const t: [Cursor, number] = [{ column: 1.5 }, 2];",
            not_int32,
        ),
        (
            "const k = [1].length;\nconst c: Cursor = k > 1 ? { column: 1 } : { column: 1.5 };",
            not_int32,
        ),
        (
            "async function f(): Promise<Cursor> { return { column: 1.5 }; }",
            not_int32,
        ),
        // Values stored under a type that says `number`.
        (
            "const l: Loose = { column: 1.5 };\nconst c: Cursor = { ...l };",
            unproven,
        ),
        (
            "const l: Loose = { column: 1.5 };\nconst xs: Cursor[] = [l];",
            differs,
        ),
        (
            "const ls: Loose[] = [{ column: 1.5 }];\nconst cs: Cursor[] = ls;",
            differs,
        ),
        (
            "const c: Cursor = { column: 1 };\nObject.assign(c, { column: 1.5 });",
            not_int32,
        ),
        (
            "const l: Loose = { column: 1.5 };\nconst c: Cursor = { column: 1 };\nObject.assign(c, l);",
            differs,
        ),
        (
            // The callback answers a `Cursor`, as its place says.
            "const cs: Cursor[] = [1.5].map((x) => ({ column: x }));",
            unproven,
        ),
        // Members reached under another name or signature.
        (
            "const c: Cursor = { column: 1 };\nconst k: keyof Cursor = \"column\";\nc[k] = 1.5;",
            not_int32,
        ),
        (
            "class S { set v(x: int32) { console.log(x); } }\nnew S().v = 1.5;",
            not_int32,
        ),
        (
            "class C { z: int32; constructor(z: int32) { this.z = z; } }\nclass D extends C { constructor() { super(1.5); } }",
            not_int32,
        ),
        (
            "class C { z: int32; constructor(z: int32) { this.z = z; } }\nclass D extends C {}\nnew D(1.5);",
            not_int32,
        ),
        (
            "class A { v(): int32 { return 1; } }\nclass B extends A { v(): number { return 1.5; } }",
            differs,
        ),
        (
            "class A { v(x: number): number { return x; } }\nclass B extends A { v(x: int32): number { return x; } }",
            differs,
        ),
        (
            "interface A { set(n: int32): number; }\nconst a: A = { set(n: number): number { return n; } };",
            differs,
        ),
        (
            "interface A { get(): int32; }\nconst a: A = { get(): number { return 1.5; } };",
            differs,
        ),
        (
            "interface A { get(): int32; }\nfunction h(): number { return 1.5; }\nconst a: A = { get: h };",
            differs,
        ),
        (
            "interface A { get(): int32; }\nconst a: A = { get: () => 1.5 };",
            not_int32,
        ),
        // A method's first argument, its second one, and one under another type.
        (
            "class C { take(n: int32): number { return n; } }\nnew C().take(1.5);",
            not_int32,
        ),
        (
            "class C { take(a: number, n: int32): number { return a + n; } }\nconst c = new C();\nc.take(0.5, 1.5);",
            not_int32,
        ),
        (
            "class C { n = 0; take(r: Cursor): void { this.n = r.column; } }\nconst l: Loose = { column: 1.5 };\nnew C().take(l);",
            differs,
        ),
        (
            "interface A { set(a: number, n: int32): number; }\nclass B { set(a: number, n: number): number { return a + n; } }\nconst a: A = new B();",
            differs,
        ),
        // The field keeps its parent's type, so the store is what is refused.
        (
            "interface Wide extends Cursor { column: number; }\nconst w: Wide = { column: 1.5 };",
            not_int32,
        ),
        // A `const` has its value's range, a `let` only its type's.
        ("const half = 1.5;\nconst a: int32 = half;", unproven),
        (
            "function f(n: number): number { let m = 1; m = n; const a: int32 = m; return a; }",
            unproven,
        ),
    ];
    let mut wrong = Vec::new();
    for (source, code) in cases {
        let program = format!("import type {{ int32 }} from \"bun\";\n{CURSOR}{source}\n");
        let mut ctx = HirCtx::new();
        let codes: Vec<&str> = match lower_checked(&[("main.ts", &program)], &mut ctx)? {
            Ok(_) => Vec::new(),
            Err(errors) => errors.iter().map(|error| error.code).collect(),
        };
        if codes != [code] {
            wrong.push(format!("{source}\n  expected {code}, got {codes:?}"));
        }
    }
    ensure!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}

/// Every operation on a list, map, set, record or tuple in a program that stores
/// no `number` into an int32 slot. `node_parity` runs the same one against Node.
#[test]
fn an_operation_that_stores_no_int32_is_accepted() -> Result<(), String> {
    accepted(include_str!(
        "../../../smelt-transpiler/tests/fixtures/node-parity/int32_containers.ts"
    ))
    .map(drop)
}

/// An int32 record under a type that says `number` is the same object: the
/// generated code keeps a value the field cannot hold and a read at the int32
/// type throws, so nothing is cut and every use of the wider name is allowed.
#[test]
fn an_int32_record_seen_as_number_is_accepted() -> Result<(), String> {
    all_accepted(&[
        // The other arm is written for the wider type.
        "const c: Cursor = { column: 1 };\nfunction f(up: boolean): Loose { return up ? c : { column: 1.5 }; }\nf(true);",
        "const c: Cursor = { column: 1 };\nfunction f(up: boolean): Loose { return up ? { column: 1.5 } : c; }\nf(true);",
        "function f(p?: Cursor): Loose { return p ?? { column: 1.5 }; }\nf();",
        "const c: Cursor = { column: 1 };\nfunction f(l: Loose): number { return l.column; }\nf(c.column > 3 ? c : { column: 1.5 });",
        "const c: Cursor = { column: 1 };\nconst ls: Loose[] = [];\nls.push(c.column > 3 ? c : { column: 1.5 });",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(p: Loose): void { p.column = 1.5; }\nf(c);",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(p: Loose): void { p.column += 0.5; }\nf(c);",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(p: Loose): void { const q = p; q.column = 1.5; }\nf(c);",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(p: Loose): void { let q: Loose = { column: 2.5 }; q = p; q.column = 1.5; }\nf(c);",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(p: Loose, up: boolean): void { const q = up ? p : { column: 2.5 }; q.column = 1.5; }\nf(c, true);",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(ps: Loose[]): void { for (const p of ps) { p.column = 1.5; } }\nf(cs);",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(ps: Loose[]): void { ps[0].column = 1.5; }\nf(cs);",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f([p]: Loose[]): void { p.column = 1.5; }\nf(cs);",
        "interface Doc { at: Cursor; }\ninterface LooseDoc { at: Loose; }\nconst d: Doc = { at: { column: 1 } };\nfunction f(l: LooseDoc): void { const at = l.at; at.column = 1.5; }\nf(d);",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(p: Loose): void { Object.assign(p, { column: 1.5 }); }\nf(c);",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nclass V { put(p: Loose): void { p.column = 1.5; } }\nnew V().put(c);",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nclass V { static put(p: Loose): void { p.column = 1.5; } }\nV.put(c);",
        "const c: Cursor = { column: 1 };\nconst l: Loose = c;\nl.column = 1.5;",
        "const c: Cursor = { column: 1 };\nconst l: Loose = c;\nfunction f(): void { l.column = 1.5; }\nf();",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction g(p: Loose): void { p.column = 1.5; }\nfunction f(p: Loose): void { g(p); }\nf(c);",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(p: Loose): Loose { return p; }\nf(c).column = 1.5;",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(p: Loose): () => void { return () => { p.column = 1.5; }; }\nf(c)();",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(p: Loose, held: Loose[]): void { held.push(p); }\nconst held: Loose[] = [];\nf(c, held);\nheld[0].column = 1.5;",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(p: Loose): { at: Loose } { const o = { at: p }; return o; }\nf(c).at.column = 1.5;",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(ps: Loose[]): void { ps.forEach((p) => { p.column = 1.5; }); }\nf(cs);",
        "const c: Cursor = { column: 1 };\nconst l: Loose = c;\nc.column = 2;\nconsole.log(l.column);",
        "const c: Cursor = { column: 1 };\nconst cs: Cursor[] = [c];\nfunction f(p: Loose, q: Cursor): number { q.column = 2; return p.column; }\nf(c, c);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst wide = (x: Loose): void => { x.column = 1.5; };\ncs.forEach(wide);",
        "interface Doc { at: Cursor; }\ninterface LooseDoc { at: Loose; }\nconst d: Doc = { at: { column: 1 } };\nconst w: LooseDoc = { at: { column: 0.5 } };\nObject.assign(w, d);\nw.at.column = 1.5;",
        "interface Doc { at: Cursor; }\ninterface LooseDoc { at: Loose; }\nconst d: Doc = { at: { column: 1 } };\nconst w: LooseDoc = { ...d };\nw.at.column = 1.5;",
    ])
}

/// The other direction has no such view: a `number` record used as an int32 one
/// would have its value cut.
#[test]
fn a_number_record_used_as_an_int32_one_is_refused() -> Result<(), String> {
    all_refused(&[
        "const c: Cursor = { column: 1 };\nconst r = c.column > 3 ? c : { column: 1.5 };\nconst d: Cursor = r;",
        "const c: Cursor = { column: 1 };\nfunction f(d: Cursor): number { return d.column; }\nf(c.column > 3 ? c : { column: 1.5 });",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\ncs.push(l);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\ncs.push(...ls);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\ncs.unshift(l);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\ncs.splice(0, 0, l);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\ncs.fill(l);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\ncs[0] = l;",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst s = new Set<Cursor>();\ns.add(l);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst m = new Map<string, Cursor>();\nm.set(\"a\", l);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst m = new Map<Cursor, string>();\nm.set(l, \"a\");",
        "const ls: Loose[] = [{ column: 1.5 }];\nls.forEach((x: Cursor) => { const n: int32 = x.column; console.log(n); });",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst r: Cursor[] = ls.slice();",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst r: Cursor[] = ls.filter((x) => x.column > 1);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst r: Cursor[] = [...ls];",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst r: Cursor[] = ls.map((x) => x);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst r: Cursor[] = ls.concat(ls);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst r: Cursor | undefined = ls.find((x) => x.column > 1);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst m = new Map<string, Loose>();\nm.set(\"a\", l);\nconst r: Cursor[] = [...m.values()];",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst see = (x: Cursor): void => { console.log(x.column); };\nls.forEach(see);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst take = (x: Cursor): number => x.column;\nls.map(take);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst by = (a: Cursor, b: Cursor): number => a.column - b.column;\nls.sort(by);",
        "const l: Loose = { column: 1.5 };\nconst c: Cursor = { column: 1 };\nObject.assign(c, l);",
        "const l: Loose = { column: 1.5 };\nconst c: Cursor = { ...l };",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst d: Record<string, Loose> = { a: l };\nconst r: Cursor[] = Object.values(d);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst r: Cursor[] = Array.from(ls);",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst n: Loose[][] = [ls];\nconst r: Cursor[] = n.flat();",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst c: Cursor = l;",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst r: Cursor[] = ls;",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nconst r: Cursor = ls.find((x) => x.column > 1) ?? { column: 1 };",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\nclass B { at: Cursor = { column: 0 }; set to(v: Cursor) { this.at = v; } }\nnew B().to = l;",
        "const l: Loose = { column: 1.5 };\nconst ls: Loose[] = [l];\nconst cs: Cursor[] = [];\ninterface Doc { at: Cursor; }\ninterface LooseDoc { at: Loose; }\nconst w: LooseDoc = { at: l };\nconst d: Doc = w;",
    ])
}

/// What each argument of [`every_method_argument_is_proven_or_refused`] is
/// passed to: an own, inherited, interface, overridden, abstract and optional
/// call, a `super` call, and a plain function.
const TAKERS: &str = "class C { x: int32 = 0; take(n: int32): void { this.x = n; } put(c: Cursor): void { this.x = c.column; } }\nclass D extends C { take(n: int32): void { super.take(n); } }\nclass E extends C { y: number = 0; }\ninterface V { take(n: int32): void; }\nabstract class A { abstract take(n: int32): void; }\nclass B extends A { x: int32 = 0; take(n: int32): void { this.x = n; } }\nfunction plain(n: int32): int32 { return n; }\nfunction three(): number { return 3; }\nconst c = new C();\nconst d: C = new D();\nconst e = new E();\nconst v: V = c;\nconst a: A = new B();\nconst m: C | undefined = c;\nconst mv: V | undefined = c;\n";

/// The calls that take an int32, with `#` for the argument.
const TAKES: [&str; 8] = [
    "c.take(#);",
    "d.take(#);",
    "e.take(#);",
    "v.take(#);",
    "a.take(#);",
    "m?.take(#);",
    "mv?.take(#);",
    "plain(#);",
];

/// Each statement has `$` where a call from [`TAKES`] goes; the argument is the
/// one the prover has to decide.
fn with_every_call(statements: &[(&str, &str)]) -> Vec<String> {
    statements
        .iter()
        .flat_map(|(statement, argument)| {
            TAKES.iter().map(move |call| {
                format!(
                    "{TAKERS}{}",
                    statement.replace('$', &call.replace('#', argument))
                )
            })
        })
        .collect()
}

/// The argument of a method is checked against its own parameter, not against
/// the `this` before it, however the method is reached.
#[test]
fn a_provable_argument_is_accepted_by_every_kind_of_call() -> Result<(), String> {
    let programs = with_every_call(&[
        ("const five = 5;\n$", "five"),
        (
            "function f(i: number): void { if (i < 10) { $ } }\nf(1);",
            "(i | 0)",
        ),
        (
            "function f(i: int32): void { if (i < 10) { $ } }\nf(1);",
            "i + 1",
        ),
        ("for (let i = 0; i < 3; i++) { $ }", "i"),
        ("for (let i = 3; i > 0; i--) { $ }", "i"),
        ("$", "Math.max(1, 2)"),
        ("$", "Math.min(\"abc\".length, 7)"),
        ("$", "[1, 2].length"),
    ]);
    all_accepted(&programs.iter().map(String::as_str).collect::<Vec<_>>())
}

/// A record argument is accepted when each int32 property of it is proven.
#[test]
fn a_provable_record_argument_is_accepted() -> Result<(), String> {
    let programs = [
        "class Sub { column: int32 = 1; }\nclass Subber extends Sub { more: number = 0.5; }\nc.put(new Subber());",
        "interface More { column: int32; label: string; }\nconst more: More = { column: 1, label: \"a\" };\nc.put(more);",
        "function f(up: boolean): void { c.put(up ? { column: 1 } : { column: 2 }); }\nf(true);",
        "function f(p: Cursor | undefined): void { c.put(p ?? { column: 2 }); }\nf(undefined);",
    ]
    .map(|statement| format!("{TAKERS}{statement}"));
    all_accepted(&programs.each_ref().map(String::as_str))
}

/// A fraction, or a `number` nothing is known about, is refused by every kind
/// of call: main cut `1.5` to `1` in all but the first and last.
#[test]
fn an_unproven_argument_is_refused_by_every_kind_of_call() -> Result<(), String> {
    let programs = with_every_call(&[
        ("$", "1.5"),
        ("$", "three()"),
        ("for (let i = 0.5; i < 3; i++) { $ }", "i"),
        ("for (let i = 0; i < 3; i += 0.5) { $ }", "i"),
        (
            "for (let i = 0; i < 3; i++) { if (i > 1) { i = three(); } $ }",
            "i",
        ),
        (
            "for (let i = 0; i < 3; i++) { if (i > 1) { [i] = [1.5]; } $ }",
            "i",
        ),
        ("$", "Math.max(1, three())"),
        ("$", "Math.max()"),
    ]);
    all_refused(&programs.iter().map(String::as_str).collect::<Vec<_>>())
}

/// The diagnostic codes of `source` after the `Cursor` and `Loose` interfaces.
fn cursor_codes(source: &str) -> Result<Vec<&'static str>, String> {
    let program = format!(
        "import type {{ int32 }} from \"bun\";\ninterface Cursor {{ column: int32; }}\ninterface Loose {{ column: number; }}\n{source}\n"
    );
    let mut ctx = HirCtx::new();
    Ok(match lower_checked(&[("main.ts", &program)], &mut ctx)? {
        Ok(_) => Vec::new(),
        Err(errors) => errors.iter().map(|error| error.code).collect(),
    })
}

/// Every program lowers; the failure lists each that does not.
fn all_accepted(sources: &[&str]) -> Result<(), String> {
    let mut wrong = Vec::new();
    for source in sources {
        let codes = cursor_codes(source)?;
        if !codes.is_empty() {
            wrong.push(format!("{source}\n  got {codes:?}"));
        }
    }
    ensure!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}

/// Every program has one diagnostic, about an int32.
fn all_refused(sources: &[&str]) -> Result<(), String> {
    let mut wrong = Vec::new();
    for source in sources {
        let codes = cursor_codes(source)?;
        if !matches!(codes[..], [code] if code.starts_with("smelt::int32-")) {
            wrong.push(format!("{source}\n  got {codes:?}"));
        }
    }
    ensure!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}

/// A product past `2^53` is rounded, so its exact bounds prove nothing about
/// what is computed from it. The bounds used to overflow the prover's integers:
/// a debug compiler panicked, a release one took the wrapped bounds as a proof.
#[test]
fn a_product_past_the_exact_range_proves_nothing() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nfunction f(x: number): number {\n  const a: int32 = ((x & 1) * 4294967296 * 4294967296 * 4294967296 * 4294967296) % 7;\n  return a;\n}\nconsole.log(f(1));\n",
        "smelt::int32-unproven",
        "'a' is an 'int32', and the compiler cannot prove that this value is one: a remainder can be -0 or NaN. Convert it with '| 0'.",
    )
}

/// `1 ** NaN` is `NaN` in JavaScript, and `1` in IEEE `pow`.
#[test]
fn one_to_the_nan_is_not_an_int32() -> Result<(), String> {
    assert_rejected(
        "import type { int32 } from \"bun\";\nconst x: int32 = 1 ** (0 / 0);\nconsole.log(x);\n",
        "smelt::int32-not-int32",
        "'x' is an 'int32', and '1 ** (0 / 0)' is not: it is NaN.",
    )
}
