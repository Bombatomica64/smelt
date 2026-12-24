log: list[str] = []


def idx(n: int) -> int:
    log.append(f"key{n}")
    return n


def val(n: int) -> int:
    log.append(f"val{n}")
    return n


def keys() -> str:
    xs = [1, 2, 3]
    xs[idx(0)] = val(7)
    grid = [[1], [2]]
    grid[idx(0)][idx(0)] = val(4)
    counts = {"a": 1}
    counts[f"k{idx(2)}"] = val(5)
    xs[idx(1)] += val(3)
    return f"{xs} {grid} {counts}"


class Cursor:
    def __init__(self) -> None:
        self.at = 0
        self.xs: list[int] = [1, 2, 3]

    def move(self) -> int:
        self.at = 2
        return 9

    def write(self) -> None:
        self.xs[self.at] = self.move()

    def add(self) -> None:
        self.xs[self.at] += self.move()

    def step(self) -> int:
        self.at += 1
        return self.at

    def store(self) -> None:
        self.xs[self.step()] = self.at


first = Cursor()
first.write()
second = Cursor()
second.add()
third = Cursor()
third.store()
print(keys())
print(first.xs, second.xs, third.xs)
print(",".join(log))
