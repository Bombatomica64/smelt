class Bad:
    def __eq__(self, other: object) -> bool:
        return self is other

    def __hash__(self) -> int:
        raise ValueError("no hash")


def run(value: object) -> None:
    d: dict[object, int] = {1: 1}
    s: set[object] = {1, 2}
    try:
        d[value] = 2
    except ValueError as error:
        print("store", error)
    try:
        print(d.get(value))
    except ValueError as error:
        print("get", error)
    try:
        print(d[value])
    except ValueError as error:
        print("read", error)
    try:
        print(value in s)
    except ValueError as error:
        print("in", error)
    try:
        s.add(value)
    except ValueError as error:
        print("add", error)
    try:
        s.discard(value)
    except ValueError as error:
        print("discard", error)
    try:
        print({value: 1})
    except ValueError as error:
        print("literal", error)
    try:
        print(hash(value))
    except ValueError as error:
        print("hash", error)
    try:
        d.pop(value, 3)
    except ValueError as error:
        print("pop", error)
    try:
        d.setdefault(value, 3)
    except ValueError as error:
        print("setdefault", error)
    try:
        print(set([value]))
    except ValueError as error:
        print("set", error)
    print(d, s)


run(Bad())
