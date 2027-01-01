"""Python exceptions whose names JavaScript has too."""


class EvalError(Exception):
    def __init__(self, at: int) -> None:
        super().__init__(f"at {at}")
        self.at = at


def made(text: str) -> TypeError:
    return TypeError(text)


def first(errors: list[SyntaxError]) -> SyntaxError:
    return errors[0]


class Held:
    def __init__(self, error: TypeError | None) -> None:
        self.error = error


def which(error: Exception) -> str:
    if isinstance(error, TypeError):
        return "type " + str(error)
    if isinstance(error, EvalError):
        return "eval " + str(error.at + 1)
    return "other " + repr(error)


held = Held(made("t"))
print(held.error, repr(held.error), which(made("u")), which(EvalError(3)), which(ValueError("v")))
print(repr(first([SyntaxError("s"), SyntaxError("z")])), Held(None).error is None)
kept: dict[str, TypeError] = {"a": made("k")}
print(kept["a"].args, kept["a"] is kept["a"], [made("l")])
try:
    raise made("raised")
except (SyntaxError, TypeError) as error:
    print(type(error).__name__, error)
try:
    raise EvalError(7)
except EvalError as error:
    print(error.at, error)
for error in (SyntaxError("x"), TypeError("y")):
    print(which(error), isinstance(error, SyntaxError))
