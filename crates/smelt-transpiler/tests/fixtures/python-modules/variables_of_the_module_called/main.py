"""Variables of the same names as those of the module called."""

from tally import add, counted, last, total

count = 100
label = 7


def bump(by: int) -> int:
    global count, label
    count += by
    label += 1
    return label


bump(10)
print(add(2))
print(add("a"))
print(last((1, 2)), last(["x"]), last(("a", "b")))
print(counted(bump, 10), counted(bump, by=1))
print(add(3), total(), count, label)
