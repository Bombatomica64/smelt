"""Count Row clones in untimed copies of the crates built by compare.py."""

from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
WORK = HERE.parents[1] / "target/bench-pipeline"
DERIVE = "#[derive(Clone, Debug, Default, PartialEq)]\nstruct Row {"


def measure(label):
    project = WORK / label
    with tempfile.TemporaryDirectory(dir=project) as folder:
        crate = Path(folder) / "copies"
        shutil.copytree(project / "dist", crate, ignore=shutil.ignore_patterns("target"))
        # Corgi caches the Cargo workspace root by manifest contents.
        with (crate / "Cargo.toml").open("a") as manifest:
            manifest.write(f"\n# clone counter {Path(folder).name}\n")
        main = crate / "src/main.rs"
        source = main.read_text()
        if source.count(DERIVE) != 1:
            raise RuntimeError("expected one generated Row with derived Clone")
        main.write_text(source.replace(DERIVE, DERIVE.replace("Clone, ", "")))
        shutil.copy(HERE / "copies.rs", crate / "src/driver.rs")
        print(label, flush=True)
        subprocess.run(["corgi", "run"], cwd=crate, check=True)


if __name__ == "__main__":
    for side in ("before", "after"):
        measure(side)
