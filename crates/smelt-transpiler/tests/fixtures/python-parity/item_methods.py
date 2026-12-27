"""`thing[i]`, `thing[i] = v`, `del thing[i]` and `x in thing` of classes that
write the methods themselves."""


class Grid:
    """Keeps its items by a pair, and says what it is asked."""

    def __init__(self, width: int) -> None:
        self.width = width
        self.cells: dict[int, str] = {}
        self.asked = 0

    def __getitem__(self, at: tuple[int, int]) -> str:
        self.asked += 1
        return self.cells.get(at[0] * self.width + at[1], ".")

    def __setitem__(self, at: tuple[int, int], value: str) -> None:
        self.cells[at[0] * self.width + at[1]] = value

    def __delitem__(self, at: tuple[int, int]) -> None:
        del self.cells[at[0] * self.width + at[1]]

    def __contains__(self, value: str) -> bool:
        return value in self.cells.values()


class Registry[K, V]:
    def __init__(self) -> None:
        self.kept: dict[K, V] = {}

    def __getitem__(self, key: K) -> V:
        return self.kept[key]

    def __setitem__(self, key: K, value: V) -> None:
        self.kept[key] = value

    def __contains__(self, key: object) -> bool:
        return key in self.kept

    def __len__(self) -> int:
        return len(self.kept)


class Loud(Registry[str, int]):
    def __getitem__(self, key: str) -> int:
        print("  read", key)
        return super().__getitem__(key)


class Truthy:
    def __contains__(self, word: str) -> int:
        return len(word)


def said[T](name: str, value: T) -> T:
    print("  ", name)
    return value


grid = Grid(3)
grid[0, 1] = "a"
grid[(1, 2)] = "b"
grid[0, 1] += "c"
print(grid[0, 1], grid[1, 2], grid[2, 2], grid.asked)
print("ac" in grid, "z" in grid, "z" not in grid, "b" in grid and "ac" in grid)
del grid[0, 1]
print(grid[0, 1], len(grid.cells))

ages = Registry[str, int]()
ages["ann"] = 30
ages["bob"] = 41
ages["ann"] += 1
print(ages["ann"] + ages["bob"], "ann" in ages, 3 in ages, len(ages))
lists = Registry[int, list[str]]()
lists[1] = []
lists[1].append("x")
lists[1] += ["y"]
print(lists[1], lists[1][0].upper())
try:
    print(ages["nobody"])
except KeyError as error:
    print("no", error)

loud = Loud()
loud["k"] = 1
loud["k"] += 5
print(loud["k"])
known: Registry[str, int] = loud
print(known["k"])

# The value first, then the object, then the index.
said("object", ages)[said("index", "carl")] = said("value", 7)
print(said("asked", "carl") in said("searched", ages))
ages["x"], ages["y"] = 8, 9
print(ages["x"], ages["y"], [name in ages for name in ["x", "q"]])

whole = Registry[int, str]()
whole[1] = "one"
print(
    1 in whole, True in whole, 1.0 in whole, 1.5 in whole, "1" in whole, None in whole
)
print("" in Truthy(), "ab" in Truthy())
