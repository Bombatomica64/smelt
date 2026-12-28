//! Native paths retain lexical parent components until resolved.

#[test]
fn paths_are_typed_across_calls() -> crate::common::TestResult {
    crate::verify_python_parity("path_operations")
}

/// Both programs use the same scratch directory. The second run must accept
/// the existing directory and recreate the file removed by the first.
#[test]
fn path_text_round_trip() -> crate::common::TestResult {
    let scratch = crate::common::TempProject::new()?;
    let source = format!(
        r#"from pathlib import Path

def run(root: Path) -> None:
    directory = root / "reports" / "today"
    directory.mkdir(parents=True, exist_ok=True)
    report = directory / "ranking.md"
    print(report.write_text("ñ📦\r\n", encoding="utf-8"))
    print(report.read_text().splitlines())
    print([entry.name for entry in directory.iterdir()])
    report.unlink()
    print(report.exists())

run(Path({:?}))
"#,
        scratch.path()
    );
    crate::verified_source(
        "path_text_round_trip",
        &source,
        "4\n['ñ📦']\n['ranking.md']\nFalse\n",
    )?;
    Ok(())
}
