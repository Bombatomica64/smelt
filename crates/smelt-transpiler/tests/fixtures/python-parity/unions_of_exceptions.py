class Boom(Exception):
    pass


class Other(ValueError):
    pass


def pick(n: int) -> Boom | Other:
    return Boom("b") if n else Other("o")


def wide(e: Exception | str) -> str:
    return e if isinstance(e, str) else repr(e)


def builtin(n: int) -> ValueError | KeyError:
    return ValueError("v") if n else KeyError("k")


def mixed(n: int) -> Boom | KeyError:
    return Boom("m") if n else KeyError("k")


def show(e: Exception) -> str:
    return repr(e)


print(wide(pick(0)), wide(pick(1)), wide("s"))
print(wide(Boom("x")), wide(ValueError("y")))
print(show(builtin(0)), show(builtin(1)))
print(show(mixed(0)), show(mixed(1)))
print(wide(mixed(0)), wide(mixed(1)))
many: list[Boom | Other] = [pick(0), pick(1)]
wider: list[Exception | str] = []
for one in many:
    wider.append(one)
wider.append("end")
print([wide(e) for e in wider])
by_name: dict[str, Exception] = {str(e): e for e in many}
print(by_name)
try:
    raise pick(1)
except Exception as e:
    print(repr(e))
try:
    raise mixed(1) from mixed(0)
except Exception as e:
    print(repr(e), isinstance(e, Boom))
held: list[Exception] = [pick(1)]
print(held, pick(1) is held[0])
kept = [Boom("k"), Other("l")]
seen: list[Exception] = [kept[0], kept[1], ValueError("m")]
print(kept == seen[:2], seen[:2] == kept, kept == seen, kept[0] is seen[0], seen[0] is kept[1])
