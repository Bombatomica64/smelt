class Quiet:
    def __enter__(self) -> None:
        pass

    def __exit__(self, kind: type[BaseException] | None, value: BaseException | None, tb: object) -> bool:
        print("exit", repr(value))
        return True


def check(n: int) -> str:
    try:
        assert n > 0, "n must be positive"
        assert n < 10
    except AssertionError as e:
        return repr(e) + " " + str(e)
    return "fine"


for n in [0, 5, 50]:
    print(check(n))
with Quiet():
    assert 1 > 2, f"one {1}"
with Quiet():
    assert 1 > 2
try:
    assert 1 > 2, 7
except Exception as e:
    print(repr(e))


def told() -> str:
    print("message made")
    return "late"


assert 2 > 1, told()
try:
    assert 1 > 2, told()
except Exception as e:
    print(repr(e))
try:
    try:
        raise KeyError("outer")
    except KeyError:
        assert 1 > 2, "in a handler"
except AssertionError as e:
    print(repr(e), "<-", repr(e.__context__))
