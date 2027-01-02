# Aliases that come back to themselves through a tuple, without a union around it.
type Link = tuple[int, Link] | None
type Tree = tuple[int, list[Tree]]
type Nest = list[Nest]
type Book = dict[str, Book]


def length(link: Link) -> int:
    n = 0
    while link is not None:
        n += link[0]
        link = link[1]
    return n


def chain(size: int) -> Link:
    link: Link = None
    for i in range(size):
        link = (i, link)
    return link


print(length((1, (2, (3, None)))), length(None), length(chain(50)))
print(chain(3))


def total(tree: Tree) -> int:
    return tree[0] + sum(total(t) for t in tree[1])


def deepest(tree: Tree) -> int:
    value, kids = tree
    best = value
    for kid in kids:
        best = max(best, deepest(kid))
    return best


def doubled(tree: Tree) -> Tree:
    return (tree[0] * 2, [doubled(kid) for kid in tree[1]])


oak: Tree = (1, [(2, []), (3, [(4, [])])])
print(total(oak), deepest(oak), doubled(oak), len(oak), len(oak[1]))
oak[1].append((9, []))
print(oak, total(oak), oak == (1, [(2, []), (3, [(4, [])]), (9, [])]))


def count(nest: Nest) -> int:
    return 1 + sum(count(inner) for inner in nest)


deep: Nest = [[], [[], []]]
deep.append([])
print(count(deep), deep, len(deep))


def keys(book: Book) -> list[str]:
    found: list[str] = []
    for name, inside in book.items():
        found.append(name)
        found.extend(keys(inside))
    return found


shelf: Book = {"a": {"b": {}}, "c": {}}
shelf["d"] = {"e": {}}
print(keys(shelf), shelf)
