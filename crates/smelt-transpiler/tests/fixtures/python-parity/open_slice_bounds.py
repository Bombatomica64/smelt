from typing import Any


def noted(name: str, value: int | None) -> int | None:
    print(name, end=" ")
    return value


def taken(
    items: list[int], start: int | None, stop: int | None, step: int | None
) -> list[int]:
    return items[start:stop:step]


def head(items: list[int], limit: int | None = 2) -> list[int]:
    return items[:limit]


def loose(items: list[int], limit=2):
    return items[:limit]


def text(words: str, start: int | None, stop: int | None) -> str:
    return words[start:stop]


def any_bounds(items: list[int], start: Any, stop: Any, step: Any) -> list[int]:
    return items[start:stop:step]


numbers = [0, 1, 2, 3, 4, 5]
ends = [None, 0, 2, -2, 9, -9]
for step in (None, 1, 2, -1, -2):
    print(step, [taken(numbers, start, stop, step) for start in ends for stop in ends])
    print(
        [list(range(6)[start:stop:step]) for start in ends for stop in ends]
        == [taken(numbers, start, stop, step) for start in ends for stop in ends]
    )
print(head(numbers), head(numbers, None), head(numbers, 1))
print(loose(numbers), loose(numbers, None), loose(numbers, 1), loose(numbers, True))
print(text("héllo", None, 2), text("héllo", -2, None), text("héllo", None, None))
print(
    any_bounds(numbers, None, 4, None),
    any_bounds(numbers, 4, None, -1),
    any_bounds(numbers, 2**70, None, -1),
)
print(numbers[None:2], numbers[2:None], numbers[None:None:-1], "abc"[::None])
print(numbers[noted("start", None) : noted("stop", 1) : noted("step", -1)])
print(numbers[noted("start", None) :: -2], numbers[: noted("stop", None) : -2])
for wrong in ("1", 1.0):
    try:
        print(any_bounds(numbers, None, wrong, None))
    except TypeError as error:
        print(error)
try:
    print(taken(numbers, None, None, 0))
except ValueError as error:
    print(error)
letters = ["a", "b", "c", "d"]
stop = noted("stop", None)
letters[1:stop] = ["x"]
print(letters)
letters[:stop:-1] = ["y", "z"]
print(letters)
del letters[stop:1]
print(letters)
