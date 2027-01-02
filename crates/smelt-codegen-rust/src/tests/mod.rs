//! Crate integration tests for Rust codegen.

use super::*;
use smelt_frontend_py as py_frontend;
use smelt_frontend_ts::HirCtx;

#[path = "../../tests/harness/checked_lowering.rs"]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the integration-test binaries share the module, which reach it through `crate::harness`"
)]
mod checked_lowering;
use checked_lowering::to_hir;
use smelt_hir::FileId;
use smelt_mir::HirOrigin;
use smelt_stdlib::BackendDependency;

use crate::crate_builder::generated_deps;
use crate::deps::GeneratedDep;
use crate::emitter::EmitContext;
use crate::runtime_demand::{Need, RuntimeDemand};

/// Converts TypeScript source to generated Rust source.
/// Returns the generated program below the fixed runtime prelude.
///
/// The emitter writes a `// @smelt:prelude-end` sentinel between the shared
/// runtime prelude (which contains its own `loop`s and helpers) and the lowered
/// program, so structural assertions that count Rust constructs must look only
/// at the program half.
fn program_body(source: &str) -> &str {
    source
        .split_once("// @smelt:prelude-end")
        .map_or(source, |(_, program)| program)
}

/// Returns the full text of the emitted function `name`, from its signature to
/// its closing brace, with each line's indentation removed.
///
/// A test that means "this function is emitted with exactly this signature and
/// body" compares against the whole item, so unrelated text elsewhere in the
/// crate cannot satisfy it.
#[track_caller]
fn rust_fn(source: &str, name: &str) -> String {
    let mut lines = program_body(source)
        .lines()
        .map(str::trim)
        .skip_while(|line| !declares_fn(line, name));
    let Some(signature) = lines.next() else {
        panic!("no emitted function named `{name}`:\n{source}");
    };
    let mut depth = brace_delta(signature);
    let mut item = vec![signature];
    for line in lines {
        if depth == 0_i32 && item.iter().any(|seen| seen.contains('}')) {
            break;
        }
        item.push(line);
        depth = depth.saturating_add(brace_delta(line));
    }
    assert!(
        depth == 0_i32,
        "emitted function `{name}` has no closing brace:\n{source}"
    );
    item.join("\n")
}

/// Whether a trimmed line of Rust opens the definition of function `name`.
fn declares_fn(line: &str, name: &str) -> bool {
    let without_pub = line.strip_prefix("pub ").unwrap_or(line);
    let without_async = without_pub.strip_prefix("async ").unwrap_or(without_pub);
    without_async
        .strip_prefix("fn ")
        .and_then(|rest| rest.strip_prefix(name))
        .is_some_and(|rest| rest.starts_with(['(', '<']))
}

/// Whole generated declarations named by `specs`, joined by a blank line, for a
/// test whose requirement is the exact emitted type or body.
///
/// A spec is `fn NAME` (the whole function), `sig NAME` (only its signature, for a
/// claim about the ABI that must not pin the body), or the text a declaration
/// starts with (`struct Foo`, `impl Bar for Foo`, `trait Foo`, `enum Foo`).
#[track_caller]
fn rust_items(source: &str, specs: &[&str]) -> String {
    let items: Vec<String> = specs
        .iter()
        .map(|spec| {
            if let Some(name) = spec.strip_prefix("fn ") {
                rust_fn(source, name)
            } else if let Some(name) = spec.strip_prefix("sig ") {
                let item = rust_fn(source, name);
                let first = item.lines().next().unwrap_or_default();
                first.strip_suffix(" {").unwrap_or(first).to_owned()
            } else {
                rust_declaration(source, spec)
            }
        })
        .collect();
    items.join("\n\n")
}

/// The generated declaration whose text begins with `prefix`, ignoring a leading
/// `pub`, with each line's indentation removed.
#[track_caller]
fn rust_declaration(source: &str, prefix: &str) -> String {
    let mut lines = program_body(source)
        .lines()
        .map(str::trim)
        .skip_while(|line| {
            !line
                .strip_prefix("pub ")
                .unwrap_or(line)
                .starts_with(prefix)
        })
        .peekable();
    assert!(
        lines.peek().is_some(),
        "no generated declaration starting `{prefix}`:\n{source}"
    );
    let mut depth = 0_i32;
    let mut item = Vec::new();
    for line in lines {
        item.push(line);
        depth += brace_delta(line);
        if depth == 0_i32 && (line.contains('}') || line.ends_with(';')) {
            return item.join("\n");
        }
    }
    panic!("declaration `{prefix}` has no end:\n{source}");
}

