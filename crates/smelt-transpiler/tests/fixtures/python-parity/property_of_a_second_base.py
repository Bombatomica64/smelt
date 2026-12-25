class Named:
    name: str

    def hello(self) -> str:
        return f"hello {self.name}"


class Loud:
    @property
    def name(self) -> str:
        return "LOUD"

    @name.setter
    def name(self, value: str) -> None:
        print("ignored", value)


class Both(Loud, Named):
    pass


class Mild(Named):
    def __init__(self) -> None:
        self.name = "mild"


def rename(named: Named) -> str:
    named.name = named.name + "?"
    return named.hello()


print(rename(Mild()), rename(Both()))
names: list[Named] = [Mild(), Both()]
print([named.name for named in names], sorted(named.name for named in names))
