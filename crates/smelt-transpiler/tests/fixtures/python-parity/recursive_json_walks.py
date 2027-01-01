import json

type Json = None | bool | int | float | str | list[Json] | dict[str, Json]


class Config:
    def __init__(self, name: str, data: Json) -> None:
        self.name = name
        self.data = data


def total(value: Json) -> float:
    if value is None:
        return 0.0
    if isinstance(value, bool):
        return 1.0 if value else 0.0
    if isinstance(value, (int, float)):
        return value * 1.0
    if isinstance(value, str):
        return len(value) * 1.0
    if isinstance(value, list):
        return sum((total(item) for item in value), 0.0)
    return sum((total(item) for item in value.values()), 0.0)


def copy(value: Json) -> Json:
    if isinstance(value, list):
        return [copy(item) for item in value]
    if isinstance(value, dict):
        return {key: copy(item) for key, item in value.items()}
    return value


def kind(value: Json) -> str:
    match value:
        case None:
            return "none"
        case bool():
            return "bool"
        case int():
            return f"int {value + 1}"
        case float():
            return f"float {value / 2}"
        case str():
            return value.upper()
        case list():
            return f"list {len(value)}"
        case dict():
            return "dict " + ",".join(value)


def depth(value: Json) -> int:
    if isinstance(value, list):
        if value:
            return 1 + depth(value[0])
    return 0


def main() -> None:
    data: Json = {"b": [1, 2.5, {"c": None}], "a": "x", "n": -3, "t": True}
    print(data, total(data))
    twin = copy(data)
    print(twin == data, twin is data, data != [1])
    if isinstance(twin, dict):
        inner = twin["b"]
        if isinstance(inner, list):
            inner.append("new")
            inner[0] = [inner[1]]
        twin["a"] = {"deep": {"er": [True]}}
        del twin["n"]
    print(twin, twin == data)
    print(json.dumps(twin), json.dumps(data, indent=2))
    parsed: Json = json.loads('{"k": [1, null, "s", 1.5]}')
    print(parsed, total(parsed))
    config = Config("c", [1, [2]])
    print(config.name, config.data, total(config.data))
    items: list[Json] = [None, True, 1, 1.5, "s", [1], {"a": 1}]
    print("; ".join(kind(item) for item in items))
    print([1, [2]] in items, [1] in items, items.index("s"), items.count(1))
    shared: list[Json] = [1]
    holder: Json = [shared, shared]
    shared.append(2)
    print(holder, repr(holder))
    nested: Json = []
    for _ in range(900):
        nested = [nested]
    print(depth(nested))


main()
