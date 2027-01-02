//! MIR (Medium-level Intermediate Representation) crate for the Smelt compiler.
//!
//! This crate provides the MIR IR for functions, types, and control flow,
//! as well as utilities for lowering HIR to MIR, optimizing MIR, validating MIR,
//! and formatting MIR for debugging.

#![expect(
    clippy::too_many_lines,
    reason = "the remaining long functions are single exhaustive matches over the full \
              ExprKind/Rvalue surface (lower_expr, the reads walkers, the \
              format/opt dispatchers); compile-time exhaustiveness keeps them in sync \
              and splitting them per variant family would hide that guarantee"
)]
#![expect(
    clippy::match_same_arms,
    reason = "exhaustive Rvalue/ExprKind walkers in validators and optimizers keep \
              per-variant arms distinct so new variants get an explicit review site \
              instead of silently joining a merged arm"
)]
#![expect(
    clippy::similar_names,
    reason = "MIR lowering pairs HIR and MIR blocks with names that differ only by \
              role (then_hir/then_mir, body_hir/body_mir); the pairing is the point"
)]
#![expect(
    clippy::exhaustive_enums,
    reason = "MIR is the internal compiler data model and codegen/validators match variants directly"
)]
#![expect(
    clippy::exhaustive_structs,
    reason = "MIR structs are constructed across workspace crates during lowering and tests"
)]

pub mod absent_locals;
mod arm_entry;
pub mod arm_fields;
mod asserted_classes;
pub mod borrow_region;
/// What the branches a run took say of the locals.
pub mod branch_facts;
/// Whether a variable can be assigned after a closure captured it.
pub mod capture_paths;
/// Which answers are read at a claimed type where their call is written.
mod claimed_answers;
/// Closure construction sites, the source of capture `source_local`s.
mod closure_sites;
/// Which lists of records can be stored as one array per field.
pub mod columns;
/// Which converted lists are compared once and gone.
mod compared_lists;
/// The MIR stage as one call: lower, optimize, validate.
mod compile;
/// Module tables that never change and are only looked up by key.
pub mod constant_tables;
/// Definite assignment: which locals are assigned at each program point.
pub mod definite_assignment;
/// What defines the text in each variable.
pub mod definitions;
pub mod flow_graph;
/// What code does that other code could tell.
mod footprint;
/// Compact MIR formatting utilities.
mod format;
/// The property names a getter of the program answers.
mod getter_names;
/// Which member reads can run a getter.
pub mod getters;
pub mod index;
/// Which list element reads may hold the list's borrow across the code their statement runs.
pub mod list_borrow;
/// Which list methods in a row are one loop.
pub mod list_chains;
/// Escape analysis for list-typed locals.
pub mod list_escape;
/// Which variables can be an enum of the texts they are declared with.
pub mod literal_variants;
pub mod loan;
/// HIR-to-MIR lowering pipeline.
mod lower;
/// How each operation moves its values.
mod moves;
/// Which reads of an optional value a presence test proves.
pub mod narrowing;
/// MIR optimization passes.
pub mod opt;

pub mod int_bools;
pub mod json_extras;
/// Where values stand, and which places hold the same ones.
mod places;
pub mod presence;
/// Which program code an operation may run.
pub mod program_code;
/// Block reachability, and removal of the blocks nothing reaches.
pub mod reachability;
/// Record types that can be names of one object.
pub mod record_storage;
/// Where a storage is worked on through another name than its own.
pub mod seen_at;
/// Which types share their storage when a value of them is copied.
pub mod shared_storage;
pub mod sharing;
/// Properties that may hold a value their declared type does not have.
mod stored_fields;
pub mod stray_properties;
/// Which frames must clear the `this` receiver channel at entry.
pub mod this_channel;
/// The IR's own read/define traversal.
mod traversal;
/// Every MIR position that holds a type, walked by one visitor.
mod type_arguments;
/// MIR operational type normalization.
mod type_normalize;
mod type_positions;
/// MIR core data types.
mod types;
/// The records of the crate that nothing holds.
mod unused_records;
/// MIR validation and diagnostics.
mod validate;
pub mod written_parameters;

pub use asserted_classes::asserts_class;
pub use claimed_answers::answers_claimed_at_once;
pub use closure_sites::{
    ClosureSite, SiteLookup, remove_unconstructed_closures, sync_capture_sources,
};
pub use compared_lists::lists_only_compared;
pub use compile::{CompileError, compile, lower_observed, optimize_observed};
pub use format::{format_compact, type_display};
pub use getter_names::GetterNames;
pub use list_escape::{
    BodyKey, BodyListEscape, EscapeReason, ListLocalClass, ListLocalFact, ReadOnlyArguments,
    analyze_list_escapes, rvalue_mints_fresh_list, rvalue_mutated_list_operands,
    rvalue_stored_operands,
};
pub use lower::{
    KeptValues, LowerError, PENDING_THROWN_LOCAL, lower_hir, read_kept_values, sets_entries_untyped,
};
pub use traversal::{Body, BodyOwner, Edge, MirBody, MirBodyMut, Read, ReadMut};
pub use type_arguments::map_type_arguments;
pub use type_normalize::normalize_operational_types;
pub use type_positions::{for_each_function_type, map_function_types};
pub use types::*;
pub use unused_records::drop_unused_records;
pub use validate::{ValidationError, validate};

#[cfg(test)]
mod test_programs;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests {
    use super::*;
    use smelt_frontend_ts::{HirCtx, to_hir};
    use smelt_hir::FileId;
    use std::convert::TryFrom;

    /// Unwraps `result`, resuming a panic that carries `context` and the error on failure.
    fn ok_or_panic<T, E: std::fmt::Debug>(result: Result<T, E>, context: &str) -> T {
        result.unwrap_or_else(|error| {
            std::panic::resume_unwind(Box::new(format!("{context}: {error:?}")))
        })
    }

    /// Returns the block with id `block` in `function`, panicking if the id does not fit `usize`.
    fn block_mut(function: &mut MirFunction, block: BlockId) -> &mut BasicBlock {
        let index = usize::try_from(block.0).ok().unwrap_or_else(|| {
            std::panic::resume_unwind(Box::new(format!(
                "block id {block:?} does not fit in usize"
            )))
        });
        function.blocks.get_mut(index).unwrap_or_else(|| {
            std::panic::resume_unwind(Box::new(format!("block index {index} is out of bounds")))
        })
    }

