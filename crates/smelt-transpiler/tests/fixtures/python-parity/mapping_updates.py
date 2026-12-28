"""`update` with mappings, pairs and keywords, of every mapping type."""

from collections import Counter, OrderedDict, defaultdict
from typing import Any

counts = Counter("ab")
counts.update("bc")
counts.update({"z": 2})
print(counts)
order = OrderedDict([("a", 1)])
order.update({"b": 2})
order.update(c=3)
print(order)
lists: defaultdict[str, list[int]] = defaultdict(list)
lists.update({"a": [1]})
lists["b"].append(2)
print(dict(lists))
wide: dict[str, float] = {"a": 0.5}
ints = {"b": 2}
either: dict[str, int | str] = {"a": 1}
either.update(ints)
either.update({"s": "x"})
print(either)


mixed: Any = [("b", 2), ["c", 3]]
plain: dict[str, int] = {"a": 1}
plain.update(mixed)
plain.update(mixed, d=4)
print(plain)
try:
    plain.update(mixed[0][1])
except TypeError as error:
    print(error)
rows: Any = [["x", "y"], ["z", "w"]]
names: dict[str, str] = {}
names.update(rows)
names.update(("k" + str(number), "v") for number in range(2))
names |= [("q", "r")]
print(names)
tally = Counter("ab")
tally.update({"z": 2, "a": 5})
tally.update(b=3)
tally.update(["a"], c=1)
tally.subtract({"a": 1})
tally.subtract("a")
print(tally)
if tally:
    tally.update()
halves: dict[str, float] = {}
halves.update({"a": 1})
halves.update([("b", 2)], c=3)
halves.update()
print(halves["a"] + 0.5, halves["b"] / 4, halves["c"] + 0.25, len(halves))
numbers: dict[int, int] = {}
numbers.update({1: 2})
numbers.update(enumerate([5, 6]))
print(numbers)


value: Any = {"a": 1}
value.update({"b": 2})
value.update([("c", 3)])
value.update(d=4)
print(value, value.pop("a"), value.setdefault("z", 9), value.popitem(), value)
more: Any = {"q": 1}
numbered: dict[str, int] = {"a": 1}
numbered.update(more)
print(numbered)
value.clear()
print(value)


class Shape:
    def name(self) -> str:
        return "shape"


class Square(Shape):
    def name(self) -> str:
        return "square"


shapes: dict[str, Shape] = {"a": Shape()}
squares = {"b": Square()}
shapes.update(squares)
shapes |= [("c", Square())]
print([shape.name() for shape in shapes.values()], shapes["b"] is squares["b"])
anything: dict[str, object] = {"a": 1}
anything.update(squares)
anything.update({"n": [1]})
print(list(anything), anything["n"])
nested: dict[str, list[object]] = {"a": [1]}
nested.update({"b": ["x", 2]})
print(nested)

left: dict[str, int] = {"a": 1}
right: dict[str, str] = {"b": "x"}
left.update(right)  # type: ignore
left |= right  # type: ignore
print(left, len(left))
