# Module-level values nothing reads, between statements whose effects and
# errors must stay, each once and in source order.
log: list[str] = []


def note(name: str) -> str:
    log.append(name)
    print("note", name)
    return name


LIMIT = 10
NAMES = ["Sun", "Mon"]
ESCAPES = {"&": "&amp;", "<": "&lt;"}


def describe(text: str) -> str:
    return NAMES[len(text) % len(NAMES)] + " " + ESCAPES.get(text, text) + " " + str(LIMIT)


unused_numbers = [1, 2, 3]
unused_nested = [unused_numbers, [LIMIT]]
unused_set = {1, 2}
unused_pair = (1, "a")

first = note("first")
items = [note("second"), note("third")]
table = {"a": note("fourth")}

outcome = "none"
try:
    zero = 0
    quotient = 1 // zero
    outcome = "divided"
except ZeroDivisionError:
    outcome = "ZeroDivisionError"
print(outcome)
try:
    missing = {"a": 1}["b"]
    outcome = "found"
except KeyError:
    outcome = "KeyError"
print(outcome)

for number in [1, 2]:
    last = [number]
    note("loop " + str(number))

# A statement whose own result nothing reads.
log.append("top")
ESCAPES["ab"] = "AB"

if __name__ == "__main__":
    print(describe("&"), describe("ab"))
    print(",".join(log))


# An operator that raises, whose result nothing reads.
def raising(a: int, b: int, which: int) -> str:
    try:
        if which == 0:
            floor = a // b
        elif which == 1:
            rest = a % b
        elif which == 2:
            power = b**a
        elif which == 3:
            left = b << a
        elif which == 4:
            right = b >> a
        else:
            ratio = a / b
        return "nothing"
    except ZeroDivisionError:
        return "ZeroDivisionError"
    except ValueError:
        return "ValueError"


print([raising(-1, 0, which) for which in range(6)])
