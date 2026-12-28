from types import TracebackType


class AppError(Exception):
    def __init__(self, code: int) -> None:
        super().__init__(f"code {code}")
        self.code = code


class Missing(AppError):
    pass


class Only:
    def __init__(self, *kinds: str) -> None:
        self.seen: list[str] = list(kinds)

    def __enter__(self) -> "Only":
        return self

    def __exit__(self, kind: type[BaseException] | None, value: BaseException | None, tb: TracebackType | None) -> bool:
        if kind is None or value is None:
            print("clean", kind, value, tb)
            return False
        print(kind, kind.__name__, repr(value), tb is not None)
        print(kind is ValueError, kind == Missing, issubclass(kind, AppError), issubclass(kind, (KeyError, LookupError)))
        if isinstance(value, AppError):
            print("app", value.code + 1)
            self.seen.append(str(value.code))
        return isinstance(value, (AppError, LookupError))


with Only("a") as only:
    print(only.seen)
with only:
    raise Missing(4)
print(only.seen)
with only:
    raise KeyError("k")
try:
    with only:
        raise ValueError("v")
except ValueError as error:
    print(type(error), type(error) is ValueError, error.__class__.__name__, type(error) is not KeyError)
with only:
    [][3]
print(ValueError, Missing, ValueError.__name__, Missing.__name__)
chosen: type[Exception] = Missing
print(chosen, issubclass(chosen, AppError), isinstance(Missing(2), Exception), isinstance(Missing(2), KeyError))
