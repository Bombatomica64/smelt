#!/usr/bin/env python3
"""Check the AnTT proofs in proofs/ (docs/antt-proofs.md).

    scripts/check_proofs.py            check every proof and every shared case
    scripts/check_proofs.py --build    the same, building AnTT first if it is missing
    scripts/check_proofs.py --prepare  only render the cases and copy AnTT's library,
                                       for work with `antt` or an editor

One run renders proofs/cases/*.json as the AnTT module `Cases`, checks the whole
project from source with no cache, and fails unless the verdict is `accepted`: no
error, no hole, no axiom, and no file in proofs/src that the check did not read.

AnTT is built from its source at the commit pinned in .github/compat/libraries.json
and kept in ~/.cache/smelt/antt/<commit> ($SMELT_ANTT_CACHE overrides the folder).
The first build takes about 17 CPU-minutes (6 minutes on 4 cores) and 1 GB of disk
while it runs, so it only happens when asked for with `--build`.
"""

import argparse
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

import ci_pin
import sharing_cases

ROOT = pathlib.Path(__file__).resolve().parent.parent
PROOFS = ROOT / "proofs"
UPSTREAM = "https://github.com/anthropics/rattle"

# Upstream's release profile links with fat LTO in one unit: 23 minutes, for a
# check of seconds. Overflow checks and the rest of the profile stay as they are.
BUILD_PROFILE = {
    "CARGO_PROFILE_RELEASE_LTO": "off",
    "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "16",
    "CARGO_INCREMENTAL": "0",
}

# The files of proofs/cases, in the order `render` takes them.
CASE_FILES = ("zones", "intervals", "calls", "captures", "int32", "integers", "cycles", "defaults",
              "views", "handles", "tuples", "keys", "seen", "plain", "generics", "type_tests", "requests", "called",
              "installed", "open", "turns", "presence", "found", "loans", "names", "sharing", "variants", "endless", "receiver",
              "objects", "crossed", "chains", "counted", "constants", "relations")
ANSWERS = ("proved", "unproved", "unreachable")
COMPARISONS = {"<": "lt", "<=": "le", ">": "gt", ">=": "ge", "==": "eq", "!=": "ne"}
COLLECTIONS = ("plain", "traced", "malformed")
STORAGES = ("plain", "option")
CONSTANT_ANSWERS = {"match": "true", "container": "false"}
# What the function of a case does, as steps: variable 0 is given the table, 1 is another.
CONSTANT_USES = {"asks": ("gives 0", "asks 0 0"), "shares": ("gives 0", "shares 0 1"),
                 "writes": ("gives 0", "writes 0 0 (some 1)"),
                 "other_written": ("makes 1 0", "writes 1 0 (some 3)")}
OPEN_ANSWERS = ("direct", "checked")
REFERENCES = {"early": "false", "late": "true"}
CALL_ANSWERS = ("writes", "keeps")
MEMBERS = ("string", "number", "boolean")
VERDICTS = ("view", "kept", "copy")
HANDLE_READS = {"record": "record_itself", "accessor": "accessor"}
HANDLE_WRITES = {"field": "false", "beside": "true"}
TUPLE_ANSWERS = ("value", "shared")
# How many steps into a value a path names (`NAMED_STEPS` in shared_tuples.rs).
NAMED_STEPS = 4
CAPTURE_ANSWERS = ("copied", "shared")
LOAN_ACTIONS = ("read", "use", "wait")
LOAN_ANSWERS = ("place", "copy")
PRESENCE_ABSENT = {"null": "(Presence.only Presence.null)", "undefined": "(Presence.only Presence.undefined)",
                   "both": "Presence.both"}
PRESENCE_ANSWERS = {"present": "true", "unproved": "false"}
PRESENCE_TESTS = {
    "instance": "(Presence.kind 0)", "array": "(Presence.kind 1)", "function": "(Presence.kind 2)",
    "object": "(Presence.object 3)", "truth": "Presence.truth",
    "is_null": "(Presence.equals true Presence.null)", "loosely_null": "(Presence.equals false Presence.null)",
}
FOUND_ANSWERS = {"found": "true", "asserted": "false"}
# The classes of found.json, whether an instance of each is an `Error`.
FOUND_CLASSES = {"Object": "false", "Error": "true", "RangeError": "true"}
SEEN_ANSWERS = ("viewed", "copied")
VARIANT_ANSWERS = {"variants": "variants", "text": "stays_text"}
# What an `__eq__` says of another object, in objects.json, and what the model makes of a pair of classes.
OWN_EQUALITIES = ("fields", "relatives", "written")
# The kinds of builtin values: only two of one kind can be equal. Each is also a name of a case.
VALUE_KINDS = {"int": 0, "dict": 1, "tuple": 2, "range": 3, "tuple[int, ...]": 2, "Counter": 1}
CROSSED_ANSWERS = ("linked", "copied")
OBJECT_ANSWERS = ("never", "object", "asks")
# Whether an object may differ from itself.
ITSELF_ANSWERS = {"itself": "false", "differs": "true"}
PLAIN_ANSWERS = ("printed", "formatted")
# What the callback of a list operation is given as its index, and the statements of turns.json.
TURN_ANSWERS = ("position", "any")
TURN_STATEMENTS = {"makes": 1, "moves": 2, "walks": 1, "uses": 1}
# What each type of type_tests.json says: whether its values are truthy, whether they are functions, and what
# each of `TESTED_MEMBERS` holds. `None` is not known, and a member holds the type named.
TESTED_MEMBERS = ("then", "constructor", "call", "apply")
TESTED_TYPES = {
    "number": (None, False, ("undefined", "function", "undefined", "undefined")),
    "string": (None, False, ("undefined", "function", "undefined", "undefined")),
    "boolean": (None, False, ("undefined", "function", "undefined", "undefined")),
    "function": (True, True, (None, "function", "function", "function")),
    "promise": (True, None, ("function", "function", "undefined", "undefined")),
    "list": (True, None, (None, None, None, None)),
    "object": (None, None, (None, None, None, None)),
    "undefined": (False, False, (None, None, None, None)),
}
# How many types each way of making one takes, for requests.json; `None` is any number.
REQUESTED = {"number": 0, "text": 0, "list": 1, "set": 1, "tuple": None}
# How an edge of endless.json leads from one type parameter to another: with it, or with a larger type.
ENDLESS_STEPS = {"gives": "false", "grows": "true"}
# What relations.json says a pair needs of two others, and what is found about one.
RELATION_NEEDS = {"all": "both", "any": "either"}
RELATION_ANSWERS = {"relates": "true", "refused": "false"}
GENERIC_ANSWERS = ("generic", "erased")
CALL_CHECKS = ("direct", "checked")
CALLED_ANSWERS = {"typed": "true", "whole": "false"}
# The facts of called.json, by what the names after each are.
CALLED_FACTS = {"store": ("slot", "function"), "keep": ("slot", "slot"), "other": ("slot",), "untyped": ("slot",),
                "method": ("slot", "function"), "getter": ("slot", "function"), "returns": ("function", "function"),
                "unsaid": ("function",)}
# The facts of receiver.json, by how many names each has.
RECEIVER_FACTS = {"stored": 2, "calls": 2, "asks": 1, "takes": 1, "wraps": 1, "exposed": 1}
GENERIC_STEPS = ("read", "push", "inspect", "keep")
CAPTURE_STEPS = ("assign", "start", "other")
INTERVAL_OPS = ("add", "sub", "mul", "join", "widen")
# The operations of int32.json, by what follows `left`.
INT32_PAIRS = ("add", "sub", "mul", "rem", "join", "and", "larger", "smaller")
INT32_SHIFTS = ("shr", "ushr")
# The operations of integers.json, by what follows `left`.
INTEGER_PAIRS = ("quotient", "imul")
INTEGER_BITS = ("or", "xor")
INTEGER_SHIFTS = ("shifted_left", "shifted_right")
# The steps `x = a op b` of zones.json whose result is not above an operand, by their names in the model.
SHRINKS = {"%": "remainder", "/": "quotient", ">>": "shift", "&": "mask"}
CONNECTIVES = {"&&": ("conjunction", 2), "||": ("disjunction", 2), "!": ("negation", 1), "?": ("choice", 3)}
CASE_NAME = re.compile(r"[a-z][a-z0-9_]*\Z")
ZERO = "zero"


class CaseError(Exception):
    """A shared case that does not follow the format."""


def integer(value):
    """An AnTT integer."""
    if type(value) is not int:
        raise CaseError(f"{value!r} is not an integer")
    return f"of_nat {value}" if value >= 0 else f"neg_of_nat {-value}"


def bound(value):
    """An end of an interval: an integer, or null for none."""
    return "none" if value is None else f"(some ({integer(value)}))"


def interval(ends):
    """An interval `[lo, hi]`."""
    low, high = ends
    return f"(interval {bound(low)} {bound(high)})"


