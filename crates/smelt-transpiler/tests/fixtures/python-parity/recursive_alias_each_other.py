# Aliases that come back to themselves through each other.
from dataclasses import dataclass

type Left = tuple[str, Right] | int
type Right = tuple[Left, Left] | None


def size(left: Left) -> int:
    if isinstance(left, int):
        return left
    right = left[1]
    return 0 if right is None else size(right[0]) + size(right[1])


print(size(("a", (1, ("b", (2, 3))))), size(4), size(("c", None)))

type Pair = int | tuple[Pair, Pair]


def leaves(pair: Pair) -> list[int]:
    if isinstance(pair, int):
        return [pair]
    return leaves(pair[0]) + leaves(pair[1])


def mirrored(pair: Pair) -> Pair:
    return pair if isinstance(pair, int) else (mirrored(pair[1]), mirrored(pair[0]))


knot: Pair = (1, ((2, 3), 4))
print(leaves(knot), mirrored(knot), knot == (1, ((2, 3), 4)), knot == mirrored(knot))

names: dict[Pair, str] = {knot: "knot", 7: "seven"}
names[(1, ((2, 3), 4))] = "again"
print(hash(knot) == hash((1, ((2, 3), 4))), names[knot], len(names), knot in {knot, 8}, names)

# Through a list.
type Row = list[Cell]
type Cell = tuple[int, Row]


def cells(row: Row) -> int:
    return sum(cell[0] + cells(cell[1]) for cell in row)


print(cells([(1, []), (2, [(3, [])])]))

# Through a dictionary.
type Folder = dict[str, Entry]
type Entry = tuple[int, Folder]


def bytes_in(folder: Folder) -> int:
    return sum(entry[0] + bytes_in(entry[1]) for entry in folder.values())


print(bytes_in({"a": (1, {}), "b": (2, {"c": (5, {})})}))

# Through an optional.
type Head = tuple[str, Tail | None]
type Tail = tuple[int, Head]


def spelled(head: Head) -> str:
    word, tail = head
    return word if tail is None else f"{word}{tail[0]}{spelled(tail[1])}"


print(spelled(("a", (1, ("b", (2, ("c", None)))))))


# Through a field of a dataclass.
@dataclass
class Node:
    name: str
    edges: Edges


type Edge = tuple[int, Node]
type Edges = list[Edge]


def cost(node: Node) -> int:
    return sum(weight + cost(to) for weight, to in node.edges)


print(cost(Node("r", [(1, Node("s", [(5, Node("t", []))])), (2, Node("u", []))])))
