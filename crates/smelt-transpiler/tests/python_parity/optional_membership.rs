//! The Python membership cases shared with the Presence proof.

use crate::common::{TestResult, ensure};

/// An integer conversion requires the optional text to be present on the
/// branch that uses it. The opposite branch always returns zero.
#[test]
fn literal_membership_proves_presence() -> TestResult {
    let document: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../proofs/cases/python_presence.json"
    ))?;
    let cases = document
        .get("cases")
        .and_then(serde_json::Value::as_array)
        .ok_or("missing cases")?;
    for case in cases {
        let items = if case["has_none"] == true {
            "None, ''"
        } else {
            "'', 'x'"
        };
        let op = if case["negated"] == true {
            "not in"
        } else {
            "in"
        };
        let (yes, no) = if case["outcome"] == true {
            ("int(x)", "0")
        } else {
            ("0", "int(x)")
        };
        let source = format!(
            "def convert(x: str | None) -> int:\n    return {yes} if x {op} ({items}) else {no}\n"
        );
        let mut ctx = smelt_frontend_py::HirCtx::new();
        let result = smelt_frontend_py::to_hir(&source, smelt_hir::FileId(0), &mut ctx);
        ensure(
            result.is_ok() == (case["answer"] == "present"),
            format!("{case}: {result:?}"),
        )?;
    }
    Ok(())
}
