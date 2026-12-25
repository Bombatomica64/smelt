from typing import Any


class Holder:
    def __init__(self) -> None:
        self.ints: dict[int, str] = {1: "a", 2: "b"}
        self.floats: dict[float, int] = {1.0: 1, 2.5: 2}
        self.any: dict[Any, int] = {1: 1, "x": 2}
        self.next = 1

    def run(self) -> None:
        print(self.ints.pop(self.next), self.ints.pop(7, "none"), self.ints)
        print(self.floats.pop(1.0), self.floats.pop(9.0, self.next), self.floats)
        print(self.any.pop("x"), self.any.pop("x", self.next), self.any)
        print(self.ints.setdefault(5, "five"), self.ints.setdefault(2, "z"), self.ints)
        print(self.floats.setdefault(5.0, self.next), self.floats)
        print(self.any.setdefault("k", self.next), self.any)
        print(self.ints.popitem(), self.floats.popitem(), self.any.popitem())
        del self.floats[2.5]
        print(self.floats)


h = Holder()
h.run()
print(h.ints, h.floats, h.any)
nested: dict[str, dict[float, int]] = {"a": {1.0: 1, 2.0: 2}}
print(nested["a"].pop(1.0), nested)
del nested["a"][2.0]
print(nested)