def only_keys(entry, allowed):
    """Refuse a misspelt key, which would otherwise be a silently weaker case."""
    unknown = set(entry) - set(allowed)
    if unknown:
        raise CaseError(f"unknown key(s) {sorted(unknown)}")


class Variables:
    """The numbers of a case's variables; `zero` is always 0."""

    def __init__(self):
        self.numbers = {ZERO: 0}

    def number(self, name):
        """The number of `name`, a new one at its first use."""
        if not isinstance(name, str):
            raise CaseError(f"{name!r} is not a variable name")
        return self.numbers.setdefault(name, len(self.numbers))

    def fact(self, triple):
        """`[x, y, c]`, which says x - y <= c."""
        left, right, limit = triple
        return f"fact {self.number(left)} {self.number(right)} ({integer(limit)})"

    def operand(self, value):
        """A variable, an integer, or `[variable, offset]`."""
        if isinstance(value, str):
            value = [value, 0]
        elif type(value) is int:
            value = [ZERO, value]
        name, offset = value
        return f"({self.number(name)}, {integer(offset)})"

    def step(self, entry):
        """One step, as the steps AnTT runs for it."""
        if len(entry) != 1:
            raise CaseError(f"a step has one key: {entry}")
        (kind, value), = entry.items()
        if kind == "assume":
            return f"[ assume ({self.fact(value)}) ]"
        if kind == "assign":
            target, source, offset = value
            return f"[ assign {self.number(target)} {self.number(source)} ({integer(offset)}) ]"
        if kind == "forget":
            return f"[ havoc {self.number(value)} ]"
        if kind == "guard":
            left, sign, right, taken = value
            if type(taken) is not bool:
                raise CaseError(f"{taken!r} is not true or false")
            return (f"given (guard {COMPARISONS[sign]} {self.operand(left)} {self.operand(right)} "
                    f"{str(taken).lower()})")
        raise CaseError(f"unknown step `{kind}`")

    def path(self, entry):
        """`facts`, and `then` the steps after them, as one list of steps."""
        steps = [f"[ assume ({self.fact(fact)}) ]" for fact in entry["facts"]]
        steps += [self.step(step) for step in entry.get("then", [])]
        return "(" + " ++ ".join(steps or ["[]"]) + ")"

    def moves(self, entry):
        """The same as moves, of which some depend on the point they start from."""
        moves = [f"steps [ assume ({self.fact(fact)}) ]" for fact in entry["facts"]]
        for step in entry.get("then", []):
            if leaves_different(step):
                left, _, right, _ = step["guard"]
                moves.append(f"apart {self.operand(left)} {self.operand(right)}")
            elif "make" in step:
                only_keys(step, ("make",))
                target, left, sign, right = step["make"]
                moves.append(f"shrinks {SHRINKS[sign]} {self.number(target)} {self.operand(left)} {self.operand(right)}")
            elif "int32" in step:
                only_keys(step, ("int32",))
                target, source = step["int32"]
                moves.append(f"cuts {self.number(target)} {self.operand(source)}")
            elif "middle" in step:
                only_keys(step, ("middle",))
                target, left, right = step["middle"]
                moves.append(f"halves {self.number(target)} {self.operand(left)} {self.operand(right)}")
            else:
                moves.append(f"steps ({self.step(step)})")
        return f"[ {', '.join(moves)} ]"


def leaves_different(step):
    """Whether `step` is the edge of a guard on which its operands differ."""
    guard = step.get("guard")
    return guard is not None and (guard[1], guard[3]) in (("!=", True), ("==", False))


def depends_on_the_point(step):
    """Whether what `step` says depends on what is known before it."""
    return leaves_different(step) or not {"make", "int32", "middle"}.isdisjoint(step)


def render_zone(case):
    """The AnTT type of one case of zones.json."""
    variables = Variables()
    if "join" in case:
        only_keys(case, ("name", "join", "query", "answer"))
        for path in case["join"]:
            only_keys(path, ("facts", "then"))
        entries = case["join"]
    else:
        only_keys(case, ("name", "facts", "then", "query", "answer"))
        entries = [case]
    # A case with a step that depends on the point runs the walk that has it.
    walked = any(depends_on_the_point(step) for entry in entries for step in entry.get("then", []))
    paths = [variables.moves(entry) if walked else variables.path(entry) for entry in entries]
    left, right, limit = case["query"]
    query = f"{variables.number(left)} {variables.number(right)} ({integer(limit)})"
    if case["answer"] not in ANSWERS:
        raise CaseError(f"unknown answer `{case['answer']}`")
    # The table's size is known only now that every name has been seen.
    return (f"{'walked' if walked else 'answer'} {len(variables.numbers)} [ {', '.join(paths)} ] {query} "
            f"≡ {case['answer']}")


def render_interval(case):
    """The AnTT type of one case of intervals.json."""
    if case["op"] not in INTERVAL_OPS:
        raise CaseError(f"unknown operation `{case['op']}`")
    call = f"{case['op']} {interval(case['left'])} {interval(case['right'])}"
    allowed = ["name", "op", "left", "right", "result"]
    if case["op"] == "widen":
        allowed.append("thresholds")
        thresholds = [integer(value) for value in case["thresholds"]]
        call += f" [ {', '.join(thresholds)} ]" if thresholds else " []"
    only_keys(case, allowed)
    return f"{call} ≡ {interval(case['result'])}"


def render_cycle(case):
    """The AnTT type of one case of cycles.json."""
    only_keys(case, ("name", "components", "edges", "type", "answer"))
    if case["answer"] not in COLLECTIONS:
        raise CaseError(f"unknown answer `{case['answer']}`")
    members = [(name, number) for number, names in enumerate(case["components"]) for name in names]
    numbers = {name: index for index, (name, _) in enumerate(members)}
    if len(numbers) != len(members):
        raise CaseError("a type is in two components")
    edges = [f"link {numbers[source]} {numbers[target]} {REFERENCES[when]}"
             for source, target, when in case["edges"]]

    def items(values):
        return f"[ {', '.join(values)} ]" if values else "[]"

    return (f"collection {items(edges)} {items([str(number) for _, number in members])} "
            f"{numbers[case['type']]} ≡ {case['answer']}")


def render_default(case):
    """The AnTT type of one case of defaults.json."""
    only_keys(case, ("name", "finished", "fields", "field", "answer"))
    if case["answer"] not in STORAGES:
        raise CaseError(f"unknown answer `{case['answer']}`")
    if case["field"] not in case["fields"]:
        raise CaseError("the field asked about is not one of the case's")
    place = {name: at for at, name in enumerate(case["finished"])}
    if len(place) != len(case["finished"]):
        raise CaseError("a record finishes twice")
    source, made = case["field"]
    if not {source, *made} <= place.keys():
        raise CaseError("a record of the field does not finish")
    numbers = ", ".join(str(place[name]) for name in made)
    return f"storage (field {place[source]} [ {numbers} ]) ≡ Default.{case['answer']}"


def positions(entry):
    """How many lists the functions of a case take: every call names all of them."""
    named = [entry["ask"]] if entry["ask"] != "closure" else []
    for body in entry["functions"]:
        for step in body:
            if step != "closure":
                (kind, value), = step.items()
                named += [value] if kind == "write" else value[1]
    return max(named, default=0) + 1


def call_step(step, functions, lists):
    """One step of a body. Position 0 is "runs a closure", and every call passes it on."""
    if step == "closure":
        return "write 0"
    (kind, value), = step.items()
    if kind == "write":
        return f"write {value + 1}"
    if kind != "call":
        raise CaseError(f"unknown step `{kind}`")
    callee, passed = value
    if callee not in range(functions) or len(passed) != lists:
        raise CaseError(f"{value} names no function, or not {lists} lists")
    return f"call {callee} [ {', '.join(str(place) for place in [0, *(at + 1 for at in passed)])} ]"


def render_calls(case):
    """The AnTT type of one case of calls.json, which asks about function 0."""
    only_keys(case, ("name", "functions", "ask", "answer"))
    if case["answer"] not in CALL_ANSWERS:
        raise CaseError(f"unknown answer `{case['answer']}`")
    functions, lists = len(case["functions"]), positions(case)
    bodies = []
    for body in case["functions"]:
        steps = [call_step(step, functions, lists) for step in body]
        bodies.append(f"[ {', '.join(steps)} ]" if steps else "[]")
    asked = 0 if case["ask"] == "closure" else case["ask"] + 1
    # Each round but the last adds one of the answers, so this many always suffice.
    rounds = functions * (lists + 1) + 1
    return f"may_write {rounds} [ {', '.join(bodies)} ] 0 {asked} ≡ {case['answer']}"


def capture_block(block, blocks):
    """The steps and the next blocks of one block of a body, as two AnTT lists."""
    steps, following = block
    if set(steps) - set(CAPTURE_STEPS) or set(following) - set(range(blocks)):
        raise CaseError(f"{block} has an unknown step, or names no block")
    names = ["Captures.assign" if step == "assign" else step for step in steps]
    return [f"[ {', '.join(map(str, part))} ]" if part else "[]" for part in (names, following)]


