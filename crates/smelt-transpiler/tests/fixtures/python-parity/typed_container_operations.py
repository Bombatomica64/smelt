"""Every operation of a list, a tuple, a dict and a set, on values of several kinds.

None needs the erased runtime: one that asked for it would not build here.
"""

from collections import deque
from collections.abc import Callable
from dataclasses import dataclass


class Named:
    def __init__(self, name: str) -> None:
        self.name = name

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Named) and self.name == other.name

    def __hash__(self) -> int:
        return hash(self.name)


@dataclass(frozen=True)
class Spot:
    x: int
    y: float


def one() -> int:
    return 1


def two() -> int:
    return 2


def lists_of_numbers_and_texts() -> None:
    xs: list[int | str] = [1, "a"]
    x: int | str = 1
    y: int | str = 2
    print("in", x in xs, y in xs)
    print("not_in", y not in xs)
    print("index", xs.index(x))
    print("count", xs.count(x), xs.count(y))
    xs.remove(x)
    print("remove", len(xs))
    xs = [1, "a"]
    xs.append(x)
    print("append", len(xs))
    xs = [1, "a"]
    xs.insert(0, x)
    print("insert", len(xs))
    xs = [1, "a"]
    xs.extend([2])
    print("extend", len(xs))
    xs = [1, "a"]
    xs.pop(0)
    print("pop", x in xs, len(xs))
    xs = [1, "a"]
    xs.reverse()
    print("reverse", xs.index(x))
    xs = [1, "a"]
    print("slice", len(xs[1:]), xs[0:1] == xs[:1])
    print("add", len(xs + [2]))
    print("mul", len(xs * 2))
    print("eq", xs == [1, "a"], xs == ["a", 1], xs != xs)
    print("item_eq", x == y, x != y, x == 1)
    print("copy", xs.copy() == xs, list(xs) == xs)
    print("comp", len([z for z in xs if z == x]))
    print("any", any(z == x for z in xs))
    print("enum", [i for i, z in enumerate(xs) if z == x])
    print("zip", [z == w for z, w in zip(xs, xs)])
    print("rev", [z == x for z in reversed(xs)])
    print("isinst", [isinstance(z, int) for z in xs])
    print("is_none", [z is None for z in xs])
    print("is", x is x)
    print("truth", len([z for z in xs if z]))
    xs[1] = x
    print("setitem", xs.count(x))
    xs = [1, "a"]
    del xs[0]
    print("delitem", len(xs))
    xs = [1, "a"]
    xs += [2]
    print("aug", len(xs))
    xs = [1, "a"]
    xs.clear()
    print("clear", len(xs))
    t: tuple[int | str, ...] = (1, "a")
    print("t_in", x in t, y in t)
    print("t_index", t.index(x))
    print("t_count", t.count(x))
    print("t_eq", t == (1, "a"), t == ("a", 1))
    print("t_add", len(t + t))
    p: tuple[int | str, int] = (1, 1)
    print("p_eq", p == (1, 1), p == (2, 1))
    print("p_in", p in [p], (2, 1) in [p])
    e: dict[str, int | str] = {"k": 1, "m": "a"}
    print("e_get", e["k"] == x, e.get("z") == x, e.get("k") == x)
    print("e_values", x in e.values(), len(list(e.values())))
    print("e_eq", e == {"m": "a", "k": 1}, e == {"k": 1})
    print("e_items", [k for k, v in e.items() if v == x])
    print("e_pop", e.pop("k") == x, len(e))
    print("e_setdefault", e.setdefault("q", x) == x)
    e.update({"n": 2})
    print("e_update", len(e))
    e = {"k": 1, "m": "a"}
    print("e_or", len(e | {"n": 2}))
    q_dq: deque[int | str] = deque([1, "a"])
    print("dq", x in q_dq, y in q_dq, q_dq.count(x))


