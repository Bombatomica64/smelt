"""A dataclass field typed by another source dataclass (refused before:
the specialization manifest named the field's type `module.Point`, a
different class than the frontend's `Point`): reads and writes through
the nested field, a class nested two levels deep, a list of such values,
and a nested class field compared and printed."""
from dataclasses import dataclass


@dataclass
class Point:
    x: int
    y: int


@dataclass
class Segment:
    start: Point
    end: Point

    def length2(self) -> int:
        dx = self.end.x - self.start.x
        dy = self.end.y - self.start.y
        return dx * dx + dy * dy


@dataclass
class Path:
    first: Segment
    name: str


def main() -> None:
    seg = Segment(Point(1, 2), Point(4, 6))
    print(seg.start.x, seg.end.y, seg.length2())
    seg.start.x = 0
    print(seg.start, seg.start.x + seg.end.x)
    path = Path(seg, "p")
    print(path.first.end.y, path.name)
    path.first.end.y = 10
    print(seg.end.y, path.first.length2())
    segs = [Segment(Point(i, i), Point(i + 1, i + 2)) for i in range(3)]
    print([s.end.y - s.start.y for s in segs])
    print(seg.start == Point(0, 2), seg)


main()