def render_captures(case):
    """The AnTT type of one case of captures.json: the closure is made before block 0."""
    only_keys(case, ("name", "blocks", "answer"))
    if case["answer"] not in CAPTURE_ANSWERS:
        raise CaseError(f"unknown answer `{case['answer']}`")
    blocks = [capture_block(block, len(case["blocks"])) for block in case["blocks"]]
    body = ", ".join(f"({steps}, {following})" for steps, following in blocks)
    # Each round but the last visits a block more, so this many always suffice.
    return f"capture {len(blocks) + 1} [ {body} ] {' '.join(blocks[0])} ≡ {case['answer']}"


def numbers_list(values):
    """A list of natural numbers in AnTT."""
    if any(type(value) is not int or value < 0 for value in values):
        raise CaseError(f"{values} are not all natural numbers")
    return f"[ {', '.join(map(str, values))} ]" if values else "[]"


def loan_point(point, points):
    """What a point of a loans.json case does, and the points after it."""
    actions, following = point
    written = [action["write"] for action in actions if isinstance(action, dict)]
    told = [action for action in actions if not isinstance(action, dict)]
    if set(told) - set(LOAN_ACTIONS) or set(following) - set(range(points)) or len(written) > 1:
        raise CaseError(f"{point} has an unknown action, two writes, or names no point")
    flags = " ".join("true" if action in told else "false" for action in LOAN_ACTIONS)
    return f"(Loan.act {flags} {numbers_list(sum(written, []))}, {numbers_list(following)})"


def render_loan(case):
    """The AnTT type of one case of loans.json."""
    only_keys(case, ("name", "ends", "points", "answer"))
    if case["answer"] not in LOAN_ANSWERS:
        raise CaseError(f"unknown answer `{case['answer']}`")
    points = [loan_point(point, len(case["points"])) for point in case["points"]]
    # Each round but the last finds a point more, so this many always suffice.
    return (f"Loan.read {len(points) + 1} (λ k. Captures.member k {numbers_list(case['ends'])}) "
            f"[ {', '.join(points)} ] ≡ Loan.{case['answer']}")


def render_seen(case):
    """The AnTT type of one case of seen.json."""
    only_keys(case, ("name", "table", "pair", "answer"))
    if case["answer"] not in SEEN_ANSWERS:
        raise CaseError(f"unknown answer `{case['answer']}`")
    numbers = {}

    def number(name):
        return numbers.setdefault(name, len(numbers))

    def slot(value):
        if value in ("stored", "apart"):
            return f"Seen.{value}"
        held, wanted = value
        return f"Seen.nested {number(held)} {number(wanted)}"

    first, second = (number(name) for name in case["pair"])
    table = ", ".join(f"((({number(held)}, {number(wanted)}), {slot(value)}))"
                      for held, wanted, value in case["table"])
    # Each read that arrives at a new pair takes an entry of the table.
    return f"Seen.plan {len(case['table'])} [ {table} ] {first} {second} ≡ Seen.{case['answer']}"


def option(value):
    """An AnTT `Option Bool`."""
    return "none" if value is None else f"(some {str(value).lower()})"


def type_facts():
    """What the types of type_tests.json say, as the model's `Facts`."""
    numbers = {name: number for number, name in enumerate(TESTED_TYPES)}

    def held(member):
        return "TypeTests.any" if member is None else f"(TypeTests.typed {numbers[member]})"

    said = TESTED_TYPES.values()
    truths = ", ".join(option(truth) for truth, _, _ in said)
    kinds = ", ".join(option(kind) for _, kind, _ in said)
    members = ", ".join(f"[ {', '.join(map(held, holds))} ]" for _, _, holds in said)
    return (f"(TypeTests.facts (λ t. get_or [ {truths} ] t none)"
            f" (λ t x. get_or (get_or [ {members} ] t []) x TypeTests.any)"
            f" (λ t x. get_or [ {kinds} ] t none))")


def render_type_test(case):
    """The AnTT type of one case of type_tests.json."""
    only_keys(case, ("name", "of", "definitions", "test", "answer"))
    # `it` is the value tested: an argument, unless the case defines it.
    definitions = case.get("definitions", [["it", "given"]])
    names = {name: number for number, (name, _) in enumerate(definitions)}

    def source(value):
        if value in ("given", "read"):
            return f"HeldValues.{value}"
        if isinstance(value, str):
            return f"(HeldValues.name {names[value]})"
        (kind, (first, second)), = value.items()
        if kind != "either":
            raise CaseError(f"unknown source `{kind}`")
        return f"(HeldValues.either {source(first)} {source(second)})"

    def test(value):
        if value == "it":
            return "TypeTests.itself"
        if isinstance(value, bool):
            return f"(TypeTests.literal {str(value).lower()})"
        (kind, inner), = value.items()
        if kind == "member":
            return f"(TypeTests.member {test(inner[0])} {TESTED_MEMBERS.index(inner[1])})"
        if kind == "not":
            return f"(TypeTests.negated {test(inner)})"
        if kind == "kind":
            return f"(TypeTests.kind {test(inner)} 0)"
        if kind in ("and", "or"):
            first, second = inner
            return f"(TypeTests.either {str(kind == 'or').lower()} {test(first)} {test(second)})"
        if kind == "choose":
            condition, taken, other = inner
            return f"(TypeTests.choose {test(condition)} {test(taken)} {test(other)})"
        if kind == "within":
            given, asked = inner
            return f"(TypeTests.within {test(given)} {test(asked)})"
        raise CaseError(f"unknown test `{kind}`")

    of = list(TESTED_TYPES).index(case["of"])
    program = ", ".join(f"({names[name]}, {source(value)})" for name, value in definitions)
    return (f"HeldValues.decide_held {type_facts()} {test(case['test'])} {len(definitions)} [ {program} ] (λ x. {of})"
            f" {names['it']} ≡ {option(case['answer'])}")


def render_plain(case):
    """The AnTT type of one case of plain.json."""
    only_keys(case, ("name", "definitions", "asked", "answer"))
    if case["answer"] not in PLAIN_ANSWERS:
        raise CaseError(f"unknown answer `{case['answer']}`")
    numbers = {}

    def number(name):
        return numbers.setdefault(name, len(numbers))

    def made(value):
        if value is None:
            return "Plain.opaque"
        if isinstance(value, str):
            return f"(Plain.name {number(value)})"
        (kind, inner), = value.items()
        if kind == "text":
            units = ", ".join(str(ord(unit)) for unit in inner)
            return f"(Plain.text [ {units} ])" if units else "(Plain.text [])"
        if kind == "both":
            first, second = inner
            return f"(Plain.both {made(first)} {made(second)})"
        if kind == "part":
            return f"(Plain.part {made(inner)})"
        raise CaseError(f"unknown text `{kind}`")

    asked = number(case["asked"])
    definitions = ", ".join(f"({number(name)}, {made(value)})" for name, value in case["definitions"])
    # Each round before the last takes out at least one variable.
    return f"Plain.plan {len(case['definitions'])} [ {definitions} ] {asked} ≡ Plain.{case['answer']}"


def render_variants(case):
    """The AnTT type of one case of variants.json."""
    only_keys(case, ("name", "unions", "definitions", "views", "asked", "answer"))
    slots, texts = list(case["unions"]), {}

    def text(value):
        return texts.setdefault(value, len(texts))

    def made(value):
        if value is None:
            return "Variants.other"
        if isinstance(value, str):
            return f"(Variants.read {slots.index(value)})"
        (kind, inner), = value.items()
        if kind == "text":
            return f"(Variants.text {text(inner)})"
        if kind == "tested":
            return f"(Variants.tested [ {', '.join(str(text(one)) for one in inner)} ])"
        raise CaseError(f"unknown text `{kind}`")

    # What is seen at several slots is one group, named by one of them. A record without the property has a hidden slot.
    views = [[one if one.endswith("[]") else f"{one}.mode" for one in pair] for pair in case.get("views", ())]
    declared = len(slots)
    slots += sorted({name for pair in views for name in pair} - set(slots))
    casts = [(slots.index(source), slots.index(target)) for source, target in views]
    group = list(range(len(slots)))
    for source, target in casts:
        if source < declared and target < declared:
            kept, gone = group[source], group[target]
            group = [kept if one == gone else one for one in group]
    # Where an object of a record without the property is seen at one that has it, any text may be there: at that slot,
    # and at every slot the object may have come from.
    asked_at, shown = set(), {target for source, target in casts if source >= declared > target}
    found = {source for source, target in casts if source >= declared > target}
    while found - asked_at:
        asked_at |= found
        found = {source for source, target in casts if target in asked_at}
    definitions = [f"({slots.index(name)}, {made(value)})" for name, value in case["definitions"]]
    definitions += [f"({slot}, Variants.other)" for slot in sorted(asked_at | shown) if slot < declared]
    asked = slots.index(case["asked"])
    union = ", ".join(str(text(one)) for one in case["unions"][case["asked"]])
    seen_at = f"[ {', '.join(map(str, casts))} ]" if casts else "[]"
    def among(chosen):
        return f"(λ a. Variants.mem a [ {', '.join(map(str, chosen))} ])" if chosen else "(λ a. false)"

    hidden, is_asked = among(range(declared, len(slots))), among(sorted(asked_at))
    return (f"Variants.grouped {len(definitions)} (Variants.spelled [ {', '.join(map(str, group))} ]) {hidden} {is_asked}"
            f" [ {', '.join(definitions)} ] {seen_at} {asked} [ {union} ]"
            f" ≡ Variants.{VARIANT_ANSWERS[case['answer']]}")


