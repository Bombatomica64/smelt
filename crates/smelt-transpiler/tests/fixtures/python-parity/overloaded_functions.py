from typing import Callable, Literal, Sequence, overload


# ov1
@overload
def load(path: str, mode: Literal["text"] = "text") -> str: ...
@overload
def load(path: str, mode: Literal["size"]) -> int: ...
def load(path: str, mode: str = "text") -> str | int:
    if mode == "size":
        return len(path)
    return path.upper()


@overload
def pick_ov1[T](xs: Sequence[T], at: int) -> T: ...
@overload
def pick_ov1[T](xs: Sequence[T], at: Callable[[T], bool]) -> list[T]: ...
def pick_ov1[T](xs: Sequence[T], at: int | Callable[[T], bool]) -> T | list[T]:
    if isinstance(at, int):
        return xs[at]
    return [x for x in xs if at(x)]


class Grid[T]:
    def __init__(self, rows: list[list[T]]) -> None:
        self.rows = rows

    @overload
    def cell(self, row: int) -> list[T]: ...

    @overload
    def cell(self, row: int, col: int) -> T: ...

    def cell(self, row: int, col: int | None = None) -> list[T] | T:
        if col is None:
            return self.rows[row]
        return self.rows[row][col]


@overload
def scale(x: float, by: float) -> float: ...
@overload
def scale(x: list[float], by: float) -> list[float]: ...
def scale(x: float | list[float], by: float) -> float | list[float]:
    if isinstance(x, list):
        return [n * by for n in x]
    return x * by


print(load("abc").lower(), load("abc", "size") + 1, load("x", mode="text"))
print(
    pick_ov1([1, 2, 3], 1) + 1,
    pick_ov1(["a", "b"], lambda s: s > "a"),
    pick_ov1((4, 5), 0) + 1,
)
g_ov1 = Grid([[1, 2], [3, 4]])
print(g_ov1.cell(0), g_ov1.cell(1, 0) + 1, g_ov1.cell(row=1, col=1) + 1)
print(scale(1.5, 2.0) + 1, scale([1.0, 2.0], 3.0)[1])


# ov2
def pick_ov2[T](xs: list[T], at: int | Callable[[T], bool]) -> list[T]:
    if isinstance(at, int):
        return [xs[at]]
    return [x for x in xs if at(x)]


print(pick_ov2([1, 2, 3], 1), pick_ov2([1, 2, 3], lambda n: n > 1))
print(pick_ov2(["a", "b"], lambda s: s > "a"), pick_ov2(["a", "b"], 0))


# ov3
def pick_ov3(xs: list[int], at: int | Callable[[int], bool]) -> list[int]:
    if isinstance(at, int):
        return [xs[at]]
    return [x for x in xs if at(x)]


print(pick_ov3([1, 2, 3], 1), pick_ov3([1, 2, 3], lambda n: n > 1))


# ovl gen
@overload
def g_ovl_gen[T](xs: list[T], d: None = None) -> T | None: ...
@overload
def g_ovl_gen[T](xs: list[T], d: T) -> T: ...
def g_ovl_gen[T](xs: list[T], d: T | None = None) -> T | None:
    return xs[0] if xs else d


e: list[int] = []
print(g_ovl_gen([1]), g_ovl_gen(e, 4) + 1)


# ovl method
class L[T]:
    def __init__(self, xs: list[T]) -> None:
        self.xs = xs

    @overload
    def at(self, i: int) -> T: ...

    @overload
    def at(self, i: str) -> str: ...

    def at(self, i: int | str) -> T | str:
        return self.xs[i] if isinstance(i, int) else i


l = L([1, 2])
print(l.at(0) + 1, l.at("q").upper())


# ovl mono
@overload
def f_ovl_mono(a: int) -> int: ...
@overload
def f_ovl_mono(a: str) -> str: ...
def f_ovl_mono(a: int | str) -> int | str:
    if isinstance(a, int):
        return a + 1
    return a + "!"


print(f_ovl_mono(1) + 1, f_ovl_mono("a").upper())


# pass body
@overload
def f_pass_body(a: int) -> int: ...
@overload
def f_pass_body(a: str) -> str: ...
def f_pass_body(a: int | str) -> int | str:
    return a


print(f_pass_body(1), f_pass_body("a"))


# b21 overload
@overload
def conv(x: int) -> str: ...
@overload
def conv(x: str) -> int: ...
def conv(x: int | str) -> int | str:
    return str(x) if isinstance(x, int) else len(x)


print(conv(3) + "!", conv("abc") + 1)


# b22 overload generic
@overload
def get[T](items: list[T], i: int) -> T: ...
@overload
def get[T](items: list[T], i: int, default: T) -> T: ...
def get[T](items: list[T], i: int, default: T | None = None) -> T | None:
    if i < len(items):
        return items[i]
    return default


print(get([1, 2], 0) + 1, get(["a"], 5, "z").upper())


@overload
def labelled(a: int) -> str: ...
@overload
def labelled(a: int, b: str) -> list[str]: ...
def labelled(a: int, b: str | None = None) -> str | list[str]:
    if b is None:
        return str(a)
    return [b] * a


print(labelled(3), labelled(2, "z"))
