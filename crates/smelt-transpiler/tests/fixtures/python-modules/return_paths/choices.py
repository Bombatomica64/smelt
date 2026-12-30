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
