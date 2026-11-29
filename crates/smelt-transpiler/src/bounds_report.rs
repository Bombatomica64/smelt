//! `smelt-bounds-certificates.json`: what `[build] certified-bounds` proved.
//!
//! One record per list read the build indexes directly, each with the two LP
//! implications that prove it (`0 <= index`, `index <= len - 1`) in the shared
//! LP fixture form (`A`, `b`, `c`, the bound `d`, multipliers `y`), so an
//! independent checker can replay every fact the compiler relied on: each is
//! valid iff `y >= 0`, `A^T y = c` and `b^T y <= d`. The header carries the
//! counts the measurement reports quote (candidate sites, proven reads, LPs,
//! the largest LP, solver and checker time).

use std::path::Path;

use serde_json::{Value, json};
use smelt_mir::opt::{BoundsReport, Certificate};

use crate::CliResult;
use crate::report;

/// File name of the sidecar, next to the generated crate's `Cargo.toml`.
pub(crate) const SIDECAR_FILE_NAME: &str = "smelt-bounds-certificates.json";

/// Writes the sidecar for `bounds` into `output_dir` (only when its bytes change).
pub(crate) fn write_sidecar(output_dir: &Path, bounds: &BoundsReport) -> CliResult<()> {
    let mut text = serde_json::to_string_pretty(&render(bounds))?;
    text.push('\n');
    report::write_if_changed(&output_dir.join(SIDECAR_FILE_NAME), &text)
}

/// The sidecar's JSON value.
fn render(bounds: &BoundsReport) -> Value {
    let queries = &bounds.queries;
    json!({
        "sites": bounds.sites,
        "proven": bounds.proven.len(),
        "bodies_given_up": bounds.bodies_given_up,
        "lps": queries.lps,
        "certified": queries.certified,
        "rejected": queries.rejected,
        "solver_errors": queries.solver_errors,
        "max_lp_rows": queries.max_rows,
        "max_lp_columns": queries.max_columns,
        "facts": bounds.proven.iter().map(|read| json!({
            "body": read.body,
            "block": read.block,
            "statement": read.statement,
            "lower": certificate(&read.lower),
            "upper": certificate(&read.upper),
        })).collect::<Vec<_>>(),
    })
}

/// One implication certificate.
fn certificate(certificate: &Certificate) -> Value {
    json!({
        "kind": "lp-implication",
        "A": certificate.a,
        "b": certificate.b,
        "c": certificate.c,
        "d": certificate.d,
        "y": certificate.y,
    })
}
