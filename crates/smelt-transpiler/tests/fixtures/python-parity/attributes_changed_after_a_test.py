"""An attribute changed since a test is what it is now to a use that takes any value."""


class Shape:
    def name(self) -> str:
        return "shape"


class Square(Shape):
    def __init__(self, side: int) -> None:
        self.side = side


class Round(Shape):
    def name(self) -> str:
        return "round"

    def __repr__(self) -> str:
        return "Round()"


class Holder:
    def __init__(self) -> None:
        self.shape: Shape | None = Square(2)
        self.plain: Shape = Square(3)
        self.mixed: int | str = 4

    def swap(self) -> None:
        self.shape = Round()
        self.plain = Round()
        self.mixed = "text"

    def clear(self) -> None:
        self.shape = None


def shown(shape: Shape | None) -> str:
    return "nothing" if shape is None else shape.name()


def side(shape: Square) -> int:
    return shape.side


def given(h: Holder) -> Shape:
    if isinstance(h.plain, Square):
        h.swap()
        return h.plain
    return h.plain


def attributes() -> None:
    h = Holder()
    if isinstance(h.shape, Square):
        print(h.shape.side)
        h.swap()
        print(h.shape.name(), shown(h.shape))
        s: Shape = h.shape
        print(s.name(), h.shape is not None, h.shape == s, h.shape != s, h.shape is s)
        print(
            h.shape, str(h.shape), f"{h.shape} {h.shape!r}", isinstance(h.shape, Round)
        )
        both: list[Shape] = [h.shape, s]
        print(len(both), h.shape in both)
        try:
            print(h.shape.side)
        except (TypeError, AttributeError):
            print("no side")
        try:
            print(side(h.shape))
        except (TypeError, AttributeError):
            print("no side")
        h.clear()
        print(h.shape is None, h.shape, h.shape == s, shown(h.shape))
        try:
            print(h.shape.name())
        except AttributeError as error:
            print(error)


def plain() -> None:
    h = Holder()
    if isinstance(h.plain, Square):
        h.swap()
        print(h.plain.name(), shown(h.plain), h.plain)
    print(given(Holder()).name())


def unions() -> None:
    h = Holder()
    if isinstance(h.mixed, int):
        print(h.mixed + 1)
        h.swap()
        print(h.mixed, h.mixed == "text", str(h.mixed), isinstance(h.mixed, str))
        kept: int | str = h.mixed
        print(kept)
        try:
            print(h.mixed + 1)
        except TypeError:
            print("no sum")


current: Shape | None = Square(5)


def change() -> None:
    global current
    current = Round()


def variables() -> None:
    if isinstance(current, Square):
        print(current.side)
        change()
        print(current.name(), shown(current), current is not None, current)
        kept: Shape = current
        print(kept.name(), current == kept)
        try:
            print(current.side)
        except (TypeError, AttributeError):
            print("no side")


def main() -> None:
    attributes()
    plain()
    unions()
    variables()


main()
