"""Matches in functions, fields and tests; groups that took no part; errors of patterns and matches."""

import re
from collections.abc import Callable
from re import IGNORECASE, Match, compile as build

TWO = build(r"(?P<key>\w+)\s*:\s*(?P<value>.*)", IGNORECASE)
OPTIONAL = re.compile(r"(\d+)(?:\.(\d+))?")


def shout(found: Match[str]) -> str:
    if found.group() == "x":
        raise ValueError("no x")
    return found[0].upper()


def describe(found: re.Match[str]) -> str:
    second = found.group(2)
    return f"{found.group(1)} {second} {second is None} {len(found.group(1))}"


def replaced(text: str, change: Callable[[re.Match[str]], str]) -> str:
    return re.sub(r"[a-z]", change, text)


print(replaced("a-b", shout))
try:
    print(replaced("a-x", shout))
except ValueError as error:
    print("raised", error)
for text in ["1.5", "7"]:
    found = OPTIONAL.fullmatch(text)
    assert found is not None
    print(describe(found), int(found.group(1)) + 1, found.group(2) or "none")
    whole, part = found.groups()
    print(whole + "!", part)
if (pair := TWO.match("Key : some value")) is not None:
    key, value = pair.groups()
    print(
        key.lower(),
        value.split(),
        pair["key"],
        pair.group("key", "value"),
        pair.group(1, 2),
    )
    print(
        pair.expand(r"\g<value>=\1"),
        pair.groupdict()["key"].lower(),
        pair.string[pair.start("value") :],
    )
unknown = OPTIONAL.match("7")
try:
    if unknown:
        print(unknown.group(2).strip())
except AttributeError as error:
    print(error)
try:
    if unknown:
        print("v" + unknown.group(2))
except TypeError as error:
    print(error)
try:
    if unknown:
        unknown.group(3)
except IndexError as error:
    print(error)
for pattern in ["(", "a**", "[b-a]", "x\n("]:
    try:
        re.compile(pattern)
    except re.error as error:
        print("bad", error)
names = [m.group(1) for m in re.finditer(r"def (\w+)", "def one\ndef two")]
print(
    names,
    ",".join(names),
    sorted({m[1]: m.start() for m in OPTIONAL.finditer("3 a 12.5")}.items()),
)
print(
    [part.strip() for part in re.split(r"[,;]", "a ,b; c")],
    re.split(r"(-)", "a-b"),
    "".join(re.split(r"(-)", "a-b")),
)
for name, number in re.findall(r"(\w)(\d)", "a1b2"):
    print(name.upper(), int(number))
print(
    re.compile("a") == re.compile("a"),
    {re.compile("a"): 1},
    isinstance(TWO, re.Pattern),
    bool(pair),
)
objects: list[object] = [TWO, pair, "x"]
print([type(item).__name__ for item in objects], objects[0])
print(
    re.sub(r"(?m)^", "> ", "a\nb"),
    re.sub("x*", "-", "abxd"),
    re.findall(r"\w+$", "é² ok\n"),
    re.split(r"\b", "a b"),
)
dynamic = re.escape("a.b") + "+"
print(re.findall(dynamic, "a.bbb axb"), re.search(dynamic, "xa.b"))
