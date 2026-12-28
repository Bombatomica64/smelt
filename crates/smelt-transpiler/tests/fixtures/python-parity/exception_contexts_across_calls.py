from collections.abc import Callable, Iterator


def chain(e: BaseException | None) -> str:
    out: list[str] = []
    while e is not None:
        out.append(repr(e))
        e = e.__context__
    return " <- ".join(out)


def catches(tag: str) -> str:
    try:
        raise ValueError(tag)
    except ValueError as e:
        return chain(e)


def reads(items: list[int]) -> str:
    try:
        return str(items[5])
    except IndexError as e:
        return chain(e)


def raises(tag: str) -> None:
    raise ValueError(tag)


def deeper(tag: str) -> str:
    try:
        raises(tag)
    except ValueError:
        return catches("in " + tag)
    return "none"


class CM:
    def __enter__(self) -> None:
        pass

    def __exit__(self, kind: object, value: object, tb: object) -> bool:
        print("exit", catches("exit"))
        return True


def cleans() -> None:
    try:
        raises("lost")
    finally:
        print("finally", catches("finally"))


print(catches("alone"))
try:
    raise RuntimeError("H")
except RuntimeError:
    print(catches("called"))
    print(reads([1]))
    print(deeper("deep"))
    with CM():
        pass
    with CM():
        raises("body")
    print(catches("after"))
print(catches("alone again"))
try:
    cleans()
except ValueError as e:
    print(chain(e), catches("handled"))
for n in range(3):
    try:
        raise RuntimeError(n)
    except RuntimeError:
        if n == 0:
            continue
        if n == 1:
            break
print(catches("left"))


def leaves() -> str:
    try:
        raises("returned")
    except ValueError:
        return "left"
    return ""


print(leaves(), catches("after return"))


def counts() -> Iterator[str]:
    yield "own " + catches("g0")
    try:
        raise KeyError("g")
    except KeyError:
        yield "own " + catches("g1")
        yield "own " + catches("g2")
    yield "own " + catches("g3")


steps = counts()
print(next(steps))
print(next(steps))
print("outside", catches("suspended"))
try:
    raise RuntimeError("resumer")
except RuntimeError:
    print(next(steps), catches("resumer"))
    print(next(steps), catches("resumer"))
print("outside", catches("done"))


def key(n: int) -> int:
    try:
        raises("key")
    except ValueError as e:
        print(n, chain(e))
        raise LookupError(n)
    return n


def sorts(by: Callable[[int], int]) -> None:
    print(sorted([2, 1], key=by))


try:
    raise RuntimeError("sorting")
except RuntimeError:
    try:
        sorts(key)
    except LookupError as e:
        print(chain(e))
print(catches("last"))
kept = ValueError("kept")
try:
    raise RuntimeError("one")
except RuntimeError:
    try:
        raise kept
    except ValueError as e:
        print(chain(e))
try:
    raise RuntimeError("two")
except RuntimeError:
    try:
        raise kept
    except ValueError as e:
        print(chain(e))


def leaves_a_handler() -> None:
    try:
        raise RuntimeError("left")
    except RuntimeError:
        print([1][5])


try:
    leaves_a_handler()
except IndexError as e:
    print(chain(e))
try:
    try:
        raise KeyError("k")
    except KeyError:
        print([1][6])
except IndexError as e:
    print(chain(e))
