#!/usr/bin/env python3
"""Compare the table of Python's standard library with the library itself.

The table (`crates/smelt-stdlib/src/py_library`) gives each function by the
signature Smelt takes it with. A name, a kind or a default that is not CPython's
must fail here and not in a user's program.

Reads the rows as JSON on standard input: a list of objects with `name`, `kind`,
`signature` and `aliases`, the other names of the class a member belongs to.
Prints what differs and exits with 1, or says how many rows it compared. With
`--unmapped` it lists the parameters of CPython's that no row takes.

A row may take less than CPython's function: leave out a parameter that has a
default, ask for one that has a default, take one by name only, or take a `*args`
as one positional argument.
"""

from __future__ import annotations

import ast
import datetime
import http.client
import importlib
import inspect
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import types
import urllib.error
import urllib.parse
import zoneinfo
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from inspect import Parameter
from pathlib import Path

POSITIONAL = (Parameter.POSITIONAL_ONLY, Parameter.POSITIONAL_OR_KEYWORD)
MISSING = object()

# What the functions of `subprocess` pass on as `**kwargs`.
PROCESS = "args, bufsize=-1, executable=None, stdin=None, stdout=None, stderr=None, preexec_fn=None, close_fds=True, shell=False, cwd=None, env=None, startupinfo=None, creationflags=0, restore_signals=True, start_new_session=False, pass_fds=(), *, user=None, group=None, extra_groups=None, umask=-1, pipesize=-1, process_group=None"
TEXT = "encoding=None, errors=None, text=None, universal_newlines=None"

# CPython gives these a text signature that leaves out what they take, or none.
# The parameters are typeshed's (`stdlib/builtins.pyi`, `stdlib/typing.pyi`).
TYPESHED = {
    "http.client.HTTPResponse.__exit__": "(self, /, *exc_info)",
    "time.time": "()",
    "time.monotonic": "()",
    "time.perf_counter": "()",
    "zoneinfo.ZoneInfo": "(key)",
    "datetime.date": "(year, month, day)",
    "datetime.datetime.isoformat": "(self, sep='T', timespec='auto')",
    "datetime.datetime.astimezone": "(self, tz=None)",
    "datetime.datetime.replace": "(self, year=..., month=..., day=..., hour=..., minute=..., second=..., microsecond=..., tzinfo=..., *, fold=...)",
    "datetime.datetime.date": "(self, /)",
    "datetime.timedelta": "(days=0, seconds=0, microseconds=0, milliseconds=0, minutes=0, hours=0, weeks=0)",
    "builtins.bytes.startswith": "(self, prefix, start=None, end=None, /)",
    "builtins.bytes.endswith": "(self, suffix, start=None, end=None, /)",
    "builtins.bytes.hex": "(self, sep=None, bytes_per_sep=1)",
    "re.Match.group": "(self, *groups)",
    "os.chmod": "(path, mode, *, dir_fd=None, follow_symlinks=...)",
    "io.TextIOWrapper.__exit__": "(self, *args)",
    "io.BufferedIOBase.__exit__": "(self, *args)",
    "argparse.ArgumentParser.add_argument_group": "(self, title=None, description=None, *, prefix_chars=..., argument_default=..., conflict_handler=...)",
    "argparse.ArgumentParser.add_mutually_exclusive_group": "(self, *, required=False)",
    "argparse._SubParsersAction.add_parser": "(self, name, *, deprecated=False, help=None, aliases=[], prog=None, usage=None, description=None, epilog=None, parents=[], formatter_class='HelpFormatter', prefix_chars='-', fromfile_prefix_chars=None, argument_default=None, conflict_handler='error', add_help=True, allow_abbrev=True, exit_on_error=True, suggest_on_error=True, color=True)",
    "subprocess.run": f"({PROCESS}, input=None, capture_output=False, check=False, {TEXT}, timeout=None)",
    "subprocess.check_output": f"({PROCESS}, input=None, {TEXT}, timeout=None)",
    "subprocess.call": f"({PROCESS}, {TEXT}, timeout=None)",
    "subprocess.check_call": f"({PROCESS}, {TEXT}, timeout=None)",
}


