from pkg.a import *


class _Hidden:
    def show(self) -> str:
        return "c"


def hidden() -> str:
    return _Hidden().show()


def star() -> str:
    return make("star").ref + LIMIT.ref
