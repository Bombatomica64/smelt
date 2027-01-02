//! End-to-end checks that tsrs type facts reach Smelt keyed by oxc spans.
//!
//! Each test states the TypeScript 7 type `tsc` reports for the probed node
//! (the `.types` baseline spelling) and asserts both that spelling and the
//! structured kind Smelt lowering will consume. The cases are the families the
//! hand-rolled frontend type lowering approximates or erases to
//! `Type::Unknown` today.

#![expect(
    clippy::panic_in_result_fn,
    reason = "tests assert on checker output and use `?` for setup failures"
)]

use std::collections::BTreeSet;
use std::fmt::Write as _;

use oxc::allocator::Allocator;
use oxc::ast::ast::Expression;
use oxc::ast_visit::{Visit, walk};
use oxc::parser::Parser;
use oxc::span::{GetSpan, SourceType};
use smelt_ts_types::model::{TsTupleElementKind, TsTypeKind};
use smelt_ts_types::{Absences, SourceInput, TsType, TsTypeFacts, TsTypeId, analyze};

/// `(start, end)` byte span of a probed node.
type Span = (u32, u32);

/// `(start, end, label)` of a collected oxc expression.
type LabeledSpan = (u32, u32, String);

/// `(name, optional, readonly)` of an object property.
type PropertyShape<'facts> = (&'facts str, bool, bool);

/// File name every single-file test is analysed under.
const FILE: &str = "src/index.ts";

/// Analyses one source file and fails on any TypeScript error.
fn facts(source: &str) -> Result<TsTypeFacts, String> {
    let facts = analyze(vec![SourceInput::new(FILE, source)]).map_err(|error| error.to_string())?;
    let errors: Vec<String> = facts
        .errors()
        .map(|diagnostic| format!("TS{}: {}", diagnostic.code, diagnostic.message))
        .collect();
    if errors.is_empty() {
        Ok(facts)
    } else {
        Err(errors.join("\n"))
    }
}

/// Byte span of the `nth` (0-based) occurrence of `needle` in `source`.
fn span_of(source: &str, needle: &str, nth: usize) -> Result<Span, String> {
    let offset = source
        .match_indices(needle)
        .nth(nth)
        .map(|(start, _)| start)
        .ok_or_else(|| format!("`{needle}` occurrence {nth} not found"))?;
    let start = u32::try_from(offset).map_err(|error| error.to_string())?;
    let len = u32::try_from(needle.len()).map_err(|error| error.to_string())?;
    Ok((start, start.saturating_add(len)))
}

/// The type of the `nth` occurrence of `needle`.
fn type_of<'facts>(
    facts: &'facts TsTypeFacts,
    source: &str,
    needle: &str,
    nth: usize,
) -> Result<&'facts TsType, String> {
    let (start, end) = span_of(source, needle, nth)?;
    facts
        .type_at(FILE, start, end)
        .ok_or_else(|| format!("no type recorded for `{needle}` at {start}..{end}"))
}

/// The kind stored for a nested type id.
fn kind(facts: &TsTypeFacts, id: TsTypeId) -> Result<&TsTypeKind, String> {
    facts
        .types
        .get(id)
        .map(|ty| &ty.kind)
        .ok_or_else(|| format!("dangling type id {id:?}"))
}

#[test]
fn conditional_type_resolves_at_each_instantiation() -> Result<(), String> {
    let source = r#"
type IsStr<T> = T extends string ? "yes" : 0;
declare function probe<T>(x: T): IsStr<T>;
export const a = probe("s");
export const b = probe(1);
"#;
    let facts = facts(source)?;
    let yes = type_of(&facts, source, r#"probe("s")"#, 0)?;
    assert_eq!(
        yes.display.as_deref(),
        Some(r#""yes""#),
        "string instantiation picks the true arm"
    );
    assert_eq!(
        yes.kind,
        TsTypeKind::StringLiteral("yes".to_owned()),
        "true arm is a string literal"
    );
    let zero = type_of(&facts, source, "probe(1)", 0)?;
    assert_eq!(
        zero.kind,
        TsTypeKind::NumberLiteral(0.0),
        "number instantiation picks the false arm"
    );
    Ok(())
}

/// A mock keeps its implementation's signature, so a callback typed through
/// `Parameters<F>` of that mock gets the implementation's parameter type.
/// The single call signature of the consumed instance of the call `needle`.
fn consumed_signature<'facts>(
    facts: &'facts TsTypeFacts,
    source: &str,
    needle: &str,
) -> Result<&'facts smelt_ts_types::model::TsSignature, String> {
    let (start, end) = span_of(source, needle, 0)?;
    let id = facts
        .consumed_instance_type_id_at(FILE, start, end)
        .ok_or_else(|| format!("no consumed instance for `{needle}`"))?;
    let consumed = kind(facts, id)?;
    let TsTypeKind::Object(object) = consumed else {
        return Err(format!("expected a function type, got {consumed:?}"));
    };
    match object.call_signatures.as_slice() {
        [only] if only.type_parameters.is_empty() => Ok(only),
        other => Err(format!("expected one non-generic signature, got {other:?}")),
    }
}

