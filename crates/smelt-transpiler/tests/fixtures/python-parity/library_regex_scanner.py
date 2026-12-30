"""A scanner: `match` and `search` from many places of long texts."""

import re

TOKEN = re.compile(r"\s*(?:(?P<number>\d+)|(?P<word>\w+)|(?P<other>.))")


def scanned(text: str) -> list[tuple[str, int, int]]:
    """Return the kind and the place of each token."""
    found: list[tuple[str, int, int]] = []
    pos = 0
    while pos < len(text):
        token = TOKEN.match(text, pos)
        if token is None:
            break
        found.append((token.lastgroup or "", token.end(), token.start()))
        pos = token.end()
    return found


def shown(text: str) -> None:
    """Print what a scanner finds, and searches of parts of the text."""
    places = scanned(text)
    print(len(places), places[:4], places[-2:], sum(end for _, end, _ in places))
    size = len(text)
    word = re.compile(r"\w+")
    for pos, endpos in [
        (0, size),
        (5, 9),
        (size - 3, size),
        (size, size + 9),
        (size + 9, 0),
        (9, 5),
        (-4, 7),
        (2, size * 9),
        (size // 2, size // 2 + 4),
        (1, size // 2),
    ]:
        held = word.search(text, pos, endpos)
        whole = word.fullmatch(text, pos, endpos)
        print(
            None
            if held is None
            else (held.span(), held.pos, held.endpos, held.group()),
            whole is None,
            [found.span() for found in word.finditer(text, pos, endpos)][-1:],
        )


LONG = "beta = alpha12 + 34;\n" * 40
WIDE = "è = λόγος12 + 34; 日本 🎉\n" * 40
shown(LONG)
shown(WIDE)
shown("è = 1")
shown("a b")

# Two texts in turns, and one that grows between two searches.
WORD = re.compile(r"[^\W\d]+")
for pos in (30, 700, 31):
    for text in (LONG, WIDE):
        held = WORD.search(text, pos)
        print(
            None if held is None else (held.group(), held.span(), held.string == text)
        )
grown = WIDE
for _ in range(3):
    grown = "ß" + grown
    held = WORD.search(grown, 1)
    print(
        None
        if held is None
        else (held.start(), held.end(), held.start(), len(held.string))
    )