/// Net `{`/`}` count of one line of Rust, ignoring braces in string literals.
fn brace_delta(line: &str) -> i32 {
    let mut delta = 0_i32;
    let mut in_string = false;
    let mut escaped = false;
    for character in line.chars() {
        match (in_string, escaped, character) {
            (true, true, _) => escaped = false,
            (true, false, '\\') => escaped = true,
            (_, false, '"') => in_string = !in_string,
            (false, _, '{') => delta = delta.saturating_add(1_i32),
            (false, _, '}') => delta = delta.saturating_sub(1_i32),
            _ => {}
        }
    }
    delta
}

/// Shared TypeScript prelude for the callable-interface overload tests.
///
/// It mirrors the shape es-toolkit's `curry` declares: a callable interface with
/// several overloads, an implementation whose declared return type is the
/// intersection of a plain callable and its own properties (which is how the
/// underlying function object is modeled), and an overload signature that
/// narrows that value to the interface.
const CALLABLE_OVERLOAD_PRELUDE: &str = r"
const curryPlaceholder: unique symbol = Symbol('curry.placeholder');
type __ = typeof curryPlaceholder;

interface Curried1<T1, R> {
  (): Curried1<T1, R>;
  (t1: T1): R;
}

interface Curried2<T1, T2, R> {
  (): Curried2<T1, T2, R>;
  (t1: T1): Curried1<T2, R>;
  (t1: __, t2: T2): Curried1<T1, R>;
  (t1: T1, t2: T2): R;
}

export function curry2<T1, T2, R>(fn: (a: T1, b: T2) => R): Curried2<T1, T2, R>;
export function curry2(fn: (...args: any[]) => any): ((...args: any[]) => any) & { placeholder: unknown } {
  const wrapper = function (...args: any[]): any {
    return fn(args[0], args[1]);
  };
  wrapper.placeholder = curryPlaceholder;
  return wrapper;
}

export interface ArityReporter {
  (): string;
  (t1: number): number;
}

export function arityReporter(): ArityReporter;
export function arityReporter(): ((...args: any[]) => any) & { placeholder: unknown } {
  const wrapper = function (...args: any[]): any {
    return String(args.length);
  };
  wrapper.placeholder = curryPlaceholder;
  return wrapper;
}

export interface ByArgumentType {
  (value: string): string;
  (value: number): number;
}

export function byArgumentType(): ByArgumentType;
export function byArgumentType(): ((...args: any[]) => any) & { placeholder: unknown } {
  const wrapper = function (value: any): any {
    return value;
  };
  wrapper.placeholder = curryPlaceholder;
  return wrapper;
}
";

fn source_for(ts: &str) -> String {
    source_in(HirCtx::new(), ts)
}

/// [`source_for`] after the pass over the declarations that the transpiler runs
/// first, which types the getters of a class for its own bodies.
fn predeclared_source_for(ts: &str) -> String {
    let mut ctx = HirCtx::new();
    let declared = smelt_frontend_ts::predeclare_type_declarations_with_path(
        ts,
        FileId(0),
        "<memory>",
        &mut ctx,
    );
    assert!(declared.is_ok(), "predeclaration failed: {declared:?}");
    source_in(ctx, ts)
}

/// Lowers TypeScript `ts` in `ctx`, optimizes it and emits its Rust source.
fn source_in(mut ctx: HirCtx, ts: &str) -> String {
    if let Err(errors) = to_hir(ts, FileId(0), &mut ctx) {
        panic!("HIR lowering failed: {errors:?}");
    }
    let lowered = |krate: &smelt_hir::Crate| {
        let mut mir = match smelt_mir::lower_hir(krate) {
            Ok(mir) => mir,
            Err(_) => panic!("MIR lowering failed"),
        };
        smelt_mir::opt::optimize(&mut mir);
        mir
    };
    let first = PlannedMir::from(lowered(&ctx.krate));
    let mir = with_facts_of(&ctx.krate, &first)
        .map_or_else(|| first.into_mir(), |asking| lowered(&asking));
    match emit_source(&mir) {
        Ok(source) => source,
        Err(err) => panic!("Rust source: {err}"),
    }
}

/// Converts Python source to generated Rust source.
fn source_for_py(py: &str) -> String {
    let mut ctx = py_frontend::HirCtx::new();
    assert!(py_frontend::to_hir(py, FileId(0), &mut ctx).is_ok(), "HIR");
    let mut mir = match smelt_mir::lower_hir(&ctx.krate) {
        Ok(mir) => mir,
        Err(_) => panic!("MIR lowering failed"),
    };
    smelt_mir::opt::optimize(&mut mir);
    match emit_source(&mir) {
        Ok(source) => source,
        Err(err) => panic!("Rust source: {err}"),
    }
}

