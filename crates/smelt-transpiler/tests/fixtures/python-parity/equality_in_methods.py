class A:
    def __init__(self, name: str) -> None:
        self.name = name

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, A):
            return NotImplemented
        print("A eq")
        return self.name == other.name

    def __lt__(self, other: "A") -> bool:
        return self.name < other.name

    def same(self, other: "A") -> bool:
        return self == other


class B(A):
    def __eq__(self, other: object) -> bool:
        print("B eq")
        return super().__eq__(other)

    def __ne__(self, other: object) -> bool:
        print("B ne")
        return not self == other


class Holder:
    def __init__(self) -> None:
        self.current: A | None = None
        self.seen: list[A] = []

    def push(self, item: A) -> bool:
        if self.current == item or item in self.seen:
            return False
        self.seen.append(item)
        self.current = item
        return True


h = Holder()
print(h.push(A("x")), h.push(A("x")), h.push(B("y")), h.push(A("y")), h.push(A("x")))
print(A("a").same(B("a")), B("a") != A("b"), A("a") != B("a"))
x: A | B | int = A("z")
print(x == A("z"), x != 3)
words = ["a", "b", None]
print("a" in words, None in words, "c" in words, words.index(None), words.count("b"))
nums: list[int | str] = [1, "a"]
print(1 in nums, "a" in nums, 2 in nums)