    #[test]
    fn lowers_top_level_let_and_console_log_to_mir() {
        let mut ctx = HirCtx::new();
        ok_or_panic(
            to_hir(
                "let count = 42;\nconsole.log(count);\n",
                FileId(0),
                &mut ctx,
            ),
            "HIR",
        );

        let mut mir = ok_or_panic(lower_hir(&ctx.krate), "MIR");
        opt::optimize(&mut mir);

        assert_eq!(validate(&mir), Vec::new());
        let output = format_compact(&mir);
        assert!(output.contains("fn main (FuncId(0)) -> None"));
        assert!(output.contains("%0 user count: Float"));
        assert!(output.contains("%0 = 42.0"));
        // `count` is dead after the log call, so move-on-last-use rewrites the
        // final `copy %0` into a `move` (dropping a defensive clone in codegen).
        assert!(output.contains("%1 = call @console_log(move %0) -> bb1"));
        // A return without a value answers `undefined` (it was the `none`
        // constant, which is JavaScript's `null` literal).
        assert!(output.contains("return undefined"), "{output}");
    }

    /// Lowers `source` as one TypeScript file and runs the whole MIR stage.
    fn compile_ts(source: &str) -> Mir {
        let mut ctx = HirCtx::new();
        ok_or_panic(to_hir(source, FileId(0), &mut ctx), "HIR");
        ok_or_panic(compile(&ctx.krate), "MIR")
    }

    /// A closure returned from a closure escapes the creating closure's frame,
    /// so it is marked escaping and owns its captures (audit C3: escape
    /// analysis used to scan function bodies only).
    #[test]
    fn a_closure_returned_from_a_closure_escapes() {
        let mir = compile_ts(
            "function outer(): () => () => number {\n  const xs = [1, 2];\n  return (): (() => number) => {\n    const y = 2;\n    return (): number => y + xs.length;\n  };\n}\nconsole.log(outer()()());\n",
        );
        assert!(mir.closures.len() >= 2, "{}", format_compact(&mir));
        for closure in &mir.closures {
            assert!(
                closure.escapes,
                "closure {:?} must escape:\n{}",
                closure.id,
                format_compact(&mir)
            );
            assert!(
                closure
                    .captures
                    .iter()
                    .all(|capture| capture.mode == smelt_hir::CaptureMode::ByValue),
                "an escaping closure owns its captures"
            );
        }
    }

