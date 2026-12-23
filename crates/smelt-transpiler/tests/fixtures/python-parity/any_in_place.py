"""The in-place operators on containers held as values of no static type."""

from collections import Counter, OrderedDict, defaultdict, deque
from typing import Any


def lists() -> None:
    items: list[Any] = [1, 2]
    xs: Any = items
    alias = xs
    xs += [3]
    xs += (4, "five")
    xs += "ab"
    xs += {6: "six"}
    xs += {7}
    xs += deque([8])
    print(xs, alias is xs)
    xs *= 2
    print(xs, alias is xs)
    xs += xs
    print(xs, alias is xs)
    xs *= 0
    print(xs, alias)
    typed = [1, 2]
    view: Any = typed
    view += [3]
    view *= 2
    print(typed, view is typed)
    typed += view
    print(typed, view)


def deques() -> None:
    items: deque[Any] = deque([1])
    d: Any = items
    alias = d
    d += [2]
    d += "xy"
    print(d, alias is d)
    d *= 2
    print(d, alias is d)
    d += d
    print(d, alias is d)
    d *= -1
    print(d, alias)
    bound: Any = deque([1, 2], maxlen=3)
    same = bound
    bound += [3, 4]
    print(bound, same is bound)
    bound *= 2
    print(bound, same is bound)
    more: Any = deque([9])
    print(more + deque([10]), bound + more, more * 3, 2 * bound, more)
    typed = deque([1, 2])
    view: Any = typed
    view += [3]
    print(typed, view is typed)
    back: deque[int] = more + deque([10])
    back.append(11)
    print(back, more)


def counters() -> None:
    c: Any = Counter("aab")
    alias = c
    c += Counter("bc")
    print(c, alias is c)
    c -= Counter("aab")
    print(c, alias is c)
    c += Counter({"z": -2, "c": 5})
    print(c)
    c -= Counter({"n": -4})
    print(c, alias)
    c += c
    print(c)
    c -= c
    print(c, alias is c)
    a: Any = Counter("aab")
    print(a + Counter("b"), a - Counter("a"), a)
    typed = Counter("xy")
    view: Any = typed
    view += Counter("x")
    print(typed, view is typed)
    back: Counter[str] = a + Counter("q")
    print(back["q"], back["a"])


def sets() -> None:
    s: Any = {1, 2, 3}
    alias = s
    s -= {2, 9}
    print(s, alias is s)
    s -= {1.0}
    print(s, alias)
    s -= s
    print(s, alias is s)
    typed = {1, 2}
    view: Any = typed
    view -= {1, 3}
    print(typed, view is typed)


def immutable() -> None:
    t: Any = (1, 2)
    first = t
    t += (3,)
    t *= 2
    print(t, first)
    w: Any = "ab"
    w += "c"
    w *= 2
    print(w)
    n: Any = 7
    n += 1
    n -= 2
    n *= 3
    n /= 4
    print(n)


def fail(left: Any, right: Any, op: str) -> None:
    kept = left
    try:
        if op == "+":
            left += right
        elif op == "-":
            left -= right
        elif op == "*":
            left *= right
        else:
            left /= right
        print("no error", left)
    except TypeError as error:
        print("TypeError", error)
    except AttributeError as error:
        print("AttributeError", error)
    print(kept)


def failures() -> None:
    fail([1], 2, "+")
    fail([1], [2], "-")
    fail([1], "x", "*")
    fail([1], 2, "/")
    fail(deque([1]), 2, "+")
    fail(deque([1]), "x", "*")
    fail(deque([1]), deque([1]), "-")
    fail(Counter("a"), [1], "+")
    fail(Counter("a"), Counter("a"), "*")
    fail({1}, [1], "-")
    fail({1}, {2}, "+")
    fail({"a": 1}, {"b": 2}, "+")
    fail(OrderedDict([("a", 1)]), {"b": 2}, "+")
    grouped: defaultdict[str, int] = defaultdict(int)
    fail(grouped, {"b": 2}, "-")
    fail((1,), [2], "+")
    fail("a", 1, "+")
    d: Any = deque([1])
    try:
        print(d + [2])
    except TypeError as error:
        print("TypeError", error)
    c: Any = Counter("a")
    try:
        print(c + {"a": 1})
    except TypeError as error:
        print("TypeError", error)


lists()
deques()
counters()
sets()
immutable()
failures()


def floats() -> None:
    members = {1.5, 2.5, 3.0}
    s: Any = members
    print(s, isinstance(s, set))
    s -= {1.5}
    s -= {3}
    print(s, s is members, s - {2.5})
    prices = {1.5: "a"}
    d: Any = prices
    back: dict[float, str] = d
    back[2.5] = "b"
    print(d, isinstance(d, dict), d is prices, d == {1.5: "a", 2.5: "b"})


def typed_targets() -> None:
    xs = [1]
    alias = xs
    more: Any = (2, 3)
    twice: Any = 2
    xs += more
    xs *= twice
    print(xs, alias is xs)
    members = {1, 2}
    other = members
    gone: Any = {1}
    members -= gone
    print(members, other is members)


typed_targets()
floats()
