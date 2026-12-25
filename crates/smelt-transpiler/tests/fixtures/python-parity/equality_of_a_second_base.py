class Left:
    def __init__(self) -> None:
        self.left = 1

    def __eq__(self, other: object) -> bool:
        print("left")
        return isinstance(other, Left) and self.left == other.left


class Right:
    def right(self) -> int:
        return 2


class Both(Left, Right):
    pass


b, l, r = Both(), Left(), Right()
print(b == l, l == b, r == Right(), r == r, b == Both(), b == r, r == b)
v: Right = b
print(v == b, v == r, v is b)
