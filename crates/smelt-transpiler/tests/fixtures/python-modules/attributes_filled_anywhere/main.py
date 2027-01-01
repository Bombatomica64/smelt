from store import Apart, Base


class Local:
    def __repr__(self) -> str:
        return "Local"


class Child(Base):
    def two(self) -> None:
        self.last["b"] = "text"
        self.hits.append("child")


def fill(b: Base) -> None:
    b.last["x"] = Local()
    b.hits.append(3)
    b.rows.update({"q": "text"})


def through_a_name(b: Base) -> None:
    rows = b.rows
    rows["y"] = 2.5


child = Child(["a", "b"])
child.one()
child.two()
fill(child)
through_a_name(child)
for each in [child]:
    each.rows["w"] = b"raw"
apart = Apart()
apart.last["q"] = 1.5
print(child.last)
print(child.hits)
print(child.rows)
print(apart.last)
