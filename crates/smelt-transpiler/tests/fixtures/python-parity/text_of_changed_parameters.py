import json


def sized(items: list[int], a: str) -> str:
    items.append(1)
    return f"{items} {a}"


def shown(items: list[int]) -> None:
    items.append(2)
    print(items)
    print(items, "x")
    print(repr(items), str(items))


def texts(names: list[str]) -> str:
    names.append("b")
    return str(names) + str(len(names))


def kept(names: list[str]) -> bool:
    names.append("b")
    same = names == ["b"]
    copy = list(names)
    return same and copy == names and "b" in names


def rows(table: list[list[int]]) -> str:
    table.append([1])
    return f"{table!r:>8}|{table[0]}"


def keyed(d: dict[str, int], s: set[int]) -> str:
    d["a"] = 1
    s.add(3)
    return f"{d} {s}"


def grow[T](items: list[T], item: T) -> str:
    items.append(item)
    return f"{items}"


def dumped(items: list[int]) -> str:
    items.append(4)
    return json.dumps(items)


def raised(items: list[int]) -> str:
    items.append(5)
    try:
        raise ValueError(items)
    except ValueError as error:
        return str(error)


def later(items: list[int]) -> str:
    items.append(6)

    def text() -> str:
        items.append(7)
        return f"{items}"

    return text() + text()


print(sized([], "x"))
print(dumped([]), raised([]), later([]))
shown([1])
print(texts([]), kept([]), rows([]), keyed({}, set()), grow([1.5], 2.5))
