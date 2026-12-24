class Engine:
    def __init__(self, power: int) -> None:
        self.power = power


class Turbo(Engine):
    pass


class Shown(Engine):
    def __repr__(self) -> str:
        return f"Shown({self.power})"


class Named(Engine):
    def __str__(self) -> str:
        return f"named {self.power}"


class Token:
    pass


class Lost:
    """Written by the exception that holds it alone."""


def shape(text: str) -> str:
    """The text with each address, a hexadecimal number, replaced."""
    parts = text.split("0x")
    shown = [parts[0]]
    for part in parts[1:]:
        end = 0
        while end < len(part) and part[end] in "0123456789abcdef":
            end += 1
        shown.append(("ADDR" if end > 4 else "short") + part[end:])
    return "".join(shown)


# An empty container needs no text of its items.
parts: dict[str, Engine] = {}
fleet: list[Engine] = []
print(parts, fleet, {}, [])
e = Engine(1)
parts["a"] = e
fleet.append(e)
print(shape(str(parts)), shape(f"{fleet}"), shape(repr((e, 1))))
print(shape(str(e)), shape(repr(e)), shape(f"{e} {e!r}"))

# The address is the instance's.
again = parts["a"]
print(str(e) == repr(again), str(fleet) == f"[{e}]", str(e) == str(Engine(1)))

# Its own class writes it, whatever it is held as.
held: list[Engine] = [Turbo(2), Shown(3), Named(4), Engine(5)]
print(shape(str(held)))
for item in held:
    print(shape(str(item)), shape(repr(item)))
maybe: Engine | None = Turbo(6)
print(shape(str(maybe)))
either: list[int | Token] = [1, Token()]
print(shape(str(either)))

# An exception keeps it.
try:
    raise ValueError(Lost(), "broken")
except ValueError as error:
    print(shape(str(error)))
