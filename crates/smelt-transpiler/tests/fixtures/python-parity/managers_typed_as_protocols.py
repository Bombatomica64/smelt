from typing import Protocol


class Managed(Protocol):
    def __enter__(self) -> str: ...
    def __exit__(self, kind: object, value: object, tb: object, /) -> bool | None: ...


class Loud:
    def __enter__(self) -> str:
        return "loud"

    def __exit__(self, kind: object, value: object, tb: object) -> None:
        print("exit", value)


class Quiet:
    def __enter__(self) -> str:
        return "quiet"

    def __exit__(self, kind: object, value: object, tb: object) -> bool:
        return True


def use(m: Managed, fails: bool) -> str:
    with m as s:
        print("in", s)
        if fails:
            raise ValueError(s)
        return "done"
    return "swallowed"


print(use(Loud(), False))
print(use(Quiet(), False), use(Quiet(), True))
try:
    use(Loud(), True)
except ValueError as e:
    print("caught", e)


class Closer(Protocol):
    def close(self, n: int) -> bool | None: ...


class Port:
    def close(self, n: int) -> None:
        print("close", n)


def shut(c: Closer) -> None:
    print(c.close(2))


shut(Port())
