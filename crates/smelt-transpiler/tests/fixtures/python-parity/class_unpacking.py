"""Unpackings in the body of a class."""


def sizes() -> tuple[int, int]:
    print("asked once")
    return 3, 4


class Box:
    WIDTH, HEIGHT = sizes()
    (LEFT, RIGHT), DEPTH = ("a", "b"), 2.5
    HEAD, *REST = [1, 2, 3]
    AREA = WIDTH * HEIGHT
    LOW, HIGH = HEIGHT, WIDTH

    def volume(self) -> float:
        return self.WIDTH * self.HEIGHT * self.DEPTH


class Wide(Box):
    WIDTH, NAME = 30, "wide"


print(Box.WIDTH, Box.HEIGHT, Box.LEFT, Box.RIGHT, Box.DEPTH, Box.HEAD, Box.REST, Box.AREA, Box.LOW, Box.HIGH)
print(Box().volume(), Wide().volume(), Wide.NAME, Wide.HEIGHT)
box = Box()
box.HEIGHT = 1
print(box.volume(), Box.HEIGHT)
