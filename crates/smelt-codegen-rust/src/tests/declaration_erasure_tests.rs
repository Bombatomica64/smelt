//! What the text of a declaration erases is recorded at the declaration.
//!
//! The storage of a class or interface, and what converts it, belong to no
//! function. Its erasures used to carry the span of the program's first
//! function, where two declarations erasing alike were one record.

use super::*;

/// One record per declaration (an object type without a name is declared where it
/// is first written) whose field holds an erased type, however many
/// of its impls spell the type, and none at the function the text is rendered
/// with.
#[test]
fn a_field_erases_at_its_declaration() {
    const SOURCE: &str = r"
export function first(value: number): number {
  return value + 1;
}
interface Closed {
  stop: (reason: string) => never;
}
interface Sealed {
  halt: (code: never) => number;
}
export function open(value: unknown): { end: (reason: number) => never } {
  return value as { end: (reason: number) => never };
}
export function closed(value: unknown): Closed {
  return value as Closed;
}
export function sealed(value: unknown): Sealed {
  return value as Sealed;
}
export function erased(one: Closed, two: Sealed): unknown[] {
  return [one, two, open(one)];
}
";
    let mut ctx = HirCtx::new();
    assert!(to_hir(SOURCE, FileId(0), &mut ctx).is_ok(), "HIR");
    let Ok(mut mir) = smelt_mir::lower_hir(&ctx.krate) else {
        panic!("MIR lowering failed");
    };
    smelt_mir::opt::optimize(&mut mir);
    let Ok(settled) = SettledProgram::of(&mir) else {
        panic!("settling failed");
    };
    let Ok(program) = settled.prepare() else {
        panic!("planning failed");
    };
    let Ok(root) = crate_builder::emit_root(
        &program,
        GeneratedAllocator::System,
        Vec::new(),
        |_function, _context| crate_builder::FreeFunctionHome::Root,
    ) else {
        panic!("emission failed");
    };
    let mut erasures = root.erasures;
    smelt_hir::normalize_erasures(&mut erasures);
    let recorded_in = |from: &str, to: &str| {
        let offset = |text| {
            SOURCE
                .find(text)
                .and_then(|offset| u32::try_from(offset).ok())
                .unwrap_or(u32::MAX)
        };
        erasures
            .iter()
            .filter(|record| {
                record.reason == smelt_hir::ErasureReason::NeverValue
                    && (offset(from)..offset(to)).contains(&record.span.start)
            })
            .count()
    };
    assert_eq!(
        [
            recorded_in("export function first", "interface Closed"),
            recorded_in("interface Closed", "interface Sealed"),
            recorded_in("interface Sealed", "export function open"),
            recorded_in("{ end: (reason", " {\n  return value as { end"),
        ],
        [0, 1, 1, 1],
        "{erasures:?}"
    );
}
