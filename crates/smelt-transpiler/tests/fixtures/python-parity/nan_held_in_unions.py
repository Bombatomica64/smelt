"""One `nan` equals itself as an item of a container, and nothing when compared alone."""

NAN = float("nan")


def alone(a: float | str, b: float | str) -> bool:
    return a == b


def maybe(a: float | str | None, b: float | str | None) -> tuple[bool, bool]:
    return a == b, a != b


def beside_ints(a: list[float | str], b: list[float]) -> bool:
    return a == b


def listed(a: float | list[float], b: float | list[float]) -> bool:
    return a == b


def main() -> None:
    u: list[float | str] = [NAN, "a"]
    w: list[float | str] = [NAN, "a"]
    print(u == w, u == u, u != w, u[0] == w[0], u[0] != w[0], u[1] == w[1])
    print(NAN in u, u.index(NAN), u.count(NAN))
    s: set[float | str] = {NAN, "a"}
    t: set[float | str] = {"a", NAN}
    print(s == t, s <= t, NAN in s, len(s | t), len(s - t))
    m: dict[str, float | str] = {"k": NAN}
    n: dict[str, float | str] = {"k": NAN}
    print(m == n, m == {"k": 1.5}, m.items() == n.items())
    numbered: dict[int, float | str] = {1: NAN}
    print(numbered == {1: NAN}, numbered == {1: "a"})
    pair: tuple[float | str, int] = (NAN, 1)
    print(pair == (NAN, 1), pair == (NAN, 2), (u, 1) == (w, 1), [u] == [w])
    print(alone(NAN, NAN), alone(1.5, 1.5), alone("a", "a"), alone(1.5, "a"))
    print(maybe(NAN, NAN), maybe(None, None), maybe(NAN, None), maybe(2.0, 2.0))
    print(beside_ints([NAN, 1.0], [NAN, 1.0]), beside_ints([NAN], [1.0]))
    print(listed([NAN], [NAN]), listed(NAN, NAN), listed([1.0], [1.0]))
    nested: list[list[float] | str] = [[NAN], "a"]
    print(nested == [[NAN], "a"], nested[0] == [NAN], nested[0] == nested[1])


main()
