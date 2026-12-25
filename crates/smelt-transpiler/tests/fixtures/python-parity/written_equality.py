class Point:
    def __init__(self, x: int, tag: str) -> None:
        self.x = x
        self.tag = tag

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Point):
            return NotImplemented
        return self.x == other.x


a = Point(1, "a")
b = Point(1, "b")
c = Point(2, "c")
print(a == b, a != b, a == c, a != c)
points = [a, c]
print(b in points, points.index(c), points.count(b))
points.remove(b)
print(len(points))
