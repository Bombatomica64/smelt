from __future__ import annotations


def risky(flag: bool) -> int:
    if flag:
        raise ValueError("bad")
    return 4


def in_try(flag: bool) -> str:
    value: int | None = None
    try:
        value = 1
        value = risky(flag)
        value = value + 1
    except ValueError:
        print("caught", repr(value))
        value = None
    finally:
        print("finally", repr(value))
    return repr(value)


def in_try_reset(flag: bool) -> str:
    value: int | None = 3
    try:
        value = None
        risky(flag)
        value = 7
    except ValueError:
        pass
    if value is None:
        value = 0
    return str(value + 1)


class Box:
    def __init__(self) -> None:
        self.value: int | None = 3

    def clear(self) -> None:
        self.value = None

    def seen(self) -> list[str]:
        out = [repr(self.value)]
        self.value = 4
        out.append(repr(self.value))
        self.clear()
        out.append(repr(self.value))
        if self.value is None:
            self.value = 8
        self.clear()
        out.append(f"{self.value}")
        return out


def cond(flag: bool) -> str:
    value: int | None = 3
    if flag:
        value = None
    if value is not None and value > 2:
        return "big"
    return repr(value)


def nested(a: int | None, b: int | None) -> int:
    if a is None:
        if b is None:
            a = 1
            b = 2
        else:
            a = b
    elif b is None:
        b = a * 2
    return a + (b if b is not None else 100)


print(in_try(False), in_try(True))
print(in_try_reset(False), in_try_reset(True))
print(Box().seen())
print(cond(True), cond(False))
print(nested(None, None), nested(None, 4), nested(3, None), nested(3, 4))

level: int | None = None
names: dict[str, int] | None = None


def set_level(value: int | None) -> None:
    global level
    level = value


set_level(3)
print(level)
if level is not None:
    set_level(None)
    print(level)
if names is None:
    names = {}
names["a"] = 1
print(names)
for index in range(3):
    if names is None:
        names = {"new": index}
    names["b"] = index
    print(names)
    if index == 1:
        names = None
