"""The truth of a union is that of the member it holds."""

from dataclasses import dataclass, field


@dataclass
class Stack:
    items: list[int] = field(default_factory=list)

    def __len__(self) -> int:
        print("asked")
        return len(self.items)


class Plain:
    pass


def truth(
    value: int | list[int] | Stack | Plain | tuple[int, ...] | dict[str, int],
) -> str:
    if value:
        return "true"
    return "false" if not value else "never"


def maybe(value: str | list[str] | None) -> str | list[str]:
    return value or "nothing"


def main() -> None:
    print(
        truth(0),
        truth(3),
        truth([]),
        truth([0]),
        truth(Stack()),
        truth(Stack([1])),
        truth(Plain()),
        truth(()),
        truth((1,)),
        truth({}),
        truth({"a": 1}),
    )
    print(maybe(None), maybe([]), maybe(["a"]), maybe("b"), maybe(""))
    values: list[int | list[int]] = [0, 1, [], [2]]
    print(
        [v for v in values if v],
        any(values),
        all(values),
        list(filter(None, values)),
        [bool(v) for v in values],
    )
    n = 0
    queue: list[int] | str = [1, 2]
    while queue:
        n += 1
        queue = queue[1:]
    print(n, bool(queue), 1 if queue else 2)
    assert values, "never"


main()
