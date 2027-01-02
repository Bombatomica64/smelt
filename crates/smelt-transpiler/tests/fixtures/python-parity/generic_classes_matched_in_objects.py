"""Generic classes matched and changed inside an object."""


class Leaf[T]:
    __match_args__ = ("value",)

    def __init__(self, value: T) -> None:
        self.value = value


class Branch[T]:
    def __init__(self, left: object, right: object, tag: T) -> None:
        self.left = left
        self.right = right
        self.tag = tag

    @property
    def size(self) -> int:
        return count(self.left) + count(self.right)


def count(tree: object) -> int:
    match tree:
        case Leaf():
            return 1
        case Branch(size=size):
            return size
        case _:
            return 0


def texts(tree: object) -> list[str]:
    match tree:
        case Leaf(str(text)):
            return [text]
        case Leaf(int() | float() as number) if number > 1:
            return [f"{number:.1f}"]
        case Branch(left=left, right=Leaf(value=last)):
            return [*texts(left), f"last {last}"]
        case Branch(left=left, right=right, tag=None):
            return texts(left) + texts(right)
        case _:
            return ["?"]


tree = Branch(Branch(Leaf("a"), Branch(Leaf(2), Leaf(1), 0), None), Leaf([1]), "t")
print(count(tree), texts(tree))
found: object = tree.left
if isinstance(found, Branch):
    found.tag = None
    print(found.tag is None, found.size, isinstance(found.left, Leaf))
