class Bad(ValueError):
    def __init__(self, code: int) -> None:
        super().__init__(f"code {code}")
        self.code = code


class Worse(Bad):
    pass


def shown(e: BaseException | None) -> str:
    if isinstance(e, Bad):
        return f"{e!r} {e.code}"
    return repr(e)


def passed(b: Bad | None) -> str:
    return shown(b)


def made(flag: bool) -> Exception:
    if flag:
        return Bad(1)
    return KeyError("k")


def either(flag: bool) -> Exception | str:
    return Worse(2) if flag else "text"


class Keeper:
    last: Exception | None = None

    def keep(self, e: Bad) -> None:
        self.last = e


print(shown(Bad(3)), shown(None), shown(KeyError("k")), passed(Worse(4)), passed(None))
print(repr(made(True)), repr(made(False)))
one: Exception = Worse(5)
print(one, type(one).__name__)
print(repr(either(True)), either(False))
errors: list[Exception] = [Bad(6), KeyError("k")]
errors.append(Worse(7))
for error in errors:
    print(shown(error))
keeper = Keeper()
print(keeper.last)
keeper.keep(Worse(8))
print(shown(keeper.last))


def same(a: Exception, b: Exception | None) -> str:
    return f"{a is b} {a == b} {a is not b} {a != b}"


kept = Bad(9)
keeper.keep(kept)
print(same(kept, kept), same(kept, Bad(9)), same(kept, None), same(kept, keeper.last), keeper.last is kept)
plain = ValueError("v")
print(same(plain, plain), same(plain, ValueError("v")), same(plain, kept), errors[1] in errors, plain in errors)


def any_of(flag: int) -> Exception | str | int:
    if flag == 0:
        return KeyError("k")
    if flag == 1:
        return Bad(10)
    return "text" if flag == 2 else flag


def tell(e: Exception | str | int) -> str:
    if isinstance(e, Exception):
        return "exception " + repr(e)
    return "other " + str(e)


for i in range(4):
    print(repr(any_of(i)), tell(any_of(i)), isinstance(any_of(i), Bad))
