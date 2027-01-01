from typing import Any, NamedTuple
class Pair(NamedTuple):
    a: int
    b: str
class Own(NamedTuple):
    a: int
    def __add__(self, other: object) -> str:  # type: ignore
        return "own"
class Right:
    def __radd__(self, other: object) -> str:
        return "right"
def any_length(rest: tuple[int, ...]) -> tuple[int, ...]:
    return Single(1) + rest
class Single(NamedTuple):
    a: int
def dynamic(x: Any) -> Any:
    return Pair(5, "d") + x
def made(log: list[str], name: str) -> Pair:
    log.append(name)
    return Pair(len(log), name)
def main() -> None:
    q = Pair(1, "a")
    print(q + (1,), (2, 3) + q, q + q, q * 2, 2 * q, q * 0)
    print(Own(1) + (1,), q + Right())
    print(any_length((4, 5)), dynamic((9,)), dynamic(Pair(6, "e")))
    log: list[str] = []
    print(made(log, "x") + made(log, "y"), log)
    t = q + (True,)
    print(t[2], len(t), type(t).__name__)
    try:
        dynamic(3)
    except TypeError as e:
        print("TypeError", e)
main()
