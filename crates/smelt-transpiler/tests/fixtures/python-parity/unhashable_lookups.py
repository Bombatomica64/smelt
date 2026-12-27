from typing import Any


def name(e: BaseException) -> str:
    return type(e).__name__


def ops(table: dict[Any, int], item: Any) -> list[str]:
    out: list[str] = []
    try:
        out.append(str(item in table))
    except TypeError as e:
        out.append("in " + name(e))
    try:
        out.append(str(item not in table))
    except TypeError as e:
        out.append("not in " + name(e))
    try:
        out.append(str(table[item]))
    except (TypeError, KeyError) as e:
        out.append("read " + name(e))
    try:
        out.append(str(table.get(item)))
    except TypeError as e:
        out.append("get " + name(e))
    try:
        out.append(str(table.get(item, 7)))
    except TypeError as e:
        out.append("get default " + name(e))
    try:
        out.append(str(table.pop(item, 8)) if table else "empty")
    except TypeError as e:
        out.append("pop default " + name(e))
    try:
        out.append(str(table.pop(item)) if table else "empty")
    except (TypeError, KeyError) as e:
        out.append("pop " + name(e))
    try:
        if table:
            del table[item]
        out.append("deleted")
    except (TypeError, KeyError) as e:
        out.append("del " + name(e))
    try:
        table.setdefault(item, 3)
        out.append("set")
    except TypeError as e:
        out.append("setdefault " + name(e))
    return out


def table_of(size: int) -> dict[Any, int]:
    table: dict[Any, int] = {}
    for i in range(size):
        table[i] = i
    return table


for size in range(3):
    print(ops(table_of(size), [1]))
    print(ops(table_of(size), 0))


class Loud:
    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Loud) and other.n == self.n

    def __hash__(self) -> int:
        if self.n < 0:
            raise ValueError("negative")
        return self.n


def typed(table: dict[Loud, int], key: Loud) -> str:
    try:
        return f"{key in table} {table.get(key)}"
    except ValueError as e:
        return f"{e}"


print(typed({}, Loud(-1)), typed({Loud(1): 1}, Loud(-1)), typed({Loud(1): 1}, Loud(1)))
