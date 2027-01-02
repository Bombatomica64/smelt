from typing import Any


def g(k: int) -> dict[str, Any]:
    def done(why: str, more: dict[str, Any] | None = None) -> dict[str, Any]:
        return {"why": why, "more": more}

    if k > 3:
        return done("a")
    return done("b")


def scaled(k: int) -> str:
    def by(n: int, factor: float = 2.5, name: Any = "x", tag: str = "t", *, low: int = -1) -> str:
        return f"{n * factor} {name} {tag} {low}"

    def twice(n: int) -> str:
        return by(n) + by(n + 1, 3.5) if n > 1 else by(n, name=5)

    if k == 1:
        return by(1)
    elif k == 2:
        return by(2, tag="u") + twice(1)
    while k > 4:
        k -= 1
        if k == 5:
            return by(k)
    return by(3) + twice(3) + twice(0)


print(g(1), g(4))
print(scaled(1), scaled(2), scaled(3), scaled(9))
