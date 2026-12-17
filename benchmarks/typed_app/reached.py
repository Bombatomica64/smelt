"""List the avoidable erasure on the app's call paths, from the crates `compare.py --build` generates.

A function is reached when the generated Rust of `run_stage` mentions it, directly or through
other reached functions, as a call or through the generated value of a function (`__smelt_fn_*`).
The walk is static, so it can include a branch no input takes. Library files outside it are the
rest of the package, which the crate also holds.

Each erasure record belongs to the top-level declaration its line falls in. A record counts when
that function is reached, or when it sits in a type or constant of a file with a reached function.
`explicit-any` is left out. Typed and erased value counts are per file (`smelt-typedness.json`).
"""

import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORK = ROOT / "target/bench-typed-app"

DEFINITION = re.compile(r"^(?:pub\(crate\) )?fn (\w+)", re.M)
MENTION = re.compile(r"(?<![.\w])(\w+)(?=\(|::<|\b)")
DECLARATION = re.compile(
    r"^(?:export )?(?:default )?(?:declare )?(?:async )?(function|const|type|interface|class)\*? (\w+)"
)


def short(path):
    """A source path relative to its library's `src`, or to the repository."""
    path = re.sub(r"^.*/compat-repos/(remeda/packages/)?", "", path)
    return re.sub(r"^.*benchmarks/typed_app/(smelt/\.\./)?|^(\.\./)+", "", path)


def snake(name):
    return re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()


def generated_functions(src):
    """Generated name -> (source path or None, body) for the functions of one crate."""
    functions = {}
    for path in src.glob("*.rs"):
        if path.name in ("driver.rs", "harness.rs"):
            continue
        text = path.read_text()
        source = re.search(r"^// source: (.*)$", text, re.M) if path.name != "main.rs" else None
        starts = list(DEFINITION.finditer(text))
        for match, following in zip(starts, [*starts[1:], None]):
            name = match[1]
            # The runtime's own helpers have no source and lead nowhere.
            if source or name.startswith(("__smelt_fn_", "smelt_global_")):
                body = text[match.end() : following.start() if following else len(text)]
                functions[name] = (source and source[1], body)
    return functions


def reach(functions, root):
    seen, queue = {root}, [root]
    while queue:
        for name in MENTION.findall(functions[queue.pop()][1]):
            if name in functions and name not in seen:
                seen.add(name)
                queue.append(name)
    return seen


def declarations(path):
    """(line, kind, name) of each top-level declaration."""
    return [
        (number, *match.groups())
        for number, line in enumerate(Path(path).read_text().splitlines(), 1)
        if (match := DECLARATION.match(line))
    ]


def main():
    for half in sys.argv[1:] or ("remeda", "es-toolkit"):
        crate = WORK / half
        functions = generated_functions(crate / "src")
        reached = defaultdict(set)
        for name in reach(functions, "run_stage"):
            source, body = functions[name]
            if source and not body.startswith("() -> ()"):
                base = re.sub(r"(_overload_\d+|__module_\w+)$", "", name)
                reached[short(source)].add(re.sub(r"_\d+$", "", base))
        records = [
            record
            for record in json.loads((crate / "smelt-erasure.json").read_text())["records"]
            if record["class"] == "avoidable" and record["reason"] != "explicit-any"
        ]
        kept = []
        tables = {}
        for record in records:
            path = short(record["file"])
            if path not in reached:
                continue
            table = tables.setdefault(path, declarations(source_path(record["file"])))
            owner = next((d for d in reversed(table) if d[0] <= record["line"]), None)
            if owner and owner[1] in ("function", "const"):
                named = snake(owner[2])
                defined = {re.sub(r"_\d+$", "", n) for n, (s, b) in functions.items()
                           if s and short(s) == path and not b.startswith("() -> ()")}
                if named not in reached[path] and any(
                    re.sub(r"__module_\w+$", "", n) == named for n in defined
                ):
                    continue
            kept.append((path, owner[2] if owner else "", record))
        print(f"\n## {half}: {sum(map(len, reached.values()))} reached functions in {len(reached)} files")
        print(f"{len(kept)} avoidable records on the call paths, of {len(records)} in the crate")
        print(dict(Counter(record["reason"] for _, _, record in kept).most_common()))
        typed = {
            short(path): counts
            for path, counts in json.loads((crate / "smelt-typedness.json").read_text())["programs"].items()
        }
        for path in sorted(reached):
            counts = typed[path]
            print(
                f"\n{path}: {', '.join(sorted(reached[path]))}; erased "
                + ", ".join(f"{kind} {c['erased']} of {sum(c.values())}" for kind, c in counts.items())
            )
            for where, owner, record in kept:
                if where == path:
                    print(f"  {record['line']}:{record['column']} {owner} {record['reason']}: {record.get('detail', '')}")


def source_path(file):
    """A record's file, which is manifest-relative or absolute behind one extra slash."""
    return file[1:] if file.startswith("//") else Path(__file__).parent / "smelt" / file


if __name__ == "__main__":
    main()
