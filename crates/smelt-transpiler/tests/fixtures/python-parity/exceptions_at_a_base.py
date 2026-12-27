"""An instance of an exception class of the program where an `Exception` goes."""


class ShopError(Exception):
    pass


class RefusedError(ShopError):
    pass


def shown(error: Exception, *more: Exception, last: Exception | None = None) -> str:
    return (
        f"{error} {[str(one) for one in more]} {last} {isinstance(last, RefusedError)}"
    )


def made(code: int) -> Exception:
    if code == 0:
        return RefusedError("made")
    return ValueError("made")


def kept(errors: dict[str, Exception]) -> int:
    return sum(1 for error in errors.values() if isinstance(error, ShopError))


def either(value: ShopError | KeyError | int) -> str:
    if isinstance(value, int):
        return "int"
    return "error"


class Outcome:
    def __init__(self, error: Exception | None = None) -> None:
        self.error = error

    def failed(self, error: BaseException) -> None:
        if isinstance(error, Exception):
            self.error = error


print(
    shown(ShopError("a")),
    shown(ValueError("b"), ShopError("c"), KeyError("d"), last=RefusedError("e")),
)
print(isinstance(made(0), ShopError), isinstance(made(1), ShopError), repr(made(0)))
print(kept({"a": ShopError(), "b": OSError()}))
print(either(ShopError("s")), either(KeyError("k")), either(4))
outcome = Outcome()
outcome.error = RefusedError("late")
print(
    isinstance(outcome.error, RefusedError),
    isinstance(Outcome(ShopError("z")).error, RefusedError),
)
outcome.failed(ShopError("again"))
print(repr(outcome.error))
first: Exception = ShopError("one")
print(isinstance(first, ShopError), first.args)
saved: list[Exception] = [RefusedError(1), ValueError("x"), ShopError("s")]
print(saved, [str(one) for one in saved])
