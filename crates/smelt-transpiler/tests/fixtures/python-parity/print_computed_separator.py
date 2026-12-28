def sep() -> str:
    print("sep called")
    return "-"


def item(n: int) -> int:
    print("item", n)
    return n


xs = [1, 2, 3]
print(*xs, sep=sep())
print(item(9), *xs, sep=sep())
print(*xs, sep=sep(), end="!\n")
print(*xs, "z", *("a", "b"), sep=sep(), flush=True)
print(1, 2, sep=sep())
print("".join(str(x) for x in xs), *(), sep=sep())
print(1, 2, 3, sep=sep(), end=sep() + "\n")
print("one", sep=sep())
print(item(1), item(2), end=sep() + "\n")
