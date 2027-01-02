"""Named tuples held as shared objects, compared with other tuples by their items."""

from typing import NamedTuple


class Reading(NamedTuple):
    level: float
    valid: bool
    label: str

    def text(self) -> str:
        return f"{self.label}={self.level}"


class Marked(Reading):
    def text(self) -> str:
        return f"[{self.label}]"


def main() -> None:
    plain = Reading(1.5, True, "a")
    marked = Marked(1.5, True, "a")
    readings: list[Reading] = [plain, marked]
    print([reading.text() for reading in readings])
    print(plain == (1.5, True, "a"), plain == (1.5, False, "a"), (1.5, True, "b") == plain)
    print(readings == [(1.5, True, "a"), (1.5, True, "a")])
    print(readings == [(1.5, True, "a"), (2.5, True, "a")])
    print([(1.5, False, "a"), (1.5, True, "a")] == readings)
    print({"k": plain} == {"k": (1.5, True, "a")}, {"k": plain} == {"k": (1.5, True, "z")})


main()