def lists_of_instances_and_texts() -> None:
    xs: list[Named | str] = [Named("a"), "a"]
    x: Named | str = Named("a")
    y: Named | str = Named("b")
    print("in", x in xs, y in xs)
    print("not_in", y not in xs)
    print("index", xs.index(x))
    print("count", xs.count(x), xs.count(y))
    xs.remove(x)
    print("remove", len(xs))
    xs = [Named("a"), "a"]
    xs.append(x)
    print("append", len(xs))
    xs = [Named("a"), "a"]
    xs.insert(0, x)
    print("insert", len(xs))
    xs = [Named("a"), "a"]
    xs.extend([Named("b")])
    print("extend", len(xs))
    xs = [Named("a"), "a"]
    xs.pop(0)
    print("pop", x in xs, len(xs))
    xs = [Named("a"), "a"]
    xs.reverse()
    print("reverse", xs.index(x))
    xs = [Named("a"), "a"]
    print("slice", len(xs[1:]), xs[0:1] == xs[:1])
    print("add", len(xs + [Named("b")]))
    print("mul", len(xs * 2))
    print("eq", xs == [Named("a"), "a"], xs == ["a", Named("a")], xs != xs)
    print("item_eq", x == y, x != y, x == Named("a"))
    print("copy", xs.copy() == xs, list(xs) == xs)
    print("comp", len([z for z in xs if z == x]))
    print("any", any(z == x for z in xs))
    print("enum", [i for i, z in enumerate(xs) if z == x])
    print("zip", [z == w for z, w in zip(xs, xs)])
    print("rev", [z == x for z in reversed(xs)])
    print("isinst", [isinstance(z, int) for z in xs])
    print("is_none", [z is None for z in xs])
    print("is", x is x)
    print("truth", len([z for z in xs if z]))
    xs[1] = x
    print("setitem", xs.count(x))
    xs = [Named("a"), "a"]
    del xs[0]
    print("delitem", len(xs))
    xs = [Named("a"), "a"]
    xs += [Named("b")]
    print("aug", len(xs))
    xs = [Named("a"), "a"]
    xs.clear()
    print("clear", len(xs))
    t: tuple[Named | str, ...] = (Named("a"), "a")
    print("t_in", x in t, y in t)
    print("t_index", t.index(x))
    print("t_count", t.count(x))
    print("t_eq", t == (Named("a"), "a"), t == ("a", Named("a")))
    print("t_add", len(t + t))
    p: tuple[Named | str, int] = (Named("a"), 1)
    print("p_eq", p == (Named("a"), 1), p == (Named("b"), 1))
    print("p_in", p in [p], (Named("b"), 1) in [p])
    e: dict[str, Named | str] = {"k": Named("a"), "m": "a"}
    print("e_get", e["k"] == x, e.get("z") == x, e.get("k") == x)
    print("e_values", x in e.values(), len(list(e.values())))
    print("e_eq", e == {"m": "a", "k": Named("a")}, e == {"k": Named("a")})
    print("e_items", [k for k, v in e.items() if v == x])
    print("e_pop", e.pop("k") == x, len(e))
    print("e_setdefault", e.setdefault("q", x) == x)
    e.update({"n": Named("b")})
    print("e_update", len(e))
    e = {"k": Named("a"), "m": "a"}
    print("e_or", len(e | {"n": Named("b")}))
    q_dq: deque[Named | str] = deque([Named("a"), "a"])
    print("dq", x in q_dq, y in q_dq, q_dq.count(x))