#[test]
fn generic_function_value_takes_its_consumers_instance() -> Result<(), String> {
    // `take(2)` is a generic function value (`<T>(items: T[]) => T[]`); no
    // closure is generic, so its type is the instance its consumer uses.
    let source = r#"
declare function take(n: number): <T>(items: T[]) => T[];
declare function apply<A, B>(data: A, f: (input: A) => B): B;
declare function applyAll<A>(data: A, ...fs: Array<(input: A) => A>): A;
export const called = take(2)([1, 2, 3]);
export const passed = apply(["a"], take(1));
export const rest = applyAll([true], take(3), take(4));
export const bound = take(5);
"#;
    let facts = facts(source)?;
    // Called at once: the signature the call resolved to.
    let called = consumed_signature(&facts, source, "take(2)")?;
    let [items] = called.parameters.as_slice() else {
        return Err(format!(
            "expected one parameter, got {:?}",
            called.parameters
        ));
    };
    let TsTypeKind::Array { element, .. } = kind(&facts, items.ty)? else {
        return Err("parameter is not an array".to_owned());
    };
    assert_eq!(kind(&facts, *element)?, &TsTypeKind::Number);
    // Passed: the parameter type the consumer resolved, `(input: string[]) => string[]`.
    let passed = consumed_signature(&facts, source, "take(1)")?;
    let TsTypeKind::Array {
        element: passed_item,
        ..
    } = kind(&facts, passed.return_type)?
    else {
        return Err("return is not an array".to_owned());
    };
    assert_eq!(kind(&facts, *passed_item)?, &TsTypeKind::String);
    // Through a rest parameter, at each position.
    for needle in ["take(3)", "take(4)"] {
        let rest = consumed_signature(&facts, source, needle)?;
        let TsTypeKind::Array {
            element: rest_item, ..
        } = kind(&facts, rest.return_type)?
        else {
            return Err("rest return is not an array".to_owned());
        };
        assert_eq!(kind(&facts, *rest_item)?, &TsTypeKind::Boolean, "{needle}");
    }
    // Bound to a name: nothing consumes it, it stays generic.
    let (bound_start, bound_end) = span_of(source, "take(5)", 0)?;
    assert_eq!(
        facts.consumed_instance_type_id_at(FILE, bound_start, bound_end),
        None
    );
    // A call whose value is not generic records nothing.
    let (plain_start, plain_end) = span_of(source, r#"apply(["a"], take(1))"#, 0)?;
    assert_eq!(
        facts.consumed_instance_type_id_at(FILE, plain_start, plain_end),
        None
    );
    Ok(())
}

/// An overload returning a generic function (`take(n): <T>(array: readonly
/// T[]) => T[]`) is resolved to that generic signature; the call's return is
/// the instance the value takes where it is consumed, and stays generic where
/// nothing consumes it.
#[test]
fn overload_call_returns_the_instance_its_value_is_consumed_at() -> Result<(), String> {
    let source = r#"
export function take<T>(array: readonly T[], n: number): T[];
export function take(n: number): <T>(array: readonly T[]) => T[];
export function take(...args: readonly unknown[]): unknown { return args; }
declare function apply<A, B>(data: A, f: (input: A) => B): B;
export const passed = apply([1, 2], take(1));
export const called = take(2)(["a"]);
export const bound = take(3);
"#;
    let facts = facts(source)?;
    let return_of = |needle: &str| {
        let (start, end) = span_of(source, needle, 0)?;
        let call = facts
            .overload_call(FILE, start, end)
            .ok_or_else(|| format!("no overload call at `{needle}`"))?;
        kind(&facts, call.signature.return_type).cloned()
    };
    let array_return = |needle: &str| -> Result<TsTypeKind, String> {
        let TsTypeKind::Object(object) = return_of(needle)? else {
            return Err(format!("`{needle}` does not return a function type"));
        };
        let [signature] = object.call_signatures.as_slice() else {
            return Err(format!("`{needle}` returns no single signature"));
        };
        if !signature.type_parameters.is_empty() {
            return Err(format!("`{needle}` still returns a generic signature"));
        }
        let TsTypeKind::Array { element, .. } = kind(&facts, signature.return_type)? else {
            return Err(format!("`{needle}`'s returned function returns no array"));
        };
        kind(&facts, *element).cloned()
    };
    assert_eq!(
        array_return("take(1)")?,
        TsTypeKind::Number,
        "passed to `apply`"
    );
    assert_eq!(
        array_return("take(2)")?,
        TsTypeKind::String,
        "called at once"
    );
    let TsTypeKind::Object(bound) = return_of("take(3)")? else {
        return Err("`take(3)` does not return a function type".to_owned());
    };
    assert!(
        bound
            .call_signatures
            .iter()
            .any(|signature| !signature.type_parameters.is_empty()),
        "bound to a name, the return keeps its generic signature"
    );
    Ok(())
}

#[test]
fn no_infer_carries_the_type_it_wraps() -> Result<(), String> {
    // `prop` returns `NoInfer<T[K]>`; instantiated, the checker keeps the
    // wrapper (a substitution type with an `unknown` constraint) around the
    // concrete `number[]`. The model records the wrapped type itself.
    let source = r#"
declare function prop<T, K extends keyof T>(data: T, key: K): NoInfer<T[K]>;
export const inner = prop({ inner: [1, 2] }, "inner");
"#;
    let facts = facts(source)?;
    let read = type_of(&facts, source, r#"prop({ inner: [1, 2] }, "inner")"#, 0)?;
    let TsTypeKind::Array { element, .. } = &read.kind else {
        return Err(format!("expected number[], got {:?}", read.kind));
    };
    assert_eq!(kind(&facts, *element)?, &TsTypeKind::Number);
    Ok(())
}

#[test]
fn test_framework_mock_keeps_its_implementation_signature() -> Result<(), String> {
    let source = r#"
import { vi } from "vitest";
declare function memo<F extends (...args: any) => any>(
  fn: F,
  options: { key?: (args: Parameters<F>[0]) => unknown },
): void;
const sum = vi.fn(function sum(arr: number[]) { return arr.length; });
memo(sum, { key: probe => probe.join(",") });
"#;
    let facts = facts(source)?;
    assert_eq!(
        type_of(&facts, source, "probe", 0)?.display.as_deref(),
        Some("number[]")
    );
    Ok(())
}

/// Whether analysing `source` reports a TypeScript error.
fn analyze_rejects(source: &str) -> bool {
    facts(source).is_err()
}

/// A mock's members are typed from its function as vitest types them: no member
/// reads as `any`, and one vitest does not declare is a type error.
#[test]
fn test_framework_mock_members_are_typed_from_its_function() -> Result<(), String> {
    let source = r#"
import { vi } from "vitest";
const greet = vi.fn<(name: string) => number>();
greet.mockReturnValue(1);
export const firstCall = greet.mock.calls[0];
export const lastResult = greet.mock.results[0];
export const named = greet.getMockName();
export const chained = greet.mockClear();
"#;
    let facts = facts(source)?;
    let display = |needle: &str| {
        type_of(&facts, source, needle, 0).map(|ty| ty.display.clone().unwrap_or_default())
    };
    assert_eq!(display("greet.mock.calls[0]")?, "[name: string]");
    assert_eq!(display("greet.getMockName()")?, "string");
    assert_eq!(display("greet.mock.results[0]")?, "SmeltMockResult<number>");
    assert!(
        !display("greet.mockClear()")?.contains("any"),
        "a chained call keeps the mock"
    );
    let undeclared_source = r#"
import { vi } from "vitest";
const greet = vi.fn<(name: string) => number>();
greet.notAMockMember();
"#;
    assert!(
        analyze_rejects(undeclared_source),
        "a member vitest does not declare is a type error"
    );
    Ok(())
}

#[test]
fn callback_inference_instantiates_map_result() -> Result<(), String> {
    let source = "export const labels = [1, 2].map((n) => String(n));\n";
    let facts = facts(source)?;
    let mapped = type_of(&facts, source, "[1, 2].map((n) => String(n))", 0)?;
    assert_eq!(
        mapped.display.as_deref(),
        Some("string[]"),
        "map infers U = string from the callback"
    );
    let TsTypeKind::Array {
        element,
        readonly: false,
    } = mapped.kind
    else {
        return Err(format!("expected a mutable array, got {:?}", mapped.kind));
    };
    assert_eq!(
        kind(&facts, element)?,
        &TsTypeKind::String,
        "element type is string"
    );
    let parameter = type_of(&facts, source, "n", 1)?;
    assert_eq!(
        parameter.kind,
        TsTypeKind::Number,
        "callback parameter is contextually number"
    );
    Ok(())
}

#[test]
fn typeof_guard_narrows_each_reference() -> Result<(), String> {
    let source = r#"
export function size(x: string | number): number {
  if (typeof x === "string") {
    return x.length;
  }
  return x;
}
"#;
    let facts = facts(source)?;
    assert_eq!(
        type_of(&facts, source, "x", 2)?.display.as_deref(),
        Some("string | number"),
        "guard operand is the declared union"
    );
    assert_eq!(
        type_of(&facts, source, "x", 3)?.kind,
        TsTypeKind::String,
        "true branch narrows to string"
    );
    assert_eq!(
        type_of(&facts, source, "x", 4)?.kind,
        TsTypeKind::Number,
        "fallthrough narrows to number"
    );
    Ok(())
}

#[test]
fn mapped_type_expands_to_resolved_members() -> Result<(), String> {
    let source = r"
interface Point { x: number; readonly label: string }
export const partial: Partial<Point> = {};
export const read = partial;
";
    let facts = facts(source)?;
    let ty = type_of(&facts, source, "partial", 1)?;
    assert_eq!(
        ty.display.as_deref(),
        Some("Partial<Point>"),
        "alias spelling is preserved for display"
    );
    let TsTypeKind::Object(object) = &ty.kind else {
        return Err(format!("expected a structural object, got {:?}", ty.kind));
    };
    let names: Vec<PropertyShape<'_>> = object
        .properties
        .iter()
        .map(|property| (property.name.as_str(), property.optional, property.readonly))
        .collect();
    assert_eq!(
        names,
        [("x", true, false), ("label", true, true)],
        "Partial makes every member optional, keeps readonly"
    );
    let x = object.properties.first().ok_or("missing x")?;
    assert_eq!(
        kind(&facts, x.ty)?,
        &TsTypeKind::Number,
        "optional member type excludes the added undefined"
    );
    Ok(())
}

#[test]
fn generic_class_instantiation_is_nominal() -> Result<(), String> {
    let source = r"
export class Box<T> {
  constructor(public value: T) {}
}
export const boxed = new Box(1);
";
    let facts = facts(source)?;
    let ty = type_of(&facts, source, "new Box(1)", 0)?;
    assert_eq!(
        ty.display.as_deref(),
        Some("Box<number>"),
        "constructor inference widens the literal"
    );
    let TsTypeKind::Named {
        symbol,
        type_arguments,
        ..
    } = &ty.kind
    else {
        return Err(format!(
            "expected a nominal class reference, got {:?}",
            ty.kind
        ));
    };
    assert_eq!(symbol.name, "Box", "class identity is the declaring symbol");
    assert!(
        symbol
            .declaration
            .as_ref()
            .is_some_and(|location| location.file.ends_with(FILE)),
        "declared in the input"
    );
    let arguments: Vec<&TsTypeKind> = type_arguments
        .iter()
        .map(|&id| kind(&facts, id))
        .collect::<Result<_, _>>()?;
    assert_eq!(
        arguments,
        [&TsTypeKind::Number],
        "exactly one type argument, no implicit `this`"
    );
    Ok(())
}

#[test]
fn const_tuple_keeps_literal_elements() -> Result<(), String> {
    let source = "export const pair = [1, \"a\"] as const;\nexport const copy = pair;\n";
    let facts = facts(source)?;
    let ty = type_of(&facts, source, "pair", 1)?;
    assert_eq!(
        ty.display.as_deref(),
        Some("readonly [1, \"a\"]"),
        "as const produces a readonly literal tuple"
    );
    let TsTypeKind::Tuple {
        elements,
        readonly: true,
        shared: false,
    } = &ty.kind
    else {
        return Err(format!("expected a readonly tuple, got {:?}", ty.kind));
    };
    let shapes: Vec<(&TsTypeKind, TsTupleElementKind)> = elements
        .iter()
        .map(|element| Ok((kind(&facts, element.ty)?, element.kind)))
        .collect::<Result<_, String>>()?;
    assert_eq!(
        shapes,
        [
            (
                &TsTypeKind::NumberLiteral(1.0),
                TsTupleElementKind::Required
            ),
            (
                &TsTypeKind::StringLiteral("a".to_owned()),
                TsTupleElementKind::Required
            ),
        ],
        "both elements are required literals",
    );
    Ok(())
}

#[test]
fn enum_member_carries_enum_identity_and_value() -> Result<(), String> {
    let source = "enum Color { Red, Green }\nexport const color = Color.Green;\n";
    let facts = facts(source)?;
    let ty = type_of(&facts, source, "Color.Green", 0)?;
    assert_eq!(
        ty.display.as_deref(),
        Some("Color.Green"),
        "member spelling"
    );
    let TsTypeKind::EnumMember { enum_symbol, value } = &ty.kind else {
        return Err(format!("expected an enum member, got {:?}", ty.kind));
    };
    assert_eq!(enum_symbol.name, "Color", "member knows its enum");
    assert_eq!(
        kind(&facts, *value)?,
        &TsTypeKind::NumberLiteral(1.0),
        "auto-numbered value"
    );
    Ok(())
}

#[test]
fn type_errors_are_reported_in_process() -> Result<(), String> {
    let source = "export const wrong: number = \"s\";\n";
    let facts = analyze(vec![SourceInput::new(FILE, source)]).map_err(|error| error.to_string())?;
    let codes: Vec<i32> = facts.errors().map(|diagnostic| diagnostic.code).collect();
    assert_eq!(codes, [2322_i32], "string is not assignable to number");
    let (start, end) = span_of(source, "wrong", 0)?;
    let diagnostic = facts.errors().next().ok_or("missing diagnostic")?;
    assert_eq!(
        (diagnostic.start, diagnostic.end),
        (Some(start), Some(end)),
        "diagnostic span is the declaration name"
    );
    Ok(())
}

#[test]
fn spans_are_utf8_byte_offsets() -> Result<(), String> {
    let source = "const café = \"ünïcödé\";\nexport const size = café.length;\n";
    let facts = facts(source)?;
    assert_eq!(
        type_of(&facts, source, "café.length", 0)?.kind,
        TsTypeKind::Number,
        "offsets after multi-byte text line up"
    );
    // A `const` initialised with a string literal has that literal type (`tsc` .types: `café : "ünïcödé"`).
    assert_eq!(
        type_of(&facts, source, "café", 1)?.kind,
        TsTypeKind::StringLiteral("ünïcödé".to_owned()),
        "multi-byte identifier itself resolves",
    );
    Ok(())
}

#[test]
fn types_cross_module_imports() -> Result<(), String> {
    let lib = "export interface User { id: number; name: string }\nexport function make(id: number): User { return { id, name: \"\" }; }\n";
    let main = "import { make } from \"./lib.ts\";\nexport const user = make(1);\n";
    let facts = analyze(vec![
        SourceInput::new("src/lib.ts", lib),
        SourceInput::new(FILE, main),
    ])
    .map_err(|error| error.to_string())?;
    let errors: Vec<&str> = facts
        .errors()
        .map(|diagnostic| diagnostic.message.as_str())
        .collect();
    assert!(
        errors.is_empty(),
        "two-file program checks cleanly: {errors:?}"
    );
    let (start, end) = span_of(main, "make(1)", 0)?;
    let ty = facts
        .type_at(FILE, start, end)
        .ok_or("no type for make(1)")?;
    let TsTypeKind::Named { symbol, .. } = &ty.kind else {
        return Err(format!(
            "expected the imported interface, got {:?}",
            ty.kind
        ));
    };
    assert!(
        symbol
            .declaration
            .as_ref()
            .is_some_and(|location| location.file.ends_with("src/lib.ts")),
        "identity points at lib.ts"
    );
    Ok(())
}

/// Collects the span of every oxc expression node.
struct ExpressionSpans {
    /// `(start, end, debug name)` of each expression.
    spans: Vec<LabeledSpan>,
}

impl<'a> Visit<'a> for ExpressionSpans {
    fn visit_expression(&mut self, expression: &Expression<'a>) {
        let span = expression.span();
        let label = format!("{expression:?}").chars().take(40).collect();
        self.spans.push((span.start, span.end, label));
        walk::walk_expression(self, expression);
    }
}

#[test]
fn every_oxc_expression_span_addresses_a_checker_node() -> Result<(), String> {
    let source = r#"
interface Shape { kind: "circle" | "square"; size: number }
export function area(shapes: readonly Shape[], scale = 2): number {
  let total = 0;
  for (const shape of shapes) {
    const side = shape.kind === "circle" ? Math.PI * shape.size ** 2 : shape.size * shape.size;
    total += side * scale;
  }
  const label = `${total.toFixed(1)} units`;
  const parts = label.split(" ").map((part, index) => ({ part, index }));
  return parts.length > 0 ? (total as number) : -1;
}
"#;
    let facts = facts(source)?;
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
    assert!(parsed.diagnostics.is_empty(), "oxc parses the probe");
    let mut collector = ExpressionSpans { spans: Vec::new() };
    collector.visit_program(&parsed.program);
    let missing: Vec<&LabeledSpan> = collector
        .spans
        .iter()
        .filter(|(start, end, _)| facts.type_at(FILE, *start, *end).is_none())
        .collect();
    assert!(
        collector.spans.len() > 40,
        "probe exercises many expressions"
    );
    assert!(
        missing.is_empty(),
        "oxc expression spans without a checker type: {missing:#?}"
    );
    Ok(())
}

/// The parameters named `p_*` of `source` that an unchecked absent value
/// reaches, in source order.
fn reached(source: &str) -> Result<Vec<String>, String> {
    let facts = facts(source)?;
    Ok(source
        .match_indices("p_")
        .filter(|(offset, _)| {
            u32::try_from(*offset)
                .is_ok_and(|start| !facts.unchecked_absences(FILE, start).is_empty())
        })
        .map(|(start, _)| {
            source[start..]
                .chars()
                .take_while(|letter| letter.is_alphanumeric() || *letter == '_')
                .collect()
        })
        .collect())
}

/// An unchecked value reaches the parameter it is passed to, whatever hides its
/// type, and one built on the spot or checked does not.
#[test]
fn an_unchecked_argument_reaches_its_parameter() -> Result<(), String> {
    let source = r"
interface Part { name: string }
declare const loose: any
declare const checked: Part
function direct(p_direct: Part): void {}
function asserted(p_asserted: Part): void {}
function literal(p_literal: Part): void {}
function second(first: number, p_second: Part): void {}
function built(p_built: Part): void {}
function typed(p_typed: Part): void {}
function uncalled(p_uncalled: Part): void {}
class Box { constructor(p_new: Part) {} take(p_method: Part): void {} }
direct(loose)
asserted(loose as Part)
literal(null as any)
second(1, loose)
built({ name: 'b' } as any)
typed(checked)
new Box(loose).take(loose)
";
    assert_eq!(
        reached(source)?,
        [
            "p_direct",
            "p_asserted",
            "p_literal",
            "p_second",
            "p_new",
            "p_method"
        ]
    );
    Ok(())
}

/// A parameter is given only the absent values its arguments can be.
#[test]
fn an_unchecked_value_brings_only_the_absences_it_can_be() -> Result<(), String> {
    let source = r"
interface Part { name: string }
declare const loose: any
declare const maybe: Part | undefined
function last(p_last: Part): void {}
function nulled(p_nulled: Part): void { last(p_nulled) }
function missing(p_missing: Part): void {}
function either(p_either: Part): void {}
function anything(p_anything: Part): void {}
nulled(null as any)
missing(maybe as any)
either(null as any)
either(undefined as any)
anything(loose)
";
    let facts = facts(source)?;
    let of = |name: &str| -> Result<Absences, String> {
        let offset = source.find(name).ok_or("the parameter is not declared")?;
        let start = u32::try_from(offset).map_err(|error| error.to_string())?;
        Ok(facts.unchecked_absences(FILE, start))
    };
    assert_eq!(of("p_last")?, Absences::new(true, false));
    assert_eq!(of("p_nulled")?, Absences::new(true, false));
    assert_eq!(of("p_missing")?, Absences::new(false, true));
    assert_eq!(of("p_either")?, Absences::new(true, true));
    assert_eq!(of("p_anything")?, Absences::new(true, true));
    Ok(())
}

/// A parameter is reached through the functions, locals and assignments that
/// pass the value on, and through every override of the method called.
#[test]
fn an_unchecked_value_is_followed_to_every_parameter() -> Result<(), String> {
    let source = r"
interface Part { name: string }
declare const loose: any
declare const checked: Part
function last(p_last: Part): void {}
function middle(p_middle: Part): void { const held = p_middle; last(held) }
function outer(p_outer: Part): void { middle(p_outer) }
outer(loose)
function other(p_other: Part): void {}
other(checked)
class Base { read(p_base: Part): void {} }
class Derived extends Base { read(p_derived: Part): void {} }
new Base().read(loose)
";
    // A use of a reached parameter is not a declaration of one, so each name is
    // listed once.
    assert_eq!(
        reached(source)?,
        ["p_last", "p_middle", "p_outer", "p_base", "p_derived"]
    );
    Ok(())
}

/// A union an absent value is asserted into, outside a parameter, has an arm for
/// it wherever the program writes it. One given a value of unknown origin, one
/// whose parameter alone is given it, and one read after a test do not.
#[test]
fn an_asserted_absence_is_an_arm_of_its_union() -> Result<(), String> {
    let source = r"
interface Part { name: string }
type Held = string | Part
type Loose = number | Part
type Given = boolean | Part
type Tested = bigint | Part
type Outside = string | number | Date
declare const loose: any
declare let slot: { held: Held, loose: Loose, tested: Tested }
slot.held = null as any
slot.loose = loose
function given(p: Given): void {}
given(null as any)
function tested(p: Tested | string): void { if (typeof p !== 'string') slot.tested = p }
tested(null as any)
function outside(p: Outside): Date { return new Date(p) }
outside(null as any)
const nothing: any = undefined
const list: Held[] = []
list.push(nothing)
";
    let facts = facts(source)?;
    let of = |written: &str| -> Result<Absences, String> {
        let (start, end) = span_of(source, written, 0)?;
        let id = facts
            .type_node_id_at(FILE, start, end)
            .ok_or_else(|| format!("no type-node fact for `{written}`"))?;
        let absences = facts.types.unchecked_absences(id);
        let Some(TsTypeKind::Union { members, .. }) = facts.types.get(id).map(|ty| &ty.kind) else {
            return Err(format!("`{written}` is no union"));
        };
        let has = |kind: &TsTypeKind| {
            members
                .iter()
                .any(|member| facts.types.get(*member).is_some_and(|ty| ty.kind == *kind))
        };
        assert_eq!(
            absences,
            Absences::new(has(&TsTypeKind::Null), has(&TsTypeKind::Undefined)),
            "`{written}` has an arm for each absent value it can be"
        );
        Ok(absences)
    };
    assert_eq!(of("string | Part")?, Absences::new(true, true));
    for untouched in [
        "number | Part",
        "boolean | Part",
        "bigint | Part",
        "string | number | Date",
    ] {
        assert_eq!(of(untouched)?, Absences::default(), "{untouched}");
    }
    Ok(())
}

#[test]
fn type_nodes_are_evaluated_and_keep_their_alias() -> Result<(), String> {
    let source = r"
interface Config { port: number; tags: string[] }
type Words<T> = T extends string ? string[] : number
class Store { get(key: string): number { return key.length } }
export const port: Config['port'] = 1
export const words: Words<'a'> = []
export const got: ReturnType<Store['get']> = 2
type Pair = [string, number]
export const pair: Pair = ['a', 1]
";
    let facts = facts(source)?;
    let node = |needle: &str, nth: usize| -> Result<&TsType, String> {
        let (start, end) = span_of(source, needle, nth)?;
        facts
            .type_node_at(FILE, start, end)
            .ok_or_else(|| format!("no type-node fact for `{needle}`"))
    };
    assert_eq!(
        node("Config['port']", 0)?.kind,
        TsTypeKind::Number,
        "indexed access evaluates"
    );
    let words = node("Words<'a'>", 0)?;
    let TsTypeKind::Array { element, .. } = words.kind else {
        return Err(format!(
            "conditional should evaluate to an array, got {:?}",
            words.kind
        ));
    };
    assert_eq!(
        kind(&facts, element)?,
        &TsTypeKind::String,
        "true arm element type"
    );
    assert_eq!(
        node("ReturnType<Store['get']>", 0)?.kind,
        TsTypeKind::Number,
        "ReturnType of a method"
    );
    // Occurrence 0 is the alias's own declaration name; 1 is the annotation.
    let pair = node("Pair", 1)?;
    assert!(
        pair.alias
            .as_ref()
            .is_some_and(|alias| alias.symbol.name == "Pair"),
        "alias identity is kept"
    );
    assert!(
        matches!(pair.kind, TsTypeKind::Tuple { .. }),
        "alias evaluates to its tuple"
    );
    Ok(())
}

#[test]
fn evolving_array_carries_its_evolved_type_at_the_declaration() -> Result<(), String> {
    let source = r"
export function remove<T>(arr: T[], pred: (v: T) => boolean): T[] {
  const removed = [];
  for (const v of arr) if (pred(v)) removed.push(v);
  return removed;
}
export function mixed() {
  const out = [];
  out.push(1);
  out.push('a');
  return out;
}
export function untouched(): number {
  const none = [];
  return none.length;
}
";
    let facts = facts(source)?;
    // TypeScript itself reports the evolving `any[]` at the declaration and at
    // a mutation receiver; only a later read shows the evolved type.
    assert_eq!(
        type_of(&facts, source, "removed", 0)?.display.as_deref(),
        Some("any[]"),
        "declaration reads as the evolving any[]"
    );
    assert_eq!(
        type_of(&facts, source, "removed", 2)?.display.as_deref(),
        Some("T[]"),
        "the final read is evolved"
    );
    let evolved = |needle: &str| -> Result<Option<String>, String> {
        let (start, end) = span_of(source, needle, 0)?;
        Ok(facts
            .evolved_array_type_id_at(FILE, start, end)
            .and_then(|id| facts.types.get(id))
            .and_then(|ty| ty.display.clone()))
    };
    assert_eq!(
        evolved("removed")?.as_deref(),
        Some("T[]"),
        "pushes of T evolve to T[]"
    );
    assert_eq!(
        evolved("out")?.as_deref(),
        Some("(string | number)[]"),
        "pushes of different types evolve to the union"
    );
    assert_eq!(
        evolved("none")?,
        None,
        "an array nothing is pushed to stays never[] and records nothing"
    );
    Ok(())
}

/// A branching recursive type is exponential in the structural depth, and every
/// instantiation is a new type, so only the expansion budget ends the walk.
#[test]
fn a_branching_recursive_type_stops_at_the_budget() -> Result<(), String> {
    let facts = facts(
        "type Grow<T> = { a: Grow<[T]>; b: Grow<[T, T]>; c: Grow<[T, T, T]> };\n\
         declare const root: Grow<1>;\n\
         export const seen = root;\n",
    )?;
    let count = facts.types.len();
    assert!(count < 20_000, "the walk expanded {count} types");
    Ok(())
}

/// Omitting spellings changes only [`TsType::display`]: every probed node gets
/// the same type id, kind and alias as in a spelled analysis.
#[test]
fn omitted_spellings_keep_every_kind_and_alias() -> Result<(), String> {
    let source = r#"
enum Color { Red, Green = "green" }
type Pick2<T, K extends keyof T> = { [P in K]: T[P] };
type IsString<T> = T extends string ? "yes" : "no";
class Box<T> { constructor(readonly value: T) {} }
interface Point { x: number; y: number; label?: string }
export function probe<T extends Point>(point: T, items: readonly (string | number)[]) {
  const picked: Pick2<Point, "x"> = { x: point.x };
  const boxed = new Box(items.map((item) => (typeof item === "string" ? item.length : item)));
  const tag: IsString<"a"> = "yes";
  const color = Color.Green;
  const pair = [point.label ?? "none", picked.x] as const;
  return { boxed, tag, color, pair, partial: {} as Partial<T> };
}
"#;
    let spelled = facts(source)?;
    let omitted = smelt_ts_types::analyze_with(
        vec![SourceInput::new(FILE, source)],
        smelt_ts_types::Spellings::Omitted,
    )
    .map_err(|error| error.to_string())?;
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
    let mut collector = ExpressionSpans { spans: Vec::new() };
    collector.visit_program(&parsed.program);
    assert!(parsed.diagnostics.is_empty(), "oxc parses the probe");
    assert!(
        collector.spans.len() > 30,
        "probe exercises many expressions: {}",
        collector.spans.len()
    );
    assert_eq!(
        spelled.types.len(),
        omitted.types.len(),
        "both analyses intern the same types"
    );
    for (start, end, label) in &collector.spans {
        let ids = (
            spelled.type_id_at(FILE, *start, *end),
            omitted.type_id_at(FILE, *start, *end),
        );
        assert_eq!(ids.0, ids.1, "`{label}` keeps its type id");
        let Some(id) = ids.0 else { continue };
        let (Some(with), Some(without)) = (spelled.types.get(id), omitted.types.get(id)) else {
            return Err(format!("`{label}` has no type"));
        };
        assert_eq!(with.kind, without.kind, "`{label}` keeps its kind");
        assert_eq!(with.alias, without.alias, "`{label}` keeps its alias");
        assert!(with.display.is_some(), "`{label}` is spelled by default");
        assert_eq!(without.display, None, "`{label}` carries no spelling");
    }
    Ok(())
}

/// The module of [`overload_calls_carry_their_instantiated_signature`]
/// declaring the overloaded `pick`.
const OVERLOADED_LIB: &str = "export function pick<T>(xs: readonly T[], at: number): T;\n\
    export function pick<A extends unknown[]>(...all: A): A;\n\
    export function pick(...args: unknown[]): unknown { return args; }\n\
    export function plain(n: number): number { return n; }\n";

/// The module of [`overload_calls_carry_their_instantiated_signature`]
/// calling it.
const OVERLOADED_MAIN: &str = "import { pick, plain } from \"./lib.ts\";\n\
    export const word = pick([\"a\"], 0);\n\
    export const pair = pick(\"b\", true);\n\
    export const all = pick(...[plain(1)]);\n";

/// Each call of an overloaded function carries the overload it resolved to, the
/// signature instantiated for it and its argument count, across modules; a call
/// of a function without overloads carries nothing.
#[test]
fn overload_calls_carry_their_instantiated_signature() -> Result<(), String> {
    let (lib, main) = (OVERLOADED_LIB, OVERLOADED_MAIN);
    let facts = analyze(vec![
        SourceInput::new("src/lib.ts", lib),
        SourceInput::new(FILE, main),
    ])
    .map_err(|error| error.to_string())?;
    let call = |needle: &str| {
        let (start, end) = span_of(main, needle, 0)?;
        Ok::<_, String>(facts.overload_call(FILE, start, end))
    };
    let spelled = |id: TsTypeId| {
        facts
            .types
            .get(id)
            .and_then(|ty| ty.display.clone())
            .unwrap_or_default()
    };
    let declared_at = |nth: usize| {
        let (start, _) = span_of(lib, "pick", nth)?;
        Ok::<_, String>(("src/lib.ts".to_owned(), start))
    };

    let word = call("pick([\"a\"], 0)")?.ok_or("no overload for the first call")?;
    assert_eq!(word.overload, declared_at(0)?, "the first overload");
    assert_eq!(
        word.arguments.as_ref().map(Vec::len),
        Some(2),
        "two arguments"
    );
    assert_eq!(
        spelled(word.signature.return_type),
        "string",
        "`T` is the element of the list passed"
    );
    assert_eq!(
        facts.calls_of_overload(&declared_at(0)?).len(),
        1,
        "one call reaches the first overload"
    );

    let pair = call("pick(\"b\", true)")?.ok_or("no overload for the second call")?;
    assert_eq!(pair.overload, declared_at(1)?, "the second overload");
    let params: Vec<String> = pair
        .signature
        .parameters
        .iter()
        .map(|param| spelled(param.ty))
        .collect();
    assert_eq!(
        params,
        ["string", "boolean"],
        "a rest parameter bound to a tuple is one parameter per element"
    );

    let all = call("pick(...[plain(1)])")?.ok_or("no overload for the spread call")?;
    assert_eq!(all.arguments, None, "a spread hides the argument types");
    assert!(call("plain(1)")?.is_none(), "`plain` has no overloads");
    Ok(())
}

/// A call's type arguments as text, and whether they are an overload's rather
/// than the implementation's.
type StatedCall = (Vec<String>, bool);

/// A generic call or `new` states each type parameter of the signature it
/// resolved to: explicit, inferred, a default, the source's own `unknown`, and
/// a class's at its constructor. The answer is the checker's, so a `T` only a
/// union explains (`either`) is that union, not one argument's type.
#[test]
fn a_generic_call_states_each_type_argument() -> Result<(), String> {
    let source = r#"
declare function same<T>(value: T): T;
declare function either<T>(first: T, others: T[]): T;
declare function tagged<T, Tag = string>(value: T, tag?: Tag): T;
declare function plain(value: number): number;
declare function pick<K>(key: K, all: true): K[];
declare function pick(key: string): string;
declare const mixed: (number | string)[];
declare const opaque: unknown;
class Box<T> { held: T; constructor(held: T) { this.held = held; } }
same("a" as string); same<number>(1); either(1, mixed); tagged(3);
same(opaque); same(JSON.parse("1")); plain(4); pick(true, true); pick("k"); new Box(2.5);
"#;
    let facts = facts(source)?;
    let stated = |needle: &str| -> Result<Option<StatedCall>, String> {
        let (start, end) = span_of(source, needle, 0)?;
        Ok(facts.instantiation(FILE, start, end).map(|found| {
            let arguments = found
                .arguments
                .iter()
                .map(|(name, ty)| {
                    let display = facts
                        .types
                        .get(*ty)
                        .and_then(|fact| fact.display.as_deref());
                    format!("{name} = {}", display.unwrap_or("?"))
                })
                .collect();
            (arguments, found.overload)
        }))
    };
    let own = |expected: &[&str]| {
        let arguments = expected.iter().map(|text| (*text).to_owned()).collect();
        Some((arguments, false))
    };
    assert_eq!(stated("same(\"a\" as string)")?, own(&["T = string"]));
    assert_eq!(stated("same<number>(1)")?, own(&["T = number"]));
    assert_eq!(stated("either(1, mixed)")?, own(&["T = string | number"]));
    assert_eq!(stated("tagged(3)")?, own(&["T = 3", "Tag = string"]));
    assert_eq!(stated("same(opaque)")?, own(&["T = unknown"]));
    assert_eq!(stated("same(JSON.parse(\"1\"))")?, own(&["T = any"]));
    assert_eq!(stated("new Box(2.5)")?, own(&["T = number"]));
    assert_eq!(stated("plain(4)")?, None, "`plain` is not generic");
    assert_eq!(
        stated("pick(true, true)")?,
        Some((vec!["K = boolean".to_owned()], true)),
        "an overload's parameters are not its implementation's"
    );
    assert_eq!(stated("pick(\"k\")")?, None, "this overload is not generic");
    Ok(())
}

/// A generic function used as a value is instantiated by the slot that takes
/// it; a callee is not a value, and a slot that is generic instantiates
/// nothing.
#[test]
fn a_generic_function_value_has_the_slot_that_instantiates_it() -> Result<(), String> {
    let source = r"
declare function twice<T>(value: T, step: (value: T) => T): T;
declare function either(step?: (value: string) => string): void;
declare function keep(step: <U>(value: U) => U): void;
declare function same<T>(value: T): T;
twice(2, /*a*/same); either(/*b*/same); keep(/*c*/same); /*d*/same(1);
const typed: (value: boolean) => boolean = /*e*/same;
const free = /*f*/same;
const spelled = /*g*/same<string>;
";
    let facts = facts(source)?;
    let slot = |mark: &str| -> Result<Option<String>, String> {
        let (_, start) = span_of(source, mark, 0)?;
        let found = facts.generic_value_slot(FILE, start, start.saturating_add(4));
        Ok(found
            .and_then(|id| facts.types.get(id))
            .and_then(|ty| ty.display.clone()))
    };
    let at = |text: &str| Some(text.to_owned());
    assert_eq!(slot("/*a*/")?, at("(value: number) => number"));
    assert_eq!(slot("/*b*/")?, at("(value: string) => string"));
    assert_eq!(slot("/*c*/")?, None, "the slot is itself generic");
    assert_eq!(slot("/*d*/")?, None, "a callee");
    assert_eq!(slot("/*e*/")?, at("(value: boolean) => boolean"));
    assert_eq!(slot("/*f*/")?, None, "no context");
    assert_eq!(slot("/*g*/")?, at("(value: string) => string"));
    Ok(())
}

/// A bracket access or a destructured key names the declared property its
/// constant string key does. A key that can be several strings, that may run
/// code, or that only an index signature answers names none.
#[test]
fn a_constant_key_names_the_declared_property() -> Result<(), String> {
    let source = r#"
interface Shape { run?: () => void; size: number; tags: string[] }
enum Keys { Size = "size" }
declare const shape: Shape;
declare const maybe: Shape | undefined;
declare const open: Record<string, number>;
declare const either: "run" | "size";
declare const holder: { readonly key: "size" };
declare function next(): "size";
const NAME = "size";
/*a*/shape["run"]; /*b*/shape[NAME]; /*c*/shape[(NAME)]; /*d*/shape[Keys.Size];
/*e*/maybe?.["size"]; /*f*/shape.tags["length"];
/*g*/shape[either]; /*h*/shape[next()]; /*i*/shape[holder.key]; /*j*/open["size"]; /*k*/open[NAME];
const { [/*l*/NAME]: size, [/*m*/either]: other } = shape;
/*n*/open["constructor"]; /*o*/shape["toString"];
"#;
    let facts = facts(source)?;
    let key = |mark: &str, text: &str| -> Result<Option<&str>, String> {
        let (_, start) = span_of(source, mark, 0)?;
        let length = u32::try_from(text.len()).map_err(|error| error.to_string())?;
        Ok(facts.declared_key(FILE, start, start.saturating_add(length)))
    };
    assert_eq!(key("/*a*/", "shape[\"run\"]")?, Some("run"));
    assert_eq!(key("/*b*/", "shape[NAME]")?, Some("size"));
    assert_eq!(key("/*c*/", "shape[(NAME)]")?, Some("size"));
    assert_eq!(key("/*d*/", "shape[Keys.Size]")?, Some("size"));
    assert_eq!(key("/*e*/", "maybe?.[\"size\"]")?, Some("size"));
    assert_eq!(key("/*f*/", "shape.tags[\"length\"]")?, Some("length"));
    assert_eq!(key("/*g*/", "shape[either]")?, None, "two keys");
    assert_eq!(key("/*h*/", "shape[next()]")?, None, "a call runs code");
    assert_eq!(key("/*i*/", "shape[holder.key]")?, None, "maybe a getter");
    assert_eq!(key("/*j*/", "open[\"size\"]")?, None, "an index signature");
    assert_eq!(key("/*k*/", "open[NAME]")?, None, "an index signature");
    assert_eq!(key("/*l*/", "NAME")?, Some("size"));
    assert_eq!(key("/*m*/", "either")?, None, "two keys");
    assert_eq!(key("/*n*/", "open[\"constructor\"]")?, None, "inherited");
    assert_eq!(key("/*o*/", "shape[\"toString\"]")?, None, "inherited");
    Ok(())
}

/// The members of `source`, each named once with a `m_` prefix, that a value
/// can lack although its type requires it, in the order they are declared.
fn missing(source: &str) -> Result<Vec<String>, String> {
    let facts = facts(source)?;
    let mut declared: Vec<(usize, &str)> = Vec::new();
    for (start, _) in source.match_indices("m_") {
        let name = source[start..]
            .split(|character: char| !character.is_alphanumeric() && character != '_')
            .next()
            .unwrap_or_default();
        if !declared.iter().any(|(_, known)| *known == name) {
            declared.push((start, name));
        }
    }
    Ok(declared
        .into_iter()
        .filter(|(start, _)| {
            // A quoted name starts at its quote.
            let quoted = source[..*start].ends_with('\'');
            u32::try_from(start.saturating_sub(usize::from(quoted)))
                .is_ok_and(|position| facts.member_may_be_missing(FILE, position))
        })
        .map(|(_, name)| name.to_owned())
        .collect())
}

/// Only the required members an asserted literal leaves out can be missing, in
/// every form a literal takes in the asserted value.
#[test]
fn members_an_asserted_literal_leaves_out_can_be_missing() -> Result<(), String> {
    let source = r"
interface Inner { m_innerKept: number; m_innerLeft: number }
interface Item { m_itemKept: number; m_itemLeft: number }
interface Late {
  m_name: string; m_tags: string[]; m_loose?: number;
  m_inner: Inner; m_items: Item[]; ['m_quoted']: number;
}
interface Untouched { m_untouched: string }
type Chosen = { m_chosen: number } | { m_other: string; m_otherLeft: string }
declare function take(late: Late | null): void
declare function choose(chosen: Chosen): void
take({ m_name: 'n', m_inner: { m_innerKept: 1 }, m_items: [{ m_itemKept: 1 }] } as Late)
choose({ m_other: 'o' } as Chosen)
function inline(): object {
  const value = { m_a: 1 } as { m_a: number; m_b: number }
  return [value].map((held) => held)
}
const whole: Untouched = { m_untouched: '' } as Untouched
";
    assert_eq!(
        missing(source)?,
        [
            "m_innerLeft",
            "m_itemLeft",
            "m_tags",
            "m_quoted",
            "m_otherLeft",
            "m_b"
        ]
    );
    Ok(())
}

/// A literal filled in before it is used as a whole lacks nothing, one only
/// looked at never becomes its type, and a type parameter declares no member.
#[test]
fn a_completed_or_only_inspected_literal_lacks_nothing() -> Result<(), String> {
    let source = r"
interface Filled { m_first: string; m_second: number }
interface Early { m_early: string; m_after: number }
interface Seen { m_seen: string }
interface Whole<T> { m_whole: T }
function fill(): Filled {
  const filled = {} as Filled
  filled.m_first = 'f'
  filled.m_second = 2
  return filled
}
declare function use(early: Early): void
function early(): void {
  const value = {} as Early
  value.m_early = 'e'
  use(value)
  value.m_after = 1
}
function look(): boolean {
  const seen = {} as Seen
  return 'm_seen' in seen
}
interface Sent { m_sent: string }
declare function send(value: unknown): void
const sent = {} as Sent
send(sent)
function make<T extends Whole<number>>(): T { return {} as T }
make<Whole<number>>()
";
    assert_eq!(missing(source)?, ["m_after"]);
    Ok(())
}

/// What a value lacks goes with it to the other types it is used at.
#[test]
fn a_missing_member_follows_the_value_to_other_types() -> Result<(), String> {
    let source = r"
interface Apart { m_apart: number }
interface Half { m_half: number; m_shared: number }
interface Shares { m_shared: number }
declare function apart(value: Apart): void
declare function share(value: Shares): void
declare function wrap(value: () => { m_shared: number }): void
const half = { m_half: 1 } as Half
share(half)
wrap(() => half)
apart({ m_apart: 1 })
";
    let facts = facts(source)?;
    let at = |text: &str, inside: &str| -> Result<bool, String> {
        let line = source.find(text).ok_or("no such declaration")?;
        let offset = source[line..].find(inside).ok_or("no such member")?;
        let start = u32::try_from(line + offset).map_err(|error| error.to_string())?;
        Ok(facts.member_may_be_missing(FILE, start))
    };
    assert!(at("interface Half", "m_shared")?);
    assert!(at("interface Shares", "m_shared")?);
    assert!(at("function wrap", "m_shared")?);
    assert!(!at("interface Half", "m_half")?);
    assert!(!at("interface Apart", "m_apart")?);
    Ok(())
}

/// A member that admits `undefined` can be missing from a value the checker did
/// not check against its type: an unchecked one at any depth, one that fills a
/// type parameter or passes a type predicate, one asserted from a type without
/// the member, and one the program deletes it from.
#[test]
fn an_unchecked_value_can_lack_a_member_holding_undefined() -> Result<(), String> {
    let source = r"
interface Inner { m_inner: number | undefined }
interface Read { m_read: string | undefined; m_text: string; m_nested: Inner[]; m_loose?: number }
interface Filled { m_filled: number | undefined }
interface Guarded { m_guarded: number | undefined }
interface Cast { m_cast: number | undefined; m_had: number | undefined }
interface Cut { m_cut: number | undefined; m_uncut: number | undefined }
interface Onward { m_cut: number | undefined }
interface Unrelated { m_kept: number | undefined }
interface Annotated { m_annotated: number | undefined }
interface Held<T> { m_held: T; m_maybe: T | undefined }
interface Looked { m_looked: number | undefined }
interface Written { m_written: number | undefined }
declare function read(value: Read): void
declare function onward(value: Onward): void
declare function each(run: (value: any) => void): void
declare const text: string
function parse<T>(): T { return JSON.parse(text) as T }
function guards(value: unknown): value is Guarded { return value !== null }
read(JSON.parse(text))
const held: Held<number | undefined> = JSON.parse(text)
const filled = parse<Filled>()
const cast = ({ m_had: 1 } as { m_had: number }) as Cast
const cut: Cut = { m_cut: 1, m_uncut: undefined }
delete cut.m_cut
onward(cut)
each((value: Annotated) => value)
const looked = 'm_looked' in ({} as Looked)
const written: Written = { m_written: undefined }
";
    assert_eq!(
        missing(source)?,
        [
            "m_inner",
            "m_read",
            "m_filled",
            "m_guarded",
            "m_cast",
            "m_cut",
            "m_annotated",
            "m_maybe",
            "m_looked",
        ]
    );
    Ok(())
}

/// A member is found however deep an assertion or a use at another type brings
/// it, and where a generic type holds ever larger instances of itself, every
/// member that admits `undefined` counts: what lies deeper was not looked at.
#[test]
fn a_member_can_be_lacked_at_any_depth() -> Result<(), String> {
    let nested = |name: &str, levels: usize, member: &str| {
        let open = "{ next: ".repeat(levels);
        format!(
            "type {name} = {open}{{ {member} }}{}\n",
            " }".repeat(levels)
        )
    };
    let asserted = [5, 23].map(|levels| {
        [
            nested("Own", levels, "a?: number"),
            nested("Deep", levels, "a?: number; m_deep: number | undefined"),
            "declare const own: Own\nexport const deep = own as Deep\n".to_owned(),
        ]
        .concat()
    });
    // The member asked about is the first one of its name.
    let used = [
        nested("Seen", 5, "m_same: number | undefined"),
        nested("Cast", 5, "m_same: number | undefined"),
        "interface Kept { m_kept: number | undefined }\ndeclare const text: string\n\
         const cast = JSON.parse(text) as Cast\nexport const seen: Seen = cast\n"
            .to_owned(),
    ]
    .concat();
    let endless = "interface Grow<T> { m_value: T | undefined; more: Grow<Grow<T>> }\n\
         interface Other { m_other: number | undefined; m_plain: number }\n\
         declare const text: string\nexport const grown = JSON.parse(text) as Grow<number>\n";
    for source in &asserted {
        assert_eq!(missing(source)?, ["m_deep"], "{source}");
    }
    assert_eq!(missing(&used)?, ["m_same"]);
    assert_eq!(missing(endless)?, ["m_value", "m_other"]);
    Ok(())
}

/// How a test over a file of shared cases ends.
type CaseResult = Result<(), Box<dyn std::error::Error>>;

/// The shared cases of `proofs/cases/keys.json`, which `AnTT` runs on its model:
/// each as a program whose types declare `tag`, use one another's values, take
/// an unchecked one and delete the property.
#[test]
fn a_member_is_lacked_as_the_proof_says() -> CaseResult {
    let cases: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proofs/cases/keys.json"
    )))?;
    let texts = |list: &serde_json::Value| -> Vec<String> {
        let items = list.as_array().into_iter().flatten();
        items
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect()
    };
    let list = cases
        .get("cases")
        .and_then(serde_json::Value::as_array)
        .ok_or("no cases")?;
    assert!(!list.is_empty(), "no cases");
    for case in list {
        let (members, plain) = (texts(&case["members"]), texts(&case["plain"]));
        let mut source = String::new();
        for name in &members {
            let ty = if plain.contains(name) {
                "number"
            } else {
                "number | undefined"
            };
            writeln!(
                source,
                "interface {name} {{ tag: {ty} }}\ndeclare const a{name}: {name}\ndeclare function to{name}(value: {name}): void"
            )?;
        }
        for pair in case["uses"].as_array().into_iter().flatten() {
            let names = texts(pair);
            let [from, to] = names.as_slice() else {
                return Err("a use is a pair".into());
            };
            writeln!(source, "to{to}(a{from} as {to})")?;
        }
        for name in texts(&case["unchecked"]) {
            writeln!(source, "to{name}(JSON.parse(''))")?;
        }
        if case["deleted"] == true {
            writeln!(
                source,
                "delete a{}.tag",
                members.last().ok_or("no members")?
            )?;
        }
        let facts = facts(&source)?;
        let mut lacked = Vec::new();
        for name in &members {
            let declared = format!("interface {name} {{ ");
            let start = source.find(&declared).ok_or("no such type")? + declared.len();
            if facts.member_may_be_missing(FILE, u32::try_from(start)?) {
                lacked.push(name.clone());
            }
        }
        assert_eq!(lacked, texts(&case["lacked"]), "{}\n{source}", case["name"]);
    }
    Ok(())
}

