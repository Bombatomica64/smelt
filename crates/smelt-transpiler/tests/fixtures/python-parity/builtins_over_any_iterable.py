from collections.abc import Iterable, Sequence


# bi all
def f_bi_all(xs: Iterable[int]) -> bool:
    return all(xs)


print(
    f_bi_all([3, 1, 2]),
    f_bi_all((3, 1, 2)),
    f_bi_all({3}),
    f_bi_all({4: "x"}),
    f_bi_all(range(1, 4)),
    f_bi_all((n for n in [2, 1])),
)


# bi any
def f_bi_any(xs: Iterable[int]) -> bool:
    return any((x > 2 for x in xs))


print(
    f_bi_any([3, 1, 2]),
    f_bi_any((3, 1, 2)),
    f_bi_any({3}),
    f_bi_any({4: "x"}),
    f_bi_any(range(1, 4)),
    f_bi_any((n for n in [2, 1])),
)


# bi dyn
def f_bi_dyn(xs: Sequence[object]) -> str:
    return str([x for x in xs])


print(f_bi_dyn([3, "a"]), f_bi_dyn((3, "a")), f_bi_dyn("ab"))


# bi enum
def f_bi_enum(xs: Iterable[int]) -> list[tuple[int, int]]:
    return [(i, x) for i, x in enumerate(xs, 1)]


print(
    f_bi_enum([3, 1, 2]),
    f_bi_enum((3, 1, 2)),
    f_bi_enum({3}),
    f_bi_enum({4: "x"}),
    f_bi_enum(range(1, 4)),
    f_bi_enum((n for n in [2, 1])),
)


# bi ext
def f_bi_ext(xs: Iterable[int]) -> list[int]:
    out = [0]
    out.extend(xs)
    return out


print(
    f_bi_ext([3, 1, 2]),
    f_bi_ext((3, 1, 2)),
    f_bi_ext({3}),
    f_bi_ext({4: "x"}),
    f_bi_ext(range(1, 4)),
    f_bi_ext((n for n in [2, 1])),
)


# bi idx
def f_bi_idx(xs: Sequence[int], i: int) -> int:
    return xs[i] + xs[-1]


print(f_bi_idx([3, 1, 2], 1), f_bi_idx((3, 1, 2), 1), f_bi_idx(range(1, 4), 1))


# bi in
def f_bi_in(xs: Sequence[int]) -> bool:
    return 3 in xs and xs.index(3) == 0 and (xs.count(3) == 1)


print(f_bi_in([3, 1, 2]), f_bi_in((3, 1, 2)), f_bi_in(range(1, 4)))


# bi list
def f_bi_list(xs: Iterable[int]) -> list[int]:
    return list(xs)


print(
    f_bi_list([3, 1, 2]),
    f_bi_list((3, 1, 2)),
    f_bi_list({3}),
    f_bi_list({4: "x"}),
    f_bi_list(range(1, 4)),
    f_bi_list((n for n in [2, 1])),
)


# bi map
def f_bi_map(xs: Iterable[int]) -> list[int]:
    return list(map(lambda n: n + 1, xs))


print(
    f_bi_map([3, 1, 2]),
    f_bi_map((3, 1, 2)),
    f_bi_map({3}),
    f_bi_map({4: "x"}),
    f_bi_map(range(1, 4)),
    f_bi_map((n for n in [2, 1])),
)


# bi max
def f_bi_max(xs: Iterable[int]) -> int:
    return max(xs, key=lambda n: -n)


print(
    f_bi_max([3, 1, 2]),
    f_bi_max((3, 1, 2)),
    f_bi_max({3}),
    f_bi_max({4: "x"}),
    f_bi_max(range(1, 4)),
    f_bi_max((n for n in [2, 1])),
)


# bi min
def f_bi_min(xs: Iterable[int]) -> int:
    return min(xs)


print(
    f_bi_min([3, 1, 2]),
    f_bi_min((3, 1, 2)),
    f_bi_min({3}),
    f_bi_min({4: "x"}),
    f_bi_min(range(1, 4)),
    f_bi_min((n for n in [2, 1])),
)


# bi mix
def f_bi_mix(xs: Sequence[int | str]) -> int:
    n = 0
    for x in xs:
        if isinstance(x, int):
            n += x
        else:
            n += len(x)
    return n


print(
    f_bi_mix([3, "a"]),
    f_bi_mix((3, "abc")),
    f_bi_mix("ab"),
    f_bi_mix([1, 2]),
    f_bi_mix((1, 2)),
)


# bi rev
def f_bi_rev(xs: Sequence[int]) -> list[int]:
    return list(reversed(xs))


print(f_bi_rev([3, 1, 2]), f_bi_rev((3, 1, 2)), f_bi_rev(range(1, 4)))


# bi set
def f_bi_set(xs: Iterable[int]) -> int:
    return len(set(xs))


print(
    f_bi_set([3, 1, 2]),
    f_bi_set((3, 1, 2)),
    f_bi_set({3}),
    f_bi_set({4: "x"}),
    f_bi_set(range(1, 4)),
    f_bi_set((n for n in [2, 1])),
)


# bi sorted
def f_bi_sorted(xs: Iterable[int]) -> list[int]:
    return sorted(xs)


print(
    f_bi_sorted([3, 1, 2]),
    f_bi_sorted((3, 1, 2)),
    f_bi_sorted({3}),
    f_bi_sorted({4: "x"}),
    f_bi_sorted(range(1, 4)),
    f_bi_sorted((n for n in [2, 1])),
)


# bi star
def f_bi_star(xs: Iterable[int]) -> list[int]:
    return [0, *xs]


print(
    f_bi_star([3, 1, 2]),
    f_bi_star((3, 1, 2)),
    f_bi_star({3}),
    f_bi_star({4: "x"}),
    f_bi_star(range(1, 4)),
    f_bi_star((n for n in [2, 1])),
)


# bi sum
def f_bi_sum(xs: Iterable[int]) -> int:
    return sum(xs)


print(
    f_bi_sum([3, 1, 2]),
    f_bi_sum((3, 1, 2)),
    f_bi_sum({3}),
    f_bi_sum({4: "x"}),
    f_bi_sum(range(1, 4)),
    f_bi_sum((n for n in [2, 1])),
)


# bi unp
def f_bi_unp(xs: Sequence[int]) -> int:
    a, *rest = xs
    return a + len(rest)


print(f_bi_unp([3, 1, 2]), f_bi_unp((3, 1, 2)), f_bi_unp(range(1, 4)))


# bi while
def f_bi_while(xs: Sequence[int]) -> int:
    i = 0
    t = 0
    while i < len(xs):
        t += xs[i]
        i += 1
    return t if xs else -1


print(f_bi_while([3, 1, 2]), f_bi_while((3, 1, 2)), f_bi_while(range(1, 4)))


# bi zip
def f_bi_zip(xs: Iterable[int]) -> list[tuple[int, int]]:
    return list(zip(xs, [7, 8]))


print(
    f_bi_zip([3, 1, 2]),
    f_bi_zip((3, 1, 2)),
    f_bi_zip({3}),
    f_bi_zip({4: "x"}),
    f_bi_zip(range(1, 4)),
    f_bi_zip((n for n in [2, 1])),
)
