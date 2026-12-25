"""Attributes whose type only the stored value gives."""

from dataclasses import dataclass


@dataclass
class Rect:
    w: int
    h: int

    def __post_init__(self) -> None:
        self.area = self.w * self.h


class Job:
    def __init__(self, text: str) -> None:
        self.words = self.split(text)
        self.count = len(self.words)
        self.first = self.words[0] if self.words else None
        self.lengths = {word: len(word) for word in self.words}

    def split(self, text: str) -> list[str]:
        return text.split()


r = Rect(2, 3)
print(r, r.area, r == Rect(2, 3))
j = Job("a bcd")
print(j.words, j.count, j.first, j.lengths, Job("").first)
if j.first is not None:
    print(j.first.upper())