/// The tuple types of `source`, each written once after a `/*name*/`, that have
/// a shared value.
fn shared(facts: &TsTypeFacts, source: &str) -> Vec<String> {
    source
        .match_indices("*/[")
        .filter(|(end, _)| {
            u32::try_from(end.saturating_add(2))
                .is_ok_and(|start| facts.tuple_is_shared(FILE, start))
        })
        .filter_map(|(end, _)| Some(source[..end].rsplit_once("/*")?.1.to_owned()))
        .collect()
}

/// `toBe` compares by identity, behind a modifier too.
#[test]
fn a_tuple_an_expectation_compares_is_shared() -> Result<(), String> {
    let source = r"
declare function expect(value: unknown): Matchers;
interface Matchers { not: Matchers; toBe(value: unknown): void; toEqual(value: unknown): void }
const same: /*same*/[number, 1] = [1, 1]; expect(same).toBe(same)
const other: /*other*/[number, 2] = [1, 2]; expect(other).not.toBe(other)
const equal: /*equal*/[number, 3] = [1, 3]; expect(equal).not.toEqual(equal)
";
    assert_eq!(shared(&facts(source)?, source), ["same", "other"]);
    Ok(())
}

/// The pattern of an assignment has the type of what it takes apart, not the one
/// of the literal it is spelled as.
#[test]
fn an_assignment_pattern_has_the_type_of_its_value() -> Result<(), String> {
    let source = r"
declare let n: number | null;
declare let s: string;
declare let rest: (string | number)[];
declare const rows: (number | null)[][];
declare const nested: [[string, number], [string, number]?];
[n = 0] = [null] as (number | null)[];
for ([n = 1] of rows) n;
[[s, n]] = nested;
[, [s, n = 2] = ['d', 5]] = nested;
[...[s, n = 3]] = nested[0];
({ a: [s, n = 4] } = { a: nested[0] });
[s, ...rest] = nested[0];
const written = [n = 6];
";
    let facts = facts(source)?;
    let pair = "[string, number]";
    for (pattern, expected) in [
        ("[n = 0]", "(number | null)[]"),
        ("[n = 1]", "(number | null)[]"),
        (
            "[[s, n]]",
            "[[string, number], ([string, number] | undefined)?]",
        ),
        ("[s, n]", pair),
        ("[s, n = 2]", pair),
        ("[s, n = 3]", pair),
        ("[s, n = 4]", pair),
        ("[s, ...rest]", pair),
        ("[n = 6]", "number[]"),
    ] {
        assert_eq!(
            type_of(&facts, source, pattern, 0)?.display.as_deref(),
            Some(expected),
            "{pattern}"
        );
    }
    Ok(())
}

