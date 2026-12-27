"""Generic functions over the mappings of `collections`."""

from collections import Counter, OrderedDict, defaultdict


def first_key[K, V](d: OrderedDict[K, V]) -> K:
    for k in d:
        return k
    raise ValueError("empty")


def rotate[K, V](d: OrderedDict[K, V], key: K) -> OrderedDict[K, V]:
    d.move_to_end(key)
    return d


def add[K](d: defaultdict[K, int], key: K) -> int:
    d[key] += 1
    return d[key]


def grouped[K, V](d: defaultdict[K, list[V]], key: K, value: V) -> list[V]:
    d[key].append(value)
    return d[key]


def most[K](c: Counter[K]) -> K:
    return c.most_common(1)[0][0]


o: OrderedDict[str, str] = OrderedDict()
o["a"] = "x"
o["b"] = "y"
print(first_key(o), list(rotate(o, "a")), first_key(o))
n: defaultdict[str, int] = defaultdict(int)
print(add(n, "k"), add(n, "k"), n["k"], len(n))
g: defaultdict[int, list[str]] = defaultdict(list)
print(grouped(g, 1, "a"), grouped(g, 1, "b"), g[1], g[2])
print(most(Counter("aab")))
