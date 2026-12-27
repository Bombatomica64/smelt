def loops(x: int | None, n: int) -> list[str]:
    out: list[str] = []
    if x is None:
        x = 0
    while n > 0:
        out.append(str(x))
        if x is None:
            out.append("absent")
        n -= 1
        x = None if n % 2 else n
    out.append(str(x is None))
    return out


def tries(x: int | None) -> str:
    if x is None:
        x = 5
    try:
        x = None
        raise ValueError("a")
    except ValueError:
        return f"{x} {x is None}"


def finals(x: str | None) -> str:
    x = "a"
    try:
        x = None
    finally:
        y = str(x)
    return y + str(x)


def both(x: int | None, flag: bool) -> str:
    if x is None:
        if flag:
            return "flag"
        else:
            raise KeyError("no")
    return str(x + 1)


def swap(a: int | None, b: int | None) -> str:
    if a is not None:
        a, b = b, a
    return f"{a} {b} {a is None}"


def union(x: int | str) -> str:
    if isinstance(x, int):
        x = str(x + 1)
    return x.upper()


def union2(x: int | str, n: int) -> str:
    out = ""
    while isinstance(x, int):
        out += str(x + 1)
        x = x + 1 if x < n else "end"
    return out + x


def matcher(x: int | None, k: str) -> str:
    if x is None:
        x = 3
    match k:
        case "a":
            x = None
        case _:
            x = x + 1
    return str(x)


def withs(x: list[int] | None) -> int:
    for i in range(3):
        if x is None:
            x = []
        x.append(i)
    return 0 if x is None else len(x)


print(loops(None, 4), tries(None), finals("q"), both(4, True), both(None, True))
print(swap(1, None), swap(None, 2), union(4), union("a"), union2(1, 3), matcher(None, "a"), matcher(None, "b"), withs(None))


def grow(x: int | str, y: int | None) -> str:
    if isinstance(x, int):
        x += 1
        x *= 2
    else:
        x += "!"
    if y is not None:
        y += 1
        y -= 5
        x = y
    return f"{x} {y}"


print(grow(1, None), grow("a", 1), grow("b", None))