def lists_of_numbers_and_lists() -> None:
    xs: list[int | list[int]] = [1, [1]]
    x: int | list[int] = 1
    y: int | list[int] = [2]
    print("in", x in xs, y in xs)
    print("not_in", y not in xs)
    print("index", xs.index(x))
    print("count", xs.count(x), xs.count(y))
    xs.remove(x)
    print("remove", len(xs))
    xs = [1, [1]]
    xs.append(x)
    print("append", len(xs))
    xs = [1, [1]]
    xs.insert(0, x)
    print("insert", len(xs))
    xs = [1, [1]]
    xs.extend([[2]])
    print("extend", len(xs))
    xs = [1, [1]]
    xs.pop(0)
    print("pop", x in xs, len(xs))
    xs = [1, [1]]
    xs.reverse()
    print("reverse", xs.index(x))
    xs = [1, [1]]
    print("slice", len(xs[1:]), xs[0:1] == xs[:1])
    print("add", len(xs + [[2]]))
    print("mul", len(xs * 2))
    print("eq", xs == [1, [1]], xs == [[1], 1], xs != xs)
    print("item_eq", x == y, x != y, x == 1)
    print("copy", xs.copy() == xs, list(xs) == xs)
    print("comp", len([z for z in xs if z == x]))
    print("any", any(z == x for z in xs))
    print("enum", [i for i, z in enumerate(xs) if z == x])
    print("zip", [z == w for z, w in zip(xs, xs)])
    print("rev", [z == x for z in reversed(xs)])
    print("isinst", [isinstance(z, int) for z in xs])
    print("is_none", [z is None for z in xs])
    print("is", x is x)
    print("truth", len([z for z in xs if z]))
    xs[1] = x
    print("setitem", xs.count(x))
    xs = [1, [1]]
    del xs[0]
    print("delitem", len(xs))
    xs = [1, [1]]
    xs += [[2]]
    print("aug", len(xs))
    xs = [1, [1]]
    xs.clear()
    print("clear", len(xs))
    t: tuple[int | list[int], ...] = (1, [1])
    print("t_in", x in t, y in t)
    print("t_index", t.index(x))
    print("t_count", t.count(x))
    print("t_eq", t == (1, [1]), t == ([1], 1))
    print("t_add", len(t + t))
    p: tuple[int | list[int], int] = (1, 1)
    print("p_eq", p == (1, 1), p == ([2], 1))
    print("p_in", p in [p], ([2], 1) in [p])
    e: dict[str, int | list[int]] = {"k": 1, "m": [1]}
    print("e_get", e["k"] == x, e.get("z") == x, e.get("k") == x)
    print("e_values", x in e.values(), len(list(e.values())))
    print("e_eq", e == {"m": [1], "k": 1}, e == {"k": 1})
    print("e_items", [k for k, v in e.items() if v == x])
    print("e_pop", e.pop("k") == x, len(e))
    print("e_setdefault", e.setdefault("q", x) == x)
    e.update({"n": [2]})
    print("e_update", len(e))
    e = {"k": 1, "m": [1]}
    print("e_or", len(e | {"n": [2]}))
    q_dq: deque[int | list[int]] = deque([1, [1]])
    print("dq", x in q_dq, y in q_dq, q_dq.count(x))


