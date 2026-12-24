# Loops in every branch position, and every way out of them. Each function
# returns what it traced, so a loop that restarts, stops early or skips code
# prints something else than CPython.


class Clock:
    def __init__(self) -> None:
        self.ticks = 0
        self.trace: list[str] = []


clock = Clock()


def log(mark: str) -> None:
    clock.trace.append(mark)


def yes() -> bool:
    clock.ticks += 1
    return clock.ticks % 3 != 0


def risky(limit: int) -> bool:
    clock.ticks += 1
    if clock.ticks % 5 == 0:
        raise ValueError("tick " + str(clock.ticks))
    return clock.ticks < limit


def digit(c: str) -> bool:
    return "0" <= c <= "9"


def letter(c: str) -> bool:
    return "a" <= c <= "z"


def tokens(src: str) -> str:
    out: list[str] = []
    i = 0
    while i < len(src):
        c = src[i]
        if c == " ":
            i += 1
        elif digit(c):
            start = i
            while i < len(src) and digit(src[i]):
                i += 1
            out.append("n" + src[start:i])
        elif letter(c):
            start = i
            while i < len(src) and letter(src[i]):
                i += 1
            out.append("w" + src[start:i])
        else:
            out.append(c)
            i += 1
    return ",".join(out)


def arms(kind: int) -> int:
    n = 0
    if kind == 0:
        while n < 5 and yes():
            n += 1
        log("if")
    elif kind == 1:
        while n < 9 and (yes() or n < 3):
            n += 2
        else:
            log("done")
        log("elif")
    else:
        for i in range(6):
            if i > 3 or not yes():
                break
            n += 10
        else:
            log("never")
        log("else")
    log("after")
    return n


def conditions() -> str:
    counts: list[str] = []
    n = 0
    while yes() and n < 9:
        n += 1
    counts.append(str(n))
    while n > 100 or yes():
        n += 1
    counts.append(str(n))
    while not (n > 8 and not yes()):
        n += 1
    counts.append(str(n))
    while (n < 14 or yes()) and not (n % 7 == 6 and yes()):
        n += 1
    counts.append(str(n))
    # Nested operands without a call: each arm of a condition meets the next.
    while n < 40 and (n % 2 == 0 or not (n % 5 == 4)):
        n += 1
    counts.append(str(n))
    while (n % 3 == 0 and not (n > 60)) or (n < 50 and (n % 4 != 1 or n > 47)):
        n += 1
    counts.append(str(n))
    return ",".join(counts)


def leave(how: int) -> str:
    seen = 0
    while True:
        for x in [1, 2, 3]:
            seen += x
            j = 0
            while j < 2 and yes():
                j += 1
                if how == 0 and seen > 6 and yes():
                    return "returned " + str(seen)
                if how == 1 and seen > 9:
                    raise ValueError("left at " + str(seen))
                if how == 2 and seen > 7:
                    break
            if how == 2 and seen > 7:
                break
        if seen > 12:
            return "end " + str(seen)
        log(str(seen))


def matches() -> str:
    text = ""
    for i in range(12):
        match i % 5:
            case 0:
                text += "a"
            case 1:
                k = 0
                while k < 3 and yes():
                    k += 1
                text += "k" + str(k)
            case 2:
                if yes():
                    continue
                text += "d"
            case 3:
                while yes():
                    if i > 6:
                        break
            case _:
                text += "z"
        text += "."
    return text


def guarded() -> str:
    out: list[str] = []
    rounds = 0
    while rounds < 6:
        rounds += 1
        try:
            while risky(4 * rounds) and rounds < 5:
                out.append("t" + str(rounds))
            if rounds == 2:
                continue
            if rounds == 5:
                break
        except ValueError as e:
            k = 0
            while k < 2 and yes():
                k += 1
            out.append(str(e) + "/" + str(k))
            if k == 2:
                continue
        finally:
            f = 0
            while f < 3 and yes():
                f += 1
            out.append("f" + str(f))
        out.append("r" + str(rounds))
    return " ".join(out)


class Reader:
    def __init__(self, text: str) -> None:
        self.text = text
        self.at = 0

    def more(self) -> bool:
        return self.at < len(self.text)

    def words(self) -> str:
        out: list[str] = []
        while self.more():
            if self.text[self.at] == ",":
                self.at += 1
            else:
                start = self.at
                while self.more() and self.text[self.at] != ",":
                    self.at += 1
                out.append(self.text[start : self.at])
        return "|".join(out)


def show(name: str, result: str) -> None:
    print(name + ": " + result + " [" + " ".join(clock.trace) + "]")
    clock.trace.clear()
    clock.ticks = 0


def main() -> None:
    show("tokens", tokens("12 + abc*(7 - xy)/305"))
    for kind in [0, 1, 2]:
        show("arms", str(arms(kind)))
    show("conditions", conditions())
    for how in [0, 1, 2]:
        try:
            show("leave", leave(how))
        except ValueError as e:
            show("leave", "raised " + str(e))
    show("matches", matches())
    show("guarded", guarded())
    show("method", Reader("ab,,c,def").words())


main()
