//! What the pass tests on TypeScript sources share.

#![expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use crate::{Mir, format_compact, lower_hir, opt, validate};

/// Fails the test with `message`.
pub(super) fn fail(message: String) -> ! {
    std::panic::resume_unwind(Box::new(message))
}

/// Lowers and optimizes `source`, and asserts the result validates.
pub(super) fn optimized(source: &str) -> Mir {
    let mut ctx = HirCtx::new();
    let lowered = to_hir(source, FileId(0), &mut ctx);
    assert!(lowered.is_ok(), "HIR: {lowered:?}");
    let mut mir = lower_hir(&ctx.krate).unwrap_or_else(|errors| fail(format!("MIR: {errors:?}")));
    opt::optimize(&mut mir);
    assert_eq!(validate(&mir), Vec::new());
    mir
}

/// The dump of the function `f` of `mir`.
pub(super) fn dump_of_f(mir: &Mir) -> String {
    let dump = format_compact(mir);
    let function = dump
        .split("\n\n")
        .find(|item| item.trim_start().starts_with("fn f "))
        .unwrap_or_else(|| fail(format!("no function `f`:\n{dump}")));
    function.to_owned()
}
