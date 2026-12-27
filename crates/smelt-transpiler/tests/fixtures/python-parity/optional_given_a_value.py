def a(x: list[int] | None) -> int:
    if x is None:
        x = []
    x.append(1)
    return x[0]


print(a(None))


class Node:
    def __init__(self, value: int, next: "Node | None" = None) -> None:
        self.value = value
        self.next = next


def total(node: Node | None) -> int:
    out = 0
    while node is not None:
        out += node.value
        node = node.next
    return out


def last(node: Node) -> int:
    while node.next is not None:
        node = node.next
    return node.value


def group(words: list[str]) -> dict[str, list[str]]:
    out: dict[str, list[str]] = {}
    for w in words:
        found = out.get(w[0])
        if found is None:
            found = []
            out[w[0]] = found
        found.append(w)
    return out


def chain(x: int | None, y: str) -> int:
    if x is None:
        x = 1
    elif x > 5:
        x = x - 5
    else:
        x += 1
    x += 10
    return x * 2


def leaves(x: str | None) -> str:
    if x is None:
        if len("a") > 0:
            return "none"
        x = "q"
    return x.upper()


def again(x: str | None, n: int) -> str:
    if x is None:
        x = "start"
    out = x.upper()
    for i in range(n):
        if x is not None and i == 1:
            x = None
        out += str(x)
    return out


def best(xs: list[int]) -> int | None:
    top: int | None = None
    for x in xs:
        if top is None or x > top:
            top = x
    return top


def cond(x: list[int] | None) -> int:
    x = x or [4]
    x.append(2)
    return len(x)


def tried(text: str) -> int:
    value: int | None = None
    try:
        value = int(text)
    except ValueError:
        pass
    if value is None:
        value = -1
    return value + 1


n = Node(1, Node(2, Node(3)))
print(total(n), last(n), group(["ab", "ac", "b"]), chain(None, ""), chain(9, ""), chain(2, ""))
print(leaves(None), leaves("x"), again(None, 3), best([3, 9, 2]), best([]), cond(None), cond([1]), tried("x"), tried("4"))
