//! Programs the tests of the analyses run on, through the real frontend.

#![expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use crate::{Mir, lower_hir, opt};

/// Lower TypeScript source to the MIR the optimizer starts from.
pub(super) fn lowered(source: &str) -> Result<Mir, String> {
    let mut ctx = HirCtx::new();
    to_hir(source, FileId(0), &mut ctx)
        .map_err(|error| format!("HIR lowering failed: {error:?}"))?;
    lower_hir(&ctx.krate).map_err(|errors| format!("MIR lowering failed: {errors:?}"))
}

/// Lower TypeScript source to optimized MIR.
pub(super) fn mir_of(source: &str) -> Result<Mir, String> {
    let mut mir = lowered(source)?;
    opt::optimize(&mut mir);
    Ok(mir)
}