def lists_of_functions_and_numbers() -> None:
    xs: list[Callable[[], int] | int] = [one, 1]
    x: Callable[[], int] | int = one
    y: Callable[[], int] | int = two
    print("in", x in xs, y in xs)
    print("not_in", y not in xs)
    print("index", xs.index(x))
    print("count", xs.count(x), xs.count(y))
    xs.remove(x)
    print("remove", len(xs))
    xs = [one, 1]
    xs.append(x)
    print("append", len(xs))
    xs = [one, 1]
    xs.insert(0, x)
    print("insert", len(xs))
    xs = [one, 1]
    xs.extend([two])
    print("extend", len(xs))
    xs = [one, 1]
    xs.pop(0)
    print("pop", x in xs, len(xs))
    xs = [one, 1]
    xs.reverse()
    print("reverse", xs.index(x))
    xs = [one, 1]
    print("slice", len(xs[1:]), xs[0:1] == xs[:1])
    print("add", len(xs + [two]))
    print("mul", len(xs * 2))
    print("eq", xs == [one, 1], xs == [1, one], xs != xs)
    print("item_eq", x == y, x != y, x == one)
    print("copy", xs.copy() == xs, list(xs) == xs)
    print("comp", len([z for z in xs if z == x]))
    print("any", any(z == x for z in xs))
    print("enum", [i for i, z in enumerate(xs) if z == x])
    print("zip", [z == w for z, w in zip(xs, xs)])
    print("rev", [z == x for z in reversed(xs)])
    print("isinst", [isinstance(z, int) for z in xs])
    print("is_none", [z is None for z in xs])
    print("is", x is x)
    print("truth", len([z for z in xs if z]))
    xs[1] = x
    print("setitem", xs.count(x))
    xs = [one, 1]
    del xs[0]
    print("delitem", len(xs))
    xs = [one, 1]
    xs += [two]
    print("aug", len(xs))
    xs = [one, 1]
    xs.clear()
    print("clear", len(xs))
    t: tuple[Callable[[], int] | int, ...] = (one, 1)
    print("t_in", x in t, y in t)
    print("t_index", t.index(x))
    print("t_count", t.count(x))
    print("t_eq", t == (one, 1), t == (1, one))
    print("t_add", len(t + t))
    p: tuple[Callable[[], int] | int, int] = (one, 1)
    print("p_in", p in [p], (two, 1) in [p])
    e: dict[str, Callable[[], int] | int] = {"k": one, "m": 1}
    print("e_get", e["k"] == x, e.get("z") == x, e.get("k") == x)
    print("e_values", x in e.values(), len(list(e.values())))
    print("e_eq", e == {"m": 1, "k": one}, e == {"k": one})
    print("e_items", [k for k, v in e.items() if v == x])
    print("e_pop", e.pop("k") == x, len(e))
    print("e_setdefault", e.setdefault("q", x) == x)
    e.update({"n": two})
    print("e_update", len(e))
    e = {"k": one, "m": 1}
    print("e_or", len(e | {"n": two}))
    q_dq: deque[Callable[[], int] | int] = deque([one, 1])
    print("dq", x in q_dq, y in q_dq, q_dq.count(x))


def keys_of_numbers_and_texts() -> None:
    s: set[int | str] = {1, "a"}
    x: int | str = 1
    y: int | str = 2
    print("s_in", x in s, y in s)
    s.add(x)
    s.add(y)
    print("s_add", len(s))
    s = {1, "a"}
    s.discard(x)
    print("s_discard", len(s))
    s = {1, "a"}
    s.remove(x)
    print("s_remove", len(s))
    s = {1, "a"}
    print("s_eq", s == {"a", 1}, s == {1})
    r: set[int | str] = {"a"}
    print("s_or", len(s | r), len(s & r), len(s - r), len(s ^ r))
    print("s_le", r <= s, s <= r, r < s, s.isdisjoint(r), r.issubset(s), s.issuperset(r))
    xs: list[int | str] = [1, "a"]
    print("s_of_list", len(set(xs)), len(set(xs + xs)))
    print("s_comp", len({z for z in xs}))
    print("s_frozen", frozenset(s) == s, len(frozenset(s)))
    print("s_key", len({frozenset(s): 1, frozenset(s): 2}))
    print("s_iter", len([z for z in s if z == x]))
    print("s_copy", s.copy() == s)
    s |= r
    print("s_ior", len(s))
    d: dict[int | str, int] = {1: 1, "a": 2}
    print("d_get", d[x], d.get(x), d.get(y), d.get(y, 0))
    print("d_in", x in d, y in d)
    d[x] = 5
    d[y] = 6
    print("d_set", len(d), d[x])
    d = {1: 1, "a": 2}
    del d[x]
    print("d_del", len(d))
    d = {1: 1, "a": 2}
    print("d_pop", d.pop(x), d.pop(y, 0), len(d))
    print("d_setdefault", d.setdefault(y, 7), len(d))
    print("d_eq", d == {"a": 2, 1: 1}, d == {1: 1})
    print("d_keys", x in d.keys(), len(d.keys()), d.keys() == {1, "a"}, len(list(d)))
    print("d_items", [v for k, v in d.items() if k == x], sum(d.values()))
    d.update({2: 3})
    print("d_update", len(d))
    d = {1: 1, "a": 2}
    print("d_or", len(d | {2: 3}))
    print("d_comp", len({z: 1 for z in xs}))
    d[x] += 5
    print("d_aug", d[x])
    q_p_key: dict[tuple[int | str, int], int] = {(x, 1): 4}
    print("p_key", q_p_key[(x, 1)], (y, 1) in q_p_key)
    q_p_set: set[tuple[int | str, int]] = {(x, 1), (y, 1), (x, 1)}
    print("p_set", len(q_p_set), (x, 1) in q_p_set)
    t: tuple[int | str, ...] = (1, "a")
    q_t_key: dict[tuple[int | str, ...], int] = {t: 4}
    print("t_key", q_t_key[t], (1,) in q_t_key)
    print("hash", hash(x) == hash(x))


