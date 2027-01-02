# Names that a module or a class binds several at once, read from functions.
import re
from typing import Any

FIRST, SECOND = "x", "y"
LOW, HIGH = 1.5, 2
WORD, COUNTS = re.compile("a+"), {"k": 1}
[LEFT, RIGHT] = [1, [2, 3]]


def limits() -> tuple[int, str]:
    return 7, "seven"


LIMIT, LIMIT_NAME = limits()
(INNER, OUTER), LAST = (1, 2), 3
a, b = 1, 2
a, b = b, a
total, count = 0, 0
for number in range(4):
    total, count = total + number, count + 1
NOTHING, SOMETHING = None, "some"
text_part, number_part = "5,6".split(",")


def read() -> str:
    return f"{FIRST}{SECOND} {LOW * HIGH} {WORD.sub('-', 'baab')} {COUNTS['k']} {LEFT} {RIGHT}"


def unpacked() -> str:
    return f"{LIMIT + 1} {LIMIT_NAME.upper()} {INNER} {OUTER} {LAST} {a} {b} {total} {count}"


def absent() -> str:
    return f"{NOTHING} {SOMETHING} {int(text_part) + int(number_part)}"


def change() -> None:
    global LOW, HIGH, LIMIT
    LOW, HIGH = 0.5, 10
    LIMIT, _ = limits()
    LIMIT += 1


class Box:
    WIDTH, HEIGHT = 3, "z"
    DEPTH, AREA = 2, WIDTH * 2

    def size(self) -> str:
        return f"{self.WIDTH} {self.HEIGHT} {Box.DEPTH} {self.AREA}"


def late() -> Any:
    return LATE


LATE, LATER = limits()
print(late(), LATER)
print(read())
print(unpacked())
print(absent())
change()
print(LOW, HIGH, LIMIT, read(), unpacked())
print(Box().size(), Box.WIDTH, Box.HEIGHT)
