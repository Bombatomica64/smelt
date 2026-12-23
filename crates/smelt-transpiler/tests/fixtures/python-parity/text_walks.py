"""A `str` is walked, indexed, sliced and searched by code point."""

from collections.abc import Iterator

# ASCII, accents, an emoji past U+FFFF, a combining accent, and a flag of two.
TEXTS = ["", "a", "abcab", "aé😀e\u0301zab", "é", "ab😀", "😀ab", "🇮🇹x", "\u0301a"]


def codes(text: str) -> list[int]:
    return [ord(ch) for ch in text]


def walk(text: str) -> None:
    seen: list[str] = []
    for ch in text:
        seen.append(ch)
    print(len(text), len(seen), "".join(seen) == text, codes(text))
    print([(i, ord(ch)) for i, ch in enumerate(text)])
    print([ord(ch) for ch in reversed(text)])
    print([ord(a) + ord(b) for a, b in zip(text, text[1:])])
    backwards = ""
    for ch in reversed(text):
        backwards += ch
    print(backwards == text[::-1])


def rebinding() -> None:
    text = "aé😀b"
    for ch in text:
        text = text + ch
        if ch == "é":
            text = ""
    print(text)
    word = "xyz"
    for word in word:
        print(word)
    print(word)
    for ch in "aé😀":
        width = ch
        ch = "longer than it was"
        print(width, len(ch))


def written_by_a_call() -> None:
    text = "aéb"

    def grow() -> None:
        nonlocal text
        text = "é" + text

    for ch in text:
        grow()
        print(ch, text)


def jumps(text: str) -> str:
    out = ""
    for ch in text:
        if ch == "é":
            continue
        if ch == "z":
            break
        for other in text:
            if other == ch:
                out += other
                break
    else:
        out += "!"
    return out


def characters(text: str) -> Iterator[str]:
    for ch in text:
        yield ch


class Holder:
    def __init__(self, text: str) -> None:
        self.text = text

    def upper(self) -> str:
        out = ""
        for ch in self.text:
            self.text = "gone"
            out += ch.upper()
        return out


def positions(text: str) -> None:
    line: list[str] = []
    for i in range(-len(text) - 2, len(text) + 2):
        try:
            line.append(text[i])
        except IndexError as error:
            line.append(str(error)[:6])
    print(line)
    i = 0
    while i < len(text):
        print(text[i], text[i : i + 2], text[-i - 1 :], text[i:-1], end=";")
        i += 1
    print()
    bounds = [-9, -3, -1, 0, 1, 2, 4, 9, 10**30, -(10**30)]
    print([[text[a:b] for b in bounds] for a in bounds])
    print(text[:], text[2:], text[:2], text[-2:], text[:-2], text[::2], text[::-1], text[3:0:-1])


def searches(text: str) -> None:
    for sub in ["", "a", "ab", "é", "😀", "\u0301", "no"]:
        print(
            [text.find(sub, a, b) for a in (-4, 0, 2, 9) for b in (-2, 1, 4, 9)],
            [text.rfind(sub, a) for a in (-4, 0, 2, 9)],
            [text.count(sub, a, b) for a in (-4, 0, 2, 9) for b in (-2, 1, 4, 9)],
        )


def main() -> None:
    for text in TEXTS:
        walk(text)
        positions(text)
        searches(text)
    rebinding()
    written_by_a_call()
    print(jumps("aéb"), jumps("aézb"), jumps(""))
    print(list(characters("aé😀")))
    print(Holder("aéb").upper())
    late = [lambda: ch for ch in "aé😀"]
    print([call() for call in late])
    for ch in "xé":
        pass
    print(ch)
    long = "né" * 20000
    count = 0
    for ch in long:
        if ch == "é":
            count += 1
    print(count, long[39999], long[-40000], len(long[1:39999]))


main()
