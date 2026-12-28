class Lost(ValueError):
    pass


def outcome(n: int) -> Exception | str:
    if n > 1:
        return Lost(n)
    if n > 0:
        return KeyError(n)
    return "fine"


held: Exception | str = Lost("first")
print(repr(held))
held = "text"
print(repr(held))
kept: list[Exception | str] = [Lost("in a list"), "b"]
kept.append(Lost("appended"))
print(kept)
for n in range(3):
    got = outcome(n)
    if isinstance(got, Exception):
        print("raised", repr(got), isinstance(got, Lost))
    else:
        print("text", got)


class Other(ValueError):
    pass


class Missing(KeyError):
    pass


class Third(KeyError):
    pass


class Box:
    pass


def among_classes(n: int) -> Box | Other | Exception | Missing:
    if n == 3:
        return Third(n)
    if n == 2:
        return Missing(n)
    if n == 1:
        return Other(n)
    return Box()


for n in range(1, 4):
    found = among_classes(n)
    print(repr(found), isinstance(found, Other), isinstance(found, Missing), isinstance(found, Third), isinstance(found, Exception))
