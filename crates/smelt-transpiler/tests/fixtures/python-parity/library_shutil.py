"""Copies, moves and removals by `shutil`, in folders of `tempfile`."""

import os
import shutil
import tempfile
from pathlib import Path


def left_behind() -> str:
    # Nothing names the folder after this, so it goes.
    folder = tempfile.TemporaryDirectory()
    Path(folder.name, "file").write_text("x")
    return folder.name


def names(folder: Path) -> list[str]:
    """What is below `folder`."""
    return sorted(str(path.relative_to(folder)) for path in folder.rglob("*"))


def python_files(folder: str, inside: list[str]) -> set[str]:
    """What `copytree` leaves out: the Python files, told by name."""
    print("asks for", os.path.basename(folder), sorted(inside))
    return {name for name in inside if name.endswith(".py")}


def fill(root: Path) -> None:
    """A small tree with a link in it."""
    (root / "a" / "b").mkdir(parents=True)
    (root / "a" / "one.txt").write_text("one")
    (root / "a" / "run.py").write_text("run")
    (root / "a" / "b" / "two.pyc").write_text("two")
    os.chmod(root / "a" / "one.txt", 0o755)
    os.symlink("one.txt", root / "a" / "link")


def copies(root: Path) -> None:
    """Copies of a file and of a tree."""
    source = root / "a" / "one.txt"
    copied = shutil.copyfile(source, root / "plain")
    print(copied.name, copied.read_text(), copied.stat().st_mode & 0o111)
    text = shutil.copyfile(str(source), str(root / "text"))
    print(text.endswith("text"), os.path.getsize(text))
    shutil.copy(source, root / "a" / "b")
    print(oct((root / "a" / "b" / "one.txt").stat().st_mode & 0o777))
    shutil.copy2(source, root / "exact")
    print((root / "exact").stat().st_mtime_ns == source.stat().st_mtime_ns)
    tree = shutil.copytree(root / "a", root / "tree")
    print(tree.name, names(tree), (tree / "link").is_symlink())
    shutil.copytree(
        root / "a", root / "few", ignore=shutil.ignore_patterns("*.py[co]", "b*")
    )
    print(names(root / "few"))
    shutil.copytree(root / "a", root / "none", symlinks=True, ignore=python_files)
    print(names(root / "none"), (root / "none" / "link").is_symlink())
    shutil.copytree(root / "few", root / "none", dirs_exist_ok=True)
    print(names(root / "none"))


def moves(root: Path) -> None:
    """Moves to a new name and into a folder."""
    shutil.move(root / "plain", root / "tree")
    shutil.move(str(root / "few"), root / "renamed")
    print((root / "tree" / "plain").read_text(), names(root / "renamed"))
    try:
        shutil.move(root / "exact", root / "exact")
        shutil.copyfile(root / "exact", root / "tree" / "exact")
        shutil.move(root / "exact", root / "tree")
    except shutil.Error as error:
        print("Error", str(error).replace(str(root), "ROOT"))
    try:
        shutil.move(root / "tree", root / "tree" / "b")
    except shutil.Error as error:
        print("Error", str(error).replace(str(root), "ROOT"))


def failures(root: Path) -> None:
    """What each function raises."""
    try:
        shutil.copyfile(root / "exact", root / "exact")
    except shutil.SameFileError as error:
        print("SameFileError", str(error).replace(str(root), "ROOT"))
    try:
        shutil.copyfile(root / "absent", root / "x")
    except OSError as error:
        print(type(error).__name__, str(error).replace(str(root), "ROOT"))
    try:
        shutil.copyfile(root / "a", root / "x")
    except IsADirectoryError as error:
        print(str(error).replace(str(root), "ROOT"))
    try:
        shutil.copytree(root / "a", root / "tree")
    except FileExistsError as error:
        print(str(error).replace(str(root), "ROOT"))
    try:
        shutil.rmtree(root / "absent")
    except FileNotFoundError as error:
        print(str(error).replace(str(root), "ROOT"))
    try:
        shutil.rmtree(str(root / "exact"))
    except NotADirectoryError as error:
        print(str(error).replace(str(root), "ROOT"))
    os.symlink("gone", root / "a" / "dangling")
    try:
        shutil.copytree(root / "a", root / "half")
    except shutil.Error as error:
        print("Error", str(error).replace(str(root), "ROOT"))
    print(names(root / "half"))


def main() -> None:
    """Work in a temporary folder and look at what is left of it."""
    with tempfile.TemporaryDirectory(prefix="smelt-", suffix="-test") as folder:
        root = Path(folder)
        print(root.name[:6], root.name[-5:], len(root.name), root.is_absolute())
        print(oct(root.stat().st_mode & 0o777))
        fill(root)
        copies(root)
        moves(root)
        failures(root)
        shutil.rmtree(root / "a")
        shutil.rmtree(root / "a", ignore_errors=True)
        print(names(root)[:3])
        with tempfile.TemporaryDirectory(dir=root) as inner:
            print(Path(inner).parent == root, len(os.path.basename(inner)))
        print(os.path.exists(inner))
    print(root.exists())
    held = tempfile.TemporaryDirectory()
    print(os.path.isdir(held.name))
    held.cleanup()
    held.cleanup()
    print(os.path.isdir(held.name))
    print(os.path.isdir(left_behind()))
    made = tempfile.mkdtemp(prefix="smelt-")
    print(os.path.dirname(made) == tempfile.gettempdir(), os.listdir(made))
    os.rmdir(made)
    shell = shutil.which("sh")
    print(shell is not None and os.path.isabs(shell), shutil.which("no-such-program"))


main()