/// A tuple with an optional element is shared where something counts its
/// elements: in the function that declares it, or in a generic one that a call
/// takes at it, directly or through another generic function. One only spread
/// into fixed parameters stays a tuple, as does one without optional elements.
#[test]
fn a_tuple_whose_elements_are_counted_is_shared() -> Result<(), String> {
    let source = r"
function own(...args: /*own*/[a: number, b?: string]): number { return args.length; }
function read(...args: /*read*/[a: number, b?: boolean]): number { return args[0]; }
function full(...args: /*full*/[a: number, b: string]): number { return args.length; }
declare function fixed(a: number, b?: bigint): void;
function hand(...args: /*hand*/[a: number, b?: bigint]): void { fixed(...args); }

function count<A extends unknown[]>(...args: A): number { return args.length; }
function pass<B extends unknown[]>(...args: B): number { return count<B>(...args); }
function skip<C extends unknown[]>(...args: C): void {}
type Direct = /*direct*/[a: string, b?: number];
type Through = /*through*/[a: string, b?: boolean];
type Uncounted = /*uncounted*/[a: string, b?: string];
count<Direct>('a');
pass<Through>('a');
skip<Uncounted>('a');

function wrap<D extends unknown[]>(f: (...args: D) => void): (...args: D) => void { return (...args) => f(...args); }
type Given = /*given*/[a: symbol, b?: number];
type Named = /*named*/[a: symbol, b?: string];
wrap<Given>(function () { arguments.length; });
wrap<Named>((a, b) => {});
";
    assert_eq!(
        shared(&facts(source)?, source),
        ["own", "direct", "through", "given"]
    );
    Ok(())
}

