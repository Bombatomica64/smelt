//! Which frames keep the receiver-channel discard, on TypeScript lowered
//! through the real frontend and MIR pipeline.

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use super::ThisChannelPlan;
use crate::{Mir, lower_hir, opt};

type TestResult = Result<(), String>;

fn mir_of(source: &str) -> Result<Mir, String> {
    let mut ctx = HirCtx::new();
    to_hir(source, FileId(0), &mut ctx)
        .map_err(|error| format!("HIR lowering failed: {error:?}"))?;
    let mut mir =
        lower_hir(&ctx.krate).map_err(|errors| format!("MIR lowering failed: {errors:?}"))?;
    opt::optimize(&mut mir);
    Ok(mir)
}

/// Whether the function named `name` in `source` must discard the receiver.
fn needs_reset(source: &str, name: &str) -> Result<bool, String> {
    let mir = mir_of(source)?;
    let plan = ThisChannelPlan::new(&mir);
    let function = mir
        .functions
        .iter()
        .find(|function| mir.symbols.get(function.name) == Some(name))
        .ok_or_else(|| {
            let names: Vec<_> = mir
                .functions
                .iter()
                .map(|function| mir.symbols.get(function.name))
                .collect();
            format!("no function `{name}` among {names:?}")
        })?;
    Ok(plan.frame_needs_reset(&mir, &function.blocks, &function.locals))
}

const READER: &str =
    "function whoAmI(this: any): string { return this === undefined ? 'u' : 'r'; }\n";

#[test]
fn a_leaf_needs_no_discard() -> TestResult {
    let source =
        format!("{READER}export function double(x: number): number {{ return x * 2 + 1; }}\n");
    assert!(!needs_reset(&source, "double")?);
    Ok(())
}

#[test]
fn a_plain_call_of_a_reader_keeps_the_discard() -> TestResult {
    let source = format!("{READER}export function relay(): string {{ return whoAmI(); }}\n");
    assert!(needs_reset(&source, "relay")?);
    Ok(())
}

#[test]
fn a_call_of_a_frame_that_discards_for_itself_needs_none() -> TestResult {
    let source = format!(
        "{READER}function relay(): string {{ return whoAmI(); }}\n\
         export function viaRelay(): string {{ return relay() + relay(); }}\n"
    );
    assert!(!needs_reset(&source, "via_relay")?);
    Ok(())
}

#[test]
fn a_called_function_value_keeps_the_discard() -> TestResult {
    let source = format!(
        "{READER}export function viaCallback(run: () => string): string {{ return run(); }}\n"
    );
    assert!(needs_reset(&source, "via_callback")?);
    Ok(())
}

#[test]
fn a_function_value_handed_to_an_operation_keeps_the_discard() -> TestResult {
    let source = format!(
        "{READER}export function viaMap(items: number[], run: (x: number) => string): string[] {{ return items.map(run); }}\n"
    );
    assert!(needs_reset(&source, "via_map")?);
    Ok(())
}

#[test]
fn an_operation_over_records_discards_only_when_a_record_may_hold_a_function() -> TestResult {
    let holding = format!(
        "{READER}interface Box {{ value: number; show: () => string }}\n\
         export function find(boxes: Box[], box: Box): number {{ return boxes.indexOf(box); }}\n"
    );
    assert!(needs_reset(&holding, "find")?);
    let plain = format!(
        "{READER}interface Box {{ value: number; label: string }}\n\
         export function find(boxes: Box[], box: Box): number {{ return boxes.indexOf(box); }}\n"
    );
    assert!(!needs_reset(&plain, "find")?);
    Ok(())
}

#[test]
fn a_callable_type_parameter_keeps_the_discard_and_an_unbounded_one_does_not() -> TestResult {
    let callable = format!(
        "{READER}export function first<F extends () => string>(items: F[]): number {{ return items.indexOf(items[0]); }}\n"
    );
    assert!(needs_reset(&callable, "first")?);
    let unbounded = format!(
        "{READER}export function firstIndex<T>(items: T[], item: T): number {{ return items.indexOf(item); }}\n"
    );
    assert!(!needs_reset(&unbounded, "first_index")?);
    Ok(())
}

#[test]
fn an_erased_operand_keeps_the_discard() -> TestResult {
    let source = format!(
        "{READER}export function text(value: any): string {{ return String(value) + '!'; }}\n"
    );
    assert!(needs_reset(&source, "text")?);
    Ok(())
}