    /// A mutated record erased by reference AND captured by a closure keeps
    /// its declared type on both sides (audit C2): the erasure hands out a
    /// live view of the one dictionary (codegen `live_view`), so neither the
    /// local nor the closure's copy is retyped to an erased dictionary.
    ///
    /// Corrected expectation: this asserted `Record<string, unknown>` while
    /// the MIR pass `erased_record_promote` retyped such a record; that
    /// retyping copied the record back at every typed use, losing writes made
    /// through the erased alias (`record_identity_generic` node-parity test).
    #[test]
    #[expect(
        clippy::expect_used,
        reason = "test fixtures unwrap and index their own known-good shapes"
    )]
    fn an_erased_record_keeps_its_type_inside_the_closure_that_captures_it() {
        let mir = compile_ts(
            "function keep(x: unknown): unknown { return x; }\nfunction main(): void {\n  const rec: Record<string, number> = { a: 1 };\n  const alias = keep(rec);\n  rec[\"b\"] = 2;\n  const read = (): number => rec[\"a\"] ?? 0;\n  console.log(read(), alias);\n}\nmain();\n",
        );
        let closure = mir.closures.first().expect("the arrow is a closure");
        let capture = closure.captures.first().expect("it captures `rec`");
        assert!(
            matches!(mir.types.get(capture.ty), Some(smelt_hir::Type::Dict(_, value))
                if matches!(mir.types.get(*value), Some(smelt_hir::Type::Float))),
            "the capture keeps `Record<string, number>`:\n{}",
            format_compact(&mir)
        );
        assert!(
            mir.functions
                .iter()
                .flat_map(|function| &function.locals)
                .any(|local| matches!(local.kind, LocalKind::UserBinding(name) if mir.symbols.get(name) == Some("rec"))
                    && local.ty == capture.ty),
            "the record and the closure's copy of it have one type:\n{}",
            format_compact(&mir)
        );
    }

    /// A class name and its field names.
    type ClassFields = (String, Vec<String>);

    /// Two sibling test blocks each declaring a constructor function `Foo`
    /// lower to two classes with distinct identities and their own fields,
    /// rather than two items of one name that a by-name lookup would answer
    /// with the first (audit C12; es-toolkit's `isEqualWith.spec.ts`).
    #[test]
    #[expect(
        clippy::indexing_slicing,
        reason = "test fixtures unwrap and index their own known-good shapes"
    )]
    fn sibling_constructor_functions_get_distinct_class_identities() {
        let mir = compile_ts(
            "import { describe, it, expect } from \"vitest\";\ndescribe(\"ctor\", () => {\n  it(\"first\", () => {\n    function Foo() {\n      // @ts-ignore\n      this.a = 1;\n    }\n    Foo.prototype.a = 1;\n    // @ts-ignore\n    expect(new Foo().a).toBe(1);\n  });\n  it(\"second\", () => {\n    function Foo() {\n      // @ts-ignore\n      this.b = 2;\n    }\n    Foo.prototype.b = 2;\n    // @ts-ignore\n    expect(new Foo().b).toBe(2);\n  });\n});\n",
        );
        let fields: Vec<ClassFields> = mir
            .classes
            .iter()
            .map(|class| {
                (
                    mir.symbols.get(class.name).unwrap_or_default().to_owned(),
                    class
                        .fields
                        .iter()
                        .map(|field| mir.symbols.get(field.name).unwrap_or_default().to_owned())
                        .collect(),
                )
            })
            .collect();
        assert_eq!(fields.len(), 2, "{fields:?}");
        assert_ne!(fields[0].0, fields[1].0, "distinct identities: {fields:?}");
        assert_eq!(fields[0].1, ["a"], "{fields:?}");
        assert_eq!(fields[1].1, ["b"], "{fields:?}");
    }

    /// A constructor-function field takes the join of the types its writes
    /// evaluate to; a field written from a parameter stays erased.
    #[test]
    fn constructor_function_fields_take_their_written_types() {
        let mir = compile_ts(
            "function Point(this: any, x: number) {\n  this.count = 1;\n  if (x > 0) { this.mixed = 2; } else { this.mixed = \"neg\"; }\n  this.fromParam = x;\n}\nPoint.prototype.bump = function (this: any) { this.count = this.count + 1; };\n// @ts-ignore\nconsole.log(new Point(1).count);\n",
        );
        let field_ty = |name: &str| {
            mir.classes
                .iter()
                .flat_map(|class| &class.fields)
                .find(|field| mir.symbols.get(field.name) == Some(name))
                .and_then(|field| mir.types.get(field.ty))
                .cloned()
        };
        assert_eq!(
            field_ty("count"),
            Some(smelt_hir::Type::Float),
            "{}",
            format_compact(&mir)
        );
        assert!(
            matches!(field_ty("mixed"), Some(smelt_hir::Type::Union(members)) if members.len() == 2),
            "{}",
            format_compact(&mir)
        );
        assert_eq!(field_ty("from_param"), Some(smelt_hir::Type::Unknown));
    }

    /// Compiling one program twice in one process (so every `HashMap` gets a
    /// different seed) yields byte-identical MIR and an identical type table
    /// (audit C14: promotion and integer-range interned in hash order).
    #[test]
    fn compiling_twice_gives_identical_mir_and_types() {
        let source = "function keep(x: unknown): unknown { return x; }\nfunction both(xs: string[]): number {\n  const rec: Record<string, number> = { a: 1 };\n  keep(rec);\n  rec[\"b\"] = 2;\n  let n = 0;\n  for (let i = 0; i < xs.length; i++) { n += xs[i].length; }\n  let j = xs.length - 1;\n  while (j >= 0) { if (xs[j] === \"stop\") { break; } j--; }\n  return n + j + (rec[\"a\"] ?? 0);\n}\nconsole.log(both([\"a\", \"stop\", \"bc\"]));\n";
        let first = compile_ts(source);
        for _ in 0_u8..16 {
            let again = compile_ts(source);
            assert_eq!(format_compact(&again), format_compact(&first));
            assert_eq!(again.types.all(), first.types.all());
        }
    }

    /// `const before = x` with `x` written by a closure is a snapshot: aliasing it
    /// to `x` would read the value after the closure ran.
    #[test]
    fn copy_propagation_keeps_a_snapshot_of_a_closure_written_local() {
        let mut ctx = HirCtx::new();
        ok_or_panic(
            to_hir(
                "function f(): void {\n  let x = 1;\n  const bump = (): void => { x = x + 1; };\n  const before = x;\n  bump();\n  console.log(before);\n}\nf();\n",
                FileId(0),
                &mut ctx,
            ),
            "HIR",
        );

        let mut mir = ok_or_panic(lower_hir(&ctx.krate), "MIR");
        opt::optimize(&mut mir);
        let output = format_compact(&mir);

        assert!(output.contains("%2 = copy %1"), "{output}");
        assert!(output.contains("call @console_log(move %2)"), "{output}");
    }

    /// `let copy = x` with `copy` written by a closure is a variable of its own:
    /// aliasing it to `x` would make the closure change `x`.
    #[test]
    fn copy_propagation_keeps_a_copy_a_closure_writes() {
        let mir = compile_ts(
            "function f(): void {\n  const x: number = 1;\n  let copy: number = x;\n  const bump = (): void => { copy = copy + 1; };\n  bump();\n  console.log(x);\n}\nf();\n",
        );
        let output = format_compact(&mir);

        assert!(output.contains(" = copy %"), "{output}");
        let captured = output
            .split_once("closure ClosureId(0) [move ")
            .and_then(|(_, rest)| rest.split_once(']'))
            .map_or("", |(local, _)| local);
        assert!(captured.starts_with('%'), "{output}");
        assert!(
            !output.contains(&format!("call @console_log(copy {captured})")),
            "{output}"
        );
    }

    #[test]
    fn copy_propagation_rewrites_alias_uses() {
        let mut ctx = HirCtx::new();
        ok_or_panic(
            to_hir(
                "const sourceValue = 7;\nlet copiedValue = sourceValue;\nconsole.log(copiedValue);\n",
                FileId(0),
                &mut ctx,
            ),
            "HIR",
        );

        let mut mir = ok_or_panic(lower_hir(&ctx.krate), "MIR");
        opt::optimize(&mut mir);
        let output = format_compact(&mir);

        // Copy propagation resolves the alias to `%0`; move-on-last-use then
        // turns the final use into a `move` since `%0` is dead afterwards.
        assert!(output.contains("%2 = call @console_log(move %0) -> bb1"));
    }

    #[test]
    fn while_and_for_of_lower_to_cfg() {
        let mut ctx = HirCtx::new();
        ok_or_panic(
            to_hir(
                "let count = 0;
while (count < 10) {
  break;
}
",
                FileId(0),
                &mut ctx,
            ),
            "HIR",
        );

        let while_mir = ok_or_panic(lower_hir(&ctx.krate), "while lowers");
        assert_eq!(validate(&while_mir), Vec::new());
        let while_output = format_compact(&while_mir);
        assert!(while_output.contains("goto bb1"));
        assert!(while_output.contains("switch copy %1 ? bb2 : bb3"));
        assert!(while_output.contains("goto bb3"));

        let mut for_ctx = HirCtx::new();
        ok_or_panic(
            to_hir(
                "let values = 1;
for (let item: number of values) {
  continue;
}
",
                FileId(0),
                &mut for_ctx,
            ),
            "HIR",
        );

        let for_mir = ok_or_panic(lower_hir(&for_ctx.krate), "for lowers");
        assert_eq!(validate(&for_mir), Vec::new());
        let for_output = format_compact(&for_mir);
        assert!(for_output.contains("len copy %0"));
    }

    #[test]
    fn c_style_for_continue_reruns_update_before_header() {
        // Regression: a `continue` inside a C-style `for` must re-run the update
        // clause before re-testing the condition. The desugaring lowers the
        // update into a dedicated latch block that is the `continue` target, so
        // `continue` cannot skip the update and spin forever.
        let mut ctx = HirCtx::new();
        ok_or_panic(
            to_hir(
                "let total = 0;
for (let i = 0; i < 10; i++) {
  if (i === 3) {
    continue;
  }
  total = total + i;
}
",
                FileId(0),
                &mut ctx,
            ),
            "HIR",
        );

        let mir = ok_or_panic(lower_hir(&ctx.krate), "c-for lowers");
        assert_eq!(validate(&mir), Vec::new());
        let output = format_compact(&mir);

        // Header (bb1) tests the condition; the latch (bb3) increments `i` and
        // jumps back to the header. Crucially, the `continue` arm (bb5) routes
        // through the latch (`goto bb3`), NOT straight to the header (bb1), so
        // the increment always runs.
        assert!(
            output.contains("bb3:"),
            "expected a distinct latch block:\n{output}"
        );
        assert!(
            output.contains("%1 = copy %5"),
            "latch should apply the `i++` update:\n{output}"
        );
        assert!(
            output.contains("bb5:\n    goto bb3"),
            "continue must jump to the update latch (bb3), not the header:\n{output}"
        );
    }

    #[test]
    fn throw_lowers_to_terminating_mir() {
        let mut ctx = HirCtx::new();
        ok_or_panic(
            to_hir(
                "function fail(): void {
  throw \"boom\";
}
fail();
",
                FileId(0),
                &mut ctx,
            ),
            "HIR",
        );

        let mir = ok_or_panic(lower_hir(&ctx.krate), "throw lowers");
        assert_eq!(validate(&mir), Vec::new());
        let output = format_compact(&mir);

        assert!(output.contains("fn fail (FuncId(0)) -> None throws"));
        assert!(output.contains("fn main (FuncId(1)) -> None throws"));
        assert!(output.contains("throw \"boom\""));
    }

    #[test]
    fn async_await_lowers_to_mir_await_rvalue() {
        let mut ctx = HirCtx::new();
        ok_or_panic(
            to_hir(
                "async function lift(value: number): Promise<number> {
  return value;
}

async function run(): Promise<number> {
  return await lift(5);
}
",
                FileId(0),
                &mut ctx,
            ),
            "HIR",
        );

        let mir = ok_or_panic(lower_hir(&ctx.krate), "async lowers");
        assert_eq!(validate(&mir), Vec::new());
        let output = format_compact(&mir);

        assert!(output.contains("async fn lift (FuncId(0)) -> Float"));
        assert!(output.contains("async fn run (FuncId(1)) -> Float"));
        assert!(output.contains("%0 = call fn0(5.0) -> bb1"));
        assert!(output.contains("%1 = await copy %0"));
    }

    #[test]
    fn try_catch_lowers_caught_throw_to_cfg() {
        let mut ctx = HirCtx::new();
        ok_or_panic(
            to_hir(
                "try {
  throw \"boom\";
} catch (err: string) {
  console.log(err);
}
",
                FileId(0),
                &mut ctx,
            ),
            "HIR",
        );

        let mir = ok_or_panic(lower_hir(&ctx.krate), "try/catch lowers");
        assert_eq!(validate(&mir), Vec::new());
        let output = format_compact(&mir);

        assert!(output.contains("fn main (FuncId(0)) -> None\n"));
        assert!(output.contains("%0 = \"boom\""));
        assert!(!output.contains("throw \"boom\""));
    }

    #[test]
    fn validation_is_cfg_aware_for_definite_assignment() {
        let mut types = smelt_hir::TypeInterner::default();
        let mut symbols = smelt_hir::SymbolInterner::default();
        let bool_ty = types.intern(smelt_hir::Type::Bool);
        let none_ty = types.intern(smelt_hir::Type::UNDEFINED);
        let name = symbols.intern("main");
        let mut mir = Mir::new(types, symbols, smelt_hir::OriginalNameTable::default());
        let mut function = MirFunction::new(
            FuncId(0),
            name,
            HirOrigin::Body(smelt_hir::BodyId(0)),
            none_ty,
            smelt_hir::Span::new(FileId(0), 0, 0),
        );
        let cond = function.push_local(LocalDecl {
            ty: bool_ty,
            kind: LocalKind::Param { symbol: None },
            span: smelt_hir::Span::new(FileId(0), 0, 0),
            init: LocalInit::Definite,
        });
        let branch_only = function.push_local(LocalDecl {
            ty: bool_ty,
            kind: LocalKind::Temp,
            span: smelt_hir::Span::new(FileId(0), 0, 0),
            init: LocalInit::Definite,
        });
        function.params.push(cond);
        let then_block = function.push_block(smelt_hir::Span::new(FileId(0), 0, 0));
        let else_block = function.push_block(smelt_hir::Span::new(FileId(0), 0, 0));
        let join_block = function.push_block(smelt_hir::Span::new(FileId(0), 0, 0));
        let entry = function.entry;
        block_mut(&mut function, entry).terminator = Some(Terminator::Switch {
            cond: Operand::Copy(Place::Local(cond)),
            then_block,
            else_block,
        });
        block_mut(&mut function, then_block)
            .statements
            .push(Statement::Assign {
                dest: branch_only,
                value: Rvalue::Use(Operand::Const(Constant::Bool(true))),
            });
        block_mut(&mut function, then_block).terminator = Some(Terminator::Goto(join_block));
        block_mut(&mut function, else_block).terminator = Some(Terminator::Goto(join_block));
        block_mut(&mut function, join_block).terminator =
            Some(Terminator::Return(Operand::Copy(Place::Local(branch_only))));
        mir.push_function(function);

        let errors = validate(&mir);
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("definitely defined")),
            "expected definite-assignment error, got {errors:?}"
        );
    }

    /// A module body does nothing when it only returns; a statement, a loop
    /// that never returns, and being a declared function each say otherwise.
    #[test]
    fn a_module_body_that_only_returns_is_idle() {
        let span = smelt_hir::Span::new(FileId(0), 0, 0);
        let mut types = smelt_hir::TypeInterner::default();
        let mut symbols = smelt_hir::SymbolInterner::default();
        let none_ty = types.intern(smelt_hir::Type::UNDEFINED);
        let mut body = MirFunction::new(
            FuncId(0),
            symbols.intern("chunk"),
            HirOrigin::Body(smelt_hir::BodyId(0)),
            none_ty,
            span,
        );
        let entry = body.entry;
        let last = body.push_block(span);
        block_mut(&mut body, entry).terminator = Some(Terminator::Goto(last));
        block_mut(&mut body, last).terminator =
            Some(Terminator::Return(Operand::Const(Constant::None)));
        assert!(!body.is_idle_module_body(), "a declared function");
        body.is_module_body = true;
        assert!(body.is_idle_module_body(), "jumps to its return");

        let mut spins = body.clone();
        block_mut(&mut spins, last).terminator = Some(Terminator::Goto(entry));
        assert!(!spins.is_idle_module_body(), "never returns");

        let mut throws = body.clone();
        block_mut(&mut throws, last).terminator =
            Some(Terminator::Throw(Operand::Const(Constant::None)));
        assert!(!throws.is_idle_module_body(), "throws");

        let mut stores = body;
        let temp = stores.push_local(LocalDecl {
            ty: none_ty,
            kind: LocalKind::Temp,
            span,
            init: LocalInit::Definite,
        });
        block_mut(&mut stores, last)
            .statements
            .push(Statement::Assign {
                dest: temp,
                value: Rvalue::Use(Operand::Const(Constant::None)),
            });
        assert!(!stores.is_idle_module_body(), "runs a statement");
    }

    /// Optimize a TypeScript snippet and return its formatted MIR.
    fn optimized_mir(source: &str) -> String {
        let mut ctx = HirCtx::new();
        ok_or_panic(to_hir(source, FileId(0), &mut ctx), "HIR");
        let mut mir = ok_or_panic(lower_hir(&ctx.krate), "MIR");
        opt::optimize(&mut mir);
        assert_eq!(validate(&mir), Vec::new());
        format_compact(&mir)
    }

    #[test]
    fn move_on_last_use_keeps_earlier_uses_as_copy() {
        // `value` is read by two separate calls; only the final read may move.
        let output =
            optimized_mir("const value = \"hi\";\nconsole.log(value);\nconsole.log(value);\n");
        assert!(
            output.contains("@console_log(copy %0)"),
            "first use must stay a copy:\n{output}"
        );
        assert!(
            output.contains("@console_log(move %0)"),
            "final use must become a move:\n{output}"
        );
    }

    #[test]
    fn move_on_last_use_preserves_loop_carried_values() {
        // `index` is live across the loop back-edge, so its read inside the exit
        // condition must remain a copy. Only the dead boolean condition
        // temporary may move into the switch (the Rust emitter reconstructs the
        // structured loop from either `switch copy` or `switch move`).
        let output = optimized_mir(
            "let total = 0;\nlet index = 0;\nwhile (index < 3) {\n  total = total + index;\n  index = index + 1;\n}\nconsole.log(total);\n",
        );
        // `index` is a counter the integer range analysis proves to stay in
        // `0..=3`, so it is a `usize` and the bound is the integer constant `3`.
        assert!(
            output.contains("copy %1 < 3\n"),
            "the loop-carried index read in the condition must stay a copy:\n{output}"
        );
        assert!(
            output.contains("switch move"),
            "the dead boolean condition temporary moves into the switch:\n{output}"
        );
    }

    #[test]
    fn move_on_last_use_moves_a_parameter_at_its_last_read() {
        // Old requirement: parameters were never moved ("a later borrow pass
        // decides the calling convention"), so `return a` stayed `return copy`.
        // New requirement: a parameter is a local like any other; its last read
        // moves. The calling convention is still the emitter's: it copies a
        // move out of a binding that is a borrow (`&self`, `&T`, `&mut T`),
        // which is what made the exclusion necessary, so the guarantee (no
        // move out of a borrow) holds where the borrow is known.
        let output = optimized_mir(
            "function identity(a: string): string {\n  return a;\n}\nconsole.log(identity(\"x\"));\n",
        );
        assert!(
            output.contains("return move %0"),
            "a returned parameter's last read moves:\n{output}"
        );
    }

    /// The body of the closure section of `output` (everything after its
    /// `closure ClosureId(0)` header); empty when there is no closure, which
    /// fails the callers' assertions.
    fn closure_section(output: &str) -> &str {
        output
            .split_once("closure ClosureId(0)")
            .map_or("", |(_, body)| body)
    }

    #[test]
    fn move_on_last_use_moves_a_closure_body_temporary() {
        // A closure body is an ordinary CFG: a temporary read once at its end
        // moves, exactly as it would in a function.
        let output = optimized_mir(
            "const f = (a: string): string => {\n  const b = a + \"x\";\n  return b + \"y\";\n};\nconsole.log(f(\"p\"));\n",
        );
        let body = closure_section(&output);
        assert!(
            body.contains("move %"),
            "a closure temporary's last read moves:\n{output}"
        );
    }

    #[test]
    fn move_on_last_use_never_moves_a_closure_capture() {
        // `s` is the closure's environment: the next call reads it again, so no
        // read inside one call is its last.
        let output = optimized_mir(
            "let s = \"a\";\nconst f = (): string => s + \"!\";\nconsole.log(f());\nconsole.log(f());\n",
        );
        let body = closure_section(&output);
        let capture_reads = body
            .lines()
            .filter(|line| line.contains(" + "))
            .collect::<Vec<_>>();
        assert!(
            !capture_reads.is_empty() && capture_reads.iter().all(|line| line.contains("copy %")),
            "the captured `s` stays a copy inside the closure:\n{output}"
        );
    }

    #[test]
    fn move_on_last_use_keeps_a_call_argument_its_catch_block_reads() {
        // `xs = grow(xs)`: on the normal edge the call redefines `xs`, but when
        // `grow` throws, `catch` reads the OLD `xs`, so the argument is a copy.
        let output = optimized_mir(concat!(
            "function grow(a: number[]): number[] {\n",
            "  if (a.length > 1) { throw new Error(\"big\"); }\n",
            "  return [...a, 1];\n",
            "}\n",
            "let xs: number[] = [1];\n",
            "try {\n  xs = grow(xs);\n  xs = grow(xs);\n} catch (e) {\n  console.log(xs.length);\n}\n",
        ));
        let calls = output
            .lines()
            .filter(|line| line.contains("call fn0("))
            .collect::<Vec<_>>();
        assert!(
            calls.len() == 2 && calls.iter().all(|line| line.contains("call fn0(copy %")),
            "both calls keep `xs` for the catch block:\n{output}"
        );
    }

    #[test]
    fn move_on_last_use_keeps_a_value_a_yields_catch_block_reads() {
        // After `s.length` the normal path never reads `s` again, but
        // `gen.throw()` at the `yield` resumes in `catch`, which does. No call
        // sits between the read and the yield, so only the yield's own catch
        // edge keeps `s` live.
        let output = optimized_mir(concat!(
            "function* gen(): Generator<number> {\n",
            "  const s: string[] = [\"a\"];\n",
            "  try {\n    yield s.length;\n  } catch (e) {\n    console.log(s.length);\n  }\n",
            "}\n",
            "for (const n of gen()) { console.log(n); }\n",
        ));
        let lengths = output
            .lines()
            .filter(|line| line.contains("len "))
            .collect::<Vec<_>>();
        assert!(
            lengths.len() == 2
                && lengths
                    .first()
                    .is_some_and(|line| line.contains("len copy %")),
            "the read before the yield stays a copy:\n{output}"
        );
    }

    #[test]
    fn propagates_generic_class_type_params_into_mir() {
        // HIR generic class type parameters survive into `MirClass`
        // so codegen can emit `struct Container<T>` and `impl<T> Container<T>`.
        let mut ctx = HirCtx::new();
        ok_or_panic(
            to_hir(
                "class Container<T> {\n  value: T;\n  constructor(value: T) { this.value = value; }\n  get(): T { return this.value; }\n}\n",
                FileId(0),
                &mut ctx,
            ),
            "HIR",
        );

        let mir = ok_or_panic(lower_hir(&ctx.krate), "MIR");
        let container = mir
            .classes
            .iter()
            .find(|class| mir.symbols.get(class.name) == Some("Container"))
            .unwrap_or_else(|| {
                std::panic::resume_unwind(Box::new("Container class lowered to MIR".to_owned()))
            });
        assert_eq!(container.type_params.len(), 1);
        let type_param = container.type_params.first().unwrap_or_else(|| {
            std::panic::resume_unwind(Box::new("Container has a type parameter".to_owned()))
        });
        assert_eq!(
            mir.symbols.get(type_param.name),
            Some("T"),
            "the class type parameter name is preserved in MIR"
        );
    }

    #[test]
    fn propagates_generic_free_function_type_params_into_mir() {
        // HIR generic free-function type parameters survive into
        // `MirFunction` so codegen can emit `fn identity<T>(x: T) -> T`.
        let mut ctx = HirCtx::new();
        ok_or_panic(
            to_hir(
                "export function identity<T>(x: T): T {\n  return x;\n}\n",
                FileId(0),
                &mut ctx,
            ),
            "HIR",
        );

        let mir = ok_or_panic(lower_hir(&ctx.krate), "MIR");
        let identity = mir
            .functions
            .iter()
            .find(|function| mir.symbols.get(function.name) == Some("identity"))
            .unwrap_or_else(|| {
                std::panic::resume_unwind(Box::new("identity function lowered to MIR".to_owned()))
            });
        assert_eq!(identity.type_params.len(), 1);
        let type_param = identity.type_params.first().unwrap_or_else(|| {
            std::panic::resume_unwind(Box::new("identity has a type parameter".to_owned()))
        });
        assert_eq!(
            mir.symbols.get(type_param.name),
            Some("T"),
            "the free-function type parameter name is preserved in MIR"
        );
    }

    /// The `groupBy` accumulator shape: a guarded default insert followed by a
    /// push through the same entry.
    const GUARDED_GROUP_BY: &str = "\
export function groupBy<T, K extends PropertyKey>(
  arr: readonly T[],
  getKeyFromItem: (item: T, index: number) => K
): Record<K, T[]> {
  const result = {} as Record<K, T[]>;
  for (let i = 0; i < arr.length; i++) {
    const item = arr[i];
    const key = getKeyFromItem(item, i);
    if (!Object.hasOwn(result, key)) {
      result[key] = [];
    }
    result[key].push(item);
  }
  return result;
}
";

    /// Lowers TypeScript, runs every default optimization pass, and formats the
    /// result. Panics if lowering or validation fails.
    fn optimized_mir_text(source: &str) -> String {
        let mut ctx = HirCtx::new();
        ok_or_panic(to_hir(source, FileId(0), &mut ctx), "HIR");
        let mut mir = ok_or_panic(lower_hir(&ctx.krate), "MIR");
        opt::optimize(&mut mir);
        assert!(validate(&mir).is_empty(), "optimized MIR validates");
        format_compact(&mir)
    }

    #[test]
    fn dict_default_insert_elision_drops_the_guarded_seed() {
        let output = optimized_mir_text(GUARDED_GROUP_BY);

        // The probe and its negation are gone, and the guard block falls
        // straight through to the join that mutates the entry.
        assert!(!output.contains("dict_contains_key"), "{output}");
        assert!(!output.contains(" = !"), "{output}");
        // `key` is defined by the call directly: `LetTempElision` removed the
        // `%9 = closure_call ..; %5 = move %9` temporary.
        assert!(
            output.contains("%5 = closure_call copy %1(copy %4, move %16)\n    goto bb5\n"),
            "the guard block ends in a goto at the join: {output}"
        );
        assert!(
            output.contains("%14 = dict_entry_push copy %2[move %5], move %4\n"),
            "the entry mutation still inserts the key: {output}"
        );
        // The seeding block is gone. Old requirement: it survived as an
        // unreachable block, because block ids are positional and nothing
        // renumbered it away. New requirement: every pass ends by removing the
        // blocks no edge reaches (`reachability::remove_unreachable_blocks`),
        // so the validator checks every block and the emitter is never handed
        // a block that reads locals no path assigned. The join the guard falls
        // through to is renumbered from bb6 to bb5 accordingly.
        assert!(!output.contains("] = move %12"), "{output}");
    }

    /// Appends a second reader of the `dict_contains_key` temporary to the join
    /// block, without disturbing the guard's statement adjacency. Returns the
    /// probe temporary that gained the extra reader.
    fn add_second_contains_reader(mir: &mut Mir) -> LocalId {
        for function in &mut mir.functions {
            let Some((probe, join)) = find_contains_probe(function) else {
                continue;
            };
            let decl = function
                .locals
                .get(usize::try_from(probe.0).unwrap_or(usize::MAX))
                .unwrap_or_else(|| {
                    std::panic::resume_unwind(Box::new("probe local is declared".to_owned()))
                })
                .clone();
            let extra = LocalId(u32::try_from(function.locals.len()).unwrap_or(u32::MAX));
            function.locals.push(decl);
            block_mut(function, join)
                .statements
                .push(Statement::Assign {
                    dest: extra,
                    value: Rvalue::ListPush {
                        list: Operand::Copy(Place::Local(probe)),
                        item: Operand::Copy(Place::Local(probe)),
                    },
                });
            return probe;
        }
        std::panic::resume_unwind(Box::new("a dict_contains_key probe was lowered".to_owned()))
    }

    /// Finds a `dict_contains_key` destination and the block its guard's switch
    /// falls through to when the key is present.
    fn find_contains_probe(function: &MirFunction) -> Option<(LocalId, BlockId)> {
        function.blocks.iter().find_map(|block| {
            let probe = block
                .statements
                .iter()
                .find_map(|statement| match statement {
                    Statement::Assign {
                        dest,
                        value: Rvalue::DictContainsKey { .. },
                    } => Some(*dest),
                    _ => None,
                })?;
            let Some(Terminator::Switch { else_block, .. }) = block.terminator else {
                return None;
            };
            Some((probe, else_block))
        })
    }

    #[test]
    fn dict_default_insert_elision_keeps_a_guard_with_a_second_reader() {
        let mut ctx = HirCtx::new();
        ok_or_panic(to_hir(GUARDED_GROUP_BY, FileId(0), &mut ctx), "HIR");
        let mut mir = ok_or_panic(lower_hir(&ctx.krate), "MIR");
        add_second_contains_reader(&mut mir);
        opt::optimize(&mut mir);

        let output = format_compact(&mir);
        assert!(
            output.contains("dict_contains_key"),
            "a second reader of the probe observes a value the elision deletes: {output}"
        );
    }

    #[test]
    fn dict_default_insert_elision_keeps_a_non_empty_seed() {
        // `[item]` is not the default `entry_or_insert` would synthesize, so the
        // guarded store is not redundant.
        let output = optimized_mir_text(&GUARDED_GROUP_BY.replace("= [];", "= [item];"));

        assert!(output.contains("dict_contains_key"), "{output}");
    }

    #[test]
    fn dict_default_insert_elision_keeps_a_read_only_join() {
        // The join only READS the entry, which the backend renders as a
        // non-inserting lookup. Deleting the guard would leave the key absent.
        let output = optimized_mir_text(
            "\
export function groupBy<T, K extends PropertyKey>(
  arr: readonly T[],
  getKeyFromItem: (item: T, index: number) => K
): Record<K, T[]> {
  const result = {} as Record<K, T[]>;
  const sizes: number[] = [];
  for (let i = 0; i < arr.length; i++) {
    const item = arr[i];
    const key = getKeyFromItem(item, i);
    if (!Object.hasOwn(result, key)) {
      result[key] = [];
    }
    const group = result[key];
    sizes.push(group.length);
  }
  return result;
}
",
        );

        assert!(output.contains("dict_contains_key"), "{output}");
    }

    #[test]
    fn dict_default_insert_elision_keeps_a_guard_on_another_key() {
        let output = optimized_mir_text(
            "\
export function groupBy<T, K extends PropertyKey>(
  arr: readonly T[],
  getKeyFromItem: (item: T, index: number) => K
): Record<K, T[]> {
  const result = {} as Record<K, T[]>;
  for (let i = 0; i < arr.length; i++) {
    const item = arr[i];
    const key = getKeyFromItem(item, i);
    const other = getKeyFromItem(item, i + 1);
    if (!Object.hasOwn(result, key)) {
      result[key] = [];
    }
    result[other].push(item);
  }
  return result;
}
",
        );

        assert!(output.contains("dict_contains_key"), "{output}");
    }

    /// The `countBy` accumulator shape: a read-modify-write through one entry.
    const COUNT_BY: &str = "\
export function countBy<T, K extends PropertyKey>(
  arr: readonly T[],
  mapper: (item: T) => K
): Record<K, number> {
  const result = {} as Record<K, number>;
  for (let i = 0; i < arr.length; i++) {
    const key = mapper(arr[i]);
    result[key] = (result[key] ?? 0) + 1;
  }
  return result;
}
";

    #[test]
    fn dict_entry_update_fuses_the_count_by_accumulator() {
        let output = optimized_mir_text(COUNT_BY);

        assert!(
            output.contains("entry_update %2[move %4] ?? 0.0 as %9 = move %9 + 1.0"),
            "the triple becomes one entry update: {output}"
        );
        // Neither the separate entry read nor the write-back survives.
        assert!(!output.contains("%9 = copy %2["), "{output}");
        assert!(!output.contains("\n    %2["), "{output}");
    }

    /// Where an entry-read/compute/write-back triple sits, and what it writes.
    ///
    /// The block holding the triple, the index of its first statement within
    /// that block, and the container local the write-back targets. Named
    /// because the bare tuple reads as three anonymous positions at every use
    /// site.
    type EntryTripleSite = (BlockId, usize, LocalId);

    /// The block index and statement index of the entry-read/compute/write-back
    /// triple `DictEntryUpdate` looks for, plus the container it writes.
    fn find_entry_triple(function: &MirFunction) -> Option<EntryTripleSite> {
        function.blocks.iter().find_map(|block| {
            block.statements.iter().enumerate().find_map(|(index, _)| {
                let [
                    Statement::Assign {
                        value: Rvalue::OptionalCoalesce { .. },
                        ..
                    },
                    Statement::Assign { .. },
                    Statement::AssignPlace {
                        place: Place::Index { base, .. },
                        ..
                    },
                ] = block.statements.get(index..index.saturating_add(3))?
                else {
                    return None;
                };
                Some((block.id, index, *base))
            })
        })
    }

    /// Rewrites the triple's compute step so it also reads the container local,
    /// which is the borrow hazard the pass must decline on.
    fn make_update_read_the_container(mir: &mut Mir) {
        for function in &mut mir.functions {
            let Some((block, index, base)) = find_entry_triple(function) else {
                continue;
            };
            let Some(Statement::Assign {
                value: Rvalue::Binary { rhs, .. },
                ..
            }) = block_mut(function, block)
                .statements
                .get_mut(index.saturating_add(1))
            else {
                continue;
            };
            *rhs = Operand::Copy(Place::Local(base));
            return;
        }
        std::panic::resume_unwind(Box::new("a fusable entry triple was lowered".to_owned()))
    }

    /// Appends a second reader of the entry-read temporary to the triple's block.
    fn add_second_entry_read_reader(mir: &mut Mir) {
        for function in &mut mir.functions {
            let Some((block, index, _)) = find_entry_triple(function) else {
                continue;
            };
            let Some(Statement::Assign { dest, .. }) =
                block_mut(function, block).statements.get(index).cloned()
            else {
                continue;
            };
            let decl = function
                .locals
                .get(usize::try_from(dest.0).unwrap_or(usize::MAX))
                .unwrap_or_else(|| {
                    std::panic::resume_unwind(Box::new("entry read local is declared".to_owned()))
                })
                .clone();
            let extra = LocalId(u32::try_from(function.locals.len()).unwrap_or(u32::MAX));
            function.locals.push(decl);
            block_mut(function, block)
                .statements
                .push(Statement::Assign {
                    dest: extra,
                    value: Rvalue::ListPush {
                        list: Operand::Copy(Place::Local(dest)),
                        item: Operand::Copy(Place::Local(dest)),
                    },
                });
            return;
        }
        std::panic::resume_unwind(Box::new("a fusable entry triple was lowered".to_owned()))
    }

    /// Lowers TypeScript and runs every default pass after `mutate` has broken
    /// one correctness condition. The result is not validated: the mutated
    /// program need not be well formed.
    fn optimized_mir_after(source: &str, mutate: impl FnOnce(&mut Mir)) -> Mir {
        let mut ctx = HirCtx::new();
        ok_or_panic(to_hir(source, FileId(0), &mut ctx), "HIR");
        let mut mir = ok_or_panic(lower_hir(&ctx.krate), "MIR");
        mutate(&mut mir);
        opt::optimize(&mut mir);
        mir
    }

    /// Lowers TypeScript, runs every default pass, and asserts the result
    /// validates.
    fn validated_optimized_mir(source: &str) -> Mir {
        let mir = optimized_mir_after(source, |_| {});
        assert!(validate(&mir).is_empty(), "optimized MIR validates");
        mir
    }

    /// Asserts `DictEntryUpdate` declined: no entry update was emitted and the
    /// read/compute/write-back triple is still three statements.
    fn assert_entry_triple_kept(mir: &Mir, why: &str) {
        let output = format_compact(mir);
        assert!(!output.contains("entry_update"), "{why}: {output}");
        assert!(
            mir.functions
                .iter()
                .any(|function| find_entry_triple(function).is_some()),
            "{why}: the entry read, compute and write-back must survive: {output}"
        );
    }

    #[test]
    fn dict_entry_update_keeps_an_update_that_reads_the_container() {
        // The stored value is evaluated while the backend holds a `RefMut`
        // guard into the container's store, so an update that reads the
        // container itself would panic with `already borrowed` at runtime.
        let mir = optimized_mir_after(COUNT_BY, make_update_read_the_container);

        assert_entry_triple_kept(
            &mir,
            "an update reading the container must keep the two-probe form",
        );
    }

    #[test]
    fn dict_entry_update_keeps_a_triple_with_a_second_reader() {
        // A second reader observes the entry value the fused form folds into
        // the update, so the read must stay a statement of its own.
        let mir = optimized_mir_after(COUNT_BY, add_second_entry_read_reader);

        assert_entry_triple_kept(&mir, "a second reader of the entry read blocks the fusion");
    }

    #[test]
    fn dict_entry_update_keeps_a_write_to_another_key() {
        let mir = validated_optimized_mir(
            "\
export function countBy<T, K extends PropertyKey>(
  arr: readonly T[],
  mapper: (item: T) => K
): Record<K, number> {
  const result = {} as Record<K, number>;
  for (let i = 0; i < arr.length; i++) {
    const key = mapper(arr[i]);
    const other = mapper(arr[0]);
    result[other] = (result[key] ?? 0) + 1;
  }
  return result;
}
",
        );

        assert_entry_triple_kept(&mir, "a write to another key");
    }

    #[test]
    fn dict_entry_update_keeps_a_write_to_another_dict() {
        let mir = validated_optimized_mir(
            "\
export function countBy<T, K extends PropertyKey>(
  arr: readonly T[],
  mapper: (item: T) => K
): Record<K, number> {
  const result = {} as Record<K, number>;
  const mirror = {} as Record<K, number>;
  for (let i = 0; i < arr.length; i++) {
    const key = mapper(arr[i]);
    mirror[key] = (result[key] ?? 0) + 1;
  }
  return result;
}
",
        );

        assert_entry_triple_kept(&mir, "a write to another dict");
    }

    #[test]
    fn dict_entry_update_keeps_an_update_that_reads_another_local() {
        // Conservative operand rule: anything but constants and the bound entry
        // value is refused, because a container clone SHARES its store and a
        // second local can name the same cell.
        let mir = validated_optimized_mir(
            "\
export function countBy<T, K extends PropertyKey>(
  arr: readonly T[],
  mapper: (item: T) => K,
  bump: number
): Record<K, number> {
  const result = {} as Record<K, number>;
  for (let i = 0; i < arr.length; i++) {
    const key = mapper(arr[i]);
    result[key] = (result[key] ?? 0) + bump;
  }
  return result;
}
",
        );

        assert_entry_triple_kept(&mir, "an update that reads another local");
    }

    #[test]
    fn dict_entry_update_keeps_a_non_constant_seed() {
        // `SmeltJsMap::entry_or_insert` calls the seed closure while it holds
        // `store.borrow_mut()`, so only a constant seed is accepted.
        let mir = validated_optimized_mir(
            "\
export function countBy<T, K extends PropertyKey>(
  arr: readonly T[],
  mapper: (item: T) => K,
  seed: number
): Record<K, number> {
  const result = {} as Record<K, number>;
  for (let i = 0; i < arr.length; i++) {
    const key = mapper(arr[i]);
    result[key] = (result[key] ?? seed) + 1;
  }
  return result;
}
",
        );

        assert_entry_triple_kept(&mir, "a non constant seed");
    }

    #[test]
    fn dict_default_insert_elision_keeps_a_guard_on_another_dict() {
        let output = optimized_mir_text(
            "\
export function groupBy<T, K extends PropertyKey>(
  arr: readonly T[],
  getKeyFromItem: (item: T, index: number) => K
): Record<K, T[]> {
  const result = {} as Record<K, T[]>;
  const mirror = {} as Record<K, T[]>;
  for (let i = 0; i < arr.length; i++) {
    const item = arr[i];
    const key = getKeyFromItem(item, i);
    if (!Object.hasOwn(result, key)) {
      result[key] = [];
    }
    mirror[key].push(item);
  }
  return result;
}
",
        );

        assert!(output.contains("dict_contains_key"), "{output}");
    }
}
