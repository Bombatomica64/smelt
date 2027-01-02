#!/usr/bin/env python3
"""Keep the executables of generated programs, so CI compiles a program once.

Four fifths of a test shard's CPU time is rustc on generated programs, and most
commits change few of them. sccache keeps what the dependencies compile to, but
never an executable. This does, under everything rustc and the linker read.

Cargo still builds and every program still runs and is compared: only the one
call of rustc that makes the executable is answered from the store.

    kept_programs.py rustc RUSTC ARGS...   that call (.github/actions/sccache)
    kept_programs.py fetch NAME            fill the store from main's last run
    kept_programs.py pack FILE             what this run used, for the next one
    kept_programs.py report                how many programs were reused

`SMELT_KEPT_PROGRAMS` names the store: `<key>/` holds the executable, rustc's
messages, its list of read files, and a seal over the three and the key.

What is in the key: the arguments, every source file, every library given to
rustc or searched for natively, the variables rustc reads, the compiler, the
linker and the runner image. Where something else may be read, the program is
compiled and not kept (`Unkeyed`). What is NOT: a procedural macro that reads a
file without telling rustc. The nightly run compiles everything.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from collections import Counter
from collections.abc import Iterator, Mapping
from pathlib import Path

STORE_VAR = "SMELT_KEPT_PROGRAMS"
#: Change it when the key or an entry means something else.
SCHEMA = b"smelt-kept-program-1"
#: The files of an entry, in the order the seal covers them.
PARTS = ("program", "messages", "reads")
#: Stands for the output folder in `messages` and `reads`.
OUT_DIR = "<out-dir>"
#: Variables that reach the executable: through `env!`, rustc or the linker.
READ_VARS = re.compile(
    r"CARGO_(PKG_\w+|CRATE_NAME|BIN_NAME|PRIMARY_PACKAGE)|RUST(C_|DOC|FLAGS|_MIN_STACK)\w*|LD_\w+"
    r"|LIBRARY_PATH|COMPILER_PATH|GCC_EXEC_PREFIX|SOURCE_DATE_EPOCH|MACOSX_DEPLOYMENT_TARGET"
)
#: The runner image, which brings the C toolchain and the system's libraries.
IMAGE_VARS = ("ImageOS", "ImageVersion")
#: A file the linker may take from a folder it searches.
NATIVE_LIBRARY = re.compile(r".*\.(a|o|rlib|so(\.\d+)*|lds?)")
ARTIFACT = "kept-programs"


class Unkeyed(Exception):
    """Something rustc reads cannot be told, so the program is compiled."""


class Key:
    """A digest of parts that cannot run into each other."""

    def __init__(self) -> None:
        self.digest = hashlib.sha256()

    def add(self, *parts: bytes | str) -> None:
        for part in parts:
            data = part.encode() if isinstance(part, str) else part
            self.digest.update(len(data).to_bytes(8, "little"))
            self.digest.update(data)

    def add_file(self, path: Path, name: str) -> None:
        self.add("file", name, path.read_bytes())


def output(*command: str) -> bytes:
    """What `command` prints; it must succeed."""
    done = subprocess.run(command, capture_output=True, check=False)
    if done.returncode:
        raise Unkeyed(f"`{' '.join(command)}` failed")
    return done.stdout


def sources(root: Path) -> Iterator[Path]:
    """The files under `root/src`, in one order."""
    for path in sorted((root / "src").rglob("*")):
        if path.is_symlink():
            raise Unkeyed("a source is a symbolic link")
        if path.is_file():
            yield path


def value(args: list[str], name: str) -> str:
    """The one value of the argument `name`."""
    if args.count(name) != 1:
        raise Unkeyed(f"not one {name}")
    return args[args.index(name) + 1]


def add_arguments(key: Key, args: list[str], root: Path) -> None:
    """Add rustc's arguments: a path by what is there, all else as written."""
    linker = "cc"
    rest = iter(args)
    for arg in rest:
        if arg == "--out-dir":
            next(rest)
        elif arg == "--extern":
            name, _, library = next(rest).partition("=")
            key.add(arg, name)
            if library:
                key.add_file(Path(library), Path(library).name)
        elif arg == "-L":
            kind, _, folder = next(rest).rpartition("=")
            key.add(arg, kind)
            for path in sorted(Path(folder).iterdir()) if Path(folder).is_dir() else ():
                wanted = path.suffix in (".rlib", ".so") if kind == "dependency" \
                    else NATIVE_LIBRARY.fullmatch(path.name)
                if wanted:
                    key.add_file(path, path.name)
        else:
            names_a_path = re.search(r"(^|=)/", arg) and not arg.startswith("linker=")
            if names_a_path or str(root) in arg or arg.startswith(("@", "-L", "--sysroot")):
                raise Unkeyed(f"the argument {arg.split('=')[0]}")
            if re.search(r"(target|tune)-cpu=native", arg):
                key.add(*re.findall(rb"(?m)^(?:model name|flags|Features)\s*:.*$",
                                    Path("/proc/cpuinfo").read_bytes())[:2])
            if arg.startswith("linker="):
                linker = arg.removeprefix("linker=")
            key.add(arg)
    found = shutil.which(linker)
    if not found:
        raise Unkeyed(f"no linker {linker}")
    key.add_file(Path(found).resolve(), linker)


