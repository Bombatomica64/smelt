"""`TypedDict`s written as calls, nested, generic, and in every slot of a container."""

from typing import Literal, TypedDict, Union

Headers = TypedDict("Headers", {"content-type": str, "from": str, "items": int, "class": int}, total=False)
Movie = TypedDict("Movie", {"name": str, "year": int})


class Circle(TypedDict):
    kind: Literal["circle"]
    radius: float


class Square(TypedDict):
    kind: Literal["square"]
    side: float


Shape = Union[Circle, Square]


def area(shape: Shape) -> float:
    if shape["kind"] == "circle":
        return 3.0 * shape["radius"] ** 2
    return shape["side"] ** 2


h: Headers = {"content-type": "text", "from": "me"}
h["items"] = 3
h["class"] = 1
print(h, h["content-type"], h["items"], list(h.items()))
m: Movie = {"name": "Alien", "year": 1979}
print(m, m["year"] + 1)
shapes: list[Shape] = [{"kind": "circle", "radius": 1.0}, {"kind": "square", "side": 2.0}]
print([area(s) for s in shapes], shapes)
movies: list[Movie] = [{"name": n, "year": y} for n, y in [("a", 1), ("b", 2)]]
movies.append({"name": "c", "year": 3})
by_name: dict[str, Movie] = {m["name"]: m for m in movies}
print(by_name["b"], sorted(movies, key=lambda m: -m["year"])[0]["name"], sum(m["year"] for m in movies))


def make(name: str) -> Movie:
    return {"year": 0, "name": name}


def first(movie: Movie | None = None) -> str:
    return "none" if movie is None else movie["name"]


print(make("z"), first(), first({"name": "q", "year": 1}), first(make("w")))


