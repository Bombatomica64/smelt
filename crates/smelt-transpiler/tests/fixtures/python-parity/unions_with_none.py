from dataclasses import dataclass


@dataclass
class P:
    x: int


def tuples(n: int) -> tuple[int, str] | tuple[None, str]:
    return (n, "a") if n else (None, "b")


def mixed(n: int) -> list[int] | tuple[int, str] | dict[str, int] | set[str] | P | str:
    if n == 0:
        return [1]
    if n == 1:
        return 1, "x"
    if n == 2:
        return {"k": 1}
    if n == 3:
        return {"s"}
    if n == 4:
        return P(3)
    return "text"


print(tuples(0), tuples(1))
print(str(tuples(0)), f"{tuples(1)}", repr(tuples(0)), [tuples(0)])
for i in range(6):
    value = mixed(i)
    print(value)
    print(str(value), repr(value), f"{value} {value!r}", [value])


def parts(
    n: int,
) -> list[int | None] | dict[str, int | None] | tuple[int | None, str] | str:
    if n == 0:
        return [1, None]
    if n == 1:
        return {"a": None, "b": 2}
    if n == 2:
        return None, "z"
    return "s"


for i in range(4):
    part = parts(i)
    print(
        part,
        repr(part),
        part == parts(i),
        isinstance(part, list),
        isinstance(part, tuple),
    )
    if isinstance(part, list):
        part.append(None)
        print(part, len(part))
    elif isinstance(part, dict):
        print(part["a"], part["b"], sorted(part))
    elif isinstance(part, tuple):
        print(part[0] is None, part[1])
print([parts(0), parts(1)], {"k": parts(2)})


def a(n: int) -> list[int] | str:
    return [1] if n else "t"


def b(n: int) -> tuple[int, str] | int:
    return (1, "x") if n else 2


def c(n: int) -> dict[str, int] | None | int:
    return {"a": 1} if n else 3


print(a(0), a(1), [a(1)], repr(a(0)))
print(b(0), b(1), [b(1)], repr(b(1)))
print(c(0), c(1), [c(1)], repr(c(1)))
