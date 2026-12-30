"""What a pattern means: classes over all of Unicode, anchors, flags, look-around, empty matches."""

import re


def shown(pattern: str, text: str, flags: int = 0) -> None:
    print(pattern, [(m.span(), m.group()) for m in re.finditer(pattern, text, flags)])


# `\d`, `\w` and `\s` take every digit, letter and space of Unicode, or ASCII's alone.
shown(r"\d+", "12 ٣٤ ५")
shown(r"\d+", "12 ٣٤ ५", re.ASCII)
shown(r"\w+", "naïve_1 – straße Ω")
shown(r"\w+", "naïve_1 – straße Ω", re.A)
shown(r"\s", "a\u00a0b\u2003c d")
shown(r"\bé\w*", "été é1 aé")
# `$` stands before a last newline too, `\Z` does not.
for text in ["end", "end\n", "end\n\n", "end\nend"]:
    print(
        repr(text),
        bool(re.search(r"end$", text)),
        bool(re.search(r"end\Z", text)),
        bool(re.fullmatch(r"end$", text)),
    )
shown(r"^\w+$", "one\ntwo\n\nthree", re.MULTILINE)
shown(r"\Aone|^two", "one\ntwo")
shown(r"a.c", "abc a\nc", re.DOTALL)
shown(r"a.c", "abc a\nc")
shown(
    r"""
    (\w+)   # a name
    \s*=\s*
    [#"]    # a hash or a quote
    """,
    'x = " y=#',
    re.VERBOSE,
)
shown(r"straSSE|É", "STRASSE é ſtrasse", re.IGNORECASE)
shown(r"(?i:a)b", "Ab AB ab")
shown(r"(?<=\$)\d+(?!\d|%)", "$10 20 $30% $4")
shown(r"(\w)\1", "aabbc")
shown(r"(?P<quote>['\"]).*?(?P=quote)", "'a' \"b'c\"")
shown(r"(a)?(?(1)b|c)", "abcb")
shown(r"(?>a+)b|a+?", "aaab aa")
shown(r"a++b|[\]\-^]", "aab ]-^")
shown(r"x*", "axxb")
shown(r"|b", "abb")
print(re.sub(r"x*", "-", "axxb"), re.sub(r"\b", "|", "ab cd"), re.sub(r"$", "!", "a\n"))
print(
    re.split(r"x*", "axxbc"),
    re.split(r"(x)|(y)", "axbyc"),
    re.split(r",", "a,b,c", maxsplit=1),
)
print(
    re.findall(r"()|b", "ab"),
    re.findall(r"(a)(b)?", "aba"),
    re.findall(r"(?:ab)+", "ababxab"),
)
print(
    re.sub(r"(a)|(b)", r"[\1\2]", "abc"),
    re.sub(r"(?P<n>\d)", r"\g<n>\g<1>0\n", "1"),
    re.sub("a", r"\\", "a"),
)
print(re.subn(r"\d", "", "a1b22"), re.sub(r"\d", "", "a1b22", count=2))
print(repr(re.escape("a-b c.d/é_1\n")), re.fullmatch(re.escape("(x)*"), "(x)*"))
WORD = re.compile(r"\w+")
print(
    WORD.search("ab cd", 1),
    WORD.match("ab cd", 3),
    WORD.fullmatch("ab cd", 0, 2),
    WORD.findall("ab cd ef", 3),
)
print(re.compile(r"^b").search("ab", 1), re.compile(r"b$").search("abc", 0, 2))
# What is a part of a word to Python: `²` is, a combining accent is not.
print(
    re.findall(r"\bx\b", "x x² ²x"),
    re.findall(r"\be\b", "e\u0301 e"),
    re.findall(r"x\B", "x² x"),
)
