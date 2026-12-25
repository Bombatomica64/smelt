from typing import Self


class Builder:
    def __init__(self) -> None:
        self.parts: list[str] = []

    def add(self, part: str) -> Self:
        self.parts.append(part)
        return self

    def text(self) -> str:
        return "-".join(self.parts)


class Loud(Builder):
    def shout(self) -> str:
        return self.text().upper()


print(Builder().add("a").add("b").text())
print(Loud().add("a").add("b").shout())