def key_of(command: list[str], root: Path, env: Mapping[str, str]) -> str:
    """The key of the executable that `command` makes in the crate at `root`."""
    rustc, *args = command
    if "OUT_DIR" in env:
        raise Unkeyed("a build script of its own")
    if not all(env.get(name) for name in IMAGE_VARS):
        raise Unkeyed("no runner image version")
    if "--emit=dep-info,link" not in args:
        raise Unkeyed("other outputs than the executable")
    version = output(rustc, "-vV")
    if b"commit-hash: unknown" in version:
        raise Unkeyed("a compiler without a commit")
    key = Key()
    key.add(SCHEMA, version, *(env[name] for name in IMAGE_VARS))
    add_arguments(key, args, root)
    for name in sorted(filter(READ_VARS.fullmatch, env)):
        key.add("variable", name, env[name])
    for path in sources(root):
        key.add_file(path, str(path.relative_to(root)))
    return key.digest.hexdigest()


def check_reads(reads: str, root: Path) -> None:
    """Refuse a program that read what the key does not hold.

    `reads` is rustc's dep-info: `output: file file`, then a comment for each
    variable `env!` asked for.
    """
    for line in reads.splitlines():
        if line.startswith("# env-dep:"):
            name = line.removeprefix("# env-dep:").partition("=")[0]
            if not READ_VARS.fullmatch(name):
                raise Unkeyed(f"it reads the variable {name}")
        elif line and not line.startswith("#"):
            files = re.split(r"(?<!\\) ", line.partition(": ")[2])
            for file in filter(None, files):
                path = (root / file.replace("\\ ", " ")).resolve()
                if (root / "src").resolve() not in path.parents:
                    raise Unkeyed(f"it reads {path.name}, which is no source")


def seal(key: str, parts: Mapping[str, bytes]) -> str:
    """Binds an entry's files to each other and to its key."""
    sealed = Key()
    sealed.add(SCHEMA, key, *(parts[name] for name in PARTS))
    return sealed.digest.hexdigest()


def load(store: Path, key: str) -> dict[str, bytes] | None:
    """The entry of `key`; `None` when there is none or it is damaged."""
    try:
        parts = {name: (store / key / name).read_bytes() for name in PARTS}
        if (store / key / "seal").read_text() == seal(key, parts):
            return parts
        note(store, "damaged")
    except FileNotFoundError:
        pass
    except (OSError, UnicodeDecodeError):
        note(store, "damaged")
    return None


def save(store: Path, key: str, parts: Mapping[str, bytes]) -> None:
    """Put an entry in place whole."""
    written = Path(tempfile.mkdtemp(dir=store, prefix="partial-"))
    for name in PARTS:
        (written / name).write_bytes(parts[name])
    (written / "seal").write_text(seal(key, parts))
    shutil.rmtree(store / key, ignore_errors=True)
    try:
        written.rename(store / key)
    except OSError:  # Another test kept the same program meanwhile.
        shutil.rmtree(written)


def note(store: Path, what: str) -> None:
    """One line for `report` and, with a key, for `pack`."""
    with open(store / "log", "a", encoding="utf-8") as log:
        log.write(what.replace("\n", " ") + "\n")


