"""Random patterns with look-around, back references and empty matches, on random texts."""

import re

ATOMS = [
    "a", "b", "ab", "[ab]", ".", r"\s", r"\w", r"\b", r"\B", "^", "$", "(?<=a)", "(?<!b)", "(?=b)", "(?!a)",
    "(a|b)", "(?:a|)", "a*", "b+?", r"(?=\n?\Z)", r"\Z", r"\A", r"(?<![\w*])", r"(?=\S)", r"\*", "é", "(?i:É)",
    r"(b)\b", "a{2,3}", r"(?<=\s)", "(?m:$)", "(?m:^)", "ß", r"\d", r"[^\W\d]", "€", "(?i:k)",
]
LETTERS = ["a", "b", "a", "b", " ", "*", "_", ".", "\n", "1", "é", "É", "€", "A", "B", "ß", "²", "٣", "日", "\u212a", "k"]


class Numbers:
    def __init__(self, state: int) -> None:
        self.state = state

    def below(self, limit: int) -> int:
        self.state = (self.state * 6364136223846793005 + 1442695040888963407) % 18446744073709551616
        return self.state // 4294967296 % limit


def pattern_of(numbers: Numbers) -> str:
    parts: list[str] = []
    for _ in range(1 + numbers.below(5)):
        if numbers.below(6) == 0:
            parts.append("|")
        parts.append(ATOMS[numbers.below(len(ATOMS))])
    if numbers.below(8) == 0:
        parts = [r"(\w)", *parts, r"\1"]
    return "".join(parts)


def text_of(numbers: Numbers, letters: int) -> str:
    return "".join([LETTERS[numbers.below(letters)] for _ in range(numbers.below(14))])


def shown(found: re.Match[str] | None) -> str:
    return "-" if found is None else f"{found.span()}{found.groups()}"


def answers(pattern: re.Pattern[str], text: str, start: int, end: int) -> str:
    return " ".join([
        shown(pattern.search(text)),
        shown(pattern.match(text)),
        shown(pattern.fullmatch(text)),
        shown(pattern.search(text, start, end)),
        shown(pattern.match(text, start)),
        shown(pattern.fullmatch(text, start, end)),
        ",".join([shown(found) for found in pattern.finditer(text)]),
        pattern.sub("<\\g<0>>", text),
        pattern.sub("-", text, count=2),
        str(len(pattern.split(text))),
    ])


def main() -> None:
    numbers = Numbers(2718281828)
    total, matched, longest = 0, 0, ""
    for at in range(1500):
        pattern = re.compile(pattern_of(numbers))
        for each in range(8):
            text = text_of(numbers, 10 if each % 2 == 0 else len(LETTERS))
            start = numbers.below(len(text) + 2)
            answer = answers(pattern, text, start, start + numbers.below(8))
            matched += answer[0] != "-"
            if len(answer) > len(longest):
                longest = answer
            for letter in answer:
                total = (total * 31 + ord(letter)) % 2305843009213693951
        if at % 100 == 99:
            print(at + 1, total, matched)
    print(longest)


main()
