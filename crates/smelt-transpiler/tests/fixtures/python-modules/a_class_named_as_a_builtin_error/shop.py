"""A class of a module with the name of a builtin exception."""


class TimeoutError(Exception):
    def __init__(self, seconds: int) -> None:
        super().__init__(f"after {seconds}")
        self.seconds = seconds


class NotFoundError(LookupError):
    pass


def wait(seconds: int) -> None:
    raise TimeoutError(seconds)


def waited() -> str:
    try:
        wait(3)
    except TimeoutError as error:
        return f"shop {error.seconds} {type(error).__name__} {error!r}"
    return "no"
