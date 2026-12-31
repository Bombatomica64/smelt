def add(a: int, b: int) -> int:
    print("add", a, b)
    return a + b


def main() -> None:
    lazy = map(add, [1, 2, 3], [10, 20])
    print("made")
    for total in lazy:
        print(total)
    print(list(map(add, (1, 2), {5: "x", 6: "y"})))
    print(list(map(lambda a, b, c: f"{a}{b}{c}", "ab", [1, 2], (True, False))))
    print(
        sum(map(add, [1], [2])),
        list(map(pow, [2, 3], [3, 2])),
        dict(map(lambda k, v: (k, v), ["a"], [1])),
    )
    print(
        max(map(lambda a, b: a * b, [1, 2], [3, 4])),
        ",".join(map(lambda a, b: a + b, "ab", "cd")),
    )


main()
