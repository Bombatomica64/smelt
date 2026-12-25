from typing import Self


class Outer:
    def __init__(self) -> None:
        self.kind = "outer"

    class Inner:
        def __init__(self) -> None:
            self.kind = "inner"

        def me(self) -> Self:
            return self

        def twin(self) -> "Self | None":
            return self

    def me(self) -> Self:
        return self

    @classmethod
    def fresh(cls) -> Self:
        return cls()

    def other(self, that: Self) -> str:
        return that.kind


def kinds() -> list[str]:
    o = Outer()
    i = Outer.Inner()
    return [o.me().kind, i.me().kind, o.other(o), Outer.fresh().kind]


print(kinds())
