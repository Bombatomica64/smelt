"""What a descriptor's methods are given for the instance, at the type each declares."""

from typing import Any


class AsObject:
    """Takes any object."""

    def __get__(self, instance: object, owner: object = None) -> str:
        return f"object {isinstance(instance, Dial)}"


class AsOptional:
    """Takes none where it is read on the class."""

    def __init__(self, unit: str) -> None:
        self.unit = unit

    def __get__(self, instance: "Dial | None", owner: object = None) -> str:
        if instance is None:
            return "none"
        return f"{instance.turns} {self.unit}"


class AsBase:
    """Takes the base of the class it is in."""

    def __get__(self, instance: "Part", owner: object = None) -> str:
        return instance.name


class AsAny:
    """Takes a value of no static type."""

    def __get__(self, instance: Any, owner: Any = None) -> bool:
        return isinstance(instance, Dial)


class Turned:
    """Reads and writes through an optional instance."""

    def __get__(self, instance: "Dial | None", owner: object = None) -> int:
        return 0 if instance is None else instance.turns

    def __set__(self, instance: "Dial | None", value: int) -> None:
        if instance is not None:
            instance.turns = value * 2


class Renamed:
    """Writes through the base."""

    def __get__(self, instance: "Part", owner: object = None) -> str:
        return instance.name.upper()

    def __set__(self, instance: "Part", value: str) -> None:
        instance.name = value + "!"


class Part:
    """The base."""

    def __init__(self, name: str) -> None:
        self.name = name


class Dial(Part):
    """One attribute for each descriptor."""

    any_object = AsObject()
    optional = AsOptional("turns")
    base = AsBase()
    untyped = AsAny()
    turned = Turned()
    renamed = Renamed()

    def __init__(self, name: str, turns: int) -> None:
        super().__init__(name)
        self.turns = turns


dial = Dial("volume", 3)
print(dial.any_object, dial.optional, dial.base, dial.untyped)
dial.turned = 5
dial.renamed = "tone"
print(dial.turned, dial.turns, dial.optional)
print(dial.renamed, dial.name, dial.base)