def render_objects(case):
    """The AnTT type of one case of objects.json; a builtin type stands for its values."""
    only_keys(case, ("name", "classes", "says", "by_value", "slot" if "slot" in case else "pair", "answer"))
    asked, answers = ([case["slot"]], ITSELF_ANSWERS) if "slot" in case else (case["pair"], OBJECT_ANSWERS)
    says, by_value = {**{kind: kind for kind in VALUE_KINDS}, **case.get("says", {})}, case.get("by_value", [])
    if case["answer"] not in answers or not set(says.values()) <= {*OWN_EQUALITIES, *VALUE_KINDS}:
        raise CaseError("an unknown answer, or an unknown `__eq__`")
    # Python itself gives the resolution orders.
    made = {kind: type(kind, (), {}) for kind in VALUE_KINDS}
    for name, bases in case["classes"].items():
        made[name] = type(name, tuple(made[base] for base in bases), {})
    if not {*says, *by_value, *asked} <= made.keys():
        raise CaseError("a name is no class of the case")
    number = {name: at for at, name in enumerate(made)}
    chains = ", ".join(numbers_list([number[above.__name__] for above in found.__mro__[:-1]]) for found in made.values())

    def declared(name):
        said = says.get(name)
        if said in VALUE_KINDS:
            return f"some (Objects.value {VALUE_KINDS[said]})"
        if said == "relatives" and any(kind in case["classes"][name] for kind in VALUE_KINDS):
            # What it declines is left to the builtin type, which may say that the two are equal.
            return "some Objects.written"
        return f"some Objects.{said}" if said else "none"

    own = ", ".join(map(declared, made))
    handles = ", ".join(str(name not in (*VALUE_KINDS, *by_value)).lower() for name in made)
    table = (f"(λ c. get_or [ {chains} ] c []) (λ c. get_or [ {own} ] c none) (λ c. get_or [ {handles} ] c false) "
             f"{numbers_list(range(len(made)))} {' '.join(str(number[name]) for name in asked)}")
    if "slot" in case:
        return f"Objects.may_differ {table} ≡ {ITSELF_ANSWERS[case['answer']]}"
    return f"Objects.decide {table} ≡ Objects.{case['answer']}"


def render_crossed(case):
    """The AnTT type of one case of crossed.json; a type that is only named has no parts."""
    only_keys(case, ("name", "types", "casts", "ask", "answer"))
    if case["answer"] not in CROSSED_ANSWERS:
        raise CaseError(f"unknown answer `{case['answer']}`")

    def named(shape):
        """The types that a shape names: `erased`, `{"list": item}`, or the parts of a record or a union."""
        if shape == "erased":
            return []
        ((kind, parts),) = shape.items()
        if kind not in ("list", "record", "union"):
            raise CaseError(f"unknown shape `{kind}`")
        return [parts] if kind == "list" else parts

    told = [case["ask"], *(name for cast in case["casts"] for name in cast)]
    names = list(dict.fromkeys([*case["types"], *(name for shape in case["types"].values() for name in named(shape)), *told]))
    number = {name: at for at, name in enumerate(names)}

    def shape(name):
        found = case["types"].get(name, {"record": []})
        if found == "erased":
            return "Crossed.erased"
        parts = [number[part] for part in named(found)]
        return f"Crossed.array {parts[0]}" if "list" in found else f"Crossed.made {numbers_list(parts)}"

    casts = ", ".join(f"({number[source]}, {number[target]})" for source, target in case["casts"])
    # Each round but the last finds a type more, so this many always suffice.
    return (f"Crossed.plan {len(names)} (λ t. get_or [ {', '.join(map(shape, names))} ] t (Crossed.made [])) "
            f"[ {casts} ] {number[case['ask']]} ≡ Crossed.{case['answer']}")


def render_turns(case):
    """The AnTT type of one case of turns.json."""
    only_keys(case, ("name", "body", "asked", "answer"))
    if case["answer"] not in TURN_ANSWERS:
        raise CaseError(f"unknown answer `{case['answer']}`")
    numbers = {}
    statements = []
    for kind, *names in case["body"]:
        if TURN_STATEMENTS.get(kind) != len(names):
            raise CaseError(f"malformed statement `{kind}`")
        locals_named = " ".join(str(numbers.setdefault(name, len(numbers))) for name in names)
        statements.append(f"Turns.{kind} {locals_named}")
    # Each round before the last finds at least one more local.
    return (f"Turns.argument {len(numbers)} [ {', '.join(statements)} ] {numbers[case['asked']]} "
            f"≡ Turns.{case['answer']}")


def render_chains(case):
    """The AnTT type of one case of chains.json: may these pieces of code take turns, item by item?"""
    only_keys(case, ("name", "pieces", "stops", "answer"))
    numbers = {}

    def cells(names):
        return f"[ {', '.join(str(numbers.setdefault(name, len(numbers))) for name in names)} ]" if names else "[]"

    pieces = []
    for piece in case["pieces"]:
        if unknown := set(piece) - {"reads", "writes", "shows"}:
            raise CaseError(f"a piece has no {sorted(unknown)}")
        pieces.append(f"Chain.does {cells(piece.get('reads', []))} {cells(piece.get('writes', []))} "
                      f"{str(piece.get('shows', False)).lower()}")
    return (f"Chain.one_loop [ {', '.join(pieces)} ] {str(case['stops']).lower()} "
            f"≡ {str(case['answer']).lower()}")


def optional(value, one):
    """An AnTT option: `none` for null, or what `one` makes of the value."""
    return "none" if value is None else f"(some ({one(value)}))"


def int32_range(ends):
    """A range of `smelt.Int32`, whose ends are both there."""
    low, high = ends
    return f"Int32.range ({integer(low)}) ({integer(high)})"


def render_counted(case):
    """The AnTT type of one case of counted.json."""
    only_keys(case, ("name", "starts", "steps", "result"))
    sites = []
    for step in case["steps"]:
        only_keys(step, ("adds", "clocks"))
        low, high = step["adds"]
        clocks = " ∷ ".join([f"({int32_range(clock)})" for clock in step["clocks"]] + ["[]"])
        sites.append(f"Counted.site ({integer(low)}) ({integer(high)}) (Counted.runs_of ({clocks}))")
    return (f"Counted.stretched ({int32_range(case['starts'])}) ({' ∷ '.join([*sites, '[]'])}) "
            f"≡ {optional(case['result'], int32_range)}")


class Condition:
    """A test of int32.json; its locals and its other operands have numbers of their own."""

    def __init__(self):
        self.locals = {}
        self.values = 0

    def local(self, name):
        """The number of an int32 local."""
        return self.locals.setdefault(name, len(self.locals))

    def side(self, value):
        """A local's name, an integer, or the range (null: none) of any other expression."""
        if isinstance(value, str):
            return f"(Int32.local {self.local(value)})"
        ends = [value, value] if type(value) is int else value
        self.values += 1
        return f"(Int32.value {self.values} {optional(ends, int32_range)})"

    def test(self, entry):
        """`[op, ...]`, true, false or "opaque"."""
        if type(entry) is bool:
            return f"(Int32.constant {str(entry).lower()})"
        if entry == "opaque":
            return "Int32.opaque"
        sign, *parts = entry
        if sign in COMPARISONS:
            left, right = parts
            return f"(Int32.compare {COMPARISONS[sign]} {self.side(left)} {self.side(right)})"
        name, arity = CONNECTIVES[sign]
        if len(parts) != arity:
            raise CaseError(f"`{sign}` takes {arity} test(s)")
        return f"(Int32.{name} {' '.join(self.test(part) for part in parts)})"


