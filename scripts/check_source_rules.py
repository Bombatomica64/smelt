#!/usr/bin/env python3
"""Check the source rules AGENTS.md used to state in prose.

Each rule here replaced a sentence an agent had to remember. A violation names
the root-cause fix, not just the line, so the fix is the default and no prose
rule is needed. Exits 1 and lists every violation.

Rules:
  corgi-inputs    a non-`.rs` file read with `include_str!`/`include_bytes!` is
                  declared in `corgi.toml` `[extra-inputs]`
  bare-erasure    a frontend names `Type::Unknown` only inside its erasure
                  helper, so every erasure carries a reason
  agent-docs      CLAUDE.md is the symlink to AGENTS.md, and every repository
                  path AGENTS.md names exists
  agent-budget    AGENTS.md stays under a byte budget, and no other instruction
                  file hides elsewhere in the tree
  doc-links       no tracked file points at a document that does not exist
  blocker-report  every tracked report in blocker-logs/ is listed in its README
  library-name    the compiler names a probed library only in the host-module
                  registry, so no rule fires for one library's spelling
  unreached-file  every `.rs` file of a crate is reached from one of its targets by a
                  `mod` line or a path, so none is silently left out of the build
  hand-clone      the emitter copies an operand only through
                  `RustExpr::cloned_value`, which knows when it is owned already
"""

import os
import pathlib
import posixpath
import re
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent

INCLUDE = re.compile(r'\binclude_(?:str|bytes)!\(\s*"([^"]+)"\s*\)')

# The one file per frontend that may turn a value into `Type::Unknown`: the
# erasure helper that records why. Everything else calls it.
ERASURE_HELPERS = {
    "crates/smelt-frontend-ts/src": "crates/smelt-frontend-ts/src/lowering/erasure.rs",
    "crates/smelt-frontend-py/src": "crates/smelt-frontend-py/src/lowering/type_helpers.rs",
}
BARE_UNKNOWN = re.compile(r"\bintern(?:_type)?\(\s*(?:smelt_hir::)?Type::Unknown\s*,?\s*\)")

# A repository path in backticks: a known top-level directory or file.
AGENT_DOC_PATH = re.compile(
    r"`((?:crates|docs|scripts|blocker-logs|skills|examples|\.github|specs)/[\w./*-]+"
    r"|[\w-]+\.(?:toml|md|json))`"
)

# AGENTS.md is loaded into every agent session, so every byte is paid on every
# task. A rule a check can enforce belongs in the check.
AGENTS_BUDGET_BYTES = 1700
INSTRUCTION_FILE = re.compile(r"(?:^|/)(?:AGENTS\.md|CLAUDE\.md|SKILL\.md|\.cursorrules|[^/]*\.mdc)\Z")
ALLOWED_INSTRUCTION_FILE = re.compile(r"(?:AGENTS\.md|CLAUDE\.md|skills/[\w-]+/SKILL\.md)\Z")

# A reference to a repository document, from code, CI or another document.
DOC_LINK = re.compile(
    r"(?<![\w./-])((?:docs|specs|blocker-logs|skills)/[\w./-]*?[\w-]\.md)(?![\w-])"
)
# How the repository cites a document that was deleted on purpose.
DELETED_DOC_NOTE = re.compile(r"\A`*\)?\s*\((?:in git history|never committed)\)")
DOC_LINK_SOURCES = (".rs", ".md", ".py", ".yml", ".yaml", ".toml", ".sh", ".ts", ".mjs")
# Test fixtures spell paths that are meant not to exist; vendored trees are not ours.
DOC_LINK_SKIP = (
    "scripts/test_source_rules.py",
    "third_party/",
    "crates/smelt-ts-types/vendor/",
    "devlog/posts/",  # dated drafts: a record of what was said, not a pointer to follow
)

# The libraries CI probes are the directories of .github/compat. `result` and
# `returns` are left out: as literals they are ordinary English words.
AMBIGUOUS_LIBRARY_NAMES = {"result", "returns"}
EXTRA_LIBRARY_NAMES = {"lodash", "lodash-es"}
# The one place a package spelling belongs: the table of modeled host modules.
HOST_MODULE_REGISTRY = "crates/smelt-stdlib/src/host_modules.rs"

# Rust templates of the emitter that append `.clone()` to a spliced operand: a
# positional `{}` or a `{.._text}`, bare or in its own parentheses. A field, a
# call on the operand and a named binding (`{name}`) are not the operand.
EMITTER = "crates/smelt-codegen-rust/src/"
CLONE_CALL = "crates/smelt-codegen-rust/src/rust.rs"  # `cloned_value` lives here
HAND_CLONE = re.compile(
    r"(?<![.&\w}])\{(?:\w*_text)?\}\.clone\(\)"
    r"|(?<!\w)\((?:\{(?:\w*_text)?\})\)\.clone\(\)"
    r'|"\.clone\(\)'
)