def keys_of_frozen_dataclasses() -> None:
    s: set[Spot] = {Spot(1, 0.5), Spot(2, 0.5)}
    x: Spot = Spot(1, 0.5)
    y: Spot = Spot(1, 1.5)
    print("s_in", x in s, y in s)
    s.add(x)
    s.add(y)
    print("s_add", len(s))
    s = {Spot(1, 0.5), Spot(2, 0.5)}
    s.discard(x)
    print("s_discard", len(s))
    s = {Spot(1, 0.5), Spot(2, 0.5)}
    s.remove(x)
    print("s_remove", len(s))
    s = {Spot(1, 0.5), Spot(2, 0.5)}
    print("s_eq", s == {Spot(2, 0.5), Spot(1, 0.5)}, s == {Spot(1, 0.5)})
    r: set[Spot] = {Spot(2, 0.5)}
    print("s_or", len(s | r), len(s & r), len(s - r), len(s ^ r))
    print("s_le", r <= s, s <= r, r < s, s.isdisjoint(r), r.issubset(s), s.issuperset(r))
    xs: list[Spot] = [Spot(1, 0.5), Spot(2, 0.5)]
    print("s_of_list", len(set(xs)), len(set(xs + xs)))
    print("s_comp", len({z for z in xs}))
    print("s_frozen", frozenset(s) == s, len(frozenset(s)))
    print("s_key", len({frozenset(s): 1, frozenset(s): 2}))
    print("s_iter", len([z for z in s if z == x]))
    print("s_copy", s.copy() == s)
    s |= r
    print("s_ior", len(s))
    d: dict[Spot, int] = {Spot(1, 0.5): 1, Spot(2, 0.5): 2}
    print("d_get", d[x], d.get(x), d.get(y), d.get(y, 0))
    print("d_in", x in d, y in d)
    d[x] = 5
    d[y] = 6
    print("d_set", len(d), d[x])
    d = {Spot(1, 0.5): 1, Spot(2, 0.5): 2}
    del d[x]
    print("d_del", len(d))
    d = {Spot(1, 0.5): 1, Spot(2, 0.5): 2}
    print("d_pop", d.pop(x), d.pop(y, 0), len(d))
    print("d_setdefault", d.setdefault(y, 7), len(d))
    print("d_eq", d == {Spot(2, 0.5): 2, Spot(1, 0.5): 1}, d == {Spot(1, 0.5): 1})
    print("d_keys", x in d.keys(), len(d.keys()), d.keys() == {Spot(1, 0.5), Spot(2, 0.5)}, len(list(d)))
    print("d_items", [v for k, v in d.items() if k == x], sum(d.values()))
    d.update({Spot(1, 1.5): 3})
    print("d_update", len(d))
    d = {Spot(1, 0.5): 1, Spot(2, 0.5): 2}
    print("d_or", len(d | {Spot(1, 1.5): 3}))
    print("d_comp", len({z: 1 for z in xs}))
    d[x] += 5
    print("d_aug", d[x])
    q_p_key: dict[tuple[Spot, int], int] = {(x, 1): 4}
    print("p_key", q_p_key[(x, 1)], (y, 1) in q_p_key)
    q_p_set: set[tuple[Spot, int]] = {(x, 1), (y, 1), (x, 1)}
    print("p_set", len(q_p_set), (x, 1) in q_p_set)
    t: tuple[Spot, ...] = (Spot(1, 0.5), Spot(2, 0.5))
    q_t_key: dict[tuple[Spot, ...], int] = {t: 4}
    print("t_key", q_t_key[t], (Spot(1, 0.5),) in q_t_key)
    print("hash", hash(x) == hash(x))


