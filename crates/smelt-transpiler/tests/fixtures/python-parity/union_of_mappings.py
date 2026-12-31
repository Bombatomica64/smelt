"""A value that is one of several dictionaries has the methods of the one it is."""

from collections import Counter, OrderedDict, defaultdict

Mapped = dict[str, int] | OrderedDict[str, int] | Counter[str] | defaultdict[str, int]


def show(m: Mapped) -> None:
    print(m, len(m), bool(m), "b" in m, "z" not in m)
    print(m["b"], m.get("b"), m.get("z"), m.get("z", 7))
    print(list(m), list(m.keys()), list(m.values()), list(m.items()), sorted(m))
    for k in m:
        print(k, m[k])
    for k, v in m.items():
        print(k, v)
    print({k: v + 1 for k, v in m.items()}, sum(m.values()), dict(m))


def change(m: Mapped) -> None:
    m["n"] = 5
    m["n"] += 1
    m.update({"q": 1})
    print(m, m.pop("n"), m.setdefault("q", 9), m.setdefault("r", 2))
    del m["q"]
    print(m)
    try:
        for k in m:
            m[k + "x"] = 1
    except RuntimeError as error:
        print("raised", error)


def missing(m: Mapped) -> None:
    try:
        print(m["none"], len(m))
    except KeyError as error:
        print("no", error)


class Env:
    def __init__(
        self, values: dict[str, int] | OrderedDict[str, int] | Counter[str]
    ) -> None:
        self.values = values

    def read(self, k: str) -> int:
        return self.values.get(k, 0) + self.values["b"]


def main() -> None:
    plain = {"b": 2}
    every: list[Mapped] = [
        plain,
        OrderedDict([("b", 3), ("a", 4)]),
        Counter("abb"),
        defaultdict(int, {"b": 1}),
    ]
    for m in every:
        missing(m)
        show(m)
        change(m)
    print(plain)
    envs = [Env({"b": 1}), Env(OrderedDict([("a", 1), ("b", 5)])), Env(Counter("aab"))]
    print([(env.values, env.read("a"), [k for k in env.values]) for env in envs])


main()
