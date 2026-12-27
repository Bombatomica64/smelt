from __future__ import annotations


def loop_reset(items: list[int]) -> list[str]:
    out: list[str] = []
    best: int | None = None
    for item in items:
        if best is None:
            best = item
        elif item > best:
            best = item
        out.append(str(best))
        if item == 9:
            best = None
    out.append(repr(best))
    return out


def loop_carry(items: list[int]) -> str:
    last: int | None = None
    last = 5
    for item in items:
        if last is None:
            print("was none")
        else:
            print("was", last + 1)
        last = None if item % 2 else item
    return repr(last)


def while_loop(n: int) -> int:
    current: int | None = n
    steps = 0
    while current is not None:
        steps += current
        current = current - 1 if current > 0 else None
    print(repr(current))
    return steps


def early(name: str | None) -> str:
    if name is None:
        return "none"
    name = name.strip()
    return name.upper()


def cont(items: list[str | None]) -> str:
    total = ""
    for item in items:
        if item is None:
            continue
        total += item.upper()
    return total


def brk(items: list[str | None]) -> str:
    found: str | None = None
    for item in items:
        if item is not None:
            found = item
            break
    if found is None:
        found = "nothing"
    return found.upper()


print(loop_reset([3, 1, 9, 2]))
print(loop_carry([2, 3, 4]))
print(while_loop(4))
print(early(None), early(" a "))
print(cont(["a", None, "b"]))
print(brk([None, "x"]), brk([None]))