def render_int32(case):
    """The AnTT type of one case of int32.json."""
    if "test" in case:
        only_keys(case, ("name", "test", "taken", "local", "range", "before"))
        if type(case["taken"]) is not bool:
            raise CaseError(f"{case['taken']!r} is not true or false")
        condition = Condition()
        test = condition.test(case["test"])
        ranges = "Int32.int32"
        for name, ends in case.get("before", {}).items():
            ranges = f"cond (Bool.eqb n {condition.local(name)}) ({int32_range(ends)}) ({ranges})"
        ranges = f"(λ n. {ranges})"
        return (f"Int32.refine {ranges} {test} {str(case['taken']).lower()} {ranges} "
                f"{condition.local(case['local'])} ≡ {int32_range(case['range'])}")
    operation = case["op"]
    left = optional(case["left"], int32_range)
    result = optional(case["result"], int32_range)
    if operation in INT32_PAIRS:
        only_keys(case, ("name", "op", "left", "right", "result"))
        call = f"Int32.{operation} {left} {optional(case['right'], int32_range)}"
    elif operation in INT32_SHIFTS:
        only_keys(case, ("name", "op", "left", "shift", "result"))
        # Whatever is shifted: the model's rule does not look at it.
        call = f"Int32.{operation} {optional(case['shift'], integer)}"
    elif operation == "neg":
        only_keys(case, ("name", "op", "left", "result"))
        call = f"Int32.negate {left}"
    elif operation == "counter":
        only_keys(case, ("name", "op", "left", "up", "down", "result"))
        moves = [case["up"], case["down"]]
        if any(type(move) is not bool for move in moves):
            raise CaseError(f"{moves!r} are not true or false")
        call = f"Int32.counter ({int32_range(case['left'])}) {' '.join(str(move).lower() for move in moves)}"
    else:
        raise CaseError(f"unknown operation `{operation}`")
    # A counter's range is there whenever its start's is. A bit operation gives a range whatever its operands are.
    if operation in ("and", "counter", *INT32_SHIFTS):
        result = int32_range(case["result"])
    return f"{call} ≡ {result}"


def render_integers(case):
    """The AnTT type of one case of integers.json."""
    operation = case["op"]
    left = f"({int32_range(case['left'])})"
    result = int32_range(case["result"]) if case["result"] is not None else None
    if operation in INTEGER_PAIRS:
        only_keys(case, ("name", "op", "left", "right", "result"))
        call = f"Integers.{operation} {left} ({int32_range(case['right'])})"
    elif operation in INTEGER_BITS:
        only_keys(case, ("name", "op", "left", "right", "bits", "result"))
        # One rule for both. The model takes the number of bits that the Rust has to find.
        if type(case["bits"]) is not int or case["bits"] < 0:
            raise CaseError(f"{case['bits']!r} is not a number of bits")
        call = f"Integers.either_bits {case['bits']} {left} ({int32_range(case['right'])})"
    elif operation in INTEGER_SHIFTS:
        only_keys(case, ("name", "op", "left", "shift", "result"))
        # `<<` by an unknown count has no rule of its own: it gives an int32.
        shift = f"({integer(case['shift'])})" if operation == "shifted_left" else optional(case["shift"], integer)
        call = f"Integers.{operation} {shift} {left}"
    else:
        raise CaseError(f"unknown operation `{operation}`")
    if operation == "quotient":
        result = f"some ({result})" if result else "none"
    elif result is None:
        raise CaseError(f"`{operation}` always has a range")
    return f"{call} ≡ {result}"


def members(kinds):
    """A property's type, the list of its members; null for a record without the property."""
    if kinds is None:
        return "none"
    if not kinds or set(kinds) - set(MEMBERS):
        raise CaseError(f"{kinds!r} is not a list of {MEMBERS}")
    return "some (members " + " ".join(str(kind in kinds).lower() for kind in MEMBERS) + ")"


def render_view(case):
    """The AnTT type of one case of views.json."""
    only_keys(case, ("name", "records", "untyped", "views", "asked", "answer"))
    numbers = {record: number for number, record in enumerate(case["records"])}
    if case["answer"] not in VERDICTS:
        raise CaseError(f"unknown answer `{case['answer']}`")
    if case["asked"] not in case["views"]:
        raise CaseError("the view asked for is not one of the program's")

    def many(items):
        return f"[ {', '.join(items)} ]" if items else "[]"

    views = many([f"({numbers[left]}, {numbers[right]})" for left, right in case["views"]])
    records = many([members(kinds) for kinds in case["records"].values()])
    untyped = many([str(numbers[record]) for record in case.get("untyped", [])])
    left, right = case["asked"]
    return f"judge {views} {records} {untyped} {numbers[left]} {numbers[right]} ≡ {case['answer']}"


def render_handle(case):
    """The AnTT type of one case of handles.json."""
    asked = "writes" if "writes" in case else "ask"
    only_keys(case, ("name", "places", "gets", asked, "answer"))
    if case["answer"] not in (HANDLE_WRITES if asked == "writes" else HANDLE_READS):
        raise CaseError(f"unknown answer `{case['answer']}`")
    places = {name: number for number, name in enumerate(case["places"])}
    # The model takes the type 0 as the one that has every value.
    kinds = {"unknown": 0}
    types = [str(kinds.setdefault(kind, len(kinds))) for kind in case["places"].values()]
    gets = []
    for place, source, *by in case["gets"]:
        # A closure's assignment is one like any other.
        if by not in ([], ["closure"]):
            raise CaseError(f"{by} assigns nothing")
        value = {"new": "Handles.made", "erased": "Handles.other"}.get(source) or f"Handles.copy {places[source]}"
        gets.append(f"({places[place]}, {value})")
    program = f"{len(places)} (λ k. get_or [ {', '.join(types)} ] k 0) [ {', '.join(gets)} ]"
    if asked == "writes":
        writes = ", ".join(str(places[place]) for place in case["writes"])
        return (f"Handles.beside {program} [ {writes} ] [ {', '.join(map(str, kinds.values()))} ]"
                f" ≡ {HANDLE_WRITES[case['answer']]}")
    return (f"Handles.read {program} "
            f"{places[case['ask']]} ≡ Handles.{HANDLE_READS[case['answer']]}")


def render_generic(case):
    """The AnTT type of one case of generics.json."""
    only_keys(case, ("name", "container", "does", "ask", "answer"))
    linked = {"list": "true", "set": "false"}.get(case.get("container", "list"))
    if linked is None:
        raise CaseError(f"unknown container `{case['container']}`")
    if case["answer"] not in GENERIC_ANSWERS:
        raise CaseError(f"unknown answer `{case['answer']}`")
    functions = {name: number for number, name in enumerate(case["does"])}
    if case["ask"] not in functions:
        raise CaseError(f"unknown function `{case['ask']}`")
    entries = []
    for name, steps in case["does"].items():
        for step in steps:
            if isinstance(step, list) and len(step) == 1 and step[0] in functions:
                step = f"pass {functions[step[0]]}"
            elif step not in GENERIC_STEPS:
                raise CaseError(f"unknown step `{step}`")
            entries.append(f"({functions[name]}, Generics.{step})")
    return (f"Generics.plan {linked} {len(functions)} [ {', '.join(entries)} ] {functions[case['ask']]} "
            f"≡ Generics.{case['answer']}")


def render_installed(case):
    """The AnTT type of one case of installed.json."""
    only_keys(case, ("name", "functions", "run", "ask", "answer"))
    if case["answer"] not in CALL_CHECKS:
        raise CaseError(f"the answer is {case['answer']!r}")
    number = {name: index for index, name in enumerate(case["functions"])}
    bodies = ", ".join("[ " + ", ".join(str(number[name]) for name in body) + " ]" if body else "[]"
                       for body in case["functions"].values())
    run = ", ".join("Installed.fills" if step == "assign" else f"Installed.refers {number[step]}"
                    for step in case["run"])
    return (f"Installed.decide {len(number)} [ {bodies} ] {f'[ {run} ]' if run else '[]'} {number[case['ask']]} "
            f"≡ Installed.{case['answer']}")


def render_request(case):
    """The AnTT type of one case of requests.json."""
    only_keys(case, ("name", "asks", "taken"))
    if type(case["taken"]) is not int or not 0 <= case["taken"] <= len(case["asks"]):
        raise CaseError(f"{case['taken']!r} is no number of the requests")
    size = 0

    def parts(types):
        nonlocal size
        text = "Requests.end"
        for ty in reversed(types):
            label, *held = [ty] if isinstance(ty, str) else ty
            if label not in REQUESTED or REQUESTED[label] not in (None, len(held)):
                raise CaseError(f"unknown type `{ty}`")
            size += 1
            text = f"(Requests.part {list(REQUESTED).index(label)} {parts(held)} {text})"
        return text

    asks = ", ".join(parts([ty]) for ty in case["asks"])
    # Each step of the comparison leaves one part of one of the types behind.
    return f"Requests.taken {size + 1} [] [ {asks} ] ≡ {case['taken']}"


