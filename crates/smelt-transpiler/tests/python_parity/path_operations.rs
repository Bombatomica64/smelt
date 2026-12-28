//! Native paths retain lexical parent components until resolved.

#[test]
fn paths_are_typed_across_calls() -> crate::common::TestResult {
    crate::verify_python_parity("path_operations")
}

/// Invalid UTF-8 and CRLF must survive both the read and the write.
#[test]
fn binary_path_round_trip() -> crate::common::TestResult {
    let scratch = crate::common::TempProject::new()?;
    std::fs::create_dir(scratch.path())?;
    let data = b"\x00\xff\r\n";
    std::fs::write(scratch.path().join("input"), data)?;
    let source = format!(
        r#"from pathlib import Path

def save(path: Path, data: bytes) -> int:
    return path.write_bytes(data + data)

root = Path({:?})
print(save(root / "output", (root / "input").read_bytes()))
"#,
        scratch.path()
    );
    crate::verified_source("binary_path_round_trip", &source, "8\n")?;
    crate::common::ensure(
        std::fs::read(scratch.path().join("output"))? == data.repeat(2),
        "binary concatenation changed the contents",
    )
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

/// Appending through a managed handle must preserve the initial contents.
#[test]
fn managed_text_streams() -> crate::common::TestResult {
    let scratch = crate::common::TempProject::new()?;
    std::fs::create_dir(scratch.path())?;
    let source = format!(
        r#"from pathlib import Path

def report(path: Path) -> None:
    with open(path, "w", encoding="utf-8") as initial:
        initial.write("first ")
    with open(path, "a", encoding="utf-8") as output:
        print(output.write("ñ📦"))
    with open(path) as reader:
        print(reader.read())
        print(reader.read() == "")

report(Path({:?}))
"#,
        scratch.path().join("report")
    );
    crate::verified_source("managed_text_streams", &source, "2\nfirst ñ📦\nTrue\n")?;
    Ok(())
}

/// A dictionary crossing an Any boundary still contains paths.
#[test]
fn paths_in_dynamic_mappings() -> crate::common::TestResult {
    crate::verified_source(
        "paths_in_dynamic_mappings",
        r#"from pathlib import Path
from typing import Any

def directory(values: dict[str, Any]) -> Path:
    return values["root"]

def show(path: Path) -> None:
    print(directory({"root": path}).name)

show(Path("src/tools"))
"#,
        "tools\n",
    )?;
    Ok(())
}
