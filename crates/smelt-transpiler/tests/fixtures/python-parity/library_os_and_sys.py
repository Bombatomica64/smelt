"""`os` and `sys`: folders, the environment, the standard streams, and how a
program ends."""

import os
import sys
from os import environ, getenv
from sys import stderr


def show_folders() -> None:
    top = "library_os_and_sys_files"
    os.makedirs(os.path.join(top, "deep", "er"))
    os.makedirs(os.path.join(top, "deep"), exist_ok=True)
    try:
        os.makedirs(os.path.join(top, "deep"))
    except FileExistsError as error:
        print(error.errno, error.strerror, error.filename)
    try:
        os.mkdir(os.path.join(top, "no", "where"))
    except FileNotFoundError as error:
        print(error)
    with open(os.path.join(top, "b.txt"), "w") as out:
        print("written by print", 3, sep="-", file=out)
    os.rename(os.path.join(top, "b.txt"), os.path.join(top, "a.txt"))
    print(sorted(os.listdir(top)))
    before = os.getcwd()
    os.chdir(top)
    print(os.path.basename(os.getcwd()), sorted(os.listdir()))
    with open("a.txt") as given:
        print(repr(given.read()))
    os.chdir(before)
    try:
        os.rmdir(top)
    except OSError as error:
        print(type(error).__name__, error.strerror)
    os.remove(os.path.join(top, "a.txt"))
    os.rmdir(os.path.join(top, "deep", "er"))
    os.rmdir(os.path.join(top, "deep"))
    os.rmdir(top)
    print(os.path.exists(top))


def show_environment() -> None:
    print(os.environ.get("SMELT_NO_SUCH", "none"), getenv("SMELT_NO_SUCH"))
    print("PATH" in environ, len(os.environ["PATH"]) > 0)
    os.environ["SMELT_SET_HERE"] = "yes"
    print(getenv("SMELT_SET_HERE", "no"), environ["SMELT_SET_HERE"])
    del os.environ["SMELT_SET_HERE"]
    print(os.getenv("SMELT_SET_HERE", "gone"))
    try:
        print(os.environ["SMELT_NO_SUCH"])
    except KeyError as error:
        print("KeyError", error)


def show_streams() -> None:
    print("first")
    count = sys.stdout.write("second\n")
    print(count, sys.stdout.name, sys.stderr.name, sys.stdin.name)
    sys.stdout.writelines(["third\n", "fourth\n"])
    sys.stdout.flush()
    stream = sys.stdout if count > 3 else sys.stderr
    print("fifth", file=stream)
    print("to error", file=stderr)
    sys.stderr.write("also to error\n")
    print(sys.stdin.readable(), sys.stdout.readable(), sys.stdout.fileno())
    print(repr(sys.stdin.read()))


def ends_with(status: int | str | None) -> None:
    try:
        sys.exit(status)
    except SystemExit as error:
        print("ended", repr(error.code), error.code == status)


def checked(value: int) -> int:
    if value > 0:
        return value
    sys.exit(f"bad value {value}")


show_folders()
show_environment()
show_streams()
print(len(sys.argv), sys.argv[1:], sys.maxsize, sys.platform)
print(os.sep, os.pathsep, repr(os.linesep), os.curdir, os.pardir, os.devnull)
ends_with(None)
ends_with(3)
ends_with("text")
try:
    sys.exit()
except SystemExit as error:
    print(repr(error), error.code is None)
print(checked(4))
try:
    print("body")
    sys.exit(0)
finally:
    print("finally")
print("never printed")
