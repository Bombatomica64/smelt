def main(flag: bool) -> None:
    if flag:
        x = 1
    else:
        x = 2
    print(x)
    for i in range(3):
        last = i
    print(last, i)
    if flag:
        y = "s"
    if flag:
        print(y)


main(True)


def defaults() -> None:
    owners = [("a/b", "x"), ("c", "y")]
    print(next((name for path, name in owners if path == "c"), None))
    print(next((name for path, name in owners if path == "zz"), None))
    print(max((len(p) for p, _ in owners), default=0))


defaults()
