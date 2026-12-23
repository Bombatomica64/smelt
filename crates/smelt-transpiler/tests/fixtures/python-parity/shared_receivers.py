class Inner:
    def __init__(self) -> None:
        self.v = 1
        self.xs: list[int] = [1]


class Box:
    def __init__(self) -> None:
        self.items: list[int] = [1]
        self.rec: dict[str, int] = {"a": 1}
        self.members: set[int] = {1}
        self.inner = Inner()
        self.grid: list[list[int]] = [[1], [2]]
        self.pair: tuple[list[int], int] = ([1], 2)

    def swap(self) -> int:
        self.items = [10, 20]
        self.rec = {"z": 9}
        self.members = {7}
        self.inner = Inner()
        self.inner.v = 50
        self.grid = [[100], [200]]
        self.pair = ([5], 6)
        return 3

    def writes(self) -> str:
        items, rec, members, inner, grid, pair = self.items, self.rec, self.members, self.inner, self.grid, self.pair
        self.items.append(self.swap())
        self.items = items
        self.items[0] += self.swap()
        self.members.add(self.swap())
        self.rec["k"] = self.swap()
        self.inner.xs.append(self.swap())
        self.grid[0].append(self.swap())
        self.pair[0].append(self.swap())
        self.items.extend([self.swap()])
        return f"{items} {rec} {members} {inner.v} {inner.xs} {grid} {pair} | {self.items} {self.rec} {self.members} {self.inner.v} {self.inner.xs} {self.grid} {self.pair}"


print(Box().writes())
conf = Box()


def through(box: Box) -> str:
    items = box.items
    box.items.append(box.swap())
    box.items[0] = box.swap()
    return f"{items} {box.items}"


print(through(conf), conf.items)