# Before 3.13 the primitive lock methods expose no inspectable signatures.
if sys.version_info < (3, 13):
    TYPESHED.update({
        "threading.Lock": "()",
        "threading.Lock.acquire": "(self, /, blocking=True, timeout=-1)",
        "threading.Lock.release": "(self, /)",
        "threading.Lock.locked": "(self, /)",
        "threading.Lock.__enter__": "(self, /)",
        "threading.Lock.__exit__": "(self, /, *exc_info)",
    })


@dataclass
class Row:
    """One row of the table."""

    name: str
    kind: str
    signature: str
    aliases: list[str]


def load_rows(text: str) -> list[Row]:
    """The rows in the JSON `text`."""
    return [Row(**row) for row in json.loads(text)]


def denoted(name: str) -> object:
    """What the qualified `name` denotes, or `MISSING`."""
    parts = name.split(".")
    for length in range(len(parts), 0, -1):
        try:
            value = importlib.import_module(".".join(parts[:length]))
        except ImportError:
            continue
        for part in parts[length:]:
            value = (
                inspect.getattr_static(value, part, MISSING)
                if inspect.isclass(value)
                else getattr(value, part, MISSING)
            )
            if value is MISSING:
                return MISSING
        return value
    return MISSING


def samples() -> dict[str, object]:
    """An instance of each class, for the attributes only an instance has."""
    folder = Path(tempfile.gettempdir())
    incoming, outgoing = socket.socketpair()
    with incoming, outgoing:
        outgoing.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
        response = http.client.HTTPResponse(incoming)
        response.begin()
        response.close()
    failure = FileNotFoundError(2, "No such file", "one", None, "two")
    return {
        "http.client.HTTPResponse": response,
        "urllib.error.URLError": urllib.error.URLError("offline"),
        "urllib.error.HTTPError": urllib.error.HTTPError(
            "http://example.org/", 404, "Not Found", response.headers, response
        ),
        "zoneinfo.ZoneInfo": zoneinfo.ZoneInfo("UTC"),
        "urllib.parse.ParseResult": urllib.parse.urlparse("https://example.org/"),
        "datetime.date": datetime.date.today(),
        "datetime.datetime": datetime.datetime.now(datetime.timezone.utc),
        "datetime.timedelta": datetime.timedelta(),
        "pathlib.Path": folder,
        "io.TextIOWrapper": open(os.devnull),
        "io.BufferedIOBase": open(os.devnull, "rb"),
        "os.stat_result": folder.stat(),
        "re.Pattern": re.compile("(?P<name>a)"),
        "re.Match": re.match("(?P<name>a)", "a"),
        "tempfile.TemporaryDirectory": tempfile.TemporaryDirectory(),
        "builtins.bytes": b"",
        "builtins.str": "",
        "builtins.OSError": failure,
        "builtins.SystemExit": SystemExit(2),
        "subprocess.CompletedProcess": subprocess.CompletedProcess(["one"], 0),
        "subprocess.CompletedProcess[str]": subprocess.CompletedProcess(
            ["one"], 0, "out", "error"
        ),
        "subprocess.CompletedProcess[bytes]": subprocess.CompletedProcess(
            ["one"], 0, b"out", b"error"
        ),
        "subprocess.CalledProcessError": subprocess.CalledProcessError(1, ["one"]),
        "subprocess.TimeoutExpired": subprocess.TimeoutExpired(["one"], 1.5),
    }


