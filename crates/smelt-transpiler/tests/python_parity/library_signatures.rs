//! Each row of the table of Python's standard library against `CPython`.

use std::io::Write as _;
use std::process::{Command, Stdio};

use smelt_stdlib::{all_py_library_functions, py_library_class_named};

use crate::common::{TestResult, ensure};

/// A signature of the table says the names, the order, the kinds and the
/// defaults of `CPython`'s parameters. `scripts/check_py_library.py` compares
/// them with what `inspect.signature` tells.
#[test]
fn the_library_table_has_cpythons_signatures() -> TestResult {
    let rows: Vec<_> = all_py_library_functions()
        .map(|function| {
            let row = function.row();
            let owner = row.name.rsplit_once('.').map_or("", |(owner, _)| owner);
            serde_json::json!({
                "name": row.name,
                "kind": format!("{:?}", row.kind),
                "signature": row.signature,
                "aliases": py_library_class_named(owner).map_or(&[][..], |class| class.aliases),
            })
        })
        .collect();
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/check_py_library.py"
    );
    let mut check = Command::new("python3")
        .args(["-I", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    if let Some(mut input) = check.stdin.take() {
        input.write_all(serde_json::to_string(&rows)?.as_bytes())?;
    }
    let answered = check.wait_with_output()?;
    ensure(
        answered.status.success(),
        String::from_utf8_lossy(&answered.stdout),
    )
}
