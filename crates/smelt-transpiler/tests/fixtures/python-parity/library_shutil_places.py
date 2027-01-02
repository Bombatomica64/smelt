"""What `shutil.copy`, `copy2` and `move` answer: the path they were given, or
the text of the place inside a folder."""

import shutil
import tempfile
from pathlib import Path


def asked(folder: Path, name: str) -> Path:
    """A path whose making shows."""
    print("asks for", name)
    return folder / name


def texts(root: str) -> None:
    """A text answers a text."""
    source = root + "/one.txt"
    copied = shutil.copy(source, root + "/two.txt")
    print(copied.endswith("/two.txt"), len(copied) == len(source))
    print(shutil.copy2(source, root + "/in").removeprefix(root))
    lengths: list[int] = [len(shutil.move(copied, root + "/in")) - len(root)]
    print(lengths)


def paths(root: Path) -> None:
    """A path answers itself, and a text for a folder."""
    for name in ("three.txt", "in"):
        placed = shutil.copy(root / "one.txt", asked(root, name))
        if isinstance(placed, Path):
            print("path", placed.name, placed.read_text())
        else:
            print("text", placed.removeprefix(str(root)))
    moved = shutil.move(root / "three.txt", root / "four.txt")
    print(moved == root / "four.txt", str(moved).removeprefix(str(root)))
    shutil.copy2(root / "one.txt", asked(root, "five.txt"))
    copied: Path | str = shutil.copy(
        dst=asked(root, "six.txt"), src=asked(root, "one.txt")
    )
    print(Path(copied).name, Path(shutil.copy(root / "one.txt", root / "in")).name)


def last(root: Path, place: str | Path) -> str:
    """A value that is either answers the text of its path."""
    return str(shutil.copy(root / "one.txt", place)).removeprefix(str(root))


with tempfile.TemporaryDirectory() as made:
    Path(made, "in").mkdir()
    Path(made, "one.txt").write_text("one")
    texts(made)
    paths(Path(made))
    print(last(Path(made), made + "/seven"), last(Path(made), Path(made, "eight")))
    try:
        shutil.move(Path(made, "one.txt"), Path(made, "in"))
    except shutil.Error as error:
        print(str(error).replace(made, ""))
