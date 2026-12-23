"""No `int` of this program holds a `bool`, so the static type answers."""


def kinds(n: int, flag: bool) -> None:
    print(isinstance(n, bool), isinstance(flag, int), type(n).__name__)
    print(int(n), int(flag), +n, n is True, flag is True, flag + n, flag == n)


kinds(1, True)
kinds(0, False)
