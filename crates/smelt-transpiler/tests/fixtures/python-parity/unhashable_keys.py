from collections.abc import Callable
from dataclasses import dataclass
from typing import Any


@dataclass
class Point:
    x: int


def tried(name: str, run: Callable[[], object]) -> None:
    try:
        run()
        print(name, "no error")
    except (TypeError, KeyError) as error:
        print(name, error)


def store(d: dict[Any, int], k: Any) -> None:
    d[k] = 1


def read(d: dict[Any, int], k: Any) -> int:
    return d[k]


def got(d: dict[Any, int], k: Any) -> int | None:
    return d.get(k)


def inside(d: dict[Any, int], k: Any) -> bool:
    return k in d


def removed(d: dict[Any, int], k: Any) -> None:
    del d[k]


def popped(d: dict[Any, int], k: Any) -> int:
    return d.pop(k)


def defaulted(d: dict[Any, int], k: Any) -> int:
    return d.setdefault(k, 1)


def added(s: set[Any], k: Any) -> None:
    s.add(k)


def dropped(s: set[Any], k: Any) -> None:
    s.discard(k)


def taken(s: set[Any], k: Any) -> None:
    s.remove(k)


def member(s: set[Any], k: Any) -> bool:
    return k in s


def made(k: Any) -> set[Any]:
    return {k}


def built(k: Any) -> dict[Any, int]:
    return {k: 1}


def of_list(k: Any) -> set[Any]:
    items: list[Any] = [k]
    return set(items)


def hashed(k: Any) -> int:
    return hash(k)


def any_store(d: Any, k: Any) -> None:
    d[k] = 1


def any_read(d: Any, k: Any) -> Any:
    return d[k]


def any_get(d: Any, k: Any) -> Any:
    return d.get(k)


def any_in(d: Any, k: Any) -> bool:
    return k in d


def any_add(d: Any, k: Any) -> None:
    d.add(k)


def any_pop(d: Any, k: Any) -> Any:
    return d.pop(k)


def pair_key(d: dict[tuple[str, Any], int], k: Any) -> None:
    d["a", k] = 1


def pair_member(s: set[tuple[str, Any]], k: Any) -> None:
    s.add(("a", k))


def pair_read(d: dict[tuple[str, Any], int], k: Any) -> int | None:
    return d.get(("a", k))


def named(d: dict[str, int], k: Any) -> bool:
    return k in d


def numbered(s: set[int], k: Any) -> bool:
    return k in s


def joined(s: Any, k: Any) -> Any:
    return s.union([k])


def typed_key(d: dict[Point, int]) -> None:
    d[Point(1)] = 1


def typed_member(s: set[Point]) -> None:
    s.add(Point(1))


def typed_pair(d: dict[tuple[int, Point], int]) -> None:
    d[1, Point(1)] = 1


def asked(key: Any) -> None:
    d: dict[Any, int] = {1: 1}
    s: set[Any] = {1}
    tried("store", lambda: store(d, key))
    tried("read", lambda: read(d, key))
    tried("got", lambda: got(d, key))
    tried("inside", lambda: inside(d, key))
    tried("removed", lambda: removed(d, key))
    tried("popped", lambda: popped(d, key))
    tried("defaulted", lambda: defaulted(d, key))
    tried("added", lambda: added(s, key))
    tried("dropped", lambda: dropped(s, key))
    tried("taken", lambda: taken(s, key))
    tried("member", lambda: member(s, key))
    tried("made", lambda: made(key))
    tried("built", lambda: built(key))
    tried("of_list", lambda: of_list(key))
    tried("hashed", lambda: hashed(key))
    tried("any store", lambda: any_store(d, key))
    tried("any read", lambda: any_read(d, key))
    tried("any get", lambda: any_get(d, key))
    tried("any in dict", lambda: any_in(d, key))
    tried("any in set", lambda: any_in(s, key))
    tried("any add", lambda: any_add(s, key))
    tried("any pop", lambda: any_pop(d, key))
    pairs: dict[tuple[str, Any], int] = {}
    tried("pair key", lambda: pair_key(pairs, key))
    tried("pair read", lambda: pair_read(pairs, key))
    tried("pair member", lambda: pair_member(set(), key))
    tried("named", lambda: named({"a": 1}, key))
    tried("numbered", lambda: numbered({1}, key))
    tried("any named", lambda: any_get({"a": 1}, key))
    tried("any numbered", lambda: any_in({1}, key))
    tried("joined", lambda: joined({1}, key))


keys: list[Any] = [[1], {2: 3}, (1, [2]), Point(1), ((1, {}), 2)]
for key in keys:
    asked(key)
tried("typed key", lambda: typed_key({}))
tried("typed member", lambda: typed_member(set()))
tried("typed pair", lambda: typed_pair({}))
