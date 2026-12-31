def pick(x, flag):
    if flag:
        return x
    else:
        return x + x


def recover(x, fail):
    try:
        if fail:
            raise ValueError()
        return x
    except ValueError:
        return x + x


def normal(x, fail):
    try:
        if fail:
            raise ValueError()
    except ValueError:
        return x
    else:
        return x + x


class Manager:
    def __enter__(self) -> int:
        return 2

    def __exit__(self, *exc: object) -> None:
        print("closed")


def managed(x, fail):
    try:
        with Manager() as count:
            if fail:
                raise ValueError()
            return x * count
    except ValueError:
        return x
