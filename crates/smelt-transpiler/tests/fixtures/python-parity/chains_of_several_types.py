from itertools import chain


def main() -> None:
    mixed = list(chain([1, 2], ["a"]))
    print(mixed, len(mixed), [f"{item}!" for item in mixed])
    for item in chain(["x"], [2.5], (3,)):
        print(item, isinstance(item, str))
    print(
        list(chain.from_iterable([[1], [2]])),
        list(chain([1], [2.5])),
        list(chain([None], [1])),
    )


main()


def joined(xs: list[float], ys: list[int], names: list[str]) -> None:
    print(xs + ys, ys + xs, names + ys + xs, xs + ys + names)
    print(list(chain(xs, ys)), list(chain(ys, xs)), list(chain(xs, names, ys)))
    print({1.5} | {2}, [*xs, *ys], [*ys, *xs])


joined([2.5], [3], ["n"])
