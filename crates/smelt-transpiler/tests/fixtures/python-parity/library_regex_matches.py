"""Searches, the groups and spans of a match, and what `sub`, `split` and `findall` answer."""

import re

WORD = re.compile(r"(\w+)=(\d+)?")
NUMBER: re.Pattern[str] = re.compile(r"\d+", re.MULTILINE | re.I)


def name_of(line: str) -> str:
    found = WORD.match(line)
    if not found:
        return "none"
    return found.group(1).upper()


def value_of(line: str) -> str:
    found = WORD.search(line)
    if found is None:
        return "-"
    value = found.group(2)
    if value is None:
        return "no value"
    return value


print(name_of("a=1"), name_of("?"), value_of("x b=2"), value_of("c="), value_of(""))
for m in WORD.finditer("a=1 b= c=33"):
    print(
        m.group(),
        m.group(0),
        m[1],
        m[2],
        m.start(),
        m.end(2),
        m.span(),
        m.groups(),
        m.lastindex,
    )
print(NUMBER.findall("1 a 22 b"), WORD.findall("a=1 b="), re.findall("(a)", "aa"))
print(
    re.sub(r"(\d)", r"<\1>", "a1b2"),
    NUMBER.sub("#", "1 22", count=1),
    re.split(r",\s*", "a, b,c"),
    re.split("(,)|(;)", "a,b;c"),
)


def double(found: re.Match[str]) -> str:
    return found.group() * 2


print(
    re.sub("b", double, "abcb"),
    re.sub("b", lambda m: m.group().upper(), "abcb"),
    re.subn("a", "b", "aaa"),
)
print(
    re.escape("a.b*c"),
    NUMBER.pattern,
    NUMBER.flags,
    NUMBER,
    re.compile("x"),
    re.match("a", "ba"),
    re.search("a", "ba"),
)
print({m["k"]: m.groupdict() for m in re.finditer("(?P<k>.)(?P<v>x)?", "axb")})
if re.fullmatch("[a-z]+", "abc") and not re.match("z", "abc"):
    print("ok")
