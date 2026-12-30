class Named:
    def __init__(self, name: str) -> None:
        self.name = name

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Named) and self.name == other.name

    def __hash__(self) -> int:
        if not self.name:
            raise ValueError("a name is missing")
        return hash(self.name)


def rows(item: Named | int, absent: Named | int) -> None:
    items: list[Named | int] = [1, item, 2]
    try:
        items[0] = item
        items.remove(item)
        print(len(items), items.pop(0) == item, items[-1])
        del items[0]
        items.reverse()
        print(len(items), items.copy() == items)
        items.remove(absent)
    except ValueError:
        print("absent from", len(items))
    try:
        items[3] = item
    except IndexError as error:
        print(error)


def pairs(item: Named | int) -> None:
    pair: tuple[Named | int, ...] = (item, 1)
    try:
        print(item in pair, len(pair + pair), len(set(pair)))
        print(pair.index(3))
    except ValueError:
        print("no such item")


def keys(item: Named | int) -> None:
    held: dict[Named | int, str] = {1: "one"}
    members: set[Named | int] = {1}
    try:
        held[item] = "item"
        members.add(item)
        print(held[item], item in members, held.pop(item), len(held))
        members.remove(item)
        members.remove(item)
    except ValueError as error:
        print(error)
    except KeyError:
        print("gone from", len(members))


rows(Named("a"), Named("b"))
rows(3, 4)
pairs(Named("a"))
pairs(1)
keys(Named("a"))
keys(Named(""))
keys(1)