/// Every use that can tell `[1]` from `[1, undefined]` counts, also one that
/// asks through a rest, a loop, a text, a key or a type which says nothing about
/// the length. One that reads an element, hands the tuple to another tuple or
/// asks for its truth does not.
#[test]
fn a_use_that_can_tell_how_many_elements_there_are_counts() -> Result<(), String> {
    let source = r"
declare function text(value: unknown): string;
declare function list(value: (number | undefined)[]): void;
function rest(...args: /*rest*/[a: 1, b?: number]): void { const [first, ...others] = args; }
function length(...args: /*length*/[a: 2, b?: number]): void { const { length: many } = args; }
function template(...args: /*template*/[a: 3, b?: number]): string { return `${args}`; }
function loop(...args: /*loop*/[a: 4, b?: number]): void { for (const item of args) item; }
function keys(...args: /*keys*/[a: 5, b?: number]): void { for (const key in args) key; }
function copied(...args: /*copied*/[a: 6, b?: number]): object { return { ...args }; }
function present(...args: /*present*/[a: 7, b?: number]): boolean { return 1 in args; }
function erased(...args: /*erased*/[a: 8, b?: number]): string { return text(args); }
function within(...args: /*within*/[a: 9, b?: number]): string { return text({ args }); }
function listed(...args: /*listed*/[a: 10, b?: number]): void { list(args); }
function joined(...args: /*joined*/[a: 11, b?: number]): string { return args.join(); }

function element(...args: /*element*/[a: 12, b?: number]): number { return args[0]; }
function pattern(...args: /*pattern*/[a: 13, b?: number]): void { const [first, second] = args; }
function truth(...args: /*truth*/[a: 14, b?: number]): boolean { return !args; }
function answered(...args: /*answered*/[a: 15, b?: number]): /*answer*/[a: 15, b?: number] { return args; }
";
    assert_eq!(
        shared(&facts(source)?, source),
        [
            "rest", "length", "template", "loop", "keys", "copied", "present", "erased", "within",
            "listed", "joined"
        ]
    );
    Ok(())
}

