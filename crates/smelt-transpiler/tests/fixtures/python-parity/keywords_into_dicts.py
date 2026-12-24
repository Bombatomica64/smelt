"""Keywords collected or unpacked into a dictionary leave the unpacked ones as they are."""


def grow(**sizes: int) -> int:
    sizes["new"] = 1
    return len(sizes)


a = {"x": 1}
b = {"y": 2}
print(grow(**a, z=3), a)
print(grow(**a), a)
print(grow(**a, **b), a, b)
print(grow(w=1), grow())
d = {"k": 1}
d.update(m=2)
d.update({"n": 3}, k=9)
d.update(a, **b)
print(d, a, b)
