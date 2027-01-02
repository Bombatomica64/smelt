class NotFound(Exception):
    def __init__(self, message: str = "", options: dict[str, object] | None = None) -> None:
        super().__init__(message)
        self.message = message
        self.cause = None if options is None else options["cause"]


def causeOf(error: NotFound) -> str:
    return "undefined" if error.cause is None else str(error.cause)