# How one source file names another: `mod name;`, and a path in `#[path]`, `include!`
# or `include_str!`.
MODULE_LINE = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(?:r#)?(\w+)\s*;", re.MULTILINE)
INLINE_MODULE = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*\{", re.MULTILINE)
RUST_PATH = re.compile(r'"([^"\n]+\.rs)"')

# The folders cargo finds targets in, by the manifest key that turns each off.
TARGET_FOLDERS = {
    "autobins": "src/bin",
    "autotests": "tests",
    "autobenches": "benches",
    "autoexamples": "examples",
}


def is_test_source(path):
    """A source file the test builds read, which corgi never compiles."""
    parts = path.split("/")
    name = parts[-1]
    return "tests" in parts[:-1] or name == "tests.rs" or name.endswith("_tests.rs")


def glob_regex(pattern):
    """The regex for a corgi glob: `**` crosses directories, `*` does not."""
    out = []
    index = 0
    while index < len(pattern):
        if pattern.startswith("**", index):
            out.append(".*")
            index += 2
        elif pattern[index] == "*":
            out.append("[^/]*")
            index += 1
        else:
            out.append(re.escape(pattern[index]))
            index += 1
    return re.compile("".join(out) + r"\Z")


def corgi_input_violations(sources, crate_roots, extra_inputs):
    """Undeclared compile-time reads of non-`.rs` files.

    `sources` maps a repo-relative `.rs` path to its text; `crate_roots` maps a
    package name to its repo-relative directory; `extra_inputs` is corgi.toml's
    `[extra-inputs]` table (package -> globs relative to the package).
    """
    found = []
    for path, text in sorted(sources.items()):
        if is_test_source(path):
            continue
        owner = next(
            ((name, root) for name, root in crate_roots.items() if path.startswith(root + "/")),
            None,
        )
        if owner is None:
            continue
        name, root = owner
        declared = [glob_regex(glob) for glob in extra_inputs.get(name, [])]
        for match in INCLUDE.finditer(text):
            target = posixpath.normpath(posixpath.join(posixpath.dirname(path), match.group(1)))
            if target.endswith(".rs"):
                continue
            relative = posixpath.relpath(target, root)
            if not any(pattern.match(relative) for pattern in declared):
                line = text.count("\n", 0, match.start()) + 1
                found.append(
                    f"{path}:{line}: reads `{relative}` at compile time but corgi.toml "
                    f"[extra-inputs] has no glob for it in `{name}`. corgi sandboxes rustc to "
                    f"the declared inputs, so the build fails under corgi: add "
                    f'`{name} = ["{posixpath.dirname(relative) or "."}/**"]` to corgi.toml.'
                )
    return found


def bare_erasure_violations(sources):
    """A frontend naming `Type::Unknown` outside its erasure helper."""
    found = []
    for path, text in sorted(sources.items()):
        if is_test_source(path):
            continue
        for frontend, helper in ERASURE_HELPERS.items():
            if not path.startswith(frontend + "/") or path == helper:
                continue
            for match in BARE_UNKNOWN.finditer(text):
                line = text.count("\n", 0, match.start()) + 1
                found.append(
                    f"{path}:{line}: `{match.group(0)}` erases a type without saying why. "
                    f"Fix the cause: carry the real type to this site; if the value really is "
                    f"dynamic, call `erase(ErasureReason::..)` (reasons: docs/erasure-reasons.md); "
                    f"if it is only compared or already erased upstream, call "
                    f"`unknown_type(NotNewErasure::..)`."
                )
    return found


def agent_doc_violations(agents_text, symlink_target, exists):
    """CLAUDE.md must be AGENTS.md; AGENTS.md must name only paths that exist."""
    found = []
    if symlink_target != "AGENTS.md" and symlink_target != "./AGENTS.md":
        found.append(
            "CLAUDE.md is not a symlink to AGENTS.md: two copies drift, and the agent that "
            "reads the stale one follows rules the other deleted. "
            "Run `ln -sf AGENTS.md CLAUDE.md`."
        )
    for match in AGENT_DOC_PATH.finditer(agents_text):
        path = match.group(1)
        if "*" in path or "<" in path:
            continue
        if not exists(path):
            line = agents_text.count("\n", 0, match.start()) + 1
            found.append(
                f"AGENTS.md:{line}: names `{path}`, which does not exist. A rule pointing at a "
                f"missing file sends the agent hunting; update the path or delete the rule."
            )
    return found

def agent_budget_violations(agents_bytes, tracked):
    """AGENTS.md over budget, or an instruction file outside its places."""
    found = []
    if agents_bytes > AGENTS_BUDGET_BYTES:
        found.append(
            f"AGENTS.md is {agents_bytes} bytes; the budget is {AGENTS_BUDGET_BYTES}. Every "
            f"session pays for it. Turn the new rule into a check whose error names the fix "
            f"(this script, a lint in Cargo.toml, a test), or cut something that earns less."
        )
    for path in sorted(tracked):
        if INSTRUCTION_FILE.search(path) and not ALLOWED_INSTRUCTION_FILE.match(path):
            found.append(
                f"{path}: an instruction file outside the root and skills/. Agents load it when "
                f"they read files beside it, and nobody maintains it: delete it, or merge what "
                f"is still true into AGENTS.md."
            )
    return found


def doc_link_violations(texts, exists):
    """References to repository documents that are not there."""
    found = []
    for path, text in sorted(texts.items()):
        if path.startswith(DOC_LINK_SKIP):
            continue
        for match in DOC_LINK.finditer(text):
            target = match.group(1)
            sibling = posixpath.normpath(posixpath.join(posixpath.dirname(path), target))
            if exists(target) or exists(sibling):
                continue
            if DELETED_DOC_NOTE.match(text[match.end() : match.end() + 40]):
                continue
            line = text.count("\n", 0, match.start()) + 1
            found.append(
                f"{path}:{line}: points at `{target}`, which does not exist. State the reason "
                f"where it is needed, point at the document that replaced it, or write "
                f"`{target}` (in git history)."
            )
    return found


def blocker_report_violations(tracked, readme):
    """A committed report that the directory's index does not account for."""
    found = []
    for path in sorted(tracked):
        directory, name = posixpath.split(path)
        if directory != "blocker-logs" or not name.endswith(".md") or name == "README.md":
            continue
        if f"`{name}`" not in readme:
            found.append(
                f"{path}: committed but not listed in blocker-logs/README.md. Investigation "
                f"reports are temporary: delete it and move what lasts to docs/ or a doc "
                f"comment, or, if CI or README.md reads it, add its row to the README tables."
            )
    return found


def library_name_violations(sources, libraries: set[str]):
    """A probed library's package name in compiler code outside the registry."""
    alternatives = "|".join(re.escape(name) for name in sorted(libraries, key=len, reverse=True))
    literal = re.compile(r'"(?:@types/)?@?(?:' + alternatives + r')(?:/[^"\n]*)?"')
    found = []
    for path, text in sorted(sources.items()):
        if is_test_source(path) or path == HOST_MODULE_REGISTRY:
            continue
        production = text.split("#[cfg(test)]\nmod tests {")[0]
        for number, line in enumerate(production.split("\n"), start=1):
            if line.lstrip().startswith("//"):
                continue
            for match in literal.finditer(line):
                found.append(
                    f"{path}:{number}: {match.group(0)} names one library. A rule that fires "
                    f"for one library's spelling does not help the next program: lower the "
                    f"language feature it uses. A host module that really is modeled goes in "
                    f"{HOST_MODULE_REGISTRY}."
                )
    return found


def hand_clone_violations(sources):
    """An emitter template that spells the copy of an operand itself."""
    found = []
    for path, text in sorted(sources.items()):
        if not path.startswith(EMITTER) or path == CLONE_CALL or is_test_source(path):
            continue
        for number, line in enumerate(text.splitlines(), 1):
            if not line.lstrip().startswith("//") and HAND_CLONE.search(line):
                found.append(
                    f"{path}:{number}: appends `.clone()` to an operand's text, which copies a "
                    f"value MIR gives up here. Splice `operand.cloned_value()`: it answers the "
                    f"owned text, with a copy only when one is needed."
                )
    return found


def target_roots(root, manifest, sources):
    """The files cargo starts a target of the crate in `root` from."""
    package = manifest.get("package", {})
    kinds = ("bin", "test", "bench", "example")
    named = [entry for kind in kinds for entry in manifest.get(kind, [])]
    paths = [entry.get("path") for entry in [*named, manifest.get("lib", {})]]
    given = [path for path in [*paths, package.get("build")] if isinstance(path, str)]
    roots = {posixpath.normpath(posixpath.join(root, path)) for path in given}
    found = [r"src/(lib|main)\.rs", r"build\.rs"]
    for flag, folder in TARGET_FOLDERS.items():
        if package.get(flag, True):
            found.append(folder + r"/([^/]+|[^/]+/main)\.rs")
    automatic = re.compile(re.escape(root) + "/(" + "|".join(found) + r")\Z")
    return roots | {path for path in sources if automatic.match(path)}


def unreached_file_violations(sources, manifests):
    """A source file that no target of any crate reaches.

    `manifests` maps a crate's repo-relative directory to its parsed Cargo.toml. A `mod`
    line is looked up beside the file, in the folder of its name, and below the inline
    modules around it, so a name found in the wrong one of these is let through.
    """
    pending = [
        path
        for root, manifest in manifests.items()
        for path in target_roots(root, manifest, sources)
    ]
    reached = set()
    while pending:
        path = pending.pop()
        if path in reached or path not in sources:
            continue
        reached.add(path)
        text = sources[path]
        folder, own = posixpath.dirname(path), posixpath.splitext(path)[0]
        inline = INLINE_MODULE.findall(text)
        folders = [folder, own, *(f"{base}/{name}" for base in (folder, own) for name in inline)]
        for name in MODULE_LINE.findall(text):
            pending += [f"{base}/{name}{end}" for base in folders for end in (".rs", "/mod.rs")]
        pending += [
            posixpath.normpath(posixpath.join(folder, target)) for target in RUST_PATH.findall(text)
        ]
    return [
        f"{path}: no target reaches this file, so nothing compiles it and no test in it runs. "
        f"Add `mod {posixpath.basename(posixpath.splitext(path)[0])};` to its parent module, "
        f"or delete the file."
        for path in sorted(sources)
        if path not in reached and "/fixtures/" not in path
    ]


def tracked_files():
    """Every file git tracks, by repo-relative path."""
    listing = subprocess.run(
        ["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout
    return [path for path in listing.split("\0") if path]


def load_documented_texts(tracked):
    """The text of every tracked file that may cite a document."""
    texts = {}
    for path in tracked:
        full = ROOT / path
        if path.endswith(DOC_LINK_SOURCES) and full.is_file() and not full.is_symlink():
            texts[path] = full.read_text(encoding="utf-8", errors="replace")
    return texts


def probed_libraries():
    """The package names of the libraries CI probes."""
    probes = {path.name for path in (ROOT / ".github/compat").iterdir() if path.is_dir()}
    return (probes - AMBIGUOUS_LIBRARY_NAMES) | EXTRA_LIBRARY_NAMES


def load_sources():
    """Every tracked `.rs` file under crates/, by repo-relative path."""
    sources = {}
    for path in sorted((ROOT / "crates").rglob("*.rs")):
        relative = path.relative_to(ROOT).as_posix()
        if "/target/" in relative or "node_modules" in relative:
            continue
        sources[relative] = path.read_text(encoding="utf-8", errors="replace")
    return sources


def load_crate_roots():
    """Package name -> directory, for every crate with a Cargo.toml."""
    roots = {}
    for manifest in sorted((ROOT / "crates").glob("*/Cargo.toml")):
        package = tomllib.loads(manifest.read_text(encoding="utf-8")).get("package", {})
        if "name" in package:
            roots[package["name"]] = manifest.parent.relative_to(ROOT).as_posix()
    return roots


def load_manifests():
    """Each crate's directory with its parsed Cargo.toml."""
    return {
        path.parent.relative_to(ROOT).as_posix(): tomllib.loads(path.read_text(encoding="utf-8"))
        for path in sorted((ROOT / "crates").glob("*/Cargo.toml"))
    }


def main():
    """Run every rule over the repository."""
    sources = load_sources()
    corgi = tomllib.loads((ROOT / "corgi.toml").read_text(encoding="utf-8"))
    claude = ROOT / "CLAUDE.md"
    symlink_target = os.readlink(claude) if claude.is_symlink() else None
    # A file deleted but not yet staged is gone as far as these rules care.
    tracked = [path for path in tracked_files() if os.path.lexists(ROOT / path)]
    violations = (
        corgi_input_violations(sources, load_crate_roots(), corgi.get("extra-inputs", {}))
        + bare_erasure_violations(sources)
        + agent_doc_violations(
            (ROOT / "AGENTS.md").read_text(encoding="utf-8"),
            symlink_target,
            lambda path: (ROOT / path).exists(),
        )
        + agent_budget_violations((ROOT / "AGENTS.md").stat().st_size, tracked)
        + doc_link_violations(load_documented_texts(tracked), lambda path: (ROOT / path).exists())
        + blocker_report_violations(
            tracked, (ROOT / "blocker-logs/README.md").read_text(encoding="utf-8")
        )
        + library_name_violations(sources, probed_libraries())
        + hand_clone_violations(sources)
        + unreached_file_violations(sources, load_manifests())
    )
    for violation in violations:
        print(violation)
    return 1 if violations else 0


if __name__ == "__main__":
    sys.exit(main())
