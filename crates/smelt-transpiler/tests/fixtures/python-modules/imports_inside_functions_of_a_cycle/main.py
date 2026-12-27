from tree import Leaf, Node, count, wrap
from visit import describe, make_leaf

root = Node("r", [Leaf(1), Leaf(2)])
print(describe(root), count(root))
print(make_leaf(3).value, wrap(4).children[0].value)
