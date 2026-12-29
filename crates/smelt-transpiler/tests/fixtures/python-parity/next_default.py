from typing import Iterator


def first_match(names: list[str]) -> str | None:
    return next((name for name in names if name.startswith("a")), None)


def numbers() -> Iterator[int]:
    print("resume")
    yield 7


def fallback() -> str:
    print("fallback")
    return "empty"


def run() -> None:
    print(first_match(["b", "abc", "after"]))
    print(first_match(["b"]))
    it = numbers()
    print(next(it, fallback()))
    print(next(it, fallback()))


run()
