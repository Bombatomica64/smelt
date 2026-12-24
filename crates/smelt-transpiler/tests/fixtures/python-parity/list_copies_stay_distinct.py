"""A list handed on is the same list; a copy the source makes is another one."""


def same(xs: list[int]) -> list[int]:
    alias = xs
    return alias


def sliced(xs: list[int]) -> list[int]:
    copy = xs[:]
    return copy


def listed(xs: list[int]) -> list[int]:
    copy = list(xs)
    return copy


def copied(xs: list[int]) -> list[int]:
    copy = xs.copy()
    return copy


def chosen(flag: bool, xs: list[int]) -> list[int]:
    picked = xs if flag else xs[:]
    return picked


def describe(name: str, original: list[int], result: list[int]) -> None:
    result.append(9)
    original.append(8)
    print(name, original is result, original, result)


a = [1, 2]
describe("alias", a, same(a))
b = [1, 2]
describe("slice", b, sliced(b))
c = [1, 2]
describe("list", c, listed(c))
d = [1, 2]
describe("copy", d, copied(d))
e = [1, 2]
describe("chosen itself", e, chosen(True, e))
f = [1, 2]
describe("chosen copy", f, chosen(False, f))