def parameters(signature: str) -> tuple[list[Parameter], ast.expr | None]:
    """The parameters of a signature and what it answers."""
    parsed = ast.parse(f"def f{signature}: ...").body[0]
    assert isinstance(parsed, ast.FunctionDef)
    given = parsed.args
    found = []
    positional = [*given.posonlyargs, *given.args]
    defaults = [None] * (len(positional) - len(given.defaults)) + list(given.defaults)
    for at, (argument, default) in enumerate(zip(positional, defaults, strict=True)):
        kind = (
            Parameter.POSITIONAL_ONLY
            if at < len(given.posonlyargs)
            else Parameter.POSITIONAL_OR_KEYWORD
        )
        found.append(parameter(argument, kind, default))
    if given.vararg:
        found.append(parameter(given.vararg, Parameter.VAR_POSITIONAL, None))
    for argument, default in zip(given.kwonlyargs, given.kw_defaults, strict=True):
        found.append(parameter(argument, Parameter.KEYWORD_ONLY, default))
    return found, parsed.returns


def parameter(
    argument: ast.arg, kind: inspect._ParameterKind, default: ast.expr | None
) -> Parameter:
    """One parameter as `inspect` describes it."""
    value = Parameter.empty if default is None else ast.literal_eval(default)
    note = ast.unparse(argument.annotation) if argument.annotation else Parameter.empty
    return Parameter(argument.arg, kind, default=value, annotation=note)


def library_parameters(row: Row, value: object) -> list[Parameter] | None:
    """CPython's parameters of the function of `row`, or `None` when it tells none."""
    if row.name in TYPESHED:
        return parameters(TYPESHED[row.name])[0]
    function = (
        value.__func__ if isinstance(value, (classmethod, staticmethod)) else value
    )
    if not callable(function):
        return None
    told: Callable[..., object] = function
    try:
        found = list(inspect.signature(told).parameters.values())
    except (TypeError, ValueError):
        return None
    return found[1:] if isinstance(value, (classmethod, types.ClassMethodDescriptorType)) else found


def is_other_default(own: Parameter, library: Parameter) -> bool:
    """Whether a row gives a parameter a default CPython does not."""
    # A class of the library is written by its name.
    default = getattr(library.default, "__name__", library.default)
    return own.default is not Parameter.empty and own.default != default


def compare(own: list[Parameter], library: list[Parameter]) -> list[str]:
    """What `own`, the parameters of a row, has that `library` has not."""
    problems = []
    packed = next(
        (item for item in library if item.kind is Parameter.VAR_POSITIONAL), None
    )
    positional = [item for item in library if item.kind in POSITIONAL]
    named = {
        item.name: item
        for item in library
        if item.kind is not Parameter.POSITIONAL_ONLY
    }
    place = 0
    for item in own:
        if item.kind is Parameter.VAR_POSITIONAL:
            if packed is None or packed.name != item.name:
                problems.append(f"`*{item.name}` is not in CPython's")
            place = len(positional)
        elif item.kind is Parameter.KEYWORD_ONLY:
            other = named.get(item.name)
            if other is None:
                problems.append(f"`{item.name}` is not a name of CPython's")
            elif is_other_default(item, other):
                problems.append(
                    f"`{item.name}` is {item.default!r} and not CPython's {other.default!r}"
                )
        elif place < len(positional):
            other = positional[place]
            place += 1
            if other.name != item.name:
                problems.append(
                    f"`{item.name}` stands where CPython has `{other.name}`"
                )
            elif (
                other.kind is Parameter.POSITIONAL_ONLY and item.kind is not other.kind
            ):
                problems.append(f"`{item.name}` has no name in CPython's")
            elif item.kind is Parameter.POSITIONAL_ONLY and item.kind is not other.kind:
                problems.append(f"`{item.name}` can be given by name in CPython's")
            elif is_other_default(item, other):
                problems.append(
                    f"`{item.name}` is {item.default!r} and not CPython's {other.default!r}"
                )
        elif packed is None or item.kind is not Parameter.POSITIONAL_ONLY:
            problems.append(f"`{item.name}` is one parameter more than CPython has")
    taken = {item.name for item in own}
    for other in positional[place:] if packed is None else []:
        if other.default is Parameter.empty and other.name not in taken:
            problems.append(f"CPython asks for `{other.name}`")
    for other in library:
        if (
            other.kind is Parameter.KEYWORD_ONLY
            and other.default is Parameter.empty
            and other.name not in taken
        ):
            problems.append(f"CPython asks for `{other.name}`")
    return problems


