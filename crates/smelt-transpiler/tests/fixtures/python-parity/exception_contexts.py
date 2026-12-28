class AppError(Exception):
    def __init__(self, code: int) -> None:
        super().__init__(code)
        self.code = code


class Base(AppError):
    pass


class CM:
    def __init__(self, name: str) -> None:
        self.name = name

    def __enter__(self) -> None:
        pass

    def __exit__(self, kind: object, value: object, tb: object) -> None:
        if self.name != "quiet":
            raise KeyError(self.name)


nothing: dict[str, int] = {}


def fail(n: int) -> int:
    raise ValueError(n)


def chain(e: BaseException | None) -> str:
    out: list[str] = []
    while e is not None:
        out.append(repr(e))
        e = e.__context__
    return " <- ".join(out)


def attempt(n: int) -> str:
    try:
        if n == 0:
            with CM("outer"), CM("inner"):
                fail(1)
        if n == 1:
            try:
                fail(2)
            except ValueError:
                raise Base(3)
        if n == 2:
            try:
                raise Base(4)
            except Base as b:
                fail(b.code + 1)
        if n == 3:
            try:
                fail(6)
            finally:
                print(nothing["gone"])
        if n == 4:
            try:
                fail(7)
            except ValueError as e:
                try:
                    fail(8)
                except ValueError as inner:
                    return chain(inner)
        if n == 5:
            try:
                fail(9)
            except ValueError as first:
                try:
                    raise RuntimeError("second")
                except RuntimeError as second:
                    print(chain(second))
                    raise first
        if n == 6:
            with CM("quiet"):
                fail(10)
        if n == 7:
            with CM("clean"):
                pass
        if n == 8:
            try:
                fail(11)
            except ValueError:
                raise
        if n == 9:
            try:
                fail(12)
            except ValueError as e:
                raise RuntimeError("from") from e
        if n == 10:
            for i in range(2):
                try:
                    if i == 0:
                        continue
                    fail(13)
                finally:
                    print("cleanup", i)
        if n == 11:
            try:
                return "early"
            finally:
                fail(14)
    except AppError as app:
        return "app " + chain(app) + " " + repr(app.__context__ is None)
    except Exception as e:
        return chain(e)
    return "none"


for n in range(12):
    print(n, attempt(n))


try:
    with CM("second"):
        raise ValueError("first")
except KeyError as e:
    print("caught", repr(e), repr(e.__context__))