/// A write, an identity test and a computed index share the tuple type they
/// see, and every type its values come from; a value only read stays one.
#[test]
fn a_tuple_the_program_can_tell_from_a_copy_is_shared() -> Result<(), String> {
    let source = r"
const written: /*written*/[number, 1] = [1, 1]; written[0] = 2
const compared: /*compared*/[number, 2] = [1, 2]; const same = compared === compared
const chosen: /*switched*/[number, 3] = [1, 3]; switch (chosen) { case chosen: break }
const key: /*key*/[number, 4] = [1, 4]; new Map([[key, 1]]).get(key)
const at: /*indexed*/[number, 5] = [1, 5]; let i = 0; const item = at[1 - i]
const patterned: /*patterned*/[number, 6] = [1, 6]; [patterned[0]] = [2]
const loose: /*erased*/[number, 7] = [1, 7]; const any: any = loose; any[0] = 2
const list: /*list*/[number, 8] = [1, 8]; const all: number[] = list; all.push(3)
function change(items: number[]): void { items.sort() }
const cut: /*cut*/[number, 11] = [1, 11]; cut.length = 2
const passed: /*passed*/[number, 9] = [1, 9]; change(passed)
const read: /*read*/[number, 10] = [1, 10]; const [a, b] = read; const sum = a + b + read[0]
const numbers: number[] = read; const first = numbers[0]
for (const [name, value] of Object.entries({ a: 1 })) console.log(name, value)
";
    assert_eq!(
        shared(&facts(source)?, source),
        [
            "written",
            "compared",
            "switched",
            "key",
            "indexed",
            "patterned",
            "erased",
            "list",
            "cut",
            "passed"
        ]
    );
    Ok(())
}

