#!/usr/bin/env python3
"""Rank what the avoidable erasure of the corpus libraries comes from.

    erasure_ranking.py --out DIR                  trace the six libraries and rank
    erasure_ranking.py --out DIR --against OLD    also say what changed since OLD
    erasure_ranking.py --out DIR --no-trace       rank the traces DIR already has
    erasure_ranking.py --out DIR remeda hono      only these libraries

Every library is traced with `smelt typedness-report --erasure-origins`
(docs/erasure-origins.md) into DIR/<library>.json, and the ranking is written
to DIR/ranking.md. OLD is the DIR of an earlier run, so running this after each
merged change with a new DIR, and the previous one as OLD, gives the history.

The clones are those of the corpus jobs (`scripts/ci_corpus.py prepare`), under
--repos. A trace only reads them: the library's manifest of this checkout
(`.github/compat`) is written into the clone for the time it takes.

What the tool records is a stage, a reason and a rule. CAUSES maps those to a
cause a sub-issue of #702 can remove; that mapping is a reading of the issues,
kept here in one place, and a rule without an entry is shown under its own name.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections import Counter, defaultdict
from collections.abc import Callable, Iterable
from pathlib import Path
from typing import Any

from corpus_config import LIBRARIES, REPOS, SMELT

#: Where the manifest of each library is kept.
MANIFESTS = Path(__file__).resolve().parent.parent / ".github" / "compat"

#: The uses the typedness metric counts.
COUNTED = ("value", "read", "call")

#: The section of a trace that is a library's own code.
LIBRARY_SECTION = "library"

#: Causes and places listed in detail.
DETAILED = 10

#: Places listed per cause.
PLACES = 3


def starts(*prefixes: str) -> Callable[[dict[str, Any]], bool]:
    """An origin whose rule starts with one of `prefixes`."""
    return lambda origin: origin["rule"].startswith(prefixes)


def holds(*parts: str) -> Callable[[dict[str, Any]], bool]:
    """An origin whose rule contains one of `parts`."""
    return lambda origin: any(part in origin["rule"] for part in parts)


def reason(*names: str) -> Callable[[dict[str, Any]], bool]:
    """An origin of one of the reasons `names`."""
    return lambda origin: origin["reason"] in names


def both(*tests: Callable[[dict[str, Any]], bool]) -> Callable[[dict[str, Any]], bool]:
    """An origin every one of `tests` holds for."""
    return lambda origin: all(test(origin) for test in tests)


HOST = "Host and standard-library classes and calls"
TYPE_LEVEL = "Type-level results not computed (conditional, mapped, indexed, utility types)"
OVERLOADED = "Overloaded members and callable objects read at one erased signature"

#: (test, cause, owner); the first that holds names the cause.
CAUSES: list[tuple[Callable[[dict[str, Any]], bool], str, str]] = [
    (both(reason("unresolved-class"), lambda o: o["subject"].split("<")[0] == "Function"),
     "The `Function` type", "#712"),
    (both(reason("unresolved-class"), starts("a type a source declares")),
     "Declarations named but not resolved", "#708"),
    (both(reason("unresolved-class"), starts("a type imported from a package")),
     "Types of a package that are not evaluated", "#717"),
    (both(reason("type-level"), starts("an overloaded or callable", "ambiguous interface")),
     OVERLOADED, "#719, #712"),
    (both(reason("type-level"), holds("rest parameter", "variadic")),
     "Rest parameters typed by a type parameter (`...args: Args`)", "#711"),
    (both(reason("type-level"), starts("an intersection")), "Intersection types", "#715"),
    (both(reason("type-level", "dynamic-operator"), starts("a typed value is kept", "the result of a typed callable")),
     "A typed value kept in an erased temporary", "#706"),
    (reason("type-level"), TYPE_LEVEL, "#717"),
    (reason("erased-union"), "Unions without an enum of their own", "#709"),
    (both(reason("erased-generic"), starts("a callback position")),
     "A type parameter in a callback position the renderer cannot express", "#709"),
    (both(reason("erased-generic"), holds("no inference source", "return-only", "the call does not say")),
     "A type parameter only the result or the destination fixes", "#710"),
    (both(reason("erased-generic"), starts("a list of a union with it")),
     "A list of a union with a type parameter, which each call would copy", "#710"),
    (both(reason("erased-generic"), starts("bounded parameter")),
     "Bounded type parameters without a trait for the bound", "#714"),
    (both(reason("erased-generic"), starts("a generic function used as a value")),
     "Generic functions used as values become closures without type parameters", "#712"),
    (both(reason("erased-generic"), starts("a value has another function's")),
     "A value keeps the type parameter of a function it was passed to", "#710"),
    (both(reason("erased-generic"), lambda o: o["stage"] == "body-use"),
     "A use in the body the analysis does not accept (reads, copies, presence)", "#707"),
    (reason("erased-generic"), "Other type parameters", "#707"),
    (both(reason("missing-annotation"), holds("result without", "closure return")),
     "Inferred result types not computed", "#717"),
    (both(reason("missing-annotation"), holds("literal", "empty", "object", "variable")),
     "Empty or partial literals without an inferred type", "#718"),
    (reason("missing-annotation"), "Callback parameters without a contextual type", "#709"),
    (both(reason("dynamic-operator", "unfilled-generic"), holds("array", "List", "Tuple")),
     "Heterogeneous array literals and spreads", "#713"),
    (both(reason("dynamic-operator", "unfilled-generic"), holds("object", "Dict")),
     "Heterogeneous object literals", "#718"),
    (reason("unfilled-generic"), "Type arguments left open (`Promise`, `Map`, generators)", "#717"),
    (reason("dynamic-operator"), "Operators and casts over erased operands", "#718"),
    (both(reason("unmodeled-type"), starts("callable object")), OVERLOADED, "#719, #712"),
    (reason("unresolved-class", "untyped-builtin", "by-name", "untyped-package", "unmodeled-type"), HOST, "#716"),
    (reason("never-value"), "`never` values", "#709"),
    (reason("unexplained"), "Not explained by the trace", "#703"),
]

#: TypeScript's own type-level utilities: a name of one is no class of the host.
UTILITIES = frozenset(
    "Awaited Exclude Extract FlatArray InstanceType NonNullable Omit Parameters Partial Pick Readonly "
    "Record Required ReturnType".split()
)


def cause_of(origin: dict[str, Any]) -> tuple[str, str]:
    """The cause an origin is one of, and the sub-issue that owns it."""
    if origin["reason"] == "unresolved-class" and origin["subject"].split("<")[0] in UTILITIES:
        return TYPE_LEVEL, "#717"
    for test, cause, owner in CAUSES:
        if test(origin):
            return cause, owner
    return f"{origin['reason']}: {origin['rule']}", "-"


def counted(origin: dict[str, Any], section: str | None = None) -> int:
    """The counted uses behind an origin, in one section or in all."""
    return sum(
        number
        for name, kinds in origin["uses"].items()
        if section is None or name.startswith(section)
        for kind, number in kinds.items()
        if kind in COUNTED
    )


def group_of(origin: dict[str, Any]) -> str:
    """`boundary`, `any` or `avoidable`."""
    if origin.get("class") == "legitimate":
        return "boundary"
    return "any" if origin["reason"] == "explicit-any" else "avoidable"


class Ranking:
    """The causes of one run over a set of libraries."""

    def __init__(self, traces: dict[str, dict[str, Any]]) -> None:
        self.libraries = list(traces)
        self.totals: dict[str, Counter[str]] = {}
        self.uses: defaultdict[str, Counter[str]] = defaultdict(Counter)
        self.library_code: Counter[str] = Counter()
        self.owner: dict[str, str] = {}
        self.places: defaultdict[str, list[dict[str, Any]]] = defaultdict(list)
        self.stopped: dict[str, dict[str, Any]] = {}
        for library, trace in traces.items():
            self._add(library, trace)

    def _add(self, library: str, trace: dict[str, Any]) -> None:
        totals: Counter[str] = Counter()
        self.totals[library] = totals
        for summary in trace["inputs"].values():
            if stop := summary["intake"].get("stopped"):
                self.stopped[library] = stop
        again = second_losses(trace)
        for position, origin in enumerate(trace["origins"]):
            uses = counted(origin)
            group = group_of(origin)
            totals[group] += uses
            if group != "avoidable":
                continue
            cause, self.owner[cause] = cause_of(origin)
            own = counted(origin, LIBRARY_SECTION)
            self.uses[cause][library] += uses
            self.library_code[cause] += own
            self.places[cause].append({
                "library": library, "origin": origin, "uses": uses, "own": own,
                "again": again[position][0], "own_again": again[position][1],
            })

    def total(self, cause: str) -> int:
        """The counted uses of every library behind `cause`."""
        return self.uses[cause].total() if cause in self.uses else 0

    def avoidable(self) -> int:
        """The avoidable uses of every library."""
        return sum(totals["avoidable"] for totals in self.totals.values())

    def by_total(self) -> list[str]:
        """The causes, the largest first."""
        return sorted(self.uses, key=lambda cause: (-self.total(cause), cause))

    def by_library_code(self) -> list[str]:
        """The causes by their uses in library code, the largest first."""
        return sorted(self.uses, key=lambda cause: (-self.library_code[cause], cause))


def second_losses(trace: dict[str, Any]) -> defaultdict[int, tuple[int, int]]:
    """Per origin, how many of its counted uses another loss reaches too: in
    all code and in library code."""
    found: defaultdict[int, tuple[int, int]] = defaultdict(lambda: (0, 0))
    for use in trace["uses"]:
        if use["kind"] in COUNTED and "also" in use:
            every, own = found[use["origin"]]
            found[use["origin"]] = (every + 1, own + use["section"].startswith(LIBRARY_SECTION))
    return found


def table(head: list[str], rows: Iterable[Iterable[object]], numbers: int) -> list[str]:
    """A Markdown table whose last `numbers` columns are numbers."""
    align = ["---"] * (len(head) - numbers) + ["---:"] * numbers
    lines = ["| " + " | ".join(head) + " |", "| " + " | ".join(align) + " |"]
    for row in rows:
        lines.append("| " + " | ".join(str(cell) for cell in row) + " |")
    return lines + [""]


def share(part: int, whole: int) -> str:
    """`part` of `whole` in percent."""
    return f"{100 * part / whole:.1f}%" if whole else "-"


def place(entry: dict[str, Any]) -> str:
    """Where an origin is, and what it is about."""
    origin = entry["origin"]
    line = f":{origin['line']}" if origin.get("line") else ""
    said = f" `{origin['source'][:60]}`" if origin.get("source") else ""
    subject = f" {origin['subject']}" if origin["subject"] else ""
    # A type parameter's name carries where it is declared after a separator.
    subject = " ".join(part.split("\x1f")[0] for part in subject.split(" "))
    return f"{entry['library']} `{origin['file']}{line}`{subject}{said}: {origin['rule']}"


def render(ranking: Ranking) -> str:
    """The ranking as Markdown."""
    everything = ranking.avoidable()
    own = ranking.library_code.total()
    out = [
        "# What the avoidable erasure comes from", "",
        "Erased values, reads and calls of the typedness metric, each counted at the one place its "
        "type was lost first. The totals are the metric's. Written by `scripts/erasure_ranking.py`.", "",
    ]
    for library, stop in ranking.stopped.items():
        out += [f"**{library} stopped at `{stop['stage']}`**: {stop['message'].splitlines()[0]}", ""]
    summary: list[list[object]] = [
        [name, totals.total(), totals["boundary"], totals["any"], totals["avoidable"]]
        for name, totals in ranking.totals.items()
    ]
    total: list[object] = ["**Total**"]
    for group in ("", "boundary", "any", "avoidable"):
        total.append(sum(totals[group] if group else totals.total() for totals in ranking.totals.values()))
    summary.append(total)
    out += table(["Library", "Erased", "Genuine boundary", "Explicit any", "Avoidable"], summary, 4)
    out += ["## Library code", "", "A test suite repeats one loss at every call, so this order is the one for typed libraries.", ""]
    out += table(
        ["#", "Cause", "Owner", "Uses", "Share", "Another loss too"],
        [[number, cause, ranking.owner[cause], ranking.library_code[cause], share(ranking.library_code[cause], own),
          share(sum(entry["own_again"] for entry in ranking.places[cause]), ranking.library_code[cause])]
         for number, cause in enumerate(ranking.by_library_code(), 1) if ranking.library_code[cause]],
        3,
    )
    out += ["### The declarations behind the first ones", ""]
    for cause in ranking.by_library_code()[:DETAILED]:
        entries = sorted(ranking.places[cause], key=lambda entry: -entry["own"])
        out.append(f"**{cause}** ({ranking.owner[cause]}): {len([e for e in entries if e['own']])} places")
        out += [f"- {entry['own']} uses, {entry['own_again']} with another loss: {place(entry)}"
                for entry in entries[:PLACES] if entry["own"]]
        out.append("")
    out += ["## All code", ""]
    out += table(
        ["#", "Cause", "Owner", "Uses", "Share", "Another loss too", *ranking.libraries],
        [[number, cause, ranking.owner[cause], ranking.total(cause), share(ranking.total(cause), everything),
          share(sum(entry["again"] for entry in ranking.places[cause]), ranking.total(cause)),
          *(ranking.uses[cause][library] for library in ranking.libraries)]
         for number, cause in enumerate(ranking.by_total(), 1)],
        3 + len(ranking.libraries),
    )
    out += ["### The largest single places", ""]
    every = [entry for entries in ranking.places.values() for entry in entries]
    out += [f"- {entry['uses']} uses: {place(entry)}" for entry in sorted(every, key=lambda e: -e["uses"])[:2 * DETAILED]]
    out += [
        "", "## How to read it", "",
        "- A use is counted at its first loss. *Another loss too* is the share of a cause's uses that a second, "
        "independent loss reaches as well: they stay erased when only this cause is removed. It is a lower bound: "
        "a loss that only appears once the first type is known (a computed union that gets no enum) is not in the program yet.",
        "- A body that copies or compares whatever it is given, member by member, needs the erased value: no typed "
        "form of it gives JavaScript's result. Such uses count as boundary, though the tables have them under "
        "avoidable, as uses in the body. In library code there are 111 (29 December): es-toolkit `clone` and "
        "`bindAll`, radash `isEqual`, remeda `isDeepEqual`.",
        "- The owner is a reading of the sub-issues, kept in `CAUSES` of the script.",
        "- Uses are values, reads and calls, not `SmeltUnknown` words of the generated Rust.", "",
    ]
    return "\n".join(out)


def render_changes(before: Ranking, after: Ranking) -> str:
    """What changed between two runs, over the libraries both have."""
    out = ["# Since the run compared with", ""]
    shared = [name for name in after.libraries if name in before.libraries]
    left_out = sorted(set(after.libraries) ^ set(before.libraries))
    if left_out:
        out += [f"Only one of the runs has {', '.join(left_out)}; not compared.", ""]

    def uses(run: Ranking, cause: str) -> int:
        return sum(run.uses[cause][name] for name in shared) if cause in run.uses else 0

    changes: list[list[object]] = []
    for name in shared:
        was = before.totals[name]["avoidable"]
        now = after.totals[name]["avoidable"]
        changes.append([name, was, now, f"{now - was:+}"])
    out += table(["Library", "Avoidable before", "Avoidable after", "Change"], changes, 3)
    owners = before.owner | after.owner
    rows = [(cause, uses(before, cause), uses(after, cause)) for cause in owners]
    rows = sorted((row for row in rows if row[1] != row[2]), key=lambda row: (-abs(row[2] - row[1]), row[0]))
    out += table(
        ["Cause", "Owner", "Before", "After", "Change"],
        [[cause, owners[cause], was, now, f"{now - was:+}"] for cause, was, now in rows],
        3,
    )
    return "\n".join(out)


def trace(smelt: Path, repos: Path, library: str, out: Path) -> None:
    """Trace one library into `out`/<library>.json."""
    # The manifest of this checkout, which an older clone may not have.
    manifest = repos / library / f".erasure-ranking-{library}.toml"
    manifest.write_bytes((MANIFESTS / library / "Smelt.toml").read_bytes())
    try:
        subprocess.run(
            [smelt, "typedness-report", manifest, "--erasure-origins", "--format", "json",
             "--output", out / f"{library}.json"],
            check=True,
        )
    finally:
        manifest.unlink()


def load(directory: Path, libraries: Iterable[str]) -> dict[str, dict[str, Any]]:
    """The traces `directory` holds."""
    traces: dict[str, dict[str, Any]] = {}
    for library in libraries:
        path = directory / f"{library}.json"
        if path.is_file():
            traces[library] = json.loads(path.read_text())
    return traces


def main(argv: list[str]) -> int:
    """Run the command line."""
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("libraries", nargs="*", metavar="LIBRARY", help=f"of {', '.join(LIBRARIES)}; all when omitted")
    parser.add_argument("--out", type=Path, required=True, help="where the traces and the ranking are written")
    parser.add_argument("--against", type=Path, help="the --out of an earlier run")
    parser.add_argument("--smelt", type=Path, default=Path(SMELT))
    parser.add_argument("--repos", type=Path, default=REPOS, help="the clones `ci_corpus.py prepare` prepared")
    parser.add_argument("--no-trace", action="store_true", help="rank the traces --out already holds")
    options = parser.parse_args(argv)
    libraries = options.libraries or list(LIBRARIES)
    if unknown := set(libraries) - set(LIBRARIES):
        parser.error(f"no corpus library: {', '.join(sorted(unknown))}")
    options.out.mkdir(parents=True, exist_ok=True)
    if not options.no_trace:
        for library in libraries:
            print(f"tracing {library}", file=sys.stderr)
            trace(options.smelt, options.repos, library, options.out)
    traces = load(options.out, libraries)
    if missing := set(libraries) - set(traces):
        parser.error(f"{options.out} has no trace of {', '.join(sorted(missing))}")
    ranking = Ranking(traces)
    text = render(ranking)
    if options.against:
        text = render_changes(Ranking(load(options.against, libraries)), ranking) + "\n" + text
    (options.out / "ranking.md").write_text(text)
    print(options.out / "ranking.md")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
