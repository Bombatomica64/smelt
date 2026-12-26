from generic_families import Box, Dog, Kennel, Point, Stack, area, counted, first, greet, grouped, low, lower, maker, packed, swap, twice

s: Stack[int] = Stack()
s.push(4)
k: Kennel[Dog] = Kennel()
k.push(greet(Dog("rex")))
print(first([1]), s.top(), s.pairs("a"), s.size, k.names(), Box(2).value, Point(1, 2).x)
print(low(1, 2), lower("a", "b"), swap([(1, "a")]), area(2, height=3), packed(1, "a"), twice(3), twice("x"))
print(grouped(["a", "bb"], lambda x: x[0]), list(counted(["q"])), maker(3)())
