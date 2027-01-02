"""Lists read from behind an object, walked while the code that is called writes the object."""


class Box:
    def __init__(self) -> None:
        self.items: list[str] = ["a", "b", "c"]
        self.sizes: list[int] = [1, 2, 3]
        self.label: str = "l"
        self.total: int = 0

    def mark(self, x: str) -> str:
        self.label = x
        return x

    def keep(self, x: str) -> bool:
        self.label = x
        return x != "b"

    def add(self, n: int) -> int:
        self.total += n
        return n

    def swap(self, x: str) -> str:
        self.items = [x]
        return x

    def joined(self) -> str:
        return "+".join(self.mark(x) for x in self.items) + self.label

    def joined_list(self) -> str:
        return "+".join([self.mark(x) for x in self.items if self.keep(x)]) + self.label

    def mapped(self) -> str:
        return "+".join(map(self.mark, self.items)) + self.label

    def filtered(self) -> str:
        return "+".join(filter(self.keep, self.items)) + self.label

    def both(self) -> str:
        return "+".join(map(self.mark, filter(self.keep, self.items))) + self.label

    def counted(self) -> str:
        return str(len([x for x in self.items if self.keep(x)])) + self.label

    def summed(self) -> int:
        return sum(self.add(n) for n in self.sizes) + self.total

    def swapped(self) -> str:
        return "+".join(self.swap(x) for x in self.items) + str(len(self.items))

    def asked(self) -> str:
        return str(any(self.keep(x) for x in self.items)) + self.label

    def listed(self) -> list[str]:
        return list(map(lambda x: self.mark(x) + "!", self.items))


def given(a: Box, b: Box) -> str:
    return "+".join(map(lambda x: b.mark(x), a.items)) + a.label


def grid(a: list[list[str]], b: list[list[str]]) -> str:
    def put(x: str) -> str:
        b[1] = [x]
        return x

    return "+".join(map(put, a[0])) + "".join(a[1])


def record(a: dict[str, list[str]], b: dict[str, list[str]]) -> str:
    def put(x: str) -> str:
        b["j"] = [x]
        return x

    return "+".join(map(put, a["k"])) + "".join(a["j"])


def main() -> None:
    print("joined", Box().joined())
    print("joined_list", Box().joined_list())
    print("mapped", Box().mapped())
    print("filtered", Box().filtered())
    print("both", Box().both())
    print("counted", Box().counted())
    print("summed", Box().summed())
    print("swapped", Box().swapped())
    print("asked", Box().asked())
    print("listed", Box().listed())
    box = Box()
    print("given", given(box, box))
    rows = [["a", "b"], ["c"]]
    print("grid", grid(rows, rows))
    held = {"k": ["a", "b"], "j": ["c"]}
    print("record", record(held, held))


main()