def render_endless(case):
    """The AnTT type of one case of endless.json: what each parameter is, one after the other."""
    only_keys(case, ("name", "params", "edges", "endless"))
    number = {name: index for index, name in enumerate(case["params"])}
    if not set(case["endless"]) <= set(number):
        raise CaseError("an endless parameter is not among the parameters")
    edges = []
    for source, step, target in case["edges"]:
        if step not in ENDLESS_STEPS:
            raise CaseError(f"unknown step `{step}`")
        edges.append(f"record {{ from = {number[source]}; to = {number[target]}; grows = {ENDLESS_STEPS[step]} }}")
    answers = ", ".join(f"Endless.{'erased' if name in case['endless'] else 'kept'}" for name in number)
    asked = ", ".join(map(str, number.values()))
    given = f"[ {', '.join(edges)} ]" if edges else "[]"
    return f"Endless.answers {len(number)} {given} [ {asked} ] ≡ [ {answers} ]"


def render_relation(case):
    """The AnTT type of one case of relations.json: what each pair asked about is, one after the other."""
    only_keys(case, ("name", "pairs", "asks"))
    number = {name: index for index, name in enumerate(case["pairs"])}

    def form(needs):
        """What a pair needs as a `Relate.Form`."""
        if isinstance(needs, bool):
            return "Relate.yes" if needs else "Relate.no"
        if isinstance(needs, str):
            return f"(Relate.ask {number[needs]})"
        joined, first, second = needs
        return f"(Relate.{RELATION_NEEDS[joined]} {form(first)} {form(second)})"

    rules = ", ".join(map(form, case["pairs"].values()))
    asked = ", ".join(str(number[pair]) for pair, _ in case["asks"])
    answers = ", ".join(RELATION_ANSWERS[answer] for _, answer in case["asks"])
    # A walk enters each pair once, and then asks one of them again.
    return f"Relate.answers [ {rules} ] {len(number) + 1} [] [] [ {asked} ] ≡ [ {answers} ]"


def presence_test(test):
    """A test of presence.json as a `Presence.Test`."""
    if isinstance(test, list):
        negation, inner = test
        if negation != "not":
            raise CaseError(f"unknown test {test!r}")
        return f"(Presence.negated {presence_test(inner)})"
    return PRESENCE_TESTS[test]


def render_presence(case):
    """The AnTT type of one case of presence.json."""
    only_keys(case, ("name", "absent", "test", "outcome", "answer"))
    if case["absent"] not in PRESENCE_ABSENT or type(case["outcome"]) is not bool:
        raise CaseError("the absent value or the outcome is unknown")
    return (f"Presence.proves {PRESENCE_ABSENT[case['absent']]} {presence_test(case['test'])} "
            f"{str(case['outcome']).lower()} ≡ {PRESENCE_ANSWERS[case['answer']]}")


def render_found(case):
    """The AnTT type of one case of found.json: is the value known to be an `Error`?"""
    only_keys(case, ("name", "steps", "answer"))
    steps = []
    for step in case["steps"]:
        if step in ("written", "called"):
            steps.append("Presence.written")
            continue
        tested, outcome = step
        if type(outcome) is not bool:
            raise CaseError("the outcome is unknown")
        steps.append(f"Presence.tested {list(FOUND_CLASSES).index(tested)} {str(outcome).lower()}")
    below = ", ".join(FOUND_CLASSES.values())
    taken = f"[ {', '.join(steps)} ]" if steps else "[]"
    return (f"Presence.found (λ c. get_or [ {below} ] c false) false {taken}"
            f" ≡ {FOUND_ANSWERS[case['answer']]}")


def render_tuple(case):
    """The AnTT type of one case of tuples.json."""
    only_keys(case, ("name", "places", "flows", "writes", "ask", "answer"))
    if case["answer"] not in TUPLE_ANSWERS:
        raise CaseError(f"unknown answer `{case['answer']}`")
    places = {name: number for number, name in enumerate(case["places"])}
    tuples = {}

    def step(ty, index):
        """The type at an index of a value of type `ty`, and the step there."""
        if ty == "any":
            return ty, "any"
        kind, *held = ty
        return (held[index], f"at {index}") if kind == "tuple" else (held[0], "any")

    def place(text):
        """The type, the declaration and the steps of `rows[0][1]`."""
        name, *indices = text.replace("]", "").split("[")
        ty, steps = case["places"][name], []
        for index in indices:
            ty, taken = step(ty, int(index))
            steps.append(taken)
        return ty, places[name], steps

    def in_place(_, number, steps):
        listed = f"[ {', '.join(steps)} ]" if steps else "[]"
        return f"place {number} (short {NAMED_STEPS} {listed} false)"

    def is_tuple(ty):
        return isinstance(ty, list) and ty[0] == "tuple"

    def holder(ty, number, steps):
        if is_tuple(ty):
            return f"tuple {tuples.setdefault(json.dumps(ty), len(tuples))}"
        return in_place(ty, number, steps)

    def inside(at, shape, index):
        """The value at an index of a value of the shape `shape`, which is held `at` a place."""
        ty, number, steps = at
        inner, taken = step(shape, index)
        return ("any" if ty == "any" else inner), number, [*steps, taken]

    flows = []

    def relate(own, used):
        """The flows of a value of one place used at another, as `SharedTuples::relate` finds them."""
        if not all(ty == "any" or isinstance(ty, list) for ty in (own[0], used[0])):
            return
        if is_tuple(own[0]) or is_tuple(used[0]):
            flows.extend((holder(*own), to) for to in (holder(*used), in_place(*used)))
            if is_tuple(used[0]):
                flows.append((holder(*used), holder(*own)))
        # What is inside an erased value is found by the other side's steps.
        shapes = (own[0] if own[0] != "any" else used[0], used[0] if used[0] != "any" else own[0])
        if "any" in shapes:
            return
        for one in range(len(shapes[0]) - 1):
            for other in range(len(shapes[1]) - 1):
                if one == other or not all(map(is_tuple, shapes)):
                    relate(*(inside(at, shape, index) for at, shape, index in zip((own, used), shapes, (one, other))))

    for source, target in case["flows"]:
        own, used = place(source), place(target)
        flows.append((in_place(*own), in_place(*used)))
        relate(own, used)
    writes = [holder(*place(written)) for written in case["writes"]]
    asked = holder(*place(case["ask"]))
    if not asked.startswith("tuple "):
        raise CaseError(f"{case['ask']} is no tuple")
    flows = [f"({one}, {other})" for one, other in dict.fromkeys(flows)]
    pairs = ", ".join(flows)
    marks = ", ".join(writes)
    return (f"Tuples.judge {len(flows) + 1} {NAMED_STEPS} {f'[ {pairs} ]' if pairs else '[]'} "
            f"{f'[ {marks} ]' if marks else '[]'} {asked.removeprefix('tuple ')} ≡ Tuples.{case['answer']}")


def render_keys(case):
    """The AnTT type of one case of keys.json: the answer for each member that admits `undefined`."""
    only_keys(case, ("name", "members", "plain", "uses", "unchecked", "deleted", "lacked"))
    numbers = {member: number for number, member in enumerate(case["members"])}
    plain = case.get("plain", [])
    if set(case["lacked"]) - (set(numbers) - set(plain)):
        raise CaseError("a member that is lacked is not one that admits `undefined`")

    def many(items):
        return f"[ {', '.join(items)} ]" if items else "[]"

    uses = many([f"({numbers[left]}, {numbers[right]})" for left, right in case["uses"]])
    unchecked = many([str(numbers[member]) for member in case["unchecked"]])
    asked = [member for member in case["members"] if member not in plain]
    given = f"{len(numbers)} {uses} {unchecked} {str(case['deleted']).lower()}"
    answers = many([f"lacked {given} {numbers[member]}" for member in asked])
    wanted = many([str(member in case["lacked"]).lower() for member in asked])
    return f"{answers} ≡ {wanted}"


def render_names(case):
    """The AnTT type of one case of names.json: which records' objects can have a name without a type?

    With `containers`: which of these types of a `Map` or a `Set` are not the only name of their objects?
    """
    containers = case.get("containers", [])
    asked = ("containers", "wider") if containers else ()
    only_keys(case, ("name", "records", "meets", "untyped", "marked", *asked))
    numbers = {name: number for number, name in enumerate([*case["records"], *containers])}
    properties = [name for held in case["records"].values() for name in held]
    keys = {name: number for number, name in enumerate(dict.fromkeys(properties))}
    if set(case["marked"]) - set(numbers):
        raise CaseError("a marked record is not one of the case's")

    def many(items):
        return f"[ {', '.join(items)} ]" if items else "[]"

    meets = many([f"({numbers[one]}, {numbers[other]})" for one, other in case["meets"]])
    held = many([f"({numbers[record]}, ({keys[name]}, {numbers[inner]}))"
                 for record, found in case["records"].items() for name, inner in found.items()])
    untyped = many([str(numbers[record]) for record in case["untyped"]])
    rows = [(f"marked {len(numbers)} {meets} {held} {untyped} {numbers[record]}", record in case["marked"])
            for record in case["records"]]
    every = many([str(number) for number in numbers.values()])
    rows += [(f"wider {len(numbers)} {meets} {held} {untyped} {every} {numbers[container]}", container in case["wider"])
             for container in containers]
    answers = many([answer for answer, _ in rows])
    wanted = many([str(expected).lower() for _, expected in rows])
    return f"{answers} ≡ {wanted}"


