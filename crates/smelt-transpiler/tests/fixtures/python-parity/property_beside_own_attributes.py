"""Classes below an attribute that another class makes a property, with stores of their own."""


class Named:
    name: str
    size: int

    def __init__(self, name: str) -> None:
        self.name = name
        self.size = len(name)

    def hello(self) -> str:
        return f"hello {self.name} {self.size}"


class Shouting(Named):
    @property
    def name(self) -> str:
        return self.kept.upper()

    @name.setter
    def name(self, value: str) -> None:
        self.kept = value


class Quiet(Named):
    def __init__(self, name: str) -> None:
        super().__init__(name)
        self.name = name.lower()
        self.size = -1

    def rename(self, name: str) -> None:
        self.name = name


class Quieter(Quiet):
    def __init__(self) -> None:
        super().__init__("QUIET")
        self.name = self.name + "er"


class BelowShouting(Shouting):
    def __init__(self) -> None:
        super().__init__("below")
        self.name = self.name + "!"
        self.size += 1


class Counted:
    count: int = 1

    def total(self) -> int:
        return self.count * 10


class Doubled(Counted):
    @property
    def count(self) -> int:
        return 2

    @count.setter
    def count(self, value: int) -> None:
        print("kept at 2, not", value)


class Set(Counted):
    count: int = 5

    def __init__(self) -> None:
        self.count = self.count + 1


quiet = Quiet("ABC")
quiet.rename("changed")
people: list[Named] = [Named("a"), Shouting("b"), quiet, Quieter(), BelowShouting()]
print([person.hello() for person in people])
for person in people:
    person.name = person.name + "?"
print([person.name for person in people], quiet.name)
print([one.total() for one in (Counted(), Doubled(), Set())], Set().count)
