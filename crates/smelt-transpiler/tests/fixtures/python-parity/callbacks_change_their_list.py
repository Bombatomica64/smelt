"""Callbacks and conversions that change the list they are read from."""

from functools import reduce


class Key:
    def __init__(self, n: int, home: list["Key"]) -> None:
        self.n = n
        self.home = home

    def __str__(self) -> str:
        self.home.pop()
        return "k" + str(self.n)


def keys() -> list[Key]:
    home: list[Key] = []
    for n in range(1, 4):
        home.append(Key(n, home))
    return home


def for_append() -> str:
    xs = [1, 2]
    out = ""
    for x in xs:
        out += str(x)
        if len(xs) < 5:
            xs.append(x + 5)
    return out


def for_pop() -> str:
    xs = [1, 2, 3, 4]
    out = ""
    for x in xs:
        out += str(x)
        xs.pop(0)
    return out


def for_enumerate() -> str:
    xs = [1, 2, 3, 4]
    out = ""
    for i, x in enumerate(xs):
        out += str(i) + str(x)
        xs.pop()
    return out


comprehension_xs = [1, 2, 3, 4]


def comprehension_cut(x: int) -> int:
    comprehension_xs.pop()
    return x


def comprehension() -> str:
    return str([comprehension_cut(x) for x in comprehension_xs]) + str(comprehension_xs)


comprehension_if_xs = [1, 2, 3, 4]


def comprehension_if_cut(x: int) -> bool:
    comprehension_if_xs.pop()
    return x > 0


def comprehension_if() -> str:
    return str([x for x in comprehension_if_xs if comprehension_if_cut(x)]) + str(comprehension_if_xs)


generator_sum_xs = [1, 2, 3, 4]


def generator_sum_cut(x: int) -> int:
    generator_sum_xs.pop()
    return x


def generator_sum() -> str:
    return str(sum(generator_sum_cut(x) for x in generator_sum_xs)) + str(generator_sum_xs)


mapped_xs = [1, 2, 3, 4]


def mapped_cut(x: int) -> int:
    mapped_xs.pop()
    return x


def mapped() -> str:
    return str(list(map(mapped_cut, mapped_xs))) + str(mapped_xs)


filtered_xs = [1, 2]


def filtered_grow(x: int) -> bool:
    if len(filtered_xs) < 5:
        filtered_xs.append(x + 5)
    return True


def filtered() -> str:
    return str(list(filter(filtered_grow, filtered_xs))) + str(filtered_xs)


sorted_key_xs = [3, 1, 2]


def sorted_key_cut(x: int) -> int:
    sorted_key_xs.pop()
    return x


def sorted_key() -> str:
    return str(sorted(sorted_key_xs, key=sorted_key_cut)) + str(sorted_key_xs)


sort_reads_xs = [3, 1, 2]


def sort_reads_size(x: int) -> int:
    return x + len(sort_reads_xs)


def sort_reads() -> str:
    sort_reads_xs.sort(key=sort_reads_size)
    return str(sort_reads_xs)


sort_writes_xs = [3, 1, 2]


def sort_writes_grow(x: int) -> int:
    sort_writes_xs.append(9)
    return x


def sort_writes() -> str:
    try:
        sort_writes_xs.sort(key=sort_writes_grow)
    except ValueError as error:
        return str(error) + str(sort_writes_xs)
    return "no error" + str(sort_writes_xs)


max_key_xs = [1, 2, 3, 4]


def max_key_cut(x: int) -> int:
    max_key_xs.pop()
    return x


def max_key() -> str:
    return str(max(max_key_xs, key=max_key_cut)) + str(max_key_xs)


min_key_xs = [4, 5]


def min_key_grow(x: int) -> int:
    if len(min_key_xs) < 4:
        min_key_xs.append(1)
    return x


def min_key() -> str:
    return str(min(min_key_xs, key=min_key_grow)) + str(min_key_xs)


reduced_xs = [1, 2, 3, 4]


def reduced_add(a: int, x: int) -> int:
    reduced_xs.pop()
    return a + x


def reduced() -> str:
    return str(reduce(reduced_add, reduced_xs, 0)) + str(reduced_xs)


any_of_xs = [1, 2, 3, 4]


def any_of_cut(x: int) -> bool:
    any_of_xs.pop()
    return x > 9


def any_of() -> str:
    return str(any(any_of_cut(x) for x in any_of_xs)) + str(any_of_xs)


def text() -> str:
    home = keys()
    return str(home[0]) + str(len(home))


def fstring() -> str:
    home = keys()
    return f"{home[1]}" + str(len(home))


def dict_store() -> str:
    d = {"a": 1, "b": 2}
    out = ""
    for k in d:
        out += k + str(d[k])
        d["b"] = 7
    return out


dict_comprehension_xs = [1, 2, 3, 4]


def dict_comprehension_cut(x: int) -> int:
    dict_comprehension_xs.pop()
    return x


def dict_comprehension() -> str:
    return str({x: dict_comprehension_cut(x) for x in dict_comprehension_xs}) + str(dict_comprehension_xs)


def for_enumerate_pair() -> str:
    xs = ["a", "b"]
    out = ""
    for pair in enumerate(xs):
        out += str(pair[0]) + pair[1]
        if len(xs) < 4:
            xs.append("c")
    return out


def for_zip() -> str:
    xs = [1, 2, 3]
    ys = ["a", "b"]
    out = ""
    for x, y in zip(xs, ys):
        out += str(x) + y
        if len(ys) < 4:
            ys.append("z")
    return out


def enumerated_comprehension() -> str:
    xs = [5, 6]
    return str([(i, a, b) for i, (a, b) in enumerate(zip(xs, xs)) if len(xs) > 4 or xs.append(i) is None])


def main() -> None:
    print("for_append", for_append())
    print("for_pop", for_pop())
    print("for_enumerate", for_enumerate())
    print("for_enumerate_pair", for_enumerate_pair())
    print("for_zip", for_zip())
    print("enumerated_comprehension", enumerated_comprehension())
    print("comprehension", comprehension())
    print("comprehension_if", comprehension_if())
    print("generator_sum", generator_sum())
    print("mapped", mapped())
    print("filtered", filtered())
    print("sorted_key", sorted_key())
    print("sort_reads", sort_reads())
    print("sort_writes", sort_writes())
    print("max_key", max_key())
    print("min_key", min_key())
    print("reduced", reduced())
    print("any_of", any_of())
    print("text", text())
    print("fstring", fstring())
    print("dict_store", dict_store())
    print("dict_comprehension", dict_comprehension())


main()