def keys_of_optional_floats() -> None:
    s: set[float | None] = {0.5, None}
    x: float | None = 0.5
    y: float | None = 1.5
    print("s_in", x in s, y in s)
    s.add(x)
    s.add(y)
    print("s_add", len(s))
    s = {0.5, None}
    s.discard(x)
    print("s_discard", len(s))
    s = {0.5, None}
    s.remove(x)
    print("s_remove", len(s))
    s = {0.5, None}
    print("s_eq", s == {None, 0.5}, s == {0.5})
    r: set[float | None] = {None}
    print("s_or", len(s | r), len(s & r), len(s - r), len(s ^ r))
    print("s_le", r <= s, s <= r, r < s, s.isdisjoint(r), r.issubset(s), s.issuperset(r))
    xs: list[float | None] = [0.5, None]
    print("s_of_list", len(set(xs)), len(set(xs + xs)))
    print("s_comp", len({z for z in xs}))
    print("s_frozen", frozenset(s) == s, len(frozenset(s)))
    print("s_key", len({frozenset(s): 1, frozenset(s): 2}))
    print("s_iter", len([z for z in s if z == x]))
    print("s_copy", s.copy() == s)
    s |= r
    print("s_ior", len(s))
    d: dict[float | None, int] = {0.5: 1, None: 2}
    print("d_get", d[x], d.get(x), d.get(y), d.get(y, 0))
    print("d_in", x in d, y in d)
    d[x] = 5
    d[y] = 6
    print("d_set", len(d), d[x])
    d = {0.5: 1, None: 2}
    del d[x]
    print("d_del", len(d))
    d = {0.5: 1, None: 2}
    print("d_pop", d.pop(x), d.pop(y, 0), len(d))
    print("d_setdefault", d.setdefault(y, 7), len(d))
    print("d_eq", d == {None: 2, 0.5: 1}, d == {0.5: 1})
    print("d_keys", x in d.keys(), len(d.keys()), d.keys() == {0.5, None}, len(list(d)))
    print("d_items", [v for k, v in d.items() if k == x], sum(d.values()))
    d.update({1.5: 3})
    print("d_update", len(d))
    d = {0.5: 1, None: 2}
    print("d_or", len(d | {1.5: 3}))
    print("d_comp", len({z: 1 for z in xs}))
    d[x] += 5
    print("d_aug", d[x])
    q_p_key: dict[tuple[float | None, int], int] = {(x, 1): 4}
    print("p_key", q_p_key[(x, 1)], (y, 1) in q_p_key)
    q_p_set: set[tuple[float | None, int]] = {(x, 1), (y, 1), (x, 1)}
    print("p_set", len(q_p_set), (x, 1) in q_p_set)
    t: tuple[float | None, ...] = (0.5, None)
    q_t_key: dict[tuple[float | None, ...], int] = {t: 4}
    print("t_key", q_t_key[t], (0.5,) in q_t_key)
    print("hash", hash(x) == hash(x))


def main() -> None:
    lists_of_numbers_and_texts()
    lists_of_instances_and_texts()
    lists_of_numbers_and_lists()
    lists_of_functions_and_numbers()
    keys_of_numbers_and_texts()
    keys_of_frozen_dataclasses()
    keys_of_optional_floats()


main()