/// A tuple of different elements one of which is a type parameter stays a
/// value, and so does one a module exports to Python.
#[test]
fn a_tuple_no_list_holds_stays_a_value() -> Result<(), String> {
    let generic = r"
function tag<T>(item: T): void { const made: /*generic*/[T, number] = [item, 0]; made[1] = 5 }
function both<T>(item: T): void { const made: /*one*/[T, T] = [item, item]; made[1] = item }
";
    assert_eq!(shared(&facts(generic)?, generic), ["one"]);
    let exported = r"
export function grown(): /*exported*/[number, 1] { const span: /*same*/[number, 1] = [1, 1]; span[0] = 2; return span }
function own(): void { const span: /*own*/[number, 2] = [1, 2]; span[0] = 2 }
";
    assert_eq!(
        shared(&facts(exported)?, exported),
        ["exported", "same", "own"]
    );
    let read = analyze(vec![SourceInput::new(FILE, exported).read_by_python(true)])
        .map_err(|error| error.to_string())?;
    assert_eq!(shared(&read, exported), ["own"]);
    Ok(())
}

/// The kind (`tuple` or `list`) of a type of `proofs/cases/tuples.json`, and
/// the types it holds.
type CaseShape<'case> = (&'case str, &'case [serde_json::Value]);

/// The shape of a type that is not a plain name.
fn case_shape(ty: &serde_json::Value) -> Option<CaseShape<'_>> {
    let (kind, held) = ty.as_array()?.split_first()?;
    Some((kind.as_str()?, held))
}

/// The TypeScript text of a type of `proofs/cases/tuples.json`.
fn case_type(ty: &serde_json::Value) -> String {
    let Some((kind, held)) = case_shape(ty) else {
        return ty.as_str().unwrap_or_default().to_owned();
    };
    let texts: Vec<String> = held.iter().map(case_type).collect();
    if kind == "tuple" {
        format!("[{}]", texts.join(", "))
    } else {
        format!("({})[]", texts.join(" | "))
    }
}

/// `value` where `path` says inside a new value of the case's type `ty`:
/// `[[value]]` for `[0][0]`, with the other positions of a tuple left unset.
fn wrapped(value: &str, path: &[usize], ty: &serde_json::Value) -> String {
    let Some((index, inner)) = path.split_first() else {
        return value.to_owned();
    };
    let (kind, held) = case_shape(ty).unwrap_or(("any", &[]));
    let (at, after) = if kind == "tuple" {
        (*index, held.len().saturating_sub(index.saturating_add(1)))
    } else {
        (0, 0)
    };
    let element_ty = held.get(at).unwrap_or(&serde_json::Value::Null);
    let unset = "undefined as never".to_owned();
    let elements: Vec<String> = std::iter::repeat_n(unset.clone(), *index)
        .chain([wrapped(value, inner, element_ty)])
        .chain(std::iter::repeat_n(unset, after))
        .collect();
    format!("[{}]", elements.join(", "))
}

/// One case as a program: `flows` hands a value from place to place, and
/// `writes` writes into one.
fn case_program(case: &serde_json::Value) -> String {
    let mut program = String::new();
    let places = &case["places"];
    for (name, ty) in places.as_object().into_iter().flatten() {
        let spelled = case_type(ty);
        let _ = writeln!(
            program,
            "let {name}: /*{name}*/{spelled} = undefined as never"
        );
    }
    for flow in case["flows"].as_array().into_iter().flatten() {
        let end = |at: usize| flow.get(at).and_then(|place| place.as_str());
        let source = end(0).unwrap_or_default();
        let target = end(1).unwrap_or_default();
        let (name, steps) = target.split_once('[').unwrap_or((target, ""));
        let path: Vec<usize> = steps
            .split(['[', ']'])
            .filter_map(|index| index.parse().ok())
            .collect();
        let value = wrapped(
            source,
            &path,
            places.get(name).unwrap_or(&serde_json::Value::Null),
        );
        let _ = writeln!(program, "{name} = {value}");
    }
    for place in case["writes"].as_array().into_iter().flatten() {
        let place_text = place.as_str().unwrap_or_default();
        let _ = writeln!(program, "{place_text}[0] = undefined as never");
    }
    program
}

