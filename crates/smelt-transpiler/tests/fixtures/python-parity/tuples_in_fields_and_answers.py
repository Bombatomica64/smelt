from dataclasses import dataclass, field
from typing import Any, Optional, Union
def f(*xs: int) -> tuple[int, ...]:
    return xs
t = f(1, 2, 3)
e = f()
@dataclass
class P:
    a: tuple[int, ...]
    b: Any = None
    c: dict[str, Any] = field(default_factory=dict)
p = P(e or t, e or t, {"z": t})
print(p.a, p.b, p.c)
p.b = t
p.c["w"] = t
p.a = t if p.b else e
print(p)
class Q:
    def __init__(self, x: tuple[int, ...]):
        self.x = x
    def m(self, *a: Any, **k: Any) -> Any:
        return a if a else k
q = Q(e or t)
print(q.x, q.m(t), q.m(z=t), q.m(1, 2))
def opt(x: Optional[tuple[int, ...]] = None) -> Any:
    return x or t
print(opt(), opt(e), opt(f(9)))
def u(x: Union[int, tuple[int, ...]]) -> Any:
    return x
print(u(t), u(3))
print(u(e or t))
def ident(x: Any) -> Any:
    return x
print(ident(t), ident(e or t), ident([t]), ident({"a": t}), ident((t, 2)))
def raises() -> None:
    raise ValueError(t, 1)
try:
    raises()
except ValueError as x:
    print(x.args, x)
def star(*a: Any) -> Any:
    return a
print(star(*(e or t)), star(*[t, e]), star(e or t))
print(list(zip([t], [e])), list(enumerate([t])), list(map(lambda i: t, range(2))))
print(tuple([t, e]), list((t, e)), [*[t], *[e]], {**{"a": t}, "b": e})
print((e or t)[0], len(e or t), (e or t)[1:], (e or t) + (4,), (e or t) * 2, sum(e or t))
