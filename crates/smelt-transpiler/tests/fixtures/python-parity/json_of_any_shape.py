"""`json` with values whose type says little, and functions without annotations."""

import json


def read(text: str) -> list | dict:
    """What JSON text holds, a list or a dict."""
    return json.loads(text)


def result(name: str, count: int) -> dict:
    """A record of several types."""
    found = {"name": name, "count": count, "parts": [1, 2.5, None]}
    if count:
        found["more"] = {"yes": True}
    return found


def chosen(names: list[str], runs_of, limit: int = 2) -> str:
    """The first name whose runs are enough, told by a function given untyped."""
    for name in names:
        runs = runs_of(name)
        if runs and len(runs) >= limit:
            return f"{name}: {', '.join(sorted(set(runs)))}"
    return "none"


def runs(name: str) -> list[str]:
    """The letters of `name`."""
    return list(name)


class Holder:
    """An object that keeps what it is given."""

    def __init__(self, value) -> None:
        """Keep `value`."""
        self.value = value

    def shown(self, end) -> str:
        """The value and `end` as text."""
        return f"{self.value!r}{end}"


listed = read('[1, "two", {"three": 3}]')
print(listed, isinstance(listed, list))
mapped = read('{"a": [1.5, null, true]}')
print(mapped, isinstance(mapped, dict))
if isinstance(mapped, dict):
    print(mapped["a"][0] + 1)
try:
    print(len(read("3")))
except TypeError:
    print("TypeError")
print(json.dumps(result("x", 0)), json.dumps(result("y", 2), indent=1))
print(json.dumps({1.5: "a", None: "b", True: "c", 3: "d"}))
pairs = {("a", 1): "x"}
try:
    print(json.dumps(pairs))
except TypeError as error:
    print("TypeError", error)
print(chosen(["a", "bcb", "de"], runs), chosen(["a"], runs), chosen(["a"], runs, 1))
print(Holder([1, 2]).shown("!"), Holder("t").shown(3), Holder(None).value)