def render_open(case):
    """The AnTT type of one case of open.json: may a read of a named property take what its field holds?"""
    facts = ("open", "whole", "removes", "wide")
    only_keys(case, ("name", *facts, "answer"))
    if not all(isinstance(case[fact], bool) for fact in facts):
        raise CaseError("what a program does with a record is `true` or `false`")
    if case["answer"] not in OPEN_ANSWERS:
        raise CaseError(f"`{case['answer']}` is no answer")
    signed, whole, removes, wide = (str(case[fact]).lower() for fact in facts)
    return f"Open.plan (Open.opens {signed} {whole} {removes}) {wide} ≡ Open.{case['answer']}"


def render_constant(case):
    """The AnTT type of one case of constants.json: may the table be a `match`?"""
    only_keys(case, ("name", "uses", "answer"))
    steps = ", ".join(f"Constant.{step}" for use in case["uses"] for step in CONSTANT_USES[use])
    return f"Constant.only_asked (λ x. eqb x 0) [ {steps} ] ≡ {CONSTANT_ANSWERS[case['answer']]}"


def render_called(case):
    """The AnTT type of one case of called.json: do all the functions the value can be take what a call gives?"""
    only_keys(case, ("name", "facts", "counting", "ask", "answer"))
    numbers = {"slot": {}, "function": {}}

    def number(kind, name):
        return str(numbers[kind].setdefault(name, len(numbers[kind])))

    facts = []
    for kind, *names in case["facts"]:
        if len(names) != len(CALLED_FACTS[kind]):
            raise CaseError(f"`{kind}` is about {' and '.join(CALLED_FACTS[kind])}")
        facts.append(" ".join([f"Called.{kind}", *map(number, CALLED_FACTS[kind], names)]))

    def source(asked):
        [(kind, inner)] = asked.items()
        if kind in ("answer", "taken"):
            return f"(Called.{kind} {source(inner)})"
        table = {"slot": "slot", "body": "function"}[kind]
        if inner not in numbers[table]:
            raise CaseError(f"no fact is about `{inner}`")
        return f"(Called.{kind} {number(table, inner)})"

    asked = source(case["ask"])
    counting = ", ".join(number("function", name) for name in case["counting"])
    return (f"only [ {', '.join(facts)} ] {asked} (outside {f'[ {counting} ]' if counting else '[]'})"
            f" ≡ {CALLED_ANSWERS[case['answer']]}")


def render_receiver(case):
    """The AnTT type of one case of receiver.json: which frames clear the channel?"""
    only_keys(case, ("name", "facts", "clears"))
    numbers = {}
    facts = []
    for kind, *names in case["facts"]:
        if len(names) != RECEIVER_FACTS[kind]:
            raise CaseError(f"`{kind}` is about {RECEIVER_FACTS[kind]} names")
        facts.append(" ".join([f"Receiver.{kind}", *(str(numbers.setdefault(name, len(numbers))) for name in names)]))
    if unknown := set(case["clears"]) - set(numbers):
        raise CaseError(f"no fact is about {sorted(unknown)}")
    clears = ", ".join(str(name in case["clears"]).lower() for name in reversed(numbers))
    return f"Receiver.clearing {len(numbers)} [ {', '.join(facts)} ] ≡ some [ {clears} ]"


HEADER = """\
-- Written by scripts/check_proofs.py from proofs/cases/*.json. Not committed.
-- Each case is an equation that AnTT checks by running the model.
from smelt.Answer use answer, given, proved, unproved, unreachable
use smelt.Answer
from smelt.Called use only, outside
use smelt.Called
from smelt.Calls use call, keeps, may_write, write, writes
use smelt.Calls
from smelt.Captures use capture, copied, other, shared, start
use smelt.Captures
from smelt.Cycle use collection, link, malformed, plain, traced
use smelt.Cycle
use smelt.Chain
use smelt.Constant
use smelt.Counted
use smelt.Crossed
from smelt.Default use field, storage
use smelt.Default
from smelt.Differ use apart, cuts, halves, shrinks, steps, walked
use smelt.Differ
use smelt.Endless
use smelt.Generics
use smelt.Installed
use smelt.Handles
use smelt.HeldValues
from smelt.Fact use eq, fact, ge, gt, guard, le, lt, ne
use native.Bool as Bool
use smelt.Int32
use smelt.Integers
from smelt.Interval use add, interval, join, mul, sub, widen
use smelt.Interval
from smelt.Keys use lacked
use smelt.Keys
use smelt.Loan
from smelt.Names use marked, wider
use smelt.Names
use smelt.Objects
use smelt.Open
use smelt.Plain
use smelt.Presence
use smelt.Receiver
use smelt.Relate
use smelt.Requests
use smelt.Seen
use smelt.Fewest
use smelt.Settled
use smelt.Sharing
from smelt.Point use assign, assume, havoc
from smelt.Shrink use mask, quotient, remainder, shift
from smelt.View use copy, judge, kept, members, view
use smelt.View
from smelt.Tuples use any, at, place, short, tuple
use smelt.Tuples
use smelt.Turns
use smelt.TypeTests
use smelt.Variants
from native.Bool use eqb
from native.Int use computes, neg_of_nat, of_nat
from native.List use get_or
from std.Bool use cond, false, true
from std.List use [], ◌++◌, ◌∷◌
from std.Option use none, some
from std.Path use refl, ◌≡◌

mod _ where
  unfolding computes Answer.runs Called.runs Calls.runs Captures.runs Chain.runs Constant.runs Counted.runs Crossed.runs Cycle.runs Default.runs Differ.runs Endless.runs Fewest.runs Generics.runs Handles.runs HeldValues.runs Installed.runs Int32.runs Integers.runs Interval.runs Keys.runs Loan.runs Names.runs Objects.runs Open.runs Plain.runs Presence.runs Receiver.runs Relate.runs Requests.runs Seen.runs Settled.runs Tuples.runs Turns.runs TypeTests.runs Variants.runs View.runs
"""


