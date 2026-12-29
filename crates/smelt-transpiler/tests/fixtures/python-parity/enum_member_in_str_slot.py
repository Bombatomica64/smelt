from enum import StrEnum


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


def every(s: str, xs: list[str], by: dict[str, int]) -> None:
    print(
        isinstance(s, Color),
        s,
        s + "!",
        "!" + s,
        s * 2,
        len(s),
        s[0],
        s[1:],
        s[-1],
        [c for c in s],
        "e" in s,
        s in xs,
        s in by,
        s in "a red",
        s in ("red", "x"),
        not s,
    )
    print(
        s == "red",
        s != "red",
        s < "s",
        s >= "r",
        s.upper(),
        s.split("e"),
        s.replace("r", "b"),
        s.startswith("r"),
        s.find("d"),
        s.strip(),
        s.join(["a", "b"]),
        s.isalpha(),
        s.count("e"),
        s.zfill(5),
        s.center(7),
        s.title(),
    )
    print(
        "a red car".startswith(s),
        "a red car".count(s),
        "a red car".replace(s, "x"),
        "a red car".split(s),
        "red".endswith(s),
        "redx".removeprefix(s),
    )
    print(
        str(s),
        f"{s}",
        f"{s:>5}",
        "%s" % s,
        "{}".format(s),
        by[s],
        by.get(s),
        by.get(s, 3),
        ",".join([s, "a"]),
        ",".join(xs),
        list(s),
        sorted([s, "a"]),
        max(s, "a"),
        min([s, "z"]),
        bool(s),
        s or "x",
        s if s else "y",
        set(s) == {"r", "e", "d"},
    )
    s += "x"
    t = s
    t = "k"
    print(s, t, {s: 1}, [s], (s, 1), int("12") + len(s), ord(s[0]))
    match s:
        case "redx":
            print("redx")
        case _:
            print("other")
    for letter in s:
        print(letter)
    for i, letter in enumerate(s):
        print(i, letter)


every(Color.RED, ["red", "a"], {"red": 1})
every("red", ["red", "a"], {"red": 1})
