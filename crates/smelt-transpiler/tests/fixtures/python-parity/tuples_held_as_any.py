from typing import Any, Callable, Iterator
def f(*xs: int) -> tuple[int, ...]:
    return xs
t = f(1, 2, 3)
e = f()
def show(*args: Any, **kw: Any) -> None:
    print(args, kw)
print(e or t, t and e, t or e, (t if len(t) > 1 else e))
r1 = e or t
r2 = t if t else e
print(r1, r2, r1 == t, hash(r1) == hash(t))
print([t, e], {"a": t}, (t, 1), [t][0], {t, })
show(z=t)
show(t, *[t], **{"q": t})
g = lambda: t
print(g(), (lambda x: x)(t))
def h(c: bool) -> tuple[int, ...]:
    return t if c else e
print(h(True), h(False))
def gen() -> Iterator[tuple[int, ...]]:
    yield t
    yield e
print(list(gen()))
print([x for x in [t, e]], [t for _ in range(2)], {k: t for k in "ab"})
a, b = t, e
print(a, b)
v: Any = {"k": t}
print(v, str(t), repr([t]), "%s" % (t,), "{}".format(t))
print(max(t, e), min([t, e]), sorted([t, e]))
z: Any = [t] if t else None
print(z)
m = {"a": t}
print(m.get("a"), m.get("b", e), m.setdefault("c", t), m.pop("a"))
print(dict(z=t), dict(z=t, y=e))
q = [e]
q.append(t)
q.insert(0, t)
q += [t]
print(q, t in q, q.index(t), q.count(t))
print(type(e or t).__name__, isinstance(e or t, tuple), isinstance(e or t, list))
print(str(e or t), f"{e or t}", repr(e or t), (e or t) == t, (e or t) == [1, 2, 3])
