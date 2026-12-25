def one(first: str | None, second: str | None) -> str:
    first, second = "a", "b"
    return first + second


def two(first: str | None, second: str | None) -> str:
    if first is None or second is None:
        return "no"
    return first + second



def four(first: str | None, second: str | None) -> str:
    if first is None or second is None:
        first, second = second or "s", first or "f"
    return first + second


print(one(None, None), two("a", "b"), four(None, "p"))


class Tree:
    def __init__(self, value: int, left: "Tree | None" = None, right: "Tree | None" = None) -> None:
        self.value = value
        self.left = left
        self.right = right

    def kids(self) -> int:
        if self.left is None or self.right is None:
            return -1
        return self.left.value + self.right.value


def grand(tree: Tree | None) -> int:
    if tree is None or tree.left is None:
        return 0
    return tree.left.value


def all_there(a: int | None, b: int | None, c: int | None) -> int:
    if not (a is not None and b is not None and c is not None):
        return -1
    return a + b + c


def either(a: int | None, b: str | None) -> str:
    if a is None and b is None:
        return "none"
    if a is not None or b is None:
        return "a " + str(a)
    return b.upper()


def kinds(value: int | str | None) -> str:
    if value is None or isinstance(value, int):
        return "number " + str(value)
    return value.upper()


def twice(a: int | None) -> int:
    if (a is not None and a > 3) or (a is not None and a < 0):
        return a
    return 0


tree = Tree(1, Tree(2), Tree(3))
print(tree.kids(), Tree(1).kids(), grand(tree), grand(None), grand(Tree(4)))
print(all_there(1, 2, 3), all_there(1, None, 3), either(None, None), either(3, None), either(None, "q"))
print(kinds(None), kinds(3), kinds("w"), twice(5), twice(-1), twice(2), twice(None))