/// Converts Python source at `path` to generated Rust source.
fn source_for_py_path(py: &str, path: &str) -> String {
    let mut ctx = py_frontend::HirCtx::new();
    assert!(
        py_frontend::to_hir_with_path(py, FileId(0), path, &mut ctx).is_ok(),
        "HIR"
    );
    let mut mir = match smelt_mir::lower_hir(&ctx.krate) {
        Ok(mir) => mir,
        Err(_) => panic!("MIR lowering failed"),
    };
    smelt_mir::opt::optimize(&mut mir);
    match emit_source(&mir) {
        Ok(source) => source,
        Err(err) => panic!("Rust source: {err}"),
    }
}

/// Returns the emitted text of the top-level item whose signature starts with
/// `signature`, up to and including its closing brace.
///
/// Assertions about ONE generated function need this: the emitted crate also
/// carries the runtime prelude, so a bare `source.contains(..)` would happily
/// match a prelude method of the same name.
fn emitted_function_body<'a>(source: &'a str, signature: &str) -> &'a str {
    let start = source
        .find(signature)
        .unwrap_or_else(|| panic!("generated source declares `{signature}`:\n{source}"));
    let rest = source.get(start..).unwrap_or_default();
    let end = rest
        .find("\n}\n")
        .map_or(rest.len(), |offset| offset.saturating_add(3));
    rest.get(..end).unwrap_or(rest)
}

mod absent_type_argument_tests;
mod accessor_field_tests;
mod added_properties_tests;
mod argument_list_tests;
mod bigint_tests;
mod blocker_site_tests;
mod call_attribution_tests;
mod carrier_use_tests;
mod cast_tests;
mod class_equality_tests;
mod class_observation_tests;
mod class_prototype_methods_tests;
mod class_upcast_tests;
mod closure_binding_tests;
mod closure_body_tests;
mod closure_capture_frame_tests;
mod collection_walk_tests;
mod console_inspect_tests;
mod constant_literal_tests;
mod conversion_tests;
mod counted_calls_tests;
mod cycle_collection_tests;
mod deep_equality_tests;
mod deref_template_tests;
mod discriminated_union_tests;
mod drifted_helper_tests;
mod edition_tests;
mod element_ref_tests;
mod emit_array_methods_tests;
mod emit_async_tests;
mod emit_callback_options_tests;
mod emit_classes_tests;
mod emit_closures_tests;
mod emit_collections_tests;
mod emit_dates_tests;
mod emit_emission_tests;
mod emit_erasure_tests;
mod emit_errors_tests;
mod emit_generics_tests;
mod emit_promise_calls_tests;
mod emit_python_collections_tests;
mod emit_python_json_tests;
mod emit_python_strings_tests;
mod emit_regex_tests;
mod emit_strings_tests;
mod emit_unions_tests;
mod emit_vitest_tests;
mod erased_rest_callback_tests;
mod erased_runtime_shape_tests;
mod erasure_origins_tests;
mod exhaustive_walker_tests;
mod fetch_types_tests;
mod function_identity_tests;
mod function_semantics_tests;
mod generic_call_site_tests;
mod generic_decision_tests;
mod generic_member_tests;
mod generics_tests;
mod held_answer_tests;
mod host_constructor_and_iteration_tests;
mod host_override_tests;
mod keyed_presence_and_receiver_tests;
mod labelled_loop_tests;
mod list_crossing_tests;
mod local_binding_tests;
mod local_write_index_tests;
mod look_only_tests;
mod map_read_edge_tests;
mod module_globals_tests;
mod name_and_shape_tests;
mod name_rule_tests;
mod nullish_and_identity_tests;
mod number_format_tests;
mod object_equality_tests;
mod object_model_tests;
mod operator_tests;
mod optional_and_truthiness_tests;
mod plan_rejection_tests;
mod python_stdlib_spelling_tests;
mod receiver_bound_slot_tests;
mod reference_class_tests;
mod rejoin_tests;
mod representation_plan_tests;
mod reserved_name_tests;
mod runtime_demand_tests;
mod runtime_manifest_tests;
mod self_holding_tests;
mod snapshot_family_tests;
mod snapshot_tests;
mod static_call_arg_precedence_tests;
mod stdlib_boundary_tests;
mod structural_view_tests;
mod tail_r3_tests;
mod tail_r7_tests;
mod tail_r8_tests;
mod template_hygiene_tests;
mod thrown_tests;
mod truthiness_lowering_tests;
mod typed_operations;
mod union_arm_fit_tests;
mod union_callback_arm_lift_tests;
mod union_element_read_tests;
mod union_moves_tests;
mod union_type_param_scope_tests;
mod viewed_handle_tests;
mod weak_receiver_tests;
