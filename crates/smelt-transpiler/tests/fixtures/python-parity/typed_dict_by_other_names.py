"""Dictionaries read as several `TypedDict`s, and rows read as mappings."""


import json
from collections.abc import Mapping, MutableMapping
from typing import Any, Generic, NotRequired, TypedDict, TypeVar, Literal


def loosely(value: Any) -> Any:
    return value


class Named(TypedDict):
    name: str


class Person(Named):
    age: int


class Cat(TypedDict):
    kind: Literal["cat"]
    lives: int


class Dog(TypedDict):
    kind: Literal["dog"]
    tricks: list[str]


T = TypeVar("T")


class Box(TypedDict, Generic[T]):
    item: T


# read as one class, let go, then as another
def first_name(data: Any) -> str:
    named: Named = data
    return named["name"]


def grow(data: Any) -> None:
    person: Person = data
    person["age"] += 1


data: Any = json.loads('{"name": "a", "age": 1}')
print(first_name(data))
grow(data)
print(first_name(data), data)
grow(data)
print(data["age"], data)

# a union
def about(data: Any) -> None:
    animal: Cat | Dog = data
    if animal["kind"] == "cat":
        animal["lives"] -= 1
    else:
        animal["tricks"].append("sit")


animals: Any = json.loads('[{"kind": "cat", "lives": 9}, {"kind": "dog", "tricks": []}]')
for animal in animals:
    about(animal)
print(animals)

# generic
boxed: Any = loosely({"item": 3})
box: Box[int] = boxed
box["item"] = 4
print(boxed, box)
boxed["item"] = 5
print(box["item"])

# a mapping that changes
def fill(values: MutableMapping[str, object]) -> None:
    values["age"] = 50


def bare(values: dict) -> int:
    values["age"] = 60
    return len(values)


person: Person = {"name": "p", "age": 1}
fill(loosely(person))
print(person)
print(bare(loosely(person)), person)

# two names of one dictionary
left: Mapping[str, object] = loosely(person)
right: Mapping[str, object] = loosely(person)
person["name"] = "q"
print(left == right, left is right, left is person, left == person, left["name"], right["name"])
for key, value in left.items():
    print(key, value)
for key in left:
    print(key, left[key])
print(sorted(left), "age" in left, left.get("zz"), {**left, "z": 1}, list(left.values()))
print(json.dumps(left))


class Keeper:
    def __init__(self, values: Mapping[str, object]) -> None:
        self.values = values

    def age(self) -> object:
        return self.values["age"]


keeper = Keeper(person)
person["age"] = 61
print(keeper.age())

counts: dict[str, Any] = loosely(person)
counts["age"] += 1
counts.setdefault("tags", []).append("t")
counts["tags"].append("u")
print(person, counts, len(counts))
print(counts.pop("tags"), counts.popitem() if "extra" in counts else None, person)


class Team(TypedDict):
    members: list[Person]
    lead: NotRequired[Person]
    by_name: NotRequired[dict[str, Person]]


raw: Any = json.loads('{"members": [{"name": "x", "age": 1}, {"name": "y", "age": 2}], "by_name": {"z": {"name": "z", "age": 3}}}')
team: Team = raw
team["members"][0]["age"] = 10
team["lead"] = team["members"][1]
raw["members"][1]["age"] = 20
raw["by_name"]["z"]["age"] = 30
print(raw, team, team["by_name"]["z"]["age"])
raw["members"].append({"name": "w", "age": 4})
print(len(team["members"]), team["members"][2]["name"], raw["lead"] is raw["members"][1])
