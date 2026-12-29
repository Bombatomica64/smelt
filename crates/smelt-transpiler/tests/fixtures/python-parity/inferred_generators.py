def pieces(lo, hi):
    while lo < hi:
        yield lo, lo + 1
        lo += 1


def labels():
    yield "red"
    yield "green"


for a, b in pieces(1, 4):
    print(a, b)
for name in labels():
    print(name)
