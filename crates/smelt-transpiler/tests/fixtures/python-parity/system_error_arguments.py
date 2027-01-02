"""What an `OSError` keeps: its number is an `int`, and its file is what the program gave."""

import shutil
from pathlib import Path


def missing(name: str) -> None:
    try:
        open(name)
    except OSError as error:
        number = error.args[0]
        print(number == 2, number == "2", type(number).__name__, number + 1)
        print(error.args, error.errno, error.filename)
        print([kept for kept in error.args])


def moved(name: str) -> None:
    try:
        shutil.copy(Path(name), Path("other"))
    except OSError as error:
        print(error.args, type(error.filename).__name__, error.filename == Path(name))
        print(error.args[0] * 2)


def removed(place: Path) -> None:
    try:
        shutil.rmtree(place)
    except OSError as error:
        print(
            error.args,
            error.errno,
            repr(error.filename),
            error.filename == place,
            error.filename2,
        )


missing("no such file")
moved("no such file")
try:
    Path("no/such/folder").mkdir()
except OSError as error:
    print(error.args[0] == 2, error.args[0] - 2, error.args[1])
removed(Path("no such folder"))
try:
    shutil.rmtree("no such folder")
except OSError as error:
    print(repr(error.filename), error.filename == "no such folder")
try:
    raise OSError(5, "told", "file")
except OSError as error:
    print(error.args[0] + 1, error.filename)
try:
    raise OSError(5, "told", Path("file"))
except OSError as error:
    print(repr(error.filename))
