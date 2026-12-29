"""`OSError` as a program makes it: what its arguments say, and of which class it is."""


class Bare(OSError):
    pass


class Below(Bare):
    pass


class Quiet(OSError):
    def __init__(self, number: int, reason: str) -> None:
        self.number = number


class Told(OSError):
    def __init__(self, path: str) -> None:
        super().__init__(2, "gone", path)
        self.path = path

    def about(self) -> str:
        return f"{self.errno} {self.strerror} {self.filename}"


class Own(OSError):
    def __init__(self, reason: str) -> None:
        super().__init__(5, reason)
        self.strerror = "own " + reason


def show(error: OSError) -> None:
    print(
        type(error).__name__,
        error.errno,
        error.strerror,
        repr(error.filename),
        repr(error.filename2),
    )
    print("   ", str(error), "|", repr(error), "|", error.args)


def caught(error: OSError) -> str:
    try:
        raise error
    except FileNotFoundError as missing:
        return f"missing {missing.filename}"
    except (PermissionError, ConnectionError) as refused:
        return f"refused {refused.errno}"
    except OSError as other:
        return f"other {other}"


show(OSError())
show(OSError("only text"))
show(OSError(2, "gone"))
show(OSError(2, "gone", "f.txt"))
show(OSError(2, "gone", None))
show(OSError(13, "kept", "a", None, "b"))
show(OSError(1, 2, 3, 4, 5, 6))
show(OSError(None, "no number"))
print(OSError("a", "b"), OSError("a", "b").strerror)
show(OSError(9, "bad", 3))
show(OSError(99999, "no such number"))
show(FileNotFoundError("only text"))
show(FileExistsError(2, "keeps its class"))
show(BlockingIOError(11, "a count", 5))
show(BlockingIOError(11, "a file", "f"))
for number in [1, 3, 4, 10, 11, 13, 17, 20, 21, 32, 103, 104, 108, 110, 111, 114, 115]:
    print(number, type(OSError(number, "x")).__name__)
show(Bare(2, "gone", "f"))
show(Bare("only text"))
show(Below(13, "kept"))
show(Quiet(2, "gone"))
show(Told("p"))
told = Told("q")
print(told.about(), told.errno, told.filename, told.path, told.args)
own = Own("words")
print(own.strerror, own.errno)
print(
    caught(OSError(2, "gone", "f.txt")),
    "|",
    caught(OSError(1, "no")),
    "|",
    caught(OSError(111, "no")),
    "|",
    caught(OSError(28, "full")),
)
print(caught(Bare(2, "gone")), "|", caught(Told("r")))