def rustc(command: list[str]) -> int:
    """Answer one call of rustc from the store, or compile and keep."""
    store, root = Path(os.environ[STORE_VAR]), Path.cwd()
    args = command[1:]
    store.mkdir(parents=True, exist_ok=True)
    try:
        key = key_of(command, root, os.environ)
        out = Path(value(args, "--out-dir"))
        extra = [arg for arg in args if arg.startswith("extra-filename=")]
        stem = value(args, "--crate-name") + "".join(extra).removeprefix("extra-filename=")
    except (Unkeyed, OSError) as error:
        note(store, f"compiled: {error}")
        return subprocess.run(command, close_fds=False, check=False).returncode
    program, reads = out / stem, out / f"{stem}.d"
    if parts := load(store, key):
        # Written anew: Cargo sees a program just built, as it is.
        program.unlink(missing_ok=True)
        program.write_bytes(parts["program"])
        program.chmod(0o755)
        reads.write_bytes(parts["reads"].replace(OUT_DIR.encode(), os.fsencode(out)))
        sys.stderr.buffer.write(parts["messages"].replace(OUT_DIR.encode(), os.fsencode(out)))
        note(store, f"reused {key}")
        return 0
    # Inherits the descriptors, among them Cargo's jobserver.
    done = subprocess.run(command, stderr=subprocess.PIPE, close_fds=False, check=False)
    sys.stderr.buffer.write(done.stderr)
    if done.returncode:
        return done.returncode
    try:
        check_reads(reads.read_text(), root)
        parts = {
            "program": program.read_bytes(),
            "messages": done.stderr.replace(os.fsencode(out), OUT_DIR.encode()),
            "reads": reads.read_bytes().replace(os.fsencode(out), OUT_DIR.encode()),
        }
        if any(os.fsencode(root) in part for part in parts.values()):
            raise Unkeyed("the program holds its folder's name")
        save(store, key, parts)
        note(store, f"kept {key}")
    except (Unkeyed, OSError, UnicodeDecodeError) as error:
        note(store, f"compiled: {error}")
    return 0


def gh(*args: str) -> bytes:
    """What GitHub's command line answers; raises when it fails."""
    return subprocess.run(["gh", *args], capture_output=True, check=True, timeout=180).stdout


def main_runs(repository: str) -> Iterator[int]:
    """The ids of the last runs that a push to main started, newest first."""
    answer = json.loads(gh("api", f"repos/{repository}/actions/workflows/ci.yml/runs"
                                  "?branch=main&event=push&per_page=20"))
    for run in answer["workflow_runs"]:
        if run["event"] == "push" and run["head_branch"] == "main" \
                and run["head_repository"]["full_name"] == repository:
            yield run["id"]


def fetch(store: Path, name: str, repository: str) -> str:
    """Fill the empty `store` from the newest run of main that kept programs."""
    for run in main_runs(repository):
        listed = json.loads(gh("api", f"repos/{repository}/actions/runs/{run}/artifacts?name={name}"))
        if not any(not one["expired"] for one in listed["artifacts"]):
            continue
        with tempfile.TemporaryDirectory(dir=store.parent) as folder:
            gh("run", "download", str(run), "--repo", repository, "--name", name, "--dir", folder)
            unpack(store, Path(folder) / "programs.tar.zst")
        return f"{len(entries(store))} programs of run {run}"
    return "no run of main has kept programs"


def unpack(store: Path, packed: Path) -> None:
    """Unpack into `store`; what a broken file leaves is removed."""
    try:
        subprocess.run(["tar", "-C", store, "-I", "zstd -d --long=31", "-xf", packed],
                       check=True, capture_output=True, timeout=180)
    except (subprocess.SubprocessError, OSError):
        for entry in store.iterdir():
            shutil.rmtree(entry)
        raise


def entries(store: Path) -> list[str]:
    """The keys in `store`."""
    return sorted(path.name for path in store.iterdir() if re.fullmatch("[0-9a-f]{64}", path.name))


def used(store: Path) -> list[str]:
    """The keys this run reused or kept."""
    lines = (store / "log").read_text(encoding="utf-8").splitlines()
    keys = {line.split()[1] for line in lines if line.startswith(("reused ", "kept "))}
    return sorted(keys.intersection(entries(store)))


def report(store: Path) -> str:
    """How many programs were reused, kept and compiled."""
    log = store / "log"
    lines = log.read_text(encoding="utf-8").splitlines() if log.exists() else []
    counts = Counter(re.sub(r" [0-9a-f]{64}$", "", line) for line in lines)
    return "\n".join(f"{count:6} {what}" for what, count in counts.most_common()) or "no program was built"


def main() -> int:
    if sys.argv[1:2] == ["rustc"]:
        return rustc(sys.argv[2:])
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("fetch").add_argument("name")
    commands.add_parser("pack").add_argument("file", type=Path)
    commands.add_parser("report")
    options = parser.parse_args()
    store = Path(os.environ[STORE_VAR])
    store.mkdir(parents=True, exist_ok=True)
    if options.command == "report":
        print(report(store))
    elif options.command == "pack":
        listed = "\n".join(used(store))
        subprocess.run(["tar", "-C", store, "-I", "zstd -T0 -3 --long=31", "-cf", options.file.resolve(),
                        "--files-from=-"], input=listed.encode(), check=True)
    else:
        # Without the store every program is compiled: slower, never wrong.
        try:
            print(fetch(store, options.name, os.environ["GITHUB_REPOSITORY"]))
        except (subprocess.SubprocessError, OSError, ValueError, KeyError) as error:
            print(f"::warning::no kept programs, all are compiled: {error}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
