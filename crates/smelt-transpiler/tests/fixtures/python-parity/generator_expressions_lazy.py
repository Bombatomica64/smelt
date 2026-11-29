"""Generator expressions are lazy generator objects, as in CPython."""

from itertools import accumulate, chain, count, groupby, islice


def evens_from(n: int) -> list[int]:
    return list(islice((x for x in count(n) if x % 2 == 0), 3))


def noisy(x: int) -> bool:
    print("filter", x)
    return x % 2 == 1


def interleaved() -> None:
    odds = (x * 10 for x in [1, 2, 3, 4, 5] if noisy(x))
    print("created")
    for value in odds:
        print("got", value)
        if value > 20:
            break
    print("rest", list(odds))


def next_twice() -> None:
    squares = (k * k for k in range(1, 100))
    print(next(squares), next(squares))
    print(next(squares))


def mutated_source() -> None:
    xs = [1, 2, 3]
    doubled = (x * 2 for x in xs)
    xs.append(4)
    print(list(doubled))


def captured_later() -> None:
    k = 1
    shifted = (x + k for x in [10, 20])
    k = 100
    print(list(shifted))


def adapters() -> None:
    print(list(chain((c.upper() for c in "ab"), (s for s in ["x", "y"]))))
    words = ["apple", "avocado", "banana", "blueberry", "cherry"]
    for letter, group in groupby((w for w in words), key=lambda w: w[0]):
        print(letter, list(group))
    print(list(accumulate(n * n for n in range(1, 5))))
    print(list(islice((y for y in accumulate(count(1)) if y % 3 == 0), 4)))


def nested_clauses() -> None:
    pairs = ((a, b) for a in range(3) for b in range(a))
    print(next(pairs))
    print(list(pairs))
    print(sum(x for x in range(5)), max(len(w) for w in ["a", "abc", "ab"]))
    print(sorted(-x for x in [3, 1, 2]), " ".join(str(x) for x in [1, 2]))


print(evens_from(5))
interleaved()
next_twice()
mutated_source()
captured_later()
adapters()
nested_clauses()
