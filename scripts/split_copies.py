"""Splits the copies rustc does not ask for by what could take them out.

    scripts/split_copies.py FILE.. [--show GROUP]

Reads what `scripts/forced_parity.py` wrote. Each copy is in one group (docs/sharing.md, "What could still go"):

    emitter   a variable of which the pass keeps no such copy: the emitter writes one all the same
    place     what the pass does not decide about, by kind
    pass      a variable of which the pass keeps a copy, by what it says is in the way

A text that stands in several programs, with other numbers in it, counts once in the second column. The groups are
told apart by the text of the copy, and a copy of the pass by its function and variable: no more copies count as
kept by the pass than it keeps there beyond those rustc asks for.
"""

import argparse
import collections
import json
import re
from pathlib import Path

CAPTURE = re.compile(r"let (?:mut )?(\w+)(?:: [^=]+)? = (\w+)$")
OWN_NAME = re.compile(r"_*smelt_(?!tmp_)|__\w+|self$")
SHOWN = 60


def chain(text):
    """The expression that ends where `text` does: names, fields, calls and what is in brackets."""
    depth, at = 0, len(text)
    while at:
        char = text[at - 1]
        if char in ")]":
            depth += 1
        elif char in "([":
            if not depth:
                break
            depth -= 1
        elif not depth and not (char.isalnum() or char in "_.?:"):
            break
        at -= 1
    return text[at:]


def variable(text):
    """A variable of the Rust as the pass names it."""
    made = re.fullmatch(r"_smelt_tmp_(\d+)", text)
    return f"_{made[1]}" if made else snake(text.removeprefix("r#"))


def snake(name):
    """A name of the source as the Rust spells it."""
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name).lower().strip("_")


class Beyond:
    """The copies of variables the pass keeps beyond those rustc asks for, by function and variable."""

    def __init__(self, program):
        found, self.left = collections.defaultdict(set), collections.defaultdict(list)
        for one in program["left"]:
            found[variable(chain(one["before"]))].add(snake(one["fn"]))
        for kept in program["kept"]:
            why = kept["witness"]["obstacle"]
            # What a field or an element holds is a place, not a variable.
            if why == "Container":
                continue
            of, inside = kept["variable"], snake(kept["body"])
            name = of if of.startswith("_") else snake(of)
            # The Rust of a closure is in the text of the function around it.
            if inside.startswith("closure "):
                inside = min(found.get(name, {""}))
            self.left[inside, name].append(why)
        for one in program["asked"]:
            self.take(one)

    def take(self, one):
        """Why the pass keeps one more copy of the variable copied there, or None."""
        kept = self.left.get((snake(one["fn"]), variable(chain(one["before"]))))
        return kept.pop() if kept else None


def group(one, beyond):
    """The group of a copy, and its kind within it."""
    before = one["before"].rstrip()
    read, given = chain(before), CAPTURE.search(before.strip())
    if given and (given[1] == given[2] or re.match(r"smelt_capture_|smelt_receiver|smelt_lazy", given[1])):
        return "place", "a closure's own copy of what it captures"
    if re.fullmatch(r"\w+", read):
        if OWN_NAME.match(read):
            return "place", "a name in a conversion or in the runtime"
        why = beyond.take(one)
        return ("pass", why) if why else ("emitter", "a variable")
    if re.fullmatch(r"[\w.]+", read):
        return "place", "a field held in the variable itself"
    if re.match(r"\(+\*\w+\)+$", read):
        return "place", "a name in a conversion or in the runtime"
    if re.search(r"borrow\(\)|\.element|\.get\w*\(|\w\[|\.v\(\)|^\(+\*", read):
        return "place", "a field or an element behind a shared handle"
    return "place", "a value just made, or in brackets"


def split(programs):
    """How many copies are in each group, and each text of it once."""
    counts, texts = collections.Counter(), collections.defaultdict(dict)
    for program in programs:
        beyond = Beyond(program)
        for one in program["left"]:
            where = group(one, beyond)
            counts[where] += 1
            text = re.sub(r"\d+", "#", one["before"].strip() + one["after"].strip()[:40])
            texts[where].setdefault(text, f"{program['name']}:{one['line']}: {one['before'].strip()}{one['after'][:40]}")
    return counts, texts


def main():
    """Prints the table."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("files", nargs="+", type=Path)
    parser.add_argument("--show", help="also print texts of this group")
    given = parser.parse_args()
    results = [one for file in given.files for one in json.loads(file.read_text())]
    programs = [one for one in results if "skip" not in one]
    counts, texts = split(programs)
    copies, changing = (sum(measure(one) for one in programs) for measure in (lambda it: it["copies"], lambda it: len(it["changing"])))
    print(f"{len(programs)} programs ({len(results) - len(programs)} skipped), {copies} copies")
    print(f"{sum(counts.values())} are not asked for by rustc; {changing} more change what a program prints")
    for (name, kind), count in sorted(counts.items(), key=lambda it: (it[0][0], -it[1])):
        print(f"{count:7} {len(texts[name, kind]):6}  {name}: {kind}")
    for (name, kind), found in texts.items():
        if name == given.show:
            for text in list(found.values())[:: max(1, len(found) // SHOWN)]:
                print(f"{kind} | {text}")


if __name__ == "__main__":
    main()
