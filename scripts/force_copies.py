"""Drops every copy of a generated crate, and asks rustc which ones it needs.

    scripts/force_copies.py <crate> [--check COMMAND] [--names] [--json FILE]

The check from outside of docs/sharing.md: it knows nothing of the compiler's reasons. Every
`.clone()` in the code of the program is taken out at once. rustc names the places it refuses, those are put
back, and so on until the crate compiles. A copy that is still out is a candidate: Rust accepts the program
without it. Run what is left and compare what it prints before calling it a finding: whether a list is held
once more decides whether its items are moved or copied, and nothing else reads that.

The crate itself is not changed: the work is done in a copy beside it, `<crate>-forced`.
"""

import argparse
import json
import re
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

# What the generated root module has after its runtime.
RUNTIME_END = b"@smelt:prelude-end"
CLONE = re.compile(rb"\.clone\(\)")
CLOSURE = re.compile(r"closure@([\w./-]+):(\d+):")
CHECK = "cargo check --offline --message-format=json"
# More rounds than any corpus needs. Each puts back one copy at least.
ROUNDS = 200
# How far from an error a copy is looked for, in lines.
NEAR = 200


class Copies:
    """The copies of a crate: which are out, and where they are in the text that is left."""

    def __init__(self, crate, is_wanted):
        self.texts, self.sites = {}, []
        for path in sorted((crate / "src").rglob("*.rs")):
            text = path.read_bytes()
            name = path.relative_to(crate).as_posix()
            self.texts[name] = text
            start = max(text.find(RUNTIME_END), 0)
            self.sites += [(name, found.start()) for found in CLONE.finditer(text, start) if is_wanted(text, found.start())]
        self.out = set(range(len(self.sites)))
        # Why rustc asked for a copy that is back.
        self.why = {}

    def write(self, crate):
        """Writes the text without the copies that are out. Where each of them was, by file."""
        places = {}
        for name, text in self.texts.items():
            done, last, shift = [], 0, 0
            for site in sorted((site for site in self.out if self.sites[site][0] == name), key=lambda it: self.sites[it][1]):
                at = self.sites[site][1]
                done.append(text[last:at])
                last = at + len(b".clone()")
                places.setdefault(name, []).append((at - shift, site))
                shift += len(b".clone()")
            (crate / name).write_bytes(b"".join(done) + text[last:])
        return places


def is_name(text, at):
    """Whether what is copied at `at` is a variable."""
    start = at
    while start and (text[start - 1 : start].isalnum() or text[start - 1 : start] == b"_"):
        start -= 1
    return start < at and text[start - 1 : start] not in (b".", b":")


def spans(message):
    """Every place an error names, those said to move the value first."""
    found = list(message.get("spans", []))
    for child in message.get("children", []):
        found += child.get("spans", [])
    return sorted(found, key=lambda span: "moved" not in (span.get("label") or ""))


def blamed(message, places, texts):
    """The copies to put back for an error: those in a place it names, else those of the closures it speaks
    of, else those of the nearest lines. An error may also name the standard library, where none are."""
    found, named = set(), [span for span in spans(message) if span["file_name"] in places]
    for span in named:
        found = found or within(span, places, None)
    found = found or inside_closures(message, places, texts)
    lines = 0
    while not found and lines < NEAR:
        for span in named:
            found = found or within(span, places, (texts(span["file_name"]), lines))
        lines = 2 * lines + 1
    return found


def within(span, places, near):
    """The copies in a place, or `near` it: in a text, that many lines around."""
    start, end = span["byte_start"], span["byte_end"]
    if near:
        text, lines = near
        for _ in range(lines + 1):
            start = max(text.rfind(b"\n", 0, start), 0)
            end = text.find(b"\n", end + 1) if end >= 0 else end
        end = len(text) if end < 0 else end
    return {site for at, site in places.get(span["file_name"], []) if start <= at <= end}


def inside_closures(message, places, texts):
    """The copies in the closures an error speaks of: without them such a closure can run only once."""
    found = set()
    for name, first in CLOSURE.findall(json.dumps(message)):
        if name not in places:
            continue
        text = texts(name)
        start = line_start(text, int(first))
        end = max((span["byte_end"] for span in spans(message) if span["file_name"] == name), default=len(text))
        found |= {site for at, site in places.get(name, []) if start <= at <= end}
    return found


def line_start(text, number):
    """Where a line begins, counted from one."""
    at = 0
    for _ in range(number - 1):
        at = text.find(b"\n", at) + 1
    return at


def errors(command, crate):
    """The errors rustc has for the crate."""
    run = subprocess.run(shlex.split(command), cwd=crate, capture_output=True, text=True, check=False)
    found = []
    for line in run.stdout.splitlines():
        if line.startswith("{") and (message := json.loads(line).get("message")) and message.get("level") == "error":
            found.append(message)
    if run.returncode and not found:
        sys.exit(f"the crate cannot be checked:\n{run.stderr[-2000:]}")
    return [message for message in found if message.get("spans")]


def reason(message):
    """What an error says is in the way: its code, and what it says of the place it names."""
    code = (message.get("code") or {}).get("code") or message["message"]
    labels = " ".join(span.get("label") or "" for span in spans(message))
    if "previous iteration" in labels:
        return f"{code} loop"
    if match := re.search(r"behind a (?:shared|mutable) reference|captured variable in an? `?\w+`? closure", message["message"]):
        return f"{code} {match[0]}"
    return code


def force(crate, copies, command):
    """Puts copies back until the crate compiles. How many rounds that took."""
    for turn in range(ROUNDS):
        places = copies.write(crate)
        found = errors(command, crate)
        if not found:
            return turn
        back = set()
        for message in found:
            asked = blamed(message, places, lambda name: (crate / name).read_bytes())
            copies.why.update((site, reason(message)) for site in asked - back)
            back |= asked
        if not back:
            sys.exit("no copy explains this error:\n" + (found[0].get("rendered") or found[0]["message"]))
        copies.out -= back
    sys.exit(f"still refused after {ROUNDS} rounds")


def main():
    """Runs the check on one crate."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("crate", type=Path)
    parser.add_argument("--check", default=CHECK, help="the command that checks the crate and prints JSON")
    parser.add_argument("--names", action="store_true", help="only copies of a variable")
    parser.add_argument("--json", type=Path, help="write the candidates here")
    given = parser.parse_args()
    forced = given.crate.with_name(given.crate.name + "-forced")
    shutil.copytree(given.crate, forced, dirs_exist_ok=True, ignore=shutil.ignore_patterns("target"))
    copies = Copies(given.crate, is_name if given.names else lambda text, at: True)
    turns = force(forced, copies, given.check)
    left = []
    for site in sorted(copies.out):
        name, at = copies.sites[site]
        text = copies.texts[name]
        left.append({"file": name, "line": text.count(b"\n", 0, at) + 1, "before": text[max(0, at - 60) : at].decode(errors="replace")})
    print(f"{len(copies.sites)} copies, {len(left)} are not asked for by rustc ({turns} rounds)")
    for one in left:
        print(f"  {one['file']}:{one['line']}: ..{one['before'].splitlines()[-1]}")
    if given.json:
        given.json.write_text(json.dumps(left, indent=1))


if __name__ == "__main__":
    main()
