from typing import Any
mixed: dict[int | str, int] = {1: 1, "a": 2, True: 3}
print(mixed, mixed[1], mixed["a"], list(mixed.keys()))
nums: dict[int | float, str] = {1: "a", 1.0: "b", 2.5: "c", True: "d"}
print(nums, len(nums), nums[1], 2.5 in nums, 1 in nums)
s: set[int | str] = {1, "a", True, "a"}
print(len(s), 1 in s, "a" in s, "b" in s)
t = {1, 1.0, 2}
print(t, len(t))
u = {1, "x", None}
print(len(u), None in u, "x" in u)
v = {"k": 1, 2: 3}
print(v, v["k"], v[2])
w: dict[tuple[float, str], int] = {(1.0, "a"): 1, (2.5, "b"): 2}
print(w, w[(1.0, "a")], (1.0, "b") in w)
big: set[int | float] = {2**53 + 1, float(2**53)}
print(len(big))
z: dict[str | int, list[int]] = {}
z.setdefault(1, []).append(1)
z["b"] = [2]
del z[1]
print(z)


def f(x: Any) -> dict[int | str, Any]:
    return {1: x, "two": {x, "q"}}


print(f(5)[1])
class A:
    pass
a = A()
c = {a: 1, "s": 2}
print(c[a], c["s"], len(c))
