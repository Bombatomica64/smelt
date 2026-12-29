from pathlib import Path as FilePath


def below(root: FilePath, child: FilePath) -> str:
    return child.parent.relative_to(root).as_posix()


base = FilePath("workspace/")
manifest = base / "crates" / FilePath("pkg", "Cargo.toml")
print(manifest.name, below(base, manifest))
print(base.relative_to(base).as_posix())
print((base / "../other").as_posix())
print((base / "/elsewhere").as_posix())
print(FilePath().is_dir())
