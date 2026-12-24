"""Objects whose references are stored before anything points to them, beside
objects that form cycles, while enough garbage is made for collections to run."""


class Tree:
    def __init__(self, left: "Tree | None", right: "Tree | None") -> None:
        self.left = left
        self.right = right

    def count(self) -> int:
        total = 1
        if self.left is not None:
            total += self.left.count()
        if self.right is not None:
            total += self.right.count()
        return total


def grow(depth: int) -> Tree:
    if depth == 0:
        return Tree(None, None)
    return Tree(grow(depth - 1), grow(depth - 1))


class Person:
    def __init__(self, name: str, tree: Tree) -> None:
        self.name = name
        self.tree = tree
        self.partner: Person | None = None


def marry(a: Person, b: Person) -> None:
    a.partner = b
    b.partner = a


class Shape:
    def __init__(self, name: str) -> None:
        self.name = name
        self.size = 0


class Named(Shape):
    def __init__(self, name: str, inner: "Named | None") -> None:
        super().__init__(name)
        self.inner = inner


kept: list[Person] = []
for i in range(6000):
    a = Person(f"a{i}", grow(2))
    b = Person(f"b{i}", a.tree)
    marry(a, b)
    if i % 1000 == 0:
        kept.append(a)


def describe(person: Person, other: Person | None) -> None:
    if other is not None:
        print(person.name, other.name, other.partner is person, person.tree.count(), person.tree is other.tree)


for person in kept:
    describe(person, person.partner)

shape = Named("outer", Named("inner", None))
shape.size = 3
print(shape.name, shape.inner is not None, shape.size)
tree = grow(4)
print(tree.count(), tree.left is tree.right)