def render(zones, intervals, calls, captures, int32s, integers, cycles, defaults, views, handles, tuples, keys, seen_as, texts, generics,
           type_tests, requests, called, installed, opened, turns, presence, found, loans, names, sharing, variants, endless, receivers,
           objects, crossed, chains, counted, constants, relations):
    """The text of the AnTT module `Cases`."""
    text = [HEADER]
    seen = set()
    kinds = (("zone", zones, render_zone), ("interval", intervals, render_interval), ("calls", calls, render_calls),
             ("captures", captures, render_captures), ("int32", int32s, render_int32), ("integers", integers, render_integers),
             ("cycle", cycles, render_cycle), ("default", defaults, render_default),
             ("view", views, render_view), ("handle", handles, render_handle), ("tuple", tuples, render_tuple),
             ("keys", keys, render_keys), ("seen", seen_as, render_seen), ("plain", texts, render_plain),
             ("generic", generics, render_generic), ("type_test", type_tests, render_type_test),
             ("request", requests, render_request), ("called", called, render_called),
             ("installed", installed, render_installed), ("open", opened, render_open),
             ("turns", turns, render_turns), ("chain", chains, render_chains),
             ("presence", presence, render_presence), ("found", found, render_found),
             ("loan", loans, render_loan), ("names", names, render_names), ("sharing", sharing, sharing_cases.render),
             ("variants", variants, render_variants), ("endless", endless, render_endless),
             ("receiver", receivers, render_receiver),
             ("objects", objects, render_objects), ("crossed", crossed, render_crossed),
             ("counted", counted, render_counted),
             ("constant", constants, render_constant),
             ("relation", relations, render_relation))
    for prefix, cases, one in kinds:
        if not cases:
            raise CaseError(f"no {prefix} cases")
        for case in cases:
            name = case.get("name", "")
            if not CASE_NAME.match(name) or (prefix, name) in seen:
                raise CaseError(f"{prefix} case {name!r}: the name is missing, malformed or taken")
            seen.add((prefix, name))
            try:
                statement = one(case)
            except (CaseError, IndexError, KeyError, TypeError, ValueError) as error:
                raise CaseError(f"{prefix} case `{name}`: {error!r}") from error
            # A case that asks for more than one equation brings its own proof.
            statement, proof = statement if isinstance(statement, tuple) else (statement, "refl")
            text.append(f"  {prefix}_{name} : {statement}\n  {prefix}_{name} = {proof}\n")
    missing = set(ANSWERS) - {case["answer"] for case in zones}
    if missing:
        raise CaseError(f"no zone case expects {sorted(missing)}")
    missing = set(COLLECTIONS) - {case["answer"] for case in cycles}
    if missing:
        raise CaseError(f"no cycle case expects {sorted(missing)}")
    missing = set(STORAGES) - {case["answer"] for case in defaults}
    if missing:
        raise CaseError(f"no default case expects {sorted(missing)}")
    missing = set(VERDICTS) - {case["answer"] for case in views}
    if missing:
        raise CaseError(f"no view case expects {sorted(missing)}")
    missing = set(SEEN_ANSWERS) - {case["answer"] for case in seen_as}
    if missing:
        raise CaseError(f"no seen case expects {sorted(missing)}")
    missing = {*HANDLE_READS, *HANDLE_WRITES} - {case["answer"] for case in handles}
    if missing:
        raise CaseError(f"no handle case expects {sorted(missing)}")
    missing = set(TUPLE_ANSWERS) - {case["answer"] for case in tuples}
    if missing:
        raise CaseError(f"no tuple case expects {sorted(missing)}")
    missing = set(PLAIN_ANSWERS) - {case["answer"] for case in texts}
    if missing:
        raise CaseError(f"no plain case expects {sorted(missing)}")
    missing = set(VARIANT_ANSWERS) - {case["answer"] for case in variants}
    if missing:
        raise CaseError(f"no variants case expects {sorted(missing)}")
    missing = {*OBJECT_ANSWERS, *ITSELF_ANSWERS} - {case["answer"] for case in objects}
    if missing:
        raise CaseError(f"no objects case expects {sorted(missing)}")
    missing = set(CONSTANT_ANSWERS) - {case["answer"] for case in constants}
    if missing:
        raise CaseError(f"no constants case expects {sorted(missing)}")
    missing = set(CROSSED_ANSWERS) - {case["answer"] for case in crossed}
    if missing:
        raise CaseError(f"no crossed case expects {sorted(missing)}")
    missing = set(CALL_CHECKS) - {case["answer"] for case in installed}
    if missing:
        raise CaseError(f"no installed case expects {sorted(missing)}")
    missing = set(PRESENCE_ANSWERS) - {case["answer"] for case in presence}
    if missing:
        raise CaseError(f"no presence case expects {sorted(missing)}")
    missing = set(FOUND_ANSWERS) - {case["answer"] for case in found}
    if missing:
        raise CaseError(f"no found case expects {sorted(missing)}")
    missing = set(LOAN_ANSWERS) - {case["answer"] for case in loans}
    if missing:
        raise CaseError(f"no loan case expects {sorted(missing)}")
    missing = set(GENERIC_ANSWERS) - {case["answer"] for case in generics}
    if missing:
        raise CaseError(f"no generic case expects {sorted(missing)}")
    missing = {None, False, True} - {case["answer"] for case in type_tests}
    if missing:
        raise CaseError(f"no type test case expects {missing}")
    missing = set(CALLED_ANSWERS) - {case["answer"] for case in called}
    if missing:
        raise CaseError(f"no called case expects {sorted(missing)}")
    missing = set(OPEN_ANSWERS) - {case["answer"] for case in opened}
    if missing:
        raise CaseError(f"no open case expects {sorted(missing)}")
    missing = set(TURN_ANSWERS) - {case["answer"] for case in turns}
    if missing:
        raise CaseError(f"no turns case expects {sorted(missing)}")
    missing = set(sharing_cases.ANSWERS) - {case["answer"] for case in sharing}
    if missing:
        raise CaseError(f"no sharing case expects {sorted(missing)}")
    missing = {False, True} - {param in case["endless"] for case in endless for param in case["params"]}
    if missing:
        raise CaseError(f"no endless case expects {missing}")
    missing = set(RELATION_ANSWERS) - {answer for case in relations for _, answer in case["asks"]}
    if missing:
        raise CaseError(f"no relation case expects {sorted(missing)}")
    return "\n".join(text)


def load_cases(name):
    """The cases of proofs/cases/<name>.json."""
    return json.loads((PROOFS / "cases" / f"{name}.json").read_text(encoding="utf-8"))["cases"]


def cache_folder(commit):
    """Where the build of `commit` is kept."""
    if override := os.environ.get("SMELT_ANTT_CACHE"):
        return pathlib.Path(override).resolve() / commit
    base = os.environ.get("XDG_CACHE_HOME") or pathlib.Path.home() / ".cache"
    return pathlib.Path(base) / "smelt" / "antt" / commit


def build(commit, folder):
    """Fetch AnTT at `commit`, build it, and keep the binary and its library in `folder`."""
    print(f"building AnTT {commit[:12]} from {UPSTREAM}: about 17 CPU-minutes", flush=True)
    folder.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=folder.parent, prefix="build-") as scratch:
        source = pathlib.Path(scratch) / "source"

        def git(*arguments):
            subprocess.run(["git", "-C", source, *arguments], check=True)

        source.mkdir()
        git("init", "--quiet")
        git("fetch", "--quiet", "--depth", "1", UPSTREAM, commit)
        git("checkout", "--quiet", "FETCH_HEAD")
        antt = source / "antt"
        # In AnTT's folder, so that rustup reads its toolchain file, not ours.
        environment = {**os.environ, **BUILD_PROFILE, "CARGO_TARGET_DIR": str(source / "target")}
        environment.pop("RUSTUP_TOOLCHAIN", None)
        subprocess.run(["rustup", "toolchain", "install", "--no-self-update"],
                       cwd=antt, env=environment, check=True)
        subprocess.run(["cargo", "build", "--release", "--locked", "-p", "antt"],
                       cwd=antt, env=environment, check=True)
        ready = pathlib.Path(scratch) / "ready"
        ready.mkdir()
        shutil.copy2(source / "target" / "release" / "antt", ready / "antt")
        # Upstream's library holds links into third_party/; copy what they lead to.
        shutil.copytree(antt / "lib", ready / "lib")
        for licence in ("LICENSE", "NOTICE.md"):
            shutil.copy2(antt / licence, ready / licence)
        ready.rename(folder)


def prepare(folder):
    """Render the cases, and put AnTT's library where proofs/antt-project.json mounts it."""
    cases = render(*(load_cases(name) for name in CASE_FILES))
    (PROOFS / "src" / "Cases.antt").write_text(cases, encoding="utf-8")
    mounted = PROOFS / ".antt"
    shutil.rmtree(mounted, ignore_errors=True)
    shutil.copytree(folder / "lib", mounted / "lib")


def report_problems(report, sources):
    """What keeps `antt report` on the project from being a clean acceptance."""
    problems = []
    if report["verdict"] != "accepted":
        problems.append(f"the verdict is `{report['verdict']}`, not `accepted`")
    read = {module["name"] for module in report["modules"]}
    problems += [f"{name}: no `mod` line names this file, so nothing checked it"
                 for name in sorted(sources - read)]
    return problems


def module_names(folder):
    """The modules that the files of `folder` should be; `Lib.antt` is the root."""
    names = {
        ".".join(("smelt", *path.relative_to(folder).with_suffix("").parts))
        for path in folder.rglob("*.antt")
    }
    return names - {"smelt.Lib"} | {"smelt"}


def check(folder):
    """Check the project, and the libraries it mounts, from source; return the exit status."""
    antt = str(folder / "antt")
    limits = ["--no-cache", "--process-memory", "6GiB"]
    result = subprocess.run([antt, "report", *limits, str(PROOFS)],
                            check=False, capture_output=True, text=True)
    try:
        report = json.loads(result.stdout)
    except json.JSONDecodeError:
        print(result.stdout, result.stderr, sep="\n", file=sys.stderr)
        print("proofs: antt gave no report", file=sys.stderr)
        return 1
    problems = report_problems(report, module_names(PROOFS / "src"))
    if result.returncode and not problems:
        problems.append(f"antt ended with status {result.returncode}")
    if problems:
        # The same check again, for its messages: the report is for programs.
        subprocess.run([antt, "check", *limits, str(PROOFS / "src")], check=False)
        for problem in problems:
            print(f"proofs: {problem}", file=sys.stderr)
        return 1
    own = [module for module in report["modules"] if module["library"] == "smelt"]
    admitted = sum(module["counts"]["admitted"] for module in own)
    print(f"proofs: accepted: {admitted} declarations in {len(own)} modules, no axiom, no hole")
    return 0


def main(argv):
    """CLI entry point; returns the process exit status."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", action="store_true", help="build AnTT if it is not in the cache")
    parser.add_argument("--prepare", action="store_true", help="stop before the check")
    options = parser.parse_args(argv)
    with open(ci_pin.CONFIG, encoding="utf-8") as handle:
        commit = ci_pin.pin(json.load(handle), "tool", "antt")
    folder = cache_folder(commit)
    if not folder.is_dir():
        if not options.build:
            print(f"no AnTT in {folder}; run again with --build (about 17 CPU-minutes, once)", file=sys.stderr)
            return 2
        build(commit, folder)
    try:
        prepare(folder)
    except CaseError as error:
        print(f"proofs/cases: {error}", file=sys.stderr)
        return 1
    if options.prepare:
        print(f"ready: {folder / 'antt'} check proofs/src")
        return 0
    return check(folder)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
