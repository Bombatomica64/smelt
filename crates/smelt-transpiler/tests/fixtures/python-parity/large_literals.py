# Literals of more constants than are written one by one (`emitter/constant_literal.rs`).
# Each function is called, its result is changed, and it is called again: the second
# result is a new container with the entries of the source.


def plants() -> list[str]:
    return [
        "amber", "birch", "cedar", "dune", "elm",
        "fern", "grove", "heath", "iris", "juniper",
        "kelp", "larch", "maple", "nettle", "oak",
        "pine", "quince", "reed", "sage", "thyme",
        "amber", "café \"quoted\"", "",
    ]


def weights() -> list[int]:
    return [
        3, 1, 4, 1, 5, 9, 2, 6, 5, 3,
        5, 8, 9, 7, -2, 0, 9223372036854775807,
    ]


# One number needs more than 64 bits, so the entries are written one by one.
def large() -> list[int]:
    return [
        3, 1, 4, 1, 5, 9, 2, 6, 5, 3,
        5, 8, 9, 7, -2, 0, 9223372036854775808,
    ]


def halves() -> list[float]:
    return [
        0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5,
        9.5, 10.5, 11.5, 12.5, 13.5, 14.5, 15.5, 16.5, 17.5,
    ]


def names() -> set[str]:
    return {
        "amber", "birch", "cedar", "dune", "elm",
        "fern", "grove", "heath", "iris", "juniper",
        "kelp", "larch", "maple", "nettle", "oak",
        "pine", "quince", "reed", "sage", "thyme",
        "amber",
    }


# The second "amber" keeps the place of the first and has its own value.
def heights() -> dict[str, int]:
    return {
        "amber": 0, "birch": 1, "cedar": 2, "dune": 3,
        "elm": 4, "fern": 5, "grove": 6, "heath": 7,
        "iris": 8, "juniper": 9, "kelp": 10, "larch": 11,
        "maple": 12, "nettle": 13, "oak": 14, "pine": 15,
        "quince": 16, "reed": 17, "sage": 18, "thyme": 19,
        "amber": 100,
    }


def statuses() -> dict[int, str]:
    return {
        200: "amber", 213: "birch", 206: "cedar", 219: "dune",
        212: "elm", 205: "fern", 218: "grove", 211: "heath",
        204: "iris", 217: "juniper", 210: "kelp", 203: "larch",
        216: "maple", 209: "nettle", 202: "oak", 215: "pine",
        208: "quince", 201: "reed", 214: "sage", 207: "thyme",
        200: "last",
    }


def flags() -> dict[str, bool]:
    return {
        "amber": True, "birch": False, "cedar": False, "dune": True,
        "elm": False, "fern": False, "grove": True, "heath": False,
        "iris": False, "juniper": True, "kelp": False, "larch": False,
        "maple": True, "nettle": False, "oak": False, "pine": True,
        "quince": False, "reed": False, "sage": True, "thyme": False,
    }


for _ in range(2):
    texts = plants()
    print(len(texts), texts)
    texts[0] = "changed"
    texts.append("added")

    numbers = weights()
    print(numbers, sum(numbers))
    numbers.pop()
    numbers[0] = 99

    print(large())

    floats = halves()
    print(floats)
    floats.reverse()

    members = names()
    print(len(members), sorted(members))
    members.remove("amber")
    members.add("added")

    table = heights()
    print(len(table), table)
    table["birch"] = -1
    del table["amber"]

    codes = statuses()
    print(codes)
    codes[200] = "changed"

    marks = flags()
    print(marks)
    marks.clear()