def is_answer(value: object, answer: str) -> bool:
    """Whether `value` has the type the annotation `answer` says."""
    if answer == "object" or value is None and "None" in answer.split(" | "):
        return True
    words = {word.split("[")[0] for word in answer.split(" | ")}
    # What `Path.parents` answers is a sequence of its own, read as a tuple is.
    is_sequence = "tuple" in words and isinstance(value, Sequence)
    # `os.environ` is a mapping of its own, read and written as a dictionary is.
    is_mapping = "dict" in words and isinstance(value, Mapping)
    return (
        is_sequence
        or is_mapping
        or any(kind.__name__ in words for kind in type(value).__mro__)
    )


def check_property(row: Row, holders: dict[str, object]) -> list[str]:
    """What is wrong with a row for an attribute."""
    owner, _, member = row.name.rpartition(".")
    if row.kind == "ClassAttribute":
        holders = {owner: denoted(owner)}
    taken, answer = parameters(row.signature)
    # An overload is for the receivers the annotation of `self` says.
    receiver = str(taken[0].annotation) if taken else ""
    if "[" in receiver:
        owner = f"{owner.rpartition('.')[0]}.{receiver}"
    holder = holders.get(owner, denoted(owner))
    if owner not in holders and not inspect.ismodule(holder):
        return [f"`{owner}` has no sample to read `{member}` of"]
    value = getattr(holder, member, MISSING)
    if value is MISSING or callable(value):
        return ["CPython has no such attribute"]
    spelled = ast.unparse(answer) if answer else ""
    return (
        []
        if is_answer(value, spelled)
        else [f"CPython's is a {type(value).__name__} and not `{spelled}`"]
    )


def check_row(row: Row, holders: dict[str, object]) -> list[str]:
    """What is wrong with `row`."""
    if row.kind in ("Property", "ClassAttribute"):
        return check_property(row, holders)
    owner, _, member = row.name.rpartition(".")
    value = next(
        (
            found
            for name in [owner, *row.aliases]
            if (found := denoted(f"{name}.{member}")) is not MISSING
        ),
        MISSING,
    )
    # Some wrappers delegate methods to a stream stored on the instance.
    if value is MISSING and owner in holders:
        bound = getattr(holders[owner], member, None)
        value = getattr(inspect.unwrap(bound), "__func__", MISSING)
    if value is MISSING:
        return ["CPython has no such function"]
    library = library_parameters(row, value)
    if library is None:
        return ["CPython tells no signature: give typeshed's in `TYPESHED`"]
    own = parameters(row.signature)[0]
    if row.kind == "ClassMethod":
        library = [item for item in library if item.name != "cls"]
        own = [item for item in own if item.name != "cls"]
    if library and own and own[0].name == "self":
        library, own = library[1:], own[1:]
    return compare(own, library)


def unmapped(rows: list[Row]) -> list[str]:
    """The parameters of CPython's that no row of a function takes."""
    lines = []
    for name in dict.fromkeys(row.name for row in rows if row.kind not in ("Property", "ClassAttribute")):
        overloads = [row for row in rows if row.name == name]
        library = library_parameters(overloads[0], denoted(name)) or []
        taken = {
            item.name for row in overloads for item in parameters(row.signature)[0]
        }
        left = [
            item.name
            for item in library
            if item.name not in taken | {"self", "cls", "args", "kwargs"}
        ]
        if left:
            lines.append(f"{name}: {', '.join(left)}")
    return lines


def main() -> int:
    """Check the rows of standard input."""
    # The operations the compiler writes itself are no names of CPython's.
    rows = [row for row in load_rows(sys.stdin.read()) if "__smelt_" not in row.name]
    if "--unmapped" in sys.argv[1:]:
        print("\n".join(unmapped(rows)))
        return 0
    holders = samples()
    problems = [
        f"{row.name}{row.signature}: {problem}"
        for row in rows
        for problem in check_row(row, holders)
    ]
    print("\n".join(problems) if problems else f"{len(rows)} rows are CPython's")
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main())
