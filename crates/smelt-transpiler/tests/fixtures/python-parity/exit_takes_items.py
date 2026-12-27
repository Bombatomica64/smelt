class A:
    def __enter__(self) -> "A":
        return self

    def __exit__(self, *args: object) -> None:
        print("exit", len(args), args[0] is None, args)


class B:
    def __enter__(self) -> "B":
        return self

    def __exit__(self, kind: object, *rest: object) -> None:
        print("exit", kind is None, len(rest))


with A() as a:
    print("in")
with B():
    print("in b")
