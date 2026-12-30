"""A pattern that repeats what a group took, in capital or small letters."""

import re


def shown(pattern: str, texts: list[str], flags: int = 0) -> None:
    """Print where the pattern matches each text."""
    spans = [(m.span() if (m := re.search(pattern, t, flags)) else None) for t in texts]
    print(pattern, int(flags), spans)


# A search main accepted: no flags, the case told in the pattern.
print([re.search("(?i)(a)\\1", text) is not None for text in ["aa", "AA", "aA", "ab"]])

CASES = ["aa", "AA", "aA", "Aa", "ab"]
shown(r"(?i)(a)\1", CASES)
shown(r"(a)\1", CASES, re.IGNORECASE)
shown(r"(a)\1", CASES, re.IGNORECASE | re.ASCII)
shown(r"(?P<letter>a)(?P=letter)", CASES, re.IGNORECASE)
# Only the reference takes either case, or only the group.
shown(r"(a)(?i:\1)", CASES)
shown(r"(?i:(a))\1", CASES)
shown(r"(?i:(k)(?-i:\1))", ["kK k kk"])

# Python compares small letters: the Kelvin sign is a `k` and takes three bytes, and
# neither the long `s` nor the final sigma is the letter it stands for.
LETTERS = ["éÉ", "K\u212a", "\u212ak", "ßẞ", "ⱥȺ", "İi", "Iı", "s\u017f", "σς"]
shown(r"(?i)(.)\1", LETTERS)
shown(r"(?ai)(.)\1", [*LETTERS, "aA"])

shown(r"(?i)\b(\w+) \1\b", ["the THE x", "the then", "so É é"])
shown(r"(?i)(ab)(?<=\1)c", ["aBc"])
shown(r"(?i)(a)?\1b", ["b", "aAb"])
print(re.sub(r"(?i)\b(\w+)( \1)+\b", r"<\1>", "Go go GO now Now"))
print(re.findall(r"(?i)(.)\1", "aAbBcdDD"))
print([m.span() for m in re.finditer(r"(?i)(x*)\1", "xXx y")])
# A match that must not be empty is looked for further on.
print([m.span() for m in re.finditer(r"a*|b", "aab ab")])
NAMES = re.compile(r"(\d+)|([a-z]+)|(\s+)")
print([NAMES.search("a1 b22", place) for place in range(6)])