/// The cases that the model of this rule answers too
/// (`proofs/src/Tuples.antt`), each as a program.
#[test]
fn a_tuple_is_shared_as_its_proof_says() -> Result<(), String> {
    let text = include_str!("../../../proofs/cases/tuples.json");
    let cases: serde_json::Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let mut answers = BTreeSet::new();
    let mut wrong = Vec::new();
    let listed = cases.get("cases").and_then(serde_json::Value::as_array);
    for case in listed.into_iter().flatten() {
        let program = case_program(case);
        let asked = case["ask"].as_str().unwrap_or_default();
        let is_shared = shared(&facts(&program)?, &program)
            .iter()
            .any(|name| name == asked);
        let answer = if is_shared { "shared" } else { "value" };
        if case["answer"].as_str() != Some(answer) {
            wrong.push(format!("{}: {answer}\n{program}", case["name"]));
        }
        answers.insert(answer);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(answers, BTreeSet::from(["shared", "value"]));
    Ok(())
}

/// A type that grows with every step has no end to compare: some flow is not
/// known, so every tuple is shared.
#[test]
fn a_type_without_an_end_shares_every_tuple() -> Result<(), String> {
    let source = r"
interface Nest<T> { held: T; inner: Nest<T[]> }
interface Twin<T> { held: T; inner: Twin<T[]> }
declare let from: Nest<number>
declare let to: Twin<string | number>
to = from
const read: /*read*/[number, number] = [1, 2]
console.log(read[0])
";
    assert_eq!(shared(&facts(source)?, source), ["read"]);
    Ok(())
}

/// A key of a prototype's members may be computed: it has no text to look a
/// read of the member up by, and the others are found still.
#[test]
fn a_computed_key_given_to_a_prototype_has_no_name() -> Result<(), String> {
    let source = "const mark = Symbol(\"mark\");\n\
        Object.assign(Array.prototype, { [mark]: 1, [\"at\"]: () => 1 });\n\
        export const read = [1].at(0);\n";
    let facts = facts(source)?;
    let (start, _) = span_of(source, "at(0)", 0)?;
    assert_eq!(facts.prototype_owner(FILE, start), Some("Array"));
    Ok(())
}

/// Only a program that reads what a `() => void` answers keeps the answer, so one that
/// does not is emitted as before.
#[test]
fn a_void_answer_counts_where_it_is_read() -> Result<(), String> {
    let declared = "const f: () => void = () => 2;\nfunction nothing(): void {}\nfunction pass(): void { return f(); }\n";
    for (used, is_read) in [
        ("f();", false),
        ("void f();", false),
        ("[1].forEach((item) => f());", false),
        ("const later: () => void = () => f();", false),
        ("for (f(); ; f()) { break; }", false),
        ("console.log(nothing());", false),
        ("console.log(console.log(1));", false),
        ("console.log(f());", true),
        ("console.log(pass());", true),
        ("const kept = f();", true),
        ("[1].map(() => f());", false),
        ("console.log([1].map(() => f()));", true),
        ("const other: () => unknown = () => { return f(); };", true),
        ("f() ?? 1;", true),
        // Handed on as itself.
        ("[1].map(f);", false),
        ("console.log([1].map(f));", true),
        ("Promise.resolve(1).then(f);", false),
        ("const kept = Promise.resolve(1).then(f);", true),
        ("const other: () => unknown = f;", true),
        ("const other: () => void = f;", false),
        ("const held: { run: () => unknown } = { run: f };", true),
        ("const any: any = f;", true),
        ("console.log([1].map(nothing));", false),
        // A body that returns nothing, itself or through another.
        (
            "const log = (): void => nothing(); console.log(log());",
            false,
        ),
        (
            "const log = (): void => { return undefined; }; console.log(log());",
            false,
        ),
        (
            "const again = (): void => again(); console.log(again());",
            false,
        ),
        // A variable may hold another function by the time it is called.
        (
            "let log = (): void => {}; log = () => 3; console.log(log());",
            true,
        ),
    ] {
        let source = format!("{declared}{used}\n");
        assert_eq!(facts(&source)?.reads_void_results(), is_read, "{used}");
    }
    Ok(())
}

/// The keys of the object literal `literal`, joined, with a `?` where their order varies.
fn keys_of(declared: &str, literal: &str) -> Result<String, String> {
    let source = format!("{declared}\nconst made = {literal};\n");
    let facts = facts(&source)?;
    let TsTypeKind::Object(object) = &type_of(&facts, &source, literal, 0)?.kind else {
        return Err(format!("`{literal}` is not an object"));
    };
    let names = object.properties.iter().map(|key| key.name.as_str());
    let vary = if object.keys_vary { "?" } else { "" };
    Ok(format!("{}{vary}", names.collect::<Vec<_>>().join(",")))
}

/// Which keys a spread writes, by the type of its source. `?` stands for an order that
/// varies.
#[test]
fn a_spread_literal_lists_its_keys_as_written() -> Result<(), String> {
    let declared =
        "interface A { a: number } interface B { b: string } interface Late { o?: string }
interface Sub extends B { s: number }
class Base { x = 1; run(): number { return 1; } get twice(): number { return 2; } }
class Derived extends Base { y = 2; private hidden = 3; }
declare const ab: A & B; declare const ao: A & Late & B; declare const sub: Sub;
declare const derived: Derived; declare const name: string; declare const maybe: B | undefined;
declare const loose: object; declare const whatever: any;
declare const counts: Record<string, number>; declare const list: number[];
declare const both: A & Record<string, number>;";
    for (literal, keys) in [
        ("{ ...ab, t: 1 }", "a,b,t"),
        ("{ ...ao, o: 'set' }", "a,o,b?"),
        ("{ ...sub, t: 1 }", "b,s,t"),
        ("{ ...derived, t: 1 }", "x,y,t"),
        ("{ ...derived, run: 1, twice: 2 }", "x,y,run,twice"),
        ("{ ...(name && { name }), t: 1 }", "name,t"),
        ("{ ...(name && { name }), t: 1, name }", "name,t?"),
        ("{ ...maybe, t: 1 }", "b,t"),
        ("{ ...loose, t: 1 }", "t?"),
        ("{ ...counts, t: 1 }", "t?"),
        ("{ ...both, t: 1 }", "a,t?"),
        ("{ b: 1, 2: 'two' }", "b,2?"),
    ] {
        assert_eq!(keys_of(declared, literal)?, keys, "{literal}");
    }
    // The checker lists the methods of an array too.
    assert!(keys_of(declared, "{ ...list, t: 1 }")?.ends_with("t?"));
    Ok(())
}

/// The shared cases of `proofs/cases/key_orders.json`, which `AnTT` runs on its model:
/// each as a literal whose spreads have a source with those keys.
#[test]
fn the_keys_of_a_literal_are_in_the_order_of_the_proof() -> CaseResult {
    let cases: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proofs/cases/key_orders.json"
    )))?;
    let list = cases
        .get("cases")
        .and_then(serde_json::Value::as_array)
        .ok_or("no cases")?;
    assert!(!list.is_empty(), "no cases");
    for case in list {
        let mut declared = String::new();
        let mut parts = Vec::new();
        for part in case["parts"].as_array().ok_or("no parts")? {
            let source = format!("source{}", parts.len());
            if let Some(keys) = part.as_array() {
                write!(declared, "declare const {source}: {{ ")?;
                for key in keys.iter().filter_map(serde_json::Value::as_str) {
                    let name = key.trim_end_matches('?');
                    let absent = if name == key { "" } else { "?" };
                    write!(declared, "'{name}'{absent}: number; ")?;
                }
                writeln!(declared, "}};")?;
                parts.push(format!("...{source}"));
            } else if part == "..." {
                writeln!(declared, "declare const {source}: object;")?;
                parts.push(format!("...{source}"));
            } else {
                parts.push(format!("'{}': 1", part.as_str().ok_or("no key")?));
            }
        }
        let literal = format!("{{ {} }}", parts.join(", "));
        let source = format!("{declared}const made = {literal};\n");
        let facts = facts(&source)?;
        let TsTypeKind::Object(object) = &type_of(&facts, &source, &literal, 0)?.kind else {
            return Err(format!("`{literal}` is not an object").into());
        };
        let order = (!object.keys_vary).then(|| {
            let keys = object.properties.iter();
            keys.map(|key| format!("{}{}", key.name, if key.optional { "?" } else { "" }))
                .collect::<Vec<_>>()
        });
        assert_eq!(serde_json::json!(order), case["order"], "{}", case["name"]);
    }
    Ok(())
}

/// A function without a written result type answers what the places it goes to by name
/// expect, where that is its own answer under a name.
#[test]
fn a_function_handed_on_by_name_answers_what_its_place_expects() -> Result<(), String> {
    for (used, expected) in [
        ("const page: { x: () => Box } = { x: f };", Some("Box")),
        (
            "function make(): { x: () => Box } { return { x: f }; }",
            Some("Box"),
        ),
        ("const g: (() => Box) | undefined = f;", Some("Box")),
        ("const g: () => Wide = f;", Some("Wide")),
        ("const g: () => Box = f; const h: () => Wide = f;", None),
        (
            "const g: () => Box = f; const h: () => unknown = f;",
            Some("Box"),
        ),
        ("const g: () => unknown = f;", None),
        // It answers more than the place expects.
        ("const g: () => Part = f;", None),
        ("const g: () => Turned = f;", None),
        ("const b: Box = f();", None),
        ("const g = f; const h: () => Box = g;", Some("Box")),
    ] {
        let source = format!(
            "interface Box {{ value: string; n: number }}
interface Wide {{ value: string; n: number; more?: number }}
interface Part {{ value: string }}
interface Turned {{ n: number; value: string }}
const f = () => ({{ value: 'a', n: 1 }});
{used}
export {{}};\n"
        );
        let facts = facts(&source)?;
        let (start, end) = span_of(&source, "() => ({ value: 'a', n: 1 })", 0)?;
        let placed = facts
            .placed_result(FILE, start, end)
            .and_then(|id| facts.types.get(id))
            .and_then(|ty| ty.display.as_deref());
        assert_eq!(placed, expected, "{used}");
    }
    Ok(())
}

/// A callback of a generic call answers what the place of the call's own answer expects
/// of it, also through a method that answers the same list and through a constant.
#[test]
fn a_callback_answers_what_the_place_of_the_call_expects() -> Result<(), String> {
    for (used, expected) in [
        (
            "function rows(): Box[] { return xs.map(CALLBACK); }",
            Some("Box"),
        ),
        (
            "const rows: readonly Box[] = xs.map(CALLBACK);",
            Some("Box"),
        ),
        ("const rows: Iterable<Box> = xs.map(CALLBACK);", Some("Box")),
        (
            "function rows(): Box[] { return xs.map(CALLBACK).sort().slice(1); }",
            Some("Box"),
        ),
        (
            "function rows(): Box[] { const all = xs.map(CALLBACK); all.sort(); return all; }",
            Some("Box"),
        ),
        (
            "const held: { rows: Box[] } = { rows: xs.map(CALLBACK) };",
            Some("Box"),
        ),
        (
            "const rows: Box[] = Array.from({ length: 2 }, CALLBACK);",
            Some("Box"),
        ),
        (
            "const row: Promise<Box> = Promise.resolve(1).then(CALLBACK);",
            Some("Box"),
        ),
        ("const made: Box = make(CALLBACK);", Some("Box")),
        (
            "const made: Map<string, Box> = keyed(CALLBACK);",
            Some("Box"),
        ),
        ("const rows = xs.map(CALLBACK);", None),
        ("const rows: unknown = xs.map(CALLBACK);", None),
        ("const rows: Part[] = xs.map(CALLBACK);", None),
        ("const first: Part = xs.map(CALLBACK)[0]!;", None),
    ] {
        let callback = "() => ({ value: 'a', n: 1 })";
        let source = format!(
            "interface Box {{ value: string; n: number }}
interface Part {{ value: string }}
declare const xs: number[];
declare function make<T>(f: () => T): T; declare function keyed<V>(f: () => V): Map<string, V>;
{}
export {{}};\n",
            used.replace("CALLBACK", callback)
        );
        let facts = facts(&source)?;
        let (start, end) = span_of(&source, callback, 0)?;
        let placed = facts
            .placed_result(FILE, start, end)
            .and_then(|id| facts.types.get(id))
            .and_then(|ty| ty.display.as_deref());
        assert_eq!(placed, expected, "{used}");
    }
    Ok(())
}
