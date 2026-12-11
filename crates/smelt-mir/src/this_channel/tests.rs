//! Which frames keep the receiver-channel discard, on TypeScript lowered
//! through the real frontend and MIR pipeline.

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use super::ThisChannelPlan;
use crate::{Mir, lower_hir, opt};

fn mir_of(source: &str) -> Mir {
    let mut ctx = HirCtx::new();
    if let Err(error) = to_hir(source, FileId(0), &mut ctx) {
        panic!("HIR lowering failed: {error:?}");
    }
    let mut mir = match lower_hir(&ctx.krate) {
        Ok(mir) => mir,
        Err(errors) => panic!("MIR lowering failed: {errors:?}"),
    };
    opt::optimize(&mut mir);
    mir
}

/// Whether the function named `name` in `source` must discard the receiver.
fn needs_reset(source: &str, name: &str) -> bool {
    let mir = mir_of(source);
    let plan = ThisChannelPlan::new(&mir);
    let function = mir
        .functions
        .iter()
        .find(|function| mir.symbols.get(function.name) == Some(name))
        .unwrap_or_else(|| {
            let names: Vec<_> = mir
                .functions
                .iter()
                .map(|function| mir.symbols.get(function.name))
                .collect();
            panic!("no function `{name}` among {names:?}")
        });
    plan.frame_needs_reset(&mir, &function.blocks, &function.locals)
}

const READER: &str =
    "function whoAmI(this: any): string { return this === undefined ? 'u' : 'r'; }\n";

#[test]
fn a_leaf_needs_no_discard() {
    let source =
        format!("{READER}export function double(x: number): number {{ return x * 2 + 1; }}\n");
    assert!(!needs_reset(&source, "double"));
}

#[test]
fn a_plain_call_of_a_reader_keeps_the_discard() {
    let source = format!("{READER}export function relay(): string {{ return whoAmI(); }}\n");
    assert!(needs_reset(&source, "relay"));
}

#[test]
fn a_call_of_a_frame_that_discards_for_itself_needs_none() {
    let source = format!(
        "{READER}function relay(): string {{ return whoAmI(); }}\n\
         export function viaRelay(): string {{ return relay() + relay(); }}\n"
    );
    assert!(!needs_reset(&source, "via_relay"));
}

#[test]
fn a_called_function_value_keeps_the_discard() {
    let source = format!(
        "{READER}export function viaCallback(run: () => string): string {{ return run(); }}\n"
    );
    assert!(needs_reset(&source, "via_callback"));
}

#[test]
fn a_function_value_handed_to_an_operation_keeps_the_discard() {
    let source = format!(
        "{READER}export function viaMap(items: number[], run: (x: number) => string): string[] {{ return items.map(run); }}\n"
    );
    assert!(needs_reset(&source, "via_map"));
}

#[test]
fn an_operation_over_records_discards_only_when_a_record_may_hold_a_function() {
    let holding = format!(
        "{READER}interface Box {{ value: number; show: () => string }}\n\
         export function find(boxes: Box[], box: Box): number {{ return boxes.indexOf(box); }}\n"
    );
    assert!(needs_reset(&holding, "find"));
    let plain = format!(
        "{READER}interface Box {{ value: number; label: string }}\n\
         export function find(boxes: Box[], box: Box): number {{ return boxes.indexOf(box); }}\n"
    );
    assert!(!needs_reset(&plain, "find"));
}

#[test]
fn a_callable_type_parameter_keeps_the_discard_and_an_unbounded_one_does_not() {
    let callable = format!(
        "{READER}export function first<F extends () => string>(items: F[]): number {{ return items.indexOf(items[0]); }}\n"
    );
    assert!(needs_reset(&callable, "first"));
    let unbounded = format!(
        "{READER}export function firstIndex<T>(items: T[], item: T): number {{ return items.indexOf(item); }}\n"
    );
    assert!(!needs_reset(&unbounded, "first_index"));
}

#[test]
fn an_erased_operand_keeps_the_discard() {
    let source = format!(
        "{READER}export function text(value: any): string {{ return String(value) + '!'; }}\n"
    );
    assert!(needs_reset(&source, "text"));
}
